//! Community goals: every goal the commander signed up to as one road with four stops (out there, aboard, handed in,
//! yours), the stop where something waits in orange with its one action; under it where the next load comes from and
//! the pit wall (what the journal and the market database say could cost it). Nothing joined, it shows what the
//! commander carries and the rewards not collected. Built on `nexus_model::community_goals`; the figures it can't know
//! (band thresholds, goals not joined) it says it can't (docs/research/community-goals.md).

use crate::jobs::Slot;
use crate::pages::market::Pin;
use crate::theme::{pal, role, space, Role};
use crate::widgets::{self, NameCell, Stop, Tone};
use egui::{Label, Ui};
use egui_extras::Column;
use egui_phosphor::regular as icon;
use nexus_data::names::group_digits;
use nexus_galaxy::{CommodityHit, CommodityQuery, GalaxyDb, PricePoint, Sort, TradeMode};
use nexus_journal::Timestamp;
use nexus_model::community_goals::{aboard, sample, Asks, Goal, Stage};
use nexus_model::{Alerts, GameState, Model};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// A paragraph in a stop: 13 pt `DIM` on lines of 18.
const PARA: Role = role::SECONDARY;
const ROW_H: f32 = 40.0;
const NAME_ROW_H: f32 = 58.0;
/// Kills listed under the road; the rest are counted under them.
const KILL_ROWS: usize = 6;
/// Laps the pit wall times the round trip over.
const LAPS: usize = 6;
/// A goal that ended this long ago with its reward waiting still leads the page; older ones wait in "Yours".
const RECENT_END_SECS: i64 = 7 * 86_400;

/// The page's choices, kept in settings.json.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CgPrefs {
    /// The commodity a goal asks for, as the commander confirmed the page's guess (goal id → symbol), until a reading
    /// says.
    pub asks: BTreeMap<u64, String>,
    /// Guesses the commander turned down (goal id → symbol).
    pub not: BTreeMap<u64, String>,
    /// The goals each commander said they have the reward of ("I have it"), by FID (or by name where the journals give
    /// none): the game pays some rewards by itself and writes no line for them. The model is rebuilt from the journals
    /// at every start and starts with these, so the goals stay done.
    pub received: BTreeMap<String, BTreeSet<u64>>,
}

/// What the page asks of the app.
pub enum CgAction {
    /// Plot a route for the ship to this system (Navigation).
    RouteTo(String),
    /// Pin this market (Market's pins; the overlay shows a pinned stop).
    Pin(Pin),
    /// The commander has this goal's reward ("I have it"): done for the commander shown, kept in settings.json.
    Received(u64),
}

const I_HAVE_IT_TIP: &str = "The game pays some goals' rewards by itself and writes no line in the journal. If the credits arrived, this takes the goal off the page.";

/// "I have it": a quiet button for a goal with no reward line.
fn i_have_it(ui: &mut Ui, g: &Goal, quiet: bool, act: &mut Option<CgAction>) {
    let text = format!("{} I have it", icon::CHECK);
    let r = if quiet { widgets::ghost_button(ui, &text) } else { widgets::button(ui, &text) };
    if r.on_hover_text(I_HAVE_IT_TIP).clicked() {
        *act = Some(CgAction::Received(g.id));
    }
}

/// Ended two weeks ago or more: with no reward line, more likely paid or lapsed than waiting. Its route button is no
/// longer the page's main action, and no alert speaks of it.
fn long_ended(g: &Goal, now: Timestamp) -> bool {
    g.long_ended(now)
}

/// What the market database says about one goal.
#[derive(Default)]
struct Look {
    /// The goal's station: its market id and position.
    market: Option<(u64, Option<[f64; 3]>)>,
    /// The commodity its market pays most over the galactic average: (symbol, name, price, average).
    guess: Option<(String, String, i64, i64)>,
    /// Sellers of the goal's commodity within a jump of the goal, nearest first.
    sellers: Vec<CommodityHit>,
    /// The goal's price for its commodity over time.
    prices: Vec<PricePoint>,
    /// The goal station's own row for its commodity: (price, updated).
    goal_price: Option<(i64, i64)>,
    /// The best buyer near the commander for what is left over after the end.
    buyer: Option<CommodityHit>,
}

#[derive(Default)]
pub struct CgUi {
    /// A screenshot's sample state: its model and the "now" it was made for.
    sample: Option<(Model, Timestamp)>,
    lk: LookSlot,
    /// Goals the ending alert was raised for, and when the clock was last looked at.
    ending_said: std::collections::BTreeSet<u64>,
    ending_checked: Option<std::time::Instant>,
}

/// The market database's look at the goal shown.
#[derive(Default)]
struct LookSlot {
    look: Slot<Result<Look, String>>,
    /// What the last look was for: (goal, commodity, ended).
    look_for: Option<(u64, String, bool)>,
}

impl CgUi {
    /// A screenshot run with `-Tab trade` (any of `sample::STATES`) shows that sample state.
    pub fn new(tab: Option<&str>, shot: bool) -> Self {
        let sample = tab.filter(|t| shot && sample::STATES.contains(t)).map(|t| sample_model(t, Timestamp::now()));
        CgUi { sample, ..Default::default() }
    }

    /// Another commander's pages are shown (the commander switcher): the market's look was taken from where the one
    /// before is (the best buyer near them), so it's taken again. The ending alerts stay the game's.
    pub fn forget_commander(&mut self) {
        self.lk = LookSlot::default();
    }

    /// The ending alerts due now (see [`ending_alerts`]), looked for every 15 seconds: the commander in the game's,
    /// whoever's pages are shown.
    pub fn ending(&mut self, model: &Model, prefs: &CgPrefs) -> Vec<nexus_model::Alert> {
        if self.ending_checked.is_some_and(|t| t.elapsed().as_secs() < 15) {
            return Vec::new();
        }
        self.ending_checked = Some(std::time::Instant::now());
        model.active().map(|gs| ending_alerts(gs, prefs, Timestamp::now(), &mut self.ending_said)).unwrap_or_default()
    }
}

/// A sample state's model, from its journal.
pub fn sample_model(name: &str, now: Timestamp) -> (Model, Timestamp) {
    // The sample commander's "I have it", as settings.json would give it.
    let mut m = Model::default().with_cg_received([("F9".to_string(), sample::received(name))].into());
    let mut alerts = Alerts::disabled();
    for line in sample::journal(name, now) {
        let Some((ts, event)) = nexus_journal::raw::scan_line(&line) else { continue };
        if let Ok(ev) = nexus_journal::Event::parse(event, &line) {
            m.apply(&nexus_journal::EventCtx { ts, name: event, line: &line, live: false }, &ev, &mut alerts);
        }
    }
    (m, now)
}

/// The page: true in `.0` when `prefs` changed.
pub fn show(ui: &mut Ui, real: &GameState, db: Option<&GalaxyDb>, st: &mut CgUi, prefs: &mut CgPrefs, pins: &[Pin]) -> (bool, Option<CgAction>) {
    let CgUi { sample: sampled, lk, .. } = st;
    lk.look.tick();
    let before = prefs.clone();
    let (gs, now) = match &*sampled {
        Some((m, now)) => match m.active() {
            Some(gs) => (gs, *now),
            None => (real, Timestamp::now()),
        },
        None => (real, Timestamp::now()),
    };
    let sample = sampled.is_some();
    let cg = &gs.community_goals;
    let running = cg.running(now);
    let waiting = cg.waiting(now);
    let mut act = None;
    let lead = match running.as_slice() {
        [] => waiting.first().copied().filter(|g| g.expiry.is_some_and(|e| now.secs_since(e) <= RECENT_END_SECS)),
        [one] => Some(*one),
        _ => None,
    };
    if running.len() > 1 {
        several(ui, gs, &running, now, &mut act);
    } else if let Some(g) = lead {
        let ctx = Ctx { gs, now, prefs, pins, sample };
        one_goal(ui, &ctx, g, &waiting, db, lk, &mut act);
    } else {
        none_joined(ui, gs, &waiting, now, &mut act);
    }
    // A sample's goals aren't the commander's: "I have it" there keeps nothing.
    if sample && matches!(act, Some(CgAction::Received(_))) {
        act = None;
    }
    (*prefs != before, act)
}

struct Ctx<'a> {
    gs: &'a GameState,
    now: Timestamp,
    prefs: &'a CgPrefs,
    pins: &'a [Pin],
    /// A screenshot's sample: the database isn't asked (its sample stations don't exist), the page says what it would show.
    sample: bool,
}

// ---------------------------------------------------------------------------------------------
// Words

fn tonnes(n: i64) -> String {
    format!("{} t", group_digits(n))
}

/// A goal's amount in its unit: "2,256 t", "38.5 M Cr".
fn amount(asks: Option<&Asks>, n: i64) -> String {
    match asks {
        Some(a) if !a.tonnes() => widgets::short_credits(n),
        _ => tonnes(n),
    }
}

/// "2 d 6 h", "3 h 40 min", "38 min".
fn left_words(secs: i64) -> String {
    let s = secs.max(0);
    let (d, h, m) = (s / 86_400, (s % 86_400) / 3600, (s % 3600) / 60);
    if d > 0 {
        format!("{d} d {h} h")
    } else if h > 0 {
        format!("{h} h {m} min")
    } else {
        format!("{} min", m.max(1))
    }
}

fn when(ts: Timestamp, now: Timestamp) -> String {
    let today = now.to_local_string("%Y-%m-%d") == ts.to_local_string("%Y-%m-%d");
    if today { ts.to_local_string("%H:%M") } else { ts.to_local_string("%a %-d %b %H:%M") }
}

fn age_words(secs: i64) -> String {
    match secs.max(0) {
        s if s < 90 => "just now".into(),
        s if s < 3600 => format!("{} min ago", s / 60),
        s if s < 86_400 => format!("{} h ago", s / 3600),
        s if s < 2 * 86_400 => "a day ago".into(),
        s => format!("{} days ago", s / 86_400),
    }
}

/// The goal's ask: what a reading confirmed or its only kind handed in, else the guess the commander confirmed.
fn asks_of(g: &Goal, prefs: &CgPrefs, look: Option<&Look>) -> (Option<Asks>, Certainty) {
    if let Some((a, sure)) = &g.asks {
        return (Some(a.clone()), if *sure { Certainty::Read } else { Certainty::HandedIn });
    }
    if let Some(sym) = prefs.asks.get(&g.id) {
        let name = look.and_then(|l| l.guess.as_ref()).filter(|(s, ..)| s == sym).map_or_else(|| nexus_data::names::humanize_symbol(sym), |(_, n, ..)| n.clone());
        return (Some(Asks::Commodity { symbol: sym.clone(), name }), Certainty::Confirmed);
    }
    match look.and_then(|l| l.guess.as_ref()).filter(|(s, ..)| prefs.not.get(&g.id) != Some(s)) {
        Some((s, n, ..)) => (Some(Asks::Commodity { symbol: s.clone(), name: n.clone() }), Certainty::Guess),
        None => (None, Certainty::Guess),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Certainty {
    /// A reading after a hand-in grew by what was handed in.
    Read,
    /// The one kind handed in at its station so far.
    HandedIn,
    /// The commander said yes to the page's guess.
    Confirmed,
    /// The page's guess from the station's prices.
    Guess,
}

fn asks_icon(a: Option<&Asks>) -> &'static str {
    match a {
        Some(Asks::Commodity { .. }) => icon::PACKAGE,
        Some(Asks::Bounties) => icon::CROSSHAIR,
        Some(Asks::CombatBonds) => icon::SWORD,
        Some(Asks::ExplorationData) => icon::PLANET,
        None => icon::FLAG,
    }
}

fn band_tier(ui: &mut Ui, g: &Goal) {
    let Some(r) = g.last() else { return };
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = space::S8;
        if let Some(b) = r.band_words() {
            widgets::badge(ui, &b, pal::TEXT);
        }
        match (r.tier, r.tiers) {
            (Some(t), Some(n)) => {
                widgets::badge(ui, &format!("Tier {t} of {n}"), pal::TEXT);
            }
            (None, Some(n)) => {
                widgets::badge(ui, &format!("No tier yet of {n}"), pal::TEXT);
            }
            _ => {}
        }
    });
}

fn para(ui: &mut Ui, text: impl Into<String>) {
    ui.add(Label::new(PARA.paragraph(text)).wrap());
}

/// A paragraph with parts in `TEXT` SemiBold: `(text, strong)` pieces.
fn rich(ui: &mut Ui, parts: &[(&str, bool)]) {
    let mut job = egui::text::LayoutJob::default();
    for (t, strong) in parts {
        let r = if *strong { PARA.semibold().with_color(pal::TEXT) } else { PARA };
        job.append(t, 0.0, egui::TextFormat { line_height: Some(r.line), ..r.format() });
    }
    ui.add(Label::new(job).wrap());
}

fn big(ui: &mut Ui, value: &str) {
    widgets::hero(ui, value, "", None);
}

fn route_button(ui: &mut Ui, to: &str, system: &str, primary: bool, act: &mut Option<CgAction>) {
    let text = format!("{} Route to {to}", icon::PATH);
    let r = if primary { widgets::primary_button(ui, &text) } else { widgets::button(ui, &text) };
    if r.on_hover_text(format!("Plots a route for your ship to {system} on the Navigation page")).clicked() {
        *act = Some(CgAction::RouteTo(system.to_string()));
    }
}

/// How far a system is from the commander, from the journal's positions: "11.8 ly".
fn ly_from_here(gs: &GameState, system: &str) -> Option<f64> {
    if system.eq_ignore_ascii_case(&gs.location.system) {
        return Some(0.0);
    }
    let here = gs.location.star_pos?;
    let there = gs.history.visited.values().find(|v| v.name.eq_ignore_ascii_case(system)).and_then(|v| v.pos)?;
    Some(nexus_model::location::distance(here, there))
}

/// Goals running out within the hour while what they count is still aboard: an alert each, once a goal (`said` keeps
/// which). The app calls it in live runs only, every few seconds; the clock moves the goal, not a journal line.
pub fn ending_alerts(gs: &GameState, prefs: &CgPrefs, now: Timestamp, said: &mut std::collections::BTreeSet<u64>) -> Vec<nexus_model::Alert> {
    let mut out = Vec::new();
    for g in gs.community_goals.running(now) {
        let Some(left) = g.secs_left(now) else { continue };
        if said.contains(&g.id) || !(1..=3600).contains(&left) {
            continue;
        }
        let (asks, _) = asks_of(g, prefs, None);
        let held = aboard_of(gs, asks.as_ref());
        if held <= 0 {
            continue;
        }
        said.insert(g.id);
        out.push(ending_alert(gs, g, asks.as_ref(), held, now));
    }
    out
}

fn ending_alert(gs: &GameState, g: &Goal, asks: Option<&Asks>, held: i64, now: Timestamp) -> nexus_model::Alert {
    let station = if g.station.is_empty() { g.system.clone() } else { g.station.clone() };
    let mins = (g.secs_left(now).unwrap_or(0) / 60).max(1);
    let what = amount(asks, held);
    let ly = ly_from_here(gs, &g.system);
    let away = ly.map(|ly| jumps_words(Some(ly)));
    let said_away = ly.map(|ly| if ly < 0.05 { "in this system".to_string() } else { format!("{ly:.0} light years away") });
    let detail = format!("{what} aboard · hand in at {station}{}", away.as_ref().map(|a| format!(", {a}")).unwrap_or_default());
    let carry = match asks {
        Some(Asks::Commodity { .. }) => format!("{} tonnes aboard", group_digits(held)),
        Some(Asks::Bounties | Asks::CombatBonds) => "your vouchers aboard".to_string(),
        Some(Asks::ExplorationData) => "your exploration data aboard".to_string(),
        None => "it aboard".to_string(),
    };
    let in_words = if mins == 1 { "a minute".to_string() } else { format!("{mins} minutes") };
    let speech = format!("The community goal ends in {in_words}, with {carry}. Hand in at {station}{}.", said_away.map(|a| format!(", {a}")).unwrap_or_default());
    nexus_model::Alert::new(now, nexus_model::AlertKind::Missions, nexus_model::Priority::High, format!("Goal ends in {mins} min"))
        .about(nexus_model::Topic::CgEnding)
        .detail(detail)
        .speak(speech)
}
fn jump_range(gs: &GameState) -> f64 {
    gs.fleet.current().map(|s| s.max_jump_range).filter(|r| *r > 1.0).unwrap_or(15.0)
}

fn hold(gs: &GameState) -> i64 {
    gs.fleet.current().map(|s| i64::from(s.cargo_capacity)).unwrap_or(0)
}

// ---------------------------------------------------------------------------------------------
// One goal

fn one_goal(ui: &mut Ui, ctx: &Ctx, g: &Goal, waiting: &[&Goal], db: Option<&GalaxyDb>, st: &mut LookSlot, act: &mut Option<CgAction>) {
    let gs = ctx.gs;
    let now = ctx.now;
    let ended = g.ended(now);
    // The database's look at this goal, asked again when the goal or its ask changes.
    let look = match &st.look.last {
        Some(Ok(l)) if st.look_for.as_ref().is_some_and(|(id, ..)| *id == g.id) => Some(l),
        _ => None,
    };
    let (asks, certainty) = asks_of(g, ctx.prefs, look);
    let symbol = match &asks {
        Some(Asks::Commodity { symbol, .. }) => symbol.clone(),
        _ => String::new(),
    };
    if ctx.sample && st.look_for.as_ref().map(|k| k.0) != Some(g.id) {
        st.look.last = Some(Ok(sample_look(now)));
        st.look_for = Some((g.id, symbol.clone(), ended));
    }
    if !ctx.sample && let Some(db) = db {
        let key = (g.id, symbol.clone(), ended);
        if st.look_for.as_ref() != Some(&key) && !st.look.busy() {
            st.look_for = Some(key);
            let db = db.clone();
            let (station, system, sym) = (g.station.clone(), g.system.clone(), symbol.clone());
            let (range, pad, here, left) = (jump_range(gs), crate::finder::ship_pad(gs), gs.location.star_pos, if ended { aboard_of(gs, asks.as_ref()) } else { 0 });
            st.look.run(ui.ctx(), move || look_up(&db, &station, &system, &sym, range, pad, here, left));
        }
    }
    let look = match &st.look.last {
        Some(Ok(l)) if st.look_for.as_ref().is_some_and(|(id, ..)| *id == g.id) => Some(l),
        _ => None,
    };
    let held = asks.as_ref().map_or(0, |a| aboard_of(gs, Some(a)));
    let docked_at_goal = gs.location.docked && gs.location.station.as_ref().is_some_and(|s| s.name.eq_ignore_ascii_case(&g.station));
    let last_hours = g.secs_left(now).is_some_and(|s| s < 3 * 3600);

    widgets::card(ui, "", |ui| {
        goal_line(ui, g, asks.as_ref(), now, ctx.sample);
        ui.add_space(space::S16);
        // Where something waits: a reward, then what's aboard, then (just joined, nothing aboard) out there.
        let wait = if g.stage(now) == Stage::Waiting {
            3
        } else if held > 0 && !ended {
            1
        } else if !ended && held == 0 && g.contributed() == 0 && asks.as_ref().is_some_and(Asks::tonnes) {
            0
        } else {
            usize::MAX
        };
        let stops = [
            Stop { title: "Out there", caption: if ended { "closed" } else if asks.as_ref().is_some_and(Asks::tonnes) { "to fetch" } else { "to hunt" }, waiting: wait == 0, holds: !ended },
            Stop { title: "Aboard", caption: if ended { "left over" } else { "not counted yet" }, waiting: wait == 1, holds: held > 0 },
            Stop { title: "Handed in", caption: if ended { "final" } else { "counted" }, waiting: false, holds: g.contributed() > 0 },
            Stop { title: "Yours", caption: if g.stage(now) == Stage::Waiting { "no reward line yet" } else { "paid when it ends" }, waiting: wait == 3, holds: g.last().and_then(|r| r.bonus).is_some() },
        ];
        widgets::road(ui, &stops, 240.0, |ui, i| match i {
            0 => out_there(ui, ctx, g, asks.as_ref(), certainty, look, wait == 0, last_hours, act),
            1 => aboard_stop(ui, ctx, g, asks.as_ref(), held, look, docked_at_goal, wait == 1, act),
            2 => handed_in(ui, ctx, g, asks.as_ref(), held),
            _ => yours(ui, ctx, g, wait == 3, act),
        });
    });
    widgets::page_gap(ui);
    widgets::cards_weighted(ui, &[2.0, 1.0], &[680.0, 300.0], |c| {
        c.add(|ui| {
            if g.stage(now) == Stage::Waiting || ended {
                readings_panel(ui, g, asks.as_ref(), now);
            } else if matches!(asks, Some(Asks::Bounties | Asks::CombatBonds)) {
                kills_panel(ui, gs, now);
            } else if asks.as_ref().is_some_and(Asks::tonnes) {
                sellers_panel(ui, ctx, g, asks.as_ref(), look, db.is_some(), act);
            } else {
                unknown_panel(ui, g);
            }
        });
        c.add(|ui| pit_wall(ui, ctx, g, asks.as_ref(), held, look, waiting, last_hours, act));
    });
}

fn aboard_of(gs: &GameState, asks: Option<&Asks>) -> i64 {
    let Some(a) = asks else { return 0 };
    aboard(a, |s| gs.inventory.cargo.count(s), &gs.community_goals.vouchers, gs.exploration.unsold_value())
}

/// The goal's line: what kind of work, its title, its station and system (each with a copy button), and when it ends.
fn goal_line(ui: &mut Ui, g: &Goal, asks: Option<&Asks>, now: Timestamp, sample: bool) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = space::S8;
        ui.label(role::BODY.with_color(pal::DIM).text(asks_icon(asks)));
        let just = g.joined.filter(|j| now.secs_since(*j) < 3600 && g.contributed() == 0);
        match (just, asks) {
            (Some(j), _) => ui.label(role::BODY.with_color(pal::DIM).text(format!("Signed up {}", age_words(now.secs_since(j))))),
            (None, Some(a)) => ui.label(role::BODY.with_color(pal::DIM).text(a.kind())),
            (None, None) => ui.label(role::BODY.with_color(pal::DIM).text("Community goal")),
        };
        ui.label(role::BODY.with_color(pal::FAINT).text("·"));
        ui.label(role::BODY.semibold().text(&g.title));
        if !g.station.is_empty() {
            ui.label(role::BODY.with_color(pal::FAINT).text("·"));
            ui.label(role::BODY.with_color(pal::DIM).text(&g.station));
            widgets::copy_icon(ui, &g.station);
        }
        if !g.system.is_empty() {
            ui.label(role::BODY.with_color(pal::DIM).text("in"));
            ui.label(role::BODY.with_color(pal::DIM).text(&g.system));
            widgets::copy_icon(ui, &g.system);
        }
        ui.label(role::BODY.with_color(pal::FAINT).text("·"));
        match (g.expiry, g.ended(now)) {
            (Some(e), true) => {
                widgets::badge(ui, &format!("{} ended {}", icon::CHECK, when(e, now)), pal::GOOD);
            }
            (Some(e), false) => {
                let left = e.secs_since(now);
                if left < 3 * 3600 {
                    widgets::badge(ui, &format!("{} ends in {}, at {}", icon::CLOCK, left_words(left), e.to_local_string("%H:%M")), pal::WARN);
                } else {
                    rich(ui, &[("ends in ", false), (&left_words(left), true), (&format!(" ({})", when(e, now)), false)]);
                }
            }
            (None, _) => {
                ui.label(role::BODY.with_color(pal::DIM).text("end not known yet"));
            }
        }
        if sample {
            widgets::badge(ui, "Sample data", pal::WARN);
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn out_there(ui: &mut Ui, ctx: &Ctx, g: &Goal, asks: Option<&Asks>, certainty: Certainty, look: Option<&Look>, waiting: bool, last_hours: bool, act: &mut Option<CgAction>) {
    let now = ctx.now;
    if g.ended(now) {
        big(ui, "Closed");
        if let Some(r) = g.last() {
            let tier = match (r.tier, r.tiers) {
                (Some(t), Some(n)) => format!("Tier {t} of {n}"),
                _ => "no tier".into(),
            };
            para(ui, format!("The goal ended at {tier} with {} from {} commanders.", amount(asks, r.total), group_digits(r.contributors)));
        }
        return;
    }
    match asks {
        Some(a @ Asks::Commodity { name, .. }) if certainty == Certainty::Guess => {
            ui.add(Label::new(role::HEADING.text(format!("{name}?"))).wrap());
            let why = look.and_then(|l| l.guess.as_ref()).map(|(_, n, p, m)| format!("{} pays {} for {n}, {:.1} times the galactic average: very likely this.", g.station, widgets::credits(*p).replace(" Cr", " Cr/t"), *p as f64 / (*m).max(1) as f64)).unwrap_or_default();
            para(ui, format!("The journal doesn't say what a goal asks for. {why}"));
            ui.add_space(space::S8);
            let _ = a;
            if widgets::ghost_button(ui, &format!("{} Yes, {name}", icon::CHECK)).clicked() {
                // A confirmation is a page choice: kept by the app through its settings.
                ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("cg-confirm", g.id)), Some(true)));
            }
            if widgets::button(ui, "Something else").clicked() {
                ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("cg-confirm", g.id)), Some(false)));
            }
            if let Some(h) = look.and_then(|l| l.sellers.first()) {
                ui.add_space(space::S8);
                route_button(ui, &h.station, &h.system, waiting, act);
                widgets::card_bottom(ui, |ui| para(ui, format!("{} · {} in stock · {}/t", jumps_words(h.distance_ly), tonnes(h.quantity), widgets::credits(h.price))));
            }
        }
        Some(Asks::Commodity { name, .. }) => {
            let hold = hold(ctx.gs).max(1);
            let lap = g.lap_average(LAPS);
            if last_hours && let (Some(left), Some((avg, n))) = (g.secs_left(now), lap) {
                let back = g.laps.iter().rev().take(LAPS).filter_map(|l| l.back_secs()).max().unwrap_or(avg / 2);
                let last_buy = Timestamp(g.expiry.map_or(now.0, |e| e.0) - back);
                if left > back {
                    ui.add(Label::new(role::HEADING.text(format!("Buy by {}", last_buy.to_local_string("%H:%M")))).wrap());
                    para(ui, format!("A hold bought after that can't reach {} by the end: from a purchase to its hand-in takes you up to {}, timed over your last {n}.", g.station, left_words(back)));
                } else {
                    ui.add(Label::new(role::HEADING.text("No more holds")).wrap());
                    para(ui, format!("From a purchase to its hand-in takes you up to {}, timed over your last {n}: a hold bought now can't reach {} by the end.", left_words(back), g.station));
                }                widgets::card_bottom(ui, |ui| para(ui, format!("{} round trips timed, {} on average. The end is the goal's own time from the journal.", n, left_words(avg))));
                return;
            }
            match look {
                Some(l) if !l.sellers.is_empty() => {
                    let stock: i64 = l.sellers.iter().map(|h| h.quantity).sum();
                    big(ui, &tonnes(stock));
                    para(ui, format!("{name} within one jump of {}, at {} stations your ship can land at.", g.station, l.sellers.len()));
                    if let Some(h) = nearest_full_hold(&l.sellers, hold) {
                        rich(ui, &[("Nearest full hold to the goal: ", false), (&h.station, true), (&format!(", {}", tonnes(h.quantity)), false)]);
                    }
                    let holds = stock / hold;
                    widgets::card_bottom(ui, |ui| {
                        widgets::badge(ui, &format!("{} holds of {}", group_digits(holds), tonnes(hold)), pal::TEXT);
                    });
                }
                Some(_) => {
                    big(ui, "None known");
                    para(ui, format!("The market database knows no seller of {name} with stock within one jump of {}.", g.station));
                }
                None => {
                    ui.add(Label::new(role::HEADING.text(name.clone())).wrap());
                    para(ui, format!("Looking for sellers of {name} near {}…", g.station));
                }
            }
        }
        Some(Asks::Bounties | Asks::CombatBonds) => {
            let v = &ctx.gs.community_goals.vouchers;
            let since = v.kills.first().map(|k| k.ts);
            big(ui, &if v.kills.len() == 1 { "1 kill".to_string() } else { format!("{} kills", v.kills.len()) });
            para(ui, format!("Since your last hand-in, in {}.", g.system));
            if let (Some(first), Some(last)) = (since, v.kills.last().map(|k| k.ts)) {
                let secs = last.secs_since(first).max(60);
                let per_hour = v.total() * 3600 / secs;
                rich(ui, &[("Your rate: ", false), (&format!("{} an hour", widgets::short_credits(per_hour)), true), (&format!(" over {} (measured from your kills).", left_words(secs)), false)]);
            }
        }
        Some(Asks::ExplorationData) => {
            big(ui, "Data");
            para(ui, "Exploration data counts: every system you scan and sell at the goal's station.");
        }
        None => {
            ui.add(Label::new(role::HEADING.text("Not known yet")).wrap());
            para(ui, "The journal doesn't say what a goal asks for, and the market database has no price at its station that stands out. Your first hand-in tells the page.");
        }
    }
}

/// The seller nearest the goal's station (the distance the sellers table shows) with a full hold in stock, whatever
/// order the list came in.
fn nearest_full_hold(sellers: &[CommodityHit], hold: i64) -> Option<&CommodityHit> {
    sellers.iter().filter(|h| h.quantity >= hold).min_by(|a, b| a.distance_ly.unwrap_or(f64::MAX).total_cmp(&b.distance_ly.unwrap_or(f64::MAX)))
}

fn jumps_words(ly: Option<f64>) -> String {
    match ly {
        Some(d) if d < 0.05 => "in this system".into(),
        Some(d) => format!("{d:.1} ly"),
        None => "distance not known".into(),
    }
}

#[allow(clippy::too_many_arguments)]
fn aboard_stop(ui: &mut Ui, ctx: &Ctx, g: &Goal, asks: Option<&Asks>, held: i64, look: Option<&Look>, docked_at_goal: bool, waiting: bool, act: &mut Option<CgAction>) {
    let gs = ctx.gs;
    let now = ctx.now;
    big(ui, &amount(asks, held));
    let ended = g.ended(now);
    match asks {
        _ if ended => {
            if held > 0 {
                para(ui, format!("{} the goal no longer counts.", asks.map_or("What", Asks::words)));
                if let Some(b) = look.and_then(|l| l.buyer.as_ref()) {
                    rich(ui, &[("Best buyer near you: ", false), (&b.station, true), (&format!(", {}/t, seen {}.", widgets::credits(b.price), age_words(now.0 - b.updated_unix)), false)]);
                    ui.add_space(space::S8);
                    route_button(ui, &b.station, &b.system, false, act);
                }
            } else {
                para(ui, "Nothing left over.");
            }
        }
        Some(Asks::Commodity { name, .. }) => {
            if held == 0 {
                let ship = gs.fleet.current().map(|s| nexus_data::ships::ship_name(&s.ship_type)).unwrap_or_else(|| "ship".into());
                para(ui, format!("Hold empty: room for {} in your {ship}.", tonnes(hold(gs))));
                return;
            }
            let full = held >= hold(gs) && hold(gs) > 0;
            let price = g.laps.last().map(|l| l.sell_price).or_else(|| look.and_then(|l| l.goal_price.map(|(p, _)| p)));
            let worth = price.map(|p| format!(" and ≈ {} ({}/t)", widgets::short_credits(p * held), widgets::credits(p))).unwrap_or_default();
            let lead = if full { format!("{name}, a full hold.") } else { format!("{name}.") };
            if g.secs_left(now).is_some_and(|s| s < 3 * 3600) {
                let end = g.expiry.map(|e| e.to_local_string("%H:%M")).unwrap_or_default();
                rich(ui, &[(&format!("Worth nothing to the goal after {end}."), true), (&format!(" Sold at {}: +{} to your total{worth}.", g.station, tonnes(held)), false)]);
            } else {
                rich(ui, &[(&lead, false), (&format!(" Sold at {}: ", g.station), false), (&format!("+{}", tonnes(held)), true), (&format!(" to your total{worth}."), false)]);
            }
            if !docked_at_goal {
                ui.add_space(space::S8);
                route_button(ui, &g.station, &g.system, waiting, act);
                widgets::card_bottom(ui, |ui| para(ui, ly_from_here(gs, &g.system).map(|d| jumps_words(Some(d))).unwrap_or_default()));
            } else {
                widgets::card_bottom(ui, |ui| para(ui, format!("Docked at {}: sell it there.", g.station)));
            }
        }
        Some(Asks::Bounties | Asks::CombatBonds) => {
            let v = &gs.community_goals.vouchers;
            let rebuy = gs.fleet.current().map_or(0, |s| s.rebuy);
            rich(ui, &[(&format!("From {} kills. ", v.kills.len()), false), ("Lost if you are destroyed.", true), (&format!(" Your rebuy is {}.", widgets::short_credits(rebuy)), false)]);
            if rebuy > 0 {
                ui.add_space(space::S8);
                let frac = held as f32 / (2 * rebuy) as f32;
                widgets::meter(ui, &format!("Twice your rebuy: {}", widgets::short_credits(2 * rebuy)), &format!("{:.0} %", (frac * 100.0).min(999.0)), frac.min(1.0), (frac >= 1.0).then_some(pal::WARN));
            }
            if !docked_at_goal && held > 0 {
                ui.add_space(space::S8);
                route_button(ui, &g.station, &g.system, waiting, act);
            }
            widgets::card_bottom(ui, |ui| para(ui, "At twice your rebuy the overlay and the voice say so once (Settings › Voice)."));
        }
        Some(Asks::ExplorationData) => {
            para(ui, "Unsold exploration data, at what it would sell for. Lost if you are destroyed.");
        }
        None => para(ui, "Nothing the page knows the goal counts."),
    }
}

fn handed_in(ui: &mut Ui, ctx: &Ctx, g: &Goal, asks: Option<&Asks>, held: i64) {
    let now = ctx.now;
    let total = g.contributed();
    if total == 0 {
        ui.add(Label::new(role::HEADING.text("Nothing yet")).wrap());
        band_tier(ui, g);
        let signed = g.joined.map(|j| format!("Signed up at {}. ", j.to_local_string("%H:%M"))).unwrap_or_default();
        para(ui, format!("{signed}Your first hand-in puts you in a reward band, and tells the page for certain what the goal counts."));
        return;
    }
    big(ui, &amount(asks, total));
    band_tier(ui, g);
    let n = g.hand_in_count();
    let ended = g.ended(now);
    if let Some(r) = g.last() {
        let age = now.secs_since(r.ts);
        let read = if r.ts.to_local_string("%Y-%m-%d") == now.to_local_string("%Y-%m-%d") {
            format!("{}, {}", r.ts.to_local_string("%H:%M"), age_words(age))
        } else {
            format!("{}: {}", when(r.ts, now), age_words(age))
        };
        let lead = match n {
            0 => String::new(),
            1 => "1 hand-in. ".to_string(),
            n => format!("{n} hand-ins. "),
        };
        if ended && r.ts >= g.expiry.unwrap_or(r.ts) {
            para(ui, format!("{lead}Final, read from the board after the end."));
        } else {
            rich(ui, &[(&format!("{lead}Read from the goal's board at "), false), (&read, true), (".", false)]);
        }
        let since = g.since_reading();
        if since > 0 {
            para(ui, format!("+{} since that reading, from your own sales ({} hand-ins).", amount(asks, since), g.hand_ins_since_reading()));
        }
        if let Some(x) = r.times_average() {
            let first = g.first_in_band().filter(|f| f.ts != r.ts).and_then(|f| f.times_average().map(|y| (y, f)));
            let band = r.band_words().unwrap_or_default();
            let tail = match first {
                Some((y, _)) => format!(" the goal's average hand-in; {y:.2} when first read in {band}."),
                None => " the goal's average hand-in then.".to_string(),
            };
            rich(ui, &[(&format!("{x:.2} times"), true), (&tail, false)]);
        }
    }
    if held > 0 && !ended {
        widgets::card_bottom(ui, |ui| rich(ui, &[("With what's aboard: ", false), (&amount(asks, total + held), true)]));
    } else if !ended {
        widgets::card_bottom(ui, |ui| para(ui, "It is read again whenever the game next writes the goal to your journal."));
    }
}

fn yours(ui: &mut Ui, ctx: &Ctx, g: &Goal, waiting: bool, act: &mut Option<CgAction>) {
    let now = ctx.now;
    let r = g.last();
    let bonus = r.and_then(|r| r.bonus).unwrap_or(0);
    big(ui, &widgets::short_credits(bonus));
    if waiting {
        rich(ui, &[("No reward line in your journal yet.", true), (&format!(" To collect it, open the goal's board at {}. The game pays some goals' rewards by itself without one: if the credits arrived, press I have it. The final reward is fixed at the end and can be more than the last reading.", g.station), false)]);
        ui.add_space(space::S8);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = space::S8;
            if !(ctx.gs.location.docked && ctx.gs.location.station.as_ref().is_some_and(|s| s.name.eq_ignore_ascii_case(&g.station))) {
                route_button(ui, &g.station, &g.system, true, act);
            }
            i_have_it(ui, g, false, act);
        });
        widgets::card_bottom(ui, |ui| para(ui, ly_from_here(ctx.gs, &g.system).map(|d| jumps_words(Some(d))).unwrap_or_default()));
        return;
    }
    match r {
        Some(r) if r.bonus.is_some() => {
            let tier = r.tier.map(|t| format!("Tier {t}")).unwrap_or_default();
            let band = r.band_words().map(|b| format!(", {b}")).unwrap_or_default();
            para(ui, format!("If it ended now: {tier}{band}. It grows with the tier the goal reaches and with your band."));
        }
        _ => para(ui, "Nothing until you have handed something in and the goal has reached its first tier."),
    }
    if let Some(e) = g.expiry {
        widgets::card_bottom(ui, |ui| para(ui, format!("Collect at {} after {}. The page reminds you until your journal shows it taken.", g.station, when(e, now))));
    }
}

// ---------------------------------------------------------------------------------------------
// Under the road

#[allow(clippy::too_many_arguments)]
fn sellers_panel(ui: &mut Ui, ctx: &Ctx, g: &Goal, asks: Option<&Asks>, look: Option<&Look>, have_db: bool, act: &mut Option<CgAction>) {
    let name = asks.map_or("", Asks::words);
    let first = g.contributed() == 0;
    let title = if first { "Where the first hold comes from" } else { "Where the next hold comes from" };
    widgets::panel(ui, title, &format!("{name} within one jump of {}, from the market database.", g.system), |_| {}, |ui| {
        match look {
            _ if !have_db && crate::market::db_opening() => {
                ui.label(PARA.text("The market database is still opening: the sellers show in a moment."));
            }
            _ if !have_db => {
                widgets::callout(ui, Tone::Info, "No market database.", "Turn on the live feed or import Spansh's data (Market › Database & feed) to see sellers.", "");
            }
            None => {
                ui.label(PARA.text("Searching…"));
            }
            Some(l) if l.sellers.is_empty() => {
                widgets::callout(ui, Tone::Info, "No seller known within a jump.", "The database has no recent report of a station there selling it with stock.", "");
            }
            Some(l) => sellers_table(ui, ctx, g, asks, l, act),
        }
        widgets::card_bottom(ui, |ui| widgets::footnote(ui, "Fleet carriers are left out because they move. Stock and prices are as old as the Seen column says."));
    });
}

/// Commodity `(symbol, name)` for a seller pin: prefers the resolved `asks` (guessed or confirmed before any hand-in)
/// and falls back to the journal-confirmed goal commodity.
fn seller_commodity<'a>(g: &'a Goal, asks: Option<&'a Asks>) -> (&'a str, &'a str) {
    match asks.or_else(|| g.asks.as_ref().map(|(a, _)| a)) {
        Some(Asks::Commodity { symbol, name }) => (symbol.as_str(), name.as_str()),
        _ => ("", ""),
    }
}

fn seller_pin(h: &CommodityHit, g: &Goal, asks: Option<&Asks>) -> Pin {
    let (symbol, name) = seller_commodity(g, asks);
    let display = if !name.is_empty() {
        name.to_string()
    } else if !symbol.is_empty() {
        nexus_data::commodities::display_name(symbol)
    } else {
        String::new()
    };
    Pin {
        market_id: h.market_id,
        station: h.station.clone(),
        system: h.system.clone(),
        carrier: h.is_carrier,
        symbol: symbol.to_string(),
        name: display,
        sell_here: false,
        price: h.price,
        qty: h.quantity,
        ..Default::default()
    }
}

fn sellers_table(ui: &mut Ui, ctx: &Ctx, g: &Goal, asks: Option<&Asks>, l: &Look, act: &mut Option<CgAction>) {
    let now = ctx.now;
    let pad = crate::finder::ship_pad(ctx.gs);
    let (symbol, _) = seller_commodity(g, asks);
    widgets::table(ui, &format!("cg-sellers-{}", g.id), |t| {
        t.vscroll(false)
            .column(Column::exact(36.0))
            .column(widgets::flex_column(150.0))
            .column(Column::exact(92.0))
            .column(Column::exact(96.0))
            .column(Column::exact(104.0))
            .column(Column::exact(52.0))
            .column(Column::exact(80.0))
            .header(ROW_H, |mut h| {
                h.col(|_| {});
                h.col(|ui| widgets::th(ui, "Station"));
                h.col(|ui| widgets::right(ui, |ui| widgets::th(ui, "From the goal")));
                h.col(|ui| widgets::right(ui, |ui| widgets::th(ui, "Stock")));
                h.col(|ui| widgets::right(ui, |ui| widgets::th(ui, "Price")));
                h.col(|ui| widgets::th(ui, "Pad"));
                h.col(|ui| widgets::right(ui, |ui| widgets::th(ui, "Seen")));
            })
            .body(|mut body| {
                for h in &l.sellers {
                    body.row(NAME_ROW_H, |mut row| {
                        row.col(|ui| {
                            let pinned = ctx.pins.iter().any(|p| p.market_id == h.market_id && !p.sell_here && p.symbol.eq_ignore_ascii_case(symbol));
                            let tip = if pinned { "Pinned on the Market page" } else { "Pin it: the Market page and the overlay keep it, with its latest price" };
                            if widgets::icon_button(ui, if pinned { icon::PUSH_PIN_SLASH } else { icon::PUSH_PIN }, tip).clicked() {
                                *act = Some(CgAction::Pin(seller_pin(h, g, asks)));
                            }
                        });
                        row.col(|ui| {
                            if NameCell::new(icon::BUILDINGS, &h.station).system(&h.system).show(ui).on_hover_text("Plot a route there").clicked() {
                                *act = Some(CgAction::RouteTo(h.system.clone()));
                            }
                        });
                        row.col(|ui| {
                            widgets::td_num(ui, jumps_words(h.distance_ly));
                        });
                        row.col(|ui| {
                            widgets::td_num(ui, tonnes(h.quantity));
                        });
                        row.col(|ui| {
                            widgets::td_num(ui, widgets::credits(h.price));
                        });
                        row.col(|ui| {
                            let fits = match (pad, h.max_pad) {
                                (Some('L'), Some(p)) => p == 'L',
                                (Some('M'), Some(p)) => p != 'S',
                                _ => true,
                            };
                            ui.label(role::BODY.with_color(if fits { pal::TEXT } else { pal::DIM }).text(h.max_pad.map(String::from).unwrap_or_else(|| "?".into())));
                        });
                        row.col(|ui| {
                            widgets::td_num(ui, widgets::age_text(now.0 - h.updated_unix));
                        });
                    });
                }
            });
    });
}

fn kills_panel(ui: &mut Ui, gs: &GameState, now: Timestamp) {
    let v = &gs.community_goals.vouchers;
    widgets::panel(ui, "What is aboard", "The bounties and bonds you hold since your last hand-in, from your journal's kills.", |_| {}, |ui| {
        if v.kills.is_empty() {
            para(ui, "None: everything has been handed in, or lost.");
            return;
        }
        let mut after = v.total();
        let rows: Vec<_> = v
            .kills
            .iter()
            .rev()
            .map(|k| {
                let row = (k, after);
                after -= k.reward;
                row
            })
            .collect();
        widgets::table(ui, "cg-kills", |t| {
            t.vscroll(false)
                .column(Column::exact(64.0))
                .column(widgets::flex_column(120.0))
                .column(widgets::flex_column(140.0))
                .column(Column::exact(112.0))
                .column(Column::exact(104.0))
                .header(ROW_H, |mut h| {
                    h.col(|ui| widgets::th(ui, "Time"));
                    h.col(|ui| widgets::th(ui, "Ship"));
                    h.col(|ui| widgets::th(ui, "Issued by"));
                    h.col(|ui| widgets::right(ui, |ui| widgets::th(ui, "Reward")));
                    h.col(|ui| widgets::right(ui, |ui| widgets::th(ui, "Aboard after it")));
                })
                .body(|mut body| {
                    for (k, after) in rows.iter().take(KILL_ROWS) {
                        body.row(ROW_H, |mut row| {
                            row.col(|ui| {
                                ui.label(role::BODY.tabular().text(when(k.ts, now)));
                            });
                            row.col(|ui| {
                                ui.add(Label::new(role::BODY.text(k.target.clone().unwrap_or_else(|| if k.bond { "Combat bond".into() } else { "—".into() }))).truncate());
                            });
                            row.col(|ui| {
                                ui.add(Label::new(role::BODY.text(&k.faction)).truncate());
                            });
                            row.col(|ui| {
                                widgets::td_num(ui, widgets::credits(k.reward));
                            });
                            row.col(|ui| {
                                widgets::td_num(ui, widgets::short_credits(*after));
                            });
                        });
                    }
                });
        });
        if rows.len() > KILL_ROWS {
            ui.add_space(space::S8);
            para(ui, format!("{} more since {}", rows.len() - KILL_ROWS, when(rows[rows.len() - 1].0.ts, now)));
        }
        widgets::card_bottom(ui, |ui| {
            widgets::footnote(ui, "The journal doesn't say which bounties a goal counts: a bounty from another faction may not. Your next hand-in and the reading after it show what counted.");
        });
    });
}

fn readings_panel(ui: &mut Ui, g: &Goal, asks: Option<&Asks>, now: Timestamp) {
    widgets::panel(ui, "What each reading showed", "Every time the game wrote the goal to your journal, with what you had handed in since the reading before.", |_| {}, |ui| {
        if g.readings.is_empty() {
            para(ui, "No reading of this goal in your journals.");
            return;
        }
        let hand_ins = |from: Timestamp, to: Timestamp| -> (i64, usize) {
            let a = g.asks.as_ref().map(|(a, _)| a);
            let hs: Vec<_> = g.hand_ins.iter().filter(|h| a.is_some_and(|a| *a == h.asks) && h.ts > from && h.ts <= to).collect();
            (hs.iter().map(|h| h.amount).sum(), hs.len())
        };
        widgets::table(ui, &format!("cg-readings-{}", g.id), |t| {
            t.vscroll(false)
                .column(widgets::flex_column(140.0))
                .column(Column::exact(110.0))
                .column(Column::exact(104.0))
                .column(Column::exact(110.0))
                .column(Column::exact(56.0))
                .column(Column::exact(104.0))
                .header(ROW_H, |mut h| {
                    h.col(|ui| widgets::th(ui, "When"));
                    h.col(|ui| widgets::right(ui, |ui| widgets::th(ui, "Handed in")));
                    h.col(|ui| widgets::right(ui, |ui| widgets::th(ui, "Your total")));
                    h.col(|ui| widgets::th(ui, "Band"));
                    h.col(|ui| widgets::th(ui, "Tier"));
                    h.col(|ui| widgets::right(ui, |ui| widgets::th(ui, "Reward then")));
                })
                .body(|mut body| {
                    let mut prev = Timestamp(0);
                    for r in g.readings.iter().rev().take(10).collect::<Vec<_>>().into_iter().rev() {
                        let (n, count) = hand_ins(prev, r.ts);
                        prev = r.ts;
                        body.row(ROW_H, |mut row| {
                            row.col(|ui| {
                                ui.label(role::BODY.text(when(r.ts, now)));
                            });
                            row.col(|ui| {
                                let t = if count > 1 { format!("{} ({count})", amount(asks, n)) } else if n > 0 { amount(asks, n) } else { "—".into() };
                                widgets::td_num(ui, t);
                            });
                            row.col(|ui| {
                                widgets::td_num(ui, amount(asks, r.contribution));
                            });
                            row.col(|ui| {
                                ui.label(role::BODY.text(r.band_words().unwrap_or_else(|| "—".into())));
                            });
                            row.col(|ui| {
                                ui.label(role::BODY.tabular().text(r.tier.map_or("—".into(), |t| t.to_string())));
                            });
                            row.col(|ui| {
                                widgets::td_num(ui, r.bonus.map_or("—".into(), widgets::short_credits));
                            });
                        });
                    }
                });
        });
        widgets::card_bottom(ui, |ui| widgets::footnote(ui, "The final reward is fixed when the goal ends; the journal gives only the sum when you collect it."));
    });
}

fn unknown_panel(ui: &mut Ui, g: &Goal) {
    widgets::panel(ui, "What it asks for", "Not in the journal.", |_| {}, |ui| {
        para(ui, format!("The game never writes what a goal asks for. The page learns it from your first hand-in at {} and the reading after it, or from a price at its station that stands out in the market database.", if g.station.is_empty() { "its station" } else { &g.station }));
    });
}

/// The pit wall: what could cost the load, or what's next, from measured data only; and what the page can't see.
#[allow(clippy::too_many_arguments)]
fn pit_wall(ui: &mut Ui, ctx: &Ctx, g: &Goal, asks: Option<&Asks>, held: i64, look: Option<&Look>, waiting: &[&Goal], last_hours: bool, act: &mut Option<CgAction>) {
    let gs = ctx.gs;
    let now = ctx.now;
    let title = match (g.stage(now), asks) {
        (Stage::Waiting, _) => "Until you have it",
        (_, Some(Asks::Bounties | Asks::CombatBonds)) => "What could cost you these bounties",
        _ if g.contributed() == 0 && held == 0 => "From here it runs by itself",
        _ if last_hours => "If a hold misses the end",
        _ => "Pit wall",
    };
    widgets::card(ui, "", |ui| {
        ui.label(role::PANEL_TITLE.text(title));
        ui.add_space(space::S12);
        let mut calls: Vec<(&str, egui::Color32, String, String)> = Vec::new();
        match (g.stage(now), asks) {
            (Stage::Waiting, _) => {
                calls.push((icon::GIFT, pal::TEXT, "It stays on this page".into(), "Until your journal shows the reward taken, or you press I have it.".into()));
                calls.push((icon::INFO, pal::TEXT, "The game pays some rewards by itself".into(), "And writes no line for them in the journal. If the credits arrived, the reward is yours already.".into()));
                calls.push((icon::MAP_PIN, pal::TEXT, "The voice speaks when you pass near".into(), "Within one jump of its system, once a session (Settings › Voice › Community goal reward nearby).".into()));
                calls.push((icon::CLOCK, pal::TEXT, "Don't leave it for weeks".into(), "The game keeps a reward only for a while; the journal doesn't say how long.".into()));
            }
            (_, Some(Asks::Bounties | Asks::CombatBonds)) => {
                if let Some(s) = gs.fleet.current() {
                    let hull = (s.hull_health * 100.0).round();
                    if hull > 0.0 {
                        calls.push((icon::SHIELD, if hull < 50.0 { pal::WARN } else { pal::TEXT }, format!("Your ship: hull {hull:.0} %"), "From your journal's last report of it.".into()));
                    }
                    let credits = gs.cmdr.credits;
                    if s.rebuy > 0 {
                        let ok = credits >= s.rebuy;
                        calls.push((icon::WALLET, if ok { pal::TEXT } else { pal::BAD }, if ok { "Rebuy: covered".into() } else { "Rebuy: not covered".into() }, format!("{} of {}. The bounties are what a loss would cost: {}.", widgets::short_credits(s.rebuy), widgets::short_credits(credits), widgets::short_credits(held))));
                    }
                }
                calls.push(time_call(g, now));
            }
            _ if g.contributed() == 0 && held == 0 => {
                calls.push((icon::PACKAGE, pal::TEXT, "You buy: Aboard fills".into(), "From your hold, the moment you buy.".into()));
                calls.push((icon::CHECK, pal::TEXT, "You sell here: Handed in grows".into(), "Counted from your own sales until the game next writes the goal.".into()));
                calls.push((icon::GIFT, pal::TEXT, "It ends: Yours waits".into(), "With a reminder until your journal shows the reward taken.".into()));
            }
            _ => {
                calls.push(time_call(g, now));
                if let Some(p) = price_call(g, look) {
                    calls.push(p);
                }
                if let Some((avg, n)) = g.lap_average(LAPS) {
                    let tonnes_lap = g.laps.iter().rev().take(n).map(|l| l.tonnes).sum::<i64>() / n as i64;
                    let profit = g.laps.iter().rev().take(n).filter_map(|l| l.profit()).sum::<i64>() / n as i64;
                    let hour = profit * 3600 / avg.max(60);
                    calls.push((icon::TIMER, pal::TEXT, format!("Your hour: {} of profit", widgets::short_credits(hour)), format!("{} a hold of {}, {} a round trip (timed over your last {n}).", widgets::short_credits(profit), tonnes(tonnes_lap), left_words(avg))));
                }
                if let Some(h) = look.and_then(|l| nearest_full_hold(&l.sellers, hold(gs).max(1)).or(l.sellers.first())) {
                    let holds = h.quantity / hold(gs).max(1);
                    calls.push((icon::STOREFRONT, pal::TEXT, format!("{}: {} holds there", h.station, group_digits(holds)), format!("{} in stock, seen {}. The database keeps one stock figure per station, so the page can't tell how fast it falls.", tonnes(h.quantity), age_words(now.0 - h.updated_unix))));
                }
            }
        }
        for (i, (glyph, ink, title, text)) in calls.iter().enumerate() {
            if i > 0 {
                ui.add_space(space::S8);
                widgets::hairline(ui);
                ui.add_space(space::S8);
            }
            widgets::call(ui, glyph, *ink, title, text);
        }
        let also: Vec<&&Goal> = waiting.iter().filter(|w| w.id != g.id).collect();
        widgets::card_bottom(ui, |ui| {
            if let Some(w) = also.first() {
                let bonus = w.last().and_then(|r| r.bonus).unwrap_or(0);
                widgets::kv_line(ui, "Also no reward line", role::BODY.text(format!("{} at {}", widgets::short_credits(bonus), if w.station.is_empty() { &w.system } else { &w.station })));
                i_have_it(ui, w, true, act);
                ui.add_space(space::S8);
            }
            widgets::explain(ui, "cg-cannot-see", "What this page cannot see", CANNOT_SEE);
        });
    });
}

const CANNOT_SEE: &str = "Other commanders' totals and where the next reward band starts: the game never writes them. Handed in is as fresh as the \
     last time the game wrote the goal to your journal, plus what you sold there since; the page says when that was.\n\n\
     What a goal asks for isn't in the journal either: the page learns it from your first hand-in and the reading after it.";

fn time_call(g: &Goal, now: Timestamp) -> (&'static str, egui::Color32, String, String) {
    let Some(left) = g.secs_left(now) else { return (icon::CLOCK, pal::TEXT, "Time: end not known".into(), "The goal's end comes with its next reading.".into()) };
    match g.lap_average(LAPS) {
        Some((avg, n)) if left < 2 * avg => (icon::CLOCK, pal::WARN, "Time: tight".into(), format!("{} left; your round trip takes {} (timed over your last {n}).", left_words(left), left_words(avg))),
        Some((avg, _)) => (icon::CLOCK, pal::TEXT, "Time: none in sight".into(), format!("{} left: about {} more round trips at your pace.", left_words(left), left / avg.max(60))),
        None => (icon::CLOCK, pal::TEXT, "Time".into(), format!("{} left.", left_words(left))),
    }
}

/// The goal station's price for its commodity: rising or slipping, from the database's history of it.
fn price_call(g: &Goal, look: Option<&Look>) -> Option<(&'static str, egui::Color32, String, String)> {
    let l = look?;
    let pts: Vec<&PricePoint> = l.prices.iter().filter(|p| p.sell > 0).collect();
    let (first, last) = (pts.first()?, pts.last()?);
    if first.sell == last.sell {
        return Some((icon::EQUALS, pal::TEXT, "The price: steady".into(), format!("{} has paid {}/t in every report since {}.", g.station, widgets::credits(last.sell), Timestamp(first.ts_unix).to_local_string("%a %-d %b"))));
    }
    let down = last.sell < first.sell;
    Some((
        if down { icon::ARROW_DOWN } else { icon::ARROW_UP },
        pal::TEXT,
        if down { "The price: slipping".into() } else { "The price: rising".into() },
        format!("{} paid {}/t on {} and {} now.", g.station, widgets::credits(first.sell), Timestamp(first.ts_unix).to_local_string("%A"), widgets::credits(last.sell)),
    ))
}

// ---------------------------------------------------------------------------------------------
// Several goals

fn several(ui: &mut Ui, gs: &GameState, running: &[&Goal], now: Timestamp, act: &mut Option<CgAction>) {
    widgets::card(ui, "", |ui| {
        ui.horizontal(|ui| {
            ui.label(role::PANEL_TITLE.text(format!("{} goals, four stops each", running.len())));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.label(PARA.text("Orange is where something waits for you.")));
        });
        ui.add_space(space::S12);
        for (i, g) in running.iter().enumerate() {
            if i > 0 {
                ui.add_space(space::S12);
            }
            let asks = g.asks.as_ref().map(|(a, _)| a.clone());
            let held = aboard_of(gs, asks.as_ref());
            // Beside its road when there's room for both, else over it.
            let wide = ui.available_width() >= 1000.0;
            let name_w = if wide { 220.0_f32 } else { ui.available_width() };
            let name = |ui: &mut Ui| {
                ui.vertical(|ui| {
                    ui.set_width(name_w);
                    ui.horizontal_top(|ui| {
                        widgets::icon_tile(ui, asks_icon(asks.as_ref()), 30.0, pal::TEXT);
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.add(Label::new(role::BODY.semibold().text(&g.title)).wrap());
                            ui.horizontal(|ui| {
                                ui.label(PARA.text(&g.station));
                                widgets::copy_icon(ui, &g.station);
                            });
                            if let Some(left) = g.secs_left(now) {
                                let ink = if left < 6 * 3600 { pal::WARN } else { pal::DIM };
                                ui.label(PARA.with_color(ink).text(format!("{}ends in {}", if left < 6 * 3600 { format!("{} ", icon::CLOCK) } else { String::new() }, left_words(left))));
                            }
                        });
                    });
                });
            };
            let mut road = |ui: &mut Ui| {
                let stops = [
                    Stop { title: "Out there", caption: "", waiting: false, holds: true },
                    Stop { title: "Aboard", caption: "", waiting: held > 0, holds: held > 0 },
                    Stop { title: "Handed in", caption: "", waiting: false, holds: g.contributed() > 0 },
                    Stop { title: "Yours", caption: "", waiting: false, holds: true },
                ];
                ui.vertical(|ui| {
                    widgets::road(ui, &stops, 160.0, |ui, s| match s {
                        0 => para(ui, asks.as_ref().map_or_else(|| "What it asks for isn't known yet.".to_string(), |a| format!("{} for {}.", capital(a.words()), g.station))),
                        1 => {
                            ui.label(role::HEADING.text(amount(asks.as_ref(), held)));
                            if held > 0 {
                                para(ui, if asks.as_ref().is_some_and(Asks::tonnes) { "Not counted until sold there.".to_string() } else { "Lost if you are destroyed.".to_string() });
                                if widgets::primary_button(ui, &format!("{} Route there", icon::PATH)).on_hover_text(format!("Plots a route for your ship to {}", g.system)).clicked() {
                                    *act = Some(CgAction::RouteTo(g.system.clone()));
                                }
                            }
                        }
                        2 => {
                            ui.label(role::HEADING.text(amount(asks.as_ref(), g.contributed())));
                            band_tier(ui, g);
                            if let Some(r) = g.last() {
                                para(ui, format!("as of {}", when(r.ts, now)));
                            }
                        }
                        _ => {
                            ui.label(role::HEADING.text(widgets::short_credits(g.last().and_then(|r| r.bonus).unwrap_or(0))));
                            para(ui, "if it ended now");
                        }
                    });
                });
            };
            if wide {
                ui.horizontal_top(|ui| {
                    name(ui);
                    road(ui);
                });
            } else {
                name(ui);
                ui.add_space(space::S8);
                road(ui);
            }
        }
    });
    widgets::page_gap(ui);
    widgets::cards_weighted(ui, &[2.0, 1.0], &[520.0, 300.0], |c| {
        c.add(|ui| {
            widgets::panel(ui, "One flight that brings it all home", "Ordered by what ends first.", |_| {}, |ui| {
                for (i, g) in running.iter().enumerate() {
                    if i > 0 {
                        widgets::hairline(ui);
                    }
                    let asks = g.asks.as_ref().map(|(a, _)| a.clone());
                    let held = aboard_of(gs, asks.as_ref());
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = space::S12;
                        widgets::badge_mono(ui, &(i + 1).to_string());
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            rich(ui, &[(&g.station, true), (&format!(" in {}: ", g.system), false), (&if held > 0 { format!("hand in {}", amount(asks.as_ref(), held)) } else { "nothing aboard for it".to_string() }, false)]);
                            let end = g.expiry.map(|e| when(e, now)).unwrap_or_default();
                            para(ui, format!("Ends {end}{}", ly_from_here(gs, &g.system).map(|d| format!(" · {}", jumps_words(Some(d)))).unwrap_or_default()));
                        });
                    });
                }
            });
        });
        c.add(|ui| also_with_you(ui, gs, running));
    });
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

/// What the commander carries that a goal could count, besides what their goals ask for.
fn also_with_you(ui: &mut Ui, gs: &GameState, running: &[&Goal]) {
    widgets::card(ui, "", |ui| {
        ui.label(role::PANEL_TITLE.text("Also with you"));
        ui.add_space(space::S8);
        let v = &gs.community_goals.vouchers;
        let counted = |a: &Asks| running.iter().any(|g| g.asks.as_ref().is_some_and(|(x, _)| x == a));
        let data = gs.exploration.unsold_value();
        if !counted(&Asks::ExplorationData) {
            widgets::kv_line(ui, "Unsold exploration data", role::BODY.semibold().text(widgets::short_credits(data)));
        }
        if !counted(&Asks::Bounties) {
            widgets::kv_line(ui, "Bounty vouchers", role::BODY.semibold().text(widgets::short_credits(v.bounty_total())));
        }
        if !counted(&Asks::CombatBonds) {
            widgets::kv_line(ui, "Combat bonds", role::BODY.semibold().text(widgets::short_credits(v.bond_total())));
        }
        ui.add_space(space::S8);
        para(ui, "No goal you have joined asks for these, as far as your journal shows. If one does, you start with them.");
        widgets::card_bottom(ui, |ui| widgets::explain(ui, "cg-only-joined", "Only joined goals", ONLY_JOINED));
    });
}

const ONLY_JOINED: &str = "The game writes a goal to your journal once you have signed up to it, so a goal you haven't joined can't show here.";

// ---------------------------------------------------------------------------------------------
// Nothing joined

fn none_joined(ui: &mut Ui, gs: &GameState, waiting: &[&Goal], now: Timestamp, act: &mut Option<CgAction>) {
    let v = &gs.community_goals.vouchers;
    let data = gs.exploration.unsold_value();
    let cargo: i64 = gs.inventory.cargo.items.iter().map(|c| c.count).sum();
    let reward = waiting.first();
    let old = reward.is_some_and(|g| long_ended(g, now));
    widgets::card(ui, "", |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = space::S8;
            ui.label(role::BODY.with_color(pal::DIM).text(icon::INFO));
            ui.label(role::BODY.semibold().text("No community goal joined."));
            ui.label(role::BODY.with_color(pal::DIM).text(if reward.is_some() { "The road is ready for the next one; a goal before it has no reward line in your journal." } else { "The road is ready for the next one." }));
        });
        ui.add_space(space::S16);
        let carried = v.total() + data;
        let stops = [
            Stop { title: "Out there", caption: "goals to join", waiting: false, holds: false },
            Stop { title: "Aboard", caption: "already with you", waiting: false, holds: carried > 0 || cargo > 0 },
            Stop { title: "Handed in", caption: "counted", waiting: false, holds: false },
            Stop { title: "Yours", caption: if old { "no reward line" } else if reward.is_some() { "not collected" } else { "rewards" }, waiting: reward.is_some() && !old, holds: reward.is_some() },
        ];
        widgets::road(ui, &stops, 210.0, |ui, i| match i {
            0 => {
                rich(ui, &[("Elite Nexus reads goals from your journal, and the game writes only the ones you have ", false), ("signed up to", true), (".", false)]);
                para(ui, "Sign up at a goal's station and it is here the same second, with nothing to set up.");
                widgets::card_bottom(ui, |ui| para(ui, "Goals you have not joined: the page cannot list them."));
            }
            1 => {
                big(ui, &widgets::short_credits(carried));
                rich(ui, &[(&widgets::short_credits(data), true), (" of unsold exploration data", false)]);
                rich(ui, &[(&widgets::short_credits(v.bounty_total()), true), (&format!(" of bounties ({} kills)", v.kills.iter().filter(|k| !k.bond).count()), false)]);
                if v.bond_total() > 0 {
                    rich(ui, &[(&widgets::short_credits(v.bond_total()), true), (" of combat bonds", false)]);
                }
                para(ui, format!("{} of cargo", tonnes(cargo)));
                widgets::card_bottom(ui, |ui| para(ui, "If the next goal asks for these, you start with them."));
            }
            2 => {
                ui.add(Label::new(role::HEADING.with_color(pal::DIM).text("Nothing")).wrap());
                para(ui, "No goal is counting for you.");
            }
            _ => match reward {
                Some(g) => {
                    let bonus = g.last().and_then(|r| r.bonus).unwrap_or(0);
                    big(ui, &widgets::short_credits(bonus));
                    let ago = g.expiry.map(|e| age_words(now.secs_since(e))).unwrap_or_default();
                    rich(ui, &[(&g.title, true), (&format!(" ended {ago}. Your journal has no reward line for it since; the game pays some goals' rewards by itself without one. If the credits arrived, press I have it."), false)]);
                    if old {
                        para(ui, "After two weeks with no line, it is more likely paid or lapsed than still waiting.");
                    }
                    ui.add_space(space::S8);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = space::S8;
                        route_button(ui, if g.station.is_empty() { &g.system } else { &g.station }, &g.system, !old, act);
                        i_have_it(ui, g, false, act);
                    });
                    widgets::card_bottom(ui, |ui| para(ui, format!("{}The game keeps a reward only for a while; the journal doesn't say how long.", ly_from_here(gs, &g.system).map(|d| format!("{} · ", jumps_words(Some(d)))).unwrap_or_default())));
                }
                None => {
                    big(ui, "0 Cr");
                    let any = !gs.community_goals.earlier(now).is_empty();
                    para(ui, if any { "No reward waiting: every goal in your journals is collected or settled." } else { "No reward waiting." });
                }
            },
        });
    });
    widgets::page_gap(ui);
    // "When you join one" only explains: its X closes it for good, and Settings › Display › Hide explanations too.
    const JOIN_HELP: &str = "cg-when-you-join";
    if widgets::closable(ui, JOIN_HELP) <= 0.0 {
        earlier_panel(ui, gs, now, act);
        return;
    }
    widgets::cards_weighted(ui, &[2.0, 1.0], &[520.0, 300.0], |c| {
        c.add(|ui| earlier_panel(ui, gs, now, act));
        c.add(|ui| {
            widgets::card(ui, "", |ui| {
                ui.horizontal(|ui| {
                    ui.label(role::PANEL_TITLE.text("When you join one"));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let w = widgets::close_mark_width(ui);
                        let (rect, _) = ui.allocate_exact_size(egui::vec2(w, role::PANEL_TITLE.line), egui::Sense::hover());
                        let tip = "Hide this explanation. Settings › Display › Show closed texts again brings it back.";
                        if widgets::close_mark(ui, ui.painter(), rect, egui::Id::new("cg-when-you-join-close"), 1.0, "Hide this text", tip) {
                            crate::texts::set_closed(ui.ctx(), JOIN_HELP, true);
                        }
                    });
                });
                ui.add_space(space::S12);
                widgets::call(ui, icon::FLAG, pal::TEXT, "Out there", "What it asks for and where to get it, from the market database.");
                ui.add_space(space::S8);
                widgets::hairline(ui);
                ui.add_space(space::S8);
                widgets::call(ui, icon::PACKAGE, pal::TEXT, "Aboard, then handed in", "What you carry for it, then what it counted, with the time of the reading.");
                ui.add_space(space::S8);
                widgets::hairline(ui);
                ui.add_space(space::S8);
                widgets::call(ui, icon::GIFT, pal::TEXT, "Yours", "The reward if it ended now, then the one waiting for you.");
                widgets::card_bottom(ui, |ui| widgets::explain(ui, "cg-only-joined", "Only joined goals", ONLY_JOINED));
            });
        });
    });
}

fn earlier_panel(ui: &mut Ui, gs: &GameState, now: Timestamp, act: &mut Option<CgAction>) {
    let cg = &gs.community_goals;
    let mut all: Vec<&Goal> = cg.waiting(now).into_iter().chain(cg.earlier(now)).collect();
    all.sort_by_key(|g| std::cmp::Reverse(g.expiry.unwrap_or(Timestamp(0))));
    let total: i64 = all.iter().filter_map(|g| g.reward.map(|r| r.1)).sum();
    let note = if all.is_empty() { "From your journals.".to_string() } else { format!("From your journals: {} goals, {} in rewards collected.", all.len(), widgets::short_credits(total)) };
    widgets::panel(ui, "Your earlier goals", &note, |_| {}, |ui| {
        if all.is_empty() {
            widgets::empty(ui, icon::FLAG, "No ended goals yet", "A goal you signed up to is listed here once it ends.");
            return;
        }
        widgets::table(ui, "cg-earlier", |t| {
            t.vscroll(false)
                .column(widgets::flex_column(200.0))
                .column(Column::exact(140.0))
                .column(Column::exact(180.0))
                .header(ROW_H, |mut h| {
                    h.col(|ui| widgets::th(ui, "Goal"));
                    h.col(|ui| widgets::th(ui, "Band"));
                    h.col(|ui| widgets::right(ui, |ui| widgets::th(ui, "Reward")));
                })
                .body(|mut body| {
                    for g in all.iter().take(8) {
                        body.row(NAME_ROW_H, |mut row| {
                            row.col(|ui| {
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 2.0;
                                    ui.add(Label::new(role::BODY.text(&g.title)).truncate());
                                    let kind = g.asks.as_ref().map_or("Community goal", |(a, _)| a.kind());
                                    ui.label(PARA.text(format!("{kind} · ended {}", g.expiry.map(|e| e.to_local_string("%-d %b")).unwrap_or_default())));
                                });
                            });
                            row.col(|ui| {
                                // Top-aligned like the two-line cells beside it, not centred under their first line.
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 2.0;
                                    ui.label(role::BODY.text(g.last().and_then(|r| r.band_words()).unwrap_or_else(|| "—".into())));
                                    if g.stage(now) == Stage::Waiting {
                                        i_have_it(ui, g, true, act);
                                    }
                                });
                            });
                            row.col(|ui| {
                                ui.with_layout(egui::Layout::top_down(egui::Align::Max), |ui| {
                                    ui.spacing_mut().item_spacing.y = 2.0;
                                    match g.reward {
                                        Some((ts, r)) => {
                                            ui.label(role::BODY.tabular().text(widgets::short_credits(r)));
                                            ui.label(PARA.text(format!("collected {}", ts.to_local_string("%-d %b"))));
                                        }
                                        None if g.nothing_to_collect() => {
                                            ui.label(role::BODY.with_color(pal::DIM).text("—"));
                                            ui.label(PARA.text("nothing to collect"));
                                        }
                                        None if g.received => {
                                            ui.label(role::BODY.tabular().text(widgets::short_credits(g.last().and_then(|r| r.bonus).unwrap_or(0))));
                                            ui.label(PARA.text("marked as received")).on_hover_text("You pressed I have it: the game paid it by itself, with no line in the journal.");
                                        }
                                        None if g.gone.is_some() => {
                                            ui.label(role::BODY.tabular().text(widgets::short_credits(g.last().and_then(|r| r.bonus).unwrap_or(0))));
                                            ui.label(PARA.text("no longer among your goals")).on_hover_text("A later reading of your goals no longer lists it, and the journal has no reward line for it: the game paid it by itself, or it lapsed. The journal doesn't say which.");
                                        }
                                        None => {
                                            let b = g.last().and_then(|r| r.bonus).unwrap_or(0);
                                            ui.label(role::BODY.tabular().with_color(pal::ACCENT).text(widgets::short_credits(b)));
                                            ui.label(PARA.text("no reward line"));
                                        }
                                    }
                                });
                            });
                        });
                    }
                });
        });
    });
}

// ---------------------------------------------------------------------------------------------
// The market database

#[allow(clippy::too_many_arguments)]
fn look_up(db: &GalaxyDb, station: &str, system: &str, symbol: &str, range: f64, pad: Option<char>, here: Option<[f64; 3]>, left: i64) -> Result<Look, String> {
    let mut look = Look::default();
    let st = db.find_stations(station, 20).map_err(|e| e.to_string())?.into_iter().find(|s| s.name.eq_ignore_ascii_case(station) && s.system.eq_ignore_ascii_case(system));
    let Some(st) = st else { return Ok(look) };
    look.market = Some((st.market_id, st.pos));
    if let Some(m) = db.station_market(st.market_id).map_err(|e| e.to_string())? {
        // What it pays well over the galactic average: a goal's station pays far more for what the goal asks.
        look.guess = m.items.iter().filter(|r| r.sell > 0 && r.mean > 0 && r.sell as f64 >= 1.5 * r.mean as f64).max_by(|a, b| (a.sell as f64 / a.mean as f64).total_cmp(&(b.sell as f64 / b.mean as f64))).map(|r| (r.symbol.clone(), r.name.clone(), r.sell, r.mean));
        if !symbol.is_empty() {
            look.goal_price = m.items.iter().find(|r| r.symbol == symbol && r.sell > 0).map(|r| (r.sell, r.updated_unix));
        }
    }
    let sym = if symbol.is_empty() { look.guess.as_ref().map(|g| g.0.clone()).unwrap_or_default() } else { symbol.to_string() };
    if sym.is_empty() {
        return Ok(look);
    }
    if let Some(origin) = st.pos {
        let q = CommodityQuery { commodity: sym.clone(), mode: TradeMode::BuyFromStation, origin: Some(origin), max_distance_ly: Some(range), min_pad: pad, max_age_hours: Some(7.0 * 24.0), include_carriers: false, limit: 8, sort: Sort::Nearest, ..Default::default() };
        look.sellers = db.search_commodity(&q).map_err(|e| e.to_string())?;
    }
    look.prices = db.price_history(st.market_id, &sym).unwrap_or_default();
    if left > 0 && let Some(origin) = here {
        let q = CommodityQuery { commodity: sym, mode: TradeMode::SellToStation, origin: Some(origin), max_distance_ly: Some(20.0), min_pad: pad, max_age_hours: Some(7.0 * 24.0), include_carriers: false, limit: 1, sort: Sort::BestPrice, ..Default::default() };
        look.buyer = db.search_commodity(&q).map_err(|e| e.to_string())?.into_iter().next();
    }
    Ok(look)
}

/// A yes or no to the page's guess at what a goal asks for, from the buttons of its Out there stop.
pub fn take_confirmations(ui: &Ui, prefs: &mut CgPrefs, st: &CgUi) {
    let Some(look) = st.lk.look.last.as_ref().and_then(|l| l.as_ref().ok()) else { return };
    let Some((id, ..)) = st.lk.look_for.clone() else { return };
    let Some((sym, ..)) = look.guess.clone() else { return };
    let answer: Option<Option<bool>> = ui.ctx().data_mut(|d| d.remove_temp(egui::Id::new(("cg-confirm", id))));
    match answer.flatten() {
        Some(true) => {
            prefs.asks.insert(id, sym);
        }
        Some(false) => {
            prefs.not.insert(id, sym);
        }
        None => {}
    }
}

/// The market database's answer for the sample states: made-up stations around the sample goal.
fn sample_look(now: Timestamp) -> Look {
    let hit = |station: &str, system: &str, ly: f64, ls: f64, pad: char, price: i64, stock: i64, mins: i64| CommodityHit {
        system: system.into(),
        system_id64: None,
        pos: None,
        distance_ly: Some(ly),
        station: station.into(),
        market_id: 0,
        station_type: None,
        dist_ls: Some(ls),
        max_pad: Some(pad),
        price,
        quantity: stock,
        updated_unix: now.0 - mins * 60,
        is_carrier: false,
        is_planetary: false,
        carrier_access: None,
        commodity: None,
    };
    let day = 86_400;
    Look {
        market: None,
        guess: Some(("powergenerators".into(), "Power Generators".into(), 3_950, 1_013)),
        // Nearest first, as the database answers; the nearest has less than a hold, so the hold the sample commander
        // buys comes from Halden Ring.
        sellers: vec![
            hit("Brandt Works", "Brandt", 6.1, 610.0, 'L', 2_270, 640, 180),
            hit("Halden Ring", "Halden", 11.8, 86.0, 'L', 2_310, 17_650, 9),
            hit("Vey Orbital", "Vey", 14.2, 1_900.0, 'L', 2_480, 41_200, 22),
            hit("Anders Hub", "Anders", 19.6, 240.0, 'L', 2_390, 52_800, 60),
        ],
        prices: vec![PricePoint { ts_unix: now.0 - 4 * day, buy: 0, sell: 4_100 }, PricePoint { ts_unix: now.0 - day, buy: 0, sell: 3_950 }],
        goal_price: Some((3_950, now.0 - 12 * 60)),
        buyer: Some(hit("Vey Orbital", "Vey", 14.2, 1_900.0, 'L', 2_610, 250_000, 120)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nearest_full_hold_is_by_distance_not_list_order() {
        let mut sellers = sample_look(Timestamp(1_800_000_000)).sellers;
        assert_eq!(nearest_full_hold(&sellers, 752).map(|h| h.station.as_str()), Some("Halden Ring"), "Brandt Works is nearer but holds less than a hold");
        sellers[0].quantity = 3_100;
        sellers.reverse();
        assert_eq!(nearest_full_hold(&sellers, 752).map(|h| h.station.as_str()), Some("Brandt Works"), "the nearest, wherever it sits in the list");
        assert!(nearest_full_hold(&sellers, 1_000_000).is_none());
    }

    #[test]
    fn ending_alert_once_with_cargo_aboard() {
        let now = Timestamp(1_800_000_000);
        let (m, now) = sample_model("last", now);
        let gs = m.active().expect("a commander");
        let mut said = std::collections::BTreeSet::new();
        let first = ending_alerts(gs, &CgPrefs::default(), now, &mut said);
        assert_eq!(first.len(), 1, "one goal ends within the hour with its goods aboard");
        assert_eq!(first[0].topic, nexus_model::Topic::CgEnding);
        assert!(first[0].title.starts_with("Goal ends in"), "{}", first[0].title);
        assert!(ending_alerts(gs, &CgPrefs::default(), now, &mut said).is_empty(), "said once");
        // Two days out, nothing yet.
        let (m, now) = sample_model("trade", now);
        assert!(ending_alerts(m.active().expect("a commander"), &CgPrefs::default(), now, &mut std::collections::BTreeSet::new()).is_empty());
    }

    /// M0005: pinning a seller from Community goals keeps the commodity's symbol and display name even when the
    /// commodity came from a confirmed or guessed ask before the first hand-in.
    #[test]
    fn seller_pin_keeps_guessed_commodity_symbol_and_name() {
        let now = Timestamp(1_800_000_000);
        let (m, now) = sample_model("trade", now);
        let mut g = m.active().unwrap().community_goals.goals.values().next().unwrap().clone();
        g.asks = None;
        let hit = &sample_look(now).sellers[0];
        let guessed = Asks::Commodity { symbol: "powergenerators".into(), name: "Power Generators".into() };
        let pin = seller_pin(hit, &g, Some(&guessed));
        assert_eq!(pin.symbol, "powergenerators");
        assert_eq!(pin.name, "Power Generators");
        assert!(!pin.sell_here);
        assert_eq!(pin.station, "Brandt Works");
        assert_eq!(pin.price, hit.price);
        assert_eq!(pin.qty, hit.quantity);
    }
}