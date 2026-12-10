//! Mining › Where to mine: bodies worth landing on for Rhino surface mining, near you and along a route (Spansh's body
//! search), in your system (your own scans), and what your own runs gave on each ground. See surface_finder.rs for
//! what the data can and can't say.
//!
//! Laid out as the redesign's searches are (docs/DESIGN.md; Mining › Ring hotspots is its sibling): the filters in a
//! card with Search at the end, a results line, the bodies or stops in a panel with a hairline table, then In this
//! system and Your grounds as panels, and the notes on the data at the end.

use crate::jobs::Slot;
use crate::pages::navigation::PlannedRoute;
use crate::surface_finder::{self as sf, Around, Candidate, Found, Query, RouteStop};
use crate::theme::{Role, Weight, pal, role, space};
use crate::tours::{self, limits};
use crate::widgets::{self, Steps, Tone, footnote, th};
use egui::{Align, Color32, Layout, Response, RichText, Ui, Vec2};
use egui_extras::Column;
use egui_phosphor::regular as icon;
use nexus_data::ground_odds::{self, Share};
use nexus_data::grounds::{Class, Ground, Volcanism};
use nexus_data::names::group_digits;
use nexus_model::GameState;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    #[default]
    Near,
    Route,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Order {
    #[default]
    Nearest,
    MostLocations,
    /// The most locations likely to list the material searched for.
    BestOdds,
}

/// State of the Where to mine tab.
pub struct WhereUi {
    pub mode: Mode,
    class: Option<Class>,
    volcanism: Option<Volcanism>,
    /// The material looked for (as the game names it), or any.
    material: Option<&'static str>,
    min_locations: u32,
    /// Furthest from the arrival star, ls (0: any).
    max_ls: u32,
    /// Near you, ly.
    radius: u32,
    /// Along a route: how far from the line, ly.
    corridor: u32,
    stops: u32,
    /// The destination typed; empty: the end of the active route.
    to: String,
    order: Order,
    /// Rows shown near you.
    shown: usize,
    near: Slot<Result<Found, String>>,
    route: Slot<Result<Found, String>>,
    /// What the results were searched with (a route also its stops and destination).
    near_query: Option<Query>,
    route_query: Option<(Query, u32)>,
    /// The route's stops and their tags, made once when its result arrives (made again when a body is mined).
    route_stops: Option<RouteStops>,
    /// Start a search on the first frame (screenshot runs: `--tab where` / `--tab where-route`).
    autorun: bool,
}

impl Default for WhereUi {
    fn default() -> Self {
        WhereUi {
            mode: Mode::Near,
            class: None,
            volcanism: None,
            material: None,
            min_locations: 1,
            max_ls: 0,
            radius: 100,
            corridor: 25,
            stops: 10,
            to: String::new(),
            order: Order::Nearest,
            shown: ROWS,
            near: Slot::default(),
            route: Slot::default(),
            near_query: None,
            route_query: None,
            route_stops: None,
            autorun: false,
        }
    }
}

impl WhereUi {
    /// `where` searches near you on the first frame when `autorun`, `where:Monazite` looking for that material,
    /// `where-route` towards Colonia, `where-idle` waits for Search (screenshot runs).
    pub fn new(tab: Option<&str>, autorun: bool) -> Self {
        let mut ui = WhereUi::default();
        match tab {
            Some("where") => ui.autorun = autorun,
            Some("where-route") => (ui.mode, ui.to, ui.autorun) = (Mode::Route, "Colonia".into(), autorun),
            Some(t) if t.starts_with("where:") => {
                let asked = &t["where:".len()..];
                ui.material = ground_odds::materials().into_iter().find(|m| m.eq_ignore_ascii_case(asked));
                ui.autorun = autorun;
            }
            _ => {}
        }
        ui
    }
}

/// Rows shown at a time.
const ROWS: usize = 25;
/// Systems on a tour near you.
const TOUR_SYSTEMS: usize = 10;

/// What the tab asks the app to do.
pub enum Action {
    /// Open Navigation with this system as the destination.
    PlotTo(String),
    /// Make this the active route on Navigation.
    Follow(PlannedRoute),
}

const NO_PROMISE: &str = "No journal or feed says what a mining location holds: the game records what the Rhino's refinery made, not what was in the deposit. A ground, its odds and your own runs are leads, not promises.";

/// What each search does, before it has run: what it finds and where from, so it doesn't read as Ring hotspots, the
/// page's other finder.
const NEAR_INTRO: &str = "Landable bodies with planetary mining locations for the Rhino around you, nearest first, asked of Spansh's body search (the scans commanders share). For rings with hotspots to mine from your ship, use Ring hotspots.";
const ROUTE_INTRO: &str = "Stops on the way to a destination: in each stretch of the trip, the system nearby with the most mining locations for the Rhino, asked of Spansh. For rings with hotspots, use Ring hotspots.";

/// The steps of Along a route's distance from the line and its stops: the round values the planner offered, then on to
/// the most Spansh's own planners take.
const CORRIDOR_STEPS: [f64; 7] = [10.0, 25.0, 50.0, 100.0, 250.0, 500.0, 1_000.0];
const STOPS_STEPS: [f64; 9] = [5.0, 10.0, 25.0, 50.0, 100.0, 250.0, 500.0, 1_000.0, 2_000.0];

/// A table's heading row, and its rows: a two-line name cell ([`widgets::NameCell`]) needs 58.
const HEAD: f32 = 44.0;
const ROW: f32 = 58.0;
/// A name in a table: 14 pt Medium.
const NAME: Role = Role { weight: Weight::Medium, ..role::BODY };
/// A figure in a table: 14 pt SemiBold, tabular.
const VALUE: Role = role::BODY.semibold().tabular();
/// A plain number in a table.
const NUM: Role = role::BODY.tabular();
/// What a column's second line says: 13 pt `DIM`, tabular.
const UNDER: Role = role::SECONDARY.tabular();

/// What the odds rest on and what they can't know.
fn odds_note() -> String {
    format!(
        "Odds: of the mining locations commanders read on a ground in the game (a survey of {} locations up to {}), the share whose target panel \
         listed the material; ≈ is that share of a body's own locations, an average. A listing says the material is there to find, not how much, \
         and a ground with few locations read (rocky with rocky magma: {}) gives rough odds. In the game, target a location after a DSS scan and \
         its panel lists what it holds: look before you land.",
        group_digits(i64::from(ground_odds::locations_read())),
        ground_odds::SURVEYED,
        ground_odds::ROCKY_MAGMA.locations,
    )
}

pub fn show(ui: &mut Ui, gs: &GameState, st: &mut WhereUi, spansh: &nexus_spansh::Spansh, rt: &tokio::runtime::Handle, route_end: Option<&str>) -> Option<Action> {
    let mut action = None;
    let own = sf::own_grounds(gs);
    match st.mode {
        Mode::Near => near_you(ui, gs, st, spansh, rt, &own, &mut action),
        Mode::Route => along_route(ui, gs, st, spansh, rt, route_end, &own, &mut action),
    }
    widgets::page_gap(ui);
    this_system(ui, gs, st.material);
    widgets::page_gap(ui);
    your_grounds(ui, &own);
    action
}

/// Where the counts and odds come from and what they can't know, closed until clicked, at the end of each card that
/// shows them (Bodies, Stops, In this system).
fn data_notes(ui: &mut Ui) {
    widgets::explain_with(ui, "where-to-mine-data", "Where these figures come from", |ui| {
        for n in [COUNTS_NOTE.to_string(), odds_note(), NO_PROMISE.to_string()] {
            ui.add(egui::Label::new(role::SECONDARY.paragraph(n)).wrap());
        }
    });
}

const COUNTS_NOTE: &str = "Mining-location counts come from FSS and DSS scans commanders share through EDDN (EDMC, EDDiscovery…), collected by Spansh. Only scans since the Rhino update (September 2026) carry them, so a body without a count may still have mining locations.";

/// "Rocky ice · you worked 3": an option, with how many locations you worked on such ground.
fn option_text(label: &str, worked: usize) -> String {
    if worked > 0 { format!("{label} · you worked {worked}") } else { label.to_string() }
}

/// The filters both searches share: the ground, the material and how many locations.
fn ground_fields(f: &mut widgets::Filters, st: &mut WhereUi, own: &[sf::GroundYield]) {
    f.field("Class", "The body's class, as the game reports it. Your grounds shows what your own runs gave on each class and volcanism.", |ui| {
        widgets::select(ui, "where-class", st.class.map_or("Any class", Class::label), 200.0, |ui| {
            ui.selectable_value(&mut st.class, None, "Any class");
            for c in Class::ALL {
                let worked = own.iter().filter(|y| y.ground.is_some_and(|g| g.class == c)).map(|y| y.locations).sum();
                ui.selectable_value(&mut st.class, Some(c), option_text(c.label(), worked));
            }
        });
    });
    f.field(
        "Volcanism",
        "What the body's volcanism erupts, as the game reports it, minor or major alike. Silicate magma isn't offered: no body Spansh knows has it.",
        |ui| {
            widgets::select(ui, "where-volcanism", st.volcanism.map_or("Any volcanism", |v| v.label()), 230.0, |ui| {
                ui.selectable_value(&mut st.volcanism, None, "Any volcanism");
                for v in sf::searchable_volcanism() {
                    let worked = own.iter().filter(|y| y.ground.is_some_and(|g| g.volcanism == v)).map(|y| y.locations).sum();
                    ui.selectable_value(&mut st.volcanism, Some(v), option_text(v.label(), worked));
                }
            });
        },
    );
    f.field(
        "Material",
        "A material the Rhino mines. The grounds where it turned up show below, each body gets its odds of it, and with no class picked only the classes where it turned up are searched.",
        |ui| {
            widgets::select(ui, "where-material", st.material.unwrap_or("Any material"), 200.0, |ui| {
                ui.selectable_value(&mut st.material, None, "Any material");
                for m in ground_odds::materials() {
                    ui.selectable_value(&mut st.material, Some(m), m);
                }
            });
        },
    );
    f.field("Mining locations", "", |ui| {
        widgets::segmented(ui, &mut st.min_locations, &[(1, "1+"), (5, "5+"), (10, "10+"), (20, "20+")]);
    });
}

fn arrival_field(f: &mut widgets::Filters, st: &mut WhereUi) {
    f.field("From the star", "", |ui| {
        widgets::segmented(ui, &mut st.max_ls, &[(0, "Any"), (25_000, "≤ 25,000 ls"), (5_000, "≤ 5,000 ls"), (1_000, "≤ 1,000 ls")]);
    });
}

/// The filter card's Search, at the end of its row: true when pressed. Greyed out until the search can run.
fn search_action(f: &mut widgets::Filters, busy: bool, ready: bool) -> bool {
    f.action(|ui| {
        ui.add_enabled_ui(ready || busy, |ui| widgets::search_action(ui, "Search", busy.then_some("Searching…"))).inner
    })
}

/// "a, b and c".
fn and_list(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// Where the material looked for turned up, as a row of the filter card of its own: each ground with its share of the
/// locations read there, a click searching that ground; then the grounds where none listed it.
fn material_grounds(f: &mut widgets::Filters, st: &mut WhereUi) {
    let Some(m) = st.material else { return };
    f.field(&format!("{m} turned up on"), "", |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(6.0);
            for (g, s) in ground_odds::grounds_for(m) {
                let on = st.class == Some(g.class) && st.volcanism == g.volcanism;
                let tip = format!("{} of the {} locations read on {} listed it. Click to search this ground.", s.listed, s.of, g.label().to_lowercase());
                if widgets::pill(ui, on, &format!("{} {:.0}%", g.label(), s.pct())).on_hover_text(tip).clicked() {
                    // The search starts on this frame, or when the one running ends.
                    (st.class, st.volcanism, st.autorun) = (Some(g.class), g.volcanism, true);
                }
            }
        });
        let none: Vec<&ground_odds::SurveyGround> = ground_odds::GROUNDS.iter().copied().filter(|g| g.share(m).listed == 0).collect();
        if !none.is_empty() {
            let read: u32 = none.iter().map(|g| g.locations).sum();
            let names: Vec<String> = none.iter().map(|g| g.label().to_lowercase()).collect();
            footnote(ui, &format!("None of the {} locations read on {} listed it.", group_digits(i64::from(read)), and_list(&names)));
        }
    });
}

/// "≈ 8", "≈ 0.4" under one, "< 0.1" under a twentieth.
fn likely_text(v: f64) -> String {
    if v < 0.05 {
        "< 0.1".to_string()
    } else if v < 1.0 {
        format!("≈ {v:.1}")
    } else {
        format!("≈ {v:.0}")
    }
}

/// "Monazite 58% · Olivine 58% · Bastnasite 53%": what a ground's locations listed most, or the odds of `material`.
fn odds_line(ground: Option<Ground>, locations: u32, material: Option<&str>) -> Option<String> {
    let survey = ground_odds::survey(ground?)?;
    let share = |s: Share| format!("{:.0}%", s.pct());
    Some(match material {
        Some(m) => {
            let s = survey.share(m);
            let likely = if locations > 0 && s.listed > 0 { format!(", {} of its {locations}", likely_text(s.expected(locations))) } else { String::new() };
            format!("{m}: {} of {} read{likely}", share(s), s.of)
        }
        None => survey.listed.iter().take(3).map(|(m, _)| format!("{m} {}", share(survey.share(m)))).collect::<Vec<_>>().join(" · "),
    })
}

/// [`odds_line`] as tags: one per material a ground's locations listed most, or the one with the odds of `material`.
fn odds_tags(ground: Option<Ground>, locations: u32, material: Option<&str>) -> Vec<String> {
    odds_line(ground, locations, material).map_or_else(Vec::new, |l| l.split(" · ").map(str::to_string).collect())
}

/// "30 bodies in 1.8 s": how many results and how long Spansh took.
fn took_words(n: usize, one: &str, many: &str, took: Option<std::time::Duration>) -> String {
    let count = format!("{} {}", group_digits(n as i64), if n == 1 { one } else { many });
    match took {
        Some(t) if t.as_secs_f64() >= 1.0 => format!("{count} in {:.1} s", t.as_secs_f64()),
        Some(t) => format!("{count} in {} ms", t.as_millis()),
        None => count,
    }
}

fn near_you(ui: &mut Ui, gs: &GameState, st: &mut WhereUi, spansh: &nexus_spansh::Spansh, rt: &tokio::runtime::Handle, own: &[sf::GroundYield], action: &mut Option<Action>) {
    if st.near.tick() {
        st.shown = ROWS;
    }
    let origin = gs.location.star_pos;
    let busy = st.near.busy();
    // Best odds needs a material: a search without one sorts nearest first.
    let searched_material = st.near_query.as_ref().and_then(|q| q.material);
    if searched_material.is_none() && st.order == Order::BestOdds {
        st.order = Order::Nearest;
    }
    let sorts = st.near.last.as_ref().is_some_and(|r| r.as_ref().is_ok_and(|f| !f.list.is_empty()));
    let mut go = false;
    widgets::filter_card(ui, |f| {
        f.field("Search", "", |ui| {
            widgets::segmented(ui, &mut st.mode, &[(Mode::Near, "Near you"), (Mode::Route, "Along a route")]);
        });
        ground_fields(f, st, own);
        f.field("Within", "", |ui| {
            widgets::segmented(ui, &mut st.radius, &[(25, "25 ly"), (50, "50 ly"), (100, "100 ly"), (250, "250 ly"), (500, "500 ly"), (1000, "1,000 ly")]);
        });
        arrival_field(f, st);
        if sorts {
            f.field("Sort", "", |ui| match searched_material {
                Some(_) => widgets::segmented(ui, &mut st.order, &[(Order::Nearest, "Nearest"), (Order::MostLocations, "Most locations"), (Order::BestOdds, "Best odds")]),
                None => widgets::segmented(ui, &mut st.order, &[(Order::Nearest, "Nearest"), (Order::MostLocations, "Most locations")]),
            });
        }
        go = search_action(f, busy, origin.is_some());
        material_grounds(f, st);
    });
    // A ground picked under the material asks for a search too.
    if (go || (!busy && std::mem::take(&mut st.autorun)))
        && !busy
        && let Some(origin) = origin
    {
        let q = Query {
            around: Around::Here(origin),
            radius_ly: f64::from(st.radius),
            class: st.class,
            volcanism: st.volcanism,
            min_locations: st.min_locations,
            max_ls: st.max_ls,
            material: st.material,
        };
        st.near_query = Some(q.clone());
        let sp = spansh.clone();
        st.near.run_async(ui.ctx(), rt, async move { sf::near(&sp, &q).await });
    }
    widgets::page_gap(ui);
    if origin.is_none() {
        widgets::banner(ui, Tone::Info, "Your position isn't known yet.", "Jump or relog and Elite Nexus reads it from the journal.");
        return;
    }
    let busy = st.near.busy();
    let looking = "Asking Spansh for bodies";
    let WhereUi { near, near_query, order, shown, .. } = st;
    match &near.last {
        None if busy => widgets::loading(ui, true, looking, "", |_| {}),
        // A new key: the note says more than before (what it finds and from where), so it shows again once.
        None => widgets::results_note(ui, "mining.where-intro", NEAR_INTRO, "", ""),
        Some(Err(e)) => widgets::loading(ui, busy, looking, "", |ui| widgets::banner(ui, Tone::Warn, "The search failed.", e)),
        Some(Ok(found)) => {
            let Some(q) = near_query.as_ref() else { return };
            let took = near.took;
            widgets::loading(ui, busy, looking, "The bodies found last stay until the new ones come", |ui| near_results(ui, gs, found, q, *order, shown, took, action));
        }
    }
}

/// The bodies found near you: the results line, then a panel with Tour and the table, sorted as asked.
#[allow(clippy::too_many_arguments)]
fn near_results(ui: &mut Ui, gs: &GameState, found: &Found, q: &Query, order: Order, shown: &mut usize, took: Option<std::time::Duration>, action: &mut Option<Action>) {
    widgets::results_line(ui, "mining.where", &found_line(found, q), &took_words(found.list.len(), "body", "bodies", took));
    widgets::page_gap(ui);
    if found.list.is_empty() {
        widgets::card(ui, "", |ui| {
            widgets::empty(ui, icon::PLANET, &format!("Nothing within {:.0} ly", q.radius_ly), "No landable body there has as many mining locations on record. Search further, or ask for fewer locations or any class, volcanism or material.");
        });
        return;
    }
    let mut list: Vec<&Candidate> = found.list.iter().collect();
    match (order, q.material) {
        (Order::MostLocations, _) => list.sort_by(|a, b| b.locations.cmp(&a.locations).then(a.distance_ly.total_cmp(&b.distance_ly))),
        (Order::BestOdds, Some(m)) => list.sort_by(|a, b| b.likely(Some(m)).total_cmp(&a.likely(Some(m))).then(a.distance_ly.total_cmp(&b.distance_ly))),
        _ => {}
    }
    let note = match (order, q.material) {
        (Order::MostLocations, _) => "Most mining locations first.".to_string(),
        (Order::BestOdds, Some(m)) => format!("The most locations likely to list {m} first."),
        _ => "Nearest first.".to_string(),
    };
    let systems = count_systems(&list).min(TOUR_SYSTEMS);
    let mut tour = false;
    widgets::panel(
        ui,
        "Bodies",
        &note,
        |ui| {
            tour = widgets::button(ui, &format!("{} Tour {systems} systems", icon::PATH))
                .on_hover_text("A route through the first systems in this list, each leg to the nearest one left, on the Navigation page")
                .clicked();
        },
        |ui| {
            bodies_table(ui, gs, &list[..list.len().min(*shown)], q.material, action);
            if list.len() > *shown {
                widgets::block_gap(ui);
                if widgets::button(ui, &format!("Show {} more", (list.len() - *shown).min(ROWS))).clicked() {
                    *shown += ROWS;
                }
            }
            widgets::block_gap(ui);
            data_notes(ui);
            footnote(ui, "Body data © Spansh (spansh.co.uk)");
        },
    );
    if tour {
        *action = Some(Action::Follow(sf::near_tour(&list, TOUR_SYSTEMS, gs.location.star_pos, tours::jump_range(gs))));
    }
}

/// "rocky bodies with rocky magma", "icy bodies without volcanism", "metal-rich and high metal content bodies" (the
/// classes a material turned up on), "bodies".
fn subject(q: &Query, several: bool) -> String {
    let classes = match (q.class, q.material) {
        (Some(c), _) => vec![c],
        (None, Some(m)) => ground_odds::classes_for(m),
        (None, None) => Vec::new(),
    };
    let bodies = if several { "bodies" } else { "body" };
    let noun = match classes.as_slice() {
        [c] => c.noun(several),
        some if !some.is_empty() && some.len() < Class::ALL.len() => {
            let names: Vec<String> = some.iter().map(|c| c.label().to_lowercase()).collect();
            format!("{} {bodies}", and_list(&names))
        }
        _ => bodies.to_string(),
    };
    match q.volcanism {
        None => noun,
        Some(Volcanism::Inactive) => format!("{noun} without volcanism"),
        Some(v) => format!("{noun} with {}", v.label()),
    }
}

/// "Within 100 ly, Spansh lists 30 rocky bodies with rocky magma that have 5 or more mining locations. These are the 25
/// nearest, out to 87 ly."
fn found_line(found: &Found, q: &Query) -> String {
    let matched = if found.matched >= 10_000 { "10,000+".to_string() } else { group_digits(found.matched as i64) };
    let several = found.matched != 1;
    let have = if several { "have" } else { "has" };
    let locations = if q.min_locations <= 1 { "mining locations".to_string() } else { format!("{} or more mining locations", q.min_locations) };
    let why = match (q.class, q.material) {
        (None, Some(m)) if ground_odds::classes_for(m).len() < Class::ALL.len() => format!(", the classes where {m} turned up"),
        _ => String::new(),
    };
    let mut line = format!("Within {:.0} ly, Spansh lists {matched} {} that {have} {locations}{why}.", q.radius_ly, subject(q, several));
    if (found.list.len() as u64) < found.matched {
        line.push_str(&format!(" These are the {} nearest, out to {:.0} ly.", group_digits(found.list.len() as i64), found.reach_ly));
    }
    line
}

fn count_systems(list: &[&Candidate]) -> usize {
    let mut seen: Vec<&str> = Vec::new();
    for c in list {
        if !seen.iter().any(|s| s.eq_ignore_ascii_case(&c.system)) {
            seen.push(&c.system);
        }
    }
    seen.len()
}

/// A figure against its cell's right edge, in its own role (`widgets::td_num` would set the body's).
fn num(ui: &mut Ui, text: RichText) -> Response {
    widgets::right(ui, |ui| ui.label(text))
}

/// Two lines in a table cell, the second smaller in `DIM`; against the cell's right edge when `right` (a column of
/// figures). Centred in the row like a single line.
fn stacked(ui: &mut Ui, top: RichText, under: Option<RichText>, right: bool) -> Response {
    let h = 20.0 + if under.is_some() { 18.0 } else { 0.0 };
    let align = if right { Align::Max } else { Align::Min };
    ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), h), Layout::top_down(align), |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.spacing_mut().interact_size.y = 0.0;
        ui.add(egui::Label::new(top).truncate());
        if let Some(u) = under {
            ui.add(egui::Label::new(u).truncate());
        }
    })
    .response
}

/// A ground in a table cell: the class, and under it the volcanism, so the column stays narrow; hovered, what its
/// surveyed locations listed most.
fn ground_cell(ui: &mut Ui, g: Option<Ground>, locations: u32) {
    let cell = match g {
        Some(g) => {
            let under = (g.volcanism != Volcanism::Inactive).then(|| role::SECONDARY.text(g.volcanism.label()));
            stacked(ui, role::BODY.text(g.class.label()), under, false)
        }
        None => stacked(ui, role::BODY.with_color(pal::DIM).text("?"), None, false),
    };
    if let Some(line) = odds_line(g, locations, None) {
        cell.on_hover_text(format!("Its surveyed locations listed most: {line}"));
    }
}

/// A body's odds of `material`: the share of its ground's surveyed locations that listed it, and about how many of its
/// own would.
fn odds_cell(ui: &mut Ui, c: &Candidate, material: &str) {
    match c.odds(material) {
        Some(s) if s.listed > 0 => {
            let likely = likely_text(s.expected(c.locations));
            stacked(ui, VALUE.text(format!("{:.0}%", s.pct())), Some(UNDER.text(format!("{likely} of {}", c.locations))), true).on_hover_text(format!(
                "{} of the {} locations read on its ground listed {material}; of this body's {}, {likely} would if they're like those",
                s.listed, s.of, c.locations
            ));
        }
        Some(s) => {
            stacked(ui, NUM.with_color(pal::DIM).text("0%"), None, true).on_hover_text(format!("None of the {} locations read on its ground listed {material}", s.of));
        }
        None => {
            stacked(ui, NUM.with_color(pal::DIM).text("?"), None, true).on_hover_text("The survey read no locations on its ground");
        }
    }
}

/// The bodies near you: the body with its system (copy) and a Mined tag, its ground, its mining locations, the odds of
/// the material searched for, how far (and from the star), its gravity, when a scan last reported it, and a route there.
fn bodies_table(ui: &mut Ui, gs: &GameState, list: &[&Candidate], material: Option<&str>, action: &mut Option<Action>) {
    let w = ui.available_width();
    let gap = ui.spacing().item_spacing.x;
    // The figures' columns are fixed; the body and its ground share the rest, the ground a third of it (140 to 230, so
    // "silicate vapour geysers" fits once there's room), so a 1,000-point window still gives the body 150.
    let (loc_w, odds_w, dist_w, grav_w, rep_w, act_w) = (76.0, 96.0, 88.0, 68.0, 88.0, 28.0);
    let odds = material.is_some();
    let fixed = loc_w + dist_w + grav_w + rep_w + act_w + if odds { odds_w } else { 0.0 };
    let cols = if odds { 8.0 } else { 7.0 };
    let flex = w - fixed - gap * (cols - 1.0);
    let ground_w = (flex / 3.0).clamp(140.0, 230.0);
    let body_w = (flex - ground_w).max(150.0);
    widgets::table(ui, if odds { "where-bodies-odds" } else { "where-bodies" }, |t| {
        let mut t = t.vscroll(false).column(Column::exact(body_w)).column(Column::exact(ground_w)).column(Column::exact(loc_w));
        if odds {
            t = t.column(Column::exact(odds_w));
        }
        t.column(Column::exact(dist_w))
            .column(Column::exact(grav_w))
            .column(Column::exact(rep_w))
            .column(Column::exact(act_w))
            .header(HEAD, |mut h| {
                h.col(|ui| th(ui, "Body"));
                h.col(|ui| th(ui, "Ground"));
                h.col(|ui| widgets::right(ui, |ui| th(ui, "Locations")));
                if let Some(m) = material {
                    h.col(|ui| widgets::right(ui, |ui| th(ui, m)));
                }
                h.col(|ui| widgets::right(ui, |ui| th(ui, "Distance")));
                h.col(|ui| widgets::right(ui, |ui| th(ui, "Gravity")));
                h.col(|ui| widgets::right(ui, |ui| th(ui, "Reported")));
                h.col(|_| {});
            })
            .body(|body| {
                body.rows(ROW, list.len(), |mut row| {
                    let c = list[row.index()];
                    let worked = match (c.system_address, c.body_id) {
                        (Some(a), Some(b)) => sf::worked(gs, a, b),
                        _ => 0,
                    };
                    row.col(|ui| {
                        let mut cell = widgets::NameCell::new(icon::PLANET, c.short_body()).plain().system(&c.system);
                        if worked > 0 {
                            cell = cell.tag("Mined", pal::GOOD);
                        }
                        let tip = format!(
                            "{}{} · {}{}",
                            c.class,
                            c.volcanism.as_deref().filter(|v| !v.is_empty() && !v.eq_ignore_ascii_case("No volcanism")).map(|v| format!(", {}", v.to_lowercase())).unwrap_or_default(),
                            c.atmosphere.as_deref().unwrap_or("atmosphere not on record"),
                            if worked > 0 { format!("\nYou've worked {worked} mining location{} here: see Sessions and sites.", if worked == 1 { "" } else { "s" }) } else { String::new() },
                        );
                        cell.show(ui).on_hover_text(tip);
                    });
                    row.col(|ui| ground_cell(ui, c.ground, c.locations));
                    row.col(|ui| {
                        widgets::right(ui, |ui| ui.label(VALUE.text(c.locations.to_string())));
                    });
                    if let Some(m) = material {
                        row.col(|ui| odds_cell(ui, c, m));
                    }
                    row.col(|ui| {
                        let ls = c.distance_ls.map_or_else(|| "? ls".to_string(), |d| format!("{} ls", group_digits(d.round() as i64)));
                        stacked(ui, NUM.text(format!("{:.0} ly", c.distance_ly)), Some(UNDER.text(ls)), true);
                    });
                    row.col(|ui| {
                        match c.gravity_g {
                            Some(g) => num(ui, NUM.text(format!("{g:.2} g"))),
                            None => num(ui, NUM.with_color(pal::DIM).text("?")),
                        };
                    });
                    row.col(|ui| {
                        let when = c.reported.map_or_else(|| "?".to_string(), |t| widgets::ago(nexus_journal::Timestamp(t)));
                        num(ui, UNDER.text(when)).on_hover_text("When a commander's scan last reported this body's signals to Spansh");
                    });
                    row.col(|ui| {
                        if widgets::icon_button(ui, icon::PATH, "Plot a route there").clicked() {
                            *action = Some(Action::PlotTo(c.system.clone()));
                        }
                    });
                });
            });
    });
}

#[allow(clippy::too_many_arguments)]
fn along_route(
    ui: &mut Ui,
    gs: &GameState,
    st: &mut WhereUi,
    spansh: &nexus_spansh::Spansh,
    rt: &tokio::runtime::Handle,
    route_end: Option<&str>,
    own: &[sf::GroundYield],
    action: &mut Option<Action>,
) {
    if st.route.tick() {
        st.route_stops = None;
    }
    let from = gs.location.system.trim().to_string();
    let typed = st.to.trim().to_string();
    let to = if typed.is_empty() { route_end.map(str::to_string) } else { Some(typed) };
    let busy = st.route.busy();
    let ready = !from.is_empty() && to.as_deref().is_some_and(|t| !t.eq_ignore_ascii_case(&from));
    let mut go = false;
    widgets::filter_card(ui, |f| {
        f.field("Search", "", |ui| {
            widgets::segmented(ui, &mut st.mode, &[(Mode::Near, "Near you"), (Mode::Route, "Along a route")]);
        });
        f.field("To", "", |ui| {
            let hint = route_end.map_or_else(|| "Destination system".to_string(), |e| format!("{e} (your route's end)"));
            widgets::text_field(ui, &mut st.to, &hint, 240.0);
        });
        ground_fields(f, st, own);
        f.field("Off the line", "Up to 1,000 ly, as Spansh's own planners.", |ui| {
            widgets::whole_field(ui, &mut st.corridor, limits::RADIUS_LY, Steps::Through(&CORRIDOR_STEPS), " ly");
        });
        f.field("Stops", "Up to 2,000, as Spansh's own planners.", |ui| {
            widgets::whole_field(ui, &mut st.stops, limits::SYSTEMS, Steps::Through(&STOPS_STEPS), "");
        });
        arrival_field(f, st);
        go = search_action(f, busy, ready);
        material_grounds(f, st);
    });
    if (go || (!busy && std::mem::take(&mut st.autorun)))
        && !busy
        && ready
        && let Some(to) = to.clone()
    {
        let q = Query {
            around: Around::Route { from: from.clone(), to },
            radius_ly: f64::from(st.corridor),
            class: st.class,
            volcanism: st.volcanism,
            min_locations: st.min_locations,
            max_ls: st.max_ls,
            material: st.material,
        };
        st.route_query = Some((q.clone(), st.stops));
        let (sp, stops) = (spansh.clone(), st.stops as usize);
        st.route.run_async(ui.ctx(), rt, async move { sf::along(&sp, &q, stops).await });
    }
    widgets::page_gap(ui);
    let busy = st.route.busy();
    let looking = "Asking Spansh for the bodies along the way";
    match &st.route.last {
        None if busy => widgets::loading(ui, true, looking, "", |_| {}),
        None => {
            widgets::results_note(ui, "mining.route-intro", ROUTE_INTRO, "", "");
            if to.is_none() {
                ui.add_space(space::S8);
                footnote(ui, "Type a destination, or plot a route in the game's galaxy map or on the Navigation page: its end is used.");
            }
        }
        Some(Err(e)) => widgets::loading(ui, busy, looking, "", |ui| widgets::banner(ui, Tone::Warn, "The search failed.", e)),
        Some(Ok(found)) => {
            let Some((q, stops_asked)) = &st.route_query else { return };
            let took = st.route.took;
            widgets::loading(ui, busy, looking, "The stops found last stay until the new ones come", |ui| route_results(ui, gs, found, q, *stops_asked, took, &mut st.route_stops, action));
        }
    }
}

/// The stops found along the way: the results line, then a panel with Follow this route and the stops in order.
#[allow(clippy::too_many_arguments)]
fn route_results(ui: &mut Ui, gs: &GameState, found: &Found, q: &Query, stops_asked: u32, took: Option<std::time::Duration>, cache: &mut Option<RouteStops>, action: &mut Option<Action>) {
    let Around::Route { from, to } = &q.around else { return };
    let RouteStops { stops, tags, .. } = route_stops(cache, gs, found, stops_asked, q.material);
    let length = found.ends.map_or(0.0, |(a, b)| nexus_model::location::distance(a, b));
    if stops.is_empty() {
        widgets::card(ui, "", |ui| {
            widgets::empty(
                ui,
                icon::PATH,
                "No stops on this route",
                &format!("Spansh lists no landable body with mining locations within {:.0} ly of the line from {from} to {to}. Widen the search, or ask for fewer locations or any class, volcanism or material.", q.radius_ly),
            );
        });
        return;
    }
    let matched = if found.matched >= 10_000 { "10,000+".to_string() } else { group_digits(found.matched as i64) };
    let stretch = length / f64::from(stops_asked.max(1));
    let best = q.material.map_or_else(|| "the best system".to_string(), |m| format!("the system with the most locations likely to list {m}"));
    let mut line = format!(
        "From {from} to {to}, {} ly. Within {:.0} ly of the line Spansh lists {matched} {} with mining locations; of the {} nearest it, here is {best} in each {} ly stretch.",
        group_digits(length.round() as i64),
        q.radius_ly,
        subject(q, found.matched != 1),
        group_digits(found.list.len() as i64),
        group_digits(stretch.round() as i64),
    );
    let empty = (stops_asked as usize).saturating_sub(stops.len());
    if empty > 0 {
        line.push_str(&format!(" {empty} stretch{} had none.", if empty == 1 { "" } else { "es" }));
    }
    widgets::results_line(ui, "mining.route", &line, &took_words(stops.len(), "stop", "stops", took));
    widgets::page_gap(ui);
    let mut follow = false;
    widgets::panel(
        ui,
        "Stops",
        ROUTE_INTRO,
        |ui| {
            follow = widgets::button(ui, &format!("{} Follow this route", icon::NAVIGATION_ARROW))
                .on_hover_text("The stops in order, then your destination, on the Navigation page; the next system goes to the clipboard after every jump")
                .clicked();
        },
        |ui| {
            stops_table(ui, stops, tags, action);
            widgets::block_gap(ui);
            footnote(
                ui,
                "Spansh measures how far a body is from the straight line between your system and the destination; a plotted route stays close to it. \
                 It reads at most 2,000 bodies nearest the line (four pages), which keeps the load on Spansh's server light.",
            );
            data_notes(ui);
            footnote(ui, "Body data © Spansh (spansh.co.uk)");
        },
    );
    if follow {
        let to_pos = found.ends.map(|(_, b)| b);
        *action = Some(Action::Follow(sf::route_plan(stops, gs.location.star_pos, to, to_pos, tours::jump_range(gs))));
    }
}

/// Bodies of a stop shown in its row; the rest are counted.
const STOP_BODIES: usize = 4;
/// Space between two bodies of a stop.
const BODY_GAP: f32 = 6.0;
/// Room before a column of tags that follows a column of figures.
const TAGS_LEAD: f32 = space::S16;

/// A stop's bodies, each as tags that wrap whole: its name, its ground, its mining locations, the odds of the material,
/// how far from the star, and Mined when you've worked it.
fn stop_tags(gs: &GameState, s: &RouteStop, material: Option<&str>) -> Vec<Vec<(String, Color32)>> {
    s.bodies
        .iter()
        .take(STOP_BODIES)
        .map(|c| {
            let mut tags = vec![(c.short_body().to_string(), pal::TEXT), (c.ground.map_or_else(|| "?".to_string(), Ground::label), pal::DIM)];
            tags.push((format!("{} location{}", c.locations, if c.locations == 1 { "" } else { "s" }), pal::DIM));
            if let Some(m) = material
                && let Some(s) = c.odds(m)
            {
                tags.push((format!("{m} {:.0}%", s.pct()), pal::DIM));
            }
            if let Some(d) = c.distance_ls {
                tags.push((format!("{} ls", group_digits(d.round() as i64)), pal::DIM));
            }
            let worked = match (c.system_address, c.body_id) {
                (Some(a), Some(b)) => sf::worked(gs, a, b),
                _ => 0,
            };
            if worked > 0 {
                tags.push(("Mined".to_string(), pal::GOOD));
            }
            tags
        })
        .collect()
}

/// The height of a stop's bodies in `width`: each its tags, and "and 3 more" under them.
fn stop_height(ctx: &egui::Context, bodies: &[Vec<(String, Color32)>], more: bool, width: f32) -> f32 {
    let tags: f32 = bodies.iter().map(|b| widgets::badge_wrap_height(ctx, b.iter().map(|(t, _)| t.as_str()), width)).sum();
    tags + BODY_GAP * bodies.len().saturating_sub(1) as f32 + if more { BODY_GAP + role::SECONDARY.line } else { 0.0 }
}

/// A route's stops with each one's bodies as tags ([`stop_tags`]), kept between frames: the result holds up to 2,000
/// bodies, too many to sort and format again every frame.
struct RouteStops {
    /// The bodies the commander had mined when the tags were made ([`mined_bodies`]): they mark those Mined.
    mined: u64,
    stops: Vec<RouteStop>,
    tags: Vec<Vec<Vec<(String, Color32)>>>,
}

/// The bodies the commander's Rhino refined at, as one number: what the Mined tags of a route's stops depend on. The
/// count of sites alone was the same for two commanders who had mined as many, so after a switch one's tags stayed.
fn mined_bodies(gs: &GameState) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::hash::DefaultHasher::new();
    for k in gs.mining.sites.keys() {
        (k.system_address, k.body_id).hash(&mut h);
    }
    h.finish()
}

/// The route's stops and their tags from `cache`, made again when the bodies mined change (a new result clears it).
fn route_stops<'a>(cache: &'a mut Option<RouteStops>, gs: &GameState, found: &Found, stops_asked: u32, material: Option<&str>) -> &'a RouteStops {
    let mined = mined_bodies(gs);
    if cache.as_ref().is_some_and(|c| c.mined != mined) {
        *cache = None;
    }
    cache.get_or_insert_with(|| {
        let stops = sf::route_stops(found, stops_asked as usize, material);
        let tags = stops.iter().map(|s| stop_tags(gs, s, material)).collect();
        RouteStops { mined, stops, tags }
    })
}

fn stops_table(ui: &mut Ui, stops: &[RouteStop], tags: &[Vec<Vec<(String, Color32)>>], action: &mut Option<Action>) {
    let ctx = ui.ctx().clone();
    widgets::table(ui, "where-stops", |t| {
        t.vscroll(false)
            .column(Column::exact(32.0))
            .column(Column::exact(250.0).clip(true))
            .column(Column::exact(96.0))
            .column(Column::exact(96.0))
            .column(widgets::flex_column(240.0))
            .header(HEAD, |mut h| {
                h.col(|ui| widgets::right(ui, |ui| th(ui, "#")));
                h.col(|ui| th(ui, "System"));
                h.col(|ui| widgets::right(ui, |ui| th(ui, "On the way")));
                h.col(|ui| widgets::right(ui, |ui| th(ui, "Off the line")));
                h.col(|ui| {
                    ui.add_space(TAGS_LEAD);
                    th(ui, "Bodies with mining locations");
                });
            })
            .body(|body| {
                let width = body.widths().get(4).copied().unwrap_or(240.0) - TAGS_LEAD;
                let heights: Vec<f32> = stops.iter().zip(tags).map(|(s, t)| (stop_height(&ctx, t, s.bodies.len() > STOP_BODIES, width) + 2.0 * space::S12).max(ROW)).collect();
                body.heterogeneous_rows(heights.into_iter(), |mut row| {
                    let i = row.index();
                    let s = &stops[i];
                    row.col(|ui| {
                        num(ui, UNDER.text((i + 1).to_string()));
                    });
                    row.col(|ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = space::S4;
                            ui.add(egui::Label::new(NAME.text(&s.system)).truncate());
                            widgets::copy_icon(ui, &s.system);
                            if widgets::icon_button(ui, icon::PATH, "Plot a route there").clicked() {
                                *action = Some(Action::PlotTo(s.system.clone()));
                            }
                        });
                    });
                    row.col(|ui| {
                        num(ui, NUM.text(format!("{} ly", group_digits(s.along_ly.round() as i64))));
                    });
                    row.col(|ui| {
                        num(ui, NUM.text(format!("{:.0} ly", s.off_line_ly)));
                    });
                    row.col(|ui| {
                        ui.add_space(TAGS_LEAD);
                        let more = s.bodies.len().saturating_sub(STOP_BODIES);
                        let h = stop_height(ui.ctx(), &tags[i], more > 0, width);
                        ui.allocate_ui_with_layout(Vec2::new(width, h), Layout::top_down(Align::Min), |ui| {
                            ui.spacing_mut().item_spacing.y = BODY_GAP;
                            ui.spacing_mut().interact_size.y = 0.0;
                            for b in &tags[i] {
                                widgets::badge_wrap(ui, b.iter().map(|(t, c)| (t.as_str(), *c)));
                            }
                            if more > 0 {
                                ui.label(role::SECONDARY.text(format!("and {more} more")));
                            }
                        });
                    });
                });
            });
    });
}

/// The landable planets of this system, from your own scans, each with what its ground's surveyed locations listed most
/// (or the odds of the material looked for).
fn this_system(ui: &mut Ui, gs: &GameState, material: Option<&str>) {
    let list = sf::this_system(gs);
    widgets::panel(ui, "In this system", "The landable planets your own scans described, most mining locations first.", |_| {}, |ui| {
        if list.is_empty() {
            footnote(ui, "Scan this system with the FSS: its landable planets show here with their ground and mining locations.");
            widgets::block_gap(ui);
            data_notes(ui);
            return;
        }
        let ctx = ui.ctx().clone();
        let tags: Vec<Vec<String>> = list.iter().map(|b| odds_tags(b.ground, b.locations, material)).collect();
        let listed = material.map_or_else(|| "Its ground's locations listed most".to_string(), |m| format!("Odds of {m}"));
        widgets::table(ui, "where-this-system", |t| {
            t.vscroll(false)
                .column(Column::exact(170.0).clip(true))
                .column(Column::exact(200.0))
                .column(Column::exact(96.0))
                .column(Column::exact(96.0))
                .column(widgets::flex_column(200.0))
                .header(HEAD, |mut h| {
                    h.col(|ui| th(ui, "Body"));
                    h.col(|ui| th(ui, "Ground"));
                    h.col(|ui| widgets::right(ui, |ui| th(ui, "Locations")));
                    h.col(|ui| widgets::right(ui, |ui| th(ui, "From the star")));
                    h.col(|ui| {
                        ui.add_space(TAGS_LEAD);
                        th(ui, &listed);
                    });
                })
                .body(|body| {
                    let width = body.widths().get(4).copied().unwrap_or(200.0) - TAGS_LEAD;
                    let heights: Vec<f32> = tags.iter().map(|t| (widgets::badge_wrap_height(&ctx, t.iter().map(String::as_str), width) + 2.0 * space::S12).max(ROW)).collect();
                    body.heterogeneous_rows(heights.into_iter(), |mut row| {
                        let i = row.index();
                        let b = &list[i];
                        row.col(|ui| {
                            let mut cell = widgets::NameCell::new(icon::PLANET, &b.name).plain();
                            if b.worked > 0 {
                                cell = cell.tag("Mined", pal::GOOD);
                            }
                            let r = cell.show(ui);
                            if b.worked > 0 {
                                r.on_hover_text(format!("You've worked {} mining location{} here", b.worked, if b.worked == 1 { "" } else { "s" }));
                            }
                        });
                        row.col(|ui| ground_cell(ui, b.ground, b.locations));
                        row.col(|ui| {
                            if b.locations > 0 {
                                num(ui, VALUE.text(b.locations.to_string()));
                            } else {
                                num(ui, UNDER.text("none"))
                                    .on_hover_text("None in your scans. The FSS and the DSS report them, and scans from before September 2026 don't.");
                            }
                        });
                        row.col(|ui| {
                            let ls = format!("{} ls", group_digits(b.distance_ls.round() as i64));
                            stacked(ui, NUM.text(ls), b.gravity_g.map(|g| UNDER.text(format!("{g:.2} g"))), true);
                        });
                        row.col(|ui| {
                            ui.add_space(TAGS_LEAD);
                            widgets::badge_wrap(ui, tags[i].iter().map(|t| (t.as_str(), pal::TEXT)));
                        });
                    });
                });
        });
        widgets::block_gap(ui);
        footnote(
            ui,
            "From your own scans; the odds come from the survey (Where these figures come from, below). To mine one, target the body and pick a Planetary Mining Location in the navigation panel.",
        );
        data_notes(ui);
    });
}

/// What your own Rhino runs gave on each ground.
fn your_grounds(ui: &mut Ui, own: &[sf::GroundYield]) {
    widgets::panel(ui, "Your grounds", "What your own Rhino runs gave on each ground.", |_| {}, |ui| {
        if own.is_empty() {
            footnote(ui, "Refine with the Rhino and the grounds you mined show here, with what came out on each.");
            return;
        }
        let ctx = ui.ctx().clone();
        let tags: Vec<Vec<String>> = own.iter().map(|y| y.by_tonnes().iter().take(5).map(|(c, t, n)| format!("{c} {t} t ({n} of {})", y.locations)).collect()).collect();
        widgets::table(ui, "where-your-grounds", |t| {
            t.vscroll(false)
                .column(Column::exact(240.0).clip(true))
                .column(Column::exact(110.0))
                .column(Column::exact(96.0))
                .column(widgets::flex_column(200.0))
                .header(HEAD, |mut h| {
                    h.col(|ui| th(ui, "Ground"));
                    h.col(|ui| widgets::right(ui, |ui| th(ui, "Locations")));
                    h.col(|ui| widgets::right(ui, |ui| th(ui, "Refined")));
                    h.col(|ui| {
                        ui.add_space(TAGS_LEAD);
                        th(ui, "What came out");
                    });
                })
                .body(|body| {
                    let width = body.widths().get(3).copied().unwrap_or(200.0) - TAGS_LEAD;
                    let heights: Vec<f32> = tags.iter().map(|t| (widgets::badge_wrap_height(&ctx, t.iter().map(String::as_str), width) + 2.0 * space::S12).max(ROW)).collect();
                    body.heterogeneous_rows(heights.into_iter(), |mut row| {
                        let i = row.index();
                        let y = &own[i];
                        row.col(|ui| {
                            let name = y.ground.map_or_else(|| "Not scanned".to_string(), Ground::label);
                            let r = ui.add(egui::Label::new(NAME.text(name)).truncate());
                            if y.ground.is_none() {
                                r.on_hover_text("Bodies with no class on record: your journal has no scan of them");
                            }
                        });
                        row.col(|ui| {
                            let bodies = format!("on {} bod{}", y.bodies, if y.bodies == 1 { "y" } else { "ies" });
                            stacked(ui, VALUE.text(y.locations.to_string()), Some(UNDER.text(bodies)), true);
                        });
                        row.col(|ui| {
                            num(ui, NUM.text(format!("{} t", group_digits(i64::from(y.total())))));
                        });
                        row.col(|ui| {
                            ui.add_space(TAGS_LEAD);
                            widgets::badge_wrap(ui, tags[i].iter().map(|t| (t.as_str(), pal::TEXT)));
                        });
                    });
                });
        });
        widgets::block_gap(ui);
        footnote(
            ui,
            "From your Surface mining sites, by the ground of each body as your scan of it says. Tonnes are what the refinery made, by-products included, and \"2 of 3\" is how many of the locations gave it. Which deposits you drove to decided that, so a few runs say little about a ground.",
        );
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_found_line_says_what_was_read() {
        let q = Query { around: Around::Here([0.0; 3]), radius_ly: 100.0, class: Some(Class::Rocky), volcanism: Some(Volcanism::RockyMagma), min_locations: 5, max_ls: 0, material: None };
        let body = sf::candidate(nexus_spansh::BodyRecord::default());
        let found = Found { matched: 1234, reach_ly: 87.4, list: vec![body; 500], ends: None };
        assert_eq!(
            found_line(&found, &q),
            "Within 100 ly, Spansh lists 1,234 rocky bodies with rocky magma that have 5 or more mining locations. These are the 500 nearest, out to 87 ly."
        );
        let one = Found { matched: 1, list: found.list[..1].to_vec(), ..found.clone() };
        let quiet = Query { volcanism: Some(Volcanism::Inactive), min_locations: 1, ..q.clone() };
        assert_eq!(found_line(&one, &quiet), "Within 100 ly, Spansh lists 1 rocky body without volcanism that has mining locations.");
        let any = Query { class: None, volcanism: None, min_locations: 1, ..q };
        let capped = Found { matched: 10_000, ..found };
        assert!(found_line(&capped, &any).starts_with("Within 100 ly, Spansh lists 10,000+ bodies that have mining locations."));
    }

    /// A material with no class searches the classes where it turned up, and the page says so; each body shows what its
    /// ground listed most, or the odds of the material.
    #[test]
    fn a_material_and_its_odds() {
        let q = Query { around: Around::Here([0.0; 3]), radius_ly: 100.0, class: None, volcanism: None, min_locations: 1, max_ls: 0, material: Some("Platinum") };
        let found = Found { matched: 30, reach_ly: 80.0, list: vec![sf::candidate(nexus_spansh::BodyRecord::default()); 30], ends: None };
        assert_eq!(found_line(&found, &q), "Within 100 ly, Spansh lists 30 metal-rich and high metal content bodies that have mining locations, the classes where Platinum turned up.");
        let helium3 = Query { material: Some("Helium-3"), ..q.clone() };
        assert_eq!(found_line(&found, &helium3), "Within 100 ly, Spansh lists 30 icy bodies that have mining locations, the classes where Helium-3 turned up.");
        let magma = Some(Ground { class: Class::Rocky, volcanism: Volcanism::RockyMagma });
        assert_eq!(odds_line(magma, 14, None).as_deref(), Some("Monazite 58% · Olivine 58% · Bastnasite 53%"));
        assert_eq!(odds_tags(magma, 14, None), ["Monazite 58%", "Olivine 58%", "Bastnasite 53%"], "one tag each");
        assert_eq!(odds_line(magma, 14, Some("Monazite")).as_deref(), Some("Monazite: 58% of 36 read, ≈ 8 of its 14"));
        assert_eq!(odds_line(magma, 14, Some("Platinum")).as_deref(), Some("Platinum: 0% of 36 read"));
        assert_eq!(odds_line(Some(Ground { class: Class::Rocky, volcanism: Volcanism::WaterGeysers }), 3, None), None, "a ground nobody read");
        assert_eq!(and_list(&["a".into(), "b".into(), "c".into()]), "a, b and c");
        assert_eq!((likely_text(8.17), likely_text(0.43), likely_text(0.04)), ("≈ 8".to_string(), "≈ 0.4".to_string(), "< 0.1".to_string()));
        // Sapphire on a rocky body without volcanism: 3 of 242 read, so of its 3 locations well under a tenth.
        let rocky = Some(Ground { class: Class::Rocky, volcanism: Volcanism::Inactive });
        assert_eq!(odds_line(rocky, 3, Some("Sapphire")).as_deref(), Some("Sapphire: 1% of 242 read, < 0.1 of its 3"));
    }

    #[test]
    fn the_results_count_says_how_long_spansh_took() {
        use std::time::Duration;
        assert_eq!(took_words(30, "body", "bodies", Some(Duration::from_millis(1840))), "30 bodies in 1.8 s");
        assert_eq!(took_words(1, "stop", "stops", Some(Duration::from_millis(420))), "1 stop in 420 ms");
        assert_eq!(took_words(1_204, "body", "bodies", None), "1,204 bodies");
    }

    #[test]
    fn screenshot_tabs() {
        let route = WhereUi::new(Some("where-route"), true);
        assert!(route.mode == Mode::Route && route.to == "Colonia" && route.autorun);
        let near = WhereUi::new(Some("where"), true);
        assert!(near.mode == Mode::Near && near.autorun);
        let monazite = WhereUi::new(Some("where:monazite"), true);
        assert!(monazite.mode == Mode::Near && monazite.autorun && monazite.material == Some("Monazite"));
        let idle = WhereUi::new(Some("where-idle"), true);
        assert!(idle.mode == Mode::Near && !idle.autorun, "waits for Search");
        assert!(!WhereUi::new(Some("find"), true).autorun, "another page's tab starts nothing here");
    }

    /// The route's stops are kept between frames with their Mined tags, which were made again only when the number of
    /// sites mined changed: after a switch to a commander who had mined as many elsewhere, the other's tags stayed.
    #[test]
    fn mined_tags_follow_the_commander_shown() {
        use nexus_model::mining::{SiteKey, SurfaceSite};
        let body: nexus_spansh::BodyRecord = serde_json::from_value(serde_json::json!({
            "id64": 1, "body_id": 3, "name": "Alpha B 2", "subtype": "Rocky body", "volcanism_type": "Minor Rocky Magma",
            "signals": [{"name": "Planetary Mining Location", "count": 6}], "system_name": "Alpha", "system_id64": 77,
            "system_x": 50.0, "system_y": 0.0, "system_z": 0.0, "distance": 1.0, "distance_to_arrival": 120.0
        }))
        .expect("body");
        let found = Found { list: vec![sf::candidate(body)], ends: Some(([0.0; 3], [1000.0, 0.0, 0.0])), ..Found::default() };
        let commander = |system_address: u64, body_id: u32| {
            let mut gs = GameState::default();
            let key = SiteKey { system_address, body_id, location: Some(1) };
            gs.mining.sites.insert(key, SurfaceSite::new(key, "Alpha", "Alpha B 2"));
            gs
        };
        let (miner, other) = (commander(77, 3), commander(99, 1));
        let mined = |s: &RouteStops| s.tags.iter().flatten().flatten().any(|(t, _)| t == "Mined");
        let mut cache = None;
        assert!(mined(route_stops(&mut cache, &miner, &found, 4, None)), "worked by the commander shown");
        assert!(!mined(route_stops(&mut cache, &other, &found, 4, None)), "one site mined too, elsewhere: not this body");
        assert!(mined(route_stops(&mut cache, &miner, &found, 4, None)), "and back");
    }
}
