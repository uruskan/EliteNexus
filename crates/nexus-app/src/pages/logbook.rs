//! The Logbook: what happened in the game (the Dashboard's Activity, in full), every journal event with its JSON, your
//! jumps, your docks and your credits in and out. Each tab has its filter in a card above what it scopes and a line
//! under it saying what the list shows (docs/DESIGN.md › Page anatomy). The page doesn't scroll: each list scrolls
//! inside its card, under filters that stay put.

use super::stats::{plural, signed_credits};
use crate::jobs::Slot;
use crate::theme::{corner, pal, role, space, Role, Weight};
use crate::widgets::{self, FeedRow, Figure, GAP};
use egui::{Align, Color32, Layout, Margin, Sense, Ui, Vec2};
use egui_extras::Column;
use egui_phosphor::regular as icon;
use nexus_data::names::group_digits;
use nexus_galaxy::StationKind;
use nexus_journal::time::LocalDays;
use nexus_journal::{JournalIndex, Timestamp};
use nexus_model::history::LedgerCategory;
use nexus_model::{FeedItem, GameState};
use parking_lot::RwLock;
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tab {
    #[default]
    Activity,
    Journal,
    Jumps,
    Docks,
    Ledger,
}

#[derive(Default)]
pub struct LogbookUi {
    pub tab: Tab,
    /// What Activity, Travel, Docking and the ledger are narrowed to: one text for the four, kept from tab to tab.
    pub filter: String,
    pub event: Option<u16>,
    pub selected: Option<usize>,
    pub detail: Option<(usize, String)>,
    pub search: String,
    /// The full-text search as it was run (the field may have changed since), and the entries it found.
    pub search_hits: Slot<(String, Vec<usize>)>,
    /// Opens the newest event once the journals are indexed (a screenshot of its JSON).
    open_newest: bool,
    /// Runs the search in the field once the journals are indexed (a screenshot of its results).
    search_now: bool,
}

impl LogbookUi {
    /// The Logbook on a tab named for a screenshot run: `activity`, `journal` (Every event; `journal-open` with the
    /// newest event open, `journal-search:<words>` with a search for those words run), `travel`, `docking` or
    /// `ledger`. Any other name, or none, opens Activity.
    pub fn new(tab: Option<&str>) -> LogbookUi {
        let (name, words) = match tab.and_then(|t| t.split_once(':')) {
            Some((name, words)) => (Some(name), Some(words)),
            None => (tab, None),
        };
        let open = match name {
            Some("journal" | "journal-open" | "journal-search") => Tab::Journal,
            Some("travel") => Tab::Jumps,
            Some("docking") => Tab::Docks,
            Some("ledger") => Tab::Ledger,
            _ => Tab::Activity,
        };
        let search = if name == Some("journal-search") { words.unwrap_or_default().to_string() } else { String::new() };
        LogbookUi { tab: open, open_newest: name == Some("journal-open"), search_now: !search.is_empty(), search, ..Default::default() }
    }
}

/// A table's heading row, and its rows of one line.
const HEAD: f32 = 36.0;
const ROW: f32 = 40.0;
/// Rows with an icon tile beside their name, and rows of two lines (a station over its system).
const TILE_ROW: f32 = 44.0;
const TWO_LINES: f32 = 58.0;
/// A row's icon tile, as docs/DESIGN.md sizes it in a table.
const TILE: f32 = 28.0;
/// An icon-only copy button (`widgets::copy_icon`).
const COPY: f32 = 26.0;
/// When something happened, in mono: to the minute in most tables, to the second for journal events. Hack is about
/// 7.2 points a character at 12 pt, so the When column fits either.
const WHEN: Role = role::MONO.with_color(pal::DIM);
const MINUTE: &str = "%d %b %Y %H:%M";
const SECOND: &str = "%d %b %Y %H:%M:%S";
const MINUTE_W: f32 = 132.0;
const SECOND_W: f32 = 156.0;
/// A row's name: 14 pt Medium.
const NAME: Role = Role { weight: Weight::Medium, ..role::BODY };
/// Every event shows the list and the event open side by side from this wide (the event at least 400 wide, the list
/// its When and Event columns); under it, one above the other.
const SIDE_BY_SIDE: f32 = 760.0;

pub fn show(ui: &mut Ui, gs: &GameState, st: &mut LogbookUi, index: &Arc<RwLock<JournalIndex>>) {
    st.search_hits.tick();
    if let Some(t) = widgets::tabs(ui, st.tab, &[(Tab::Activity, "Activity"), (Tab::Journal, "Every event"), (Tab::Jumps, "Travel"), (Tab::Docks, "Docking"), (Tab::Ledger, "Credits ledger")]) {
        st.tab = t;
    }
    ui.add_space(GAP);
    match st.tab {
        Tab::Activity => activity(ui, gs, st),
        Tab::Journal => journal(ui, st, index),
        Tab::Jumps => travel(ui, gs, st),
        Tab::Docks => docking(ui, gs, st),
        Tab::Ledger => ledger(ui, gs, st),
    }
}

// ---------------------------------------------------------------------------------------------
// What the tabs share

/// A tab's one filter: a search field under its label in a card, narrowing the list as you type.
fn find(ui: &mut Ui, filter: &mut String, label: &str, tip: &str, hint: &str) {
    widgets::filter_card(ui, |f| {
        f.field(label, tip, |ui| widgets::search_field(ui, filter, hint, 300.0));
    });
}

/// Under the filters: what the list shows at the left and how many at the right, 16 above what follows.
fn results(ui: &mut Ui, what: &str, count: &str) {
    ui.add_space(space::S12 - ui.spacing().item_spacing.y);
    widgets::results_line(ui, what, count);
    ui.add_space(GAP - ui.spacing().item_spacing.y);
}

/// What a filter looks for, in lower case; an empty one finds everything.
struct Needle(String);

impl Needle {
    fn new(text: &str) -> Needle {
        Needle(text.trim().to_lowercase())
    }

    fn finds(&self, text: &str) -> bool {
        self.0.is_empty() || text.to_lowercase().contains(&self.0)
    }
}

/// The filter found nothing: says what it looked for.
fn nothing_matches(ui: &mut Ui, hint: &str) {
    widgets::empty(ui, icon::MAGNIFYING_GLASS, "Nothing matches", hint);
}

/// "3 Mar 2023": how far back a list goes.
fn date(ts: Timestamp) -> String {
    ts.to_local_string("%-d %b %Y")
}

/// `text` in quotation marks, trimmed.
fn quoted(text: &str) -> String {
    format!("\u{201c}{}\u{201d}", text.trim())
}

/// A table that fills the card it's in, down to the bottom of the page, and scrolls inside it.
fn list_card(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    widgets::card(ui, "", add);
}

/// A name in a table's cell on one line: its icon on a tile (`tip` over it says what kind of row it is), the name in
/// Medium, cut short where the column is narrow, and its copy button after it, always in view.
fn name_cell(ui: &mut Ui, glyph: &str, tip: &str, name: &str) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = space::S4;
        let tile = widgets::icon_tile(ui, glyph, TILE, pal::TEXT);
        if !tip.is_empty() {
            tile.on_hover_text(tip);
        }
        ui.add_space(6.0);
        let room = (ui.available_width() - COPY - space::S4).max(24.0);
        ui.allocate_ui(Vec2::new(room, TILE), |ui| ui.add(egui::Label::new(NAME.text(name)).truncate()));
        widgets::copy_icon(ui, name);
    });
}

/// A station in a table's cell: its icon on a tile, its name in Medium over its system in `DIM`, the system with its
/// copy button. Both are cut short where the column is narrow.
fn station_cell(ui: &mut Ui, glyph: &str, station: &str, system: &str) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = space::S4;
        widgets::icon_tile(ui, glyph, TILE, pal::TEXT);
        ui.add_space(6.0);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.add(egui::Label::new(NAME.text(station)).truncate());
            if !system.is_empty() {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    let room = (ui.available_width() - COPY - 2.0).max(24.0);
                    ui.allocate_ui(Vec2::new(room, COPY), |ui| ui.add(egui::Label::new(role::SECONDARY.text(system)).truncate()));
                    widgets::copy_icon(ui, system);
                });
            }
        });
    });
}

/// A dash in `DIM` in a column of numbers, for a row that has none; `why` on hover.
fn no_number(ui: &mut Ui, why: &str) {
    widgets::td_num(ui, role::BODY.with_color(pal::DIM).text("\u{2014}")).on_hover_text(why);
}

// ---------------------------------------------------------------------------------------------
// Activity

/// The activity feed in full: the Dashboard's rows, newest first, under the name of their day.
fn activity(ui: &mut Ui, gs: &GameState, st: &mut LogbookUi) {
    let Some(oldest) = gs.feed.front() else {
        widgets::empty(ui, icon::PULSE, "Nothing yet", "What happens in the game shows here as you play, and from your journals once Elite Nexus has read them.");
        return;
    };
    find(ui, &mut st.filter, "Find", "Matches a line's words (a system, a station, a ship, what happened) and the journal event behind it (FSDJump, Docked, MarketSell…)", "A system, a station, what happened");
    let needle = Needle::new(&st.filter);
    let rows: Vec<&FeedItem> = gs.feed.iter().rev().filter(|x| needle.finds(&x.text) || needle.finds(&x.event)).collect();
    let what = format!(
        "What happened in the game, newest first, as the Dashboard's Activity tells it: its latest {}, back to {}. Every event has the whole of your journals.",
        plural(gs.feed.len(), "line", "lines"),
        date(oldest.ts)
    );
    results(ui, &what, &plural(rows.len(), "line", "lines"));
    if rows.is_empty() {
        nothing_matches(ui, &format!("No line of the Activity has {}. Every event searches the whole of your journals.", quoted(&st.filter)));
        return;
    }
    list_card(ui, |ui| {
        let height = ui.available_height();
        widgets::capped_list(ui, "logbook-activity", height, |ui| {
            // Each row is at least 52 high with its hairline on top: no space between them.
            ui.spacing_mut().item_spacing.y = 0.0;
            let now = Timestamp::now();
            let mut days = LocalDays::default();
            let today = days.day(now);
            let year = now.to_local_string("%Y");
            let mut last = None;
            for f in rows {
                let day = days.day(f.ts);
                if last != Some(day) {
                    if last.is_some() {
                        ui.add_space(space::S12);
                    }
                    let name = match today - day {
                        0 => "Today".to_string(),
                        1 => "Yesterday".to_string(),
                        _ if LocalDays::label(day, "%Y") == year => LocalDays::label(day, "%A %-d %B"),
                        _ => LocalDays::label(day, "%A %-d %B %Y"),
                    };
                    ui.label(role::LABEL.text(name));
                    ui.add_space(space::S8);
                }
                last = Some(day);
                feed_row(ui, f);
            }
        });
    });
}

/// One line of the feed as the Dashboard draws it; a hover over the time gives the whole date and the journal event.
fn feed_row(ui: &mut Ui, f: &FeedItem) {
    let time = f.ts.to_local_string("%H:%M");
    let tip = format!("{}, from the journal's {} event", f.ts.to_local_string("%A %-d %B %Y, %H:%M:%S"), f.event);
    let (glyph, ink) = event_icon(&f.event);
    let row = match f.around_system() {
        Some((before, system, after)) => FeedRow::new(&time, glyph, before).system(system).meta(after),
        None => FeedRow::new(&time, glyph, &f.text),
    };
    row.time_tip(&tip).ink(ink).show(ui);
}

/// An event's icon in the feed, and its colour: `TEXT`, or one that means something. The Dashboard's own
/// (`dashboard::event_icon`), so a line looks the same on both pages.
fn event_icon(event: &str) -> (&'static str, Color32) {
    let glyph = match event {
        "LoadGame" | "Shutdown" => icon::POWER,
        "Promotion" => icon::MEDAL,
        "Location" => icon::MAP_PIN,
        "FSDJump" => icon::NAVIGATION_ARROW,
        "CarrierJump" | "CarrierJumpRequest" => icon::ANCHOR,
        "Docked" => icon::ANCHOR,
        "Undocked" => icon::ARROW_UP_RIGHT,
        "DockingGranted" => icon::CHECK_CIRCLE,
        "DockingDenied" => icon::PROHIBIT,
        "Died" => icon::SKULL,
        "Interdicted" => icon::WARNING,
        "FSSDiscoveryScan" => icon::BROADCAST,
        "FSSAllBodiesFound" => icon::CHECK_CIRCLE,
        "SAAScanComplete" => icon::GLOBE_HEMISPHERE_WEST,
        "CodexEntry" => icon::BOOK_OPEN,
        "SellOrganicData" | "SAASignalsFound" | "FSSBodySignals" => icon::PLANT,
        "ScanOrganic" => icon::DNA,
        "MultiSellExplorationData" | "SellExplorationData" => icon::MAP_TRIFOLD,
        "MarketSell" => icon::COINS,
        "EngineerCraft" => icon::WRENCH,
        "MissionAccepted" => icon::SCROLL,
        "MissionCompleted" => icon::CHECK,
        "MissionRedirected" => icon::ARROW_BEND_UP_RIGHT,
        "CarrierDecommission" => icon::TRASH,
        "CarrierCancelDecommission" => icon::ARROWS_CLOCKWISE,
        "ColonisationContribution" => icon::BUILDINGS,
        _ => icon::PULSE,
    };
    let ink = match event {
        "Died" | "CarrierDecommission" => pal::BAD_TEXT,
        "Interdicted" | "DockingDenied" => pal::WARN,
        _ => pal::TEXT,
    };
    (glyph, ink)
}

// ---------------------------------------------------------------------------------------------
// Every event

fn journal(ui: &mut Ui, st: &mut LogbookUi, index: &Arc<RwLock<JournalIndex>>) {
    let idx = index.read();
    if idx.is_empty() {
        widgets::empty(ui, icon::BOOK_OPEN, "No journals read yet", "Every event shows here once Elite Nexus has read your journal folder (Settings › Journal folder).");
        return;
    }
    if st.open_newest {
        st.open_newest = false;
        st.selected = Some(idx.len() - 1);
    }
    let mut go = std::mem::take(&mut st.search_now);
    widgets::filter_card(ui, |f| {
        f.field("Event", "Only events of one kind, by the journal's own name; beside each, how many your journals hold", |ui| {
            let current = st.event.map(|id| idx.name(id).to_string()).unwrap_or_else(|| "All events".into());
            egui::ComboBox::from_id_salt("evfilter").width(240.0).selected_text(current).show_ui(ui, |ui| {
                if ui.selectable_label(st.event.is_none(), format!("All events ({})", group_digits(idx.len() as i64))).clicked() {
                    st.event = None;
                    st.selected = None;
                }
                for (id, name, n) in idx.name_counts() {
                    if ui.selectable_label(st.event == Some(id), format!("{name} ({})", group_digits(i64::from(n)))).clicked() {
                        st.event = Some(id);
                        st.selected = None;
                    }
                }
            });
        });
        f.field(
            "Search every line",
            "Finds the words anywhere in an event's line, in every journal file: a system, a station, a commander, a material. Press Search or Enter; reading every file can take a moment.",
            |ui| {
                let resp = widgets::search_field(ui, &mut st.search, "A system, a station, a commander…", 380.0);
                go |= resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            },
        );
        f.action(|ui| {
            if st.search_hits.busy() {
                widgets::busy_button(ui, "Searching");
            } else if widgets::primary_button(ui, "Search").clicked() {
                go = true;
            }
        });
    });
    if go && !st.search_hits.busy() {
        st.selected = None;
        let needle = st.search.trim().to_ascii_lowercase();
        if needle.is_empty() {
            st.search_hits = Slot::default();
        } else {
            let shown = st.search.trim().to_string();
            let index = index.clone();
            st.search_hits.run(ui.ctx(), move || (shown, full_text_search(&index, &needle)));
        }
    }
    // Newest first: the search's hits while the field holds a search, all of them otherwise; then one kind of event.
    let hits = st.search_hits.last.as_ref().filter(|_| !st.search.trim().is_empty());
    let mut rows: Vec<usize> = match hits {
        Some((_, h)) => h.iter().rev().copied().collect(),
        None => (0..idx.len()).rev().collect(),
    };
    if let Some(id) = st.event {
        rows.retain(|&i| idx.entries[i].name == id);
    }
    let kind = st.event.map(|id| idx.name(id));
    let mut what = match (hits.map(|(s, _)| s.as_str()), kind) {
        (None, None) => format!(
            "Every event in your journals, newest first: {} from {} journal files, {} to {}.",
            plural(idx.len(), "event", "events"),
            group_digits(idx.files.len() as i64),
            date(Timestamp(idx.entries[0].ts)),
            date(Timestamp(idx.entries[idx.len() - 1].ts))
        ),
        (None, Some(k)) => format!("Your journals' {k} events, newest first."),
        (Some(s), None) => format!("Events whose journal line has {}, newest first.", quoted(s)),
        (Some(s), Some(k)) => format!("{k} events whose journal line has {}, newest first.", quoted(s)),
    };
    if !rows.is_empty() {
        what.push_str(" Click one for all it says, as the game wrote it.");
    }
    let count = match hits {
        Some(_) => widgets::results_count(rows.len(), st.search_hits.took),
        None => plural(rows.len(), "event", "events"),
    };
    results(ui, &what, &count);
    if rows.is_empty() {
        let s = hits.map(|(s, _)| quoted(s)).unwrap_or_default();
        nothing_matches(ui, &match kind {
            Some(k) => format!("No {k} event's line has {s}."),
            None => format!("No event's line has {s}."),
        });
        return;
    }
    let open = st.selected.filter(|&i| i < idx.len());
    let avail = ui.available_width();
    if avail >= SIDE_BY_SIDE {
        let detail_w = (avail * 0.42).clamp(400.0, 540.0);
        let list_w = avail - detail_w - GAP;
        let height = ui.available_height();
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = GAP;
            ui.allocate_ui_with_layout(Vec2::new(list_w, height), Layout::top_down(Align::Min), |ui| {
                ui.set_width(list_w);
                list_card(ui, |ui| events_table(ui, st, &idx, &rows));
            });
            ui.allocate_ui_with_layout(Vec2::new(detail_w, height), Layout::top_down(Align::Min), |ui| {
                ui.set_width(detail_w);
                event_detail(ui, st, &idx, open);
            });
        });
    } else if open.is_some() {
        // The list takes a little under half the height, the event open the rest; Close gives the list it all back.
        let list_h = (ui.available_height() * 0.42).max(180.0);
        ui.allocate_ui_with_layout(Vec2::new(avail, list_h), Layout::top_down(Align::Min), |ui| {
            list_card(ui, |ui| events_table(ui, st, &idx, &rows));
        });
        ui.add_space(GAP - ui.spacing().item_spacing.y);
        event_detail(ui, st, &idx, open);
    } else {
        list_card(ui, |ui| events_table(ui, st, &idx, &rows));
    }
}

/// The events listed, newest first; a click anywhere on a row opens it.
fn events_table(ui: &mut Ui, st: &mut LogbookUi, idx: &JournalIndex, rows: &[usize]) {
    // Words that could be selected would take the click from their row.
    ui.style_mut().interaction.selectable_labels = false;
    let wide = ui.available_width() >= 600.0;
    widgets::table(ui, if wide { "logbook-events/wide" } else { "logbook-events/narrow" }, |t| {
        let mut t = t.sense(Sense::click()).max_scroll_height(f32::INFINITY).column(Column::exact(SECOND_W)).column(widgets::flex_column(150.0));
        if wide {
            t = t.column(Column::exact(250.0).clip(true));
        }
        t.header(HEAD, |mut h| {
            h.col(|ui| widgets::th(ui, "When"));
            h.col(|ui| widgets::th(ui, "Event"));
            if wide {
                h.col(|ui| widgets::th(ui, "Journal file"));
            }
        })
        .body(|body| {
            body.rows(ROW, rows.len(), |mut row| {
                let i = rows[row.index()];
                let e = idx.entries[i];
                row.set_selected(st.selected == Some(i));
                row.col(|ui| {
                    ui.label(WHEN.text(Timestamp(e.ts).to_local_string(SECOND)));
                });
                row.col(|ui| {
                    ui.add(egui::Label::new(NAME.text(idx.name(e.name))).truncate());
                });
                if wide {
                    row.col(|ui| {
                        ui.add(egui::Label::new(role::SECONDARY.text(file_name(idx, e.file))).truncate());
                    });
                }
                if row.response().clicked() {
                    st.selected = Some(i);
                }
            });
        });
    });
}

/// The event open: its name with Copy JSON and Close beside it, when it happened and the file it's in, then its line as
/// the game wrote it, laid out as JSON in mono on a well, to read, select or copy whole.
fn event_detail(ui: &mut Ui, st: &mut LogbookUi, idx: &JournalIndex, open: Option<usize>) {
    let Some(i) = open else {
        widgets::card(ui, "", |ui| {
            widgets::empty(ui, icon::BRACKETS_CURLY, "No event open", "Click an event for all it says: every field the game wrote, as JSON.");
        });
        return;
    };
    if st.detail.as_ref().is_none_or(|(di, _)| *di != i) {
        let text = idx
            .read_line(&idx.entries[i])
            .map(|l| serde_json::from_str::<serde_json::Value>(&l).ok().and_then(|v| serde_json::to_string_pretty(&v).ok()).unwrap_or(l))
            .unwrap_or_else(|| "(could not read the journal file)".into());
        st.detail = Some((i, text));
    }
    let e = idx.entries[i];
    let name = idx.name(e.name);
    let text = st.detail.as_ref().map_or("", |(_, t)| t.as_str());
    let mut close = false;
    // When and where go under the title row rather than in the panel's note, which would wrap beside the buttons.
    widgets::panel(
        ui,
        name,
        "",
        |ui| {
            close = widgets::icon_button(ui, icon::X, "Close").clicked();
            if widgets::button(ui, "Copy JSON").clicked() {
                ui.ctx().copy_text(text.to_owned());
                widgets::toast(ui.ctx(), format!("Copied the {name} event's JSON"));
            }
        },
        |ui| {
            ui.scope(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(role::SECONDARY.text(Timestamp(e.ts).to_local_string("%A %-d %B %Y, %H:%M:%S")));
                ui.add(egui::Label::new(role::SECONDARY.text(file_name(idx, e.file))).truncate());
            });
            ui.add_space(space::S12 - ui.spacing().item_spacing.y);
            egui::Frame::new().fill(pal::FIELD).corner_radius(corner::CONTROL).inner_margin(Margin::same(space::S12 as i8)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                let height = ui.available_height();
                widgets::capped_list(ui, ("logbook-json", i), height, |ui| {
                    ui.add(egui::Label::new(role::MONO.paragraph(text)).wrap());
                });
            });
        },
    );
    if close {
        st.selected = None;
    }
}

/// The name of the journal file an event is in.
fn file_name(idx: &JournalIndex, file: u32) -> String {
    idx.files.get(file as usize).and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Scans every journal file for `needle` (lower-case) and returns matching entry indices.
fn full_text_search(index: &Arc<RwLock<JournalIndex>>, needle: &str) -> Vec<usize> {
    let (files, entries) = {
        let idx = index.read();
        (idx.files.clone(), idx.entries.clone())
    };
    let mut by_pos: rustc_hash::FxHashMap<(u32, u32), usize> = Default::default();
    for (i, e) in entries.iter().enumerate() {
        by_pos.insert((e.file, e.offset), i);
    }
    let mut hits = Vec::new();
    for (fi, path) in files.iter().enumerate() {
        let Ok(bytes) = std::fs::read(path) else { continue };
        let text = String::from_utf8_lossy(&bytes);
        let mut pos = 0usize;
        for line in text.split_inclusive('\n') {
            if line.to_ascii_lowercase().contains(needle)
                && let Some(&i) = by_pos.get(&(fi as u32, pos as u32)) {
                    hits.push(i);
                }
            pos += line.len();
        }
    }
    hits.sort_unstable();
    hits
}

// ---------------------------------------------------------------------------------------------
// Travel

fn travel(ui: &mut Ui, gs: &GameState, st: &mut LogbookUi) {
    let h = &gs.history;
    let Some(first) = h.jumps.first() else {
        widgets::empty(ui, icon::NAVIGATION_ARROW, "No jumps yet", "Each jump shows here as you make it, and those in your journals once Elite Nexus has read them.");
        return;
    };
    // Your travel in all: the whole of your journals, whatever the filter, so it sits above it.
    let carrier = h.jumps.iter().filter(|j| j.carrier).count();
    let jumps = group_digits(h.jumps.len() as i64);
    let jumps_tip = if carrier > 0 {
        format!("{} in your ship, {} on a fleet carrier while you were docked on it", group_digits((h.jumps.len() - carrier) as i64), group_digits(carrier as i64))
    } else {
        String::new()
    };
    let distance = format!("{} ly", group_digits(h.total_distance_ly.round() as i64));
    let visited = group_digits(h.visited.len() as i64);
    let far = h.visited.values().filter_map(|v| v.pos.map(|p| (v, nexus_model::location::distance(p, [0.0, 0.0, 0.0])))).max_by(|a, b| a.1.total_cmp(&b.1));
    let (far_value, far_label) = far.map_or_else(Default::default, |(v, d)| (format!("{} ly", group_digits(d.round() as i64)), format!("Farthest from Sol: {}", v.name)));
    widgets::card(ui, "", |ui| {
        let mut figures = vec![
            Figure::new(&jumps, "Jumps").tip(&jumps_tip),
            Figure::new(&distance, "Distance").tip("Your ship's jumps added up: the journal gives no distance for a carrier's"),
            Figure::new(&visited, "Systems visited"),
        ];
        if far.is_some() {
            figures.push(Figure::new(&far_value, &far_label));
        }
        widgets::figure_row(ui, &figures);
    });
    ui.add_space(GAP - ui.spacing().item_spacing.y);
    find(ui, &mut st.filter, "Find a system", "", "A system's name");
    let needle = Needle::new(&st.filter);
    let rows: Vec<_> = h.jumps.iter().rev().filter(|j| needle.finds(&j.system)).collect();
    let what = format!(
        "Every jump in your journals, newest first, back to {}: your ship's, with how far it went and the fuel it used, and a fleet carrier's while you were docked on it.",
        date(first.ts)
    );
    results(ui, &what, &plural(rows.len(), "jump", "jumps"));
    if rows.is_empty() {
        nothing_matches(ui, &format!("You haven't jumped to a system with {} in its name.", quoted(&st.filter)));
        return;
    }
    list_card(ui, |ui| {
        widgets::table(ui, "logbook-travel", |t| {
            t.max_scroll_height(f32::INFINITY)
                .column(Column::exact(MINUTE_W))
                .column(widgets::flex_column(220.0))
                .column(Column::exact(100.0))
                .column(Column::exact(100.0))
                .header(HEAD, |mut h| {
                    h.col(|ui| widgets::th(ui, "When"));
                    h.col(|ui| widgets::th(ui, "System"));
                    h.col(|ui| widgets::right(ui, |ui| widgets::th(ui, "Distance")));
                    h.col(|ui| widgets::right(ui, |ui| widgets::th(ui, "Fuel used")));
                })
                .body(|body| {
                    const CARRIER: &str = "The journal gives no distance or fuel for a fleet carrier's jump";
                    body.rows(TILE_ROW, rows.len(), |mut row| {
                        let j = rows[row.index()];
                        row.col(|ui| {
                            ui.label(WHEN.text(j.ts.to_local_string(MINUTE)));
                        });
                        row.col(|ui| {
                            let (glyph, tip) = if j.carrier { (icon::ANCHOR, "A fleet carrier's jump, made while you were docked on it") } else { (icon::NAVIGATION_ARROW, "A jump in your ship") };
                            name_cell(ui, glyph, tip, &j.system);
                        });
                        row.col(|ui| {
                            if j.carrier {
                                no_number(ui, CARRIER);
                            } else {
                                widgets::td_num(ui, format!("{:.2} ly", j.dist));
                            }
                        });
                        row.col(|ui| {
                            if j.carrier {
                                no_number(ui, CARRIER);
                            } else {
                                widgets::td_num(ui, format!("{:.2} t", j.fuel_used));
                            }
                        });
                    });
                });
        });
    });
}

// ---------------------------------------------------------------------------------------------
// Docking

fn docking(ui: &mut Ui, gs: &GameState, st: &mut LogbookUi) {
    let docks = &gs.history.docks;
    let Some(first) = docks.first() else {
        widgets::empty(ui, icon::ANCHOR, "No docks yet", "Each time you dock shows here, and those in your journals once Elite Nexus has read them.");
        return;
    };
    find(ui, &mut st.filter, "Find a station or system", "", "A station or a system");
    let needle = Needle::new(&st.filter);
    let rows: Vec<_> = docks.iter().rev().filter(|d| needle.finds(&d.station) || needle.finds(&d.system)).collect();
    let what = format!("Every time you docked, newest first, back to {}: stations, outposts, settlements and fleet carriers.", date(first.ts));
    results(ui, &what, &plural(rows.len(), "dock", "docks"));
    if rows.is_empty() {
        nothing_matches(ui, &format!("You haven't docked at a station, or in a system, with {} in its name.", quoted(&st.filter)));
        return;
    }
    list_card(ui, |ui| {
        widgets::table(ui, "logbook-docking", |t| {
            t.max_scroll_height(f32::INFINITY)
                .column(Column::exact(MINUTE_W))
                .column(widgets::flex_column(240.0))
                .column(Column::exact(210.0).clip(true))
                .header(HEAD, |mut h| {
                    h.col(|ui| widgets::th(ui, "When"));
                    h.col(|ui| widgets::th(ui, "Station"));
                    h.col(|ui| widgets::th(ui, "Type"));
                })
                .body(|body| {
                    body.rows(TWO_LINES, rows.len(), |mut row| {
                        let d = rows[row.index()];
                        let kind = StationKind::parse(&d.station_type);
                        row.col(|ui| {
                            ui.label(WHEN.text(d.ts.to_local_string(MINUTE)));
                        });
                        row.col(|ui| station_cell(ui, station_glyph(kind), &d.station, &d.system));
                        row.col(|ui| {
                            let name = station_kind(kind, &d.station_type);
                            if name.is_empty() {
                                ui.label(role::SECONDARY.text("\u{2014}"));
                            } else {
                                ui.label(role::SECONDARY.with_color(pal::TEXT).text(name));
                            }
                        });
                    });
                });
        });
    });
}

/// A station's icon: an anchor for a fleet carrier, a planet for a port, outpost or settlement on the ground, the
/// storefront Market's tables give a station otherwise.
fn station_glyph(kind: Option<StationKind>) -> &'static str {
    match kind {
        Some(k) if k.is_carrier() => icon::ANCHOR,
        Some(k) if k.is_planetary() || k.is_settlement() => icon::PLANET,
        _ => icon::STOREFRONT,
    }
}

/// What a station is, in words: "Coriolis starport", "Fleet carrier"; a type the app doesn't know, split into words.
fn station_kind(kind: Option<StationKind>, raw: &str) -> String {
    match kind {
        Some(StationKind::Other) | None => {
            let mut out = String::with_capacity(raw.len() + 4);
            for (i, ch) in raw.chars().enumerate() {
                if i > 0 && ch.is_uppercase() {
                    out.push(' ');
                    out.extend(ch.to_lowercase());
                } else {
                    out.push(ch);
                }
            }
            out
        }
        Some(k) => super::stats::capital(&k.display().to_lowercase()),
    }
}

// ---------------------------------------------------------------------------------------------
// Credits ledger

fn ledger(ui: &mut Ui, gs: &GameState, st: &mut LogbookUi) {
    let ledger = &gs.history.ledger;
    let Some(first) = ledger.first() else {
        widgets::empty(ui, icon::COINS, "Nothing in or out yet", "Credits you earn and spend show here, and those in your journals once Elite Nexus has read them.");
        return;
    };
    find(ui, &mut st.filter, "Find an entry", "Matches what an entry was for and its category (Trade, Repairs, Missions…)", "What it was for, or its category");
    let needle = Needle::new(&st.filter);
    let rows: Vec<_> = ledger.iter().rev().filter(|e| needle.finds(&e.note) || needle.finds(e.category.label())).collect();
    // What the rows listed add up to; money moved to and from your carrier isn't earned or spent.
    let (mut earned, mut spent, mut moved) = (0i64, 0i64, 0i64);
    for e in &rows {
        match e.category {
            LedgerCategory::Transfer => moved = moved.saturating_add(e.amount.saturating_abs()),
            _ if e.amount > 0 => earned = earned.saturating_add(e.amount),
            _ => spent = spent.saturating_add(e.amount),
        }
    }
    let side = |v: i64, way: &str| if v == 0 { format!("nothing {way}") } else { format!("{} {way}", signed_credits(v)) };
    let mut what = format!(
        "Credits in and out as your journals record them, newest first, back to {}. Those listed come to {} and {}",
        date(first.ts),
        side(earned, "in"),
        side(spent, "out")
    );
    if moved > 0 {
        what.push_str(&format!(", besides {} moved between you and your carrier", widgets::short_credits(moved)));
    }
    what.push('.');
    results(ui, &what, &plural(rows.len(), "entry", "entries"));
    if rows.is_empty() {
        nothing_matches(ui, &format!("No entry's category or note has {}.", quoted(&st.filter)));
        return;
    }
    list_card(ui, |ui| {
        widgets::table(ui, "logbook-ledger", |t| {
            t.max_scroll_height(f32::INFINITY)
                .column(Column::exact(MINUTE_W))
                .column(Column::exact(150.0).clip(true))
                .column(widgets::flex_column(200.0))
                .column(Column::exact(130.0))
                .header(HEAD, |mut h| {
                    h.col(|ui| widgets::th(ui, "When"));
                    h.col(|ui| widgets::th(ui, "Category"));
                    h.col(|ui| widgets::th(ui, "Note"));
                    h.col(|ui| widgets::right(ui, |ui| widgets::th(ui, "Amount")));
                })
                .body(|body| {
                    body.rows(ROW, rows.len(), |mut row| {
                        let e = rows[row.index()];
                        row.col(|ui| {
                            ui.label(WHEN.text(e.ts.to_local_string(MINUTE)));
                        });
                        row.col(|ui| {
                            ui.add(egui::Label::new(role::BODY.text(e.category.label())).truncate());
                        });
                        row.col(|ui| {
                            ui.add(egui::Label::new(role::BODY.text(&e.note)).truncate());
                        });
                        row.col(|ui| {
                            let transfer = e.category == LedgerCategory::Transfer;
                            let ink = match e.amount.signum() {
                                _ if transfer => pal::TEXT,
                                1 => pal::GOOD,
                                -1 => pal::BAD_TEXT,
                                _ => pal::DIM,
                            };
                            let sign = if e.amount < 0 { "\u{2212}" } else if e.amount > 0 { "+" } else { "" };
                            let exact = format!("{sign}{} Cr", group_digits(e.amount.saturating_abs()));
                            let tip = if transfer { format!("{exact}, moved between you and your carrier: not earned or spent") } else { exact };
                            widgets::td_num(ui, role::BODY.with_color(ink).text(signed_credits(e.amount))).on_hover_text(tip);
                        });
                    });
                });
        });
    });
}
