//! The overlay: one black island at the top of the game's screen. It says what's going on in a word or two, opens up
//! for the moments that need you, and fades away when nothing does.
//!
//! This file is its view model, pure and tested: [`Inputs::read`] copies what the island needs out of the model, and
//! [`Rhythm::view`] picks the moment, its size and its words. `App::logic` rebuilds it only when what it reads has
//! changed; [`window`] shows it in a window of its own, [`draw`] paints it.

pub mod draw;
pub mod platform;
pub mod window;
#[cfg(target_os = "linux")]
pub mod worker;
pub mod xsoverlay;

use crate::compass::CompassView;
use crate::finder::{carriers_here, presence, Presence};
use crate::pages::market::Pin;
use crate::pages::mining::{distance_text, MarkKind, MiningPrefs};
use crate::pages::navigation::PlannedRoute;
use crate::pages::Page;
use egui_phosphor::fill as glyph;
use nexus_data::exploration::is_scoopable;
use nexus_data::names::{compact_credits, group_digits};
use nexus_journal::companion::GuiFocus;
use nexus_journal::Timestamp;
use nexus_model::carrier::timing::COOLDOWN_SECS;
use nexus_model::carrier::{CarrierKind, JumpTimer};
use nexus_model::context::{Activity, Context, Vehicle};
use nexus_model::location::{surface_bearing, surface_distance};
use nexus_model::{Alert, AlertKind, GameState, Priority};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

fn intern(s: String) -> &'static str {
    use std::collections::HashSet;
    use std::sync::{LazyLock, Mutex};
    static ICONS: LazyLock<Mutex<HashSet<&'static str>>> = LazyLock::new(Default::default);
    let mut set = ICONS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(&existing) = set.get(s.as_str()) {
        return existing;
    }
    let leaked: &'static str = Box::leak(s.into_boxed_str());
    set.insert(leaked);
    leaked
}

// ---------------------------------------------------------------------------------------------
// What the island shows

/// The moment the island is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Moment {
    NextJump,
    Arrival,
    Approach,
    Sampling,
    Mining,
    Trade,
    /// Docking granted: the pad, until the ship docks.
    Docking,
    Docked,
    Carrier,
    Alert,
    /// The surface compass's call.
    Compass,
}

impl Moment {
    /// The page a click on the (unlocked) island opens in the main window.
    pub fn page(self) -> Page {
        match self {
            Moment::NextJump | Moment::Compass => Page::Navigation,
            Moment::Arrival => Page::Exploration,
            Moment::Approach | Moment::Sampling => Page::Exobiology,
            Moment::Mining => Page::Mining,
            Moment::Trade => Page::Market,
            Moment::Carrier => Page::Carrier,
            Moment::Docking | Moment::Docked | Moment::Alert => Page::Dashboard,
        }
    }
}

/// How much of the island there is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Size {
    /// Faded away.
    #[default]
    Gone,
    /// An empty capsule: kept when idle with nothing at all to keep.
    Minimal,
    /// A capsule with a glyph and a word or two on the left, a value or two on the right; also what a cockpit panel
    /// keeps.
    Compact,
    /// Opened up for a moment that needs you.
    Expanded,
}

/// One tint per activity; green, yellow and red only mean go, attention and danger.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Tint {
    White,
    /// Secondary text.
    Dim,
    Mint,
    Orange,
    Blue,
    Cyan,
    Gold,
    Indigo,
    Green,
    Yellow,
    Red,
}

/// A star's colour, from its class.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StarTone {
    Blue,
    White,
    YellowWhite,
    Yellow,
    Orange,
    Red,
    Brown,
    Neutron,
    Dwarf,
    Black,
}

impl StarTone {
    /// `K`, `K_OrangeGiant`, `DA`, `N`, `TTS`, …
    pub fn of(class: &str) -> StarTone {
        match class.split('_').next().unwrap_or_default() {
            "O" | "B" => StarTone::Blue,
            "A" => StarTone::White,
            "F" => StarTone::YellowWhite,
            "G" => StarTone::Yellow,
            "K" | "TTS" | "AeBe" => StarTone::Orange,
            "M" | "C" | "CN" | "CJ" | "CH" | "CHd" | "MS" | "S" => StarTone::Red,
            "L" | "T" | "Y" => StarTone::Brown,
            "N" => StarTone::Neutron,
            "H" | "SupermassiveBlackHole" => StarTone::Black,
            c if c.starts_with('D') => StarTone::Dwarf,
            c if c.starts_with('W') => StarTone::Blue,
            _ => StarTone::Orange,
        }
    }
}

/// The island's type styles: Inter, as the app's stand-in for SF Pro.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Style {
    /// Medium 13: secondary lines.
    Caption,
    /// Semibold 13: the compact island's words.
    Label,
    /// Semibold 15: the compact island's value.
    Value,
    /// Semibold 17: titles.
    Title,
    /// Bold 20: a value beside a title.
    Figure,
    /// Bold 34: the one big value.
    Hero,
}

/// Text in one style and tint. Values get tabular figures, so they don't shift as they change.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Span {
    pub text: String,
    pub style: Style,
    pub tint: Tint,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub enum Glyph {
    /// A filled Phosphor icon (`egui_phosphor::fill`), `size` points.
    Icon { icon: &'static str, tint: Tint, size: u8 },
    /// A star: a disc in its colour with its class letter.
    Star { class: String, size: u8 },
    /// Which way to go: an arrow turned `turn` degrees clockwise from straight ahead.
    Arrow { turn: i16, tint: Tint, size: u8 },
    /// A dot, filled or hollow.
    Dot { tint: Tint, hollow: bool },
}

#[derive(Deserialize)]
enum GlyphWire {
    Icon { icon: String, tint: Tint, size: u8 },
    Star { class: String, size: u8 },
    Arrow { turn: i16, tint: Tint, size: u8 },
    Dot { tint: Tint, hollow: bool },
}

impl<'de> Deserialize<'de> for Glyph {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(match GlyphWire::deserialize(d)? {
            GlyphWire::Icon { icon, tint, size } => Glyph::Icon { icon: intern(icon), tint, size },
            GlyphWire::Star { class, size } => Glyph::Star { class, size },
            GlyphWire::Arrow { turn, tint, size } => Glyph::Arrow { turn, tint, size },
            GlyphWire::Dot { tint, hollow } => Glyph::Dot { tint, hollow },
        })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Piece {
    Text(Span),
    Glyph(Glyph),
    /// The fuel gauge: a short bar, 0 to 100 %.
    Fuel(u8),
}

/// The compact island: pieces on the left, pieces on the right.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Compact {
    pub lead: Vec<Piece>,
    pub trail: Vec<Piece>,
}

/// One row of the expanded island.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Row {
    /// A glyph, two lines (they truncate), and lines of pieces aligned right.
    Header { lead: Option<Glyph>, top: Span, bottom: Span, right: Vec<Vec<Piece>> },
    /// Groups of pieces spread across the row: the first at the left, the last at the right.
    Spread(Vec<Vec<Piece>>),
    /// A short list: lines like [`Row::Spread`], closer together.
    Lines(Vec<Vec<Vec<Piece>>>),
    /// Small capsules (the genera on a body, the bodies with biology in a system); done ones dimmed. Those that don't
    /// fit the row are counted ("+3").
    Chips(Vec<Chip>),
    /// A radar dial, lines beside it, and a ring of progress (done, of).
    Dial { dial: Dial, lines: Vec<Vec<Piece>>, ring: Option<(u8, u8)> },
    /// The surface compass's call: a glyph or a countdown in a disc, the thing to do in big words, its figure at the
    /// right. The words drop to the figure size when they don't fit.
    Call { lead: CallLead, verb: Span, figure: Option<Span> },
    /// The steps of the whole trip: the ones done dimmed with a tick, the one now filled; as many as fit around it.
    Steps { names: Vec<String>, now: usize },
}

/// What a call leads with.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum CallLead {
    Glyph(Glyph),
    /// A ring counting down: seconds left of how many.
    Countdown { secs: u16, of: u16 },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Chip {
    pub text: String,
    pub done: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Expanded {
    pub rows: Vec<Row>,
}

/// A radar centred on you, turned so that up is the way you're facing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Dial {
    /// Rings evenly spaced out to the edge.
    pub rings: u8,
    /// Where north is, in degrees clockwise from up.
    pub north: i16,
    pub marks: Vec<DialMark>,
}

/// A mark on the dial, in hundredths of its radius from the centre (y up).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DialMark {
    pub x: i16,
    pub y: i16,
    pub kind: DialKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DialKind {
    /// An earlier sample and its colony range (hundredths of the radius); `close` while you're inside it.
    Sample { range: u8, close: bool },
    /// A deposit, with its number on the body (shown beside it).
    Deposit { nearest: bool, number: Option<u32> },
    Ship,
    Landing,
}

/// The small capsule beside the island for a second thing going on.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Side {
    pub icon: &'static str,
    pub tint: Tint,
    pub label: String,
    pub value: String,
}

#[derive(Deserialize)]
struct SideWire {
    icon: String,
    tint: Tint,
    label: String,
    value: String,
}

impl<'de> Deserialize<'de> for Side {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let w = SideWire::deserialize(d)?;
        Ok(Side { icon: intern(w.icon), tint: w.tint, label: w.label, value: w.value })
    }
}

/// Everything the window needs to draw the island.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct IslandView {
    pub moment: Option<Moment>,
    pub size: Size,
    pub compact: Option<Compact>,
    pub expanded: Option<Expanded>,
    pub side: Option<Side>,
    /// When the view changes by itself (an expansion settles, an alert ends), on the clock `view` was given.
    pub next_change: Option<f64>,
}

// ---------------------------------------------------------------------------------------------
// What the island reads

/// What the island needs from the model: small, owned and comparable, so it's rebuilt only when it changes.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Inputs {
    pub context: Context,
    /// Unix seconds, for countdowns.
    pub now: i64,
    pub jump: Option<Jump>,
    pub arrival: Option<Arrival>,
    pub approach: Option<Approach>,
    pub sampling: Option<Sampling>,
    pub mining: Option<Mining>,
    pub trade: Option<Trade>,
    /// The first market pinned in another system: what "Keep it when idle" keeps when nothing else is going on.
    pub pinned: Option<Pinned>,
    /// The pad a station granted, until the ship docks.
    pub docking: Option<Pad>,
    pub docked: Option<Docked>,
    /// A carrier's countdown or cooldown: the latest departure's cooldown first, else the countdown that ends first.
    pub carrier: Option<CarrierJump>,
    /// The other carrier's (your own and your squadron's can both be jumping).
    pub other_carrier: Option<CarrierJump>,
    /// The surface compass's call, while it guides.
    pub compass: Option<CompassView>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Pad {
    pub station: String,
    pub number: Option<u32>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Jump {
    /// The next system: the FSD's target, or the route's next stop.
    pub system: String,
    pub star_class: String,
    pub jumps_left: Option<u32>,
    /// Jumps to the next neutron star on the route (1: the next jump).
    pub neutron_in: Option<u32>,
    /// The main tank, 0 to 100 %.
    pub fuel: Option<u8>,
    /// Its name is on the clipboard (copied after each jump).
    pub on_clipboard: bool,
    /// In hyperspace: the system being jumped to and its star class.
    pub arriving: Option<(String, String)>,
    /// Where the route ends, when it's known.
    pub destination: Option<Destination>,
    /// The route's stops after the next one, at most [`AHEAD`]; empty when the FSD's target isn't on the route.
    pub ahead: Vec<Stop>,
}

/// The stops after the next one the open island lists: the next three jumps in all.
const AHEAD: usize = 2;

/// A stop further along the route.
#[derive(Debug, Clone, PartialEq)]
pub struct Stop {
    pub system: String,
    /// Empty when the route doesn't say (a planned stop Spansh gave no star for).
    pub star_class: String,
    /// Whether its star can be scooped, when known: the route's own say, or from its class.
    pub scoopable: Option<bool>,
    /// Jumps to it from the stop before (a neutron route's stops can be several apart).
    pub jumps: u32,
}

/// The route's last system, and how far it is.
#[derive(Debug, Clone, PartialEq)]
pub struct Destination {
    pub system: String,
    /// Straight-line light years from here, in tenths (comparable, so the island is rebuilt only when it changes);
    /// None when either position is unknown.
    pub tenths_ly: Option<u32>,
}

impl Destination {
    fn ly(&self) -> Option<f64> {
        self.tenths_ly.map(|t| f64::from(t) / 10.0)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Arrival {
    pub system_address: u64,
    pub system: String,
    /// Bodies scanned, and how many the discovery scan found.
    pub scanned: u32,
    pub total: Option<u32>,
    /// What the system is worth once every planet worth mapping is mapped.
    pub value: i64,
    /// The bodies with biological signals: those still to do first, then the most signals, then by name.
    pub bio: Vec<BioBody>,
    pub first_discovery: bool,
    /// The kinds of the notable worlds: Earth-like, water, ammonia.
    pub highlights: Vec<String>,
    /// Worth opening the island for: a valuable body, biology or a first discovery.
    pub worth_it: bool,
    /// Planets worth at least the high-value setting once mapped and not mapped yet, the most valuable first (the
    /// Exploration page's "worth mapping" too).
    pub to_map: Vec<WorthMapping>,
    /// The FSS found every body: the list is the system's whole.
    pub complete: bool,
}

/// A body with biological signals: its name without the system's, how many signals, and whether every one of them has
/// been analysed (`Body::bio_done`).
#[derive(Debug, Clone, PartialEq)]
pub struct BioBody {
    pub body: String,
    pub signals: u32,
    pub done: bool,
}

/// The bodies with biology in the order the island shows them: those still to do first, then the most signals, then by
/// name.
fn sort_bio(bio: &mut [BioBody]) {
    bio.sort_by(|a, b| a.done.cmp(&b.done).then_with(|| b.signals.cmp(&a.signals)).then_with(|| a.body.cmp(&b.body)));
}

/// A planet worth mapping: its name without the system's, what it is, and what it's worth mapped.
#[derive(Debug, Clone, PartialEq)]
pub struct WorthMapping {
    pub body: String,
    pub kind: String,
    pub value: i64,
}

/// A planet's class in a few words ("High metal content", "Water world · terraformable").
fn planet_words(class: Option<&str>, terraform: Option<&str>) -> String {
    let kind = match class.unwrap_or_default() {
        "Earthlike body" => "Earth-like world",
        "High metal content body" => "High metal content",
        "Metal rich body" => "Metal-rich",
        "Rocky body" => "Rocky",
        "Rocky ice body" => "Rocky ice",
        "Icy body" => "Icy",
        "" => "Planet",
        other => other,
    };
    match terraform {
        Some(t) if t.eq_ignore_ascii_case("Terraformable") => format!("{kind} · terraformable"),
        _ => kind.to_string(),
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Approach {
    /// The body's name without the system's.
    pub body: String,
    /// Gravity, atmosphere, temperature ("0.31 g · thin ammonia · 162 K").
    pub conditions: Vec<String>,
    pub bio_signals: u32,
    /// The genera found there (the surface scanner names them), and whether each is analysed.
    pub genera: Vec<Chip>,
    /// What its biology is likely worth, and whether the first-logged bonus (×5) is likely.
    pub value: i64,
    pub bonus: bool,
    /// Where to land: the nearest place known on this body.
    pub target: Option<Target>,
    /// Mapping it with the surface scanner, and what it's worth mapped.
    pub mapping: bool,
    pub mapped_value: i64,
}

/// A place on the surface: how far, the compass bearing, and how far to turn from your heading.
#[derive(Debug, Clone, PartialEq)]
pub struct Target {
    pub label: String,
    pub dist_m: u32,
    pub bearing: u16,
    pub turn: i16,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Sampling {
    pub species: String,
    pub value: Option<i64>,
    /// Samples taken, 1 to 3.
    pub stage: u8,
    pub range_m: Option<u32>,
    /// From the nearest earlier sample (None when no positions were recorded).
    pub nearest_m: Option<u32>,
    pub far_enough: Option<bool>,
    pub dial: Option<Dial>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Mining {
    /// The nearest deposit, what came out there, its own number and its mining location's number.
    pub deposit: Option<Target>,
    pub commodity: String,
    pub number: Option<u32>,
    pub location: Option<u32>,
    pub ship: Option<Target>,
    pub landing: Option<Target>,
    pub dial: Dial,
    /// Tonnes in the Rhino's hold, when its cargo list and Status.json agree ([`rhino_hold`]). Its size isn't written
    /// anywhere.
    pub hold_t: Option<u32>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Trade {
    /// The carrier's name as the navigation panel lists it, or the station's.
    pub name: String,
    /// A carrier's callsign: the navigation panel lists carriers by it.
    pub callsign: Option<String>,
    pub presence: Presence,
    /// You buy there (the pin is a seller), or sell.
    pub buy: bool,
    pub commodity: String,
    pub tonnes: Option<i64>,
    pub price: i64,
    /// How old the price is: when it was pinned.
    pub age_secs: i64,
    /// The next stop of the route: its system and the jumps to it.
    pub then: Option<(String, u32)>,
}

/// A market pinned in another system: where to go, and what for.
#[derive(Debug, Clone, PartialEq)]
pub struct Pinned {
    pub buy: bool,
    pub commodity: String,
    /// The station, or a carrier's callsign.
    pub station: String,
    /// Where it was pinned: a carrier may have jumped since.
    pub system: String,
    pub carrier: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Docked {
    pub station: String,
    pub system: String,
    pub market_id: u64,
    /// Exobiology data this station buys (Vista Genomics), with the bonuses expected.
    pub exobio: i64,
    /// Exploration data it buys (Universal Cartographics).
    pub carto: i64,
    /// Pinned orders here: (you buy, commodity, price).
    pub orders: Vec<(bool, String, i64)>,
}

impl Docked {
    fn has_news(&self) -> bool {
        self.exobio > 0 || self.carto > 0 || !self.orders.is_empty()
    }
}

/// A carrier's jump: its countdown, or the cooldown after it.
#[derive(Debug, Clone, PartialEq)]
pub struct CarrierJump {
    /// Where it jumps to, or (cooling down) where it jumped.
    pub to: String,
    /// Unix seconds: the departure, and when it can jump again (the departure or arrival plus the game's usual
    /// cooldown, [`nexus_model::carrier::timing::COOLDOWN_SECS`]: a fixed figure, the journal doesn't write it).
    pub departs: i64,
    pub ready: i64,
    /// Jumped: the cooldown runs.
    pub cooling: bool,
    /// Counted from the departure (the journal didn't see the arrival): the cooldown ends a little later.
    pub estimated: bool,
    /// The squadron's carrier, not your own.
    pub squadron: bool,
    /// Both carriers have a timer: the island says which one this is.
    pub both: bool,
}

impl CarrierJump {
    /// Which carrier, in a word: "Carrier" when there's only one, else "Your carrier" or "Squadron".
    fn whose(&self) -> &'static str {
        match (self.both, self.squadron) {
            (false, _) => "Carrier",
            (true, false) => "Your carrier",
            (true, true) => "Squadron",
        }
    }

    /// The time that counts down now: to the departure, or to the end of the cooldown.
    fn left(&self, now: i64) -> i64 {
        if self.cooling { self.ready - now } else { self.departs - now }
    }

    /// The countdown as the island says it: "≈" before a cooldown counted from the departure.
    fn clock(&self, now: i64) -> String {
        let approx = if self.cooling && self.estimated { "≈" } else { "" };
        format!("{approx}{}", countdown(self.left(now)))
    }
}

/// What [`Inputs::read`] needs besides the model.
pub struct Sources<'a> {
    pub route: Option<&'a PlannedRoute>,
    pub pins: &'a [Pin],
    pub mining: &'a MiningPrefs,
    /// The system Copy next system put on the clipboard after the last jump (None with the switch off): the island says
    /// "on your clipboard" only for that one.
    pub copied: Option<&'a str>,
    /// A body worth at least this (mapped) makes an arrival worth opening the island for.
    pub high_value: i64,
    /// Unix seconds.
    pub now: i64,
    /// The surface compass's call, while it guides (compass.rs).
    pub compass: Option<&'a CompassView>,
}

impl Inputs {
    pub fn read(gs: &GameState, src: &Sources<'_>) -> Inputs {
        let context = Context::of(gs);
        let here = position(gs);
        let mut carriers = read_carriers(gs, src.now).into_iter();
        Inputs {
            jump: read_jump(gs, src),
            arrival: read_arrival(gs, src.high_value),
            approach: read_approach(gs, &context, src.mining, here),
            sampling: read_sampling(gs, &context, here),
            mining: read_mining(gs, src.mining),
            trade: read_trade(gs, src),
            pinned: src.pins.iter().find(|p| !p.system.is_empty() && !p.system.eq_ignore_ascii_case(&gs.location.system)).map(|p| Pinned {
                buy: !p.sell_here,
                commodity: p.name.clone(),
                station: if p.carrier { p.station.trim().to_ascii_uppercase() } else { p.station.clone() },
                system: p.system.clone(),
                carrier: p.carrier,
            }),
            docking: gs.location.docking.as_ref().map(|d| Pad { station: d.station.clone(), number: d.pad }),
            docked: read_docked(gs, src.pins),
            carrier: carriers.next(),
            other_carrier: carriers.next(),
            compass: src.compass.cloned(),
            now: src.now,
            context,
        }
    }
}

/// Where the commander is on the body (Status.json): latitude and longitude, the body's radius, the heading.
#[derive(Clone, Copy)]
struct Here {
    pos: (f64, f64),
    radius_m: f64,
    heading: f64,
}

fn position(gs: &GameState) -> Option<Here> {
    let st = gs.status.as_ref()?;
    Some(Here { pos: st.lat_lon()?, radius_m: st.planet_radius.filter(|r| *r > 0.0)?, heading: st.heading.unwrap_or(0.0) })
}

/// Degrees to turn from `heading` to face `bearing`: −180 to 180, clockwise positive.
fn turn(bearing: f64, heading: f64) -> i16 {
    ((bearing - heading + 540.0).rem_euclid(360.0) - 180.0).round() as i16
}

fn target(label: String, dist_m: f64, bearing: f64, heading: f64) -> Target {
    Target { label, dist_m: dist_m.round().clamp(0.0, f64::from(u32::MAX)) as u32, bearing: (bearing.round() as i64).rem_euclid(360) as u16, turn: turn(bearing, heading) }
}

fn read_jump(gs: &GameState, src: &Sources<'_>) -> Option<Jump> {
    let loc = &gs.location;
    // A route planned for the ship: a carrier's plan says nothing about the ship's jumps.
    let route = ship_route(src);
    let (next, jumps, neutron_in) = match route {
        Some(p) => summarise_planned(gs, p),
        None => summarise(gs.route_remaining().iter().map(|h| (h.star_system.as_str(), h.star_class.as_str(), 1, h.star_class == "N"))),
    };
    let fsd = loc.fsd_target.as_ref().filter(|t| !t.name.is_empty() && t.system_address != loc.system_address);
    let (system, star_class) = match (fsd, next) {
        (Some(t), _) => (t.name.clone(), t.star_class.clone()),
        (None, Some((s, c))) => (s.to_string(), c.to_string()),
        (None, None) => (String::new(), String::new()),
    };
    let arriving = gs.jumping_to().map(|(s, c)| (s.to_string(), c.to_string()));
    if system.is_empty() && arriving.is_none() {
        return None;
    }
    // Riding a taxi, a dropship or another commander's ship, their own tank isn't the one jumping.
    let fuel = gs.fleet.current().filter(|s| s.fuel_main_capacity > 0.0 && !loc.riding()).map(|s| (gs.fleet.fuel_main / s.fuel_main_capacity * 100.0).round().clamp(0.0, 100.0) as u8);
    // Where the route ends: every stop of the game's route has its position, a planned one's usually does.
    let last = match route {
        Some(p) => p.remaining().last().map(|w| (w.system.as_str(), w.pos)),
        None => gs.route_remaining().last().map(|h| (h.star_system.as_str(), Some(h.star_pos))),
    };
    let destination = last.filter(|(s, _)| !s.is_empty()).map(|(s, pos)| Destination {
        system: s.to_string(),
        tenths_ly: pos.zip(loc.star_pos).map(|(a, b)| (nexus_model::location::distance(a, b) * 10.0).round().clamp(0.0, f64::from(u32::MAX)) as u32),
    });
    // The stops after the system the island names: in hyperspace the one being jumped to (the game has already moved the
    // FSD's target on to the hop after it, before the arrival), else the FSD's target or the route's next stop. The
    // game's route first: its hops are the jumps the ship makes, where a planned route's stops can be several jumps
    // apart, and the FSD's target is the game's next hop, rarely a planned stop. Then a route planned for the ship (a
    // carrier's plan is left out above).
    let shown = arriving.as_ref().map_or(system.as_str(), |(s, _)| s.as_str());
    let game: Vec<Stop> = gs.route_remaining().iter().take(32).map(|h| Stop { system: h.star_system.clone(), scoopable: (!h.star_class.is_empty()).then(|| is_scoopable(&h.star_class)), star_class: h.star_class.clone(), jumps: 1 }).collect();
    let mut ahead = ahead_of(&game, shown);
    if ahead.is_empty()
        && let Some(p) = route
    {
        let planned: Vec<Stop> = p
            .remaining()
            .iter()
            .take(32)
            .map(|w| {
                let class = w.star_class.clone().unwrap_or_default();
                Stop { scoopable: w.scoopable.or_else(|| (!class.is_empty()).then(|| is_scoopable(&class))), star_class: class, system: w.system.clone(), jumps: w.jumps.max(1) }
            })
            .collect();
        ahead = ahead_of(&planned, shown);
    }
    Some(Jump {
        on_clipboard: src.copied.is_some_and(|c| c.eq_ignore_ascii_case(&system)) && next.is_some_and(|(s, _)| s.eq_ignore_ascii_case(&system)),
        jumps_left: (jumps > 0).then_some(jumps).or_else(|| fsd.and_then(|t| t.remaining_jumps)),
        neutron_in,
        system,
        star_class,
        fuel,
        arriving,
        destination,
        ahead,
    })
}

/// The route planned on Navigation, when it's for the ship (not a fleet carrier's jumps).
fn ship_route<'a>(src: &Sources<'a>) -> Option<&'a PlannedRoute> {
    src.route.filter(|p| p.carrier().is_none())
}

/// The stops after `next` on the route, at most [`AHEAD`]: none when `next` (the FSD's target) isn't on it, since the
/// route then says nothing about what comes after it.
fn ahead_of(stops: &[Stop], next: &str) -> Vec<Stop> {
    match stops.iter().position(|s| s.system.eq_ignore_ascii_case(next)) {
        Some(i) => stops.iter().skip(i + 1).take(AHEAD).cloned().collect(),
        None => Vec::new(),
    }
}

/// A distance in light years: "9.8 ly", "231 ly", "1,234 ly".
fn ly_words(ly: f64) -> String {
    if ly < 100.0 { format!("{ly:.1} ly") } else { format!("{} ly", group_digits(ly.round() as i64)) }
}

/// Live jumps remaining to `target`: if the game's plotted route passes through `target`, its live hop count; else 1
/// when the FSD already targets `target` directly; otherwise the planned leg's jump count.
fn active_leg_jumps(gs: &GameState, target: &str, planned_jumps: u32) -> u32 {
    if let Some(i) = gs.route_remaining().iter().position(|h| h.star_system.eq_ignore_ascii_case(target)) {
        return (i + 1) as u32;
    }
    if gs.location.fsd_target.as_ref().is_some_and(|t| t.name.eq_ignore_ascii_case(target) && t.system_address != gs.location.system_address) {
        return 1;
    }
    planned_jumps.max(1)
}

/// Summarises a planned route using the game's live hops for the active leg to the first waypoint when the commander
/// has plotted a route through it (so jumps left and "Neutron in N" count down on every intermediate jump instead of
/// staying frozen at the planned leg's initial count).
fn summarise_planned<'a>(gs: &'a GameState, p: &'a PlannedRoute) -> (Option<(&'a str, &'a str)>, u32, Option<u32>) {
    let Some((first, rest)) = p.remaining().split_first() else {
        return (None, 0, None);
    };
    let tail = rest.iter().map(|w| (w.system.as_str(), w.star_class.as_deref().unwrap_or_default(), w.jumps.max(1), w.neutron));
    let game = gs.route_remaining();
    if let Some(i) = game.iter().position(|h| h.star_system.eq_ignore_ascii_case(&first.system)) {
        let before = game[..i].iter().map(|h| (h.star_system.as_str(), h.star_class.as_str(), 1, h.star_class == "N"));
        let first_class = first.star_class.as_deref().filter(|s| !s.is_empty()).unwrap_or(game[i].star_class.as_str());
        let first_stop = std::iter::once((first.system.as_str(), first_class, 1, first.neutron || game[i].star_class == "N"));
        summarise(before.chain(first_stop).chain(tail))
    } else {
        let first_jumps = active_leg_jumps(gs, &first.system, first.jumps);
        let first_stop = std::iter::once((first.system.as_str(), first.star_class.as_deref().unwrap_or_default(), first_jumps, first.neutron));
        summarise(first_stop.chain(tail))
    }
}

/// The route ahead from its stops (system, star class, jumps to it, neutron): the next stop, the jumps left, and the
/// jumps to the first neutron star.
fn summarise<'a>(stops: impl Iterator<Item = (&'a str, &'a str, u32, bool)>) -> (Option<(&'a str, &'a str)>, u32, Option<u32>) {
    let (mut next, mut jumps, mut neutron) = (None, 0, None);
    for (system, class, n, is_neutron) in stops {
        if next.is_none() {
            next = Some((system, class));
        }
        jumps += n;
        if is_neutron && neutron.is_none() {
            neutron = Some(jumps);
        }
    }
    (next, jumps, neutron)
}

fn read_arrival(gs: &GameState, high_value: i64) -> Option<Arrival> {
    let sys = gs.exploration.current_system().filter(|s| s.address == gs.location.system_address)?;
    let (mut valuable, mut first) = (false, false);
    let mut highlights: Vec<String> = Vec::new();
    let mut to_map: Vec<WorthMapping> = Vec::new();
    let mut bio: Vec<BioBody> = Vec::new();
    for b in sys.bodies.values() {
        if b.bio_signals > 0 {
            bio.push(BioBody { body: b.short_name(&sys.name).to_string(), signals: b.bio_signals, done: b.bio_done() });
        }
        if !b.has_scan {
            continue;
        }
        // As `SystemScan::fully_explored` counts what's left to map.
        if b.is_mappable() && !b.mapped && b.value.mapped >= high_value {
            to_map.push(WorthMapping { body: b.short_name(&sys.name).to_string(), kind: planet_words(b.planet_class.as_deref(), b.terraform_state.as_deref()), value: b.value.mapped });
        }
        valuable |= b.value.mapped.max(b.value.current) >= high_value;
        first |= b.first_discovery();
        let kind = match b.planet_class.as_deref() {
            Some("Earthlike body") => "Earth-like world",
            Some("Water world") => "Water world",
            Some("Ammonia world") => "Ammonia world",
            _ => continue,
        };
        if !highlights.iter().any(|h| h == kind) {
            highlights.push(kind.to_string());
        }
    }
    Some(Arrival {
        system_address: sys.address,
        system: sys.name.clone(),
        scanned: sys.scanned_bodies() as u32,
        total: sys.fss_body_count,
        value: sys.potential_value(),
        worth_it: valuable || !bio.is_empty() || first || !highlights.is_empty(),
        bio: {
            sort_bio(&mut bio);
            bio
        },
        first_discovery: first,
        highlights,
        to_map: {
            to_map.sort_by(|a, b| b.value.cmp(&a.value).then_with(|| a.body.cmp(&b.body)));
            to_map
        },
        complete: sys.all_bodies_found,
    })
}

fn read_approach(gs: &GameState, c: &Context, prefs: &MiningPrefs, here: Option<Here>) -> Option<Approach> {
    let body_ref = c.body.as_ref()?;
    let loc = &gs.location;
    let sys = gs.exploration.systems.get(&loc.system_address);
    let body = sys.and_then(|s| body_ref.id.and_then(|id| s.bodies.get(&id)).or_else(|| s.bodies.values().find(|b| b.name == body_ref.name)));
    let short = body_ref.name.strip_prefix(loc.system.as_str()).map(str::trim).filter(|s| !s.is_empty()).unwrap_or(&body_ref.name).to_string();
    let mut conditions = Vec::new();
    let gravity = body.and_then(|b| b.gravity_g()).or_else(|| gs.status.as_ref().and_then(|s| s.gravity));
    if let Some(g) = gravity {
        conditions.push(format!("{g:.2} g"));
    }
    let atmosphere = body.and_then(|b| b.atmosphere.as_deref()).map(|a| a.trim().trim_end_matches(" atmosphere").to_string()).filter(|a| !a.is_empty() && !a.eq_ignore_ascii_case("no"));
    conditions.extend(atmosphere);
    if let Some(t) = body.and_then(|b| b.temperature_k) {
        conditions.push(format!("{t:.0} K"));
    }
    let populated = loc.info.population > 0;
    let bonus = body.is_some_and(|b| nexus_data::bio_predict::first_logged_bonus_likely(b.was_footfalled, populated, None));
    let genera = body
        .map(|b| b.genuses.iter().map(|g| Chip { text: g.clone(), done: b.organics.iter().any(|o| o.analysed && o.genus.eq_ignore_ascii_case(g)) }).collect())
        .unwrap_or_default();
    Some(Approach {
        body: short,
        conditions,
        bio_signals: body.map_or(0, |b| b.bio_signals),
        genera,
        value: body.map_or(0, |b| b.predicted_value(bonus)),
        bonus,
        target: here.and_then(|h| landing_target(gs, prefs, body_ref.id, h)),
        mapping: c.focus == GuiFocus::Saa,
        mapped_value: body.map_or(0, |b| b.value.mapped),
    })
}

/// Where to land on the body: the settlement you're approaching, the nearest deposit the Rhino refined at, or where the
/// ship set down by a mining location last time.
fn landing_target(gs: &GameState, prefs: &MiningPrefs, body_id: Option<u32>, h: Here) -> Option<Target> {
    let loc = &gs.location;
    let at = |label: String, p: (f64, f64)| target(label, surface_distance(h.pos, p, h.radius_m), surface_bearing(h.pos, p), h.heading);
    if let (Some(name), Some(p)) = (&loc.settlement, loc.settlement_pos) {
        return Some(at(name.clone(), p));
    }
    let body_id = body_id?;
    let on_body = |sa: u64, b: u32| sa == loc.system_address && b == body_id;
    let deposit = prefs
        .deposits
        .iter()
        .filter(|d| on_body(d.system_address, d.body_id))
        .map(|d| (surface_distance(h.pos, (d.lat, d.lon), h.radius_m), d))
        .min_by(|a, b| a.0.total_cmp(&b.0));
    if let Some((_, d)) = deposit {
        let what = d.commodities.first().cloned().unwrap_or_else(|| "Mining".into());
        let label = match d.location {
            Some(n) => format!("{what} deposit · location {n}"),
            None => format!("{what} deposit"),
        };
        return Some(at(label, (d.lat, d.lon)));
    }
    gs.mining.sites.values().filter(|s| on_body(s.key.system_address, s.key.body_id)).filter_map(|s| s.landings.last().map(|p| (s.last, *p))).max_by_key(|(t, _)| t.0).map(|(_, p)| at("Your last landing here".into(), p))
}

fn read_sampling(gs: &GameState, c: &Context, here: Option<Here>) -> Option<Sampling> {
    let cur = gs.exobio.current.as_ref()?;
    let range = cur.colony_range_m;
    // The samples are latitudes and longitudes on their own body: on another (the species left unfinished on A 1,
    // landed on A 2) they measure nothing, so the count shows without distances or the dial.
    let elsewhere = cur.system_address != gs.location.system_address || c.body.as_ref().is_some_and(|b| b.id.map_or(b.name != cur.body_name, |id| id != cur.body_id));
    let here = here.filter(|_| !elsewhere);
    let near = here.filter(|_| !cur.points.is_empty()).and_then(|h| cur.nearest_sample_m(h.pos, h.radius_m).map(|d| (h, d)));
    let dial = near.map(|(h, _)| {
        let r = f64::from(range.unwrap_or(100));
        // Earlier samples in metres on the local tangent plane (x east, y north).
        let pts: Vec<(f64, f64)> = cur
            .points
            .iter()
            .map(|p| ((p.lon - h.pos.1).to_radians() * h.radius_m * h.pos.0.to_radians().cos(), (p.lat - h.pos.0).to_radians() * h.radius_m))
            .collect();
        let max_d = pts.iter().map(|(x, y)| x.hypot(*y) + r).fold(r * 1.5, f64::max);
        let (sin, cos) = h.heading.to_radians().sin_cos();
        let marks = pts
            .iter()
            .map(|&(x, y)| DialMark {
                x: hundredths((x * cos - y * sin) / max_d),
                y: hundredths((x * sin + y * cos) / max_d),
                kind: DialKind::Sample { range: (r / max_d * 100.0).round().clamp(1.0, 100.0) as u8, close: x.hypot(y) < r },
            })
            .collect();
        Dial { rings: 2, north: north(h.heading), marks }
    });
    Some(Sampling {
        species: cur.species.clone(),
        value: cur.value,
        stage: cur.stage,
        range_m: range,
        nearest_m: near.map(|(_, d)| d.round() as u32),
        far_enough: near.and_then(|(_, d)| range.map(|r| d >= f64::from(r))),
        dial,
    })
}

fn hundredths(v: f64) -> i16 {
    (v * 100.0).round().clamp(-150.0, 150.0) as i16
}

/// Where north is on a dial turned to `heading`: degrees clockwise from up.
fn north(heading: f64) -> i16 {
    turn(0.0, heading)
}

fn read_mining(gs: &GameState, prefs: &MiningPrefs) -> Option<Mining> {
    let v = crate::pages::mining::radar_view(gs, prefs)?;
    let nearest = |kind: MarkKind| v.marks.iter().filter(|m| m.kind == kind).min_by(|a, b| a.dist_m.total_cmp(&b.dist_m));
    let deposit = nearest(MarkKind::Deposit);
    let as_target = |m: &crate::pages::mining::Mark, label: &str| target(label.to_string(), m.dist_m, m.bearing, v.heading);
    let scale = crate::pages::mining::RadarScale::of(&v);
    let marks = v
        .marks
        .iter()
        .map(|m| {
            let a = (m.bearing - v.heading).to_radians();
            let kind = match m.kind {
                MarkKind::Deposit => DialKind::Deposit { nearest: deposit.is_some_and(|d| std::ptr::eq(d, m)), number: m.number },
                MarkKind::Ship => DialKind::Ship,
                MarkKind::Landing => DialKind::Landing,
            };
            DialMark { x: hundredths(a.sin() * scale.at(m.dist_m)), y: hundredths(a.cos() * scale.at(m.dist_m)), kind }
        })
        .collect();
    Some(Mining {
        deposit: deposit.map(|d| as_target(d, &d.tag)),
        commodity: deposit.map(|d| d.tag.clone()).unwrap_or_default(),
        number: deposit.and_then(|d| d.number),
        location: deposit.and_then(|d| d.location),
        ship: nearest(MarkKind::Ship).map(|m| as_target(m, "Ship")),
        landing: nearest(MarkKind::Landing).map(|m| as_target(m, "Landed")),
        dial: Dial { rings: 3, north: north(v.heading), marks },
        hold_t: rhino_hold(gs),
    })
}

/// Tonnes in the Rhino's hold: its own cargo list (the game's SRV cargo, as Cargo.json writes it), shown only while
/// Status.json's figure for the vehicle you're in agrees with it. The list alone can be from an earlier drive; the
/// Status figure alone can be the ship's for a moment after you board or deploy.
fn rhino_hold(gs: &GameState) -> Option<u32> {
    let srv = &gs.inventory.srv_cargo;
    let status = gs.status.as_ref()?.cargo.filter(|t| t.is_finite() && *t >= 0.0)?;
    let listed = srv.total();
    (srv.updated.0 > 0 && (status.round() as i64) == listed).then(|| u32::try_from(listed).unwrap_or(u32::MAX))
}

fn read_trade(gs: &GameState, src: &Sources<'_>) -> Option<Trade> {
    if src.pins.is_empty() {
        return None;
    }
    let loc = &gs.location;
    let listed = carriers_here(gs);
    let pin = src.pins.iter().find(|p| p.system.eq_ignore_ascii_case(&loc.system) || (p.carrier && presence(&listed, &p.station) == Presence::Here))?;
    let (name, callsign, presence) = if pin.carrier {
        let cs = pin.station.trim().to_ascii_uppercase();
        let signal = listed.iter().find(|(_, c)| *c == cs).and_then(|(s, _)| s.trim().rsplit_once(char::is_whitespace)).map(|(name, _)| name.trim().to_string()).filter(|s| !s.is_empty());
        (signal.unwrap_or_else(|| "Fleet carrier".into()), Some(cs), presence(&listed, &pin.station))
    } else {
        (pin.station.clone(), None, Presence::Here)
    };
    let tonnes = if pin.sell_here {
        Some(gs.inventory.cargo.count(&pin.symbol)).filter(|n| *n > 0)
    } else {
        let free = gs.fleet.current().map(|s| i64::from(s.cargo_capacity) - gs.inventory.cargo.total()).filter(|f| *f > 0);
        Some(free.map_or(pin.qty, |f| f.min(pin.qty))).filter(|n| *n > 0)
    };
    let then = ship_route(src).and_then(|r| {
        r.remaining()
            .iter()
            .find(|w| !w.system.eq_ignore_ascii_case(&loc.system))
            .map(|w| (w.system.clone(), active_leg_jumps(gs, &w.system, w.jumps)))
    });
    Some(Trade {
        name,
        callsign,
        presence,
        buy: !pin.sell_here,
        commodity: pin.name.clone(),
        tonnes,
        price: pin.price,
        age_secs: (src.now - pin.pinned_unix).max(0),
        then,
    })
}

fn read_docked(gs: &GameState, pins: &[Pin]) -> Option<Docked> {
    let loc = &gs.location;
    let st = loc.station.as_ref().filter(|_| loc.docked)?;
    Some(Docked {
        station: st.name.clone(),
        system: loc.system.clone(),
        market_id: st.market_id,
        exobio: if st.has_service("vistagenomics") { gs.exobio.unsold_value() } else { 0 },
        carto: if st.has_service("exploration") { gs.exploration.unsold_value() } else { 0 },
        orders: pins.iter().filter(|p| p.market_id == st.market_id).map(|p| (!p.sell_here, p.name.clone(), p.price)).take(2).collect(),
    })
}

/// The carriers' countdowns and cooldowns: the latest departure's cooldown first (the island opens for it), then the
/// countdown that ends first. With two, the island shows the first and the other beside it, so neither hides the other.
fn read_carriers(gs: &GameState, now: i64) -> Vec<CarrierJump> {
    let t = Timestamp(now);
    let mut timers: Vec<CarrierJump> = gs
        .carriers(t)
        .into_iter()
        .filter_map(|(kind, c)| {
            let squadron = kind == CarrierKind::Squadron;
            match c.jump_timer(t)? {
                JumpTimer::Countdown { to, departs: Some(d), .. } => Some(CarrierJump { to, departs: d.0, ready: d.0 + COOLDOWN_SECS, cooling: false, estimated: true, squadron, both: false }),
                JumpTimer::Cooldown { at, ready, estimated, .. } => Some(CarrierJump { to: at, departs: ready.0 - COOLDOWN_SECS, ready: ready.0, cooling: true, estimated, squadron, both: false }),
                JumpTimer::Countdown { departs: None, .. } => None,
            }
        })
        .collect();
    timers.sort_by_key(|c| (!c.cooling, if c.cooling { -c.departs } else { c.departs }, c.squadron));
    let both = timers.len() > 1;
    for c in &mut timers {
        c.both = both;
    }
    timers
}

// ---------------------------------------------------------------------------------------------
// When the island opens

/// How long the island stays open after each kind of moment, in seconds.
const OPEN_ARRIVAL: f64 = 5.0;
const OPEN_SAMPLE: f64 = 3.0;
const OPEN_MINING: f64 = 4.0;
const OPEN_DOCKED: f64 = 6.0;
const OPEN_TRADE: f64 = 5.0;
const OPEN_ALERT: f64 = 4.0;
const OPEN_CARRIER: f64 = 5.0;
/// A new call from the surface compass.
const OPEN_CALL: f64 = 5.0;
/// The planets worth mapping, when the FSS closes: long enough to read the list.
const OPEN_LIST: f64 = 8.0;
/// It opens by itself at most once every this many seconds.
const OPEN_GAP: f64 = 2.0;
/// An alert held while a cockpit panel or the station's menus are open is dropped once it has waited this long.
const HELD_AT_MOST: f64 = 45.0;
/// Within this of a deposit, you've reached it.
const AT_DEPOSIT_M: u32 = 150;

/// The island's breathing: it opens for a moment's trigger (a sample taken, an arrival worth it, docking, an alert)
/// and settles back after a few seconds, except for moments that last (the galaxy map, the FSS, an approach).
#[derive(Debug, Default)]
pub struct Rhythm {
    seen: Seen,
    /// The island opens for this moment from the first time to the second.
    open: Option<(Moment, f64, f64)>,
    /// When it last opened by itself.
    last_open: Option<f64>,
    /// Alerts waiting their turn, oldest first, with when the island first saw them waiting (its clock).
    queue: VecDeque<(Alert, Option<f64>)>,
    /// The alert showing, until then.
    showing: Option<(Alert, f64)>,
}

/// What opened the island last, so the same thing doesn't open it twice.
#[derive(Debug, Default)]
struct Seen {
    activity: Option<Activity>,
    arrival: Option<u64>,
    /// The species being sampled, its stage, and whether you were far enough.
    sample: Option<(String, u8, Option<bool>)>,
    at_deposit: bool,
    facing_ship: bool,
    docked: Option<u64>,
    /// Each carrier's timer, your own and then the squadron's: cooling down or not.
    carrier_cooling: [Option<bool>; 2],
    /// The system whose planets worth mapping the island has opened for.
    listed: Option<u64>,
    /// The surface compass's last call.
    call: Option<nexus_model::compass::call::Kind>,
    /// The first look has been taken: what was already so then (the system you're in, the station you're docked at,
    /// a sample under way, when Elite Nexus starts or the overlay is switched on) opens nothing.
    primed: bool,
}

/// Alerts the island opens for (and XSOverlay shows): the important ones, except sampling progress (the Sampling
/// moment says it).
pub fn worth_showing(a: &Alert) -> bool {
    match a.priority {
        Priority::Critical | Priority::High => true,
        Priority::Normal => a.kind != AlertKind::Exobiology,
        Priority::Low => false,
    }
}

impl Rhythm {
    /// An alert the app raised: the island opens for it when it's worth it, in turn.
    pub fn alert(&mut self, a: &Alert) {
        if worth_showing(a) {
            if self.queue.len() >= 3 {
                self.queue.pop_front();
            }
            self.queue.push_back((a.clone(), None));
        }
    }

    /// The island for these inputs at `t` seconds (any steady clock). `keep_minimal` ("Keep it when idle"): when idle,
    /// the next jump or a pinned market ([`idle_card`]), else an empty capsule, instead of nothing.
    pub fn view(&mut self, i: &Inputs, keep_minimal: bool, t: f64) -> IslandView {
        let c = &i.context;
        if !c.in_game() {
            self.queue.clear();
            self.showing = None;
            self.open = None;
            self.seen.activity = Some(c.activity);
            return quiet(keep_minimal);
        }
        // Kept when idle, the island keeps something worth seeing rather than an empty capsule.
        let card = main_card(i).or_else(|| if keep_minimal { idle_card(i) } else { None });
        self.watch(i, card.as_ref().map(|c| c.moment), t);
        if self.showing.as_ref().is_some_and(|(_, until)| t >= *until) {
            self.showing = None;
        }
        for (_, at) in self.queue.iter_mut() {
            at.get_or_insert(t);
        }
        if c.danger {
            self.queue.retain(|(a, _)| a.priority == Priority::Critical);
        }
        // A cockpit panel keeps the island small: alerts wait for it to close rather than run out unseen (docking is
        // usually requested from the left panel, so its answer comes while that panel is open).
        let held = c.in_panel() && !c.danger;
        // But not for minutes (trading in the station's menus): what waited longer than that is old news when the panel
        // closes, except a critical alert and the docking answer the hold is for.
        if !held {
            self.queue.retain(|(a, at)| at.is_none_or(|at| t - at < HELD_AT_MOST) || a.priority == Priority::Critical || a.topics().any(|tp| tp == nexus_model::Topic::Docking));
        }
        let may_open = self.last_open.is_none_or(|l| t - l >= OPEN_GAP);
        if self.showing.is_none() && may_open && !held && let Some((a, _)) = self.queue.pop_front() {
            self.showing = Some((a, t + OPEN_ALERT));
            self.last_open = Some(t);
        }
        let mut next = [self.showing.as_ref().map(|(_, until)| *until), self.open.map(|(_, from, until)| if from > t { from } else { until }).filter(|u| *u > t)].into_iter().flatten().fold(None, |a: Option<f64>, b| Some(a.map_or(b, |a| a.min(b))));
        // Held alerts wait for the panel to close, which changes the inputs anyway.
        if !self.queue.is_empty() && !held {
            let gap = self.last_open.map_or(t, |l| l + OPEN_GAP);
            let due = self.showing.as_ref().map_or(gap, |(_, until)| until.max(gap));
            next = Some(next.map_or(due, |n| n.min(due)));
        }
        if c.danger {
            // Gone in danger, except a critical alert.
            return match &self.showing {
                Some((a, _)) if a.priority == Priority::Critical => expanded(alert_card(a), next),
                _ => IslandView { next_change: next, ..IslandView::default() },
            };
        }
        // A cockpit panel or the station's menus: the capsule keeps its words (it's no taller than an empty one), but it
        // doesn't open, and alerts wait for the panel to close.
        let in_panel = c.in_panel();
        if !in_panel && let Some((a, _)) = &self.showing {
            return expanded(alert_card(a), next);
        }
        let Some(card) = card else { return IslandView { next_change: next, ..quiet(keep_minimal) } };
        let opened = self.open.is_some_and(|(m, from, until)| m == card.moment && (from..until).contains(&t));
        // Beside a body's card, a market pinned in this system; beside one carrier's card, the other's timer; else a
        // carrier's countdown (before a cooldown: what's still to come).
        let side = match (card.moment, &i.trade) {
            (Moment::Approach, Some(t)) => Some(trade_side(t)),
            (Moment::Carrier, _) => i.other_carrier.as_ref().map(|cj| carrier_side(cj, i.now)),
            _ => [&i.carrier, &i.other_carrier].into_iter().flatten().find(|c| !c.cooling).or(i.carrier.as_ref()).map(|cj| carrier_side(cj, i.now)),
        };
        let call_open = card.moment == Moment::Compass && i.compass.as_ref().is_some_and(call_lasts);
        if !in_panel && card.expanded.is_some() && (lasting(c, card.moment) || opened || call_open) {
            let side = open_side(card.moment, side);
            return IslandView { side, ..expanded(card, next) };
        }
        IslandView { moment: Some(card.moment), size: Size::Compact, compact: Some(card.compact), expanded: None, side, next_change: next }
    }

    /// Opens the island for the moments that just happened, when the moment is the island's card (`shown`): an opening
    /// for another moment would open the island on something else.
    fn watch(&mut self, i: &Inputs, shown: Option<Moment>, t: f64) {
        let c = &i.context;
        let first = !std::mem::replace(&mut self.seen.primed, true);
        let mut listed_now = false;
        let mut open: Option<(Moment, f64)> = None;
        let mut offer = |moment: Moment, secs: f64| {
            let take = shown == Some(moment);
            if take {
                open = Some((moment, secs));
            }
            take
        };
        if let Some(a) = i.arrival.as_ref().filter(|a| a.worth_it)
            && self.seen.arrival != Some(a.system_address)
        {
            self.seen.arrival = Some(a.system_address);
            offer(Moment::Arrival, OPEN_ARRIVAL);
        }
        // Every body found, outside the FSS (as it closes, or found some other way): the planets worth mapping and the
        // bodies with biology still to do, once per system, when the island can show them.
        if let Some(a) = i.arrival.as_ref().filter(|a| a.complete && (!a.to_map.is_empty() || a.bio.iter().any(|b| !b.done)))
            && c.focus != GuiFocus::Fss
            && self.seen.listed != Some(a.system_address)
            && offer(Moment::Arrival, OPEN_LIST)
        {
            self.seen.listed = Some(a.system_address);
            listed_now = true;
        }
        match &i.sampling {
            Some(s) => {
                let was = self.seen.sample.replace((s.species.clone(), s.stage, s.far_enough));
                let sampled = was.as_ref().is_none_or(|(sp, st, _)| *sp != s.species || *st != s.stage);
                let now_far = s.far_enough == Some(true) && was.as_ref().is_some_and(|(sp, st, far)| *sp == s.species && *st == s.stage && *far != Some(true));
                if (sampled || now_far) && s.stage > 0 {
                    offer(Moment::Sampling, OPEN_SAMPLE);
                }
            }
            None => self.seen.sample = None,
        }
        if let Some(m) = i.mining.as_ref().filter(|_| c.activity == Activity::Srv(Vehicle::Rhino)) {
            let at = m.deposit.as_ref().is_some_and(|d| d.dist_m <= AT_DEPOSIT_M);
            if at && !self.seen.at_deposit {
                offer(Moment::Mining, OPEN_MINING);
            }
            self.seen.at_deposit = at;
            // Heading back: facing the ship from afar (with some slack before it counts again).
            let facing = m.ship.as_ref().is_some_and(|s| s.dist_m >= 500 && if self.seen.facing_ship { s.turn.abs() <= 45 } else { s.turn.abs() <= 15 });
            if facing && !self.seen.facing_ship {
                offer(Moment::Mining, OPEN_MINING);
            }
            self.seen.facing_ship = facing;
        }
        match i.docked.as_ref().filter(|_| c.activity == Activity::Docked) {
            Some(d) => {
                if self.seen.docked != Some(d.market_id) && d.has_news() {
                    offer(Moment::Docked, OPEN_DOCKED);
                }
                self.seen.docked = Some(d.market_id);
            }
            None if c.activity != Activity::Docked => self.seen.docked = None,
            None => {}
        }
        // A carrier jumped: its cooldown starts (seen live; a cooldown already running at start doesn't open it). Each
        // carrier's own: one's cancelled countdown doesn't make the other's old cooldown look new.
        let mut timing = [false; 2];
        for cj in [&i.carrier, &i.other_carrier].into_iter().flatten() {
            let k = usize::from(cj.squadron);
            timing[k] = true;
            if self.seen.carrier_cooling[k].replace(cj.cooling) == Some(false) && cj.cooling {
                offer(Moment::Carrier, OPEN_CARRIER);
            }
        }
        for (seen, timing) in self.seen.carrier_cooling.iter_mut().zip(timing) {
            if !timing {
                *seen = None;
            }
        }
        // A new call from the surface compass (not a new figure for the same one).
        let kind = i.compass.as_ref().map(|v| v.call.kind);
        if kind.is_some() && kind != self.seen.call {
            offer(Moment::Compass, OPEN_CALL);
        }
        self.seen.call = kind;
        // Dropping out of supercruise where a pinned stop is.
        let dropped = self.seen.activity == Some(Activity::Supercruise) && c.activity == Activity::Space;
        if dropped && i.trade.is_some() {
            offer(Moment::Trade, OPEN_TRADE);
        }
        self.seen.activity = Some(c.activity);
        // The first look only takes note, except the list of planets worth mapping (shown once the system is complete).
        if first && !listed_now {
            open = None;
        }
        if let Some((moment, secs)) = open {
            // At most one opening every OPEN_GAP seconds: one that comes sooner opens when the gap is over.
            let from = self.last_open.map_or(t, |l| t.max(l + OPEN_GAP));
            self.open = Some((moment, from, from + secs));
            self.last_open = Some(from);
        }
    }
}

/// Moments that stay open while they last.
fn lasting(c: &Context, moment: Moment) -> bool {
    match moment {
        Moment::NextJump => matches!(c.activity, Activity::ChargingJump | Activity::Hyperspace) || c.focus == GuiFocus::GalaxyMap,
        Moment::Arrival => matches!(c.focus, GuiFocus::Fss | GuiFocus::SystemMap | GuiFocus::Orrery),
        Moment::Approach => matches!(c.activity, Activity::NearBody | Activity::Glide) && c.focus != GuiFocus::Saa,
        _ => false,
    }
}

/// The compass's calls that keep the island open while they last: the glide (seconds long, the eyes on the ground),
/// the count to going down and the way down, and data that stopped.
fn call_lasts(v: &CompassView) -> bool {
    use nexus_model::compass::call::Kind;
    v.phase == nexus_model::compass::Phase::Glide || matches!(v.call.kind, Kind::SlowDown | Kind::NoseDown | Kind::Steeper | Kind::Shallower | Kind::HoldSlope | Kind::NoPosition) || (v.call.kind == Kind::Hold && matches!(v.call.lead, nexus_model::compass::call::Lead::Countdown { secs, .. } if secs <= 30))
}

fn quiet(keep_minimal: bool) -> IslandView {
    IslandView { size: if keep_minimal { Size::Minimal } else { Size::Gone }, ..IslandView::default() }
}

/// The side capsule an open card keeps: over the game it shows only beside the small island, but VR's panel, which
/// never shrinks to it, shows it as a row of its own. Not beside a body's card, whose open card ends with the order.
fn open_side(moment: Moment, side: Option<Side>) -> Option<Side> {
    side.filter(|_| moment != Moment::Approach)
}

fn expanded(card: Card, next_change: Option<f64>) -> IslandView {
    IslandView { moment: Some(card.moment), size: Size::Expanded, compact: Some(card.compact), expanded: card.expanded, side: None, next_change }
}

// ---------------------------------------------------------------------------------------------
// The moments' words

struct Card {
    moment: Moment,
    compact: Compact,
    expanded: Option<Expanded>,
}

/// The moment for what the commander is doing.
fn main_card(i: &Inputs) -> Option<Card> {
    let c = &i.context;
    let jump = || i.jump.as_ref().map(|j| jump_card(j, c));
    let arrival = || i.arrival.as_ref().map(arrival_card);
    let worth = || i.arrival.as_ref().filter(|a| a.worth_it).map(arrival_card);
    let approach = || i.approach.as_ref().map(|a| approach_card(a, i.trade.as_ref()));
    let trade = || i.trade.as_ref().map(trade_card);
    let docking = || i.docking.as_ref().map(docking_card);
    let surface = || {
        i.sampling
            .as_ref()
            .map(sampling_card)
            .or_else(|| i.mining.as_ref().filter(|_| c.activity == Activity::Srv(Vehicle::Rhino)).map(mining_card))
            .or_else(approach)
    };
    // The surface compass's call comes first while it guides (on a body, or heading for one with places kept), but not
    // over the maps, the scanners or a jump.
    let guiding = matches!(c.activity, Activity::NearBody | Activity::Glide | Activity::Landed | Activity::Srv(_) | Activity::OnFootPlanet | Activity::Supercruise | Activity::Space)
        && !matches!(c.focus, GuiFocus::GalaxyMap | GuiFocus::Fss | GuiFocus::SystemMap | GuiFocus::Orrery | GuiFocus::Saa);
    if let Some(v) = i.compass.as_ref().filter(|_| guiding) {
        return Some(compass_card(v));
    }
    let card = match (c.activity, c.focus) {
        (Activity::ChargingJump | Activity::Hyperspace, _) | (_, GuiFocus::GalaxyMap) => jump(),
        (_, GuiFocus::Fss | GuiFocus::SystemMap | GuiFocus::Orrery) => arrival(),
        (Activity::Docked, _) => i.docked.as_ref().filter(|d| d.has_news()).map(docked_card),
        // A pad to find comes first; a surface port is approached near its body. The body's own card comes before a
        // market pinned in this system (which may not be on it: a pin doesn't say which body), which goes beside it.
        (Activity::NearBody | Activity::Glide, _) => docking().or_else(approach).or_else(trade),
        (Activity::Landed | Activity::Srv(_) | Activity::OnFootPlanet, _) => surface(),
        (Activity::Supercruise, _) => trade().or_else(worth).or_else(jump),
        (Activity::Space, _) => docking().or_else(trade).or_else(worth),
        (Activity::NotInGame, _) => None,
    };
    card.or_else(|| i.carrier.as_ref().map(|cj| carrier_card(cj, i.now)))
}

/// With "Keep it when idle", what the island keeps when the moment has nothing to say: the next jump, a market pinned
/// in this system, or the first one pinned elsewhere.
fn idle_card(i: &Inputs) -> Option<Card> {
    i.jump.as_ref().map(|j| jump_card(j, &i.context)).or_else(|| i.trade.as_ref().map(trade_card)).or_else(|| i.pinned.as_ref().map(pinned_card))
}

fn text(text: impl Into<String>, style: Style, tint: Tint) -> Piece {
    Piece::Text(span(text, style, tint))
}

fn span(text: impl Into<String>, style: Style, tint: Tint) -> Span {
    Span { text: text.into(), style, tint }
}

fn icon(icon: &'static str, tint: Tint, size: u8) -> Glyph {
    Glyph::Icon { icon, tint, size }
}

fn plural(n: impl Into<u64>, one: &str, many: &str) -> String {
    let n = n.into();
    format!("{n} {}", if n == 1 { one } else { many })
}

/// What the next star means for the jump, in a word, and its tint.
fn star_word(class: &str) -> (&'static str, Tint) {
    let c = class.split('_').next().unwrap_or_default();
    if class.is_empty() {
        ("Next jump", Tint::White)
    } else if is_scoopable(class) {
        ("Scoopable", Tint::Green)
    } else if c == "N" {
        ("Neutron star", Tint::Cyan)
    } else if c.starts_with('D') {
        ("White dwarf", Tint::Yellow)
    } else if c == "H" || c == "SupermassiveBlackHole" {
        ("Black hole", Tint::Yellow)
    } else {
        ("Not scoopable", Tint::Yellow)
    }
}

fn jump_card(j: &Jump, c: &Context) -> Card {
    let jumping = c.activity == Activity::Hyperspace;
    let (system, class) = match (&j.arriving, jumping) {
        (Some((s, cl)), true) => (s.as_str(), cl.as_str()),
        _ => (j.system.as_str(), j.star_class.as_str()),
    };
    let (word, tint) = star_word(class);
    let lead_glyph = if class.is_empty() { icon(glyph::NAVIGATION_ARROW, Tint::White, 20) } else { Glyph::Star { class: class.to_string(), size: 22 } };
    let ly = j.destination.as_ref().and_then(Destination::ly);
    let trail = match (j.jumps_left, ly) {
        (Some(n), Some(ly)) => vec![text(n.to_string(), Style::Value, Tint::White), text(if n == 1 { "jump ·" } else { "jumps ·" }, Style::Caption, Tint::Dim), text(ly_words(ly), Style::Value, Tint::White)],
        (Some(n), None) => vec![text(n.to_string(), Style::Value, Tint::White), text(if n == 1 { "jump left" } else { "jumps left" }, Style::Caption, Tint::Dim)],
        (None, _) => vec![text(system, Style::Value, Tint::White)],
    };
    let compact = Compact { lead: vec![Piece::Glyph(lead_glyph), text(word, Style::Label, tint)], trail };
    let top = if jumping {
        "Jumping to"
    } else if j.on_clipboard {
        "Next jump · on your clipboard"
    } else {
        "Next jump"
    };
    let right = j.jumps_left.map(|n| vec![vec![text(n.to_string(), Style::Figure, Tint::White)], vec![text(if n == 1 { "jump" } else { "jumps" }, Style::Caption, Tint::Dim)]]).unwrap_or_default();
    let lead = if class.is_empty() { icon(glyph::NAVIGATION_ARROW, Tint::White, 30) } else { Glyph::Star { class: class.to_string(), size: 48 } };
    let mut spread = Vec::new();
    if !class.is_empty() {
        let mark = if tint == Tint::Green { icon(glyph::CHECK_CIRCLE, Tint::Green, 16) } else { icon(glyph::WARNING, tint, 16) };
        spread.push(vec![Piece::Glyph(mark), text(word, Style::Label, tint)]);
    }
    // "Neutron next" beside "Neutron star" would say it twice: the next star is the neutron.
    if let Some(n) = j.neutron_in.filter(|n| !(*n <= 1 && word == "Neutron star")) {
        spread.push(vec![text(if n <= 1 { "Neutron next".to_string() } else { format!("Neutron in {n}") }, Style::Label, Tint::Cyan)]);
    }
    if let Some(f) = j.fuel {
        spread.push(vec![Piece::Fuel(f), text(format!("{f} %"), Style::Label, fuel_tint(f))]);
    }
    let mut rows = vec![Row::Header { lead: Some(lead), top: span(top, Style::Caption, Tint::Dim), bottom: span(system, Style::Title, Tint::White), right }];
    if !spread.is_empty() {
        rows.push(Row::Spread(spread));
    }
    // The stops after this one, when the header shows the route's next stop (in hyperspace, the one being jumped to).
    let after = j.arriving.as_ref().map_or(j.system.as_str(), |(s, _)| s.as_str());
    let mut ahead: &[Stop] = if system.eq_ignore_ascii_case(after) { &j.ahead } else { &[] };
    // The route's end among them is named once, on the flag's row below (which VR's panel keeps), with its star.
    let mut last: Option<&Stop> = None;
    if let (Some((end, rest)), Some(d)) = (ahead.split_last(), &j.destination)
        && end.system.eq_ignore_ascii_case(&d.system)
    {
        last = Some(end);
        ahead = rest;
    }
    if !ahead.is_empty() {
        rows.push(Row::Lines(ahead.iter().map(stop_line).collect()));
    }
    // Where the route ends, and how far that is. A planned stop can be several jumps (a neutron route's): only one jump
    // left makes it the last jump.
    if let Some(d) = &j.destination {
        let name = match (d.system.eq_ignore_ascii_case(system), j.jumps_left) {
            (true, Some(1)) => "Last jump of the route".to_string(),
            (true, _) => "Last stop of the route".to_string(),
            (false, _) => d.system.clone(),
        };
        let mut groups = vec![vec![Piece::Glyph(icon(glyph::FLAG_CHECKERED, Tint::Dim, 16)), text(name, Style::Label, Tint::White)]];
        if let Some(s) = last {
            let (word, tint) = stop_word(s);
            groups.push(vec![text(word, Style::Label, tint)]);
        }
        if let Some(ly) = d.ly() {
            groups.push(vec![text(ly_words(ly), Style::Value, Tint::White), text("away", Style::Caption, Tint::Dim)]);
        }
        rows.push(Row::Spread(groups));
    }
    Card { moment: Moment::NextJump, compact, expanded: Some(Expanded { rows }) }
}

/// What a stop's star means for the jump: from its class, else the route's word on scooping, else that it isn't known
/// (never "Not scoopable" for a star the route doesn't name).
fn stop_word(s: &Stop) -> (&'static str, Tint) {
    match (s.star_class.is_empty(), s.scoopable) {
        (false, _) => star_word(&s.star_class),
        (true, Some(true)) => ("Scoopable", Tint::Green),
        (true, Some(false)) => ("Not scoopable", Tint::Yellow),
        (true, None) => ("Star not known", Tint::Dim),
    }
}

/// A stop further along the route: its star, its name, and whether it can be scooped; a stop several jumps on says how
/// many.
fn stop_line(s: &Stop) -> Vec<Vec<Piece>> {
    let mark = if s.star_class.is_empty() { Glyph::Dot { tint: Tint::Dim, hollow: true } } else { Glyph::Star { class: s.star_class.clone(), size: 18 } };
    let (word, tint) = stop_word(s);
    let mut right = Vec::new();
    if s.jumps > 1 {
        right.push(text(format!("{} ·", plural(s.jumps, "jump", "jumps")), Style::Caption, Tint::Dim));
    }
    right.push(text(word, Style::Label, tint));
    vec![vec![Piece::Glyph(mark), text(s.system.clone(), Style::Label, Tint::White)], right]
}

fn fuel_tint(pct: u8) -> Tint {
    match pct {
        0..25 => Tint::Red,
        25..50 => Tint::Yellow,
        _ => Tint::White,
    }
}

fn bodies_words(a: &Arrival) -> String {
    match a.total {
        Some(t) => format!("{} of {t} bodies", a.scanned),
        None => plural(a.scanned, "body", "bodies"),
    }
}

fn bio_words(n: u32) -> String {
    if n == 1 { "Bio on 1 body".into() } else { format!("Bio on {n} bodies") }
}

/// The most characters the small island's words about biology take: with the widest value beside them ("999.9 M") the
/// capsule stays within its 300 pt, so no name is cut short (draw.rs measures it).
const BIO_CHARS: usize = 24;

/// The small island's words about the bodies with biology still to do, named as far as [`BIO_CHARS`] allows ("Bio 2 a
/// · 4 b · 7"), the rest counted ("+2"); a name too long to show whole, the count alone. None when none is left to do.
fn bio_compact(bio: &[BioBody]) -> Option<String> {
    let todo: Vec<&str> = bio.iter().filter(|b| !b.done).map(|b| b.body.as_str()).collect();
    if todo.is_empty() {
        return None;
    }
    let named = |n: usize| {
        let mut s = format!("Bio {}", todo[..n].join(" · "));
        if n < todo.len() {
            s.push_str(&format!(" +{}", todo.len() - n));
        }
        s
    };
    Some((1..=todo.len()).rev().map(named).find(|s| s.chars().count() <= BIO_CHARS).unwrap_or_else(|| bio_words(todo.len() as u32)))
}

fn arrival_card(a: &Arrival) -> Card {
    let (word, tint) = if let Some(w) = bio_compact(&a.bio) {
        (w, Tint::Mint)
    } else if let Some(h) = a.highlights.first() {
        (h.clone(), Tint::Cyan)
    } else if !a.to_map.is_empty() {
        (format!("{} worth mapping", a.to_map.len()), Tint::Gold)
    } else if a.first_discovery {
        ("First discovery".into(), Tint::Gold)
    } else if !a.bio.is_empty() {
        // Every body with biology done, and nothing else to say.
        (format!("Bio done on {}", plural(a.bio.len() as u64, "body", "bodies")), Tint::Dim)
    } else {
        (bodies_words(a), Tint::Dim)
    };
    let value = (a.value > 0).then(|| compact_credits(a.value));
    let compact = Compact {
        lead: vec![Piece::Glyph(icon(glyph::SPARKLE, Tint::Gold, 20)), text(word, Style::Label, tint)],
        trail: value.iter().map(|v| text(v.clone(), Style::Value, Tint::Gold)).collect(),
    };
    let top = format!("{} · {}", if a.first_discovery { "New system" } else { "Arrived" }, bodies_words(a));
    let right = value.map(|v| vec![vec![text(v, Style::Figure, Tint::Gold)], vec![text("if mapped", Style::Caption, Tint::Dim)]]).unwrap_or_default();
    let mut spread: Vec<Vec<Piece>> = a.highlights.iter().take(2).map(|h| vec![text(h.clone(), Style::Label, Tint::Cyan)]).collect();
    if a.first_discovery {
        spread.push(vec![text("First discovery", Style::Label, Tint::Gold)]);
    }
    let mut rows = vec![Row::Header { lead: Some(icon(glyph::SPARKLE, Tint::Gold, 30)), top: span(top, Style::Caption, Tint::Dim), bottom: span(a.system.clone(), Style::Title, Tint::White), right }];
    let spread_row = !spread.is_empty();
    if spread_row {
        rows.push(Row::Spread(spread));
    }
    // The bodies with biology, each with its signals ("2 a · 4"), struck through once every one is analysed.
    if !a.bio.is_empty() {
        rows.push(Row::Chips(a.bio.iter().map(|b| Chip { text: format!("{} · {}", b.body, b.signals), done: b.done }).collect()));
    }
    // Last, so VR's shorter panel leaves the list out before the rows above. Under both the spread and the chips only two
    // lines fit the open island's height (draw.rs: TALLEST).
    if !a.to_map.is_empty() {
        let max = if spread_row && !a.bio.is_empty() { TO_MAP_LINES - 1 } else { TO_MAP_LINES };
        rows.push(Row::Lines(to_map_lines(&a.to_map, max)));
    }
    Card { moment: Moment::Arrival, compact, expanded: Some(Expanded { rows }) }
}

/// The planets worth mapping in at most `max` lines (what the open island has room for, [`TO_MAP_LINES`] at most): the
/// rest in one line, how many and what they're worth together.
fn to_map_lines(list: &[WorthMapping], max: usize) -> Vec<Vec<Vec<Piece>>> {
    let max = max.max(2);
    let shown = if list.len() > max { max - 1 } else { list.len() };
    let mut lines: Vec<Vec<Vec<Piece>>> = list[..shown]
        .iter()
        .map(|w| {
            vec![
                vec![Piece::Glyph(icon(glyph::PLANET, Tint::Gold, 14)), text(w.body.clone(), Style::Label, Tint::White), text(w.kind.clone(), Style::Caption, Tint::Dim)],
                vec![text(compact_credits(w.value), Style::Value, Tint::Gold)],
            ]
        })
        .collect();
    let rest = &list[shown..];
    if !rest.is_empty() {
        lines.push(vec![
            vec![text(format!("{} more worth mapping", rest.len()), Style::Caption, Tint::Dim)],
            vec![text(compact_credits(rest.iter().map(|w| w.value).sum()), Style::Value, Tint::Gold)],
        ]);
    }
    lines
}

/// The open island lists at most this many lines of planets worth mapping: what fits under the arrival's rows.
const TO_MAP_LINES: usize = 3;

fn signals_words(n: u32) -> String {
    match n {
        0 => "No bio signals".into(),
        1 => "1 bio signal".into(),
        n => format!("{n} bio signals"),
    }
}

/// The body ahead; with a market pinned in this system, the open card ends with the order (small, it goes beside the
/// island instead).
fn approach_card(a: &Approach, trade: Option<&Trade>) -> Card {
    let tint = if a.bio_signals > 0 { Tint::Mint } else { Tint::White };
    let compact = if a.mapping {
        let trail = if a.genera.is_empty() {
            text(compact_credits(a.mapped_value), Style::Value, Tint::Gold)
        } else {
            text(plural(a.genera.len() as u64, "genus", "genera"), Style::Value, Tint::Mint)
        };
        Compact { lead: vec![Piece::Glyph(icon(glyph::PLANET, tint, 20)), text("Mapping", Style::Label, Tint::Dim)], trail: vec![trail] }
    } else {
        let word_tint = if a.bio_signals > 0 { Tint::Mint } else { Tint::Dim };
        let trail = match a.conditions.first() {
            Some(g) => text(g.clone(), Style::Value, Tint::White),
            None => text(a.body.clone(), Style::Value, Tint::White),
        };
        Compact { lead: vec![Piece::Glyph(icon(glyph::PLANET, tint, 20)), text(signals_words(a.bio_signals), Style::Label, word_tint)], trail: vec![trail] }
    };
    let bottom = if a.conditions.is_empty() { signals_words(a.bio_signals) } else { a.conditions.join(" · ") };
    let right = if a.value > 0 {
        vec![vec![text(compact_credits(a.value), Style::Figure, Tint::Gold)], vec![text(if a.bonus { "×5 likely" } else { "likely" }, Style::Caption, Tint::Dim)]]
    } else {
        Vec::new()
    };
    let mut rows = vec![Row::Header { lead: Some(icon(glyph::PLANET, tint, 30)), top: span(a.body.clone(), Style::Title, Tint::White), bottom: span(bottom, Style::Caption, Tint::Dim), right }];
    if !a.genera.is_empty() {
        rows.push(Row::Chips(a.genera.clone()));
    }
    if let Some(t) = &a.target {
        rows.push(Row::Spread(vec![
            vec![Piece::Glyph(Glyph::Arrow { turn: t.turn, tint: Tint::Orange, size: 16 }), text(t.label.clone(), Style::Label, Tint::White)],
            vec![text(format!("{} · {:03}°", distance_text(f64::from(t.dist_m)), t.bearing), Style::Label, Tint::White)],
        ]));
    }
    // Last, so it's the row left out when there's no room (VR's panel).
    if let Some(t) = trade {
        rows.push(Row::Spread(vec![
            vec![Piece::Glyph(icon(glyph::PACKAGE, Tint::Blue, 16)), text(order_words(t.buy, &t.commodity), Style::Label, Tint::White)],
            vec![text(t.callsign.clone().unwrap_or_else(|| t.name.clone()), Style::Label, Tint::Dim)],
        ]));
    }
    Card { moment: Moment::Approach, compact, expanded: Some(Expanded { rows }) }
}

fn sampling_card(s: &Sampling) -> Card {
    let count = format!("{} of 3 samples", s.stage);
    let (status, tint) = match (s.far_enough, s.nearest_m, s.range_m) {
        (Some(true), _, _) => ("Far enough".to_string(), Tint::Green),
        (Some(false), Some(d), Some(r)) => (format!("{} m to go", r.saturating_sub(d).max(1)), Tint::Yellow),
        _ => (String::new(), Tint::Dim),
    };
    let trail = match (status.is_empty(), s.range_m) {
        (false, _) if tint == Tint::Green => vec![text(status.clone(), Style::Value, tint), Piece::Glyph(icon(glyph::CHECK_CIRCLE, Tint::Green, 16))],
        (false, _) => vec![text(status.clone(), Style::Value, tint)],
        (true, Some(r)) => vec![text(format!("Colony range {r} m"), Style::Caption, Tint::Dim)],
        (true, None) => Vec::new(),
    };
    let compact = Compact { lead: vec![Piece::Glyph(icon(glyph::LEAF, Tint::Mint, 20)), text(count.clone(), Style::Label, Tint::Dim)], trail };
    let mut top = vec![vec![Piece::Glyph(icon(glyph::LEAF, Tint::Mint, 16)), text(s.species.clone(), Style::Value, Tint::White)]];
    if let Some(v) = s.value {
        top.push(vec![text(compact_credits(v), Style::Value, Tint::Gold)]);
    }
    let mut rows = vec![Row::Spread(top)];
    match (&s.dial, s.nearest_m) {
        (Some(dial), Some(d)) => rows.push(Row::Dial {
            dial: dial.clone(),
            lines: vec![vec![text(status, Style::Hero, tint)], vec![text(format!("Nearest sample {d} m away"), Style::Caption, Tint::Dim)]],
            ring: Some((s.stage.min(3), 3)),
        }),
        _ => {
            let range = s.range_m.map(|r| format!("Colony range {r} m")).unwrap_or_default();
            rows.push(Row::Header { lead: None, top: span(range, Style::Caption, Tint::Dim), bottom: span(count, Style::Title, Tint::White), right: Vec::new() });
            rows.push(Row::Spread(vec![vec![text("Positions are recorded while Elite Nexus runs", Style::Caption, Tint::Dim)]]));
        }
    }
    Card { moment: Moment::Sampling, compact, expanded: Some(Expanded { rows }) }
}

fn mining_card(m: &Mining) -> Card {
    let (word, goal) = match &m.deposit {
        Some(d) => (m.commodity.clone(), Some(d)),
        None => ("Ship".to_string(), m.ship.as_ref()),
    };
    let mut trail = Vec::new();
    if let Some(t) = m.hold_t {
        trail.extend([text("Hold", Style::Caption, Tint::Dim), text(format!("{t} t"), Style::Value, Tint::White)]);
    }
    if let Some(g) = goal {
        trail.extend([Piece::Glyph(Glyph::Arrow { turn: g.turn, tint: Tint::White, size: 16 }), text(distance_text(f64::from(g.dist_m)), Style::Value, Tint::White)]);
    }
    let compact = Compact { lead: vec![Piece::Glyph(icon(glyph::DIAMOND, Tint::Orange, 20)), text(word.clone(), Style::Label, Tint::White)], trail };
    let mut lines = Vec::new();
    if let Some(g) = goal {
        let deposit = m.number.map_or_else(|| format!("{word} deposit"), |n| format!("{word} deposit {n}"));
        let what = match (m.deposit.is_some(), m.location) {
            (true, Some(n)) => format!("{deposit} · location {n}"),
            (true, None) => deposit,
            (false, _) => "Your ship".to_string(),
        };
        lines.push(vec![text(what, Style::Value, Tint::White)]);
        lines.push(vec![text(distance_text(f64::from(g.dist_m)), Style::Hero, Tint::White)]);
        lines.push(vec![Piece::Glyph(Glyph::Arrow { turn: g.turn, tint: Tint::Orange, size: 14 }), text(format!("Bearing {:03}°", g.bearing), Style::Label, Tint::Orange)]);
    }
    let mut rows = vec![Row::Dial { dial: m.dial.clone(), lines, ring: None }];
    let mut spread = Vec::new();
    for (t, dot, name) in [(&m.ship, Glyph::Dot { tint: Tint::Cyan, hollow: false }, "Ship"), (&m.landing, Glyph::Dot { tint: Tint::Dim, hollow: true }, "Landed")] {
        if let Some(t) = t.as_ref().filter(|_| m.deposit.is_some() || name != "Ship") {
            spread.push(vec![Piece::Glyph(dot), text(name, Style::Label, Tint::White), text(format!("{} · {:03}°", distance_text(f64::from(t.dist_m)), t.bearing), Style::Caption, Tint::Dim)]);
        }
    }
    if !spread.is_empty() {
        rows.push(Row::Spread(spread));
    }
    // What's aboard, and honestly not how much fits: the journal doesn't write the Rhino's hold size.
    if let Some(t) = m.hold_t {
        rows.push(Row::Spread(vec![
            vec![text("In the hold", Style::Label, Tint::White), text(format!("{t} t"), Style::Value, Tint::White)],
            vec![text("Its size isn't in the journal", Style::Caption, Tint::Dim)],
        ]));
    }
    Card { moment: Moment::Mining, compact, expanded: Some(Expanded { rows }) }
}

fn presence_words(p: Presence) -> (Glyph, &'static str, Tint) {
    match p {
        Presence::Here => (Glyph::Dot { tint: Tint::Green, hollow: false }, "In system", Tint::Green),
        Presence::NotHere(_) => (Glyph::Dot { tint: Tint::Yellow, hollow: false }, "Not here", Tint::Yellow),
        Presence::Unknown => (Glyph::Dot { tint: Tint::Dim, hollow: true }, "Not listed yet", Tint::Dim),
    }
}

/// "just now", "5 min ago", "2 h ago", "3 d ago".
fn ago(secs: i64) -> String {
    match secs.max(0) {
        0..60 => "just now".into(),
        s @ 60..3600 => format!("{} min ago", s / 60),
        s @ 3600..86_400 => format!("{} h ago", s / 3600),
        s => format!("{} d ago", s / 86_400),
    }
}

fn trade_card(t: &Trade) -> Card {
    let (dot, word, tint) = presence_words(t.presence);
    let name = t.callsign.clone().unwrap_or_else(|| t.name.clone());
    // Compact, what to do there stays in view ("Buy Tritium"), with where; a carrier that isn't here (or not listed yet)
    // says so in words instead (its callsign is in the open island), not by the dot's colour alone.
    let trail = if t.presence == Presence::Here { vec![Piece::Glyph(dot), text(name, Style::Value, Tint::White)] } else { vec![Piece::Glyph(dot), text(word, Style::Label, tint)] };
    let compact = Compact { lead: vec![Piece::Glyph(icon(glyph::PACKAGE, Tint::Blue, 20)), text(order_words(t.buy, &t.commodity), Style::Label, Tint::White)], trail };
    let top = match &t.callsign {
        Some(cs) => format!("{} · {cs}", t.name),
        None => t.name.clone(),
    };
    let what = match t.tonnes {
        Some(n) => format!("{} {n} t {}", if t.buy { "Buy" } else { "Sell" }, t.commodity),
        None => format!("{} {}", if t.buy { "Buy" } else { "Sell" }, t.commodity),
    };
    let right = match t.presence {
        Presence::Here => vec![vec![Piece::Glyph(icon(glyph::CHECK_CIRCLE, Tint::Green, 16)), text("Here", Style::Label, Tint::Green)]],
        p => vec![vec![text(presence_words(p).1, Style::Label, presence_words(p).2)]],
    };
    let mut spread = vec![vec![text(format!("{} Cr/t", group_digits(t.price)), Style::Label, Tint::White), text(format!("· {}", ago(t.age_secs)), Style::Caption, Tint::Dim)]];
    if let Some((system, jumps)) = &t.then {
        spread.push(vec![text(format!("Then {system}, {}", plural(*jumps, "jump", "jumps")), Style::Caption, Tint::Dim)]);
    }
    let rows = vec![Row::Header { lead: Some(icon(glyph::PACKAGE, Tint::Blue, 30)), top: span(top, Style::Caption, Tint::Dim), bottom: span(what, Style::Title, Tint::White), right }, Row::Spread(spread)];
    Card { moment: Moment::Trade, compact, expanded: Some(Expanded { rows }) }
}

/// A market pinned in this system, beside a body's card: "Buy Tritium".
fn trade_side(t: &Trade) -> Side {
    Side { icon: glyph::PACKAGE, tint: Tint::Blue, label: if t.buy { "Buy" } else { "Sell" }.into(), value: t.commodity.clone() }
}

/// "Buy Tritium", "Sell Gold".
fn order_words(buy: bool, commodity: &str) -> String {
    format!("{} {commodity}", if buy { "Buy" } else { "Sell" })
}

/// A market pinned elsewhere, kept when idle: what to do there, and the system to go to; for a carrier its callsign,
/// since it may have jumped from where it was pinned.
fn pinned_card(p: &Pinned) -> Card {
    let compact = Compact {
        lead: vec![Piece::Glyph(icon(glyph::PACKAGE, Tint::Blue, 20)), text(order_words(p.buy, &p.commodity), Style::Label, Tint::White)],
        trail: vec![text(if p.carrier { &p.station } else { &p.system }.clone(), Style::Value, Tint::White)],
    };
    Card { moment: Moment::Trade, compact, expanded: None }
}

fn docked_card(d: &Docked) -> Card {
    let total = d.exobio + d.carto;
    let compact = match d.orders.first() {
        Some((buy, name, _)) if total == 0 => Compact {
            lead: vec![Piece::Glyph(icon(glyph::BUILDINGS, Tint::White, 20)), text("Pinned here", Style::Label, Tint::Dim)],
            trail: vec![text(format!("{} {name}", if *buy { "Buy" } else { "Sell" }), Style::Value, Tint::Blue)],
        },
        _ => Compact { lead: vec![Piece::Glyph(icon(glyph::BUILDINGS, Tint::White, 20)), text("Sell here", Style::Label, Tint::Dim)], trail: vec![text(compact_credits(total), Style::Value, Tint::Gold)] },
    };
    let mut rows = vec![Row::Header {
        lead: Some(icon(glyph::BUILDINGS, Tint::White, 30)),
        top: span(format!("Docked · {}", d.system), Style::Caption, Tint::Dim),
        bottom: span(d.station.clone(), Style::Title, Tint::White),
        right: Vec::new(),
    }];
    let mut lines: Vec<(Glyph, String, String, Tint)> = Vec::new();
    if d.exobio > 0 {
        lines.push((icon(glyph::LEAF, Tint::Mint, 16), "Vista Genomics".into(), compact_credits(d.exobio), Tint::Gold));
    }
    if d.carto > 0 {
        lines.push((icon(glyph::SPARKLE, Tint::Cyan, 16), "Universal Cartographics".into(), compact_credits(d.carto), Tint::Gold));
    }
    for (buy, name, price) in &d.orders {
        lines.push((icon(glyph::PACKAGE, Tint::Blue, 16), format!("{} {name}", if *buy { "Buy" } else { "Sell" }), format!("{} Cr/t", group_digits(*price)), Tint::White));
    }
    for (g, label, value, tint) in lines.into_iter().take(3) {
        rows.push(Row::Spread(vec![vec![Piece::Glyph(g), text(label, Style::Label, Tint::White)], vec![text(value, Style::Value, tint)]]));
    }
    Card { moment: Moment::Docked, compact, expanded: Some(Expanded { rows }) }
}

/// Docking granted: the station and the pad, small, until the ship docks. The alert opened the island when it came.
fn docking_card(p: &Pad) -> Card {
    let trail = match p.number {
        Some(n) => vec![text("Pad", Style::Caption, Tint::Dim), text(n.to_string(), Style::Value, Tint::Green)],
        None => vec![text("Granted", Style::Label, Tint::Green)],
    };
    Card { moment: Moment::Docking, compact: Compact { lead: vec![Piece::Glyph(icon(glyph::AIRPLANE_LANDING, Tint::Green, 20)), text(p.station.clone(), Style::Label, Tint::White)], trail }, expanded: None }
}

/// A countdown: "7:42", or "1:05:00" from an hour.
pub fn countdown(secs: i64) -> String {
    let s = secs.max(0);
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, (s % 3600) / 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

/// The game's usual cooldown, in words.
fn cooldown_words() -> String {
    format!("{} min", COOLDOWN_SECS / 60)
}

/// The carrier beside the island: its countdown, or its cooldown in cyan (the Carrier page's colour for it).
/// With both carriers timing, the label says whose it is and the colour whether it's a cooldown.
fn carrier_side(cj: &CarrierJump, now: i64) -> Side {
    let tint = if cj.cooling { Tint::Cyan } else { Tint::Indigo };
    let label = if cj.both { cj.whose() } else if cj.cooling { "Cooldown" } else { "Carrier" };
    Side { icon: glyph::ANCHOR, tint, label: label.into(), value: cj.clock(now) }
}

/// The carrier's jump: the countdown to departure with the cooldown that follows it, or the cooldown running. The
/// cooldown's length is the game's usual figure, not something the journal writes, and the card says so.
fn carrier_card(cj: &CarrierJump, now: i64) -> Card {
    let clock = cj.clock(now);
    let whose = cj.whose();
    let (compact, top, figure, under, tint) = if cj.cooling {
        (
            Compact { lead: vec![Piece::Glyph(icon(glyph::ANCHOR, Tint::Cyan, 20)), text(format!("{whose} cooldown"), Style::Label, Tint::Dim)], trail: vec![text(clock.clone(), Style::Value, Tint::Cyan)] },
            format!("{whose} cooldown · jumped to"),
            clock,
            "until it can jump",
            Tint::Cyan,
        )
    } else {
        (
            Compact {
                lead: vec![Piece::Glyph(icon(glyph::ANCHOR, Tint::Indigo, 20)), text(format!("{whose} → {}", cj.to), Style::Label, Tint::Dim)],
                // The cooldown after it, in its colour, short enough to leave the system its room.
                trail: vec![text(clock.clone(), Style::Value, Tint::Indigo), text(format!("+{}", countdown(COOLDOWN_SECS)), Style::Caption, Tint::Cyan)],
            },
            format!("{whose} jump to"),
            clock,
            "to departure",
            Tint::Indigo,
        )
    };
    let right = vec![vec![text(figure, Style::Figure, tint)], vec![text(under, Style::Caption, Tint::Dim)]];
    let mut rows = vec![Row::Header { lead: Some(icon(glyph::ANCHOR, tint, 30)), top: span(top, Style::Caption, Tint::Dim), bottom: span(cj.to.clone(), Style::Title, Tint::White), right }];
    if cj.cooling {
        let how = if cj.estimated { "Counted from the departure: it ends a little later" } else { "Counted from the arrival" };
        rows.push(Row::Spread(vec![vec![text(how, Style::Caption, Tint::Dim)]]));
    } else {
        rows.push(Row::Spread(vec![
            vec![text("Then cooldown", Style::Label, Tint::White), text(cooldown_words(), Style::Value, Tint::Cyan)],
            // Before the departure the cooldown's end is an estimate: counted from the departure, it ends a little later.
            vec![text("Can jump again in", Style::Caption, Tint::Dim), text(format!("≈{}", countdown(cj.ready - now)), Style::Value, Tint::White)],
        ]));
    }
    rows.push(Row::Spread(vec![vec![text(format!("The game's usual {} cooldown, not from the journal", cooldown_words()), Style::Caption, Tint::Dim)]]));
    Card { moment: Moment::Carrier, compact, expanded: Some(Expanded { rows }) }
}

fn alert_glyph(a: &Alert) -> Glyph {
    let (g, tint) = if a.priority == Priority::Critical {
        (glyph::WARNING, Tint::Red)
    } else {
        match a.kind {
            AlertKind::Exploration => (glyph::SPARKLE, Tint::Gold),
            AlertKind::Exobiology => (glyph::LEAF, Tint::Mint),
            AlertKind::Navigation => (glyph::NAVIGATION_ARROW, Tint::Cyan),
            AlertKind::Trade => (glyph::PACKAGE, Tint::Blue),
            AlertKind::Mining => (glyph::DIAMOND, Tint::Orange),
            AlertKind::Missions => (glyph::TARGET, Tint::White),
            AlertKind::Combat => (glyph::WARNING, Tint::Yellow),
            AlertKind::Carrier => (glyph::ANCHOR, Tint::Indigo),
            AlertKind::Colonisation => (glyph::BUILDINGS, Tint::White),
            AlertKind::Engineering => (glyph::WRENCH, Tint::White),
            AlertKind::Commander => (glyph::STAR, Tint::Gold),
            AlertKind::System => (glyph::INFO, Tint::White),
        }
    };
    icon(g, tint, 30)
}

fn alert_card(a: &Alert) -> Card {
    let detail = if a.detail.is_empty() { a.kind.label().to_string() } else { a.detail.clone() };
    let small = match alert_glyph(a) {
        Glyph::Icon { icon: g, tint, .. } => icon(g, tint, 20),
        other => other,
    };
    // Too long for the line under the title, its last part (where to hand vouchers in, the goal a reward is for) gets a
    // line of its own rather than being cut short.
    let (bottom, more) = alert_lines(&detail);
    let mut rows = vec![Row::Header { lead: Some(alert_glyph(a)), top: span(a.title.clone(), Style::Title, Tint::White), bottom: span(bottom, Style::Caption, Tint::Dim), right: Vec::new() }];
    if let Some(more) = more {
        rows.push(Row::Spread(vec![vec![text(more, Style::Label, Tint::White)]]));
    }
    Card { moment: Moment::Alert, compact: Compact { lead: vec![Piece::Glyph(small), text(a.title.clone(), Style::Label, Tint::White)], trail: Vec::new() }, expanded: Some(Expanded { rows }) }
}

/// An alert's detail as the line under its title, and, when that's longer than the line holds (about 46 characters in
/// VR's larger text; a few more over the game), its last part after " · " or ": " on a line of its own, with a capital.
/// Only where what stays under the title fits it: a long sentence with a colon inside isn't broken in two.
fn alert_lines(detail: &str) -> (String, Option<String>) {
    const FITS: usize = 46;
    if detail.chars().count() <= FITS {
        return (detail.to_string(), None);
    }
    let fits = |i: usize| detail[..i].chars().count() <= FITS;
    let split = detail.rfind(" · ").filter(|i| fits(*i)).map(|i| (i, " · ".len())).or_else(|| detail.find(": ").filter(|i| fits(*i)).map(|i| (i, ": ".len())));
    match split {
        Some((i, sep)) => {
            let rest = &detail[i + sep..];
            let mut c = rest.chars();
            let rest = c.next().map(|f| f.to_uppercase().chain(c).collect::<String>()).unwrap_or_default();
            (detail[..i].to_string(), Some(rest))
        }
        None => (detail.to_string(), None),
    }
}

/// The surface compass's call: compact, the glyph and the words with the figure at the right; open, the call big with
/// its figure, why, what comes next and the steps of the trip. Old data turns it yellow.
fn compass_card(v: &CompassView) -> Card {
    use nexus_model::compass::call::{Lead, STEPS};
    let c = &v.call;
    let ink = if c.stale { Tint::Yellow } else { Tint::White };
    let glyph = |size: u8| match c.lead {
        Lead::Arrow(turn) => Glyph::Arrow { turn, tint: Tint::Orange, size },
        Lead::Countdown { .. } => icon(glyph::CLOCK, Tint::Orange, size),
        Lead::Body => icon(glyph::PLANET, Tint::White, size),
        Lead::Pin => icon(glyph::MAP_PIN, Tint::White, size),
        Lead::Warn => icon(glyph::WARNING, Tint::Yellow, size),
        Lead::Check => icon(glyph::CHECK_CIRCLE, Tint::Green, size),
    };
    let trail = c.short.iter().map(|b| if b.value { text(b.text.clone(), Style::Value, ink) } else { text(b.text.clone(), Style::Caption, Tint::Dim) }).collect();
    // Small, a place on the body is its pin; open, the body itself. Open and old, the call's yellow words carry the
    // warning and its sign steps back.
    let small = if c.lead == Lead::Body { icon(glyph::MAP_PIN, Tint::White, 18) } else { glyph(18) };
    let compact = Compact { lead: vec![Piece::Glyph(small), text(c.short_verb.clone(), Style::Value, ink)], trail };
    let lead = match c.lead {
        Lead::Countdown { secs, of } => CallLead::Countdown { secs, of },
        Lead::Warn => CallLead::Glyph(icon(glyph::WARNING, Tint::Dim, 24)),
        _ => CallLead::Glyph(glyph(24)),
    };
    // Open, the count's dial says the seconds, so under a minute its figure ("0:10") isn't said again beside it (from a
    // minute on, the dial's "200" reads better with "3:20"); a passenger's arrival time ("0:41") goes under the
    // distance with what it is, not alone at the right.
    let (figure, why) = match (&c.lead, &c.kind, &c.figure) {
        (Lead::Countdown { secs, .. }, _, _) if *secs < 60 => (None, c.why.clone()),
        (_, nexus_model::compass::call::Kind::Distance, Some(f)) => (None, format!("{} · {f} at this speed", c.why)),
        _ => (c.figure.clone(), c.why.clone()),
    };
    // The why is the second half of a spoken sentence ("Keep going 207 m, then you are far enough…"): a line of its own
    // starts with a capital.
    let mut w = why.chars();
    let why = w.next().map(|f| f.to_uppercase().chain(w).collect::<String>()).unwrap_or_default();
    let mut rows = vec![
        Row::Call { lead, verb: span(c.verb.clone(), Style::Hero, ink), figure: figure.map(|f| span(f, Style::Figure, ink)) },
        Row::Spread(vec![vec![text(why, Style::Label, Tint::White)]]),
        Row::Spread(vec![vec![text(c.next.clone(), Style::Caption, Tint::Dim)]]),
    ];
    if let Some(step) = c.step {
        let now = STEPS.iter().position(|(s, _)| *s == step).unwrap_or(0);
        rows.push(Row::Steps { names: STEPS.iter().map(|(_, n)| (*n).to_string()).collect(), now });
    }
    Card { moment: Moment::Compass, compact, expanded: Some(Expanded { rows }) }
}

// ---------------------------------------------------------------------------------------------
// Demo moments (`--overlay <moment>`)

/// The moments `--overlay` shows with sample data.
pub const DEMOS: &[&str] = &[
    "jump", "hyperspace", "route", "arrival", "fss", "bio", "approach", "approach-trade", "sampling", "close", "mining", "trade", "trade-unlisted", "idle", "docking", "docked", "station", "carrier", "cooldown", "carriers", "two", "two-cooldown", "alert", "quiet", "cg-vouchers", "cg-ending", "cg-reward",
    "compass-arrive", "compass-far", "compass-drop", "compass-glide", "compass-low", "compass-landed", "compass-srv", "compass-foot", "compass-return", "compass-stale", "compass-taxi",
];

/// A moment with sample data, compact and expanded: what `--overlay <name>` shows. None for an unknown name.
pub fn demo(name: &str) -> Option<(IslandView, IslandView)> {
    let in_game = |activity: Activity| Context { activity, ..Context::default() };
    let jump = Jump {
        system: "Pru Aescs NC-M d7-192".into(),
        star_class: "K".into(),
        jumps_left: Some(12),
        neutron_in: Some(3),
        fuel: Some(78),
        on_clipboard: true,
        arriving: Some(("Pru Aescs NC-M d7-192".into(), "K".into())),
        destination: Some(Destination { system: "Colonia".into(), tenths_ly: Some(12_841) }),
        ahead: vec![
            Stop { system: "Pru Aescs MX-K d8-37".into(), star_class: "T".into(), scoopable: Some(false), jumps: 1 },
            Stop { system: "Pru Aescs QS-J d9-311".into(), star_class: "F".into(), scoopable: Some(true), jumps: 1 },
        ],
    };
    // A planned neutron route near its end: long names, a stop several jumps on, one whose star Spansh didn't give, and
    // the last of them where the route ends.
    let route = Jump {
        system: "Blae Drye SG-Y d1-1234".into(),
        star_class: "N".into(),
        jumps_left: Some(9),
        neutron_in: Some(1),
        fuel: Some(22),
        on_clipboard: false,
        arriving: None,
        destination: Some(Destination { system: "Eol Prou PC-K c9-4321 Sector Far Away".into(), tenths_ly: Some(2_046) }),
        ahead: vec![
            Stop { system: "Swoilz KM-W f1-1234 Sector Long Name AB-C".into(), star_class: String::new(), scoopable: None, jumps: 4 },
            Stop { system: "Eol Prou PC-K c9-4321 Sector Far Away".into(), star_class: "M".into(), scoopable: Some(true), jumps: 4 },
        ],
    };
    let sampling = |far: bool| {
        let marks = vec![
            DialMark { x: -27, y: 36, kind: DialKind::Sample { range: 32, close: false } },
            DialMark { x: 38, y: 14, kind: DialKind::Sample { range: 32, close: !far } },
        ];
        Sampling {
            species: "Stratum Tectonicas".into(),
            value: Some(19_010_800),
            stage: 2,
            range_m: Some(100),
            nearest_m: Some(if far { 129 } else { 52 }),
            far_enough: Some(far),
            dial: Some(Dial { rings: 2, north: -40, marks }),
        }
    };
    let card_views = |card: Card, side: Option<Side>| {
        let compact = IslandView { moment: Some(card.moment), size: Size::Compact, compact: Some(card.compact.clone()), expanded: card.expanded.clone(), side, next_change: None };
        let expanded = IslandView { size: if card.expanded.is_some() { Size::Expanded } else { Size::Compact }, side: open_side(card.moment, compact.side.clone()), ..compact.clone() };
        (compact, expanded)
    };
    let now = 1_000_000;
    let carrier = CarrierJump { to: "Colonia".into(), departs: now + 7 * 60 + 42, ready: now + 12 * 60 + 42, cooling: false, estimated: true, squadron: false, both: false };
    let cooling = CarrierJump { to: "Pru Aescs NC-M d7-192".into(), departs: now - 48, ready: now + 252, cooling: true, estimated: true, squadron: false, both: false };
    let order = Trade { name: "Ray Gateway".into(), callsign: None, presence: Presence::Here, buy: true, commodity: "Tritium".into(), tonnes: Some(72), price: 49_015, age_secs: 600, then: None };
    let card = match name {
        "jump" => jump_card(&jump, &in_game(Activity::Supercruise)),
        "hyperspace" => jump_card(&jump, &in_game(Activity::Hyperspace)),
        "route" => jump_card(&route, &in_game(Activity::Supercruise)),
        "arrival" => arrival_card(&Arrival {
            system_address: 1,
            system: "Brestla AB-C d1-23".into(),
            scanned: 19,
            total: Some(31),
            value: 18_600_000,
            bio: vec![
                BioBody { body: "A 2 a".into(), signals: 4, done: false },
                BioBody { body: "A 4 b".into(), signals: 2, done: false },
                BioBody { body: "B 7".into(), signals: 1, done: false },
                BioBody { body: "A 3".into(), signals: 3, done: true },
            ],
            first_discovery: true,
            highlights: vec!["Earth-like world".into()],
            worth_it: true,
            to_map: vec![
                WorthMapping { body: "A 1".into(), kind: "Earth-like world".into(), value: 6_420_000 },
                WorthMapping { body: "A 4".into(), kind: "High metal content · terraformable".into(), value: 2_310_000 },
            ],
            complete: false,
        }),
        // The most an arrival can show: eight bodies with biology (more chips than fit), two highlights, a first
        // discovery and four planets worth mapping.
        "bio" => arrival_card(&Arrival {
            system_address: 3,
            system: "Eol Prou PC-K c9-4321 Sector Far Away".into(),
            scanned: 38,
            total: Some(38),
            value: 131_200_000,
            bio: {
                let mut bio: Vec<BioBody> = [("ABC 1 a", 5, false), ("ABC 2", 3, false), ("ABC 2 a", 2, false), ("B 4", 1, false), ("B 5 c", 6, true), ("C 1", 2, false), ("C 3 a", 4, true), ("ABC 7", 1, false)]
                    .iter()
                    .map(|(b, n, d)| BioBody { body: (*b).into(), signals: *n, done: *d })
                    .collect();
                sort_bio(&mut bio);
                bio
            },
            first_discovery: true,
            highlights: vec!["Earth-like world".into(), "Water world".into()],
            worth_it: true,
            to_map: vec![
                WorthMapping { body: "ABC 3".into(), kind: "Earth-like world · terraformable".into(), value: 64_420_000 },
                WorthMapping { body: "ABC 4".into(), kind: "Water world · terraformable".into(), value: 35_100_000 },
                WorthMapping { body: "B 2".into(), kind: "High metal content".into(), value: 2_310_000 },
                WorthMapping { body: "C 2".into(), kind: "Metal-rich".into(), value: 1_020_000 },
            ],
            complete: true,
        }),
        // The FSS has found every body: more planets worth mapping than the island has room for, one with a long name.
        "fss" => arrival_card(&Arrival {
            system_address: 2,
            system: "Eol Prou PC-K c9-4321 Sector Far Away".into(),
            scanned: 42,
            total: Some(42),
            value: 31_900_000,
            bio: Vec::new(),
            first_discovery: false,
            highlights: Vec::new(),
            worth_it: true,
            to_map: vec![
                WorthMapping { body: "ABC 12 a".into(), kind: "Water world · terraformable".into(), value: 9_870_000 },
                WorthMapping { body: "ABC 7".into(), kind: "High metal content · terraformable".into(), value: 4_120_000 },
                WorthMapping { body: "B 3".into(), kind: "Ammonia world".into(), value: 3_310_000 },
                WorthMapping { body: "C 1 a".into(), kind: "Metal-rich".into(), value: 1_480_000 },
                WorthMapping { body: "C 2".into(), kind: "High metal content".into(), value: 1_020_000 },
            ],
            complete: true,
        }),
        // With a market pinned in the system: the order ends the open card and goes beside the small one.
        "approach" | "approach-trade" => approach_card(&Approach {
            body: "2 a".into(),
            conditions: vec!["0.31 g".into(), "thin ammonia".into(), "162 K".into()],
            bio_signals: 4,
            genera: ["Bacterium", "Stratum", "Osseus", "Fonticulua"].iter().enumerate().map(|(i, g)| Chip { text: (*g).into(), done: i == 0 }).collect(),
            value: 23_400_000,
            bonus: true,
            target: Some(Target { label: "Your last landing here".into(), dist_m: 12_400, bearing: 237, turn: 40 }),
            mapping: false,
            mapped_value: 1_200_000,
        }, (name == "approach-trade").then_some(&order)),
        "sampling" | "two" | "two-cooldown" => sampling_card(&sampling(true)),
        "close" => sampling_card(&sampling(false)),
        "mining" => mining_card(&Mining {
            deposit: Some(Target { label: "Bauxite".into(), dist_m: 1_200, bearing: 237, turn: 30 }),
            commodity: "Bauxite".into(),
            number: Some(2),
            location: Some(4),
            ship: Some(Target { label: "Ship".into(), dist_m: 3_400, bearing: 84, turn: -153 }),
            landing: Some(Target { label: "Landed".into(), dist_m: 2_100, bearing: 192, turn: -45 }),
            dial: Dial {
                rings: 3,
                north: 153,
                marks: vec![
                    DialMark { x: 16, y: 31, kind: DialKind::Deposit { nearest: true, number: Some(2) } },
                    DialMark { x: -57, y: -18, kind: DialKind::Deposit { nearest: false, number: Some(1) } },
                    DialMark { x: -65, y: -45, kind: DialKind::Ship },
                    DialMark { x: -14, y: 53, kind: DialKind::Landing },
                ],
            },
            hold_t: Some(12),
        }),
        "trade" => trade_card(&Trade {
            name: "VOYAGER'S REST".into(),
            callsign: Some("Q2K-71N".into()),
            presence: Presence::Here,
            buy: true,
            commodity: "Tritium".into(),
            tonnes: Some(720),
            price: 49_015,
            age_secs: 2 * 3600,
            then: Some(("Shinrarta Dezhra".into(), 3)),
        }),
        // A pinned carrier the game hasn't listed here yet, for a long commodity: what's cut short when it doesn't fit.
        "trade-unlisted" => trade_card(&Trade {
            name: "Fleet carrier".into(),
            callsign: Some("Q2K-71N".into()),
            presence: Presence::Unknown,
            buy: true,
            commodity: "Low Temperature Diamonds".into(),
            tonnes: Some(64),
            price: 98_500,
            age_secs: 600,
            then: None,
        }),
        // Kept when idle: a market pinned elsewhere, a long commodity in a long-named system.
        "idle" => pinned_card(&Pinned { buy: false, commodity: "Low Temperature Diamonds".into(), station: "Jameson Memorial".into(), system: "Eol Prou PC-K c9-4321".into(), carrier: false }),
        // Docked in the station's menus with an order pinned here: what stays once it has settled.
        "station" => docked_card(&Docked { station: "Ray Gateway".into(), system: "Diaguandri".into(), market_id: 7, exobio: 0, carto: 0, orders: vec![(true, "Tritium".into(), 49_015)] }),
        "docked" => docked_card(&Docked {
            station: "Jameson Memorial".into(),
            system: "Shinrarta Dezhra".into(),
            market_id: 1,
            exobio: 87_200_000,
            carto: 14_600_000,
            orders: Vec::new(),
        }),
        "carrier" => carrier_card(&carrier, now),
        "cooldown" => carrier_card(&cooling, now),
        // Both carriers timing: the squadron's just jumped, your own counts down beside it.
        "carriers" => carrier_card(&CarrierJump { squadron: true, both: true, ..cooling.clone() }, now),
        // The pad stays small until you dock; the alert that came with it opened the island.
        "docking" => {
            let (compact, _) = card_views(docking_card(&Pad { station: "Jameson Memorial".into(), number: Some(36) }), None);
            let granted = alert_card(&Alert::new(Timestamp(now), AlertKind::Navigation, Priority::Normal, "Docking granted").about(nexus_model::Topic::Docking).detail("Pad 36 · Jameson Memorial"));
            return Some((compact, card_views(granted, None).1));
        }
        "alert" => alert_card(&Alert::new(Timestamp(now), AlertKind::Exploration, Priority::High, "Earth-like world").about(nexus_model::Topic::NotableWorld).detail("A 1 · first discovery · worth mapping")),
        // Community goals: the three alerts their page raises (vouchers at risk, a goal ending with cargo aboard, a reward
        // a jump away).
        "cg-vouchers" => alert_card(&Alert::new(Timestamp(now), AlertKind::Combat, Priority::High, "8.7 M Cr aboard").about(nexus_model::Topic::CgVouchers).detail("More than twice your rebuy of 4.3 M Cr · hand in at Tarn's Port")),
        "cg-ending" => alert_card(&Alert::new(Timestamp(now), AlertKind::Missions, Priority::High, "Goal ends in 38 min").about(nexus_model::Topic::CgEnding).detail("752 t aboard · hand in at Marlowe Dock, 11.8 ly")),
        "cg-reward" => alert_card(&Alert::new(Timestamp(now), AlertKind::Missions, Priority::Normal, "6.2 M Cr: no reward line").about(nexus_model::Topic::CgReward).detail("Orlov Port, one jump from here: Defence of the Orlov Convoys")),
        "quiet" => {
            let minimal = IslandView { size: Size::Minimal, ..IslandView::default() };
            return Some((minimal.clone(), minimal));
        }
        // The surface compass, phase by phase: the design's sample flight.
        n if n.starts_with("compass-") => compass_card(&crate::compass::demo(n)?),
        _ => return None,
    };
    let side = match name {
        "two" => Some(carrier_side(&carrier, now)),
        "two-cooldown" => Some(carrier_side(&CarrierJump { cooling: true, estimated: false, ready: now + 252, ..carrier.clone() }, now)),
        "carriers" => Some(carrier_side(&CarrierJump { both: true, ..carrier.clone() }, now)),
        "approach-trade" => Some(trade_side(&order)),
        _ => None,
    };
    Some(card_views(card, side))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx(activity: Activity) -> Context {
        Context { activity, ..Context::default() }
    }

    fn words(pieces: &[Piece]) -> String {
        pieces
            .iter()
            .filter_map(|p| match p {
                Piece::Text(s) => Some(s.text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join(" ")
    }

    fn compact_words(v: &IslandView) -> (String, String) {
        let c = v.compact.as_ref().expect("compact content");
        (words(&c.lead), words(&c.trail))
    }

    fn jump() -> Jump {
        Jump { system: "Beta".into(), star_class: "K".into(), jumps_left: Some(12), neutron_in: Some(3), fuel: Some(78), on_clipboard: true, arriving: Some(("Beta".into(), "K".into())), destination: None, ahead: Vec::new() }
    }

    /// Alvarrune, forum #54: "For ship, next jump name, distance, star type (fuel or not) · Ideally next couple of
    /// jumps".
    #[test]
    fn the_open_island_lists_the_next_couple_of_jumps() {
        use nexus_journal::companion::RouteHop;
        let hop = |name: &str, addr: u64, x: f64, class: &str| RouteHop { star_system: name.into(), system_address: addr, star_pos: [x, 0.0, 0.0], star_class: class.into() };
        let mut gs = GameState::default();
        gs.location.system = "Leesti".into();
        gs.location.system_address = 1;
        gs.location.star_pos = Some([0.0, 0.0, 0.0]);
        gs.nav_route = vec![hop("Leesti", 1, 0.0, "K"), hop("Uszaa", 2, 14.0, "K"), hop("Orrere", 3, 23.0, "T"), hop("Diso", 4, 30.0, "DA"), hop("Lave", 5, 40.0, "G")];
        let mining = MiningPrefs::default();
        let src = Sources { route: None, pins: &[], mining: &mining, copied: None, high_value: 1_000_000, now: 0, compass: None };
        let j = read_jump(&gs, &src).expect("a route");
        assert_eq!(j.ahead.iter().map(|s| s.system.as_str()).collect::<Vec<_>>(), ["Orrere", "Diso"], "two after the next one");
        let card = jump_card(&j, &ctx(Activity::ChargingJump));
        let rows = &card.expanded.as_ref().expect("open").rows;
        let Some(Row::Lines(lines)) = rows.get(2) else { panic!("the stops after it: {rows:?}") };
        let said: Vec<Vec<String>> = lines.iter().map(|l| l.iter().map(|g| words(g)).collect()).collect();
        assert_eq!(said, [["Orrere", "Not scoopable"], ["Diso", "White dwarf"]]);
        // In hyperspace to Uszaa, the game has already targeted the hop after it (a real journal, 2026-11-04: StartJump
        // Uszaa, FSDTarget Orrere, FSDJump Uszaa): the list still follows the system being jumped to.
        let stops: Vec<Stop> = ["Uszaa", "Orrere", "Diso", "Lave"].iter().map(|s| Stop { system: (*s).into(), star_class: "K".into(), scoopable: Some(true), jumps: 1 }).collect();
        let jumping = Jump { system: "Orrere".into(), arriving: Some(("Uszaa".into(), "K".into())), ahead: ahead_of(&stops, "Uszaa"), ..jump() };
        let card = jump_card(&jumping, &ctx(Activity::Hyperspace));
        let rows = &card.expanded.as_ref().expect("open").rows;
        let Some(Row::Header { bottom, .. }) = rows.first() else { panic!("a header") };
        let Some(Row::Lines(lines)) = rows.get(2) else { panic!("the stops after Uszaa: {rows:?}") };
        assert_eq!((bottom.text.as_str(), lines.iter().map(|l| words(&l[0])).collect::<Vec<_>>()), ("Uszaa", vec!["Orrere".to_string(), "Diso".to_string()]));
        // Out of hyperspace before the arrival is read, the header names the target: the list, made for Uszaa, goes.
        let card = jump_card(&jumping, &ctx(Activity::Supercruise));
        assert!(!card.expanded.as_ref().expect("open").rows.iter().any(|r| matches!(r, Row::Lines(_))));
        // The FSD targets a system off the route: the route says nothing about what comes after it.
        gs.location.fsd_target = Some(nexus_model::location::FsdTarget { name: "Achenar".into(), system_address: 99, star_class: "B".into(), remaining_jumps: None, ..Default::default() });
        assert!(read_jump(&gs, &src).expect("a target").ahead.is_empty());
        // A planned stop with no star given isn't called "Not scoopable", and one several jumps on says so.
        let planned = Stop { system: "Far".into(), star_class: String::new(), scoopable: None, jumps: 4 };
        assert_eq!(stop_line(&planned).iter().map(|g| words(g)).collect::<Vec<_>>(), ["Far", "4 jumps · Star not known"]);
    }

    fn sampling(stage: u8, nearest: u32) -> Sampling {
        Sampling { species: "Stratum Tectonicas".into(), value: Some(19_010_800), stage, range_m: Some(100), nearest_m: Some(nearest), far_enough: Some(nearest >= 100), dial: Some(Dial { rings: 2, north: 0, marks: Vec::new() }) }
    }

    #[test]
    fn not_in_game_is_gone_or_minimal() {
        let mut r = Rhythm::default();
        let i = Inputs { jump: Some(jump()), ..Inputs::default() };
        assert_eq!(r.view(&i, false, 0.0).size, Size::Gone);
        assert_eq!(r.view(&i, true, 0.0).size, Size::Minimal, "kept as a small capsule when the setting says so");
    }

    #[test]
    fn next_jump_compact_in_supercruise_expanded_while_charging_and_in_the_galaxy_map() {
        let mut r = Rhythm::default();
        let mut i = Inputs { context: ctx(Activity::Supercruise), jump: Some(jump()), ..Inputs::default() };
        let v = r.view(&i, false, 0.0);
        assert_eq!((v.moment, v.size), (Some(Moment::NextJump), Size::Compact));
        assert_eq!(compact_words(&v), ("Scoopable".into(), "12 jumps left".into()), "the compact island says what it means in words");
        i.context.activity = Activity::ChargingJump;
        assert_eq!(r.view(&i, false, 1.0).size, Size::Expanded);
        i.context.activity = Activity::Hyperspace;
        let v = r.view(&i, false, 2.0);
        let Some(Row::Header { top, bottom, .. }) = v.expanded.as_ref().and_then(|e| e.rows.first()) else { panic!("a header") };
        assert_eq!((top.text.as_str(), bottom.text.as_str()), ("Jumping to", "Beta"), "in hyperspace: the star you're arriving at");
        i.context = Context { activity: Activity::Supercruise, focus: GuiFocus::GalaxyMap, ..Context::default() };
        let v = r.view(&i, false, 3.0);
        assert_eq!(v.size, Size::Expanded, "the galaxy map lasts");
        let Some(Row::Header { top, .. }) = v.expanded.as_ref().and_then(|e| e.rows.first()) else { panic!("a header") };
        assert_eq!(top.text, "Next jump · on your clipboard");
    }

    #[test]
    fn star_words() {
        assert_eq!(star_word("K"), ("Scoopable", Tint::Green));
        assert_eq!(star_word("K_OrangeGiant"), ("Scoopable", Tint::Green));
        assert_eq!(star_word("N"), ("Neutron star", Tint::Cyan));
        assert_eq!(star_word("DA"), ("White dwarf", Tint::Yellow));
        assert_eq!(star_word("T"), ("Not scoopable", Tint::Yellow));
        assert_eq!(StarTone::of("K_OrangeGiant"), StarTone::Orange);
        assert_eq!(StarTone::of("TTS"), StarTone::Orange);
        assert_eq!(StarTone::of("T"), StarTone::Brown);
        assert_eq!(StarTone::of("DAB"), StarTone::Dwarf);
        assert_eq!(StarTone::of("WC"), StarTone::Blue);
    }

    #[test]
    fn arrival_opens_for_five_seconds_then_settles_and_the_fss_keeps_it_open() {
        let mut r = Rhythm::default();
        let arrival = Arrival { bio: vec![bio("2 a", 4, false), bio("4 b", 2, false), bio("7", 1, false)], ..sample_arrival() };
        let mut i = Inputs { context: ctx(Activity::Supercruise), arrival: Some(arrival), ..Inputs::default() };
        prime(&mut r, &i);
        let v = r.view(&i, false, 10.0);
        assert_eq!((v.moment, v.size, v.next_change), (Some(Moment::Arrival), Size::Expanded, Some(15.0)));
        assert_eq!(r.view(&i, false, 14.9).size, Size::Expanded);
        let v = r.view(&i, false, 15.0);
        assert_eq!(v.size, Size::Compact, "settles back after five seconds");
        assert_eq!(compact_words(&v), ("Bio 2 a · 4 b · 7".into(), "18.6 M".into()));
        assert_eq!(r.view(&i, false, 60.0).size, Size::Compact, "once per system");
        i.context.focus = GuiFocus::Fss;
        assert_eq!(r.view(&i, false, 61.0).size, Size::Expanded, "the FSS lasts");
    }

    #[test]
    fn approach_while_near_and_compact_on_the_surface() {
        let mut r = Rhythm::default();
        let approach = Approach {
            body: "2 a".into(),
            conditions: vec!["0.31 g".into(), "thin ammonia".into()],
            bio_signals: 4,
            genera: vec![Chip { text: "Bacterium".into(), done: true }],
            value: 23_400_000,
            bonus: true,
            target: None,
            mapping: false,
            mapped_value: 0,
        };
        let mut i = Inputs { context: ctx(Activity::NearBody), approach: Some(approach), ..Inputs::default() };
        assert_eq!(r.view(&i, false, 0.0).size, Size::Expanded);
        i.context.activity = Activity::Glide;
        assert_eq!(r.view(&i, false, 1.0).size, Size::Expanded);
        i.context.activity = Activity::Landed;
        let v = r.view(&i, false, 2.0);
        assert_eq!((v.moment, v.size), (Some(Moment::Approach), Size::Compact));
        assert_eq!(compact_words(&v), ("4 bio signals".into(), "0.31 g".into()));
        i.context = Context { activity: Activity::NearBody, focus: GuiFocus::Saa, ..Context::default() };
        // As `Inputs::read` has it: with the surface scanner's view open, the body is being mapped.
        if let Some(a) = i.approach.as_mut() {
            a.mapping = true;
        }
        let v = r.view(&i, false, 3.0);
        assert_eq!((v.size, compact_words(&v)), (Size::Compact, ("Mapping".into(), "1 genus".into())), "mapping the body: compact, its genera");
    }

    #[test]
    fn sampling_says_how_far_and_opens_on_a_sample_and_when_far_enough() {
        let mut r = Rhythm::default();
        let mut i = Inputs { context: ctx(Activity::OnFootPlanet), sampling: Some(sampling(2, 52)), ..Inputs::default() };
        prime(&mut r, &i);
        let v = r.view(&i, false, 0.0);
        assert_eq!(v.size, Size::Expanded, "a sample was taken");
        assert_eq!(r.view(&i, false, 3.0).size, Size::Compact);
        let v = r.view(&i, false, 3.5);
        assert_eq!(compact_words(&v), ("2 of 3 samples".into(), "48 m to go".into()));
        i.sampling = Some(sampling(2, 129));
        let v = r.view(&i, false, 10.0);
        assert_eq!(v.size, Size::Expanded, "far enough opens it");
        assert_eq!(compact_words(&v), ("2 of 3 samples".into(), "Far enough".into()));
        assert_eq!(r.view(&i, false, 13.0).size, Size::Compact);
        i.sampling = Some(sampling(3, 0));
        assert_eq!(r.view(&i, false, 14.0).size, Size::Expanded, "the third sample");
    }

    #[test]
    fn rhino_mining_opens_at_a_deposit() {
        let mut r = Rhythm::default();
        let mining = |d: u32| Mining {
            deposit: Some(Target { label: "Bauxite".into(), dist_m: d, bearing: 237, turn: 30 }),
            commodity: "Bauxite".into(),
            number: Some(2),
            location: Some(4),
            ship: None,
            landing: None,
            dial: Dial { rings: 3, north: 0, marks: Vec::new() },
            hold_t: None,
        };
        let mut i = Inputs { context: ctx(Activity::Srv(Vehicle::Rhino)), mining: Some(mining(1_200)), ..Inputs::default() };
        let v = r.view(&i, false, 0.0);
        assert_eq!((v.moment, v.size), (Some(Moment::Mining), Size::Compact));
        assert_eq!(compact_words(&v), ("Bauxite".into(), "1.2 km".into()));
        // NetworX, forum #105: "showing occupied inventory space (0 > 72t) in overlay while in Rhino and mining".
        i.mining = Some(Mining { hold_t: Some(12), ..mining(1_200) });
        assert_eq!(compact_words(&r.view(&i, false, 1.0)), ("Bauxite".into(), "Hold 12 t 1.2 km".into()));
        let card = mining_card(i.mining.as_ref().expect("mining"));
        let Some(Row::Spread(groups)) = card.expanded.as_ref().and_then(|e| e.rows.last()) else { panic!("the hold") };
        assert_eq!(groups.iter().map(|g| words(g)).collect::<Vec<_>>(), ["In the hold 12 t", "Its size isn't in the journal"]);
        i.mining = Some(mining(120));
        let v = r.view(&i, false, 30.0);
        assert_eq!(v.size, Size::Expanded, "reached the deposit");
        let Some(Row::Dial { lines, .. }) = v.expanded.as_ref().and_then(|e| e.rows.first()) else { panic!("the radar") };
        assert_eq!(words(&lines[0]), "Bauxite deposit 2 · location 4", "its number tells two of a kind apart");
        assert_eq!(r.view(&i, false, 35.0).size, Size::Compact);
        i.context.activity = Activity::Srv(Vehicle::Scarab);
        assert_eq!(r.view(&i, false, 36.0).moment, None, "deposits are the Rhino's");
    }

    #[test]
    fn docked_opens_for_six_seconds_then_stays_compact() {
        let mut r = Rhythm::default();
        let docked = Docked { station: "Jameson Memorial".into(), system: "Shinrarta Dezhra".into(), market_id: 9, exobio: 87_200_000, carto: 14_600_000, orders: Vec::new() };
        let i = Inputs { context: ctx(Activity::Docked), docked: Some(docked), ..Inputs::default() };
        // Docked already when Elite Nexus starts (or the overlay is switched on): that's no moment, nothing opens.
        assert_eq!(Rhythm::default().view(&i, false, 0.0).size, Size::Compact);
        prime(&mut r, &i);
        assert_eq!(r.view(&i, false, 0.0).size, Size::Expanded);
        let v = r.view(&i, false, 6.0);
        assert_eq!((v.size, compact_words(&v)), (Size::Compact, ("Sell here".into(), "101.8 M".into())));
    }

    #[test]
    fn trade_stop_in_supercruise_opens_when_dropping_out() {
        let mut r = Rhythm::default();
        let trade = Trade {
            name: "VOYAGER'S REST".into(),
            callsign: Some("Q2K-71N".into()),
            presence: Presence::Here,
            buy: true,
            commodity: "Tritium".into(),
            tonnes: Some(720),
            price: 49_015,
            age_secs: 7200,
            then: None,
        };
        let mut i = Inputs { context: ctx(Activity::Supercruise), trade: Some(trade), ..Inputs::default() };
        let v = r.view(&i, false, 0.0);
        assert_eq!((v.moment, v.size), (Some(Moment::Trade), Size::Compact));
        assert_eq!(compact_words(&v), ("Buy Tritium".into(), "Q2K-71N".into()));
        let unlisted = trade_card(&Trade { presence: Presence::Unknown, ..i.trade.clone().expect("trade") });
        assert_eq!((words(&unlisted.compact.lead), words(&unlisted.compact.trail)), ("Buy Tritium".into(), "Not listed yet".into()), "not here: in words, not the dot's colour alone");
        i.context.activity = Activity::Space;
        assert_eq!(r.view(&i, false, 10.0).size, Size::Expanded, "dropped out near it");
        assert_eq!(r.view(&i, false, 15.0).size, Size::Compact);
    }

    /// NetworX, forum #105 and #109: "if I scan a system and got set treshold 1M cr, let overlay shows which planets to
    /// scan above that value".
    #[test]
    fn when_the_fss_closes_it_lists_the_planets_worth_mapping() {
        use nexus_journal::{raw::scan_line, Event, EventCtx};
        use nexus_model::{Alerts, Model};
        let mut m = Model::default();
        let scan = |id: u32, class: &str, terraform: &str, mass: f64| {
            format!(r#"{{ "timestamp":"2026-10-25T10:02:{id:02}Z", "event":"Scan", "ScanType":"Detailed", "BodyName":"Alpha {id}", "BodyID":{id}, "StarSystem":"Alpha", "SystemAddress":100, "PlanetClass":"{class}", "TerraformState":"{terraform}", "MassEM":{mass}, "Parents":[{{"Star":0}}], "WasDiscovered":true, "WasMapped":false }}"#)
        };
        let lines = [
            r#"{ "timestamp":"2026-10-25T10:00:01Z", "event":"Commander", "FID":"F1", "Name":"Test" }"#.to_string(),
            r#"{ "timestamp":"2026-10-25T10:00:02Z", "event":"Location", "Docked":false, "StarSystem":"Alpha", "SystemAddress":100, "StarPos":[0.0,0.0,0.0], "Population":0, "Body":"Alpha", "BodyID":0, "BodyType":"Star" }"#.to_string(),
            r#"{ "timestamp":"2026-10-25T10:01:00Z", "event":"FSSDiscoveryScan", "Progress":0.5, "BodyCount":4, "NonBodyCount":0, "SystemName":"Alpha", "SystemAddress":100 }"#.to_string(),
            scan(1, "High metal content body", "Terraformable", 0.4),
            scan(2, "Icy body", "", 0.01),
            scan(3, "Water world", "", 1.1),
            r#"{ "timestamp":"2026-10-25T10:03:10Z", "event":"FSSBodySignals", "BodyName":"Alpha 2", "BodyID":2, "SystemAddress":100, "Signals":[{ "Type":"$SAA_SignalType_Biological;", "Type_Localised":"Biological", "Count":1 }] }"#.to_string(),
            r#"{ "timestamp":"2026-10-25T10:03:20Z", "event":"FSSBodySignals", "BodyName":"Alpha 4 a", "BodyID":4, "SystemAddress":100, "Signals":[{ "Type":"$SAA_SignalType_Biological;", "Type_Localised":"Biological", "Count":3 }] }"#.to_string(),
            r#"{ "timestamp":"2026-10-25T10:04:00Z", "event":"FSSAllBodiesFound", "SystemName":"Alpha", "SystemAddress":100, "Count":4 }"#.to_string(),
        ];
        let mut alerts = Alerts::live();
        for line in &lines {
            let (ts, name) = scan_line(line).expect("journal line");
            let ev = Event::parse(name, line).expect("typed parse");
            m.apply(&EventCtx { ts, name, line, live: true }, &ev, &mut alerts);
        }
        let gs = m.active().expect("a commander");
        let a = read_arrival(gs, 1_000_000).expect("the system");
        assert!(a.complete);
        assert_eq!(a.to_map.iter().map(|w| (w.body.as_str(), w.kind.as_str())).collect::<Vec<_>>(), [("1", "High metal content · terraformable"), ("3", "Water world")], "above the threshold, the most valuable first; the icy body isn't");
        // The bodies with biology, by their short names, the most signals first (one not scanned yet among them).
        assert_eq!(a.bio, [bio("4 a", 3, false), bio("2", 1, false)]);
        // The FSS open, then closed: the island opens with the list, once.
        let mut r = Rhythm::default();
        let mut i = Inputs { context: Context { activity: Activity::Supercruise, focus: GuiFocus::Fss, ..Context::default() }, arrival: Some(a), ..Inputs::default() };
        r.view(&i, false, 0.0);
        i.context.focus = GuiFocus::None;
        let v = r.view(&i, false, 10.0);
        assert_eq!((v.moment, v.size), (Some(Moment::Arrival), Size::Expanded), "the FSS closed");
        let Some(Row::Lines(lines)) = v.expanded.as_ref().and_then(|e| e.rows.last()) else { panic!("the list") };
        assert_eq!(lines.iter().map(|l| words(&l[0])).collect::<Vec<_>>(), ["1 High metal content · terraformable", "3 Water world"]);
        assert_eq!(r.view(&i, false, 18.0).size, Size::Compact, "for eight seconds");
        i.context.focus = GuiFocus::Fss;
        r.view(&i, false, 20.0);
        i.context.focus = GuiFocus::None;
        assert_eq!(r.view(&i, false, 30.0).size, Size::Compact, "once per system");
        // Every body found without the FSS screen seen open (found from the honk, or the overlay started later): the
        // list opens as soon as the island can show it. With a market pinned here the island is about that: the list
        // waits rather than open on the order, and opens once the order is gone.
        let mut r = Rhythm::default();
        i.trade = Some(tritium());
        assert_eq!(r.view(&i, false, 0.0).moment, Some(Moment::Trade));
        assert_eq!(r.view(&i, false, 9.0).size, Size::Compact, "not opened on the order");
        i.trade = None;
        let v = r.view(&i, false, 10.0);
        assert_eq!((v.moment, v.size), (Some(Moment::Arrival), Size::Expanded), "the list, once it can show");
        assert!(matches!(v.expanded.as_ref().and_then(|e| e.rows.last()), Some(Row::Lines(_))));
    }

    /// Review, 2026-12-05: near a body with a market pinned in the system, the order took the body's card. The body comes
    /// first and the order goes beside it.
    #[test]
    fn near_a_body_its_card_comes_first_and_a_pinned_order_goes_beside_it() {
        let mut r = Rhythm::default();
        let approach = Approach { body: "2 a".into(), conditions: vec!["0.31 g".into()], bio_signals: 4, genera: Vec::new(), value: 0, bonus: false, target: None, mapping: false, mapped_value: 0 };
        let mut i = Inputs { context: ctx(Activity::NearBody), approach: Some(approach), trade: Some(tritium()), ..Inputs::default() };
        let v = r.view(&i, false, 0.0);
        assert_eq!((v.moment, v.size), (Some(Moment::Approach), Size::Expanded));
        let Some(Row::Spread(groups)) = v.expanded.as_ref().and_then(|e| e.rows.last()) else { panic!("the order") };
        assert_eq!(groups.iter().map(|g| words(g)).collect::<Vec<_>>(), ["Buy Tritium", "Ray Gateway"], "open, the order ends the body's card");
        i.context.focus = GuiFocus::Saa;
        let v = r.view(&i, false, 1.0);
        let side = v.side.expect("the order beside it");
        assert_eq!((side.label.as_str(), side.value.as_str()), ("Buy", "Tritium"));
        i.approach = None;
        assert_eq!(r.view(&i, false, 2.0).moment, Some(Moment::Trade), "no body known: the order");
    }

    /// A species left unfinished on A 1, landed on A 2: the samples' positions are on another body, so no distance, "far
    /// enough" or dial comes from them; the count still shows. Back on A 1 they do.
    #[test]
    fn samples_on_another_body_measure_nothing() {
        use nexus_model::exobio::{SampleInProgress, SamplePoint};
        let mut gs = GameState::default();
        gs.location.system_address = 7;
        gs.exobio.current = Some(SampleInProgress {
            genus: "Bacterium".into(),
            species: "Bacterium Aurasus".into(),
            species_symbol: String::new(),
            variant: None,
            system_address: 7,
            body_id: 1,
            body_name: "Sys A 1".into(),
            points: vec![SamplePoint { lat: 10.0, lon: 20.0, ts: nexus_journal::Timestamp(0) }],
            stage: 1,
            started: nexus_journal::Timestamp(0),
            colony_range_m: Some(500),
            value: Some(1_000_000),
        });
        let here = Some(Here { pos: (10.0, 20.1), radius_m: 1_000_000.0, heading: 0.0 });
        let on = |name: &str, id: u32| Context { body: Some(nexus_model::context::BodyRef { name: name.into(), id: Some(id), system_address: 7 }), ..Context::default() };
        let other = read_sampling(&gs, &on("Sys A 2", 2), here).expect("the sample in progress");
        assert_eq!((other.stage, other.nearest_m, other.far_enough, other.dial.is_some()), (1, None, None, false));
        let same = read_sampling(&gs, &on("Sys A 1", 1), here).expect("the sample in progress");
        assert!(same.nearest_m.is_some() && same.far_enough.is_some() && same.dial.is_some());
    }

    /// The island's first look, in the same place with nothing going on: what comes after it is a moment.
    fn prime(r: &mut Rhythm, i: &Inputs) {
        r.view(&Inputs { context: i.context.clone(), ..Inputs::default() }, false, -10.0);
    }

    /// Alerts held while the station's menus are open come out when the menus close only while still recent; the
    /// docking answer, which the hold is for, always does.
    #[test]
    fn alerts_held_for_minutes_are_dropped_but_the_docking_answer() {
        use nexus_journal::Timestamp;
        let mut r = Rhythm::default();
        let mut i = Inputs { context: ctx(Activity::Docked), ..Inputs::default() };
        i.context.focus = GuiFocus::StationServices;
        prime(&mut r, &i);
        r.alert(&Alert::new(Timestamp(0), AlertKind::Trade, Priority::High, "Price alert").detail("Gold 9,000 Cr"));
        r.alert(&Alert::new(Timestamp(0), AlertKind::Navigation, Priority::Normal, "Docking granted").about(nexus_model::Topic::Docking).detail("Pad 4"));
        assert_ne!(r.view(&i, false, 0.0).size, Size::Expanded, "held while the menus are open");
        assert_ne!(r.view(&i, false, 300.0).size, Size::Expanded);
        // The menus close five minutes later: the price alert is old news, the docking answer still shows.
        i.context.focus = GuiFocus::None;
        let v = r.view(&i, false, 301.0);
        assert_eq!(v.moment, Some(Moment::Alert));
        assert_eq!(v.expanded.as_ref().and_then(|e| e.rows.first()).map(|row| matches!(row, Row::Header { top, .. } if top.text == "Docking granted")), Some(true), "{v:?}");
        assert!(r.queue.is_empty(), "the price alert was dropped");
    }

    /// Feeds journal lines and companion files to a model, as the app does.
    fn model_from(lines: &[&str], route: Option<&str>) -> nexus_model::Model {
        use nexus_journal::companion::{Companion, CompanionKind};
        use nexus_journal::{raw::scan_line, Event, EventCtx};
        use nexus_model::{Alerts, Model};
        let mut m = Model::default();
        let mut alerts = Alerts::live();
        for (n, line) in lines.iter().enumerate() {
            let (ts, name) = scan_line(line).expect("journal line");
            let ev = Event::parse(name, line).expect("typed parse");
            m.apply(&EventCtx { ts, name, line, live: true }, &ev, &mut alerts);
            // The route file, as the game writes it after the location is known.
            if n == 1
                && let Some(text) = route
            {
                m.apply_companion(&Companion::parse(CompanionKind::NavRoute, text).expect("NavRoute.json"), true, &mut alerts);
            }
        }
        m
    }

    /// Review, 2026-12-05: the list followed the FSD's target in hyperspace, which the game has already moved on to the
    /// hop after the one being jumped to; and a route planned on the Navigation page gave no list at all when the FSD's
    /// target (the game's next hop) wasn't one of its stops.
    #[test]
    fn the_jumps_ahead_count_from_the_system_being_jumped_to() {
        use crate::pages::navigation::Waypoint;
        let route = r#"{ "timestamp":"2026-11-04T10:00:03Z", "event":"NavRoute", "Route":[
            { "StarSystem":"Leesti", "SystemAddress":1, "StarPos":[0.0,0.0,0.0], "StarClass":"K" },
            { "StarSystem":"Uszaa", "SystemAddress":2, "StarPos":[14.0,0.0,0.0], "StarClass":"K" },
            { "StarSystem":"Orrere", "SystemAddress":3, "StarPos":[23.0,0.0,0.0], "StarClass":"T" },
            { "StarSystem":"Diso", "SystemAddress":4, "StarPos":[30.0,0.0,0.0], "StarClass":"DA" },
            { "StarSystem":"Lave", "SystemAddress":5, "StarPos":[40.0,0.0,0.0], "StarClass":"G" } ] }"#;
        let lines = [
            r#"{ "timestamp":"2026-11-04T10:00:01Z", "event":"Commander", "FID":"F1", "Name":"Test" }"#,
            r#"{ "timestamp":"2026-11-04T10:00:02Z", "event":"Location", "Docked":false, "StarSystem":"Leesti", "SystemAddress":1, "StarPos":[0.0,0.0,0.0], "Population":0, "Body":"Leesti", "BodyID":0, "BodyType":"Star" }"#,
            r#"{ "timestamp":"2026-11-04T10:00:04Z", "event":"FSDTarget", "Name":"Uszaa", "SystemAddress":2, "StarClass":"K", "RemainingJumpsInRoute":4 }"#,
            r#"{ "timestamp":"2026-11-04T10:01:00Z", "event":"StartJump", "JumpType":"Hyperspace", "StarSystem":"Uszaa", "SystemAddress":2, "StarClass":"K" }"#,
            r#"{ "timestamp":"2026-11-04T10:01:01Z", "event":"FSDTarget", "Name":"Orrere", "SystemAddress":3, "StarClass":"T", "RemainingJumpsInRoute":3 }"#,
        ];
        let m = model_from(&lines, Some(route));
        let gs = m.active().expect("a commander");
        let mining = MiningPrefs::default();
        fn src<'a>(route: Option<&'a PlannedRoute>, mining: &'a MiningPrefs) -> Sources<'a> {
            Sources { route, pins: &[], mining, copied: None, high_value: 1_000_000, now: 0, compass: None }
        }
        let names = |j: &Jump| j.ahead.iter().map(|s| s.system.clone()).collect::<Vec<_>>();
        let j = read_jump(gs, &src(None, &mining)).expect("a jump");
        assert_eq!((j.system.as_str(), j.arriving.as_ref().map(|(s, _)| s.as_str())), ("Orrere", Some("Uszaa")), "the target has moved on in hyperspace");
        assert_eq!(names(&j), ["Orrere", "Diso"], "the two after Uszaa, the system being jumped to");
        // A planned neutron route whose stops are several jumps apart: the game's route says what the next jumps are.
        let stop = |s: &str, jumps: u32| Waypoint { system: s.into(), pos: None, star_class: None, jumps, neutron: false, refuel: false, scoopable: Some(true), value: None, note: String::new() };
        let neutron = PlannedRoute::new("Neutron", String::new(), String::new(), vec![stop("Diso", 3), stop("Achenar", 9)]);
        assert_eq!(names(&read_jump(gs, &src(Some(&neutron), &mining)).expect("a jump")), ["Orrere", "Diso"], "Uszaa isn't a planned stop");
        // No route in the game: a planned route's stops, when the system is one of them.
        let mut alone = gs.clone();
        alone.nav_route.clear();
        let planned = PlannedRoute::new("Exact", String::new(), String::new(), vec![stop("Uszaa", 1), stop("Zaonce", 1), stop("Achenar", 2)]);
        let j = read_jump(&alone, &src(Some(&planned), &mining)).expect("a jump");
        assert_eq!((names(&j), j.ahead.last().map(|s| s.jumps)), (vec!["Zaonce".to_string(), "Achenar".to_string()], Some(2)));
        // A carrier's plan says nothing about the ship's jumps.
        let carrier = PlannedRoute::new("Carrier", String::new(), String::new(), planned.waypoints.clone());
        let j = read_jump(&alone, &src(Some(&carrier), &mining)).expect("a jump");
        assert_eq!((j.ahead.is_empty(), j.destination, j.jumps_left), (true, None, Some(3)), "nor about where the ship's route ends");
    }

    /// The Rhino's hold: its cargo list, while Status.json's figure agrees with it.
    #[test]
    fn the_rhinos_hold_shows_when_its_cargo_and_status_agree() {
        use nexus_journal::companion::{Companion, CompanionKind};
        use nexus_journal::events as ev;
        let mut gs = GameState::default();
        let status = |cargo: f64| {
            let text = format!(r#"{{ "timestamp":"2026-11-04T10:00:00Z", "event":"Status", "Flags":67108864, "Cargo":{cargo:.6} }}"#);
            match Companion::parse(CompanionKind::Status, &text) {
                Some(Companion::Status(st)) => st,
                _ => panic!("Status.json"),
            }
        };
        gs.status = Some(status(12.0));
        assert_eq!(rhino_hold(&gs), None, "no cargo list for the Rhino yet: the figure may be the ship's");
        let item = |name: &str, count: i64| ev::CargoItem { name: name.into(), count, ..Default::default() };
        gs.inventory.srv_cargo.snapshot(&[item("bauxite", 8), item("gold", 4)], Timestamp(1));
        assert_eq!(rhino_hold(&gs), Some(12));
        gs.status = Some(status(185.0));
        assert_eq!(rhino_hold(&gs), None, "back in the ship: the list is from the drive before");
    }

    #[test]
    fn a_long_list_of_planets_says_how_many_more() {
        let w = |n: u32| WorthMapping { body: format!("A {n}"), kind: "Rocky".into(), value: 1_000_000 };
        let lines = to_map_lines(&[w(1), w(2), w(3)], TO_MAP_LINES);
        assert_eq!(lines.len(), 3, "three fit");
        let lines = to_map_lines(&(1..=7).map(w).collect::<Vec<_>>(), TO_MAP_LINES);
        assert_eq!(lines.len(), TO_MAP_LINES);
        assert_eq!(lines.last().map(|l| l.iter().map(|g| words(g)).collect::<Vec<_>>()), Some(vec!["5 more worth mapping".to_string(), "5.0 M".to_string()]));
        // Two lines' room: one planet and the rest.
        let lines = to_map_lines(&(1..=4).map(w).collect::<Vec<_>>(), 2);
        assert_eq!(lines.iter().map(|l| words(&l[0])).collect::<Vec<_>>(), ["A 1 Rocky", "3 more worth mapping"]);
    }

    fn bio(body: &str, signals: u32, done: bool) -> BioBody {
        BioBody { body: body.into(), signals, done }
    }

    /// Gary Wimble, a supporter: "when scanning a system the display shows what planets have bio signs and this stays in
    /// the hud persistently when in the system". The small island names the bodies still to do, as many as fit whole.
    #[test]
    fn the_small_island_names_the_bodies_with_biology_still_to_do() {
        let lead = |bio: Vec<BioBody>| {
            let a = Arrival { bio, highlights: vec!["Earth-like world".into()], ..sample_arrival() };
            words(&arrival_card(&a).compact.lead)
        };
        assert_eq!(lead(vec![bio("2 a", 4, false), bio("4 b", 2, false), bio("7", 1, false), bio("1", 3, true)]), "Bio 2 a · 4 b · 7", "the done one drops off");
        assert_eq!(lead(vec![bio("A 2 a", 4, false), bio("A 4 b", 2, false), bio("B 7", 1, false), bio("B 8", 1, false), bio("C 1", 1, false)]), "Bio A 2 a · A 4 b +3", "the rest counted");
        assert_eq!(lead(vec![bio("ABC 12 a", 3, true), bio("ABC 7", 1, true)]), "Earth-like world", "all done: the other words");
        let a = Arrival { bio: vec![bio("2 a", 4, true), bio("4 b", 2, true)], ..sample_arrival() };
        assert_eq!(words(&arrival_card(&a).compact.lead), "Bio done on 2 bodies", "all done, nothing else to say");
        assert_eq!(lead(vec![bio("Very Long Planet Name 12 a", 4, false), bio("4 b", 2, false)]), "Bio on 2 bodies", "a name too long to show whole: the count");
        // The order: still to do, then the most signals, then by name.
        let mut list = vec![bio("1", 3, true), bio("7", 1, false), bio("4 b", 2, false), bio("2 a", 4, false), bio("3", 2, false)];
        sort_bio(&mut list);
        assert_eq!(list.iter().map(|b| b.body.as_str()).collect::<Vec<_>>(), ["2 a", "3", "4 b", "7", "1"]);
    }

    /// The open island: one chip per body with biology, its signals beside it, done ones struck through; no "Bio on N
    /// bodies" in the spread.
    #[test]
    fn the_open_island_has_a_chip_per_body_with_biology() {
        let a = Arrival { bio: vec![bio("2 a", 4, false), bio("1", 3, true)], ..sample_arrival() };
        let rows = arrival_card(&a).expanded.expect("open").rows;
        let Some(Row::Chips(chips)) = rows.iter().find(|r| matches!(r, Row::Chips(_))) else { panic!("the chips") };
        assert_eq!(chips, &vec![Chip { text: "2 a · 4".into(), done: false }, Chip { text: "1 · 3".into(), done: true }]);
        for r in &rows {
            if let Row::Spread(g) = r {
                assert!(g.iter().all(|g| !words(g).starts_with("Bio")), "{g:?}");
            }
        }
        // No highlight, no first discovery: no spread row at all.
        let plain = Arrival { highlights: Vec::new(), first_discovery: false, ..a };
        assert!(!arrival_card(&plain).expanded.expect("open").rows.iter().any(|r| matches!(r, Row::Spread(_))));
    }

    /// Every body found with biology still to do and nothing to map: the island opens on the chips once.
    #[test]
    fn every_body_found_opens_on_the_biology_too() {
        let mut r = Rhythm::default();
        let a = Arrival { bio: vec![bio("2 a", 4, false)], to_map: Vec::new(), complete: true, ..sample_arrival() };
        let i = Inputs { context: ctx(Activity::Supercruise), arrival: Some(a.clone()), ..Inputs::default() };
        let v = r.view(&i, false, 0.0);
        assert_eq!((v.moment, v.size), (Some(Moment::Arrival), Size::Expanded));
        // All done there: nothing new to show, it doesn't open.
        let mut r = Rhythm::default();
        let done = Arrival { bio: vec![bio("2 a", 4, true)], ..a };
        let i = Inputs { context: ctx(Activity::Supercruise), arrival: Some(done), ..Inputs::default() };
        assert_eq!(r.view(&i, false, 0.0).size, Size::Compact);
    }

    fn sample_arrival() -> Arrival {
        Arrival {
            system_address: 7,
            system: "Brestla AB-C d1-23".into(),
            scanned: 19,
            total: Some(31),
            value: 18_600_000,
            bio: Vec::new(),
            first_discovery: false,
            highlights: Vec::new(),
            worth_it: true,
            to_map: Vec::new(),
            complete: false,
        }
    }

    fn tritium() -> Trade {
        Trade { name: "Ray Gateway".into(), callsign: None, presence: Presence::Here, buy: true, commodity: "Tritium".into(), tonnes: Some(72), price: 49_015, age_secs: 60, then: None }
    }

    /// NetworX, forum #105 and #107: a pinned market showed and was gone after landing at the station; after a jump the
    /// island said where to land for the buy tag, then went away in a few seconds; "Keep it when idle" kept the island
    /// but empty. Walked through step by step, the order stays in view.
    #[test]
    fn a_pinned_order_stays_in_view_from_arrival_to_the_station_menu() {
        let mut r = Rhythm::default();
        let mut i = Inputs { context: ctx(Activity::Supercruise), trade: Some(tritium()), ..Inputs::default() };
        let step = |r: &mut Rhythm, i: &Inputs, t: f64| {
            let v = r.view(i, false, t);
            (v.moment, v.size, compact_words(&v))
        };
        let order = || ("Buy Tritium".to_string(), "Ray Gateway".to_string());
        assert_eq!(step(&mut r, &i, 0.0), (Some(Moment::Trade), Size::Compact, order()), "arrived in supercruise");
        i.context.focus = GuiFocus::ExternalPanel;
        assert_eq!(step(&mut r, &i, 1.0), (Some(Moment::Trade), Size::Compact, order()), "targeting it in the navigation panel");
        i.context.focus = GuiFocus::None;
        i.context.activity = Activity::Glide;
        assert_eq!(step(&mut r, &i, 2.0), (Some(Moment::Trade), Size::Compact, order()), "gliding to a surface port, the body not known yet");
        // The body known (as it is near one): its card, open, ends with the order.
        i.approach = Some(Approach { body: "2 a".into(), conditions: vec!["0.31 g".into()], bio_signals: 0, genera: Vec::new(), value: 0, bonus: false, target: None, mapping: false, mapped_value: 0 });
        let v = r.view(&i, false, 2.5);
        assert_eq!((v.moment, v.size), (Some(Moment::Approach), Size::Expanded));
        assert_eq!(v.expanded.as_ref().and_then(|e| e.rows.last()).map(|row| match row {
            Row::Spread(groups) => words(&groups[0]),
            _ => String::new(),
        }), Some("Buy Tritium".to_string()), "the order still in view");
        i.approach = None;
        i.context.activity = Activity::Supercruise;
        step(&mut r, &i, 3.0);
        i.context.activity = Activity::Space;
        assert_eq!(r.view(&i, false, 10.0).size, Size::Expanded, "dropped out near it");
        assert_eq!(step(&mut r, &i, 16.0), (Some(Moment::Trade), Size::Compact, order()), "settled, the order still there");
        i.docking = Some(Pad { station: "Ray Gateway".into(), number: Some(12) });
        assert_eq!(step(&mut r, &i, 20.0).0, Some(Moment::Docking), "the pad, until docked");
        i.docking = None;
        i.trade = None;
        i.docked = Some(Docked { station: "Ray Gateway".into(), system: "Diaguandri".into(), market_id: 7, exobio: 0, carto: 0, orders: vec![(true, "Tritium".into(), 49_015)] });
        i.context = Context { activity: Activity::Docked, focus: GuiFocus::StationServices, ..Context::default() };
        let pinned_here = ("Pinned here".to_string(), "Buy Tritium".to_string());
        assert_eq!(step(&mut r, &i, 30.0), (Some(Moment::Docked), Size::Compact, pinned_here.clone()), "in the station's menus: the order, not an empty capsule");
        assert_eq!(step(&mut r, &i, 300.0), (Some(Moment::Docked), Size::Compact, pinned_here), "and it stays");
    }

    #[test]
    fn kept_when_idle_it_keeps_the_next_jump_or_a_pinned_market() {
        let mut r = Rhythm::default();
        let carrier = pinned_card(&Pinned { buy: true, commodity: "Tritium".into(), station: "Q2K-71N".into(), system: "Sol".into(), carrier: true });
        assert_eq!(words(&carrier.compact.trail), "Q2K-71N", "a carrier by its callsign: it may have jumped from where it was pinned");
        let pinned = Pinned { buy: false, commodity: "Gold".into(), station: "Jameson Memorial".into(), system: "Shinrarta Dezhra".into(), carrier: false };
        let mut i = Inputs { context: ctx(Activity::Space), pinned: Some(pinned), ..Inputs::default() };
        assert_eq!(r.view(&i, false, 0.0).size, Size::Gone, "not kept: it fades away");
        let v = r.view(&i, true, 1.0);
        assert_eq!((v.moment, v.size, compact_words(&v)), (Some(Moment::Trade), Size::Compact, ("Sell Gold".into(), "Shinrarta Dezhra".into())), "kept: the market pinned elsewhere");
        i.jump = Some(jump());
        assert_eq!(compact_words(&r.view(&i, true, 2.0)), ("Scoopable".into(), "12 jumps left".into()), "a route first");
        i.context = ctx(Activity::Docked);
        assert_eq!(r.view(&i, true, 3.0).moment, Some(Moment::NextJump), "docked with nothing to sell: still the route");
        let empty = Inputs { context: ctx(Activity::Docked), ..Inputs::default() };
        assert_eq!(r.view(&empty, true, 4.0).size, Size::Minimal, "nothing at all: the small capsule");
    }

    #[test]
    fn panels_keep_the_words_and_danger_shows_only_critical_alerts() {
        let mut r = Rhythm::default();
        let mut i = Inputs { context: Context { activity: Activity::ChargingJump, focus: GuiFocus::InternalPanel, ..Context::default() }, jump: Some(jump()), ..Inputs::default() };
        let v = r.view(&i, false, 0.0);
        assert_eq!((v.size, compact_words(&v)), (Size::Compact, ("Scoopable".into(), "12 jumps left".into())), "a panel keeps the words, never open");
        i.context = Context { activity: Activity::Supercruise, danger: true, ..Context::default() };
        assert_eq!(r.view(&i, false, 1.0).size, Size::Gone, "gone in danger");
        r.alert(&Alert::new(Timestamp(0), AlertKind::Combat, Priority::High, "Interdiction"));
        assert_eq!(r.view(&i, false, 2.0).size, Size::Gone, "only critical alerts in danger");
        r.alert(&Alert::new(Timestamp(0), AlertKind::Combat, Priority::Critical, "Hull critical"));
        let v = r.view(&i, false, 3.0);
        assert_eq!((v.moment, v.size), (Some(Moment::Alert), Size::Expanded));
    }

    #[test]
    fn alerts_open_for_four_seconds_one_at_a_time() {
        let mut r = Rhythm::default();
        let i = Inputs { context: ctx(Activity::Supercruise), jump: Some(jump()), ..Inputs::default() };
        assert_eq!(r.view(&i, false, 0.0).moment, Some(Moment::NextJump));
        r.alert(&Alert::new(Timestamp(0), AlertKind::Exploration, Priority::High, "Earth-like world"));
        r.alert(&Alert::new(Timestamp(0), AlertKind::Mining, Priority::High, "Motherlode!"));
        r.alert(&Alert::new(Timestamp(0), AlertKind::Navigation, Priority::Low, "Arrived in Beta"));
        let v = r.view(&i, false, 1.0);
        assert_eq!((v.moment, v.size, v.next_change), (Some(Moment::Alert), Size::Expanded, Some(5.0)));
        let v = r.view(&i, false, 5.0);
        let Some(Row::Header { top, .. }) = v.expanded.as_ref().and_then(|e| e.rows.first()) else { panic!("a header") };
        assert_eq!(top.text, "Motherlode!", "the next alert in turn");
        let v = r.view(&i, false, 9.0);
        assert_eq!(v.moment, Some(Moment::NextJump), "back to what it was; low-priority alerts don't open it");
        assert!(r.queue.is_empty() && r.showing.is_none(), "nothing waiting");
    }

    #[test]
    fn a_second_thing_gets_a_side_capsule() {
        let mut r = Rhythm::default();
        let now = 1_000;
        let i = Inputs { context: ctx(Activity::OnFootPlanet), now, sampling: Some(sampling(2, 129)), carrier: Some(counting(now)), ..Inputs::default() };
        r.view(&i, false, 0.0);
        let v = r.view(&i, false, 5.0);
        assert_eq!((v.moment, v.size), (Some(Moment::Sampling), Size::Compact));
        let side = v.side.expect("the carrier beside it");
        assert_eq!((side.label.as_str(), side.value.as_str()), ("Carrier", "7:42"));
        let alone = Inputs { context: ctx(Activity::Supercruise), now, carrier: Some(counting(now)), ..Inputs::default() };
        let v = r.view(&alone, false, 6.0);
        assert_eq!((v.moment, v.side.is_none()), (Some(Moment::Carrier), true));
        assert_eq!(compact_words(&v), ("Carrier → Colonia".into(), "7:42 +5:00".into()));
    }

    fn counting(now: i64) -> CarrierJump {
        CarrierJump { to: "Colonia".into(), departs: now + 462, ready: now + 462 + COOLDOWN_SECS, cooling: false, estimated: true, squadron: false, both: false }
    }

    /// Your own carrier counts down while the squadron's cools after a jump, then your jump is cancelled: the squadron's
    /// old cooldown isn't news, so the island doesn't open "jumped to" for it.
    #[test]
    fn a_cancelled_jump_doesnt_open_the_other_carriers_old_cooldown() {
        let mut r = Rhythm::default();
        let now = 1_000;
        let squadron = CarrierJump { to: "Sol".into(), departs: now - 120, ready: now + 180, cooling: true, estimated: false, squadron: true, both: true };
        let mine = CarrierJump { both: true, ..counting(now) };
        let mut i = Inputs { context: ctx(Activity::Supercruise), now, carrier: Some(squadron.clone()), other_carrier: Some(mine), ..Inputs::default() };
        let v = r.view(&i, false, 0.0);
        assert_eq!((v.moment, v.size), (Some(Moment::Carrier), Size::Compact));
        assert_eq!(compact_words(&v).0, "Squadron cooldown", "which carrier, with two");
        let side = v.side.expect("the other carrier beside it");
        assert_eq!((side.label.as_str(), side.value.as_str()), ("Your carrier", "7:42"));
        i.carrier = Some(CarrierJump { both: false, ..squadron });
        i.other_carrier = None;
        let v = r.view(&i, false, 5.0);
        assert_eq!((v.size, compact_words(&v).0.as_str()), (Size::Compact, "Carrier cooldown"), "cancelled: nothing new, it stays closed");
    }

    /// Both carriers count down: each departure opens the island, for the carrier that just jumped, and the other's
    /// timer stays beside it.
    #[test]
    fn each_carriers_departure_opens_the_island() {
        let mut r = Rhythm::default();
        let now = 1_000;
        let mine = CarrierJump { departs: now + 60, ready: now + 60 + COOLDOWN_SECS, both: true, ..counting(now) };
        let squadron = CarrierJump { to: "Sol".into(), departs: now + 600, ready: now + 600 + COOLDOWN_SECS, squadron: true, ..mine.clone() };
        let mut i = Inputs { context: ctx(Activity::Supercruise), now, carrier: Some(mine.clone()), other_carrier: Some(squadron.clone()), ..Inputs::default() };
        assert_eq!(r.view(&i, false, 0.0).size, Size::Compact, "countdowns don't open it");
        i.now = now + 120;
        i.carrier = Some(CarrierJump { cooling: true, ..mine });
        let v = r.view(&i, false, 10.0);
        assert_eq!((v.size, compact_words(&v).0.as_str()), (Size::Expanded, "Your carrier cooldown"), "the first departure opens it");
        let v = r.view(&i, false, 20.0);
        let side = v.side.expect("the squadron's countdown beside it");
        assert_eq!((side.label.as_str(), side.value.as_str()), ("Squadron", "8:00"));
        i.now = now + 700;
        i.carrier = Some(CarrierJump { cooling: true, both: false, ..squadron });
        i.other_carrier = None;
        let v = r.view(&i, false, 30.0);
        assert_eq!(v.size, Size::Expanded, "and the second");
    }

    #[test]
    fn with_two_carriers_the_latest_departure_comes_first() {
        use nexus_journal::events as ev;
        let mut gs = GameState::default();
        let at = |s: &str| Timestamp::parse(s).expect("time");
        gs.carrier.id = Some(1);
        gs.squadron_carrier.id = Some(2);
        let request = |id: u64, to: &str, departs: &str| ev::CarrierJumpRequest { carrier_id: id, system_name: to.into(), system_address: 200, departure_time: Some(departs.into()), ..Default::default() };
        gs.carrier.on_jump_request(&request(1, "Beta", "2026-10-01T10:25:00Z"), at("2026-10-01T10:10:00Z"));
        gs.squadron_carrier.on_jump_request(&request(2, "Sol", "2026-10-01T10:22:00Z"), at("2026-10-01T10:07:00Z"));
        let both = read_carriers(&gs, at("2026-10-01T10:15:00Z").0);
        assert_eq!(both.iter().map(|c| (c.to.as_str(), c.cooling, c.both)).collect::<Vec<_>>(), [("Sol", false, true), ("Beta", false, true)], "the countdown that ends first first");
        let both = read_carriers(&gs, at("2026-10-01T10:23:00Z").0);
        assert_eq!(both.iter().map(|c| (c.to.as_str(), c.cooling)).collect::<Vec<_>>(), [("Sol", true), ("Beta", false)], "a departure's cooldown first, though the other's countdown ends sooner");
        let both = read_carriers(&gs, at("2026-10-01T10:26:00Z").0);
        assert_eq!(both.iter().map(|c| (c.to.as_str(), c.cooling)).collect::<Vec<_>>(), [("Beta", true), ("Sol", true)], "the latest departure first");
    }

    /// Alvarrune, forum #54: "Carrier cooldown timer" beside the time to the jump.
    #[test]
    fn the_carrier_counts_down_then_its_cooldown_and_opens_when_it_jumps() {
        let mut r = Rhythm::default();
        let now = 1_000;
        let mut i = Inputs { context: ctx(Activity::Supercruise), now, carrier: Some(counting(now)), ..Inputs::default() };
        let v = r.view(&i, false, 0.0);
        assert_eq!((v.moment, v.size), (Some(Moment::Carrier), Size::Compact), "a countdown doesn't open it");
        let card = carrier_card(i.carrier.as_ref().expect("carrier"), now);
        let rows = &card.expanded.as_ref().expect("open").rows;
        let Some(Row::Spread(groups)) = rows.get(1) else { panic!("the cooldown after it") };
        assert_eq!(groups.iter().map(|g| words(g)).collect::<Vec<_>>(), ["Then cooldown 5 min", "Can jump again in ≈12:42"], "an estimate before it has left");
        // Departed: the cooldown, counted from the departure (the commander wasn't aboard).
        i.now = now + 500;
        i.carrier = Some(CarrierJump { cooling: true, ..counting(now) });
        let v = r.view(&i, false, 10.0);
        assert_eq!((v.moment, v.size), (Some(Moment::Carrier), Size::Expanded), "the jump opens it");
        assert_eq!(compact_words(&v), ("Carrier cooldown".into(), "≈4:22".into()));
        let Some(Row::Spread(groups)) = v.expanded.as_ref().and_then(|e| e.rows.get(1)) else { panic!("where the figure comes from") };
        assert_eq!(words(&groups[0]), "Counted from the departure: it ends a little later");
        assert_eq!(r.view(&i, false, 15.0).size, Size::Compact, "then settles");
        // Beside something else: the side capsule says which it is.
        let side = carrier_side(i.carrier.as_ref().expect("carrier"), i.now);
        assert_eq!((side.label.as_str(), side.value.as_str(), side.tint), ("Cooldown", "≈4:22", Tint::Cyan));
        // A cooldown already running when the overlay starts doesn't open it.
        let mut fresh = Rhythm::default();
        assert_eq!(fresh.view(&i, false, 0.0).size, Size::Compact);
    }

    #[test]
    fn reads_the_carriers_countdown_then_its_cooldown_from_the_model() {
        use nexus_journal::events as ev;
        let mut gs = GameState::default();
        let at = |s: &str| Timestamp::parse(s).expect("time");
        gs.carrier.id = Some(3_716_323_840);
        gs.carrier.on_jump_request(&ev::CarrierJumpRequest { carrier_id: 3_716_323_840, system_name: "Beta".into(), system_address: 200, departure_time: Some("2026-10-01T10:25:00Z".into()), ..Default::default() }, at("2026-10-01T10:10:00Z"));
        let first = |s: &str| read_carriers(&gs, at(s).0).into_iter().next();
        let cj = first("2026-10-01T10:20:00Z").expect("countdown");
        assert_eq!((cj.to.as_str(), cj.cooling, cj.departs - at("2026-10-01T10:20:00Z").0, cj.ready - cj.departs, cj.both), ("Beta", false, 300, COOLDOWN_SECS, false));
        let cj = first("2026-10-01T10:26:00Z").expect("cooldown");
        assert_eq!((cj.cooling, cj.estimated, cj.ready), (true, true, at("2026-10-01T10:30:00Z").0));
        assert!(first("2026-10-01T10:31:00Z").is_none(), "free to jump");
    }

    #[test]
    fn expansions_are_at_least_two_seconds_apart() {
        let mut r = Rhythm::default();
        let docked = Docked { station: "A".into(), system: "S".into(), market_id: 1, exobio: 1, carto: 0, orders: Vec::new() };
        let mut i = Inputs { context: ctx(Activity::Docked), docked: Some(docked), ..Inputs::default() };
        prime(&mut r, &i);
        assert_eq!(r.view(&i, false, 0.0).size, Size::Expanded);
        // A sample right after docking can't happen, but any second trigger within two seconds waits its turn.
        i.context.activity = Activity::OnFootPlanet;
        i.sampling = Some(sampling(1, 0));
        let v = r.view(&i, false, 1.0);
        assert_eq!((v.size, v.next_change), (Size::Compact, Some(2.0)));
        assert_eq!(r.view(&i, false, 2.0).size, Size::Expanded, "two seconds after the first");
    }

    #[test]
    fn words_and_countdowns() {
        assert_eq!(countdown(462), "7:42");
        assert_eq!(countdown(3_900), "1:05:00");
        assert_eq!(countdown(-5), "0:00");
        assert_eq!(ago(30), "just now");
        assert_eq!(ago(7_200), "2 h ago");
        assert_eq!(turn(10.0, 350.0), 20);
        assert_eq!(turn(350.0, 10.0), -20);
        assert_eq!(north(90.0), -90, "facing east, north is to the left");
        for name in DEMOS {
            assert!(demo(name).is_some(), "{name}");
        }
        assert!(demo("nonsense").is_none());
    }

    #[test]
    fn reads_the_route_ahead() {
        let stops = [("A", "K", 1, false), ("B", "N", 1, true), ("C", "M", 2, false)];
        let (next, jumps, neutron) = summarise(stops.iter().copied());
        assert_eq!((next, jumps, neutron), (Some(("A", "K")), 4, Some(2)));
    }

    /// Play-test, 2026-11-04: the island said "docking denied", then nothing when the next request was granted.
    #[test]
    fn docking_granted_opens_the_island_like_denied_and_keeps_the_pad() {
        let mut r = Rhythm::default();
        let mut i = Inputs { context: ctx(Activity::Space), ..Inputs::default() };
        r.alert(&Alert::new(Timestamp(0), AlertKind::Navigation, Priority::Normal, "Docking denied").detail("Q2K-71N: too far away: ask again within 7.5 km"));
        let v = r.view(&i, false, 0.0);
        assert_eq!((v.moment, v.size), (Some(Moment::Alert), Size::Expanded), "denied opens it");
        r.alert(&Alert::new(Timestamp(0), AlertKind::Navigation, Priority::Normal, "Docking granted").detail("Pad 12 · Q2K-71N"));
        i.docking = Some(Pad { station: "Q2K-71N".into(), number: Some(12) });
        let v = r.view(&i, false, 5.0);
        assert_eq!((v.moment, v.size), (Some(Moment::Alert), Size::Expanded), "granted opens it too");
        let v = r.view(&i, false, 9.0);
        assert_eq!((v.moment, v.size), (Some(Moment::Docking), Size::Compact));
        assert_eq!(compact_words(&v), ("Q2K-71N".into(), "Pad 12".into()), "then the pad stays");
        i.context.activity = Activity::NearBody;
        assert_eq!(r.view(&i, false, 20.0).moment, Some(Moment::Docking), "a surface port, approached near its body");
        i.docking = None;
        i.context.activity = Activity::Docked;
        assert_eq!(r.view(&i, false, 60.0).moment, None, "docked: no pad to find");
    }

    /// Docking is usually requested from the left panel, so its answer arrives while that panel keeps the island
    /// small: the alert waits for the panel to close instead of running out unseen.
    #[test]
    fn alerts_wait_while_a_cockpit_panel_is_open() {
        let mut r = Rhythm::default();
        let mut i = Inputs { context: Context { activity: Activity::Space, focus: GuiFocus::ExternalPanel, ..Context::default() }, ..Inputs::default() };
        r.alert(&Alert::new(Timestamp(0), AlertKind::Navigation, Priority::Normal, "Docking granted").detail("Pad 12 · Q2K-71N"));
        i.docking = Some(Pad { station: "Q2K-71N".into(), number: Some(12) });
        let v = r.view(&i, false, 0.0);
        assert_eq!((v.moment, v.size, v.next_change), (Some(Moment::Docking), Size::Compact, None), "held, the pad showing, and nothing to wake up for");
        assert_eq!(r.view(&i, false, 30.0).moment, Some(Moment::Docking), "still held after its four seconds would have run out");
        i.context.focus = GuiFocus::None;
        let v = r.view(&i, false, 31.0);
        assert_eq!((v.moment, v.size, v.next_change), (Some(Moment::Alert), Size::Expanded, Some(35.0)), "shown once the panel closes");
        assert_eq!(r.view(&i, false, 35.0).moment, Some(Moment::Docking));
    }

    /// Play-test, 2026-11-04: Leesti → Uszaa → Orrere plotted in the galaxy map, and the island showed only Uszaa and
    /// "2 jumps", not where the route ends or how far that is.
    #[test]
    fn the_route_says_where_it_ends_and_how_far() {
        use nexus_journal::companion::RouteHop;
        let hop = |name: &str, addr: u64, x: f64| RouteHop { star_system: name.into(), system_address: addr, star_pos: [x, 0.0, 0.0], star_class: "K".into() };
        let mut gs = GameState::default();
        gs.location.system = "Leesti".into();
        gs.location.system_address = 1;
        gs.location.star_pos = Some([0.0, 0.0, 0.0]);
        gs.nav_route = vec![hop("Leesti", 1, 0.0), hop("Uszaa", 2, 14.2), hop("Orrere", 3, 23.44)];
        let mining = MiningPrefs::default();
        let src = Sources { route: None, pins: &[], mining: &mining, copied: Some("Uszaa"), high_value: 1_000_000, now: 0, compass: None };
        let j = read_jump(&gs, &src).expect("a route");
        assert_eq!((j.system.as_str(), j.jumps_left), ("Uszaa", Some(2)));
        // "On your clipboard" only when that system really was copied.
        assert!(j.on_clipboard);
        assert!(!read_jump(&gs, &Sources { copied: None, ..src }).expect("a route").on_clipboard);
        assert!(!read_jump(&gs, &Sources { copied: Some("Orrere"), ..src }).expect("a route").on_clipboard);
        assert_eq!(j.destination, Some(Destination { system: "Orrere".into(), tenths_ly: Some(234) }), "straight-line distance from here");
        let mut r = Rhythm::default();
        let mut i = Inputs { context: ctx(Activity::Supercruise), jump: Some(j.clone()), ..Inputs::default() };
        assert_eq!(compact_words(&r.view(&i, false, 0.0)), ("Scoopable".into(), "2 jumps · 23.4 ly".into()));
        i.context.focus = GuiFocus::GalaxyMap;
        let v = r.view(&i, false, 1.0);
        let Some(Row::Spread(groups)) = v.expanded.as_ref().and_then(|e| e.rows.last()) else { panic!("the destination row") };
        assert_eq!(groups.iter().map(|g| words(g)).collect::<Vec<_>>(), ["Orrere", "Scoopable", "23.4 ly away"], "named once, with its star");
        assert!(!v.expanded.as_ref().expect("open").rows.iter().any(|r| matches!(r, Row::Lines(_))), "not listed above it as well");
        // The last jump: the row says so rather than naming the system twice.
        let last = Jump { system: "Orrere".into(), jumps_left: Some(1), ..j.clone() };
        let v = jump_card(&last, &i.context);
        let Some(Row::Spread(groups)) = v.expanded.as_ref().and_then(|e| e.rows.last()) else { panic!("the destination row") };
        assert_eq!(words(&groups[0]), "Last jump of the route");
        // A planned stop three jumps away (a neutron route's) is the last stop, not the last jump.
        let far = jump_card(&Jump { jumps_left: Some(3), ..last }, &i.context);
        let Some(Row::Spread(groups)) = far.expanded.as_ref().and_then(|e| e.rows.last()) else { panic!("the destination row") };
        assert_eq!(words(&groups[0]), "Last stop of the route");
        // No position for the destination (a planned stop Spansh gave none): its name, and the jumps left as before.
        let unknown = Jump { destination: Some(Destination { system: "Orrere".into(), tenths_ly: None }), ..j };
        i.jump = Some(unknown.clone());
        i.context.focus = GuiFocus::None;
        assert_eq!(compact_words(&r.view(&i, false, 10.0)).1, "2 jumps left");
        let v = jump_card(&unknown, &i.context);
        let Some(Row::Spread(groups)) = v.expanded.as_ref().and_then(|e| e.rows.last()) else { panic!("the destination row") };
        assert_eq!(groups.iter().map(|g| words(g)).collect::<Vec<_>>(), ["Orrere", "Scoopable"], "no distance to show");
        assert_eq!(ly_words(1_234.4), "1,234 ly");
    }

    /// The compass's call comes before the body's card; a new call opens the island for a few seconds, a new figure for
    /// the same call doesn't, and the glide keeps it open.
    #[test]
    fn the_compass_call_opens_on_a_new_call_and_stays_open_in_the_glide() {
        let mut r = Rhythm::default();
        let low = crate::compass::demo("compass-low").expect("demo");
        let mut i = Inputs { context: ctx(Activity::NearBody), compass: Some(low.clone()), ..Inputs::default() };
        prime(&mut r, &i);
        let v = r.view(&i, false, 0.0);
        assert_eq!((v.moment, v.size), (Some(Moment::Compass), Size::Expanded));
        assert_eq!(compact_words(&v), ("Ease right 8°".into(), "12.6 km 139°".into()));
        assert_eq!(r.view(&i, false, 6.0).size, Size::Compact, "settles after a few seconds");
        // The same call with another figure: stays small.
        let mut nearer = low.clone();
        nearer.call.figure = Some("12.1 km".into());
        i.compass = Some(nearer);
        assert_eq!(r.view(&i, false, 7.0).size, Size::Compact);
        // The glide: open while it lasts.
        i.context.activity = Activity::Glide;
        i.compass = crate::compass::demo("compass-glide");
        assert_eq!(r.view(&i, false, 20.0).size, Size::Expanded);
        assert_eq!(r.view(&i, false, 40.0).size, Size::Expanded);
        // Not over the system map.
        i.context.focus = GuiFocus::SystemMap;
        assert_ne!(r.view(&i, false, 41.0).moment, Some(Moment::Compass));
        // Old data: yellow, open.
        i.context = ctx(Activity::NearBody);
        i.compass = crate::compass::demo("compass-stale");
        let v = r.view(&i, false, 50.0);
        assert_eq!(v.size, Size::Expanded);
        let Some(Row::Call { verb, figure, .. }) = v.expanded.as_ref().and_then(|e| e.rows.first()) else { panic!("the call row") };
        assert_eq!((verb.text.as_str(), verb.tint, figure.as_ref().map(|f| f.text.as_str())), ("No position", Tint::Yellow, Some("7 s")));
    }

    /// Every phase sheet has its moment, each with the call row, its two lines and the steps (a taxi: no steps).
    #[test]
    fn every_compass_moment_has_its_rows() {
        for name in crate::compass::DEMOS {
            let (_, open) = demo(name).expect(name);
            let rows = &open.expanded.as_ref().expect("open").rows;
            assert!(matches!(rows.first(), Some(Row::Call { .. })), "{name}");
            let steps = rows.iter().any(|r| matches!(r, Row::Steps { .. }));
            assert_eq!(steps, *name != "compass-taxi", "{name}");
        }
    }

    /// The open card's texts, row by row, for the checks below.
    fn open_texts(name: &str) -> Vec<String> {
        let (_, open) = demo(name).expect(name);
        let piece = |p: &Piece| if let Piece::Text(s) = p { s.text.clone() } else { String::new() };
        open.expanded
            .expect("open")
            .rows
            .iter()
            .map(|r| match r {
                Row::Header { top, bottom, .. } => format!("{} | {}", top.text, bottom.text),
                Row::Spread(g) => g.iter().map(|g| g.iter().map(piece).collect::<Vec<_>>().join(" ")).collect::<Vec<_>>().join(" | "),
                Row::Call { verb, figure, .. } => format!("{} | {}", verb.text, figure.as_ref().map(|f| f.text.clone()).unwrap_or_default()),
                _ => String::new(),
            })
            .collect()
    }

    /// Audit 2026-12-09 (visual): where to hand vouchers in and the goal a reward is for were cut off the alert's line;
    /// the route said "Neutron star" and "Neutron next" side by side; the count's dial and "0:10" said the same; a
    /// passenger's "0:41" had no word; a line began "then you are far enough".
    #[test]
    fn open_cards_say_each_thing_once_and_whole() {
        let v = open_texts("cg-vouchers");
        assert_eq!(v, ["8.7 M Cr aboard | More than twice your rebuy of 4.3 M Cr", "Hand in at Tarn's Port"]);
        assert_eq!(open_texts("cg-reward")[1], "Defence of the Orlov Convoys");
        // Short details stay on the line under the title; a long sentence isn't broken at a colon inside it.
        assert_eq!(open_texts("alert").len(), 1);
        assert_eq!(alert_lines("Nothing for 14 min. The game's servers may be down for maintenance, or EDDN itself stopped: Elite Nexus can't tell which.").1, None);
        assert!(!open_texts("route").iter().any(|r| r.contains("Neutron next")), "{:?}", open_texts("route"));
        assert!(open_texts("jump").iter().any(|r| r.contains("Neutron in 3")));
        assert_eq!(open_texts("compass-drop")[0], "Hold course | ");
        assert_eq!(open_texts("compass-taxi")[0], "12.6 km | ");
        assert!(open_texts("compass-taxi")[1].ends_with("· 0:41 at this speed"), "{:?}", open_texts("compass-taxi"));
        assert!(open_texts("compass-foot")[1].starts_with("Then you are far enough"), "{:?}", open_texts("compass-foot"));
    }

    /// M0013: on a multi-jump leg of a Spansh planned route, jumps left and "Neutron in N" count down with the game's
    /// live plotted route (or a direct FSD target) instead of staying frozen at the planned waypoint's initial count.
    #[test]
    fn planned_route_counts_down_across_in_game_hops() {
        use crate::pages::navigation::Waypoint;
        use nexus_journal::companion::RouteHop;
        use nexus_model::location::FsdTarget;

        let wp = |system: &str, class: &str, jumps: u32, neutron: bool| Waypoint {
            system: system.into(),
            pos: None,
            star_class: Some(class.into()),
            jumps,
            neutron,
            refuel: false,
            scoopable: Some(is_scoopable(class)),
            value: None,
            note: String::new(),
        };
        let route = PlannedRoute::new("Neutron", "Neutron test".into(), String::new(), vec![wp("Hop4-Neutron", "N", 4, true), wp("Dest", "G", 2, false)]);
        let hop = |name: &str, addr: u64, class: &str| RouteHop { star_system: name.into(), system_address: addr, star_pos: [0.0; 3], star_class: class.into() };

        let mut gs = GameState::default();
        gs.location.system = "Start".into();
        gs.location.system_address = 1;
        gs.nav_route = vec![hop("Start", 1, "K"), hop("Hop1", 2, "M"), hop("Hop2", 3, "K"), hop("Hop3", 4, "G"), hop("Hop4-Neutron", 5, "N")];
        gs.location.fsd_target = Some(FsdTarget { name: "Hop1".into(), system_address: 2, star_class: "M".into(), remaining_jumps: Some(4), ..Default::default() });
        let mining = MiningPrefs::default();
        let src = Sources { route: Some(&route), pins: &[], mining: &mining, copied: None, high_value: 0, now: 0, compass: None };

        let j0 = read_jump(&gs, &src).expect("jump 0");
        assert_eq!((j0.jumps_left, j0.neutron_in), (Some(6), Some(4)), "4 hops to neutron + 2 to Dest");

        // After two intermediate jumps (now in Hop2, 2 hops left to the neutron waypoint):
        gs.location.system = "Hop2".into();
        gs.location.system_address = 3;
        gs.location.fsd_target = Some(FsdTarget { name: "Hop3".into(), system_address: 4, star_class: "G".into(), remaining_jumps: Some(2), ..Default::default() });
        let j2 = read_jump(&gs, &src).expect("jump 2");
        assert_eq!((j2.jumps_left, j2.neutron_in), (Some(4), Some(2)));
        assert_eq!(active_leg_jumps(&gs, "Hop4-Neutron", 4), 2, "read_trade's leg countdown follows live hops too");

        // One jump left directly targeting the neutron waypoint, even if NavRoute was cleared:
        gs.location.system = "Hop3".into();
        gs.location.system_address = 4;
        gs.nav_route.clear();
        gs.location.fsd_target = Some(FsdTarget { name: "Hop4-Neutron".into(), system_address: 5, star_class: "N".into(), remaining_jumps: Some(1), ..Default::default() });
        let j3 = read_jump(&gs, &src).expect("jump 3");
        assert_eq!((j3.jumps_left, j3.neutron_in), (Some(3), Some(1)), "Neutron next");
    }
}
