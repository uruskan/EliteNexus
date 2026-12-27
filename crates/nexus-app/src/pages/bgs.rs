//! BGS contributions per system/faction and Powerplay merits (OD Elite Tracker style).

use crate::charts;
use crate::faction_watch::FactionWatch;
use crate::pages::bgs_faction;
use crate::theme::{pal, role, space};
use crate::widgets::{self, Figure, empty, short_credits};
use egui::{Color32, Label, Ui};
use egui_extras::Column;
use egui_phosphor::regular as icon;
use nexus_data::names::group_digits;
use nexus_journal::time::LocalDays;
use nexus_journal::Timestamp;
use nexus_model::bgs::{last_tick, BgsKind, FactionSummary, SystemSummary};
use nexus_model::GameState;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Period {
    #[default]
    SinceTick,
    Day,
    Week,
    All,
}

/// The page's tabs: the faction you follow across its systems, and what you did yourself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Tab {
    #[default]
    Faction,
    Work,
}

pub const TABS: [(Tab, &str); 2] = [(Tab::Faction, "Faction"), (Tab::Work, "Your work")];

/// The period the Faction tab compares over.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Span {
    /// From the tick before your last visit to this tab.
    #[default]
    Look,
    One,
    Three,
    Seven,
}

/// How the Faction tab shows the followed faction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum FactionView {
    /// The briefing: what changed in a sentence, the field of dots, a card per thing that needs the commander.
    #[default]
    Briefing,
    /// Its systems where they are in space.
    Map,
}

/// The BGS page's choices, kept in settings.json.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BgsPrefs {
    pub period: Period,
    /// The hour (UTC) of the commander's BGS tick, for "Since last tick" and the Faction tab's tick days.
    pub tick_hour_utc: u32,
    pub tab: Tab,
    /// The minor faction the Faction tab follows; its history is kept from the day it is set.
    pub faction: Option<String>,
    /// Factions whose rise shows on the Faction tab even in a single system.
    pub rivals: Vec<String>,
    pub span: Span,
    /// When the visit before this one began, and when this one did (Unix seconds; 0 = never): "Since you looked"
    /// compares with the first.
    pub looked: i64,
    pub looking: i64,
    /// The Faction tab as its briefing or as its map, and whether the map draws the rivals.
    pub view: FactionView,
    pub map_rivals: bool,
}

impl Default for BgsPrefs {
    fn default() -> Self {
        BgsPrefs { period: Period::SinceTick, tick_hour_utc: 13, tab: Tab::Faction, faction: None, rivals: Vec::new(), span: Span::Look, looked: 0, looking: 0, view: FactionView::Briefing, map_rivals: true }
    }
}

const COLUMNS: [BgsKind; 9] = [
    BgsKind::MissionInfluence,
    BgsKind::Bounty,
    BgsKind::CombatBond,
    BgsKind::Trade,
    BgsKind::Exploration,
    BgsKind::Exobiology,
    BgsKind::BlackMarket,
    BgsKind::MissionFailed,
    BgsKind::Murder,
];

/// `--tab merits-table` (a screenshot run): Merits by day as its table. `--tab faction` and its kin: the Faction tab
/// with a sample faction (see [`bgs_faction::open_tab`]).
pub fn open_tab(ctx: &egui::Context, name: Option<&str>, st: &mut BgsPrefs) {
    if name == Some("merits-table") {
        charts::set_table_view(ctx, "bgs-merits", true);
        st.tab = Tab::Work;
    }
    if name.is_some_and(|name| bgs_faction::open_tab(ctx, name)) {
        st.tab = Tab::Faction;
    }
}

/// Returns true when `st` changed (to be saved), and what the page asks the app to do.
pub fn show(
    ui: &mut Ui,
    gs: &GameState,
    st: &mut BgsPrefs,
    watch: &mut FactionWatch,
    spansh: &nexus_spansh::Spansh,
    rt: &tokio::runtime::Handle,
) -> (bool, Option<bgs_faction::Action>) {
    let before = st.clone();
    if let Some(tab) = widgets::page_tabs(ui, st.tab, &TABS) {
        st.tab = tab;
    }
    let action = match st.tab {
        Tab::Faction => bgs_faction::show(ui, gs, st, watch, spansh, rt),
        Tab::Work => {
            work(ui, gs, st);
            None
        }
    };
    (*st != before, action)
}

/// Your work: what you did for which faction, and your Powerplay merits.
fn work(ui: &mut Ui, gs: &GameState, st: &mut BgsPrefs) {
    let now = Timestamp::now();
    widgets::filter_card(ui, |f| {
        f.field("Period", "", |ui| {
            widgets::segmented(ui, &mut st.period, &[(Period::SinceTick, "Since last tick"), (Period::Day, "Last 24 h"), (Period::Week, "7 days"), (Period::All, "All time")]);
        });
        if st.period == Period::SinceTick {
            f.field("Tick at", "The hour (UTC) your group sees the BGS tick: Since last tick counts from it.", |ui| {
                widgets::whole_field(ui, &mut st.tick_hour_utc, 0..=23, widgets::Steps::By(1.0), ":00 UTC");
            });
        }
    });
    let since = match st.period {
        Period::SinceTick => last_tick(now, st.tick_hour_utc),
        Period::Day => Timestamp(now.0 - 86_400),
        Period::Week => Timestamp(now.0 - 7 * 86_400),
        Period::All => Timestamp::ZERO,
    };
    let first = gs.bgs.actions.iter().map(|a| a.ts).chain(gs.bgs.merits.iter().map(|m| m.ts)).min();
    let summary = gs.bgs.summary(since);
    let factions: usize = summary.iter().map(|s| s.factions.len()).sum();
    let count = match (summary.len(), factions) {
        (0, _) => String::new(),
        (s, f) => format!("{s} {}, {f} {}", if s == 1 { "system" } else { "systems" }, if f == 1 { "faction" } else { "factions" }),
    };
    widgets::page_gap(ui);
    widgets::results_line(ui, "bgs.counting", &format!("{}.", counting(st.period, since, first)), &count);
    widgets::page_gap(ui);

    powerplay(ui, gs, since);
    widgets::page_gap(ui);

    if summary.is_empty() {
        empty(ui, icon::SCALES, "No BGS activity in this period", "Missions, bounties, bonds, trade and data sales are attributed to the factions they affect, and Powerplay merits to the system you were in.");
        return;
    }
    for sys in &summary {
        system_card(ui, sys);
        widgets::page_gap(ui);
    }
}

/// One system: its name with its copy button, the merits you earned there, and what you did for its factions.
fn system_card(ui: &mut Ui, sys: &SystemSummary) {
    widgets::card(ui, "", |ui| {
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                merits_here(ui, sys.merits);
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    if sys.system.is_empty() {
                        ui.label(role::PANEL_TITLE.text("Unknown system"));
                    } else {
                        widgets::system_name(ui, &sys.system, role::PANEL_TITLE);
                    }
                });
            });
        });
        ui.add_space(space::S12);
        if sys.factions.is_empty() {
            ui.label(role::SECONDARY.text("No faction activity recorded here in this period."));
            return;
        }
        factions(ui, sys);
    });
}

/// A table's heading row and its rows.
const HEAD_H: f32 = 28.0;
const ROW_H: f32 = 30.0;
/// A column per kind of activity, and the least room for the faction's name beside them.
const KIND_W: f32 = 118.0;
const FACTION_MIN: f32 = 200.0;

/// A system's factions: a table with a column for each kind of activity the system saw in the period when they fit
/// the card, and when they don't, each faction's activity as tags that wrap beside its name (the table, with a column
/// for every kind, ran past a 1,000-pixel window).
fn factions(ui: &mut Ui, sys: &SystemSummary) {
    let kinds: Vec<BgsKind> = COLUMNS.into_iter().filter(|k| sys.factions.iter().any(|f| cell(f, *k).is_some())).collect();
    let gap = ui.spacing().item_spacing.x;
    // The longest faction's name whole beside the columns, or the tags.
    let names = sys.factions.iter().map(|f| ui.painter().layout_no_wrap(f.faction.clone(), role::BODY.font(), pal::TEXT).size().x).fold(FACTION_MIN, f32::max);
    let fits = names + kinds.len() as f32 * (KIND_W + gap) <= ui.available_width();
    if fits {
        widgets::table(ui, &format!("bgs-{}", sys.system), |t| {
            let mut t = t.vscroll(false).column(widgets::flex_column(names));
            for _ in &kinds {
                t = t.column(Column::exact(KIND_W));
            }
            t.header(HEAD_H, |mut h| {
                h.col(|ui| widgets::th(ui, "Faction"));
                for k in &kinds {
                    h.col(|ui| {
                        widgets::right(ui, |ui| widgets::th(ui, k.label()));
                    });
                }
            })
            .body(|mut body| {
                for f in &sys.factions {
                    body.row(ROW_H, |mut row| {
                        row.col(|ui| {
                            ui.add(Label::new(role::BODY.text(&f.faction)).truncate());
                        });
                        for k in &kinds {
                            row.col(|ui| {
                                match cell(f, *k) {
                                    Some((text, ink)) => widgets::td_num(ui, role::BODY.with_color(ink).text(text)),
                                    None => widgets::td_num(ui, role::BODY.with_color(pal::DIM).text("—")),
                                };
                            });
                        }
                    });
                }
            });
        });
        return;
    }
    // Narrow: the faction, and what you did for it as tags ("Bounties 614.4 k Cr").
    let tags: Vec<Vec<(String, Color32)>> =
        sys.factions.iter().map(|f| kinds.iter().filter_map(|k| cell(f, *k).map(|(text, ink)| (format!("{} {text}", k.label()), if ink == pal::GOOD { pal::GOOD } else { pal::BAD }))).collect()).collect();
    let ctx = ui.ctx().clone();
    let name_w = (ui.available_width() * 0.36).clamp(140.0, 240.0);
    widgets::table(ui, &format!("bgs-narrow-{}", sys.system), |t| {
        t.vscroll(false)
            .column(Column::exact(name_w))
            .column(widgets::flex_column(160.0))
            .header(HEAD_H, |mut h| {
                h.col(|ui| widgets::th(ui, "Faction"));
                h.col(|ui| widgets::th(ui, "What you did"));
            })
            .body(|body| {
                let width = body.widths().get(1).copied().unwrap_or(160.0);
                let heights: Vec<f32> = tags.iter().map(|t| (widgets::badge_wrap_height(&ctx, t.iter().map(|(s, _)| s.as_str()), width) + 2.0 * space::S8).max(ROW_H)).collect();
                body.heterogeneous_rows(heights.into_iter(), |mut row| {
                    let i = row.index();
                    row.col(|ui| {
                        ui.add(Label::new(role::BODY.text(&sys.factions[i].faction)).wrap());
                    });
                    row.col(|ui| {
                        widgets::badge_wrap(ui, tags[i].iter().map(|(s, c)| (s.as_str(), *c)));
                    });
                });
            });
    });
}

/// What a faction's entry for `k` says, in `GOOD` when it helped the faction, or `BAD_TEXT` when it hurt it; None when
/// it had none of that kind.
fn cell(f: &FactionSummary, k: BgsKind) -> Option<(String, Color32)> {
    let (_, amount, n) = f.kinds.iter().find(|(kind, _, _)| *kind == k)?;
    let text = match k {
        BgsKind::MissionInfluence => format!("{}{amount} ({n})", if *amount >= 0 { "+" } else { "" }),
        BgsKind::MissionFailed | BgsKind::Murder | BgsKind::Crime => n.to_string(),
        _ => short_credits(*amount),
    };
    let hurt = !k.positive() || (k == BgsKind::MissionInfluence && *amount < 0);
    Some((text, if hurt { pal::BAD_TEXT } else { pal::GOOD }))
}

/// What the period counts, under its buttons. "All time" has no start of its own (the Unix epoch it counts from read
/// "01 Jan 02:00"): it counts every journal, and `first` is the oldest activity in them.
fn counting(period: Period, since: Timestamp, first: Option<Timestamp>) -> String {
    match (period, first) {
        (Period::All, Some(first)) => format!("Counting all your journals (first activity {})", first.to_local_string("%d %b %Y")),
        (Period::All, None) => "Counting all your journals".into(),
        // Your own clock, with the UTC the tick hour is set in beside it.
        _ => format!("Counting from {} your time ({} UTC)", since.to_local_string("%d %b %H:%M"), since.to_chrono().format("%H:%M")),
    }
}

/// A system's merits, at the right of its card's title.
fn merits_here(ui: &mut Ui, merits: i64) {
    if merits == 0 {
        return;
    }
    widgets::badge(ui, &format!("{} {} merits", icon::CROWN, group_digits(merits)), pal::PURPLE)
        .on_hover_text("Powerplay merits the game awarded while you were in this system. The journal doesn't say which system an award counts for, so Elite Nexus places it where you were.");
}

/// The Powerplay card (the power, the merits this period as the view's figure, rank, all merits and time pledged),
/// beside Merits by day when there are merits on more than one award.
fn powerplay(ui: &mut Ui, gs: &GameState, since: Timestamp) {
    let Some(pp) = &gs.cmdr.powerplay else {
        widgets::card_tinted(ui, "Powerplay", pal::PURPLE, |ui| {
            ui.label(role::SECONDARY.text("Not pledged to a power."));
        });
        return;
    };
    let period = gs.bgs.merits_since(since);
    let card = |ui: &mut Ui| {
        widgets::card_tinted(ui, "Powerplay", pal::PURPLE, |ui| {
            ui.label(role::HEADING.with_color(pal::PURPLE).text(&pp.power));
            let (rank, total, pledged) = (pp.rank.to_string(), group_digits(pp.merits), widgets::duration(pp.time_pledged_secs));
            let (rank, total, pledged) = (Figure::new(&rank, "Rank"), Figure::new(&total, "Merits in all").color(pal::GOLD), Figure::new(&pledged, "Pledged"));
            if period == 0 {
                // None yet: no big zero, a grey one among the figures.
                widgets::block_gap(ui);
                widgets::figure_row(ui, &[Figure::new("0", "Merits in this period").zero(true), rank, total, pledged]);
            } else {
                widgets::block_gap(ui);
                widgets::hero_colored(ui, &format!("{} merits", group_digits(period)), pal::ACCENT, "Earned in this period", None);
                widgets::divider(ui);
                widgets::figure_row(ui, &[rank, total, pledged]);
            }
            if period != 0 {
                widgets::card_bottom(ui, |ui| {
                    widgets::block_gap(ui);
                    widgets::footnote(ui, "Each system below shows the merits you earned there. The journal doesn't say which system a merit award counts for, so it's placed in the system you were in when the game awarded it.");
                });
            }
        });
    };
    if gs.bgs.merits.len() < 2 {
        card(ui);
        return;
    }
    widgets::cards(ui, 2, 380.0, |c| {
        c.add(card);
        c.add(|ui| merits_by_day(ui, gs));
    });
}

/// The merits the game awarded each day, as columns from the first day with any to the last, or as its table.
fn merits_by_day(ui: &mut Ui, gs: &GameState) {
    // Days are the commander's calendar days (local time), for the columns, the axis and the tooltip alike.
    let mut calendar = LocalDays::default();
    let mut per_day: std::collections::BTreeMap<i64, i64> = Default::default();
    for m in &gs.bgs.merits {
        *per_day.entry(calendar.day(m.ts)).or_default() += m.gained;
    }
    let table = std::cell::Cell::new(false);
    widgets::panel(ui, "Merits by day", "The merits the game awarded you each day, from your journals", |ui| table.set(charts::table_view(ui, "bgs-merits")), |ui| {
        let height = widgets::card_fill(ui, 200.0, 0.0, 360.0);
        if table.get() {
            // Newest first, the days with any.
            let list: Vec<(&i64, &i64)> = per_day.iter().rev().collect();
            let row = |i: usize| vec![LocalDays::label(*list[i].0, "%d %b %Y"), group_digits(*list[i].1)];
            charts::table(ui, "bgs-merits", &["Day", "Merits"], list.len(), &row, height);
            return;
        }
        // Whole days from the first with merits to the last, so a day without any shows as one.
        let first = per_day.keys().next().copied().unwrap_or_default();
        let last = per_day.keys().next_back().copied().unwrap_or_default().max(first);
        let values: Vec<f64> = (first..=last).map(|d| per_day.get(&d).copied().unwrap_or_default() as f64).collect();
        let label = |i: usize| LocalDays::label(first + i as i64, "%d %b");
        let mark = |i: usize| group_digits(values[i].round() as i64);
        let tip = |i: usize| {
            let day = first + i as i64;
            let merits = per_day.get(&day).map_or_else(|| "no merits".to_string(), |m| format!("{} merits", group_digits(*m)));
            (LocalDays::label(day, "%d %b"), vec![merits])
        };
        let count = |v: f64| group_digits(v.round() as i64);
        let y = charts::Y { log: false, unit: 1.0, reach: None, label: &count };
        charts::columns(ui, "bgs-merits", &charts::Columns { name: "Merits by day", values: &values, label: &label, mark: &mark, tip: &tip, y, height, color: 4, pinned: None });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_time_counts_every_journal() {
        // "All time" counts from the Unix epoch, which in local time read "01 Jan 02:00" (or 31 Dec, west of UTC).
        let first = Timestamp::parse("2025-03-14T12:00:00Z").unwrap();
        let all = counting(Period::All, Timestamp::ZERO, Some(first));
        assert_eq!(all, format!("Counting all your journals (first activity {})", first.to_local_string("%d %b %Y")));
        assert!(all.ends_with("2025)"), "{all}");
        assert_eq!(counting(Period::All, Timestamp::ZERO, None), "Counting all your journals");
        // The other periods start at their own time.
        let tick = Timestamp::parse("2026-11-03T13:00:00Z").unwrap();
        assert_eq!(counting(Period::SinceTick, tick, Some(first)), format!("Counting from {} your time ({} UTC)", tick.to_local_string("%d %b %H:%M"), tick.to_chrono().format("%H:%M")));
    }
}
