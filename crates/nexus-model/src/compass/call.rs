//! The call: from the phase of the trip and the numbers, exactly one thing to do now, in words, with its figure and
//! when it matters, then the next thing. "Do nothing yet" is a call too. Small deviations get no call ("Straight on"),
//! and every boundary between two calls has room on both sides (hysteresis), so a figure hovering at a threshold never
//! makes the call flap.

use super::{approach_mps, bearing_words, clock_words, descend_in_s, distance_words, glide_long_m, glide_spread_m, slope_at, slope_for_entry, wrap180, Freshness, Numbers, Phase, RuleView, DESCENT_DEG, GLIDE_ALT_M, GLIDE_SLOPE_DEG, GLIDE_SLOW_M, THERE_AIR_M, THERE_GROUND_M};

/// What the call says to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    /// No position yet: the place is on this body; calls begin in orbital cruise.
    OnBody,
    /// Orbital cruise, the place behind the planet, lined up: stay high.
    StayHigh,
    /// Far off and low: orbital cruise is faster higher up.
    Climb,
    /// Above orbital cruise, with the place behind the planet.
    Lower,
    /// Too fast to nose down in time.
    SlowDown,
    /// Hold course: the moment to go down hasn't come.
    Hold,
    NoseDown,
    /// The slope, on the way down from orbital cruise and in the glide.
    Steeper,
    Shallower,
    HoldSlope,
    AimDown,
    /// Steering.
    Straight,
    Ease,
    Turn,
    TurnAround,
    /// From the air, near enough: land.
    LandHere,
    /// Landed and still: where it is from the nose.
    Direction,
    /// The sample rule: keep going this way.
    KeepGoing,
    FarEnough,
    There,
    /// In a taxi or another commander's ship: distance only.
    Distance,
    /// The data stopped while moving.
    NoPosition,
}

/// The glyph a call leads with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Lead {
    /// An arrow turned this many degrees clockwise from straight ahead (180: down, in the descent).
    Arrow(i16),
    /// A countdown ring: seconds left, of how many.
    Countdown { secs: u16, of: u16 },
    Body,
    Pin,
    Warn,
    Check,
}

/// A step of the whole trip, for the row of steps under the call.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Step {
    Orbit,
    Descend,
    Glide,
    FlyIn,
    Land,
    Go,
    Ship,
}

/// The steps in order, with their names.
pub const STEPS: [(Step, &str); 7] = [(Step::Orbit, "Orbit"), (Step::Descend, "Descend"), (Step::Glide, "Glide"), (Step::FlyIn, "Fly in"), (Step::Land, "Land"), (Step::Go, "Go"), (Step::Ship, "Ship")];

/// A step's state in the row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StepState {
    Done,
    Now,
    Later,
}

/// The row of steps around `now`, at most `room` of them (5 on the island, 4 in VR): one done before it when it fits.
pub fn steps(now: Step, room: usize) -> Vec<(&'static str, StepState)> {
    let n = STEPS.iter().position(|(s, _)| *s == now).unwrap_or(0);
    let room = room.clamp(1, STEPS.len());
    let from = n.saturating_sub(1).min(STEPS.len() - room);
    STEPS[from..from + room].iter().enumerate().map(|(i, (_, name))| (*name, match (i + from).cmp(&n) {
        std::cmp::Ordering::Less => StepState::Done,
        std::cmp::Ordering::Equal => StepState::Now,
        std::cmp::Ordering::Greater => StepState::Later,
    })).collect()
}

/// A piece of the compact island's right side: a value, or a caption.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Bit {
    pub text: String,
    pub value: bool,
}

fn value(text: impl Into<String>) -> Bit {
    Bit { text: text.into(), value: true }
}

fn caption(text: impl Into<String>) -> Bit {
    Bit { text: text.into(), value: false }
}

/// What voice says for a call.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct Speech {
    pub phrases: Vec<Phrase>,
    /// The bearing in it, whole degrees: said again once that is well out.
    pub bearing: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Phrase {
    pub text: String,
    /// It holds for a while: news the first time on an approach, not after every turn.
    pub once: bool,
}

impl Speech {
    fn once(text: &str) -> Speech {
        Speech { phrases: vec![Phrase { text: text.into(), once: true }], bearing: None }
    }

    fn then(mut self, next: impl Into<Speech>) -> Speech {
        let next = next.into();
        self.phrases.extend(next.phrases);
        self.bearing = self.bearing.or(next.bearing);
        self
    }
}

impl<T: Into<String>> From<T> for Speech {
    fn from(text: T) -> Speech {
        Speech { phrases: vec![Phrase { text: text.into(), once: false }], bearing: None }
    }
}

impl std::fmt::Display for Speech {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.phrases.iter().map(|p| p.text.as_str()).collect::<Vec<_>>().join(" "))
    }
}

/// One call.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Call {
    pub kind: Kind,
    pub lead: Lead,
    /// The thing to do: "Steeper", "Turn right 52°".
    pub verb: String,
    /// Its figure beside it: "30°", "12.6 km", "0:10".
    pub figure: Option<String>,
    /// Why, or what the figure means: "Aim 30° down: at 21° it ends 10.7 km past".
    pub why: String,
    /// What comes after: "Then up to 3.1 km to go: where a glide ends varies".
    pub next: String,
    pub step: Option<Step>,
    /// The compact island: its words on the left, and its right side.
    pub short_verb: String,
    pub short: Vec<Bit>,
    /// What voice says for it; no phrases: nothing.
    pub spoken: Speech,
    /// Made from old data: the data stopped.
    pub stale: bool,
}

impl Call {
    /// You're where the call wanted you: there, or far enough.
    pub fn done(&self) -> bool {
        matches!(self.kind, Kind::There | Kind::FarEnough)
    }
}

/// What is being guided to.
#[derive(Debug, Clone, PartialEq)]
pub struct Goal<'a> {
    /// The place's name ("Crater rim", "Your ship", "Bacterium Aurasus, next sample").
    pub name: &'a str,
    /// The body's short name.
    pub body: &'a str,
    /// The place is your ship.
    pub ship: bool,
    /// Samples analysed just before (the walk back after the third).
    pub samples_done: bool,
    /// A rule, not a point: far enough from the samples, as it stands now.
    pub rule: Option<RuleView>,
    /// The next stop's name, when there is one.
    pub after: Option<&'a str>,
}

/// Everything a call is made from.
#[derive(Debug, Clone, PartialEq)]
pub struct Situation<'a> {
    pub phase: Phase,
    pub goal: Goal<'a>,
    /// None without a position yet (supercruise), or for a rule.
    pub numbers: Option<Numbers>,
    /// Where you face, degrees (for a rule).
    pub heading: f64,
    pub fresh: Freshness,
}

/// Picks the calls one after another, keeping the last one so a boundary has room on both sides.
#[derive(Debug, Clone, Default)]
pub struct Caller {
    /// The last call made from fresh data, and the distance then.
    last: Option<Call>,
    last_dist: Option<f64>,
}

impl Caller {
    /// The call for this situation.
    pub fn call(&mut self, s: &Situation<'_>) -> Call {
        // On the ground (landed, a parked SRV, standing on foot) the game writes nothing while you keep still, and you
        // stop moving at once: silence there is the normal case, never "No position".
        let freshness = if s.phase.on_ground() { Freshness::Live } else { s.fresh };
        match freshness {
            Freshness::Live => {
                let prev = self.last.as_ref().map(|c| c.kind);
                let c = fresh(s, prev);
                self.last = Some(c.clone());
                if let Some(n) = &s.numbers {
                    self.last_dist = Some(n.dist_m);
                }
                c
            }
            Freshness::Stale { secs, drift_m } => {
                let last = self.last.as_ref();
                let dist = self.last_dist.map(distance_words);
                let why = match (last, &dist) {
                    (Some(c), Some(d)) => format!("Last call: {}, {d} out", lower_first(&c.verb)),
                    (Some(c), None) => format!("Last call: {}", lower_first(&c.verb)),
                    _ => "Nothing is called on old data".to_string(),
                };
                let next = match drift_m {
                    Some(m) => format!("Up to {} off by now: calls wait for the next fix", distance_words(m)),
                    None => "No calls on old data; they resume with the next fix".to_string(),
                };
                let secs = format!("{} s", secs.round() as i64);
                Call {
                    kind: Kind::NoPosition,
                    lead: Lead::Warn,
                    verb: "No position".into(),
                    figure: Some(secs.clone()),
                    why,
                    next,
                    step: last.and_then(|c| c.step),
                    short_verb: format!("No position for {secs}"),
                    short: dist.map(|d| vec![caption(format!("last: {d}"))]).unwrap_or_default(),
                    spoken: "No position. Hold what you have.".into(),
                    stale: true,
                }
            }
            Freshness::Lost { secs } => {
                let dist = self.last_dist.map(distance_words);
                let secs = format!("{} s", secs.round() as i64);
                Call {
                    kind: Kind::NoPosition,
                    lead: Lead::Warn,
                    verb: "No position".into(),
                    figure: Some(secs.clone()),
                    why: match &dist {
                        Some(d) => format!("Last known: {d} from {}", s.goal.name),
                        None => format!("Nothing known about where {} is from you", s.goal.name),
                    },
                    next: "Calls resume with the next fix".into(),
                    step: self.last.as_ref().and_then(|c| c.step),
                    short_verb: format!("No position for {secs}"),
                    short: dist.map(|d| vec![caption(format!("last: {d}"))]).unwrap_or_default(),
                    spoken: "No position. Hold what you have.".into(),
                    stale: true,
                }
            }
        }
    }

    /// Forgets the last call (a new target).
    pub fn reset(&mut self) {
        *self = Caller::default();
    }
}

fn lower_first(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_lowercase().chain(c).collect(),
        None => String::new(),
    }
}

fn side(turn: f64) -> &'static str {
    if turn > 0.0 { "right" } else { "left" }
}

/// Steering, from how far to turn: no call under 5° (out again past 8°), "Ease" to 20° (25° once easing, 15° once
/// turning), "Turn", and "Turn around" past 150° (135° once turning around).
pub fn steer(turn: f64, prev: Option<Kind>) -> Kind {
    let a = turn.abs();
    let straight = if prev == Some(Kind::Straight) { a < 8.0 } else { a < 5.0 };
    let around = if prev == Some(Kind::TurnAround) { a > 135.0 } else { a > 150.0 };
    let ease = match prev {
        Some(Kind::Ease) => a < 25.0,
        Some(Kind::Turn) => a < 15.0,
        _ => a < 20.0,
    };
    if straight {
        Kind::Straight
    } else if around {
        Kind::TurnAround
    } else if ease {
        Kind::Ease
    } else {
        Kind::Turn
    }
}

fn steer_words(kind: Kind, turn: f64) -> String {
    let deg = turn.abs().round() as i64;
    match kind {
        Kind::Straight => "Straight on".into(),
        Kind::Ease => format!("Ease {} {deg}°", side(turn)),
        Kind::TurnAround => "Turn around".into(),
        _ => format!("Turn {} {deg}°", side(turn)),
    }
}

/// Where something is from the nose, in words: "Ahead", "On your right", "Behind you, left".
pub fn direction_words(turn: f64) -> String {
    let a = turn.abs();
    let s = side(turn);
    if a < 20.0 {
        "Ahead".into()
    } else if a < 70.0 {
        format!("Ahead, {s}")
    } else if a < 110.0 {
        format!("On your {s}")
    } else if a < 172.0 {
        format!("Behind you, {s}")
    } else {
        "Behind you".into()
    }
}

/// Words for speech: units spelled out.
fn speakable(s: &str) -> String {
    s.replace(" km", " kilometres").replace(" m ", " metres ").replace("°", " degrees").replace(" m", " metres").replace("·", ",")
}

fn spoken(verb: &str, figure: Option<&str>) -> String {
    match figure {
        Some(f) => speakable(&format!("{verb}. {f}.")),
        None => speakable(&format!("{verb}.")),
    }
}

/// A turn for speech, in the air: "Ease right to 1 3 9." The bearing to match on the HUD, digit by digit, not the degrees
/// to go: those are out of date by the time they're said, and right is the other way with the planet above your head.
fn say_turn(kind: Kind, n: &Numbers) -> Speech {
    let digits = bearing_words(n.bearing).trim_end_matches('°').chars().map(String::from).collect::<Vec<_>>().join(" ");
    let text = match kind {
        Kind::Straight => return "Straight on.".into(),
        Kind::Ease => format!("Ease {} to {digits}.", side(n.turn)),
        Kind::TurnAround => format!("Turn around to {digits}."),
        _ => format!("Turn {} to {digits}.", side(n.turn)),
    };
    Speech { bearing: Some(n.bearing.round() as i64), ..text.into() }
}

/// A turn to make in the air before anything else, `figure` being what counts down beside it.
fn turn_call(kind: Kind, n: &Numbers, step: Step, figure: String, why: String, next: String) -> Call {
    let verb = steer_words(kind, n.turn);
    Call {
        kind,
        lead: Lead::Arrow(n.turn.round() as i16),
        figure: Some(figure.clone()),
        why,
        next,
        step: Some(step),
        short_verb: verb.clone(),
        short: vec![value(figure), caption(bearing_words(n.bearing))],
        spoken: say_turn(kind, n),
        verb,
        stale: false,
    }
}

/// How far from the place a glide of `slope` degrees down from `h` ends, m, and how far where it ends varies.
fn glide_miss(n: &Numbers, h: f64, slope: f64) -> (f64, f64) {
    (glide_long_m(n.radius_m, h, slope, n.dist_m).abs(), glide_spread_m(slope))
}

/// A call made from fresh data.
fn fresh(s: &Situation<'_>, prev: Option<Kind>) -> Call {
    let g = &s.goal;
    if let Some(r) = &g.rule {
        return rule_call(s, r, prev);
    }
    let Some(n) = s.numbers.as_ref().filter(|_| s.phase != Phase::Away) else {
        return Call {
            kind: Kind::OnBody,
            lead: Lead::Body,
            verb: format!("{} is here", g.name),
            figure: None,
            why: "Calls begin in orbital cruise".into(),
            next: format!("On {}: first, which way round", g.body),
            step: Some(super::call::Step::Orbit),
            short_verb: format!("{} is here", g.name),
            short: vec![caption(format!("on {}", g.body))],
            spoken: format!("{} is on this body. Calls begin in orbital cruise.", g.name).into(),
            stale: false,
        };
    };
    let d = distance_words(n.dist_m);
    let eta = n.arrive_s.map(|t| format!("{} at this speed", clock_words(t)));
    match s.phase {
        Phase::Passenger => Call {
            kind: Kind::Distance,
            lead: Lead::Pin,
            verb: d.clone(),
            figure: n.arrive_s.map(clock_words),
            why: format!("{} · bearing {}", g.name, bearing_words(n.bearing)),
            next: "You aren't flying: distance and arrival only".into(),
            step: None,
            short_verb: g.name.to_string(),
            short: vec![value(d.clone())],
            spoken: Speech::default(),
            stale: false,
        },
        Phase::Orbit => orbit(n, prev),
        Phase::Glide => glide(n, prev),
        Phase::Flight => flight(n, prev, &eta),
        Phase::Landed => landed(s, n, prev),
        _ => ground(s, n, prev, &eta),
    }
}

/// The heading still to mend on the way down, for the line under the aim: from 4° off, and close in, where the glide
/// no longer leaves time for it, from 2° once it passes half a kilometre aside.
fn ease_too(n: &Numbers) -> Option<String> {
    let close = n.dist_m < 100e3 && n.turn.abs() >= 2.0 && n.dist_m * n.turn.to_radians().sin().abs() > 500.0;
    (close || n.turn.abs() >= 4.0).then(|| format!("And {} to {}", steer_words(Kind::Ease, n.turn).to_lowercase(), bearing_words(n.bearing)))
}

/// How many times its height away a place is for the ship to be low for it. Recorded speeds while climbing go up about
/// in step with the height (10 km/s at 60 to 120 km, 43 at 250 to 500, 114 at 800 to 1,200; January 2027, one world), so
/// past this a climb should save more time than it takes. Worked out from those, not flown.
const LOW_RATIO: f64 = 10.0;

/// Seconds it takes to slow from `from` to `to` m/s in orbital cruise, and to start doing so. Recorded: 220 to 72 km/s in
/// 8 s with the nose going down (January 2027, one flight; the throttle isn't recorded).
fn slowing_s(from: f64, to: f64) -> f64 {
    5.0 + 7.0 * (from / to).max(1.0).ln()
}

fn orbit(n: &Numbers, prev: Option<Kind>) -> Call {
    let d = distance_words(n.dist_m);
    let brg = bearing_words(n.bearing);
    let speed = n.ground_mps.filter(|v| *v > 1.0);
    let going = matches!(prev, Some(Kind::NoseDown | Kind::Steeper | Kind::Shallower | Kind::HoldSlope));
    // Known to be above orbital cruise: the HUD has no angle up or down there, and level flight isn't faster than any.
    let above = n.in_cruise == Some(false);
    let lined_up = !going && n.turn.abs() < 20.0;
    // Too fast for the point to nose down, with just the time it takes to slow: far out speed is what you want. Also from
    // behind the planet, where "stay high" would say so too late. Said until it is a fifth slower than that.
    let slowing = prev == Some(Kind::SlowDown);
    if let (Some(v), Some(h), true) = (speed, n.alt_m, lined_up)
        && let Some(most) = approach_mps(n.radius_m, h)
        && let (limit, ahead_s) = (if slowing { 0.8 * most } else { most }, if slowing { 1.5 } else { 1.0 } * slowing_s(v, most * 0.8))
        && v > limit
        && (0.0..ahead_s).contains(&descend_in_s(n.radius_m, h, n.dist_m, v))
    {
        // Level, orbital cruise goes about twice as fast as a few degrees off it.
        let how = if above { "Throttle back" } else { "Nose 5° down, or throttle back" };
        let (v, under) = ((v / 1e3).round() as i64, (most * 0.8 / 1e3).round() as i64);
        return Call {
            kind: Kind::SlowDown,
            lead: Lead::Warn,
            verb: "Slow down".into(),
            figure: Some(d.clone()),
            why: format!("{v} km/s is too fast here: get under {under}"),
            next: format!("{how} · bearing {brg}"),
            step: Some(Step::Orbit),
            short_verb: "Slow down".into(),
            short: vec![value(format!("{v} km/s")), caption(brg)],
            spoken: Speech::from("Slow down.").then(Speech::once(&format!("{}.", how.replace('°', "")))),
            stale: false,
        };
    }
    // Far off and low: height is speed there, and a few degrees up should keep most of what level flight gives. Only
    // within orbital cruise.
    let top = n.cruise_top_m;
    // Known to some ten kilometres at best.
    let about = |t: f64| format!("under about {}", distance_words((t / 1e4).round() * 1e4));
    let (ratio, room, far_s) = if prev == Some(Kind::Climb) { (LOW_RATIO * 0.7, 0.95, 0.0) } else { (LOW_RATIO, 0.8, 60.0) };
    if let (Some(h), Some(v), true) = (n.alt_m, speed, lined_up && !above)
        && top.is_none_or(|t| h < t * room)
        && n.dist_m > h * ratio
        && n.dist_m / v > far_s
    {
        return Call {
            kind: Kind::Climb,
            lead: Lead::Arrow(0),
            verb: "Climb gently".into(),
            figure: Some(d.clone()),
            why: format!("Low for {d}: faster higher up · bearing {brg}"),
            next: match top {
                Some(t) => format!("5° up at most, staying {}", about(t)),
                None => "5° up at most, and stay in orbital cruise".into(),
            },
            step: Some(Step::Orbit),
            short_verb: "Climb gently".into(),
            short: vec![value(d), caption(brg)],
            spoken: "Climb gently, 5 degrees up at most.".into(),
            stale: false,
        };
    }
    if n.behind && above && lined_up {
        return Call {
            kind: Kind::Lower,
            lead: Lead::Arrow(180),
            verb: "Go lower".into(),
            figure: Some(d.clone()),
            why: format!("Exact angles start lower down · bearing {brg}"),
            next: match top {
                Some(t) => format!("Level off {}", about(t)),
                None => "Level off once you're in orbital cruise".into(),
            },
            step: Some(Step::Orbit),
            short_verb: "Go lower".into(),
            short: vec![value(d), caption(brg)],
            spoken: "Go lower, into orbital cruise.".into(),
            stale: false,
        };
    }
    if n.behind {
        let why = format!("Bearing {brg} · behind the planet, {d} round");
        let next = match speed {
            Some(v) => format!("Then stay high: about {} at this speed", clock_words(n.dist_m / v)),
            None => "Then stay high: orbital cruise is faster higher up".to_string(),
        };
        let behind = Speech::once("It is behind the planet.");
        // This far out a few degrees can wait for the count, which calls them from 5°.
        let turning = n.turn.abs() >= if prev == Some(Kind::Turn) { 5.0 } else { 10.0 };
        if turning {
            return Call { figure: None, spoken: behind.then(say_turn(Kind::Turn, n)), ..turn_call(Kind::Turn, n, Step::Orbit, d, why, next) };
        }
        return Call {
            kind: Kind::StayHigh,
            lead: Lead::Arrow(n.turn.round() as i16),
            verb: "Stay high".into(),
            figure: Some(d.clone()),
            why,
            next,
            step: Some(Step::Orbit),
            short_verb: "Stay high".into(),
            short: vec![caption(d)],
            spoken: behind.then(Speech::once("Stay high.")),
            stale: false,
        };
    }
    let turning = n.turn.abs() >= if prev == Some(Kind::Turn) { 15.0 } else { 20.0 };
    if turning {
        return turn_call(Kind::Turn, n, Step::Orbit, d, format!("Bearing {brg}: line it up before you go down"), "Then hold course until the count".into());
    }
    let (Some(v), Some(h)) = (speed, n.alt_m) else {
        let at = n.alt_m.map_or(DESCENT_DEG, |h| slope_for_entry(n.radius_m, h, DESCENT_DEG));
        let now = n.aim.map(|a| format!(" (now {}°)", a.round() as i64)).unwrap_or_default();
        return Call {
            kind: Kind::Hold,
            lead: Lead::Arrow(n.turn.round() as i16),
            verb: "Hold course".into(),
            figure: None,
            why: "No speed yet: the position must move two steps".into(),
            next: format!("Nose down at {}° below the horizon{now}", at.round() as i64),
            step: Some(Step::Descend),
            short_verb: "Hold course".into(),
            short: vec![value(d.clone())],
            spoken: "Hold course.".into(),
            stale: false,
        };
    };
    let w = descend_in_s(n.radius_m, h, n.dist_m, v);
    // How steep a straight line to the glide's end is when the glide begins: what the slopes a glide holds are about.
    // It is steeper up here, by the planet's curve. None: it would pass over.
    let straight = n.aim.and_then(|a| if h <= GLIDE_ALT_M { Some(a) } else { slope_at(n.radius_m, h, a, GLIDE_ALT_M) });
    // Once down, it stays down unless the line gets much shallower than it began.
    let down = w <= 0.0 || (going && (w <= 5.0 || straight.is_some_and(|s| s >= DESCENT_DEG - 10.0)));
    if down {
        // Late, the line is steeper than a glide holds: aim at the steepest it does.
        let steep = straight.unwrap_or(0.0);
        let entry = glide_aim(steep);
        let aimed = slope_for_entry(n.radius_m, h, entry);
        let aim = format!("{}°", aimed.round() as i64);
        let next = ease_too(n).unwrap_or_else(|| format!("The aim falls to about {}° as the glide begins", entry.round() as i64));
        // The nose is down: what the ship really does against the aim. Two degrees off are called until within one, but
        // not when the glide would end as near as its end varies anyway: close in, that is all two degrees move it.
        let pitched = prev != Some(Kind::NoseDown) && going;
        if let Some(slope) = n.slope.filter(|s| *s >= aimed - if pitched { 10.0 } else { 5.0 }) {
            let (off, at) = (slope - aimed, slope.round() as i64);
            let called = matches!(prev, Some(Kind::Steeper | Kind::Shallower));
            let (miss, spread) = glide_miss(n, h, slope);
            let near = steep <= GLIDE_SLOPE_DEG.1 && miss < if called { 0.5 * spread } else { spread };
            // Above orbital cruise the HUD shows no angle up or down: one flown by eye is good enough to some ten degrees.
            let on = near || off.abs() < if above { 10.0 } else if called { 1.0 } else { 2.0 };
            let (kind, verb, lead) = match on {
                true => (Kind::HoldSlope, "Hold this line", Lead::Check),
                false if off > 0.0 => (Kind::Shallower, "Shallower", Lead::Arrow(0)),
                false => (Kind::Steeper, "Steeper", Lead::Arrow(180)),
            };
            return Call {
                kind,
                lead,
                verb: verb.into(),
                figure: Some(aim.clone()),
                why: if steep > GLIDE_SLOPE_DEG.1 {
                    format!("Too steep to glide: aim {aim} and come back")
                } else if on {
                    format!("You're at {at}°: on the aim · bearing {brg}")
                } else {
                    format!("Aim {aim} down: you're at {at}° · bearing {brg}")
                },
                next,
                step: Some(Step::Descend),
                short_verb: verb.into(),
                short: vec![caption(format!("aim {aim} down"))],
                spoken: (if on { "Hold this line.".into() } else { format!("{verb}. Aim {} down.", aimed.round() as i64) }).into(),
                stale: false,
            };
        }
        return Call {
            kind: Kind::NoseDown,
            lead: Lead::Arrow(180),
            verb: "Nose down".into(),
            figure: Some(aim.clone()),
            why: if steep > GLIDE_SLOPE_DEG.1 {
                format!("Too steep to glide: aim {aim} and come back")
            } else {
                format!("Aim {}{aim} below the horizon · bearing {brg}", if above { "about " } else { "" })
            },
            next,
            step: Some(Step::Descend),
            short_verb: "Nose down".into(),
            short: vec![caption(format!("aim {aim} down"))],
            spoken: "Nose down now.".into(),
            stale: false,
        };
    }
    let count = clock_words(w);
    let next = format!("Then aim {}° down and follow the aim", slope_for_entry(n.radius_m, h, DESCENT_DEG).round() as i64);
    // A few degrees off up here is tens of kilometres aside, and close in the place swings away: lined up before the count
    // ends.
    let easing = n.turn.abs() >= if prev == Some(Kind::Ease) { 2.0 } else { 5.0 };
    if easing {
        let why = format!("Bearing {brg} · nose down in {count}");
        return turn_call(Kind::Ease, n, Step::Descend, count, why, next);
    }
    // Never "level off": level is where orbital cruise is fastest, and a few degrees down does no harm to the count.
    // Above orbital cruise a dive is the way into it.
    let early = !above && w > 10.0 && n.slope.is_some_and(|s| s >= 15.0);
    let verb = if early { "Too steep yet" } else { "Hold course" };
    Call {
        kind: Kind::Hold,
        lead: Lead::Countdown { secs: w.round().clamp(0.0, 9999.0) as u16, of: 30 },
        verb: verb.into(),
        figure: Some(count.clone()),
        why: if early { format!("Ease up to 10° down for now · bearing {brg}") } else { format!("Nose down when the count ends · bearing {brg}") },
        next,
        step: Some(Step::Descend),
        short_verb: verb.into(),
        short: vec![caption("nose down in"), value(count)],
        spoken: format!("{verb}. Nose down in {}.", w.round() as i64).into(),
        stale: false,
    }
}

/// The aim `aim` degrees below the horizon held to the slopes a glide holds ([`GLIDE_SLOPE_DEG`]): a figure outside them
/// would abort the glide.
pub fn glide_aim(aim: f64) -> f64 {
    aim.clamp(GLIDE_SLOPE_DEG.0, GLIDE_SLOPE_DEG.1)
}

/// Why the aim can't end the glide over the place: that takes a steeper or shallower one than a glide holds. None within.
fn out_of_glide(aim: f64) -> Option<String> {
    let (lo, hi) = GLIDE_SLOPE_DEG;
    let at = aim.round() as i64;
    if aim > hi {
        Some(format!("It takes {at}°, steeper than a glide holds: you pass it and come back"))
    } else if aim < lo {
        Some(format!("It takes {at}°, shallower than a glide holds: fly the rest after the glide"))
    } else {
        None
    }
}

fn glide(n: &Numbers, prev: Option<Kind>) -> Call {
    let d = distance_words(n.dist_m);
    let brg = bearing_words(n.bearing);
    let aimed = n.aim.map(glide_aim);
    let end = aimed.zip(n.alt_m).map(|(a, h)| glide_miss(n, h, a));
    // A little outside the slopes a glide holds still ends over the place, as near as any: nothing to come back for.
    let out = n.aim.filter(|_| end.is_none_or(|(off, spread)| off > spread)).and_then(out_of_glide);
    let dep = aimed.map_or(0, |a| a.round() as i64);
    // Under the height where its speed ends, the glide is as good as over: no slope changes where it comes out, and
    // close in the bearing swings round by itself.
    if n.alt_m.is_some_and(|h| h <= GLIDE_SLOW_M) {
        return Call {
            kind: Kind::HoldSlope,
            lead: Lead::Check,
            verb: "The glide is ending".into(),
            figure: Some(d.clone()),
            why: "It slows down over the last few kilometres".into(),
            next: "Then fly the rest: the nose may lift by itself".into(),
            step: Some(Step::Glide),
            short_verb: "Glide ending".into(),
            short: vec![value(d)],
            spoken: "The glide is ending.".into(),
            stale: false,
        };
    }
    let turning = n.turn.abs() >= if prev == Some(Kind::Turn) { 10.0 } else { 15.0 };
    if turning {
        return turn_call(Kind::Turn, n, Step::Glide, d, format!("Bearing {brg}: line it up while you glide"), format!("Then aim {dep}° down"));
    }
    // What is left when the glide ends, on the aim: a range, as where it ends varies.
    let next = ease_too(n).unwrap_or_else(|| match end {
        Some((off, _)) if !off.is_finite() => "Then come back to it: the glide passes over".into(),
        Some((off, spread)) if off > spread => format!("Then {} to {} to go", distance_words(off - spread), distance_words(off + spread)),
        Some((off, spread)) => format!("Then up to {} to go: where a glide ends varies", distance_words(off + spread)),
        None => format!("Then fly the rest: {d} from here"),
    });
    let aim = format!("aim {dep}° down");
    let (Some(long), Some(slope)) = (n.long_m, n.slope) else {
        return Call {
            kind: Kind::AimDown,
            lead: Lead::Arrow(180),
            verb: format!("Aim {dep}° down"),
            figure: None,
            why: out.clone().unwrap_or_else(|| "Your slope isn't known yet: a few seconds".into()),
            next,
            step: Some(Step::Glide),
            short_verb: "Aim down".into(),
            short: vec![caption(aim)],
            spoken: format!("Aim {dep} down.").into(),
            stale: false,
        };
    };
    // On it while it ends within a tenth of the way (2 km at least); out again past half as much more. A place outside
    // the slopes a glide holds can't be met: on it while the slope is within 3° of the aim (5° once holding).
    // Nor is there a correction to give for less than where a glide ends varies by: over hills it would flap.
    let tol = (0.1 * n.dist_m).max(2_000.0).max(aimed.map_or(0.0, glide_spread_m));
    let off_aim = slope - dep as f64;
    let hold = match (&out, prev == Some(Kind::HoldSlope)) {
        (Some(_), held) => off_aim.abs() < if held { 5.0 } else { 3.0 },
        (None, true) => long.abs() < 1.5 * tol,
        (None, false) => long.abs() < tol,
    };
    let slope = slope.round() as i64;
    if hold {
        return Call {
            kind: Kind::HoldSlope,
            lead: Lead::Check,
            verb: "Hold this slope".into(),
            figure: Some(format!("{slope}°")),
            why: out.clone().unwrap_or_else(|| format!("It ends within about {} of the place", distance_words(long.abs() + glide_spread_m(n.slope.unwrap_or(DESCENT_DEG))))),
            next,
            step: Some(Step::Glide),
            short_verb: "Hold this slope".into(),
            short: vec![caption(format!("{slope}° down"))],
            spoken: "Hold this slope.".into(),
            stale: false,
        };
    }
    let (kind, verb, why, lead) = match &out {
        Some(o) if off_aim < 0.0 => (Kind::Steeper, "Steeper", format!("Aim {dep}° down, not {slope}°. {o}"), Lead::Arrow(180)),
        Some(o) => (Kind::Shallower, "Shallower", format!("Aim {dep}° down, not {slope}°. {o}"), Lead::Arrow(0)),
        None if long.is_infinite() => (Kind::Steeper, "Steeper", format!("Aim {dep}° down: at {slope}° you pass over it"), Lead::Arrow(180)),
        None if long > 0.0 => (Kind::Steeper, "Steeper", format!("Aim {dep}° down: at {slope}° it ends {} past", distance_words(long)), Lead::Arrow(180)),
        None => (Kind::Shallower, "Shallower", format!("Aim {dep}° down: at {slope}° it ends {} short", distance_words(long)), Lead::Arrow(0)),
    };
    Call {
        kind,
        lead,
        verb: verb.into(),
        figure: Some(format!("{dep}°")),
        why,
        next,
        step: Some(Step::Glide),
        short_verb: verb.into(),
        short: vec![caption(aim)],
        spoken: format!("{verb}. Aim {dep} down.").into(),
        stale: false,
    }
}

fn flight(n: &Numbers, prev: Option<Kind>, eta: &Option<String>) -> Call {
    let d = distance_words(n.dist_m);
    let brg = bearing_words(n.bearing);
    let near = if prev == Some(Kind::LandHere) { n.dist_m <= THERE_AIR_M * 1.3 } else { n.dist_m <= THERE_AIR_M };
    if near {
        return Call {
            kind: Kind::LandHere,
            lead: Lead::Pin,
            verb: "Land here".into(),
            figure: Some(d.clone()),
            why: format!("Within about {}: the position moves that much at a time while flying", distance_words(THERE_AIR_M)),
            next: "Then drive or walk the rest".into(),
            step: Some(Step::FlyIn),
            short_verb: "Land here".into(),
            short: vec![value(d.clone())],
            spoken: "Land here.".into(),
            stale: false,
        };
    }
    let kind = steer(n.turn, prev);
    let verb = steer_words(kind, n.turn);
    // Off course, the heading to match counts for more than when you arrive.
    let beside = if kind == Kind::Straight { n.arrive_s.map(clock_words) } else { Some(brg.clone()) };
    Call {
        kind,
        lead: Lead::Arrow(n.turn.round() as i16),
        figure: Some(d.clone()),
        why: format!("Bearing {brg} · {}", eta.as_deref().unwrap_or("speed not known yet")),
        next: "Then land where it is flat, near it".into(),
        step: Some(Step::FlyIn),
        short_verb: verb.clone(),
        short: std::iter::once(value(d.clone())).chain(beside.map(caption)).collect(),
        spoken: say_turn(kind, n).then(format!("{}.", speakable(&d))),
        verb,
        stale: false,
    }
}

fn there(s: &Situation<'_>, n: &Numbers) -> Call {
    let next = match s.goal.after {
        Some(a) => format!("Next: {a}"),
        None => "That was the last stop of the plan".to_string(),
    };
    Call {
        kind: Kind::There,
        lead: Lead::Check,
        verb: "You are there".into(),
        figure: Some(distance_words(n.dist_m)),
        why: format!("Within {} of {}", distance_words(THERE_GROUND_M), s.goal.name),
        next,
        step: Some(if s.goal.ship { Step::Ship } else { Step::Go }),
        short_verb: "There".into(),
        short: vec![caption(s.goal.name)],
        spoken: format!("You are there. {}.", s.goal.name).into(),
        stale: false,
    }
}

fn at_ground(n: &Numbers, prev: Option<Kind>) -> bool {
    if prev == Some(Kind::There) { n.dist_m <= THERE_GROUND_M * 1.4 } else { n.dist_m <= THERE_GROUND_M }
}

fn landed(s: &Situation<'_>, n: &Numbers, prev: Option<Kind>) -> Call {
    if at_ground(n, prev) {
        return there(s, n);
    }
    let d = distance_words(n.dist_m);
    let verb = direction_words(n.turn);
    let brg = bearing_words(n.bearing);
    Call {
        kind: Kind::Direction,
        lead: Lead::Arrow(n.turn.round() as i16),
        figure: None,
        why: format!("{d} · bearing {brg}"),
        next: "Drive or walk: calls go on in the SRV and on foot".into(),
        step: Some(Step::Land),
        short_verb: verb.clone(),
        short: vec![value(d.clone()), caption(brg)],
        spoken: format!("{}. {}.", verb, speakable(&d)).replace("Behind you", "It is behind you").replace("Ahead", "It is ahead").into(),
        verb,
        stale: false,
    }
}

fn ground(s: &Situation<'_>, n: &Numbers, prev: Option<Kind>, eta: &Option<String>) -> Call {
    if at_ground(n, prev) {
        return there(s, n);
    }
    let g = &s.goal;
    let d = distance_words(n.dist_m);
    let kind = steer(n.turn, prev);
    // At driving and walking pace a small turn is just a direction: "Right 14°", no "ease".
    let verb = if kind == Kind::Ease { let w = steer_words(kind, n.turn); w[5..6].to_uppercase() + &w[6..] } else { steer_words(kind, n.turn) };
    let brg = bearing_words(n.bearing);
    let (why, next) = if g.ship {
        (format!("{} · bearing {brg}", g.name), if g.samples_done { "Samples done: 3 of 3".to_string() } else { "Then you are back aboard".to_string() })
    } else {
        let next = match g.after {
            Some(a) => format!("Then {a}"),
            None => format!("Then: you are there within {}", distance_words(THERE_GROUND_M)),
        };
        (format!("Bearing {brg} · {}", eta.as_deref().unwrap_or(g.name)), next)
    };
    let spoken = if g.ship && g.samples_done { format!("Samples done. Your ship: {}", spoken(&verb, Some(&d))) } else { spoken(&verb, Some(&d)) };
    Call {
        kind,
        lead: Lead::Arrow(n.turn.round() as i16),
        figure: Some(d.clone()),
        why,
        next,
        step: Some(if g.ship { Step::Ship } else { Step::Go }),
        short_verb: verb.clone(),
        short: vec![value(d.clone()), if g.ship { caption(brg) } else { caption(n.arrive_s.map(clock_words).unwrap_or(brg)) }],
        spoken: spoken.into(),
        verb,
        stale: false,
    }
}

/// The sample rule: keep going the way you face when that's about as short as turning to the nearest point that
/// counts (within 40 m of it; 80 m once keeping on), else turn to that point.
fn rule_call(s: &Situation<'_>, r: &RuleView, prev: Option<Kind>) -> Call {
    let samples = match r.samples {
        1 => "the sample",
        2 => "both samples",
        _ => "every sample",
    };
    let far = if prev == Some(Kind::FarEnough) { r.nearest_sample_m >= r.range - 5.0 } else { r.clear };
    if far {
        return Call {
            kind: Kind::FarEnough,
            lead: Lead::Check,
            verb: "Far enough".into(),
            figure: None,
            why: format!("{} m from the nearest sample: the next one counts here", r.nearest_sample_m.round() as i64),
            next: format!("{} · colony range {} m", s.goal.name, r.range.round() as i64),
            step: Some(Step::Go),
            short_verb: "Far enough".into(),
            short: vec![caption(format!("{} m from the nearest", r.nearest_sample_m.round() as i64))],
            spoken: "Far enough.".into(),
            stale: false,
        };
    }
    let to_nearest = wrap180(r.nearest_bearing - s.heading);
    let keep = if prev == Some(Kind::KeepGoing) { r.along_m <= r.nearest_m + 80.0 } else { r.along_m <= r.nearest_m + 40.0 };
    if keep {
        let along = format!("{} m", r.along_m.round() as i64);
        let next = if to_nearest.abs() >= 10.0 && r.nearest_m + 5.0 < r.along_m {
            format!("Or {} m if you turn {}° {}", r.nearest_m.round() as i64, to_nearest.abs().round() as i64, side(to_nearest))
        } else {
            format!("{} · colony range {} m", s.goal.name, r.range.round() as i64)
        };
        return Call {
            kind: Kind::KeepGoing,
            lead: Lead::Arrow(0),
            verb: "Keep going".into(),
            figure: Some(along.clone()),
            why: format!("then you are far enough from {samples}"),
            next,
            step: Some(Step::Go),
            short_verb: "Keep going".into(),
            short: vec![value(along.clone()), caption("to far enough")],
            spoken: speakable(&format!("Keep going, {along}.")).into(),
            stale: false,
        };
    }
    let kind = match steer(to_nearest, prev) {
        Kind::Straight => Kind::Ease,
        k => k,
    };
    let verb = steer_words(kind, to_nearest);
    let near = format!("{} m", r.nearest_m.round() as i64);
    Call {
        kind,
        lead: Lead::Arrow(to_nearest.round() as i16),
        figure: Some(near.clone()),
        why: format!("then you are far enough from {samples}"),
        next: format!("Or {} m straight on", r.along_m.round() as i64),
        step: Some(Step::Go),
        short_verb: verb.clone(),
        short: vec![value(near.clone()), caption("to far enough")],
        spoken: spoken(&verb, Some(&near)).into(),
        verb,
        stale: false,
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{kit, R};
    use super::super::{sample_rule_local, Motion};
    use super::*;

    /// The world the recorded approaches were flown on.
    const WORLD_R: f64 = 3_359_783.0;

    fn goal(name: &str) -> Goal<'_> {
        Goal { name, body: "4 a", ship: false, samples_done: false, rule: None, after: None }
    }

    fn at(phase: Phase, n: Numbers) -> Call {
        Caller::default().call(&Situation { phase, goal: goal("Crater rim"), numbers: Some(n), heading: n.bearing - n.turn, fresh: Freshness::Live })
    }

    #[test]
    fn arriving_without_a_position() {
        let c = Caller::default().call(&Situation { phase: Phase::Away, goal: goal("Crater rim"), numbers: None, heading: 0.0, fresh: Freshness::Live });
        assert_eq!((c.kind, c.verb.as_str(), c.why.as_str()), (Kind::OnBody, "Crater rim is here", "Calls begin in orbital cruise"));
        assert_eq!(c.lead, Lead::Body);
    }

    /// The design's sample flight, phase by phase: the same figures give the same calls.
    #[test]
    fn the_sample_flight_calls() {
        let far = at(Phase::Orbit, kit(2_950e3, 132.0, 80.0, Some(80.0), 14_200.0, Some(0.0), Some(310e3)));
        assert_eq!(far.verb, "Turn right 52°");
        assert_eq!(far.why, "Bearing 132° · behind the planet, 2,950 km round");
        assert_eq!(far.next, "Then stay high: about 3:28 at this speed");

        let drop = at(Phase::Orbit, kit(90e3, 131.0, 134.0, Some(133.0), 3_100.0, Some(-40.0), Some(46e3)));
        assert_eq!((drop.kind, drop.verb.as_str(), drop.figure.as_deref()), (Kind::Hold, "Hold course", Some("0:10")));
        assert_eq!(drop.lead, Lead::Countdown { secs: 10, of: 30 });
        assert_eq!(drop.why, "Nose down when the count ends · bearing 131°");

        let glide = at(Phase::Glide, kit(23_000.0, 136.0, 135.0, Some(135.0), 2_334.0, Some(-896.0), Some(17_200.0)));
        assert_eq!((glide.kind, glide.verb.as_str(), glide.figure.as_deref()), (Kind::Steeper, "Steeper", Some("30°")));
        assert_eq!(glide.why, "Aim 30° down: at 21° it ends 10.7 km past");
        assert_eq!(glide.next, "Then up to 3.1 km to go: where a glide ends varies");

        let low = at(Phase::Flight, kit(12_600.0, 139.0, 131.0, Some(133.0), 310.0, Some(-12.0), Some(2_400.0)));
        assert_eq!((low.kind, low.verb.as_str(), low.figure.as_deref()), (Kind::Ease, "Ease right 8°", Some("12.6 km")));
        assert_eq!(low.why, "Bearing 139° · 0:41 at this speed");
        assert!(low.short.contains(&caption("139°")), "off course the small island says the heading to match");

        let landed = at(Phase::Landed, kit(1_800.0, 214.0, 20.0, None, 0.0, None, Some(0.0)));
        assert_eq!((landed.kind, landed.verb.as_str()), (Kind::Direction, "Behind you, left"));
        assert_eq!(landed.why, "1.8 km · bearing 214°");

        let srv = at(Phase::Srv, kit(1_100.0, 214.0, 200.0, Some(203.0), 18.0, None, Some(2.0)));
        assert_eq!((srv.verb.as_str(), srv.figure.as_deref()), ("Right 14°", Some("1.1 km")));
        assert_eq!(srv.next, "Then: you are there within 25 m");

        let to_ship = Caller::default().call(&Situation {
            phase: Phase::Foot,
            goal: Goal { ship: true, samples_done: true, ..goal("Your ship") },
            numbers: Some(Numbers::from_parts(640.0, 251.0, 79.0, None, Some(0.0), None, None, R)),
            heading: 79.0,
            fresh: Freshness::Live,
        });
        assert_eq!((to_ship.kind, to_ship.verb.as_str(), to_ship.figure.as_deref()), (Kind::TurnAround, "Turn around", Some("640 m")));
        assert_eq!((to_ship.why.as_str(), to_ship.next.as_str()), ("Your ship · bearing 251°", "Samples done: 3 of 3"));
    }

    #[test]
    fn the_sample_rule_calls_keep_going_then_far_enough() {
        let at_ = |d: f64, b: f64| (d * b.to_radians().sin(), d * b.to_radians().cos());
        let r = sample_rule_local(40.0, &[at_(310.0, 250.0), at_(620.0, 170.0)], 500.0);
        let mut caller = Caller::default();
        let situation = |rule| Situation { phase: Phase::Foot, goal: Goal { rule: Some(rule), ..goal("Bacterium Aurasus") }, numbers: None, heading: 40.0, fresh: Freshness::Live };
        let c = caller.call(&situation(r));
        assert_eq!((c.kind, c.verb.as_str(), c.figure.as_deref()), (Kind::KeepGoing, "Keep going", Some("207 m")));
        assert_eq!(c.why, "then you are far enough from both samples");
        let clear = sample_rule_local(40.0, &[at_(510.0, 250.0)], 500.0);
        let c = caller.call(&situation(clear));
        assert_eq!(c.kind, Kind::FarEnough);
        assert!(c.done());
        // Back inside by a few metres (the position steps): still far enough, no flapping.
        let edge = sample_rule_local(40.0, &[at_(497.0, 250.0)], 500.0);
        assert_eq!(caller.call(&situation(edge)).kind, Kind::FarEnough);
    }

    /// Small deviations get no call, and a turn hovering at a boundary never flaps between two calls.
    #[test]
    fn steering_has_room_on_both_sides_of_each_boundary() {
        let mut caller = Caller::default();
        let mut kinds = Vec::new();
        for turn in [3.0, 6.0, 7.5, 4.0, 7.9, 9.0, 6.0, 5.5, 4.9, 19.0, 21.0, 24.0, 19.0, 26.0, 18.0, 16.0, 14.0] {
            let n = kit(5_000.0, 100.0 + turn, 100.0, Some(100.0), 300.0, Some(0.0), Some(1_000.0));
            kinds.push(caller.call(&Situation { phase: Phase::Flight, goal: goal("A"), numbers: Some(n), heading: 100.0, fresh: Freshness::Live }).kind);
        }
        use Kind::*;
        assert_eq!(kinds, [Straight, Straight, Straight, Straight, Straight, Ease, Ease, Ease, Straight, Ease, Ease, Ease, Ease, Turn, Turn, Turn, Ease]);
        // Never back and forth on consecutive inputs alternating across one threshold.
        let mut caller = Caller::default();
        let mut changes = 0;
        let mut last = None;
        for i in 0..20 {
            let turn = if i % 2 == 0 { 4.5 } else { 5.5 };
            let n = kit(5_000.0, 100.0 + turn, 100.0, None, 300.0, None, Some(1_000.0));
            let k = caller.call(&Situation { phase: Phase::Flight, goal: goal("A"), numbers: Some(n), heading: 100.0, fresh: Freshness::Live }).kind;
            if last.is_some_and(|l| l != k) {
                changes += 1;
            }
            last = Some(k);
        }
        assert_eq!(changes, 0);
    }

    #[test]
    fn the_glide_slope_holds_inside_its_band() {
        let mut caller = Caller::default();
        let call = |caller: &mut Caller, vs: f64| {
            let n = kit(23_000.0, 136.0, 135.0, Some(135.0), 2_334.0, Some(vs), Some(17_200.0));
            caller.call(&Situation { phase: Phase::Glide, goal: goal("A"), numbers: Some(n), heading: 135.0, fresh: Freshness::Live })
        };
        assert_eq!(call(&mut caller, -896.0).kind, Kind::Steeper);
        // 30° down: right on it.
        assert_eq!(call(&mut caller, -1_350.0).kind, Kind::HoldSlope);
        // A little off, but inside the wider band once holding.
        let k = call(&mut caller, -1_230.0);
        assert_eq!(k.kind, Kind::HoldSlope, "{k:?}");
        // Too steep: it lands short.
        assert_eq!(call(&mut caller, -2_200.0).kind, Kind::Shallower);
    }

    #[test]
    fn nose_down_stays_once_called() {
        let mut caller = Caller::default();
        let call = |caller: &mut Caller, d: f64| {
            let n = kit(d, 131.0, 131.0, Some(131.0), 3_100.0, Some(0.0), Some(46e3));
            caller.call(&Situation { phase: Phase::Orbit, goal: goal("A"), numbers: Some(n), heading: 131.0, fresh: Freshness::Live })
        };
        assert_eq!(call(&mut caller, 80e3).kind, Kind::Hold);
        assert_eq!(call(&mut caller, 59e3).kind, Kind::NoseDown);
        // The count would say 2 s again (a jumpy fix): it stays nose down.
        assert_eq!(call(&mut caller, 65e3).kind, Kind::NoseDown);
    }

    /// A shallow glide over hills: the slope read from the ground below swings by a few degrees, and the call stays.
    #[test]
    fn hills_dont_flap_a_shallow_glide() {
        let mut caller = Caller::default();
        for slope in [20.0_f64, 22.0, 18.5, 21.5, 19.0] {
            let n = kit(41_000.0, 135.0, 135.0, Some(135.0), 2_350.0, Some(-2_350.0 * (1.0 + 19e3 / 1_412e3) * slope.to_radians().tan()), Some(19_000.0));
            let k = caller.call(&Situation { phase: Phase::Glide, goal: goal("A"), numbers: Some(n), heading: 135.0, fresh: Freshness::Live });
            assert_eq!(k.kind, Kind::HoldSlope, "{slope}°: {}", k.why);
        }
    }

    /// The open island shows a line of about 48 characters before it cuts it off: the usual ways down fit.
    #[test]
    fn the_lines_on_the_way_down_fit_the_island() {
        let mut lines = Vec::new();
        for (phase, d, gs, vs, h) in [
            (Phase::Orbit, 850e3, None, None, 700e3),
            (Phase::Orbit, 850e3, Some(12_500.0), Some(-40.0), 300e3),
            (Phase::Orbit, 300e3, Some(12_500.0), Some(-40.0), 300e3),
            (Phase::Orbit, 60e3, Some(12_500.0), Some(-40.0), 300e3),
            (Phase::Orbit, 55e3, Some(3_000.0), Some(-2_500.0), 54_800.0),
            (Phase::Orbit, 55e3, Some(3_000.0), Some(-3_500.0), 54_800.0),
            (Phase::Orbit, 20e3, Some(1_000.0), Some(-3_500.0), 54_800.0),
            (Phase::Glide, 23e3, Some(2_334.0), Some(-896.0), 17_200.0),
            (Phase::Glide, 41e3, Some(1_900.0), Some(-1_600.0), 17_200.0),
            (Phase::Glide, 16e3, Some(1_900.0), Some(-1_600.0), 17_200.0),
            (Phase::Glide, 3e3, Some(1_900.0), Some(-1_600.0), 5_000.0),
        ] {
            let mut n = kit(d, 135.0, 135.0, Some(135.0), gs.unwrap_or(0.0), vs, Some(h));
            n.ground_mps = gs;
            let k = Caller::default().call(&Situation { phase, goal: goal("A"), numbers: Some(n), heading: 135.0, fresh: Freshness::Live });
            lines.extend([k.why, k.next]);
        }
        for (phase, d, turn) in [(Phase::Orbit, 2_950e3, 52.0), (Phase::Orbit, 850e3, 120.0), (Phase::Glide, 23e3, 41.0), (Phase::Flight, 12.6e3, 8.0), (Phase::Srv, 1_100.0, 30.0)] {
            let n = kit(d, 135.0 + turn, 135.0, Some(135.0), 2_000.0, Some(-900.0), Some(17_200.0));
            let k = Caller::default().call(&Situation { phase, goal: goal("A"), numbers: Some(n), heading: 135.0, fresh: Freshness::Live });
            let brg = bearing_words(135.0 + turn);
            assert!(k.why.contains(&brg), "a turn says the heading to match: {}", k.why);
            lines.extend([k.why, k.next]);
        }
        for l in lines {
            assert!(l.chars().count() <= 50, "{}: {l}", l.chars().count());
        }
    }

    /// Recorded (January 2027): round the planet at 183 km/s and 7° off, the nose-down point came and went in seconds.
    #[test]
    fn too_fast_or_off_line_is_said_before_the_count_ends() {
        let mut caller = Caller::default();
        let mut call = |d: f64, turn: f64, gs: f64| {
            let n = Numbers::from_parts(d, 135.0 + turn, 135.0, Some(135.0), Some(gs), Some(-40.0), Some(662e3), WORLD_R);
            caller.call(&Situation { phase: Phase::Orbit, goal: goal("A"), numbers: Some(n), heading: 135.0, fresh: Freshness::Live })
        };
        // Far out the speed is welcome; then in time to lose it, still behind the planet.
        assert_eq!(call(8_500e3, 0.0, 183e3).kind, Kind::StayHigh);
        assert_eq!(call(4_800e3, 0.0, 183e3).kind, Kind::StayHigh);
        let fast = call(3_000e3, 0.0, 183e3);
        assert_eq!((fast.kind, fast.why.as_str()), (Kind::SlowDown, "183 km/s is too fast here: get under 56"));
        // Until it is a fifth slower than that; then the line, from 5° off to within 2°.
        assert_eq!(call(1_150e3, 7.0, 60e3).kind, Kind::SlowDown);
        let ease = call(1_140e3, 7.0, 30e3);
        assert_eq!((ease.kind, ease.verb.as_str()), (Kind::Ease, "Ease right 7°"));
        assert!(ease.why.starts_with("Bearing 142° · nose down in"), "{}", ease.why);
        assert_eq!(ease.spoken.to_string(), "Ease right to 1 4 2.");
        assert_eq!(call(1_120e3, 3.0, 30e3).kind, Kind::Ease);
        assert_eq!(call(1_100e3, 1.0, 30e3).kind, Kind::Hold);
        // Down: the heading still to mend comes under the aim.
        let down = call(550e3, 7.0, 30e3);
        assert_eq!((down.kind, down.next.as_str()), (Kind::NoseDown, "And ease right 7° to 142°"));
    }

    /// Level is where orbital cruise is fastest: nosed a little down on the count, nobody is told to level off.
    #[test]
    fn nobody_is_told_to_level_off() {
        let at = |d: f64, vs: f64| {
            let n = Numbers::from_parts(d, 135.0, 135.0, Some(135.0), Some(25e3), Some(vs), Some(662e3), WORLD_R);
            at(Phase::Orbit, n)
        };
        for vs in [0.0, -2_600.0, -5_000.0] {
            assert_eq!((at(1_400e3, vs).kind, at(1_400e3, vs).verb.as_str()), (Kind::Hold, "Hold course"));
        }
        // Diving long before the count ends: up again, but not to level. Just before it, nothing to undo.
        assert_eq!(at(1_400e3, -20e3).verb, "Too steep yet");
        assert!(at(1_400e3, -20e3).why.starts_with("Ease up to 10° down"));
        assert_eq!(at(850e3, -20e3).verb, "Hold course");
    }

    /// Recorded (January 2027): "Shallower" two seconds before the glide, for 2° that only swapped ending 1 km short for
    /// 1 km past; and 3° off to the side, which was most of the miss, went unsaid.
    #[test]
    fn close_to_the_glide_only_what_moves_its_end_is_called() {
        let at = |d: f64, h: f64, slope: f64, turn: f64| {
            let gs = 2_000.0;
            let vs = -gs * slope.to_radians().tan();
            let n = Numbers::from_parts(d, 88.0 + turn, 88.0, Some(88.0), Some(gs), Some(vs), Some(h), WORLD_R);
            at(Phase::Orbit, n)
        };
        let close = at(22e3, 21.7e3, 41.7, 2.0);
        assert_eq!((close.kind, close.next.as_str()), (Kind::HoldSlope, "And ease right 2° to 090°"));
        // Well off is still called there, and further out 3° is kilometres.
        assert_eq!(at(22e3, 21.7e3, 48.0, 0.0).kind, Kind::Shallower);
        assert_eq!(at(150e3, 141e3, 47.5, 0.0).kind, Kind::Shallower);
    }

    /// Far and low it says to climb, until there is height enough; not near, and not to a ship already on its way down.
    #[test]
    fn far_and_low_it_says_to_climb() {
        let mut caller = Caller::default();
        let mut call = |d: f64, h: f64, turn: f64| {
            let n = Numbers::from_parts(d, 135.0 + turn, 135.0, Some(135.0), Some(20e3), Some(0.0), Some(h), WORLD_R);
            caller.call(&Situation { phase: Phase::Orbit, goal: goal("A"), numbers: Some(n), heading: 135.0, fresh: Freshness::Live })
        };
        assert_eq!(call(5_000e3, 100e3, 60.0).kind, Kind::Turn, "the way first");
        let low = call(5_000e3, 100e3, 0.0);
        assert_eq!((low.kind, low.why.as_str()), (Kind::Climb, "Low for 5,000 km: faster higher up · bearing 135°"));
        assert_eq!(call(4_500e3, 500e3, 0.0).kind, Kind::Climb, "until there is some to spare");
        assert_eq!(call(4_500e3, 700e3, 0.0).kind, Kind::StayHigh);
        assert_eq!(call(4_500e3, 500e3, 0.0).kind, Kind::StayHigh);
        assert_ne!(call(900e3, 100e3, 0.0).kind, Kind::Climb);
        assert_ne!(call(1_100e3, 100e3, 0.0).kind, Kind::Climb, "there within a minute anyway");
    }

    /// Recorded (January 2027): on a world of 3,360 km orbital cruise goes up to about 735 km, and the position far above
    /// it. Level flight was up to 247 km/s just under that height and 137 at 1,600 km.
    #[test]
    fn climbing_stops_under_the_top_of_orbital_cruise() {
        let at = |d: f64, h: f64, cruise: Option<bool>, top: Option<f64>| {
            let mut n = Numbers::from_parts(d, 135.0, 135.0, Some(135.0), Some(20e3), Some(0.0), Some(h), WORLD_R);
            (n.in_cruise, n.cruise_top_m) = (cruise, top);
            at(Phase::Orbit, n)
        };
        let low = at(8_000e3, 300e3, Some(true), Some(735e3));
        assert_eq!((low.kind, low.next.as_str()), (Kind::Climb, "5° up at most, staying under about 740 km"));
        assert_eq!(at(8_000e3, 650e3, Some(true), Some(735e3)).kind, Kind::StayHigh, "high enough here");
        let above = at(9_000e3, 800e3, Some(false), Some(735e3));
        assert_eq!((above.kind, above.next.as_str()), (Kind::Lower, "Level off under about 740 km"));
        assert_eq!(at(9_000e3, 800e3, Some(false), None).kind, Kind::Lower);
        // In sight, the way down is called up there too, its angle about right.
        assert_eq!(at(1_700e3, 1_100e3, Some(false), None).kind, Kind::Hold);
        let down = at(700e3, 1_100e3, Some(false), None);
        assert_eq!((down.kind, down.why.starts_with("Aim about ")), (Kind::NoseDown, true), "{}", down.why);
    }

    /// A place a little steeper below than a glide holds is still reached: the same flight ended 350 m from it.
    #[test]
    fn a_little_too_steep_still_ends_over_the_place() {
        let n = Numbers::from_parts(4_200.0, 298.0, 298.0, Some(298.0), Some(1_290.0), Some(-2_150.0), Some(10_400.0), WORLD_R);
        let k = at(Phase::Glide, n);
        assert_eq!(k.kind, Kind::HoldSlope);
        assert!(k.why.starts_with("It ends within about"), "{}", k.why);
    }

    /// Over the place as the glide ends, the bearing swings round: that is no call to turn.
    #[test]
    fn no_turn_as_the_glide_ends() {
        let at = |alt: f64| {
            let n = kit(330.0, 176.0, 135.0, Some(135.0), 900.0, Some(-600.0), Some(alt));
            at(Phase::Glide, n).kind
        };
        assert_eq!(at(4_192.0), Kind::HoldSlope);
        assert_eq!(at(12_000.0), Kind::Turn);
    }

    /// On the way down the ship's own slope is called against the aim: 2° off is said, until it is within 1°.
    #[test]
    fn the_way_down_says_when_you_drift() {
        let mut caller = Caller::default();
        let h: f64 = 54_800.0;
        let d = super::super::glide_reach_m(1_412e3, h, 40.0).expect("it ends");
        let mut call = |slope: f64| {
            let gs = 3_000.0;
            let n = kit(d, 135.0, 135.0, Some(135.0), gs, Some(-gs * (1.0 + h / 1_412e3) * slope.to_radians().tan()), Some(h));
            caller.call(&Situation { phase: Phase::Orbit, goal: goal("A"), numbers: Some(n), heading: 135.0, fresh: Freshness::Live })
        };
        assert_eq!(call(0.0).kind, Kind::NoseDown);
        assert_eq!(call(25.0).kind, Kind::NoseDown);
        assert_eq!(call(40.0).kind, Kind::HoldSlope);
        assert_eq!(call(41.5).kind, Kind::HoldSlope);
        let steep = call(43.0);
        assert_eq!((steep.kind, steep.why.as_str()), (Kind::Shallower, "Aim 40° down: you're at 43° · bearing 135°"));
        assert_eq!(call(41.5).kind, Kind::Shallower);
        assert_eq!(call(40.5).kind, Kind::HoldSlope);
        assert_eq!(call(37.0).kind, Kind::Steeper);
    }

    /// Calls stop the moment the data does while moving, and say what the last one was.
    #[test]
    fn stale_data_stops_the_calls() {
        let mut caller = Caller::default();
        let n = kit(12_600.0, 139.0, 131.0, Some(133.0), 310.0, Some(-12.0), Some(2_400.0));
        let s = |fresh| Situation { phase: Phase::Flight, goal: goal("Crater rim"), numbers: Some(n), heading: 131.0, fresh };
        caller.call(&s(Freshness::Live));
        let moving = Motion { ground_mps: Some(310.0), vertical_mps: Some(-12.0), track: Some(133.0), moving: true, ..Motion::default() };
        let c = caller.call(&s(Freshness::of(17.0, 10.0, &moving)));
        assert_eq!((c.kind, c.verb.as_str(), c.figure.as_deref()), (Kind::NoPosition, "No position", Some("7 s")));
        assert_eq!(c.why, "Last call: ease right 8°, 12.6 km out");
        assert_eq!(c.next, "Up to 2.2 km off by now: calls wait for the next fix");
        assert!(c.stale && c.lead == Lead::Warn);
        assert_eq!(c.short_verb, "No position for 7 s");
        let lost = caller.call(&s(Freshness::Lost { secs: 20.0 }));
        assert_eq!(lost.why, "Last known: 12.6 km from Crater rim");
    }

    /// Driving the SRV to the place and parking: the game stops writing Status.json, which is the normal case on the
    /// ground. The call stays "You are there", never "No position" (which also reset the app's "there" hold), whatever
    /// the freshness the movement before the stop gives.
    #[test]
    fn stopping_on_the_ground_is_not_stale() {
        use super::super::{destination, Fix, Track, STEP_SRV_DEG};
        let place = (-12.43, 44.13);
        let mut track = Track::default();
        let mut last = 0.0;
        // At 20 m/s on 90°, a write a second, the position rounded to the SRV's step, ending 10 m short.
        for i in 0..10 {
            let t = f64::from(i);
            let p = destination(place, 270.0, 10.0 + 20.0 * (9.0 - t), R);
            let q = |v: f64| (v / STEP_SRV_DEG).round() * STEP_SRV_DEG;
            track.push(Fix { t, lat: q(p.0), lon: q(p.1), alt: Some(2.0), from_average: false, heading: 90.0, radius: R }, STEP_SRV_DEG);
            last = t;
        }
        let fix = *track.last().expect("fix");
        let mut caller = Caller::default();
        for now in [last, last + 4.0, last + 8.0, last + 30.0] {
            // As the app judges it: from how you moved at the last write.
            let fresh = Freshness::of(now, last, &track.motion(last));
            if now >= last + 30.0 {
                assert!(!fresh.live(), "the movement before the stop would call it stale");
            }
            let n = Numbers::of(&fix, &track.motion(now), place);
            let c = caller.call(&Situation { phase: Phase::Srv, goal: goal("Crater rim"), numbers: Some(n), heading: 90.0, fresh });
            assert_eq!(c.kind, Kind::There, "{now}: {c:?}");
        }
        // In the air the same silence is stale.
        let moving = Motion { ground_mps: Some(310.0), vertical_mps: Some(-12.0), track: Some(133.0), moving: true, ..Motion::default() };
        let n = kit(12_600.0, 139.0, 131.0, Some(133.0), 310.0, Some(-12.0), Some(2_400.0));
        let c = caller.call(&Situation { phase: Phase::Flight, goal: goal("A"), numbers: Some(n), heading: 131.0, fresh: Freshness::of(17.0, 10.0, &moving) });
        assert_eq!(c.kind, Kind::NoPosition);
    }

    /// The glide's aim stays within the slopes a glide holds: a place 72° below (orbital cruise reached late, nearly
    /// overhead) is aimed at 60°, and the call says why; one 10° below at 15°.
    #[test]
    fn the_glide_aim_stays_in_the_band() {
        // 46 km up, 15 km out: the place is about 72° below.
        let n = kit(15_000.0, 131.0, 131.0, Some(131.0), 2_500.0, Some(-900.0), Some(46e3));
        assert!(n.depression.is_some_and(|d| d > 70.0), "{:?}", n.depression);
        let glide = at(Phase::Glide, n);
        assert_eq!((glide.kind, glide.figure.as_deref()), (Kind::Steeper, Some("60°")), "{glide:?}");
        assert!(glide.why.contains("steeper than a glide holds"), "{}", glide.why);
        let down = at(Phase::Orbit, kit(15_000.0, 131.0, 131.0, Some(131.0), 3_100.0, Some(0.0), Some(46e3)));
        assert_eq!((down.kind, down.figure.as_deref()), (Kind::NoseDown, Some("60°")));
        // Flying 60° down at it: on the aim, held.
        let steep = kit(15_000.0, 131.0, 131.0, Some(131.0), 1_000.0, Some(-1_732.0), Some(46e3));
        assert_eq!(at(Phase::Glide, steep).kind, Kind::HoldSlope);
        // A flat approach: 10° below is aimed at 15°.
        let flat = kit(60_000.0, 131.0, 131.0, Some(131.0), 2_500.0, Some(-200.0), Some(10_000.0));
        assert!(flat.depression.is_some_and(|d| d < 15.0), "{:?}", flat.depression);
        let c = at(Phase::Glide, flat);
        assert_eq!(c.figure.as_deref(), Some("15°"), "{c:?}");
        assert!(c.why.contains("shallower than a glide holds"), "{}", c.why);
    }

    #[test]
    fn a_passenger_gets_distance_only() {
        let c = at(Phase::Passenger, kit(12_600.0, 139.0, 131.0, Some(133.0), 310.0, Some(-12.0), Some(2_400.0)));
        assert_eq!((c.kind, c.verb.as_str()), (Kind::Distance, "12.6 km"));
        assert!(c.spoken.phrases.is_empty(), "nothing to say: you aren't flying");
        assert_eq!(c.step, None);
    }

    #[test]
    fn the_row_of_steps() {
        let names = |v: Vec<(&str, StepState)>| v.into_iter().map(|(n, s)| format!("{n}:{s:?}")).collect::<Vec<_>>().join(" ");
        assert_eq!(names(steps(Step::Glide, 5)), "Descend:Done Glide:Now Fly in:Later Land:Later Go:Later");
        assert_eq!(names(steps(Step::Orbit, 4)), "Orbit:Now Descend:Later Glide:Later Fly in:Later");
        assert_eq!(names(steps(Step::Ship, 4)), "Fly in:Done Land:Done Go:Done Ship:Now");
    }

    #[test]
    fn words() {
        assert_eq!(direction_words(-166.0), "Behind you, left");
        assert_eq!(direction_words(178.0), "Behind you");
        assert_eq!(direction_words(90.0), "On your right");
        assert_eq!(direction_words(-10.0), "Ahead");
        assert_eq!(speakable("Ease right 8°. 12.6 km."), "Ease right 8 degrees. 12.6 kilometres.");
        assert_eq!(speakable("Keep going, 207 m."), "Keep going, 207 metres.");
    }
}
