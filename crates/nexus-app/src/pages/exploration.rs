use crate::jobs::Slot;
use crate::pages::navigation::PlannedRoute;
use crate::theme::{pal, role, space, Role, Weight};
use crate::tours::{self, Tour, limits};
use crate::widgets::{self, Figure, Tone, GAP, Steps, badge, empty, footnote, short_credits, th};
use egui::{Align, Color32, Layout, RichText, Sense, Ui, Vec2};
use egui_extras::Column;
use egui_phosphor::regular as icon;
use nexus_model::exploration::{interesting, Body, BodyKind, DataStatus, Exploration, FssSignal, Interest, ScanActivity, ScanActivityKind, SystemScan};
use nexus_model::GameState;
use nexus_spansh::RichesRouteRequest;
use std::collections::BTreeMap;

mod known;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tab {
    #[default]
    Current,
    Find,
    Unsold,
    History,
    Codex,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HistoryFilter {
    #[default]
    All,
    Unsold,
    Sold,
    NotSellable,
    Lost,
}

/// Which bodies a Road to Riches tour looks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BodyFilter {
    #[default]
    All,
    EarthLike,
    Ammonia,
    RockyHmc,
}

/// "Find valuable bodies": Spansh's Road to Riches.
pub struct FindBodies {
    kind: BodyFilter,
    from: String,
    radius: u32,
    systems: u32,
    /// Least a body must be worth (all valuable bodies only), cr.
    min_value: u64,
    /// Furthest a body may be from the arrival star, ls.
    max_ls: u32,
    /// Rank by the DSS mapping value.
    mapping: bool,
    /// `mapping` as the search running was asked, and as the tour shown was: its values are labelled with it.
    searched: bool,
    shown: bool,
    /// Jump range, ly (0 = the current ship's).
    range: f64,
    /// The ship's range `range` was last set to: while it holds that, it follows the ship you fly.
    auto_range: f64,
    job: Slot<Result<Tour, String>>,
    /// Search on the first frame (screenshot runs: `--tab find`).
    autorun: bool,
}

impl Default for FindBodies {
    fn default() -> Self {
        FindBodies {
            kind: BodyFilter::All,
            from: String::new(),
            radius: 50,
            systems: 25,
            min_value: 1_000_000,
            max_ls: 50_000,
            mapping: true,
            searched: true,
            shown: true,
            range: 0.0,
            auto_range: 0.0,
            job: Slot::default(),
            autorun: false,
        }
    }
}

/// Which bodies Current system's Newest First shows, by whether they're mapped.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum MappingFilter {
    #[default]
    All,
    Unmapped,
    Mapped,
}

/// The order of Current system's bodies: as the system map has them, or the latest scan or mapping first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum BodyOrder {
    #[default]
    SystemMap,
    NewestFirst,
}

/// Newest First's filters; 0 is no limit.
#[derive(Default, PartialEq)]
struct RecentFilters {
    mapping: MappingFilter,
    body_type: Option<String>,
    min_value: f64,
    min_mapped_value: f64,
    max_distance: f64,
    max_gravity: f64,
    max_temperature: f64,
}

impl RecentFilters {
    fn matches(&self, body: &Body) -> bool {
        let mapping_matches = match self.mapping {
            MappingFilter::All => true,
            MappingFilter::Unmapped => body.kind == BodyKind::Planet && !body.mapped,
            MappingFilter::Mapped => body.mapped,
        };
        mapping_matches
            && self.body_type.as_ref().is_none_or(|kind| type_label(body) == *kind)
            && body.value.current as f64 >= self.min_value
            && (self.min_mapped_value == 0.0 || (body.kind == BodyKind::Planet && body.value.mapped as f64 >= self.min_mapped_value))
            && (self.max_distance == 0.0 || (body.has_scan && body.distance_ls <= self.max_distance))
            && (self.max_gravity == 0.0 || body.gravity_g().is_some_and(|g| g <= self.max_gravity))
            && (self.max_temperature == 0.0 || body.temperature_k.is_some_and(|t| t <= self.max_temperature))
    }
}

#[derive(Default)]
pub struct ExplorationUi {
    pub tab: Tab,
    /// The body whose details are open, by its system's address and its id in that system (a body id alone would open
    /// another body after a jump).
    pub selected_body: Option<(u64, u32)>,
    /// Show this system instead of the current one (from the unsold list).
    pub system: Option<u64>,
    pub history: HistoryFilter,
    pub find: FindBodies,
    body_order: BodyOrder,
    recent_filters: RecentFilters,
    /// A body was just picked: in a narrow window its details (above the table) scroll into view.
    reveal: bool,
    /// Pick the system's most valuable body on the first frame (screenshot runs: `--tab body`).
    pick_best: bool,
    /// Whether the system shown from History or Unsold data is populated.
    populated: Populated,
    /// Last system shown on Current system, to scroll back to the top on change without leaking one ScrollArea id per
    /// system address into egui's persisted memory.
    scroll_addr: Option<u64>,
    /// Cached counts and filtered/sorted system addresses for History (rebuilt only when events or filter change).
    history_cache: Option<HistoryCache>,
    /// Cached totals and sorted system addresses for Unsold data (rebuilt only when events change).
    unsold_cache: Option<UnsoldCache>,
    /// The planets others shared in the system you're in (Settings › Exploration › Bodies known before you scan).
    known: known::KnownBodies,
}

struct HistoryCache {
    cmdr: String,
    events: u64,
    filter: HistoryFilter,
    all: usize,
    unsold: usize,
    sold: usize,
    not_sellable: usize,
    lost: usize,
    addrs: Vec<u64>,
}

struct UnsoldCache {
    cmdr: String,
    events: u64,
    total: i64,
    bodies: usize,
    potential: i64,
    any_partly_sold: bool,
    addrs: Vec<u64>,
}

/// Whether a system opened from History or Unsold data is populated: the first-logged bonus never came in one. The
/// journal's record of the visit doesn't keep it; the galaxy database does (your own jumps are stored there with their
/// population, none included). Asked once per system, off the window's thread; a "no figure" again after
/// [`ASK_AGAIN`], as the journals' history reaches the database after the start.
#[derive(Default)]
struct Populated {
    /// The system, the database's answer (None: no figure for it), and when it came.
    known: Option<(u64, Option<bool>, std::time::Instant)>,
    asking: Option<(u64, crate::jobs::Job<Option<bool>>)>,
}

/// How long the galaxy database's "no figure" for a system stands before it's asked again.
const ASK_AGAIN: std::time::Duration = std::time::Duration::from_secs(5);

impl Populated {
    /// Whether the system at `address` is populated; None while that's asked, and when the database can't tell (it has
    /// no figure for it yet, or isn't open).
    fn of(&mut self, ctx: &egui::Context, db: Option<&nexus_galaxy::GalaxyDb>, address: u64) -> Option<bool> {
        if let Some((asked, job)) = self.asking.as_mut()
            && let Some(answer) = job.poll_or(|| None)
        {
            self.known = Some((*asked, answer, std::time::Instant::now()));
            self.asking = None;
        }
        match self.known {
            Some((known, Some(answer), _)) if known == address => return Some(answer),
            Some((known, None, at)) if known == address && at.elapsed() < ASK_AGAIN => {
                // Asked again then, whether or not anything else draws the page meanwhile.
                ctx.request_repaint_after(ASK_AGAIN.saturating_sub(at.elapsed()));
                return None;
            }
            _ => {}
        }
        if self.asking.as_ref().is_none_or(|(asked, _)| *asked != address)
            && let Some(db) = db.cloned()
        {
            let job = crate::jobs::Job::spawn(ctx, move || db.system_by_id(address).ok().flatten().and_then(|s| s.population).map(|p| p > 0));
            self.asking = Some((address, job));
        }
        None
    }
}

impl ExplorationUi {
    /// Another commander is shown: a system or body picked was in the one before's data, and Find valuable bodies'
    /// results were found around them.
    pub fn forget_commander(&mut self) {
        self.system = None;
        self.selected_body = None;
        self.find.job = Default::default();
        self.scroll_addr = None;
        self.history_cache = None;
        self.unsold_cache = None;
    }

    /// Opens on a tab by name (`find`, `history`, `unsold`, `codex`; `recent`: the current system in Newest First
    /// order; `body`: the current system with its most valuable body's details open; `recent-body`: both); `autorun`
    /// starts the Find search on the first frame (screenshot runs).
    pub fn new(tab: Option<&str>, autorun: bool) -> Self {
        let open = match tab {
            Some("find") => Tab::Find,
            Some("history") => Tab::History,
            Some("unsold") => Tab::Unsold,
            Some("codex") => Tab::Codex,
            _ => Tab::Current,
        };
        let body_order = if matches!(tab, Some("recent" | "recent-body")) { BodyOrder::NewestFirst } else { BodyOrder::SystemMap };
        let pick_best = matches!(tab, Some("body" | "recent-body"));
        let mut ui = ExplorationUi { tab: open, pick_best, body_order, ..Default::default() };
        ui.find.autorun = autorun && open == Tab::Find;
        ui
    }
}

/// The page's tabs, drawn in its header bar (`widgets::page_tabs`).
pub const TABS: [(Tab, &str); 5] = [(Tab::Current, "Current system"), (Tab::Find, "Find valuable bodies"), (Tab::Unsold, "Unsold data"), (Tab::History, "History"), (Tab::Codex, "Codex")];

/// Returns a route to follow when the commander picks one. `known_bodies`: Settings › Exploration › Bodies known before
/// you scan.
#[allow(clippy::too_many_arguments)]
pub fn show(ui: &mut Ui, gs: &GameState, st: &mut ExplorationUi, high_value: i64, known_bodies: bool, spansh: &nexus_spansh::Spansh, rt: &tokio::runtime::Handle, db: Option<&nexus_galaxy::GalaxyDb>) -> Option<PlannedRoute> {
    let mut follow = None;
    if let Some(t) = widgets::page_tabs(ui, st.tab, &TABS) {
        st.tab = t;
        if t == Tab::Current {
            st.system = None;
        }
    }
    match st.tab {
        Tab::Current => {
            let addr = st.system.or(gs.exploration.current);
            let reset = st.scroll_addr != addr;
            st.scroll_addr = addr;
            // Asked only while the tab shows the system you're in, and where first footfall is possible.
            if addr == Some(gs.location.system_address) {
                st.known.follow(ui.ctx(), gs, known_bodies && gs.location.info.population == 0, spansh, rt, db);
            }
            // The whole tab scrolls (the bodies table draws only the rows in view), each system from its top.
            widgets::page_scroll_reset(ui, "current-system", reset, |ui| match addr.and_then(|a| gs.exploration.systems.get(&a)) {
                Some(sys) => system_view(ui, gs, sys, st, high_value, db),
                None => nothing_scanned(ui, gs, None, st),
            });
        }
        Tab::Find => {
            widgets::page_scroll(ui, "find-bodies", |ui| follow = find_bodies(ui, gs, &mut st.find, spansh, rt));
        }
        Tab::Unsold => {
            widgets::page_scroll(ui, "exploration-unsold", |ui| unsold_view(ui, gs, st));
        }
        Tab::History => {
            widgets::page_scroll(ui, "exploration-history", |ui| history(ui, gs, st));
        }
        Tab::Codex => {
            widgets::page_scroll(ui, "exploration-codex-tab", |ui| codex(ui, gs, st));
        }
    }
    follow
}

/// The line under the page's title: the systems you've explored, and what of their data isn't sold, or when you last
/// sold it.
pub fn header_line(gs: &GameState) -> String {
    let ex = &gs.exploration;
    // What History lists: systems with a body scanned, not every system visited.
    let explored = format!("{} explored", count(ex.history().count(), "system", "systems"));
    let unsold = ex.unsold().count();
    if unsold > 0 {
        format!("{explored} · {} with unsold data, {}", group(unsold), short_credits(ex.unsold_value()))
    } else if let Some(s) = ex.last_sale() {
        format!("{explored} · all sold, the last on {} for {}", s.ts.to_local_string("%d %b"), short_credits(s.earnings))
    } else {
        explored
    }
}

/// Where a link on the Current system tab goes.
#[derive(Debug, Clone, Copy)]
enum Go {
    Tab(Tab),
    /// Back to the system you're in, from one picked in History or Unsold data.
    Back,
}

fn go(st: &mut ExplorationUi, to: Option<Go>) {
    match to {
        Some(Go::Tab(t)) => st.tab = t,
        Some(Go::Back) => st.system = None,
        None => {}
    }
}

/// A system picked in History or Unsold data is shown, not the one you're in.
fn browsing(gs: &GameState, sys: &SystemScan, st: &ExplorationUi) -> bool {
    st.system.is_some() && Some(sys.address) != gs.exploration.current
}

/// A system's name as a card's heading, with its copy button after it, or under it when the two don't fit.
fn heading_name(ui: &mut Ui, name: &str) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = space::S4;
        ui.label(role::HEADING.text(name));
        widgets::copy_button(ui, name);
    });
}

/// "You're here", or when you last were.
fn where_line(sys: Option<&SystemScan>, here: bool) -> String {
    match sys {
        _ if here => "You're here".to_string(),
        Some(s) => format!("Last visit {}", s.last_visit.to_local_string("%d %b %H:%M")),
        None => String::new(),
    }
}

/// The system has nothing scanned: why its numbers are empty and where to go instead, in a card with its name, beside
/// what you hold unsold.
fn nothing_scanned(ui: &mut Ui, gs: &GameState, sys: Option<&SystemScan>, st: &mut ExplorationUi) {
    let name = sys.map_or(gs.location.system.as_str(), |s| s.name.as_str());
    let here = sys.is_none_or(|s| s.address == gs.location.system_address);
    let populated = here && gs.location.info.population > 0;
    let (lead, detail) = if populated {
        (
            format!("{name} is populated."),
            "Every body here was discovered long ago, so scanning pays very little. Explorers earn in unpopulated space: Find valuable bodies plans a tour there.".to_string(),
        )
    } else {
        (
            if name.is_empty() { "Nothing scanned yet.".to_string() } else { format!("Nothing scanned in {name} yet.") },
            match sys.and_then(|s| s.fss_body_count) {
                Some(n) if n > 0 => format!("{} detected by the discovery scan. Open the FSS to resolve them: values, signals and first-discovery flags appear here as you scan.", count(n as usize, "body", "bodies")),
                _ => "Honk (discovery scan) and open the FSS: every body appears here as you resolve it.".to_string(),
            },
        )
    };
    let away = sys.is_some_and(|s| browsing(gs, s, st));
    let mut to = None;
    widgets::cards(ui, 2, 340.0, |c| {
        c.add(|ui| {
            widgets::card(ui, "System", |ui| {
                if !name.is_empty() {
                    heading_name(ui, name);
                    ui.label(role::SECONDARY.text(where_line(sys, here)));
                    widgets::block_gap(ui);
                }
                if widgets::callout(ui, Tone::Info, &lead, &detail, "Find valuable bodies") {
                    to = Some(Go::Tab(Tab::Find));
                }
                if away {
                    widgets::block_gap(ui);
                    if widgets::card_footer(ui, "", "Back to the current system") {
                        to = Some(Go::Back);
                    }
                }
            });
        });
        c.add(|ui| {
            if let Some(t) = unsold_card(ui, gs) {
                to = Some(Go::Tab(t));
            }
        });
    });
    go(st, to);
}

/// What you hold unsold in every system, and what you've sold so far, with a link to the list. Returns the tab the link
/// goes to, when it's clicked.
fn unsold_card(ui: &mut Ui, gs: &GameState) -> Option<Tab> {
    let ex = &gs.exploration;
    let (total, systems) = (ex.unsold_value(), ex.unsold().count());
    let mut to = None;
    widgets::card(ui, "Unsold data", |ui| {
        let (value, exact, n) = (short_credits(total), widgets::credits(total), systems.to_string());
        let (sold, sold_exact) = (short_credits(ex.sold_total), widgets::credits(ex.sold_total));
        widgets::figure_row(
            ui,
            &[
                Figure::new(&value, "Unsold").zero(total == 0).tip(&exact),
                Figure::new(&n, "Systems").zero(systems == 0),
                Figure::new(&sold, "Sold so far").zero(ex.sold_total == 0).tip(&sold_exact),
            ],
        );
        widgets::block_gap(ui);
        to = if systems > 0 {
            widgets::card_footer(ui, "Lost if your ship is destroyed", "Unsold data").then_some(Tab::Unsold)
        } else {
            let last = ex.last_sale().map(|s| format!("Last sold on {}, for {}", s.ts.to_local_string("%d %b"), short_credits(s.earnings))).unwrap_or_default();
            widgets::card_footer(ui, &last, "History").then_some(Tab::History)
        };
    });
    to
}

/// What became of a system's data, as a badge: unsold, sold (green), partly sold, not sellable (yellow: the game
/// refuses it) or lost (red), with what each means on hover.
fn status_badge(ui: &mut Ui, s: &SystemScan) -> egui::Response {
    match s.status() {
        DataStatus::Unsold => badge(ui, "Unsold", pal::TEXT),
        DataStatus::Sold(ts) => badge(ui, &format!("Sold {}", ts.to_local_string("%d %b")), pal::GOOD),
        DataStatus::SoldThenUnsold(ts) => badge(ui, "Partly sold", pal::TEXT).on_hover_text(format!(
            "Sold on {}. What you scanned or mapped here since isn't sold yet: about {}, and only that counts as unsold. Value is the whole system's.",
            ts.to_local_string("%d %b"),
            short_credits(s.unsold_value())
        )),
        DataStatus::SoldThenLost(ts) => badge(ui, &format!("Sold {}", ts.to_local_string("%d %b")), pal::GOOD)
            .on_hover_text("What you scanned or mapped here after that sale was lost when the ship was destroyed."),
        DataStatus::NotSellable => badge(ui, "Not sellable", pal::WARN)
            .on_hover_text("Scanned before a sale that Universal Cartographics didn't buy. The game keeps refusing it, so it's left out of unsold totals."),
        DataStatus::Lost => badge(ui, "Lost", pal::BAD).on_hover_text("Unsold when the ship was destroyed."),
    }
}

/// Every system you scanned and what became of its data: a filter by that, a line with your sales, then the systems,
/// the last visited first.
fn history(ui: &mut Ui, gs: &GameState, st: &mut ExplorationUi) {
    let ex = &gs.exploration;
    let cmdr = gs.cmdr.key();
    let rebuild = |filter: HistoryFilter| {
        let mut all = 0usize;
        let (mut unsold, mut sold, mut not_sellable, mut lost) = (0usize, 0usize, 0usize, 0usize);
        let mut picked: Vec<(i64, u64)> = Vec::new();
        for s in ex.history() {
            all += 1;
            let status = s.status();
            if keep(HistoryFilter::Unsold, status) {
                unsold += 1;
            }
            if keep(HistoryFilter::Sold, status) {
                sold += 1;
            }
            if keep(HistoryFilter::NotSellable, status) {
                not_sellable += 1;
            }
            if keep(HistoryFilter::Lost, status) {
                lost += 1;
            }
            if keep(filter, status) {
                picked.push((s.last_visit.0, s.address));
            }
        }
        picked.sort_unstable_by_key(|(ts, _)| std::cmp::Reverse(*ts));
        HistoryCache {
            cmdr: cmdr.clone(),
            events: gs.events_applied,
            filter,
            all,
            unsold,
            sold,
            not_sellable,
            lost,
            addrs: picked.into_iter().map(|(_, a)| a).collect(),
        }
    };
    if st.history_cache.as_ref().is_none_or(|c| c.events != gs.events_applied || c.filter != st.history || c.cmdr != cmdr) {
        st.history_cache = Some(rebuild(st.history));
    }
    let cache = st.history_cache.as_ref().expect("history cache set");
    if cache.all == 0 {
        widgets::card(ui, "", |ui| empty(ui, icon::CLOCK_COUNTER_CLOCKWISE, "No scans yet", "Every system you scan is listed here, sold or not."));
        return;
    }
    let mut options = vec![
        (HistoryFilter::All, format!("All {}", cache.all)),
        (HistoryFilter::Unsold, format!("Unsold {}", cache.unsold)),
        (HistoryFilter::Sold, format!("Sold {}", cache.sold)),
        (HistoryFilter::NotSellable, format!("Not sellable {}", cache.not_sellable)),
    ];
    if cache.lost > 0 {
        options.push((HistoryFilter::Lost, format!("Lost {}", cache.lost)));
    }
    let opts: Vec<(HistoryFilter, &str)> = options.iter().map(|(f, l)| (*f, l.as_str())).collect();
    let prev_filter = st.history;
    widgets::filter_card(ui, |c| {
        c.field("Show", "What became of each system's data", |ui| {
            widgets::segmented(ui, &mut st.history, &opts);
        });
    });
    if st.history != prev_filter {
        st.history_cache = Some(rebuild(st.history));
    }
    let cache = st.history_cache.as_ref().expect("history cache set");
    if st.history == HistoryFilter::NotSellable {
        widgets::page_gap(ui);
        footnote(ui, "Data scanned before a sale that Universal Cartographics didn't buy. The game keeps refusing it, so it's left out of unsold totals.");
    }
    widgets::page_gap(ui);
    let sold = match ex.sales.len() {
        0 => "nothing sold yet".to_string(),
        1 => format!("1 sale has earned {}", short_credits(ex.sold_total)),
        n => format!("{} sales have earned {}", group(n), short_credits(ex.sold_total)),
    };
    widgets::results_line(ui, "exploration.history", &format!("{} scanned, the last visited first; {sold}.", count(cache.all, "system", "systems")), &count(cache.addrs.len(), "system", "systems"));
    widgets::page_gap(ui);
    let mut picked = None;
    widgets::panel(ui, "Systems", "What became of each one's data. Pick one to see its bodies.", |_| {}, |ui| {
        if cache.addrs.is_empty() {
            empty(ui, icon::CHECK_CIRCLE, "Nothing here", "Show All for every system you've scanned.");
            return;
        }
        picked = systems_table(ui, "exploration-history", ex, &cache.addrs, false);
    });
    if let Some(addr) = picked {
        st.system = Some(addr);
        st.selected_body = None;
        st.tab = Tab::Current;
    }
}

fn keep(f: HistoryFilter, s: DataStatus) -> bool {
    match f {
        HistoryFilter::All => true,
        HistoryFilter::Unsold => matches!(s, DataStatus::Unsold | DataStatus::SoldThenUnsold(_)),
        HistoryFilter::Sold => matches!(s, DataStatus::Sold(_) | DataStatus::SoldThenLost(_)),
        HistoryFilter::NotSellable => s == DataStatus::NotSellable,
        HistoryFilter::Lost => s == DataStatus::Lost,
    }
}

/// Round values the Find valuable bodies settings step through: light years, stops, millions of credits, light seconds.
const RADII: [f64; 7] = [10.0, 25.0, 50.0, 100.0, 250.0, 500.0, 1000.0];
const STOPS: [f64; 9] = [5.0, 10.0, 25.0, 50.0, 100.0, 250.0, 500.0, 1000.0, 2000.0];
const WORTH: [f64; 9] = [0.25, 0.5, 1.0, 2.0, 3.0, 5.0, 10.0, 20.0, 50.0];
const FURTHEST: [f64; 10] = [1000.0, 2500.0, 5000.0, 10_000.0, 25_000.0, 50_000.0, 100_000.0, 250_000.0, 500_000.0, 1_000_000.0];

/// What Find valuable bodies looks for, before the first search.
const RICHES_INTRO: &str = "A tour of systems with bodies worth scanning: Earth-likes, water and ammonia worlds, terraformables (Spansh's Road to Riches). Spansh skips populated systems, so from the bubble the search widens until it finds some.";

/// Road to Riches: a tour of systems with valuable bodies to scan. Its settings and Search in a filter card, then the
/// tour found.
fn find_bodies(ui: &mut Ui, gs: &GameState, f: &mut FindBodies, spansh: &nexus_spansh::Spansh, rt: &tokio::runtime::Handle) -> Option<PlannedRoute> {
    if f.job.tick() {
        f.shown = f.searched;
    }
    tours::follow_range(&mut f.range, &mut f.auto_range, gs);
    let busy = f.job.busy();
    let mut search = std::mem::take(&mut f.autorun);
    let ship = gs.fleet.current().map(|s| s.type_name.clone()).filter(|n| !n.is_empty()).map_or_else(|| "your ship".to_string(), |n| format!("your {n}"));
    widgets::filter_card(ui, |c| {
        c.field("From", "Where the tour starts: empty for where you are now.", |ui| {
            widgets::text_field(ui, &mut f.from, &format!("From {}", gs.location.system), 220.0);
        });
        c.field("Bodies", "Which bodies the tour looks for", |ui| {
            widgets::segmented(ui, &mut f.kind, &[(BodyFilter::All, "All valuable"), (BodyFilter::EarthLike, "Earth-likes"), (BodyFilter::Ammonia, "Ammonia worlds"), (BodyFilter::RockyHmc, "Rocky & metal-rich")]);
        });
        c.field("Within", "How far from the start Spansh looks, up to 1,000 ly. When it finds nothing (it skips populated systems), the search widens by itself.", |ui| {
            widgets::whole_field(ui, &mut f.radius, limits::RADIUS_LY, Steps::Through(&RADII), " ly");
        });
        c.field("Stops", "Systems in the tour: Spansh plans up to 2,000.", |ui| {
            widgets::whole_field(ui, &mut f.systems, limits::SYSTEMS, Steps::Through(&STOPS), "");
        });
        c.field("Jump range", &format!("Follows {ship}'s range until you change it. Spansh plans with 10 to 100 ly."), |ui| {
            widgets::number_field(ui, &mut f.range, limits::RANGE_LY, Steps::By(1.0), 1, " ly");
        });
        if f.kind == BodyFilter::All {
            c.field("Bodies worth at least", "Bodies worth less than this are left out of the tour. Up to 50 M Cr: Elite Nexus's own cap, not Spansh's, as hardly any body is worth more.", |ui| {
                let mut m = f.min_value as f64 / 1e6;
                if widgets::number_field(ui, &mut m, 0.0..=50.0, Steps::Through(&WORTH), 2, " M Cr").changed() {
                    f.min_value = (m * 1e6).round() as u64;
                }
            });
        }
        c.field("Furthest from the star", "Bodies further out take long to reach in supercruise. Up to 1,000,000 ls: Elite Nexus's own cap, not Spansh's, as hardly any body is further out.", |ui| {
            widgets::whole_field(ui, &mut f.max_ls, 100..=1_000_000, Steps::Through(&FURTHEST), " ls");
        });
        c.field("Values", "What a body is worth to you: once mapped with the Detailed Surface Scanner, or from the FSS scan alone (quicker, but it pays much less).", |ui| {
            widgets::segmented(ui, &mut f.mapping, &[(true, "If I map them"), (false, "Scan only")]);
        });
        c.action(|ui| search |= widgets::search_action(ui, "Search", busy.then_some("Searching…")));
    });
    if search && !busy {
        let from = match f.from.trim() {
            "" => gs.location.system.clone(),
            s => s.to_string(),
        };
        let range = f.range.clamp(*limits::RANGE_LY.start(), *limits::RANGE_LY.end());
        let base = match f.kind {
            BodyFilter::All => RichesRouteRequest::road_to_riches(from, range).min_value(f.min_value),
            BodyFilter::EarthLike => RichesRouteRequest::earth_likes(from, range),
            BodyFilter::Ammonia => RichesRouteRequest::ammonia_worlds(from, range),
            BodyFilter::RockyHmc => RichesRouteRequest::rocky_hmc(from, range),
        };
        let req = base.radius(f.radius).max_results(f.systems).max_distance(f.max_ls).use_mapping_value(f.mapping);
        f.searched = f.mapping;
        let sp = spansh.clone();
        f.job.run_async(ui.ctx(), rt, async move { tours::riches(&sp, req).await });
    }
    widgets::page_gap(ui);
    let busy = f.job.busy();
    let looking = "Asking Spansh for a tour";
    let mut follow = None;
    match &f.job.last {
        None if busy => widgets::loading(ui, true, looking, "", |_| {}),
        None => widgets::results_note(ui, "exploration.find-start", RICHES_INTRO, "", ""),
        Some(Err(e)) => widgets::loading(ui, busy, looking, "", |ui| widgets::banner(ui, Tone::Warn, "The search failed.", e)),
        Some(Ok(t)) if t.is_empty() => widgets::loading(ui, busy, looking, "", |ui| {
            widgets::card(ui, "", |ui| {
                empty(
                    ui,
                    icon::PLANET,
                    &format!("Nothing worth scanning within {} ly", t.radius),
                    &format!("Spansh skips populated systems and found no bodies that match{}. Lower \"Bodies worth at least\", or start from somewhere further out.", if t.widened_from.is_some() { ", even with the search widened" } else { "" }),
                );
            });
        }),
        Some(Ok(t)) => widgets::loading(ui, busy, looking, "The tour found last stays until the new one comes", |ui| follow = tour_results(ui, t, f.shown)),
    }
    follow
}

/// The tour found: how far it reaches, whether the search was widened, then a panel with what it holds, Follow this
/// route and Open on Spansh, its systems in order and where the data comes from. `mapping`: values once mapped.
fn tour_results(ui: &mut Ui, t: &Tour, mapping: bool) -> Option<PlannedRoute> {
    let stops: Vec<&nexus_spansh::ScanSystem> = t.route.systems.iter().filter(|s| !s.bodies.is_empty()).collect();
    widgets::results_note(ui, "exploration.find", &format!("Systems within {} ly with bodies worth scanning, in the order to fly them.", group(t.radius as usize)), "", &count(stops.len(), "system", "systems"));
    if let Some(asked) = t.widened_from {
        widgets::page_gap(ui);
        widgets::banner(ui, Tone::Info, &format!("Nothing within {asked} ly (Spansh skips populated systems), so the search was widened to {} ly.", t.radius), "");
    }
    widgets::page_gap(ui);
    let (mut follow, mut open) = (false, false);
    widgets::panel(
        ui,
        "The tour",
        "The bodies worth scanning in each system, in the order to fly them",
        |ui| {
            ui.horizontal(|ui| {
                follow = widgets::button(ui, &format!("{} Follow this route", icon::NAVIGATION_ARROW)).on_hover_text("Shows it on the Navigation page and copies the next system after every jump").clicked();
                ui.add_space(space::S8);
                open = widgets::link(ui, &format!("Open on Spansh {}", icon::ARROW_SQUARE_OUT)).on_hover_text(&t.web_url).clicked();
            });
        },
        |ui| {
            let systems = stops.len().to_string();
            let bodies = t.route.body_count().to_string();
            let value = short_credits(t.route.total_value() as i64);
            let jumps = t.route.total_jumps().to_string();
            let (label, tip) = if mapping {
                ("If you map them", "About what they pay together once mapped, as Spansh estimates it")
            } else {
                ("From FSS scans", "About what they pay together from the FSS scan alone, as Spansh estimates it")
            };
            widgets::figure_row(
                ui,
                &[
                    Figure::new(&systems, "Systems"),
                    Figure::new(&bodies, "Bodies"),
                    Figure::new(&value, label).tip(tip),
                    Figure::new(&jumps, "Jumps").tip("About how many, as Spansh estimates them for your jump range"),
                ],
            );
            widgets::block_gap(ui);
            tour_table(ui, &stops);
            widgets::block_gap(ui);
            footnote(ui, "Route data © Spansh (spansh.co.uk)");
        },
    );
    if open {
        ui.ctx().open_url(egui::OpenUrl::new_tab(&t.web_url));
    }
    follow.then(|| t.planned("Road to riches"))
}

/// Space between two bodies of a tour system.
const LINE_GAP: f32 = 4.0;

/// The tour's systems: the order, the system with its copy button, the jumps to it, what its bodies pay together, and
/// each body on a line of its own, the row as tall as they need.
fn tour_table(ui: &mut Ui, stops: &[&nexus_spansh::ScanSystem]) {
    let ctx = ui.ctx().clone();
    let lines: Vec<Vec<(String, String)>> = stops.iter().map(|s| tour_bodies(s)).collect();
    widgets::table(ui, "riches", |t| {
        t.vscroll(false)
            .column(Column::exact(32.0))
            .column(Column::exact(230.0).clip(true))
            .column(Column::exact(56.0))
            .column(Column::exact(96.0))
            .column(widgets::flex_column(240.0))
            .header(HEAD, |mut h| {
                h.col(|ui| widgets::right(ui, |ui| th(ui, "#")));
                h.col(|ui| th(ui, "System"));
                h.col(|ui| widgets::right(ui, |ui| th(ui, "Jumps")));
                h.col(|ui| widgets::right(ui, |ui| th(ui, "Value")));
                h.col(|ui| {
                    ui.add_space(TAGS_LEAD);
                    th(ui, "Bodies to scan");
                });
            })
            .body(|body| {
                let width = body.widths().get(4).copied().unwrap_or(240.0) - TAGS_LEAD;
                let heights: Vec<f32> = lines.iter().map(|l| (lines_height(&ctx, l, width) + 2.0 * space::S12).max(ROW)).collect();
                body.heterogeneous_rows(heights.into_iter(), |mut row| {
                    let i = row.index();
                    let s = stops[i];
                    row.col(|ui| {
                        widgets::td_num(ui, role::SECONDARY.text((i + 1).to_string()));
                    });
                    row.col(|ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = space::S4;
                            ui.label(NAME.text(&s.name));
                            widgets::copy_icon(ui, &s.name);
                        });
                    });
                    row.col(|ui| {
                        widgets::td_num(ui, s.jumps.max(1).to_string());
                    });
                    row.col(|ui| {
                        widgets::right(ui, |ui| ui.label(VALUE.text(short_credits(s.value() as i64))));
                    });
                    row.col(|ui| {
                        ui.add_space(TAGS_LEAD);
                        lines_cell(ui, &lines[i], width);
                    });
                });
            });
    });
}

/// A tour system's bodies, each as its name and the rest of its line: what it is, how far from the star, what it pays.
fn tour_bodies(s: &nexus_spansh::ScanSystem) -> Vec<(String, String)> {
    s.bodies
        .iter()
        .map(|b| {
            let short = b.name.strip_prefix(&s.name).map(str::trim).filter(|n| !n.is_empty()).unwrap_or(&b.name);
            let kind = b.subtype.as_deref().unwrap_or("Body");
            let terra = if b.is_terraformable { ", terraformable" } else { "" };
            let ls = group(b.distance_to_arrival.max(0.0).round() as usize);
            (short.to_string(), format!("{kind}{terra} · {ls} ls · {}", short_credits(b.exploration_value() as i64)))
        })
        .collect()
}

/// A line of [`lines_cell`]: the name in Medium, the rest in `DIM`, wrapping in `width`.
fn line_job(name: &str, rest: &str, width: f32) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    job.append(name, 0.0, NAME.format());
    job.append(&format!("  {rest}"), 0.0, role::SECONDARY.format());
    job.wrap.max_width = width;
    job
}

/// The height [`lines_cell`] takes for `lines` in `width`.
fn lines_height(ctx: &egui::Context, lines: &[(String, String)], width: f32) -> f32 {
    let text: f32 = lines.iter().map(|(name, rest)| ctx.fonts_mut(|f| f.layout_job(line_job(name, rest, width)).size().y)).sum();
    text + LINE_GAP * lines.len().saturating_sub(1) as f32
}

/// Lines one under the other, each a name and the rest of its line, as tall as [`lines_height`] says.
fn lines_cell(ui: &mut Ui, lines: &[(String, String)], width: f32) {
    let h = lines_height(ui.ctx(), lines, width);
    ui.allocate_ui_with_layout(Vec2::new(width, h), Layout::top_down(Align::Min), |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.spacing_mut().interact_size.y = 0.0;
        for (i, (name, rest)) in lines.iter().enumerate() {
            if i > 0 {
                ui.add_space(LINE_GAP);
            }
            ui.add(egui::Label::new(line_job(name, rest, width)).wrap());
        }
    });
}

/// The systems whose data isn't sold: what it's worth together beside what you've sold, then the systems, the most
/// valuable first.
fn unsold_view(ui: &mut Ui, gs: &GameState, st: &mut ExplorationUi) {
    let ex = &gs.exploration;
    let cmdr = gs.cmdr.key();
    if st.unsold_cache.as_ref().is_none_or(|c| c.events != gs.events_applied || c.cmdr != cmdr) {
        let mut rows: Vec<(i64, u64)> = Vec::new();
        let (mut total, mut bodies, mut potential, mut any_partly_sold) = (0i64, 0usize, 0i64, false);
        for s in ex.unsold() {
            let v = s.unsold_value();
            total += v;
            bodies += s.unsold_bodies();
            potential += s.unsold_potential_value();
            any_partly_sold |= s.sold_at.is_some();
            rows.push((v, s.address));
        }
        rows.sort_unstable_by_key(|(v, _)| std::cmp::Reverse(*v));
        st.unsold_cache = Some(UnsoldCache {
            cmdr,
            events: gs.events_applied,
            total,
            bodies,
            potential,
            any_partly_sold,
            addrs: rows.into_iter().map(|(_, a)| a).collect(),
        });
    }
    let cache = st.unsold_cache.as_ref().expect("unsold cache set");
    let mut history = false;
    widgets::cards(ui, 2, 340.0, |c| {
        c.add(|ui| {
            if cache.addrs.is_empty() {
                widgets::card(ui, "Unsold", |ui| {
                    empty(ui, icon::CHECK_CIRCLE, "No unsold cartographic data", "Each system you scan waits here, with what its data should pay, until you sell it at Universal Cartographics.");
                });
            } else {
                unsold_total(ui, cache.addrs.len(), cache.total, cache.bodies, cache.potential);
            }
        });
        c.add(|ui| history = sold_card(ui, ex));
    });
    if history {
        st.tab = Tab::History;
    }
    if cache.addrs.is_empty() {
        return;
    }
    widgets::page_gap(ui);
    let mut picked = None;
    widgets::panel(ui, "Systems with unsold data", "The most valuable first. Pick one to see its bodies.", |_| {}, |ui| {
        picked = systems_table(ui, "exploration-unsold", ex, &cache.addrs, true);
        if cache.any_partly_sold {
            ui.add_space(space::S12);
            footnote(
                ui,
                "Where you sold data before, only what you scanned or mapped since counts. A planet mapped after you sold its scan counts at its full mapped value: what Universal Cartographics pays for it then isn't known.",
            );
        }
    });
    if let Some(addr) = picked {
        st.system = Some(addr);
        st.selected_body = None;
        st.tab = Tab::Current;
    }
}

/// What the unsold data is worth together, the view's one big figure, then how many systems and bodies it covers and
/// what it would be worth with every planet among it mapped.
fn unsold_total(ui: &mut Ui, count: usize, total: i64, bodies: usize, potential: i64) {
    widgets::card(ui, "Unsold", |ui| {
        widgets::hero(ui, &short_credits(total), &format!("{}, estimated", widgets::credits(total)), None);
        widgets::block_gap(ui);
        let (systems, scanned, mapped) = (count.to_string(), bodies.to_string(), short_credits(potential));
        widgets::figure_row(
            ui,
            &[
                Figure::new(&systems, "Systems").zero(count == 0),
                Figure::new(&scanned, "Bodies").zero(bodies == 0).tip("Stars and planets whose scan or map isn't sold"),
                Figure::new(&mapped, "If mapped").zero(potential == 0).tip("What it would be worth with every planet among it mapped"),
            ],
        );
        widgets::block_gap(ui);
        widgets::card_bottom(ui, |ui| {
            widgets::hairline(ui);
            ui.add_space(space::S12);
            ui.add(egui::Label::new(role::SECONDARY.paragraph("Cartographic data is lost if your ship is destroyed. Sell it at Universal Cartographics.")).wrap());
        });
    });
}

/// What you've sold: the last sale, how many, and what they earned, with a link to History. True when it's clicked.
fn sold_card(ui: &mut Ui, ex: &nexus_model::exploration::Exploration) -> bool {
    let mut history = false;
    widgets::card(ui, "Sold", |ui| {
        let last = ex.last_sale().map_or_else(|| quiet("None yet".to_string(), true), |s| RichText::new(format!("{} · {}", s.ts.to_local_string("%d %b"), short_credits(s.earnings))));
        widgets::kv_list(
            ui,
            [
                ("Last sale", last),
                ("Sales", quiet(ex.sales.len().to_string(), ex.sales.is_empty())),
                ("Earned", quiet(short_credits(ex.sold_total), ex.sold_total == 0)),
            ],
        );
        widgets::block_gap(ui);
        history = widgets::card_footer(ui, "", "History");
    });
    history
}

/// Rows of [`systems_table`]: a name with its copy button.
const LINE_ROW: f32 = 44.0;

/// Systems in a table: each name with its copy button, what became of its data, its bodies and value (`unsold`: what
/// isn't sold yet, and that with every planet mapped), and the last visit. Returns the clicked system's address.
fn systems_table(ui: &mut Ui, id: &str, ex: &Exploration, addrs: &[u64], unsold: bool) -> Option<u64> {
    let mut picked = None;
    widgets::table(ui, id, |t| {
        let mut t = t.vscroll(false).sense(Sense::click()).column(widgets::flex_column(200.0)).column(Column::exact(124.0)).column(Column::exact(64.0)).column(Column::exact(96.0));
        if unsold {
            t = t.column(Column::exact(96.0));
        }
        t.column(Column::exact(112.0))
            .header(HEAD, |mut h| {
                h.col(|ui| th(ui, "System"));
                h.col(|ui| th(ui, "Data"));
                h.col(|ui| widgets::right(ui, |ui| th(ui, "Bodies")));
                h.col(|ui| widgets::right(ui, |ui| th(ui, "Value")));
                if unsold {
                    h.col(|ui| widgets::right(ui, |ui| th(ui, "If mapped")));
                }
                h.col(|ui| widgets::right(ui, |ui| th(ui, "Last visit")));
            })
            .body(|body| {
                body.rows(LINE_ROW, addrs.len(), |mut row| {
                    let Some(s) = ex.systems.get(&addrs[row.index()]) else { return };
                    let (bodies, value) = if unsold { (s.unsold_bodies(), s.unsold_value()) } else { (s.scanned_bodies(), s.value()) };
                    row.col(|ui| {
                        ui.spacing_mut().item_spacing.x = space::S4;
                        ui.add(egui::Label::new(NAME.text(&s.name)).selectable(false));
                        widgets::copy_icon(ui, &s.name);
                    });
                    row.col(|ui| {
                        status_badge(ui, s);
                    });
                    row.col(|ui| num(ui, quiet_num(bodies.to_string(), bodies == 0)));
                    row.col(|ui| num(ui, (if value == 0 { NUM.with_color(pal::DIM) } else { VALUE }).text(short_credits(value))));
                    if unsold {
                        let mapped = s.unsold_potential_value();
                        row.col(|ui| num(ui, quiet_num(short_credits(mapped), mapped == 0)));
                    }
                    row.col(|ui| num(ui, NUM.with_color(pal::DIM).text(s.last_visit.to_local_string("%d %b %H:%M"))));
                    if row.response().clicked() {
                        picked = Some(s.address);
                    }
                });
            });
    });
    picked
}

/// The id of the body picked, when it's in the system at `address`: one picked in another system (the one before a
/// jump) isn't.
fn selected_in(selected: Option<(u64, u32)>, address: u64) -> Option<u32> {
    selected.filter(|(a, _)| *a == address).map(|(_, id)| id)
}

/// Width of a body's details beside the bodies table.
const DETAIL_W: f32 = 360.0;
/// Room for the bodies table at its narrowest with a body's details beside it; less, and the details go above it (at
/// 1,000 the details card ran about 45 pt past the window's edge, and the tags were cut).
const SIDE_BY_SIDE: f32 = 1080.0;

/// A scanned system: its cards, its bodies (with the one picked beside or above them) and its signals.
fn system_view(ui: &mut Ui, gs: &GameState, sys: &SystemScan, st: &mut ExplorationUi, high_value: i64, db: Option<&nexus_galaxy::GalaxyDb>) {
    let here = sys.address == gs.location.system_address;
    // The first-logged bonus never came in a populated system. Where you are, the game says whether it is; a system
    // browsed from History or Unsold data, the galaxy database, when it can tell (None: not known).
    let populated = if here { Some(gs.location.info.population > 0) } else { st.populated.of(ui.ctx(), db, sys.address) };
    if sys.bodies.values().all(|b| b.kind == BodyKind::BeltCluster) {
        // Nothing scanned: cards of zeros would only look broken.
        nothing_scanned(ui, gs, Some(sys), st);
        known::panel(ui, sys, &st.known);
        signals_panel(ui, sys, here);
        return;
    }
    let mut bodies: Vec<&Body> = sys.bodies.values().filter(|b| b.kind != BodyKind::BeltCluster).collect();
    // System-map order: walk the parent chain root-first so moons follow their planet.
    bodies.sort_by_cached_key(|b| tree_key(b));
    if std::mem::take(&mut st.pick_best) {
        st.selected_body = bodies.iter().max_by_key(|b| worth(b)).map(|b| (sys.address, b.id));
        st.reveal = st.selected_body.is_some();
    }
    let away = browsing(gs, sys, st);
    let mut to = None;
    widgets::cards(ui, 3, 270.0, |c| {
        c.add(|ui| {
            if system_card(ui, sys, here, away) {
                to = Some(Go::Back);
            }
        });
        c.add(|ui| {
            if let Some(t) = value_card(ui, gs, sys) {
                to = Some(Go::Tab(t));
            }
        });
        c.add(|ui| worth_card(ui, sys, &bodies));
    });
    go(st, to);
    known::panel(ui, sys, &st.known);
    widgets::page_gap(ui);

    // The order, and in Newest First its filters after it, in a card above the bodies (so the switch stays where it is
    // when the filters appear); the cards above count every body.
    order_card(ui, st, &bodies);
    let recent = st.body_order == BodyOrder::NewestFirst;
    if recent {
        let all = bodies.len();
        bodies.retain(|b| st.recent_filters.matches(b));
        // The latest scan or mapping first (journal order within a second); bodies never scanned last, in map order.
        bodies.sort_by_cached_key(|b| (std::cmp::Reverse(b.recent_scan.map(ScanActivity::order_key)), b.recent_scan.is_none().then(|| tree_key(b))));
        widgets::page_gap(ui);
        let shown = if bodies.len() == all { count(all, "body", "bodies") } else { format!("{} of {all} bodies", group(bodies.len())) };
        widgets::results_note(ui, "exploration.recent", "Each body by its latest scan or mapping, from this visit and earlier ones; mapping a body brings it back to the top.", "", &shown);
    }
    widgets::page_gap(ui);

    let selected = selected_in(st.selected_body, sys.address).and_then(|id| sys.bodies.get(&id)).filter(|b| !recent || bodies.iter().any(|row| row.id == b.id));
    match selected {
        // Wide windows: the table with the body's details beside it, kept in view as the page scrolls past the
        // table (never below its end); narrow: details first, scrolled into view when a body is picked.
        // (The narrow table and the details need SIDE_BY_SIDE; Newest First's Last scan column that much more.)
        Some(b) if ui.available_width() >= SIDE_BY_SIDE + if recent { SCAN_W_NARROW } else { 0.0 } => {
            ui.horizontal_top(|ui| {
                let tw = ui.available_width() - DETAIL_W - GAP;
                let table = ui
                    .vertical(|ui| {
                        ui.set_width(tw);
                        bodies_panel(ui, sys, &bodies, st, high_value, populated);
                    })
                    .response
                    .rect;
                ui.add_space(GAP - ui.spacing().item_spacing.x);
                ui.vertical(|ui| {
                    ui.set_width(DETAIL_W);
                    let key = ui.id().with("detail-height");
                    let height: f32 = ui.data(|d| d.get_temp(key)).unwrap_or(0.0);
                    let top = ui.cursor().top();
                    let down = (ui.clip_rect().top() + space::S8 - top).min(table.bottom() - top - height).max(0.0);
                    ui.add_space(down);
                    let card = ui.scope(|ui| body_detail(ui, sys, b, st, high_value, populated)).response.rect;
                    ui.data_mut(|d| d.insert_temp(key, card.height()));
                    st.reveal = false;
                });
            });
        }
        Some(b) => {
            let card = ui.scope(|ui| body_detail(ui, sys, b, st, high_value, populated)).response.rect;
            if std::mem::take(&mut st.reveal) {
                ui.scroll_to_rect(card, Some(Align::TOP));
            }
            widgets::page_gap(ui);
            bodies_panel(ui, sys, &bodies, st, high_value, populated);
        }
        None => bodies_panel(ui, sys, &bodies, st, high_value, populated),
    }
    signals_panel(ui, sys, here);
}

/// The system: its name to copy, what became of its data, the bodies scanned of those the discovery scan found, and its
/// signals. True when "Back to the current system" is clicked.
fn system_card(ui: &mut Ui, sys: &SystemScan, here: bool, away: bool) -> bool {
    let mut back = false;
    widgets::card_with(
        ui,
        "System",
        |ui| {
            status_badge(ui, sys);
        },
        |ui| {
            heading_name(ui, &sys.name);
            ui.label(role::SECONDARY.text(where_line(Some(sys), here)));
            widgets::block_gap(ui);
            let scanned = sys.scanned_bodies();
            match sys.fss_body_count.filter(|n| *n > 0) {
                Some(total) => {
                    let all = if sys.all_bodies_found { " · all found" } else { "" };
                    widgets::meter(ui, "Bodies scanned", &format!("{scanned} of {total}{all}"), scanned as f32 / total as f32, None);
                }
                None => widgets::kv_line(ui, "Bodies scanned", AMOUNT.text(scanned.to_string())),
            }
            widgets::block_gap(ui);
            let bio = sys.bio_signal_total();
            let geo: u32 = sys.bodies.values().map(|b| b.geo_signals).sum();
            let (bio_text, geo_text) = (bio.to_string(), geo.to_string());
            let other = sys.fss_non_body_count.map(|n| (n, n.to_string()));
            let mut figures = vec![
                Figure::new(&bio_text, "Biological").zero(bio == 0).tip("Biological signals on its bodies"),
                Figure::new(&geo_text, "Geological").zero(geo == 0).tip("Geological signals on its bodies"),
            ];
            if let Some((n, text)) = &other {
                figures.push(Figure::new(text, "Non-body signals").zero(*n == 0).tip("What the discovery scan found besides bodies: stations, carriers and other signal sources"));
            }
            widgets::figure_row(ui, &figures);
            if away {
                widgets::block_gap(ui);
                back = widgets::card_footer(ui, "", "Back to the current system");
            }
        },
    );
    back
}

/// What the system's data is worth now and with every planet mapped, how many planets are mapped, and what isn't sold
/// when that differs; the footer says what you hold unsold everywhere. Returns the tab its link goes to, when clicked.
fn value_card(ui: &mut Ui, gs: &GameState, sys: &SystemScan) -> Option<Tab> {
    let mut to = None;
    widgets::card(ui, "Value", |ui| {
        let v = sys.value();
        widgets::hero(ui, &short_credits(v), &format!("{}, estimated from your scans", widgets::credits(v)), None);
        widgets::block_gap(ui);
        let potential = short_credits(sys.potential_value());
        let planets = sys.bodies.values().filter(|b| b.kind == BodyKind::Planet && b.has_scan).count();
        let mapped = sys.bodies.values().filter(|b| b.kind == BodyKind::Planet && b.mapped).count();
        let mapped_text = format!("{mapped} / {planets}");
        let unsold = sys.unsold_value();
        let unsold_text = short_credits(unsold);
        let mut figures = vec![
            Figure::new(&potential, "If all mapped").tip("What it would be worth with every planet mapped with the Detailed Surface Scanner"),
            Figure::new(&mapped_text, "Planets mapped").zero(mapped == 0).tip("Planets you've mapped, of those you've scanned"),
        ];
        if unsold != v {
            figures.push(Figure::new(&unsold_text, "Not sold yet").zero(unsold == 0).tip("What you scanned or mapped here since its data was last sold"));
        }
        widgets::figure_row(ui, &figures);
        widgets::block_gap(ui);
        let ex = &gs.exploration;
        let n = ex.unsold().count();
        to = if n > 0 {
            let note = format!("{} unsold in {}", short_credits(ex.unsold_value()), count(n, "system", "systems"));
            widgets::card_footer(ui, &note, "Unsold data").then_some(Tab::Unsold)
        } else {
            widgets::card_footer(ui, "Nothing unsold", "History").then_some(Tab::History)
        };
    });
    to
}

/// How many bodies "Worth the most" lists.
const WORTH_ROWS: usize = 4;
/// Space above and below a row of a list in a card.
const LIST_PAD: f32 = 8.0;

/// What a body is worth to you: a planet once mapped, anything else as scanned.
fn worth(b: &Body) -> i64 {
    b.value.mapped.max(b.value.current)
}

/// The bodies worth the most here, planets at what they pay once mapped: where the system's value is.
fn worth_card(ui: &mut Ui, sys: &SystemScan, bodies: &[&Body]) {
    let mut best: Vec<&Body> = bodies.iter().copied().filter(|b| b.has_scan && matches!(b.kind, BodyKind::Star | BodyKind::Planet)).collect();
    best.sort_by_key(|b| std::cmp::Reverse(worth(b)));
    best.truncate(WORTH_ROWS);
    widgets::card(ui, "Worth the most", |ui| {
        if best.is_empty() {
            ui.label(role::SECONDARY.text("Nothing scanned here yet."));
            return;
        }
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for (i, b) in best.iter().enumerate() {
                if i > 0 {
                    widgets::hairline(ui);
                }
                ui.add_space(LIST_PAD);
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(VALUE.text(short_credits(worth(b))));
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            let state = match (b.kind, b.mapped) {
                                (BodyKind::Planet, true) => " · mapped",
                                (BodyKind::Planet, false) => " · if mapped",
                                _ => "",
                            };
                            two_lines(ui, b.short_name(&sys.name), &format!("{}{state}", type_label(b)));
                        });
                    });
                });
                ui.add_space(LIST_PAD);
            }
        });
        widgets::block_gap(ui);
        widgets::card_footer(ui, "Planets at what they pay once mapped", "");
    });
}

/// How Current system orders its bodies and, in Newest First, which it shows: a [`widgets::filter_card`] as History
/// and Find valuable bodies have, the order first. `bodies` are every body of the system, for the Type list.
fn order_card(ui: &mut Ui, st: &mut ExplorationUi, bodies: &[&Body]) {
    let f = &mut st.recent_filters;
    widgets::filter_card(ui, |c| {
        c.field("Order", "System Map lists moons under their planet; Newest First puts the latest scan or mapping first, with what it was and when", |ui| {
            widgets::segmented(ui, &mut st.body_order, &[(BodyOrder::SystemMap, "System Map"), (BodyOrder::NewestFirst, "Newest First")]);
        });
        if st.body_order != BodyOrder::NewestFirst {
            return;
        }
        c.field("Show", "", |ui| {
            widgets::segmented(ui, &mut f.mapping, &[(MappingFilter::All, "All bodies"), (MappingFilter::Unmapped, "Unmapped planets"), (MappingFilter::Mapped, "Mapped")]);
        });
        c.field("Type", "What the body is, as the table names it", |ui| {
            let kinds: std::collections::BTreeSet<String> = bodies.iter().map(|b| type_label(b)).collect();
            let shown = f.body_type.clone().unwrap_or_else(|| "All types".to_string());
            widgets::select(ui, "recent-body-type", &shown, 200.0, |ui| {
                ui.selectable_value(&mut f.body_type, None, "All types");
                for kind in kinds {
                    ui.selectable_value(&mut f.body_type, Some(kind.clone()), kind);
                }
            });
        });
        c.field("Value at least", "What it's worth as scanned; Any for no limit", |ui| widgets::limit_field(ui, &mut f.min_value, 10_000_000.0, Steps::By(10_000.0), 0, " Cr"));
        c.field("If mapped at least", "Planets only: what it pays once mapped; Any for no limit", |ui| widgets::limit_field(ui, &mut f.min_mapped_value, 10_000_000.0, Steps::By(100_000.0), 0, " Cr"));
        c.field("Distance up to", "From the arrival star; Any for no limit", |ui| widgets::limit_field(ui, &mut f.max_distance, 100_000.0, Steps::By(100.0), 0, " ls"));
        c.field("Gravity up to", "Any for no limit", |ui| widgets::limit_field(ui, &mut f.max_gravity, 10.0, Steps::By(0.1), 2, " g"));
        c.field("Temperature up to", "Any for no limit", |ui| widgets::limit_field(ui, &mut f.max_temperature, 10_000.0, Steps::By(10.0), 0, " K"));
        if *f != RecentFilters::default() {
            c.action(|ui| {
                if widgets::ghost_button(ui, "Reset filters").clicked() {
                    *f = RecentFilters::default();
                }
            });
        }
    });
}

/// The system's bodies in a table, with what its values mean under it.
fn bodies_panel(ui: &mut Ui, sys: &SystemScan, bodies: &[&Body], st: &mut ExplorationUi, high_value: i64, populated: Option<bool>) {
    let note = match st.body_order {
        BodyOrder::SystemMap => "In system-map order, moons under their planet. Pick one to see everything known about it.",
        BodyOrder::NewestFirst => "The latest scan or mapping first, with what it was and when. Pick one to see everything known about it.",
    };
    widgets::panel(ui, "Bodies", note, |_| {}, |ui| {
        if bodies.is_empty() {
            empty(ui, icon::FUNNEL, "No matching bodies", "Change or reset the filters to see more bodies.");
            return;
        }
        body_table(ui, sys, bodies, st, high_value, populated);
        ui.add_space(space::S12);
        footnote(ui, &format!("Values are estimated from your scans. Those worth at least {} (Settings › High-value body) are in bold.", short_credits(high_value)));
    });
}

/// What kind of signal source a signal is, in the order the kinds are listed: the few notable ones first, the
/// many carriers last.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum SignalKind {
    Station,
    Installation,
    Megaship,
    Combat,
    Extraction,
    Unidentified,
    Beacon,
    Titan,
    Other,
    SquadronCarrier,
    FleetCarrier,
}

impl SignalKind {
    /// From the signal's type in the journal.
    fn of(s: &FssSignal) -> SignalKind {
        match s.kind.as_deref().unwrap_or_default() {
            "FleetCarrier" => SignalKind::FleetCarrier,
            "SquadronCarrier" => SignalKind::SquadronCarrier,
            "Megaship" | "StationMegaShip" => SignalKind::Megaship,
            "Installation" => SignalKind::Installation,
            "Combat" => SignalKind::Combat,
            "ResourceExtraction" => SignalKind::Extraction,
            "USS" => SignalKind::Unidentified,
            "NavBeacon" | "TouristBeacon" => SignalKind::Beacon,
            "Titan" => SignalKind::Titan,
            k if k.starts_with("Station") || k == "Outpost" => SignalKind::Station,
            // Older journals give no type: a station or carrier says it's one, and a carrier's name ends in its callsign.
            "" if s.is_station => {
                if split_callsign(&s.name).is_some() {
                    SignalKind::FleetCarrier
                } else {
                    SignalKind::Station
                }
            }
            _ if s.uss_type.is_some() => SignalKind::Unidentified,
            _ => SignalKind::Other,
        }
    }

    fn label(self) -> &'static str {
        match self {
            SignalKind::Station => "Stations",
            SignalKind::Installation => "Installations",
            SignalKind::Megaship => "Megaships",
            SignalKind::Combat => "Conflict zones",
            SignalKind::Extraction => "Resource extraction sites",
            SignalKind::Unidentified => "Unidentified signal sources",
            SignalKind::Beacon => "Beacons",
            SignalKind::Titan => "Titans",
            SignalKind::Other => "Other signals",
            SignalKind::SquadronCarrier => "Squadron carriers",
            SignalKind::FleetCarrier => "Fleet carriers",
        }
    }

    fn icon(self) -> &'static str {
        match self {
            SignalKind::Station => icon::BUILDINGS,
            SignalKind::Installation => icon::FACTORY,
            SignalKind::Megaship => icon::SHIPPING_CONTAINER,
            SignalKind::Combat => icon::CROSSHAIR,
            SignalKind::Extraction => icon::DIAMOND,
            SignalKind::Unidentified => icon::QUESTION,
            SignalKind::Beacon => icon::LIGHTHOUSE,
            SignalKind::Titan => icon::ALIEN,
            SignalKind::Other => icon::BROADCAST,
            SignalKind::SquadronCarrier => icon::USERS_THREE,
            SignalKind::FleetCarrier => icon::ANCHOR,
        }
    }

    /// Carriers and megaships move; conflict zones and unidentified sources end.
    fn comes_and_goes(self) -> bool {
        matches!(self, SignalKind::FleetCarrier | SignalKind::SquadronCarrier | SignalKind::Megaship | SignalKind::Combat | SignalKind::Unidentified)
    }
}

/// A fleet carrier's signal name ends in its callsign ("BLUESTAR HAVEN [ROTV] T9V-NQH"): the name before it, and
/// the callsign.
fn split_callsign(name: &str) -> Option<(&str, &str)> {
    let (head, last) = name.trim_end().rsplit_once(' ')?;
    let head = head.trim_end();
    let b = last.as_bytes();
    let callsign = b.len() == 7 && b.iter().enumerate().all(|(i, c)| if i == 3 { *c == b'-' } else { c.is_ascii_uppercase() || c.is_ascii_digit() });
    (callsign && !head.is_empty()).then_some((head, last))
}

/// A station's kind from its signal's type: "StationCoriolis" is a Coriolis starport.
fn station_kind(kind: &str) -> String {
    match kind {
        "StationCoriolis" => "Coriolis starport".into(),
        // Both kinds report themselves as Orbis starports when you dock.
        "StationONeilOrbis" | "StationONeilCylinder" => "Orbis starport".into(),
        "StationBernalSphere" => "Ocellus starport".into(),
        "StationAsteroid" => "Asteroid base".into(),
        "Outpost" => "Outpost".into(),
        k => nexus_data::names::split_camel(k.trim_start_matches("Station")),
    }
}

/// What a signal is called, and a detail to show beside it.
fn signal_text(s: &FssSignal, kind: SignalKind) -> (String, String) {
    let t = s.kind.as_deref().unwrap_or_default();
    let faction = || s.faction.clone().filter(|f| !f.is_empty() && !f.starts_with('$')).unwrap_or_default();
    match kind {
        SignalKind::FleetCarrier => split_callsign(&s.name).map_or_else(|| (s.name.clone(), String::new()), |(n, c)| (n.to_string(), c.to_string())),
        SignalKind::SquadronCarrier => s.name.split_once(" | ").map_or_else(|| (s.name.clone(), String::new()), |(n, tag)| (n.trim().to_string(), tag.trim().to_string())),
        SignalKind::Station => (s.name.clone(), station_kind(t)),
        SignalKind::Megaship => (s.name.clone(), if t == "StationMegaShip" { "dockable".into() } else { String::new() }),
        SignalKind::Unidentified => {
            let threat = s.threat.map(|n| format!("threat {n}")).unwrap_or_default();
            (s.uss_type.clone().unwrap_or_else(|| s.name.clone()), [threat, faction()].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" · "))
        }
        SignalKind::Combat => (s.name.clone(), faction()),
        SignalKind::Other if !t.is_empty() => (s.name.clone(), nexus_data::names::split_camel(t)),
        _ => (s.name.clone(), String::new()),
    }
}

/// The system's signal sources (stations, carriers, megaships, conflict zones…), by kind, each name with its copy
/// button. Signals are kept across visits, so those not seen on the latest one say when they were. `here`: the system
/// you're in.
fn signals_panel(ui: &mut Ui, sys: &SystemScan, here: bool) {
    if sys.signals.is_empty() {
        return;
    }
    let fresh = |s: &FssSignal| s.ts.0 >= sys.last_visit.0;
    let mut groups: BTreeMap<SignalKind, Vec<&FssSignal>> = BTreeMap::new();
    for s in &sys.signals {
        groups.entry(SignalKind::of(s)).or_default().push(s);
    }
    // Seen on this visit first, then by name.
    for list in groups.values_mut() {
        list.sort_by(|a, b| fresh(b).cmp(&fresh(a)).then_with(|| widgets::cmp_text(&a.name, &b.name)));
    }
    let earlier = sys.signals.iter().filter(|s| !fresh(s)).count();
    let n = sys.signals.len();
    let sources = count(n, "signal source", "signal sources");
    let visit = if here { "this visit" } else { "your last visit" };
    let note = if earlier > 0 { format!("{sources} · {} seen {visit}", n - earlier) } else { sources };
    let older = if earlier > 0 {
        let time = if here { "this time" } else { "on your last visit" };
        format!(" The list keeps what earlier visits saw: carriers come and go, so the {earlier} not seen {time} show when they were.")
    } else {
        String::new()
    };
    widgets::page_gap(ui);
    widgets::panel(ui, &format!("Signals in {}", sys.name), &note, |_| {}, |ui| {
        // The few of a kind side by side; a long list (the carriers of a busy system) across the panel.
        let groups: Vec<(SignalKind, Vec<&FssSignal>)> = groups.into_iter().collect();
        let few: Vec<&(SignalKind, Vec<&FssSignal>)> = groups.iter().filter(|(_, list)| list.len() <= FEW).collect();
        let mut first = few.is_empty();
        if !few.is_empty() {
            widgets::masonry(ui, 4, 230.0, &few, |ui, g| signal_group(ui, g.0, &g.1, sys, here));
        }
        for (kind, list) in groups.iter().filter(|(_, list)| list.len() > FEW) {
            if !std::mem::take(&mut first) {
                widgets::block_gap(ui);
            }
            signal_group(ui, *kind, list, sys, here);
        }
        widgets::block_gap(ui);
        footnote(
            ui,
            &format!("From your journal: the game lists a system's signal sources as you enter or drop out of supercruise there, and the Full Spectrum Scanner (FSS) adds what it finds.{older}"),
        );
    });
}

/// Signals of a kind listed side by side; more go across the panel.
const FEW: usize = 8;

/// One kind of signal source: its name and how many, then each signal with its copy button, in as many columns as fit.
fn signal_group(ui: &mut Ui, kind: SignalKind, list: &[&FssSignal], sys: &SystemScan, here: bool) {
    const MIN_W: f32 = 250.0;
    const GAP_X: f32 = 16.0;
    const ROW_H: f32 = 30.0;
    ui.label(role::CARD_TITLE.text(format!("{}  {} · {}", kind.icon(), kind.label(), list.len())));
    ui.add_space(space::S4);
    let rows = |ui: &mut Ui| {
        let avail = ui.available_width();
        let cols = (((avail + GAP_X) / (MIN_W + GAP_X)).floor() as usize).clamp(1, 5);
        let w = (avail - GAP_X * (cols as f32 - 1.0)) / cols as f32;
        ui.spacing_mut().item_spacing.y = 0.0;
        for row in list.chunks(cols) {
            // A name too long for its column wraps, and its row grows with it (a band as tall as its tallest cell).
            let texts: Vec<egui::text::LayoutJob> = row.iter().map(|s| signal_text_job(ui.painter(), s, kind, sys, w - SIGNAL_COPY_W)).collect();
            let tallest = texts.iter().map(|j| ui.painter().layout_job(j.clone()).size().y).fold(0.0, f32::max);
            let h = (tallest + 10.0).max(ROW_H).ceil();
            let (band, _) = ui.allocate_exact_size(Vec2::new(avail, h), Sense::hover());
            for (j, (s, text)) in row.iter().zip(texts).enumerate() {
                let rect = egui::Rect::from_min_size(egui::pos2(band.left() + j as f32 * (w + GAP_X), band.top()), Vec2::new(w, h));
                let mut cell = ui.new_child(egui::UiBuilder::new().id_salt(("signal", sys.address, &s.key)).max_rect(rect).layout(Layout::left_to_right(Align::Center)));
                signal_row(&mut cell, s, kind, sys, here, text);
            }
        }
    };
    if list.len() > FEW {
        // A busy system's carriers run to a hundred and more: a few rows, the rest scroll inside the panel, so the page
        // under it isn't pushed screens down. Fixed salt per kind so jumping systems doesn't leak persisted ScrollArea
        // states into ui-state.ron.
        widgets::capped_list(ui, ("signals", kind.label()), LONG_ROWS * ROW_H, rows);
    } else {
        ui.scope(rows);
    }
}

/// Rows a long kind of signal shows before it scrolls.
const LONG_ROWS: f32 = 5.0;

/// A signal's copy button and the space before it: what a row's text doesn't get of its column.
const SIGNAL_COPY_W: f32 = 26.0 + space::S4;

/// A signal's name and detail as [`signal_row`] writes them, wrapped at `width`: the detail beside the name when both fit
/// on one line, else on a line of its own under it, so a station's type or a carrier's callsign isn't broken in half;
/// a name longer than the line wraps whole words.
fn signal_text_job(p: &egui::Painter, s: &FssSignal, kind: SignalKind, sys: &SystemScan, width: f32) -> egui::text::LayoutJob {
    let fresh = s.ts.0 >= sys.last_visit.0;
    let (title, mut detail) = signal_text(s, kind);
    if !fresh {
        let when = format!("seen\u{a0}{}", s.ts.to_local_string("%d\u{a0}%b"));
        detail = if detail.is_empty() { when } else { format!("{detail} · {when}") };
    }
    let job = |sep: &str| {
        let mut job = egui::text::LayoutJob::default();
        job.append(&title, 0.0, role::BODY.with_color(if fresh { pal::TEXT } else { pal::DIM }).format());
        if !detail.is_empty() {
            job.append(&format!("{sep}{detail}"), 0.0, role::SECONDARY.format());
        }
        job.wrap.max_width = width.max(40.0);
        job
    };
    let one = job("  ");
    let mut whole = one.clone();
    whole.wrap.max_width = f32::INFINITY;
    if detail.is_empty() || p.layout_job(whole).size().x <= width { one } else { job("\n") }
}

/// One signal: its name and a detail (`text`, [`signal_text_job`]), dim when it wasn't seen on the latest visit (with
/// when it was), and its copy button at the right. Its tooltip says when it was seen.
fn signal_row(ui: &mut Ui, s: &FssSignal, kind: SignalKind, sys: &SystemScan, here: bool, text: egui::text::LayoutJob) {
    let fresh = s.ts.0 >= sys.last_visit.0;
    let seen = s.ts.to_local_string("%d %b %H:%M");
    let tip = match (fresh, here) {
        (true, true) => format!("Seen this visit, {seen}."),
        (true, false) => format!("Seen on your last visit, {seen}."),
        (false, _) if kind.comes_and_goes() => format!("Last seen {seen}, on an earlier visit: it may be gone since."),
        (false, _) => format!("Last seen {seen}, on an earlier visit."),
    };
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = space::S4;
        widgets::copy_icon(ui, &s.name);
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
            ui.add(egui::Label::new(text).wrap()).on_hover_text(format!("{}\n{tip}", s.name));
        });
    });
}

/// Root-first chain of body IDs (parents reversed, then self) — sorts bodies into tree order.
fn tree_key(b: &Body) -> Vec<u32> {
    let mut key: Vec<u32> = b.parents.iter().rev().map(|(_, id)| *id).collect();
    key.push(b.id);
    key
}

/// Nesting depth for indentation: planets/stars in the parent chain (barycentres don't indent).
fn depth(b: &Body) -> usize {
    b.parents.iter().filter(|(k, _)| k != "Null").count().saturating_sub(1)
}

fn type_label(b: &Body) -> String {
    match b.kind {
        BodyKind::Star => nexus_data::exploration::star_description(b.star_type.as_deref().unwrap_or("?")),
        BodyKind::Planet => nexus_data::exploration::short_planet_class(b.planet_class.as_deref().unwrap_or("?")).to_string(),
        BodyKind::Ring => "Ring".into(),
        BodyKind::BeltCluster => "Belt cluster".into(),
        BodyKind::Barycentre => "Barycentre".into(),
        BodyKind::Unknown => "Unscanned".into(),
    }
}

/// A tag's colour for why a body is worth a look: the accent for a first discovery (yours once you sell its data),
/// yellow for Guardian or Thargoid signals (approach with care), neutral for what makes it valuable or worth landing
/// on, dim for curiosities.
fn interest_color(i: Interest) -> Color32 {
    match i {
        Interest::FirstDiscovery => pal::ACCENT,
        Interest::GuardianOrThargoid => pal::WARN,
        Interest::EarthLike
        | Interest::WaterWorld
        | Interest::AmmoniaWorld
        | Interest::Terraformable
        | Interest::GasGiantLife
        | Interest::HighValue
        | Interest::LandableAtmosphere
        | Interest::FirstFootfallOpportunity => pal::TEXT,
        _ => pal::DIM,
    }
}

/// Gravity on a landable body above which landing needs care, and above which it's dangerous, in g.
const HIGH_G: f64 = 1.5;
const VERY_HIGH_G: f64 = 2.5;

/// Whether the values count the first-logged bonus (5×) for a body's species. A system not known to be unpopulated
/// (`populated` None) gets none: a populated one never paid it.
fn first_logged_bonus(b: &Body, populated: Option<bool>) -> bool {
    nexus_data::bio_predict::first_logged_bonus_likely(b.was_footfalled, populated != Some(false), None)
}

/// Why a body's values leave out a first-logged bonus it may have: whether its system is populated isn't known.
fn bonus_unknown(b: &Body, sys: &SystemScan, populated: Option<bool>) -> Option<String> {
    (populated.is_none() && nexus_data::bio_predict::first_logged_bonus_likely(b.was_footfalled, false, None))
        .then(|| format!("Without the first-logged bonus (5×): the galaxy database doesn't say whether {} is populated, and a populated system never pays it", sys.name))
}

/// What's notable about a body, as tags (text, colour, tooltip): whether you can land there (green once you've walked
/// there), a gravity to mind, its signals, and why it's worth a look.
fn body_tags(b: &Body, sys: &SystemScan, high_value: i64, populated: Option<bool>) -> Vec<(String, Color32, String)> {
    let interests = interesting(b, sys, high_value);
    let mut out = Vec::new();
    if b.footfall {
        out.push(("Walked".to_string(), pal::GOOD, "You have walked here".to_string()));
    } else if b.landable && !interests.contains(&Interest::LandableAtmosphere) {
        out.push(("Landable".to_string(), pal::TEXT, String::new()));
    }
    if let Some(g) = b.gravity_g().filter(|g| b.landable && *g > HIGH_G) {
        let (word, color, tip) = if g > VERY_HIGH_G {
            ("Very high gravity", pal::BAD, format!("{g:.2} g: landing and walking here are dangerous"))
        } else {
            ("High gravity", pal::WARN, format!("{g:.2} g: land with care"))
        };
        out.push((format!("{} {word}", icon::WARNING), color, tip));
    }
    if b.bio_signals > 0 {
        let bonus = first_logged_bonus(b, populated);
        let v = b.predicted_value(bonus);
        let text = if v > 0 { format!("{} {} ≈{}", icon::PLANT, b.bio_signals, nexus_data::names::compact_credits(v)) } else { format!("{} {}", icon::PLANT, b.bio_signals) };
        let mut tip = count(b.bio_signals as usize, "biological signal", "biological signals");
        if v > 0 {
            let first = if bonus { ", with the first-logged bonus (5×) where it's likely" } else { "" };
            tip.push_str(&format!(": about {} at Vista Genomics, each predicted species weighed by its chance{first}", short_credits(v)));
            if let Some(why) = bonus_unknown(b, sys, populated) {
                tip.push_str(&format!(". {why}"));
            }
        }
        let likely: Vec<String> = b.likely_species().iter().map(|p| format!("{} ({:.0}%)", p.species, p.likelihood * 100.0)).collect();
        if !likely.is_empty() {
            tip.push_str(&format!("\n\n{}", likely.join("\n")));
        }
        out.push((text, pal::TEXT, tip));
    }
    if b.geo_signals > 0 {
        out.push((format!("{} {}", icon::MOUNTAINS, b.geo_signals), pal::TEXT, count(b.geo_signals as usize, "geological signal", "geological signals")));
    }
    for i in interests.into_iter().filter(|i| !matches!(i, Interest::BioSignals | Interest::GeoSignals)) {
        out.push((i.label().to_string(), interest_color(i), String::new()));
    }
    out
}

/// Room the bodies table needs for its gravity and temperature columns and room for its tags; narrower (beside a body's
/// details too), gravity and temperature go under each body's name.
const BODIES_WIDE: f32 = 960.0;
/// How far a moon is indented under its planet, per level.
const INDENT: f32 = 14.0;

/// The bodies, one a row: name over kind, distance, value now and once mapped, gravity, temperature and what's notable,
/// the row as tall as its tags need. A click picks a body; a second click puts it back.
fn body_table(ui: &mut Ui, sys: &SystemScan, bodies: &[&Body], st: &mut ExplorationUi, high_value: i64, populated: Option<bool>) {
    // Newest First adds a Last scan column after the body's name, and lists moons as the rest, without the tree.
    let recent = st.body_order == BodyOrder::NewestFirst;
    let lead = if recent { 1 } else { 0 };
    let wide = ui.available_width() >= BODIES_WIDE + if recent { SCAN_W } else { 0.0 };
    let tags: Vec<Vec<(String, Color32, String)>> = bodies.iter().map(|b| body_tags(b, sys, high_value, populated)).collect();
    let ctx = ui.ctx().clone();
    let year = nexus_journal::Timestamp::now().to_local_string("%Y");
    let id = match (wide, recent) {
        (true, false) => "exploration-bodies",
        (false, false) => "exploration-bodies-narrow",
        (true, true) => "exploration-bodies-recent",
        (false, true) => "exploration-bodies-recent-narrow",
    };
    widgets::table(ui, id, |t| {
        let mut t = t.vscroll(false).sense(Sense::click()).column(Column::exact(180.0).clip(true));
        if recent {
            t = t.column(Column::exact(if wide { SCAN_W } else { SCAN_W_NARROW }));
        }
        t = t.column(Column::exact(80.0)).column(Column::exact(92.0)).column(Column::exact(100.0));
        if wide {
            t = t.column(Column::exact(68.0)).column(Column::exact(68.0));
        }
        t.column(widgets::flex_column(160.0))
            .header(HEAD, |mut h| {
                h.col(|ui| th(ui, "Body"));
                if recent {
                    h.col(|ui| th(ui, "Last scan"));
                }
                h.col(|ui| widgets::right(ui, |ui| th(ui, "Distance")));
                h.col(|ui| widgets::right(ui, |ui| th(ui, "Value")));
                h.col(|ui| widgets::right(ui, |ui| th(ui, "If mapped")));
                if wide {
                    h.col(|ui| widgets::right(ui, |ui| th(ui, "Gravity")));
                    h.col(|ui| widgets::right(ui, |ui| th(ui, "Temp")));
                }
                h.col(|ui| {
                    ui.add_space(TAGS_LEAD);
                    th(ui, "Notes");
                });
            })
            .body(|body| {
                let notes = if wide { 6 } else { 4 } + lead;
                let width = body.widths().get(notes).copied().unwrap_or(160.0) - TAGS_LEAD;
                let heights: Vec<f32> = tags.iter().map(|t| (widgets::badge_wrap_height(&ctx, t.iter().map(|(s, _, _)| s.as_str()), width) + 2.0 * space::S12).max(ROW)).collect();
                body.heterogeneous_rows(heights.into_iter(), |mut row| {
                    let i = row.index();
                    let b = bodies[i];
                    row.set_selected(st.selected_body == Some((sys.address, b.id)));
                    let gravity = b.gravity_g().map(|g| format!("{g:.2} g"));
                    let temp = b.temperature_k.map(|k| format!("{} K", widgets::grouped(k, 0)));
                    row.col(|ui| {
                        let mut under = type_label(b);
                        if !wide {
                            for x in [&gravity, &temp].into_iter().flatten() {
                                under = format!("{under} · {x}");
                            }
                        }
                        body_cell(ui, sys, b, &under, !recent);
                    });
                    if recent {
                        row.col(|ui| {
                            if let Some(scan) = b.recent_scan {
                                scan_cell(ui, scan, &year, !wide);
                            }
                        });
                    }
                    row.col(|ui| num(ui, NUM.text(format!("{} ls", widgets::grouped(b.distance_ls, 0)))));
                    row.col(|ui| num(ui, amount(b.value.current, high_value)));
                    row.col(|ui| {
                        if b.kind == BodyKind::Planet {
                            if b.mapped {
                                num(ui, NUM.with_color(pal::GOOD).text(format!("{} Mapped", icon::CHECK)));
                            } else {
                                num(ui, amount(b.value.mapped, high_value));
                            }
                        }
                    });
                    if wide {
                        row.col(|ui| {
                            if let Some(g) = &gravity {
                                num(ui, NUM.text(g));
                            }
                        });
                        row.col(|ui| {
                            if let Some(k) = &temp {
                                num(ui, NUM.text(k));
                            }
                        });
                    }
                    row.col(|ui| {
                        ui.add_space(TAGS_LEAD);
                        widgets::badge_wrap_tips(ui, tags[i].iter().map(|(s, c, tip)| (s.as_str(), *c, tip.as_str())));
                    });
                    if row.response().clicked() {
                        let key = (sys.address, b.id);
                        st.selected_body = if st.selected_body == Some(key) { None } else { Some(key) };
                        st.reveal = st.selected_body.is_some();
                    }
                });
            });
    });
}

/// An amount in a table: in bold when it's at least the high-value amount set in Settings, dim when it's nothing.
fn amount(v: i64, high_value: i64) -> RichText {
    let text = short_credits(v);
    if v == 0 {
        NUM.with_color(pal::DIM).text(text)
    } else if v >= high_value {
        VALUE.text(text)
    } else {
        NUM.text(text)
    }
}

/// Width of Newest First's Last scan column: a badge and a day with its time; narrower, the badge over the time.
const SCAN_W: f32 = 160.0;
const SCAN_W_NARROW: f32 = 100.0;
/// The date in the Last scan column.
const WHEN: Role = role::SECONDARY.tabular();

/// What the last scan of a body was, as a badge (green for a DSS mapping, neutral for a scan), and when: day and time
/// this year, the day in another.
fn scan_cell(ui: &mut Ui, scan: ScanActivity, year: &str, stacked: bool) {
    let (text, what, color) = match scan.kind {
        ScanActivityKind::Scan => ("FSS", "Full Spectrum Scanner scan", pal::TEXT),
        ScanActivityKind::AutoScan => ("Auto", "Automatic scan: the body was close enough to scan itself", pal::TEXT),
        ScanActivityKind::Basic => ("Basic", "Basic scan, from targeting the body", pal::DIM),
        ScanActivityKind::Mapping => ("DSS", "Mapped with the Detailed Surface Scanner", pal::GOOD),
    };
    let when = if scan.time.to_local_string("%Y") == year { scan.time.to_local_string("%d %b %H:%M") } else { scan.time.to_local_string("%d %b %Y") };
    let tip = format!("{what}, {}", scan.time.to_local_string("%A %-d %B %Y, %H:%M:%S"));
    let add = |ui: &mut Ui| {
        badge(ui, text, color).on_hover_text(&tip);
        ui.label(WHEN.text(&when)).on_hover_text(&tip);
    };
    if stacked {
        // A block as tall as its two lines, so the row's layout centres it, as it does a name over its kind.
        let line = |r: Role| ui.ctx().fonts_mut(|f| f.row_height(&r.font()));
        let h = line(role::LABEL.semibold()) + 2.0 * space::S4 + space::S4 + line(WHEN);
        ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), h), Layout::top_down(Align::Min), |ui| {
            ui.spacing_mut().item_spacing.y = space::S4;
            add(ui);
        });
    } else {
        ui.spacing_mut().item_spacing.x = space::S8;
        add(ui);
    }
}

/// A body's name over what it is; in the tree (`tree`), a moon indented under its planet with an elbow before it.
fn body_cell(ui: &mut Ui, sys: &SystemScan, b: &Body, under: &str, tree: bool) {
    let d = if tree { depth(b).min(4) } else { 0 };
    let mut name = egui::text::LayoutJob::default();
    if d > 0 {
        ui.add_space(d as f32 * INDENT);
        name.append(&format!("{} ", icon::ARROW_ELBOW_DOWN_RIGHT), 0.0, role::BODY.with_color(pal::DIM).format());
    }
    name.append(b.short_name(&sys.name), 0.0, NAME.format());
    two_lines_job(ui, name, under);
}

/// Everything the scans say about a body: what it is and its tags, its value, its physical facts, then its signals,
/// biology, predicted species, materials and rings.
fn body_detail(ui: &mut Ui, sys: &SystemScan, b: &Body, st: &mut ExplorationUi, high_value: i64, populated: Option<bool>) {
    let mut close = false;
    widgets::card_with(
        ui,
        "Body",
        |ui| close = widgets::icon_button(ui, icon::X, "Close").clicked(),
        |ui| {
            // The name as the system map shows it; its copy button copies the whole name, with the system's.
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = space::S4;
                ui.label(role::HEADING.text(b.short_name(&sys.name)));
                widgets::copy_button(ui, &b.name).on_hover_text(format!("Copy {}", b.name));
            });
            ui.label(role::SECONDARY.text(type_label(b)));
            let tags = body_tags(b, sys, high_value, populated);
            if !tags.is_empty() {
                ui.add_space(space::S8);
                widgets::badge_wrap_tips(ui, tags.iter().map(|(t, c, tip)| (t.as_str(), *c, tip.as_str())));
            }
            widgets::block_gap(ui);
            let now = short_credits(b.value.current);
            let mapped = short_credits(b.value.mapped);
            let mut figures = vec![Figure::new(&now, "Value now").zero(b.value.current == 0)];
            if b.kind == BodyKind::Planet && !b.mapped {
                figures.push(Figure::new(&mapped, "If mapped").zero(b.value.mapped == 0));
            }
            widgets::figure_row(ui, &figures);
            widgets::block_gap(ui);
            widgets::facts(ui, body_facts(b));
            if !b.signals.is_empty() {
                section(ui, "Signals");
                widgets::kv_list(ui, b.signals.iter().map(|(k, n)| (k.as_str(), RichText::new(n.to_string()))));
            }
            let biology = biology_tags(b);
            if !biology.is_empty() {
                section(ui, "Biology");
                widgets::badge_wrap(ui, biology.iter().map(|(t, c)| (t.as_str(), *c)));
            }
            let predicted: Vec<&nexus_data::bio_predict::Prediction> = b.predictions.iter().filter(|p| p.likelihood >= 0.05).take(10).collect();
            if !predicted.is_empty() {
                section(ui, "Predicted species");
                let bonus = first_logged_bonus(b, populated);
                ui.scope(|ui| {
                    ui.spacing_mut().item_spacing.y = space::S4;
                    for p in predicted {
                        prediction_row(ui, p, bonus);
                    }
                });
                if bonus {
                    ui.add_space(space::S8);
                    footnote(ui, "Values include the likely first-logged bonus (5×).");
                } else if let Some(why) = bonus_unknown(b, sys, populated) {
                    ui.add_space(space::S8);
                    footnote(ui, &format!("{why}."));
                }
            }
            if !b.materials.is_empty() {
                section(ui, "Materials");
                let materials: Vec<(String, Color32, &str)> = b
                    .materials
                    .iter()
                    .map(|(m, p)| {
                        let jump = JUMPONIUM.contains(&m.as_str());
                        (format!("{} {p:.1}%", capitalised(&nexus_data::names::split_camel(m))), if jump { pal::TEXT } else { pal::DIM }, if jump { JUMPONIUM_TIP } else { "" })
                    })
                    .collect();
                widgets::badge_wrap_tips(ui, materials.iter().map(|(t, c, tip)| (t.as_str(), *c, *tip)));
            }
            if !b.rings.is_empty() {
                section(ui, "Rings");
                for r in &b.rings {
                    let class = nexus_data::names::split_camel(r.class.trim_start_matches("eRingClass_"));
                    widgets::kv_line(ui, r.name.strip_prefix(&sys.name).unwrap_or(&r.name).trim(), role::BODY.text(class));
                    for (k, n) in &r.signals {
                        ui.label(role::SECONDARY.with_color(pal::TEXT).text(format!("{n} × {k} hotspot")));
                    }
                }
            }
        },
    );
    if close {
        st.selected_body = None;
    }
}

/// Materials used in FSD injection synthesis, and what their tags say on hover.
const JUMPONIUM: [&str; 7] = ["arsenic", "germanium", "niobium", "polonium", "vanadium", "yttrium", "cadmium"];
const JUMPONIUM_TIP: &str = "Used in FSD injection synthesis (jumponium)";

/// A part of a body's details, with its title over it.
fn section(ui: &mut Ui, title: &str) {
    widgets::block_gap(ui);
    ui.label(role::CARD_TITLE.text(title));
    ui.add_space(space::S4);
}

/// A body's physical facts, its discovery, footfall and mapping, as label and value.
fn body_facts(b: &Body) -> Vec<(&'static str, RichText)> {
    let mut f: Vec<(&'static str, RichText)> = vec![("Distance", RichText::new(format!("{} ls", widgets::grouped(b.distance_ls, 1))))];
    let mut add = |label: &'static str, value: String| f.push((label, RichText::new(value)));
    if let Some(m) = b.mass_em {
        add("Mass", format!("{m:.4} EM"));
    }
    if let Some(m) = b.stellar_mass {
        add("Mass", format!("{m:.3} solar"));
    }
    if let Some(r) = b.radius_m {
        add("Radius", format!("{} km", widgets::grouped(r / 1000.0, 0)));
    }
    if let Some(g) = b.gravity_g() {
        add("Gravity", format!("{g:.2} g"));
    }
    if let Some(t) = b.temperature_k {
        add("Temperature", format!("{} K", widgets::grouped(t, 0)));
    }
    if let Some(p) = b.pressure_atm().filter(|p| *p > 0.0) {
        add("Pressure", format!("{p:.3} atm"));
    }
    if let Some(a) = b.atmosphere.as_deref().filter(|a| !a.is_empty()) {
        add("Atmosphere", capitalised(a));
    }
    if let Some(v) = b.volcanism.as_deref().filter(|v| !v.is_empty()) {
        add("Volcanism", capitalised(v));
    }
    if let Some(t) = b.terraform_state.as_deref().filter(|t| !t.is_empty()) {
        add("Terraform", t.to_string());
    }
    if let Some(p) = b.rotation_period_s {
        add("Day length", format!("{:.1} h{}", p.abs() / 3600.0, if b.tidal_lock { " (locked)" } else { "" }));
    }
    if let Some(p) = b.orbital_period_s {
        add("Orbit", format!("{:.1} days", p / 86_400.0));
    }
    if let Some(e) = b.eccentricity {
        add("Eccentricity", format!("{e:.3}"));
    }
    let discovery = match b.was_discovered {
        Some(false) => RichText::new("First discovery").color(pal::ACCENT),
        Some(true) => RichText::new("Already discovered").color(pal::DIM),
        None => RichText::new("Not known").color(pal::DIM),
    };
    f.push(("Discovery", discovery));
    if b.landable {
        let footfall = match (b.was_footfalled, b.footfall) {
            (_, true) => RichText::new("You have walked here").color(pal::GOOD),
            (Some(false), _) => RichText::new("Nobody has set foot here"),
            _ => RichText::new("Visited before").color(pal::DIM),
        };
        f.push(("Footfall", footfall));
    }
    if b.mapped {
        let probes = match (b.probes_used, b.efficiency_target) {
            (Some(p), Some(t)) => format!("{p} probes (target {t})"),
            _ => "Yes".into(),
        };
        f.push(("Mapped", RichText::new(probes)));
    }
    f
}

/// A body's genera as tags: the species you analysed (green), the one you're sampling with its samples (the accent:
/// progress), and a genus not sampled yet.
fn biology_tags(b: &Body) -> Vec<(String, Color32)> {
    let sampled = |o: &nexus_model::exploration::OrganicSpecies| {
        if o.analysed { (format!("{} {}", icon::CHECK, o.species), pal::GOOD) } else { (format!("{} {}/3", o.species, o.samples), pal::ACCENT) }
    };
    let mut out: Vec<(String, Color32)> = b
        .genuses
        .iter()
        .map(|g| match b.organics.iter().find(|o| o.genus.eq_ignore_ascii_case(g)) {
            Some(o) => sampled(o),
            None => (g.clone(), pal::TEXT),
        })
        .collect();
    // Sampled where no DSS map named the genus.
    out.extend(b.organics.iter().filter(|o| !b.genuses.iter().any(|g| o.genus.eq_ignore_ascii_case(g))).map(sampled));
    out
}

/// A predicted species: its name, its chance, how far apart its samples must be and its variant, with what it pays at
/// the right.
fn prediction_row(ui: &mut Ui, p: &nexus_data::bio_predict::Prediction, bonus: bool) {
    let mut detail = format!("{:.0}% · {} m", p.likelihood * 100.0, p.colony_range_m);
    if let Some(v) = &p.variant {
        detail = format!("{detail} · {v}");
    }
    ui.horizontal(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(VALUE.text(short_credits(nexus_data::bio_predict::payout(p.value, bonus))));
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                let mut job = egui::text::LayoutJob::default();
                job.append(&p.species, 0.0, role::BODY.format());
                job.append(&format!("  {detail}"), 0.0, role::SECONDARY.format());
                ui.add(egui::Label::new(job).truncate());
            });
        });
    });
}

/// The codex entries your journal logged, the latest first: each entry over the system it was logged in (with its copy
/// button), what kind it is, the region and when; New marks an entry your codex didn't have. A click opens the system on
/// Current system, with the body the entry was logged on picked.
fn codex(ui: &mut Ui, gs: &GameState, st: &mut ExplorationUi) {
    let list = &gs.exploration.codex;
    if list.is_empty() {
        widgets::card(ui, "", |ui| empty(ui, icon::BOOK_BOOKMARK, "No codex entries yet", "Scan anything new and it shows up here."));
        return;
    }
    // How many were new is a fact that stays when the explanation is closed.
    let new = match list.iter().filter(|c| c.new_entry).count() {
        0 => String::new(),
        1 => "1 entry was new to it.".to_string(),
        n => format!("{} entries were new to it.", group(n)),
    };
    widgets::results_note(ui, "exploration.codex", "What your codex logged, the latest first.", &new, &count(list.len(), "entry", "entries"));
    widgets::page_gap(ui);
    let mut open = None;
    widgets::panel(ui, "Codex entries", "New marks an entry your codex didn't have yet. Pick one to see where it was logged.", |_| {}, |ui| {
        widgets::table(ui, "exploration-codex", |t| {
            t.vscroll(false)
                .sense(Sense::click())
                .column(widgets::flex_column(260.0))
                .column(Column::exact(200.0).clip(true))
                .column(Column::exact(200.0).clip(true))
                .column(Column::exact(112.0))
                .header(HEAD, |mut h| {
                    h.col(|ui| th(ui, "Entry"));
                    h.col(|ui| th(ui, "Category"));
                    h.col(|ui| th(ui, "Region"));
                    h.col(|ui| widgets::right(ui, |ui| th(ui, "When")));
                })
                .body(|body| {
                    body.rows(NAME_ROW, list.len(), |mut row| {
                        let c = &list[list.len() - 1 - row.index()];
                        let mut picked = false;
                        row.col(|ui| {
                            let mut cell = widgets::NameCell::new(icon::BOOK_BOOKMARK, &c.name);
                            if !c.system.is_empty() {
                                cell = cell.system(&c.system);
                            }
                            if c.new_entry {
                                cell = cell.tag("New", pal::ACCENT);
                            }
                            picked = cell.show(ui).clicked();
                        });
                        row.col(|ui| {
                            ui.add(egui::Label::new(role::BODY.text(&c.sub_category)).selectable(false).truncate());
                        });
                        row.col(|ui| {
                            ui.add(egui::Label::new(role::BODY.with_color(pal::DIM).text(&c.region)).selectable(false).truncate());
                        });
                        row.col(|ui| num(ui, NUM.with_color(pal::DIM).text(c.ts.to_local_string("%d %b %H:%M"))));
                        if picked || row.response().clicked() {
                            open = Some(c);
                        }
                    });
                });
        });
    });
    // A codex entry keeps its system's name, not its address: the scans know both.
    if let Some(c) = open
        && !c.system.is_empty()
        && let Some(sys) = gs.exploration.systems.values().find(|s| s.name == c.system)
    {
        st.system = Some(sys.address);
        st.selected_body = c.body_id.map(|id| (sys.address, id));
        st.reveal = c.body_id.is_some();
        st.tab = Tab::Current;
    }
}

/// Rows of a table whose name cell is a [`widgets::NameCell`].
const NAME_ROW: f32 = 58.0;

/// A table's heading row, and its rows: two lines (a name over what it is) at least.
const HEAD: f32 = 44.0;
const ROW: f32 = 52.0;
/// A name in a table or a list: 14 pt Medium.
const NAME: Role = Role { weight: Weight::Medium, ..role::BODY };
/// A number in a table, and an amount that stands out.
const NUM: Role = role::BODY.tabular();
const VALUE: Role = role::BODY.semibold().tabular();
/// An amount on its own line in a card: 13 pt Medium, as a meter's.
const AMOUNT: Role = Role { weight: Weight::Medium, color: pal::TEXT, ..role::SECONDARY }.tabular();
/// Room before a column of tags that follows a column of numbers, whose figures sit against its right edge.
const TAGS_LEAD: f32 = space::S16;

/// A number in a table cell, against its right edge; a click on it picks the row.
fn num(ui: &mut Ui, text: RichText) {
    widgets::right(ui, |ui| ui.add(egui::Label::new(text).selectable(false)));
}

/// A cell or a list row on two lines: a name in Medium over what it is in `DIM`, each cut short if it must be, the two
/// centred on the row. A click goes through them to the row.
fn two_lines(ui: &mut Ui, name: &str, under: &str) {
    let mut job = egui::text::LayoutJob::default();
    job.append(name, 0.0, NAME.format());
    two_lines_job(ui, job, under);
}

/// [`two_lines`] with the name laid out already.
fn two_lines_job(ui: &mut Ui, name: egui::text::LayoutJob, under: &str) {
    let line = |r: Role| ui.ctx().fonts_mut(|f| f.row_height(&r.font()));
    let h = line(NAME) + if under.is_empty() { 0.0 } else { line(role::SECONDARY) };
    ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), h), Layout::top_down(Align::Min), |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.add(egui::Label::new(name).truncate().selectable(false));
        if !under.is_empty() {
            ui.add(egui::Label::new(role::SECONDARY.text(under)).truncate().selectable(false));
        }
    });
}

/// "1 system", "5 systems".
fn count(n: usize, one: &str, many: &str) -> String {
    format!("{} {}", group(n), if n == 1 { one } else { many })
}

/// `n` with its thousands grouped: "2,000".
fn group(n: usize) -> String {
    nexus_data::names::group_digits(i64::try_from(n).unwrap_or(i64::MAX))
}

/// `s` with its first letter a capital.
fn capitalised(s: &str) -> String {
    let mut chars = s.chars();
    chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

/// A value in a list, in `DIM` when it's a zero or nothing yet.
fn quiet(text: String, zero: bool) -> RichText {
    let t = RichText::new(text);
    if zero { t.color(pal::DIM) } else { t }
}

/// A number in a table, in `DIM` when it's a zero.
fn quiet_num(text: String, zero: bool) -> RichText {
    (if zero { NUM.with_color(pal::DIM) } else { NUM }).text(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use nexus_journal::Timestamp;

    fn signal(name: &str, kind: Option<&str>, station: bool) -> FssSignal {
        FssSignal { key: name.into(), name: name.into(), kind: kind.map(Into::into), uss_type: None, is_station: station, threat: None, faction: None, ts: Timestamp(0) }
    }

    /// Kinds and names as the game wrote them in a real journal (Orrere and Leesti, November 2026).
    #[test]
    fn signals_get_a_kind_and_plain_words() {
        let carrier = signal("BLUESTAR HAVEN [ROTV] T9V-NQH", Some("FleetCarrier"), true);
        assert_eq!(SignalKind::of(&carrier), SignalKind::FleetCarrier);
        assert_eq!(signal_text(&carrier, SignalKind::FleetCarrier), ("BLUESTAR HAVEN [ROTV]".into(), "T9V-NQH".into()));
        let orbis = signal("Sharon Lee Free Market", Some("StationONeilCylinder"), true);
        assert_eq!(SignalKind::of(&orbis), SignalKind::Station);
        assert_eq!(signal_text(&orbis, SignalKind::Station).1, "Orbis starport");
        let squadron = signal("SLIM PICKINS | RRTL", Some("SquadronCarrier"), true);
        assert_eq!(signal_text(&squadron, SignalKind::of(&squadron)), ("SLIM PICKINS".into(), "RRTL".into()));
        let megaship = signal("Chariot of Rhea", Some("StationMegaShip"), true);
        assert_eq!((SignalKind::of(&megaship), signal_text(&megaship, SignalKind::Megaship).1.as_str()), (SignalKind::Megaship, "dockable"));
        assert_eq!(SignalKind::of(&signal("Kolmogorov Hub", Some("Outpost"), false)), SignalKind::Station);
        assert_eq!(SignalKind::of(&signal("Nav Beacon", Some("NavBeacon"), false)), SignalKind::Beacon);
        assert_eq!(SignalKind::of(&signal("Resource Extraction Site [Low]", Some("ResourceExtraction"), false)), SignalKind::Extraction);
        assert_eq!(SignalKind::of(&signal("Power Conflict Zone [Medium Intensity]", Some("Combat"), false)), SignalKind::Combat);
        // Older journals give no type.
        assert_eq!(SignalKind::of(&signal("OLD TIMER K2F-41X", None, true)), SignalKind::FleetCarrier);
        assert_eq!(SignalKind::of(&signal("Jameson Memorial", None, true)), SignalKind::Station);
        let mut uss = signal("Unidentified signal source", Some("USS"), false);
        uss.uss_type = Some("Degraded emissions".into());
        uss.threat = Some(2);
        assert_eq!(signal_text(&uss, SignalKind::of(&uss)), ("Degraded emissions".into(), "threat 2".into()));
        assert_eq!(split_callsign("X9X-9X9"), None, "a callsign alone has no name before it");
        assert_eq!(split_callsign("THE ABC-DEF CREW"), None);
        assert_eq!(split_callsign("h.m.c.s hosereh TZM-66X"), Some(("h.m.c.s hosereh", "TZM-66X")));
    }

    #[test]
    fn a_body_picked_stays_in_its_system() {
        let picked = Some((1001, 7));
        assert_eq!(selected_in(picked, 1001), Some(7));
        // After a jump the system shown is another: body 7 there is another body, and isn't opened.
        assert_eq!(selected_in(picked, 2002), None);
        assert_eq!(selected_in(None, 1001), None);
    }

    #[test]
    fn kinds_list_the_rare_first_and_carriers_last() {
        assert!(SignalKind::Station < SignalKind::Combat && SignalKind::Combat < SignalKind::FleetCarrier);
        assert!(SignalKind::SquadronCarrier < SignalKind::FleetCarrier);
    }

    /// A system opened from History counted as unpopulated, as its record keeps no population: a populated one's planets
    /// showed the first-logged bonus (5×), which a populated system never pays. The galaxy database says (your own jumps
    /// are stored with their population, none included); where it can't, no bonus is counted, and the page says why.
    #[test]
    fn a_browsed_system_is_populated_as_the_galaxy_database_says() {
        let t = crate::testutil::TempDb::new("explo-populated");
        let db = t.db();
        let jump = |name: &str, id: u64, population: u64| {
            serde_json::json!({"timestamp": Timestamp::now().to_iso(), "event": "FSDJump", "StarSystem": name, "SystemAddress": id, "StarPos": [1.0, 2.0, 3.0], "Population": population})
        };
        db.ingest_journal("FSDJump", &jump("Busy", 1001, 25_000));
        db.ingest_journal("FSDJump", &jump("Empty", 1002, 0));
        db.flush().expect("flush");
        let ctx = egui::Context::default();
        let mut p = Populated::default();
        let answer = |p: &mut Populated, address: u64| {
            let start = std::time::Instant::now();
            loop {
                let known = p.of(&ctx, Some(db), address);
                if known.is_some() || p.asking.is_none() {
                    return known;
                }
                assert!(start.elapsed() < std::time::Duration::from_secs(5), "still asking");
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        };
        assert_eq!(answer(&mut p, 1001), Some(true));
        assert_eq!(answer(&mut p, 1002), Some(false), "your own jump into an empty system");
        assert_eq!(answer(&mut p, 1003), None, "no figure: not known");
        assert_eq!(answer(&mut p, 1001), Some(true), "asked again");
        assert_eq!(Populated::default().of(&ctx, None, 1001), None, "the database not open yet: not known");
        // The journals' history reaches the database after the start: a "no figure" is asked again a moment later.
        assert_eq!(answer(&mut p, 1003), None);
        db.ingest_journal("FSDJump", &jump("Late", 1003, 0));
        db.flush().expect("flush");
        assert_eq!(answer(&mut p, 1003), None, "not at once");
        if let Some((_, _, at)) = p.known.as_mut() {
            *at = std::time::Instant::now().checked_sub(ASK_AGAIN).expect("a moment ago");
        }
        assert_eq!(answer(&mut p, 1003), Some(false), "then it is");

        let mut gs = GameState::default();
        gs.exploration.system_mut(7, "Browsed", Timestamp(1)).body_mut(1, "Browsed 1").was_footfalled = Some(false);
        let sys = &gs.exploration.systems[&7];
        let b = &sys.bodies[&1];
        assert!(first_logged_bonus(b, Some(false)));
        assert!(!first_logged_bonus(b, Some(true)) && !first_logged_bonus(b, None), "populated, or not known: no bonus counted");
        assert!(bonus_unknown(b, sys, None).is_some_and(|why| why.contains("whether Browsed is populated")));
        assert_eq!((bonus_unknown(b, sys, Some(false)), bonus_unknown(b, sys, Some(true))), (None, None));
    }
}
