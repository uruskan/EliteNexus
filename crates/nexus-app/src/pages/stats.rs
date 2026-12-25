//! Statistics, in four tabs. **Career**: the game's own lifetime figures (its statistics, written at each login) in
//! plain words: where the credits came from and went, each activity with its rank, records and the round numbers coming
//! up. **Activity**: what the commander did over a period they pick, from the journals Elite Nexus has read, against
//! the period before. **Ships**: the same period ship by ship. **All statistics**: every figure the game keeps,
//! searchable, with the zeros put away. Every chart fits the period shown, and amounts read as "19.1 B".

use crate::charts;
use crate::theme::{pal, role, space, Role, Weight};
use crate::widgets::{self, Figure, GAP, StatTile, cards, footnote, section, short_credits, signed_credits};
use egui::text::{LayoutJob, TextWrapping};
use egui::{Color32, Pos2, Sense, Ui, Vec2};
use egui_phosphor::regular as icon;
use nexus_data::names::{compact_credits, group_digits};
use nexus_data::ranks::RankKind;
use nexus_journal::time::LocalDays;
use nexus_journal::Timestamp;
use nexus_model::career::{self, Career, Unit};
use nexus_model::history::LedgerCategory;
use nexus_model::period::{Day, Money, Records, Summary, Window};
use nexus_model::ships::ShipSummary;
use nexus_model::GameState;
use std::sync::Arc;

const CAREER: u8 = 0;
const ACTIVITY: u8 = 1;
const ALL: u8 = 2;
const SHIPS: u8 = 3;
const TABS: [(u8, &str); 4] = [(CAREER, "Career"), (ACTIVITY, "Activity"), (SHIPS, "Ships"), (ALL, "All statistics")];

/// Where the tab is remembered (between runs, like the period).
fn tab_id() -> egui::Id {
    egui::Id::new("stats-tab")
}

/// Where the period the Activity and Ships tabs show is remembered (between runs).
fn range_id() -> egui::Id {
    egui::Id::new("stats-range")
}

/// The Activity tab's charts, by the ids their Chart/Table switches are remembered under.
const ACTIVITY_CHARTS: [&str; 2] = ["stats-balance", "stats-by-day"];

/// Opens a tab by name, for screenshot runs: `career`, `activity`, `ships` or `all`; `activity-7` and `activity-all`
/// for that period (7 days, all time), `activity-table` with the charts as tables, `ships-all` for all time. A name of
/// the Activity or Ships tab sets the period and the charts' view too (30 days and charts unless it says otherwise),
/// so a run doesn't show what the one before it left.
pub fn open_tab(ctx: &egui::Context, name: Option<&str>) {
    let (tab, period) = match name {
        Some("career") => (CAREER, None),
        Some("all") => (ALL, None),
        Some("activity") => (ACTIVITY, Some((30u32, false))),
        Some("activity-7") => (ACTIVITY, Some((7, false))),
        Some("activity-all") => (ACTIVITY, Some((0, false))),
        Some("activity-table") => (ACTIVITY, Some((30, true))),
        Some("ships") => (SHIPS, Some((30, false))),
        Some("ships-all") => (SHIPS, Some((0, false))),
        _ => return,
    };
    ctx.data_mut(|d| d.insert_persisted(tab_id(), tab));
    if let Some((days, tables)) = period {
        ctx.data_mut(|d| d.insert_persisted(range_id(), days));
        for chart in ACTIVITY_CHARTS {
            charts::set_table_view(ctx, chart, tables);
        }
    }
}

/// The page's tabs and the one open, for the header bar (`widgets::page_tabs`).
pub fn bar_tabs(ctx: &egui::Context) -> widgets::BarTabs {
    widgets::bar_tabs(&TABS, ctx.data_mut(|d| *d.get_persisted_mut_or(tab_id(), CAREER)))
}

pub fn show(ui: &mut Ui, gs: &GameState) {
    let mut tab: u8 = ui.data_mut(|d| *d.get_persisted_mut_or(tab_id(), CAREER));
    if let Some(t) = widgets::page_tabs(ui, tab, &TABS)
        && t != tab
    {
        tab = t;
        ui.data_mut(|d| d.insert_persisted(tab_id(), tab));
    }
    match tab {
        ACTIVITY => activity_tab(ui, gs),
        SHIPS => ships_tab(ui, gs),
        ALL => all_tab(ui, gs),
        _ => career_tab(ui, gs),
    }
}

// ---------------------------------------------------------------------------------------------
// Building blocks

/// Work the page does once rather than every frame: kept under `slot` while `key` stays the same.
fn cached<T: Send + Sync + 'static>(ui: &Ui, slot: &str, key: impl std::hash::Hash + std::fmt::Debug, make: impl FnOnce() -> T) -> Arc<T> {
    let id = egui::Id::new(("stats-cache", slot));
    let key = egui::Id::new(key);
    if let Some((k, v)) = ui.data(|d| d.get_temp::<(egui::Id, Arc<T>)>(id))
        && k == key
    {
        return v;
    }
    let v = Arc::new(make());
    ui.data_mut(|d| d.insert_temp(id, (key, v.clone())));
    v
}

/// A stat tile with no trend, and a line under its figure when there's one to say.
fn plain_tile(ui: &mut Ui, label: &str, value: &str, note: &str) {
    let tile = StatTile::new(label, value);
    if note.is_empty() { tile.show(ui) } else { tile.note(note).show(ui) }
}

/// A name in a table: 14 pt Medium.
const NAME: Role = Role { weight: Weight::Medium, ..role::BODY };

/// A row's value: 13 pt Medium with tabular figures.
const VALUE: Role = Role { weight: Weight::Medium, color: pal::TEXT, ..role::SECONDARY }.tabular();

/// Figures one a row with a hairline between them: what each is at the left in `DIM`, wrapping when it must, and its
/// value whole at the right (under it when the row is too narrow for both).
fn facts(ui: &mut Ui, rows: &[(String, String)]) {
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for (i, (label, value)) in rows.iter().enumerate() {
            if i > 0 {
                widgets::hairline(ui);
            }
            ui.add_space(7.0);
            fact_row(ui, label, value);
            ui.add_space(7.0);
        }
    });
}

/// One row of [`facts`].
fn fact_row(ui: &mut Ui, label: &str, value: &str) {
    let width = ui.available_width();
    let p = ui.painter().clone();
    let v = p.layout_job(LayoutJob::single_section(value.to_owned(), VALUE.format()));
    let room = width - v.size().x - space::S12;
    let natural = p.layout_job(LayoutJob::single_section(label.to_owned(), role::SECONDARY.format())).size().x;
    // Side by side while the label keeps 40 % of the row or its whole width; else the value goes under it.
    let beside = room >= natural || room >= width * 0.4;
    let mut job = LayoutJob::single_section(label.to_owned(), role::SECONDARY.format());
    job.wrap.max_width = if beside { room } else { width };
    let k = p.layout_job(job);
    let h = if beside { k.size().y.max(v.size().y) } else { k.size().y + 2.0 + v.size().y };
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, h), Sense::hover());
    if ui.is_rect_visible(rect) {
        let value_at = if beside { Pos2::new(rect.right() - v.size().x, rect.top()) } else { Pos2::new(rect.right() - v.size().x, rect.top() + k.size().y + 2.0) };
        p.galley(rect.left_top(), k, pal::DIM);
        p.galley(value_at, v, pal::TEXT);
    }
}

/// A rank as a meter: the rank's name and how far it is to the next at the right, a 6-pt bar under them in `ACCENT`
/// (your own progress), and what that means on hover.
fn rank_meter(ui: &mut Ui, gs: &GameState, kind: RankKind) {
    let r = gs.cmdr.ranks.get(kind);
    let (frac, how, tip) = if r >= kind.max() {
        (1.0, "top".to_string(), "The highest rank there is".to_string())
    } else {
        let next = kind.name_of(r + 1);
        match gs.cmdr.rank_progress(kind) {
            Some(p) => (p as f32 / 100.0, format!("{p}%"), format!("{p}% of the way to {next}")),
            None => (0.0, "—".to_string(), "Promoted since the game last reported your progress: it does again when you next log in.".to_string()),
        }
    };
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 7.0;
        widgets::kv_line(ui, &format!("{} rank", kind.label()), VALUE.text(format!("{} · {how}", kind.name_of(r))));
        widgets::bar(ui, frac, pal::ACCENT, 6.0, None).on_hover_text(tip);
    });
}

/// The first letter of `s` as a capital, for a caption under a figure.
pub(super) fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
}

/// One part of a whole: its name and amount.
struct Part {
    label: String,
    amount: i64,
}

/// "37%", or "<1%" for a sliver.
fn share(amount: i64, total: i64) -> String {
    let p = amount as f64 * 100.0 / total.max(1) as f64;
    if p > 0.0 && p < 1.0 { "<1%".into() } else { format!("{p:.0}%") }
}

/// Parts of a whole, biggest first: a bar of their shares (hover a part for its figures), then a line a part with its
/// colour, amount and share. Past `rows` lines the rest share one ("3 more"), and so do all but five of more than six,
/// so the bar keeps to the six series colours; a single part left over is named instead of "1 more".
fn breakdown(ui: &mut Ui, id: impl std::hash::Hash + std::fmt::Debug, parts: &[Part], rows: usize) {
    let total: i64 = parts.iter().map(|p| p.amount).sum();
    if total <= 0 {
        return;
    }
    let mut named = if parts.len() <= rows.min(6) { parts.len() } else { rows.min(5) };
    if parts.len() == named + 1 && parts.len() <= 6 {
        named = parts.len();
    }
    let row = |name: String, amount: i64| charts::ShareRow {
        name,
        value: amount as f64,
        amount: short_credits(amount),
        share: share(amount, total),
        detail: format!("{} ({})", widgets::credits(amount), share(amount, total)),
    };
    let mut list: Vec<charts::ShareRow> = parts[..named].iter().map(|p| row(p.label.clone(), p.amount)).collect();
    if named < parts.len() {
        list.push(row(format!("{} more", parts.len() - named), parts[named..].iter().map(|p| p.amount).sum()));
    }
    charts::share_list(ui, id, &list);
}

/// How a period's figure compares with the `period` before it ("30 days"), for a stat tile: "+16% on the 30 days
/// before" and whether it went up, "None in the 30 days before" (no direction), or nothing when both are zero.
fn compared(now: f64, before: f64, period: &str) -> Option<(String, Option<bool>)> {
    if before == 0.0 && now == 0.0 {
        return None;
    }
    if before == 0.0 {
        return Some((format!("None in the {period} before"), None));
    }
    let pct = (now - before) / before.abs() * 100.0;
    let text = if pct.abs() >= 1_000.0 {
        format!("{} times the {period} before", widgets::grouped(now / before, 0))
    } else {
        format!("{}{:.0}% on the {period} before", if pct >= 0.0 { "+" } else { "\u{2212}" }, pct.abs())
    };
    Some((text, Some(pct >= 0.0)))
}

pub(super) fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{} {}", group_digits(n as i64), if n == 1 { one } else { many })
}

// ---------------------------------------------------------------------------------------------
// Career

/// When the game wrote its statistics, as the page says it.
fn as_of(gs: &GameState) -> String {
    let at = gs.cmdr.statistics_at;
    if at.is_zero() { String::new() } else { at.to_local_string("%d %b %Y, %H:%M") }
}

fn career_tab(ui: &mut Ui, gs: &GameState) {
    let Some(stats) = gs.cmdr.statistics.as_deref() else {
        widgets::empty(
            ui,
            icon::CHART_BAR,
            "No career figures yet",
            "The game writes your statistics each time you log in, and they show here: start Elite Dangerous and load your commander. The Activity tab already counts what your journals hold.",
        );
        return;
    };
    let c = Career::new(stats);
    let get = |g: &str, k: &str| c.get(g, k);
    let hours = get("Exploration", "Time_Played") / 3_600.0;
    let earned: i64 = c.earnings().iter().map(|(_, v)| v).sum();
    let jumps = get("Exploration", "Total_Hyperspace_Jumps");
    let ly = get("Exploration", "Total_Hyperspace_Distance");
    let when = as_of(gs);
    let source = if when.is_empty() {
        "Your whole career, as the game counts it in its own statistics".to_string()
    } else {
        format!("Your whole career, as the game counts it: from its own statistics, written when you last logged in ({when})")
    };
    let line = ui.add(egui::Label::new(role::SECONDARY.paragraph(source)).wrap());
    crate::layout_dump::mark(ui, "line", line.rect);
    widgets::page_gap(ui);
    let tile = plain_tile;
    tile_row(ui, |cs| {
        cs.add(|ui| {
            let note = if hours >= 1.0 && earned > 0 { format!("About {} an hour, by the game's totals", short_credits((earned as f64 / hours) as i64)) } else { String::new() };
            tile(ui, "Time in the game", &career::duration(get("Exploration", "Time_Played") as i64), &note);
        });
        cs.add(|ui| tile(ui, "Wealth", &short_credits(c.int("Bank_Account", "Current_Wealth")), "Your credits and what you own, as the game counts it"));
        cs.add(|ui| {
            let per = if jumps > 0.0 { format!("{} · {:.1} ly a jump", plural(jumps as usize, "jump", "jumps"), ly / jumps) } else { String::new() };
            tile(ui, "Distance jumped", &career::show(ly, Unit::Ly), &per);
        });
        cs.add(|ui| {
            let far = get("Exploration", "Greatest_Distance_From_Start");
            let note = if far > 0.0 { format!("Farthest {} from where you started", career::show(far, Unit::Ly)) } else { String::new() };
            tile(ui, "Systems visited", &group_digits(get("Exploration", "Systems_Visited") as i64), &note);
        });
    });
    widgets::page_gap(ui);
    career_money(ui, &c);
    section(ui, "Activities");
    career_activities(ui, gs, &c);
    section(ui, "Records and milestones");
    // Worked out again once a minute at most: the records walk every body scanned.
    let records = cached(ui, "records", (gs.cmdr.key(), &gs.cmdr.name, Timestamp::now().0 / 60), || Records::compute(gs, Timestamp::now()));
    records_and_milestones(ui, &c, &records, gs.history.first());
}

fn career_money(ui: &mut Ui, c: &Career) {
    let earned: Vec<Part> = c.earnings().into_iter().map(|(e, v)| Part { label: e.label().into(), amount: v }).collect();
    let spent: Vec<Part> = c.spending().into_iter().map(|(e, v)| Part { label: e.label().into(), amount: v }).collect();
    cards(ui, 2, 340.0, |cs| {
        cs.add(|ui| {
            let none = "The game hasn't counted any earnings yet.";
            let foot = "The game doesn't total mission rewards or what ships and modules sold for, so they aren't here.";
            money_side(ui, "Where your credits came from", "What your career earned, biggest first", "Earned in all", &earned, "career-earned", none, foot);
        });
        cs.add(|ui| {
            let none = "The game hasn't counted any spending yet.";
            let foot = "Fines aren't here (the game counts them received, not paid), nor your fleet carrier's upkeep.";
            money_side(ui, "Where they went", "What your career spent, biggest first", "Spent in all", &spent, "career-spent", none, foot);
        });
    });
}

/// One side of a career's money: the total as a figure, its parts as a bar of their shares with a line each, and what
/// the game's totals leave out at the card's bottom.
#[allow(clippy::too_many_arguments)]
fn money_side(ui: &mut Ui, title: &str, note: &str, label: &str, parts: &[Part], id: &str, none: &str, foot: &str) {
    widgets::panel(ui, title, note, |_| {}, |ui| {
        let total: i64 = parts.iter().map(|p| p.amount).sum();
        if total <= 0 {
            ui.add(egui::Label::new(role::SECONDARY.paragraph(none)).wrap());
            return;
        }
        let (value, exact) = (short_credits(total), widgets::credits(total));
        widgets::figure_row(ui, &[Figure::new(&value, label).tip(&exact)]);
        widgets::block_gap(ui);
        breakdown(ui, id, parts, 6);
        widgets::card_bottom(ui, |ui| footnote(ui, foot));
    });
}

/// An activity's card on the Career tab, and in Activity's What you did.
struct Activity<'a> {
    title: &'static str,
    rank: Option<RankKind>,
    headline: Option<(String, String)>,
    facts: Vec<(String, String)>,
    extra: Option<Extra<'a>>,
}

/// More for a card to draw under its figures (a small chart).
type Extra<'a> = Box<dyn Fn(&mut Ui) + 'a>;

impl Activity<'_> {
    fn new(title: &'static str) -> Self {
        Activity { title, rank: None, headline: None, facts: Vec::new(), extra: None }
    }

    /// Anything to show beyond the rank.
    fn any(&self) -> bool {
        self.headline.is_some() || !self.facts.is_empty()
    }
}

fn career_activities(ui: &mut Ui, gs: &GameState, c: &Career) {
    let get = |g: &str, k: &str| c.get(g, k);
    let cr = |v: f64| short_credits(v.round() as i64);
    let n = |v: f64| group_digits(v.round() as i64);
    // A figure from the table, when it isn't zero.
    let fig = |a: &mut Activity, g: &str, k: &str| {
        let v = get(g, k);
        if v != 0.0 {
            let (_, unit) = career::describe(g, k);
            a.facts.push((c.label(g, k), career::show(v, unit)));
        }
    };
    // A count and what it earned, on one line: "17 · 1.6 M Cr".
    let pair = |a: &mut Activity, label: &str, count: f64, credits: f64| {
        if count != 0.0 || credits != 0.0 {
            a.facts.push((label.to_string(), if credits != 0.0 { format!("{} · {}", n(count), cr(credits)) } else { n(count) }));
        }
    };
    let head = |a: &mut Activity, value: f64, unit: Unit, caption: &str| {
        if value != 0.0 {
            a.headline = Some((career::show(value, unit), caption.to_string()));
        }
    };
    let mut list: Vec<Activity> = Vec::new();

    let mut a = Activity::new("Trade");
    a.rank = Some(RankKind::Trade);
    head(&mut a, get("Trading", "Market_Profits"), Unit::Credits, "profit from trade");
    fig(&mut a, "Trading", "Resources_Traded");
    fig(&mut a, "Trading", "Markets_Traded_With");
    fig(&mut a, "Trading", "Highest_Single_Transaction");
    fig(&mut a, "Smuggling", "Black_Markets_Profits");
    fig(&mut a, "Smuggling", "Resources_Smuggled");
    fig(&mut a, "Smuggling", "stolenGoods_Profits");
    fig(&mut a, "Smuggling", "illegalGoods_Profits");
    list.push(a);

    let mut a = Activity::new("Combat");
    a.rank = Some(RankKind::Combat);
    let combat = get("Combat", "Bounty_Hunting_Profit") + get("Combat", "Combat_Bond_Profits") + get("Combat", "Assassination_Profits");
    head(&mut a, combat, Unit::Credits, "from bounties, combat bonds and assassinations");
    pair(&mut a, "Bounties claimed", get("Combat", "Bounties_Claimed"), get("Combat", "Bounty_Hunting_Profit"));
    pair(&mut a, "Combat bonds", get("Combat", "Combat_Bonds"), get("Combat", "Combat_Bond_Profits"));
    pair(&mut a, "Assassinations", get("Combat", "Assassinations"), get("Combat", "Assassination_Profits"));
    fig(&mut a, "Combat", "Highest_Single_Reward");
    let (zones, won) = (get("Combat", "ConflictZone_Total"), get("Combat", "ConflictZone_Total_Wins"));
    if zones > 0.0 {
        a.facts.push(("Conflict zones won".into(), format!("{} of {}", n(won), n(zones))));
    }
    fig(&mut a, "TG_ENCOUNTERS", "TG_ENCOUNTER_KILLED");
    fig(&mut a, "TG_ENCOUNTERS", "TG_SCOUT_COUNT");
    fig(&mut a, "Combat", "Skimmers_Killed");
    fig(&mut a, "Combat", "Settlement_Defended");
    fig(&mut a, "Combat", "Settlement_Conquered");
    list.push(a);

    let mut a = Activity::new("Exploration");
    a.rank = Some(RankKind::Explore);
    head(&mut a, get("Exploration", "Exploration_Profits"), Unit::Credits, "earned from exploration data");
    fig(&mut a, "Exploration", "Planets_Scanned_To_Level_3");
    fig(&mut a, "Exploration", "Efficient_Scans");
    fig(&mut a, "Exploration", "Highest_Payout");
    fig(&mut a, "Exploration", "Fuel_Scooped");
    list.push(a);

    let mut a = Activity::new("Exobiology");
    a.rank = Some(RankKind::Exobiologist);
    head(&mut a, get("Exobiology", "Organic_Data_Profits"), Unit::Credits, "earned from organic data");
    pair(&mut a, "Species logged first", get("Exobiology", "First_Logged"), get("Exobiology", "First_Logged_Profits"));
    fig(&mut a, "Exobiology", "Organic_Data");
    let found = [("genera", "Organic_Genus_Encountered"), ("species", "Organic_Species_Encountered"), ("variants", "Organic_Variant_Encountered")];
    let found: Vec<String> = found.iter().filter(|(_, k)| get("Exobiology", k) > 0.0).map(|(w, k)| format!("{} {w}", n(get("Exobiology", k)))).collect();
    if !found.is_empty() {
        a.facts.push(("Found".into(), found.join(" · ")));
    }
    fig(&mut a, "Exobiology", "Organic_Planets");
    list.push(a);

    let mut a = Activity::new("Mining");
    head(&mut a, get("Mining", "Mining_Profits"), Unit::Credits, "profit from mining");
    fig(&mut a, "Mining", "Quantity_Mined");
    list.push(a);

    let mut a = Activity::new("Passengers");
    head(&mut a, get("Passengers", "Passengers_Missions_Delivered"), Unit::Count, "passengers delivered");
    fig(&mut a, "Passengers", "Passengers_Missions_Accepted");
    fig(&mut a, "Passengers", "Passengers_Missions_Ejected");
    fig(&mut a, "Passengers", "Passengers_Missions_Disgruntled");
    pair(&mut a, "Search and rescue hand-ins", get("Search_And_Rescue", "SearchRescue_Count"), get("Search_And_Rescue", "SearchRescue_Profit"));
    let kinds = c.passengers();
    let delivered: i64 = kinds.iter().map(|(_, d, _)| d).sum();
    if delivered > 0 {
        // Most delivered first, as the game's figures come.
        let rows: Vec<charts::Bar> = kinds
            .iter()
            .filter(|(_, d, _)| *d > 0)
            .take(5)
            .map(|(k, d, e)| {
                let ejected = if *e > 0 { format!(" · {} ejected", group_digits(*e)) } else { String::new() };
                charts::Bar { name: k.to_string(), value: *d as f64, text: group_digits(*d), detail: format!("{} delivered · {} of them{ejected}", group_digits(*d), share(*d, delivered)) }
            })
            .collect();
        a.extra = Some(Box::new(move |ui: &mut Ui| ranked(ui, "Who you carried most", "career-passengers", &rows)));
    }
    list.push(a);

    let mut a = Activity::new("On foot");
    a.rank = Some(RankKind::Soldier);
    head(&mut a, get("Exploration", "OnFoot_Distance_Travelled"), Unit::Metres, "walked");
    fig(&mut a, "Exploration", "Planet_Footfalls");
    fig(&mut a, "Exploration", "First_Footfalls");
    fig(&mut a, "Exploration", "Settlements_Visited");
    pair(&mut a, "Combat bonds on foot", get("Combat", "OnFoot_Combat_Bonds"), get("Combat", "OnFoot_Combat_Bonds_Profits"));
    fig(&mut a, "Combat", "OnFoot_Scavs_Killed");
    fig(&mut a, "Combat", "Dropships_Taken");
    let (suits, weapons) = (get("Bank_Account", "Suits_Owned"), get("Bank_Account", "Weapons_Owned"));
    if suits > 0.0 || weapons > 0.0 {
        let count = |v: f64, one: &str, many: &str| plural(v.round() as usize, one, many);
        a.facts.push(("Owned".into(), format!("{} · {}", count(suits, "suit", "suits"), count(weapons, "hand weapon", "hand weapons"))));
    }
    fig(&mut a, "Exploration", "Shuttle_Journeys");
    list.push(a);

    let mut a = Activity::new("Engineering");
    head(&mut a, get("Crafting", "Recipes_Generated"), Unit::Count, "engineering rolls");
    fig(&mut a, "Crafting", "Count_Of_Used_Engineers");
    let (trades, traded) = (get("Material_Trader_Stats", "Trades_Completed"), get("Material_Trader_Stats", "Materials_Traded"));
    if trades > 0.0 {
        a.facts.push(("Material trades".into(), format!("{} · {} materials", n(trades), n(traded))));
    }
    fig(&mut a, "Mining", "Materials_Collected");
    fig(&mut a, "Crafting", "Suits_Upgraded");
    fig(&mut a, "Crafting", "Weapons_Upgraded");
    fig(&mut a, "Crafting", "Suit_Mods_Applied");
    fig(&mut a, "Crafting", "Weapon_Mods_Applied");
    fig(&mut a, "Bank_Account", "MercCoins_Total_Earned");
    let grades = c.rolls_by_grade();
    let rolls: i64 = grades.iter().sum();
    if rolls > 0 {
        // In the grades' own order.
        let rows: Vec<charts::Bar> = grades
            .iter()
            .enumerate()
            .map(|(i, g)| charts::Bar { name: format!("Grade {}", i + 1), value: *g as f64, text: group_digits(*g), detail: format!("{} · {} of them", plural(*g as usize, "roll", "rolls"), share(*g, rolls)) })
            .collect();
        a.extra = Some(Box::new(move |ui: &mut Ui| ranked(ui, "Rolls by grade", "career-rolls", &rows)));
    }
    list.push(a);

    let mut a = Activity::new("Fleet and crew");
    head(&mut a, get("Bank_Account", "Owned_Ship_Count"), Unit::Count, "ships owned");
    pair(&mut a, "Ships lost and bought back", get("Bank_Account", "Insurance_Claims"), get("Bank_Account", "Spent_On_Insurance"));
    fig(&mut a, "Crew", "NpcCrew_TotalWages");
    fig(&mut a, "Crew", "NpcCrew_Hired");
    fig(&mut a, "Crew", "NpcCrew_Died");
    fig(&mut a, "Multicrew", "Multicrew_Time_Total");
    fig(&mut a, "Multicrew", "Multicrew_Credits_Total");
    list.push(a);

    let mut a = Activity::new("Fleet carrier");
    head(&mut a, get("FLEETCARRIER", "FLEETCARRIER_DISTANCE_TRAVELLED"), Unit::Ly, "the carrier jumped");
    fig(&mut a, "FLEETCARRIER", "FLEETCARRIER_TOTAL_JUMPS");
    fig(&mut a, "FLEETCARRIER", "FLEETCARRIER_TRADEPROFIT_TOTAL");
    fig(&mut a, "FLEETCARRIER", "FLEETCARRIER_TRADESPEND_TOTAL");
    fig(&mut a, "FLEETCARRIER", "FLEETCARRIER_REFUEL_TOTAL");
    fig(&mut a, "FLEETCARRIER", "FLEETCARRIER_REPAIRS_TOTAL");
    fig(&mut a, "FLEETCARRIER", "FLEETCARRIER_REARM_TOTAL");
    fig(&mut a, "FLEETCARRIER", "FLEETCARRIER_OUTFITTING_PROFIT");
    fig(&mut a, "FLEETCARRIER", "FLEETCARRIER_SHIPYARD_PROFIT");
    list.push(a);

    let mut a = Activity::new("Thargoids");
    head(&mut a, get("TG_ENCOUNTERS", "TG_ENCOUNTER_TOTAL"), Unit::Count, "encounters");
    fig(&mut a, "TG_ENCOUNTERS", "TG_ENCOUNTER_WAKES");
    let last = [c.text("TG_ENCOUNTERS", "TG_ENCOUNTER_TOTAL_LAST_SYSTEM"), c.text("TG_ENCOUNTERS", "TG_ENCOUNTER_TOTAL_LAST_SHIP")];
    if !last[0].is_empty() {
        let ship = if last[1].is_empty() { String::new() } else { format!(", in your {}", last[1]) };
        a.facts.push(("Last encounter".into(), format!("{}{ship}", last[0])));
    }
    list.push(a);

    let mut a = Activity::new("Crime");
    head(&mut a, get("Crime", "Total_Fines"), Unit::Credits, "in fines");
    fig(&mut a, "Crime", "Fines");
    pair(&mut a, "Bounties put on you", get("Crime", "Bounties_Received"), get("Crime", "Total_Bounties"));
    fig(&mut a, "Crime", "Highest_Bounty");
    fig(&mut a, "Crime", "Notoriety");
    fig(&mut a, "Crime", "Total_Murders");
    fig(&mut a, "Crime", "Total_Stolen");
    list.push(a);

    let mut a = Activity::new("CQC");
    a.rank = (gs.cmdr.ranks.get(RankKind::Cqc) > 0).then_some(RankKind::Cqc);
    head(&mut a, get("CQC", "CQC_Credits_Earned"), Unit::Credits, "earned in CQC");
    fig(&mut a, "CQC", "CQC_Time_Played");
    fig(&mut a, "CQC", "CQC_Kills");
    fig(&mut a, "CQC", "CQC_KD");
    list.push(a);

    let mut a = Activity::new("Squadron");
    for f in c.figures("Squadron").into_iter().filter(|f| !f.is_zero()) {
        a.facts.push((f.label.clone(), f.shown()));
    }
    list.push(a);

    let (shown, quiet): (Vec<Activity>, Vec<Activity>) = list.into_iter().partition(Activity::any);
    // What has nothing yet, above the cards rather than loose under them.
    if !quiet.is_empty() {
        let names: Vec<&str> = quiet.iter().map(|a| a.title).collect();
        quiet_line(ui, &format!("Nothing counted yet for {}.", names.join(", ")));
    }
    widgets::masonry(ui, 3, 290.0, &shown, |ui, a| activity_card(ui, gs, a));
}

/// What a grid of cards leaves out (nothing counted for it), in a `DIM` line above the cards.
fn quiet_line(ui: &mut Ui, text: &str) {
    let line = ui.add(egui::Label::new(role::SECONDARY.paragraph(text)).wrap());
    crate::layout_dump::mark(ui, "line", line.rect);
    widgets::page_gap(ui);
}

/// An activity's card: its headline figure with what it is under it, the rank that goes with it as a meter, its figures
/// one a row, and anything more it draws (ranked bars), a block apart.
fn activity_card(ui: &mut Ui, gs: &GameState, a: &Activity) {
    widgets::card(ui, a.title, |ui| {
        let mut first = true;
        let mut block = |ui: &mut Ui| {
            if !std::mem::take(&mut first) {
                widgets::block_gap(ui);
            }
        };
        if let Some((value, caption)) = &a.headline {
            block(ui);
            widgets::figure_row(ui, &[Figure::new(value, &capital(caption))]);
        }
        if let Some(k) = a.rank {
            block(ui);
            rank_meter(ui, gs, k);
        }
        if !a.facts.is_empty() {
            // The rows' own padding stands in for part of the gap.
            block(ui);
            ui.add_space(-7.0);
            facts(ui, &a.facts);
        }
        if let Some(extra) = &a.extra {
            block(ui);
            extra(ui);
        }
    });
}

/// Ranked bars under a small heading, in an activity's card.
fn ranked(ui: &mut Ui, heading: &str, id: &str, rows: &[charts::Bar]) {
    ui.label(role::LABEL.text(heading));
    charts::bars(ui, id, rows);
}

/// The four figures at the top of a tab: four in a row when each has the canvas's 220 points, else two and two (never
/// three and one).
fn tile_row(ui: &mut Ui, add: impl FnOnce(&mut widgets::Cards)) {
    let cols = if ui.available_width() >= 4.0 * 220.0 + 3.0 * GAP { 4 } else { 2 };
    cards(ui, cols, 150.0, add);
}

/// A record from the journals: its icon, what it is, when and where, and the figure.
struct MyRecord {
    glyph: &'static str,
    label: &'static str,
    value: String,
    detail: String,
}

/// The records and the milestones: the game's own career bests, the records your journals hold (with their dates) and
/// the round numbers coming up, as cards that go under the shortest column.
fn records_and_milestones(ui: &mut Ui, c: &Career, r: &Records, since: Option<Timestamp>) {
    let bests: Vec<(String, String)> = c.records().into_iter().map(|(rec, v)| (rec.label().to_string(), career::show(v, rec.unit()))).collect();
    let date = |ts: Timestamp| ts.to_local_string("%-d %b %Y");
    let mut mine: Vec<MyRecord> = Vec::new();
    let mut feat = |f: &Option<nexus_model::period::Feat>, glyph, label, value: &dyn Fn(f64) -> String| {
        if let Some(f) = f {
            let detail = if f.what.is_empty() { date(f.ts) } else { format!("{} · {}", f.what, date(f.ts)) };
            mine.push(MyRecord { glyph, label, value: value(f.value), detail });
        }
    };
    let money = |v: f64| short_credits(v.round() as i64);
    feat(&r.best_day, icon::CALENDAR_CHECK, "Best day", &money);
    feat(&r.biggest_payment, icon::HAND_COINS, "Biggest single payment", &money);
    feat(&r.best_mission, icon::TARGET, "Best mission reward", &money);
    feat(&r.best_find, icon::PLANET, "Most valuable body scanned", &money);
    feat(&r.longest_jump, icon::LIGHTNING, "Longest jump", &|v| format!("{v:.2} ly"));
    feat(&r.farthest_from_sol, icon::MAP_PIN, "Farthest from Sol", &|v| career::show(v, Unit::Ly));
    feat(&r.busiest_day, icon::PATH, "Most jumps in a day", &|v| format!("{v:.0}"));
    feat(&r.longest_session, icon::CLOCK, "Longest session", &|v| career::duration(v as i64));
    let milestones = c.milestones();
    let blocks: Vec<u8> = [(!bests.is_empty()).then_some(0), (!mine.is_empty()).then_some(1), Some(2)].into_iter().flatten().collect();
    widgets::masonry(ui, 3, 300.0, &blocks, |ui, b| match b {
        0 => {
            widgets::panel(ui, "Career bests", "The game's own records", |_| {}, |ui| facts(ui, &bests));
        }
        1 => {
            let note = match since {
                Some(t) => format!("From your journals, so only since {}", date(t)),
                None => "From your journals".to_string(),
            };
            widgets::panel(ui, "Your records", &note, |_| {}, |ui| {
                ui.scope(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for (i, m) in mine.iter().enumerate() {
                        if i > 0 {
                            widgets::hairline(ui);
                        }
                        ui.add_space(space::S8);
                        record_row(ui, m);
                        ui.add_space(space::S8);
                    }
                });
            });
        }
        _ => milestones_card(ui, &milestones),
    });
}

/// A record's row: its icon on a tile, what it is over when and where, and the figure at the right.
fn record_row(ui: &mut Ui, m: &MyRecord) {
    const TILE: f32 = 30.0;
    let width = ui.available_width();
    let p = ui.painter().clone();
    let v = p.layout_job(LayoutJob::single_section(m.value.clone(), VALUE.format()));
    let room = (width - TILE - space::S12 - space::S12 - v.size().x).max(40.0);
    let line = |s: &str, r: Role| {
        let mut job = LayoutJob::single_section(s.to_owned(), r.format());
        job.wrap = TextWrapping::truncate_at_width(room);
        p.layout_job(job)
    };
    let (label, detail) = (line(m.label, role::BODY), line(&m.detail, role::SECONDARY));
    let h = (label.size().y + 2.0 + detail.size().y).max(TILE);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = space::S12;
        widgets::icon_tile(ui, m.glyph, TILE, pal::TEXT);
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), h), Sense::hover());
        if ui.is_rect_visible(rect) {
            let top = rect.center().y - (label.size().y + 2.0 + detail.size().y) / 2.0;
            let under = top + label.size().y + 2.0;
            p.galley(Pos2::new(rect.left(), top), label, pal::TEXT);
            p.galley(Pos2::new(rect.left(), under), detail, pal::DIM);
            p.galley(Pos2::new(rect.right() - v.size().x, rect.center().y - v.size().y / 2.0), v, pal::TEXT);
        }
        resp.on_hover_text(format!("{}: {} ({})", m.label, m.value, m.detail));
    });
}

/// The next round numbers on the career's main counters, nearest first, each a meter with how far along it is.
fn milestones_card(ui: &mut Ui, list: &[career::Milestone]) {
    widgets::panel(ui, "Milestones within reach", "The next round number on your main counters, nearest first", |_| {}, |ui| {
        if list.is_empty() {
            ui.add(egui::Label::new(role::SECONDARY.paragraph("Your career counters are all at zero so far.")).wrap());
            return;
        }
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 14.0;
            for m in list.iter().take(5) {
                // Time counts in hours here: "326 h of 500 h".
                let show = |v: f64| if m.unit == Unit::Seconds { format!("{} h", group_digits((v / 3_600.0).round() as i64)) } else { career::show(v, m.unit) };
                ui.scope(|ui| {
                    ui.spacing_mut().item_spacing.y = 7.0;
                    widgets::kv_line(ui, m.label, VALUE.text(format!("{} of {}", show(m.value), show(m.target))));
                    widgets::bar(ui, m.progress() as f32, pal::ACCENT, 6.0, None).on_hover_text(format!("{} to go", show(m.target - m.value)));
                });
            }
        });
    });
}

// ---------------------------------------------------------------------------------------------
// Activity

/// The periods the Activity tab can show: (days, label); 0 = all time.
const RANGES: [(u32, &str); 4] = [(7, "7 days"), (30, "30 days"), (90, "90 days"), (0, "All time")];

/// Where the period starts: the start of the calendar day `days - 1` days before today, so "7 days" is today and the six
/// days before, each a whole day on the chart; for all time, the first record.
fn range_start(days: u32, now: Timestamp, first: Option<Timestamp>) -> Timestamp {
    if days == 0 {
        return first.unwrap_or(now);
    }
    let today = LocalDays::default().day(now);
    LocalDays::instant((today - i64::from(days) + 1) as f64)
}

/// What the Activity tab shows for one period, worked out once.
struct Period {
    window: Window,
    now: Summary,
    before: Option<Summary>,
    /// The period's first calendar day (the commander's own, local), and each of its days from then to today, an empty
    /// one too: the tiles' trends and the chart by day.
    first: i64,
    days: Vec<Day>,
}

impl Period {
    fn compute(gs: &GameState, window: Window, compare: bool) -> Period {
        let now = Summary::compute(gs, window);
        let mut calendar = LocalDays::default();
        let first = calendar.day(window.start);
        let last = calendar.day(Timestamp(window.end.0 - 1)).max(first);
        let days = (first..=last).map(|d| now.days.get(&d).copied().unwrap_or_default()).collect();
        Period { window, before: compare.then(|| Summary::compute(gs, window.before())), now, first, days }
    }

    /// A measure of each day, oldest first, for a trend line.
    fn trend(&self, of: fn(&Day) -> f64) -> Vec<f64> {
        self.days.iter().map(of).collect()
    }
}

/// A date that never breaks across lines ("04 Nov 2026", with no-break spaces).
const ONE_DATE: &str = "%d\u{a0}%b\u{a0}%Y";

/// Why a period holds none of something: the journals don't reach it, or the commander didn't play in it. None when
/// they did play in it, and there was simply none of that.
fn why_empty(gs: &GameState, w: Window) -> Option<String> {
    let h = &gs.history;
    let played = h.play.iter().any(|p| w.overlap(p.start, p.end) > 0 || w.contains(p.start));
    match h.first() {
        None => Some("Elite Nexus hasn't read a journal of yours yet.".into()),
        Some(f) if f >= w.end => Some("Your journals start after it.".into()),
        _ if played => None,
        // Each one line in an empty state (`widgets::empty` wraps at 380 pt), so the date never sits on a line alone.
        Some(f) if f > w.start => Some(format!("Your journals only go back to {}.", f.to_local_string(ONE_DATE))),
        _ => Some(match h.play.iter().rev().find(|p| p.start < w.start) {
            Some(p) => format!("You last played on {}.", p.start.to_local_string(ONE_DATE)),
            None => "You didn't play in it.".into(),
        }),
    }
}

/// "Nothing of that in the last 7 days.", with the reason when there is one.
fn none_in(gs: &GameState, w: Window, what: &str) -> String {
    match why_empty(gs, w) {
        Some(why) => format!("{what} {why}"),
        None => what.to_string(),
    }
}

/// The period picker the Activity and Ships tabs share (remembered between runs), with the line beside it that says
/// which days it covers: the days picked (0 for all time) and the stretch of time they cover, up to now.
fn pick_period(ui: &mut Ui, gs: &GameState, now: Timestamp) -> (u32, Window) {
    let id = range_id();
    let mut days: u32 = ui.data_mut(|d| *d.get_persisted_mut_or(id, 30u32));
    let row = ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(space::S16, 10.0);
        if widgets::segmented(ui, &mut days, &RANGES) {
            ui.data_mut(|d| d.insert_persisted(id, days));
        }
        // Whole, beside the picker or under it.
        ui.add(egui::Label::new(role::SECONDARY.text(covers(days, range_start(days, now, gs.history.first()), now))).extend());
    });
    crate::layout_dump::mark(ui, "choices", row.response.rect);
    (days, Window { start: range_start(days, now, gs.history.first()), end: Timestamp(now.0 + 1) })
}

/// "the last 30 days", "all time".
fn span_words(days: u32) -> String {
    if days == 0 { "all time".into() } else { format!("the last {days} days") }
}

/// The line beside the period picker: "Everything below is for the last 30 days: 18 Oct to 16 Nov 2026".
fn covers(days: u32, start: Timestamp, now: Timestamp) -> String {
    let span = span_words(days);
    if start >= now {
        return format!("Everything below is for {span}.");
    }
    let from = if start.to_local_string("%Y") == now.to_local_string("%Y") { start.to_local_string("%-d %b") } else { start.to_local_string("%-d %b %Y") };
    format!("Everything below is for {span}: {from} to {}", now.to_local_string("%-d %b %Y"))
}

fn activity_tab(ui: &mut Ui, gs: &GameState) {
    let h = &gs.history;
    let now = Timestamp::now();
    let (days, window) = pick_period(ui, gs, now);
    let first = h.first();
    let start = window.start;
    // Worked out again every ten seconds at most (journal lines arrive faster than that during a scan), and at once for
    // another period or commander.
    // Compared only with a period the journals cover whole.
    let compare = days > 0 && first.is_some_and(|f| f <= window.before().start);
    let p = cached(ui, "period", (gs.cmdr.key(), &gs.cmdr.name, days, start, now.0 / 10), || Period::compute(gs, window, compare));
    // Worked out again every ten seconds at most, and at once when the balance moves.
    let b = cached(ui, "balance", (gs.cmdr.key(), &gs.cmdr.name, days, start, now.0 / 10, h.credit_samples.len(), gs.cmdr.credits), || {
        balance(&credit_steps(&h.credit_samples, start.0, now.0, gs.cmdr.credits, gs.last_event.0), start.0, now.0)
    });
    let s = &p.now;
    let span = span_words(days);
    widgets::page_gap(ui);

    let period = format!("{days} days");
    let before = |f: fn(&Summary) -> f64| p.before.as_ref().and_then(|b| compared(f(s), f(b), &period));
    tile_row(ui, |cs| {
        cs.add(|ui| {
            let earned = s.money.earned();
            let info = if s.play_secs >= 600 && earned > 0 {
                format!("{} an hour in the game", short_credits((earned as f64 / (s.play_secs as f64 / 3_600.0)) as i64))
            } else if earned == 0 {
                "Nothing sold, cashed in or handed in".into()
            } else {
                "Sold, cashed in or handed in".into()
            };
            period_tile(ui, "Earned", &short_credits(earned), before(|x| x.money.earned() as f64), &info, &p.trend(|d| d.earned as f64));
        });
        cs.add(|ui| {
            let info = if s.sessions > 0 { format!("{} over {}", plural(s.sessions, "session", "sessions"), plural(s.days_played, "day", "days")) } else { String::new() };
            period_tile(ui, "Time in the game", &career::duration(s.play_secs), before(|x| x.play_secs as f64), &info, &p.trend(|d| d.play_secs as f64));
        });
        cs.add(|ui| {
            let info = format!("{} ly · {} · {} new", group_digits(s.ly.round() as i64), plural(s.systems, "system", "systems"), group_digits(s.first_visits as i64));
            period_tile(ui, "Jumps", &group_digits(s.jumps as i64), before(|x| x.jumps as f64), &info, &p.trend(|d| f64::from(d.jumps)));
        });
        cs.add(|ui| {
            // The change over the period, from the balance it began with to the latest.
            let change = match (b.line[0].points.first(), b.line[0].points.last()) {
                (Some(a), Some(z)) if z[1] != a[1] => Some((format!("{} in {span}", signed_credits((z[1] - a[1]).round() as i64)), Some(z[1] > a[1]))),
                (Some(_), Some(_)) => Some((format!("Unchanged over {span}"), None)),
                _ => Some(("No balance recorded in this period".to_string(), None)),
            };
            period_tile(ui, "Balance", &short_credits(gs.cmdr.credits), change, "", &b.ends);
        });
    });
    let coverage = match first {
        Some(f) => format!("From your journals: Elite Nexus has read them back to {}.", f.to_local_string("%-d %b %Y")),
        None => "From your journals, as Elite Nexus reads them.".into(),
    };
    let compare = match (days, &p.before) {
        (0, _) => String::new(),
        (_, Some(_)) => format!(" The tiles compare with the {days} days just before."),
        (_, None) => format!(" The tiles have nothing to compare with: your journals don't cover the {days} days before."),
    };
    let sources = format!("{coverage}{compare}");
    widgets::page_gap(ui);
    cards(ui, 2, 360.0, |cs| {
        cs.add(|ui| balance_panel(ui, &b, &sources));
        cs.add(|ui| money_panel(ui, gs, &p, &span));
    });
    widgets::page_gap(ui);
    by_day(ui, gs, &p);
    section(ui, "What you did");
    period_activities(ui, gs, &p, &span);
}

/// A tile of the Activity tab: its figure, how it compares with the period before (or a note), a line on what it's made
/// of, and its trend over the period day by day, at the bottom so the tiles' trends line up.
fn period_tile(ui: &mut Ui, label: &str, value: &str, compared: Option<(String, Option<bool>)>, info: &str, trend: &[f64]) {
    let mut tile = StatTile::new(label, value).trend(trend).trend_at_bottom();
    tile = match &compared {
        Some((text, Some(up))) => tile.change(text, *up),
        Some((text, None)) => tile.note(text),
        None if !info.is_empty() => tile.note(info),
        None => tile,
    };
    if compared.is_some() && !info.is_empty() {
        tile = tile.detail(info);
    }
    tile.show(ui);
}

/// The balance chart, worked out once a period: its line, the days its crosshair snaps to and its extent.
struct Balance {
    line: [charts::Series; 1],
    /// Where the crosshair snaps, on the chart's x (the commander's calendar days: whole numbers are local
    /// midnights): the end of each day, and today up to now.
    snaps: Vec<f64>,
    /// The day of each snap.
    days: Vec<i64>,
    x: (f64, f64),
    lo: f64,
    hi: f64,
    /// The balance the period began with.
    opening: f64,
    /// The balance at the end of each day, and now for today: the Balance tile's trend (none without a line).
    ends: Vec<f64>,
}

/// The balance chart from `start` to `now` (unix seconds), its line `steps` ([`credit_steps`]).
fn balance(steps: &[(i64, i64)], start: i64, now: i64) -> Balance {
    // Along the commander's calendar days, as the chart by day: each midnight falls under its date. (Unix time over
    // 86,400 put UTC midnight there, which west of UTC is the evening before that date.)
    let mut calendar = LocalDays::default();
    let points: Vec<[f64; 2]> = steps.iter().map(|&(t, v)| [calendar.at(Timestamp(t)), v as f64]).collect();
    let (today, end) = (calendar.day(Timestamp(now)), calendar.at(Timestamp(now)));
    let first = steps.first().map_or(today, |&(t, _)| calendar.day(Timestamp(t))).min(today);
    let days: Vec<i64> = (first..=today).collect();
    let snaps: Vec<f64> = days.iter().map(|d| if *d == today { end } else { (d + 1) as f64 }).collect();
    let (lo, hi) = points.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| (lo.min(p[1]), hi.max(p[1])));
    let opening = points.first().map_or(0.0, |p| p[1]);
    let ends = if points.len() < 2 { Vec::new() } else { snaps.iter().map(|x| charts::value_at(&points, *x).unwrap_or(opening)).collect() };
    let last = steps.last().map(|s| short_credits(s.1));
    Balance { line: [charts::Series { name: "Balance".into(), color: 0, points, last }], snaps, days, x: (calendar.at(Timestamp(start)), end), lo, hi, opening, ends }
}

/// The Balance panel: the balance over the period as a step line, filling its card down to the bottom of the row
/// beside Money in and out, or as a table of the end of each day.
/// `sources`: where the tab's figures come from, at the card's end as an explanation.
fn balance_panel(ui: &mut Ui, b: &Balance, sources: &str) {
    // A log scale shows the hundreds of millions next to the billions; remembered between runs.
    let log_id = egui::Id::new("stats-credits-log");
    // Both the title row (the switches) and the chart read them: Cells let the switches change them first.
    let log = std::cell::Cell::new(ui.data_mut(|d| *d.get_persisted_mut_or(log_id, false)));
    let table = std::cell::Cell::new(false);
    widgets::panel(
        ui,
        "Balance",
        "Your credits over the period, a step at each change",
        |ui| {
            table.set(charts::table_view(ui, "stats-balance"));
            if !table.get() {
                ui.add_space(space::S8);
                let mut on = log.get();
                if widgets::toggle(ui, &mut on, "Log scale").on_hover_text("Each step up the axis is ten times more: small and large balances both show").changed() {
                    log.set(on);
                    ui.data_mut(|d| d.insert_persisted(log_id, on));
                }
            }
        },
        |ui| {
            balance_body(ui, b, &log, &table);
            widgets::block_gap(ui);
            widgets::explain(ui, "stats-activity-sources", "Where these figures come from", sources);
        },
    );
}

/// The Balance panel's line or table.
fn balance_body(ui: &mut Ui, b: &Balance, log: &std::cell::Cell<bool>, table: &std::cell::Cell<bool>) {
    if b.line[0].points.len() < 2 {
        ui.add(egui::Label::new(role::SECONDARY.paragraph("Your journals hold no balance for this period.")).wrap());
        return;
    }
    // As tall as the canvas draws it, or taller to reach the bottom of the row (a long list of money in and
    // out beside it); past 520 points a taller line shows no more. The explanation under it keeps its room.
    let height = widgets::card_fill(ui, 286.0, widgets::BLOCK + 24.0, 520.0);
    let at = |i: usize| charts::value_at(&b.line[0].points, b.snaps[i]);
    if table.get() {
        // Newest first, each day with its change on the day before (the first day's on the balance the period
        // began with).
        let n = b.days.len();
        let row = |r: usize| {
            let i = n - 1 - r;
            let v = at(i).unwrap_or_default();
            let before = if i == 0 { Some(b.opening) } else { at(i - 1) };
            // A true minus sign, as the tile above writes it (not compact_credits' hyphen).
            let change = before.map_or(String::new(), |p| {
                let d = (v - p).round() as i64;
                format!("{}{}", if d > 0 { "+" } else if d < 0 { "\u{2212}" } else { "" }, compact_credits(d.abs()))
            });
            vec![LocalDays::label(b.days[i], "%d %b %Y"), group_digits(v.round() as i64), change]
        };
        charts::table(ui, "stats-balance", &["Day", "Balance, Cr", "Change, Cr"], n, &row, height);
        return;
    }
    let label = |i: usize| LocalDays::label(b.days[i], "%d %b");
    let tip = |i: usize, v: &[Option<f64>]| {
        let when = if i + 1 == b.days.len() { "now" } else { "end of day" };
        (format!("{}, {when}", LocalDays::label(b.days[i], "%d %b %Y")), v.iter().map(|v| v.map_or(String::new(), |v| format!("{} Cr", group_digits(v.round() as i64)))).collect())
    };
    let money = |v: f64| compact_credits(v.round() as i64);
    let y = credit_axis(b.lo, b.hi, log.get(), &money);
    charts::line(ui, "stats-balance", &charts::Line { series: &b.line, x: b.x, snaps: &b.snaps, label: &label, tip: &tip, y, height, pinned: None });
}

/// What a category is called on the money-in side and on the money-out side.
fn ledger_label(c: LedgerCategory, earned: bool) -> &'static str {
    match (c, earned) {
        (LedgerCategory::Trade, true) => "Trade profit",
        (LedgerCategory::Trade, false) => "Trade at a loss",
        // Cargo that cost nothing: mined, but also salvaged, stolen or given for a mission.
        (LedgerCategory::Mining, true) => "Mined and found cargo",
        (LedgerCategory::Ships, true) => "Ships sold",
        (LedgerCategory::Ships, false) => "Ships and transfers",
        (LedgerCategory::Outfitting, true) => "Modules and gear sold",
        (LedgerCategory::Outfitting, false) => "Modules and gear",
        (LedgerCategory::Ammo, true) => "Limpets sold",
        (LedgerCategory::Ammo, false) => "Ammunition, limpets and restocking",
        (LedgerCategory::Materials, true) => "Micro-resources sold",
        (LedgerCategory::Materials, false) => "Micro-resources",
        (LedgerCategory::Missions, false) => "Mission donations",
        (LedgerCategory::Fines, _) => "Fines and bounties paid",
        (LedgerCategory::Rebuy, _) => "Rebuys",
        (LedgerCategory::Carrier, true) => "From the squadron carrier",
        (LedgerCategory::Carrier, false) => "Fleet carrier",
        (LedgerCategory::Taxi, _) => "Taxis and dropships",
        (LedgerCategory::Exploration, true) => "Exploration data",
        (LedgerCategory::Exobiology, true) => "Exobiology data",
        (c, _) => c.label(),
    }
}

/// What a category is called on a row that has money both in and out ("Ships": some sold, some bought).
fn both_label(c: LedgerCategory) -> &'static str {
    match c {
        LedgerCategory::Outfitting => "Modules and gear",
        LedgerCategory::Ammo => "Limpets and ammunition",
        LedgerCategory::Materials => "Micro-resources",
        LedgerCategory::Carrier => "Carriers",
        c => ledger_label(c, true),
    }
}

/// A row of Money in and out: a category (none for cargo bought and not sold) and what came in and went out by it.
struct MoneyRow {
    category: Option<LedgerCategory>,
    inflow: i64,
    outflow: i64,
}

impl MoneyRow {
    /// The row's name: what its one side is called, or the category's own name when it has both.
    fn name(&self) -> &'static str {
        match self.category {
            None => "Cargo bought, not sold",
            Some(c) if self.inflow > 0 && self.outflow > 0 => both_label(c),
            Some(c) => ledger_label(c, self.inflow > 0),
        }
    }

    /// What its money in and its money out are called in its tooltip.
    fn sides(&self) -> (String, String) {
        match self.category {
            None => (String::new(), self.name().to_string()),
            Some(c) => (ledger_label(c, true).to_string(), ledger_label(c, false).to_string()),
        }
    }
}

/// Money in and out by category, the largest first (by the larger of its in and out), with the cargo bought and not
/// sold as a row of its own.
fn money_rows(m: &Money) -> Vec<MoneyRow> {
    let mut rows: Vec<MoneyRow> = m.income.iter().map(|f| MoneyRow { category: Some(f.category), inflow: f.amount, outflow: 0 }).collect();
    for f in &m.spending {
        match rows.iter_mut().find(|r| r.category == Some(f.category)) {
            Some(r) => r.outflow += f.amount,
            None => rows.push(MoneyRow { category: Some(f.category), inflow: 0, outflow: f.amount }),
        }
    }
    if m.unsold_cargo > 0 {
        rows.push(MoneyRow { category: None, inflow: 0, outflow: m.unsold_cargo });
    }
    rows.sort_by_key(|r| std::cmp::Reverse(r.inflow.max(r.outflow)));
    rows
}

/// The Money in and out panel: in, out and the net as figures whose keys are the chart's colours, then a row per
/// category with its money in to the right of a line and its money out to the left, on one scale.
fn money_panel(ui: &mut Ui, gs: &GameState, p: &Period, span: &str) {
    let m = &p.now.money;
    widgets::panel(ui, "Money in and out", "By what earned or cost it", |_| {}, |ui| {
        let net = m.net();
        let (income, spent, net_text) = (signed_credits(m.income_total()), signed_credits(-m.spending_total()), signed_credits(net));
        let net_ink = match net.signum() {
            1 => pal::GOOD,
            -1 => pal::BAD_TEXT,
            _ => pal::TEXT,
        };
        widgets::key_figures(ui, &[Figure::new(&income, "In").key(pal::data::IN), Figure::new(&spent, "Out").key(pal::data::OUT), Figure::new(&net_text, "Net").color(net_ink)]);
        let rows = money_rows(m);
        ui.add_space(space::S16 - ui.spacing().item_spacing.y);
        if rows.is_empty() {
            ui.add(egui::Label::new(role::SECONDARY.paragraph(none_in(gs, p.window, &format!("Nothing earned or spent in {span}.")))).wrap());
        } else {
            widgets::hairline(ui);
            ui.add_space(space::S12);
            // "+135.2 M", "−1,535": under 10,000 whole, with its digits grouped.
            let amount = |v: i64, sign: &str| match v {
                ..=0 => String::new(),
                1..10_000 => format!("{sign}{}", group_digits(v)),
                _ => format!("{sign}{}", compact_credits(v)),
            };
            let flows: Vec<charts::Flow> = rows
                .iter()
                .map(|r| charts::Flow { name: r.name().into(), inflow: r.inflow as f64, outflow: r.outflow as f64, in_text: amount(r.inflow, "+"), out_text: amount(r.outflow, "\u{2212}") })
                .collect();
            let sides = |i: usize| rows[i].sides();
            charts::in_out_table(ui, "stats-money", ["Category", "Out", "In"], &flows, &sides, "Money in and out by category");
        }
        if m.moved != 0 {
            let what = if m.moved < 0 { format!("{} moved to your fleet carrier", short_credits(-m.moved)) } else { format!("{} taken from your fleet carrier", short_credits(m.moved)) };
            ui.add(egui::Label::new(role::SECONDARY.paragraph(format!("{what} isn't counted: it stays yours."))).wrap());
        }
        widgets::card_bottom(ui, |ui| {
            widgets::explain(
                ui,
                "stats-money-counted",
                "How money is counted",
                "Trade counts by its profit: what a sale fetched over what the cargo cost. Cargo bought and not sold in the period (delivered to a construction or a mission, lost, or still aboard) counts as spent, at cost. From your journal: a mission a wingmate shared and handed in isn't here (the game writes no journal line for it), but its credits are in your balance.",
            );
        });
    });
}

/// What the chart by day shows.
const METRICS: [(u8, &str); 4] = [(0, "Jumps"), (1, "Light years"), (2, "Earned"), (3, "Time")];

/// A day's measure on the chart by day: jumps, light years, credits earned or hours in the game.
fn day_value(d: &Day, metric: u8) -> f64 {
    match metric {
        0 => f64::from(d.jumps),
        1 => d.ly,
        2 => d.earned as f64,
        _ => d.play_secs as f64 / 3_600.0,
    }
}

fn by_day(ui: &mut Ui, gs: &GameState, p: &Period) {
    let id = egui::Id::new("stats-day-metric");
    let metric = std::cell::Cell::new(ui.data_mut(|d| *d.get_persisted_mut_or(id, 0u8)).min(3));
    let table = std::cell::Cell::new(false);
    let earned = |v: i64| format!("{}{}", if v > 0 { "+" } else { "" }, short_credits(v));
    // The period's best day by the measure shown, named under the title (the first of equals).
    let m = metric.get();
    let best = p.days.iter().enumerate().rev().filter(|(_, d)| day_value(d, m) > 0.0).max_by(|a, b| day_value(a.1, m).total_cmp(&day_value(b.1, m)));
    let note = match best {
        Some((i, d)) => {
            let amount = match m {
                0 => plural(d.jumps as usize, "jump", "jumps"),
                1 => format!("{} ly", group_digits(d.ly.round() as i64)),
                2 => short_credits(d.earned),
                _ => career::duration(d.play_secs),
            };
            format!("Most: {amount} on {}", LocalDays::label(p.first + i as i64, "%-d %b"))
        }
        None => "Nothing in this period".into(),
    };
    widgets::panel(
        ui,
        "By day",
        &note,
        |ui| {
            table.set(charts::table_view(ui, "stats-by-day"));
            // The table has every measure.
            if !table.get() {
                ui.add_space(space::S8);
                ui.scope(|ui| {
                    ui.set_max_width(360.0);
                    let mut m = metric.get();
                    if widgets::segmented(ui, &mut m, &METRICS) {
                        metric.set(m);
                        ui.data_mut(|d| d.insert_persisted(id, m));
                        // The note above names the best day by this measure from the next frame.
                        ui.ctx().request_repaint();
                    }
                });
            }
        },
        |ui| {
            let metric = metric.get();
            let value = |d: &Day| day_value(d, metric);
            let days_of = &p.now.days;
            if table.get() {
                // Newest first, the days anything was recorded.
                let list: Vec<(&i64, &Day)> = days_of.iter().rev().filter(|(_, d)| d.jumps > 0 || d.ly > 0.0 || d.earned != 0 || d.play_secs > 0).collect();
                if list.is_empty() {
                    ui.add(egui::Label::new(role::SECONDARY.paragraph(none_in(gs, p.window, "Nothing recorded in this period."))).wrap());
                    return;
                }
                let row = |i: usize| {
                    let (day, d) = list[i];
                    vec![LocalDays::label(*day, "%d %b %Y"), group_digits(i64::from(d.jumps)), group_digits(d.ly.round() as i64), earned(d.earned), career::duration(d.play_secs)]
                };
                charts::table(ui, "stats-by-day", &["Day", "Jumps", "Light years", "Earned", "Time"], list.len(), &row, 236.0);
                return;
            }
            let what = ["No jumps", "No jumps", "Nothing earned", "No time in the game"][usize::from(metric)];
            if !days_of.values().any(|d| value(d) != 0.0) {
                ui.add(egui::Label::new(role::SECONDARY.paragraph(none_in(gs, p.window, &format!("{what} in this period.")))).wrap());
                return;
            }
            // Days are the commander's calendar days (local time), for the columns, the axis and the tooltip alike: the
            // period's days edge to edge, an empty one too.
            let first = p.first;
            let values: Vec<f64> = p.days.iter().map(value).collect();
            let label = |i: usize| LocalDays::label(first + i as i64, "%d %b");
            let mark = |i: usize| match metric {
                0 => group_digits(values[i].round() as i64),
                1 => format!("{} ly", group_digits(values[i].round() as i64)),
                2 => short_credits(values[i].round() as i64),
                _ => format!("{:.1} h", values[i]),
            };
            // What the day did, the measure shown first.
            let tip = |i: usize| {
                let day = first + i as i64;
                let facts = match days_of.get(&day) {
                    Some(d) => {
                        let all = [
                            Some(plural(d.jumps as usize, "jump", "jumps")),
                            (d.ly > 0.0).then(|| format!("{} ly", group_digits(d.ly.round() as i64))),
                            (d.earned != 0).then(|| format!("{} earned", earned(d.earned))),
                            (d.play_secs > 0).then(|| format!("{} in the game", career::duration(d.play_secs))),
                        ];
                        let shown = usize::from(metric.min(3));
                        all[shown].iter().chain(all.iter().enumerate().filter(|(k, _)| *k != shown).filter_map(|(_, f)| f.as_ref())).cloned().collect()
                    }
                    None => vec!["nothing recorded".to_string()],
                };
                (LocalDays::label(day, "%d %b"), facts)
            };
            let axis = |v: f64| match metric {
                2 => compact_credits(v.round() as i64),
                3 => format!("{} h", (v * 10.0).round() / 10.0),
                _ => group_digits(v.round() as i64),
            };
            let y = charts::Y { log: false, unit: if metric == 3 { 0.1 } else { 1.0 }, reach: None, label: &axis };
            let name = format!("{} by day", METRICS[usize::from(metric)].1);
            charts::columns(ui, "stats-by-day", &charts::Columns { name: &name, values: &values, label: &label, mark: &mark, tip: &tip, y, height: 236.0, color: 0, pinned: None });
        },
    );
}

fn period_activities(ui: &mut Ui, gs: &GameState, p: &Period, span: &str) {
    let s = &p.now;
    let n = |v: usize| group_digits(v as i64);
    let mut list: Vec<Activity> = Vec::new();

    let mut a = Activity::new("Travel");
    if s.jumps > 0 || s.carrier_jumps > 0 || s.docks > 0 {
        a.headline = Some((format!("{} ly", group_digits(s.ly.round() as i64)), plural(s.jumps, "jump in your own ships", "jumps in your own ships")));
        if s.systems > 0 {
            a.facts.push(("Systems jumped to".into(), format!("{} · {} new", n(s.systems), n(s.first_visits))));
        }
        if s.docks > 0 {
            a.facts.push(("Docked".into(), format!("{} at {}", plural(s.docks, "time", "times"), plural(s.stations, "station", "stations"))));
        }
        if s.carrier_jumps > 0 {
            a.facts.push(("Carrier jumps you rode".into(), n(s.carrier_jumps)));
        }
    }
    list.push(a);

    let mut a = Activity::new("Trade");
    if s.sales > 0 {
        a.headline = Some((format!("{}{}", if s.trade_profit > 0 { "+" } else { "" }, short_credits(s.trade_profit)), "profit on cargo sold".into()));
        a.facts.push(("Sales".into(), format!("{} · {} t", n(s.sales), group_digits(s.tonnes_sold))));
        if s.tonnes_sold > 0 {
            a.facts.push(("Profit per tonne".into(), short_credits(s.trade_profit / s.tonnes_sold)));
        }
    } else if s.money.cargo_bought > 0 {
        a.headline = Some((short_credits(s.money.cargo_bought), "of cargo bought, none of it sold".into()));
    }
    if s.sales > 0 && s.money.cargo_bought > 0 {
        a.facts.push(("Cargo bought".into(), short_credits(s.money.cargo_bought)));
    }
    if s.money.unsold_cargo > 0 && s.sales > 0 {
        a.facts.push(("Bought and not sold".into(), short_credits(s.money.unsold_cargo)));
    }
    list.push(a);

    let mut a = Activity::new("Combat");
    if s.kills > 0 || s.deaths > 0 {
        a.headline = Some((n(s.kills), if s.kills == 1 { "kill for a bounty or a combat bond" } else { "kills for bounties and combat bonds" }.into()));
        if s.kill_rewards > 0 {
            a.facts.push(("Worth".into(), short_credits(s.kill_rewards)));
        }
        if s.bond_kills > 0 {
            a.facts.push(("For combat bonds".into(), n(s.bond_kills)));
        }
        let cashed: i64 = s.money.income.iter().filter(|f| matches!(f.category, LedgerCategory::Bounties | LedgerCategory::CombatBonds)).map(|f| f.amount).sum();
        if cashed > 0 {
            a.facts.push(("Handed in".into(), short_credits(cashed)));
        }
        a.facts.push(("Deaths".into(), n(s.deaths)));
    }
    list.push(a);

    let mut a = Activity::new("Exploration");
    if s.scanned > 0 || s.mapped > 0 || s.data_sold > 0 {
        a.headline = Some((n(s.scanned), "stars and planets scanned".into()));
        if s.first_discoveries > 0 {
            a.facts.push(("First discovered by you".into(), n(s.first_discoveries)));
        }
        if s.mapped > 0 {
            a.facts.push(("Planets mapped".into(), format!("{} · {} within target", n(s.mapped), n(s.efficient))));
        }
        if s.first_mapped > 0 {
            a.facts.push(("First mapped by you".into(), n(s.first_mapped)));
        }
        if s.codex_new > 0 {
            a.facts.push(("New codex entries".into(), n(s.codex_new)));
        }
        if s.data_sold > 0 {
            a.facts.push(("Data sold".into(), short_credits(s.data_sold)));
        }
    }
    list.push(a);

    let mut a = Activity::new("Exobiology");
    if s.organics > 0 || s.organic_sold > 0 {
        a.headline = Some((n(s.organics), "species analysed".into()));
        if s.organic_value > 0 {
            a.facts.push(("Worth at Vista Genomics".into(), short_credits(s.organic_value)));
        }
        if s.organic_first > 0 {
            a.facts.push(("Likely logged first".into(), n(s.organic_first)));
        }
        if s.organic_sold > 0 {
            a.facts.push(("Data sold".into(), short_credits(s.organic_sold)));
        }
    }
    list.push(a);

    let mut a = Activity::new("Mining");
    if s.refined > 0 || s.prospected > 0 || s.mined_sold > 0 {
        a.headline = Some((format!("{} t", group_digits(s.refined)), "refined".into()));
        if s.mining_sessions > 0 {
            a.facts.push(("Mining sessions".into(), n(s.mining_sessions)));
        }
        if s.prospected > 0 {
            a.facts.push(("Asteroids prospected".into(), group_digits(i64::from(s.prospected))));
        }
        if s.cracked > 0 {
            a.facts.push(("Asteroids cracked".into(), group_digits(i64::from(s.cracked))));
        }
        if s.mined_sold > 0 {
            a.facts.push(("Mined and found cargo sold".into(), format!("{} t", group_digits(s.mined_sold))));
        }
    }
    list.push(a);

    let mut a = Activity::new("Missions");
    if s.missions_completed + s.missions_failed + s.missions_abandoned > 0 {
        a.headline = Some((n(s.missions_completed), "completed".into()));
        if s.mission_rewards > 0 {
            a.facts.push(("Rewards".into(), short_credits(s.mission_rewards)));
        }
        if s.missions_failed > 0 {
            a.facts.push(("Failed".into(), n(s.missions_failed)));
        }
        if s.missions_abandoned > 0 {
            a.facts.push(("Abandoned".into(), n(s.missions_abandoned)));
        }
    }
    list.push(a);

    let (shown, quiet): (Vec<Activity>, Vec<Activity>) = list.into_iter().partition(Activity::any);
    if shown.is_empty() {
        let why = why_empty(gs, p.window).unwrap_or_else(|| "You played, but none of what these cards count: no jumps, docking, trade, kills, scans, samples, mining or missions.".into());
        widgets::empty(ui, icon::CALENDAR_BLANK, &format!("Nothing in {span}"), &why);
        return;
    }
    if !quiet.is_empty() {
        let names: Vec<String> = quiet.iter().map(|a| a.title.to_lowercase()).collect();
        quiet_line(ui, &format!("No {} in {span}. Ranks and career totals are on the Career tab.", names.join(", ")));
    }
    widgets::masonry(ui, 3, 290.0, &shown, |ui, a| activity_card(ui, gs, a));
}

// ---------------------------------------------------------------------------------------------
// Ships

/// A ship's row: its summary and what it's called.
struct ShipRow {
    s: ShipSummary,
    /// The name it shows under: its own name, or its type.
    title: String,
    /// Its type and ident, or what the row stands for when it isn't a ship.
    detail: String,
    /// Still in the fleet (not sold).
    owned: bool,
    /// When it was bought and sold, as far as the journals go.
    bought: Option<Timestamp>,
    sold: Option<Timestamp>,
}

fn ship_row(gs: &GameState, s: ShipSummary) -> ShipRow {
    let Some(id) = s.ship else {
        return ShipRow { s, title: "Out of your ships".into(), detail: "on foot, in taxis and dropships, crewing for others".into(), owned: true, bought: None, sold: None };
    };
    let (ty, name, ident) = nexus_model::ships::ship_names(gs, id);
    let ty = if ty.is_empty() { "A ship".to_string() } else { ty };
    let title = if name.trim().is_empty() { ty.clone() } else { name.trim().to_string() };
    let detail = match (title == ty, ident.is_empty()) {
        (true, true) => String::new(),
        (true, false) => ident,
        (false, true) => ty,
        (false, false) => format!("{ty} · {ident}"),
    };
    let rec = gs.history.ships.get(&id);
    ShipRow { s, title, detail, owned: gs.fleet.ships.contains_key(&id), bought: rec.and_then(|r| r.bought).map(|b| b.0), sold: rec.and_then(|r| r.sold).map(|x| x.0) }
}

fn ships_tab(ui: &mut Ui, gs: &GameState) {
    let now = Timestamp::now();
    let (days, window) = pick_period(ui, gs, now);
    let span = span_words(days);
    let summaries = cached(ui, "ships", (gs.cmdr.key(), &gs.cmdr.name, days, window.start, now.0 / 10), || nexus_model::ships::per_ship(gs, window));
    let rows: Vec<ShipRow> = summaries.iter().cloned().map(|s| ship_row(gs, s)).collect();
    if rows.iter().all(|r| r.s.ship.is_none()) {
        // As far under the period row as the tiles would be.
        widgets::page_gap(ui);
        let why = why_empty(gs, window).unwrap_or_else(|| "Your journals don't show you in one of your ships in it.".into());
        widgets::empty(ui, icon::ROCKET_LAUNCH, &format!("No ship flown in {span}"), &why);
        return;
    }
    widgets::page_gap(ui);
    let ships: Vec<&ShipRow> = rows.iter().filter(|r| r.s.ship.is_some()).collect();
    // The ship that did most by a measure, and how much.
    let top = |f: &dyn Fn(&ShipSummary) -> f64| ships.iter().copied().filter(|r| f(&r.s) > 0.0).max_by(|a, b| f(&a.s).total_cmp(&f(&b.s)));
    tile_row(ui, |cs| {
        cs.add(|ui| match top(&|s| s.play_secs as f64) {
            Some(r) => plain_tile(ui, "Most time in", &career::duration(r.s.play_secs), &r.title),
            None => plain_tile(ui, "Most time in", "—", "No time in a ship"),
        });
        cs.add(|ui| match top(&|s| s.earned() as f64) {
            Some(r) => plain_tile(ui, "Earned most", &short_credits(r.s.earned()), &r.title),
            None => plain_tile(ui, "Earned most", "—", "Nothing earned in a ship"),
        });
        cs.add(|ui| match top(&|s| s.ly) {
            Some(r) => plain_tile(ui, "Jumped farthest", &format!("{} ly", group_digits(r.s.ly.round() as i64)), &format!("{} · {}", r.title, plural(r.s.jumps, "jump", "jumps"))),
            None => plain_tile(ui, "Jumped farthest", "—", "No jumps in your ships"),
        });
        cs.add(|ui| {
            let gone = ships.iter().filter(|r| !r.owned).count();
            let note = if gone > 0 { format!("{} no longer in your fleet", group_digits(gone as i64)) } else { format!("Of the {} in your fleet", group_digits(gs.fleet.ships.len() as i64)) };
            plain_tile(ui, "Ships flown", &group_digits(ships.len() as i64), &note);
        });
    });
    widgets::page_gap(ui);
    // The ship picked in the table, or the one with the most time.
    // Each commander's own pick: ship ids are counted per commander, so another's would name another ship.
    let sel_id = egui::Id::new(("stats-ship", gs.cmdr.key(), &gs.cmdr.name));
    let picked: Option<Option<u64>> = ui.data(|d| d.get_temp::<Option<u64>>(sel_id));
    let selected = picked.filter(|p| rows.iter().any(|r| r.s.ship == *p)).unwrap_or(rows[0].s.ship);
    let mut clicked = None;
    let coverage = match gs.history.first() {
        Some(f) => format!("From your journals, back to {}.", f.to_local_string("%-d %b %Y")),
        None => "From your journals, as Elite Nexus reads them.".into(),
    };
    let counted = format!("{coverage} Time counts for the ship you were in, and what you did on foot beside it (sampling on its planet, selling where it's docked) counts for it too. Taxis, dropships, crewing for others, kills on foot and walks elsewhere have a row of their own.\n\nA sale's profit counts for the ship that sold the cargo, and a bounty or a combat bond for the ship that made the kill, when it was made (a voucher can still be lost before it's handed in). Data, mission rewards and the rest count for the ship you were paid with, wherever the work was done. Time counts while it was the ship you were in, docked or flying.");
    widgets::panel(ui, "Ship by ship", "Click a heading to sort, a row for the ship in full", |_| {}, |ui| {
        clicked = ships_table(ui, &rows, selected);
        widgets::block_gap(ui);
        widgets::explain(ui, "stats-ships-counted", "How each ship's figures are counted", &counted);
    });
    if let Some(c) = clicked {
        ui.data_mut(|d| d.insert_temp(sel_id, c));
    }
    widgets::page_gap(ui);
    if let Some(r) = rows.iter().find(|r| r.s.ship == clicked.unwrap_or(selected)) {
        ship_detail(ui, gs, r);
    }
}

/// A ship's name over its type and ident in a table's first cell, with a tag when it's gone from the fleet.
fn ship_cell(ui: &mut Ui, r: &ShipRow) {
    let out = r.s.ship.is_none();
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().interact_size.y = 0.0;
            ui.add(egui::Label::new(NAME.with_color(if out { pal::DIM } else { pal::TEXT }).text(&r.title)).truncate());
            if r.sold.is_some() {
                widgets::badge(ui, "sold", pal::GRAY);
            } else if !r.owned {
                widgets::badge(ui, "gone", pal::GRAY).on_hover_text("No longer in your fleet, and your journals don't show it sold");
            }
        });
        if !r.detail.is_empty() {
            ui.add(egui::Label::new(role::SECONDARY.text(&r.detail)).truncate());
        }
    });
}

/// The table of ships; returns the row clicked.
fn ships_table(ui: &mut Ui, rows: &[ShipRow], selected: Option<u64>) -> Option<Option<u64>> {
    use egui_extras::Column;
    const TABLE: &str = "stats-ships";
    // Ten columns need about 960 points (the ship's at its narrowest): below that, the dates go.
    let wide = ui.available_width() >= 980.0;
    let mut sort = widgets::TableSort::load(ui, TABLE);
    let mut clicked = None;
    // Sortable columns: 0 ship, 1 time, 2 jumps, 3 distance, 4 earned, 5 kills, 6 deaths, 7 costs, 8 bought, 9 sold.
    let mut heads: Vec<(&str, u8, bool, f32)> =
        vec![("Time", 1, true, 84.0), ("Jumps", 2, true, 60.0), ("Distance", 3, true, 84.0), ("Earned", 4, true, 92.0), ("Kills", 5, true, 52.0), ("Deaths", 6, true, 60.0), ("Costs", 7, true, 84.0)];
    if wide {
        heads.extend([("Bought", 8, true, 104.0), ("Sold", 9, true, 104.0)]);
    }
    widgets::table(ui, if wide { "stats-ships/wide" } else { "stats-ships/narrow" }, |t| {
        // Columns of fixed widths, the ship's taking the rest; the page scrolls, so the table doesn't scroll inside it.
        let mut t = t.vscroll(false).sense(Sense::click()).column(widgets::flex_column(170.0));
        for (.., w) in &heads {
            t = t.column(Column::exact(*w).clip(true));
        }
        t.header(36.0, |mut h| {
            h.col(|ui| widgets::th_sort(ui, "Ship", 0, &mut sort, TABLE, false));
            for (text, col, desc, _) in &heads {
                h.col(|ui| widgets::right(ui, |ui| widgets::th_sort(ui, text, *col, &mut sort, TABLE, *desc)));
            }
        })
        .body(|body| {
            // In the order a heading clicked this frame asks for.
            let order = sort.order(rows, |a, b, c| match c {
                0 => widgets::cmp_text(&a.title, &b.title),
                1 => a.s.play_secs.cmp(&b.s.play_secs),
                2 => a.s.jumps.cmp(&b.s.jumps),
                3 => a.s.ly.total_cmp(&b.s.ly),
                4 => a.s.earned().cmp(&b.s.earned()),
                5 => a.s.kills.cmp(&b.s.kills),
                6 => a.s.deaths.cmp(&b.s.deaths),
                7 => a.s.costs().cmp(&b.s.costs()),
                8 => a.bought.cmp(&b.bought),
                _ => a.sold.cmp(&b.sold),
            });
            body.rows(54.0, rows.len(), |mut row| {
                let r = &rows[order[row.index()]];
                row.set_selected(r.s.ship == selected);
                let out = r.s.ship.is_none();
                row.col(|ui| ship_cell(ui, r));
                // A dash in `DIM` for nothing.
                let num = |ui: &mut Ui, some: bool, text: String, ink: Color32| {
                    if some {
                        widgets::td_num(ui, role::BODY.with_color(ink).text(text));
                    } else {
                        widgets::td_num(ui, role::BODY.with_color(pal::DIM).text("—"));
                    }
                };
                let earned = r.s.earned();
                row.col(|ui| num(ui, r.s.play_secs > 0, career::duration(r.s.play_secs), pal::TEXT));
                row.col(|ui| num(ui, r.s.jumps > 0, group_digits(r.s.jumps as i64), pal::TEXT));
                row.col(|ui| num(ui, r.s.ly > 0.0, format!("{} ly", group_digits(r.s.ly.round() as i64)), pal::TEXT));
                row.col(|ui| num(ui, earned != 0, if earned < 0 { format!("\u{2212}{}", short_credits(-earned)) } else { short_credits(earned) }, if earned < 0 { pal::BAD_TEXT } else { pal::TEXT }));
                row.col(|ui| num(ui, r.s.kills > 0, group_digits(r.s.kills as i64), pal::TEXT));
                row.col(|ui| num(ui, r.s.deaths > 0, group_digits(r.s.deaths as i64), pal::BAD_TEXT));
                row.col(|ui| num(ui, r.s.costs() > 0, short_credits(r.s.costs()), pal::TEXT));
                if wide {
                    // Dates the journals hold; a ship bought before them says so on hover.
                    let date = |t: Option<Timestamp>| t.map(|t| t.to_local_string("%-d %b %Y"));
                    row.col(|ui| match (date(r.bought), out) {
                        (Some(d), _) => num(ui, true, d, pal::TEXT),
                        (None, true) => {}
                        (None, false) => {
                            widgets::td_num(ui, role::BODY.with_color(pal::DIM).text("—"))
                                .on_hover_text("No purchase in your journals: bought before them, or a ship you didn't buy (the one you started with, a free one after a rebuy you couldn't pay)");
                        }
                    });
                    row.col(|ui| {
                        if let Some(d) = date(r.sold) {
                            num(ui, true, d, pal::TEXT);
                        }
                    });
                }
                if row.response().clicked() {
                    clicked = Some(r.s.ship);
                }
            });
        });
    });
    clicked
}

/// One ship in full: when it joined and left the fleet, what it did as figures, where its credits came from, what it
/// cost and what else it did.
fn ship_detail(ui: &mut Ui, gs: &GameState, r: &ShipRow) {
    let s = &r.s;
    widgets::panel(ui, &r.title, &capital(&r.detail), |_| {}, |ui| {
        if let Some(id) = s.ship {
            let rec = gs.history.ships.get(&id);
            let mut life = Vec::new();
            match rec.and_then(|x| x.bought) {
                Some((t, price)) => life.push(format!("Bought on {} for {}", t.to_local_string("%-d %b %Y"), short_credits(price))),
                None => life.push("No purchase in your journals (bought before them, or not bought at all)".into()),
            }
            match rec.and_then(|x| x.sold) {
                Some((t, Some(price))) => life.push(format!("sold on {} for {}", t.to_local_string("%-d %b %Y"), short_credits(price))),
                Some((t, None)) => life.push(format!("sold on {} (the journal gives no price)", t.to_local_string("%-d %b %Y"))),
                None if r.owned => life.push("in your fleet now".into()),
                None => life.push("no longer in your fleet".into()),
            }
            ui.add(egui::Label::new(role::SECONDARY.paragraph(life.join(", "))).wrap());
            widgets::block_gap(ui);
        }
        let (earned, costs) = (s.earned(), s.costs());
        let (time, jumps, ly) = (career::duration(s.play_secs), group_digits(s.jumps as i64), format!("{} ly", group_digits(s.ly.round() as i64)));
        let (earned_text, costs_text) = (signed_credits(earned), signed_credits(-costs));
        let earned_ink = if earned < 0 { pal::BAD_TEXT } else { pal::GOOD };
        widgets::figure_row(
            ui,
            &[
                Figure::new(&time, "In the game").zero(s.play_secs == 0),
                Figure::new(&jumps, "Jumps").zero(s.jumps == 0),
                Figure::new(&ly, "Distance").zero(s.ly <= 0.0),
                Figure::new(&earned_text, "Earned").color(earned_ink).zero(earned == 0),
                Figure::new(&costs_text, "Costs").color(pal::BAD_TEXT).zero(costs == 0),
            ],
        );
        widgets::divider(ui);
        // The parts above zero, biggest first.
        let parts = |list: &[(&str, i64)]| -> Vec<Part> {
            let mut v: Vec<Part> = list.iter().filter(|(_, a)| *a > 0).map(|(l, a)| Part { label: (*l).into(), amount: *a }).collect();
            v.sort_by_key(|p| std::cmp::Reverse(p.amount));
            v
        };
        let earned = parts(&[
            ("Trade profit", s.trade),
            ("Bounties and bonds, at the kill", s.combat),
            ("Exploration data", s.exploration),
            ("Exobiology data", s.exobiology),
            ("Mined and found cargo", s.mining),
            ("Mission rewards", s.missions),
        ]);
        let costs = parts(&[("Rebuys", s.rebuys), ("Repairs", s.repairs), ("Fuel", s.fuel), ("Ammunition, limpets and restocking", s.ammo), ("Trade at a loss", -s.trade)]);
        let mut did: Vec<(String, String)> = Vec::new();
        let count = |n: usize| group_digits(n as i64);
        for (label, n) in [("Kills for bounties and combat bonds", s.kills), ("Deaths", s.deaths), ("Stars and planets scanned", s.scanned), ("Planets mapped", s.mapped), ("Species analysed", s.organics)] {
            if n > 0 {
                did.push((label.into(), count(n)));
            }
        }
        if s.refined > 0 {
            did.push(("Tonnes refined".into(), group_digits(s.refined)));
        }
        let heading = |ui: &mut Ui, text: &str| {
            ui.label(role::LABEL.text(text));
        };
        widgets::split(
            ui,
            0.5,
            300.0,
            |ui| {
                heading(ui, "Where its credits came from");
                if earned.is_empty() {
                    ui.add(egui::Label::new(role::SECONDARY.paragraph("Nothing earned in it in this period.")).wrap());
                } else {
                    breakdown(ui, ("ship-earned", s.ship), &earned, 6);
                }
            },
            |ui| {
                heading(ui, "What it cost");
                if costs.is_empty() {
                    ui.add(egui::Label::new(role::SECONDARY.paragraph("Nothing paid for it in this period.")).wrap());
                } else {
                    breakdown(ui, ("ship-costs", s.ship), &costs, 4);
                }
                if !did.is_empty() {
                    widgets::block_gap(ui);
                    heading(ui, "What it did");
                    facts(ui, &did);
                }
            },
        );
    });
}

// ---------------------------------------------------------------------------------------------
// All statistics

fn all_tab(ui: &mut Ui, gs: &GameState) {
    let Some(stats) = gs.cmdr.statistics.as_deref() else {
        widgets::empty(ui, icon::LIST_BULLETS, "No statistics yet", "The game writes them each time you log in: start Elite Dangerous and load your commander.");
        return;
    };
    let c = Career::new(stats);
    let zeros_id = egui::Id::new("stats-show-zeros");
    let search_id = egui::Id::new("stats-search");
    let mut zeros: bool = ui.data_mut(|d| *d.get_persisted_mut_or(zeros_id, false));
    let mut search: String = ui.data(|d| d.get_temp::<String>(search_id)).unwrap_or_default();
    widgets::filter_card(ui, |f| {
        f.field("Find a statistic", "Matches a figure's name, or its group's", |ui| {
            if widgets::search_field(ui, &mut search, "A name or a group", 280.0).changed() {
                ui.data_mut(|d| d.insert_temp(search_id, search.clone()));
            }
        });
        f.field("Show zeros", "Figures at zero are put away, and each group says how many: this lists them too (remembered)", |ui| {
            if widgets::switch(ui, &mut zeros).changed() {
                ui.data_mut(|d| d.insert_persisted(zeros_id, zeros));
            }
        });
    });
    let needle = search.trim().to_lowercase();
    let mut quiet: Vec<&str> = Vec::new();
    let mut groups: Vec<(&str, Vec<career::Figure>, usize)> = Vec::new();
    for g in career::GROUPS {
        let figures = c.figures(g.key);
        if figures.is_empty() {
            continue;
        }
        let matching: Vec<career::Figure> = figures.into_iter().filter(|f| needle.is_empty() || f.label.to_lowercase().contains(&needle) || g.title.to_lowercase().contains(&needle)).collect();
        let zero = matching.iter().filter(|f| f.is_zero()).count();
        if !matching.is_empty() && zero == matching.len() && !zeros {
            quiet.push(g.title);
            continue;
        }
        if !matching.is_empty() {
            groups.push((g.title, matching, zero));
        }
    }
    let when = as_of(gs);
    let what = "Every figure the game keeps about your career, in plain words. The game updates them only at login, so today's play shows from your next one.";
    // When they were written, and which are all at zero, are facts that stay when the explanation is closed.
    let mut fact = if when.is_empty() { String::new() } else { format!("As the game wrote them at your last login ({when}).") };
    if !quiet.is_empty() {
        let lead = if needle.is_empty() { "All at zero" } else { "Matching, but all at zero" };
        fact.push_str(&format!("{}{lead}: {}. Show zeros lists them.", if fact.is_empty() { "" } else { " " }, quiet.join(", ")));
    }
    let shown: usize = groups.iter().map(|(_, f, zero)| if zeros { f.len() } else { f.len() - zero }).sum();
    widgets::page_gap(ui);
    widgets::results_note(ui, "stats.all", what, &fact, &plural(shown, "figure", "figures"));
    widgets::page_gap(ui);
    if groups.is_empty() {
        let hint = match (needle.is_empty(), quiet.is_empty()) {
            (true, _) => "Every figure the game wrote is zero so far: turn on Show zeros to list them.".to_string(),
            (false, false) => format!("Only figures at zero match \u{201c}{}\u{201d}: turn on Show zeros to see them.", search.trim()),
            (false, true) => format!("No statistic matches \u{201c}{}\u{201d}.", search.trim()),
        };
        widgets::empty(ui, icon::MAGNIFYING_GLASS, "Nothing to show", &hint);
        return;
    }
    widgets::masonry(ui, 3, 300.0, &groups, |ui, (title, figures, zero)| {
        widgets::card(ui, title, |ui| {
            let rows: Vec<(String, String)> = figures.iter().filter(|f| zeros || !f.is_zero()).map(|f| (f.label.clone(), f.shown())).collect();
            // The rows' own padding stands in for part of the gap under the title.
            ui.add_space(-7.0);
            facts(ui, &rows);
            if !zeros && *zero > 0 {
                ui.add_space(space::S4);
                ui.label(role::SECONDARY.text(format!("and {zero} at zero")));
            }
        });
    });
}

// ---------------------------------------------------------------------------------------------
// The balance chart's axis

/// The balance as a step line over [`start`, `now`], as (unix seconds, credits): it starts at the balance held when
/// the period began (the last sample before it) and runs to today at `current`. The balance the game last gave
/// (`current`) is booked at `current_at`, the last event read, not at `now`: a change after the last sample happened
/// then, and booking it today showed a change on a day you didn't play.
pub(crate) fn credit_steps(samples: &[(Timestamp, i64)], start: i64, now: i64, current: i64, current_at: i64) -> Vec<(i64, i64)> {
    let mut pts: Vec<(i64, i64)> = Vec::new();
    let before = samples.iter().rev().find(|(t, _)| t.0 < start).map(|(_, v)| *v);
    // The last event read came before the period: the balance the game gave then is the one the period began with.
    let before = if current_at < start { before.map(|_| current) } else { before };
    let mut last = before;
    let mut last_t = start;
    if let Some(v) = before {
        pts.push((start, v));
    }
    for (t, v) in samples.iter().filter(|(t, _)| t.0 >= start && t.0 <= now) {
        if let Some(prev) = last {
            pts.push((t.0, prev));
        }
        pts.push((t.0, *v));
        last = Some(*v);
        last_t = t.0;
    }
    if let Some(prev) = last {
        if prev != current {
            let at = current_at.clamp(last_t, now);
            pts.push((at, prev));
            pts.push((at, current));
        }
        pts.push((now, current));
    }
    pts
}

/// What the balance chart's axis reaches besides its line. Its labels keep three figures ("1.23 B"), so a line that
/// moves by less than a fifth of its value sits in the middle of a band that tall (20 Cr at least): a flat balance
/// draws flat, where an axis fitted to its line stretched a few credits over the chart.
fn credit_reach(lo: f64, hi: f64) -> Option<(f64, f64)> {
    let band = (lo.abs().max(hi.abs()) * 0.2).max(20.0);
    let mid = (lo + hi) / 2.0;
    (hi - lo < band).then_some((mid - band / 2.0, mid + band / 2.0))
}

/// The balance chart's y axis for a line from `lo` to `hi`: ticks at steps its labels (`compact_credits`) tell apart,
/// around the line or the band a nearly flat one sits in ([`credit_reach`]).
fn credit_axis<'a>(lo: f64, hi: f64, log: bool, label: &'a dyn Fn(f64) -> String) -> charts::Y<'a> {
    let reach = credit_reach(lo, hi);
    let (a, b) = reach.map_or((lo, hi), |(a, b)| (lo.min(a), hi.max(b)));
    charts::Y { log, unit: charts::compact_unit(a.abs().max(b.abs())), reach, label }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_credit_line_steps_through_the_period() {
        let d = 86_400;
        let samples = [(Timestamp(10 * d), 100), (Timestamp(20 * d), 300), (Timestamp(25 * d), 200)];
        // From day 15: starts at the balance held then (100), steps at days 20 and 25, runs to today.
        // The balance the game last gave (250) is booked on the day of the last event read (26), not today (30).
        let pts = credit_steps(&samples, 15 * d, 30 * d, 250, 26 * d);
        let days: Vec<(i64, i64)> = pts.iter().map(|&(t, v)| (t / d, v)).collect();
        assert_eq!(days, vec![(15, 100), (20, 100), (20, 300), (25, 300), (25, 200), (26, 200), (26, 250), (30, 250)]);
        // All time: from the first sample.
        let pts = credit_steps(&samples, 10 * d, 30 * d, 200, 30 * d);
        assert_eq!(pts.first(), Some(&(10 * d, 100)));
        assert_eq!(pts.last(), Some(&(30 * d, 200)));
        // An event time before the last sample books it with that sample, never before it.
        let pts = credit_steps(&samples, 15 * d, 30 * d, 250, 22 * d);
        assert_eq!(pts[pts.len() - 3..].iter().map(|&(t, v)| (t / d, v)).collect::<Vec<_>>(), vec![(25, 200), (25, 250), (30, 250)]);
        // Nothing played in the period (the last event on day 26, the period from day 28): the period opens at the
        // balance the game gave last, flat, with no change booked today.
        let pts = credit_steps(&samples, 28 * d, 30 * d, 250, 26 * d);
        assert_eq!(pts, vec![(28 * d, 250), (30 * d, 250)]);
        // Nothing before or in the period: nothing to draw.
        assert!(credit_steps(&[], 0, 30 * d, 5, 0).is_empty());
    }

    #[test]
    fn a_period_is_whole_calendar_days() {
        // "7 days" is today and the six days before, from midnight on the commander's own clock; all time starts at the
        // first record.
        let now = Timestamp::parse("2026-11-05T15:30:00Z").expect("time");
        let mut cal = LocalDays::default();
        let start = range_start(7, now, Some(Timestamp(3)));
        assert_eq!(cal.day(start), cal.day(now) - 6);
        assert_eq!(cal.day(Timestamp(start.0 - 1)), cal.day(now) - 7, "it starts at a midnight");
        assert_eq!(range_start(0, now, Some(Timestamp(3))), Timestamp(3));
        assert_eq!(range_start(0, now, None), now);
    }

    /// The labels up the Balance chart for a line from `lo` to `hi`, as it draws them.
    fn labels((lo, hi): (f64, f64), log: bool) -> Vec<String> {
        let money = |v: f64| compact_credits(v.round() as i64);
        credit_axis(lo, hi, log, &money).ticks(lo, hi).into_iter().map(money).collect()
    }

    #[test]
    fn a_flat_balance_gets_labels_that_differ() {
        // A flat line sits in the middle of a band a fifth of its value tall (egui_plot's own marks once wrote "1.23 B"
        // on every line of one); a line that moves more has the axis to itself.
        assert_eq!(credit_reach(2e9, 2e9), Some((1.8e9, 2.2e9)));
        assert_eq!(credit_reach(100e6, 300e6), None);
        assert_eq!(labels((2e9, 2e9), false), ["1.80 B", "1.90 B", "2.00 B", "2.10 B", "2.20 B"]);
        assert_eq!(labels((0.0, 0.0), false), ["-10", "-5", "0", "5", "10"]);
        // Balances from nothing to a trillion, flat and moving by less than the labels show, on either scale: three to
        // five labels, all different.
        let mut v = 0.0;
        while v < 1e12 {
            for (lo, hi) in [(v, v), (v, v * 1.001 + 1.0)] {
                for log in [false, true] {
                    let l = labels((lo, hi), log);
                    assert!((2..=5).contains(&l.len()) && l.windows(2).all(|w| w[0] != w[1]), "{lo}..{hi}, log {log}: {l:?}");
                }
            }
            v = (v * 1.07 + 1.0).round();
        }
    }

    #[test]
    fn the_log_scale_always_has_labels() {
        // A balance between 2.1 and 4.6 billion reaches no power of ten: labelled at whole powers only, it had none.
        assert_eq!(labels((2.1e9, 4.6e9), true), ["2.00 B", "3.00 B", "4.00 B", "5.00 B"]);
        // A climb over powers of ten is labelled at 1, 2 and 5 times one, else at powers of ten.
        assert_eq!(labels((1.5e6, 9e6), true), ["1.0 M", "2.0 M", "5.0 M", "10.0 M"]);
        assert_eq!(labels((1e6, 3e7), true), ["1.0 M", "10.0 M", "100.0 M"]);
        assert_eq!(labels((1e3, 1e9), true), ["1,000", "100 k", "10.0 M", "1.00 B"]);
        // From 100 Cr to a trillion, flat or climbing up to ten thousandfold: two labels at least, all different.
        let mut v = 100.0;
        while v < 1e12 {
            for k in [1.0, 1.001, 2.5, 30.0, 1e4] {
                let l = labels((v, v * k), true);
                assert!(l.len() >= 2 && l.windows(2).all(|w| w[0] != w[1]), "{v} x{k}: {l:?}");
            }
            v = (v * 1.07).round();
        }
    }
}
