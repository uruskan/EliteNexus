//! Settings: each section a card (`widgets::settings_card`) of rows, the label and a line saying what it does at the
//! left and the control at the right; a control too wide for that (a folder, a long voice name) goes under its label.
//! The cards sit in columns (`widgets::masonry`), so none stretches to leave a hole.

use crate::core::{CoreStatus, Phase};
use crate::folders::{self, FolderField};
use crate::jobs::Job;
use crate::overlay::draw::Anchor;
use crate::settings::Settings;
use crate::theme::{pal, role, space};
use crate::tts::{EngineKind, VoiceInfo};
use crate::widgets::{self, Figure, Group, Steps, Tone, footnote};
use egui::{Ui, RichText};

#[cfg(voice_commands)]
mod recognition;
#[cfg(voice_commands)]
pub use recognition::{commands_preview, voice_commands};
use egui_phosphor::regular as icon;
use nexus_journal::paths::JournalFolderCheck;
use std::path::PathBuf;

/// The owner's GitHub Sponsors page (the README and the website link it too).
const SPONSOR_URL: &str = "https://github.com/sponsors/uruskan";

pub struct SettingsCtx<'a> {
    pub settings: &'a mut Settings,
    pub ui: &'a mut SettingsUi,
    pub status: &'a CoreStatus,
    pub data_dir: &'a std::path::Path,
    pub changed: bool,
    pub test_voice: bool,
    #[cfg(voice_commands)]
    pub recognition: &'a crate::recognition::Recognition,
    #[cfg(any(windows, target_os = "linux"))]
    pub piper_action: Option<crate::tts::PiperAction>,
    pub restart_core: bool,
    /// What happened the last time Elite Nexus spoke (shown under Test voice).
    pub voice: crate::tts::VoiceStatus,
    /// Windows: the voices of the speech engine in use.
    pub voices: Vec<crate::tts::VoiceInfo>,
    /// Out: list the engine's voices again (the page has just opened, or its voice list), for a voice installed
    /// while Elite Nexus runs.
    pub refresh_voices: bool,
    /// The overlay is see-through this run (its switch applies after a restart).
    pub overlay_see_through: bool,
    /// Error message when the GNOME XWayland overlay helper stopped retrying.
    pub overlay_worker_error: Option<&'a str>,
    /// Monitors detected by the display backend, for Settings › Overlay.
    pub monitors: &'a [crate::overlay::platform::MonitorInfo],
    /// What happened to the last screenshot saved as PNG this run.
    pub last_screenshot: Option<crate::screenshots::Outcome>,
    /// AI agents over MCP: listening, and the calls answered this run.
    pub agents: crate::mcp::Status,
    /// Updates: the About section's row and switch.
    pub update: &'a mut crate::update::Updater,
    /// A run that follows the game (not a test run): only then do updates check by themselves.
    pub live: bool,
}

/// What the Settings page keeps between frames: the folder fields and what checking a folder found.
#[derive(Default)]
pub struct SettingsUi {
    journal: FolderField,
    /// A journal folder just entered, being looked at off the UI thread (a network folder can be slow).
    journal_check: Option<Job<(PathBuf, JournalFolderCheck)>>,
    journal_msg: Option<(Tone, String)>,
    game: FolderField,
    /// The game folders in use, and the folder chosen when they were looked for (it may change on another page).
    game_found: Option<(Option<PathBuf>, Vec<nexus_hud::install::GameInstall>)>,
    game_msg: Option<(Tone, String)>,
    /// Where the PNG screenshots go.
    shots_folder: FolderField,
    /// The game's screenshot folder, and the journal folder it was found for.
    shots_dir: Option<(Option<PathBuf>, Option<PathBuf>)>,
    shots_msg: Option<String>,
    /// The pass the page was last drawn in: a gap means it has just been opened.
    shown_pass: Option<u64>,
    /// The `display` screenshot run: scroll the Display card into view on the first frame.
    reveal_display: bool,
    /// The `voice` screenshot run: Speak these scrolled into view with its first group open, on the first frame.
    reveal_voice: bool,
    confirm_piper_install: bool,
    #[cfg(voice_commands)]
    command_window: recognition::CommandWindow,
    #[cfg(voice_commands)]
    recognition_install: bool,
    #[cfg(voice_commands)]
    recognition_remove: bool,
    #[cfg(all(voice_commands, target_os = "linux"))]
    wayland_hotkeys_dialog: bool,
    #[cfg(any(windows, target_os = "linux"))]
    piper_data_present: bool,
    #[cfg(any(windows, target_os = "linux"))]
    piper_status: crate::tts::VoiceStatus,

}

impl SettingsUi {
    /// `shot_tab`: a screenshot run's `--tab`; `display` opens on the Display card, `voice` on Voice's Speak these.
    pub fn new(shot_tab: Option<&str>) -> Self {
        SettingsUi { reveal_display: shot_tab == Some("display"), reveal_voice: shot_tab == Some("voice"), ..Default::default() }
    }
}

pub const UI_SCALES: [(f32, &str); 6] = [(0.9, "90 %"), (1.0, "100 %"), (1.1, "110 %"), (1.25, "125 %"), (1.5, "150 %"), (1.75, "175 %")];

/// The page's cards.
#[derive(Clone, Copy)]
enum Section {
    Journal,
    Voice,
    Commands,
    Display,
    Overlay,
    Exploration,
    Game,
    Screenshots,
    Agents,
    About,
}

/// Which cards go in which column, for two columns and one. Fixed, so a switch that opens rows in one card never moves
/// the others to another column. Two at most: a third would wrap the rows' descriptions over four or five lines.
fn columns(n: usize) -> Vec<Vec<Section>> {
    use Section::*;
    match n {
        2 => vec![vec![Journal, Display, Exploration, About], vec![Game, Overlay, Screenshots, Agents]],
        _ => vec![vec![Journal, Display, Exploration, Overlay, Game, Screenshots, Agents, About]],
    }
}

/// A card is at least this wide: two columns from 776 pt of page.
const CARD_MIN: f32 = 380.0;

pub fn show(ui: &mut Ui, cx: &mut SettingsCtx<'_>, voice_page: bool) {
    let show_piper_confirmation = cx.ui.confirm_piper_install;
    // Opened just now: the voices are listed again, so one installed meanwhile is offered.
    let pass = ui.ctx().cumulative_pass_nr();
    if cx.ui.shown_pass.is_none_or(|p| p + 1 < pass) {
        cx.refresh_voices = true;
    }
    #[cfg(any(windows, target_os = "linux"))]
    if cx.refresh_voices || std::mem::discriminant(&cx.ui.piper_status) != std::mem::discriminant(&cx.voice) {
        cx.ui.piper_status = cx.voice.clone();
        cx.ui.piper_data_present = EngineKind::PIPER_SUPPORTED && crate::tts::piper_data_present();
    }
    cx.ui.shown_pass = Some(pass);
    // The page's scroll (`widgets::page_scroll`) already keeps clear of its bar: the cards end where the header bar does.
    let avail = ui.available_width();
    let gap = widgets::GAP;
    let n = (((avail + gap) / (CARD_MIN + gap)).floor() as usize).clamp(1, 2);
    let width = (avail - gap * (n as f32 - 1.0)) / n as f32;
    let origin = ui.cursor().min;
    let mut bottom = origin.y;
    let layout = if !voice_page {
        columns(n)
    } else if n == 2 && cfg!(voice_commands) {
        vec![vec![Section::Voice], vec![Section::Commands]]
    } else {
        vec![vec![Section::Voice, Section::Commands]]
    };
    for (i, column) in layout.into_iter().enumerate() {
        let rect = egui::Rect::from_min_size(egui::pos2(origin.x + i as f32 * (width + gap), origin.y), egui::vec2(width, f32::INFINITY));
        let mut col = ui.new_child(egui::UiBuilder::new().id_salt(("settings-column", i)).max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
        col.spacing_mut().item_spacing.y = gap;
        for s in column {
            match s {
                Section::Journal => journal(&mut col, cx),
                Section::Voice => {
                    voice(&mut col, cx);
                }
                Section::Commands => {
                    #[cfg(voice_commands)]
                    recognition::show(&mut col, cx);
                    #[cfg(all(windows, voice_commands))]
                    { cx.changed |= crate::flight_audio::show(&mut col, &mut cx.settings.flight_sounds); }
                }
                Section::Display => {
                    let card = col.scope(|ui| display(ui, cx)).response.rect;
                    if std::mem::take(&mut cx.ui.reveal_display) {
                        col.scroll_to_rect(card, Some(egui::Align::TOP));
                    }
                }
                Section::Exploration => exploration(&mut col, cx),
                Section::Overlay => overlay(&mut col, cx),
                Section::Game => game_folder(&mut col, cx),
                Section::Screenshots => screenshots(&mut col, cx),
                Section::Agents => agents(&mut col, cx),
                Section::About => about(&mut col, cx),
            }
        }
        bottom = bottom.max(col.min_rect().bottom());
    }
    ui.advance_cursor_after_rect(egui::Rect::from_min_max(origin, egui::pos2(origin.x + avail, bottom)));
    if show_piper_confirmation {
        let dialog = egui::Modal::new(egui::Id::new("piper_install"))
            .frame(egui::Frame::new().fill(pal::SIDEBAR).corner_radius(egui::CornerRadius::same(18)).inner_margin(egui::Margin::same(24)))
            .show(ui.ctx(), |ui| {
                ui.set_width(330.0);
                ui.label(role::PANEL_TITLE.text("Install Piper?"));
                ui.add_space(4.0);
                ui.label(RichText::new("Installing Piper requires a download of about 94 MB. Do you want to proceed?").color(pal::DIM));
                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    let cancel = widgets::button(ui, "Cancel").clicked();
                    let install = widgets::primary_button(ui, "Install Piper").clicked();
                    (install, cancel)
                }).inner
            });
        let (install, cancel) = dialog.inner;
        if install {
            cx.settings.tts_engine = EngineKind::Piper;
            cx.settings.tts_voice.clear();
            cx.changed = true;
            #[cfg(any(windows, target_os = "linux"))]
            { cx.piper_action = Some(crate::tts::PiperAction::Install); }
        }
        if install || cancel || dialog.should_close() {
            cx.ui.confirm_piper_install = false;
        }
    } else if cx.ui.confirm_piper_install {
        // Open on the next frame, after the selecting click has closed the dropdown.
        ui.ctx().request_repaint();
    }
}

/// A note in a card's row: a callout in its tone.
fn note(g: &mut Group, tone: Tone, text: &str) {
    g.content(|ui| say(ui, tone, text));
}

/// A message as a callout: its first sentence leads, the rest follows in `DIM`.
pub(crate) fn say(ui: &mut Ui, tone: Tone, text: &str) {
    let (lead, rest) = match text.find(". ").or_else(|| text.find(": ")) {
        Some(i) => (&text[..=i], text[i + 2..].trim_start()),
        None => (text, ""),
    };
    widgets::callout(ui, tone, lead, rest, "");
}

// The stored f32 for 0.90 is just below 0.9. Step from the displayed hundredths
// so the next multiple of 0.1 is 1.00, preserving typed rates such as 0.95.
fn displayed_speech_rate(rate: f32) -> f64 {
    (f64::from(rate) * 100.0).round() / 100.0
}

#[test]
fn speech_rate_buttons_round_trip_stored_values() {
    let step = |rate, up| Steps::By(0.1).step(displayed_speech_rate(rate), up, 0.5, 2.0) as f32;
    assert_eq!(step(step(1.0, false), true), 1.0);
    for tenth in 5..=20 {
        let stored = tenth as f32 / 10.0;
        assert_eq!(step(stored, true), (tenth + 1).min(20) as f32 / 10.0);
        assert_eq!(step(stored, false), (tenth - 1).max(5) as f32 / 10.0);
    }
    assert_eq!(step(0.95, true), 1.0);
    assert_eq!(step(0.95, false), 0.9);
}

/// Voice & Alerts.
fn voice(ui: &mut Ui, cx: &mut SettingsCtx<'_>) {
    let s = &mut *cx.settings;
    let mut changed = false;
    let mut test = false;
    let mut refresh = false;
    let reveal = std::mem::take(&mut cx.ui.reveal_voice);
    widgets::settings_card(ui, "Voice and alerts", |_| {}, |g| {
        changed |= g.switch(&mut s.tts_enabled, "Speak alerts", "Text-to-speech for jumps, scans, missions and price alerts.");
        g.row("Speak from priority", "Alerts less important than this aren't spoken, whatever Speak these says.", |ui| {
            widgets::select(ui, "ttsprio", LEVELS[s.tts_min_priority.min(3) as usize], 120.0, |ui| {
                for (i, n) in LEVELS.iter().enumerate() {
                    changed |= ui.selectable_value(&mut s.tts_min_priority, i as u8, *n).changed();
                }
            });
        });
        changed |= speak_these(g, s, reveal);
        if cfg!(windows) || EngineKind::PIPER_SUPPORTED {
            g.row("Speech engine", "Piper generates each line locally as needed.", |ui| {
                #[cfg(any(windows, target_os = "linux"))]
                if matches!(cx.voice, crate::tts::VoiceStatus::PiperInstalling(_)) {
                    ui.label("Installing Piper…");
                    return;
                }
                widgets::select(ui, "ttsengine", s.tts_engine.effective().label(), 150.0, |ui| {
                    for e in EngineKind::ALL.into_iter().filter(|e| e.available()) {
                        if ui.selectable_label(s.tts_engine.effective() == e, e.label()).clicked() {
                            ui.close();
                            if e == EngineKind::Piper && !crate::tts::piper_installed() {
                                cx.ui.confirm_piper_install = true;
                            } else if s.tts_engine != e {
                                s.tts_engine = e;
                                s.tts_voice.clear();
                                changed = true;
                            }
                        }
                    }
                });
            });
        }
        if cfg!(windows) || cfg!(target_os = "macos") || s.tts_engine.effective() == EngineKind::Piper {
            // Under its label, the card's width: a SAPI voice's name is long ("Microsoft Zira Desktop - English
            // (United States)").
            let piper = s.tts_engine.effective() == EngineKind::Piper;
            let default = if piper { "Kristin · Medium" } else { "Default" };
            if piper {
                use crate::flight_audio::{LANGUAGES, locale};
                g.row("Language", "Built-in alerts and replies follow the voice language.", |ui| {
                    let current = locale(&s.tts_voice).to_owned();
                    let label = LANGUAGES.iter().find(|r| r.0 == current).map_or("English (US)", |r| r.1);
                    widgets::select(ui, "piper_locale", label, 185.0, |ui| {
                        for &(code, name, _, _) in LANGUAGES {
                            let first = cx.voices.iter().find(|v| locale(&v.id) == code);
                            if code != "en_US" && first.is_none() { continue; }
                            if ui.selectable_label(current == code, name).clicked() {
                                if current != code {
                                    s.tts_voice = if code == "en_US" { String::new() } else { first.map(|v| v.id.clone()).unwrap_or_default() };
                                    changed = true;
                                }
                                ui.close();
                            }
                        }
                    });
                });
            }
            g.stacked("Voice", if piper { "Use Test voice to compare speakers at the same speed." } else { "" }, |ui| {
                let name = if s.tts_voice.is_empty() { default.to_owned() } else { voice_name(&s.tts_voice, &cx.voices) };
                let w = ui.available_width();
                let open = widgets::select(ui, "ttsvoice", &name, w, |ui| {
                    let current = crate::flight_audio::locale(&s.tts_voice).to_owned();
                    if !piper || current == "en_US" {
                        changed |= ui.selectable_value(&mut s.tts_voice, String::new(), default).changed();
                    }
                    for v in &cx.voices {
                        if piper && crate::flight_audio::locale(&v.id) != current { continue; }
                        changed |= ui.selectable_value(&mut s.tts_voice, v.id.clone(), &v.name).changed();
                    }
                });
                // Opening the list reads the voices again: one installed a moment ago appears in it.
                let was = egui::Id::new("ttsvoice-open");
                let before = ui.data(|d| d.get_temp::<bool>(was)).unwrap_or(false);
                if open.is_some() && !before {
                    refresh = true;
                }
                ui.data_mut(|d| d.insert_temp(was, open.is_some()));
            });
        }
        g.row("Speech rate", "", |ui| {
            let mut v = displayed_speech_rate(s.tts_rate);
            if widgets::number_field(ui, &mut v, 0.5..=2.0, Steps::By(0.1), 2, "×").changed() {
                s.tts_rate = v as f32;
                changed = true;
            }
        });
        g.row("Volume", "", |ui| {
            let mut pct = (s.tts_volume * 100.0).round() as u32;
            if widgets::whole_field(ui, &mut pct, 0..=100, Steps::By(5.0), " %").changed() {
                s.tts_volume = pct as f32 / 100.0;
                changed = true;
            }
        });
        g.row("Banners stay for", "", |ui| {
            let mut secs = s.toast_seconds.round() as u32;
            if widgets::whole_field(ui, &mut secs, 2..=30, Steps::By(1.0), " s").changed() {
                s.toast_seconds = secs as f32;
                changed = true;
            }
        });
        g.content(|ui| {
            ui.spacing_mut().item_spacing.y = space::S12;
            #[cfg(any(windows, target_os = "linux"))]
            if let crate::tts::VoiceStatus::PiperInstalling(progress) = cx.voice {
                package_progress(ui, progress);
                return;
            }
            #[cfg(any(windows, target_os = "linux"))]
            let needs_install = s.tts_engine == EngineKind::Piper && matches!(cx.voice,
                crate::tts::VoiceStatus::PiperNeedsInstall | crate::tts::VoiceStatus::PiperInstallFailed(_));
            #[cfg(not(any(windows, target_os = "linux")))]
            let needs_install = false;
            if needs_install {
                if widgets::button(ui, "Install Piper").clicked() { cx.ui.confirm_piper_install = true; }
            } else if widgets::button(ui, &format!("{} Test voice", icon::SPEAKER_HIGH)).clicked() {
                test = true;
            }
            if let Some((tone, text)) = voice_line(&cx.voice) {
                say(ui, tone, &text);
            }
            if (cfg!(windows) || cfg!(target_os = "macos")) && !s.tts_voice.is_empty() && !cx.voices.is_empty() && !cx.voices.iter().any(|v| v.id == s.tts_voice) {
                let engine = if cfg!(target_os = "macos") { "macOS speech" } else { s.tts_engine.label() };
                let text = format!("The chosen voice isn't installed for {engine}: the default voice speaks instead.");
                say(ui, Tone::Warn, &text);
            }
        });
        #[cfg(any(windows, target_os = "linux"))]
        if cx.ui.piper_data_present {
            g.content(|ui| {
                let confirm_id = ui.id().with("confirm_remove_piper");
                let confirming = ui.data(|data| data.get_temp::<bool>(confirm_id)).unwrap_or(false);
                if confirming {
                    ui.label("Remove Piper and all installed voice packs? Reinstalling restores Kristin only.");
                    ui.horizontal(|ui| {
                        if widgets::button(ui, "Remove Piper").clicked() {
                            if s.tts_engine == EngineKind::Piper {
                                s.tts_engine = EngineKind::WinRt;
                                s.tts_voice.clear();
                                changed = true;
                            }
                            cx.piper_action = Some(crate::tts::PiperAction::Remove);
                            ui.data_mut(|data| data.remove::<bool>(confirm_id));
                        }
                        if widgets::button(ui, "Cancel").clicked() {
                            ui.data_mut(|data| data.remove::<bool>(confirm_id));
                        }
                    });
                } else if !matches!(cx.voice, crate::tts::VoiceStatus::PiperInstalling(_))
                    && widgets::button(ui, "Uninstall Piper").clicked()
                {
                    ui.data_mut(|data| data.insert_temp(confirm_id, true));
                }
            });
        }
    });
    cx.changed |= changed;
    cx.test_voice |= test;
    cx.refresh_voices |= refresh;
}

/// Speak from priority's levels, 0 to 3.
const LEVELS: [&str; 4] = ["Low", "Normal", "High", "Critical"];

/// How Speak these and Speak from priority go together, under Speak these.
const SPEAK_THESE: &str = "An alert is spoken when its row is on and it is at least as important as Speak from priority. \
Speak from priority is the quick setting: a row below it stays silent whatever its switch says, and says so.\n\n\
Every row is on at first, so nothing that was spoken before is silent until you switch it off. A scan that is notable \
for its kind and worth at least High-value body too is in two rows: it's spoken if either is on.\n\n\
Alerts shown on screen only (docking, codex entries, carrier jumps) have nothing to say, so they aren't listed.";

/// Settings › Voice › Speak these: the topics of the alerts that speak ([`nexus_model::TOPICS`]), in their groups, each
/// group folding open, each topic a switch with what it announces. Returns true when one was switched.
fn speak_these(g: &mut Group, s: &mut Settings, reveal: bool) -> bool {
    use nexus_model::{AlertKind, TOPICS};
    let mut changed = false;
    g.row("Speak these", "Which alerts are spoken, by what they're about.", |_| {});
    let mut kinds: Vec<AlertKind> = Vec::new();
    for i in TOPICS.iter().filter(|i| i.spoken) {
        if kinds.last() != Some(&i.kind) {
            kinds.push(i.kind);
        }
    }
    let min = s.tts_min_priority;
    for (n, kind) in kinds.into_iter().enumerate() {
        let rows: Vec<&nexus_model::TopicInfo> = TOPICS.iter().filter(|i| i.spoken && i.kind == kind).collect();
        let on = rows.iter().filter(|i| s.topic_on(i.topic)).count();
        // On, but every alert of it below Speak from priority.
        let silenced = rows.iter().filter(|i| s.topic_on(i.topic) && crate::settings::priority_level(i.priority.1) < min).count();
        let id = egui::Id::new(("speak-these-open", kind.label()));
        let mut open = g.ui.data_mut(|d| d.get_persisted::<bool>(id)).unwrap_or(false) || (reveal && n == 0);
        g.content(|ui| {
            let r = ui
                .horizontal(|ui| {
                    widgets::disclosure(ui, &mut open, kind.label());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(role::SECONDARY.text(group_count(on, rows.len(), silenced)));
                    });
                })
                .response;
            if reveal && n == 0 {
                ui.scroll_to_rect(r.rect, Some(egui::Align::Center));
            }
        });
        g.ui.data_mut(|d| d.insert_persisted(id, open));
        if !open {
            continue;
        }
        for i in rows {
            let mut v = s.topic_on(i.topic);
            let detail = format!("{}\n{}", i.says, priority_note(i.priority, min));
            if g.switch(&mut v, i.name, &detail) {
                s.set_topic(i.topic, v);
                changed = true;
            }
        }
    }
    // The explanation at the end of what it explains (docs/DESIGN.md › Explanation).
    g.content(|ui| widgets::explain(ui, "settings.speak-these", "How Speak these and Speak from priority go together", SPEAK_THESE));
    changed
}

/// A Speak these row's priority, and whether Speak from priority (`min`, 0 to 3) silences it.
fn priority_note((lo, hi): (nexus_model::Priority, nexus_model::Priority), min: u8) -> String {
    use crate::settings::priority_level as level;
    let name = |p| LEVELS[level(p) as usize];
    let what = if lo == hi { format!("Priority {}", name(lo)) } else { format!("Priority {} or {}", name(lo), name(hi)) };
    let m = LEVELS[min.min(3) as usize];
    let note = if level(hi) < min {
        format!("{what}: silent while Speak from priority is {m}.")
    } else if level(lo) < min {
        format!("{what}: only the {m} ones are spoken while Speak from priority is {m}.")
    } else {
        format!("{what}.")
    };
    if hi == nexus_model::Priority::Critical {
        format!("{note} A critical alert: switched off, it's silent even at Critical.")
    } else {
        note
    }
}

/// A Speak these group's count: its rows on, and of those how many Speak from priority silences.
fn group_count(on: usize, rows: usize, silenced: usize) -> String {
    match silenced {
        0 => format!("{on} of {rows} on"),
        n => format!("{on} of {rows} on, {n} silenced by priority"),
    }
}

/// Settings › Exploration.
fn exploration(ui: &mut Ui, cx: &mut SettingsCtx<'_>) {
    let s = &mut *cx.settings;
    let mut changed = false;
    widgets::settings_card(ui, "Exploration", |_| {}, |g| {
        g.row("High-value body", "Bodies worth at least this much are highlighted and announced.", |ui| {
            let mut hv = s.high_value_threshold as f64 / 1e6;
            if widgets::number_field(ui, &mut hv, 0.1..=10.0, Steps::By(0.5), 1, " M Cr").changed() {
                s.high_value_threshold = (hv * 1e6).round() as i64;
                changed = true;
            }
        });
        changed |= g.switch(&mut s.auto_page, "Follow my flight", "Exploration while you fly a system, Exobiology near a planet with life, Navigation in the galaxy map or when a jump charges or the system is done. Only while you're on one of those pages.");
        g.row("Planet view below", "Closer than this to a planet with biology left to analyse, Exobiology opens instead of Exploration, until you climb a tenth higher.", |ui| {
            let mut km = s.auto_page_altitude_km.round() as u32;
            if widgets::whole_field(ui, &mut km, 10..=500, Steps::By(10.0), " km").changed() {
                s.auto_page_altitude_km = km as f32;
                changed = true;
            }
        });
        changed |= g.switch(&mut s.known_bodies, "Bodies known before you scan", "In an unpopulated system, Current system lists the planets and moons others have shared that you haven't scanned yet, with their likely species and footfall. Asks Spansh, and EDGalaxyData's archive of EDDN scans for a few biology bodies, once per system while the tab shows it.");
    });
    cx.changed |= changed;
}

/// Settings › Display: the size of text and controls, in fixed steps; explanations hidden, and what was closed brought
/// back (texts.rs keeps both, and saves them in a live run only).
fn display(ui: &mut Ui, cx: &mut SettingsCtx<'_>) {
    let s = &mut *cx.settings;
    let mut changed = false;
    let ctx = ui.ctx().clone();
    let (mut hide, any_closed) = crate::texts::read(&ctx, |t| (t.hide_explanations, t.any_closed()));
    widgets::settings_card(ui, "Display", |_| {}, |g| {
        // Fixed steps, not a slider: zooming while dragging rescales the slider under the pointer, which runs the value
        // off to either end.
        g.stacked("Text and controls size", "Ctrl + and Ctrl − also change the size; Ctrl 0 goes back to 100 %.", |ui| {
            let mut scale = s.ui_scale;
            if widgets::segmented(ui, &mut scale, &UI_SCALES) {
                s.ui_scale = scale;
                changed = true;
            }
        });
        use crate::settings::HeaderSize as H;
        let detail = format!(
            "Compact: one bar holds the title and the page's tabs, tighter with the rest of the tabs under More in a window narrower than {} pt or lower than {} pt. Roomy: a large title with its line under it, and every tab under that on as many rows as it needs.",
            H::COMPACT_BELOW_WIDTH, H::COMPACT_BELOW_HEIGHT
        );
        g.stacked("Header and tabs", &detail, |ui| {
            changed |= widgets::segmented(ui, &mut s.header, &[(H::Compact, "Compact"), (H::Roomy, "Roomy")]);
        });
        use crate::settings::SidebarSize as Sb;
        let detail = format!(
            "The arrow on the sidebar's edge switches between page names and icons only, and the choice stays. Automatic, icons only in a window narrower than {} pt, comes back only here.",
            Sb::ICONS_BELOW_WIDTH
        );
        g.stacked("Sidebar", &detail, |ui| {
            changed |= widgets::segmented(ui, &mut s.sidebar, &[(Sb::Automatic, "Automatic"), (Sb::Full, "Page names"), (Sb::Icons, "Icons only")]);
        });
        let tip = "The line under a page's filters starts closed, both what the view shows and the facts about its results (only the first 100 listed, how many a search found), leaving an info icon beside the result count: hover it to read the line, click it to bring that one back. With the Roomy header, the line under a page's title that only says what the page is goes into the title's tooltip. Warnings, banners and lines that say what to do now still show.";
        if g.row("Hide explanations", "The lines under a page's filters start closed; the info icon beside the results still has them.", |ui| widgets::switch(ui, &mut hide).on_hover_text(tip).changed()) {
            crate::texts::update(&ctx, |t| t.hide_explanations = hide);
        }
        g.row("Closed texts", "Explanations and blue banners you closed with their X stay closed, also after a restart.", |ui| {
            let tip = if any_closed { "Every explanation and banner you closed shows again (with Hide explanations on, explanations come back as their info icon)." } else { "Nothing is closed." };
            let r = ui.add_enabled_ui(any_closed, |ui| widgets::button(ui, "Show closed texts again")).inner.on_hover_text(tip).on_disabled_hover_text(tip);
            if r.clicked() {
                crate::texts::update(&ctx, crate::texts::TextPrefs::forget_all);
            }
        });
        if crate::tray::Tray::is_supported() {
            let desc = if cfg!(windows) {
                "Closing the window hides Elite Nexus to the Windows notification area so live sync, voice and the overlay keep running. Right-click the tray icon and choose Quit to exit."
            } else {
                "Closing the window minimises Elite Nexus to the Dock so live sync and voice keep running. Use Command+Q to quit."
            };
            changed |= g.switch(&mut s.close_to_tray, "Minimize to system tray on close", desc);
        }
        if crate::christmas::show_controls(s.christmas_effects, !cx.live, None) {
            changed |= g.switch(
                &mut s.christmas_effects,
                "Christmas effects",
                "Santa hat on the sidebar icon, header string lights, Dashboard Merry Christmas greeting and gentle snow through 2 January. Pauses automatically while Elite Nexus is in the background.",
            );
        }
    });
    cx.changed |= changed;
}

/// Settings › Journal: what's read, from where, and the folder to read from.
fn journal(ui: &mut Ui, cx: &mut SettingsCtx<'_>) {
    let st = cx.status;
    let (dot, phase) = match &st.phase {
        Phase::Starting => (pal::GRAY, "Starting".to_string()),
        Phase::Loading { done, total } => (pal::BLUE, format!("Loading {done} of {total}")),
        Phase::Live => (pal::GOOD, "Live".to_string()),
        Phase::Error(_) => (pal::BAD, "Error".to_string()),
    };
    widgets::settings_card(
        ui,
        "Journal",
        |ui| {
            widgets::title_state(ui, dot, &phase);
        },
        |g| {
            g.content(|ui| {
                let files = st.files.to_string();
                let size = format!("{:.1} MB", st.bytes as f64 / 1e6);
                let load = format!("{:.0} ms", st.load_ms);
                let live = st.live_events.to_string();
                let figures = [
                    Figure::new(&files, "Journal files").zero(st.files == 0),
                    Figure::new(&size, "On disk").zero(st.bytes == 0),
                    Figure::new(&load, "History load time"),
                    Figure::new(&live, "Live events this run").zero(st.live_events == 0),
                ];
                // Four across when they fit, else two and two (never three over one).
                if ui.available_width() >= 520.0 {
                    widgets::figure_row(ui, &figures);
                } else {
                    ui.spacing_mut().item_spacing.y = space::S12;
                    widgets::figure_row(ui, &figures[..2]);
                    widgets::figure_row(ui, &figures[2..]);
                }
            });
            if let Phase::Error(e) = &st.phase {
                note(g, Tone::Danger, e);
            }
            let folder = st.journal_dir.as_ref().map(|p| p.display().to_string()).unwrap_or_else(|| "Not found".into());
            path_row(g, "Folder", &folder);
            if let Some(file) = &st.current_file {
                path_row(g, "Following", file);
            }
            g.stacked("Custom journal folder", "Empty: Elite Nexus finds the folder by itself.", |ui| journal_setup(ui, cx));
            if !st.errors.is_empty() {
                g.content(|ui| {
                    ui.spacing_mut().item_spacing.y = space::S8;
                    for e in st.errors.iter().rev().take(5) {
                        say(ui, Tone::Danger, e);
                    }
                });
            }
        },
    );
}

/// A row naming a folder or a file: its label over the path, which wraps rather than being cut short.
fn path_row(g: &mut Group, title: &str, path: &str) {
    g.content(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.label(role::BODY.text(title));
        ui.add(egui::Label::new(role::SECONDARY.text(path)).wrap());
    });
}

/// Settings › AI agents: AI programs on this computer (MCP clients such as Claude Code) may use the tools Ask uses,
/// read-only. Off until switched on.
fn agents(ui: &mut Ui, cx: &mut SettingsCtx<'_>) {
    let exe = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_else(|_| "EliteNexus".into());
    let state = agents_state(&cx.agents);
    let ai = &mut cx.settings.ai;
    let mut changed = false;
    widgets::settings_card(ui, "AI agents", |_| {}, |g| {
        changed |= g.switch(&mut ai.agents, "Let AI agents read Elite Nexus", "Claude Code, Claude Desktop and other MCP clients on this computer can use the tools Ask uses, to read only.");
        if ai.agents {
            g.content(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(role::BODY.text("State"));
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = space::S8;
                    let (r, _) = ui.allocate_exact_size(egui::vec2(7.0, role::SECONDARY.line), egui::Sense::hover());
                    ui.painter().circle_filled(r.center(), 3.5, state.0);
                    ui.add(egui::Label::new(role::SECONDARY.text(&state.1)).wrap());
                });
            });
        }
        g.row("Claude Code", "Run this once in a terminal.", |ui| copy_button(ui, "mcp-claude-code", "Copy command", &claude_code_command(&exe)));
        g.row("Claude Desktop", "Add it under mcpServers in claude_desktop_config.json, then restart Claude Desktop.", |ui| copy_button(ui, "mcp-claude-desktop", "Copy entry", &claude_desktop_entry(&exe)));
        g.content(|ui| {
            footnote(
                ui,
                "The agent starts Elite Nexus' own program with --mcp, which hands each call to this window over a pipe on this computer, never the network. An agent reads what Ask reads: your commander, ships, cargo, materials, ranks, engineers, journal, the market database and Spansh. It changes nothing in the game or in Elite Nexus and plans no routes. One call at a time, at most 30 a minute (10 of them from Spansh or EDGalaxyData).",
            );
        });
    });
    cx.changed |= changed;
}

/// The agents' state in a line, and its dot's colour.
fn agents_state(s: &crate::mcp::Status) -> (egui::Color32, String) {
    if let Some(e) = &s.error {
        return (pal::BAD, e.clone());
    }
    if !s.started {
        return (pal::GRAY, "Not in a screenshot run: agents are answered only when Elite Nexus runs normally.".into());
    }
    if !s.listening {
        return (pal::GRAY, "Starting…".into());
    }
    let calls = match s.last {
        Some((tool, at)) if s.answered > 0 => {
            let secs = at.elapsed().as_secs();
            let ago = if secs < 60 { format!("{secs} s") } else if secs < 3600 { format!("{} min", secs / 60) } else { format!("{} h", secs / 3600) };
            format!("{} call{} answered this run, the last ({tool}) {ago} ago", s.answered, if s.answered == 1 { "" } else { "s" })
        }
        _ => "no calls yet this run".into(),
    };
    let refused = if s.refused > 0 { format!(", {} refused over the limits", s.refused) } else { String::new() };
    (pal::GOOD, format!("Waiting for agents: {calls}{refused}"))
}

/// Claude Code's command that adds Elite Nexus for every project of this user.
fn claude_code_command(exe: &str) -> String {
    format!("claude mcp add --scope user elite-nexus -- \"{exe}\" --mcp")
}

/// Claude Desktop's `mcpServers` entry: only the entry, so it goes beside the commander's other servers.
fn claude_desktop_entry(exe: &str) -> String {
    let entry = serde_json::json!({ "command": exe, "args": ["--mcp"] });
    format!("\"elite-nexus\": {}", serde_json::to_string_pretty(&entry).unwrap_or_default())
}

/// A button that puts `text` on the clipboard and says so for a moment; the text shows on hover.
fn copy_button(ui: &mut Ui, id: &str, label: &str, text: &str) {
    let key = egui::Id::new(("copied", id));
    let now = ui.input(|i| i.time);
    let copied = ui.ctx().data(|d| d.get_temp::<f64>(key)).is_some_and(|t| now - t < 2.0);
    let shown = if copied { format!("{} Copied", icon::CHECK) } else { format!("{} {label}", icon::COPY) };
    if widgets::button(ui, &shown).on_hover_text(text).clicked() {
        ui.ctx().copy_text(text.to_string());
        ui.ctx().data_mut(|d| d.insert_temp(key, now));
    }
    if copied {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
    }
}

/// Settings › Overlay: the island at the top of the game's screen.
fn overlay(ui: &mut Ui, cx: &mut SettingsCtx<'_>) {
    let running = cx.overlay_see_through;
    let o = &mut cx.settings.overlay;
    let mut changed = false;
    widgets::settings_card(ui, "Overlay", |_| {}, |g| {
        changed |= g.switch(&mut o.enabled, "Show the overlay", "A small black island at the top of the game's screen: it says what's going on in a word or two, opens up for the moments that need you and fades away when nothing does.");
        if o.enabled
            && let Some(err) = cx.overlay_worker_error
        {
            note(g, Tone::Warn, err);
        }
        changed |= g.switch(&mut o.locked, "Locked", "Clicks go through to the game, which keeps the focus. Unlock it to drag it elsewhere; a click on it then opens its page here.");
        if cx.monitors.len() > 1 || o.monitor.is_some() {
            let selected = match o.monitor.as_deref() {
                None => "Automatic".to_string(),
                Some(id) => cx
                    .monitors
                    .iter()
                    .enumerate()
                    .find(|(_, m)| m.id == id)
                    .map(|(i, m)| crate::overlay::platform::monitor_label(m, i))
                    .unwrap_or_else(|| format!("{id} (disconnected)")),
            };
            let hint = if cfg!(windows) {
                "Automatic puts the overlay on the monitor where Elite Dangerous runs."
            } else {
                "Pick which monitor shows the overlay; Automatic uses the default screen."
            };
            g.stacked("Monitor", hint, |ui| {
                widgets::select(ui, "overlay_monitor", &selected, ui.available_width().min(360.0), |ui| {
                    if ui.selectable_label(o.monitor.is_none(), "Automatic").clicked() && o.monitor.is_some() {
                        o.monitor = None;
                        o.position = None;
                        changed = true;
                    }
                    for (i, m) in cx.monitors.iter().enumerate() {
                        let label = crate::overlay::platform::monitor_label(m, i);
                        if ui.selectable_label(o.monitor.as_deref() == Some(m.id.as_str()), label).clicked() && o.monitor.as_deref() != Some(m.id.as_str()) {
                            o.monitor = Some(m.id.clone());
                            o.position = None;
                            changed = true;
                        }
                    }
                });
            });
        }
        g.stacked("Where", "", |ui| {
            let mut anchor = o.anchor;
            if widgets::segmented(ui, &mut anchor, &[(Anchor::Left, "Top left"), (Anchor::Centre, "Top centre"), (Anchor::Right, "Top right")]) {
                o.anchor = anchor;
                o.position = None;
                changed = true;
            }
            let reset_label = if o.monitor.is_some() { "Back to the top of the screen" } else { "Back to the top of the game's screen" };
            if o.position.is_some() && widgets::button(ui, reset_label).on_hover_text("Where you dragged it is forgotten").clicked() {
                o.position = None;
                changed = true;
            }
        });
        g.stacked("Size", "", |ui| {
            let mut scale = o.scale;
            if widgets::segmented(ui, &mut scale, &crate::overlay::window::SCALES) {
                o.scale = scale;
                changed = true;
            }
        });
        changed |= g.switch(&mut o.keep_minimal, "Keep it when idle", "The island stays at the top instead of fading away when there's nothing to say: it keeps your next jump or a market you pinned in view, and is a small empty capsule only when there's neither.");
        changed |= g.switch(&mut o.always_visible, "Visible over every window", "Off, it shows only while Elite Dangerous or Elite Nexus is the window in front. macOS doesn't say which window that is, so there it always shows; on Wayland it's told through XWayland, and shows whenever that can't say (a game running natively on Wayland).");
        let opaque = if cfg!(windows) {
            "Off, the island is a small opaque window in its rounded shape that switches size instead of changing shape smoothly."
        } else {
            "Off, the island is a small opaque black window with square corners that switches size instead of changing shape smoothly."
        };
        changed |= g.switch(&mut o.see_through, "See-through", &format!("Only the island is drawn, and the game shows all around it. {opaque} Applies after a restart."));
        // Found at start: some computers can't draw a see-through window at all.
        if let Some(why) = crate::overlay::window::NoSeeThrough::found().filter(|_| o.see_through) {
            note(g, Tone::Warn, why.words());
        } else if o.see_through != running {
            note(g, Tone::Warn, "Restart Elite Nexus for this to take effect.");
        }
        changed |= g.switch(&mut o.vr, "VR mode", "An opaque panel of fixed size that never hides, with larger text, to mirror into a headset (the user guide says how).");
        changed |= g.switch(&mut o.xsoverlay, "Alerts in XSOverlay", "Important alerts also appear as XSOverlay notifications in your headset. They're sent only to XSOverlay on this computer (port 42069).");
        g.content(|ui| footnote(ui, "The game hides every overlay in exclusive fullscreen: set Options › Graphics › Display to Borderless or Windowed."));
    });
    cx.changed |= changed;
}

/// Settings › About: the version, updates, support, the data folder and the licence.
fn about(ui: &mut Ui, cx: &mut SettingsCtx<'_>) {
    let mut changed = false;
    let data_dir = cx.data_dir;
    widgets::settings_card(
        ui,
        "About",
        |_| {},

        |g| {
            g.value("Version", format!("Elite Nexus {}", env!("CARGO_PKG_VERSION")));
            changed |= cx.update.about_rows(g, &mut cx.settings.updates, cx.live);
            g.row("Support Elite Nexus", "It's free, with no ads. If it helps you, GitHub Sponsors keeps it going.", |ui| {
                if widgets::link(ui, &format!("{} Sponsor {}", icon::HEART, icon::ARROW_SQUARE_OUT)).on_hover_text(SPONSOR_URL).clicked() {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(SPONSOR_URL));
                }
            });
            let d = data_dir.display().to_string();
            g.row("Data folder", &format!("Settings, the market database, nexus.log and, after a crash, crash.log: {d}"), |ui| {
                if widgets::button(ui, "Open").clicked() {
                    folders::reveal(data_dir);
                }
            });
            #[cfg(target_os = "linux")]
            app_menu(g);
            g.content(|ui| {
                footnote(ui, "Elite Nexus is free software under the GNU GPL, version 3 or later, and comes with no warranty. A changed version must say that it is one and may not be presented as Elite Nexus (LICENSE-ADDITIONAL-TERMS.md). Source: github.com/uruskan/EliteNexus. Elite Dangerous is a trademark of Frontier Developments plc; Elite Nexus is an unofficial community tool.");
            });
        },
    );
    cx.changed |= changed;
}

/// The last speech attempt in a line, and how it reads, when there is something to say about it.
fn voice_line(status: &crate::tts::VoiceStatus) -> Option<(Tone, String)> {
    use crate::tts::VoiceStatus;
    match status {
        VoiceStatus::Untried => None,
        #[cfg(any(windows, target_os = "linux"))]
        VoiceStatus::PiperNeedsInstall => Some((Tone::Info, "Piper needs to be installed before it can speak.".into())),
        #[cfg(any(windows, target_os = "linux"))]
        VoiceStatus::PiperInstalling(_) => None,
        #[cfg(any(windows, target_os = "linux"))]
        VoiceStatus::PiperReady => Some((Tone::Info, "Piper is installed. The voice works offline.".into())),
        #[cfg(any(windows, target_os = "linux"))]
        VoiceStatus::PiperInstallFailed(why) => Some((Tone::Warn, format!("Piper could not be installed. {why}"))),
        #[cfg(any(windows, target_os = "linux"))]
        VoiceStatus::PiperRemoved => Some((Tone::Info, "Piper was removed.".into())),
        #[cfg(any(windows, target_os = "linux"))]
        VoiceStatus::PiperNothingToRemove => Some((Tone::Info, "There are no Piper files to remove.".into())),
        #[cfg(any(windows, target_os = "linux"))]
        VoiceStatus::PiperRemoveFailed(why) => Some((Tone::Warn, format!("Piper could not be removed. {why}"))),
        VoiceStatus::Spoke(engine) => Some((Tone::Info, format!("Speaking through {}. Nothing heard? Check the volume of the sound device it uses.", program_name(engine)))),
        VoiceStatus::Missing if cfg!(target_os = "macos") => Some((Tone::Warn, "Voice uses macOS's own say (/usr/bin/say), which isn't there.".into())),
        VoiceStatus::Missing => Some((
            Tone::Warn,
            "Voice needs speech-dispatcher (spd-say) or espeak-ng, and neither is installed: install the speech-dispatcher package with its espeak-ng module, then restart Elite Nexus.".into(),
        )),
        VoiceStatus::Failed(engine, why) => Some((
            Tone::Danger,
            if *engine == "spd-say" {
                format!("spd-say couldn't speak: {why}. speech-dispatcher needs an output module too, for example speech-dispatcher-espeak-ng on Fedora and Nobara.")
            } else {
                format!("{} couldn't speak: {why}.", program_name(engine))
            },
        )),
    }
}

/// The chosen voice as the voice list shows it. Before the engine has listed its voices, a voice can't be named yet.
fn voice_name(id: &str, voices: &[VoiceInfo]) -> String {
    if id.is_empty() {
        return "Default".into();
    }
    match voices.iter().find(|v| v.id == id) {
        Some(v) => v.name.clone(),
        None if voices.is_empty() => "…".into(),
        None => "Not installed".into(),
    }
}

/// A speech program as the commander knows it: `say`, not `/usr/bin/say`.
fn program_name(engine: &str) -> &str {
    std::path::Path::new(engine).file_name().and_then(|n| n.to_str()).unwrap_or(engine)
}

/// Before a commander is loaded (the journal folder can't be read, or holds no commander yet), every page but Settings
/// shows this: the problem as a banner and, under it, the journal folder as a form card, so the folder can be set
/// before any commander is loaded (a laptop reading another PC's journals has no Saved Games folder of its own).
pub fn journal_problem(ui: &mut Ui, cx: &mut SettingsCtx<'_>, title: &str, hint: &str) {
    ui.vertical_centered(|ui| {
        ui.set_max_width(720.0);
        ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.add_space(space::S8);
            let tone = if matches!(cx.status.phase, Phase::Error(_)) { Tone::Danger } else { Tone::Warn };
            widgets::banner(ui, tone, title, hint);
            ui.add_space(space::S16);
            widgets::settings_card(ui, "Journal folder", |_| {}, |g| {
                let folder = cx.status.journal_dir.as_ref().map(|p| p.display().to_string()).unwrap_or_else(|| "None found".into());
                path_row(g, "Reading", &folder);
                g.stacked("Custom journal folder", "Empty: Elite Nexus finds the folder by itself.", |ui| journal_setup(ui, cx));
            });
        });
    });
}

/// The journal folder setting with, on Linux and macOS, where Elite Nexus looks by itself. Also shown under a journal
/// problem on every page, so the folder can be set before any commander is loaded.
pub fn journal_setup(ui: &mut Ui, cx: &mut SettingsCtx<'_>) {
    journal_folder(ui, cx);
    if cfg!(not(windows)) {
        let hint = if cfg!(target_os = "macos") {
            "macOS: Elite Nexus looks in the game's prefix in every Steam library, where NotProton (Steam Play for macOS) keeps it (~/Library/Application Support/Steam/steamapps/compatdata/359320/pfx/drive_c/users/steamuser/Saved Games/Frontier Developments/Elite Dangerous), then in CrossOver's bottles, ~/.wine and Whisky's bottles. For any other Wine prefix, enter its folder here: Bindings and HUD colours then use the Options folder in that same prefix."
        } else {
            "Linux: Elite Nexus looks in the game's Proton prefix in every Steam library (steamapps/compatdata/359320/pfx/drive_c/users/steamuser/Saved Games/Frontier Developments/Elite Dangerous), then in Lutris's and Heroic's usual folders. For any other Wine prefix, enter its folder here: Bindings and HUD colours then use the Options folder in that same prefix."
        };
        footnote(ui, hint);
    }
}

/// The custom journal folder: typed, pasted or picked; checked for journals when entered, and read from at once
/// when it holds them.
fn journal_folder(ui: &mut Ui, cx: &mut SettingsCtx<'_>) {
    let st = &mut *cx.ui;
    let current = cx.settings.journal_dir.clone();
    let entered = st.journal.line(ui, "journal", &current, "Found automatically", "Elite Dangerous's journal folder");
    if widgets::button(ui, &format!("{} Reload journals", icon::ARROW_CLOCKWISE)).on_hover_text("Reads every journal again, from the folder set here").clicked() {
        cx.restart_core = true;
        st.journal_msg = None;
    }
    if let Some(dir) = entered {
        cx.settings.journal_dir = dir.clone();
        cx.changed = true;
        st.journal_msg = None;
        match dir {
            // Back to the folder found automatically: read it now.
            None => {
                cx.restart_core = true;
                st.journal_check = None;
                st.journal_msg = Some((Tone::Info, "Back to the folder Elite Nexus finds by itself.".into()));
            }
            Some(dir) => st.journal_check = Some(Job::spawn(ui.ctx(), move || (dir.clone(), nexus_journal::paths::check_journal_folder(&dir)))),
        }
    }
    // A check whose worker panicked answers as a folder that couldn't be opened, rather than spinning for the rest of the run.
    let lost = || (cx.settings.journal_dir.clone().unwrap_or_default(), JournalFolderCheck::Unreadable("the check stopped unexpectedly; crash.log has why".into()));
    if let Some((dir, check)) = st.journal_check.as_mut().and_then(|j| j.poll_or(lost)) {
        st.journal_check = None;
        // Only if the folder is still the one entered.
        if cx.settings.journal_dir.as_ref() == Some(&dir) {
            let reading = cx.status.journal_dir.as_ref().map(|d| d.display().to_string()).unwrap_or_else(|| "no folder".into());
            st.journal_msg = Some(match check {
                JournalFolderCheck::Journals { dir: found, files } => {
                    cx.restart_core = true;
                    let files = if files == 1 { "1 journal file".to_string() } else { format!("{files} journal files") };
                    if found == dir {
                        (Tone::Info, format!("Reading {files} from this folder."))
                    } else {
                        let msg = format!("The journals are in {}, inside that folder: reading {files} from there.", found.display());
                        cx.settings.journal_dir = Some(found);
                        (Tone::Info, msg)
                    }
                }
                JournalFolderCheck::Empty => (Tone::Warn, format!("No journal files (Journal.….log) in this folder, so Elite Nexus keeps reading {reading} for now. The folder is saved: Reload journals, or the next start, switches to it.")),
                JournalFolderCheck::Unreadable(e) => (
                    Tone::Danger,
                    format!("Elite Nexus can't open this folder ({e}), so it keeps reading {reading} for now. The folder is saved: Reload journals, or the next start, tries it again. A folder on another computer needs that computer on and the folder shared."),
                ),
            });
        }
    }
    if st.journal_check.is_some() {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(role::SECONDARY.text("Looking for journals in that folder…"));
        });
    }
    if let Some((tone, msg)) = &st.journal_msg {
        say(ui, *tone, msg);
    }
}

/// The game folder: found automatically, or chosen here (HUD & cockpit and Bindings use it).
fn game_folder(ui: &mut Ui, cx: &mut SettingsCtx<'_>) {
    let st = &mut *cx.ui;
    let chosen = nexus_hud::install::game_dir();
    if st.game_found.as_ref().is_none_or(|(c, _)| *c != chosen) {
        st.game_found = Some((chosen, nexus_hud::install::installs()));
    }
    let found = st.game_found.as_ref().map(|(_, f)| f.as_slice()).unwrap_or_default();
    let in_use = folders::game_folder_text(found);
    let mut entered = None;
    let (dot, state) = if in_use.is_some() { (pal::GOOD, "Found") } else { (pal::WARN, "Not found") };
    widgets::settings_card(
        ui,
        "Game",
        |ui| {
            widgets::title_state(ui, dot, state);
        },
        |g| {
            path_row(g, "Game folder", in_use.as_deref().unwrap_or("Not found"));
            let current = cx.settings.game_dir.clone();
            g.stacked("Custom game folder", "HUD & cockpit and the game's built-in control presets (Bindings) need it.", |ui| {
                entered = st.game.line(ui, "game", &current, "Found automatically", "Elite Dangerous's folder");
                if let Some((tone, msg)) = &st.game_msg {
                    say(ui, *tone, msg);
                } else if current.is_some() && in_use.is_none() {
                    say(ui, Tone::Warn, "No EliteDangerous64.exe in that folder or under it.");
                }
            });
            g.content(|ui| footnote(ui, folders::GAME_FOLDER_HINT));
        },
    );
    if let Some(dir) = entered {
        folders::set_game_dir(&mut cx.settings.game_dir, dir);
        cx.changed = true;
        let found = nexus_hud::install::installs();
        st.game_msg = Some(match (folders::game_folder_text(&found), &cx.settings.game_dir) {
            (Some(f), Some(_)) => (Tone::Info, format!("Found the game: {f}.")),
            (Some(f), None) => (Tone::Info, format!("Back to the folder found automatically: {f}.")),
            (None, Some(_)) => (Tone::Warn, "No EliteDangerous64.exe in that folder or under it, so HUD & cockpit and Bindings have no game folder.".into()),
            (None, None) => (Tone::Warn, "Elite Nexus doesn't find the game by itself on this computer: choose its folder here.".into()),
        });
        st.game_found = Some((cx.settings.game_dir.clone(), found));
    }
}

/// Settings › Screenshots: each new screenshot saved again as a PNG (screenshots.rs).
fn screenshots(ui: &mut Ui, cx: &mut SettingsCtx<'_>) {
    let st = &mut *cx.ui;
    let journal = cx.status.journal_dir.clone();
    if st.shots_dir.as_ref().is_none_or(|(j, _)| *j != journal) {
        st.shots_dir = Some((journal.clone(), nexus_journal::paths::screenshots_dir(journal.as_deref())));
    }
    let game_dir = st.shots_dir.as_ref().and_then(|(_, d)| d.clone());
    let p = &mut cx.settings.screenshots;
    let last = &cx.last_screenshot;
    let mut changed = false;
    widgets::settings_card(ui, "Screenshots", |_| {}, |g| {
        changed |= g.switch(
            &mut p.convert,
            "Save screenshots as PNG",
            "The game saves each screenshot (F10, or Alt+F10 at high resolution) as an uncompressed BMP of several megabytes. Elite Nexus saves each new one again as a PNG, every pixel kept, named after the system, the nearest body and the time.",
        );
        if p.convert {
            let bin = if cfg!(windows) { "the Recycle Bin" } else { "the Trash" };
            changed |= g.switch(&mut p.delete_bmp, "Delete the BMP afterwards", &format!("Once its PNG is saved. It's deleted for good, not moved to {bin}."));
        }
        match &game_dir {
            Some(dir) => {
                let d = dir.display().to_string();
                g.row("Game's screenshots", &d, |ui| {
                    if widgets::button(ui, "Open").clicked() {
                        st.shots_msg = if dir.is_dir() {
                            folders::reveal(dir);
                            None
                        } else {
                            Some("The game hasn't saved a screenshot there yet.".into())
                        };
                    }
                });
            }
            None => {
                g.row("Game's screenshots", "The journal folder in use isn't inside a Windows user folder, so the game's Pictures folder can't be told from it.", |ui| {
                    widgets::status_dot(ui, pal::WARN, "Not known");
                });
            }
        }
        if let Some(msg) = &st.shots_msg {
            note(g, Tone::Info, msg);
        }
        if p.convert {
            g.stacked("Save the PNGs in", "Empty: next to the game's BMPs.", |ui| {
                if let Some(dir) = st.shots_folder.line(ui, "screenshots", &p.folder, "Next to the game's BMPs", "Folder for the PNG screenshots") {
                    p.folder = dir;
                    changed = true;
                }
                let (tone, text) = match last {
                    None => (Tone::Info, "Take a screenshot in the game: it's saved as PNG within a few seconds.".to_string()),
                    Some(crate::screenshots::Outcome::Working(bmp)) => (Tone::Info, format!("Saving {bmp} as PNG…")),
                    Some(crate::screenshots::Outcome::Saved(_, text)) => (Tone::Info, text.clone()),
                    Some(crate::screenshots::Outcome::Failed(why)) => (Tone::Warn, why.clone()),
                };
                say(ui, tone, &text);
                if let Some(crate::screenshots::Outcome::Saved(png, _)) = last
                    && let Some(dir) = png.parent()
                    && widgets::button(ui, "Show the PNG's folder").clicked()
                {
                    folders::reveal(dir);
                }
            });
        }
        g.content(|ui| footnote(ui, "Only screenshots taken while Elite Nexus is running are saved as PNG; the ones already in the folder stay as they are. A PNG is named like Sol (Earth) 2026-11-04 14-32-05.png."));
    });
    cx.changed |= changed;
}

/// Linux: Elite Nexus in the desktop's app menu (desktop_entry.rs), written only on a click here.
#[cfg(target_os = "linux")]
fn app_menu(g: &mut widgets::Group) {
    use crate::desktop_entry::{self, State};
    let (Some(home), Ok(exe)) = (crate::settings::user_data_base(), std::env::current_exe()) else { return };
    let (state_id, msg_id) = (egui::Id::new("settings-app-menu"), egui::Id::new("settings-app-menu-msg"));
    let ctx = g.ui.ctx().clone();
    let state = match ctx.data(|d| d.get_temp::<State>(state_id)) {
        Some(s) => s,
        None => {
            let s = desktop_entry::state(&home, &exe);
            ctx.data_mut(|d| d.insert_temp(state_id, s.clone()));
            s
        }
    };
    let (detail, action) = match &state {
        State::Missing => (format!("Adds Elite Nexus and its icon to your desktop's app menu ({}).", desktop_entry::entry_path(&home).display()), Some("Add")),
        State::Current => ("Elite Nexus is in your desktop's app menu, with its icon.".to_string(), None),
        State::Elsewhere(p) => (format!("Your app menu starts {p}, not this copy."), Some("Point it here")),
    };
    // Some(true): add or update; Some(false): remove.
    let clicked = g.row("App menu", &detail, |ui| {
        let mut act = None;
        if let Some(label) = action
            && widgets::button(ui, label).clicked()
        {
            act = Some(true);
        }
        if state != State::Missing && widgets::button(ui, "Remove").clicked() {
            act = Some(false);
        }
        act
    });
    if let Some(add) = clicked {
        let done = if add { desktop_entry::install(&home, &exe) } else { desktop_entry::uninstall(&home) };
        let msg = done.err().map(|e| format!("Couldn't change the app menu: {e}"));
        ctx.data_mut(|d| {
            d.insert_temp(state_id, desktop_entry::state(&home, &exe));
            d.insert_temp(msg_id, msg);
        });
    }
    if let Some(Some(msg)) = ctx.data(|d| d.get_temp::<Option<String>>(msg_id)) {
        note(g, Tone::Danger, &msg);
    }
}

#[cfg(any(windows, target_os = "linux"))]
fn package_progress(ui: &mut Ui, p: crate::tts::piper_install::Progress) {
    let fraction = p.received as f32 / p.total.max(1) as f32;
    if p.total > 0 {
        ui.label(format!("{} · {:.1} / {:.1} MB · {:.0}%", p.stage, p.received as f64 / 1e6, p.total as f64 / 1e6, fraction * 100.0));
    } else {
        ui.label(p.stage);
    }
    widgets::bar(ui, fraction, pal::ACCENT, 6.0, None);
    ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
}
