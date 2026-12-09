//! A watchdog for the window's thread: one line in nexus.log when it hasn't finished a frame for a few seconds, so a
//! report of a freeze can be told from the log. The slow-frame line (app.rs) is written only once the frame is over,
//! and never if Elite Nexus is ended during it. Only the app's own work counts (`App::logic` and `App::ui`, each on its
//! own, as a minimised or covered window gets the first without the second): between frames the window may rightly be
//! quiet. Nothing else changes: no priorities, no settings.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// How long a frame may take before it's logged.
const STUCK_MS: u64 = 5_000;
/// At most one line this often, however many frames hang.
const EVERY_MS: u64 = 60_000;

static START: OnceLock<Instant> = OnceLock::new();
/// When the frame under way began, in ms since `START`, plus one; 0 between frames.
static BUSY: AtomicU64 = AtomicU64::new(0);
/// Whether a frame has begun yet (until then the start itself is the frame under way).
static BEGUN: AtomicBool = AtomicBool::new(false);
/// The page the frame under way draws.
static PAGE: parking_lot::Mutex<&'static str> = parking_lot::const_mutex("");

fn now_ms() -> u64 {
    START.get_or_init(Instant::now).elapsed().as_millis() as u64
}

/// Starts the watchdog. Until the window's first frame begins, the start counts as a frame under way: a start that
/// keeps the window from drawing is logged too.
pub fn start() {
    BUSY.store(now_ms() + 1, Ordering::Relaxed);
    let spawned = std::thread::Builder::new().name("ui-watchdog".into()).spawn(|| {
        let mut last = None;
        loop {
            std::thread::sleep(Duration::from_secs(1));
            let began = BUSY.load(Ordering::Relaxed).checked_sub(1);
            let now = now_ms();
            if !stuck(began, now, last) {
                continue;
            }
            let Some(began) = began else { continue };
            last = Some((began, now));
            let seconds = (now - began) / 1000;
            if BEGUN.load(Ordering::Relaxed) {
                tracing::warn!(seconds, page = *PAGE.lock(), "the window's thread hasn't finished a frame: Elite Nexus is not responding");
            } else {
                tracing::warn!(seconds, "Elite Nexus hasn't drawn its window yet: the start is taking long");
            }
        }
    });
    if let Err(e) = spawned {
        tracing::warn!("cannot start the window's watchdog: {e}");
    }
}

/// `App::logic` or `App::ui` begins, for `page`. The first is logged with how long the start took.
pub fn frame_begun(page: &'static str) {
    let now = now_ms();
    BUSY.store(now + 1, Ordering::Relaxed);
    *PAGE.lock() = page;
    if !BEGUN.swap(true, Ordering::Relaxed) {
        tracing::info!(ms = now, "first frame");
    }
}

/// `App::logic` or `App::ui` is over.
pub fn frame_done() {
    BUSY.store(0, Ordering::Relaxed);
}

/// Whether the frame that began at `began` (ms; None between frames) is stuck at `now` and gets a line: once per frame,
/// at most one line every [`EVERY_MS`]. `last`: the frame logged last and when.
fn stuck(began: Option<u64>, now: u64, last: Option<(u64, u64)>) -> bool {
    let Some(began) = began else { return false };
    now.saturating_sub(began) >= STUCK_MS && last.is_none_or(|(frame, at)| frame != began && now.saturating_sub(at) >= EVERY_MS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_is_logged_once_it_hangs_and_once_only() {
        assert!(!stuck(None, 100_000, None), "between frames nothing hangs");
        assert!(!stuck(Some(10_000), 14_999, None), "a slow frame isn't a hang");
        assert!(stuck(Some(10_000), 15_000, None));
        assert!(!stuck(Some(10_000), 40_000, Some((10_000, 15_000))), "the same hang: one line");
        // Another hang soon after: not before a minute has passed since the last line.
        assert!(!stuck(Some(41_000), 50_000, Some((10_000, 15_000))));
        assert!(stuck(Some(41_000), 75_000, Some((10_000, 15_000))));
    }
}
