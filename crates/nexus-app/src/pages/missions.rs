//! Missions: massacre stacks, the active missions, the goods they ask you to bring (each with where to get it) and the
//! recent history, from your journals. Built from the redesign's cards, figure rows, panels and hairline tables
//! (docs/DESIGN.md › Page anatomy).

use crate::pages::where_to_get::{Goto, Sources, WhereToGet};
use crate::theme::{pal, role, space, Role};
use crate::widgets::{self, duration, short_credits, Figure};
use egui::{Color32, Label, Ui};
use egui_extras::Column;
use egui_phosphor::regular as icon;
use nexus_data::names::group_digits;
use nexus_journal::Timestamp;
use nexus_model::missions::{MassacreStack, Mission, MissionOutcome, MissionRecord};
use nexus_model::GameState;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The Missions page's state: "where to get it" for the goods your missions ask for, and how to take back a Clear just
/// made.
#[derive(Default)]
pub struct MissionsUi {
    get: WhereToGet,
    undo: Option<Undo>,
}

/// How to take back a Clear: whose history it was (as [`commander_key`] names them), and where it had been cleared up
/// to before (None: nowhere).
#[derive(Debug, Clone, PartialEq)]
struct Undo {
    cmdr: String,
    before: Option<Timestamp>,
}

/// What the Missions page keeps in settings.json.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MissionsPrefs {
    /// How far each commander cleared their recent history (by `commander_key`: the FID, or the name where the journals
    /// give none; a Legacy profile's apart): when the last mission it held then ended. The list leaves out the missions
    /// that ended then or before. The history is read from the journals again at every start, so this is what keeps them
    /// out of it; the journals aren't touched.
    pub cleared: BTreeMap<String, Timestamp>,
}

impl MissionsPrefs {
    /// Where `cmdr`'s history was cleared up to (None: it never was, or it's shown again).
    pub fn cleared(&self, cmdr: &str) -> Option<Timestamp> {
        self.cleared.get(cmdr).copied()
    }

    /// Clears `cmdr`'s history: every mission in `history` is left out of the list from now on, and one that ends
    /// later shows. Returns how to take it back, or None when there was nothing to clear.
    fn clear(&mut self, cmdr: &str, history: &[MissionRecord]) -> Option<Undo> {
        let newest = history.iter().map(|r| r.ts).max()?;
        let before = self.cleared(cmdr);
        if before.is_some_and(|b| b >= newest) {
            return None;
        }
        self.cleared.insert(cmdr.to_string(), newest);
        Some(Undo { cmdr: cmdr.to_string(), before })
    }

    /// Takes back a Clear: the history is hidden up to where it was before.
    fn undo(&mut self, u: &Undo) {
        match u.before {
            Some(t) => {
                self.cleared.insert(u.cmdr.clone(), t);
            }
            None => {
                self.cleared.remove(&u.cmdr);
            }
        }
    }

    /// Shows all of `cmdr`'s history again.
    fn show_all(&mut self, cmdr: &str) {
        self.cleared.remove(cmdr);
    }
}

/// Whose settings these are, as the model tells its commanders apart: the FID, or the name in journals that give none;
/// a commander's Legacy profile has its own.
fn commander_key(gs: &GameState) -> String {
    gs.cmdr.key()
}

/// The missions the recent history lists, oldest first: those that ended after it was last cleared.
fn shown(history: &[MissionRecord], cleared: Option<Timestamp>) -> impl DoubleEndedIterator<Item = &MissionRecord> {
    history.iter().filter(move |r| cleared.is_none_or(|c| r.ts > c))
}

/// A paragraph in a card: 13 pt `DIM` on lines of 19.
const PARA: Role = Role { line: 19.0, ..role::SECONDARY };
/// A table's heading row and its one-line rows.
const ROW_H: f32 = 40.0;
/// A row with a name over a second line.
const TWO_LINE_H: f32 = 56.0;

/// Returns true when `prefs` changed (to be saved), and what a "where to get it" panel asks the Market page to open.
pub fn show(ui: &mut Ui, gs: &GameState, st: &mut MissionsUi, prefs: &mut MissionsPrefs, src: &Sources) -> (bool, Option<Goto>) {
    let stacks = gs.missions.massacre_stacks();
    if !stacks.is_empty() {
        // One stack takes the whole row; two or more share it.
        widgets::cards(ui, stacks.len().min(2), 460.0, |c| {
            for s in &stacks {
                c.add(|ui| stack_card(ui, s));
            }
        });
        widgets::page_gap(ui);
    }
    active_panel(ui, gs);
    let goto = goods(ui, gs, st, src);
    widgets::page_gap(ui);
    let changed = history(ui, gs, st, prefs);
    (changed, goto)
}

/// A massacre stack: the faction to hunt and where, the kills still to make as figures and a meter, and each issuing
/// faction's share as a table.
fn stack_card(ui: &mut Ui, s: &MassacreStack) {
    widgets::card(ui, "Massacre stack", |ui| {
        widgets::beside(ui, |ui| stack_summary(ui, s), |ui| stack_table(ui, s));
        widgets::block_gap(ui);
        widgets::card_bottom(ui, |ui| {
            widgets::footnote(ui, "Each kill counts once for every issuing faction (its oldest open mission). The stack is done after the largest per-faction requirement.");
        });
    });
}

/// A stack's target, where, and the kills to go as figures over a meter.
fn stack_summary(ui: &mut Ui, s: &MassacreStack) {
    ui.add(Label::new(role::HEADING.text(&s.target_faction)).wrap());
    if let Some(sys) = &s.target_system {
        ui.add_space(space::S4 - ui.spacing().item_spacing.y + 2.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = space::S8;
            ui.label(role::PANEL_TITLE.with_color(pal::DIM).text(icon::MAP_PIN));
            widgets::system_name(ui, sys, role::PANEL_TITLE);
        });
    }
    widgets::block_gap(ui);
    let kills = format!("{} / {}", s.kills_remaining, s.kills_total);
    let missions = s.missions.to_string();
    let reward = short_credits(s.total_reward);
    let exact = widgets::credits(s.total_reward);
    widgets::figure_row(
        ui,
        &[
            Figure::new(&kills, "Kills to go").zero(s.kills_remaining <= 0),
            Figure::new(&missions, "Missions"),
            Figure::new(&reward, "Total reward").tip(&exact),
        ],
    );
    ui.add_space(space::S12);
    let done = (s.kills_total - s.kills_remaining) as f32 / s.kills_total.max(1) as f32;
    widgets::bar(ui, done, pal::ACCENT, 6.0, None);
}

/// Each issuing faction's share of a stack: its missions, the kills it counts and its reward.
fn stack_table(ui: &mut Ui, s: &MassacreStack) {
    widgets::table(ui, &format!("stack-{}", s.target_faction), |t| {
        t.vscroll(false)
            .column(widgets::flex_column(140.0))
            .column(Column::exact(74.0))
            .column(Column::exact(96.0))
            .column(Column::exact(96.0))
            .header(ROW_H, |mut h| {
                h.col(|ui| widgets::th(ui, "Issued by"));
                h.col(|ui| widgets::right(ui, |ui| widgets::th(ui, "Missions")));
                h.col(|ui| widgets::right(ui, |ui| widgets::th(ui, "Kills")));
                h.col(|ui| widgets::right(ui, |ui| widgets::th(ui, "Reward")));
            })
            .body(|mut body| {
                for g in &s.givers {
                    body.row(ROW_H, |mut row| {
                        row.col(|ui| {
                            ui.add(Label::new(role::BODY.text(&g.faction)).truncate());
                        });
                        row.col(|ui| {
                            widgets::td_num(ui, g.missions.to_string());
                        });
                        row.col(|ui| {
                            let done = g.kills_done >= g.kills_needed;
                            let text = if done { format!("{} {}/{}", icon::CHECK, g.kills_done, g.kills_needed) } else { format!("{}/{}", g.kills_done, g.kills_needed) };
                            widgets::td_num(ui, role::BODY.tabular().with_color(if done { pal::GOOD } else { pal::TEXT }).text(text));
                        });
                        row.col(|ui| {
                            widgets::td_num(ui, short_credits(g.reward));
                        });
                    });
                }
            });
    });
}

/// Where a mission sends you: the system (with a copy button) and the station or settlement under it.
fn destination(m: &Mission) -> (Option<&str>, Option<&str>) {
    let place = m.destination_station.as_deref().or(m.destination_settlement.as_deref());
    (m.destination_system.as_deref(), place)
}

/// What Progress says, in its colour (None: the usual text colour), and how far along it is, for a bar.
fn progress(m: &Mission) -> Option<(String, Option<Color32>, Option<f32>)> {
    if m.redirected {
        Some(("Complete — hand in".into(), None, None))
    } else if let Some(k) = m.kill_count {
        Some((format!("{}/{} kills", m.kills.min(k), k), None, Some(m.kills.min(k) as f32 / k.max(1) as f32)))
    } else if m.cargo_total > 0 {
        Some((format!("{}/{} delivered", m.cargo_delivered, m.cargo_total), None, Some(m.cargo_delivered as f32 / m.cargo_total as f32)))
    } else if let Some(c) = &m.commodity {
        Some((format!("{} {}", m.count.unwrap_or(0), c), Some(pal::DIM), None))
    } else {
        m.passenger_count.map(|p| (format!("{p} passengers"), Some(pal::DIM), None))
    }
}

/// How long a mission has left, in a colour that says so with an icon: under an hour in red, under six in yellow.
fn expires(m: &Mission, now: Timestamp) -> Option<(String, Color32)> {
    m.seconds_left(now).map(|left| match left {
        ..=0 => (format!("{} expired", icon::WARNING_CIRCLE), pal::BAD_TEXT),
        1..3600 => (format!("{} {}", icon::WARNING_CIRCLE, duration(left)), pal::BAD_TEXT),
        3600..21_600 => (format!("{} {}", icon::WARNING, duration(left)), pal::WARN),
        _ => (duration(left), pal::TEXT),
    })
}

/// The active missions, the soonest to expire first: each with its faction, where it sends you, its reward, the time
/// left and how far along it is.
fn active_panel(ui: &mut Ui, gs: &GameState) {
    let n = gs.missions.active.len();
    let note = match n {
        0 => String::new(),
        1 => "1 mission, as your journal has it".to_string(),
        n => format!("{n} missions, the soonest to expire first"),
    };
    widgets::panel(ui, "Active missions", &note, |_| {}, |ui| {
        if n == 0 {
            widgets::empty(ui, icon::TARGET, "No active missions", "Missions you accept show here, with their time left and how far along they are.");
            return;
        }
        let now = Timestamp::now();
        let mut list: Vec<&Mission> = gs.missions.active.values().collect();
        list.sort_by_key(|m| m.expiry.map(|e| e.0).unwrap_or(i64::MAX));
        let wing_w = widgets::badge_size(ui, "Wing").x + space::S8;
        widgets::table(ui, "missions-active", |t| {
            t.vscroll(false)
                .column(widgets::flex_column(170.0))
                .column(widgets::flex_column(150.0))
                .column(Column::exact(96.0))
                .column(Column::exact(104.0))
                .column(Column::exact(176.0))
                .header(ROW_H, |mut h| {
                    h.col(|ui| widgets::th(ui, "Mission"));
                    h.col(|ui| widgets::th(ui, "Destination"));
                    h.col(|ui| widgets::right(ui, |ui| widgets::th(ui, "Reward")));
                    h.col(|ui| widgets::right(ui, |ui| widgets::th(ui, "Expires")));
                    h.col(|ui| {
                        ui.add_space(space::S16);
                        widgets::th(ui, "Progress");
                    });
                })
                .body(|mut body| {
                    for m in &list {
                        body.row(TWO_LINE_H, |mut row| {
                            row.col(|ui| {
                                two_lines(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = space::S8;
                                        let room = if m.wing { wing_w } else { 0.0 };
                                        ui.scope(|ui| {
                                            ui.set_max_width((ui.available_width() - room).max(0.0));
                                            ui.add(Label::new(role::BODY.text(&m.title)).truncate());
                                        });
                                        if m.wing {
                                            widgets::badge(ui, "Wing", pal::TEXT).on_hover_text("A wing mission: you can share it with your wing");
                                        }
                                    });
                                    ui.add(Label::new(role::LABEL.text(&m.faction)).truncate());
                                });
                            });
                            row.col(|ui| {
                                let (system, place) = destination(m);
                                match (system, place) {
                                    (Some(sys), Some(p)) => two_lines(ui, |ui| {
                                        system_cell(ui, sys);
                                        ui.add(Label::new(role::LABEL.text(p)).truncate());
                                    }),
                                    (Some(sys), None) => {
                                        system_cell(ui, sys);
                                    }
                                    (None, Some(p)) => {
                                        ui.add(Label::new(role::BODY.text(p)).truncate());
                                    }
                                    (None, None) => {
                                        ui.label(role::BODY.with_color(pal::DIM).text("—"));
                                    }
                                }
                            });
                            row.col(|ui| {
                                let r = m.reward.filter(|r| *r > 0);
                                let text = r.map(short_credits).unwrap_or_else(|| "—".into());
                                let shown = widgets::td_num(ui, role::BODY.tabular().with_color(if r.is_some() { pal::TEXT } else { pal::DIM }).text(text));
                                if let Some(r) = r {
                                    shown.on_hover_text(widgets::credits(r));
                                }
                            });
                            row.col(|ui| {
                                if let Some((text, ink)) = expires(m, now) {
                                    let shown = widgets::td_num(ui, role::BODY.tabular().with_color(ink).text(text));
                                    if let Some(e) = m.expiry {
                                        shown.on_hover_text(format!("Expires {}", e.to_local_string("%A %-d %B, %H:%M")));
                                    }
                                }
                            });
                            row.col(|ui| {
                                ui.add_space(space::S16);
                                progress_cell(ui, m);
                            });
                        });
                    }
                });
        });
    });
}

/// A mission's progress in its table cell: a badge when it's ready to hand in, else its words, after a bar when there's
/// a count to go by.
fn progress_cell(ui: &mut Ui, m: &Mission) {
    match progress(m) {
        Some((t, _, _)) if m.redirected => {
            widgets::badge(ui, &t, pal::GOOD);
        }
        Some((t, ink, frac)) => {
            ui.spacing_mut().item_spacing.x = space::S8;
            if let Some(f) = frac {
                widgets::ratio_bar(ui, f, widgets::neutral());
            }
            ui.add(Label::new(role::SECONDARY.tabular().with_color(ink.unwrap_or(pal::TEXT)).text(t)).truncate());
        }
        None => {}
    }
}

/// A table cell's two lines, stacked 2 apart, the pair centred in the row: a block as tall as two lines is allocated
/// first, which the cell's centred layout places in the middle (a `vertical` would start at the cell's top).
fn two_lines(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    let height = role::BODY.line + 2.0 + role::LABEL.line;
    ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), height), egui::Layout::top_down(egui::Align::Min), |ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        add(ui);
    });
}

/// A system in a table cell: its name, cut short with "…" if the column is too narrow, and an icon-only copy button
/// after it that always stays in view.
fn system_cell(ui: &mut Ui, system: &str) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = space::S4;
        let room = (ui.available_width() - 28.0).max(24.0);
        ui.scope(|ui| {
            ui.set_max_width(room);
            ui.add(Label::new(role::BODY.text(system)).truncate());
        });
        widgets::copy_icon(ui, system);
    });
}

/// The most missions the recent history lists, newest first.
const HISTORY_ROWS: usize = 40;

const CLEAR_TIP: &str = "Hide these missions from this list, so it starts fresh. Only from this list: the game, its journals and every other page of Elite Nexus still have them, and you can show them again.";
const SHOW_AGAIN_TIP: &str = "Bring back every mission you cleared from this list";

/// The recent mission history, with Clear, Undo and Show them again. Returns true when `prefs` changed (to be saved).
fn history(ui: &mut Ui, gs: &GameState, st: &mut MissionsUi, prefs: &mut MissionsPrefs) -> bool {
    let key = commander_key(gs);
    let cmdr = key.as_str();
    let all = &gs.missions.history;
    let cleared = prefs.cleared(cmdr);
    let shown_count = shown(all, cleared).count();
    let hidden = all.len() - shown_count;
    // Undo is for a Clear just made: until a mission ends after it, and for the commander who made it.
    if shown_count > 0 || st.undo.as_ref().is_some_and(|u| u.cmdr != cmdr) {
        st.undo = None;
    }
    let (mut clear, mut undo, mut show_all) = (false, false, false);
    let right = |ui: &mut Ui| {
        if shown_count > 0 && widgets::button(ui, "Clear").on_hover_text(CLEAR_TIP).clicked() {
            clear = true;
        }
    };
    let note = match shown_count {
        0 => String::new(),
        1 => "1 mission completed, failed or abandoned".to_string(),
        n if n > HISTORY_ROWS => format!("The newest {HISTORY_ROWS} of {}, newest first", group_digits(n as i64)),
        n => format!("{n} missions completed, failed or abandoned, newest first"),
    };
    widgets::panel(ui, "Recent mission history", &note, right, |ui| {
        // Reported by other developers and on Frontier's forums: the wingmate who handed the mission in gets the
        // MissionCompleted line, the others get none (docs/research/journal.md §5.6).
        let shared = "A mission a wingmate shared and handed in isn't counted: the game writes nothing about it in your journal.";
        if all.is_empty() {
            ui.add(Label::new(PARA.paragraph("None recorded.")).wrap());
            widgets::block_gap(ui);
            widgets::footnote(ui, shared);
            return;
        }
        let hidden_text = hidden_note(hidden);
        if shown_count == 0 {
            widgets::empty(ui, icon::CHECK_CIRCLE, "History cleared", "Missions you complete, fail or abandon from now on show here.");
            ui.vertical_centered(|ui| match &st.undo {
                Some(u) => {
                    undo = widgets::button(ui, "Undo").on_hover_text("Bring back the missions you just cleared").clicked();
                    // An earlier Clear hid more than Undo brings back.
                    if u.before.is_some() {
                        ui.add_space(space::S8);
                        show_all = widgets::button(ui, "Show them again").on_hover_text(SHOW_AGAIN_TIP).clicked();
                    }
                }
                None => show_all = widgets::button(ui, "Show them again").on_hover_text(SHOW_AGAIN_TIP).clicked(),
            });
            widgets::block_gap(ui);
            widgets::footnote(ui, &hidden_text);
            widgets::footnote(ui, shared);
            return;
        }
        widgets::table(ui, "missions-history", |t| {
            t.vscroll(false)
                .column(Column::exact(112.0))
                .column(Column::exact(112.0))
                .column(widgets::flex_column(180.0))
                .column(Column::exact(112.0))
                .header(ROW_H, |mut h| {
                    h.col(|ui| widgets::th(ui, "Ended"));
                    h.col(|ui| widgets::th(ui, "Outcome"));
                    h.col(|ui| widgets::th(ui, "Mission"));
                    h.col(|ui| widgets::right(ui, |ui| widgets::th(ui, "Paid")));
                })
                .body(|mut body| {
                    for r in shown(all, cleared).rev().take(HISTORY_ROWS) {
                        let h = if r.faction.is_empty() { ROW_H } else { TWO_LINE_H };
                        body.row(h, |mut row| {
                            row.col(|ui| {
                                ui.label(role::SECONDARY.tabular().text(r.ts.to_local_string("%d %b %H:%M")));
                            });
                            row.col(|ui| {
                                let (word, dot) = match r.outcome {
                                    MissionOutcome::Completed => ("Completed", pal::GOOD),
                                    MissionOutcome::Failed => ("Failed", pal::BAD),
                                    MissionOutcome::Abandoned => ("Abandoned", pal::WARN),
                                };
                                widgets::status_dot(ui, dot, word);
                            });
                            row.col(|ui| {
                                if r.faction.is_empty() {
                                    ui.add(Label::new(role::BODY.text(&r.title)).truncate());
                                } else {
                                    two_lines(ui, |ui| {
                                        ui.add(Label::new(role::BODY.text(&r.title)).truncate());
                                        ui.add(Label::new(role::LABEL.text(&r.faction)).truncate());
                                    });
                                }
                            });
                            row.col(|ui| {
                                let (text, ink) = paid(r);
                                widgets::td_num(ui, role::BODY.tabular().with_color(ink).text(text));
                            });
                        });
                    }
                });
        });
        if hidden > 0 {
            widgets::block_gap(ui);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = space::S12;
                ui.label(role::SECONDARY.text(&hidden_text));
                show_all = widgets::button(ui, "Show them again").on_hover_text(SHOW_AGAIN_TIP).clicked();
            });
        }
        widgets::block_gap(ui);
        widgets::footnote(ui, shared);
    });
    let mut changed = false;
    if clear && let Some(u) = prefs.clear(cmdr, all) {
        st.undo = Some(u);
        changed = true;
    }
    if undo && let Some(u) = st.undo.take() {
        prefs.undo(&u);
        changed = true;
    }
    if show_all {
        prefs.show_all(cmdr);
        st.undo = None;
        changed = true;
    }
    changed
}

/// What the list says about the missions it leaves out, `hidden` of them, since it was cleared.
fn hidden_note(hidden: usize) -> String {
    let (missions, are, them) = if hidden == 1 { ("mission", "is", "it") } else { ("missions", "are", "them") };
    format!(
        "{} {missions} you cleared {are} hidden from this list only: the game, its journals and every other page of Elite Nexus still have {them}.",
        group_digits(hidden as i64),
    )
}

/// What a mission in the history paid, in its colour: a completed one's reward; a failed or abandoned one paid
/// nothing, so it says that, or the fine it cost (`MissionRecord::reward` holds a fine as a negative amount), rather
/// than a reward of "0 Cr".
fn paid(r: &MissionRecord) -> (String, Color32) {
    match r.outcome {
        MissionOutcome::Completed if r.reward == 0 => (short_credits(0), pal::DIM),
        MissionOutcome::Completed => (short_credits(r.reward), pal::TEXT),
        _ if r.reward < 0 => (format!("fined {}", short_credits(-r.reward)), pal::BAD_TEXT),
        _ => ("no reward".into(), pal::DIM),
    }
}

/// A commodity your missions ask you to bring: how many tonnes are still to go, and for which missions.
struct Goods<'a> {
    /// The journal's symbol (`$HydrogenFuel_Name;`): what the pin and the lookups go by, whatever the game's language.
    symbol: &'a str,
    /// Its name as the missions give it, in the game's language.
    name: String,
    tonnes: i64,
    missions: Vec<&'a str>,
}

/// What the active missions ask you to bring, one entry per commodity: not a delivery's or a smuggling run's cargo,
/// which the mission hands you, nor a mission that's ready to hand in.
fn wanted_goods(gs: &GameState) -> Vec<Goods<'_>> {
    fn text(s: Option<&str>) -> Option<&str> {
        s.map(str::trim).filter(|s| !s.is_empty())
    }
    let mut out: Vec<Goods> = Vec::new();
    for m in gs.missions.active.values() {
        let Some(symbol) = text(m.commodity_symbol.as_deref()).or(text(m.commodity.as_deref())) else { continue };
        let kind = m.name.to_ascii_lowercase();
        if kind.contains("delivery") || kind.contains("smuggle") || m.redirected {
            continue;
        }
        let tonnes = (m.count.unwrap_or(0) - m.cargo_delivered).max(0);
        if tonnes == 0 {
            continue;
        }
        match out.iter_mut().find(|g| g.symbol.eq_ignore_ascii_case(symbol)) {
            Some(g) => {
                g.tonnes += tonnes;
                g.missions.push(&m.title);
            }
            None => {
                // The game's name for it; without one (it gave only the symbol), the commodity's English name.
                let name = text(m.commodity.as_deref()).filter(|n| *n != symbol).map_or_else(|| nexus_data::commodities::display_name(symbol), str::to_string);
                out.push(Goods { symbol, name, tonnes, missions: vec![&m.title] });
            }
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// The goods your missions ask for, a row each with the tonnes still to bring and the missions asking, and where to get
/// it under its row when its button is pressed. Returns what its panel asks the Market page to open.
fn goods(ui: &mut Ui, gs: &GameState, st: &mut MissionsUi, src: &Sources) -> Option<Goto> {
    let list = wanted_goods(gs);
    if list.is_empty() {
        return None;
    }
    let mut goto = None;
    widgets::page_gap(ui);
    let total: i64 = list.iter().map(|g| g.tonnes).sum();
    let goods = if list.len() == 1 { "1 good".to_string() } else { format!("{} goods", list.len()) };
    let note = format!("{goods}, {} t in all still to bring", group_digits(total));
    widgets::panel(ui, "Goods your missions ask for", &note, |_| {}, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for (i, w) in list.iter().enumerate() {
            if i > 0 {
                widgets::hairline(ui);
            }
            ui.add_space(space::S12);
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = space::S16;
                    st.get.button(ui, w.symbol);
                    ui.label(role::BODY.semibold().tabular().text(format!("{} t", group_digits(w.tonnes))));
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        two_lines(ui, |ui| {
                            ui.add(Label::new(role::BODY.semibold().text(&w.name)).truncate());
                            widgets::badge_wrap(ui, w.missions.iter().map(|m| (&**m, pal::TEXT)));
                        });
                    });
                });
            });
            ui.add_space(space::S12);
            if st.get.is_open(w.symbol) {
                if let Some(g) = st.get.panel(ui, gs, src, w.symbol) {
                    goto = Some(g);
                }
                ui.add_space(space::S12);
            }
        }
        ui.spacing_mut().item_spacing.y = space::S8;
        widgets::block_gap(ui);
        widgets::footnote(ui, "What your missions ask you to source, mine or donate. A delivery's cargo is handed to you with the mission, so it isn't here.");
    });
    goto
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_missions_show_no_reward() {
        let record = |outcome, reward| MissionRecord { id: 1, title: "Deliver 40 units of Tritium".into(), faction: String::new(), outcome, reward, ts: Timestamp(0) };
        assert_eq!(paid(&record(MissionOutcome::Completed, 18_500_000)).0, "18.5 M Cr");
        assert_eq!(paid(&record(MissionOutcome::Failed, 0)).0, "no reward");
        assert_eq!(paid(&record(MissionOutcome::Abandoned, 0)).0, "no reward");
        // The model keeps MissionFailed's Fine as a negative reward.
        assert_eq!(paid(&record(MissionOutcome::Failed, -50_000)), ("fined 50 k Cr".to_string(), pal::BAD_TEXT));
    }

    /// A German client's missions: the goods go by the journal's symbol (two missions for one good are one entry),
    /// show the game's name, and the lookup finds the commodity; a delivery's cargo isn't asked for.
    #[test]
    fn goods_go_by_symbol() {
        let mut gs = GameState::default();
        let mission = |id: u64, name: &str, symbol: &str, local: &str, count: i64| Mission {
            id,
            name: name.into(),
            title: format!("Mission {id}"),
            commodity: Some(local.into()),
            commodity_symbol: Some(symbol.into()),
            count: Some(count),
            ..Default::default()
        };
        gs.missions.active.insert(1, mission(1, "Mission_Collect_Industry", "$HydrogenFuel_Name;", "Wasserstoff-Treibstoff", 12));
        gs.missions.active.insert(2, mission(2, "Mission_Mining_Boom", "$HydrogenFuel_Name;", "Wasserstoff-Treibstoff", 8));
        gs.missions.active.insert(3, mission(3, "Mission_Delivery", "$Gold_Name;", "Gold", 20));
        let goods = wanted_goods(&gs);
        assert_eq!(goods.len(), 1, "the delivery's gold comes with the mission");
        assert_eq!((goods[0].name.as_str(), goods[0].tonnes, goods[0].missions.len()), ("Wasserstoff-Treibstoff", 20, 2));
        assert_eq!(nexus_data::commodities::commodity(goods[0].symbol).map(|c| c.name.as_str()), Some("Hydrogen Fuel"));
    }

    fn ended(id: u64, ts: i64, outcome: MissionOutcome) -> MissionRecord {
        MissionRecord { id, title: format!("Mission {id}"), faction: String::new(), outcome, reward: 100_000, ts: Timestamp(ts) }
    }

    /// The missions the list shows, by id.
    fn listed(history: &[MissionRecord], cleared: Option<Timestamp>) -> Vec<u64> {
        shown(history, cleared).map(|r| r.id).collect()
    }

    /// Clear hides every mission the history holds, two handed in in the same second too, and a mission that ends
    /// afterwards shows.
    #[test]
    fn clearing_hides_the_history_so_far() {
        let mut history = vec![ended(1, 100, MissionOutcome::Completed), ended(2, 200, MissionOutcome::Failed), ended(3, 200, MissionOutcome::Abandoned)];
        let mut prefs = MissionsPrefs::default();
        assert_eq!(listed(&history, prefs.cleared("F1")), [1, 2, 3]);
        let undo = prefs.clear("F1", &history).expect("missions to clear");
        assert_eq!(undo, Undo { cmdr: "F1".into(), before: None });
        assert!(listed(&history, prefs.cleared("F1")).is_empty());
        assert_eq!(prefs.clear("F1", &history), None, "nothing new to clear");
        assert_eq!(MissionsPrefs::default().clear("F1", &[]), None, "nor in an empty history");
        history.push(ended(4, 201, MissionOutcome::Completed));
        assert_eq!(listed(&history, prefs.cleared("F1")), [4]);
    }

    /// Undo takes back only the last Clear; Show them again brings back the whole history.
    #[test]
    fn undo_and_show_them_again() {
        let mut history = vec![ended(1, 100, MissionOutcome::Completed)];
        let mut prefs = MissionsPrefs::default();
        prefs.clear("F1", &history).expect("missions to clear");
        history.push(ended(2, 200, MissionOutcome::Completed));
        let undo = prefs.clear("F1", &history).expect("a new mission to clear");
        assert_eq!(undo.before, Some(Timestamp(100)));
        assert!(listed(&history, prefs.cleared("F1")).is_empty());
        prefs.undo(&undo);
        assert_eq!(listed(&history, prefs.cleared("F1")), [2]);
        prefs.show_all("F1");
        assert_eq!(listed(&history, prefs.cleared("F1")), [1, 2]);
        assert!(prefs.cleared.is_empty(), "nothing left to keep in settings.json");
    }

    /// Each commander's history is cleared on its own (by FID; by name in journals that give none), and it stays cleared
    /// after a restart: settings.json keeps how far, and the history read again from the journals is hidden up to there.
    #[test]
    fn cleared_per_commander_and_kept() {
        let mut alpha = GameState::default();
        alpha.cmdr.fid = "F1".into();
        alpha.cmdr.name = "Alpha".into();
        let mut legacy = GameState::default();
        legacy.cmdr.name = "Legacy".into();
        assert_eq!([commander_key(&alpha), commander_key(&legacy)], ["F1", "Legacy"]);
        // Alpha's play in the Legacy galaxy (same FID) keeps its own.
        let mut alpha_legacy = alpha.clone();
        alpha_legacy.cmdr.legacy = true;
        assert_eq!(commander_key(&alpha_legacy), "F1#legacy");
        let history = vec![ended(1, 100, MissionOutcome::Completed), ended(2, 200, MissionOutcome::Completed)];
        let mut prefs = MissionsPrefs::default();
        prefs.clear(&commander_key(&alpha), &history);
        prefs.clear(&commander_key(&legacy), &history[..1]);
        let saved = serde_json::to_string(&prefs).expect("saved");
        assert!(saved.contains(r#""F1":"1970-01-01T00:03:20Z""#), "{saved}");
        let back: MissionsPrefs = serde_json::from_str(&saved).expect("read back");
        assert_eq!(back, prefs);
        // The next start reads the history from the journals again.
        let replayed = history.clone();
        assert!(listed(&replayed, back.cleared("F1")).is_empty());
        assert_eq!(listed(&replayed, back.cleared("Legacy")), [2]);
        assert_eq!(listed(&replayed, back.cleared("F2")), [1, 2], "another commander's history is untouched");
        assert_eq!(listed(&replayed, back.cleared(&commander_key(&alpha_legacy))), [1, 2], "and Alpha's Legacy play's");
    }

    #[test]
    fn says_what_is_hidden() {
        assert_eq!(hidden_note(1), "1 mission you cleared is hidden from this list only: the game, its journals and every other page of Elite Nexus still have it.");
        assert_eq!(hidden_note(1_234), "1,234 missions you cleared are hidden from this list only: the game, its journals and every other page of Elite Nexus still have them.");
    }

    /// The history card drawn headless, as the app draws it, with its buttons found by label and clicked.
    struct Card {
        ctx: egui::Context,
        gs: GameState,
        st: MissionsUi,
        prefs: MissionsPrefs,
        /// The buttons of the last drawing: label and centre.
        buttons: Vec<(String, egui::Pos2)>,
    }

    impl Card {
        fn new(history: Vec<MissionRecord>) -> Card {
            let ctx = egui::Context::default();
            crate::theme::install(&ctx);
            ctx.enable_accesskit();
            let mut gs = GameState::default();
            gs.cmdr.fid = "F1".into();
            gs.missions.history = history;
            let mut card = Card { ctx, gs, st: MissionsUi::default(), prefs: MissionsPrefs::default(), buttons: Vec::new() };
            card.draw(Vec::new());
            card
        }

        /// Draws the card once with `events`; returns whether the settings changed.
        fn draw(&mut self, events: Vec<egui::Event>) -> bool {
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 900.0))), events, ..Default::default() };
            let Card { ctx, gs, st, prefs, .. } = self;
            let mut changed = false;
            // A pass egui runs again (a new grid's sizing) has no input: what the first one did counts.
            let mut out = ctx.run_ui(input, |ui| changed |= history(ui, gs, st, prefs));
            // Nothing is painted here: the font atlas egui would upload is dropped.
            out.textures_delta.clear();
            let nodes = out.platform_output.accesskit_update.map(|u| u.nodes).unwrap_or_default();
            self.buttons = nodes
                .iter()
                .filter(|(_, n)| n.role() == egui::accesskit::Role::Button)
                .filter_map(|(_, n)| Some((n.label()?.to_string(), n.bounds()?)))
                .map(|(label, b)| (label, egui::pos2(((b.x0 + b.x1) / 2.0) as f32, ((b.y0 + b.y1) / 2.0) as f32)))
                .collect();
            changed
        }

        /// The buttons' labels, in alphabetical order.
        fn buttons(&self) -> Vec<&str> {
            let mut labels: Vec<&str> = self.buttons.iter().map(|(l, _)| l.as_str()).collect();
            labels.sort_unstable();
            labels
        }

        /// Clicks the button labelled `label` and draws the card again; returns whether the settings changed.
        fn click(&mut self, label: &str) -> bool {
            let pos = self.buttons.iter().find(|(l, _)| l == label).unwrap_or_else(|| panic!("no {label} button in {:?}", self.buttons)).1;
            let button = |pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::default() };
            let pressed = self.draw(vec![egui::Event::PointerMoved(pos), button(true)]);
            let released = self.draw(vec![button(false)]);
            self.draw(Vec::new());
            pressed || released
        }

        fn listed(&self) -> Vec<u64> {
            listed(&self.gs.missions.history, self.prefs.cleared(&commander_key(&self.gs)))
        }
    }

    /// The card clicked through: Clear empties it and offers Undo, which takes back that Clear only; a mission that ends
    /// afterwards or another commander ends the Undo; Show them again brings back everything, also after a restart.
    #[test]
    fn the_card_clicked_through() {
        let mut card = Card::new(vec![ended(1, 100, MissionOutcome::Completed), ended(2, 200, MissionOutcome::Failed)]);
        assert_eq!(card.buttons(), ["Clear"]);
        assert!(card.click("Clear"), "to be saved");
        assert_eq!(card.prefs.cleared("F1"), Some(Timestamp(200)));
        assert_eq!(card.buttons(), ["Undo"], "nothing was hidden before: Undo brings it all back");
        assert!(card.click("Undo"));
        assert!(card.prefs.cleared.is_empty());
        assert_eq!(card.buttons(), ["Clear"]);
        // Cleared, then a mission ends: it shows, with Show them again for the cleared ones, and Undo is gone.
        card.click("Clear");
        card.gs.missions.history.push(ended(3, 300, MissionOutcome::Completed));
        card.draw(Vec::new());
        assert_eq!(card.buttons(), ["Clear", "Show them again"]);
        // Cleared again: Undo brings back that mission alone, Show them again all three.
        assert!(card.click("Clear"));
        assert_eq!(card.buttons(), ["Show them again", "Undo"]);
        card.click("Undo");
        assert_eq!(card.listed(), [3]);
        assert!(card.click("Show them again"));
        assert_eq!(card.listed(), [1, 2, 3]);
        // Another commander, whose history was cleared too: the Undo isn't theirs, and it doesn't come back.
        card.click("Clear");
        card.prefs.cleared.insert("F2".into(), Timestamp(300));
        card.gs.cmdr.fid = "F2".into();
        card.draw(Vec::new());
        assert_eq!(card.buttons(), ["Show them again"]);
        card.gs.cmdr.fid = "F1".into();
        card.draw(Vec::new());
        assert_eq!(card.buttons(), ["Show them again"]);
        // Elite Nexus starts again: settings.json kept how far.
        card.st = MissionsUi::default();
        card.draw(Vec::new());
        assert!(card.listed().is_empty());
        assert_eq!(card.buttons(), ["Show them again"]);
        assert!(card.click("Show them again"));
        assert_eq!((card.prefs.cleared("F1"), card.prefs.cleared("F2")), (None, Some(Timestamp(300))));
        assert_eq!(card.buttons(), ["Clear"]);
    }
}
