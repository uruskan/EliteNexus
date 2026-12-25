//! Navigation: the in-game route plus the Spansh travel planners (exact, neutron, carrier), laid out as the redesign
//! canvas has it (Navigation.dc.html): the planners as cards, the planner's form in a card under them, and the route in
//! a card of its own with its figures, a ribbon of its stops and their table. Scan tours are planned where they're used
//! (Exploration › Find valuable bodies, Exobiology › Find planets) and land here. Whatever route is active drives the
//! "next system → clipboard" automation. The fleet carrier planner also shows where the carrier is, routes the ship to
//! it, and finds the nearest Fleet Carrier Administration.

use crate::jobs::Slot;
use crate::theme::{corner, pal, role, space, Role, Weight};
use crate::tours::limits;
use crate::widgets::{self, Choice, Figure, Steps, Tone, FIELD_H, GAP};
use egui::{Align, Align2, CornerRadius, FontId, Layout, Pos2, Rect, Sense, Stroke, Ui, Vec2};
use egui_extras::Column;
use egui_phosphor::regular as icon;
use nexus_data::exploration::{is_scoopable, star_description};
use nexus_galaxy::{GalaxyDb, Services, StationQuery};
use nexus_journal::Timestamp;
use nexus_model::carrier::CarrierKind;
use nexus_model::location::distance;
use nexus_model::GameState;
use nexus_spansh::{CarrierRouteRequest, GalaxyAlgorithm, GalaxyRouteRequest, NeutronRouteRequest, RouteWaypoints, ServiceQuery, ShipProfile, Spansh};

mod saved;

/// A route waypoint, whichever planner produced it.
#[derive(Debug, Clone)]
pub struct Waypoint {
    pub system: String,
    pub pos: Option<[f64; 3]>,
    pub star_class: Option<String>,
    pub jumps: u32,
    pub neutron: bool,
    pub refuel: bool,
    pub scoopable: Option<bool>,
    pub value: Option<u64>,
    pub note: String,
}

#[derive(Debug, Clone)]
pub struct PlannedRoute {
    pub kind: &'static str,
    pub summary: String,
    /// The route on Spansh's website; empty for tours planned here.
    pub web_url: String,
    pub waypoints: Vec<Waypoint>,
    /// How the route was planned, for the line under its name ("Plotted at 19.6 ly and 60% efficiency"); empty for
    /// routes planned elsewhere (tours, the assistant's), whose summary says what they are.
    pub how: String,
    /// When it was planned.
    pub plotted: Timestamp,
    /// The fuel (a ship's, t) or tritium (a carrier's, t) the whole route takes, when its planner says.
    pub fuel: Option<f64>,
    /// Waypoints already reached.
    done: usize,
    /// The system we were in when progress was last checked.
    at: String,
}

impl PlannedRoute {
    pub fn new(kind: &'static str, summary: String, web_url: String, waypoints: Vec<Waypoint>) -> Self {
        PlannedRoute { kind, summary, web_url, waypoints, how: String::new(), plotted: Timestamp::now(), fuel: None, done: 0, at: String::new() }
    }

    /// The route with how it was planned ([`PlannedRoute::how`]).
    pub fn planned_as(mut self, how: String) -> Self {
        self.how = how;
        self
    }

    /// The route with the fuel or tritium it takes ([`PlannedRoute::fuel`]).
    pub fn with_fuel(mut self, tonnes: f64) -> Self {
        self.fuel = Some(tonnes);
        self
    }

    /// Follows the commander along the route: arriving at a waypoint (or one further on) marks it
    /// reached. Only arrivals count, so a loop that starts and ends here isn't finished at once.
    pub fn advance(&mut self, here: &str) {
        if here.is_empty() || self.at.eq_ignore_ascii_case(here) {
            return;
        }
        self.at = here.to_string();
        if let Some(i) = self.waypoints[self.done.min(self.waypoints.len())..].iter().position(|w| w.system.eq_ignore_ascii_case(here)) {
            self.done += i + 1;
        }
    }

    /// Waypoints still ahead.
    pub fn remaining(&self) -> &[Waypoint] {
        &self.waypoints[self.done.min(self.waypoints.len())..]
    }

    /// How many waypoints have been reached, counted from the first: the last one reached is the one before.
    pub fn reached(&self) -> usize {
        self.done.min(self.waypoints.len())
    }

    /// Every stop has been reached: the in-game route takes over.
    pub fn complete(&self) -> bool {
        self.remaining().is_empty() && !self.waypoints.is_empty()
    }

    /// The carrier a fleet carrier route was planned for.
    pub fn carrier(&self) -> Option<CarrierKind> {
        match self.kind {
            "Carrier" => Some(CarrierKind::Personal),
            "Squadron carrier" => Some(CarrierKind::Squadron),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Planner {
    #[default]
    InGame,
    Neutron,
    Exact,
    Carrier,
}

/// Pages the Navigation page can send the commander to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Goto {
    Exploration,
    Exobiology,
    /// The Fleet carrier page.
    Carrier,
}

/// What the Fleet Carrier Administration list is measured from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Near {
    #[default]
    Carrier,
    Me,
}

/// Spansh's name for the station service.
const ADMIN: &str = "Fleet Carrier Administration";
/// Stations in the list.
const ADMIN_LIST: usize = 8;

/// The nearest stations with Fleet Carrier Administration, as found.
#[derive(Debug, Clone)]
struct AdminList {
    /// What the list was searched around.
    key: (Near, String),
    /// Nearest first.
    stations: Vec<AdminStation>,
    /// How many stations Spansh lists with the service; None when the list came from the local database.
    total: Option<u64>,
    /// Spansh couldn't be reached, and why: the list came from the local database.
    offline: Option<String>,
}

#[derive(Debug, Clone)]
struct AdminStation {
    name: String,
    system: String,
    /// From where the list was measured, ly.
    distance: Option<f64>,
    kind: Option<String>,
    large_pad: Option<bool>,
}

#[derive(Default)]
struct AdminSearch {
    near: Near,
    /// What the list was searched around; another place searches again.
    key: Option<(Near, String)>,
    job: Slot<Result<AdminList, String>>,
    /// The station picked in the list (by name and system); the nearest until another is clicked.
    picked: Option<(String, String)>,
}

/// Navigation's tabs: the routes between systems, and the places on a body (the surface compass's plans).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tab {
    #[default]
    Routes,
    Surface,
}

pub const TABS: [(Tab, &str); 2] = [(Tab::Routes, "Routes"), (Tab::Surface, "Surface")];

pub struct NavUi {
    pub tab: Tab,
    pub planner: Planner,
    /// Where a ship route starts: the current system, until something else is typed.
    pub from: String,
    /// Where a ship route goes.
    pub to: String,
    /// Where a carrier route starts (where the carrier is, until something else is typed) and where it goes.
    pub carrier_from: String,
    pub carrier_to: String,
    /// What the From fields were last filled with: a field that still holds it follows along.
    auto_from: String,
    auto_carrier_from: String,
    pub range: f64,
    pub efficiency: u8,
    /// Neutron planner: plan with the FSD Mk II's ×6 neutron boost (Spansh's "Overcharge Supercharge"), not ×4.
    pub overcharge: bool,
    /// What the ship you fly last set `overcharge` to: while it holds that, it follows the ship.
    auto_overcharge: bool,
    /// Exact plotter options (as on spansh.co.uk/exact-plotter).
    pub exact: ExactOptions,
    pub job: Slot<Result<PlannedRoute, String>>,
    /// The route the shown commander follows ([`NavUi::switch_commander`] keeps the others' in `parked`).
    pub planned: Option<PlannedRoute>,
    /// Whose `planned` is (the model's key), and the other commanders' routes, by theirs.
    owner: Option<String>,
    parked: std::collections::BTreeMap<String, PlannedRoute>,
    /// Fingerprint of the last saved routes snapshot so `routes.json` is written only on change.
    saved_sig: u64,
    /// A link to another page was clicked.
    pub goto: Option<Goto>,
    /// A route asked for with one click ("Route my ship here"), for this planner: plotted as soon as no other plot
    /// runs, and dropped if another planner is picked first.
    pub autoplot: Option<Planner>,
    /// What Elite Nexus last put on the clipboard: any copy on any page (app.rs reads each frame's copies), or the next
    /// system after a jump with the switch on. Next says "copied" while it's that system; `None` after an image.
    pub copied: Option<String>,
    /// The waypoints already flown are listed in full, not folded away.
    show_flown: bool,
    /// The one-click route was planned with Neutron, the ship's loadout not being known.
    fell_back: bool,
    /// The ship's range `range` was last set to: while it holds that, it follows the ship you fly.
    auto_range: f64,
    /// The nearest Fleet Carrier Administration (fleet carrier planner).
    admin: AdminSearch,
    /// Route the ship to the carrier on the first frame (screenshot runs: `--tab route-carrier`).
    route_to_carrier: bool,
    /// A one-click route was asked for: the planner's form scrolls into view on the next frame, so a button further down
    /// (the administration list's) shows what it did.
    reveal: bool,
    /// The page scrolls down to the administration list once, when it first has something to show (the Fleet carrier
    /// page's "Nearest carrier administration"); with `true` (screenshot runs, `--tab plan-admin`) its "Plan the
    /// carrier's jumps there" is pressed then. Any pick of a planner drops it.
    to_admin: Option<bool>,
}

#[derive(Debug, Clone, Copy)]
pub struct ExactOptions {
    pub algorithm: GalaxyAlgorithm,
    pub use_supercharge: bool,
    pub use_injections: bool,
    pub exclude_secondary: bool,
    pub refuel_every_scoopable: bool,
    pub already_supercharged: bool,
    /// Fuel the route must leave in the tank, t.
    pub reserve: f64,
}

impl Default for ExactOptions {
    fn default() -> Self {
        ExactOptions {
            algorithm: GalaxyAlgorithm::Optimistic,
            use_supercharge: true,
            use_injections: false,
            exclude_secondary: false,
            refuel_every_scoopable: true,
            already_supercharged: false,
            reserve: 0.0,
        }
    }
}

/// Where `--tab route-neutron` plots to (screenshots): the Witch Head Nebula, where the redesign canvas's sample route
/// goes (its own destination is made up; this one is in Spansh's database).
const SHOT_DESTINATION: &str = "Witch Head Sector DL-Y d12";

impl NavUi {
    /// `--tab carrier` (or `exact`, `neutron`) opens that planner (for screenshots); `route-carrier` presses Route my
    /// ship here on the first frame, `route-neutron` plots a neutron route from where you are to the Witch Head Nebula,
    /// and `plan-carrier` plots your carrier's jumps there. `carrier-admin` opens the fleet carrier planner scrolled down to
    /// the administration list, and `plan-admin` then presses its "Plan the carrier's jumps there" once the list is in.
    pub fn new(tab: Option<&str>) -> Self {
        let planner = match tab {
            Some("carrier" | "route-carrier" | "plan-carrier" | "carrier-admin" | "plan-admin") => Planner::Carrier,
            Some("exact") => Planner::Exact,
            Some("neutron" | "route-neutron") => Planner::Neutron,
            _ => Planner::InGame,
        };
        let mut st = NavUi { planner, route_to_carrier: tab == Some("route-carrier"), tab: if tab == Some("surface") { Tab::Surface } else { Tab::Routes }, ..Default::default() };
        match tab {
            Some("route-neutron") => {
                st.to = SHOT_DESTINATION.to_string();
                st.autoplot = Some(Planner::Neutron);
            }
            Some("plan-carrier") => {
                st.carrier_to = SHOT_DESTINATION.to_string();
                st.autoplot = Some(Planner::Carrier);
            }
            Some("carrier-admin") => st.to_admin = Some(false),
            Some("plan-admin") => st.to_admin = Some(true),
            _ => {}
        }
        st
    }

    /// Plots a route for the current ship from where it is to `system` at once: the exact plotter, or the neutron
    /// planner when the ship's loadout isn't known yet.
    pub fn route_ship_to(&mut self, system: &str) {
        self.pick(Planner::Exact);
        self.to = system.to_string();
        self.from.clone_from(&self.auto_from);
        self.autoplot = Some(Planner::Exact);
        self.reveal = true;
    }

    /// Plots the carrier's jumps from where it is to `system` at once.
    fn route_carrier_to(&mut self, system: &str) {
        self.pick(Planner::Carrier);
        self.carrier_to = system.to_string();
        self.carrier_from.clone_from(&self.auto_carrier_from);
        self.autoplot = Some(Planner::Carrier);
        self.reveal = true;
    }

    /// Opens the fleet carrier planner scrolled down to the nearest Fleet Carrier Administration.
    pub fn show_admin(&mut self) {
        self.pick(Planner::Carrier);
        self.to_admin = Some(false);
    }

    /// Shows another planner: a one-click route still waiting for it is dropped. Any pick (every route asked for picks
    /// its planner) also drops a scroll down to the administration list still waiting for it.
    pub fn pick(&mut self, planner: Planner) {
        if planner != self.planner {
            self.autoplot = None;
            self.fell_back = false;
        }
        self.planner = planner;
        self.to_admin = None;
    }

    /// The pages show commander `to` (the model's key): the route of the one before is kept for them, `to`'s own comes
    /// back, and a plot still running, a one-click route waiting and the clipboard's note are dropped.
    pub fn switch_commander(&mut self, to: Option<&str>) {
        if self.owner.as_deref() == to {
            return;
        }
        // The first commander found: restore their saved route if one was loaded from disk.
        if self.owner.is_none() {
            if self.planned.is_none() {
                self.planned = to.and_then(|k| self.parked.remove(k));
            }
            self.owner = to.map(str::to_string);
            return;
        }
        if let (Some(was), Some(route)) = (self.owner.take(), self.planned.take()) {
            self.parked.insert(was, route);
        }
        self.planned = to.and_then(|k| self.parked.remove(k));
        self.owner = to.map(str::to_string);
        self.job = Slot::default();
        self.autoplot = None;
        self.fell_back = false;
        self.copied = None;
    }

    /// Loads per-commander unfinished routes saved from a previous live run (`nexus-data/routes.json`).
    pub fn load_saved(&mut self, data_dir: &std::path::Path) {
        self.parked = saved::load(data_dir);
        if let Some(owner) = self.owner.as_deref()
            && self.planned.is_none()
        {
            self.planned = self.parked.remove(owner);
        }
        self.saved_sig = saved::fingerprint(self.owner.as_deref(), self.planned.as_ref(), &self.parked);
    }

    /// Persists active/parked routes atomically whenever they change (live runs only).
    pub fn save_if_changed(&mut self, data_dir: &std::path::Path, live_run: bool) {
        if !live_run {
            return;
        }
        let sig = saved::fingerprint(self.owner.as_deref(), self.planned.as_ref(), &self.parked);
        if sig == self.saved_sig {
            return;
        }
        let mut all: std::collections::BTreeMap<String, &PlannedRoute> = self.parked.iter().map(|(k, r)| (k.clone(), r)).collect();
        if let (Some(owner), Some(route)) = (self.owner.as_ref(), self.planned.as_ref()) {
            all.insert(owner.clone(), route);
        }
        saved::save(data_dir, &all);
        self.saved_sig = sig;
    }

    /// The route commander `key` follows, shown or not (the overlay and the clipboard follow the one in the game).
    pub fn route_of(&self, key: Option<&str>) -> Option<&PlannedRoute> {
        if key == self.owner.as_deref() || self.owner.is_none() { self.planned.as_ref() } else { key.and_then(|k| self.parked.get(k)) }
    }

    pub fn route_of_mut(&mut self, key: Option<&str>) -> Option<&mut PlannedRoute> {
        if key == self.owner.as_deref() || self.owner.is_none() { self.planned.as_mut() } else { key.and_then(|k| self.parked.get_mut(k)) }
    }

    /// Gives commander `key` a route planned for them (the assistant's, for the commander in the game).
    pub fn give_route(&mut self, key: Option<&str>, route: PlannedRoute) {
        match key {
            Some(k) if self.owner.is_some() && self.owner.as_deref() != Some(k) => {
                self.parked.insert(k.to_string(), route);
            }
            _ => self.planned = Some(route),
        }
    }
}

impl Default for NavUi {
    fn default() -> Self {
        NavUi {
            tab: Tab::Routes,
            planner: Planner::InGame,
            from: String::new(),
            to: String::new(),
            carrier_from: String::new(),
            carrier_to: String::new(),
            auto_from: String::new(),
            auto_carrier_from: String::new(),
            range: 0.0,
            efficiency: 60,
            overcharge: false,
            auto_overcharge: false,
            exact: ExactOptions::default(),
            job: Slot::default(),
            planned: None,
            owner: None,
            parked: Default::default(),
            saved_sig: 0,
            goto: None,
            autoplot: None,
            copied: None,
            show_flown: false,
            fell_back: false,
            auto_range: 0.0,
            admin: AdminSearch::default(),
            route_to_carrier: false,
            reveal: false,
            to_admin: None,
        }
    }
}

/// Keeps a field filled in automatically: while it holds what it was last given, it follows `now`; once something
/// else is typed (or it's emptied), it's left alone.
fn follow(field: &mut String, last: &mut String, now: &str) {
    if *field == *last && *last != now {
        *field = now.to_string();
    }
    if *last != now {
        *last = now.to_string();
    }
}

/// [`follow`] for a switch: while it holds what the ship last set it to, it follows the ship; set by hand, it stays
/// until the two agree again.
fn follow_switch(on: &mut bool, last: &mut bool, now: bool) {
    if *last != now {
        if *on == *last {
            *on = now;
        }
        *last = now;
    }
}

/// A neutron star's jet boosts this ship's jump ×6, not the usual ×4: it has the Mk II Supercharge Optimised frame
/// shift drive. False for a ship whose modules the journal hasn't listed yet.
pub(crate) fn overcharges(ship: Option<&nexus_model::fleet::Ship>) -> bool {
    ship.and_then(|s| s.module_in("FrameShiftDrive")).and_then(|m| nexus_spansh::fsd_spec(&m.item)).is_some_and(|f| f.supercharge_multiplier > 4)
}

/// What Spansh's neutron planner takes as `supercharge_multiplier`.
pub(crate) fn neutron_boost(overcharge: bool) -> u8 {
    if overcharge { 6 } else { 4 }
}

const ALGORITHMS: [GalaxyAlgorithm; 5] = [GalaxyAlgorithm::Optimistic, GalaxyAlgorithm::Pessimistic, GalaxyAlgorithm::Guided, GalaxyAlgorithm::Fuel, GalaxyAlgorithm::FuelJumps];

fn algorithm_label(a: GalaxyAlgorithm) -> &'static str {
    match a {
        GalaxyAlgorithm::Optimistic => "Optimistic (fastest)",
        GalaxyAlgorithm::Pessimistic => "Pessimistic",
        GalaxyAlgorithm::Guided => "Neutron-guided",
        GalaxyAlgorithm::Fuel => "Least fuel",
        GalaxyAlgorithm::FuelJumps => "Least fuel, fewer jumps",
    }
}

pub(crate) fn from_spansh(w: &nexus_spansh::Waypoint) -> Waypoint {
    let mut note = w.note.clone().unwrap_or_default();
    if !w.bodies.is_empty() {
        if !note.is_empty() {
            note.push_str(" · ");
        }
        note.push_str(&w.bodies.join(", "));
    }
    Waypoint {
        system: w.system.clone(),
        pos: w.coords.map(|c| [c.x, c.y, c.z]),
        star_class: None,
        jumps: w.jumps,
        neutron: w.neutron,
        refuel: w.refuel,
        scoopable: w.scoopable,
        value: w.value,
        note,
    }
}

/// Remaining waypoints of the active route (planner route if set and not finished, else the in-game route).
pub fn active_route(gs: &GameState, planned: Option<&PlannedRoute>) -> Vec<Waypoint> {
    if let Some(p) = planned
        && !p.complete()
    {
        return p.remaining().to_vec();
    }
    gs.route_remaining()
        .iter()
        .map(|h| Waypoint {
            system: h.star_system.clone(),
            pos: Some(h.star_pos),
            star_class: Some(h.star_class.clone()),
            jumps: 1,
            neutron: h.star_class == "N",
            refuel: false,
            scoopable: Some(is_scoopable(&h.star_class)),
            value: None,
            note: String::new(),
        })
        .collect()
}

/// The line under the page's title while a route is active ("Neutron route to Witch Head Sector GW-W c1-4"); None
/// without one, for the page's own line.
pub fn header_line(gs: &GameState, st: &NavUi) -> Option<String> {
    if let Some(p) = st.planned.as_ref().filter(|p| !p.complete()) {
        let dest = p.waypoints.last().map(|w| w.system.as_str()).unwrap_or_default();
        return Some(match p.kind {
            "Neutron" | "Exact" | "Carrier" | "Squadron carrier" => format!("{} route to {dest}", p.kind),
            kind => {
                let left = p.remaining();
                match left.first() {
                    Some(next) => format!("{kind}: {} to go, next {}", count(left.len() as u64, "stop"), next.system),
                    None => format!("{kind} to {dest}"),
                }
            }
        });
    }
    gs.route_remaining().last().map(|h| format!("Route to {}, plotted in the game", h.star_system))
}

/// Returns true if a setting changed. `carrier` is the carrier the fleet carrier planner uses, for
/// commanders with their own and a squadron carrier. `db` is the local galaxy database, if it opened.
#[allow(clippy::too_many_arguments)]
pub fn show(ui: &mut Ui, gs: &GameState, st: &mut NavUi, auto_copy: &mut bool, carrier: &mut CarrierKind, spansh: &Spansh, db: Option<&GalaxyDb>, rt: &tokio::runtime::Handle) -> bool {
    if st.job.tick()
        && let Some(Ok(route)) = &st.job.last
    {
        st.planned = Some(route.clone());
        st.show_flown = false;
    }
    if st.admin.job.tick() {
        st.admin.picked = None;
    }
    let now = Timestamp::now();
    // Ship routes start where you are, carrier routes where the carrier is, until something else is typed.
    follow(&mut st.from, &mut st.auto_from, &gs.location.system);
    let picked = crate::pages::carrier::pick(gs, *carrier, now);
    let carrier_at = picked.and_then(|k| gs.carrier_of(k).system.clone()).unwrap_or_else(|| gs.location.system.clone());
    follow(&mut st.carrier_from, &mut st.auto_carrier_from, &carrier_at);
    if std::mem::take(&mut st.route_to_carrier)
        && let Some(sys) = picked.and_then(|k| gs.carrier_of(k).system.clone())
    {
        st.route_ship_to(&sys);
    }
    crate::tours::follow_range(&mut st.range, &mut st.auto_range, gs);
    follow_switch(&mut st.overcharge, &mut st.auto_overcharge, overcharges(gs.fleet.current()));
    let mut changed = false;
    // The whole page scrolls (the route table draws only the rows in view).
    widgets::page_scroll(ui, "navigation", |ui| {
        changed = page(ui, gs, st, auto_copy, carrier, spansh, db, rt);
    });
    changed
}

#[allow(clippy::too_many_arguments)]
fn page(ui: &mut Ui, gs: &GameState, st: &mut NavUi, auto_copy: &mut bool, carrier: &mut CarrierKind, spansh: &Spansh, db: Option<&GalaxyDb>, rt: &tokio::runtime::Handle) -> bool {
    let mut changed = false;
    // Each planner says what it's for, so the choice is made knowing the difference.
    let ship = gs.fleet.current().map(|s| s.type_name.clone()).filter(|n| !n.is_empty());
    let exact = match &ship {
        Some(s) => format!("Every jump for your {s}: its FSD, fuel and cargo, where to scoop. Best for most trips."),
        None => "Every jump for your ship: its FSD, fuel and cargo, where to scoop. Best for most trips.".to_string(),
    };
    let options = [
        Choice { value: Planner::InGame, icon: icon::NAVIGATION_ARROW, title: "In-game route", detail: "The route plotted in the game's galaxy map, or a tour you follow." },
        Choice { value: Planner::Exact, icon: icon::PATH, title: "Exact plotter", detail: &exact },
        Choice { value: Planner::Neutron, icon: icon::LIGHTNING, title: "Neutron", detail: "Long trips: hops between neutron stars to boost your jump range. Needs only the range; fuel isn't planned." },
        Choice { value: Planner::Carrier, icon: icon::ANCHOR, title: "Fleet carrier", detail: "Where your carrier is and a route to it, its jumps and tritium, the nearest carrier administration." },
    ];
    if let Some(p) = planner_cards(ui, st.planner, &options) {
        st.pick(p);
    }
    widgets::page_gap(ui);
    tours_line(ui, st);
    widgets::page_gap(ui);
    let now = Timestamp::now();
    // The fleet carrier planner: its form first, the carrier's card beside it (under it when narrow), the route, and the
    // nearest administration at the end.
    if st.planner == Planner::Carrier {
        changed |= carrier_top(ui, gs, st, carrier, auto_copy, spansh, rt);
    } else {
        changed |= match st.planner {
            Planner::InGame => in_game_card(ui, gs, st, auto_copy),
            _ => planner_form(ui, gs, st, crate::pages::carrier::pick(gs, *carrier, now), auto_copy, spansh, rt),
        };
    }
    widgets::page_gap(ui);
    let picked = crate::pages::carrier::pick(gs, *carrier, now);
    // The carrier's countdown or cooldown while one runs, or while its route is active: for the carrier picked for the
    // planner, else the one a carrier route is for.
    let timed = if st.planner == Planner::Carrier { picked } else { st.planned.as_ref().and_then(|p| p.carrier()) };
    if let Some(kind) = timed.filter(|k| gs.carrier_of(*k).active(now)) {
        let running = gs.carrier_of(kind).jump_timer(now).is_some();
        let route = st.planned.as_ref().is_some_and(|p| p.carrier() == Some(kind) && !p.remaining().is_empty());
        if running || route {
            let title = format!("{} jump", kind.label());
            if running {
                widgets::card(ui, &title, |ui| crate::pages::carrier::jump_timer(ui, kind, gs.carrier_of(kind)));
            } else {
                // Nothing scheduled: the title with its state beside it, and one line saying so.
                let (heading, text) = crate::pages::carrier::jump_idle(kind);
                widgets::card_with(ui, &title, |ui| {
                    widgets::badge_dot(ui, "Ready", pal::GOOD);
                }, |ui| para(ui, &format!("{heading}. {text}")));
            }
            widgets::page_gap(ui);
        }
    }
    route_card(ui, gs, st, *auto_copy);
    if st.planner == Planner::Carrier {
        widgets::page_gap(ui);
        admin_card(ui, gs, st, picked, spansh, db, rt);
    }
    changed
}

/// Where the planners' scan tours are planned, with a link to each.
fn tours_line(ui: &mut Ui, st: &mut NavUi) {
    let line = ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = space::S4;
        ui.label(role::SECONDARY.text("Looking for something to scan? Plan a tour in"));
        if widgets::link(ui, "Exploration › Find valuable bodies").clicked() {
            st.goto = Some(Goto::Exploration);
        }
        ui.label(role::SECONDARY.text("or"));
        if widgets::link(ui, "Exobiology › Find planets").clicked() {
            st.goto = Some(Goto::Exobiology);
        }
        ui.label(role::SECONDARY.text("and it shows up here."));
    });
    crate::layout_dump::mark(ui, "line", line.response.rect);
}

// ---------------------------------------------------------------------------------------------
// The planners as cards

/// A planner card's corners (Navigation.dc.html: 12).
const CHOICE_CORNER: CornerRadius = CornerRadius::same(12);
/// A planner card's icon, beside its name.
const CHOICE_ICON: f32 = 18.0;

/// The planners as cards on the page (Navigation.dc.html's radio group: 12 apart side by side, a row under another the
/// page's [`GAP`]): each card says what its planner is for, the one picked ringed in the accent and its icon in it. Four in a row, or two, or one, as the width allows (never
/// three and one alone). Returns the planner clicked this frame, the picked one included.
fn planner_cards(ui: &mut Ui, value: Planner, options: &[Choice<'_, Planner>]) -> Option<Planner> {
    const MIN_W: f32 = 220.0;
    const SIDE: f32 = space::S12;
    const PAD: Vec2 = Vec2::new(space::S16, 14.0);
    let avail = ui.available_width();
    let n = options.len().max(1);
    let cols = [n, 2, 1].into_iter().find(|c| *c <= n && *c as f32 * MIN_W + (*c as f32 - 1.0) * SIDE <= avail).unwrap_or(1);
    let w = (avail - SIDE * (cols as f32 - 1.0)) / cols as f32;
    let base = ui.id().with("planner-cards");
    let line = role::BODY.line;
    let laid: Vec<_> = options
        .iter()
        .map(|o| {
            let title = ui.painter().layout_no_wrap(o.title.to_owned(), role::BODY.semibold().font(), pal::TEXT);
            let detail = ui.painter().layout(o.detail.to_owned(), role::SECONDARY.font(), pal::DIM, w - 2.0 * PAD.x);
            (title, detail)
        })
        .collect();
    let mut clicked = None;
    let rows = laid.len().div_ceil(cols);
    for (row, cells) in laid.chunks(cols).enumerate() {
        let h = cells.iter().map(|(_, d)| 2.0 * PAD.y + line + 6.0 + d.size().y).fold(0.0, f32::max);
        let (band, _) = ui.allocate_exact_size(Vec2::new(avail, h), Sense::hover());
        crate::layout_dump::mark(ui, "choices", band);
        for (j, (title, detail)) in cells.iter().enumerate() {
            let i = row * cols + j;
            let o = &options[i];
            let rect = Rect::from_min_size(Pos2::new(band.left() + j as f32 * (w + SIDE), band.top()), Vec2::new(w, h));
            let resp = ui.interact(rect, base.with(i), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            let picked = o.value == value;
            resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::RadioButton, true, picked, o.title));
            if resp.clicked() {
                clicked = Some(o.value);
            }
            if !ui.is_rect_visible(rect) {
                continue;
            }
            let p = ui.painter();
            p.rect_filled(rect, CHOICE_CORNER, pal::CARD);
            if resp.hovered() {
                p.rect_filled(rect, CHOICE_CORNER, pal::CARD_HI.gamma_multiply(0.5));
            }
            if picked {
                p.rect_stroke(rect, CHOICE_CORNER, Stroke::new(1.5, pal::ACCENT), egui::StrokeKind::Inside);
            }
            if resp.has_focus() {
                p.rect_stroke(rect.expand(2.0), CHOICE_CORNER, Stroke::new(2.0, pal::ACCENT), egui::StrokeKind::Outside);
            }
            let top = rect.min + PAD;
            p.text(Pos2::new(top.x + CHOICE_ICON / 2.0, top.y + line / 2.0), Align2::CENTER_CENTER, o.icon, FontId::proportional(CHOICE_ICON), if picked { pal::ACCENT } else { pal::DIM });
            p.galley(Pos2::new(top.x + CHOICE_ICON + space::S8, top.y + (line - title.size().y) / 2.0), title.clone(), pal::TEXT);
            p.galley(Pos2::new(top.x, top.y + line + 6.0), detail.clone(), pal::DIM);
        }
        if row + 1 < rows {
            widgets::page_gap(ui);
        }
    }
    clicked
}

// ---------------------------------------------------------------------------------------------
// The planner's form

/// The planner form's room: the gap between its controls, the arrow between From and To, the least width of From and
/// To, and the gap from a label to its control (Navigation.dc.html).
const FORM_GAP: f32 = space::S12;
const ARROW_W: f32 = 18.0;
const FIELD_MIN: f32 = 220.0;
const LABEL_GAP: f32 = 6.0;
/// Under a control: what a setting does or where data comes from, 12 pt Regular `DIM` (the canvas's source note).
const NOTE: Role = Role { weight: Weight::Regular, ..role::LABEL };
/// A paragraph in a card: 13 pt `DIM` with lines 19 apart (the planner's explanation, a carrier's whereabouts).
const PARA: Role = Role { line: 19.0, ..role::SECONDARY };

/// Whether the form's first row fits one line, and how wide From and To are: they share what the controls after them
/// (`controls` wide in all, `n` of them) leave, at least [`FIELD_MIN`] each; when that's too little, From and To take a
/// line of their own and the controls wrap under them.
fn form_fit(avail: f32, controls: f32, n: usize) -> (bool, f32) {
    let field = (avail - ARROW_W - controls - FORM_GAP * (2 + n) as f32) / 2.0;
    if field >= FIELD_MIN { (true, field) } else { (false, ((avail - ARROW_W - 2.0 * FORM_GAP) / 2.0).max(0.0)) }
}

/// The height of a label over a field.
fn label_height(ui: &Ui) -> f32 {
    ui.ctx().fonts_mut(|f| f.row_height(&role::LABEL.font())) + LABEL_GAP
}

/// A control under its label (`role::LABEL`, 6 above it, as the planner form has it), in a box `width` wide; `tip`, over
/// the label, says what it does and its limits.
fn labelled_at<R>(ui: &mut Ui, label: &str, tip: &str, width: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    let h = label_height(ui) + FIELD_H;
    ui.allocate_ui_with_layout(Vec2::new(width, h), Layout::top_down(Align::Min), |ui| {
        ui.set_width(width);
        ui.spacing_mut().item_spacing.y = LABEL_GAP;
        let r = ui.add(egui::Label::new(role::LABEL.text(label)).selectable(false));
        if !tip.is_empty() {
            r.on_hover_text(tip);
        }
        add(ui)
    })
    .inner
}

/// What stands level with the fields but has no label (the arrow, the form's button): `width` wide, under the labels'
/// room.
fn unlabelled_at<R>(ui: &mut Ui, width: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    let label = label_height(ui);
    ui.allocate_ui_with_layout(Vec2::new(width, label + FIELD_H), Layout::top_down(Align::Min), |ui| {
        ui.set_width(width);
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.add_space(label);
        ui.allocate_ui_with_layout(Vec2::new(width, FIELD_H), Layout::left_to_right(Align::Center), add).inner
    })
    .inner
}

/// The arrow between From and To.
fn form_arrow(ui: &mut Ui) {
    unlabelled_at(ui, ARROW_W, |ui| {
        let (r, _) = ui.allocate_exact_size(Vec2::new(ARROW_W, FIELD_H), Sense::hover());
        ui.painter().text(r.center(), Align2::CENTER_CENTER, icon::ARROW_RIGHT, FontId::proportional(ARROW_W), pal::DIM);
    });
}

/// The width the form's button takes, the same while it plots, so the row doesn't move.
fn plot_width(ui: &Ui) -> f32 {
    let w = |t: &str| ui.painter().layout_no_wrap(t.to_owned(), role::BODY.semibold().font(), pal::TEXT).size().x;
    (w("Plot route") + 36.0).max(w("Plotting…") + 50.0)
}

/// The form's button: Plot route, or what it's doing while a plot runs. True when clicked.
fn plot_button(ui: &mut Ui, busy: bool, width: f32) -> bool {
    unlabelled_at(ui, width, |ui| {
        if busy {
            widgets::busy_tall(ui, "Plotting…");
            false
        } else {
            widgets::action_tall(ui, "Plot route", widgets::Action::Primary).clicked()
        }
    })
}

/// How wide a segmented control with these options is drawn at its roomiest (its own measure: the labels in SemiBold,
/// 13 either side, 3 inside the track).
fn segmented_width<T>(ui: &Ui, options: &[(T, &str)]) -> f32 {
    let font = role::SECONDARY.semibold().font();
    options.iter().map(|(_, l)| ui.painter().layout_no_wrap((*l).to_owned(), font.clone(), pal::TEXT).size().x + 26.0).sum::<f32>() + 6.0 + 1.0
}

/// The neutron planner's boosts.
const BOOSTS: [(bool, &str); 2] = [(false, "Normal ×4"), (true, "Overcharge ×6")];

/// The ship planners' and the carrier planner's form, in a card: From, To, every setting in view, Plot route; what the
/// planner is for under them, and at the bottom the switch that copies the next system and where the data comes from.
/// Returns true when the switch was flipped.
#[allow(clippy::too_many_arguments)]
fn planner_form(ui: &mut Ui, gs: &GameState, st: &mut NavUi, carrier: Option<CarrierKind>, auto_copy: &mut bool, spansh: &Spansh, rt: &tokio::runtime::Handle) -> bool {
    // A one-click route without the ship's loadout: the exact plotter can't plan it, the neutron planner can.
    let loadout = gs.fleet.current().and_then(|s| s.loadout_json.as_ref()).is_some();
    if st.autoplot == Some(Planner::Exact) && st.planner == Planner::Exact && !loadout {
        st.pick(Planner::Neutron);
        st.autoplot = Some(Planner::Neutron);
        st.fell_back = true;
    }
    let planner = st.planner;
    let for_carrier = planner == Planner::Carrier;
    let ship = gs.fleet.current().map(|s| s.display_name());
    // The exact plotter keeps at most a full main tank in reserve.
    let tank = gs.fleet.current().map(|s| s.fuel_main_capacity).filter(|t| *t > 0.0).unwrap_or(32.0);
    let busy = st.job.busy();
    let title = if for_carrier { "Plan the carrier's jumps" } else { "" };
    let mut clicked = false;
    let mut changed = false;
    let start = ui.cursor().min;
    let width = ui.available_width();
    widgets::card(ui, title, |ui| {
        let avail = ui.available_width();
        // What follows From and To on the first row, measured before it's drawn.
        let range_w = widgets::number_field_width(ui, &limits::RANGE_LY, 1, " ly");
        let eff_w = widgets::number_field_width(ui, &(1.0..=100.0), 0, " %");
        let boost_w = segmented_width(ui, &BOOSTS);
        let algo_w = ALGORITHMS.iter().map(|a| ui.painter().layout_no_wrap(algorithm_label(*a).to_owned(), role::BODY.font(), pal::TEXT).size().x).fold(0.0, f32::max) + 2.0 * space::S12 + space::S8 + 18.0;
        let reserve_w = widgets::number_field_width(ui, &(0.0..=tank), 1, " t");
        let plot_w = plot_width(ui);
        let (controls_w, n) = match planner {
            Planner::Neutron => (range_w + eff_w + boost_w + plot_w, 4),
            Planner::Exact => (algo_w + reserve_w + plot_w, 3),
            _ => (plot_w, 1),
        };
        let (one_line, field_w) = form_fit(avail, controls_w, n);
        let (from, to, from_hint) = if for_carrier { (&mut st.carrier_from, &mut st.carrier_to, "Where your carrier is") } else { (&mut st.from, &mut st.to, "Where you are") };
        let (range, efficiency, overcharge, exact) = (&mut st.range, &mut st.efficiency, &mut st.overcharge, &mut st.exact);
        // Everything after From and To; true when Plot route is clicked.
        let mut controls = |ui: &mut Ui| -> bool {
            match planner {
                Planner::Neutron => {
                    labelled_at(ui, "Jump range", "Starts at your ship's range. Spansh plans with 10 to 100 ly.", range_w, |ui| {
                        widgets::number_field(ui, range, limits::RANGE_LY, Steps::By(1.0), 1, " ly");
                    });
                    labelled_at(ui, "Efficiency", "How far the route may stray to reach a neutron star: lower takes more detours for fewer jumps, higher keeps it straighter.", eff_w, |ui| {
                        let mut e = u32::from(*efficiency);
                        widgets::whole_field(ui, &mut e, 1..=100, Steps::By(5.0), " %");
                        *efficiency = e.clamp(1, 100) as u8;
                    });
                    labelled_at(ui, "Neutron boost", "How far a neutron star's jet boosts the next jump: ×4 for most drives, ×6 for the Mk II Supercharge Optimised frame shift drive (Spansh's Overcharge Supercharge). Follows the drive of the ship you fly until you change it.", boost_w, |ui| {
                        ui.allocate_ui_with_layout(Vec2::new(boost_w, FIELD_H), Layout::left_to_right(Align::Center), |ui| widgets::segmented(ui, overcharge, &BOOSTS));
                    });
                }
                Planner::Exact => {
                    labelled_at(ui, "Routing", "Spansh's routing strategy: Optimistic is usually fastest; Least fuel avoids scooping; Neutron-guided follows a neutron route.", algo_w, |ui| {
                        widgets::select(ui, "exact-algo", algorithm_label(exact.algorithm), algo_w, |ui| {
                            for a in ALGORITHMS {
                                ui.selectable_value(&mut exact.algorithm, a, algorithm_label(a));
                            }
                        });
                    });
                    labelled_at(ui, "Fuel reserve", "Fuel to keep in the tank, up to a full main tank.", reserve_w, |ui| {
                        widgets::number_field(ui, &mut exact.reserve, 0.0..=tank, Steps::By(1.0), 1, " t");
                    });
                }
                Planner::Carrier | Planner::InGame => {}
            }
            plot_button(ui, busy, plot_w)
        };
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = FORM_GAP;
            labelled_at(ui, "From", "", field_w, |ui| widgets::text_field(ui, from, from_hint, field_w));
            form_arrow(ui);
            labelled_at(ui, "To", "", field_w, |ui| widgets::text_field(ui, to, "Destination system", field_w));
            if one_line {
                clicked = controls(ui);
            }
        });
        if !one_line {
            ui.add_space(FORM_GAP - ui.spacing().item_spacing.y);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::splat(FORM_GAP);
                clicked = controls(ui);
            });
        }
        // The exact plotter's switches, as options inside a form are: chips, each saying what it does when hovered.
        if planner == Planner::Exact {
            ui.add_space(GAP - ui.spacing().item_spacing.y);
            ui.add(egui::Label::new(role::LABEL.text("Options")).selectable(false));
            ui.add_space(LABEL_GAP - ui.spacing().item_spacing.y);
            let o = &mut st.exact;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::splat(space::S8);
                widgets::chip_toggle(ui, &mut o.use_supercharge, "Neutron boosts").on_hover_text("Supercharge the FSD at neutron stars on the way.");
                widgets::chip_toggle(ui, &mut o.use_injections, "FSD injections").on_hover_text("Use FSD injections (synthesis) for longer jumps.");
                widgets::chip_toggle(ui, &mut o.exclude_secondary, "Skip secondary stars").on_hover_text("Don't plan stops at a system's secondary stars, which can be far from where you arrive.");
                widgets::chip_toggle(ui, &mut o.refuel_every_scoopable, "Refuel at every scoopable").on_hover_text("Top up at every scoopable star, not only when the tank runs low.");
                widgets::chip_toggle(ui, &mut o.already_supercharged, "Already supercharged").on_hover_text("Your FSD is supercharged now: you've just boosted at a neutron star.");
            });
        }
        // When to use this planner, and what it plans with.
        let hint = match planner {
            Planner::Exact => match &ship {
                Some(n) if loadout => format!("Plans every jump for {n} from its loadout: FSD, mass, fuel and cargo, with scooping stops and neutron boosts. Very long trips can take Spansh a while: Neutron is quicker for those."),
                _ => "Plans every jump from your ship's loadout, which the game writes to its journal when you fly the ship; it hasn't yet. Until then, use Neutron.".into(),
            },
            Planner::Neutron => {
                let instead = if st.fell_back { "Your ship's loadout isn't in the journal yet, so this route was planned here instead of with the exact plotter. " } else { "" };
                format!("{instead}Routes through neutron stars, whose jets supercharge the frame shift drive for a much longer jump: the fewest jumps on long trips. Waypoints are a few jumps apart; the game's galaxy map plots the jumps between them, and fuel is up to you.")
            }
            Planner::Carrier => match carrier {
                Some(k) => {
                    let c = gs.carrier_of(k);
                    let squadron = if k == CarrierKind::Squadron { " Planned as a squadron carrier: 60,000 t capacity and 15,000 t mass, Spansh's figures." } else { "" };
                    let name = crate::pages::carrier::carrier_name(k, c);
                    let capacity = if k == CarrierKind::Squadron { 60_000 } else { 25_000 };
                    match (carrier_load(c, capacity), c.space_at) {
                        (Some(l), Some(at)) => format!(
                            "Plans {name}'s jumps with the space it uses ({} t: services, cargo and packs, all of which weigh) and the tritium in its tank ({} t), as carrier management last showed them ({}). Tritium in its market isn't counted, as the journal can't tell how much of it went into the tank: Spansh adds stops to restock where it runs short.{squadron}",
                            widgets::grouped(f64::from(l.used), 0),
                            l.tank,
                            widgets::ago(at)
                        ),
                        _ => format!("Carrier management hasn't been opened for {name} yet, so Spansh plans it as an empty carrier and works out the tritium it needs. Open carrier management in the game to plan with what it carries.{squadron}"),
                    }
                }
                None => "No carrier of yours in the journal: Spansh works out the tritium an empty fleet carrier needs.".into(),
            },
            Planner::InGame => String::new(),
        };
        ui.add_space(GAP - ui.spacing().item_spacing.y);
        ui.add(egui::Label::new(PARA.paragraph(hint)).wrap());
        if let Some(Err(e)) = &st.job.last {
            ui.add_space(space::S12 - ui.spacing().item_spacing.y);
            error_line(ui, e);
        }
        changed = form_footer(ui, auto_copy, "Route data © Spansh (spansh.co.uk)");
    });
    // A one-click route from further down the page: the form comes into view, with what it plots under it.
    if std::mem::take(&mut st.reveal) {
        // Its top at the window's top when it isn't all in view: a fixed place, which a scroll still running (towards
        // the administration list) can't leave short.
        let rect = Rect::from_min_max(start, Pos2::new(start.x + width, ui.cursor().min.y));
        if !ui.clip_rect().contains_rect(rect) {
            ui.scroll_to_rect(rect, Some(Align::TOP));
        }
    }
    // A one-click route waits for a plot still running, and is for its own planner only.
    let auto = !busy && st.autoplot == Some(st.planner);
    if auto {
        st.autoplot = None;
    }
    if (clicked || auto) && !busy {
        match make_request(gs, st, carrier, spansh) {
            Some(fut) => st.job.run_async(ui.ctx(), rt, fut),
            None => {
                let to = if st.planner == Planner::Carrier { &st.carrier_to } else { &st.to };
                let why = if st.planner == Planner::Exact && !loadout {
                    "The exact plotter needs your ship's loadout, which the game writes to its journal when you fly the ship. Until then, use Neutron."
                } else if to.trim().is_empty() {
                    "Type a destination system first."
                } else {
                    // The destination is there: what's missing is where to start.
                    "Elite Nexus doesn't know where you are yet: type the system to start from in From."
                };
                st.job.last = Some(Err(why.into()));
            }
        }
    }
    changed
}

/// What went wrong, in `BAD_TEXT` after its icon.
fn error_line(ui: &mut Ui, text: &str) {
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = space::S8;
        ui.label(role::SECONDARY.with_color(pal::BAD_TEXT).text(icon::WARNING_CIRCLE));
        ui.add(egui::Label::new(PARA.with_color(pal::BAD_TEXT).paragraph(text)).wrap());
    });
}

/// The bottom of a planner's card, under a hairline: the switch that copies the next system after every jump at the
/// left, where the route data comes from at the right (under it when there's no room). At the card's bottom when a card
/// beside it is taller (the fleet carrier planner's). True when the switch flipped.
fn form_footer(ui: &mut Ui, auto_copy: &mut bool, source: &str) -> bool {
    widgets::card_bottom(ui, |ui| form_footer_rows(ui, auto_copy, source))
}

fn form_footer_rows(ui: &mut Ui, auto_copy: &mut bool, source: &str) -> bool {
    const SWITCH: &str = "Copy the next system to the clipboard after every jump";
    ui.add_space(GAP - ui.spacing().item_spacing.y);
    widgets::hairline(ui);
    ui.add_space(14.0);
    let avail = ui.available_width();
    let text_w = |t: &str, font: FontId| ui.painter().layout_no_wrap(t.to_owned(), font, pal::TEXT).size().x;
    let switch_w = 38.0 + space::S8 + text_w(SWITCH, egui::TextStyle::Body.resolve(ui.style()));
    let source_w = if source.is_empty() { 0.0 } else { text_w(&format!("{}  {source}", icon::INFO), NOTE.font()) };
    let mut changed = false;
    let source_label = |ui: &mut Ui| {
        if !source.is_empty() {
            ui.add(egui::Label::new(NOTE.text(format!("{}  {source}", icon::INFO))).selectable(false));
        }
    };
    if switch_w + space::S12 + source_w <= avail {
        ui.horizontal(|ui| {
            changed = widgets::toggle(ui, auto_copy, SWITCH).on_hover_text("Elite Nexus puts the route's next system on your clipboard as you arrive in each system: paste it into the galaxy map.").changed();
            ui.with_layout(Layout::right_to_left(Align::Center), source_label);
        });
    } else {
        changed = widgets::toggle(ui, auto_copy, SWITCH).on_hover_text("Elite Nexus puts the route's next system on your clipboard as you arrive in each system: paste it into the galaxy map.").changed();
        source_label(ui);
    }
    changed
}

/// The in-game route's card, where the other planners have their form: what it shows, and the switch.
fn in_game_card(ui: &mut Ui, gs: &GameState, st: &NavUi, auto_copy: &mut bool) -> bool {
    let tour = st.planned.as_ref().filter(|p| !p.complete());
    let text = match tour {
        Some(p) => format!(
            "Following {}: its stops tick off as you arrive, in the order planned, and the next one is what the switch copies. Once you've reached them all, the route plotted in the game's galaxy map takes over.",
            tour_name(p)
        ),
        None => "The route plotted in the game's galaxy map: plot or clear one there and this follows at once. A tour you start in Exploration, Exobiology, Mining or Market shows here instead, until you've reached its last stop.".to_string(),
    };
    let source = match tour {
        Some(p) if !p.web_url.is_empty() => "Route data © Spansh (spansh.co.uk)".to_string(),
        Some(_) => String::new(),
        None if gs.route_remaining().is_empty() => String::new(),
        None => "From the route file the game writes as you plot (NavRoute.json)".to_string(),
    };
    let mut changed = false;
    widgets::card(ui, "", |ui| {
        ui.add(egui::Label::new(PARA.paragraph(text)).wrap());
        changed = form_footer(ui, auto_copy, &source);
    });
    changed
}

/// A planned route's name in a sentence: "the neutron route", "Road to riches".
fn tour_name(p: &PlannedRoute) -> String {
    match p.kind {
        "Neutron" | "Exact" => format!("the {} route", p.kind.to_lowercase()),
        "Carrier" | "Squadron carrier" => format!("the {} route", p.kind.to_lowercase()),
        kind => kind.to_string(),
    }
}

// ---------------------------------------------------------------------------------------------
// The fleet carrier planner's own cards

/// The least width of the carrier's card beside the fleet carrier planner's form.
const CARRIER_CARD_MIN: f32 = 380.0;

/// The top of the fleet carrier planner: the carrier switch when you have two, then the form that plans its jumps,
/// first, with the carrier's card beside it (where it is, a route for your ship to it, what the planner plans with).
/// The nearest Fleet Carrier Administration comes after the route ([`admin_card`]). Returns true when the carrier picked
/// or the form's switch changed.
#[allow(clippy::too_many_arguments)]
fn carrier_top(ui: &mut Ui, gs: &GameState, st: &mut NavUi, carrier: &mut CarrierKind, auto_copy: &mut bool, spansh: &Spansh, rt: &tokio::runtime::Handle) -> bool {
    let now = Timestamp::now();
    let mut changed = false;
    if gs.carriers(now).len() > 1 {
        changed |= crate::pages::carrier::carrier_switch(ui, gs, carrier, now);
        widgets::page_gap(ui);
    }
    let kind = crate::pages::carrier::pick(gs, *carrier, now);
    // The form three fifths of the width, the carrier's card the rest, when the form keeps From, To and Plot route on one
    // line there; else (a page under about 1,100 wide) the form takes the whole width and the carrier's card goes under it.
    let form_min = 2.0 * FIELD_MIN + ARROW_W + plot_width(ui) + 3.0 * FORM_GAP + 2.0 * space::CARD_PAD;
    widgets::cards_weighted(ui, &[3.0, 2.0], &[form_min, CARRIER_CARD_MIN], |col| {
        col.add(|ui| changed |= planner_form(ui, gs, st, kind, auto_copy, spansh, rt));
        col.add(|ui| carrier_card(ui, gs, st, kind));
    });
    changed
}

/// Where a system is, from the commander's own travels (the galaxy database is asked off the UI thread, by the
/// administration search, when this knows nothing).
fn system_pos(gs: &GameState, address: u64) -> Option<[f64; 3]> {
    gs.history.visited.get(&address).and_then(|v| v.pos).or_else(|| gs.exploration.systems.get(&address).and_then(|s| s.star_pos))
}

/// A paragraph in `DIM`.
fn para(ui: &mut Ui, text: &str) {
    ui.add(egui::Label::new(PARA.paragraph(text)).wrap());
}

/// The carrier's card: its name, where it is with a copy button, how far from you, the figures the carrier planner
/// plans with, and a route for your ship to it.
fn carrier_card(ui: &mut Ui, gs: &GameState, st: &mut NavUi, kind: Option<CarrierKind>) {
    let Some(kind) = kind else {
        widgets::card(ui, "Fleet carrier", |ui| {
            ui.add(egui::Label::new(role::HEADING.text("No fleet carrier in your journal")).wrap());
            ui.add_space(space::S4 - ui.spacing().item_spacing.y + 4.0);
            para(ui, "Your carrier shows here once the game reports it: it does when you log in, and when you open the carrier management screen. The planner still works without one: Spansh works out the tritium an empty carrier needs.");
        });
        return;
    };
    let c = gs.carrier_of(kind);
    let now = Timestamp::now();
    let name = crate::pages::carrier::carrier_name(kind, c);
    widgets::card_with(
        ui,
        kind.label(),
        |ui| {
            if !c.callsign.is_empty() && c.callsign != name {
                widgets::badge_mono(ui, &c.callsign);
            }
        },
        |ui| {
            ui.add(egui::Label::new(role::HEADING.text(&name)).wrap());
            let Some(sys) = c.system.clone() else {
                ui.add_space(space::S4);
                para(ui, "Where it is isn't in your journal yet: the game reports it when you log in, and after the carrier jumps.");
                return;
            };
            ui.add_space(space::S4 - ui.spacing().item_spacing.y + 2.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = space::S8;
                ui.label(role::PANEL_TITLE.with_color(pal::DIM).text(icon::MAP_PIN));
                widgets::system_name(ui, &sys, role::PANEL_TITLE);
            });
            let here = c.system_address.map_or(sys.eq_ignore_ascii_case(&gs.location.system), |a| a == gs.location.system_address);
            let away = c.system_address.and_then(|a| system_pos(gs, a)).zip(gs.location.star_pos).map(|(a, b)| distance(a, b));
            let known = if c.located.is_zero() { String::new() } else { format!(" Last known position, {}.", widgets::ago(c.located)) };
            let squadron = if kind == CarrierKind::Squadron { " Other members may have moved it since: its place updates when the game next reports it." } else { "" };
            // Said with what carrier management showed, as it was; here rather than in the footer, which a narrow card cuts short.
            let idle = if !c.stats_updated.is_zero() && c.jump_timer(now).is_none() && kind == CarrierKind::Personal { " No jump scheduled." } else { "" };
            let whereabouts = whereabouts(&sys, &gs.location.system, here, away, &format!("{known}{idle}{squadron}"));
            para(ui, &whereabouts);
            if let Some((line, colr)) = crate::pages::carrier::jump_timer_line(c, now) {
                // Red text reads in its text tone.
                let ink = if colr == pal::BAD { pal::BAD_TEXT } else { colr };
                ui.add(egui::Label::new(PARA.with_color(ink).paragraph(line)).wrap());
            }
            // What the carrier planner plans with.
            if !c.stats_updated.is_zero() {
                widgets::block_gap(ui);
                let tritium = format!("{} t", nexus_data::names::group_digits(c.fuel));
                let cargo = format!("{} t", nexus_data::names::group_digits(c.space.cargo));
                let range = format!("{:.0} ly", c.jump_range_curr);
                let mut figures = vec![Figure::new(&tritium, "Tritium in the tank").zero(c.fuel <= 0), Figure::new(&cargo, "Cargo").zero(c.space.cargo <= 0)];
                if c.jump_range_curr > 0.0 {
                    figures.push(Figure::new(&range, "Jump range now").tip("With the cargo and tritium it holds now, as carrier management showed it"));
                }
                widgets::figure_row(ui, &figures);
            }
            // Scheduled to jump: going to where it will be may be the better trip.
            let leaving = c.pending_jump.as_ref().map(|p| p.system.clone()).filter(|s| !s.eq_ignore_ascii_case(&sys));
            if !here || leaving.is_some() {
                widgets::block_gap(ui);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::splat(space::S8);
                    if !here
                        && widgets::button(ui, &format!("{} Route my ship here", icon::NAVIGATION_ARROW))
                            .on_hover_text(format!("Plots a route from {} to {sys} for your ship: every jump with the exact plotter, or with Neutron while your ship's loadout isn't known.", gs.location.system))
                            .clicked()
                    {
                        st.route_ship_to(&sys);
                    }
                    if let Some(next) = &leaving
                        && widgets::button(ui, &format!("{} Route to {next}", icon::ARROW_FAT_RIGHT)).on_hover_text("Where the carrier is jumping to.").clicked()
                    {
                        st.route_ship_to(next);
                    }
                });
            }
            widgets::block_gap(ui);
            let seen = if c.stats_updated.is_zero() { String::new() } else { format!("From carrier management, {}.", widgets::ago(c.stats_updated)) };
            if widgets::card_footer(ui, &seen, "Fleet carrier") {
                st.goto = Some(Goto::Carrier);
            }
        },
    );
}

/// The nearest stations with Fleet Carrier Administration, near the carrier or near you, the nearest picked: a route
/// there for your ship or the carrier.
fn admin_card(ui: &mut Ui, gs: &GameState, st: &mut NavUi, kind: Option<CarrierKind>, spansh: &Spansh, db: Option<&GalaxyDb>, rt: &tokio::runtime::Handle) {
    let carrier = kind.map(|k| gs.carrier_of(k)).filter(|c| c.system.is_some());
    // Without a carrier whose place is known the list is measured from you; the switch keeps its own setting.
    let near = if carrier.is_some() { st.admin.near } else { Near::Me };
    let (reference, place) = match (near, carrier) {
        (Near::Carrier, Some(c)) => (c.system.clone().unwrap_or_default(), Place { pos: c.system_address.and_then(|a| system_pos(gs, a)), address: c.system_address }),
        _ => (gs.location.system.clone(), Place { pos: gs.location.star_pos, address: Some(gs.location.system_address) }),
    };
    // Searches when the card first shows, and again when the place it's measured from changes.
    let key = (near, reference.clone());
    if !reference.is_empty() && st.admin.key.as_ref() != Some(&key) && !st.admin.job.busy() {
        st.admin.key = Some(key.clone());
        st.admin.job.run_async(ui.ctx(), rt, find_admin(spansh.clone(), key.clone(), db.cloned(), place));
    }
    let start = ui.cursor().min;
    let width = ui.available_width();
    // In sentence case as every card title; ADMIN stays Spansh's name for the service.
    widgets::card(ui, "Fleet carrier administration", |ui| {
        if let Some(c) = carrier {
            let label = format!("Near {}", crate::pages::carrier::carrier_name(kind.unwrap_or_default(), c));
            widgets::segmented(ui, &mut st.admin.near, &[(Near::Carrier, label.as_str()), (Near::Me, "Near me")]);
            ui.add_space(space::S12 - ui.spacing().item_spacing.y);
        }
        // A list searched around another place (you jumped, or the switch moved) waits for the new one.
        let current = matches!(&st.admin.job.last, Some(Ok(l)) if l.key == key);
        if st.admin.job.busy() || (!current && matches!(&st.admin.job.last, Some(Ok(_)))) {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                widgets::spinner(ui, r.center(), 7.0);
                ui.label(role::SECONDARY.text(format!("Asking Spansh for the stations nearest {reference}…")));
            });
        }
        // After an error or a local answer, the search can be asked again.
        let retry = |ui: &mut Ui, st: &mut NavUi| {
            if !st.admin.job.busy() && widgets::button(ui, &format!("{} Try Spansh again", icon::ARROWS_CLOCKWISE)).clicked() {
                st.admin.key = None;
            }
        };
        let list = match &st.admin.job.last {
            None => return,
            Some(Err(e)) => {
                error_line(ui, e);
                ui.add_space(space::S8);
                retry(ui, st);
                return;
            }
            Some(Ok(_)) if !current => return,
            Some(Ok(list)) => list.clone(),
        };
        if list.stations.is_empty() {
            para(ui, match &list.offline {
                Some(_) => "Spansh couldn't be reached, and the local database knows no station with this service: it learns it from the Spansh galaxy import (Market › Database & feed).",
                None => "Spansh lists no station with this service.",
            });
            if list.offline.is_some() {
                retry(ui, st);
            }
            return;
        }
        // The nearest is picked until another is clicked.
        let picked = st.admin.picked.clone().and_then(|(n, s)| list.stations.iter().position(|a| a.name == n && a.system == s)).unwrap_or(0);
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for (i, a) in list.stations.iter().enumerate() {
                if admin_row(ui, a, i == picked, i > 0 && i != picked && i != picked + 1).clicked() {
                    st.admin.picked = Some((a.name.clone(), a.system.clone()));
                }
            }
        });
        let a = &list.stations[picked];
        let here = a.system.eq_ignore_ascii_case(&gs.location.system);
        let carrier_there = carrier.is_some_and(|c| c.system.as_deref().is_some_and(|s| s.eq_ignore_ascii_case(&a.system)));
        if !here || !carrier_there {
            widgets::block_gap(ui);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::splat(space::S8);
                if !here
                    && widgets::button(ui, &format!("{} Route my ship there", icon::NAVIGATION_ARROW))
                        .on_hover_text(format!("Plots a route to {} for your ship: every jump with the exact plotter, or with Neutron while your ship's loadout isn't known.", a.system))
                        .clicked()
                {
                    st.route_ship_to(&a.system);
                }
                if !carrier_there
                    && (widgets::button(ui, &format!("{} Plan the carrier's jumps there", icon::ANCHOR))
                        .on_hover_text(format!("Plots the carrier's jumps to {} with its tritium and cargo, in the form at the top of the tab.", a.system))
                        .clicked()
                        || st.to_admin == Some(true))
                {
                    st.to_admin = None;
                    st.route_carrier_to(&a.system);
                }
            });
        }
        if list.offline.is_some() {
            ui.add_space(space::S8);
            retry(ui, st);
        }
        let source = match (&list.offline, list.total) {
            (Some(why), _) => format!(
                "Spansh couldn't be reached ({why}), so these come from the local database, which learns this service from the Spansh galaxy import: it may miss stations or be out of date."
            ),
            (None, Some(total)) => format!(
                "The {} nearest of the {} stations Spansh lists with this service, by straight-line distance from {reference}. Spansh learns station services from players' game data, so a recent change may not show yet.",
                list.stations.len(),
                nexus_data::names::group_digits(total as i64)
            ),
            (None, None) => String::new(),
        };
        if !source.is_empty() {
            widgets::block_gap(ui);
            widgets::footnote(ui, &source);
        }
    });
    // Asked for from another page: one scroll to the card, on the frame its list (or error) first shows, never while the
    // search runs, so the page can be scrolled meanwhile and a search that never answers holds nothing. As little
    // scrolling as that takes (its top first when it's taller than the window): the card ends the page, and a scroll
    // asked for past the page's end would leave the next one short.
    if st.to_admin.is_some() && admin_shown(st.admin.job.busy(), st.admin.job.last.as_ref(), &key) {
        ui.scroll_to_rect(Rect::from_min_max(start, Pos2::new(start.x + width, ui.cursor().min.y)), None);
        st.to_admin = None;
    }
}

/// The administration card has something to show for `key`: its list, an error, or (no system to measure from) its
/// title alone. Not while a search runs, nor with a list held from another place.
fn admin_shown(busy: bool, last: Option<&Result<AdminList, String>>, key: &(Near, String)) -> bool {
    if key.1.is_empty() {
        return true;
    }
    !busy && match last {
        Some(Ok(l)) => l.key == *key,
        Some(Err(_)) => true,
        None => false,
    }
}

/// One station of the administration list: its name over its system (with a copy button) and what kind it is, the
/// distance at the right; the one picked on the accent's tint, a hairline over the others (`line`).
fn admin_row(ui: &mut Ui, a: &AdminStation, picked: bool, line: bool) -> egui::Response {
    const H: f32 = 52.0;
    const COPY: f32 = 26.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), H), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let fill = rect.expand2(Vec2::new(space::S8, 0.0));
    let p = ui.painter().clone();
    let right = a.distance.map(|d| format!("{} ly", widgets::grouped(d, 1))).unwrap_or_default();
    let right = p.layout_no_wrap(right, role::SECONDARY.with_color(pal::TEXT).tabular().font(), pal::TEXT);
    let pad = if a.large_pad == Some(false) { " · no large pad" } else { "" };
    let kind = a.kind.as_deref().map(|k| format!(" · {k}")).unwrap_or_default();
    let room = (rect.width() - right.size().x - space::S16).max(40.0);
    let name = truncated(&p, &a.name, Role { weight: Weight::Medium, ..role::BODY }, room);
    let system = truncated(&p, &a.system, NOTE, (room - COPY - 2.0).max(24.0) * 0.6);
    let rest = truncated(&p, &format!("{kind}{pad}"), NOTE, (room - COPY - system.size().x - 4.0).max(0.0));
    let block_h = name.size().y + system.size().y;
    let top = rect.center().y - block_h / 2.0;
    if ui.is_rect_visible(rect) {
        if picked {
            p.rect_filled(fill, corner::CONTROL, pal::ACCENT_BG);
        } else if resp.hovered() {
            p.rect_filled(fill, corner::CONTROL, pal::CARD_HI.gamma_multiply(0.5));
        }
        if line {
            p.hline(fill.x_range(), rect.top() + 0.5, Stroke::new(1.0, pal::CARD_HI));
        }
        p.galley(Pos2::new(rect.left(), top), name.clone(), pal::TEXT);
        let y2 = top + name.size().y;
        p.galley(Pos2::new(rect.left(), y2), system.clone(), pal::DIM);
        p.galley(Pos2::new(rect.left() + system.size().x + COPY + 2.0, y2), rest, pal::DIM);
        p.galley(Pos2::new(rect.right() - right.size().x, rect.center().y - right.size().y / 2.0), right, pal::TEXT);
    }
    // The system's copy button, over the row (a click on it copies; anywhere else picks the station).
    let at = Rect::from_min_size(Pos2::new(rect.left() + system.size().x + 2.0, top + name.size().y + system.size().y / 2.0 - COPY / 2.0), Vec2::splat(COPY));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(at).layout(Layout::left_to_right(Align::Center)));
    widgets::copy_icon(&mut child, &a.system);
    if name.elided { resp.on_hover_text(&a.name) } else { resp }
}

/// `text` in `look` on one line, cut short with "…" past `width`.
fn truncated(p: &egui::Painter, text: &str, look: Role, width: f32) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::single_section(text.to_owned(), look.format());
    job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(1.0));
    p.layout_job(job)
}

/// Where the list is measured from, for the local database: the system's position when the commander's own travels
/// know it, else its address to look it up by.
#[derive(Debug, Clone, Copy)]
struct Place {
    pos: Option<[f64; 3]>,
    address: Option<u64>,
}

/// The nearest stations with Fleet Carrier Administration around the system in `key`: Spansh's station search, which
/// knows every station reported with the service; when Spansh can't be reached, the local database, which learns the
/// service from the Spansh galaxy import (a database fed only by journals and EDDN held no station with it, in
/// November 2026, though it held stations Spansh lists with it).
async fn find_admin(spansh: Spansh, key: (Near, String), db: Option<GalaxyDb>, place: Place) -> Result<AdminList, String> {
    let q = ServiceQuery::named(ADMIN, key.1.as_str()).include_carriers(false).size(ADMIN_LIST as u32);
    let why = match spansh.service_search(&q).await {
        Ok(r) => {
            let stations = r
                .results
                .iter()
                .map(|s| AdminStation { name: s.name.clone(), system: s.system_name.clone(), distance: s.distance, kind: s.station_type.clone(), large_pad: s.has_large_pad })
                .collect();
            return Ok(AdminList { key, stations, total: Some(r.count), offline: None });
        }
        Err(e) => e.to_string(),
    };
    let Some(db) = db else {
        let local = if crate::market::db_opening() { "is still opening" } else { "isn't open" };
        return Err(format!("Spansh couldn't be reached ({why}), and the local database {local}."));
    };
    // The position of the system the list is measured from, looked up here, off the UI thread, if need be.
    let origin = place.pos.or_else(|| place.address.and_then(|a| db.system_by_id(a).ok().flatten()).and_then(|s| s.pos));
    let Some(origin) = origin else {
        return Err(format!("Spansh couldn't be reached ({why}), and the local database doesn't know where {} is.", key.1));
    };
    let q = StationQuery { origin, services: Services::CARRIER_ADMINISTRATION, limit: ADMIN_LIST, ..Default::default() };
    let hits = db.stations_near(&q).map_err(|e| format!("Spansh couldn't be reached ({why}), and the local database failed: {e}"))?;
    let stations = hits
        .into_iter()
        .map(|h| AdminStation { name: h.station.name, system: h.station.system, distance: Some(h.distance_ly), kind: h.station.station_type, large_pad: h.station.max_pad.map(|p| p == 'L') })
        .collect();
    Ok(AdminList { key, stations, total: None, offline: Some(why) })
}

// ---------------------------------------------------------------------------------------------
// The route: where it goes and how far along it you are

/// A stop's state on the route, for its row and its node.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Status {
    /// Reached, and left behind.
    Done,
    /// Reached, and whoever follows the route is there now.
    Here,
    /// Where to go next.
    Next,
    Ahead,
}

/// The route the card shows, whichever source it comes from, and where its follower is along it.
struct Shown {
    stops: Vec<Waypoint>,
    /// The first stop is where the route starts (a planner's start, or where you are on the game's route): numbered 0.
    starts_here: bool,
    /// From the stop before, ly: none for the first stop and wherever a position is missing.
    legs: Vec<Option<f64>>,
    /// Each stop's place along the route, 0 to 1: by distance when every leg is known, else evenly.
    at: Vec<f32>,
    by_distance: bool,
    status: Vec<Status>,
    /// Where the marker sits along the route, 0 to 1, once its first stop has been reached.
    marker: Option<f32>,
    /// The route follows the carrier, not you.
    carrier: bool,
    /// The route the game plotted: only what's ahead of you is known.
    in_game: bool,
}

impl Shown {
    fn next(&self) -> Option<usize> {
        self.status.iter().position(|s| *s == Status::Next)
    }
    fn reached(&self) -> usize {
        self.status.iter().rposition(|s| matches!(s, Status::Done | Status::Here)).map_or(0, |i| i + 1)
    }
    fn total(&self) -> f64 {
        self.legs.iter().flatten().sum()
    }
    /// The stop's number in the table and under its node: from 0 when the route starts with where it starts.
    fn number(&self, i: usize) -> usize {
        if self.starts_here { i } else { i + 1 }
    }
    /// Jumps from the start to the end, and those made so far.
    fn jumps(&self) -> (u32, u32) {
        // Every stop after the start is at least a jump from the one before.
        let legs = || self.stops.iter().enumerate().filter(|(i, _)| *i > 0 || !self.starts_here).map(|(i, w)| (i, w.jumps.max(1)));
        let all = legs().map(|(_, j)| j).sum();
        let made = legs().filter(|(i, _)| *i < self.reached()).map(|(_, j)| j).sum();
        (all, made)
    }
}

/// The legs of a route: from each stop to the next, ly, where both positions are known.
fn legs(stops: &[Waypoint]) -> Vec<Option<f64>> {
    stops.iter().enumerate().map(|(i, w)| if i == 0 { None } else { stops[i - 1].pos.zip(w.pos).map(|(a, b)| distance(a, b)) }).collect()
}

/// Where each stop sits along the route, 0 to 1: by distance when every leg is known (and the route has length), else
/// evenly; and whether it was by distance.
fn places(legs: &[Option<f64>]) -> (Vec<f32>, bool) {
    let n = legs.len();
    let total: f64 = legs.iter().flatten().sum();
    if n > 1 && legs.iter().skip(1).all(Option::is_some) && total > 0.0 {
        let mut cum = 0.0;
        (legs.iter().map(|l| {
            cum += l.unwrap_or(0.0);
            (cum / total) as f32
        })
        .collect(), true)
    } else {
        ((0..n).map(|i| if n > 1 { i as f32 / (n - 1) as f32 } else { 0.0 }).collect(), false)
    }
}

/// Each stop's state: the `reached` first ones reached, the last of them `Here` while its follower is still `there`,
/// the one after them next.
fn statuses(n: usize, reached: usize, there: bool) -> Vec<Status> {
    (0..n)
        .map(|i| {
            if there && reached > 0 && i == reached - 1 {
                Status::Here
            } else if i < reached {
                Status::Done
            } else if i == reached {
                Status::Next
            } else {
                Status::Ahead
            }
        })
        .collect()
}

/// Where the marker sits along the route, 0 to 1: at the last stop reached while its follower is there; when it has
/// moved on (a neutron route's jumps between waypoints), as far towards the next stop as its position says, when that
/// and both stops' positions are known; else at the last stop reached. None before the first stop is reached.
fn marker(stops: &[Waypoint], at: &[f32], reached: usize, there: bool, pos: Option<[f64; 3]>) -> Option<f32> {
    let last = reached.checked_sub(1)?;
    let here = at.get(last).copied()?;
    if there || last + 1 >= stops.len() {
        return Some(here);
    }
    let (Some(a), Some(b), Some(p)) = (stops[last].pos, stops[last + 1].pos, pos) else { return Some(here) };
    let ab = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let ap = [p[0] - a[0], p[1] - a[1], p[2] - a[2]];
    let len2 = ab[0] * ab[0] + ab[1] * ab[1] + ab[2] * ab[2];
    if len2 <= 0.0 {
        return Some(here);
    }
    let t = ((ap[0] * ab[0] + ap[1] * ab[1] + ap[2] * ab[2]) / len2).clamp(0.0, 1.0) as f32;
    Some(here + (at[last + 1] - here) * t)
}

/// The route the card shows: a planned one not yet finished, else the one plotted in the game, from where you are.
fn shown(gs: &GameState, st: &NavUi) -> Option<Shown> {
    if let Some(p) = st.planned.as_ref().filter(|p| !p.complete()) {
        // A carrier route follows its carrier, wherever you are.
        let (follower, pos) = match p.carrier() {
            Some(k) => {
                let c = gs.carrier_of(k);
                (c.system.clone().unwrap_or_default(), c.system_address.and_then(|a| system_pos(gs, a)))
            }
            None => (gs.location.system.clone(), gs.location.star_pos),
        };
        let stops = p.waypoints.clone();
        let reached = p.reached();
        let there = reached > 0 && stops[reached - 1].system.eq_ignore_ascii_case(&follower);
        let legs = legs(&stops);
        let (at, by_distance) = places(&legs);
        let marker = marker(&stops, &at, reached, there, pos);
        return Some(Shown {
            starts_here: stops.first().is_some_and(|w| w.jumps == 0),
            status: statuses(stops.len(), reached, there),
            stops,
            legs,
            at,
            by_distance,
            marker,
            carrier: p.carrier().is_some(),
            in_game: false,
        });
    }
    let hops = active_route(gs, None);
    if hops.is_empty() {
        return None;
    }
    let mut stops = Vec::with_capacity(hops.len() + 1);
    stops.push(Waypoint { system: gs.location.system.clone(), pos: gs.location.star_pos, star_class: None, jumps: 0, neutron: false, refuel: false, scoopable: None, value: None, note: String::new() });
    stops.extend(hops);
    let legs = legs(&stops);
    let (at, by_distance) = places(&legs);
    Some(Shown { starts_here: true, status: statuses(stops.len(), 1, true), marker: Some(0.0), stops, legs, at, by_distance, carrier: false, in_game: true })
}

/// The route's card (Navigation.dc.html): its name and how it was planned, Next with a click to copy it, its figures, a
/// ribbon of its stops with where you are, and the table of its waypoints; or what to do when there's no route.
fn route_card(ui: &mut Ui, gs: &GameState, st: &mut NavUi, auto_copy: bool) {
    let complete = st.planned.as_ref().is_some_and(PlannedRoute::complete);
    let Some(shown) = shown(gs, st) else {
        let mut back = false;
        let card_dump = widgets::card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            if complete {
                back = widgets::empty_with(ui, icon::FLAG_CHECKERED, "Route complete", "You've reached every stop. Plot a route in the galaxy map and it shows here, or plan another one above.", Some("Back to the in-game route"));
            } else {
                let hint = match st.planner {
                    Planner::InGame => "This shows the route plotted in the game's galaxy map, and nothing is plotted there now. Plot one in the galaxy map and it appears here at once, or let a planner above plan one.",
                    _ => "Plot one above, or in the game's galaxy map: either shows here.",
                };
                widgets::empty(ui, icon::NAVIGATION_ARROW, "No route plotted", hint);
            }
        });
        crate::layout_dump::mark(ui, "card_raw", card_dump.response.rect);
        if back {
            st.planned = None;
        }
        return;
    };
    let planned = if shown.in_game { None } else { st.planned.clone() };
    let kind = planned.as_ref().map_or("In-game", |p| p.kind);
    let first = shown.stops.first().map(|w| w.system.as_str()).unwrap_or_default();
    let last = shown.stops.last().map(|w| w.system.as_str()).unwrap_or_default();
    let title = if shown.stops.len() > 1 { format!("{first} to {last}") } else { format!("To {last}") };
    let subtitle = match &planned {
        Some(p) if !p.how.is_empty() => format!("{}, {}", p.how, plotted_at(p.plotted)),
        Some(p) if p.summary.is_empty() => p.kind.to_string(),
        Some(p) => format!("{}: {}", p.kind, p.summary),
        None if complete => "Tour complete: showing the route plotted in the game's galaxy map, which changes as you plot there.".to_string(),
        None => "Plotted in the game's galaxy map: plot or clear a route there and this changes with it.".to_string(),
    };
    let next = shown.next().map(|i| shown.stops[i].system.clone());
    let mut back = false;
    let card_dump = widgets::card_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.with_layout(Layout::top_down(Align::Min), |ui| {
            back |= route_header(ui, st, &title, &subtitle, next.as_deref(), auto_copy, planned.is_some());
            ui.add_space(space::S20 - ui.spacing().item_spacing.y);
            route_figures(ui, gs, &shown, planned.as_ref(), kind);
            // What the figures mean here, when it needs saying.
            if let Some((lead, detail)) = route_warning(gs, &shown, planned.as_ref()) {
                ui.add_space(space::S16 - ui.spacing().item_spacing.y);
                widgets::callout(ui, Tone::Warn, &lead, &detail, "");
            }
            ui.add_space(space::S20 - ui.spacing().item_spacing.y);
            let who = if shown.carrier { "Carrier" } else { "You" };
            ribbon(ui, &shown, who);
            ui.add_space(space::S20 - ui.spacing().item_spacing.y);
            ribbon_legend(ui, &shown);
            ui.add_space(space::S20 - ui.spacing().item_spacing.y);
            waypoint_table(ui, st, &shown, kind);
            if let Some(p) = &planned {
                back = route_footer(ui, p);
            }
        });
    });
    crate::layout_dump::mark(ui, "card_raw", card_dump.response.rect);
    if back {
        st.planned = None;
    }
}

/// When a route was planned: "14:52", or the day too after most of a day.
fn plotted_at(t: Timestamp) -> String {
    if (Timestamp::now().0 - t.0).abs() < 18 * 3600 { t.to_local_string("%H:%M") } else { t.to_local_string("%-d %b, %H:%M") }
}

/// The route card's title and the line under it, and at the right Clear route (when a planner/tour route is active)
/// plus the next system chip: a click copies it, and it says "copied" while it's the one Elite Nexus last put on the
/// clipboard. Returns true when Clear route was clicked.
fn route_header(ui: &mut Ui, st: &mut NavUi, title: &str, subtitle: &str, next: Option<&str>, auto_copy: bool, can_clear: bool) -> bool {
    let mut cleared = false;
    ui.horizontal_top(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
            ui.spacing_mut().item_spacing.x = space::S8;
            if can_clear
                && widgets::ghost_button(ui, &format!("{} Clear route", icon::X))
                    .on_hover_text("Cancel this plotted route and remove it from the overlay (shows the in-game route again).")
                    .clicked()
            {
                cleared = true;
            }
            if let Some(next) = next {
                let room = (ui.available_width() * 0.5).max(160.0);
                next_chip(ui, st, next, room, auto_copy);
            }
            ui.with_layout(Layout::left_to_right(Align::Min), |ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.add(egui::Label::new(role::PANEL_TITLE.text(title)).wrap());
                    ui.add(egui::Label::new(role::SECONDARY.paragraph(subtitle)).wrap());
                });
            });
        });
    });
    cleared
}

/// The chip's icon (Navigation.dc.html: 15).
const CHIP_ICON: f32 = 15.0;

/// "Next: HIP 25981" on the accent's tint (where you're going is yours), at most `room` wide: a click copies the system
/// and it says "· copied" with a tick while that system is next and Elite Nexus last copied it.
fn next_chip(ui: &mut Ui, st: &mut NavUi, next: &str, room: f32, auto_copy: bool) {
    const H: f32 = 30.0;
    let copied = st.copied.as_deref().is_some_and(|c| c.eq_ignore_ascii_case(next));
    let text = if copied { format!("Next: {next} · copied") } else { format!("Next: {next}") };
    let glyph = if copied { icon::CHECK } else { icon::COPY };
    let inner = (room - 2.0 * space::S12 - CHIP_ICON - space::S8).max(40.0);
    let galley = truncated(ui.painter(), &text, role::SECONDARY.semibold().with_color(pal::ACCENT), inner);
    let size = Vec2::new(2.0 * space::S12 + CHIP_ICON + space::S8 + galley.size().x, H);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("Copy {next}")));
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        p.rect_filled(rect, corner::CONTROL, pal::ACCENT_BG);
        if resp.hovered() {
            p.rect_filled(rect, corner::CONTROL, pal::ACCENT.gamma_multiply(0.1));
        }
        if resp.has_focus() {
            p.rect_stroke(rect.expand(2.0), corner::CONTROL, Stroke::new(2.0, pal::ACCENT), egui::StrokeKind::Outside);
        }
        let x = rect.left() + space::S12;
        p.text(Pos2::new(x + CHIP_ICON / 2.0, rect.center().y), Align2::CENTER_CENTER, glyph, FontId::proportional(CHIP_ICON), pal::ACCENT);
        p.galley(Pos2::new(x + CHIP_ICON + space::S8, rect.center().y - galley.size().y / 2.0), galley, pal::ACCENT);
    }
    if resp.clicked() {
        ui.ctx().copy_text(next.to_owned());
        st.copied = Some(next.to_owned());
        widgets::toast(ui.ctx(), format!("Copied {next}"));
    }
    let after = if auto_copy { " With the switch on, the next system is copied as you arrive in each one." } else { "" };
    if copied {
        resp.on_hover_text(format!("{next} is the last thing Elite Nexus copied: paste it into the galaxy map. Something copied in another program since doesn't show here. Click to copy it again.{after}"));
    } else {
        resp.on_hover_text(format!("Click to copy {next}, to paste into the galaxy map.{after}"));
    }
}

/// The route's figures (a figure row, 12 apart): how far, how many jumps, and what each kind of route counts besides
/// (neutron boosts, fuel stops, tritium, value), then how much has been flown.
fn route_figures(ui: &mut Ui, gs: &GameState, shown: &Shown, planned: Option<&PlannedRoute>, kind: &str) {
    let total = shown.total();
    let (jumps, made) = shown.jumps();
    let ahead = |w: &&Waypoint| !w.system.is_empty();
    let stops = shown.stops.iter().skip(usize::from(shown.starts_here));
    let neutrons = stops.clone().filter(|w| w.neutron).count();
    let refuels = stops.clone().filter(|w| w.refuel).count();
    let scoopable = stops.clone().filter(|w| w.scoopable == Some(true)).count();
    let value: u64 = stops.clone().filter_map(|w| w.value).sum();
    let count_stops = stops.filter(ahead).count();
    let missing = shown.legs.iter().skip(1).filter(|l| l.is_none()).count();
    let distance_tip = if missing > 0 { format!("Leaves out {} for which there's no position, so the route is longer than this.", count(missing as u64, "leg")) } else { "Straight lines from stop to stop".to_string() };
    let mut f: Vec<(String, String, String, bool)> = Vec::new();
    let mut add = |value: String, label: &str, tip: String, zero: bool| f.push((value, label.to_string(), tip, zero));
    add(format!("{} ly", widgets::grouped(total, 1)), if shown.in_game { "To go" } else { "Distance" }, distance_tip, total <= 0.0);
    match kind {
        "Neutron" => {
            add(count(jumps as u64, "jump"), "To fly, boosts included", "Spansh's estimate of the jumps between waypoints, with the boosted ones".into(), jumps == 0);
            add(count(neutrons as u64, "boost"), "Neutron stars", "Waypoints at a neutron star: supercharge there for a longer jump".into(), neutrons == 0);
            add(count(shown.stops.len().saturating_sub(1) as u64, "leg"), "Waypoint to waypoint", String::new(), false);
        }
        "Exact" => {
            add(count(jumps as u64, "jump"), "To fly", String::new(), jumps == 0);
            add(count(refuels as u64, "stop"), "To scoop fuel", "Stars to refuel at, as Spansh planned them for your tank".into(), refuels == 0);
            add(count(neutrons as u64, "boost"), "Neutron stars", "Neutron stars to supercharge at on the way".into(), neutrons == 0);
            if let Some(t) = planned.and_then(|p| p.fuel) {
                add(format!("{} t", widgets::grouped(t, 1)), "Fuel used", "All the fuel the route burns, as Spansh worked it out from your loadout".into(), t <= 0.0);
            }
        }
        "Carrier" | "Squadron carrier" => {
            add(count(jumps as u64, "jump"), "Carrier jumps", String::new(), jumps == 0);
            if let Some(t) = planned.and_then(|p| p.fuel) {
                add(format!("{} t", widgets::grouped(t, 0)), "Tritium", "The tritium the jumps burn, as Spansh worked it out".into(), t <= 0.0);
            }
            if let Some(k) = planned.and_then(PlannedRoute::carrier) {
                let left = jumps - made;
                let eta = gs.carrier_of(k).route_estimate(Timestamp::now(), left);
                add(format!("≈ {}", widgets::duration(eta)), "To arrive, at least", "An estimate, and a minimum: the countdown or cooldown running now, then a 15-minute countdown for each jump and a 5-minute cooldown between jumps (Frontier's figures). Busy servers set later departures and each jump takes a little time, so the trip usually takes longer.".into(), left == 0);
            }
        }
        "In-game" => {
            add(count(jumps as u64, "jump"), "To fly", String::new(), jumps == 0);
            add(format!("{scoopable} of {count_stops}"), "Scoopable stars", "Stars on the route you can scoop fuel from (K, G, B, F, O, A and M)".into(), scoopable == 0);
            add(neutrons.to_string(), "Neutron stars", "Neutron stars on the route: their jets supercharge the frame shift drive, and they're dangerous to fly through".into(), neutrons == 0);
        }
        _ => {
            add(count(count_stops as u64, "stop"), "On the tour", String::new(), count_stops == 0);
            add(count(jumps as u64, "jump"), "To fly, about", "Estimated from the distance between stops and the jump range it was planned with".into(), jumps == 0);
            if value > 0 {
                add(format!("{} Cr", nexus_data::names::compact_credits(value as i64)), "On offer, about", "What the stops' bodies are worth, as their planner estimated".into(), false);
            }
        }
    }
    if let Some(m) = shown.marker.filter(|_| !shown.in_game) {
        let what = if shown.carrier { "carrier jumps made" } else { "jumps flown" };
        let pct = (m * 100.0).round() as u32;
        let tip = if shown.by_distance {
            format!("How far along the route, by distance: {} ly to go", widgets::grouped(total * f64::from(1.0 - m), 1))
        } else {
            "How far along the route, by stops: not every stop has a position".to_string()
        };
        f.push((format!("{pct}%"), format!("{made} of {jumps} {what}"), tip, pct == 0));
    }
    let figures: Vec<Figure> = f.iter().map(|(v, l, t, z)| Figure::new(v, l).tip(t).zero(*z)).collect();
    widgets::figure_row(ui, &figures);
}

/// A warning about the route, as a callout's lead and detail: three or more stars in a row you can't scoop, or a carrier
/// scheduled to jump somewhere other than the route's next stop.
fn route_warning(gs: &GameState, shown: &Shown, planned: Option<&PlannedRoute>) -> Option<(String, String)> {
    if let Some(k) = planned.and_then(PlannedRoute::carrier) {
        let next = shown.next().map(|i| shown.stops[i].system.as_str())?;
        let p = gs.carrier_of(k).pending_jump.as_ref().filter(|p| !p.system.eq_ignore_ascii_case(next))?;
        return Some((format!("The scheduled jump goes to {}.", p.system), format!("That isn't the route's next stop, {next}.")));
    }
    // The longest run of stars that can't be scooped, and where it starts (the start itself doesn't count).
    let (mut run, mut worst, mut start, mut worst_start) = (0, 0, 0, 0);
    for (i, w) in shown.stops.iter().enumerate().skip(usize::from(shown.starts_here)) {
        if w.scoopable == Some(false) {
            if run == 0 {
                start = i;
            }
            run += 1;
            if run > worst {
                worst = run;
                worst_start = start;
            }
        } else {
            run = 0;
        }
    }
    (worst >= 3).then(|| {
        let first = &shown.stops[worst_start].system;
        let fill = match worst_start.checked_sub(1) {
            Some(b) => format!("fill up at {} or before", shown.stops[b].system),
            None => "fill up before you set off".to_string(),
        };
        (format!("{worst} stars in a row can't be scooped."), format!("They start at {first}: {fill}."))
    })
}

/// The ribbon's room: height, the track's centre, the numbers' top, the names' top (Navigation.dc.html).
const RIBBON_H: f32 = 128.0;
const TRACK_Y: f32 = 56.0;
const NUMBER_Y: f32 = 74.0;
const NAME_Y: f32 = 98.0;
/// The ribbon's inset at either end, so the end nodes' rings stay inside.
const RIBBON_INSET: f32 = 8.0;

/// The route as a ribbon (Navigation.dc.html): a 4-pt track with the part flown in the accent, a node for each stop
/// placed by distance (cyan at a neutron star, a ring at either end), their numbers under them, the start's and the
/// destination's names at the ends, and a marker over where whoever follows the route is. On a long route the nodes
/// and numbers thin out rather than run together; hovering names the nearest stop.
fn ribbon(ui: &mut Ui, shown: &Shown, who: &str) {
    let avail = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(avail, RIBBON_H), Sense::hover());
    let x0 = rect.left() + RIBBON_INSET;
    let x1 = rect.right() - RIBBON_INSET;
    let w = (x1 - x0).max(1.0);
    let x = |f: f32| x0 + w * f.clamp(0.0, 1.0);
    let n = shown.stops.len();
    let ty = rect.top() + TRACK_Y;
    // Hovering names the nearest stop.
    if let Some(hp) = resp.hover_pos()
        && let Some(i) = (0..n).min_by(|a, b| (x(shown.at[*a]) - hp.x).abs().total_cmp(&(x(shown.at[*b]) - hp.x).abs()))
    {
        let wp = &shown.stops[i];
        let mut tip = format!("{} {}", shown.number(i), wp.system);
        if let Some(l) = shown.legs[i] {
            tip.push_str(&format!(" · {} ly from the stop before", widgets::grouped(l, 1)));
        }
        if wp.neutron {
            tip.push_str(" · neutron star");
        }
        resp.on_hover_text(tip);
    }
    if !ui.is_rect_visible(rect) {
        return;
    }
    let p = ui.painter();
    p.rect_filled(Rect::from_min_max(Pos2::new(x0, ty - 2.0), Pos2::new(x1, ty + 2.0)), corner::ROUND, pal::data::BASELINE);
    if let Some(m) = shown.marker.filter(|m| *m > 0.0) {
        p.rect_filled(Rect::from_min_max(Pos2::new(x0, ty - 2.0), Pos2::new(x(m), ty + 2.0)), corner::ROUND, pal::ACCENT);
    }
    // Nodes: every one while they're apart; on a long route only those far enough from the last drawn, and always the
    // ends, where you are and the next stop.
    let crowded = n > 1 && (w / (n - 1) as f32) < 16.0;
    let key = |i: usize| i == 0 || i + 1 == n || matches!(shown.status[i], Status::Here | Status::Next);
    let mut last_x = f32::NEG_INFINITY;
    let mut drawn = Vec::with_capacity(n);
    for i in 0..n {
        let cx = x(shown.at[i]);
        if !key(i) && cx - last_x < 5.0 {
            continue;
        }
        let c = Pos2::new(cx, ty);
        if i == 0 || i + 1 == n {
            p.circle_filled(c, 10.0, pal::CARD);
            p.circle_stroke(c, 6.0, Stroke::new(2.0, pal::TEXT));
        } else {
            let r = if crowded { 3.0 } else { 5.0 };
            if !crowded {
                p.circle_filled(c, r + 3.0, pal::CARD);
            }
            p.circle_filled(c, r, if shown.stops[i].neutron { pal::CYAN } else { pal::TEXT });
        }
        last_x = cx;
        drawn.push(i);
    }
    // Numbers under the nodes: the ends', where you are and the next first, then the others where there's room.
    let font = role::LABEL.tabular().font();
    let mut placed: Vec<(f32, f32)> = Vec::new();
    let order: Vec<usize> = drawn.iter().copied().filter(|i| key(*i)).chain(drawn.iter().copied().filter(|i| !key(*i))).collect();
    for i in order {
        let next = shown.status[i] == Status::Next;
        let g = p.layout_no_wrap(shown.number(i).to_string(), if next { role::LABEL.semibold().tabular().font() } else { font.clone() }, pal::TEXT);
        let cx = x(shown.at[i]).clamp(rect.left() + g.size().x / 2.0, rect.right() - g.size().x / 2.0);
        let span = (cx - g.size().x / 2.0 - 3.0, cx + g.size().x / 2.0 + 3.0);
        if placed.iter().any(|(a, b)| span.0 < *b && *a < span.1) {
            continue;
        }
        placed.push(span);
        p.galley(Pos2::new(cx - g.size().x / 2.0, rect.top() + NUMBER_Y), g, if next { pal::TEXT } else { pal::DIM });
    }
    // The start's and the destination's names from their nodes inwards, each in half the room at most.
    let name = role::SECONDARY.semibold().with_color(pal::TEXT);
    if let Some(first) = shown.stops.first() {
        let g = truncated(p, &first.system, name, w / 2.0 - space::S8);
        p.galley(Pos2::new(x0, rect.top() + NAME_Y), g, pal::TEXT);
    }
    if n > 1
        && let Some(last) = shown.stops.last()
    {
        let g = truncated(p, &last.system, name, w / 2.0 - space::S8);
        p.galley(Pos2::new(x1 - g.size().x, rect.top() + NAME_Y), g, pal::TEXT);
    }
    // The marker: a pill with who it is, and a stem down towards the track.
    if let Some(m) = shown.marker {
        let mx = x(m);
        let g = p.layout_no_wrap(who.to_owned(), role::LABEL.semibold().font(), pal::ON_ACCENT);
        let pill = Vec2::new(g.size().x + 2.0 * space::S8, g.size().y + 4.0);
        let cx = mx.clamp(rect.left() + pill.x / 2.0, rect.right() - pill.x / 2.0);
        let r = Rect::from_min_size(Pos2::new(cx - pill.x / 2.0, rect.top() + 8.0), pill);
        p.rect_filled(r, corner::CHIP, pal::ACCENT);
        p.galley(r.min + Vec2::new(space::S8, 2.0), g, pal::ON_ACCENT);
        p.rect_filled(Rect::from_min_max(Pos2::new(mx - 1.0, r.bottom() + 2.0), Pos2::new(mx + 1.0, r.bottom() + 16.0)), 0.0, pal::ACCENT);
    }
}

/// What the ribbon's marks mean, 12 pt `DIM` in one wrapping row; only the marks it shows.
fn ribbon_legend(ui: &mut Ui, shown: &Shown) {
    let neutron = shown.stops.iter().any(|w| w.neutron);
    let flown = shown.marker.is_some_and(|m| m > 0.0);
    let ends = if shown.in_game { "Where you are and the destination" } else { "Start and destination" };
    let spacing = if shown.by_distance { "Spacing follows distance" } else { "Evenly spaced: not every stop has a position" };
    let mut items: Vec<(Mark, &str)> = Vec::new();
    if neutron {
        items.push((Mark::Dot, "Neutron star: supercharge here"));
    }
    items.push((Mark::Ring, ends));
    if flown {
        items.push((Mark::Bar, if shown.carrier { "Jumped" } else { "Flown" }));
    }
    items.push((Mark::None, spacing));
    legend(ui, &items);
}

/// A legend's mark: a 10-pt dot in cyan, a 10-pt ring, a 16 × 4 bar in the accent, or none.
#[derive(Clone, Copy)]
enum Mark {
    Dot,
    Ring,
    Bar,
    None,
}

/// A legend (Navigation.dc.html): each item its mark and its words, 12 pt `DIM`, 6 apart; the items 18 apart, wrapping
/// onto lines 8 apart. Laid out here, so marks and words share one line height whatever the font's own.
fn legend(ui: &mut Ui, items: &[(Mark, &str)]) {
    const ACROSS: f32 = 18.0;
    const DOWN: f32 = space::S8;
    let line = NOTE.line;
    let avail = ui.available_width();
    let laid: Vec<_> = items
        .iter()
        .map(|(mark, text)| {
            let g = ui.painter().layout_no_wrap((*text).to_owned(), NOTE.font(), NOTE.color);
            let swatch = match mark {
                Mark::Dot | Mark::Ring => 10.0,
                Mark::Bar => 16.0,
                Mark::None => 0.0,
            };
            let w = if swatch > 0.0 { swatch + 6.0 } else { 0.0 } + g.size().x;
            (*mark, g, swatch, w)
        })
        .collect();
    let mut at = Vec::with_capacity(laid.len());
    let (mut x, mut y) = (0.0, 0.0);
    for (_, _, _, w) in &laid {
        if x > 0.0 && x + w > avail {
            x = 0.0;
            y += line + DOWN;
        }
        at.push(Vec2::new(x, y));
        x += w + ACROSS;
    }
    let (rect, _) = ui.allocate_exact_size(Vec2::new(avail, y + line), Sense::hover());
    if !ui.is_rect_visible(rect) {
        return;
    }
    let p = ui.painter();
    for ((mark, g, swatch, _), off) in laid.into_iter().zip(at) {
        let top = rect.min + off;
        let mid = top.y + line / 2.0;
        let c = Pos2::new(top.x + swatch / 2.0, mid);
        match mark {
            Mark::Dot => {
                p.circle_filled(c, 5.0, pal::CYAN);
            }
            Mark::Ring => {
                p.circle_stroke(c, 4.0, Stroke::new(2.0, pal::TEXT));
            }
            Mark::Bar => {
                p.rect_filled(Rect::from_center_size(c, Vec2::new(16.0, 4.0)), corner::ROUND, pal::ACCENT);
            }
            Mark::None => {}
        }
        let tx = top.x + if swatch > 0.0 { swatch + 6.0 } else { 0.0 };
        p.galley(Pos2::new(tx, mid - g.size().y / 2.0), g, NOTE.color);
    }
}

/// A column of the waypoint table.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Col {
    Number,
    Name,
    Neutron,
    Star,
    Notes,
    Value,
    Jumps,
    Distance,
    Remaining,
    Status,
}

/// The waypoint table's columns for a route, in a window `wide` enough for every one or not: a narrow one drops the
/// remaining distance, puts a neutron star's sign beside the name and a tour's value in its notes.
fn columns(stops: &[Waypoint], kind: &str, by_distance: bool, wide: bool) -> Vec<Col> {
    let neutron_route = kind == "Neutron";
    let stars = !neutron_route && stops.iter().any(|w| w.star_class.is_some() || w.scoopable.is_some() || w.refuel || w.neutron);
    let notes = stops.iter().any(|w| !w.note.is_empty());
    let values = stops.iter().any(|w| w.value.is_some_and(|v| v > 0));
    let jumps = stops.iter().any(|w| w.jumps > 1);
    let mut cols = vec![Col::Number, Col::Name];
    if neutron_route && wide {
        cols.push(Col::Neutron);
    }
    if stars {
        cols.push(Col::Star);
    }
    if notes {
        cols.push(Col::Notes);
    }
    if values && (wide || !notes) {
        cols.push(Col::Value);
    }
    if jumps {
        cols.push(Col::Jumps);
    }
    cols.push(Col::Distance);
    if wide && by_distance {
        cols.push(Col::Remaining);
    }
    cols.push(Col::Status);
    cols
}

/// The waypoint table (Navigation.dc.html): number, name with its copy button, what the stop is (a neutron star to
/// supercharge at, a star to scoop, what to scan), jumps, distance and what's left, and its state: done, where you
/// are, next. Rows 46 high, the next one lit; flown waypoints before the last two fold away, a click shows them.
fn waypoint_table(ui: &mut Ui, st: &mut NavUi, shown: &Shown, kind: &str) {
    let avail = ui.available_width();
    let wide = avail >= 820.0;
    let cols = columns(&shown.stops, kind, shown.by_distance, wide);
    let total = shown.total();
    let reached = shown.reached();
    let hidden = if st.show_flown { 0 } else { reached.saturating_sub(2) };
    let hidden = if hidden >= 2 { hidden } else { 0 };
    if reached >= 4 {
        let n = reached.saturating_sub(2);
        let label = if st.show_flown { format!("Fold the {} flown", count(n as u64, "waypoint")) } else { format!("Show the {} flown", count(n as u64, "waypoint")) };
        if widgets::ghost_button(ui, &format!("{} {label}", if st.show_flown { icon::CARET_UP } else { icon::CARET_DOWN })).clicked() {
            st.show_flown = !st.show_flown;
        }
        ui.add_space(space::S4);
    }
    let rows: Vec<usize> = (hidden..shown.stops.len()).collect();
    // Remaining distance from each stop, when every leg is known.
    let mut left = Vec::with_capacity(shown.stops.len());
    let mut cum = 0.0;
    for l in &shown.legs {
        cum += l.unwrap_or(0.0);
        left.push(total - cum);
    }
    let detail_head = if kind == "Neutron" { "Neutron star" } else { "Star" };
    let id = if wide { "route-waypoints" } else { "route-waypoints-narrow" };
    // The canvas's heading 40 high and rows 46, line to line: the table puts its spacing between them.
    let gap = ui.spacing().item_spacing.y;
    // Status after the right-aligned figures: the canvas's 12 between them.
    let status_pad = (space::S12 - ui.spacing().item_spacing.x).max(0.0);
    widgets::table(ui, id, |t| {
        // Rows that sense the pointer light up under it, and the next one stays lit (egui_extras lights only those).
        let mut t = t.vscroll(false).sense(Sense::click());
        for c in &cols {
            t = t.column(match c {
                Col::Number => Column::exact(if wide { 40.0 } else { 32.0 }),
                Col::Name => widgets::flex_column(if wide { 220.0 } else { 150.0 }),
                Col::Neutron => Column::exact(140.0),
                Col::Star => Column::exact(if wide { 170.0 } else { 130.0 }),
                Col::Notes => widgets::flex_column(140.0),
                Col::Value => Column::exact(90.0),
                Col::Jumps => Column::exact(if wide { 64.0 } else { 52.0 }),
                Col::Distance => Column::exact(if wide { 96.0 } else { 84.0 }),
                Col::Remaining => Column::exact(104.0),
                Col::Status => Column::exact(112.0),
            });
        }
        t.header(40.0 - gap, |mut h| {
            for c in &cols {
                h.col(|ui| match c {
                    Col::Number => widgets::th(ui, "#"),
                    Col::Name => widgets::th(ui, if kind == "Neutron" { "Waypoint" } else { "System" }),
                    Col::Neutron | Col::Star => widgets::th(ui, detail_head),
                    Col::Notes => widgets::th(ui, "Notes"),
                    Col::Value => widgets::right(ui, |ui| widgets::th(ui, "Value")),
                    Col::Jumps => widgets::right(ui, |ui| widgets::th(ui, "Jumps")),
                    Col::Distance => widgets::right(ui, |ui| widgets::th(ui, "Distance")),
                    Col::Remaining => widgets::right(ui, |ui| widgets::th(ui, "Remaining")),
                    Col::Status => {
                        ui.add_space(status_pad);
                        widgets::th(ui, "Status");
                    }
                });
            }
        })
        .body(|body| {
            body.rows(46.0 - gap, rows.len(), |mut row| {
                let i = rows[row.index()];
                let w = &shown.stops[i];
                let status = shown.status[i];
                let next = status == Status::Next;
                row.set_hovered(next);
                // Behind you: dimmed.
                let ink = if status == Status::Done { pal::DIM } else { pal::TEXT };
                let first = i == 0 && shown.starts_here;
                let last = i + 1 == shown.stops.len();
                for c in &cols {
                    row.col(|ui| match c {
                        Col::Number => {
                            ui.label(role::SECONDARY.tabular().text(shown.number(i).to_string()));
                        }
                        Col::Name => name_cell(ui, w, ink, next, !wide && kind == "Neutron"),
                        Col::Neutron => {
                            let (glyph, text, colr) = if w.neutron {
                                (Some(icon::LIGHTNING), "Supercharge", pal::CYAN)
                            } else if first {
                                (None, "Start", pal::DIM)
                            } else if last {
                                (None, "Destination", pal::DIM)
                            } else {
                                (None, "", pal::DIM)
                            };
                            mark_cell(ui, glyph, colr, &role::SECONDARY.with_color(colr).text(text));
                        }
                        Col::Star => star_cell(ui, w, first && shown.in_game),
                        Col::Notes => {
                            let value = if !wide { w.value.filter(|v| *v > 0).map(|v| format!("{} · ", widgets::short_credits(v as i64))).unwrap_or_default() } else { String::new() };
                            let text = format!("{value}{}", w.note);
                            let r = ui.add(egui::Label::new(role::SECONDARY.text(&text)).truncate());
                            if !text.is_empty() {
                                r.on_hover_text(text);
                            }
                        }
                        Col::Value => {
                            if let Some(v) = w.value.filter(|v| *v > 0) {
                                widgets::td_num(ui, role::BODY.with_color(ink).text(widgets::short_credits(v as i64)));
                            }
                        }
                        Col::Jumps => {
                            if !first {
                                widgets::td_num(ui, role::BODY.with_color(ink).text(w.jumps.max(1).to_string()));
                            }
                        }
                        Col::Distance => {
                            if let Some(l) = shown.legs[i] {
                                widgets::td_num(ui, role::BODY.with_color(ink).text(format!("{} ly", widgets::grouped(l, 1))));
                            }
                        }
                        Col::Remaining => {
                            widgets::td_num(ui, role::BODY.with_color(ink).text(format!("{} ly", widgets::grouped(left[i].max(0.0), 1))));
                        }
                        Col::Status => {
                            ui.add_space(status_pad);
                            status_cell(ui, status, shown.carrier);
                        }
                    });
                }
            });
        });
    });
}

/// A stop's name with its copy button (and, in a narrow neutron table, a neutron star's sign before it): SemiBold for
/// the next stop, `DIM` once it's behind.
fn name_cell(ui: &mut Ui, w: &Waypoint, ink: egui::Color32, next: bool, sign: bool) {
    ui.spacing_mut().item_spacing.x = 2.0;
    if sign && w.neutron {
        ui.label(role::SECONDARY.with_color(pal::CYAN).text(icon::LIGHTNING)).on_hover_text("A neutron star: supercharge here");
        ui.add_space(space::S4);
    }
    let look = if next { role::BODY.semibold() } else { Role { weight: Weight::Medium, ..role::BODY } };
    let room = (ui.available_width() - 28.0).max(24.0);
    ui.scope(|ui| {
        ui.set_max_width(room);
        let r = ui.add(egui::Label::new(look.with_color(ink).text(&w.system)).truncate());
        if r.rect.width() >= room - 1.0 {
            r.on_hover_text(&w.system);
        }
    });
    widgets::copy_icon(ui, &w.system);
}

/// A sign in the meaning's colour (a neutron star's lightning, a fuel pump) and the words after it; the sign's room is
/// kept when there's none, so the words line up.
fn mark_cell(ui: &mut Ui, glyph: Option<&str>, colr: egui::Color32, text: &egui::RichText) {
    ui.spacing_mut().item_spacing.x = 6.0;
    let (r, _) = ui.allocate_exact_size(Vec2::new(14.0, 14.0), Sense::hover());
    if let Some(g) = glyph {
        ui.painter().text(r.center(), Align2::CENTER_CENTER, g, role::BODY.font(), colr);
    }
    ui.label(text.clone());
}

/// What a stop's star is good for: its class in words with a sign in the meaning's colour (a pump for a star to scoop,
/// a lightning for a neutron star, a warning for a white dwarf or a black hole), or what the planner says to do there.
fn star_cell(ui: &mut Ui, w: &Waypoint, start: bool) {
    if start {
        return;
    }
    if let Some(c) = &w.star_class {
        let words = star_description(c);
        let (glyph, colr, tip) = if c == "N" {
            (Some(icon::LIGHTNING), pal::CYAN, "A neutron star: supercharge for a longer jump, but don't fly through its jets")
        } else if c == "H" || c.starts_with('D') {
            (Some(icon::WARNING), pal::WARN, "Can't be scooped, and dangerous close in: a white dwarf's jets or a black hole")
        } else if is_scoopable(c) {
            (Some(icon::GAS_PUMP), pal::CYAN, "You can scoop fuel here")
        } else {
            (None, pal::DIM, "Can't be scooped")
        };
        let text = role::SECONDARY.with_color(if glyph.is_some() { pal::TEXT } else { pal::DIM }).text(words);
        ui.horizontal(|ui| mark_cell(ui, glyph, colr, &text)).response.on_hover_text(tip);
        return;
    }
    let mut words = Vec::new();
    if w.neutron {
        words.push("Supercharge");
    }
    if w.refuel {
        words.push("Refuel");
    }
    let (glyph, colr) = if w.neutron {
        (Some(icon::LIGHTNING), pal::CYAN)
    } else if w.refuel {
        (Some(icon::GAS_PUMP), pal::CYAN)
    } else {
        (None, pal::DIM)
    };
    if words.is_empty() {
        match w.scoopable {
            Some(true) => words.push("Scoopable"),
            Some(false) => words.push("Not scoopable"),
            None => {}
        }
    }
    let text = role::SECONDARY.with_color(if glyph.is_some() { pal::TEXT } else { pal::DIM }).text(words.join(" · "));
    mark_cell(ui, glyph, colr, &text);
}

/// A stop's state as a dot and a word: where you are in the accent, next in cyan, done in green; nothing for the stops
/// ahead.
fn status_cell(ui: &mut Ui, status: Status, carrier: bool) {
    let (dot, word, strong) = match status {
        Status::Here => (pal::ACCENT, if carrier { "Carrier is here" } else { "You are here" }, true),
        Status::Next => (pal::CYAN, "Next", true),
        Status::Done => (pal::GOOD, "Done", false),
        Status::Ahead => return,
    };
    ui.spacing_mut().item_spacing.x = 6.0;
    let (r, _) = ui.allocate_exact_size(Vec2::new(7.0, role::SECONDARY.line), Sense::hover());
    ui.painter().circle_filled(r.center(), 3.5, dot);
    ui.label(if strong { role::SECONDARY.semibold().with_color(pal::TEXT).text(word) } else { role::SECONDARY.text(word) });
}

/// The route card's last line: dropping the route for the game's own, and the route on Spansh's site. True when the
/// route is dropped.
fn route_footer(ui: &mut Ui, p: &PlannedRoute) -> bool {
    ui.add_space(space::S16 - ui.spacing().item_spacing.y);
    widgets::hairline(ui);
    ui.add_space(space::S12);
    let mut back = false;
    ui.horizontal(|ui| {
        back = widgets::ghost_button(ui, &format!("{} Back to the in-game route", icon::ARROW_U_UP_LEFT)).on_hover_text("Drops this route: the route plotted in the game's galaxy map shows here again.").clicked();
        if !p.web_url.is_empty() {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::link(ui, &format!("Open on Spansh {}", icon::ARROW_SQUARE_OUT)).on_hover_text(&p.web_url).clicked() {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(&p.web_url));
                }
            });
        }
    });
    back
}

/// "1 jump", "3 jumps".
fn count(n: u64, word: &str) -> String {
    if n == 1 { format!("1 {word}") } else { format!("{n} {word}s") }
}

/// A neutron route in a line ("12 waypoints · 40 jumps · 9 neutron boosts"), with the boost it was planned with when
/// that isn't the usual ×4.
pub(crate) fn neutron_summary(waypoints: usize, jumps: u32, neutrons: usize, boost: u8) -> String {
    let at = if boost == 4 { String::new() } else { format!(" at ×{boost}") };
    format!("{} · {} · {}{at}", count(waypoints as u64, "waypoint"), count(u64::from(jumps), "jump"), count(neutrons as u64, "neutron boost"))
}

/// Where the carrier is against you, then `rest`: with no location of yours known, no "You're in ." with nothing in it.
fn whereabouts(sys: &str, you: &str, here: bool, away: Option<f64>, rest: &str) -> String {
    let rest = rest.trim_start();
    let line = match (here && !you.is_empty(), away, you.is_empty()) {
        (true, _, _) => format!("You're in {sys} too."),
        (false, Some(d), false) => format!("{} ly from you (you're in {you}).", widgets::grouped(d, 1)),
        (false, Some(d), true) => format!("{} ly from you.", widgets::grouped(d, 1)),
        (false, None, false) => format!("You're in {you}."),
        (false, None, true) => String::new(),
    };
    [line.as_str(), rest].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(" ")
}

/// What a carrier's jumps are planned with: what Spansh's fleet carrier form asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct CarrierLoad {
    /// Space in use as carrier management shows it (services, cargo, reserved space, packs), with the cargo the
    /// journal saw move since: Spansh's "used capacity", which weighs on every jump.
    used: u32,
    /// Tritium in the tank. Tritium in the carrier's market is planned as none: the journal doesn't say how much of what
    /// went into the hold was then put in the tank, so its count would plan with tritium that may not be there.
    tank: u32,
}

/// The carrier's load for a route plan; `None` before carrier management reported its space (a carrier just bought, a
/// squadron carrier never opened): Spansh then works out the tritium an empty carrier needs.
fn carrier_load(c: &nexus_model::carrier::Carrier, capacity: u32) -> Option<CarrierLoad> {
    let at = c.space_at?;
    let since: i64 = c.hold_moves.iter().filter(|m| m.ts > at).map(|m| m.delta).sum();
    let used = (c.space.total_capacity - c.space.free_space + since).clamp(0, i64::from(capacity)) as u32;
    Some(CarrierLoad { used, tank: c.fuel.clamp(0, 1000) as u32 })
}

type PlanFuture = std::pin::Pin<Box<dyn std::future::Future<Output = Result<PlannedRoute, String>> + Send>>;

/// `carrier` is the carrier the fleet carrier planner plans for, if the commander has one.
fn make_request(gs: &GameState, st: &NavUi, carrier: Option<CarrierKind>, spansh: &Spansh) -> Option<PlanFuture> {
    let sp = spansh.clone();
    let (from, to, start) = match st.planner {
        Planner::Carrier => (&st.carrier_from, &st.carrier_to, carrier.and_then(|k| gs.carrier_of(k).system.clone()).unwrap_or_else(|| gs.location.system.clone())),
        _ => (&st.from, &st.to, gs.location.system.clone()),
    };
    let from = match from.trim() {
        "" => start,
        f => f.to_string(),
    };
    let to = to.trim().to_string();
    if from.is_empty() || to.is_empty() {
        return None;
    }
    match st.planner {
        Planner::InGame => None,
        Planner::Neutron => {
            let boost = neutron_boost(st.overcharge);
            let range = st.range.clamp(*limits::RANGE_LY.start(), *limits::RANGE_LY.end());
            let req = NeutronRouteRequest::new(from, to, range).efficiency(st.efficiency).supercharge_multiplier(boost);
            let how = format!("Plotted at {} ly and {}% efficiency{}", widgets::grouped(range, 1), st.efficiency, if boost == 4 { String::new() } else { format!(", boosts ×{boost}") });
            Some(Box::pin(async move {
                let p = sp.neutron_route(&req).await.map_err(|e| e.to_string())?;
                let wps: Vec<Waypoint> = p.route.waypoints().iter().map(from_spansh).collect();
                let summary = neutron_summary(wps.len(), p.route.total_jumps(), p.route.neutron_count(), boost);
                Ok(PlannedRoute::new("Neutron", summary, p.web_url, wps).planned_as(how))
            }))
        }
        Planner::Exact => {
            let json = gs.fleet.current().and_then(|s| s.loadout_json.clone())?;
            let cargo = gs.inventory.cargo.total().max(0) as u32;
            let o = st.exact;
            let ship = gs.fleet.current().map(|s| s.display_name()).unwrap_or_else(|| "your ship".into());
            let how = format!("Plotted for {ship} with {} t of cargo, {} routing", cargo, algorithm_label(o.algorithm).to_lowercase());
            Some(Box::pin(async move {
                let profile = ShipProfile::from_loadout_json(&json).map_err(|e| format!("Ship profile: {e:?}"))?;
                let req = GalaxyRouteRequest::new(from.as_str(), to.as_str(), &profile)
                    .cargo(cargo)
                    .algorithm(o.algorithm)
                    .use_supercharge(o.use_supercharge)
                    .use_injections(o.use_injections, false)
                    .exclude_secondary(o.exclude_secondary)
                    .refuel_every_scoopable(o.refuel_every_scoopable)
                    .already_supercharged(o.already_supercharged)
                    .reserve(o.reserve);
                let p = sp.galaxy_route(&req).await.map_err(|e| e.to_string())?;
                let wps: Vec<Waypoint> = p.route.waypoints().iter().map(from_spansh).collect();
                let summary = format!(
                    "{} · {:.0} ly · {} · {} · {:.1} t fuel",
                    count(p.route.jump_count() as u64, "jump"),
                    p.route.distance(),
                    count(p.route.refuel_stops() as u64, "refuel"),
                    count(p.route.neutron_boosts() as u64, "neutron boost"),
                    p.route.fuel_used()
                );
                let fuel = p.route.fuel_used();
                Ok(PlannedRoute::new("Exact", summary, p.web_url, wps).planned_as(how).with_fuel(fuel))
            }))
        }
        Planner::Carrier => {
            // With the picked carrier's used space and tritium as carrier management last showed them; before it was
            // opened, or without a carrier, Spansh works out the tritium needed.
            let (req, how) = match carrier {
                Some(k) => {
                    let c = gs.carrier_of(k);
                    let req = if k == CarrierKind::Squadron { CarrierRouteRequest::squadron(from.as_str(), [to.as_str()]) } else { CarrierRouteRequest::new(from.as_str(), [to.as_str()]) };
                    let name = crate::pages::carrier::carrier_name(k, c);
                    match carrier_load(c, req.capacity) {
                        Some(l) => (req.capacity_used(l.used).fuel_loaded(l.tank, 0), format!("Plotted for {name} with {} t of its space used and {} t of tritium in the tank, none in its market", widgets::grouped(f64::from(l.used), 0), l.tank)),
                        None => (req, format!("Plotted for {name} as an empty carrier: Spansh worked out the tritium it needs")),
                    }
                }
                None => (CarrierRouteRequest::new(from.as_str(), [to.as_str()]), "Plotted for an empty fleet carrier".to_string()),
            };
            let kind = if carrier == Some(CarrierKind::Squadron) { "Squadron carrier" } else { "Carrier" };
            Some(Box::pin(async move {
                let p = sp.carrier_route(&req).await.map_err(|e| e.to_string())?;
                let wps: Vec<Waypoint> = p.route.waypoints().iter().map(from_spansh).collect();
                let summary = format!("{} · {:.0} ly · {} t tritium", count(p.route.jump_count() as u64, "carrier jump"), p.route.distance(), p.route.tritium_used());
                let tritium = f64::from(p.route.tritium_used());
                Ok(PlannedRoute::new(kind, summary, p.web_url, wps).planned_as(how).with_fuel(tritium))
            }))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_carrier_card_never_says_youre_in_nowhere() {
        assert_eq!(whereabouts("Orrere", "Leesti", false, None, " No jump scheduled."), "You're in Leesti. No jump scheduled.");
        assert_eq!(whereabouts("Orrere", "", false, None, " No jump scheduled."), "No jump scheduled.");
        assert_eq!(whereabouts("Orrere", "", false, None, ""), "");
        assert_eq!(whereabouts("Orrere", "Orrere", true, None, ""), "You're in Orrere too.");
        assert_eq!(whereabouts("Orrere", "Leesti", false, Some(12.0), ""), "12.0 ly from you (you're in Leesti).");
    }

    #[test]
    fn a_carrier_is_planned_with_the_space_it_uses_and_its_tritium() {
        use nexus_model::carrier::Carrier;
        // Carrier management never opened (a squadron carrier, a new journal folder): Spansh works the tritium out.
        let mut c = Carrier { fuel: 0, ..Carrier::default() };
        assert_eq!(carrier_load(&c, 25_000), None);
        // Services 6,500 t, cargo 2,000 t, packs 500 t: all of it weighs, not the cargo alone.
        c.space = nexus_journal::events::CarrierSpaceUsage { total_capacity: 25_000, crew: 6_500, cargo: 2_000, cargo_space_reserved: 0, ship_packs: 300, module_packs: 200, free_space: 16_000 };
        c.space_at = Some(Timestamp(100));
        c.fuel = 800;
        // Tritium sold to its market after carrier management was read weighs too; goods moved before it are in its total.
        c.on_market_trade("Tritium", Some("Tritium"), 50, Timestamp(50));
        c.on_market_trade("Tritium", Some("Tritium"), 120, Timestamp(200));
        assert_eq!(carrier_load(&c, 25_000), Some(CarrierLoad { used: 9_120, tank: 800 }));
        // What Spansh refuses is clamped: no more than the capacity, a tank of 1,000 t at most.
        c.space.free_space = -5_000;
        c.fuel = 1_200;
        assert_eq!(carrier_load(&c, 25_000).map(|l| (l.used, l.tank)), Some((25_000, 1_000)));
    }

    #[test]
    fn a_field_follows_until_something_else_is_typed() {
        let (mut field, mut last) = (String::new(), String::new());
        follow(&mut field, &mut last, "Leesti");
        assert_eq!(field, "Leesti", "filled in at first");
        follow(&mut field, &mut last, "Uszaa");
        assert_eq!(field, "Uszaa", "follows the jump");
        field = "Sol".into();
        follow(&mut field, &mut last, "Orrere");
        assert_eq!(field, "Sol", "typed: kept");
        field.clear();
        follow(&mut field, &mut last, "Orrere");
        assert_eq!(field, "", "emptied while typing: not filled in again under the cursor");
    }

    #[test]
    fn a_one_click_route_starts_where_you_are() {
        let mut st = NavUi::default();
        follow(&mut st.from, &mut st.auto_from, "Leesti");
        st.from = "Sol".into();
        st.route_ship_to("Orrere");
        assert_eq!((st.planner, st.from.as_str(), st.to.as_str(), st.autoplot), (Planner::Exact, "Leesti", "Orrere", Some(Planner::Exact)));
        follow(&mut st.carrier_from, &mut st.auto_carrier_from, "Orrere");
        st.route_carrier_to("Kruger 60");
        assert_eq!((st.planner, st.carrier_from.as_str(), st.carrier_to.as_str(), st.autoplot), (Planner::Carrier, "Orrere", "Kruger 60", Some(Planner::Carrier)));
        assert_eq!(st.to, "Orrere", "the ship's destination is its own");
        assert!(st.reveal, "the form comes into view: the administration list's buttons are under it");
        // The Fleet carrier page's "Nearest carrier administration": the carrier planner, scrolled down to the list.
        st.pick(Planner::Exact);
        st.show_admin();
        assert_eq!((st.planner, st.to_admin), (Planner::Carrier, Some(false)));
        // Waiting for a plot still running, then another planner is picked: the one-click route is dropped.
        st.pick(Planner::Neutron);
        assert_eq!(st.autoplot, None);
        st.pick(Planner::Neutron);
        assert_eq!(st.planner, Planner::Neutron);
    }

    #[test]
    fn a_scroll_to_the_administration_list_is_dropped_by_any_route_or_planner() {
        // "Nearest carrier administration", then before the list is in: Route my ship here, another planner, a route
        // plotted from another page (app.rs picks the planner), or the carrier's own route.
        let asks: [fn(&mut NavUi); 5] = [
            |st| st.route_ship_to("Orrere"),
            |st| st.pick(Planner::Neutron),
            |st| st.pick(Planner::InGame),
            |st| st.pick(Planner::Carrier),
            |st| st.route_carrier_to("Kruger 60"),
        ];
        for (i, ask) in asks.iter().enumerate() {
            let mut st = NavUi::default();
            st.show_admin();
            ask(&mut st);
            assert_eq!(st.to_admin, None, "ask {i}: opening the fleet carrier planner later shows its form, not the list");
        }
    }

    #[test]
    fn the_administration_list_scrolls_into_view_once_it_shows() {
        let key = (Near::Me, "Leesti".to_string());
        let list = |k: &(Near, String)| Ok(AdminList { key: k.clone(), stations: Vec::new(), total: Some(0), offline: None });
        // While the search runs, nothing: the page stays where the commander scrolls it.
        assert!(!admin_shown(true, None, &key));
        assert!(!admin_shown(true, Some(&list(&key)), &key));
        // A list held from another place waits for this one.
        assert!(!admin_shown(false, Some(&list(&(Near::Me, "Sol".into()))), &key));
        // The list for this place, or an error: now (and at once when it's already in).
        assert!(admin_shown(false, Some(&list(&key)), &key));
        assert!(admin_shown(false, Some(&Err("offline".into())), &key));
        // No system to measure from: no search starts, so the card is all there is, even with an older list held.
        let none = (Near::Me, String::new());
        assert!(admin_shown(false, Some(&list(&(Near::Me, "Sol".into()))), &none));
        assert!(admin_shown(true, None, &none));
    }

    #[test]
    fn a_search_that_never_answers_holds_no_scroll() {
        // A search task that ends without sending: the slot lets it go with no list, so the scroll never comes (the
        // page is never pinned), and the next pick drops the request.
        let mut slot: Slot<Result<AdminList, String>> = Slot::default();
        slot.run(&egui::Context::default(), || -> Result<AdminList, String> { std::panic::resume_unwind(Box::new("dropped")) });
        for _ in 0..500 {
            slot.tick();
            if !slot.busy() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(!slot.busy() && slot.last.is_none());
        assert!(!admin_shown(slot.busy(), slot.last.as_ref(), &(Near::Me, "Leesti".into())));
        let mut st = NavUi::default();
        st.show_admin();
        st.pick(Planner::Exact);
        assert_eq!(st.to_admin, None);
    }

    #[test]
    fn counts_read_as_words() {
        assert_eq!((count(1, "jump"), count(0, "refuel"), count(12, "neutron boost")), ("1 jump".into(), "0 refuels".into(), "12 neutron boosts".into()));
    }

    fn ship_with_fsd(item: &str) -> nexus_model::fleet::Ship {
        let mut ship = nexus_model::fleet::Ship::new(1, "explorer_nx");
        ship.modules.push(nexus_model::fleet::ShipModule { slot: "FrameShiftDrive".into(), item: item.into(), ..Default::default() });
        ship
    }

    #[test]
    fn the_neutron_boost_is_the_drives() {
        // The journal writes module symbols in mixed case.
        let mk2 = ship_with_fsd("Int_Hyperdrive_Overcharge_Size8_Class5_OverchargeBooster_MkII");
        let sco = ship_with_fsd("int_hyperdrive_overcharge_size8_class5");
        assert!(overcharges(Some(&mk2)), "the FSD Mk II");
        assert!(!overcharges(Some(&sco)), "an SCO drive that isn't the Mk II");
        assert!(!overcharges(Some(&nexus_model::fleet::Ship::new(2, "anaconda"))), "modules not listed yet");
        assert!(!overcharges(None));
        assert_eq!((neutron_boost(false), neutron_boost(true)), (4, 6));
        assert_eq!(neutron_summary(12, 40, 9, 4), "12 waypoints · 40 jumps · 9 neutron boosts");
        assert_eq!(neutron_summary(2, 1, 1, 6), "2 waypoints · 1 jump · 1 neutron boost at ×6");
    }

    #[test]
    fn the_neutron_boost_follows_the_ship_until_set_by_hand() {
        let (mut on, mut last) = (false, false);
        follow_switch(&mut on, &mut last, true);
        assert!(on, "flying the FSD Mk II: switched on");
        on = false;
        follow_switch(&mut on, &mut last, true);
        assert!(!on, "switched off by hand: kept");
        follow_switch(&mut on, &mut last, false);
        assert!(!on, "another ship without it");
        follow_switch(&mut on, &mut last, true);
        assert!(on, "back in the Mk II ship: follows again");
        follow_switch(&mut on, &mut last, false);
        follow_switch(&mut on, &mut last, false);
        assert!(!on, "and off with a ship that hasn't got it");
    }

    fn stop(system: &str, x: Option<f64>, jumps: u32) -> Waypoint {
        Waypoint { system: system.into(), pos: x.map(|x| [x, 0.0, 0.0]), star_class: None, jumps, neutron: false, refuel: false, scoopable: None, value: None, note: String::new() }
    }

    #[test]
    fn stops_sit_along_the_route_by_distance_or_evenly() {
        let route = [stop("A", Some(0.0), 0), stop("B", Some(30.0), 1), stop("C", Some(100.0), 2)];
        let known = legs(&route);
        assert_eq!(known, vec![None, Some(30.0), Some(70.0)]);
        let (at, by_distance) = places(&known);
        assert!(by_distance);
        assert_eq!(at, vec![0.0, 0.3, 1.0]);
        // A stop with no position: neither leg beside it is known, and the stops are spread evenly.
        let route = [stop("A", Some(0.0), 0), stop("B", None, 1), stop("C", Some(100.0), 2), stop("D", Some(110.0), 1)];
        let gaps = legs(&route);
        assert_eq!(gaps, vec![None, None, None, Some(10.0)]);
        let (at, by_distance) = places(&gaps);
        assert!(!by_distance);
        assert_eq!(at.len(), 4);
        assert!((at[1] - 1.0 / 3.0).abs() < 1e-6 && at[3] == 1.0);
        // One stop, or none.
        assert_eq!(places(&[None]), (vec![0.0], false));
        assert_eq!(places(&[]), (vec![], false));
    }

    #[test]
    fn each_stop_says_where_it_is_against_you() {
        use Status::*;
        // Plotted from here: the start is where you are, the first waypoint next.
        assert_eq!(statuses(4, 1, true), vec![Here, Next, Ahead, Ahead]);
        // Two waypoints reached and moved on (between waypoints on a neutron route): nothing says "here".
        assert_eq!(statuses(4, 2, false), vec![Done, Done, Next, Ahead]);
        // Not started: the start is next.
        assert_eq!(statuses(3, 0, false), vec![Next, Ahead, Ahead]);
        // Arrived.
        assert_eq!(statuses(3, 3, true), vec![Done, Done, Here]);
    }

    #[test]
    fn the_marker_sits_where_you_are_even_between_waypoints() {
        let route = [stop("A", Some(0.0), 0), stop("B", Some(100.0), 3), stop("C", Some(200.0), 3)];
        let (at, _) = places(&legs(&route));
        // At B.
        assert_eq!(marker(&route, &at, 2, true, Some([100.0, 0.0, 0.0])), Some(0.5));
        // Two jumps on from B towards C: three quarters of the way.
        let m = marker(&route, &at, 2, false, Some([150.0, 20.0, 0.0])).unwrap_or_default();
        assert!((m - 0.75).abs() < 1e-6, "{m}");
        // Off to the side behind B, or past C: held to the leg.
        assert_eq!(marker(&route, &at, 2, false, Some([50.0, 0.0, 0.0])), Some(0.5));
        assert_eq!(marker(&route, &at, 2, false, Some([400.0, 0.0, 0.0])), Some(1.0));
        // Where you are isn't known (a carrier in a system you've never visited): at the last stop reached.
        assert_eq!(marker(&route, &at, 2, false, None), Some(0.5));
        // Not started: no marker.
        assert_eq!(marker(&route, &at, 0, false, Some([0.0, 0.0, 0.0])), None);
    }

    #[test]
    fn a_tour_numbers_its_stops_from_one_and_a_plotted_route_from_its_start() {
        let mut shown = Shown {
            stops: vec![stop("A", Some(0.0), 2), stop("B", Some(10.0), 1)],
            starts_here: false,
            legs: vec![None, Some(10.0)],
            at: vec![0.0, 1.0],
            by_distance: true,
            status: statuses(2, 1, false),
            marker: Some(0.0),
            carrier: false,
            in_game: false,
        };
        assert_eq!((shown.number(0), shown.number(1)), (1, 2));
        // Every stop of a tour is a destination: its jumps count from where it was planned.
        assert_eq!(shown.jumps(), (3, 2));
        shown.starts_here = true;
        shown.stops[0].jumps = 0;
        assert_eq!((shown.number(0), shown.number(1)), (0, 1));
        assert_eq!(shown.jumps(), (1, 0));
    }

    #[test]
    fn the_form_keeps_from_and_to_on_one_line_while_they_have_room() {
        // 1,246 points inside the card (a 1,600-point window): the neutron planner's controls take 650.
        let (one_line, field) = form_fit(1246.0, 590.0, 4);
        assert!(one_line);
        assert!((field - (1246.0 - 18.0 - 590.0 - 72.0) / 2.0).abs() < 1e-3);
        // 646 inside (a 1,000-point window): From and To on a line of their own.
        let (one_line, field) = form_fit(646.0, 590.0, 4);
        assert!(!one_line);
        assert!((field - (646.0 - 18.0 - 24.0) / 2.0).abs() < 1e-3);
    }

    #[test]
    fn a_narrow_table_keeps_what_matters() {
        let mut n = stop("N", Some(10.0), 3);
        n.neutron = true;
        let route = [stop("A", Some(0.0), 0), n, stop("B", Some(20.0), 2)];
        assert_eq!(columns(&route, "Neutron", true, true), vec![Col::Number, Col::Name, Col::Neutron, Col::Jumps, Col::Distance, Col::Remaining, Col::Status]);
        assert_eq!(columns(&route, "Neutron", true, false), vec![Col::Number, Col::Name, Col::Jumps, Col::Distance, Col::Status]);
        // A tour: its notes, its value folded into them when narrow; no remaining distance without every position.
        let mut t = stop("T", None, 1);
        t.note = "A 1 (Ammonia world)".into();
        t.value = Some(1_000_000);
        assert_eq!(columns(&[t.clone()], "Road to riches", false, true), vec![Col::Number, Col::Name, Col::Notes, Col::Value, Col::Distance, Col::Status]);
        assert_eq!(columns(&[t], "Road to riches", false, false), vec![Col::Number, Col::Name, Col::Notes, Col::Distance, Col::Status]);
    }
}
