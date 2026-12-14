//! The Logbook: what happened in the game (the Dashboard's Activity, in full), every journal event with its JSON, your
//! jumps, your docks and your credits in and out. Each tab has its filter in a card above what it scopes and a line
//! under it saying what the list shows (docs/DESIGN.md › Page anatomy). The page doesn't scroll: each list scrolls
//! inside its card, under filters that stay put.

use super::dashboard::event_icon;
use super::stats::plural;
use crate::widgets::signed_credits;
use crate::jobs::Slot;
use crate::theme::{corner, pal, role, space, Role, Weight};
use crate::widgets::{self, FeedRow, Figure, GAP};
use egui::{Align, Layout, Margin, Sense, Ui, Vec2};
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
    /// With two commanders or more, Every event lists the shown one's entries.
    mine: Option<Mine>,
    /// Every event's rows when a search, a kind of event or a commander narrows them, and what they were made for.
    rows: Option<(RowsKey, Vec<usize>)>,
    /// Cached Activity lines (day headings + feed indices), rebuilt only when the feed, filter or day changes.
    activity_cache: Option<ActivityCache>,
    /// Cached Travel summary and filtered jump indices, rebuilt only when events or filter change.
    travel_cache: Option<TravelCache>,
    /// Cached Docking filtered dock indices, rebuilt only when events or filter change.
    docking_cache: Option<DockingCache>,
    /// Cached Credits ledger totals and filtered entry indices, rebuilt only when events or filter change.
    ledger_cache: Option<LedgerCache>,
}

struct ActivityCache {
    cmdr: String,
    events: u64,
    feed_len: usize,
    newest_ts: i64,
    today: i64,
    needle: String,
    rows_count: usize,
    lines: Vec<ActivityLine>,
}

struct TravelCache {
    cmdr: String,
    events: u64,
    needle: String,
    carrier: usize,
    far: Option<(String, f64)>,
    /// Filtered indices into `gs.history.jumps`, newest first.
    indices: Vec<usize>,
}

struct DockingCache {
    cmdr: String,
    events: u64,
    needle: String,
    /// Filtered indices into `gs.history.docks`, newest first.
    indices: Vec<usize>,
}

struct LedgerCache {
    cmdr: String,
    events: u64,
    needle: String,
    earned: i64,
    spent: i64,
    moved: i64,
    /// Filtered indices into `gs.history.ledger`, newest first.
    indices: Vec<usize>,
}

impl LogbookUi {
    /// Another commander is shown: what was open or found was the one before's.
    pub fn forget_commander(&mut self) {
        self.selected = None;
        self.detail = None;
        self.search_hits = Slot::default();
        self.mine = None;
        self.activity_cache = None;
        self.travel_cache = None;
        self.docking_cache = None;
        self.ledger_cache = None;
    }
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

/// The page's tabs, drawn in its header bar (`widgets::page_tabs`).
pub const TABS: [(Tab, &str); 5] = [(Tab::Activity, "Activity"), (Tab::Journal, "Every event"), (Tab::Jumps, "Travel"), (Tab::Docks, "Docking"), (Tab::Ledger, "Credits ledger")];

/// `owner`: with two commanders or more in the journals, the key of the one shown, whose files Every event lists; None
/// lists every file.
pub fn show(ui: &mut Ui, gs: &GameState, st: &mut LogbookUi, index: &Arc<RwLock<JournalIndex>>, owner: Option<&str>) {
    st.search_hits.tick();
    if let Some(t) = widgets::page_tabs(ui, st.tab, &TABS) {
        st.tab = t;
    }
    // The tabs scroll their own tables, so the page keeps the gutter by hand: they end where the header bar ends.
    ui.scope(|ui| {
        ui.set_max_width((ui.available_width() - widgets::GUTTER).max(0.0));
        match st.tab {
            Tab::Activity => activity(ui, gs, st),
            Tab::Journal => journal(ui, st, index, owner),
            Tab::Jumps => travel(ui, gs, st),
            Tab::Docks => docking(ui, gs, st),
            Tab::Ledger => ledger(ui, gs, st),
        }
    });
}

// ---------------------------------------------------------------------------------------------
// What the tabs share

/// A tab's one filter: a search field under its label in a card, narrowing the list as you type.
fn find(ui: &mut Ui, filter: &mut String, label: &str, tip: &str, hint: &str) {
    widgets::filter_card(ui, |f| {
        f.field(label, tip, |ui| widgets::text_field(ui, filter, hint, 300.0));
    });
}

/// Under the filters: what the list shows at the left (`note`, which may be closed; `key` names it) and how far back it
/// goes (`fact`, which stays), how many at the right, 16 above what follows.
fn results(ui: &mut Ui, key: &str, note: &str, fact: &str, count: &str) {
    widgets::page_gap(ui);
    widgets::results_note(ui, key, note, fact, count);
    widgets::page_gap(ui);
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
    let now = Timestamp::now();
    let mut days = LocalDays::default();
    let today = days.day(now);
    let cmdr = gs.cmdr.key();
    let newest_ts = gs.feed.back().map_or(0, |f| f.ts.0);
    if st.activity_cache.as_ref().is_none_or(|c| c.events != gs.events_applied || c.feed_len != gs.feed.len() || c.newest_ts != newest_ts || c.today != today || c.needle != needle.0 || c.cmdr != cmdr) {
        let rows: Vec<usize> = (0..gs.feed.len()).rev().filter(|&i| needle.finds(&gs.feed[i].text) || needle.finds(&gs.feed[i].event)).collect();
        let rows_count = rows.len();
        let lines = activity_lines(&gs.feed, &rows, now, &mut days, today);
        st.activity_cache = Some(ActivityCache { cmdr, events: gs.events_applied, feed_len: gs.feed.len(), newest_ts, today, needle: needle.0, rows_count, lines });
    }
    let cache = st.activity_cache.as_ref().expect("activity cache set");
    let fact = format!("The latest {}, back to {}.", plural(gs.feed.len(), "line", "lines"), date(oldest.ts));
    let what = "What happened in the game, newest first, as the Dashboard's Activity tells it. Every event has the whole of your journals.";
    results(ui, "logbook.activity", what, &fact, &plural(cache.rows_count, "line", "lines"));
    if cache.rows_count == 0 {
        nothing_matches(ui, &format!("No line of the Activity has {}. Every event searches the whole of your journals.", quoted(&st.filter)));
        return;
    }
    list_card(ui, |ui| {
        let height = ui.available_height();
        // Only the lines in view are laid out: the feed keeps hundreds. Each row is at least 52 high with its hairline on
        // top: no space between them.
        let key = |l: &ActivityLine| match l {
            ActivityLine::Day { name, first } => egui::Id::new(("day", name, first)).value(),
            ActivityLine::Feed(idx) => {
                let f = &gs.feed[*idx];
                egui::Id::new((f.ts.0, &f.event, &f.text)).value()
            }
        };
        let guess = |l: &ActivityLine| match l {
            ActivityLine::Day { first, .. } => (if *first { 0.0 } else { space::S12 }) + role::LABEL.line + space::S8,
            ActivityLine::Feed(_) => 52.0,
        };
        widgets::capped_virtual_list(ui, "logbook-activity", height, &cache.lines, key, guess, |ui, _, line| match line {
            ActivityLine::Day { name, first } => {
                if !first {
                    ui.add_space(space::S12);
                }
                ui.label(role::LABEL.text(name.as_str()));
                ui.add_space(space::S8);
            }
            ActivityLine::Feed(idx) => {
                if let Some(f) = gs.feed.get(*idx) {
                    feed_row(ui, f);
                }
            }
        });
    });
}

/// A line of Logbook › Activity: the name of a day over its rows, or an index into `gs.feed`.
enum ActivityLine {
    /// "Today", "Monday 3 March"; the first is at the list's top, with no space over it.
    Day { name: String, first: bool },
    Feed(usize),
}

/// `rows` (indices into `feed`, newest first), with the name of each day over its rows.
fn activity_lines(feed: &std::collections::VecDeque<FeedItem>, rows: &[usize], now: Timestamp, days: &mut LocalDays, today: i64) -> Vec<ActivityLine> {
    let year = now.to_local_string("%Y");
    let mut lines = Vec::with_capacity(rows.len() + 16);
    let mut last = None;
    for &idx in rows {
        let f = &feed[idx];
        let day = days.day(f.ts);
        if last != Some(day) {
            let name = match today - day {
                0 => "Today".to_string(),
                1 => "Yesterday".to_string(),
                _ if LocalDays::label(day, "%Y") == year => LocalDays::label(day, "%A %-d %B"),
                _ => LocalDays::label(day, "%A %-d %B %Y"),
            };
            lines.push(ActivityLine::Day { name, first: last.is_none() });
            last = Some(day);
        }
        lines.push(ActivityLine::Feed(idx));
    }
    lines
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

// ---------------------------------------------------------------------------------------------
// Every event

fn journal(ui: &mut Ui, st: &mut LogbookUi, index: &Arc<RwLock<JournalIndex>>, owner: Option<&str>) {
    let idx = index.read();
    keep_mine(&mut st.mine, &idx, owner);
    let mine = st.mine.take();
    journal_rows(ui, st, index, &idx, owner.zip(mine.as_ref().map(|m| m.rows.as_slice())));
    st.mine = mine;
}

/// The shown commander's entries in the index, as Every event lists them.
struct Mine {
    owner: String,
    /// How many entries the index held, and its owners' revision, when `rows` was last brought up to date.
    seen: usize,
    rev: u64,
    rows: Vec<usize>,
}

/// Keeps `mine` the entries of `owner`'s files (None: no list), topped up as lines arrive and made again when a file
/// changes hands (a new journal's first lines go to the commander before until its Commander line).
fn keep_mine(mine: &mut Option<Mine>, idx: &JournalIndex, owner: Option<&str>) {
    let Some(o) = owner else {
        *mine = None;
        return;
    };
    match mine.as_mut() {
        Some(m) if m.owner == o && m.rev == idx.owners_rev && m.seen <= idx.len() => {
            m.rows.extend((m.seen..idx.len()).filter(|&i| idx.owner(idx.entries[i].file) == Some(o)));
            m.seen = idx.len();
        }
        _ => *mine = Some(Mine { owner: o.to_string(), seen: idx.len(), rev: idx.owners_rev, rows: idx.entries_of(o) }),
    }
}

/// Every event, of one commander's files (`mine`: their key and entries) or of all.
fn journal_rows(ui: &mut Ui, st: &mut LogbookUi, index: &Arc<RwLock<JournalIndex>>, idx: &JournalIndex, mine: Option<(&str, &[usize])>) {
    let total = mine.map_or(idx.len(), |(_, m)| m.len());
    if total == 0 {
        widgets::empty(ui, icon::BOOK_OPEN, "No journals read yet", "Every event shows here once Elite Nexus has read your journal folder (Settings › Journal folder).");
        return;
    }
    let first = mine.map_or(0, |(_, m)| m[0]);
    let last = mine.map_or(idx.len() - 1, |(_, m)| m[m.len() - 1]);
    if st.open_newest {
        st.open_newest = false;
        st.selected = Some(last);
    }
    let mut go = std::mem::take(&mut st.search_now);
    // The picker 200 and the field 300 wide (as the other tabs' search): in a 1000-point window the row still has room
    // for the closed results line's icon and count, so that line gives its row back.
    widgets::filter_card(ui, |f| {
        f.field("Event", "Only events of one kind, by the journal's own name; beside each, how many your journals hold", |ui| {
            let current = st.event.map(|id| idx.name(id).to_string()).unwrap_or_else(|| "All events".into());
            widgets::select(ui, "evfilter", &current, 200.0, |ui| {
                if ui.selectable_label(st.event.is_none(), format!("All events ({})", group_digits(total as i64))).clicked() {
                    st.event = None;
                    st.selected = None;
                }
                let counts = match mine {
                    Some((_, m)) => {
                        let mut n: rustc_hash::FxHashMap<u16, u32> = Default::default();
                        for &i in m {
                            *n.entry(idx.entries[i].name).or_default() += 1;
                        }
                        let mut v: Vec<(u16, &str, u32)> = n.into_iter().map(|(id, c)| (id, idx.name(id), c)).collect();
                        v.sort_by(|a, b| b.2.cmp(&a.2).then(a.1.cmp(b.1)));
                        v
                    }
                    None => idx.name_counts(),
                };
                for (id, name, n) in counts {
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
                let resp = widgets::text_field(ui, &mut st.search, "A system, a station, a commander…", 300.0);
                go |= resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            },
        );
        f.action(|ui| go |= widgets::search_action(ui, "Search", st.search_hits.busy().then_some("Searching")));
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
    // Unfiltered, rows map straight onto the index; a filtered list is made once and kept until it would change.
    let hits = st.search_hits.last.as_ref().filter(|_| !st.search.trim().is_empty());
    let mut cache = st.rows.take();
    let rows = match (hits, mine, st.event) {
        (None, None, None) => Rows::Newest(idx.len()),
        (None, Some((_, m)), None) => Rows::Rev(m),
        _ => {
            let key = RowsKey { len: idx.len(), rev: idx.owners_rev, owner: mine.map(|(o, _)| o.to_string()), event: st.event, hits: hits.map(|(s, h)| (s.clone(), h.len())) };
            if cache.as_ref().is_none_or(|(k, _)| *k != key) {
                cache = Some((key, filtered_rows(idx, hits.map(|(_, h)| h.as_slice()), mine, st.event)));
            }
            Rows::List(cache.as_ref().map_or(&[][..], |(_, r)| r.as_slice()))
        }
    };
    let kind = st.event.map(|id| idx.name(id));
    // How much the journals hold is a fact that stays when the explanation is closed.
    let files = files_of(idx, mine);
    let fact = match (hits, kind) {
        (None, None) => format!(
            "{} from {} journal files, {} to {}.",
            plural(total, "event", "events"),
            group_digits(files as i64),
            date(Timestamp(idx.entries[first].ts)),
            date(Timestamp(idx.entries[last].ts))
        ),
        _ => String::new(),
    };
    let mut what = match (hits.map(|(s, _)| s.as_str()), kind) {
        (None, None) => "Every event in your journals, newest first.".to_string(),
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
    results(ui, "logbook.journal", &what, &fact, &count);
    if rows.is_empty() {
        let s = hits.map(|(s, _)| quoted(s)).unwrap_or_default();
        nothing_matches(ui, &match kind {
            Some(k) => format!("No {k} event's line has {s}."),
            None => format!("No event's line has {s}."),
        });
        st.rows = cache;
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
                list_card(ui, |ui| events_table(ui, st, idx, rows));
            });
            ui.allocate_ui_with_layout(Vec2::new(detail_w, height), Layout::top_down(Align::Min), |ui| {
                ui.set_width(detail_w);
                event_detail(ui, st, idx, open);
            });
        });
    } else if open.is_some() {
        // The list takes a little under half the height, the event open the rest; Close gives the list it all back.
        let list_h = (ui.available_height() * 0.42).max(180.0);
        ui.allocate_ui_with_layout(Vec2::new(avail, list_h), Layout::top_down(Align::Min), |ui| {
            list_card(ui, |ui| events_table(ui, st, idx, rows));
        });
        widgets::page_gap(ui);
        event_detail(ui, st, idx, open);
    } else {
        list_card(ui, |ui| events_table(ui, st, idx, rows));
    }
    st.rows = cache;
}

/// Which list of rows a filtered Every event holds: it's made again only when one of these changes.
#[derive(Debug, Clone, PartialEq, Eq)]
struct RowsKey {
    len: usize,
    rev: u64,
    owner: Option<String>,
    event: Option<u16>,
    hits: Option<(String, usize)>,
}

/// The rows Every event lists, newest first, as positions in the index.
#[derive(Debug, Clone, Copy)]
enum Rows<'a> {
    /// Every entry of the index (this many).
    Newest(usize),
    /// These entries, oldest first in the slice.
    Rev(&'a [usize]),
    /// These entries, in the order listed.
    List(&'a [usize]),
}

impl Rows<'_> {
    fn len(&self) -> usize {
        match self {
            Rows::Newest(n) => *n,
            Rows::Rev(s) | Rows::List(s) => s.len(),
        }
    }

    fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The index entry shown in row `k`.
    fn get(&self, k: usize) -> usize {
        match self {
            Rows::Newest(n) => n - 1 - k,
            Rows::Rev(s) => s[s.len() - 1 - k],
            Rows::List(s) => s[k],
        }
    }
}

/// The entries a search (`hits`, oldest first), a commander (`mine`) and a kind of event leave, newest first.
fn filtered_rows(idx: &JournalIndex, hits: Option<&[usize]>, mine: Option<(&str, &[usize])>, event: Option<u16>) -> Vec<usize> {
    let mut rows: Vec<usize> = match (hits, mine) {
        (Some(h), None) => h.iter().rev().copied().collect(),
        (Some(h), Some((o, _))) => h.iter().rev().copied().filter(|&i| idx.entries.get(i).is_some_and(|e| idx.owner(e.file) == Some(o))).collect(),
        (None, None) => (0..idx.len()).rev().collect(),
        (None, Some((_, m))) => m.iter().rev().copied().collect(),
    };
    if let Some(id) = event {
        rows.retain(|&i| idx.entries.get(i).is_some_and(|e| e.name == id));
    }
    rows
}

/// How many journal files are the shown commander's (`mine`), or how many there are.
fn files_of(idx: &JournalIndex, mine: Option<(&str, &[usize])>) -> usize {
    match mine {
        Some((o, _)) => (0..idx.files.len()).filter(|&f| idx.owner(f as u32) == Some(o)).count(),
        None => idx.files.len(),
    }
}

/// The events listed, newest first; a click anywhere on a row opens it.
fn events_table(ui: &mut Ui, st: &mut LogbookUi, idx: &JournalIndex, rows: Rows) {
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
                let i = rows.get(row.index());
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
    let reset_scroll = st.detail.as_ref().is_none_or(|(di, _)| *di != i);
    if reset_scroll {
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
                widgets::capped_list_reset(ui, "logbook-json", height, reset_scroll, |ui| {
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
    let cmdr = gs.cmdr.key();
    let needle = Needle::new(&st.filter);
    if st.travel_cache.as_ref().is_none_or(|c| c.events != gs.events_applied || c.needle != needle.0 || c.cmdr != cmdr) {
        let carrier = h.jumps.iter().filter(|j| j.carrier).count();
        let far = h
            .visited
            .values()
            .filter_map(|v| v.pos.map(|p| (v, nexus_model::location::distance(p, [0.0, 0.0, 0.0]))))
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(v, d)| (v.name.clone(), d));
        let indices: Vec<usize> = (0..h.jumps.len()).rev().filter(|&i| needle.finds(&h.jumps[i].system)).collect();
        st.travel_cache = Some(TravelCache { cmdr, events: gs.events_applied, needle: needle.0, carrier, far, indices });
    }
    let cache = st.travel_cache.as_ref().expect("travel cache set");
    // Your travel in all: the whole of your journals, whatever the filter, so it sits above it.
    let carrier = cache.carrier;
    let jumps = group_digits(h.jumps.len() as i64);
    let jumps_tip = if carrier > 0 {
        format!("{} in your ship, {} on a fleet carrier while you were docked on it", group_digits((h.jumps.len() - carrier) as i64), group_digits(carrier as i64))
    } else {
        String::new()
    };
    let distance = format!("{} ly", group_digits(h.total_distance_ly.round() as i64));
    let visited = group_digits(h.visited.len() as i64);
    let (far_value, far_label) = cache.far.as_ref().map_or_else(Default::default, |(name, d)| (format!("{} ly", group_digits(d.round() as i64)), format!("Farthest from Sol: {name}")));
    widgets::card(ui, "", |ui| {
        let mut figures = vec![
            Figure::new(&jumps, "Jumps").tip(&jumps_tip),
            Figure::new(&distance, "Distance").tip("Your ship's jumps added up: the journal gives no distance for a carrier's"),
            Figure::new(&visited, "Systems visited"),
        ];
        if cache.far.is_some() {
            figures.push(Figure::new(&far_value, &far_label));
        }
        widgets::figure_row(ui, &figures);
    });
    widgets::page_gap(ui);
    find(ui, &mut st.filter, "Find a system", "", "A system's name");
    // Filter may have changed this frame: rebuild if so.
    let needle = Needle::new(&st.filter);
    if st.travel_cache.as_ref().is_none_or(|c| c.needle != needle.0) {
        let indices: Vec<usize> = (0..h.jumps.len()).rev().filter(|&i| needle.finds(&h.jumps[i].system)).collect();
        if let Some(c) = st.travel_cache.as_mut() {
            c.needle = needle.0;
            c.indices = indices;
        }
    }
    let cache = st.travel_cache.as_ref().expect("travel cache set");
    let what = "Every jump in your journals, newest first: your ship's, with how far it went and the fuel it used, and a fleet carrier's while you were docked on it.";
    results(ui, "logbook.travel", what, &format!("Back to {}.", date(first.ts)), &plural(cache.indices.len(), "jump", "jumps"));
    if cache.indices.is_empty() {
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
                    body.rows(TILE_ROW, cache.indices.len(), |mut row| {
                        let Some(j) = h.jumps.get(cache.indices[row.index()]) else { return };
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
    let cmdr = gs.cmdr.key();
    let needle = Needle::new(&st.filter);
    if st.docking_cache.as_ref().is_none_or(|c| c.events != gs.events_applied || c.needle != needle.0 || c.cmdr != cmdr) {
        let indices: Vec<usize> = (0..docks.len()).rev().filter(|&i| needle.finds(&docks[i].station) || needle.finds(&docks[i].system)).collect();
        st.docking_cache = Some(DockingCache { cmdr, events: gs.events_applied, needle: needle.0, indices });
    }
    let cache = st.docking_cache.as_ref().expect("docking cache set");
    let what = "Every time you docked, newest first: stations, outposts, settlements and fleet carriers.";
    results(ui, "logbook.docking", what, &format!("Back to {}.", date(first.ts)), &plural(cache.indices.len(), "dock", "docks"));
    if cache.indices.is_empty() {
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
                    body.rows(TWO_LINES, cache.indices.len(), |mut row| {
                        let Some(d) = docks.get(cache.indices[row.index()]) else { return };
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
    let cmdr = gs.cmdr.key();
    let needle = Needle::new(&st.filter);
    if st.ledger_cache.as_ref().is_none_or(|c| c.events != gs.events_applied || c.needle != needle.0 || c.cmdr != cmdr) {
        let mut indices = Vec::new();
        let (mut earned, mut spent, mut moved) = (0i64, 0i64, 0i64);
        for (i, e) in ledger.iter().enumerate().rev() {
            if !needle.finds(&e.note) && !needle.finds(e.category.label()) {
                continue;
            }
            indices.push(i);
            match e.category {
                LedgerCategory::Transfer => moved = moved.saturating_add(e.amount.saturating_abs()),
                _ if e.amount > 0 => earned = earned.saturating_add(e.amount),
                _ => spent = spent.saturating_add(e.amount),
            }
        }
        st.ledger_cache = Some(LedgerCache { cmdr, events: gs.events_applied, needle: needle.0, earned, spent, moved, indices });
    }
    let cache = st.ledger_cache.as_ref().expect("ledger cache set");
    let side = |v: i64, way: &str| if v == 0 { format!("nothing {way}") } else { format!("{} {way}", signed_credits(v)) };
    // How far back, and what those listed come to, are facts that stay when the explanation is closed.
    let mut fact = format!("Back to {}. Those listed come to {} and {}", date(first.ts), side(cache.earned, "in"), side(cache.spent, "out"));
    if cache.moved > 0 {
        fact.push_str(&format!(", besides {} moved between you and your carrier", widgets::short_credits(cache.moved)));
    }
    fact.push('.');
    results(ui, "logbook.ledger", "Credits in and out as your journals record them, newest first.", &fact, &plural(cache.indices.len(), "entry", "entries"));
    if cache.indices.is_empty() {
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
                    body.rows(ROW, cache.indices.len(), |mut row| {
                        let Some(e) = ledger.get(cache.indices[row.index()]) else { return };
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Every event's list of the shown commander's lines follows the index: lines that arrive, and a new journal whose
    /// first lines went to the commander before until its Commander line named its own.
    #[test]
    fn the_shown_commanders_lines_stay_their_own() {
        let mut idx = JournalIndex::default();
        let a = idx.add_file("a.log".into());
        for n in ["Fileheader", "Commander", "LoadGame"] {
            idx.push(Timestamp(1), a, 0, 1, n);
        }
        idx.set_owner(a, Some("F1"));
        let mut mine = None;
        keep_mine(&mut mine, &idx, Some("F1"));
        assert_eq!(mine.as_ref().map(|m| m.rows.clone()), Some(vec![0, 1, 2]));
        // Vega's journal starts: its Fileheader is read as Orion's for a moment...
        let b = idx.add_file("b.log".into());
        idx.push(Timestamp(2), b, 0, 1, "Fileheader");
        idx.set_owner(b, Some("F1"));
        keep_mine(&mut mine, &idx, Some("F1"));
        assert_eq!(mine.as_ref().map(|m| m.rows.len()), Some(4));
        // ...until her Commander line: the file is hers, and Orion's list gives it back.
        idx.push(Timestamp(2), b, 0, 1, "Commander");
        idx.set_owner(b, Some("F2"));
        keep_mine(&mut mine, &idx, Some("F1"));
        assert_eq!(mine.as_ref().map(|m| m.rows.clone()), Some(vec![0, 1, 2]));
        keep_mine(&mut mine, &idx, Some("F2"));
        assert_eq!(mine.as_ref().map(|m| m.rows.clone()), Some(vec![3, 4]));
        // One commander: no list, every line.
        keep_mine(&mut mine, &idx, None);
        assert!(mine.is_none());
    }

    /// Unfiltered, Every event maps rows onto the index without making a list; filtered, the list is newest first.
    #[test]
    fn every_event_rows_need_no_list_until_filtered() {
        let mut idx = JournalIndex::default();
        let a = idx.add_file("a.log".into());
        for n in ["Fileheader", "FSDJump", "Docked", "FSDJump"] {
            idx.push(Timestamp(1), a, 0, 1, n);
        }
        let all = Rows::Newest(idx.len());
        assert_eq!((0..all.len()).map(|k| all.get(k)).collect::<Vec<_>>(), filtered_rows(&idx, None, None, None));
        let m = [1, 3];
        let mine = Rows::Rev(&m);
        assert_eq!((0..mine.len()).map(|k| mine.get(k)).collect::<Vec<_>>(), vec![3, 1]);
        let jumps = idx.id_of("FSDJump");
        assert_eq!(filtered_rows(&idx, None, None, jumps), vec![3, 1]);
        assert_eq!(filtered_rows(&idx, Some(&[0, 2, 3]), None, jumps), vec![3]);
        assert!(Rows::List(&[]).is_empty());
    }
}