//! The main window: the sidebar, the page header with its toolbar, page routing, banners, voice.

use crate::core::{Core, Phase};
use crate::pages::{self, Page};
use crate::settings::Settings;
use crate::theme::{corner, display, pal, role, size, space, Role, Weight};
use crate::tts::Speaker;
use crate::widgets;
use egui::text::LayoutJob;
use egui::{Align, Align2, Color32, CornerRadius, Frame, Layout, Margin, Rect, RichText, Sense, Stroke, Ui, Vec2};
use egui_phosphor::regular as icon;
use nexus_eddn::FeedState;
use nexus_model::{Alert, Priority};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::time::{Duration, Instant};

struct Toast {
    alert: Alert,
    born: Instant,
}

/// `--screenshot <file>`: render once the journals are loaded, save a PNG, exit (for docs/tests).
/// Command-line overrides (testing / special setups).
#[derive(Default)]
pub struct Overrides {
    pub journal_dir: Option<PathBuf>,
    /// Never speak (tests).
    pub mute: bool,
    /// Sub-tab to open on the start page (screenshots), e.g. `sell` for Market.
    pub tab: Option<String>,
    /// `--demo` (screenshot runs only): sample content for pages that need an account, e.g. Ask.
    pub demo: bool,
    /// `--overlay <moment>`: the overlay with sample content (see `overlay::DEMOS`), and in the main window the moment
    /// compact and expanded, for screenshots.
    pub overlay_demo: Option<String>,
    /// The window renderer was set up for a see-through overlay (Settings › Overlay, read at start).
    pub overlay_see_through: bool,
    /// Linux Wayland: keep the overlay as a normal window instead of using wlr-layer-shell.
    pub no_layer_shell: bool,
    /// Linux Wayland: force the overlay to run in the isolated XWayland worker (simulating GNOME for testing).
    pub xwayland_overlay: bool,
    /// `--updated <version>`: an update's Restart now started this run, from that version.
    pub updated_from: Option<String>,
    /// `--gpu-reset`: the last run lost its graphics device and started this one (gpu.rs).
    pub gpu_reset: bool,
}

pub struct ScreenshotJob {
    pub path: PathBuf,
    pub frames: u32,
    pub requested: bool,
    pub delay: Duration,
    pub started: Instant,
}

impl ScreenshotJob {
    pub fn new(path: PathBuf, delay: Duration) -> Self {
        ScreenshotJob { path, frames: 0, requested: false, delay, started: Instant::now() }
    }
}

fn save_png(path: &std::path::Path, img: &egui::ColorImage) {
    let bytes: Vec<u8> = img.pixels.iter().flat_map(|c| c.to_srgba_unmultiplied()).collect();
    match image::RgbaImage::from_raw(img.size[0] as u32, img.size[1] as u32, bytes) {
        Some(buf) => match buf.save(path) {
            Ok(()) => tracing::info!(path = %path.display(), "screenshot saved"),
            Err(e) => tracing::error!(path = %path.display(), "screenshot save failed: {e}"),
        },
        None => tracing::error!("screenshot buffer size mismatch"),
    }
}

pub struct NexusApp {
    core: Core,
    settings: Settings,
    /// What the commander should know from the start (settings file, last run, …), above every page until closed.
    notices: Vec<crate::notices::Notice>,
    /// settings.json couldn't be read (or copied aside), so it isn't saved over this run.
    settings_read_only: bool,
    /// A click in the header bar's capsule, done once the page has drawn.
    cap_action: Option<CapAction>,
    /// `--tab sidebar-full` / `sidebar-icons` (`-hover`: the edge's arrow drawn hovered): the sidebar for a screenshot,
    /// never saved.
    sidebar_shot: Option<(crate::settings::SidebarSize, bool)>,
    /// `--tab header-roomy`: the Roomy header for a screenshot, never saved.
    header_shot: Option<crate::settings::HeaderSize>,
    data_dir: PathBuf,
    page: Page,
    toasts: Vec<Toast>,
    /// Every alert of this run, behind the bell in the toolbar.
    alert_history: crate::alert_history::AlertHistory,
    speaker: Speaker,
    #[cfg(voice_commands)]
    recognition: crate::recognition::Recognition,
    #[cfg(voice_commands)]
    speech_match: crate::recognition::SpeechMatch,
    applied_scale: f32,
    settings_dirty: Option<Instant>,
    explo: pages::exploration::ExplorationUi,
    exo: pages::exobio::ExobioUi,
    mining_ui: pages::mining::MiningUi,
    fleet: pages::fleet::FleetUi,
    eng: pages::engineering::EngineeringUi,
    missions: pages::missions::MissionsUi,
    combat: pages::combat::CombatUi,
    log: pages::logbook::LogbookUi,
    map: pages::galaxy_map::MapUi,
    binds: pages::bindings::BindsUi,
    hud: pages::hud::HudUi,
    settings_ui: pages::settings::SettingsUi,
    nav: pages::navigation::NavUi,
    /// Optional system-tray icon when Settings › Display › Minimize to system tray on close is enabled.
    tray: crate::tray::Tray,
    /// Shared async runtime for network services (Spansh, EDDN, uploads).
    rt: tokio::runtime::Runtime,
    spansh: nexus_spansh::Spansh,
    accounts: pages::accounts::AccountsUi,
    /// EDDN / EDSM / Inara / EDAstro uploads (all off until enabled in Accounts).
    sync: crate::sync::SyncService,
    /// The game's screenshots saved again as PNG (off until enabled in Settings).
    shots: crate::screenshots::ScreenshotService,
    /// Local galaxy/market database + live EDDN feed.
    market: crate::market::MarketService,
    market_ui: pages::market::MarketUi,
    /// The minor faction followed on BGS & Powerplay › Faction: its history kept from every start, its overview loaded.
    faction_watch: crate::faction_watch::FactionWatch,
    colo: pages::colonisation::ColonisationUi,
    cg: pages::community_goals::CgUi,
    /// The "Ask" assistant and its page state.
    assistant: crate::assistant::AssistantService,
    ask_ui: pages::ask::AskUi,
    /// Routes the assistant planned, moved to the Navigation page each frame.
    ai_routes: std::sync::Arc<parking_lot::Mutex<Option<pages::navigation::PlannedRoute>>>,
    /// AI agents on this computer, over MCP (Settings › AI agents; off by default), and their own Spansh client: one
    /// request at a time, so they never hold up the app's own searches.
    mcp: crate::mcp::McpService,
    agents_spansh: nexus_spansh::Spansh,
    // Command-line overrides: applied at runtime, never written to settings.json.
    overrides: Overrides,
    shot: Option<ScreenshotJob>,
    /// The commander (the model's key) and their number of jumps at the last look: one more is a jump, which puts the
    /// next system on the clipboard (`jumped`). None until the first look after the journals are read.
    last_jump_count: Option<(String, usize)>,
    /// What the commander was doing at the last Status.json update or journal event (Settings › Follow my flight).
    flight: crate::follow::Follower,
    /// Whether the game's process runs on this computer, for a game that ends without a `Shutdown` (a crash).
    game_process: crate::game_process::GameProcess,
    /// The game's process has been seen on this computer since the journals were read: when it goes, so has the game.
    game_seen_here: bool,
    /// The journal folder in use is the one Elite Nexus found by itself, this computer's own (not one set in Settings or
    /// on the command line): on Windows, the game's process missing then means the game isn't running.
    own_journals: bool,
    clipboard: Option<arboard::Clipboard>,
    /// The overlay: the island at the top of the game's screen, in a window of its own.
    overlay: crate::overlay::window::Overlay,
    /// Alerts to XSOverlay (Settings › Overlay; off by default).
    xsoverlay: crate::overlay::xsoverlay::XsOverlay,
    /// Looking for a cockpit-light dimmer from 0.3.0 in the game folders (a notice if there is one).
    dimmer_check: Option<crate::jobs::Job<bool>>,
    /// When this frame's work began, and when a slow frame was last logged.
    frame_started: Option<Instant>,
    slow_frame_logged: Option<Instant>,
    /// The main window as last seen restorable (not minimised): saved in place of a state too small to restore.
    window_seen: Option<crate::window_state::Saved>,
    /// The commander and their model's `mining.spots_rev` and `drops_rev` when the Rhino's deposits and hover drops
    /// were last copied into the settings.
    deposits_rev: (String, u64, u64),
    /// The support card shown at start (`support::at_start`) until it's closed.
    support: Option<crate::support::Card>,
    /// The UI kit's sample controls (`--page Kit`).
    kit: pages::kit::KitUi,
    /// The EDDN feed's messages a minute, taken every `EDDN_SAMPLE` for the toolbar's trend line, oldest first, and
    /// when the last was taken.
    eddn_trend: VecDeque<f64>,
    eddn_sampled: Option<Instant>,
    /// The EDDN stream's silences, for their one alert each ("EDDN quiet", then "EDDN is back").
    eddn_quiet: crate::market::QuietWatch,
    /// Newer versions: the checks, the banner, the download (update.rs).
    update: crate::update::Updater,
    /// The changes to the closed texts seen so far (`texts::changed`).
    texts_seen: u64,
    /// Which commander the pages show (cmdr_switch.rs).
    switcher: crate::cmdr_switch::Switcher,
    /// The surface compass: its places, fixes and call (compass.rs).
    compass: crate::compass::CompassRun,
    /// Navigation › Surface.
    surface: pages::surface::SurfaceUi,
    /// When accumulated egui tooltip areas were last pruned while idle.
    last_area_prune: Instant,
    /// Last (model events_applied, instant) at which Community goal ending alerts were checked.
    cg_ending_at: Option<(u64, Instant)>,
    /// Last (system, docked) seen in a live session, to wobble the cockpit bobblehead on jumps & docking.
    last_bobble_loc: Option<(String, bool)>,
    /// Throttle for automatic Festive Flak bursts on celebratory live alerts.
    last_flak_celebration: Option<Instant>,
}

/// How often idle frames prune accumulated tooltip areas from egui's memory, keeping `Areas::order` and `ui-state.ron`
/// bounded over multi-hour sessions.
const AREA_PRUNE_EVERY: Duration = Duration::from_secs(60);
/// How often eframe writes `ui-state.ron` in the background (eframe always saves on exit, and `settings.json` saves
/// 600 ms after any change).
const UI_AUTOSAVE_EVERY: Duration = Duration::from_secs(300);

/// How often the toolbar's EDDN trend line takes the feed's rate, and how many it keeps: the last ten minutes.
const EDDN_SAMPLE: Duration = Duration::from_secs(30);
const EDDN_SAMPLES: usize = 20;

impl NexusApp {
    pub fn new(cc: &eframe::CreationContext<'_>, data_dir: PathBuf, start_page: Option<Page>, shot: Option<ScreenshotJob>, mut ov: Overrides) -> Self {
        // `--tab ...,cmdr-open,cmdr-other` in a screenshot run: the commander switcher's pieces (cmdr_switch.rs), taken
        // out so the page's own tab reads as it would alone.
        let cmdr_tab = match ov.tab.take() {
            Some(t) if shot.is_some() => {
                let (cmdr, rest): (Vec<&str>, Vec<&str>) = t.split(',').partition(|p| p.starts_with("cmdr-"));
                ov.tab = (!rest.is_empty()).then(|| rest.join(","));
                Some(cmdr.join(","))
            }
            t => {
                ov.tab = t;
                None
            }
        };
        // `--tab ...,sidebar-full` / `sidebar-icons` (`-hover`: the edge's arrow drawn hovered): the sidebar for a
        // screenshot, never saved; taken out the same way, so `update,sidebar-full` shows both.
        let mut sidebar_shot = None;
        if shot.is_some()
            && let Some(t) = ov.tab.take()
        {
            use crate::settings::SidebarSize as S;
            let rest: Vec<&str> = t
                .split(',')
                .filter(|p| {
                    let (name, hover) = p.strip_suffix("-hover").map_or((*p, false), |n| (n, true));
                    let size = match name {
                        "sidebar-full" => S::Full,
                        "sidebar-icons" => S::Icons,
                        _ => return true,
                    };
                    sidebar_shot = Some((size, hover));
                    false
                })
                .collect();
            ov.tab = (!rest.is_empty()).then(|| rest.join(","));
        }
        crate::theme::install(&cc.egui_ctx);
        crate::gpu::watch(cc.wgpu_render_state.as_ref());
        let (mut settings, settings_problem) = Settings::load(&data_dir);
        crate::texts::install(&cc.egui_ctx, settings.texts.clone());
        #[cfg(voice_commands)]
        crate::recognition::presets::upgrade(&mut settings.recognition);
        #[cfg(voice_commands)]
        if !settings.recognition.presets_seeded {
            crate::recognition::presets::add_missing(&mut settings.recognition.commands);
            settings.recognition.presets_seeded = true;
        }
        let settings_read_only = settings_problem.as_ref().is_some_and(|p| !p.can_save);
        let mut notices = Vec::new();
        if let Some(p) = settings_problem {
            // While nothing is saved it stays: changes made then would otherwise be lost without a word.
            notices.push(crate::notices::Notice { title: "Your settings file couldn't be read as it was.", text: p.what, closable: p.can_save, action: Some(crate::notices::Action::DataFolder) });
        }
        // Test runs (screenshots) leave the marker and the notices of real runs alone.
        if shot.is_none() {
            notices.extend(crate::notices::last_run(&data_dir, ov.gpu_reset));
            notices.extend(crate::notices::running_from_zip());
        }
        nexus_hud::install::set_game_dir(settings.game_dir.as_deref());
        let page = start_page.or_else(|| cc.storage.and_then(|s| eframe::get_value(s, "page"))).unwrap_or(Page::Dashboard);
        // Until a frame shows it: the window as it was saved, so a close before then (minimised at once) keeps it.
        let window_seen = cc.storage.and_then(|s| crate::window_state::Saved::from_storage(s, settings.ui_scale));
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).thread_name("nexus-net").enable_all().build().expect("tokio runtime");
        // The database opens on a thread of its own (a big one on a cold disk takes a minute), so the window draws at once.
        // Followed before the journals are read, so the commander's own reports among them are kept by tick day too.
        let mut faction_watch = crate::faction_watch::FactionWatch::new(None);
        faction_watch.follow(settings.bgs.faction.as_deref(), &settings.bgs.rivals, settings.bgs.tick_hour_utc);
        let follow = faction_watch.followed();
        let mut market = crate::market::MarketService::open(&data_dir, &cc.egui_ctx, move |db| {
            if let Some((names, tick_hour)) = follow {
                db.follow_factions(names, tick_hour);
            }
        });
        market.set_watches(&settings.price_watches);
        let own_journals = ov.journal_dir.is_none() && settings.journal_dir.is_none();
        let core = start_core(&cc.egui_ctx, ov.journal_dir.as_ref().or(settings.journal_dir.as_ref()), market.history_sink(), &settings);
        market.attach(&core);
        // Test runs (CLI journal folder, screenshots) never upload, never connect to the live feed, and never touch the
        // game's screenshots: replayed journals must not reach the services or the Pictures folder.
        let live_run = ov.journal_dir.is_none() && shot.is_none();
        market.set_listen(settings.accounts.eddn_listen && live_run, settings.accounts.eddn_direct_fallback, settings.accounts.eddn_catch_up, rt.handle());
        let sync = if live_run { crate::sync::SyncService::start(&core, &settings.accounts, &data_dir, rt.handle()) } else { crate::sync::SyncService::disabled() };
        let shots = if live_run { crate::screenshots::ScreenshotService::start(&core, &settings.screenshots, &cc.egui_ctx) } else { crate::screenshots::ScreenshotService::disabled() };
        let mut mining_ui = pages::mining::MiningUi::new(ov.tab.as_deref(), shot.is_some());
        let moved = hotspots_moved(&settings.market, page, start_page.is_some() || ov.tab.is_some());
        let page = if moved { Page::Mining } else { page };
        if moved {
            mining_ui.tab = pages::mining::Tab::Hotspots;
        }
        let mut market_ui = pages::market::MarketUi::new(settings.market.clone());
        // `--tab hotspots`: Mining › Ring hotspots searches on the first frame.
        market_ui.hotspots_autorun = shot.is_some() && ov.tab.as_deref() == Some("hotspots");
        if let Some(t) = ov.tab.as_deref().and_then(pages::market::Tab::from_name) {
            market_ui.tab = t;
            // Trade routes search, the Station tab opens this system's markets side by side, `browse` opens Find
            // commodity's whole list and `pick` picks its first row.
            market_ui.autorun = shot.is_some() && matches!(t, pages::market::Tab::Routes | pages::market::Tab::Docked);
            market_ui.browse = shot.is_some() && ov.tab.as_deref().is_some_and(|n| n.eq_ignore_ascii_case("browse"));
            market_ui.pick_first = shot.is_some() && ov.tab.as_deref().is_some_and(|n| n.eq_ignore_ascii_case("pick"));
            market_ui.shot_station(ov.tab.as_deref().filter(|_| shot.is_some()).unwrap_or(""));
        }
        let map = pages::galaxy_map::MapUi::new(ov.tab.as_deref() == Some("galaxy"));
        pages::stats::open_tab(&cc.egui_ctx, ov.tab.as_deref());
        pages::bgs::open_tab(&cc.egui_ctx, ov.tab.as_deref(), &mut settings.bgs);
        pages::carrier::open_tab(&cc.egui_ctx, ov.tab.as_deref());
        // `--tab more`: the page's tabs, compact, with their More menu open.
        if shot.is_some() && ov.tab.as_deref() == Some("more") {
            widgets::open_more_menu(&cc.egui_ctx);
        }
        let speaker = Speaker::start();
        #[cfg(voice_commands)]
        let recognition = crate::recognition::Recognition::start(data_dir.clone(), cc.egui_ctx.clone());
        #[cfg(voice_commands)]
        recognition.update_profile(&settings.recognition.commands);
        #[cfg(voice_commands)]
        recognition.configure(settings.recognition.enabled && live_run, &settings.recognition.microphone);
        #[cfg(all(voice_commands, target_os = "linux"))]
        recognition.configure_hotkeys(settings.recognition.wayland_hotkey_backend, settings.recognition.portal_restore_token.clone());
        speaker.set_rate(settings.tts_rate);
        speaker.set_volume(settings.tts_volume);
        speaker.set_voice(&settings.tts_voice);
        speaker.set_engine(settings.tts_engine);
        // Screenshot runs never open it: nothing may pop up over the game.
        let overlay = crate::overlay::window::Overlay::new(ov.overlay_see_through, shot.is_none(), !ov.no_layer_shell, ov.xwayland_overlay, ov.overlay_demo.as_deref().and_then(crate::overlay::demo));
        if let Some(name) = ov.overlay_demo.as_deref()
            && crate::overlay::demo(name).is_none()
        {
            tracing::warn!("--overlay {name}: no such moment (one of {})", crate::overlay::DEMOS.join(", "));
        }
        let agents_spansh = nexus_spansh::Spansh::builder().max_concurrent_requests(1).build().unwrap_or_else(|_| nexus_spansh::Spansh::new());
        let mut mcp = crate::mcp::McpService::default();
        // Screenshot runs never answer agents.
        mcp.apply(settings.ai.agents && shot.is_none(), || agent_tools(&core, market.db.clone(), rt.handle(), &agents_spansh), rt.handle());
        // `--demo` screenshots fill the alert history, and `--tab bell` opens it, so its design can be checked (not
        // "alerts": Market has a tab of that name).
        let demo = ov.demo && shot.is_some();
        let shot_tab = ov.tab.clone().filter(|_| shot.is_some());
        let kit = pages::kit::KitUi::new(ov.tab.as_deref());
        let mut alert_history = crate::alert_history::AlertHistory::default();
        if demo {
            // As if Elite Nexus had been running for an hour.
            alert_history = crate::alert_history::AlertHistory::since(nexus_journal::Timestamp(nexus_journal::Timestamp::now().0 - 3600));
            for a in demo_alerts() {
                alert_history.push(&a);
            }
            if ov.tab.as_deref() == Some("bell") {
                alert_history.toggle();
            }
        }
        // Test runs never check for updates; `--tab update` and its siblings show the update's states.
        let update = crate::update::Updater::new(live_run, &mut settings.updates, ov.updated_from.clone(), &data_dir, rt.handle().clone(), shot_tab.as_deref());
        // A copy started by an update, or after the last one lost its graphics device: the same sitting, no support card.
        let restarted = ov.updated_from.is_some() || ov.gpu_reset;
        let support = crate::support::at_start(live_run, restarted, shot_tab.as_deref(), &data_dir, &cc.egui_ctx, rt.handle());
        // `--tab header-roomy`: the Roomy header for a screenshot, never saved.
        let header_shot = shot.as_ref().and(ov.tab.as_deref()).filter(|t| *t == "header-roomy").map(|_| crate::settings::HeaderSize::Roomy);
        let data_dir_for_compass = data_dir.clone();
        // `--tab surface`'s sample plan only in a screenshot run, which never saves it.
        let surface_tab = ov.tab.clone().filter(|_| shot.is_some());
        let mut nav = pages::navigation::NavUi::new(ov.tab.as_deref());
        if live_run {
            nav.load_saved(&data_dir);
        }
        NexusApp {
            core,
            settings,
            notices,
            settings_read_only,
            cap_action: None,
            sidebar_shot,
            header_shot,
            data_dir,
            page,
            // `--demo` screenshots show one banner so its design can be checked.
            toasts: if demo {
                vec![Toast {
                    alert: Alert::new(nexus_journal::Timestamp::now(), nexus_model::AlertKind::Exploration, Priority::High, "Earth-like world").about(nexus_model::Topic::NotableWorld)
                        .detail("Brestla A 1 · 3.2 M Cr if mapped, first discovery"),
                    born: Instant::now().checked_sub(Duration::from_secs(1)).unwrap_or_else(Instant::now),
                }]
            } else {
                Vec::new()
            },
            alert_history,
            speaker,
            #[cfg(voice_commands)]
            recognition,
            #[cfg(voice_commands)]
            speech_match: Default::default(),
            applied_scale: 0.0,
            // The version that ran last (and a waiting update) is saved soon, so a crash doesn't announce an update twice.
            settings_dirty: live_run.then(Instant::now),
            explo: pages::exploration::ExplorationUi::new(ov.tab.as_deref(), shot.is_some()),
            exo: pages::exobio::ExobioUi::new(ov.tab.as_deref(), shot.is_some()),
            mining_ui,
            fleet: pages::fleet::FleetUi::new(ov.tab.as_deref(), shot.is_some()),
            eng: pages::engineering::EngineeringUi::new(ov.tab.as_deref()),
            missions: pages::missions::MissionsUi::default(),
            combat: pages::combat::CombatUi::new(ov.tab.as_deref()),
            log: pages::logbook::LogbookUi::new(ov.tab.as_deref()),
            map,
            binds: Default::default(),
            hud: pages::hud::HudUi::new(ov.tab.as_deref()),
            // The `display` screenshot run shows Settings' Display card (Hide explanations, Show closed texts again).
            settings_ui: pages::settings::SettingsUi::new(shot_tab.as_deref()),
            nav,
            tray: crate::tray::Tray::new(),
            rt,
            spansh: nexus_spansh::Spansh::new(),
            accounts: Default::default(),
            sync,
            shots,
            market,
            market_ui,
            faction_watch,
            colo: Default::default(),
            cg: pages::community_goals::CgUi::new(ov.tab.as_deref(), shot.is_some()),
            assistant: if ov.demo && shot.is_some() { crate::assistant::AssistantService::demo() } else { Default::default() },
            ask_ui: pages::ask::AskUi::new(ov.demo && shot.is_some(), shot.is_some() && ov.tab.as_deref() == Some("tools")),
            ai_routes: Default::default(),
            mcp,
            agents_spansh,
            overrides: ov,
            shot,
            last_jump_count: None,
            flight: Default::default(),
            // Test runs read journals nobody is writing: whether the game runs here says nothing about them.
            game_process: crate::game_process::GameProcess::start(live_run),
            game_seen_here: false,
            own_journals,
            clipboard: None,
            overlay,
            xsoverlay: Default::default(),
            dimmer_check: Some(crate::jobs::Job::spawn(&cc.egui_ctx, crate::notices::old_dimmer_installed)),
            frame_started: None,
            // The first frames load fonts and textures: nothing is logged in the first 10 seconds.
            slow_frame_logged: Some(Instant::now()),
            window_seen,
            deposits_rev: (String::new(), 0, 0),
            support,
            kit,
            // `--demo` screenshots show the trend line as after ten minutes; a run starts it afresh.
            // With `--tab eddn-quiet`, as a stream that fell silent a few minutes ago.
            eddn_trend: match (demo, shot_tab.as_deref() == Some("eddn-quiet")) {
                (true, false) => [61.0, 66.0, 63.0, 72.0, 69.0, 70.0, 66.0, 78.0, 74.0, 81.0, 77.0, 84.0].into(),
                (true, true) => [61.0, 66.0, 63.0, 72.0, 69.0, 70.0, 66.0, 31.0, 0.0, 0.0, 0.0, 0.0].into(),
                _ => VecDeque::new(),
            },
            eddn_sampled: demo.then(Instant::now),
            eddn_quiet: Default::default(),
            update,
            texts_seen: 0,
            // Test runs read the places kept, and never write them.
            compass: {
                let mut run = crate::compass::CompassRun::load(&data_dir_for_compass, live_run);
                pages::surface::seed(&mut run, surface_tab.as_deref());
                run
            },
            surface: pages::surface::SurfaceUi::new(surface_tab.as_deref()),
            switcher: crate::cmdr_switch::Switcher::new(cmdr_tab.as_deref()),
            last_area_prune: Instant::now(),
            cg_ending_at: None,
            last_bobble_loc: None,
            last_flak_celebration: None,
        }
    }

    /// Once a frame, before anything reads whose pages to show: the switcher's own step, and when the commander shown
    /// changes, the pages let go of what they kept for the one before.
    fn switch_tick(&mut self) {
        let two_games = self.core.status.read().other_game;
        let (changed, key) = {
            let model = self.core.model.read();
            let changed = self.switcher.tick(&model, two_games);
            (changed, self.switcher.key(&model).cloned())
        };
        // The route on Navigation is the shown commander's (the first one found takes what's there).
        self.nav.switch_commander(key.as_deref());
        if changed {
            self.log.forget_commander();
            self.fleet.forget_commander();
            self.explo.forget_commander();
            self.exo.forget_commander();
            self.map.forget_commander();
            self.colo = Default::default();
            self.cg.forget_commander();
        }
    }

    /// Takes the EDDN feed's rate for the toolbar's trend line every `EDDN_SAMPLE`; with the feed off, the line goes.
    fn sample_eddn(&mut self) {
        let Some((state, per_min)) = self.market.feed_state() else {
            self.eddn_trend.clear();
            self.eddn_sampled = None;
            return;
        };
        if matches!(state, FeedState::CatchingUp) {
            return;
        }
        if self.eddn_sampled.is_some_and(|t| t.elapsed() < EDDN_SAMPLE) {
            return;
        }
        self.eddn_sampled = Some(Instant::now());
        if self.eddn_trend.len() == EDDN_SAMPLES {
            self.eddn_trend.pop_front();
        }
        self.eddn_trend.push_back(per_min as f64);
    }

    /// Keeps the deposits the Rhino refined at and the locations of Rhinos dropped from a hover: both come from
    /// Status.json, so only a live run has them.
    fn remember_deposits(&mut self) {
        let model = self.core.model.read();
        let Some(gs) = model.active() else { return };
        // By the model's key: a commander's Legacy profile has their FID too.
        let rev = (model.active.clone().unwrap_or_default(), gs.mining.spots_rev, gs.mining.drops_rev);
        if self.deposits_rev == rev {
            return;
        }
        self.deposits_rev = rev;
        if pages::mining::remember(gs, &mut self.settings.mining) {
            self.settings_dirty = Some(Instant::now());
        }
    }

    /// After every jump, put the next route system on the clipboard (paste into the galaxy map).
    fn auto_copy_next(&mut self) {
        let next = {
            let model = self.core.model.read();
            let Some(gs) = model.active() else { return };
            // The commander in the game's route, whoever's pages are shown.
            let key = model.active.as_deref();
            // Arrivals tick off planned waypoints; a carrier route follows its carrier, wherever the commander is.
            if let Some(p) = self.nav.route_of_mut(key) {
                let carrier = p.carrier().and_then(|k| gs.carrier_of(k).system.as_deref());
                p.advance(carrier.unwrap_or(&gs.location.system));
            }
            // Counted with the setting off too, so switching it on never acts on an old jump.
            // By the model's key, not the FID: a Legacy login with fewer jumps than the live profile isn't a jump.
            let jumped = jumped(&mut self.last_jump_count, key.unwrap_or_default(), gs.history.jumps.len());
            if !(jumped && self.settings.auto_copy_next_system) {
                return;
            }
            match pages::navigation::active_route(gs, self.nav.route_of(key)).first() {
                Some(w) => w.system.clone(),
                None => return,
            }
        };
        if self.clipboard.is_none() {
            self.clipboard = arboard::Clipboard::new().ok();
        }
        if let Some(cb) = self.clipboard.as_mut() {
            match cb.set_text(next.clone()) {
                Ok(()) => {
                    // The route's Next says "copied" while this is still next.
                    self.nav.copied = Some(next.clone());
                    self.notify(Alert::new(nexus_journal::Timestamp::now(), nexus_model::AlertKind::Navigation, Priority::Low, format!("Next: {next}")).about(nexus_model::Topic::NextCopied).detail("Copied to clipboard"));
                }
                Err(e) => {
                    // A clipboard that failed (its X server restarted, say) is made afresh at the next jump.
                    tracing::warn!("clipboard: {e}");
                    self.clipboard = None;
                }
            }
        }
    }

    /// Shows an alert as a banner and keeps it in the alert history; a repeat within 20 seconds is left out of both.
    fn notify(&mut self, a: Alert) {
        if !self.alert_history.push(&a) {
            return;
        }
        self.toast(a);
    }

    /// Shows an alert already kept in the history as a banner.
    fn toast(&mut self, a: Alert) {
        self.toasts.push(Toast { alert: a, born: Instant::now() });
        if self.toasts.len() > 5 {
            self.toasts.remove(0);
        }
    }

    /// A run that follows the game: not a test run, which reads journals nobody is writing (`--journal-dir`, a replay,
    /// screenshots).
    fn live_run(&self) -> bool {
        self.overrides.journal_dir.is_none() && self.shot.is_none()
    }

    /// A crash writes no `Shutdown`, so the journal alone would have the game running forever: whether it still runs
    /// comes from its process on this computer, or from a journal quiet since Elite Nexus started (`game_process::gone`).
    /// The verdict goes into the model, where pages, the overlay and Ask's tools read it. Never in a test run.
    fn watch_game(&mut self) {
        let watch = if self.live_run() {
            let process = self.game_process.running();
            self.game_seen_here |= process == Some(true);
            // Read and let go before the model is locked: the core thread takes the two the other way round.
            let live_lines = self.core.status.read().live_events > 0;
            Some(crate::game_process::Watch { process, seen_here: self.game_seen_here, absence_final: cfg!(windows) && self.own_journals, live_lines })
        } else {
            None
        };
        let now = nexus_journal::Timestamp::now();
        let gone = {
            let model = self.core.model.read();
            let Some(gs) = model.active() else { return };
            let gone = watch.and_then(|w| crate::game_process::gone(gs, w, now));
            if gone == gs.game_gone {
                return;
            }
            gone
        };
        if let Some(gs) = self.core.model.write().active_mut() {
            gs.game_gone = gone;
        }
    }

    /// Whether Elite Dangerous is currently running, for gating Wayland voice hotkeys.
    #[cfg(all(voice_commands, target_os = "linux"))]
    fn hotkey_game_running(&self) -> bool {
        let process = self.game_process.running();
        if process == Some(true) {
            return true;
        }
        if process == Some(false) && self.game_seen_here {
            return false;
        }
        // Read and let go before the model is locked: the core thread takes the two the other way round.
        let (phase_live, last_live, live_events) = {
            let status = self.core.status.read();
            (matches!(status.phase, Phase::Live), status.last_live, status.live_events)
        };
        let live = game_live(phase_live, last_live, self.core.model.read().active());
        match process {
            Some(false) => live_events > 0 && live,
            _ => live,
        }
    }

    /// Follow my flight: when what the commander is doing changes, open the page that fits (`follow::Follower`). Only
    /// moves between Navigation, Exploration and Exobiology. The snapshot is kept even with the setting off, so
    /// switching it on never acts on an old transition, and the history read at start never switches.
    fn follow_flight(&mut self) {
        let target = {
            let model = self.core.model.read();
            let Some(gs) = model.active() else { return };
            self.flight.step(gs, f64::from(self.settings.auto_page_altitude_km) * 1000.0, self.settings.high_value_threshold)
        };
        let Some(target) = target else { return };
        // Another commander's pages are shown: the flight is the one in the game's, so no page is opened on it.
        let following = matches!(self.page, Page::Navigation | Page::Exploration | Page::Exobiology) && !self.switcher.other(&self.core.model.read());
        if self.settings.auto_page && following && self.page != target && self.shot.is_none() && matches!(self.core.status.read().phase, Phase::Live) {
            self.page = target;
            // The page's live view, not a planner or another system left open there.
            match target {
                Page::Exploration => {
                    self.explo.tab = pages::exploration::Tab::Current;
                    self.explo.system = None;
                }
                Page::Exobiology => self.exo.tab = pages::exobio::Tab::ThisSystem,
                _ => {}
            }
        }
    }

    fn screenshot_tick(&mut self, ctx: &egui::Context) {
        let Some(job) = self.shot.as_mut() else { return };
        job.frames += 1;
        // Once the journals are read, or couldn't be (to check the journal problem screen).
        let ready = matches!(self.core.status.read().phase, Phase::Live | Phase::Error(_));
        if ready && !job.requested && job.frames > 40 && job.started.elapsed() >= job.delay {
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(Default::default()));
            job.requested = true;
        }
        let img = ctx.input(|i| {
            i.events.iter().find_map(|e| match e {
                egui::Event::Screenshot { image, .. } => Some(image.clone()),
                _ => None,
            })
        });
        if let Some(img) = img {
            save_png(&job.path, &img);
            // The last frame drawn, as the PNG shows it.
            let window = ctx.content_rect();
            let meta = serde_json::json!({
                "page": format!("{:?}", self.page),
                "tab": self.overrides.tab,
                "window": [window.width(), window.height()],
                "zoom": ctx.zoom_factor(),
                "pixels_per_point": ctx.pixels_per_point(),
                "compact": widgets::compact(ctx),
                "header": format!("{:?}", self.header_shot.unwrap_or(self.settings.header)),
                "sidebar": format!("{:?}", self.sidebar_shot.map_or(self.settings.sidebar, |s| s.0)),
                "sidebar_wide": self.sidebar_shot.map_or(self.settings.sidebar, |s| s.0).full(window.width()),
            });
            crate::layout_dump::write(&job.path, meta);
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        ctx.request_repaint();
    }

    fn drain_alerts(&mut self, ctx: &egui::Context) {
        // The scan alerts count from Settings › Exploration › High-value body.
        self.core.high_value.store(self.settings.high_value_threshold, std::sync::atomic::Ordering::Relaxed);
        // Journal alerts first, then price alerts from the market watcher.
        for key in self.core.sounds.try_iter() {
            if self.live_run() && !self.overrides.mute {
                self.settings.flight_sounds.trigger(key);
            }
        }
        let mut incoming: Vec<Alert> = self.core.alerts.try_iter().collect();
        incoming.extend(self.market.alerts.try_iter());
        // The EDDN stream going silent and coming back: once each per silence. Never in a screenshot run.
        if self.shot.is_none() {
            let now_ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
            incoming.extend(self.eddn_quiet.step(self.market.feed_state().map(|f| f.0), self.market.feed_last_frame(), now_ms));
        }
        // A community goal ending within the hour with what it counts aboard: once a goal, live runs only, and only once
        // the journals are read up to now (mid-replay the hold may still hold what later lines sold). Checked at most
        // once a second or when new events arrive, rather than on every scroll frame.
        if self.live_run() && matches!(self.core.status.read().phase, Phase::Live) {
            let model = self.core.model.read();
            let ev = model.active().map_or(0, |gs| gs.events_applied);
            if self.cg_ending_at.is_none_or(|(last_ev, at)| last_ev != ev || at.elapsed() >= Duration::from_secs(1)) {
                self.cg_ending_at = Some((ev, Instant::now()));
                incoming.extend(self.cg.ending(&model, &self.settings.community_goals));
            }
        }
        for a in incoming {
            // Optional speech only. Keep routine manoeuvres out of the overlay and history.
            if matches!(a.topic, nexus_model::Topic::DockingStatus | nexus_model::Topic::LandingStatus | nexus_model::Topic::CruiseStatus) {
                if !self.overrides.mute && self.settings.speaks(&a) && let Some(words) = a.speech {
                    self.speaker.say_line(words, false);
                }
                continue;
            }
            // A repeat within 20 seconds is left out of everything: not spoken, nor opening the island, again.
            if !self.alert_history.push(&a) {
                continue;
            }
            if !self.overrides.mute && self.settings.speaks(&a)
                && let Some(s) = &a.speech {
                    // A critical line is spoken however long it waits behind others; the rest only while still fresh.
                    self.speaker.say_line(s.clone(), a.priority == Priority::Critical);
                }
            self.overlay.alert(&a);
            if self.settings.overlay.xsoverlay && self.shot.is_none() {
                self.xsoverlay.send(&a);
            }
            if self.live_run()
                && self.christmas_on()
                && a.priority == Priority::High
                && matches!(a.kind, nexus_model::AlertKind::Exploration | nexus_model::AlertKind::Missions)
                && self.last_flak_celebration.is_none_or(|t| t.elapsed() >= Duration::from_secs(60))
            {
                self.last_flak_celebration = Some(Instant::now());
                crate::christmas::launch_festive_flak(ctx);
            }
            self.toast(a);
        }
    }

    fn christmas_on(&self) -> bool {
        crate::christmas::active(self.settings.christmas_effects, self.shot.is_some(), self.overrides.tab.as_deref())
    }

    fn christmas_controls(&self) -> bool {
        crate::christmas::show_controls(self.settings.christmas_effects, self.shot.is_some(), self.overrides.tab.as_deref())
    }

    /// The sidebar as docs/DESIGN.md draws it: the app at the top, the pages in their groups, the commander at the foot.
    /// `wide` shows labels; narrow windows get an icon rail.
    fn sidebar(&mut self, ui: &mut Ui, wide: bool) {
        let panel = ui.max_rect();
        ui.painter().rect_filled(panel, corner::SIDEBAR, pal::SIDEBAR);
        let inner = panel.shrink2(Vec2::new(12.0, 18.0));
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(Layout::top_down(Align::Min)));
        let ui = &mut ui;
        let (beside, xmas_toggled) = sidebar_app(ui, wide, self.christmas_on(), self.christmas_controls());
        if xmas_toggled {
            self.settings.christmas_effects = !self.settings.christmas_effects;
            self.settings_dirty = Some(Instant::now());
        }
        // A newer version, beside the version under the app's name, so the pages keep their room (a line of its own when
        // it doesn't fit there; on the rail its icon alone); a click brings its banner back (update.rs).
        self.update.sidebar_line(ui, &self.settings.updates, if wide { Some(SIDEBAR_NAME_X) } else { None }, beside);
        // The status first and let go: the core thread locks the model, then the status.
        let (phase_live, last_live) = {
            let status = self.core.status.read();
            (matches!(status.phase, Phase::Live), status.last_live)
        };
        let model = self.core.model.read();
        let gs = self.switcher.shown(&model);
        // The pages fill the room above the commander, closer together in a short window, and scroll only if even
        // that isn't enough.
        let room = (ui.available_height() - if gs.is_some() { SIDEBAR_FOOT } else { 0.0 }).max(80.0);
        let fit = NavFit::new(room, wide);
        let pages_list = egui::ScrollArea::vertical().id_salt("nav").max_height(room).auto_shrink([false, true]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            for (i, (group, items)) in Page::GROUPS.iter().enumerate() {
                if wide {
                    // Painted, not a `horizontal` row (rows are at least a button tall).
                    let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), fit.label_top + role::LABEL.line + 6.0), Sense::hover());
                    ui.painter().text(r.left_top() + Vec2::new(10.0, fit.label_top), Align2::LEFT_TOP, *group, role::LABEL.font(), role::LABEL.color);
                } else if i > 0 {
                    let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), fit.group_gap), Sense::hover());
                    ui.painter().hline(r.x_range().shrink(12.0), r.center().y, Stroke::new(1.0, pal::SEPARATOR));
                }
                for p in *items {
                    if nav_item(ui, *p, self.page == *p, wide, fit.item_h) {
                        self.page = *p;
                    }
                }
            }
        });
        // Pages past the list's end (a short window): its foot fades, with an arrow that scrolls the rest into view.
        nav_more_cue(ui, &pages_list);
        if let Some(gs) = gs {
            let foot = Rect::from_min_max(egui::pos2(inner.left(), inner.bottom() - SIDEBAR_FOOT), inner.max);
            // In the game: the commander the journal follows, never one only looked at.
            let live = game_live(phase_live, last_live, model.active());
            let other = self.switcher.other(&model);
            let list = crate::cmdr_switch::entries(&model, live);
            // With one commander, the foot opens the Dashboard as it always did; with more, the list.
            let count = if list.len() > 1 { list.len() } else { 0 };
            let resp = commander_foot(ui, foot, gs, live && !other, wide, (count, &crate::cmdr_switch::holds(&model)), other);
            if count == 0 {
                if resp.clicked() {
                    self.page = Page::Dashboard;
                }
                return;
            }
            if resp.clicked() {
                self.switcher.open = !self.switcher.open;
            }
            let shown = self.switcher.key(&model).cloned();
            let mut open = self.switcher.open;
            let choice = crate::cmdr_switch::popup(&resp, &mut open, wide, &list, shown.as_ref());
            self.switcher.open = open;
            match choice {
                Some(crate::cmdr_switch::Choice::Pick(k)) => self.switcher.pick(&model, k),
                Some(crate::cmdr_switch::Choice::Dashboard) => self.page = Page::Dashboard,
                None => {}
            }
        }
    }

    /// The line under Settings' title: it can't promise saving when the settings file couldn't be read.
    fn settings_about(&self) -> &'static str {
        if self.settings_read_only { "Changes aren't saved this run, so your settings file stays as it was" } else { page_about(Page::Settings) }
    }

    /// The page's title's tooltip: what the page is. Settings that can't save says so beside its title instead, and its
    /// tooltip doesn't contradict it.
    fn page_tip(&self) -> &'static str {
        if self.page == Page::Settings && self.settings_read_only { "" } else { page_about(self.page) }
    }

    /// Reads the model, EDDN feed and uplink queues once per header render so `toolbar_items` can measure `widest` and
    /// fall back through `short` levels without relocking up to four times a frame.
    fn toolbar_snap(&self, status: &crate::core::CoreStatus) -> ToolbarSnap {
        let model = self.core.model.read();
        let credits = self.switcher.shown(&model).map(|gs| gs.cmdr.credits);
        let live_state = match &status.phase {
            Phase::Live => {
                if game_live(true, status.last_live, model.active()) { ("Live", pal::GOOD) } else { ("Offline", pal::GRAY) }
            }
            Phase::Loading { .. } | Phase::Starting => ("Loading", pal::WARN),
            Phase::Error(_) => ("Error", pal::BAD),
        };
        drop(model);
        let forced = self.shot.as_ref().and(self.overrides.tab.as_deref()).filter(|t| t.starts_with("eddn-"));
        let feed = match forced {
            Some("eddn-quiet") => {
                let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
                Some((FeedState::Quiet { since_unix_ms: now - 14 * 60_000, heard: true }, 0))
            }
            Some("eddn-live") => Some((FeedState::Live, 512)),
            Some("eddn-catching-up") => Some((FeedState::CatchingUp, 0)),
            Some("eddn-connecting") => Some((FeedState::Connecting { again: false }, 0)),
            Some("eddn-off") => None,
            _ => self.market.feed_state(),
        };
        let feed = feed.map(|(state, per_min)| {
            let per_min = if self.overrides.demo && self.shot.is_some() && forced.is_none() { self.eddn_trend.back().map_or(per_min, |v| *v as u64) } else { per_min };
            (state, per_min)
        });
        let uplink = self.sync.any_enabled().then(|| {
            let st = self.sync.status();
            let all = [&st.eddn, &st.edsm, &st.inara, &st.edastro];
            let sent: u64 = all.iter().map(|x| x.sent).sum();
            let queued: usize = all.iter().map(|x| x.queued).sum();
            let trouble = all.iter().any(|x| x.paused.is_some() || (x.last_error.is_some() && x.last_success.is_none()));
            (sent, queued, trouble)
        });
        ToolbarSnap { credits, feed, uplink, uploads: self.settings.accounts.uploads(), live_state }
    }

    /// The toolbar capsule's items, left to right: credits, the EDDN feed, uploads sent this session, their pause, the
    /// live state. `short` 1 gives the credits in short and leaves out the feed's trend line; 2 also the feed's name,
    /// the uploads still queued and what the pause is for (their tooltips still say). `widest`: the items as wide as
    /// they can grow with the current settings, for [`capsule_room`] (see there); `short` is then 0.
    fn toolbar_items(&self, snap: &ToolbarSnap, short: u8, widest: bool) -> Vec<CapItem> {
        let mut items = Vec::new();
        if let Some(credits) = snap.credits {
            let cr = if widest { widest_count(credits, 99_999_999_999) } else { credits };
            let figure = if short > 0 { nexus_data::names::compact_credits(cr) } else { nexus_data::names::group_digits(cr) };
            items.push(CapItem::new(&[(&figure, CAP_FIGURE.with_color(pal::GOLD)), (" Cr", CAP_UNIT.with_color(pal::GOLD.gamma_multiply(0.85)))]).tip("Credit balance"));
        }
        if let Some((state, per_min)) = snap.feed {
            let item = if widest { widest_feed_item() } else { feed_item(state, per_min, &self.eddn_trend, short) };
            items.push(item);
        }
        if let Some((sent, queued, trouble)) = snap.uplink {
            let (sent, queued) = if widest { (widest_count(i64::try_from(sent).unwrap_or(i64::MAX), 99_999) as u64, queued.max(999)) } else { (sent, queued) };
            let trouble = widest || trouble;
            let sent = nexus_data::names::group_digits(i64::try_from(sent).unwrap_or(i64::MAX));
            let waiting = format!(" · {queued} queued");
            let mut parts = vec![("Sent ", CAP_DIM), (sent.as_str(), CAP_FIGURE)];
            if queued > 0 && short < 2 {
                parts.push((waiting.as_str(), CAP_DIM));
            }
            let mut item = CapItem::new(&parts);
            let mut tip = "Uploads sent this session (EDDN / EDSM / Inara / EDAstro).".to_string();
            if trouble {
                item = item.dot(pal::WARN);
                tip += " A service is paused or turning uploads down.";
            }
            items.push(item.action(CapAction::Accounts).tip(tip + " Click for details."));
        }
        // One button pauses or resumes every upload that's on; Accounts & sync has a switch for each.
        if !snap.uploads.is_empty() {
            let names: Vec<&str> = snap.uploads.iter().map(|u| u.0).collect();
            let paused: Vec<&str> = snap.uploads.iter().filter(|u| u.1).map(|u| u.0).collect();
            let what = if short > 1 {
                ""
            } else if let [(one, _)] = snap.uploads.as_slice() {
                *one
            } else {
                "uploads"
            };
            let item = if paused.is_empty() {
                let mut tip = format!("Stop sharing with {}, e.g. to keep where you are to yourself. What happens while paused is dropped, not sent later.", crate::settings::and_list(&names));
                if names.contains(&"EDDN") {
                    tip += " Prices go to EDDN only when you undock, so pausing while docked keeps a market you just found to yourself.";
                }
                CapItem::new(&[(&format!("{} ", icon::PAUSE), CAP_DIM), (format!("Pause {what}").trim_end(), CAP_TEXT)]).tip(tip)
            } else {
                let tip = format!("Paused: {}. What happens meanwhile is dropped, not sent later. Click to share again.", crate::settings::and_list(&paused));
                CapItem::new(&[(&format!("{} ", icon::PLAY), CAP_DIM.with_color(pal::WARN)), (format!("Resume {what}").trim_end(), CAP_TEXT)]).tip(tip)
            };
            items.push(item.action(CapAction::TogglePause));
        }
        let (label, col) = snap.live_state;
        let tip = if label == "Live" { "The game is running; the journal is followed live." } else { "Waiting for the game." };
        items.push(CapItem::new(&[(label, CAP_TEXT)]).dot(col).tip(tip));
        items
    }

    /// The page's header bar as docs/DESIGN.md draws it (Page anatomy): one panel in the sidebar's material, its top
    /// level with the sidebar's, as wide as the cards under it. Row 1: the title, the line with the commander's own
    /// figures beside it (`line`; one that only says what the page is, `about`, is in the title's tooltip), and at the
    /// right the toolbar capsule and the round buttons (the overlay, its lock, the alert history). The page's own tabs
    /// (`tabs`) are pills on row 1 after a hairline when everything fits there at its natural width
    /// ([`widgets::bar_one_row`]), otherwise on a second row; roomy they wrap there, compact
    /// ([`widgets::compact`]) the ones that don't fit go under More. The tab clicked goes to the page's
    /// `widgets::page_tabs` this frame. The bar's height comes from the tabs' labels, known before the page draws, so it
    /// is right in the frame a page or tab changes.
    fn page_header(&mut self, ui: &mut Ui, title: &str, line: &str, about: &str, tabs: Option<widgets::BarTabs>) {
        if self.header() == crate::settings::HeaderSize::Roomy {
            self.roomy_header(ui, title, line, about, tabs);
            return;
        }
        let status = self.core.status.read().clone();
        let ctx = ui.ctx().clone();
        let compact = widgets::compact(&ctx);
        let (line, tip) = title_line(line, about);
        let m = BarMetrics::new(compact);
        let bar_w = (ui.available_width() - widgets::GUTTER).max(0.0);
        let width = |text: &str, look: Role| ui.painter().layout_job(LayoutJob::single_section(text.to_owned(), look.format())).size().x;
        let title_w = width(title, role::HEADING);
        // The figures line counts as `BAR_LINE_ROOM` in the choice of rows, whatever it says now (Exploration's changes
        // when data is sold), and is drawn in the room it gets, ending in an ellipsis when longer. Whether there is one
        // depends on the page only, for every page with tabs.
        let line_room = if line.is_empty() { 0.0 } else { BAR_LINE_GAP + BAR_LINE_ROOM };
        let line_w = if line.is_empty() { 0.0 } else { BAR_LINE_GAP + width(line, role::SECONDARY).min(BAR_LINE_ROOM) };
        let tabs_w = tabs.as_ref().map_or(0.0, |t| widgets::bar_tabs_width(ui, &t.labels));
        let buttons = (if self.settings.overlay.enabled { 3.0 } else { 2.0 }) + if self.christmas_controls() { 1.0 } else { 0.0 };
        let buttons_w = buttons * CAP_H + (buttons - 1.0) * space::S8;
        // The capsule at its widest for the current settings, not as it is now: the feed connecting and then showing its
        // rate, or the credits gaining a digit, must not move the page under the bar.
        let snap = self.toolbar_snap(&status);
        let cap_w = capsule_room(ui, self.toolbar_items(&snap, 0, true));
        let tabs_need = if tabs.is_some() { BAR_SEP_BEFORE + 1.0 + BAR_SEP_AFTER + tabs_w } else { 0.0 };
        let need = bar_need(title_w, line_room, tabs_need, cap_w, buttons_w);
        // One row or two: remembered per page, so a window dragged across the edge, or a figure that grows by a digit,
        // doesn't make the bar flap.
        let key = egui::Id::new(("header-bar-one-row", title));
        let one_row = match &tabs {
            None => true,
            Some(_) => {
                let was = ctx.data(|d| d.get_temp::<bool>(key));
                let one = widgets::bar_one_row(need, bar_w, was);
                ctx.data_mut(|d| d.insert_temp(key, one));
                one
            }
        };
        let tabs_left = BAR_TABS_LEFT;
        let row2_w = bar_w - tabs_left - BAR_PAD_R;
        let lines = match &tabs {
            Some(t) if !one_row => widgets::bar_tab_lines(ui, &t.labels, row2_w, compact) as f32,
            _ => 0.0,
        };
        let row2_h = if lines > 0.0 { BAR_ROW_GAP + lines * widgets::BAR_TAB_H + (lines - 1.0) * widgets::BAR_TAB_ROW_GAP } else { 0.0 };
        let (bar, _) = ui.allocate_exact_size(Vec2::new(bar_w, 2.0 * m.pad_y + BAR_ROW_H + row2_h), Sense::hover());
        ui.painter().rect_filled(bar, corner::SIDEBAR, pal::SIDEBAR);
        if self.christmas_on() {
            let anim = self.shot.is_none() && ctx.input(|i| i.focused);
            crate::christmas::paint_header_lights(ui, bar, anim, self.shot.as_ref().map(|_| 3.7));
        }
        crate::layout_dump::mark(ui, "header", bar);
        ctx.data_mut(|d| d.insert_temp(egui::Id::new("header-bar-bottom"), bar.bottom()));
        let row1 = Rect::from_min_size(bar.min + Vec2::new(BAR_PAD_L, m.pad_y), Vec2::new(bar_w - BAR_PAD_L - BAR_PAD_R, BAR_ROW_H));
        let action;
        let mut right = ui.new_child(egui::UiBuilder::new().max_rect(row1).layout(Layout::right_to_left(Align::Center)));
        {
            let ui = &mut right;
            ui.spacing_mut().item_spacing.x = space::S8;
            self.toolbar_buttons(ui);
            // The capsule as long as the room beside the title lets it be: shorter credits to keep the line beside the
            // title whole, and shorter still to keep the title whole. On one row everything fits at its natural width.
            let beside_one = title_w + line_w + if one_row { tabs_need } else { 0.0 };
            let fits = |items: &[CapItem], beside: f32| capsule_width(ui, items) <= ui.available_width() - beside - space::S16;
            let mut items = self.toolbar_items(&snap, 0, false);
            if !fits(&items, beside_one) {
                items = self.toolbar_items(&snap, 1, false);
            }
            if !fits(&items, title_w) {
                items = self.toolbar_items(&snap, 2, false);
            }
            action = toolbar_capsule(ui, &items);
        }
        // The title, the line beside it and, on one row, the tabs after a hairline, in the room the capsule leaves.
        let room = Rect::from_min_max(row1.min, egui::pos2((right.min_rect().left() - space::S16).max(row1.left()), row1.bottom()));
        let mut left = ui.new_child(egui::UiBuilder::new().max_rect(room).layout(Layout::left_to_right(Align::Center)));
        let mut tabs_rect = None;
        {
            let ui = &mut left;
            ui.spacing_mut().item_spacing.x = 0.0;
            let t = ui.add(egui::Label::new(role::HEADING.text(title)).truncate());
            if !tip.is_empty() {
                t.on_hover_text(tip);
            }
            if !line.is_empty() {
                ui.add_space(BAR_LINE_GAP);
                // Too long for its room it ends in an ellipsis; the label's own tooltip has it whole. On one row the tabs
                // keep their room after it.
                let after = if tabs.is_some() && one_row { BAR_SEP_BEFORE + 1.0 + BAR_SEP_AFTER + tabs_w } else { 0.0 };
                let max = (ui.available_width() - after).max(0.0);
                ui.allocate_ui(Vec2::new(max, BAR_ROW_H), |ui| {
                    ui.add(egui::Label::new(role::SECONDARY.text(line)).truncate());
                });
            }
            if tabs.is_some() && one_row {
                ui.add_space(BAR_SEP_BEFORE);
                let (sep, _) = ui.allocate_exact_size(Vec2::new(1.0, BAR_ROW_H), Sense::hover());
                ui.painter().vline(sep.center().x, (sep.center().y - 10.0)..=(sep.center().y + 10.0), Stroke::new(1.0, pal::SEPARATOR));
                let x = sep.right() + BAR_SEP_AFTER;
                tabs_rect = Some(Rect::from_min_size(egui::pos2(x, row1.center().y - widgets::BAR_TAB_H / 2.0), Vec2::new(tabs_w, widgets::BAR_TAB_H)));
            }
        }
        if let Some(t) = &tabs {
            let rect = tabs_rect.unwrap_or_else(|| Rect::from_min_size(egui::pos2(bar.left() + tabs_left, row1.bottom() + BAR_ROW_GAP), Vec2::new(row2_w, row2_h - BAR_ROW_GAP)));
            let clicked = widgets::bar_tab_row(ui, egui::Id::new(("header-bar-tabs", title)), rect, t, compact);
            widgets::set_bar_click(&ctx, clicked);
        }
        ui.add_space(m.gap_under - ui.spacing().item_spacing.y);
        // Done once the page has drawn ([`Self::apply_cap_action`]): opening another page here would draw its body
        // under this page's bar for a frame.
        self.cap_action = action;
    }

    /// Settings › Display › Header and tabs as it applies this frame: a screenshot's `--tab header-roomy` wins.
    fn header(&self) -> crate::settings::HeaderSize {
        self.header_shot.unwrap_or(self.settings.header)
    }

    /// The Roomy header (Settings › Display › Header and tabs; docs/DESIGN.md, Page anatomy): no panel; the title in
    /// `PAGE_TITLE` with its line under it, the toolbar capsule and the round buttons at the right, then the page's
    /// tabs as underline tabs ([`widgets::tabs`]) on as many rows as they need, never More (Roomy is never
    /// [`widgets::compact`]). The line is the commander's figures where the page has them, otherwise what the page is,
    /// unless Hide explanations is on (then that is in the title's tooltip). The title block is two lines high on every
    /// page, so a line that comes and goes moves nothing. The tabs are drawn here, in the header's flow, and the click
    /// goes to the page's `widgets::page_tabs` this frame as the bar's does; their rows follow the width alone.
    fn roomy_header(&mut self, ui: &mut Ui, title: &str, line: &str, about: &str, tabs: Option<widgets::BarTabs>) {
        let status = self.core.status.read().clone();
        let ctx = ui.ctx().clone();
        let figures = title_line(line, about).0;
        let hide = crate::texts::read(&ctx, |t| t.hide_explanations);
        let shown = if !figures.is_empty() { figures } else if hide { "" } else { about };
        let tip = if shown == about { "" } else { about };
        let w = (ui.available_width() - widgets::GUTTER).max(0.0);
        ui.add_space(NO_BAR_TOP);
        let (head, _) = ui.allocate_exact_size(Vec2::new(w, roomy_head_h()), Sense::hover());
        if self.christmas_on() {
            let anim = self.shot.is_none() && ctx.input(|i| i.focused);
            crate::christmas::paint_header_lights(ui, head.expand2(Vec2::new(0.0, 4.0)), anim, self.shot.as_ref().map(|_| 3.7));
        }
        let width = |text: &str, look: Role| ui.painter().layout_job(LayoutJob::single_section(text.to_owned(), look.format())).size().x;
        let title_w = width(title, role::PAGE_TITLE);
        let lines_w = title_w.max(width(shown, role::BODY));
        let action;
        let mut right = ui.new_child(egui::UiBuilder::new().max_rect(head).layout(Layout::right_to_left(Align::Center)));
        {
            let ui = &mut right;
            ui.spacing_mut().item_spacing.x = space::S8;
            self.toolbar_buttons(ui);
            // The capsule as long as the room beside the title lets it be: shorter credits to keep the line under the
            // title whole, and shorter still to keep the title whole.
            let fits = |items: &[CapItem], beside: f32| capsule_width(ui, items) <= ui.available_width() - beside - space::S16;
            let snap = self.toolbar_snap(&status);
            let mut items = self.toolbar_items(&snap, 0, false);
            if !fits(&items, lines_w) {
                items = self.toolbar_items(&snap, 1, false);
            }
            if !fits(&items, title_w) {
                items = self.toolbar_items(&snap, 2, false);
            }
            action = toolbar_capsule(ui, &items);
        }
        let room = Rect::from_min_max(head.min, egui::pos2((right.min_rect().left() - space::S16).max(head.left()), head.bottom()));
        let mut left = ui.new_child(egui::UiBuilder::new().max_rect(room).layout(Layout::top_down(Align::Min)));
        {
            let ui = &mut left;
            ui.spacing_mut().item_spacing.y = ROOMY_LINE_GAP;
            let t = ui.add(egui::Label::new(role::PAGE_TITLE.text(title)).truncate());
            if !tip.is_empty() {
                t.on_hover_text(tip);
            }
            if !shown.is_empty() {
                ui.add(egui::Label::new(role::BODY.with_color(pal::DIM).text(shown)).truncate());
            }
        }
        let mut bottom = head.bottom();
        ui.add_space(ROOMY_UNDER_HEAD - ui.spacing().item_spacing.y);
        if let Some(t) = &tabs {
            bottom = roomy_tabs(ui, t, w);
        }
        // For tools/dev/spacing-check.ps1, as the bar marks itself: the title block and the tabs under it.
        crate::layout_dump::mark(ui, "header", Rect::from_min_max(head.min, egui::pos2(head.left() + w, bottom)));
        // Toasts start under the header, as they start under the bar.
        ctx.data_mut(|d| d.insert_temp(egui::Id::new("header-bar-bottom"), bottom));
        self.cap_action = action;
    }

    /// The round buttons at the header's right, right to left: the alert history, the overlay and its lock.
    fn toolbar_buttons(&mut self, ui: &mut Ui) {
        // The alert history, at the far right as macOS keeps its notifications.
        let unseen = self.alert_history.unseen();
        let tip = match unseen {
            0 => "Alerts: every banner shown since Elite Nexus started, newest first, with its time".to_string(),
            1 => "1 new alert since you last looked. Click for the alert history.".to_string(),
            n => format!("{n} new alerts since you last looked. Click for the alert history."),
        };
        let bell = toolbar_button(ui, icon::BELL, &tip, self.alert_history.is_open(), unseen > 0);
        if bell.clicked() {
            self.alert_history.toggle();
        }
        self.alert_history.show(&bell);
        let ov = &mut self.settings.overlay;
        // On Wayland a window stays above the others as a layer-shell surface (KDE Plasma, Sway, Hyprland,
        // COSMIC), or through the XWayland overlay helper on desktops without one (GNOME).
        let wayland = cfg!(target_os = "linux") && std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty());
        let tip = match (ov.enabled, wayland) {
            (true, _) => "Overlay on: the island at the top of the game's screen. Click to switch it off.",
            (false, true) => {
                "Overlay: a small island at the top of the game's screen that says what's going on. On Wayland it stays above the game natively on KDE Plasma, Sway, Hyprland and COSMIC, and automatically through XWayland on GNOME."
            }
            (false, false) => "Overlay: a small island at the top of the game's screen that says what's going on",
        };
        if toolbar_button(ui, icon::PICTURE_IN_PICTURE, tip, ov.enabled, false).clicked() {
            ov.enabled = !ov.enabled;
            self.settings_dirty = Some(Instant::now());
        }
        if ov.enabled {
            let (glyph, tip) = if ov.locked {
                (icon::LOCK_SIMPLE, "Locked: clicks go to the game. Click to unlock the overlay, then drag it where you want it.")
            } else {
                (icon::LOCK_SIMPLE_OPEN, "Unlocked: drag the overlay to move it, or click it to open its page here. Click to lock it again.")
            };
            if toolbar_button(ui, glyph, tip, !ov.locked, false).clicked() {
                ov.locked = !ov.locked;
                self.settings_dirty = Some(Instant::now());
            }
        }
        if self.christmas_controls() {
            let on = self.christmas_on();
            let tip = if on {
                "Merry Christmas! Click to turn off Christmas effects."
            } else {
                "Christmas effects are off. Click to turn them back on."
            };
            if crate::christmas::toolbar_snowflake_button(ui, tip, on).clicked() {
                self.settings.christmas_effects = !self.settings.christmas_effects;
                self.settings_dirty = Some(Instant::now());
            }
        }
    }

    /// What a click in the header bar's capsule (or a notice under it) asked for, done after the page has drawn this
    /// frame.
    fn apply_cap_action(&mut self) {
        match self.cap_action.take() {
            Some(CapAction::CockpitLights) => {
                self.hud.show_cockpit();
                self.page = Page::Hud;
            }
            Some(CapAction::MarketDb) => {
                self.page = Page::Market;
                self.market_ui.tab = pages::market::Tab::Database;
            }
            Some(CapAction::Accounts) => self.page = Page::Accounts,
            Some(CapAction::TogglePause) => {
                // Nothing paused: pause them all. Anything paused: resume them all.
                let acc = &mut self.settings.accounts;
                let pause = !acc.uploads().iter().any(|u| u.1);
                acc.pause_uploads(pause);
                self.sync.apply(&self.settings.accounts);
                self.settings_dirty = Some(Instant::now());
            }
            None => {}
        }
    }

    /// Writes settings.json, unless it couldn't be read at start (then the file stays as the commander left it), or in
    /// a screenshot run (it may run beside the commander's own copy, and what the shot set up isn't theirs).
    fn save_settings(&self) {
        if !self.settings_read_only && self.shot.is_none() {
            self.settings.save(&self.data_dir);
        }
    }

    /// With two commanders or more: while another than the one in the game is shown, whose pages these are and the way
    /// back; otherwise, once until closed, where to switch. One commander: nothing.
    fn cmdr_banners(&mut self, ui: &mut Ui) {
        // The status first and let go: the core thread locks the model, then the status.
        let live = {
            let status = self.core.status.read();
            (matches!(status.phase, Phase::Live), status.last_live)
        };
        let model = self.core.model.read();
        if crate::cmdr_switch::count(&model) < 2 {
            return;
        }
        let looking = self.switcher.other(&model).then(|| {
            let shown = self.switcher.shown(&model).map(crate::cmdr_switch::label).unwrap_or_default();
            let playing = model.active().map(crate::cmdr_switch::label).unwrap_or_default();
            (shown, playing, game_live(live.0, live.1, model.active()))
        });
        match looking {
            Some((shown, playing, live)) => {
                drop(model);
                if crate::cmdr_switch::banner(ui, &shown, &playing, live) {
                    self.switcher.back();
                }
                ui.add_space(space::S12);
            }
            None => crate::cmdr_switch::found_banner(ui, &model),
        }
    }

    /// The notices, above every page until closed.
    fn notices(&mut self, ui: &mut Ui) {
        if let Some(found) = self.dimmer_check.as_mut().and_then(crate::jobs::Job::poll) {
            self.dimmer_check = None;
            if found {
                self.notices.push(crate::notices::old_dimmer());
            }
        }
        // Done once the page has drawn, as a click in the capsule is: the notice sits under the bar.
        if crate::notices::show(ui, &mut self.notices, &self.data_dir) == Some(crate::notices::Action::CockpitLights) {
            self.cap_action = Some(CapAction::CockpitLights);
        }
    }

    /// The page's own tabs, for the header bar to draw ([`Self::page_header`]); `None` for a page without.
    fn bar_tabs(&self, ctx: &egui::Context) -> Option<widgets::BarTabs> {
        use widgets::bar_tabs as of;
        Some(match self.page {
            Page::Market => of(&pages::market::TABS, self.market_ui.tab),
            Page::Engineering => of(&pages::engineering::TABS, self.eng.tab),
            Page::Exploration => of(&pages::exploration::TABS, self.explo.tab),
            Page::Exobiology => of(&pages::exobio::TABS, self.exo.tab),
            Page::Fleet => of(&pages::fleet::TABS, self.fleet.tab),
            Page::Mining => of(&pages::mining::TABS, self.mining_ui.tab),
            Page::Combat => of(&pages::combat::TABS, self.combat.tab),
            Page::Bgs => of(&pages::bgs::TABS, self.settings.bgs.tab),
            Page::Logbook => of(&pages::logbook::TABS, self.log.tab),
            Page::Navigation => of(&pages::navigation::TABS, self.nav.tab),
            Page::Hud => pages::hud::bar_tabs(&self.hud),
            Page::Kit => pages::kit::bar_tabs(&self.kit),
            Page::Statistics => pages::stats::bar_tabs(ctx),
            _ => return None,
        })
    }

    /// The notices and the update banner: under the header bar, so the bar's top stays level with the sidebar's.
    /// They end where the bar and the cards end, `GUTTER` short of the page's right edge.
    fn banners(&mut self, ui: &mut Ui) {
        let shown = ui.scope(|ui| {
            ui.set_max_width((ui.available_width() - widgets::GUTTER).max(0.0));
            self.cmdr_banners(ui);
            self.notices(ui);
            self.update.banner(ui, &self.settings.updates);
        });
        // Nothing to show: the scope took no room, and gives back the spacing it added after itself.
        if shown.response.rect.height() <= 0.0 {
            ui.add_space(-ui.spacing().item_spacing.y);
        } else {
            crate::layout_dump::mark(ui, "banners", shown.response.rect);
        }
    }

    fn content(&mut self, ui: &mut Ui) {
        widgets::clear_bar_click(ui.ctx());
        if self.page == Page::Kit {
            // Sample data only: the kit needs no commander, nor journals read.
            let tabs = self.bar_tabs(ui.ctx());
            self.page_header(ui, Page::Kit.label(), page_about(Page::Kit), page_about(Page::Kit), tabs);
            self.banners(ui);
            widgets::page_scroll(ui, ("page", Page::Kit as u8), |ui| pages::kit::show(ui, &mut self.kit));
            return;
        }
        #[cfg(voice_commands)]
        if self.shot.is_some() && matches!(self.page, Page::Settings | Page::Voice) && self.overrides.tab.as_deref() == Some("commands") {
            pages::settings::commands_preview(ui, &self.settings.recognition.commands);
            return;
        }
        let status = self.core.status.read().clone();
        // Settings with a journal problem draws its header bar (`before_commander`), and the banners under it.
        let settings_bar = matches!(self.page, Page::Settings | Page::Voice) && matches!(status.phase, Phase::Error(_));
        if !matches!(status.phase, Phase::Live) && !settings_bar {
            // No header bar here: the page keeps the room the bar's top would leave.
            ui.add_space(NO_BAR_TOP);
            self.banners(ui);
        }
        match &status.phase {
            Phase::Loading { done, total } => {
                ui.add_space(80.0);
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new("Reading your journals…").font(display(22.0)));
                    ui.add_space(8.0);
                    ui.scope(|ui| {
                        ui.set_max_width(400.0);
                        widgets::bar(ui, *done as f32 / (*total).max(1) as f32, pal::ACCENT, 10.0, None);
                    });
                    ui.label(RichText::new(format!("{done} / {total} files")).color(pal::DIM));
                });
                return;
            }
            Phase::Error(e) => {
                let hint = format!("{e} If the game runs on another computer, share its journal folder and pick it here.");
                self.before_commander(ui, &status, icon::WARNING, "Journal problem", &hint);
                return;
            }
            Phase::Starting => return,
            Phase::Live => {}
        }
        let model = self.core.model.read();
        let Some(gs) = self.switcher.shown(&model) else {
            drop(model);
            if !matches!(self.page, Page::Settings | Page::Voice) {
                ui.add_space(NO_BAR_TOP);
                self.banners(ui);
            }
            let hint = "Start Elite Dangerous: Elite Nexus picks everything up live. If the game runs on another computer, share its journal folder and pick it here.";
            self.before_commander(ui, &status, icon::USER, "No commander found", hint);
            return;
        };
        let (title, mut subtitle) = page_heading(self.page, gs);
        // Navigation says where the route it follows goes.
        if self.page == Page::Navigation
            && let Some(line) = pages::navigation::header_line(gs, &self.nav)
        {
            subtitle = line;
        }
        drop(model);
        if self.page == Page::Settings {
            subtitle = self.settings_about().to_string();
        }
        let tabs = self.bar_tabs(ui.ctx());
        self.page_header(ui, &title, &subtitle, self.page_tip(), tabs);
        self.banners(ui);
        let model = self.core.model.read();
        let Some(gs) = self.switcher.shown(&model) else { return };
        // Whose unsold exobiology list a Clear on the Exobiology page clears, as the model keys its commanders: the one
        // shown.
        let cmdr_key = self.switcher.key(&model).cloned();
        // What follows the game reads the commander in the game: HUD & cockpit whether it runs, Ask and Accounts & sync
        // whom they're for.
        let playing = crate::cmdr_switch::in_game(&model, gs);
        // Every event lists the shown commander's journal files once there are two commanders or more.
        let log_owner = cmdr_key.as_deref().filter(|_| crate::cmdr_switch::count(&model) > 1);
        let mut clear_exobio = None;
        let scroll = !matches!(self.page, Page::Ask | Page::Exploration | Page::Logbook | Page::GalaxyMap | Page::Fleet | Page::Navigation | Page::Bindings | Page::Market | Page::Mining);
        let page = self.page;
        let high_value = self.settings.high_value_threshold;
        let known_bodies = self.settings.known_bodies;
        let mut settings_changed = false;
        let mut test_voice = false;
        #[cfg(any(windows, target_os = "linux"))]
        let mut piper_action = None;
        let mut restart = false;
        let mut refresh_voices = false;
        let mut map_action = None;
        let mut follow = None;
        // A "where to get it" panel (Engineering, Missions) opens the Market page on its answer (Ring hotspots: the
        // Mining page).
        let mut market_goto = None;
        let mut to_market = false;
        // The Fleet carrier page asks Navigation for a route to the carrier, or its planner.
        let mut carrier_action = None;
        // Colonisation asks to open Fleet carrier › Cargo when hold drift is detected.
        let mut colo_action = None;
        // Community goals asks for a route or a pin.
        let mut cg_action = None;
        // A link on the Dashboard opens the page it names.
        let mut dashboard_goto = None;
        let route = if page == Page::GalaxyMap { pages::navigation::active_route(gs, self.nav.planned.as_ref()) } else { Vec::new() };
        let xmas = self.christmas_on();
        let mut body = |ui: &mut Ui| match page {
            Page::Dashboard => dashboard_goto = pages::dashboard::show(ui, gs, &self.settings.colonisation.hidden, high_value, xmas),
            Page::Exploration => follow = pages::exploration::show(ui, gs, &mut self.explo, high_value, known_bodies, &self.spansh, self.rt.handle(), self.market.db.as_ref()),
            Page::Exobiology => match pages::exobio::show(ui, gs, &mut self.exo, &self.spansh, self.rt.handle(), self.market.db.as_ref()) {
                Some(pages::exobio::ExoAction::PlotTo(s)) => map_action = Some(pages::galaxy_map::MapAction::PlotTo(s)),
                Some(pages::exobio::ExoAction::Follow(r)) => follow = Some(r),
                Some(pages::exobio::ExoAction::ClearUnsold(upto)) => clear_exobio = Some(upto),
                None => {}
            },
            Page::GalaxyMap => map_action = pages::galaxy_map::show(ui, gs, &mut self.map, &route),
            Page::Mining => {
                // Where to mine plans towards the end of the active route when no destination is typed.
                let route_end = match &self.nav.planned {
                    Some(p) => p.waypoints.last().map(|w| w.system.clone()),
                    None => gs.route_remaining().last().map(|h| h.star_system.clone()),
                };
                let market = (&self.market, &mut self.market_ui);
                let out = pages::mining::show(ui, gs, &mut self.settings.mining, &mut self.mining_ui, &self.spansh, self.rt.handle(), route_end.as_deref(), market);
                settings_changed |= out.changed;
                if out.plot.is_some() {
                    map_action = out.plot;
                }
                if out.follow.is_some() {
                    follow = out.follow;
                }
                // Ring hotspots' link to a market or commodity, or a pin, opens the Market page.
                to_market = out.to_market;
                // Ring hotspots' choices and the pins are the Market page's, kept for the next run.
                if self.market_ui.prefs != self.settings.market {
                    self.settings.market.clone_from(&self.market_ui.prefs);
                    self.settings_dirty = Some(Instant::now());
                }
            }
            Page::CommunityGoals => {
                pages::community_goals::take_confirmations(ui, &mut self.settings.community_goals, &self.cg);
                let (changed, action) = pages::community_goals::show(ui, gs, self.market.db.as_ref(), &mut self.cg, &mut self.settings.community_goals, &self.market_ui.prefs.pins);
                settings_changed |= changed;
                cg_action = action;
            }
            Page::Colonisation => {
                let (changed, action) = pages::colonisation::show(ui, gs, &self.market, &mut self.colo, &mut self.settings.colonisation, &self.settings.carrier_hold);
                settings_changed |= changed;
                colo_action = action;
            }
            Page::Ask => match pages::ask::show(ui, &mut self.assistant, &mut self.ask_ui, &mut self.settings.ai) {
                pages::ask::AskAction::Ask(question, images) => {
                    let tools = crate::ai_tools::NexusTools {
                        model: self.core.model.clone(),
                        db: self.market.db.clone(),
                        index: self.core.index.clone(),
                        spansh: self.spansh.clone(),
                        rt: self.rt.handle().clone(),
                        routes: self.ai_routes.clone(),
                        caller: crate::ai_tools::Caller::Ask,
                        budget: crate::ai_tools::Caller::Ask.budget(),
                    };
                    let context = crate::ai_tools::context_line(playing);
                    self.assistant.ask(question, images, self.settings.ai.provider(), tools, context, ui.ctx());
                }
                pages::ask::AskAction::SettingsChanged => settings_changed = true,
                pages::ask::AskAction::None => {}
            },
            Page::Carrier => {
                let (changed, action) = pages::carrier::show(ui, gs, &mut self.settings.carrier, &mut self.settings.carrier_hold);
                settings_changed |= changed;
                carrier_action = action;
            }
            Page::Engineering => {
                let sources = pages::where_to_get::Sources { db: self.market.db.as_ref(), spansh: &self.spansh, rt: self.rt.handle() };
                let (changed, goto) = pages::engineering::show(ui, gs, &mut self.eng, &mut self.settings.wishlist, &mut self.settings.engineering, &sources);
                settings_changed |= changed;
                market_goto = goto;
            }
            Page::Fleet => {
                if let Some(pages::fleet::FleetAction::PlotTo(s)) = pages::fleet::show(ui, gs, &mut self.fleet, self.settings.engineering.rolls(), &self.spansh, self.rt.handle()) {
                    map_action = Some(pages::galaxy_map::MapAction::PlotTo(s));
                }
            }
            Page::Missions => {
                let sources = pages::where_to_get::Sources { db: self.market.db.as_ref(), spansh: &self.spansh, rt: self.rt.handle() };
                let (changed, goto) = pages::missions::show(ui, gs, &mut self.missions, &mut self.settings.missions, &sources);
                settings_changed |= changed;
                market_goto = goto;
            }
            Page::Combat => {
                let feed = self.settings.accounts.eddn_listen;
                if let Some(pages::combat::CombatAction::PlotTo(s)) = pages::combat::show(ui, gs, self.market.db.as_ref(), feed, &mut self.combat) {
                    map_action = Some(pages::galaxy_map::MapAction::PlotTo(s));
                }
            }
            Page::Bgs => {
                let (changed, action) = pages::bgs::show(ui, gs, &mut self.settings.bgs, &mut self.faction_watch, &self.spansh, self.rt.handle());
                settings_changed |= changed;
                if let Some(pages::bgs_faction::Action::PlotTo(s)) = action {
                    map_action = Some(pages::galaxy_map::MapAction::PlotTo(s));
                }
            }
            Page::Logbook => pages::logbook::show(ui, gs, &mut self.log, &self.core.index, log_owner),
            Page::Statistics => pages::stats::show(ui, gs),
            Page::Settings | Page::Voice => {
                self.overlay.refresh_monitors();
                let mut cx = pages::settings::SettingsCtx {
                    settings: &mut self.settings,
                    #[cfg(voice_commands)]
                    recognition: &self.recognition,
                    ui: &mut self.settings_ui,
                    status: &status,
                    data_dir: &self.data_dir,
                    changed: false,
                    test_voice: false,
                    #[cfg(any(windows, target_os = "linux"))]
                    piper_action: None,
                    restart_core: false,
                    voice: self.speaker.status(),
                    voices: self.speaker.voices(),
                    refresh_voices: false,
                    overlay_see_through: self.overlay.see_through(),
                    overlay_worker_error: self.overlay.worker_error(),
                    monitors: self.overlay.monitors(),
                    last_screenshot: self.shots.last(),
                    agents: self.mcp.status(),
                    update: &mut self.update,
                    live: self.overrides.journal_dir.is_none() && self.shot.is_none(),
                };
                pages::settings::show(ui, &mut cx, self.page == Page::Voice);
                settings_changed = cx.changed;
                test_voice = cx.test_voice;
                #[cfg(any(windows, target_os = "linux"))]
                { piper_action = cx.piper_action; }
                restart = cx.restart_core;
                refresh_voices = cx.refresh_voices;
            }
            Page::Navigation => {
                if let Some(t) = widgets::page_tabs(ui, self.nav.tab, &pages::navigation::TABS) {
                    self.nav.tab = t;
                }
                match self.nav.tab {
                    pages::navigation::Tab::Routes => {
                        settings_changed |= pages::navigation::show(ui, gs, &mut self.nav, &mut self.settings.auto_copy_next_system, &mut self.settings.carrier, &self.spansh, self.market.db.as_ref(), self.rt.handle())
                    }
                    // The compass follows the commander in the game: so do the body, the position and Mark where you are.
                    pages::navigation::Tab::Surface => settings_changed |= pages::surface::show(ui, playing, &mut self.compass, &mut self.surface, &mut self.settings),
                }
            }
            Page::Bindings => settings_changed |= pages::bindings::show(ui, &mut self.binds, &self.data_dir, &mut self.settings.game_dir),
            Page::Hud => {
                let s = &mut self.settings;
                // Running unless surely stopped: a calibration of the cockpit lights finishes only once the game has closed,
                // never on a journal that's merely quiet (`GameState::game_stopped`).
                settings_changed |= pages::hud::show(ui, &mut self.hud, &mut s.hud_themes, &mut s.game_dir, !playing.game_stopped(), (&playing.cmdr.game_version, &playing.cmdr.game_build), self.rt.handle());
            }
            Page::Accounts
                if self.shot.is_some()
                    && matches!(self.overrides.tab.as_deref().and_then(|t| t.split(',').next()), Some("sync" | "sync-owner" | "sync-one" | "sync-inara" | "sync-twins")) =>
            {
                let variant = self.overrides.tab.clone().unwrap_or_default();
                pages::accounts::show_sample(ui, &mut self.accounts, &variant);
            }
            Page::Accounts => {
                let name = playing.cmdr.name.clone();
                let status = pages::accounts::StatusView { eddn_feed: self.market.feed_summary().map(|(_, line)| line), uplink: self.sync.status() };
                settings_changed |= pages::accounts::show(ui, &mut self.settings.accounts, &mut self.accounts, &name, &status);
                if std::mem::take(&mut self.accounts.check_inara) {
                    self.sync.check_inara();
                }
                if let Some((service, cmdr)) = self.accounts.choose.take() {
                    self.sync.choose_commander(service, cmdr.as_deref());
                }
                if self.sync.any_enabled() {
                    ui.ctx().request_repaint_after(Duration::from_millis(500));
                }
            }
            Page::Market => {
                settings_changed |= pages::market::show(ui, gs, &mut self.market, &mut self.market_ui, self.rt.handle(), &mut self.settings.price_watches);
                // A planned trade run becomes the active route.
                if let Some(r) = self.market_ui.follow.take() {
                    follow = Some(r);
                }
                // Searches, filters and pins are kept for the next run.
                if self.market_ui.prefs != self.settings.market {
                    self.settings.market.clone_from(&self.market_ui.prefs);
                    self.settings_dirty = Some(Instant::now());
                }
                // The feed's counters move every second or so.
                ui.ctx().request_repaint_after(Duration::from_millis(1000));
            }
            // Shown before the commander is looked at (above).
            Page::Kit => {}
        };
        if scroll {
            widgets::page_scroll(ui, ("page", page as u8), |ui| body(ui));
        } else {
            body(ui);
        }
        drop(model);
        // A "Guide" button on any page: the compass guides there now.
        for r in crate::compass::take_requests(ui.ctx()) {
            self.compass.apply(r);
        }
        // Clear list: the list empties at once, and settings.json keeps how far, for the next time the journals are read.
        if let (Some(upto), Some(cmdr)) = (clear_exobio, cmdr_key) {
            self.core.model.write().clear_exobio_unsold(&cmdr, upto);
            self.settings.exobio.clear(&cmdr, upto);
            settings_changed = true;
        }
        if refresh_voices {
            self.speaker.refresh_voices();
        }
        if let Some(to) = market_goto {
            let hotspots = matches!(to, pages::where_to_get::Goto::Hotspots(_));
            self.market_ui.open_source(self.market.db.as_ref(), to);
            if hotspots {
                self.mining_ui.tab = pages::mining::Tab::Hotspots;
                self.page = Page::Mining;
            } else {
                self.page = Page::Market;
            }
        }
        if to_market {
            self.page = Page::Market;
        }
        if let Some(pages::galaxy_map::MapAction::PlotTo(system)) = map_action {
            self.nav.to = system;
            self.nav.pick(pages::navigation::Planner::Exact);
            self.page = Page::Navigation;
            self.nav.tab = pages::navigation::Tab::Routes;
        }
        match cg_action {
            Some(pages::community_goals::CgAction::RouteTo(system)) => {
                self.nav.route_ship_to(&system);
                self.page = Page::Navigation;
                self.nav.tab = pages::navigation::Tab::Routes;
            }
            Some(pages::community_goals::CgAction::Pin(pin)) => {
                // Not pinned and no room for another: the click changes nothing (Market's own pin buttons say so in their
                // tooltip).
                if self.market_ui.prefs.no_room_for(&pin) {
                    widgets::toast_refused(ui.ctx(), format!("No room for another pin: {} pins at most. Unpin one on the Market page first.", pages::market::MAX_PINS));
                }
                self.market_ui.prefs.toggle_pin(pin);
                self.settings.market.clone_from(&self.market_ui.prefs);
                self.settings_dirty = Some(Instant::now());
            }
            // I have it: the goal is done at once, for the commander shown, and settings.json keeps it for the next start.
            Some(pages::community_goals::CgAction::Received(id)) => {
                let cmdr = self.switcher.key(&self.core.model.read()).cloned();
                if let Some(cmdr) = cmdr {
                    self.core.model.write().cg_mark_received(&cmdr, id);
                    self.settings.community_goals.received.entry(cmdr).or_default().insert(id);
                    self.settings_dirty = Some(Instant::now());
                }
            }
            None => {}
        }
        match carrier_action {
            Some(pages::carrier::CarrierAction::RouteShipTo(system)) => {
                self.nav.route_ship_to(&system);
                self.page = Page::Navigation;
                self.nav.tab = pages::navigation::Tab::Routes;
            }
            Some(pages::carrier::CarrierAction::Plan) => {
                self.nav.pick(pages::navigation::Planner::Carrier);
                self.page = Page::Navigation;
                self.nav.tab = pages::navigation::Tab::Routes;
            }
            Some(pages::carrier::CarrierAction::Administration) => {
                self.nav.show_admin();
                self.page = Page::Navigation;
                self.nav.tab = pages::navigation::Tab::Routes;
            }
            None => {}
        }
        if let Some(pages::colonisation::ColoAction::OpenCarrierCargo) = colo_action {
            if self.settings.carrier != nexus_model::carrier::CarrierKind::Personal {
                self.settings.carrier = nexus_model::carrier::CarrierKind::Personal;
                self.settings_dirty = Some(Instant::now());
            }
            pages::carrier::open_tab(ui.ctx(), Some("carrier-cargo"));
            self.page = Page::Carrier;
        }
        // A tour picked on Exploration, Exobiology or Mining becomes the active route.
        if let Some(route) = follow {
            self.nav.planned = Some(route);
            self.nav.pick(pages::navigation::Planner::InGame);
            self.page = Page::Navigation;
            self.nav.tab = pages::navigation::Tab::Routes;
        }
        match dashboard_goto {
            Some(pages::dashboard::Goto::Engineers) => {
                self.eng.tab = pages::engineering::Tab::Engineers;
                self.page = Page::Engineering;
            }
            Some(pages::dashboard::Goto::Fleet) => {
                self.fleet.tab = pages::fleet::Tab::Ships;
                self.page = Page::Fleet;
            }
            Some(pages::dashboard::Goto::FindBodies) => {
                self.explo.tab = pages::exploration::Tab::Find;
                self.page = Page::Exploration;
            }
            Some(pages::dashboard::Goto::Logbook) => {
                self.log.tab = pages::logbook::Tab::Activity;
                self.page = Page::Logbook;
            }
            Some(pages::dashboard::Goto::FrostDock) => {
                self.nav.route_ship_to("Njambalba");
                self.page = Page::Navigation;
                self.nav.tab = pages::navigation::Tab::Routes;
            }
            None => {}
        }
        match self.nav.goto.take() {
            Some(pages::navigation::Goto::Exploration) => {
                self.explo.tab = pages::exploration::Tab::Find;
                self.page = Page::Exploration;
            }
            Some(pages::navigation::Goto::Exobiology) => {
                self.exo.tab = pages::exobio::Tab::Find;
                self.page = Page::Exobiology;
            }
            Some(pages::navigation::Goto::Carrier) => self.page = Page::Carrier,
            None => {}
        }
        self.after_settings(ui.ctx(), settings_changed, test_voice, restart);
        #[cfg(any(windows, target_os = "linux"))]
        if let Some(action) = piper_action {
            self.speaker.piper_action(action);
        }
    }

    /// Before a commander is loaded: the journal folder can't be read, or holds no commander yet. Settings opens as
    /// usual; every other page shows the problem with the journal folder setting right under it (a laptop reading
    /// another PC's journals has no Saved Games folder of its own to fall back on).
    fn before_commander(&mut self, ui: &mut Ui, status: &crate::core::CoreStatus, _icon: &str, title: &str, hint: &str) {
        let settings_page = matches!(self.page, Page::Settings | Page::Voice);
        if settings_page {
            let about = if self.page == Page::Voice { page_about(self.page) } else { self.settings_about() };
            self.page_header(ui, self.page.label(), about, self.page_tip(), None);
            self.banners(ui);
            self.overlay.refresh_monitors();
        }
        let mut cx = pages::settings::SettingsCtx {
            settings: &mut self.settings,
            #[cfg(voice_commands)]
            recognition: &self.recognition,
            ui: &mut self.settings_ui,
            status,
            data_dir: &self.data_dir,
            changed: false,
            test_voice: false,
            #[cfg(any(windows, target_os = "linux"))]
            piper_action: None,
            restart_core: false,
            voice: self.speaker.status(),
            voices: self.speaker.voices(),
            refresh_voices: false,
            overlay_see_through: self.overlay.see_through(),
            overlay_worker_error: self.overlay.worker_error(),
            monitors: self.overlay.monitors(),
            last_screenshot: self.shots.last(),
            agents: self.mcp.status(),
            update: &mut self.update,
            live: self.overrides.journal_dir.is_none() && self.shot.is_none(),
        };
        // Scrolls: with the settings banner above it, a short window would otherwise cut off the folder's buttons.
        widgets::page_scroll(ui, ("page", self.page as u8, settings_page), |ui| {
            if settings_page {
                pages::settings::show(ui, &mut cx, self.page == Page::Voice);
            } else {
                pages::settings::journal_problem(ui, &mut cx, title, hint);
            }
        });
        let (changed, test_voice, restart) = (cx.changed, cx.test_voice, cx.restart_core);
        #[cfg(any(windows, target_os = "linux"))]
        let piper_action = cx.piper_action;
        if cx.refresh_voices {
            self.speaker.refresh_voices();
        }
        self.after_settings(ui.ctx(), changed, test_voice, restart);
        #[cfg(any(windows, target_os = "linux"))]
        if let Some(action) = piper_action {
            self.speaker.piper_action(action);
        }
    }

    /// Applies what the Settings page changed: services, voice, and reading the journals again from a new folder.
    fn after_settings(&mut self, ctx: &egui::Context, changed: bool, test_voice: bool, restart: bool) {
        if changed {
            self.settings_dirty = Some(Instant::now());
            self.speaker.set_rate(self.settings.tts_rate);
            self.speaker.set_volume(self.settings.tts_volume);
            self.speaker.set_voice(&self.settings.tts_voice);
            self.speaker.set_engine(self.settings.tts_engine);
            // Voice switched off: what's waiting to be said, and the line being said, stop now.
            self.speaker.set_enabled(self.settings.tts_enabled);
            self.sync.apply(&self.settings.accounts);
            self.shots.apply(&self.settings.screenshots);
            self.market.set_watches(&self.settings.price_watches);
            self.market.set_listen(self.settings.accounts.eddn_listen && self.live_run(), self.settings.accounts.eddn_direct_fallback, self.settings.accounts.eddn_catch_up, self.rt.handle());
            let on = self.settings.ai.agents && self.shot.is_none();
            self.mcp.apply(on, || agent_tools(&self.core, self.market.db.clone(), self.rt.handle(), &self.agents_spansh), self.rt.handle());
        }
        if test_voice {
            self.speaker.test(crate::flight_audio::preview(&self.settings));
        }
        if restart {
            self.core = start_core(ctx, self.overrides.journal_dir.as_ref().or(self.settings.journal_dir.as_ref()), self.market.history_sink(), &self.settings);
            self.sync.attach(&self.core);
            self.shots.attach(&self.core);
            self.market.attach(&self.core);
            self.mcp.attach(agent_tools(&self.core, self.market.db.clone(), self.rt.handle(), &self.agents_spansh));
            // A new model: Follow my flight starts afresh instead of comparing it with the old one, and the pages show
            // the commander in the game.
            self.flight = Default::default();
            self.switcher.back();
            self.log.forget_commander();
            // Another journal folder may be another computer's: the game seen here says nothing about it.
            self.game_seen_here = false;
            self.own_journals = self.overrides.journal_dir.is_none() && self.settings.journal_dir.is_none();
            // Nor does the old count of jumps: one more in the journals read now isn't a jump just made.
            self.last_jump_count = None;
        }
    }

    /// Alerts as macOS-style notification banners, top right, newest first. None over the open alert history, which
    /// lists them at its top anyway.
    fn toasts(&mut self, ctx: &egui::Context) {
        // Clamped when read, but never a panic whatever the field holds.
        let life = Duration::try_from_secs_f32(self.settings.toast_seconds.max(1.0)).unwrap_or(Duration::from_secs(7));
        self.toasts.retain(|t| t.born.elapsed() < life);
        if self.toasts.is_empty() || self.alert_history.is_open() {
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(100));
        // Under the header bar, lined up with its right edge (the page's margin and the gutter from the window's right).
        let right = if ctx.content_rect().width() >= 1180.0 { 28.0 } else { 24.0 } + widgets::GUTTER;
        let below = ctx.data(|d| d.get_temp::<f32>(egui::Id::new("header-bar-bottom"))).unwrap_or(80.0) + space::S12;
        egui::Area::new(egui::Id::new("toasts"))
            .anchor(Align2::RIGHT_TOP, [-right, below])
            .order(egui::Order::Foreground)
            .interactable(false)
            .show(ctx, |ui| {
                ui.set_width(360.0);
                for t in self.toasts.iter().rev() {
                    let age = t.born.elapsed().as_secs_f32();
                    // Slide in from the right, fade out at the end.
                    let fade = ((life.as_secs_f32() - age) / 0.5).clamp(0.0, 1.0);
                    let enter = (age / 0.25).clamp(0.0, 1.0);
                    let slide = (1.0 - enter).powi(3) * 40.0;
                    let tint = crate::alert_history::tint(t.alert.priority);
                    let top = ui.cursor().min;
                    let width = 360.0;
                    // Measure first so the glass is drawn under the text.
                    let title = ui.painter().layout(t.alert.title.clone(), display(size::BODY), pal::TEXT.gamma_multiply(fade), width - 76.0);
                    let detail = (!t.alert.detail.is_empty()).then(|| ui.painter().layout(t.alert.detail.clone(), egui::FontId::proportional(size::FOOTNOTE), pal::DIM.gamma_multiply(fade), width - 76.0));
                    let h = 14.0 + 18.0 + title.size().y + detail.as_ref().map_or(0.0, |d| d.size().y + 2.0) + 14.0;
                    let rect = Rect::from_min_size(top + Vec2::new(slide, 0.0), Vec2::new(width, h));
                    let p = ui.painter();
                    p.add(egui::Shadow { offset: [0, 10], blur: 30, spread: 0, color: Color32::from_black_alpha((120.0 * fade) as u8) }.as_shape(rect, CornerRadius::same(18)));
                    p.rect_filled(rect, CornerRadius::same(18), Color32::from_rgb(52, 52, 56).gamma_multiply(fade));
                    p.rect_stroke(rect, CornerRadius::same(18), Stroke::new(1.0, Color32::from_white_alpha((20.0 * fade) as u8)), egui::StrokeKind::Inside);
                    // App icon, kind and time, then the message.
                    let icon_rect = Rect::from_min_size(rect.min + Vec2::new(14.0, 14.0), Vec2::splat(34.0));
                    paint_app_tile(p, icon_rect, fade);
                    let x = icon_rect.right() + 12.0;
                    p.text(egui::pos2(x, rect.top() + 14.0), Align2::LEFT_TOP, t.alert.kind.label().to_uppercase(), display(size::CAPTION), tint.gamma_multiply(fade));
                    p.text(egui::pos2(rect.right() - 14.0, rect.top() + 14.0), Align2::RIGHT_TOP, "now", egui::FontId::proportional(size::CAPTION), pal::DIM.gamma_multiply(fade));
                    let mut y = rect.top() + 14.0 + 18.0;
                    let th = title.size().y;
                    p.galley(egui::pos2(x, y), title, pal::TEXT);
                    y += th + 2.0;
                    if let Some(d) = detail {
                        p.galley(egui::pos2(x, y), d, pal::DIM);
                    }
                    ui.allocate_space(Vec2::new(width, h));
                    ui.add_space(10.0);
                }
            });
    }
}

/// The tools AI agents get over MCP: the commander's model and journal, the market database, a Spansh client of their
/// own. They plan no routes, so theirs go nowhere.
fn agent_tools(core: &Core, db: Option<nexus_galaxy::GalaxyDb>, rt: &tokio::runtime::Handle, spansh: &nexus_spansh::Spansh) -> crate::ai_tools::NexusTools {
    crate::ai_tools::NexusTools {
        model: core.model.clone(),
        db,
        index: core.index.clone(),
        spansh: spansh.clone(),
        rt: rt.clone(),
        routes: Default::default(),
        caller: crate::ai_tools::Caller::Mcp,
        budget: crate::ai_tools::Caller::Mcp.budget(),
    }
}

/// Reads the journals into a new model, which starts with what the settings keep from earlier runs: the Rhino drops
/// and how far each commander cleared their unsold exobiology list.
fn start_core(ctx: &egui::Context, journal_dir: Option<&PathBuf>, history: Option<crate::core::HistorySink>, settings: &Settings) -> Core {
    let repaint_ctx = ctx.clone();
    // Within a quarter second, not at once: Status.json is written several times a second in flight, and each write
    // redrew the whole window (behind the game too); writes in between come in one frame.
    Core::start_with(journal_dir.cloned(), move || repaint_ctx.request_repaint_after(Duration::from_millis(250)), history, pages::mining::drops(&settings.mining), settings.exobio.cleared.clone(), settings.community_goals.received.clone(), settings.high_value_threshold)
}

#[derive(Clone, Copy)]
enum CapAction {
    MarketDb,
    Accounts,
    TogglePause,
    /// Not the capsule's: the old-dimmer notice's button, under the bar, opening HUD & cockpit › Cockpit lights.
    CockpitLights,
}

/// One item in the toolbar capsule: a status dot, text in one or more roles, the feed's trend line; what a click on it
/// does.
struct CapItem {
    dot: Option<Color32>,
    text: LayoutJob,
    trend: Vec<f64>,
    tip: String,
    action: Option<CapAction>,
}

impl CapItem {
    /// The item's text, each part in its role (`27,625,680,057` in `CAP_FIGURE`, ` Cr` in `CAP_UNIT`).
    fn new(parts: &[(&str, Role)]) -> Self {
        let mut text = LayoutJob::default();
        for (part, look) in parts {
            text.append(part, 0.0, look.format());
        }
        CapItem { dot: None, text, trend: Vec::new(), tip: String::new(), action: None }
    }
    fn dot(mut self, c: Color32) -> Self {
        self.dot = Some(c);
        self
    }
    fn tip(mut self, t: impl Into<String>) -> Self {
        self.tip = t.into();
        self
    }
    fn action(mut self, a: CapAction) -> Self {
        self.action = Some(a);
        self
    }
    /// Its width in the capsule, its text `text` wide.
    fn width(&self, text: f32) -> f32 {
        let dot = if self.dot.is_some() { CAP_DOT + space::S8 } else { 0.0 };
        let trend = if self.trend.len() >= 2 { space::S8 + CAP_TREND.x } else { 0.0 };
        dot + text + trend
    }
}

/// The toolbar capsule and its round buttons are 36 high; the capsule pads 16 at its ends and keeps 14 either side of
/// the hairlines between its items.
const CAP_H: f32 = 36.0;
const CAP_PAD: f32 = 16.0;
const CAP_GAP: f32 = 14.0;
/// A status dot's width, and the feed's trend line.
const CAP_DOT: f32 = 7.0;
const CAP_TREND: Vec2 = Vec2::new(56.0, 16.0);
/// The capsule's text: 13 pt, figures SemiBold with tabular digits, units Medium in `DIM`.
const CAP_TEXT: Role = Role { color: pal::TEXT, ..role::SECONDARY };
const CAP_DIM: Role = role::SECONDARY;
const CAP_FIGURE: Role = CAP_TEXT.semibold().tabular();
const CAP_UNIT: Role = Role { weight: Weight::Medium, ..role::SECONDARY };

/// The page's top margin is the header bar's (10, level with the sidebar's top); a view without the bar (reading the
/// journals, no commander yet) starts this much lower, where the page started before the bar.
const NO_BAR_TOP: f32 = 18.0;

/// The header bar's first row, as tall as the capsule and the round buttons in it.
const BAR_ROW_H: f32 = 36.0;
/// From the bar's left edge to the title: the text inside the cards under it starts there too.
const BAR_PAD_L: f32 = 20.0;
const BAR_PAD_R: f32 = 12.0;
/// Between the title and the line beside it.
const BAR_LINE_GAP: f32 = 12.0;
/// What the line beside the title counts as when the bar picks one row or two, whatever it says now. Wide enough for
/// the lines the pages with tabs write ("Exobiologist: Elite V", "26 engineers unlocked", Exploration's "1,234 systems
/// explored · 12 with unsold data, 45.2M"); Exploration's longest ("… · all sold, the last on 03 Dec for 120.5M")
/// ends in an ellipsis where the room is that tight.
const BAR_LINE_ROOM: f32 = 340.0;
/// Around the hairline before the tabs on a bar of one row.
const BAR_SEP_BEFORE: f32 = 16.0;
const BAR_SEP_AFTER: f32 = 12.0;
/// Between the bar's first row and the row of tabs under it.
const BAR_ROW_GAP: f32 = 4.0;
/// Where the second row of tabs starts: a pill's own room left of the title, so the first pill's text lines up under it.
const BAR_TABS_LEFT: f32 = BAR_PAD_L - 12.0;

/// Between the Roomy header's title and the line under it.
const ROOMY_LINE_GAP: f32 = 2.0;
/// Under the Roomy header's title block, to its tabs or, on a page without tabs, to the content: more than the 16
/// between blocks, because the title block is a heading with no panel around it and needs the air to read as one.
const ROOMY_UNDER_HEAD: f32 = space::S24;

/// The Roomy header's title block: the title and its line, or the round buttons if taller. The same on every page.
fn roomy_head_h() -> f32 {
    (role::PAGE_TITLE.line + ROOMY_LINE_GAP + role::BODY.line).max(CAP_H)
}

/// The Roomy header's tabs, `w` wide: underline tabs on as many rows as they need, the clicked one handed to the
/// page's `widgets::page_tabs` this frame, then the gap the content starts under. Returns the tabs' bottom.
fn roomy_tabs(ui: &mut Ui, tabs: &widgets::BarTabs, w: f32) -> f32 {
    let options: Vec<(usize, &str)> = tabs.labels.iter().copied().enumerate().collect();
    let row = ui.scope(|ui| {
        ui.set_max_width(w);
        widgets::tabs(ui, tabs.selected, &options)
    });
    widgets::set_bar_click(ui.ctx(), row.inner);
    widgets::page_gap(ui);
    row.response.rect.bottom()
}

/// What differs between the roomy and the compact bar: the room above and below its rows, and the gap under it.
struct BarMetrics {
    pad_y: f32,
    gap_under: f32,
}

impl BarMetrics {
    fn new(compact: bool) -> Self {
        if compact { BarMetrics { pad_y: 6.0, gap_under: space::S12 } } else { BarMetrics { pad_y: 8.0, gap_under: space::S16 } }
    }
}

/// What the header bar shows beside a page's title, and what the title's tooltip says. A line with the commander's own
/// figures (`line`) shows; one that only says what the page is (`about`, from [`page_about`]) never does: it is the
/// tooltip, always.
fn title_line<'a>(line: &'a str, about: &'a str) -> (&'a str, &'a str) {
    (if line == about { "" } else { line }, about)
}

/// How wide the header bar's first row has to be for everything on one row: the title, the line's room (`line`: 0 or
/// `BAR_LINE_GAP + BAR_LINE_ROOM`), the tabs with their hairline, the capsule's room and the round buttons.
fn bar_need(title: f32, line: f32, tabs: f32, capsule: f32, buttons: f32) -> f32 {
    BAR_PAD_L + title + line + tabs + space::S16 + capsule + space::S8 + buttons + BAR_PAD_R
}

/// How wide the capsule holding `items` is.
fn capsule_width(ui: &Ui, items: &[CapItem]) -> f32 {
    let widths: f32 = items.iter().map(|it| it.width(ui.painter().layout_job(it.text.clone()).size().x)).sum();
    2.0 * CAP_PAD + widths + items.len().saturating_sub(1) as f32 * (2.0 * CAP_GAP + 1.0)
}

/// The room the header bar keeps for the capsule when it decides one row or two: the capsule of `widest` items
/// (`toolbar_items(.., widest: true)`, whose last item is the live state) with the widest state label. So the bar's
/// height changes only with the window, the page or a setting, never with what the feed or the game is doing.
fn capsule_room(ui: &Ui, mut items: Vec<CapItem>) -> f32 {
    let mut room: f32 = 0.0;
    for label in ["Live", "Offline", "Loading", "Error"] {
        if let Some(last) = items.last_mut() {
            *last = CapItem::new(&[(label, CAP_TEXT)]).dot(pal::GOOD);
        }
        room = room.max(capsule_width(ui, &items));
    }
    room
}

/// A count for the widest capsule: one digit more than `n`, and never under `floor`, so it holds still while `n` grows.
fn widest_count(n: i64, floor: i64) -> i64 {
    n.max(0).saturating_mul(10).saturating_add(9).max(floor)
}

/// The EDDN feed's item in the capsule: live with its rate per minute (`short` 0 adds the `trend` line, 2 drops the
/// feed's name), quiet (connected, nothing at all arriving), or connecting.
fn feed_item(state: FeedState, per_min: u64, trend: &VecDeque<f64>, short: u8) -> CapItem {
    let line = " The line shows how that went over the last ten minutes (since Elite Nexus started, if that's less).";
    let (item, tip) = match state {
        FeedState::Live => {
            let rate = format!("{per_min}/min");
            let mut item = if short > 1 { CapItem::new(&[(&rate, CAP_FIGURE)]) } else { CapItem::new(&[("EDDN ", CAP_DIM), (&rate, CAP_FIGURE)]) };
            let mut tip = "Live market feed (EDDN via RogueBeacon relay): messages received in the last minute.".to_string();
            if short == 0 && trend.len() >= 2 {
                item.trend = trend.iter().copied().collect();
                tip += line;
            }
            (item.dot(pal::GOOD), tip)
        }
        FeedState::CatchingUp => {
            let item = if short > 1 { CapItem::new(&[("Catching up", CAP_DIM)]) } else { CapItem::new(&[("EDDN ", CAP_DIM), ("catching up", CAP_DIM)]) };
            let tip = "Catching up on missed market and exploration updates from the RogueBeacon relay.".to_string();
            (item.dot(pal::BLUE), tip)
        }
        FeedState::Quiet { since_unix_ms, heard } => {
            let mut item = if short > 1 { CapItem::new(&[("Quiet", CAP_TEXT)]) } else { CapItem::new(&[("EDDN ", CAP_DIM), ("quiet", CAP_TEXT)]) };
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
            let since = if heard {
                format!("since {} ({})", crate::market::local_clock(since_unix_ms), crate::market::span(now - since_unix_ms))
            } else {
                format!("since Elite Nexus started listening at {}", crate::market::local_clock(since_unix_ms))
            };
            let mut tip = format!(
                "EDDN quiet: connected, but nothing at all has arrived {since}. The whole stream going silent usually means the \
                 game's servers are down (the weekly maintenance, say) or EDDN itself has stopped. Elite Nexus can't tell \
                 which: it asks nobody, it only sees that the stream is silent. It turns back to the rate as soon as \
                 anything arrives."
            );
            if short == 0 && trend.len() >= 2 {
                item.trend = trend.iter().copied().collect();
                tip += " The line shows the messages a minute over the last ten minutes.";
            }
            (item.dot(pal::WARN), tip)
        }
        FeedState::Connecting { again } => {
            let tip = if again {
                "The connection to EDDN's live market feed dropped (or carried nothing for two minutes): connecting again."
            } else {
                "Connecting to EDDN's live market feed."
            };
            // Spelled out: "EDDN…" read as a label cut short.
            let item = if short > 1 { CapItem::new(&[("Connecting", CAP_DIM)]) } else { CapItem::new(&[("EDDN ", CAP_DIM), ("connecting", CAP_DIM)]) };
            (item.dot(pal::WARN), tip.to_string())
        }
    };
    item.action(CapAction::MarketDb).tip(tip + " Click for the market database.")
}

/// The feed's item at its widest: connected, five figures a minute and the trend line.
fn widest_feed_item() -> CapItem {
    feed_item(FeedState::Live, 99_999, &VecDeque::from([0.0, 0.0]), 0)
}

/// The toolbar capsule as docs/DESIGN.md draws it: its items in a row with hairlines between them, those that do
/// something lit on hover. Returns the action of the item clicked.
fn toolbar_capsule(ui: &mut Ui, items: &[CapItem]) -> Option<CapAction> {
    let galleys: Vec<_> = items.iter().map(|it| ui.painter().layout_job(it.text.clone())).collect();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(capsule_width(ui, items), CAP_H), Sense::hover());
    let p = ui.painter().clone();
    p.rect_filled(rect, corner::ROUND, pal::CARD);
    p.rect_stroke(rect, corner::ROUND, Stroke::new(1.0, pal::CARD_HI), egui::StrokeKind::Inside);
    let mid = rect.center().y;
    let mut clicked = None;
    let mut x = rect.left() + CAP_PAD;
    for (i, (it, g)) in items.iter().zip(galleys).enumerate() {
        if i > 0 {
            p.vline(x + CAP_GAP, (mid - 8.0)..=(mid + 8.0), Stroke::new(1.0, pal::SEPARATOR));
            x += 2.0 * CAP_GAP + 1.0;
        }
        let w = it.width(g.size().x);
        let hit = Rect::from_min_max(egui::pos2(x - CAP_GAP / 2.0, rect.top()), egui::pos2(x + w + CAP_GAP / 2.0, rect.bottom()));
        let r = ui.interact(hit, resp.id.with(i), if it.action.is_some() { Sense::click() } else { Sense::hover() });
        if it.action.is_some() {
            r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, it.text.text.trim()));
            if r.hovered() || r.has_focus() {
                p.rect_filled(hit.shrink2(Vec2::new(0.0, 5.0)), corner::ROUND, pal::CARD_HI);
            }
        }
        let mut tx = x;
        if let Some(d) = it.dot {
            p.circle_filled(egui::pos2(x + CAP_DOT / 2.0, mid), CAP_DOT / 2.0, d);
            tx += CAP_DOT + space::S8;
        }
        let text_w = g.size().x;
        p.galley(egui::pos2(tx, mid - g.size().y / 2.0), g, pal::TEXT);
        if it.trend.len() >= 2 {
            let line = Rect::from_min_size(egui::pos2(tx + text_w + space::S8, mid - CAP_TREND.y / 2.0), CAP_TREND);
            p.add(egui::Shape::line(widgets::trend_points(line, &it.trend), Stroke::new(1.5, pal::BLUE)));
        }
        let r = if it.tip.is_empty() { r } else { r.on_hover_text(it.tip.as_str()) };
        if r.clicked() {
            clicked = it.action;
        }
        x += w;
    }
    clicked
}

/// A round toolbar button: its icon in `DIM`, in `ACCENT` while what it switches is `on`. `news` puts an accent dot on
/// its corner (the bell, with alerts not yet seen).
fn toolbar_button(ui: &mut Ui, glyph: &str, tip: &str, on: bool, news: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(CAP_H), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, true, on, tip));
    let p = ui.painter();
    let hovered = resp.hovered() || resp.has_focus();
    let fill = if hovered { ui.visuals().widgets.hovered.weak_bg_fill } else { pal::CARD };
    p.rect_filled(rect, corner::ROUND, fill);
    p.rect_stroke(rect, corner::ROUND, Stroke::new(1.0, pal::CARD_HI), egui::StrokeKind::Inside);
    let ink = if on {
        pal::ACCENT
    } else if hovered {
        pal::TEXT
    } else {
        pal::DIM
    };
    p.text(rect.center(), Align2::CENTER_CENTER, glyph, egui::FontId::proportional(18.0), ink);
    if news {
        // 8 across, 7 from the top and 8 from the right, ringed in the button's own fill.
        let dot = egui::pos2(rect.right() - 12.0, rect.top() + 11.0);
        p.circle_filled(dot, 6.0, fill);
        p.circle_filled(dot, 4.0, pal::ACCENT);
    }
    resp.on_hover_text(tip)
}

/// A jump since the last look (`last`): one more than then, by the same commander. The first look (after the journals
/// are read, or read again) and another commander only take the count, so loading one with more jumps copies nothing.
fn jumped(last: &mut Option<(String, usize)>, cmdr: &str, jumps: usize) -> bool {
    let more = last.as_ref().is_some_and(|(f, n)| f == cmdr && jumps > *n);
    if last.as_ref().is_none_or(|(f, n)| *n != jumps || f != cmdr) {
        *last = Some((cmdr.to_string(), jumps));
    }
    more
}

/// The game is running and its journal followed live (`phase_live`): it has neither closed nor ended without a
/// `Shutdown` (`GameState::game_running`), or, between a `Shutdown` and its next `LoadGame`, it wrote something in the
/// last two minutes (`last_live`). A game found gone after a crash isn't live, however recent its last line.
fn game_live(phase_live: bool, last_live: Option<Instant>, gs: Option<&nexus_model::GameState>) -> bool {
    let fresh = last_live.is_some_and(|t| t.elapsed() < Duration::from_secs(120));
    phase_live && !gs.is_some_and(|g| g.game_gone.is_some()) && (fresh || gs.is_some_and(|g| g.game_running()))
}

/// Sample alerts for `--demo` screenshots of the alert history, oldest first.
fn demo_alerts() -> Vec<Alert> {
    use nexus_model::{AlertKind, Topic};
    let ago = |min: i64| nexus_journal::Timestamp(nexus_journal::Timestamp::now().0 - min * 60);
    vec![
        Alert::new(ago(52), AlertKind::Exploration, Priority::Low, "System scan complete").about(Topic::SystemScanned).detail("23 bodies, ~4.1 M Cr"),
        Alert::new(ago(47), AlertKind::Exploration, Priority::High, "Earth-like world").about(Topic::NotableWorld).detail("Brestla A 1 · 3.2 M Cr if mapped, first discovery"),
        Alert::new(ago(31), AlertKind::Exobiology, Priority::Normal, "Stratum Tectonicas: sample 1 of 3").about(Topic::FirstSample).detail("Move at least 500 m before the next sample"),
        Alert::new(ago(12), AlertKind::Combat, Priority::High, "Interdiction").about(Topic::Interdicted).detail("By Lucan Ward"),
        Alert::new(ago(9), AlertKind::Navigation, Priority::High, "Next star is not scoopable").about(Topic::NotScoopable).detail("Brestla AB-C d14 — White dwarf; fuel 38%"),
        Alert::new(ago(2), AlertKind::Navigation, Priority::Low, "Next: Brestla AB-C d14").about(Topic::NextCopied).detail("Copied to clipboard"),
    ]
}

/// The app icon: Elite orange tile with the diamond, as in the Dock.
fn paint_app_tile(p: &egui::Painter, rect: Rect, fade: f32) {
    let r = CornerRadius::same((rect.width() * 0.26) as u8);
    p.rect_filled(rect, r, pal::ACCENT.gamma_multiply(fade));
    // A lighter top half gives the tile some depth.
    let top = Rect::from_min_max(rect.min, egui::pos2(rect.max.x, rect.center().y));
    p.with_clip_rect(top).rect_filled(rect, r, Color32::from_white_alpha((28.0 * fade) as u8));
    p.text(rect.center(), Align2::CENTER_CENTER, icon::DIAMOND, egui::FontId::proportional(rect.width() * 0.58), pal::ON_ACCENT.gamma_multiply(fade));
}

/// Small text in `DIM`: the version under the app's name, where the commander is.
const SMALL: Role = Role { weight: Weight::Regular, ..role::LABEL };

/// The app at the top of the sidebar: its tile, name and version (the tile alone on the rail).
/// How far the app's name sits from the sidebar's inner edge: the tile's 8 in, its 32 and 11 more.
const SIDEBAR_NAME_X: f32 = 8.0 + 32.0 + 11.0;

/// Returns the room right of the version on its line (full sidebar only), where a newer version is named,
/// and whether the commander clicked the app icon to toggle seasonal Christmas effects.
fn sidebar_app(ui: &mut Ui, wide: bool, xmas_on: bool, xmas_controls: bool) -> (Option<Rect>, bool) {
    const TILE: f32 = 32.0;
    let (row, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 2.0 + TILE + 10.0), Sense::hover());
    if !wide && !xmas_controls {
        // The rail has no room for the name and version: the tile says them.
        resp.on_hover_text(format!("Elite Nexus {}", env!("CARGO_PKG_VERSION")));
    }
    let left = if wide { row.left() + 8.0 } else { row.center().x - TILE / 2.0 };
    let tile = Rect::from_min_size(egui::pos2(left, row.top() + 2.0), Vec2::splat(TILE));
    let toggled = if xmas_controls {
        let tip = match (wide, xmas_on) {
            (true, true) => "Merry Christmas! Click to turn off Christmas effects".to_string(),
            (true, false) => "Click to turn on Christmas effects".to_string(),
            (false, true) => format!("Elite Nexus {} · Merry Christmas! Click to turn off Christmas effects", env!("CARGO_PKG_VERSION")),
            (false, false) => format!("Elite Nexus {} · Click to turn on Christmas effects", env!("CARGO_PKG_VERSION")),
        };
        ui.interact(tile, ui.id().with("app-tile-xmas"), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(tip)
            .clicked()
    } else {
        false
    };
    let p = ui.painter();
    paint_app_tile(p, tile, 1.0);
    if xmas_on {
        crate::christmas::paint_santa_hat(ui, tile);
    }
    if wide {
        let p = ui.painter();
        let name = p.layout_job(LayoutJob::single_section("Elite Nexus".into(), Role { tracking: -0.01, ..role::PANEL_TITLE }.format()));
        let version = p.layout_job(LayoutJob::single_section(env!("CARGO_PKG_VERSION").into(), SMALL.format()));
        let top = tile.center().y - (name.size().y + version.size().y) / 2.0;
        let x = row.left() + SIDEBAR_NAME_X;
        let below = top + name.size().y;
        let room = Rect::from_min_max(egui::pos2(x + version.size().x + 10.0, below), egui::pos2(row.right() - 4.0, below + version.size().y));
        p.galley(egui::pos2(x, top), name, pal::TEXT);
        p.galley(egui::pos2(x, below), version, pal::DIM);
        return (Some(room), toggled);
    }
    (None, toggled)
}

/// The commander's foot of the sidebar: a hairline 20 under the pages, then 14 lower their initials, name and status.
const SIDEBAR_FOOT: f32 = 20.0 + 1.0 + 14.0 + 32.0;

/// How tall the sidebar's rows are: 34 pt with roomy group labels while the window has the height for them, closer
/// together in a short one, down to 28 pt (docs/DESIGN.md's least for a control); a window shorter still scrolls the
/// list.
struct NavFit {
    item_h: f32,
    /// Room over a group's label; on the rail, between the groups.
    label_top: f32,
    group_gap: f32,
}

impl NavFit {
    fn new(room: f32, wide: bool) -> Self {
        let groups = Page::GROUPS.len() as f32;
        let items = Page::GROUPS.iter().map(|g| g.1.len()).sum::<usize>() as f32;
        // Each row and label is 1 pt from the next.
        // The rail's separators can come closer than the labelled groups' (down to 6 pt: a hairline with room around it).
        let gap_give = if wide { 8.0 } else { 10.0 };
        let (natural, give) = if wide {
            (groups * (16.0 + role::LABEL.line + 6.0 + 1.0) + items * (34.0 + 1.0), groups * 10.0 + items * 6.0)
        } else {
            ((groups - 1.0) * (16.0 + 1.0) + items * (34.0 + 1.0), (groups - 1.0) * gap_give + items * 6.0)
        };
        let t = ((natural - room) / give).clamp(0.0, 1.0);
        NavFit { item_h: 34.0 - 6.0 * t, label_top: 16.0 - 10.0 * t, group_gap: 16.0 - gap_give * t }
    }
}

/// The commander at the foot of the sidebar: their initials, name, and whether the game is running and where. Hover for
/// the ship and what they're doing, click for the Dashboard. With `count` commanders (two or more; 0 with one) a click
/// opens the commander switcher (cmdr_switch.rs), whose tooltip says what the journals hold (`holds`), and `other`
/// marks a commander shown who isn't the one in the game.
fn commander_foot(ui: &mut Ui, foot: Rect, gs: &nexus_model::GameState, live: bool, wide: bool, (count, holds): (usize, &str), other: bool) -> egui::Response {
    // "Jameson", or "Jameson · Legacy" for their Legacy profile.
    let label = crate::cmdr_switch::label(gs);
    let line = foot.top() + 20.0;
    ui.painter().hline(foot.x_range(), line + 0.5, Stroke::new(1.0, pal::SEPARATOR));
    let xmas_on = crate::christmas::is_frame_active(ui.ctx());
    let xmas_anim = crate::christmas::is_frame_animated(ui.ctx());
    let bobble = wide && xmas_on;
    let hit = Rect::from_min_max(
        egui::pos2(foot.left(), line + 7.0),
        egui::pos2(if bobble { (foot.right() - 44.0).max(foot.left() + 40.0) } else { foot.right() }, foot.bottom() + 7.0),
    );
    let resp = ui.interact(hit, ui.id().with("commander"), Sense::click());
    let p = ui.painter();
    if resp.hovered() || resp.has_focus() {
        p.rect_filled(hit, corner::CONTROL, nav_hover());
    }
    let avatar = if wide { egui::pos2(foot.left() + 8.0 + 16.0, line + 15.0 + 16.0) } else { egui::pos2(foot.center().x, line + 15.0 + 16.0) };
    p.circle_filled(avatar, 16.0, pal::CARD_HI);
    let initials: String = gs.cmdr.name.split_whitespace().filter_map(|w| w.chars().next()).take(2).collect::<String>().to_uppercase();
    p.text(avatar, Align2::CENTER_CENTER, &initials, role::LABEL.semibold().font(), pal::TEXT);
    let ship = gs.fleet.current().map(|s| if s.name.trim().is_empty() { s.type_name.clone() } else { format!("{} · {}", s.name, s.type_name) }).unwrap_or_default();
    let (dot, state) = if live { (pal::GOOD, "In game") } else { (pal::GRAY, "Offline") };
    if wide {
        let x = avatar.x + 16.0 + 10.0;
        let right_edge = if bobble {
            foot.right() - 46.0 - if count > 1 { 20.0 } else { 0.0 }
        } else {
            foot.right() - if count > 1 { 28.0 } else { 8.0 }
        };
        let width = (right_edge - x).max(0.0);
        let one_line = |text: String, look: Role, width: f32| {
            let mut job = LayoutJob::single_section(text, look.format());
            job.wrap = egui::text::TextWrapping::truncate_at_width(width);
            p.layout_job(job)
        };
        // " · Legacy" stays whole on a Legacy profile, however long the name.
        let name = crate::cmdr_switch::NameLine::new(p, &gs.cmdr.name, gs.cmdr.legacy, role::SECONDARY.semibold().with_color(pal::TEXT), width);
        let status = one_line(format!("{state} · {}", gs.location.system), SMALL, width - 12.0);
        let top = avatar.y - (name.height() + status.size().y) / 2.0;
        let below = top + name.height();
        p.circle_filled(egui::pos2(x + 3.0, below + status.size().y / 2.0), 3.0, dot);
        name.paint(p, egui::pos2(x, top));
        p.galley(egui::pos2(x + 12.0, below), status, pal::DIM);
    }
    if count > 1 {
        crate::cmdr_switch::foot_marks(ui, hit, avatar, wide, count, other);
    }
    if bobble {
        crate::christmas::sidebar_bobblehead(ui, egui::pos2(foot.right() - 1.0, hit.bottom() - 2.0), xmas_anim);
    }
    let mut tip = if wide { format!("{ship}\n{} · {}", gs.location.system, gs.location.situation()) } else { format!("CMDR {label}\n{ship}\n{state} · {}", gs.location.system) };
    if count > 1 {
        tip.push_str(&format!("\n\n{holds}: click to switch"));
    }
    let what = if count > 1 { "switch commander" } else { "open the Dashboard" };
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("CMDR {label}: {what}")));
    resp.on_hover_text(tip)
}

/// A hovered row in the sidebar: halfway from a card to `CARD_HI`.
fn nav_hover() -> Color32 {
    pal::CARD.lerp_to_gamma(pal::CARD_HI, 0.5)
}

/// A page in the sidebar: its icon in `ACCENT` and its name, the current one on `CARD_HI` in SemiBold. On the rail, the
/// icon alone (the current one in `ACCENT`), its name on hover.
fn nav_item(ui: &mut Ui, page: Page, selected: bool, wide: bool, height: f32) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, selected, page.label()));
    let p = ui.painter();
    if selected {
        p.rect_filled(rect, corner::CONTROL, pal::CARD_HI);
    } else if resp.hovered() {
        p.rect_filled(rect, corner::CONTROL, nav_hover());
    }
    if resp.has_focus() {
        p.rect_stroke(rect, corner::CONTROL, Stroke::new(2.0, pal::ACCENT), egui::StrokeKind::Inside);
    }
    let glyph = egui::FontId::proportional(18.0);
    if wide {
        p.text(rect.left_center() + Vec2::new(10.0 + 9.0, 0.0), Align2::CENTER_CENTER, page.icon(), glyph, pal::ACCENT);
        let look = if selected { role::BODY.semibold() } else { role::BODY };
        p.text(rect.left_center() + Vec2::new(10.0 + 18.0 + 11.0, 0.0), Align2::LEFT_CENTER, page.label(), look.font(), pal::TEXT);
        resp.clicked()
    } else {
        p.text(rect.center(), Align2::CENTER_CENTER, page.icon(), glyph, if selected { pal::ACCENT } else { pal::DIM });
        resp.on_hover_text(page.label()).clicked()
    }
}

/// The sidebar's page list when it doesn't all fit (a short window, a large text size): its end fades into the sidebar
/// with an arrow, so the pages below are seen to be there; a click on the arrow scrolls to them. The same at the top
/// once scrolled down.
fn nav_more_cue(ui: &mut Ui, list: &egui::scroll_area::ScrollAreaOutput<()>) {
    const BAND: f32 = 32.0;
    let view = list.inner_rect;
    let (content, offset) = (list.content_size.y, list.state.offset.y);
    let room = (content - view.height()).max(0.0);
    for (down, shows) in [(true, offset < room - 1.0), (false, offset > 1.0)] {
        if !shows {
            continue;
        }
        let band = if down { Rect::from_min_max(egui::pos2(view.left(), view.bottom() - BAND), view.max) } else { Rect::from_min_max(view.min, egui::pos2(view.right(), view.top() + BAND)) };
        // The fade: the sidebar's colour, from clear at the band's inner edge to solid halfway, where the arrow sits.
        let p = ui.painter().with_clip_rect(band);
        let steps = 8;
        for s in 0..steps {
            let f = s as f32 / steps as f32;
            let y0 = if down { band.top() + f * BAND } else { band.bottom() - (f + 1.0 / steps as f32) * BAND };
            let strip = Rect::from_min_size(egui::pos2(band.left(), y0), Vec2::new(band.width(), BAND / steps as f32 + 0.5));
            p.rect_filled(strip, 0.0, pal::SIDEBAR.gamma_multiply((2.0 * (s + 1) as f32 / steps as f32).min(1.0)));
        }
        let at = if down { egui::pos2(band.center().x, band.bottom() - 8.0) } else { egui::pos2(band.center().x, band.top() + 8.0) };
        let hit = Rect::from_center_size(at, Vec2::new(band.width().min(40.0), 18.0));
        let resp = ui.interact(hit, ui.id().with(("nav-more", down)), Sense::click()).on_hover_text(if down { "More pages below" } else { "More pages above" });
        if resp.hovered() {
            ui.painter().rect_filled(hit, corner::CONTROL, nav_hover());
        }
        let caret = if down { icon::CARET_DOWN } else { icon::CARET_UP };
        ui.painter().text(at, Align2::CENTER_CENTER, caret, egui::FontId::proportional(14.0), if resp.hovered() { pal::TEXT } else { pal::DIM });
        if resp.clicked() {
            let mut state = list.state;
            state.offset.y = if down { room } else { 0.0 };
            state.store(ui.ctx(), list.id);
        }
    }
}

/// The arrow on the sidebar's edge, halfway down, in the gap (`gap` wide) between the sidebar (`panel`) and the page, so
/// it never covers the page: a `DIM` chevron at rest, `TEXT` on a chip under the pointer, pointing the way the sidebar
/// goes. Reachable with Tab; Enter or Space clicks it. `hover`: drawn hovered, for screenshots. True when clicked.
fn sidebar_handle(ctx: &egui::Context, panel: Rect, gap: f32, full: bool, hover: bool) -> bool {
    // The chip 16 by 40, 3 from the sidebar; the pointer catches the whole gap 64 high.
    const CHIP: Vec2 = Vec2::new(16.0, 40.0);
    let hit = Rect::from_center_size(egui::pos2(panel.right() + gap / 2.0, panel.center().y), Vec2::new(gap, 64.0));
    egui::Area::new(egui::Id::new("sidebar-handle"))
        .fixed_pos(hit.min)
        .order(egui::Order::Middle)
        .show(ctx, |ui| {
            let (rect, resp) = ui.allocate_exact_size(hit.size(), Sense::click());
            let (label, tip) = if full { (icon::CARET_LEFT, "Show icons only") } else { (icon::CARET_RIGHT, "Show page names") };
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, tip));
            let chip = Rect::from_min_size(egui::pos2(rect.left() + 3.0, rect.center().y - CHIP.y / 2.0), CHIP);
            let lit = hover || resp.hovered() || resp.has_focus();
            let p = ui.painter();
            if lit {
                p.rect_filled(chip, corner::CONTROL, pal::CARD_HI);
            }
            if resp.has_focus() {
                p.rect_stroke(chip, corner::CONTROL, Stroke::new(2.0, pal::ACCENT), egui::StrokeKind::Inside);
            }
            p.text(chip.center(), Align2::CENTER_CENTER, label, egui::FontId::proportional(14.0), if lit { pal::TEXT } else { pal::DIM });
            resp.on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
        })
        .inner
}

/// A page's title and the line under it: where you are, or where its data comes from.
fn page_heading(page: Page, gs: &nexus_model::GameState) -> (String, String) {
    let sub = match page {
        Page::Dashboard => pages::dashboard::header_line(gs),
        Page::Exploration => pages::exploration::header_line(gs),
        Page::Exobiology => format!("Exobiologist: {}", gs.cmdr.rank_name(nexus_data::ranks::RankKind::Exobiologist)),
        Page::Engineering => format!("{} engineers unlocked", gs.cmdr.unlocked_engineers().count()),
        Page::Fleet => format!("{} ships", gs.fleet.ships.len()),
        Page::Missions => format!("{} active", gs.missions.active.len()),
        Page::Combat => format!("Combat rank: {}", gs.cmdr.rank_name(nexus_data::ranks::RankKind::Combat)),
        _ => page_about(page).to_string(),
    };
    (page.label().to_string(), sub)
}

/// Whether this start opens Mining › Ring hotspots in place of the Market page: Mining hotspots was a Market tab, and a
/// commander who left the app on it finds it on the Mining page now (the Market page itself opens on Find commodity,
/// and the prefs saved after that no longer hold the old tab, so it happens once). `saved_page`: the page the app
/// starts on; `asked`: a page or tab named on the command line, which is left alone.
fn hotspots_moved(market: &pages::market::MarketPrefs, saved_page: Page, asked: bool) -> bool {
    !asked && saved_page == Page::Market && market.tab == pages::market::Tab::Hotspots
}

/// The line under a page's title that doesn't depend on the commander.
fn page_about(page: Page) -> &'static str {
    match page {
        Page::Ask => "Ask anything about the game in plain words",
        Page::Navigation => "Your plotted route, and planners for longer trips",
        Page::GalaxyMap => "Everywhere you've been, from your journals",
        Page::Market => "Prices from EDDN, your journal and Spansh, kept on this PC",
        Page::Mining => "Your mining sessions, and where to mine next",
        Page::Colonisation => "Construction depots, what they need and where to buy it",
        Page::CommunityGoals => "The goals you signed up to, from your journal",
        Page::Carrier => "Your fleet carrier and your squadron's",
        Page::Bgs => "Your faction across its systems, and what you did for which faction",
        Page::Logbook => "Every event in your journals, searchable",
        Page::Statistics => "From your journals and the game's own statistics",
        Page::Bindings => "Your controls, from the game's bindings files",
        Page::Hud => "The game's HUD colours and cockpit lights",
        Page::Accounts => "Uploads to EDDN, EDSM, Inara and EDAstro: each off until you switch it on",
        Page::Voice => "Choose a voice, configure spoken alerts and manage voice commands",
        Page::Settings => "Changes save as you make them",
        Page::Kit => "Every token, type role and component of docs/DESIGN.md, with sample data",
        Page::Dashboard | Page::Exploration | Page::Exobiology | Page::Engineering | Page::Fleet | Page::Missions | Page::Combat => "",
    }
}

impl eframe::App for NexusApp {
    fn auto_save_interval(&self) -> Duration {
        UI_AUTOSAVE_EVERY
    }

    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        if self.shot.is_none() {
            prune_stale_areas(ctx, raw_input, &mut self.last_area_prune);
        }
    }

    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.frame_started = Some(Instant::now());
        // A screenshot run waits for the galaxy database (MarketService::open), so its page shows as it is with the
        // database; the window's watchdog doesn't count the wait.
        let waited = if self.shot.is_some() {
            crate::hang_watch::frame_done();
            self.market.wait_open(self.rt.handle())
        } else {
            None
        };
        crate::hang_watch::frame_begun(self.page.label());
        // The galaxy database once it's open.
        if let Some(db) = waited.or_else(|| self.market.poll(self.rt.handle())) {
            self.faction_watch.set_db(db.clone());
            self.mcp.attach(agent_tools(&self.core, Some(db), self.rt.handle(), &self.agents_spansh));
        }
        self.screenshot_tick(ctx);
        self.drain_alerts(ctx);
        #[cfg(all(voice_commands, target_os = "linux"))]
        if let Some(token) = self.recognition.take_portal_restore_token() {
            self.settings.recognition.portal_restore_token = Some(token);
            self.settings_dirty = Some(Instant::now());
        }
        #[cfg(voice_commands)]
        for update in self.recognition.hypotheses() {
            let commands = &self.settings.recognition.commands;
            if let Some(index) = self.speech_match.recognize(update, commands, self.settings.recognition.vosk_min_confidence)
                && self.settings.recognition.enabled && self.recognition.status().listening
            {
                let command = &commands[index];
                #[cfg(target_os = "linux")]
                let allow_hotkey = if crate::overlay::platform::is_wayland_session() {
                    let own_focused = ctx.input(|i| {
                        i.raw.viewports.values().any(|v| v.focused == Some(true) && v.minimized != Some(true))
                    });
                    !own_focused && self.hotkey_game_running()
                } else {
                    true
                };
                #[cfg(not(target_os = "linux"))]
                let allow_hotkey = true;
                if allow_hotkey {
                    self.recognition.trigger_hotkey(command);
                }
                if !self.overrides.mute && let Some(reply) = command.random_reply() {
                    self.speaker.say(reply);
                }
            }
        }
        self.assistant.poll();
        self.sync.tick(&self.core);
        self.sample_eddn();
        self.switch_tick();
        // A route the assistant planned goes to the Navigation page (and the clipboard flow), for the commander in the
        // game, whose question it answered.
        let planned = self.ai_routes.lock().take();
        if let Some(route) = planned {
            let first = route.waypoints.first().map(|w| w.system.clone());
            self.notify(
                Alert::new(nexus_journal::Timestamp::now(), nexus_model::AlertKind::Navigation, Priority::Low, format!("{} route ready", route.kind)).about(nexus_model::Topic::RouteReady)
                    .detail(first.map(|s| format!("{} · first stop {s} (see Navigation)", route.summary)).unwrap_or_else(|| route.summary.clone())),
            );
            let active = self.core.model.read().active.clone();
            self.nav.give_route(active.as_deref(), route);
        }
        self.watch_game();
        // Finish a running cockpit-light calibration when the game closes, even if another page or tab is open.
        if self.hud.recording() {
            let (game_running, version, build) = {
                let model = self.core.model.read();
                match model.active() {
                    Some(gs) => (!gs.game_stopped(), gs.cmdr.game_version.clone(), gs.cmdr.game_build.clone()),
                    None => (false, String::new(), String::new()),
                }
            };
            self.hud.poll_calibration(ctx, game_running, (&version, &build));
        }
        // While the game runs, a downloaded update waits for Elite Nexus to close (the banner says so).
        let playing = self.game_process.running() == Some(true);
        if self.update.tick(ctx, &mut self.settings.updates, playing) {
            self.settings_dirty = Some(Instant::now());
        }
        self.auto_copy_next();
        self.remember_deposits();
        self.follow_flight();
        let (here, own_carriers) = {
            let model = self.core.model.read();
            match model.active() {
                Some(g) => (g.location.star_pos, crate::finder::own_carriers(g)),
                None => (None, [None; 2]),
            }
        };
        self.market.set_origin(here, own_carriers);
        self.compass_logic();
        // The followed faction's history is kept from every start, whether the BGS page is opened or not.
        self.faction_watch.follow(self.settings.bgs.faction.as_deref(), &self.settings.bgs.rivals, self.settings.bgs.tick_hour_utc);
        self.overlay_logic(ctx);
        // Optional system-tray minimize-on-close (never active in non-live / screenshot runs).
        let tray_on = self.live_run() && self.settings.close_to_tray;
        self.tray.set_enabled(tray_on, ctx);
        match self.tray.poll() {
            Some(crate::tray::TrayEvent::Open) => {
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            }
            Some(crate::tray::TrayEvent::Quit) => {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                ctx.request_repaint();
            }
            None => {}
        }
        if tray_on && self.tray.should_hide_on_close(crate::update::restart_planned(), ctx.input(|i| i.viewport().close_requested())) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            if cfg!(target_os = "macos") {
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
            } else {
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            }
        }
        // egui's Ctrl +/−/0 zoom changes the factor directly; keep the setting in step with it.
        let zoom = ctx.zoom_factor();
        if self.applied_scale > 0.0 && (zoom - self.applied_scale).abs() > 1e-3 {
            self.settings.ui_scale = zoom;
            self.applied_scale = zoom;
            self.settings_dirty = Some(Instant::now());
        }
        if (self.settings.ui_scale - self.applied_scale).abs() > f32::EPSILON {
            ctx.set_zoom_factor(self.settings.ui_scale);
            self.applied_scale = self.settings.ui_scale;
        }
        let zoom = ctx.zoom_factor();
        if let Some(seen) = ctx.input(|i| crate::window_state::Saved::from_viewport(i.viewport(), zoom)).filter(|s| s.restorable(zoom)) {
            self.window_seen = Some(seen);
        }
        // A text closed or opened again: kept in the settings, except in a test run, which writes none of it.
        if let Some(texts) = crate::texts::changed(ctx, &mut self.texts_seen)
            && self.live_run()
        {
            self.settings.texts = texts;
            self.settings_dirty = Some(Instant::now());
        }
        if let Some(t) = self.settings_dirty
            && t.elapsed() > Duration::from_millis(600) {
                #[cfg(voice_commands)]
                self.recognition.update_profile(&self.settings.recognition.commands);
                self.save_settings();
                self.settings_dirty = None;
            }
        // Persist waypoint progress even while the main window is hidden in the system tray / Dock.
        self.nav.save_if_changed(&self.data_dir, self.live_run());
        // Keep clocks/countdowns ticking even without journal activity.
        ctx.request_repaint_after(Duration::from_secs(1));
        // A minimised or covered window gets this without `ui`: the watchdog counts each of the two on its own.
        crate::hang_watch::frame_done();
    }

    /// Transparent: a see-through overlay is see-through wherever the island isn't. The main window paints all of its
    /// area anyway.
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        crate::hang_watch::frame_begun(self.page.label());
        self.draw(ui);
        // What this frame put on the clipboard, from any page: the route's Next says "copied" only while it's that.
        let copied = ui.ctx().output(|o| {
            o.commands.iter().rev().find_map(|c| match c {
                egui::OutputCommand::CopyText(t) => Some(Some(t.clone())),
                egui::OutputCommand::CopyImage(_) => Some(None),
                _ => None,
            })
        });
        if let Some(copied) = copied {
            self.nav.copied = copied;
        }
        self.nav.save_if_changed(&self.data_dir, self.live_run());
        #[cfg(voice_commands)]
        if pages::settings::voice_commands(ui.ctx(), &mut self.settings_ui, &mut self.settings.recognition.commands) {
            self.speech_match = Default::default();
            self.settings_dirty = Some(Instant::now());
        }
        // A frame that took long goes to nexus.log with its page, so a report of the window freezing can be traced.
        if let Some(took) = self.frame_started.take().map(|t| t.elapsed())
            && took > Duration::from_millis(250)
            && self.slow_frame_logged.is_none_or(|t| t.elapsed() > Duration::from_secs(10))
        {
            self.slow_frame_logged = Some(Instant::now());
            tracing::warn!(page = ?self.page, ms = took.as_millis() as u64, "slow frame");
        }
        crate::hang_watch::frame_done();
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        // The kit is for checking the design: the next start opens on the page before it.
        if !Page::HIDDEN.contains(&self.page) {
            eframe::set_value(storage, "page", &self.page);
        }
        // eframe has just written the window as it is: minimised, that's 0x0, which mustn't replace its real size.
        if self.shot.is_none() {
            let zoom = if self.applied_scale > 0.0 { self.applied_scale } else { self.settings.ui_scale };
            crate::window_state::keep_good(storage, zoom, self.window_seen.as_ref());
        }
        if self.settings_dirty.take().is_some() {
            self.save_settings();
        }
    }

    fn on_exit(&mut self) {
        if self.settings_dirty.take().is_some() {
            self.save_settings();
        }
        self.nav.save_if_changed(&self.data_dir, self.live_run());
        // Close open batches; whatever the rate limits hold back stays queued on disk.
        self.sync.flush();
        // The galaxy database's last commit and WAL checkpoint, on a thread of its own (main.rs gives it up to a second).
        self.market.settle_at_exit();
        // A normal exit: the next start has nothing to report.
        if self.shot.is_none() {
            crate::notices::clean_exit(&self.data_dir);
        }
    }
}

impl NexusApp {
    /// The surface compass: its call from the latest Status.json.
    fn compass_logic(&mut self) {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
        let say = {
            let model = self.core.model.read();
            match model.active() {
                Some(gs) => self.compass.tick(gs, now),
                None => None,
            }
        };
        // Spoken only with voice on and Settings › Voice › Surface compass calls switched on (off at first); never in a
        // test run. The calls stay out of the alert history: there are too many, and the island shows them.
        if let Some(words) = say
            && self.shot.is_none()
            && !self.overrides.mute
        {
            let a = Alert::new(nexus_journal::Timestamp::now(), nexus_model::AlertKind::Navigation, nexus_model::Priority::Normal, "Surface compass").about(nexus_model::Topic::CompassCall).speak(words.clone());
            if self.settings.speaks(&a) {
                self.speaker.say(words);
            }
        }
        self.compass.save_if_dirty();
    }

    /// The overlay: its view from the model (read-locked for this call only; the overlay's window never locks it),
    /// and what it asks of the main window.
    fn overlay_logic(&mut self, ctx: &egui::Context) {
        // Read and let go before the model is locked: the core thread takes the two the other way round.
        let (phase_live, last_live) = {
            let status = self.core.status.read();
            (matches!(status.phase, Phase::Live), status.last_live)
        };
        let christmas = self.christmas_on();
        let mut bobble_kick = false;
        let requests = {
            let model = self.core.model.read();
            let gs = model.active();
            if christmas
                && self.live_run()
                && phase_live
                && let Some(gs) = gs
            {
                let loc = (gs.location.system.clone(), gs.location.docked);
                if let Some(prev) = &self.last_bobble_loc {
                    if prev != &loc {
                        bobble_kick = true;
                        self.last_bobble_loc = Some(loc);
                    }
                } else {
                    self.last_bobble_loc = Some(loc);
                }
            }
            // The journal is followed live and the game is running (as the page header's "Live" says).
            let live = game_live(phase_live, last_live, gs);
            let src = crate::overlay::Sources {
                // A finished tour hands over to the in-game route, as on Navigation and for the clipboard.
                route: self.nav.route_of(model.active.as_deref()).filter(|p| !p.complete()),
                pins: &self.settings.market.pins,
                mining: &self.settings.mining,
                copied: self.nav.copied.as_deref().filter(|_| self.settings.auto_copy_next_system),
                high_value: self.settings.high_value_threshold,
                now: nexus_journal::Timestamp::now().0,
                compass: self.compass.view.as_ref(),
            };
            self.overlay.logic(ctx, gs, &src, &mut self.settings.overlay, live, christmas)
        };
        if bobble_kick {
            crate::christmas::kick_bobblehead(ctx, 2.6);
        }
        if requests.prefs_changed {
            self.settings_dirty = Some(Instant::now());
        }
        if let Some(page) = requests.open {
            // The overlay is the game's: the page it opens shows the commander in the game.
            self.switcher.back();
            self.page = page;
        }
    }

    /// The whole window: the sidebar and the page, the welcome, the banners; and the overlay's window beside it.
    fn draw(&mut self, ui: &mut Ui) {
        crate::layout_dump::begin_frame();
        let ctx = ui.ctx().clone();
        let xmas_on = self.christmas_on();
        crate::christmas::set_frame_active(&ctx, xmas_on, self.shot.is_none() && ctx.input(|i| i.focused), self.shot.as_ref().map(|_| 3.7));
        self.overlay.show(&ctx, &self.settings.overlay, xmas_on);
        // `--overlay <moment>`: the moment compact and expanded, for screenshots.
        if let Some(name) = self.overrides.overlay_demo.clone()
            && let Some(views) = crate::overlay::demo(&name)
        {
            use crate::overlay::draw::{stage, Anchor, Look};
            let look = Look { scale: self.settings.overlay.scale.clamp(1.0, 2.5), see_through: true, vr: false, anchor: Anchor::Centre, locked: true, christmas: xmas_on };
            egui::CentralPanel::default().frame(Frame::new()).show(ui, |ui| stage(ui, &name, &views, &look));
            return;
        }
        // Minimised, nothing of this window is seen: only the overlay's frames run.
        if ctx.input(|i| i.viewport().minimized == Some(true)) {
            return;
        }
        // The sidebar with the pages' names or an icon rail: Settings › Display › Sidebar and the arrow on its edge
        // choose; Automatic gives the rail in a narrow window. The page's margins follow the window, not the sidebar.
        let window_w = ui.ctx().content_rect().width();
        let (sidebar, shot_hover) = self.sidebar_shot.unwrap_or((self.settings.sidebar, false));
        let wide = sidebar.full(window_w);
        // The sidebar 248 wide (a 68-pt rail), 10 from the window's edges; the page 28 from it and the window's top.
        let nav = egui::Panel::left("nav")
            .exact_size(if wide { 258.0 } else { 78.0 })
            .resizable(false)
            .show_separator_line(false)
            .frame(Frame::new().fill(pal::WINDOW).inner_margin(Margin { left: 10, right: 0, top: 10, bottom: 10 }))
            .show(ui, |ui| self.sidebar(ui, wide));
        crate::layout_dump::mark(ui, "sidebar", nav.response.rect.shrink2(Vec2::new(0.0, 10.0)).with_min_x(nav.response.rect.left() + 10.0));
        let side =if window_w >= crate::settings::SidebarSize::ICONS_BELOW_WIDTH { 28 } else { 24 };
        if sidebar_handle(&ctx, nav.response.rect, side as f32, wide, shot_hover) && self.sidebar_shot.is_none() {
            self.settings.sidebar = crate::settings::SidebarSize::toggled(wide);
            self.settings_dirty = Some(Instant::now());
        }
        // Compact header and tabs (Settings › Display › Header and tabs): the window's size in points decides
        // Automatic; the header bar and widgets::tabs read it from the context this frame. The header bar's top is level
        // with the sidebar's, 10 from the window's top.
        let compact = self.header().compact(ctx.content_rect().size());
        widgets::set_compact(&ctx, compact);
        egui::CentralPanel::default()
            .frame(Frame::new().fill(pal::WINDOW).inner_margin(Margin { left: side, right: side, top: 10, bottom: 16 }))
            .show(ui, |ui| {
                crate::layout_dump::mark(ui, "page", ui.max_rect());
                self.content(ui)
            });
        self.apply_cap_action();
        if !self.settings.welcomed && (self.shot.is_none() || self.overrides.tab.as_deref() == Some("welcome")) && matches!(self.core.status.read().phase, Phase::Live) {
            let files = self.core.status.read().files;
            let ctx = ui.ctx().clone();
            let model = self.core.model.read();
            let res = pages::welcome::show(&ctx, &mut self.settings, model.active(), files);
            drop(model);
            match res {
                pages::welcome::WelcomeResult::Open => {}
                // The sheet's switches (sharing, the live feed, voice) take effect now, not at the next start.
                pages::welcome::WelcomeResult::Done => {
                    self.settings.welcomed = true;
                    self.after_settings(&ctx, true, false, false);
                }
                pages::welcome::WelcomeResult::GoToAccounts => {
                    self.settings.welcomed = true;
                    self.after_settings(&ctx, true, false, false);
                    self.page = Page::Accounts;
                }
            }
        }
        // The support card, after the welcome sheet on a first start: the sheet waits for the journals, so the card
        // does too, unless they can't be read (then no sheet comes).
        let welcome_ahead = !self.settings.welcomed && self.shot.is_none() && !matches!(self.core.status.read().phase, Phase::Error(_));
        // A commander in the supporters list closes it without the wait (asked only while the card is open).
        let supporter_cmdr = self.support.is_some().then(|| self.core.model.read().active().map(|g| g.cmdr.name.clone())).flatten();
        if !welcome_ahead && self.support.as_mut().is_some_and(|card| card.show(&ctx, supporter_cmdr.as_deref().unwrap_or(""))) {
            self.support = None;
        }
        // "What's new" for an update, when the commander opened it.
        if self.update.windows(&ctx, &mut self.settings.updates) {
            self.settings_dirty = Some(Instant::now());
        }
        if self.christmas_on() {
            let snow_left = nav.response.rect.right() + side as f32;
            let snow_right = (ctx.content_rect().right() - side as f32 - widgets::GUTTER).max(snow_left + 80.0);
            if crate::christmas::paint_snow(&ctx, snow_left..=snow_right, self.shot.is_some()) {
                self.settings.christmas_effects = false;
                self.settings_dirty = Some(Instant::now());
            }
        }
        self.toasts(&ctx);
        // "Copied Orrere" and the like, at the bottom, clear of the alerts at the top right.
        widgets::show_toast(&ctx);
    }
}

/// Snapshot of toolbar inputs read once per frame in `page_header` / `roomy_header`.
struct ToolbarSnap {
    credits: Option<i64>,
    feed: Option<(FeedState, u64)>,
    uplink: Option<(u64, usize, bool)>,
    uploads: Vec<(&'static str, bool)>,
    live_state: (&'static str, Color32),
}

/// Clears accumulated dead tooltip areas from egui's `Memory::areas` once every `AREA_PRUNE_EVERY` on a completely
/// idle frame (no user events, no open popups or modals). Panels and fixed areas re-register on the same frame and the
/// requested repaint settles hit-testing immediately; Elite Nexus has no draggable `egui::Window`s whose positions need
/// to survive.
/// How many egui layers can accumulate before an idle prune resets `Memory::areas` (the main panels, toasts and
/// popups are well under this; hovered row tooltips accumulate past it).
const AREA_PRUNE_ABOVE: usize = 24;

fn prune_stale_areas(ctx: &egui::Context, raw_input: &egui::RawInput, last: &mut Instant) -> bool {
    if raw_input.viewport_id != egui::ViewportId::ROOT || last.elapsed() < AREA_PRUNE_EVERY || !raw_input.events.is_empty() {
        return false;
    }
    if ctx.input(|i| i.pointer.any_down()) || egui::Popup::is_any_open(ctx) || ctx.memory(|m| m.top_modal_layer().is_some()) {
        return false;
    }
    if ctx.memory(|m| m.layer_ids().len()) <= AREA_PRUNE_ABOVE {
        *last = Instant::now();
        return false;
    }
    ctx.memory_mut(|m| m.reset_areas());
    *last = Instant::now();
    ctx.request_repaint();
    true
}

#[cfg(test)]
mod tests {
    use super::jumped;

    /// The header bar shows a line with the commander's own figures beside the title, never one that only says what
    /// the page is: that one is the title's tooltip, always, also on a page that shows figures.
    #[test]
    fn a_title_line_that_only_says_what_the_page_is_lives_in_its_tooltip() {
        use super::{page_about, title_line, Page};
        let about = page_about(Page::Market);
        assert_eq!(title_line(about, about), ("", about));
        // Navigation following a route: the route beside the title, what the page is in the tooltip.
        let nav = page_about(Page::Navigation);
        assert_eq!(title_line("To Colonia · 12 jumps", nav), ("To Colonia · 12 jumps", nav));
        // The Dashboard has figures and nothing to explain: no tooltip.
        assert_eq!(title_line("Docked at TCG BARBAROS in Orrere", page_about(Page::Dashboard)), ("Docked at TCG BARBAROS in Orrere", ""));
        // Settings that can't save says so beside its title (the app passes no tooltip then).
        assert_eq!(title_line("Changes aren't saved this run", ""), ("Changes aren't saved this run", ""));
        assert_eq!(title_line("", ""), ("", ""));
    }

    /// One row or two is decided with the capsule at its widest, so the feed connecting ("EDDN connecting") and then showing its
    /// rate and trend line, or the credits and uploads gaining a digit, never changes the bar's height. The case: a page
    /// whose bar fits on one row while the feed connects and wouldn't once the rate shows.
    #[test]
    fn the_header_bar_keeps_its_rows_whatever_the_feed_is_doing() {
        use super::{capsule_room, capsule_width, feed_item, widest_count, widest_feed_item, CapItem, FeedState, CAP_FIGURE, CAP_TEXT, CAP_UNIT};
        use std::collections::VecDeque;
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let item = |text: &str| CapItem::new(&[(text, CAP_FIGURE), (" Cr", CAP_UNIT)]);
        let state = || CapItem::new(&[("Live", CAP_TEXT)]).dot(crate::theme::pal::GOOD);
        let trend: VecDeque<f64> = (0..20).map(|i| f64::from(i % 7) * 10.0).collect();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let now = |feed: CapItem| capsule_width(ui, &[item("27,625,680,057"), feed, state()]);
            let connecting = now(feed_item(FeedState::Connecting { again: false }, 0, &trend, 0));
            let busy = now(feed_item(FeedState::Live, 4_821, &trend, 0));
            let quiet = now(feed_item(FeedState::Live, 7, &VecDeque::new(), 0));
            // The stream silent: "EDDN quiet" with the line falling to zero, or catching up after offline time.
            let silent = now(feed_item(FeedState::Quiet { since_unix_ms: 1_800_000_000_000, heard: true }, 0, &trend, 0));
            let catching_up = now(feed_item(FeedState::CatchingUp, 0, &trend, 0));
            let room = capsule_room(ui, vec![item(&nexus_data::names::group_digits(widest_count(27_625_680_057, 99_999_999_999))), widest_feed_item(), state()]);
            assert!(busy > connecting + 40.0, "the edge case: connecting {connecting}, busy {busy}");
            for w in [connecting, busy, quiet, silent, catching_up] {
                assert!(w <= room, "{w} > room {room}");
            }
            // Room for everything else plus the capsule, in a window where the capsule as it is now flips the answer.
            let rest = 1_200.0;
            let bar = rest + connecting + 10.0;
            assert!(crate::widgets::bar_one_row(rest + connecting, bar, None));
            assert!(!crate::widgets::bar_one_row(rest + busy, bar, None));
            let mut rows = Vec::new();
            let mut was = None;
            for _feed in [connecting, busy, connecting, quiet, busy] {
                let one = crate::widgets::bar_one_row(rest + room, bar, was);
                was = Some(one);
                rows.push(one);
            }
            assert!(rows.iter().all(|r| *r == rows[0]), "{rows:?}");
            // A credit balance that gains a digit stays inside the room too.
            assert_eq!(widest_count(27_625_680_057, 99_999_999_999), 276_256_800_579);
            assert_eq!(widest_count(1_000, 99_999_999_999), 99_999_999_999);
            assert_eq!(widest_count(-5, 99_999), 99_999);
            let richer = capsule_width(ui, &[item("276,256,800,570"), feed_item(FeedState::Live, 4_821, &trend, 0), state()]);
            assert!(richer <= room, "{richer} > room {room}");
        });
        out.textures_delta.clear();
    }

    /// The line beside the title counts as `BAR_LINE_ROOM` whatever it says: Exploration's line changing when its data
    /// is sold keeps the bar's rows, at every window width. The room holds the lines the pages with tabs usually write.
    #[test]
    fn the_header_bar_keeps_its_rows_whatever_the_line_says() {
        use super::{bar_need, BAR_LINE_GAP, BAR_LINE_ROOM};
        use crate::theme::role;
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let width = |t: &str| ui.painter().layout_no_wrap(t.to_owned(), role::SECONDARY.font(), role::SECONDARY.color).size().x;
            let short = "1,234 systems explored · 12 with unsold data, 45.2M";
            let long = "12,345 systems explored · all sold, the last on 03 Dec for 120.5M";
            for fits in ["Exobiologist: Elite V", "26 engineers unlocked", "12 ships", "Combat rank: Elite V", short] {
                assert!(width(fits) <= BAR_LINE_ROOM, "{fits}: {}", width(fits));
            }
            assert!(width(long) > BAR_LINE_ROOM, "the long line: {}", width(long));
            // The page asks the same of the bar whichever line it shows (the line's room, not its width) ...
            let line = BAR_LINE_GAP + BAR_LINE_ROOM;
            let need = bar_need(110.0, line, 520.0, 380.0, 80.0);
            // ... so at every width, through a sale and back, its rows hold still.
            for room in [need - 30.0, need - 1.0, need, need + 10.0, need + 30.0] {
                let mut was = None;
                let mut rows = Vec::new();
                for _shown in [short, long, short, long] {
                    let one = crate::widgets::bar_one_row(need, room, was);
                    was = Some(one);
                    rows.push(one);
                }
                assert!(rows.iter().all(|r| *r == rows[0]), "at {room}: {rows:?}");
            }
            // Counted at its width it would flip: one row with the short line, two with the long one.
            let at = |t: &str| bar_need(110.0, BAR_LINE_GAP + width(t), 520.0, 380.0, 80.0);
            let room = at(short) + 1.0;
            assert!(crate::widgets::bar_one_row(at(short), room, None) && !crate::widgets::bar_one_row(at(long), room, Some(true)));
        });
        out.textures_delta.clear();
    }

    /// The next system goes on the clipboard after a jump: not after the journals are read again, nor when another
    /// commander with more jumps is loaded.
    #[test]
    fn a_jump_is_one_more_by_the_same_commander() {
        let mut last = None;
        assert!(!jumped(&mut last, "F1", 120), "the first look only counts");
        assert!(!jumped(&mut last, "F1", 120));
        assert!(jumped(&mut last, "F1", 121), "a jump");
        assert!(!jumped(&mut last, "F2", 900), "another commander with more jumps");
        assert!(!jumped(&mut last, "F1", 121), "back to the first: its count starts again");
        assert!(jumped(&mut last, "F1", 122));
        // Reload journals or another journal folder: the app forgets the count.
        last = None;
        assert!(!jumped(&mut last, "F1", 5000), "another folder's journals, with more jumps");
    }

    /// A saved Market "Hotspots" tab opens Mining › Ring hotspots once: the prefs the Market page then keeps (and
    /// saves) no longer hold it. A page or tab asked for on the command line, or another saved page, is left alone.
    #[test]
    fn a_saved_hotspots_tab_opens_mining_once() {
        use super::Page;
        use crate::pages::market::{MarketPrefs, MarketUi, Tab};
        let saved = MarketPrefs { tab: Tab::Hotspots, ..Default::default() };
        assert!(super::hotspots_moved(&saved, Page::Market, false));
        assert!(!super::hotspots_moved(&saved, Page::Market, true), "--page Market stays on Market");
        assert!(!super::hotspots_moved(&saved, Page::Exploration, false));
        let kept = MarketUi::new(saved).prefs;
        assert_eq!(kept.tab, Tab::Commodity);
        assert!(!super::hotspots_moved(&kept, Page::Market, false), "the next start opens Market as saved");
    }

    /// How many rows of tabs the Roomy header gives Market's 10 tabs `w` wide, and how far down the content starts
    /// under them (from the tabs' top).
    fn roomy_rows(ctx: &egui::Context, w: f32) -> (usize, f32) {
        let tabs = crate::widgets::bar_tabs(&crate::pages::market::TABS, crate::pages::market::TABS[0].0);
        let mut got = (0, 0.0);
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            // Roomy is never compact: no More, whatever the window.
            crate::widgets::set_compact(ui.ctx(), false);
            let top = ui.cursor().top();
            let bottom = super::roomy_tabs(ui, &tabs, w);
            got = (((bottom - top) / 40.0).round() as usize, ui.cursor().top() - top);
        });
        out.textures_delta.clear();
        got
    }

    /// Roomy's tabs wrap onto as many rows as they need, never More, and their rows follow the width alone: a window
    /// dragged narrower and wider gets the same rows at the same width, fewer (never more) as it widens. The content
    /// starts one gap under the last row.
    #[test]
    fn roomy_tabs_wrap_by_the_width_alone() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let widths: Vec<f32> = (40..=170).map(|n| n as f32 * 10.0).collect();
        let first: Vec<usize> = widths.iter().map(|w| roomy_rows(&ctx, *w).0).collect();
        // Wider never means more rows.
        assert!(first.windows(2).all(|p| p[1] <= p[0]), "{first:?}");
        // Market on one row in a wide window, on several in a narrow one (1000x760: 862 points beside the rail).
        assert_eq!(roomy_rows(&ctx, 1500.0).0, 1);
        assert!(roomy_rows(&ctx, 862.0).0 >= 2, "{}", roomy_rows(&ctx, 862.0).0);
        assert!(roomy_rows(&ctx, 400.0).0 >= 3);
        // Dragged back and forth: the same width, the same rows.
        for _ in 0..2 {
            let back: Vec<usize> = widths.iter().rev().map(|w| roomy_rows(&ctx, *w).0).collect();
            assert_eq!(back.iter().rev().copied().collect::<Vec<_>>(), first);
        }
        // The content starts 16 under the tabs, whatever their rows.
        for w in [400.0, 862.0, 1500.0] {
            let (rows, used) = roomy_rows(&ctx, w);
            assert_eq!(used, rows as f32 * 40.0 + crate::widgets::GAP, "at {w}");
        }
        // The title block is the same height on every page, line or not.
        assert_eq!(super::roomy_head_h(), crate::theme::role::PAGE_TITLE.line + super::ROOMY_LINE_GAP + crate::theme::role::BODY.line);
    }

    /// A tab clicked in the Roomy header, on its second row too, reaches the page's `page_tabs` in the same frame,
    /// which then draws nothing and takes no room.
    #[test]
    fn roomy_tab_click_reaches_the_page_in_the_same_frame() {
        use crate::pages::market::{Tab, TABS};
        use egui::{Event, PointerButton, Pos2};
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let tabs = crate::widgets::bar_tabs(&TABS, Tab::Database);
        // Narrow, so the tabs wrap: the click goes to the first tab of the second row.
        let w = 600.0;
        let at = Pos2::new(10.0, 40.0 + 20.0);
        let mut got = Vec::new();
        let input = |events: Vec<Event>| egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(800.0, 600.0))),
            events,
            ..Default::default()
        };
        let press = |pressed| Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Default::default() };
        for events in [vec![], vec![Event::PointerMoved(at), press(true)], vec![press(false)]] {
            let mut out = ctx.run_ui(input(events), |ui| {
                crate::widgets::clear_bar_click(ui.ctx());
                crate::widgets::set_compact(ui.ctx(), false);
                ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                let tabs_top = ui.cursor().top();
                let _ = super::roomy_tabs(ui, &tabs, w);
                let before = ui.cursor().top();
                let clicked = crate::widgets::page_tabs(ui, Tab::Database, &TABS);
                assert_eq!(ui.cursor().top(), before, "page_tabs took room under the header's tabs");
                got.push((clicked, tabs_top));
            });
            out.textures_delta.clear();
        }
        let clicked = got.last().and_then(|g| g.0);
        assert!(clicked.is_some(), "{:?}", got.iter().map(|g| g.0.is_some()).collect::<Vec<_>>());
        // Not the first row's first tab: the click landed on the second row.
        assert_ne!(clicked, Some(TABS[0].0));
        assert_eq!(got[0].0, None);
        assert_eq!(got[1].0, None, "a press alone isn't a click");
    }

    /// Idle pruning clears accumulated tooltip areas from egui's memory so `Areas::order` and `ui-state.ron` stay
    /// bounded across long sessions, and never runs while user events are pending.
    #[test]
    fn idle_area_prune_drops_accumulated_tooltips() {
        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0));
        // Hover 40 distinct widgets so egui records 40 tooltip areas in `Memory::areas`.
        let mut t = 0.0;
        for i in 0..40 {
            let mut center = egui::pos2(20.0, 20.0);
            for step in 0..3 {
                t += if step == 2 { 1.0 } else { 0.01 };
                let events = if step == 1 { vec![egui::Event::PointerMoved(center)] } else { Vec::new() };
                let input = egui::RawInput { screen_rect: Some(screen), time: Some(t), events, ..Default::default() };
                let mut out = ctx.run_ui(input, |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        ui.push_id(i, |ui| {
                            let r = ui.button(format!("row {i}")).on_hover_text(format!("tip {i}"));
                            center = r.rect.center();
                        });
                    });
                });
                out.textures_delta.clear();
            }
        }
        let layers_before = ctx.memory(|m| m.layer_ids().len());
        assert!(layers_before > super::AREA_PRUNE_ABOVE, "expected tooltips to accumulate layers, got {layers_before}");
        let before = ctx.memory(|m| ron::to_string(m).expect("ron").len());
        let mut last = std::time::Instant::now() - super::AREA_PRUNE_EVERY - std::time::Duration::from_secs(1);
        // With a pending event, pruning waits.
        let busy = egui::RawInput { events: vec![egui::Event::PointerMoved(egui::pos2(1.0, 1.0))], ..Default::default() };
        assert!(!super::prune_stale_areas(&ctx, &busy, &mut last));
        // On an idle root frame (no events, no popup), pruning resets accumulated tooltip areas.
        let idle = egui::RawInput { screen_rect: Some(screen), time: Some(t + 1.0), ..Default::default() };
        assert!(super::prune_stale_areas(&ctx, &idle, &mut last));
        let mut out = ctx.run_ui(idle, |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                ui.label("steady");
            });
        });
        out.textures_delta.clear();
        let layers_after = ctx.memory(|m| m.layer_ids().len());
        let after = ctx.memory(|m| ron::to_string(m).expect("ron").len());
        assert!(layers_after <= 4, "expected stale tooltip layers dropped: before={layers_before}, after={layers_after}");
        assert!(after < before / 2, "expected Memory RON to shrink after pruning: before={before}, after={after}");
    }
}

