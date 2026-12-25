//! Combat: where a commander can fight legally near them, and how.
//!
//! "Fights near you" lists the wars and civil wars (elections on request) around the commander from the galaxy
//! database, nearest first: the game's own conflict list where a system's last report carried it (who fights whom,
//! what's at stake, the days each side has won), otherwise what the faction states say. "How to fight legally"
//! explains, in plain words, what the game counts as a crime and where killing isn't one. Nothing here goes online.

use crate::jobs::Slot;
use crate::theme::{pal, role, space};
use crate::widgets::{self, Tone, cards, empty};
use egui::{Color32, Label, Ui};
use egui_extras::Column;
use egui_phosphor::regular as icon;
use nexus_galaxy::{ConflictHit, ConflictKind, ConflictQuery, ConflictScan, ConflictSide, ConflictStatus, GalaxyDb};
use nexus_journal::Timestamp;
use nexus_model::GameState;
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tab {
    #[default]
    Fights,
    Guide,
}

/// How far to look.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Range {
    Ly25,
    Ly50,
    #[default]
    Ly100,
    Ly250,
    Anywhere,
}

impl Range {
    fn ly(self) -> Option<f64> {
        match self {
            Range::Ly25 => Some(25.0),
            Range::Ly50 => Some(50.0),
            Range::Ly100 => Some(100.0),
            Range::Ly250 => Some(250.0),
            Range::Anywhere => None,
        }
    }
}

/// How old a system's last report may be.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Fresh {
    Day,
    #[default]
    ThreeDays,
    Week,
}

impl Fresh {
    fn secs(self) -> i64 {
        match self {
            Fresh::Day => 86_400,
            Fresh::ThreeDays => 3 * 86_400,
            Fresh::Week => 7 * 86_400,
        }
    }

    fn words(self) -> &'static str {
        match self {
            Fresh::Day => "the last 24 hours",
            Fresh::ThreeDays => "the last 3 days",
            Fresh::Week => "the last 7 days",
        }
    }
}

/// The search choices, remembered with the window's state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct CombatPrefs {
    pub range: Range,
    pub fresh: Fresh,
    pub elections: bool,
}

impl CombatPrefs {
    fn id() -> egui::Id {
        egui::Id::new("combat-prefs")
    }

    fn load(ui: &Ui) -> CombatPrefs {
        ui.data_mut(|d| *d.get_persisted_mut_or_default::<CombatPrefs>(Self::id()))
    }

    fn store(self, ui: &Ui) {
        ui.data_mut(|d| d.insert_persisted(Self::id(), self));
    }
}

/// What the shown list answers.
#[derive(Debug, Clone, PartialEq)]
struct Asked {
    system: String,
    prefs: CombatPrefs,
}

pub struct CombatUi {
    pub tab: Tab,
    scan: Slot<Result<ConflictScan, String>>,
    asked: Option<(Asked, Instant)>,
    /// `--tab elections`: Fights near you with Elections switched on, on the first frame (a screenshot of that list).
    elections: bool,
}

impl CombatUi {
    /// `tab` from the command line (`guide` opens How to fight legally, `elections` Fights near you with elections).
    pub fn new(tab: Option<&str>) -> CombatUi {
        CombatUi { tab: if tab == Some("guide") { Tab::Guide } else { Tab::Fights }, scan: Slot::default(), asked: None, elections: tab == Some("elections") }
    }
}

/// What the page asks the app to do.
pub enum CombatAction {
    /// Plot a route to this system (Navigation).
    PlotTo(String),
}

/// How often the list is asked again while the page is open: the live feed keeps adding reports.
const REFRESH: Duration = Duration::from_secs(60);

/// The page's tabs, drawn in its header bar (`widgets::page_tabs`).
pub const TABS: [(Tab, &str); 2] = [(Tab::Fights, "Fights near you"), (Tab::Guide, "How to fight legally")];

/// `feed`: the live EDDN feed is switched on (Accounts & sync), so the database fills while the app runs.
pub fn show(ui: &mut Ui, gs: &GameState, db: Option<&GalaxyDb>, feed: bool, st: &mut CombatUi) -> Option<CombatAction> {
    st.scan.tick();
    if let Some(t) = widgets::page_tabs(ui, st.tab, &TABS) {
        st.tab = t;
    }
    match st.tab {
        Tab::Fights => fights(ui, gs, db, feed, st),
        Tab::Guide => {
            guide(ui, gs);
            None
        }
    }
}

fn fights(ui: &mut Ui, gs: &GameState, db: Option<&GalaxyDb>, feed: bool, st: &mut CombatUi) -> Option<CombatAction> {
    let mut action = None;
    here(ui, gs);

    let mut prefs = CombatPrefs::load(ui);
    let before = prefs;
    if std::mem::take(&mut st.elections) {
        prefs.elections = true;
    }
    filters(ui, &mut prefs);
    if prefs != before {
        prefs.store(ui);
    }

    let Some(db) = db else {
        if crate::market::db_opening() {
            empty(ui, icon::DATABASE, "Opening the galaxy database", "Wars are looked up in Elite Nexus's galaxy database. They show here once it's open: a big database on a slow disk can take a minute after the PC starts.");
        } else {
            empty(ui, icon::DATABASE, "The galaxy database isn't open", "Wars are looked up in Elite Nexus's galaxy database, which couldn't be opened. Market › Database says why.");
        }
        return action;
    };
    let asked = Asked { system: gs.location.system.clone(), prefs };
    let stale = st.asked.as_ref().is_none_or(|(a, at)| *a != asked || at.elapsed() >= REFRESH);
    if stale && !st.scan.busy() && !asked.system.is_empty() {
        let (db, system, pos) = (db.clone(), asked.system.clone(), gs.location.star_pos);
        st.scan.run(ui.ctx(), move || {
            let origin = match pos {
                Some(p) => p,
                None => db.system_by_name(&system).map_err(|e| e.to_string())?.and_then(|s| s.pos).ok_or_else(|| format!("Elite Nexus doesn't know where {system} is yet."))?,
            };
            let q = ConflictQuery { origin, max_distance_ly: prefs.range.ly(), since_unix: Timestamp::now().0 - prefs.fresh.secs(), elections: prefs.elections, limit: 60 };
            db.conflicts_near(&q).map_err(|e| e.to_string())
        });
        st.asked = Some((asked, Instant::now()));
    }
    ui.ctx().request_repaint_after(REFRESH);

    widgets::page_gap(ui);
    match &st.scan.last {
        None if gs.location.system.is_empty() => empty(ui, icon::CROSSHAIR, "Where are you?", "Elite Nexus finds the fights nearest to you once the game says where you are: start the game, or jump once."),
        None => {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(role::SECONDARY.text("Looking for wars near you…"));
            });
        }
        Some(Err(e)) => widgets::banner(ui, Tone::Warn, "Couldn't look for wars.", e),
        Some(Ok(scan)) => {
            if let Some(a) = list(ui, gs, scan, prefs, feed) {
                action = Some(a);
            }
        }
    }
    action
}

const ELECTIONS_TIP: &str = "Elections have no conflict zones: they're won with missions, trade and other peaceful work for a faction. Off, the list shows only wars and civil wars, the fights.";

/// The search choices, in the filter card above the list.
fn filters(ui: &mut Ui, prefs: &mut CombatPrefs) {
    widgets::filter_card(ui, |f| {
        f.field("Within", "", |ui| {
            widgets::segmented(ui, &mut prefs.range, &[(Range::Ly25, "25 ly"), (Range::Ly50, "50 ly"), (Range::Ly100, "100 ly"), (Range::Ly250, "250 ly"), (Range::Anywhere, "Anywhere")]);
        });
        f.field("Reported in", "", |ui| {
            widgets::segmented(ui, &mut prefs.fresh, &[(Fresh::Day, "24 h"), (Fresh::ThreeDays, "3 days"), (Fresh::Week, "7 days")]);
        });
        f.field("Elections", ELECTIONS_TIP, |ui| {
            widgets::switch(ui, &mut prefs.elections).on_hover_text(ELECTIONS_TIP);
        });
    });
}

/// The results line, the table of fights, then what it's based on.
fn list(ui: &mut Ui, gs: &GameState, scan: &ConflictScan, prefs: CombatPrefs, feed: bool) -> Option<CombatAction> {
    let mut action = None;
    // The current system is shown above, from the journal, unless someone has reported it since you arrived.
    let journal = gs.location.info.updated.0;
    let hits: Vec<&ConflictHit> = scan.hits.iter().filter(|h| h.system_id64 != gs.location.system_address || h.updated_unix > journal).collect();
    let here = scan.hits.len() > hits.len();
    let within = match prefs.range.ly() {
        Some(ly) => format!("within {ly:.0} ly"),
        None => "anywhere".to_string(),
    };
    let mut note = format!(
        "From the reports of players' game clients that Elite Nexus receives from EDDN while it runs, and your own journal: {} populated systems {within} reported in {}. \
         A system nobody has visited since a war began, or since it ended, shows its last report, so check the system in the game's galaxy map before a long trip. \
         Days won, sides and stakes come from the game's own list of a system's conflicts; where Elite Nexus has only the factions' states (reports stored by an \
         earlier version, a Spansh dump), the table says the score isn't reported.",
        nexus_data::names::group_digits(scan.systems_reported as i64),
        prefs.fresh.words()
    );
    if !feed {
        note.push_str(" The live feed is switched off (Accounts & sync › Receive the live market feed), so only the systems you visit yourself are reported.");
    }
    if hits.is_empty() {
        let other = if here { " other" } else { "" };
        let what = if prefs.elections { format!("No{other} wars, civil wars or elections") } else { format!("No{other} wars or civil wars") };
        // The current system, at war, is among those reported.
        let reported = scan.systems_reported.saturating_sub(usize::from(here));
        let hint = if reported == 0 && !feed {
            "Elite Nexus fills its galaxy database from the live EDDN feed, which is switched off: turn on \"Receive the live market feed\" in Accounts & sync. \
             Until then only the systems you visit yourself are reported."
                .to_string()
        } else if reported == 0 {
            format!(
                "No{other} populated system {within} has been reported in {}. Elite Nexus fills its galaxy database from the live EDDN feed while it runs: \
                 leave it open for a while (a few hours cover the populated bubble), or look further.",
                prefs.fresh.words()
            )
        } else {
            format!(
                "None of the{other} {} populated systems reported {within} in {} has {}. Look further, or allow older reports: a war lasts days, so a report from yesterday is still worth a look.",
                nexus_data::names::group_digits(reported as i64),
                prefs.fresh.words(),
                if prefs.elections { "a war or an election" } else { "a war" }
            )
        };
        widgets::card(ui, "", |ui| {
            empty(ui, icon::CROSSHAIR, &format!("{what} reported {within}"), &hint);
            widgets::block_gap(ui);
            widgets::explain(ui, "combat-fights-sources", "Where these reports come from", &note);
        });
    } else {
        let systems = {
            let mut ids: Vec<u64> = hits.iter().map(|h| h.system_id64).collect();
            ids.dedup();
            ids.len()
        };
        let (one, many) = if prefs.elections { ("conflict", "conflicts") } else { ("fight", "fights") };
        // Found in all, without the current system's (shown above).
        let total = scan.total - (scan.hits.len() - hits.len());
        let count = if total > hits.len() {
            format!("The {} nearest of {} {many}", hits.len(), nexus_data::names::group_digits(total as i64))
        } else {
            format!("{} {} in {} {}", hits.len(), if hits.len() == 1 { one } else { many }, systems, if systems == 1 { "system" } else { "systems" })
        };
        let kinds = if prefs.elections { "Wars, civil wars and elections" } else { "Wars and civil wars" };
        widgets::results_note(ui, "combat.fights", &format!("{kinds} {within} reported in {}, nearest first.", prefs.fresh.words()), "", &count);
        widgets::page_gap(ui);
        widgets::card(ui, "", |ui| {
            if let Some(a) = fights_table(ui, "combat-fights", &hits, false) {
                action = Some(a);
            }
            widgets::block_gap(ui);
            widgets::explain(ui, "combat-fights-sources", "Where these reports come from", &note);
        });
    }
    action
}

fn kind_tip(k: ConflictKind) -> &'static str {
    match k {
        ConflictKind::War => "Two factions fight over the system's assets (at least one of them came from another system), in conflict zones in space and at settlements.",
        ConflictKind::CivilWar => "Two of the system's own factions fight over its assets, in conflict zones in space and at settlements.",
        ConflictKind::Election => "No fighting and no conflict zones: an election is won with missions, trade, exploration data and other peaceful work.",
    }
}

fn kind_color(k: ConflictKind) -> Color32 {
    match k {
        ConflictKind::War => pal::BAD_TEXT,
        ConflictKind::CivilWar => pal::ACCENT,
        ConflictKind::Election => pal::CYAN,
    }
}

/// A conflict's state: its dot's colour, the word, and what it means.
fn status_dot(status: ConflictStatus) -> (Color32, &'static str, &'static str) {
    match status {
        ConflictStatus::Active => (pal::GOOD, "Active", "Being fought now: each day goes to the side that did more for itself."),
        ConflictStatus::Pending => (
            pal::WARN,
            "Pending",
            "Declared, not started: the fighting begins after a short wait. Frontier doesn't say how long; players report one to three days.",
        ),
        ConflictStatus::Ended => (pal::GRAY, "Ended", "Over: the factions are recovering from it, and its conflict zones are gone."),
    }
}

/// How a conflict is decided, for the days-won dots.
const DAYS_TIP: &str = "A conflict lasts up to seven days. Each day goes to the side that did more for itself (conflict zones won, bonds, missions), and it ends early once the other side can no longer catch up: usually when one side has won four days. Even days won at the end is a draw.";

/// From this width of table the fights get a column for how fresh each report is and a Plot route button with words;
/// narrower, the report's age goes among the system's tags and the button is an icon.
const WIDE: f32 = 900.0;
/// The heading row's height.
const HEAD_H: f32 = 28.0;
/// Space above and below a row's tallest cell.
const ROW_PAD: f32 = space::S8;

/// A system's tags under its name: its government and its security (none in an anarchy), and in a narrow table how
/// old its report is.
fn place_tags(hit: &ConflictHit, age: bool, now: i64) -> Vec<String> {
    let mut tags = Vec::new();
    if let Some(g) = hit.government.as_ref().filter(|g| !g.is_empty()) {
        tags.push(g.clone());
    }
    if let Some(s) = hit.security.as_ref().filter(|s| s.as_str() != "Anarchy") {
        tags.push(format!("{s} security"));
    }
    if age {
        tags.push(format!("Reported {}", widgets::age_text(now - hit.updated_unix)));
    }
    tags
}

/// The fights as a table: each system's name with its copy button and its tags, the kind of conflict and its state,
/// the sides with their days won and stakes, then how far, how fresh the report is and Plot route. `here`: the current
/// system's own conflicts, in its card, with only the conflict and the sides.
fn fights_table(ui: &mut Ui, id: &str, hits: &[&ConflictHit], here: bool) -> Option<CombatAction> {
    let mut action = None;
    let wide = ui.available_width() >= WIDE;
    let now = Timestamp::now().0;
    let tags: Vec<Vec<String>> = hits.iter().map(|h| if here { Vec::new() } else { place_tags(h, !wide, now) }).collect();
    let ctx = ui.ctx().clone();
    widgets::table(ui, id, |t| {
        let mut t = t.vscroll(false);
        if !here {
            t = t.column(widgets::flex_column(170.0));
        }
        t = t.column(Column::exact(112.0)).column(widgets::flex_column(220.0));
        if !here {
            t = t.column(Column::exact(84.0));
            if wide {
                t = t.column(Column::exact(112.0));
            }
            t = t.column(Column::exact(if wide { 124.0 } else { 36.0 }));
        }
        t.header(HEAD_H, |mut h| {
            if !here {
                h.col(|ui| widgets::th(ui, "System"));
            }
            h.col(|ui| widgets::th(ui, "Conflict"));
            h.col(|ui| {
                ui.add(Label::new(role::LABEL.semibold().text("Sides and days won"))).on_hover_text(DAYS_TIP);
            });
            if !here {
                h.col(|ui| {
                    widgets::right(ui, |ui| widgets::th(ui, "Distance"));
                });
                if wide {
                    h.col(|ui| widgets::th(ui, "Reported"));
                }
                h.col(|_| {});
            }
        })
        .body(|body| {
            let widths = body.widths().to_vec();
            let (system_w, sides_w) = if here { (0.0, widths.get(1).copied().unwrap_or(220.0)) } else { (widths.first().copied().unwrap_or(170.0), widths.get(2).copied().unwrap_or(220.0)) };
            let heights: Vec<f32> = hits.iter().zip(&tags).map(|(h, tg)| row_height(&ctx, h, tg, system_w, sides_w, here)).collect();
            body.heterogeneous_rows(heights.into_iter(), |mut row| {
                let i = row.index();
                let (hit, tg) = (hits[i], &tags[i]);
                if !here {
                    row.col(|ui| top(ui, egui::Align::Min, -2.0, |ui| system_cell(ui, &hit.system, tg)));
                }
                row.col(|ui| {
                    top(ui, egui::Align::Min, 0.0, |ui| {
                        ui.spacing_mut().item_spacing.y = space::S4;
                        ui.label(role::BODY.semibold().with_color(kind_color(hit.kind)).text(hit.kind.label())).on_hover_text(kind_tip(hit.kind));
                        let (dot, word, tip) = status_dot(hit.status);
                        widgets::status_dot(ui, dot, word).on_hover_text(tip);
                    });
                });
                row.col(|ui| top(ui, egui::Align::Min, 0.0, |ui| sides(ui, hit)));
                if !here {
                    row.col(|ui| {
                        top(ui, egui::Align::Max, 0.0, |ui| {
                            ui.label(role::BODY.tabular().text(format!("{:.1} ly", hit.distance_ly)));
                        });
                    });
                    if wide {
                        row.col(|ui| {
                            top(ui, egui::Align::Min, -1.0, |ui| {
                                widgets::freshness(ui, now - hit.updated_unix);
                            });
                        });
                    }
                    row.col(|ui| {
                        // A button is taller than a line of text: its middle on the first line's.
                        let clicked = top(ui, egui::Align::Max, -6.0, |ui| if wide {
                            widgets::button(ui, &format!("{}  Plot route", icon::NAVIGATION_ARROW)).on_hover_text("Plan the route on the Navigation page").clicked()
                        } else {
                            widgets::icon_button(ui, icon::NAVIGATION_ARROW, "Plot route: plan the route on the Navigation page").clicked()
                        });
                        if clicked {
                            action = Some(CombatAction::PlotTo(hit.system.clone()));
                        }
                    });
                }
            });
        });
    });
    action
}

/// A cell of the fights table, its content from the top ([`ROW_PAD`] down, plus `nudge`), at its left or its right
/// (`align`): the rows are tall (two sides, tags that wrap), and everything in them starts on their first line.
fn top<R>(ui: &mut Ui, align: egui::Align, nudge: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.with_layout(egui::Layout::top_down(align), |ui| {
        ui.add_space(ROW_PAD + nudge);
        add(ui)
    })
    .inner
}

/// The copy button beside a system's name in a table.
const COPY_W: f32 = 26.0;

/// A system's name with its copy button, its tags under it.
fn system_cell(ui: &mut Ui, system: &str, tags: &[String]) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = space::S4;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            let room = (ui.available_width() - COPY_W).max(24.0);
            ui.scope(|ui| {
                ui.set_max_width(room);
                ui.add(Label::new(role::BODY.semibold().text(system)).truncate());
            });
            widgets::copy_icon(ui, system);
        });
        if !tags.is_empty() {
            widgets::badge_wrap(ui, tags.iter().map(|t| (t.as_str(), pal::DIM)));
        }
    });
}

/// How tall a row of the fights table is: its tallest cell, with [`ROW_PAD`] above and below.
fn row_height(ctx: &egui::Context, hit: &ConflictHit, tags: &[String], system_w: f32, sides_w: f32, here: bool) -> f32 {
    let system = if here || tags.is_empty() { role::BODY.line } else { role::BODY.line + space::S4 + widgets::badge_wrap_height(ctx, tags.iter().map(String::as_str), system_w) };
    let conflict = role::BODY.line + space::S4 + role::SECONDARY.line;
    let sides = if hit.detailed {
        let stakes = hit.sides.iter().filter(|s| s.stake.is_some()).count() as f32;
        let n = hit.sides.len() as f32;
        n * role::BODY.line + stakes * (role::SECONDARY.line + 2.0) + (n - 1.0).max(0.0) * (SIDE_GAP + 2.0)
    } else {
        let who = ctx.fonts_mut(|f| f.layout(who_fights(hit), role::BODY.font(), pal::TEXT, sides_w)).size().y;
        who + 2.0 + role::SECONDARY.line
    };
    system.max(conflict).max(sides) + 2.0 * ROW_PAD
}

/// Space between the two sides of a conflict.
const SIDE_GAP: f32 = 6.0;

/// Who fights whom, when the report has only the factions' states.
fn who_fights(hit: &ConflictHit) -> String {
    let names: Vec<&str> = hit.sides.iter().map(|s| s.faction.as_str()).collect();
    match names.as_slice() {
        [] => "Factions not reported".to_string(),
        [one] => format!("{one} (the other side wasn't reported)"),
        [a, b] => format!("{a}  vs  {b}"),
        many => format!("{} (who fights whom wasn't reported)", many.join(", ")),
    }
}

/// Who fights whom: each side with its days won as dots (four usually decide it), and what it stands to lose.
fn sides(ui: &mut Ui, hit: &ConflictHit) {
    if !hit.detailed {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.add(Label::new(role::BODY.paragraph(who_fights(hit))).wrap());
            ui.label(role::SECONDARY.text("Score not reported")).on_hover_text(
                "Elite Nexus has only the factions' states for this system (a report stored by an earlier version, a Spansh dump, or a sender that left \
                 the game's list of conflicts out): which factions are at war is known, not the days each has won or what's at stake. The next report \
                 from someone there fills it in.",
            );
        });
        return;
    }
    let lead = hit.sides.iter().filter_map(|s| s.won_days).max().unwrap_or(0);
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        // Rows as tall as their text (egui makes a row at least as tall as a button).
        ui.spacing_mut().interact_size.y = 16.0;
        for (i, s) in hit.sides.iter().enumerate() {
            if i > 0 {
                ui.add_space(SIDE_GAP);
            }
            side(ui, s, lead, kind_color(hit.kind));
        }
    });
}

/// Width of the days-won dots, and the indent that lines the stake up under the faction's name.
const DOTS: f32 = 4.0 * 10.0 + 3.0 * 3.0;
const INDENT: f32 = DOTS + 10.0;

/// One side: its days won as four dots (the leader's filled in the conflict colour, the other's in `QUIET_MARK`), its
/// name, and what it stands to lose under it.
fn side(ui: &mut Ui, s: &ConflictSide, lead: u32, lead_color: Color32) {
    let won = s.won_days.unwrap_or(0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        let fill = if won > 0 && won == lead { lead_color } else { pal::QUIET_MARK };
        let (rect, resp) = ui.allocate_exact_size(egui::vec2(DOTS, role::BODY.line), egui::Sense::hover());
        for d in 0..4u32 {
            let c = egui::pos2(rect.left() + 5.0 + d as f32 * 13.0, rect.center().y);
            if d < won {
                ui.painter().circle_filled(c, 4.5, fill);
            } else {
                ui.painter().circle_stroke(c, 4.0, egui::Stroke::new(1.0, pal::FAINT));
            }
        }
        resp.on_hover_text(format!("{won} {} won. {DAYS_TIP}", if won == 1 { "day" } else { "days" }));
        ui.add(Label::new(role::BODY.text(&s.faction)).truncate()).on_hover_text(faction_tip(s));
    });
    if let Some(stake) = &s.stake {
        ui.horizontal(|ui| {
            ui.add_space(INDENT);
            ui.add(Label::new(role::SECONDARY.text(format!("stands to lose {stake}"))).truncate());
        });
    }
}

fn faction_tip(s: &ConflictSide) -> String {
    let mut lines = vec![s.faction.clone()];
    let about: Vec<&str> = [s.allegiance.as_deref(), s.government.as_deref()].into_iter().flatten().collect();
    if !about.is_empty() {
        lines.push(about.join(" · "));
    }
    if let Some(i) = s.influence {
        lines.push(format!("{:.1} % influence", i * 100.0));
    }
    if let Some(w) = s.won_days {
        lines.push(format!("{w} {} won", if w == 1 { "day" } else { "days" }));
    }
    lines.join("\n")
}

/// The current system, from the journal: a banner when you're wanted, when it's at war or an anarchy, then a card with
/// its conflicts and the combat signals logged since arriving.
fn here(ui: &mut Ui, gs: &GameState) {
    let loc = &gs.location;
    if loc.system.is_empty() {
        return;
    }
    let info = &loc.info;
    let conflicts: Vec<ConflictHit> = info
        .conflicts
        .iter()
        .filter_map(|c| {
            let kind = ConflictKind::parse(&c.war_type)?;
            let side = |s: &nexus_journal::events::ConflictSide| {
                let f = info.factions.iter().find(|f| f.name == s.name);
                ConflictSide {
                    faction: s.name.clone(),
                    stake: Some(nexus_data::names::clean_station_name(&s.stake)).filter(|x| !x.is_empty()),
                    won_days: Some(s.won_days),
                    influence: f.map(|f| f.influence),
                    allegiance: f.map(|f| f.allegiance.clone()).filter(|a| !a.is_empty()),
                    government: f.map(|f| f.government.clone()).filter(|g| !g.is_empty()),
                }
            };
            Some(ConflictHit {
                system: loc.system.clone(),
                system_id64: loc.system_address,
                pos: loc.star_pos.unwrap_or_default(),
                distance_ly: 0.0,
                kind,
                status: ConflictStatus::parse(&c.status),
                sides: vec![side(&c.faction1), side(&c.faction2)],
                detailed: true,
                updated_unix: info.updated.0,
                government: Some(info.government.clone()).filter(|g| !g.is_empty()),
                // The journal's security is a whole localised phrase ("Medium Security"), unlike the database's level.
                security: None,
                allegiance: Some(info.allegiance.clone()).filter(|a| !a.is_empty()),
                population: Some(info.population),
                controlling_faction: info.controlling_faction.clone(),
            })
        })
        .collect();
    let signals = combat_signals(gs);
    // The controlling faction's government is an English word in every client language; the system's is localised.
    let controlling = info.controlling_faction.as_ref().and_then(|c| info.factions.iter().find(|f| &f.name == c));
    // Law & Disorder (game 4.5) calls anarchies criminal; the symbol stays `$government_Anarchy;`, the words may be either.
    let is_criminal = |g: &str| {
        let g = g.to_lowercase();
        g.contains("anarch") || g.contains("criminal")
    };
    let anarchy = controlling.is_some_and(|f| is_criminal(&f.government)) || is_criminal(&info.government);
    let legal = gs.legal_state.as_deref().filter(|l| *l != "Clean");
    if conflicts.is_empty() && signals.is_empty() && !anarchy && legal.is_none() {
        return;
    }
    let fighting = conflicts.iter().any(|c| c.kind.is_fight() && c.status == ConflictStatus::Active);
    let coming = !fighting && conflicts.iter().any(|c| c.kind.is_fight() && c.status == ConflictStatus::Pending);

    // News about where you are, as banners: your legal state first, then the war, then the law.
    let mut banners: Vec<(Tone, String, &str)> = Vec::new();
    if let Some(l) = legal {
        banners.push((legal_tone(l), format!("Your status where you are: {}.", legal_state_label(l)), legal_state_meaning(l)));
    }
    if fighting {
        banners.push((Tone::Danger, format!("{} is at war.", loc.system), CONFLICT_HERE));
    } else if coming {
        banners.push((Tone::Warn, format!("War is coming to {}.", loc.system), COMING_HERE));
    }
    if anarchy {
        banners.push((Tone::Warn, format!("{} is run by a criminal faction.", loc.system), ANARCHY_HERE));
    }
    for (tone, title, detail) in &banners {
        widgets::banner(ui, *tone, title, detail);
        widgets::page_gap(ui);
    }
    // Each banner, and the card under them, ends with the page's gap before what follows.
    if conflicts.is_empty() && signals.is_empty() {
        return;
    }
    widgets::card_tinted(ui, "Where you are", pal::ACCENT, |ui| {
        // Five or six facts: one line that wraps whole pieces, not one fact per row.
        let summary = |ui: &mut Ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(space::S8, space::S8);
                widgets::system_name(ui, &loc.system, role::HEADING);
                if !info.government.is_empty() {
                    widgets::badge(ui, &info.government, pal::DIM);
                }
                if !signals.is_empty() {
                    // Set apart from the system's own facts by a wider gap.
                    ui.add_space(space::S8);
                    ui.label(role::LABEL.text("Seen in your scans here"));
                    for s in &signals {
                        widgets::badge(ui, s, pal::ACCENT);
                    }
                }
            });
            if !conflicts.is_empty() {
                ui.add_space(space::S4);
                ui.label(role::SECONDARY.text(format!("Conflicts as of your arrival, {}", widgets::ago(info.updated))));
            }
            if !conflicts.is_empty() && !fighting && !coming {
                ui.add_space(space::S8);
                ui.add(Label::new(role::SECONDARY.paragraph("No fighting here now.")).wrap());
            }
        };
        if conflicts.is_empty() {
            summary(ui);
            return;
        }
        let refs: Vec<&ConflictHit> = conflicts.iter().collect();
        widgets::beside(ui, summary, |ui| {
            fights_table(ui, "combat-here", &refs, true);
        });
    });
    widgets::page_gap(ui);
}

/// How a banner about your legal state reads: danger where you may be attacked, information when you're allied, a
/// warning otherwise.
fn legal_tone(l: &str) -> Tone {
    match l {
        "Wanted" | "Warrant" | "Hostile" => Tone::Danger,
        "Allied" => Tone::Info,
        _ => Tone::Warn,
    }
}

const CONFLICT_HERE: &str = "Conflict zones show in your navigation panel while you're in supercruise. When you drop into one, choose \
     a side in the Comms panel before you fire; then shoot only the other side's ships.";
const COMING_HERE: &str = "A war here is declared but hasn't started: its conflict zones appear once it does. Frontier doesn't say how \
     long that takes; players report one to three days.";
const ANARCHY_HERE: &str = "An anarchy before the Law & Disorder update, a criminal faction now, and it has law of its own: it issues \
     bounties and sends its own authority ships. Fewer bounty hunters come here, and its market takes stolen goods openly.";

/// The kinds of combat site logged here since the last arrival. (The exploration record keeps one signal per name,
/// and zones of one intensity share theirs, so how many there are isn't known.)
fn combat_signals(gs: &GameState) -> Vec<String> {
    let Some(sys) = gs.exploration.current_system() else { return Vec::new() };
    if sys.address != gs.location.system_address {
        return Vec::new();
    }
    // Odyssey writes a system's signals just before the jump that reaches it.
    let since = Timestamp(gs.location.last_arrival.0 - 120);
    let mut out: Vec<String> = Vec::new();
    for s in sys.signals.iter().filter(|s| s.ts >= since) {
        // The key starts with the journal's own name for the signal: its symbol, the same in every game language.
        let symbol = s.key.split('|').next().unwrap_or_default();
        if let Some(label) = combat_site(symbol, &s.name, s.kind.as_deref())
            && !out.contains(&label)
        {
            out.push(label);
        }
    }
    out
}

/// What a signal is, for a fighter: conflict zones, extraction sites, nav beacons. `symbol` is the journal's own name
/// for it (`$Warzone_PointRace_High:#index=1;`), the same in every game language; `name` the name the game showed, in
/// its language; `kind` its `SignalType`. The symbol decides, with the intensity or grade; the name only when the
/// symbol isn't one known here, and the type last.
pub(crate) fn combat_site(symbol: &str, name: &str, kind: Option<&str>) -> Option<String> {
    site_named(symbol).or_else(|| site_named(name)).or_else(|| match kind.unwrap_or_default() {
        // A game in another language names it in that language, and its symbol may be new; its type still says.
        "Combat" => Some("Conflict zone".into()),
        "ResourceExtraction" => Some("Extraction site".into()),
        "NavBeacon" => Some("Nav beacon".into()),
        _ => None,
    })
}

/// A combat site by its symbol or its English name.
fn site_named(name: &str) -> Option<String> {
    let n = name.to_ascii_lowercase();
    if n.contains("warzone_powerplay") || n.contains("power conflict zone") {
        return Some("Powerplay conflict zone".into());
    }
    if n.contains("warzone_tg") || n.contains("ax conflict zone") {
        return Some("AX conflict zone".into());
    }
    if n.contains("warzone") || n.contains("conflict zone") {
        let intensity = if n.contains("high") { " (high)" } else if n.contains("med") { " (medium)" } else if n.contains("low") { " (low)" } else { "" };
        return Some(format!("Conflict zone{intensity}"));
    }
    if n.contains("resource extraction") || n.contains("scenario14_") || n.contains("scenario77_") || n.contains("scenario78_") || n.contains("scenario79_") {
        let grade = if n.contains("hazardous") || n.contains("scenario79_") {
            " (hazardous)"
        } else if n.contains("[high]") || n.contains("scenario78_") {
            " (high)"
        } else if n.contains("[low]") || n.contains("scenario77_") {
            " (low)"
        } else {
            ""
        };
        return Some(format!("Extraction site{grade}"));
    }
    if n.contains("compromised") || n.contains("scenario80_") {
        return Some("Compromised nav beacon".into());
    }
    if n.contains("nav beacon") || n.contains("scenario42_") {
        return Some("Nav beacon".into());
    }
    None
}

/// Status.json's `LegalState`, in words.
fn legal_state_label(l: &str) -> String {
    match l {
        "IllegalCargo" => "Illegal cargo".into(),
        "PassengerWanted" => "Wanted passenger".into(),
        other => other.into(),
    }
}

fn legal_state_meaning(l: &str) -> &'static str {
    match l {
        "Wanted" => "You have a bounty in this system's jurisdiction: police and bounty hunters may attack you.",
        "Warrant" => "You have a bounty elsewhere, not here.",
        "Hostile" => "The local authorities are hostile to you.",
        "Speeding" => "You're speeding near a station.",
        "IllegalCargo" => "You carry cargo that's illegal here: a scan means a fine.",
        "PassengerWanted" => "A passenger aboard is wanted here.",
        "Allied" => "The local authorities are allied with you.",
        _ => "",
    }
}

// ---------------------------------------------------------------------------------------------
// How to fight legally: the game's rules as of version 4.4 (November 2026), checked in docs/research/combat.md, with
// what the Law & Disorder update (game 4.5, 9 December 2026) is known to have changed. A rule its notes don't touch is
// kept as it was; one they contradict is rewritten or dropped.

/// One topic of the guide: its icon and heading, what it comes down to, and the points that matter.
struct Topic {
    icon: &'static str,
    title: &'static str,
    lead: &'static str,
    points: &'static [&'static str],
}

/// The short version, each point with its icon.
const SHORT: &[(&str, &str)] = &[
    (
        icon::CROSSHAIR,
        "You may destroy a ship when the game shows it as Wanted here (target it and let the scan finish), when it fights for the other side in a conflict zone you've joined, or when it's a Thargoid.",
    ),
    (
        icon::GAVEL,
        "Anything else is a crime: hitting a clean ship, a station or the police gets you a fine or a bounty, and destroying a clean ship is murder. Once the authorities confirm a crime, it adds notoriety to your ship.",
    ),
    (
        icon::LOCK,
        "Destroyed by the police or a bounty hunter, you're taken to a prison ship and must pay your crime debt in full. Criminal systems, the old anarchies, have law too now.",
    ),
];

const WHERE: &[Topic] = &[
    Topic {
        icon: icon::SWORD,
        title: "Conflict zones",
        lead: "Wars and civil wars are fought in them: Fights near you lists the nearest. Join a side, and the other side's ships are fair game.",
        points: &[
            "They show in your navigation panel while you're in supercruise within about 1,000 ls: Conflict Zone, at low, medium or high intensity. High intensity has the toughest ships, sometimes a capital ship.",
            "When you drop in, choose a side in the Comms panel. Don't fire before that: until you've joined, the ships there aren't legal targets.",
            "Once you've joined, nothing you destroy there adds notoriety. Keep off your own side's ships: they're allies, not targets.",
            "Each kill pays a combat bond from your side. Hand bonds in at a station your side controls, and before you risk the ship: bonds are lost with it.",
            "On foot: sign up at the Frontline Solutions desk in a port of that system (pick the settlement and the side, then ride the dropship), or land near the settlement and accept the prompt in the Comms panel.",
        ],
    },
    Topic {
        icon: icon::CROSSHAIR,
        title: "Wanted ships",
        lead: "Bounty hunting: pirates gather at resource extraction sites and nav beacons, and only ships Wanted here are legal targets.",
        points: &[
            "Extraction sites come as low, normal, high and hazardous; the higher, the more ships. System security helps, except at hazardous sites and compromised nav beacons.",
            "Target a ship and let the scan finish: shoot only when it says Wanted. The Kill Warrant Scanner is gone from the game; its price was refunded.",
            "A bounty voucher is yours when the ship is destroyed, scanned or not. Hand it in at any station's Administrative Contact, even where the faction that issued it isn't present.",
        ],
    },
    Topic {
        icon: icon::SKULL,
        title: "Criminal systems",
        lead: "Anarchy factions are criminal factions now, and they have law of their own: they issue bounties and send their own authority ships.",
        points: &[
            "Security has new levels: Un-Policed, and Low, Medium and High Criminal. How fast enforcers come, and in what ships, depends on the level.",
            "Fewer bounty hunters work in criminal systems.",
            "Criminal factions buy stolen goods openly on their market, and black markets now open at lawful stations too, depending on the system's security and the criminal factions near it.",
        ],
    },
    Topic {
        icon: icon::ALIEN,
        title: "Thargoids",
        lead: "Thargoids belong to no faction: each kill pays a combat bond.",
        points: &[
            "You need anti-xeno weapons and a ship built for it; ordinary weapons barely scratch them.",
            "The Thargoid war ended when the last Titan fell in December 3310 (2024). In 2025 Thargoids still held parts of the Pleiades, Witch Head, Coalsack and California nebulae.",
        ],
    },
    Topic {
        icon: icon::CROWN,
        title: "Powerplay",
        lead: "Pledged to a Power? Its rivals' ships earn you merits.",
        points: &[
            "Killing ships of another Power pays merits in acquisition, reinforcement and undermining systems.",
            "Crimes are recorded against the faction, the Power and the system you commit them against; a minor faction's bounty no longer makes you a criminal to the Power that controls the system, except in that system.",
            "Crimes between pledged commanders bring a Power bounty instead: no police come, only that Power's pledges can claim it, and it never sends you to a detention centre.",
            "Power conflict zones form in contested systems (Power Conflict Zone in the navigation panel): merits for every kill, and bonds cashed only at the Power's stronghold carrier.",
        ],
    },
    Topic {
        icon: icon::TARGET,
        title: "Combat missions",
        lead: "Massacre and assassination missions name your targets. Read the details before you accept.",
        points: &[
            "Pirate massacre targets are Wanted, so killing them is legal. Massacre missions from several factions against the same target faction all count each kill: the Missions page counts the stack.",
            "Some missions ask for illegal kills; the mission details usually say so, though not always. A clean target is murder, whoever asked for it.",
            "Massacre missions for a side in a war are done in that war's conflict zones.",
        ],
    },
    Topic {
        icon: icon::USERS_THREE,
        title: "Operations",
        lead: "Squad fights for up to four, started from your ship's panel while docked: Mercenary or Powerplay operations.",
        points: &[
            "Your bounties, fines and bonds are set aside before you go in, and nothing you do there adds notoriety.",
            "They pay credits, materials and Merc Coins, and in Powerplay mode merits for pledged commanders.",
        ],
    },
];

const FIRST: &[&str] = &[
    "Pick an active war in Fights near you and press Plot route; low intensity zones are the place to start.",
    "In the system, open the navigation panel in supercruise and drop into a Conflict Zone.",
    "Choose a side in the Comms panel as soon as you arrive. Before each kill, check the target's faction: only the other side.",
    "Cash your bonds at a station of your side before you take the ship back out. If your shields fail, leave: bonds go down with the ship.",
];

const TROUBLE: &[Topic] = &[
    Topic {
        icon: icon::GAVEL,
        title: "What makes you wanted",
        lead: "Crimes come in six tiers, from 0 (clean) to 5 (extreme). Commit one in a ship and an unconfirmed bounty is on you at once, and the system's security is called.",
        points: &[
            "Fines: illegal or stolen cargo, loitering at a station, hitting ships at speed near a station, abandoned missions, light hits on a clean ship (reckless weapons fire).",
            "Bounties: damaging or destroying clean ships or SRVs, killing people, trespassing, destroying property. Destroying a clean ship is murder.",
            "An unconfirmed bounty is confirmed by an authority's scan, by your ship's destruction or your death, inside a station's no-fire zone, or when Omnipol sees it. Get away unseen and it's cleared. The bounty shown is the total, unconfirmed ones included.",
        ],
    },
    Topic {
        icon: icon::SIREN,
        title: "Notoriety",
        lead: "Notoriety belongs to your ship now: each confirmed crime adds to it, the more the bigger its bounty, and your HUD shows it.",
        points: &[
            "It goes down over time in the game only with a squadron perk. Otherwise a Record Cleaner wipes it, for a price that grows with it.",
            "Record Cleaners are found only in some criminal systems of medium or high security, and in systems of security -2 or -3.",
        ],
    },
    Topic {
        icon: icon::LOCK,
        title: "Prison and paying your debt",
        lead: "Destroyed by the security or a bounty hunter, you're taken to a prison ship.",
        points: &[
            "Tier 1 and 2 crimes are paid at a station's Administrative Contact, or when you're scanned. Tier 3 means handing yourself in and going to prison. Only a Record Cleaner clears tier 4 and 5.",
            "You can pay your local debt only, or all your debt of a tier everywhere; paying a higher tier clears the lower ones too.",
            "There's no impound fee any more: once your crime debt is paid, you and your ship are released. Short of credits, you can take a loan of up to 10,000,000 Cr, sell stored ships, or start again in a Sidewinder.",
        ],
    },
    Topic {
        icon: icon::USERS,
        title: "Other players",
        lead: "Any crime against another commander brings a Pilots' Federation bounty, unless they've switched off reporting crimes against them, the system is uninhabited, or you're pledged to opposing Powers in a system a Power controls.",
        points: &[
            "Carrying one, a scan in an inhabited system may bring the Pilots' Federation's own response, the ATR. The police's elite force the ATR used to be is called Omnipol now.",
            "A player can switch off reporting crimes against them; switched back on, it takes 15 seconds to count.",
        ],
    },
];

/// Points as a list: a bullet in `DIM`, the text wrapping beside it.
fn bullets(ui: &mut Ui, points: &[&str]) {
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = space::S8;
        for p in points {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = space::S8;
                ui.label(role::SECONDARY.text("•"));
                ui.add(Label::new(role::SECONDARY.paragraph(*p)).wrap());
            });
        }
    });
}

/// A topic's card: its icon on a tile beside its heading, what it comes down to, then the points.
fn topic(ui: &mut Ui, t: &Topic) {
    widgets::card(ui, "", |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = space::S12;
            widgets::icon_tile(ui, t.icon, 36.0, pal::TEXT);
            ui.label(role::PANEL_TITLE.text(t.title));
        });
        ui.add_space(space::S12);
        ui.add(Label::new(role::BODY.paragraph(t.lead)).wrap());
        ui.add_space(space::S12);
        bullets(ui, t.points);
    });
}

const RULES_CHANGE: &str = "Frontier's Law & Disorder update (game 4.5, 9 December 2026) rewrote crime and punishment: crime tiers, \
     notoriety on the ship, prison ships, Record Cleaners, criminal factions with law of their own, and no more Interstellar Factors, \
     Kill Warrant Scanner or hot modules. This page says what its notes say; details they leave out are as they were before, and may \
     have changed too. Where the game's own Pilot's Handbook says otherwise, trust it.";

fn guide(ui: &mut Ui, gs: &GameState) {
    widgets::banner(ui, Tone::Warn, "The rules changed in December 2026.", RULES_CHANGE);
    widgets::page_gap(ui);
    widgets::card(ui, "The short version", |ui| {
        for (i, (glyph, text)) in SHORT.iter().enumerate() {
            if i > 0 {
                ui.add_space(space::S12);
                widgets::hairline(ui);
                ui.add_space(space::S12);
            }
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = space::S12;
                widgets::icon_tile(ui, glyph, 28.0, pal::TEXT);
                ui.vertical(|ui| {
                    ui.add_space(4.0);
                    ui.add(Label::new(role::BODY.paragraph(*text)).wrap());
                });
            });
        }
        if let Some(l) = gs.legal_state.as_deref() {
            widgets::divider(ui);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = space::S8;
                ui.label(role::SECONDARY.text("Your status where you are:"));
                widgets::status_dot(ui, if l == "Clean" { pal::GOOD } else { pal::BAD }, &legal_state_label(l));
                let meaning = if l == "Clean" { "not wanted here." } else { legal_state_meaning(l) };
                ui.label(role::SECONDARY.text(meaning));
            });
        }
        widgets::block_gap(ui);
        widgets::explain(
            ui,
            "combat-guide-sources",
            "How sure this guide is",
            "As the game worked in November 2026, with what the Law & Disorder update's notes (December 2026) say it changed. Frontier doesn't document every detail: how long a war stays pending, and exactly which stations take a side's bonds, vary between reports, so the advice on this page takes the safe side.",
        );
    });

    widgets::section(ui, "Where you can fight");
    widgets::masonry(ui, 2, 400.0, WHERE, topic);

    widgets::section(ui, "Your first conflict zone");
    cards(ui, 4, 220.0, |c| {
        for (i, step) in FIRST.iter().enumerate() {
            c.add(|ui| {
                widgets::card(ui, "", |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = space::S8;
                        widgets::icon_tile(ui, &(i + 1).to_string(), 28.0, pal::TEXT);
                        ui.label(role::LABEL.text(format!("Step {} of {}", i + 1, FIRST.len())));
                    });
                    ui.add_space(space::S12);
                    ui.add(Label::new(role::BODY.paragraph(*step)).wrap());
                });
            });
        }
    });

    widgets::section(ui, "Staying out of trouble");
    widgets::masonry(ui, 2, 400.0, TROUBLE, topic);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn combat_sites_from_signal_names() {
        // By symbol; the English name beside it says the same.
        let site = |symbol: &str, name: &str, kind: &str| combat_site(symbol, name, Some(kind));
        assert_eq!(site("$Warzone_PointRace_High:#index=2;", "Conflict Zone [High Intensity]", "Combat").as_deref(), Some("Conflict zone (high)"));
        assert_eq!(site("$Warzone_PointRace_Med:#index=1;", "Conflict Zone [Medium Intensity]", "Combat").as_deref(), Some("Conflict zone (medium)"));
        assert_eq!(site("$Warzone_PointRace_Low:#index=1;", "", "Combat").as_deref(), Some("Conflict zone (low)"));
        assert_eq!(site("$Warzone_Powerplay_Med:#index=1;", "Power Conflict Zone [Medium Intensity]", "Combat").as_deref(), Some("Powerplay conflict zone"));
        assert_eq!(site("$MULTIPLAYER_SCENARIO14_TITLE;", "Resource Extraction Site", "ResourceExtraction").as_deref(), Some("Extraction site"));
        assert_eq!(site("$MULTIPLAYER_SCENARIO78_TITLE;", "Resource Extraction Site [High]", "ResourceExtraction").as_deref(), Some("Extraction site (high)"));
        assert_eq!(site("$MULTIPLAYER_SCENARIO77_TITLE;", "", "ResourceExtraction").as_deref(), Some("Extraction site (low)"));
        assert_eq!(site("$MULTIPLAYER_SCENARIO42_TITLE;", "Nav Beacon", "NavBeacon").as_deref(), Some("Nav beacon"));
        assert_eq!(site("$MULTIPLAYER_SCENARIO80_TITLE;", "Compromised Nav Beacon", "NavBeacon").as_deref(), Some("Compromised nav beacon"));
        // A symbol not known here: the English name, then the type.
        assert_eq!(site("$New_Site;", "Conflict Zone [High Intensity]", "Combat").as_deref(), Some("Conflict zone (high)"));
        assert_eq!(site("", "Power Conflict Zone [Medium Intensity]", "Combat").as_deref(), Some("Powerplay conflict zone"));
        assert_eq!(site("$New_Site;", "Konfliktzone [Hohe Intensität]", "Combat").as_deref(), Some("Conflict zone"), "another language");
        assert_eq!(site("", "Resource Extraction Site [Hazardous]", "ResourceExtraction").as_deref(), Some("Extraction site (hazardous)"));
        assert_eq!(site("", "Nav Beacon", "NavBeacon").as_deref(), Some("Nav beacon"));
        assert_eq!(site("Leesti's History", "Leesti's History", "TouristBeacon"), None);
        assert_eq!(site("TCG BARBAROS KFK-L3V", "TCG BARBAROS KFK-L3V", "FleetCarrier"), None);
    }

    /// The combat sites logged since arriving in a system, from the game's journal lines for its signals: each one's
    /// symbol, the name the game shows for it, and its type.
    fn logged_here(signals: &[(&str, &str, &str)]) -> Vec<String> {
        use nexus_journal::{Event, EventCtx, raw::scan_line};
        let mut lines = vec![
            r#"{ "timestamp":"2026-11-01T10:00:00Z", "event":"Fileheader", "part":1, "language":"English/UK", "Odyssey":true, "gameversion":"4.4.1.1", "build":"r1 " }"#.to_string(),
            r#"{ "timestamp":"2026-11-01T10:00:00Z", "event":"Commander", "FID":"F1", "Name":"Tester" }"#.to_string(),
            r#"{ "timestamp":"2026-11-01T10:00:01Z", "event":"LoadGame", "FID":"F1", "Commander":"Tester", "Ship":"Anaconda", "ShipID":1, "GameMode":"Solo", "Credits":1000, "Loan":0 }"#.to_string(),
            r#"{ "timestamp":"2026-11-01T10:00:02Z", "event":"FSDJump", "StarSystem":"Alpha", "SystemAddress":1001, "StarPos":[0.0,0.0,0.0], "Population":1000, "JumpDist":10.0 }"#.to_string(),
        ];
        lines.extend(signals.iter().map(|(symbol, shown, kind)| {
            format!(r#"{{ "timestamp":"2026-11-01T10:00:03Z", "event":"FSSSignalDiscovered", "SystemAddress":1001, "SignalName":"{symbol}", "SignalName_Localised":"{shown}", "SignalType":"{kind}" }}"#)
        }));
        let mut m = nexus_model::Model::default();
        let mut quiet = nexus_model::Alerts::disabled();
        for line in &lines {
            let (ts, name) = scan_line(line).expect("line");
            let ev = Event::parse(name, line).expect("event");
            m.apply(&EventCtx { ts, name, line, live: false }, &ev, &mut quiet);
        }
        combat_signals(m.active().expect("commander"))
    }

    /// A conflict zone's intensity, an extraction site's grade and a compromised nav beacon come from the signal's
    /// symbol, which is the same in every game language: in another language the name shown says nothing readable.
    #[test]
    fn combat_sites_here_in_any_language() {
        let sites = |names: [&str; 5]| {
            logged_here(&[
                ("$Warzone_PointRace_High:#index=1;", names[0], "Combat"),
                ("$MULTIPLAYER_SCENARIO79_TITLE;", names[1], "ResourceExtraction"),
                ("$MULTIPLAYER_SCENARIO77_TITLE;", names[2], "ResourceExtraction"),
                ("$MULTIPLAYER_SCENARIO80_TITLE;", names[3], "NavBeacon"),
                ("$MULTIPLAYER_SCENARIO42_TITLE;", names[4], "NavBeacon"),
            ])
        };
        let want = ["Conflict zone (high)", "Extraction site (hazardous)", "Extraction site (low)", "Compromised nav beacon", "Nav beacon"];
        let english = ["Conflict Zone [High Intensity]", "Resource Extraction Site [Hazardous]", "Resource Extraction Site [Low]", "Compromised Nav Beacon", "Nav Beacon"];
        assert_eq!(sites(english), want);
        // Another language, made up here.
        assert_eq!(sites(["Kampfgebiet XX [3]", "Abbaugebiet XX [4]", "Abbaugebiet XX [1]", "Leuchtfeuer XX [!]", "Leuchtfeuer XX"]), want);
    }
}
