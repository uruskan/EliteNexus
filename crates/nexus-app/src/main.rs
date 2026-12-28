// Licence: GPL-3.0-or-later, with additional terms under its section 7: see LICENSE-ADDITIONAL-TERMS.md at the repository root.
//! Elite Nexus — the native Elite Dangerous companion.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod ai_tools;
mod alert_history;
mod app;
mod assistant;
mod charts;
mod christmas;
mod cmdr_switch;
mod compass;
mod core;
#[cfg(target_os = "linux")]
mod desktop_entry;
mod export;
mod faction_watch;
mod finder;
mod folders;
mod follow;
mod game_process;
mod gpu;
mod hang_watch;
mod icon;
mod jobs;
mod layout_dump;
mod market;
mod mcp;
mod notices;
mod overlay;
mod pages;
mod runplan;
mod screenshots;
mod secrets;
mod settings;
mod shopping;
mod shutdown;
mod support;
mod surface_finder;
mod sync;
mod system_bodies;
#[cfg(test)]
mod testutil;
mod texts;
mod theme;
mod tours;
mod recognition;
mod tray;
mod tts;
mod untouched;
mod update;
mod widgets;
mod window_state;

fn app_icon() -> egui::IconData {
    // macOS: an app bundle's own icon (Contents/Resources/EliteNexus.icns) is the one in the Dock. An empty icon
    // keeps eframe from replacing it with this small square one at start.
    if cfg!(target_os = "macos") && settings::runs_from_app_bundle() {
        return egui::IconData::default();
    }
    egui::IconData { rgba: icon::rgba(64), width: 64, height: 64 }
}

/// The instance lock, waited for up to 15 seconds when `wait`: a copy an update's Restart now started (`--updated`),
/// or one started after the last lost its graphics device (`--gpu-reset`), begins while the old one is still letting
/// go of it.
fn single_instance(data_dir: &std::path::Path, wait: bool) -> Option<std::fs::File> {
    let until = std::time::Instant::now() + std::time::Duration::from_secs(if wait { 15 } else { 0 });
    loop {
        if let Some(lock) = lock_instance(data_dir) {
            return Some(lock);
        }
        if std::time::Instant::now() >= until {
            return None;
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
}

/// Holds an exclusive lock on instance.lock for the life of the process. A second instance would
/// tail the same journal and double-upload to EDDN/EDSM/Inara, so it must not start.
fn lock_instance(data_dir: &std::path::Path) -> Option<std::fs::File> {
    let path = data_dir.join("instance.lock");
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        std::fs::OpenOptions::new().create(true).truncate(false).write(true).share_mode(0).open(path).ok()
    }
    #[cfg(not(windows))]
    {
        // An advisory lock (flock), released when the process ends.
        let file = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(path).ok()?;
        file.try_lock().ok()?;
        Some(file)
    }
}

fn already_running_message() {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONINFORMATION, MB_OK};
        let text: Vec<u16> = "Elite Nexus is already running.\0".encode_utf16().collect();
        let title: Vec<u16> = "Elite Nexus\0".encode_utf16().collect();
        // SAFETY: both strings are NUL-terminated UTF-16 buffers that outlive the call.
        unsafe {
            MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), MB_OK | MB_ICONINFORMATION);
        }
    }
    #[cfg(not(windows))]
    eprintln!("Elite Nexus is already running.");
}

/// Linux: `--install-desktop` / `--uninstall-desktop` put Elite Nexus in the app menu, or take it out, from a
/// terminal. Returns the exit code when one of them was given.
#[cfg(target_os = "linux")]
fn desktop_entry_cli() -> Option<i32> {
    let (install, uninstall) = (std::env::args().any(|a| a == "--install-desktop"), std::env::args().any(|a| a == "--uninstall-desktop"));
    if !install && !uninstall {
        return None;
    }
    let Some(home) = settings::user_data_base() else {
        eprintln!("HOME is not set, so the app menu's folder can't be found.");
        return Some(1);
    };
    let done = if install {
        std::env::current_exe().and_then(|exe| desktop_entry::install(&home, &exe)).map(|()| format!("Added Elite Nexus to the app menu: {}", desktop_entry::entry_path(&home).display()))
    } else {
        desktop_entry::uninstall(&home).map(|()| "Removed Elite Nexus from the app menu.".to_string())
    };
    match done {
        Ok(msg) => {
            println!("{msg}");
            Some(0)
        }
        Err(e) => {
            eprintln!("Couldn't change the app menu: {e}");
            Some(1)
        }
    }
}

fn main() -> eframe::Result {
    // An AI agent started this copy to talk MCP on stdin and stdout (Settings › AI agents): no window, no lock, no log,
    // nothing but MCP on stdout. The running app does the work.
    if std::env::args().skip(1).any(|a| a == "--mcp") {
        std::process::exit(mcp::stdio::run());
    }
    #[cfg(target_os = "linux")]
    if std::env::args().skip(1).any(|a| a == "--overlay-x11") {
        return overlay::worker::run();
    }
    #[cfg(target_os = "linux")]
    if let Some(code) = desktop_entry_cli() {
        std::process::exit(code);
    }
    let started = std::time::Instant::now();
    let data_dir = settings::data_dir();
    let screenshot_run = std::env::args().any(|a| a == "--screenshot");
    // `--updated <version>`: an update's Restart now started this copy, from that version.
    let restarted_from = std::env::args().skip_while(|a| a != "--updated").nth(1);
    let gpu_reset = std::env::args().any(|a| a == gpu::RESTART_FLAG);
    // `--record-status`: the surface compass's recorder appends every Status.json read to the data folder. Never in a
    // screenshot run.
    if std::env::args().any(|a| a == "--record-status") && !screenshot_run {
        let _ = crate::core::RECORD_STATUS.set(data_dir.join(nexus_journal::watcher::STATUS_RECORDING));
    }
    let _instance = match single_instance(&data_dir, restarted_from.is_some() || gpu_reset) {
        Some(lock) => Some(lock),
        None if screenshot_run => None,
        None => {
            already_running_message();
            return Ok(());
        }
    };
    let _shutdown = shutdown::install();
    let log_file = std::fs::OpenOptions::new().create(true).append(true).open(data_dir.join("nexus.log")).ok();
    let filter = tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info,wgpu=warn,naga=warn,eframe=warn".into());
    match log_file {
        Some(f) => tracing_subscriber::fmt().with_env_filter(filter).with_ansi(false).with_writer(std::sync::Mutex::new(f)).init(),
        None => tracing_subscriber::fmt().with_env_filter(filter).init(),
    }
    tracing::info!(version = env!("CARGO_PKG_VERSION"), data = %data_dir.display(), "Elite Nexus starting");
    // A line in the log when the window's thread stops finishing frames, so a freeze can be told from it.
    hang_watch::start();
    // A panic is written straight to crash.log (nexus.log may not be open, and a release build has no console), with
    // where it happened: the next start says so, and the commander can send the file. Nothing is uploaded.
    let crash_log = data_dir.join("crash.log");
    static REPORTED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current();
        let name = thread.name().unwrap_or("unnamed");
        tracing::error!("panic in {name}: {info}");
        // The first ones matter: a panic the core survives can repeat with every update of a file, and the backtraces
        // would bury the first report (and slow the thread down). The window's own thread always gets in: its panic
        // is the one that closes Elite Nexus.
        let n = REPORTED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        if n >= 10 && name != "main" {
            return;
        }
        let more = if n == 9 { "Further panics this run are only in nexus.log.\n\n" } else { "" };
        let when = nexus_journal::Timestamp::now().to_local_string("%Y-%m-%d %H:%M:%S");
        let text = format!("{when} Elite Nexus {} panicked in thread '{name}': {info}\n{}\n\n{more}", env!("CARGO_PKG_VERSION"), std::backtrace::Backtrace::force_capture());
        // Kept to about a megabyte: the previous one moves aside.
        if std::fs::metadata(&crash_log).is_ok_and(|m| m.len() > 1_000_000) {
            let _ = std::fs::rename(&crash_log, crash_log.with_extension("old.log"));
        }
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&crash_log) {
            use std::io::Write;
            let _ = f.write_all(text.as_bytes());
        }
        // The window's graphics device was lost and egui-wgpu can't draw on a new one: a new copy takes over, once.
        static RESTARTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        if name == "main" && !screenshot_run && gpu::is_loss(&info.to_string()) && !RESTARTED.swap(true, std::sync::atomic::Ordering::SeqCst) {
            gpu::restart(started);
        }
    }));

    // Optional: --page <name>  --screenshot <file.png>
    let args: Vec<String> = std::env::args().collect();
    let arg = |flag: &str| args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1)).cloned();
    let start_page = arg("--page").and_then(|p| {
        pages::Page::GROUPS
            .iter()
            .flat_map(|(_, ps)| ps.iter())
            .chain(pages::Page::HIDDEN)
            .find(|pg| pg.label().replace(' ', "").eq_ignore_ascii_case(&p.replace(' ', "")) || format!("{pg:?}").eq_ignore_ascii_case(&p))
            .copied()
    });
    // A negative, NaN or huge delay is no delay, not a panic.
    let delay = arg("--shot-delay").and_then(|s| s.parse::<f64>().ok()).and_then(|s| std::time::Duration::try_from_secs_f64(s).ok()).unwrap_or_default();
    let shot = arg("--screenshot").map(|p| app::ScreenshotJob::new(p.into(), delay));
    let screenshot_mode = shot.is_some();
    if screenshot_mode {
        // `<name>.layout.json` beside the PNG: every card's rectangle, to measure the spacing (layout_dump.rs).
        layout_dump::enable();
    }
    // The overlay's see-through window needs the renderer set up for it now (Settings › Overlay, after a restart).
    let see_through = !screenshot_mode && settings::Settings::overlay_see_through(&data_dir);
    let overrides = app::Overrides {
        journal_dir: arg("--journal-dir").map(Into::into),
        mute: args.iter().any(|a| a == "--mute"),
        tab: arg("--tab"),
        demo: args.iter().any(|a| a == "--demo"),
        overlay_demo: arg("--overlay"),
        overlay_see_through: see_through,
        no_layer_shell: args.iter().any(|a| a == "--no-layer-shell"),
        xwayland_overlay: args.iter().any(|a| a == "--xwayland-overlay"),
        updated_from: restarted_from,
        gpu_reset,
    };

    // --size 1000x700: window size for responsive-layout screenshots.
    let size = arg("--size").and_then(|s| {
        let (w, h) = s.split_once('x')?;
        Some([w.parse::<f32>().ok()?, h.parse::<f32>().ok()?])
    });
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Elite Nexus")
        .with_app_id("elite-nexus")
        .with_inner_size(size.map_or(window_state::DEFAULT_SIZE, egui::Vec2::from))
        .with_min_inner_size(window_state::MIN_SIZE)
        .with_icon(app_icon());
    if screenshot_mode {
        // Render far outside the desktop, unfocused and without a taskbar button: UI checks must
        // not pop up over the game. On X11 a window off every screen counts as hidden and is never
        // painted, so Linux runs stay on screen: they belong on a virtual display (tools/dev/linux.sh).
        viewport = viewport.with_active(false).with_taskbar(false);
        if cfg!(windows) {
            viewport = viewport.with_position([-20_000.0, -20_000.0]);
        }
    }
    let ui_state = data_dir.join(if screenshot_mode { "screenshot-ui-state.ron" } else { "ui-state.ron" });
    // A window saved too small to restore (closed while minimised, by 0.9.0-beta.1) opens at the default size instead.
    if !screenshot_mode && window_state::heal(&ui_state, settings::Settings::saved_ui_scale(&data_dir)) {
        tracing::info!("the saved window was too small to restore: opening at the default size");
    }
    #[allow(unused_mut)] // changed on Windows only
    let mut options = eframe::NativeOptions {
        // eframe sets every window's renderer up from this one flag; the main window itself stays opaque (below).
        viewport: viewport.with_transparent(see_through),
        // Screenshot runs keep their own state and never restore a window size (eframe would
        // otherwise fall back to a default folder on C: and reuse the last geometry).
        persist_window: !screenshot_mode,
        persistence_path: Some(ui_state),
        window_builder: Some(Box::new(|builder: egui::ViewportBuilder| builder.with_transparent(false))),
        ..Default::default()
    };
    // Windows: DirectX 12 draws the window when the computer has it, on the graphics card rather than the processor's
    // own, and Vulkan (wgpu's first pick) only when it hasn't: egui-wgpu's crash on a lost graphics device (GitHub issue
    // #22, emilk/egui#8450) is reported under Vulkan, not DirectX 12. WGPU_BACKEND=vulkan still chooses Vulkan. A DirectX 12 swap chain made on a window is
    // opaque, and so is Vulkan's there; one made through DirectComposition can be see-through, for the overlay. A
    // computer without DirectX 12 still starts, with an opaque overlay.
    #[cfg(windows)]
    if let eframe::egui_wgpu::WgpuSetup::CreateNew(setup) = &mut options.wgpu_options.wgpu_setup {
        use eframe::wgpu;
        use overlay::window::NoSeeThrough;
        if see_through {
            setup.instance_descriptor.backend_options.dx12.presentation_system = wgpu::Dx12SwapchainKind::DxgiFromVisual;
        }
        setup.native_adapter_selector = Some(std::sync::Arc::new(move |adapters: &[wgpu::Adapter], surface: Option<&wgpu::Surface<'_>>| {
            let usable = |a: &&wgpu::Adapter| surface.is_none_or(|s| a.is_surface_supported(s));
            // A real graphics card first (DirectX 12's software renderer is a "CPU" adapter), then DirectX 12, then
            // the discrete card of a laptop that has two (egui's own default, high performance).
            let rank = |a: &&wgpu::Adapter| {
                let info = a.get_info();
                (info.device_type != wgpu::DeviceType::Cpu, info.backend == wgpu::Backend::Dx12, info.device_type == wgpu::DeviceType::DiscreteGpu)
            };
            let chosen = adapters.iter().filter(usable).max_by_key(rank).cloned().ok_or_else(|| "No graphics adapter can draw to the window".to_string())?;
            if !see_through {
                return Ok(chosen);
            }
            // Another adapter, or a surface that blends nothing, draws no see-through window: the overlay's island is
            // then a window of its own.
            let info = chosen.get_info();
            let alpha = surface.map(|s| s.get_capabilities(&chosen).alpha_modes);
            let blends = alpha.as_ref().is_none_or(|modes| modes.iter().any(|m| matches!(m, wgpu::CompositeAlphaMode::PreMultiplied | wgpu::CompositeAlphaMode::PostMultiplied)));
            let why = if info.backend != wgpu::Backend::Dx12 {
                Some(NoSeeThrough::NoDirectX12)
            } else if !blends {
                Some(NoSeeThrough::NoTransparency)
            } else {
                None
            };
            NoSeeThrough::record(why);
            tracing::info!(adapter = %info.name, backend = ?info.backend, ?alpha, ?why, "see-through overlay");
            Ok(chosen)
        }));
    }
    // X11 shows nothing see-through without a compositor: the island is then a window of its own (Settings says why).
    #[cfg(target_os = "linux")]
    if see_through && !overlay::platform::composited() {
        overlay::window::NoSeeThrough::record(Some(overlay::window::NoSeeThrough::NoCompositor));
        tracing::info!("see-through overlay: no compositor runs on this X11 desktop");
    }
    let data_dir_at_exit = data_dir.clone();
    let result = eframe::run_native(
        "Elite Nexus",
        options,
        Box::new(move |cc| Ok(Box::new(app::NexusApp::new(cc, data_dir, start_page, shot, overrides)))),
    );
    // A new version downloaded and waiting (the update banner): now that the window has closed and everything is
    // saved, it takes this one's place, and starts if the commander chose Restart now. The lock goes first, so the
    // new copy can take it.
    if let Some(plan) = update::take_exit_plan() {
        drop(_instance);
        update::finish_at_exit(plan, &data_dir_at_exit);
    } else {
        // The galaxy database's last commit and checkpoint, begun as the window closed: the rest of a second at most,
        // with the instance lock still held. An update's exit never waits for it.
        market::wait_settled();
    }
    result
}
