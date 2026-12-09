//! The graphics device: which one draws the window, and what happens when Windows (or the driver) takes it away.
//!
//! A lost device (a driver reset, the computer waking from sleep, the GPU stopping under load) can't be drawn on again,
//! and egui-wgpu 0.36/0.37 panics on the next frame ("Failed to create staging buffer", emilk/egui#8450) instead of
//! letting the window rebuild its renderer. So the loss is logged, and the panic hook starts a new copy (`--gpu-reset`)
//! that says what happened, once a minute at most so a device that keeps failing can't loop.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// The command-line flag of a copy started after the last one lost its graphics device.
pub const RESTART_FLAG: &str = "--gpu-reset";

/// A run shorter than this doesn't restart itself: the device failing again at once would only loop.
const MIN_RUN: Duration = Duration::from_secs(60);

static LOST: AtomicBool = AtomicBool::new(false);

/// Logs which adapter draws the window and watches its device for loss (`cc.wgpu_render_state`).
pub fn watch(rs: Option<&eframe::egui_wgpu::RenderState>) {
    let Some(rs) = rs else { return };
    let info = rs.adapter.get_info();
    tracing::info!(adapter = %info.name, backend = ?info.backend, driver = %info.driver_info, "graphics");
    rs.device.set_device_lost_callback(|reason, message| {
        // `Destroyed` is the device being let go of on purpose (the window closing): nothing went wrong.
        if reason != eframe::wgpu::DeviceLostReason::Destroyed {
            LOST.store(true, Ordering::SeqCst);
            tracing::error!(?reason, %message, "graphics device lost: Windows or the driver reset the GPU");
        }
    });
}

/// Whether a panic comes from the graphics device being lost: the callback fired, or egui-wgpu's own message for it
/// (the callback can come a frame after the failed write that panics).
pub fn is_loss(panic_message: &str) -> bool {
    LOST.load(Ordering::SeqCst) || panic_message.contains("Failed to create staging buffer")
}

/// Starts a new copy after a lost device, when this one has run long enough. True when it started.
pub fn restart(started: Instant) -> bool {
    if started.elapsed() < MIN_RUN {
        tracing::warn!("graphics device lost {}s after start: not restarting", started.elapsed().as_secs());
        return false;
    }
    let args = restart_args(std::env::args_os().skip(1));
    let launched = std::env::current_exe().and_then(|exe| std::process::Command::new(exe).args(args).spawn());
    match launched {
        Ok(_) => {
            tracing::info!("graphics device lost: started a new copy");
            true
        }
        Err(e) => {
            tracing::error!("graphics device lost; couldn't start a new copy: {e}");
            false
        }
    }
}

/// The new copy's arguments: this one's (without the program), so a test run (`--journal-dir`, `--mute`) stays a test
/// run and never starts uploading, plus [`RESTART_FLAG`] once. `--updated <version>` is left out: its What's new was
/// this sitting's, and was shown already.
/// (`args_os`: a folder name that isn't Unicode mustn't panic inside the panic hook.)
fn restart_args(args: impl IntoIterator<Item = std::ffi::OsString>) -> Vec<std::ffi::OsString> {
    let mut out = Vec::new();
    let mut args = args.into_iter();
    while let Some(a) = args.next() {
        if a == "--updated" {
            args.next();
        } else if a != RESTART_FLAG {
            out.push(a);
        }
    }
    out.push(RESTART_FLAG.into());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A test run restarted after a lost device stays a test run: before, the new copy got `--gpu-reset` alone, read
    /// the commander's own journals and uploaded.
    #[test]
    fn a_restart_keeps_the_runs_arguments() {
        let args = |a: &[&str]| -> Vec<String> { restart_args(a.iter().map(Into::into)).into_iter().map(|s| s.to_string_lossy().into_owned()).collect() };
        assert_eq!(args(&[]), ["--gpu-reset"]);
        assert_eq!(args(&["--journal-dir", r"D:\replay", "--mute"]), ["--journal-dir", r"D:\replay", "--mute", "--gpu-reset"]);
        assert_eq!(args(&["--gpu-reset", "--journal-dir", "x"]), ["--journal-dir", "x", "--gpu-reset"]);
        assert_eq!(args(&["--updated", "0.9.0-beta.6", "--page", "Market"]), ["--page", "Market", "--gpu-reset"]);
    }

    #[test]
    fn egui_wgpus_panic_counts_as_a_loss() {
        assert!(is_loss("Failed to create staging buffer for index data. Index count: 38631."));
        assert!(!LOST.load(Ordering::SeqCst) && !is_loss("index out of bounds"));
    }

    #[test]
    fn a_short_run_doesnt_restart() {
        assert!(!restart(Instant::now()));
    }
}
