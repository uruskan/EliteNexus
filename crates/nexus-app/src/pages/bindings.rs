//! Key bindings: active presets, conflicts, missing essentials, searchable action list, and a
//! printable reference card (EDRefCard replacement).

use crate::theme::{pal, role, space};
use crate::widgets::{self, Tone, card, footnote};
use egui::{RichText, Ui};
use egui_extras::Column;
use egui_phosphor::regular as icon;
use nexus_binds::{analyze, find_presets, render_html, Bindings, BindsError, Context, PresetCategory, PresetDirectory, Report, Slot};
use std::path::PathBuf;

/// Said wherever the page could look like it changed something.
const READ_ONLY: &str = "Elite Nexus only reads your bindings: it never changes them. Change them in the game (Options › Controls).";

pub struct Loaded {
    pub dir: PresetDirectory,
    pub bindings: Bindings,
    pub report: Report,
    /// The presets the game uses couldn't all be read, so another preset is shown: why, and which.
    pub fallback: Option<Fallback>,
}

pub struct Fallback {
    pub why: String,
    pub shown: String,
}

#[derive(Default)]
pub struct BindsUi {
    pub loaded: Option<Result<Loaded, String>>,
    pub filter: String,
    pub context: Option<Context>,
    pub only_problems: bool,
    pub last_export: Option<String>,
    /// A preset the game uses wasn't found, and neither was the game folder (built-in presets).
    needs_game_folder: bool,
    /// The game folder chosen in Settings at the last load.
    game_dir_seen: Option<PathBuf>,
    picker: crate::folders::Picker,
}

impl BindsUi {
    pub fn load(&mut self) {
        self.game_dir_seen = nexus_hud::install::game_dir();
        let mut needs_game_folder = false;
        let result = (|| -> Result<Loaded, String> {
            let dir_path = nexus_binds::default_bindings_dir().ok_or("The game's Options folder wasn't found (on Linux or macOS: set the journal folder in Settings to the one in the game's Wine prefix)")?;
            let dir = find_presets(&dir_path).map_err(|e| e.to_string())?;
            let builtin = builtin_dirs();
            let builtin_refs: Vec<&std::path::Path> = builtin.iter().map(|p| p.as_path()).collect();
            let (bindings, fallback) = match dir.load_effective(&builtin_refs) {
                Ok(b) => (b, None),
                Err(e) => {
                    let why = match &e {
                        BindsError::PresetNotFound(name) if builtin.is_empty() => {
                            needs_game_folder = true;
                            format!("{name} isn't in your Bindings folder. If it's one of the game's built-in presets (such as KeyboardMouseOnly), it's in the game's folder, which Elite Nexus didn't find.")
                        }
                        BindsError::PresetNotFound(name) => format!("{name} is neither in your Bindings folder nor among the game's built-in presets."),
                        e => format!("Elite Nexus couldn't read them: {e}."),
                    };
                    // Another preset rather than nothing; the page says plainly that it isn't what the game uses.
                    let Some(shown) = dir.primary() else { return Err(why) };
                    let how = if shown.is_active() { "one of the presets the game uses" } else { "the preset in your Bindings folder changed last" };
                    (shown.load().map_err(|e| e.to_string())?, Some(Fallback { why, shown: format!("{} ({how})", shown.name) }))
                }
            };
            let report = analyze(&bindings);
            Ok(Loaded { dir, bindings, report, fallback })
        })();
        self.needs_game_folder = needs_game_folder;
        self.loaded = Some(result);
    }
}

/// The game's ControlSchemes folders (built-in presets): in the game folder chosen in Settings, else in every one found.
fn builtin_dirs() -> Vec<PathBuf> {
    nexus_hud::install::installs().into_iter().map(|i| i.folder.join("ControlSchemes")).filter(|cs| cs.is_dir()).collect()
}

/// The presets the game uses, by category, as one line of text.
fn active_list(dir: &PresetDirectory) -> String {
    let name = |c| dir.active_name(c).unwrap_or("?");
    if PresetCategory::ALL.iter().all(|&c| name(c) == name(PresetCategory::General)) {
        return format!("{} for all its controls", name(PresetCategory::General));
    }
    PresetCategory::ALL.iter().map(|&c| format!("{} {}", c.label(), name(c))).collect::<Vec<_>>().join(", ")
}

/// The contexts the list can be narrowed to, in the select's order.
const CONTEXTS: [Context; 13] = [Context::Ship, Context::Srv, Context::OnFoot, Context::Interface, Context::GalaxyMap, Context::Scanners, Context::Fighter, Context::Multicrew, Context::Camera, Context::HoloMe, Context::General, Context::Colonisation, Context::Store];

/// The table of actions keeps at least this height; the page scrolls when the window has less room under the cards.
const TABLE_MIN: f32 = 320.0;
/// A row of the table: an action's name over its category.
const ROW_H: f32 = 46.0;

/// Returns true when the game folder was chosen here (settings to save).
pub fn show(ui: &mut Ui, st: &mut BindsUi, data_dir: &std::path::Path, game_dir: &mut Option<PathBuf>) -> bool {
    let mut changed = false;
    // The game folder (built-in presets) was chosen here or in Settings.
    if st.loaded.is_none() || st.game_dir_seen != nexus_hud::install::game_dir() {
        st.load();
    }
    // app.rs leaves this page to scroll itself: the summary at the top, the table under it as tall as the window allows.
    let bottom = ui.max_rect().bottom();
    egui::ScrollArea::vertical().id_salt("bindings-page").auto_shrink([false, false]).show(ui, |ui| {
        changed = page(ui, st, data_dir, game_dir, bottom);
    });
    changed
}

fn page(ui: &mut Ui, st: &mut BindsUi, data_dir: &std::path::Path, game_dir: &mut Option<PathBuf>, bottom: f32) -> bool {
    let mut changed = false;
    let loaded = match &st.loaded {
        Some(Ok(l)) => l,
        Some(Err(e)) => {
            if widgets::empty_with(ui, icon::GAME_CONTROLLER, "Couldn't read your bindings", e, Some(&format!("{} Reload", icon::ARROW_CLOCKWISE))) {
                st.load();
                return changed;
            }
            if st.needs_game_folder {
                let mut dir = game_dir.clone();
                if crate::folders::choose_game_folder(ui, &mut st.picker, &mut dir) {
                    *game_dir = dir;
                    changed = true;
                }
            }
            return changed;
        }
        None => return changed,
    };
    let r = &loaded.report;
    if let Some(f) = &loaded.fallback {
        let start = loaded.dir.start_preset_path.as_ref().and_then(|p| p.file_name()).map_or("its start file".into(), |n| n.to_string_lossy());
        let text = format!("The game uses {} (from {start}). {} Shown instead: {}. The conflicts and missing essentials below are that preset's. {READ_ONLY}", active_list(&loaded.dir), f.why, f.shown);
        widgets::banner(ui, Tone::Warn, "These aren't the bindings your game uses.", &text);
        if st.needs_game_folder {
            let mut dir = game_dir.clone();
            if crate::folders::choose_game_folder(ui, &mut st.picker, &mut dir) {
                *game_dir = dir;
                changed = true;
            }
        }
        ui.add_space(widgets::GAP);
    }

    // Four cards in a row from a wide window on (two and two narrower), so the actions table starts in view.
    let essentials = r.missing_essentials().count();
    widgets::cards(ui, 4, 300.0, |c| {
        c.add(|ui| {
            card(ui, "Active presets", |ui| {
                let rows: Vec<(&str, RichText)> = [PresetCategory::General, PresetCategory::Ship, PresetCategory::Srv, PresetCategory::OnFoot]
                    .into_iter()
                    .map(|cat| (cat.label(), role::BODY.text(loaded.dir.active_name(cat).unwrap_or("?"))))
                    .collect();
                widgets::kv_list(ui, rows);
                widgets::block_gap(ui);
                widgets::figure_row(ui, &[widgets::Figure::new(&r.totals.bound_actions.to_string(), "Actions bound"), widgets::Figure::new(&r.totals.bindings.to_string(), "Bindings")]);
                widgets::card_bottom(ui, |ui| {
                    widgets::block_gap(ui);
                    ui.scope(|ui| footnote(ui, READ_ONLY)).response.on_hover_text(loaded.dir.dir.display().to_string());
                });
            });
        });
        c.add(|ui| {
            card(ui, "Conflicts", |ui| {
                let n = r.conflicts.len().to_string();
                widgets::figure_row(ui, &[widgets::Figure::new(&n, "Conflicts").color(if r.conflicts.is_empty() { pal::DIM } else { pal::BAD_TEXT })]);
                widgets::block_gap(ui);
                if r.conflicts.is_empty() {
                    widgets::status_dot(ui, pal::GOOD, "None — nice.");
                }
                widgets::capped_list(ui, "bindings-conflicts", 180.0, |ui| {
                    for (i, cf) in r.conflicts.iter().enumerate() {
                        if i > 0 {
                            ui.add_space(space::S8);
                            widgets::hairline(ui);
                            ui.add_space(space::S8);
                        }
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = space::S12;
                            widgets::badge(ui, &cf.input.display(), pal::BAD);
                            let names: Vec<String> = cf.actions.iter().map(|a| format!("{} ({})", a.name, a.context.label())).collect();
                            ui.vertical(|ui| widgets::badge_wrap(ui, names.iter().map(|n| (n.as_str(), pal::TEXT))));
                        });
                    }
                });
            });
        });
        c.add(|ui| {
            card(ui, "Missing essentials", |ui| {
                let missing = essentials.to_string();
                let recommended = (r.missing.len() - essentials).to_string();
                widgets::figure_row(
                    ui,
                    &[
                        widgets::Figure::new(&missing, "Missing essentials").color(if essentials == 0 { pal::DIM } else { pal::WARN }),
                        widgets::Figure::new(&recommended, "Recommended").zero(r.missing.len() == essentials),
                    ],
                );
                widgets::block_gap(ui);
                if essentials == 0 {
                    widgets::status_dot(ui, pal::GOOD, "All essentials bound.");
                }
                widgets::capped_list(ui, "bindings-missing", 180.0, |ui| {
                    for (i, m) in r.missing_essentials().enumerate() {
                        if i > 0 {
                            ui.add_space(space::S8);
                            widgets::hairline(ui);
                            ui.add_space(space::S8);
                        }
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = space::S12;
                            widgets::badge(ui, m.context.label(), pal::WARN);
                            ui.add(egui::Label::new(role::BODY.text(m.label)).wrap());
                        });
                    }
                });
            });
        });
        c.add(|ui| {
            card(ui, "Devices", |ui| {
                for (i, d) in r.devices.iter().enumerate() {
                    if i > 0 {
                        ui.add_space(space::S8);
                        widgets::hairline(ui);
                        ui.add_space(space::S8);
                    }
                    let mut v = format!("{} buttons, {} axes", d.buttons, d.axes);
                    match d.conflicts {
                        0 => {}
                        1 => v.push_str(", 1 conflict"),
                        n => v.push_str(&format!(", {n} conflicts")),
                    }
                    ui.scope(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.add(egui::Label::new(role::BODY.text(d.name.to_string())).wrap());
                        ui.add(egui::Label::new(role::SECONDARY.with_color(if d.conflicts > 0 { pal::WARN } else { pal::DIM }).text(v)).wrap());
                    });
                }
            });
        });
    });
    ui.add_space(widgets::GAP);

    widgets::filter_card(ui, |f| {
        f.field("Search", "", |ui| widgets::search_field(ui, &mut st.filter, "Search actions or keys", 280.0));
        f.field("Context", "", |ui| {
            widgets::select(ui, "bindctx", st.context.map(|c| c.label()).unwrap_or("All contexts"), 200.0, |ui| {
                ui.selectable_value(&mut st.context, None, "All contexts");
                for c in CONTEXTS {
                    ui.selectable_value(&mut st.context, Some(c), c.label());
                }
            });
        });
        f.field("Show", "", |ui| widgets::chip_toggle(ui, &mut st.only_problems, "Only conflicts"));
        f.action(|ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = space::S8;
                if widgets::icon_action(ui, icon::ARROW_CLOCKWISE, "Reload").clicked() {
                    st.load();
                }
                if widgets::button(ui, &format!("{} Printable reference card", icon::PRINTER)).on_hover_text("Writes an HTML card and opens it in your browser").clicked()
                    && let Some(Ok(l)) = &st.loaded {
                        let html = render_html(&l.bindings, &l.report);
                        let path = data_dir.join("bindings-refcard.html");
                        match std::fs::write(&path, html) {
                            Ok(()) => {
                                // file:///C:/... on Windows, file:///home/... on Linux (whose paths already start with /).
                                let url = format!("file:///{}", path.display().to_string().replace('\\', "/").trim_start_matches('/'));
                                ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                                st.last_export = Some(path.display().to_string());
                            }
                            Err(e) => st.last_export = Some(format!("Could not write card: {e}")),
                        }
                    }
            });
        });
    });
    // Reload above may have read the bindings again: the rows come from what's there now.
    let Some(Ok(loaded)) = &st.loaded else { return changed };
    let r = &loaded.report;
    let f = st.filter.to_ascii_lowercase();
    let rows: Vec<_> = loaded
        .bindings
        .actions
        .iter()
        .filter(|a| a.is_bound())
        .map(|a| (a, a.info()))
        .filter(|(_, i)| !i.legacy)
        .filter(|(_, i)| st.context.is_none_or(|c| i.context == c))
        .filter(|(a, _)| !st.only_problems || r.is_conflicted(&a.action, Slot::Primary) || r.is_conflicted(&a.action, Slot::Secondary))
        .filter(|(a, i)| {
            f.is_empty()
                || i.name.to_ascii_lowercase().contains(&f)
                || a.inputs().any(|(_, inp)| inp.display().to_ascii_lowercase().contains(&f))
        })
        .collect();
    ui.add_space(space::S12);
    widgets::results_line(ui, st.last_export.as_deref().unwrap_or(""), &widgets::results_count(rows.len(), None));
    ui.add_space(space::S12);
    widgets::card(ui, "", |ui| {
        let narrow = ui.available_width() < 900.0;
        let (ctx_w, key_w, axis_w) = if narrow { (96.0, 140.0, 130.0) } else { (120.0, 190.0, 190.0) };
        let height = (bottom - ui.cursor().top() - space::CARD_PAD).max(TABLE_MIN);
        widgets::table(ui, if narrow { "bindings-narrow" } else { "bindings" }, |t| {
            t.max_scroll_height(height)
                .min_scrolled_height(height.min(TABLE_MIN))
                .auto_shrink([false, true])
                .column(Column::exact(ctx_w))
                .column(widgets::flex_column(160.0))
                .column(Column::exact(key_w))
                .column(Column::exact(key_w))
                .column(Column::exact(axis_w))
                .header(30.0, |mut h| {
                    for t in ["Context", "Action", "Primary", "Secondary", "Axis"] {
                        h.col(|ui| {
                            widgets::th(ui, t);
                        });
                    }
                })
                .body(|body| {
                    body.rows(ROW_H, rows.len(), |mut row| {
                        let (a, info) = &rows[row.index()];
                        row.col(|ui| {
                            ui.label(role::SECONDARY.text(info.context.label()));
                        });
                        row.col(|ui| {
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 2.0;
                                ui.add(egui::Label::new(role::BODY.text(info.name.as_ref())).truncate());
                                ui.add(egui::Label::new(role::SECONDARY.text(info.category.label())).truncate());
                            });
                        });
                        for slot in [Slot::Primary, Slot::Secondary] {
                            row.col(|ui| {
                                if let Some(inp) = a.input(slot) {
                                    if r.is_conflicted(&a.action, slot) {
                                        ui.add(egui::Label::new(role::BODY.with_color(pal::BAD_TEXT).text(format!("{} {}", icon::WARNING_CIRCLE, inp.display()))).truncate());
                                    } else {
                                        ui.add(egui::Label::new(role::BODY.text(inp.display())).truncate());
                                    }
                                }
                            });
                        }
                        row.col(|ui| {
                            if let Some(ax) = &a.axis {
                                ui.add(egui::Label::new(role::BODY.text(format!("{}{}", ax.input.display(), if ax.inverted { " (inverted)" } else { "" }))).truncate());
                            }
                        });
                    });
                });
        });
    });
    changed
}
