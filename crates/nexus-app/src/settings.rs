//! Persistent user settings (JSON in the data directory).

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Override for the journal folder (None = auto-detect Saved Games).
    pub journal_dir: Option<PathBuf>,
    /// The game's folder (None = found automatically): HUD & cockpit and Bindings' built-in presets use it.
    pub game_dir: Option<PathBuf>,
    /// Speak alerts out loud.
    pub tts_enabled: bool,
    /// 0 = low .. 3 = critical: minimum priority that gets spoken.
    pub tts_min_priority: u8,
    /// Settings › Voice › Speak these: the topics switched away from their default ([`nexus_model::TOPICS`]), by key.
    /// Only those are kept, so a file without it speaks as before; keys this version doesn't know are left alone and
    /// a value that isn't true or false is skipped.
    #[serde(deserialize_with = "lenient_topics", skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub tts_topics: std::collections::BTreeMap<String, bool>,
    pub tts_rate: f32,
    pub tts_volume: f32,
    pub flight_sounds: crate::flight_audio::Sounds,
    /// Windows: the speech engine that speaks.
    pub tts_engine: crate::tts::EngineKind,
    /// Windows: the engine's id for the voice. Empty = the engine's default voice.
    pub tts_voice: String,
    pub recognition: crate::recognition::RecognitionSettings,
    /// Read within the field's range (2 to 30 s): a hand-edited huge value would overflow a `Duration`.
    #[serde(deserialize_with = "clamped_toast_seconds")]
    pub toast_seconds: f32,
    /// Read within egui's own zoom range ([`UI_SCALE_RANGE`]), so a hand-edited value can't break the window.
    #[serde(deserialize_with = "clamped_ui_scale")]
    pub ui_scale: f32,
    /// Settings › Display › Header and tabs: the header bar (Compact, the default) or the tall header (Roomy).
    pub header: HeaderSize,
    /// Settings › Display › Sidebar, and the arrow on the sidebar's edge: page names, icons only, or by the window.
    pub sidebar: SidebarSize,
    /// Exploration: bodies worth at least this (mapped) are highlighted and announced. Read within the page's own range
    /// ([`HIGH_VALUE_RANGE`]), so a hand-edited 0 can't make every scanned body an alert.
    #[serde(deserialize_with = "clamped_high_value")]
    pub high_value_threshold: i64,
    /// Copy the next route system to the clipboard after each jump.
    pub auto_copy_next_system: bool,
    /// Switch pages by itself as the commander flies: Exploration while flying a system, Exobiology near a
    /// planet with life still to analyse, Navigation in the galaxy map, while a jump charges or when the
    /// system is done. Only while on one of those three pages.
    pub auto_page: bool,
    /// Altitude (km) below which Follow my flight treats the commander as exploring the planet rather than
    /// the system (150 km by default).
    pub auto_page_altitude_km: f32,
    /// Exploration › Current system lists, in an unpopulated system you're in, the planets and moons others have shared
    /// that you haven't scanned yet (asks Spansh and EDGalaxyData). Off by default.
    pub known_bodies: bool,
    pub accounts: Accounts,
    /// The first-run welcome has been completed.
    pub welcomed: bool,
    /// Engineering wishlist (blueprint planner).
    pub wishlist: Vec<WishItem>,
    /// Engineering: the rolls the Blueprint planner plans at each grade.
    pub engineering: crate::pages::engineering::EngineeringPrefs,
    /// Market price alerts, checked against every live market update.
    pub price_watches: Vec<PriceWatch>,
    /// The "Ask" assistant's model service.
    pub ai: AiSettings,
    /// HUD colour themes the commander saved (HUD colours page).
    pub hud_themes: Vec<HudTheme>,
    /// The Market page's last searches and filters.
    pub market: crate::pages::market::MarketPrefs,
    /// The carrier the Fleet carrier page and the carrier planner show, for commanders with both
    /// their own and a squadron carrier.
    pub carrier: nexus_model::carrier::CarrierKind,
    /// The commander's corrections to their carriers' holds (Fleet carrier › Cargo), by carrier id.
    pub carrier_hold: std::collections::BTreeMap<u64, nexus_model::carrier::HoldCorrection>,
    /// Colonisation: hidden depots, which groups are open.
    pub colonisation: crate::pages::colonisation::ColonisationPrefs,
    /// Community goals: what a goal asks for, as confirmed on the page.
    pub community_goals: crate::pages::community_goals::CgPrefs,
    /// BGS & Powerplay: the period shown and the tick hour.
    pub bgs: crate::pages::bgs::BgsPrefs,
    /// Missions: how far each commander cleared the recent mission history.
    pub missions: crate::pages::missions::MissionsPrefs,
    /// Exobiology: how far each commander cleared the unsold Vista Genomics list.
    pub exobio: crate::pages::exobio::ExobioPrefs,
    /// Mining: the deposits the Rhino refined at (positions exist only live), notes on mining locations.
    pub mining: crate::pages::mining::MiningPrefs,
    /// The overlay: the island at the top of the game's screen.
    pub overlay: crate::overlay::window::OverlayPrefs,
    /// The game's screenshots saved again as PNG (off by default: it writes to the player's Pictures folder).
    pub screenshots: crate::screenshots::ScreenshotPrefs,
    /// Settings › About › Updates: the checks (on by default), a skipped version, the version that ran last.
    pub updates: crate::update::UpdatePrefs,
    /// Explanations and info banners closed, and Settings › Display › Hide explanations (texts.rs).
    pub texts: crate::texts::TextPrefs,
    /// Hide to the system tray (Windows) or Dock (macOS) when closing the window instead of quitting (off by default).
    pub close_to_tray: bool,
    /// Seasonal Christmas effects (20 December – 2 January; on by default, pauses automatically in the background).
    pub christmas_effects: bool,
}

/// A named HUD colour matrix.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct HudTheme {
    pub name: String,
    pub matrix: nexus_hud::HudMatrix,
}

/// Which model answers "Ask" questions. The key is DPAPI-sealed (see secrets.rs).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AiSettings {
    pub provider: nexus_ai::ProviderKind,
    pub api_key: String,
    /// Empty = automatic (the cheapest suitable model the service offers).
    pub model: String,
    /// Empty = the provider's default address (needed only for "Other").
    pub base_url: String,
    /// AI agents on this computer (MCP clients such as Claude Code) may use the read-only tools: off until switched on.
    pub agents: bool,
}

impl AiSettings {
    /// The provider configuration with the key unsealed (for one request; never logged). A local model gets no key.
    pub fn provider(&self) -> nexus_ai::ProviderConfig {
        let api_key = if self.provider.needs_key() { crate::secrets::open(&self.api_key) } else { String::new() };
        nexus_ai::ProviderConfig { kind: self.provider, api_key, model: self.model.trim().to_string(), base_url: self.base_url.trim().to_string() }
    }

    /// Where questions go: the address set, else the provider's own (a local model's is on this computer).
    pub fn address(&self) -> String {
        nexus_ai::ProviderConfig { kind: self.provider, base_url: self.base_url.clone(), ..Default::default() }.base_url()
    }

    /// A key is saved where the provider needs one.
    pub fn is_ready(&self) -> bool {
        !self.provider.needs_key() || !self.api_key.is_empty()
    }

    /// Picks the provider. The key, address and model belonged to the one before: a key is only ever sent to the
    /// service it was saved for, so another provider starts without one. Picking the one set changes nothing. True
    /// when it changed.
    pub fn set_provider(&mut self, kind: nexus_ai::ProviderKind) -> bool {
        if kind == self.provider {
            return false;
        }
        self.provider = kind;
        self.api_key.clear();
        self.base_url.clear();
        self.model.clear();
        true
    }

    /// The address was edited, from `before`: a saved key goes with the service it was saved for, so it's removed
    /// when the scheme, host or port now differ (a new path keeps it). An address with no host yet (empty, or without
    /// a scheme) had no service to belong to: the key stays for the address being entered. True when it was removed.
    pub fn address_edited(&mut self, before: &str) -> bool {
        if self.api_key.is_empty() {
            return false;
        }
        let Some(was) = nexus_ai::origin(before) else { return false };
        if nexus_ai::origin(&self.base_url) == Some(was) {
            return false;
        }
        self.api_key.clear();
        true
    }

    /// Drops a key kept beside a provider that takes none (a local model): earlier versions kept the key when the
    /// provider changed, and sent it along to the local model's address. True when one was dropped.
    pub fn forget_stray_key(&mut self) -> bool {
        if self.provider.needs_key() || self.api_key.is_empty() {
            return false;
        }
        self.api_key.clear();
        true
    }
}

/// The page header (Settings › Display › Header and tabs). Compact, the default: the header bar, the title with the
/// page's tabs as pills in one panel, tighter with More in a small window ([`HeaderSize::compact`]). Roomy: a 28-pt
/// title over its line, the page's tabs under it as underline tabs that wrap onto as many rows as they need.
/// Files from before 0.9.0-beta.2 may say "automatic" (what Compact does now): that, and any value this version
/// doesn't know, reads as Compact.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HeaderSize {
    Roomy,
    /// Last, so that "automatic" and any value this version doesn't know read as the bar.
    #[default]
    #[serde(other)]
    Compact,
}

impl HeaderSize {
    /// The bar is compact in a window less than this many points wide: the 10 tabs of Market don't fit on one row
    /// beside the sidebar there, and the bar's capsule crowds the title.
    pub const COMPACT_BELOW_WIDTH: f32 = 1200.0;
    /// The bar is compact in a window less than this many points high: a 1366x768 or 1440x900 screen less its
    /// taskbar and title bar.
    pub const COMPACT_BELOW_HEIGHT: f32 = 900.0;

    /// Whether the header and tabs are compact in a window `window` points big: the bar in a small window, Roomy never.
    /// Points, not pixels: text at 125 % leaves fewer points, so it counts as a smaller window. The answer depends on
    /// the size alone, so it can't flip back and forth while the window is dragged.
    pub fn compact(self, window: egui::Vec2) -> bool {
        match self {
            HeaderSize::Roomy => false,
            HeaderSize::Compact => window.x < Self::COMPACT_BELOW_WIDTH || window.y < Self::COMPACT_BELOW_HEIGHT,
        }
    }
}

/// The sidebar: the pages with their names (Full, 248 pt) or a rail of icons (Icons, 68 pt). Automatic shows the rail in
/// a narrow window ([`SidebarSize::full`]). The arrow on the sidebar's edge picks Full or Icons; Automatic comes back
/// only through Settings › Display.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SidebarSize {
    Full,
    Icons,
    /// Last, so that a value this version doesn't know reads as Automatic.
    #[default]
    #[serde(other)]
    Automatic,
}

impl SidebarSize {
    /// Automatic shows the icon rail in a window less than this many points wide.
    pub const ICONS_BELOW_WIDTH: f32 = 1180.0;

    /// Whether the sidebar shows the pages' names in a window `width` points wide.
    pub fn full(self, width: f32) -> bool {
        match self {
            SidebarSize::Full => true,
            SidebarSize::Icons => false,
            SidebarSize::Automatic => width >= Self::ICONS_BELOW_WIDTH,
        }
    }

    /// What the arrow on the sidebar's edge sets: the opposite of what shows (`full`), whatever the window's size.
    pub fn toggled(full: bool) -> SidebarSize {
        if full { SidebarSize::Icons } else { SidebarSize::Full }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WishItem {
    pub label: String,
    pub blueprint: String,
    pub module: String,
    pub from: u8,
    pub to: u8,
    /// The same rolls at every grade, as items were planned before each grade had its own; read for those. New items
    /// keep their largest grade's here, so an older Elite Nexus reading the file plans at least one module's rolls (it
    /// doesn't know about `modules`).
    pub rolls: u32,
    /// Rolls at each grade, G1 first; all 0 in items saved before each grade had its own.
    pub grade_rolls: [u32; 5],
    /// How many modules get the blueprint (four hull reinforcement packages); 0 in items saved before, meaning one.
    pub modules: u32,
    pub experimental: Option<String>,
}

impl WishItem {
    /// The most rolls an item plans at a grade: the old planner went up to 10 (a grade takes at most 5 now).
    const MOST_ROLLS: u32 = 10;

    /// The rolls planned at each grade, G1 first, each from 1 to 10 (a hand-edited file may say anything).
    pub fn rolls_by_grade(&self) -> [u32; 5] {
        let rolls = if self.grade_rolls.iter().any(|&n| n > 0) { self.grade_rolls } else { [self.rolls; 5] };
        rolls.map(|n| n.clamp(1, Self::MOST_ROLLS))
    }

    /// How many modules get it, from 1 to the planner's most.
    pub fn module_count(&self) -> u32 {
        self.modules.clamp(1, crate::pages::engineering::MAX_MODULES)
    }
}

/// "Tell me when …": a market rule checked against every live market update.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PriceWatch {
    /// Display name or symbol (`Tritium`, `lowtemperaturediamond`).
    pub commodity: String,
    /// true: a station pays at least `price` (for selling); false: sells for at most `price`.
    pub sell: bool,
    pub price: i64,
    /// From the current position; 0 = anywhere.
    pub max_ly: f64,
    pub min_pad: Option<char>,
    pub carriers: bool,
    /// Also fire on fleet carriers restricted to owner/friends/squadron.
    pub restricted_carriers: bool,
    /// Minimum demand (selling) or stock (buying).
    pub min_qty: i64,
    pub enabled: bool,
}

impl Default for PriceWatch {
    fn default() -> Self {
        PriceWatch { commodity: "Tritium".into(), sell: true, price: 50_000, max_ly: 50.0, min_pad: Some('L'), carriers: false, restricted_carriers: false, min_qty: 100, enabled: true }
    }
}

/// Website/service connections. Secrets are DPAPI-sealed (see secrets.rs).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Accounts {
    /// Contribute market/outfitting/shipyard/exploration data to EDDN (opt-in).
    pub eddn_upload: bool,
    /// Send to EDDN's /test schemas only (for verifying the setup).
    pub eddn_test_mode: bool,
    /// Receive the live EDDN market feed into the local galaxy database.
    pub eddn_listen: bool,
    /// Troubleshooting fallback: connect directly to EDDN's ZeroMQ stream instead of the RogueBeacon relay.
    pub eddn_direct_fallback: bool,
    /// Fetch the market data missed while Elite Nexus was closed when it starts (off: a run starts from now).
    pub eddn_catch_up: bool,
    pub edsm_enabled: bool,
    pub edsm_commander: String,
    pub edsm_api_key: String,
    pub inara_enabled: bool,
    pub inara_api_key: String,
    pub edastro_enabled: bool,
    /// EDDN sharing paused by the commander (the header's Pause button).
    pub eddn_paused: bool,
    /// The same pause for EDSM, Inara and EDAstro (Accounts & sync, or the header's button for all of them).
    pub edsm_paused: bool,
    pub inara_paused: bool,
    pub edastro_paused: bool,
}

impl Accounts {
    /// The upload services switched on (EDSM and Inara with their keys saved), each with whether it's paused.
    pub fn uploads(&self) -> Vec<(&'static str, bool)> {
        let mut on = Vec::new();
        if self.eddn_upload {
            on.push(("EDDN", self.eddn_paused));
        }
        if self.edsm_enabled && !self.edsm_api_key.is_empty() && !self.edsm_commander.trim().is_empty() {
            on.push(("EDSM", self.edsm_paused));
        }
        if self.inara_enabled && !self.inara_api_key.is_empty() {
            on.push(("Inara", self.inara_paused));
        }
        if self.edastro_enabled {
            on.push(("EDAstro", self.edastro_paused));
        }
        on
    }

    /// Pauses or resumes every upload service that's on (the header's button).
    pub fn pause_uploads(&mut self, pause: bool) {
        for (name, _) in self.uploads() {
            match name {
                "EDDN" => self.eddn_paused = pause,
                "EDSM" => self.edsm_paused = pause,
                "Inara" => self.inara_paused = pause,
                _ => self.edastro_paused = pause,
            }
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            journal_dir: None,
            game_dir: None,
            tts_enabled: true,
            tts_min_priority: 1,
            tts_topics: Default::default(),
            tts_rate: 1.0,
            tts_volume: 0.9,
            flight_sounds: Default::default(),
            tts_engine: Default::default(),
            tts_voice: String::new(),
            recognition: Default::default(),
            toast_seconds: 7.0,
            ui_scale: 1.0,
            header: HeaderSize::Compact,
            sidebar: SidebarSize::Automatic,
            high_value_threshold: 1_000_000,
            auto_copy_next_system: true,
            auto_page: false,
            auto_page_altitude_km: 150.0,
            known_bodies: false,
            accounts: Accounts { eddn_listen: true, ..Default::default() },
            welcomed: false,
            wishlist: Vec::new(),
            engineering: Default::default(),
            price_watches: Vec::new(),
            ai: AiSettings::default(),
            hud_themes: Vec::new(),
            market: Default::default(),
            carrier: Default::default(),
            carrier_hold: Default::default(),
            colonisation: Default::default(),
        community_goals: Default::default(),
            bgs: Default::default(),
            missions: Default::default(),
            exobio: Default::default(),
            mining: Default::default(),
            overlay: Default::default(),
            screenshots: Default::default(),
            updates: Default::default(),
            texts: Default::default(),
            close_to_tray: false,
            christmas_effects: true,
        }
    }
}

/// What was wrong with settings.json at start (see [`Settings::load`]), for the banner that says so.
#[derive(Debug, Clone, Default)]
pub struct LoadProblem {
    /// What went wrong and what was kept, in plain words.
    pub what: String,
    /// Off when the file couldn't be read, or couldn't be copied aside: nothing is saved this run, so the file stays
    /// as it is.
    pub can_save: bool,
}

/// A priority as Settings › Voice › Speak from priority counts it: 0 = Low .. 3 = Critical.
pub fn priority_level(p: nexus_model::Priority) -> u8 {
    match p {
        nexus_model::Priority::Low => 0,
        nexus_model::Priority::Normal => 1,
        nexus_model::Priority::High => 2,
        nexus_model::Priority::Critical => 3,
    }
}

/// Settings › Exploration › High-value body's range in credits (0.1 to 10 M Cr), as its field allows.
pub const HIGH_VALUE_RANGE: std::ops::RangeInclusive<i64> = 100_000..=10_000_000;

/// [`Settings::high_value_threshold`] as saved, kept within [`HIGH_VALUE_RANGE`].
fn clamped_high_value<'de, D: serde::Deserializer<'de>>(d: D) -> Result<i64, D::Error> {
    let v = i64::deserialize(d)?;
    Ok(v.clamp(*HIGH_VALUE_RANGE.start(), *HIGH_VALUE_RANGE.end()))
}

/// Settings › Notifications › Banners stay for: the field's range in seconds.
pub const TOAST_SECONDS_RANGE: std::ops::RangeInclusive<f32> = 2.0..=30.0;

/// "Text and controls size" as egui's Ctrl +/− can set it (0.2 to 5).
pub const UI_SCALE_RANGE: std::ops::RangeInclusive<f32> = 0.2..=5.0;

/// A saved number kept within a range; one that isn't finite gives the default.
fn within(v: f32, range: &std::ops::RangeInclusive<f32>, default: f32) -> f32 {
    if v.is_finite() { v.clamp(*range.start(), *range.end()) } else { default }
}

/// [`Settings::toast_seconds`] as saved, kept within [`TOAST_SECONDS_RANGE`].
fn clamped_toast_seconds<'de, D: serde::Deserializer<'de>>(d: D) -> Result<f32, D::Error> {
    Ok(within(f32::deserialize(d)?, &TOAST_SECONDS_RANGE, 7.0))
}

/// [`Settings::ui_scale`] as saved, kept within [`UI_SCALE_RANGE`].
fn clamped_ui_scale<'de, D: serde::Deserializer<'de>>(d: D) -> Result<f32, D::Error> {
    Ok(within(f32::deserialize(d)?, &UI_SCALE_RANGE, 1.0))
}

/// [`Settings::tts_topics`] as saved: the entries that are true or false, whatever else the map holds.
fn lenient_topics<'de, D: serde::Deserializer<'de>>(d: D) -> Result<std::collections::BTreeMap<String, bool>, D::Error> {
    let map: std::collections::BTreeMap<String, serde_json::Value> = match serde_json::Value::deserialize(d)? {
        serde_json::Value::Object(m) => m.into_iter().collect(),
        _ => Default::default(),
    };
    Ok(map.into_iter().filter_map(|(k, v)| v.as_bool().map(|b| (k, b))).collect())
}

impl Settings {
    /// Whether an alert is spoken (the app's mute aside): voice is on, the alert has words to say, it is at least as
    /// important as Speak from priority, and what it's about is switched on in Speak these (either of its topics, when
    /// it has two).
    pub fn speaks(&self, a: &nexus_model::Alert) -> bool {
        self.tts_enabled && a.speech.is_some() && priority_level(a.priority) >= self.tts_min_priority && a.topics().any(|t| self.topic_on(t))
    }

    /// Whether a topic is switched on in Speak these: its default unless the commander changed it. An alert with no
    /// topic of its own follows Speak from priority alone.
    pub fn topic_on(&self, t: nexus_model::Topic) -> bool {
        match t.info() {
            Some(i) => self.tts_topics.get(i.key).copied().unwrap_or(i.default),
            None => true,
        }
    }

    /// Switches a topic, keeping only what differs from its default.
    pub fn set_topic(&mut self, t: nexus_model::Topic, on: bool) {
        let Some(i) = t.info() else { return };
        if on == i.default {
            self.tts_topics.remove(i.key);
        } else {
            self.tts_topics.insert(i.key.to_string(), on);
        }
    }

    /// Reads settings.json; a missing file gives the defaults. A file that can't be used as it is never means a
    /// silent start from scratch (settings are saved every half minute, which would overwrite it): it's copied
    /// aside first, every setting that still reads is kept (from a file that isn't valid JSON at all, the API keys),
    /// and the problem says what happened. A file that can't even be read isn't saved over this run.
    pub fn load(dir: &Path) -> (Self, Option<LoadProblem>) {
        let (mut settings, problem) = Self::load_file(dir);
        // An Ask key beside a provider that takes none can't have been saved for it: it isn't kept to be sent anywhere.
        settings.ai.forget_stray_key();
        (settings, problem)
    }

    /// [`Settings::load`] as the file has it.
    fn load_file(dir: &Path) -> (Self, Option<LoadProblem>) {
        let path = dir.join("settings.json");
        let bytes = match std::fs::read(&path) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return (Settings::default(), None),
            Err(e) => {
                tracing::warn!("settings.json can't be read: {e}");
                let what = format!("Elite Nexus couldn't read settings.json ({e}). It started with the default settings and won't save over that file this time; restart it to try again.");
                // Not a first start: no welcome.
                return (Settings { welcomed: true, ..Settings::default() }, Some(LoadProblem { what, ..Default::default() }));
            }
        };
        let text = String::from_utf8_lossy(&bytes);
        let utf8 = matches!(text, std::borrow::Cow::Borrowed(_));
        // (settings, what happened, advice for the end of the message)
        let (mut settings, mut what, advice) = match serde_json::from_str::<Settings>(&text) {
            Ok(s) if utf8 => return (s, None),
            Ok(s) => (s, "settings.json isn't UTF-8 text (an editor saved it in another encoding), so letters outside English in it may have been replaced.".to_string(), ""),
            Err(e) => match serde_json::from_str::<serde_json::Value>(&text) {
                // Valid JSON, but some settings have the wrong type: keep all the others.
                Ok(v) => {
                    let (s, dropped) = salvage(v);
                    let names: Vec<&str> = dropped.iter().map(String::as_str).collect();
                    let what = match names.len() {
                        0 => format!("settings.json couldn't be read ({e}), so Elite Nexus started with the default settings."),
                        n => format!("Some settings in settings.json couldn't be read ({e}): {} {} back at the default. Every other setting was kept.", and_list(&names), if n == 1 { "is" } else { "are" }),
                    };
                    (s, what, "")
                }
                // Not JSON at all, typically a folder typed in by hand with single backslashes.
                Err(_) => {
                    let (s, recovered) = recover_keys(&text);
                    let mut what = format!("settings.json isn't valid JSON ({e}), so Elite Nexus started with the default settings.");
                    if !recovered.is_empty() {
                        let keys = if recovered.len() == 1 { "key was" } else { "keys were" };
                        what += &format!(" Your {} {keys} recovered from it; uploads stay off until you switch them on again under Accounts & sync.", and_list(&recovered));
                    }
                    let advice = r" If you edited it by hand: JSON needs every backslash written twice, so \\PC\Elite Dangerous is written \\\\PC\\Elite Dangerous. Settings › Journal › Browse… sets folders without editing the file.";
                    (s, what, advice)
                }
            },
        };
        if !utf8 && !what.contains("UTF-8") {
            what += " It isn't UTF-8 text either (an editor saved it in another encoding), so letters outside English in it may have been replaced.";
        }
        let copy = dir.join(format!("settings-unreadable-{}.json", nexus_journal::Timestamp::now().to_local_string("%Y%m%d-%H%M%S")));
        let can_save = match write_private(&copy, &bytes) {
            Ok(()) => {
                what += &format!(" Your file as it was is kept as {} in the data folder.", copy.file_name().map(|n| n.to_string_lossy()).unwrap_or_default());
                true
            }
            Err(e) => {
                what += &format!(" Elite Nexus couldn't keep a copy of it ({e}), so it won't save over it this time: changes made now aren't kept.");
                false
            }
        };
        what += advice;
        // A settings file existed, so this isn't a first start: no welcome over the banner.
        settings.welcomed = true;
        tracing::warn!(%what, "settings.json: started without some settings");
        (settings, Some(LoadProblem { what, can_save }))
    }

    /// Settings › Overlay › See-through, read before the window opens (the renderer is set up for it then). Reads the
    /// file only: a file that can't be read is dealt with when the settings load.
    pub fn overlay_see_through(dir: &Path) -> bool {
        std::fs::read(dir.join("settings.json"))
            .ok()
            .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
            .and_then(|v| v.get("overlay")?.get("see_through")?.as_bool())
            .unwrap_or(false)
    }

    /// "Text and controls size", read before the window opens: the saved window's size is measured in it.
    pub fn saved_ui_scale(dir: &Path) -> f32 {
        std::fs::read(dir.join("settings.json"))
            .ok()
            .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
            .and_then(|v| v.get("ui_scale")?.as_f64())
            .map_or(1.0, |s| within(s as f32, &UI_SCALE_RANGE, 1.0))
    }

    /// Writes settings.json through a temporary file flushed to disk, so a crash or power cut leaves the old file or
    /// the new one, never an empty one. Nothing is written when the settings are as this run last wrote them there
    /// (eframe saves every 30 seconds, changed or not).
    pub fn save(&self, dir: &Path) {
        use std::hash::{Hash, Hasher};
        // Per folder: the app writes one, tests many at once.
        static LAST: std::sync::Mutex<Vec<(std::path::PathBuf, u64)>> = std::sync::Mutex::new(Vec::new());
        let text = match serde_json::to_string_pretty(self) {
            Ok(t) => t,
            Err(e) => {
                tracing::warn!("settings.json not saved: {e}");
                return;
            }
        };
        let mut h = std::collections::hash_map::DefaultHasher::new();
        text.hash(&mut h);
        let hash = h.finish();
        let mut last = LAST.lock().unwrap_or_else(|p| p.into_inner());
        if last.iter().any(|(d, h)| d == dir && *h == hash) {
            return;
        }
        let tmp = dir.join("settings.json.tmp");
        match write_private(&tmp, text.as_bytes()).and_then(|()| std::fs::rename(&tmp, dir.join("settings.json"))) {
            Ok(()) => {
                last.retain(|(d, _)| d != dir);
                last.push((dir.to_path_buf(), hash));
            }
            Err(e) => tracing::warn!("settings.json not saved: {e}"),
        }
    }
}

/// Writes a settings file only this user account may read: Linux and macOS keep API keys unencrypted (no DPAPI).
/// Created that way, and a file left from before is made so too.
fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(path)?;
    // The mode only applies to a new file: set it on one left from before too, before anything is written.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    }
    file.write_all(bytes)?;
    // On disk before the rename that follows: otherwise the rename can land first, and a crash leaves an empty file.
    file.sync_all()
}

/// Valid JSON with some settings of the wrong type: each setting that still reads is kept, also one level into the
/// groups (`accounts`, `ai`, …). Returns the names of those that fell back to their defaults.
fn salvage(v: serde_json::Value) -> (Settings, Vec<String>) {
    use serde_json::Value;
    let reads = |v: &Value| serde_json::from_value::<Settings>(v.clone()).is_ok();
    let mut good = serde_json::to_value(Settings::default()).unwrap_or(Value::Null);
    let mut dropped = Vec::new();
    if let (Value::Object(fields), true) = (v, good.is_object()) {
        for (k, val) in fields {
            let mut trial = good.clone();
            trial[k.as_str()] = val.clone();
            if reads(&trial) {
                good = trial;
                continue;
            }
            match (val, good[k.as_str()].is_object()) {
                (Value::Object(inner), true) => {
                    for (ik, ival) in inner {
                        let mut trial = good.clone();
                        trial[k.as_str()][ik.as_str()] = ival;
                        if reads(&trial) {
                            good = trial;
                        } else {
                            dropped.push(format!("{k}.{ik}"));
                        }
                    }
                }
                _ => dropped.push(k),
            }
        }
    }
    // The Ask key only with its service: if that fell back to the default, the key would be sent to another company.
    if dropped.iter().any(|d| d == "ai.provider" || d == "ai.base_url") && good["ai"]["api_key"].as_str().is_some_and(|k| !k.is_empty()) {
        good["ai"]["api_key"] = Value::String(String::new());
        dropped.push("ai.api_key".into());
    }
    dropped.sort();
    (serde_json::from_value(good).unwrap_or_default(), dropped)
}

/// From a file that isn't JSON: the API keys (and the EDSM commander name), found by name. Saved keys are base64
/// behind `dpapi:`/`b64:`, so a broken folder path elsewhere in the file leaves them intact. Uploads stay off (they're
/// opt-in); the keys are there when the commander switches them back on.
fn recover_keys(text: &str) -> (Settings, Vec<&'static str>) {
    let mut s = Settings::default();
    let mut found = Vec::new();
    let sealed = |name: &str| string_value(text, name).filter(|v| v.starts_with("dpapi:") || v.starts_with("b64:"));
    if let Some(k) = sealed("edsm_api_key") {
        s.accounts.edsm_api_key = k;
        found.push("EDSM");
    }
    if let Some(k) = sealed("inara_api_key") {
        s.accounts.inara_api_key = k;
        found.push("Inara");
    }
    // The Ask key only with its service: paired with the default service instead, it would be sent to another company.
    let provider = string_value(text, "provider").and_then(|p| serde_json::from_value::<nexus_ai::ProviderKind>(serde_json::Value::String(p)).ok());
    let base_url = string_value(text, "base_url").unwrap_or_default();
    if let (Some(api_key), Some(provider)) = (sealed("api_key"), provider)
        && provider.needs_key()
        && (provider != nexus_ai::ProviderKind::Custom || !base_url.is_empty())
    {
        // AI agents stay off, as uploads do: the commander switches them back on.
        s.ai = AiSettings { provider, api_key, model: string_value(text, "model").unwrap_or_default(), base_url, ..AiSettings::default() };
        found.push("Ask");
    }
    if let Some(name) = string_value(text, "edsm_commander") {
        s.accounts.edsm_commander = name;
    }
    (s, found)
}

/// "A", "A and B", "A, B and C".
pub(crate) fn and_list(items: &[&str]) -> String {
    match items {
        [] => String::new(),
        [one] => (*one).to_string(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// The value of the first `"name": "…"` in JSON text that holds no escapes.
fn string_value(text: &str, name: &str) -> Option<String> {
    let key = format!("\"{name}\"");
    let mut rest = text;
    while let Some(i) = rest.find(&key) {
        rest = &rest[i + key.len()..];
        let Some(value) = rest.trim_start().strip_prefix(':').map(str::trim_start).and_then(|r| r.strip_prefix('"')) else { continue };
        let v = &value[..value.find('"')?];
        if !v.is_empty() && !v.contains('\\') {
            return Some(v.to_string());
        }
    }
    None
}

/// Where Elite Nexus keeps its data.
///
/// Portable by default: a `nexus-data` folder next to the executable (keeps everything on the
/// drive the app lives on). Falls back to `%LOCALAPPDATA%\EliteNexus` if that isn't writable (on Linux
/// `$XDG_DATA_HOME/EliteNexus`, usually `~/.local/share/EliteNexus`). `ELITE_NEXUS_HOME` overrides both.
///
/// macOS: the app inside `Elite Nexus.app` keeps its data in `~/Library/Application Support/EliteNexus`, never in
/// the bundle (a signed bundle must not change, and an update replaces it whole). A bare `EliteNexus` binary
/// outside a bundle stays portable, as on Linux.
pub fn data_dir() -> PathBuf {
    if let Some(p) = std::env::var_os("ELITE_NEXUS_HOME") {
        let p = PathBuf::from(p);
        let _ = std::fs::create_dir_all(&p);
        return p;
    }
    if let Some(exe_dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf))
        && !(cfg!(target_os = "macos") && in_app_bundle(&exe_dir))
    {
        let p = exe_dir.join("nexus-data");
        if std::fs::create_dir_all(&p).is_ok() && is_writable(&p) {
            return p;
        }
    }
    let p = user_data_base().unwrap_or_else(|| PathBuf::from(".")).join("EliteNexus");
    let _ = std::fs::create_dir_all(&p);
    p
}

/// macOS: this program is the one inside an app bundle (`Elite Nexus.app`), not a bare binary.
pub fn runs_from_app_bundle() -> bool {
    std::env::current_exe().ok().and_then(|e| e.parent().map(in_app_bundle)).unwrap_or(false)
}

/// True for the folder of an executable inside a macOS app bundle: `<Name>.app/Contents/MacOS`.
fn in_app_bundle(exe_dir: &Path) -> bool {
    let named = |p: Option<&Path>, name: &str| p.and_then(Path::file_name).is_some_and(|n| n == name);
    let contents = exe_dir.parent();
    let bundle = contents.and_then(Path::parent);
    named(Some(exe_dir), "MacOS") && named(contents, "Contents") && bundle.and_then(Path::extension).is_some_and(|e| e.eq_ignore_ascii_case("app"))
}

#[cfg(windows)]
pub(crate) fn user_data_base() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
}

/// `~/Library/Application Support`.
#[cfg(target_os = "macos")]
pub(crate) fn user_data_base() -> Option<PathBuf> {
    std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library").join("Application Support"))
}

/// `$XDG_DATA_HOME`, else `~/.local/share`.
#[cfg(not(any(windows, target_os = "macos")))]
pub(crate) fn user_data_base() -> Option<PathBuf> {
    let xdg = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|p| p.is_absolute());
    xdg.or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local").join("share")))
}

/// The program runs from inside a zip file: Explorer runs it from a temporary `Temp1_EliteNexus-….zip` folder.
pub fn inside_zip(exe: &Path) -> bool {
    exe.parent().is_some_and(|d| {
        d.components().any(|c| {
            let name = c.as_os_str().to_string_lossy().to_ascii_lowercase();
            name.starts_with("temp") && name.ends_with(".zip")
        })
    })
}

fn is_writable(dir: &Path) -> bool {
    let probe = dir.join(".write-test");
    let ok = std::fs::write(&probe, b"ok").is_ok();
    let _ = std::fs::remove_file(probe);
    ok
}

#[cfg(test)]
mod tests {
    use super::*;
    use nexus_model::{Alert, AlertKind, Priority, Topic};

    fn alert(p: Priority, topic: Topic) -> Alert {
        Alert::new(nexus_journal::Timestamp(0), AlertKind::Exploration, p, "A 1").about(topic).speak("Something")
    }

    /// High-value body is read within the page's range: a hand-edited 0 would make every scanned body an alert.
    #[test]
    fn high_value_body_is_read_within_its_range() {
        let read = |json: &str| serde_json::from_str::<Settings>(json).map(|s| s.high_value_threshold).ok();
        assert_eq!(read("{}"), Some(1_000_000));
        assert_eq!(read(r#"{"high_value_threshold":0}"#), Some(100_000));
        assert_eq!(read(r#"{"high_value_threshold":-5}"#), Some(100_000));
        assert_eq!(read(r#"{"high_value_threshold":250000}"#), Some(250_000));
        assert_eq!(read(r#"{"high_value_threshold":99000000000}"#), Some(10_000_000));
    }

    /// A hand-edited banner time or size is read within range: 1e30 seconds panicked every frame as a `Duration`, and
    /// the size goes straight to egui's zoom. A value that isn't finite gives the default.
    #[test]
    fn banner_time_and_size_are_read_within_range() {
        let read = |json: &str| serde_json::from_str::<Settings>(json).map(|s| (s.toast_seconds, s.ui_scale)).ok();
        assert_eq!(read("{}"), Some((7.0, 1.0)));
        assert_eq!(read(r#"{"toast_seconds":1e30,"ui_scale":-3}"#), Some((30.0, 0.2)));
        assert_eq!(read(r#"{"toast_seconds":0,"ui_scale":100}"#), Some((2.0, 5.0)));
        assert_eq!(read(r#"{"toast_seconds":12,"ui_scale":1.25}"#), Some((12.0, 1.25)));
        // 1e39 is past an f32: read as infinity, or refused (which features serde_json is built with decides; a
        // refused field falls back to its default when the file loads). Either way not kept as it is.
        assert!(matches!(read(r#"{"toast_seconds":1e39,"ui_scale":1e39}"#), None | Some((7.0, 1.0))));
        assert_eq!((within(f32::INFINITY, &TOAST_SECONDS_RANGE, 7.0), within(f32::NAN, &UI_SCALE_RANGE, 1.0)), (7.0, 1.0));
    }

    /// A Critical alert can be switched off too: the commander's choice, as the row says.
    #[test]
    fn a_critical_alert_switched_off_is_silent() {
        let mut s = Settings { tts_min_priority: 0, ..Default::default() };
        let hull = || Alert::new(nexus_journal::Timestamp(0), AlertKind::Combat, Priority::Critical, "Hull critical").about(Topic::HullCritical).speak("Warning.");
        assert!(s.speaks(&hull()));
        s.set_topic(Topic::HullCritical, false);
        assert!(!s.speaks(&hull()));
    }

    /// With nothing chosen in Speak these, an alert is spoken exactly as before the list came: voice on, words to say,
    /// at Speak from priority or above.
    #[test]
    fn untouched_settings_speak_as_before() {
        let mut s = Settings::default();
        let prios = [Priority::Low, Priority::Normal, Priority::High, Priority::Critical];
        for min in 0..4u8 {
            s.tts_min_priority = min;
            for (lvl, p) in prios.iter().enumerate() {
                // The surface compass's calls came after the list, and start off.
                for info in nexus_model::TOPICS {
                    assert_eq!(s.speaks(&alert(*p, info.topic)), info.default && lvl as u8 >= min, "{} at {p:?}, from {min}", info.key);
                }
                assert_eq!(s.speaks(&alert(*p, Topic::Other)), lvl as u8 >= min);
            }
        }
        // Without words to say, or with voice off, nothing is.
        let quiet = Alert::new(nexus_journal::Timestamp(0), AlertKind::Combat, Priority::Critical, "Interdiction").about(Topic::Interdicted);
        assert!(!s.speaks(&quiet));
        s.tts_enabled = false;
        assert!(!s.speaks(&alert(Priority::Critical, Topic::HullCritical)));
    }

    /// NetworX's choice: gas giants with life silent, Earth-likes and anything over High-value body still spoken. A row
    /// on doesn't beat Speak from priority.
    #[test]
    fn a_topic_switched_off_is_silent_and_priority_still_counts() {
        let mut s = Settings::default();
        s.set_topic(Topic::LifeGiant, false);
        assert!(!s.speaks(&alert(Priority::High, Topic::LifeGiant)));
        assert!(s.speaks(&alert(Priority::High, Topic::NotableWorld)));
        assert!(s.speaks(&alert(Priority::High, Topic::HighValue)));
        // A world of both kinds is spoken while either of its rows is on.
        let both = alert(Priority::High, Topic::NotableWorld).also(Topic::HighValue);
        s.set_topic(Topic::NotableWorld, false);
        assert!(s.speaks(&both));
        s.set_topic(Topic::HighValue, false);
        assert!(!s.speaks(&both));
        s.set_topic(Topic::NotableWorld, true);
        assert!(s.speaks(&both));
        // Speak from priority Critical silences a High row that is on.
        s.tts_min_priority = 3;
        assert!(!s.speaks(&both));
    }

    /// Only what differs from the defaults is saved; an older file loads unchanged; keys this version doesn't know and
    /// values that aren't true or false are passed over, never an error.
    #[test]
    fn speak_these_saves_only_changes_and_reads_anything() {
        let mut s = Settings::default();
        let json = serde_json::to_string(&s).expect("json");
        assert!(!json.contains("tts_topics"), "nothing changed, nothing saved");
        s.set_topic(Topic::LifeGiant, false);
        assert_eq!(s.tts_topics.len(), 1);
        let back: Settings = serde_json::from_str(&serde_json::to_string(&s).expect("json")).expect("reads");
        assert!(!back.topic_on(Topic::LifeGiant));
        s.set_topic(Topic::LifeGiant, true);
        assert!(s.tts_topics.is_empty(), "back to its default, the entry goes");
        // A file from before the list.
        let old: Settings = serde_json::from_str(r#"{"tts_enabled":true,"tts_min_priority":2}"#).expect("reads");
        assert!(old.tts_topics.is_empty() && nexus_model::TOPICS.iter().all(|i| old.topic_on(i.topic) == i.default));
        assert_eq!(old.tts_min_priority, 2);
        // Unknown keys and wrong values: the rest still reads.
        let odd: Settings = serde_json::from_str(r#"{"tts_rate":1.5,"tts_topics":{"galaxy.someday":false,"exploration.life_giant":"no","exploration.high_value":false,"x":null}}"#).expect("reads");
        assert_eq!(odd.tts_rate, 1.5);
        assert!(odd.topic_on(Topic::LifeGiant));
        assert!(!odd.topic_on(Topic::HighValue));
        assert!(nexus_model::TOPICS.iter().filter(|i| i.topic != Topic::HighValue).all(|i| odd.topic_on(i.topic) == i.default));
        let not_a_map: Settings = serde_json::from_str(r#"{"tts_topics":[1,2],"tts_rate":1.25}"#).expect("reads");
        assert!(not_a_map.tts_topics.is_empty());
        assert_eq!(not_a_map.tts_rate, 1.25);
    }

    /// A folder in the temp directory, deleted on drop.
    struct Dir(PathBuf);

    impl Dir {
        fn new(name: &str) -> Dir {
            let d = std::env::temp_dir().join(format!("nexus-settings-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&d);
            std::fs::create_dir_all(&d).expect("temp dir");
            Dir(d)
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn header_size_is_read_and_old_files_get_the_bar() {
        let read = |json: &str| serde_json::from_str::<Settings>(json).map(|s| s.header).ok();
        assert_eq!(read("{}"), Some(HeaderSize::Compact));
        assert_eq!(read(r#"{"header":"compact"}"#), Some(HeaderSize::Compact));
        // The old Automatic is what the bar does now.
        assert_eq!(read(r#"{"header":"automatic"}"#), Some(HeaderSize::Compact));
        assert_eq!(read(r#"{"header":"roomy"}"#), Some(HeaderSize::Roomy));
        // A value a newer version might write reads as the bar, not as a broken settings file.
        assert_eq!(read(r#"{"header":"tiny"}"#), Some(HeaderSize::Compact));
        for (size, text) in [(HeaderSize::Roomy, "roomy"), (HeaderSize::Compact, "compact")] {
            let json = serde_json::to_string(&Settings { header: size, ..Settings::default() }).unwrap_or_default();
            assert!(json.contains(&format!(r#""header":"{text}""#)), "{json}");
            assert_eq!(read(&json), Some(size), "{json}");
        }
    }

    #[test]
    fn the_bar_is_compact_in_a_small_window() {
        let auto = |w: f32, h: f32| HeaderSize::Compact.compact(egui::vec2(w, h));
        // Roomy: full HD and the maintainer's 1600x1000 stay as they were.
        assert!(!auto(1920.0, 1080.0));
        assert!(!auto(1920.0, 1009.0), "full HD maximised, less the taskbar and title bar");
        assert!(!auto(1600.0, 1000.0));
        assert!(!auto(1480.0, 920.0));
        // Compact: the narrow check size, a 1280x800 laptop, and 1280x800 at 125 % (1024x640 points).
        assert!(auto(1000.0, 760.0));
        assert!(auto(1280.0, 800.0));
        assert!(auto(1280.0 / 1.25, 800.0 / 1.25));
        assert!(auto(1600.0 / 1.25, 1000.0 / 1.25), "1600x1000 at 125 % leaves 1280x800 points");
        // Either limit alone is enough.
        assert!(auto(1920.0, 899.0));
        assert!(auto(1199.0, 1080.0));
        // The limits themselves are roomy.
        assert!(!auto(HeaderSize::COMPACT_BELOW_WIDTH, HeaderSize::COMPACT_BELOW_HEIGHT));
        // The same size always gets the same answer, however the window got there.
        for (w, h) in [(1199.5, 950.0), (1300.0, 899.9), (1300.0, 900.0)] {
            let first = auto(w, h);
            for _ in 0..3 {
                let _ = auto(w + 50.0, h + 50.0);
                let _ = auto(w - 50.0, h - 50.0);
                assert_eq!(auto(w, h), first);
            }
        }
        // Roomy is never compact: its tabs wrap, with no More, in any window.
        assert!(!HeaderSize::Roomy.compact(egui::vec2(800.0, 600.0)));
        assert!(!HeaderSize::Roomy.compact(egui::vec2(3840.0, 2160.0)));
    }

    #[test]
    fn sidebar_arrow_picks_the_opposite_and_it_survives_a_restart() {
        // Automatic: today's rule, the rail under 1180 pt.
        assert!(SidebarSize::Automatic.full(1600.0));
        assert!(SidebarSize::Automatic.full(SidebarSize::ICONS_BELOW_WIDTH));
        assert!(!SidebarSize::Automatic.full(1179.0));
        assert!(!SidebarSize::Automatic.full(1000.0));
        // Chosen, the window doesn't matter: names in a narrow window, icons in a wide one.
        assert!(SidebarSize::Full.full(800.0));
        assert!(!SidebarSize::Icons.full(3840.0));
        // The arrow sets the opposite of what shows, so it works from Automatic at any size; twice is back where it was.
        for (start, width) in [(SidebarSize::Automatic, 1600.0), (SidebarSize::Automatic, 1000.0), (SidebarSize::Full, 1000.0), (SidebarSize::Icons, 1600.0)] {
            let shown = start.full(width);
            let once = SidebarSize::toggled(shown);
            assert_eq!(once.full(width), !shown);
            assert_eq!(SidebarSize::toggled(once.full(width)).full(width), shown);
        }
        // Old files and values this version doesn't know read as Automatic.
        let read = |json: &str| serde_json::from_str::<Settings>(json).map(|s| s.sidebar).ok();
        assert_eq!(read("{}"), Some(SidebarSize::Automatic));
        assert_eq!(read(r#"{"sidebar":"icons"}"#), Some(SidebarSize::Icons));
        assert_eq!(read(r#"{"sidebar":"full"}"#), Some(SidebarSize::Full));
        assert_eq!(read(r#"{"sidebar":"floating"}"#), Some(SidebarSize::Automatic));
        // Saved and read back: the choice is there after a restart.
        let d = Dir::new("sidebar");
        for choice in [SidebarSize::Icons, SidebarSize::Full, SidebarSize::Automatic] {
            Settings { sidebar: choice, ..Settings::default() }.save(&d.0);
            let (back, problem) = Settings::load(&d.0);
            assert!(problem.is_none());
            assert_eq!(back.sidebar, choice);
        }
    }

    /// Settings as last written aren't written again (eframe saves every 30 seconds); a change is.
    #[test]
    fn unchanged_settings_are_not_written_again() {
        let d = Dir::new("unchanged");
        let file = d.0.join("settings.json");
        let mut s = Settings::default();
        s.save(&d.0);
        std::fs::write(&file, "kept").expect("write");
        s.save(&d.0);
        assert_eq!(std::fs::read_to_string(&file).ok().as_deref(), Some("kept"));
        s.toast_seconds = 12.0;
        s.save(&d.0);
        assert_eq!(Settings::load(&d.0).0.toast_seconds, 12.0);
        assert!(!d.0.join("settings.json.tmp").exists());
    }

    /// The Frontier Forums case: a network folder typed in by hand with single backslashes, which JSON can't read.
    const HAND_EDITED: &str = r#"{
  "journal_dir": "\\192.168.1.50\Elite Dangerous",
  "tts_rate": 1.2,
  "accounts": {
    "edsm_enabled": true,
    "edsm_commander": "Chequers",
    "edsm_api_key": "dpapi:AQAAANCMnd8BFdERjHoAwE/Cl+s=",
    "inara_api_key": "dpapi:AAAA+/09"
  },
  "ai": { "provider": "Claude", "api_key": "b64:QUJD" }
}"#;

    fn kept_copies(d: &Dir) -> Vec<PathBuf> {
        let mut v: Vec<PathBuf> = std::fs::read_dir(&d.0).expect("dir").filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.to_string_lossy().contains("settings-unreadable-")).collect();
        v.sort();
        v
    }

    #[test]
    fn unreadable_file_keeps_the_keys() {
        let d = Dir::new("keys");
        std::fs::write(d.0.join("settings.json"), HAND_EDITED).expect("write");
        let (s, problem) = Settings::load(&d.0);
        assert_eq!(s.accounts.edsm_api_key, "dpapi:AQAAANCMnd8BFdERjHoAwE/Cl+s=");
        assert_eq!(s.accounts.inara_api_key, "dpapi:AAAA+/09");
        assert_eq!(s.ai.api_key, "b64:QUJD");
        assert_eq!(s.ai.provider, nexus_ai::ProviderKind::Claude, "the key comes back with its service");
        assert_eq!(s.accounts.edsm_commander, "Chequers");
        // Uploads are opt-in: the keys come back, the switches don't.
        assert!(!s.accounts.edsm_enabled);
        assert_eq!(s.journal_dir, None);
        assert!(s.welcomed, "not a first start");
        let p = problem.expect("a problem to show");
        assert!(p.what.contains("Your EDSM, Inara and Ask keys were recovered"), "{}", p.what);
        assert!(p.what.contains("line 2"), "says where: {}", p.what);
        assert!(p.can_save);
        // The file as it was is kept, the message names the copy, and a later save doesn't touch it.
        let kept = kept_copies(&d);
        assert_eq!(kept.len(), 1);
        // It holds the keys: only this user account may read it, like settings.json.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&kept[0]).expect("copy").permissions().mode() & 0o777, 0o600);
        }
        assert!(p.what.contains(&*kept[0].file_name().expect("name").to_string_lossy()), "{}", p.what);
        s.save(&d.0);
        assert_eq!(std::fs::read_to_string(&kept[0]).expect("copy"), HAND_EDITED);
        assert!(Settings::load(&d.0).1.is_none(), "the saved file reads");
    }

    #[test]
    fn the_ask_key_only_comes_back_with_its_service() {
        let d = Dir::new("ask");
        // Not JSON, and the service can't be read: the key isn't paired with the default service.
        std::fs::write(d.0.join("settings.json"), r#"{ "journal_dir": "\\PC\Elite", "ai": { "provider": 3, "api_key": "b64:QUJD" } }"#).expect("write");
        let (s, problem) = Settings::load(&d.0);
        assert!(s.ai.api_key.is_empty());
        assert!(!problem.expect("a problem").what.contains("Ask"));
        // Valid JSON with a service that doesn't read: same.
        std::fs::write(d.0.join("settings.json"), r#"{ "ai": { "provider": "claude-3", "api_key": "b64:QUJD" }, "tts_rate": 1.5 }"#).expect("write");
        let (s, problem) = Settings::load(&d.0);
        assert!(s.ai.api_key.is_empty());
        assert_eq!(s.tts_rate, 1.5);
        assert!(problem.expect("a problem").what.contains("ai.api_key and ai.provider are back at the default"));
    }

    #[test]
    fn the_ask_key_stays_with_its_provider() {
        use nexus_ai::ProviderKind;
        let mut ai = AiSettings { provider: ProviderKind::Gemini, api_key: crate::secrets::seal("gemini-key"), model: "gemini-2.5-flash".into(), ..Default::default() };
        assert!(ai.is_ready());
        assert!(!ai.set_provider(ProviderKind::Gemini), "the same provider again changes nothing");
        assert_eq!((crate::secrets::open(&ai.api_key).as_str(), ai.model.as_str()), ("gemini-key", "gemini-2.5-flash"));
        // Another provider: the key was Google's, so Anthropic must not get it.
        assert!(ai.set_provider(ProviderKind::Claude));
        assert!(ai.api_key.is_empty() && ai.model.is_empty() && ai.base_url.is_empty());
        assert!(!ai.is_ready(), "the card asks for a new key, and Done isn't offered");
        assert!(ai.provider().api_key.is_empty());
        // Another service: not ready until its own key is pasted.
        let mut ai = AiSettings { provider: ProviderKind::Claude, api_key: crate::secrets::seal("claude-key"), ..Default::default() };
        assert!(ai.set_provider(ProviderKind::Custom));
        assert!(ai.api_key.is_empty() && !ai.is_ready());
        ai.api_key = crate::secrets::seal("other-key");
        assert!(ai.is_ready());
        // A local model needs no key; one kept beside it is never handed out.
        let mut ai = AiSettings { provider: ProviderKind::Gemini, api_key: crate::secrets::seal("gemini-key"), ..Default::default() };
        assert!(ai.set_provider(ProviderKind::Local));
        assert!(ai.api_key.is_empty() && ai.is_ready());
        ai.api_key = crate::secrets::seal("stray");
        assert!(ai.provider().api_key.is_empty());
    }

    #[test]
    fn the_ask_key_stays_with_its_host() {
        let saved = || AiSettings { provider: nexus_ai::ProviderKind::Custom, api_key: crate::secrets::seal("deepseek-key"), base_url: "https://api.deepseek.com/v1".into(), ..Default::default() };
        // Only the path: the same service.
        let mut ai = saved();
        ai.base_url = "https://API.deepseek.com:443/beta/".into();
        assert!(!ai.address_edited("https://api.deepseek.com/v1"));
        assert_eq!(crate::secrets::open(&ai.api_key), "deepseek-key");
        // Another host, port or scheme, or no address at all: the key isn't sent there.
        for to in ["https://openrouter.ai/api/v1", "https://api.deepseek.com:8443/v1", "http://api.deepseek.com/v1", "h", ""] {
            let mut ai = saved();
            ai.base_url = to.into();
            assert!(ai.address_edited("https://api.deepseek.com/v1"), "{to:?}");
            assert!(ai.api_key.is_empty() && !ai.is_ready(), "{to:?}");
        }
        // A key pasted before any address: it stays for the address typed after it, letter by letter.
        let mut ai = AiSettings { base_url: String::new(), ..saved() };
        for typed in ["h", "https://a", "https://api.deepseek.com/v1"] {
            ai.base_url = typed.into();
            assert!(!ai.address_edited(""), "{typed:?}");
        }
        assert_eq!(crate::secrets::open(&ai.api_key), "deepseek-key");
        // No key: nothing to remove.
        let mut ai = AiSettings { api_key: String::new(), base_url: "https://openrouter.ai/api/v1".into(), ..saved() };
        assert!(!ai.address_edited("https://api.deepseek.com/v1"));
    }

    #[test]
    fn a_key_beside_the_local_model_is_dropped_on_load() {
        let d = Dir::new("local-key");
        let sealed = crate::secrets::seal("gemini-key");
        // Left by an earlier version, which kept the key when the provider changed.
        let text = format!(r#"{{ "tts_rate": 1.5, "ai": {{ "provider": "Local", "api_key": "{sealed}", "base_url": "http://192.168.1.20:11434/v1" }} }}"#);
        std::fs::write(d.0.join("settings.json"), &text).expect("write");
        let (s, problem) = Settings::load(&d.0);
        assert!(problem.is_none(), "a valid file");
        assert!(s.ai.api_key.is_empty());
        assert_eq!((s.ai.provider, s.ai.base_url.as_str(), s.tts_rate), (nexus_ai::ProviderKind::Local, "http://192.168.1.20:11434/v1", 1.5));
        // A key beside a service that takes one stays.
        std::fs::write(d.0.join("settings.json"), text.replace("Local", "Custom")).expect("write");
        assert_eq!(crate::secrets::open(&Settings::load(&d.0).0.ai.api_key), "gemini-key");
        // A file that isn't JSON: no Ask key is recovered beside a local model, nor said to be.
        std::fs::write(d.0.join("settings.json"), format!(r#"{{ "journal_dir": "\\PC\Elite", "ai": {{ "provider": "Local", "api_key": "{sealed}" }} }}"#)).expect("write");
        let (s, problem) = Settings::load(&d.0);
        assert!(s.ai.api_key.is_empty());
        assert!(!problem.expect("a problem").what.contains("Ask"));
    }

    #[test]
    fn a_bad_setting_falls_back_alone() {
        let d = Dir::new("field");
        let text = r#"{ "journal_dir": "D:\\Journals", "tts_rate": "fast", "welcomed": true,
            "accounts": { "edsm_enabled": "yes", "edsm_api_key": "dpapi:QQ==", "eddn_listen": false } }"#;
        std::fs::write(d.0.join("settings.json"), text).expect("write");
        let (s, problem) = Settings::load(&d.0);
        assert_eq!(s.journal_dir, Some(PathBuf::from(r"D:\Journals")));
        assert!(s.welcomed);
        assert_eq!(s.tts_rate, Settings::default().tts_rate);
        assert_eq!(s.accounts.edsm_api_key, "dpapi:QQ==");
        assert!(!s.accounts.edsm_enabled);
        assert!(!s.accounts.eddn_listen);
        let p = problem.expect("a problem to show");
        assert!(p.what.contains("accounts.edsm_enabled and tts_rate are back at the default"), "{}", p.what);
        assert!(p.can_save);
        assert_eq!(kept_copies(&d).len(), 1);
    }

    #[test]
    fn not_utf8_is_kept_and_said() {
        let d = Dir::new("ansi");
        std::fs::write(d.0.join("settings.json"), b"{ \"tts_rate\": 1.5, \"edsm_commander\": \"\xdcmit\" }").expect("write");
        let (s, problem) = Settings::load(&d.0);
        assert_eq!(s.tts_rate, 1.5);
        assert!(problem.expect("a problem to show").what.contains("UTF-8"));
        assert_eq!(kept_copies(&d).len(), 1);
        // Not UTF-8 and a bad setting: both are said.
        std::fs::write(d.0.join("settings.json"), b"{ \"tts_rate\": \"fast\", \"edsm_commander\": \"\xdcmit\" }").expect("write");
        let what = Settings::load(&d.0).1.expect("a problem to show").what;
        assert!(what.contains("tts_rate is back at the default") && what.contains("UTF-8"), "{what}");
    }

    #[test]
    fn missing_file_is_a_first_start() {
        let d = Dir::new("missing");
        let (s, problem) = Settings::load(&d.0);
        assert!(problem.is_none());
        assert!(!s.welcomed);
    }

    #[test]
    fn a_file_that_cant_be_read_isnt_saved_over() {
        let d = Dir::new("locked");
        // A folder in its place can't be read on any system.
        std::fs::create_dir(d.0.join("settings.json")).expect("dir");
        let (_, problem) = Settings::load(&d.0);
        assert!(!problem.expect("a problem to show").can_save);
        assert!(kept_copies(&d).is_empty());
    }

    #[test]
    fn running_from_a_zip() {
        assert!(inside_zip(Path::new("/tmp/Temp1_EliteNexus-v0.6.0-windows-x64.zip/EliteNexus-v0.6.0-windows-x64/EliteNexus.exe")));
        assert!(!inside_zip(Path::new("/games/EliteNexus/EliteNexus.exe")));
        assert!(!inside_zip(Path::new("/games/zip/EliteNexus.zip.exe")), "only folders count");
        // Unzipped into a folder named after the zip: fine.
        assert!(!inside_zip(Path::new("/games/EliteNexus-v0.6.1-windows-x64.zip/EliteNexus.exe")));
    }

    #[test]
    fn round_trip() {
        let d = Dir::new("round");
        let mut s = Settings { journal_dir: Some(PathBuf::from(r"\\192.168.1.50\Elite Dangerous")), tts_rate: 1.25, ..Default::default() };
        s.accounts.inara_api_key = "dpapi:AAAA".into();
        let mut fix = nexus_model::carrier::HoldCorrection::default();
        fix.set("Steel", 650, nexus_journal::Timestamp(1_790_000_000));
        s.carrier_hold.insert(3_716_323_840, fix);
        s.save(&d.0);
        let (back, problem) = Settings::load(&d.0);
        assert!(problem.is_none());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(d.0.join("settings.json")).expect("saved").permissions().mode() & 0o777, 0o600);
        }
        assert_eq!(back.journal_dir, s.journal_dir);
        assert_eq!(back.tts_rate, 1.25);
        assert_eq!(back.accounts.inara_api_key, "dpapi:AAAA");
        assert_eq!(back.carrier_hold, s.carrier_hold, "corrections to a carrier's hold, by its id");
        assert!(kept_copies(&d).is_empty());
    }

    /// A file saved while Inara's Developer mode existed (0.7.3-beta.2 and before) still reads whole, with nothing to
    /// report.
    #[test]
    fn a_setting_that_was_removed_is_ignored() {
        let d = Dir::new("removed");
        std::fs::write(d.0.join("settings.json"), r#"{ "tts_rate": 1.2, "accounts": { "inara_enabled": true, "inara_api_key": "dpapi:AAAA", "inara_dev_mode": true } }"#).expect("write");
        let (s, problem) = Settings::load(&d.0);
        assert!(problem.is_none(), "{:?}", problem.map(|p| p.what));
        assert!(s.accounts.inara_enabled);
        assert_eq!((s.accounts.inara_api_key.as_str(), s.tts_rate), ("dpapi:AAAA", 1.2));
        s.save(&d.0);
        let text = std::fs::read_to_string(d.0.join("settings.json")).expect("saved");
        assert!(!text.contains("inara_dev_mode"), "dropped on the next save");
    }

    /// The BGS tick hour survives a restart (it used to go back to 13:00 UTC); older files without it get the default.
    #[test]
    fn bgs_tick_hour_is_kept() {
        let d = Dir::new("bgs");
        let s = Settings { bgs: crate::pages::bgs::BgsPrefs { period: crate::pages::bgs::Period::Week, tick_hour_utc: 16, faction: Some("CHIMERA".into()), ..Default::default() }, ..Default::default() };
        s.save(&d.0);
        let (back, problem) = Settings::load(&d.0);
        assert!(problem.is_none());
        assert_eq!(back.bgs, s.bgs);
        std::fs::write(d.0.join("settings.json"), r#"{ "tts_rate": 1.2 }"#).expect("write");
        assert_eq!(Settings::load(&d.0).0.bgs, crate::pages::bgs::BgsPrefs::default());
    }

    /// A cleared mission history stays cleared after a restart: the history is read from the journals again at every
    /// start, so settings.json keeps how far it was cleared. Files saved before have nothing cleared.
    #[test]
    fn cleared_mission_history_is_kept() {
        let d = Dir::new("missions");
        let mut s = Settings::default();
        s.missions.cleared.insert("F1234567".into(), nexus_journal::Timestamp::parse("2026-11-05T14:30:05Z").expect("time"));
        s.save(&d.0);
        let text = std::fs::read_to_string(d.0.join("settings.json")).expect("saved");
        assert!(text.contains(r#""F1234567": "2026-11-05T14:30:05Z""#), "{text}");
        let (back, problem) = Settings::load(&d.0);
        assert!(problem.is_none());
        assert_eq!(back.missions, s.missions);
        std::fs::write(d.0.join("settings.json"), r#"{ "tts_rate": 1.2 }"#).expect("write");
        assert!(Settings::load(&d.0).0.missions.cleared.is_empty());
    }

    /// A cleared unsold exobiology list stays cleared after a restart: the list is rebuilt from the journals at every
    /// start, so settings.json keeps how far it was cleared, for the model to start with. Files saved before have
    /// nothing cleared.
    #[test]
    fn cleared_unsold_exobiology_is_kept() {
        let d = Dir::new("exobio");
        let mut s = Settings::default();
        let t = |iso: &str| nexus_journal::Timestamp::parse(iso).expect("time");
        s.exobio.clear("F1234567", t("2026-11-12T13:39:15Z"));
        // A Clear never goes back to an earlier time; another commander's is their own.
        s.exobio.clear("F1234567", t("2026-11-01T00:00:00Z"));
        s.exobio.clear("Legacy", t("2026-10-01T00:00:00Z"));
        s.save(&d.0);
        let text = std::fs::read_to_string(d.0.join("settings.json")).expect("saved");
        assert!(text.contains(r#""F1234567": "2026-11-12T13:39:15Z""#), "{text}");
        let (back, problem) = Settings::load(&d.0);
        assert!(problem.is_none());
        assert_eq!(back.exobio, s.exobio);
        assert_eq!(back.exobio.cleared.get("Legacy"), Some(&t("2026-10-01T00:00:00Z")));
        std::fs::write(d.0.join("settings.json"), r#"{ "tts_rate": 1.2 }"#).expect("write");
        assert!(Settings::load(&d.0).0.exobio.cleared.is_empty());
    }

    /// The speech engine and voice survive a restart; older files speak through Windows speech in its default voice,
    /// and an engine that doesn't read falls back alone.
    #[test]
    fn speech_engine_and_voice_are_kept() {
        use crate::tts::EngineKind;
        let d = Dir::new("voice");
        let s = Settings { tts_engine: EngineKind::Sapi, tts_voice: r"HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\Speech\Voices\Tokens\TTS_MS_EN-US_ZIRA_11.0".into(), ..Default::default() };
        s.save(&d.0);
        let text = std::fs::read_to_string(d.0.join("settings.json")).expect("saved");
        assert!(text.contains(r#""tts_engine": "sapi""#), "{text}");
        let (back, problem) = Settings::load(&d.0);
        assert!(problem.is_none());
        assert_eq!((back.tts_engine, back.tts_voice), (EngineKind::Sapi, s.tts_voice));
        std::fs::write(d.0.join("settings.json"), r#"{ "tts_rate": 1.2 }"#).expect("write");
        let back = Settings::load(&d.0).0;
        assert_eq!((back.tts_engine, back.tts_voice.as_str()), (EngineKind::WinRt, ""));
        std::fs::write(d.0.join("settings.json"), r#"{ "tts_engine": "festival", "tts_rate": 1.2 }"#).expect("write");
        let (back, problem) = Settings::load(&d.0);
        assert_eq!((back.tts_engine, back.tts_rate), (EngineKind::WinRt, 1.2));
        assert!(problem.expect("a problem to show").what.contains("tts_engine is back at the default"));
    }

    #[test]
    fn knows_a_macos_app_bundle() {
        assert!(in_app_bundle(Path::new("/Applications/Elite Nexus.app/Contents/MacOS")));
        assert!(in_app_bundle(Path::new("/Users/cmdr/Applications/EliteNexus.APP/Contents/MacOS")));
        assert!(!in_app_bundle(Path::new("/Users/cmdr/Desktop/EliteNexus-v0.5.0-macos-arm64")));
        assert!(!in_app_bundle(Path::new("/Users/cmdr/MacOS")));
        assert!(!in_app_bundle(Path::new("/Users/cmdr/Contents/MacOS")));
    }
}
