//! The surface compass: guidance to a point on a body, from orbital cruise to the spot on foot. Pure functions over
//! what Status.json gives (latitude, longitude, altitude, heading, the body's radius) and the time each write was read;
//! [`call`] turns the numbers into one thing to do now.
//!
//! The figures follow the design's maths (`playtest/compass-design/_src/kit.js`): R is the body's radius, h the
//! altitude, d the distance along the surface and θ = d / R.
//!
//! A ship flies a straight line down, so the angle below its horizon falls by θ on the way (recorded: 13.7° of it over
//! 13.7° of planet, the direction steady within 0.1°). And a glide ends kilometres above the ground, so the calls aim
//! at the point above the place where it should end ([`glide_end_m`]), never at the place itself.
//!
//! The glide's figures come from seven descents recorded in January 2027 (issue #89). Some others are not measured yet
//! and say so; a recording made with `--record-status` (Settings' data folder, `status-recording.jsonl`) measures them.

pub mod call;
pub mod parse;
pub mod plan;

use crate::location::{surface_bearing, surface_distance};
use nexus_journal::companion::{flags, flags2, Status};
use std::collections::VecDeque;

// ---------------------------------------------------------------------------------------------
// Constants

/// How far latitude or longitude must move, while flying, before Status.json is written again: about 490 m on a body
/// of 1,412 km. Documented: checked 2026-12 in two places, not yet measured here.
pub const STEP_SHIP_DEG: f64 = 0.02;
/// The same in an SRV: about 12 m on a body of 1,412 km. Documented: checked 2026-12 in two places, not yet measured here.
pub const STEP_SRV_DEG: f64 = 0.0005;
/// The same on foot. UNMEASURED: documented nowhere (checked 2026-12); assumed as fine as the SRV's until a recording says.
pub const STEP_FOOT_DEG: f64 = 0.0005;
/// A track counts once the position has moved at least this many steps: one step alone is the rounding.
pub const TRACK_STEPS: f64 = 2.0;
/// Fixes older than this aren't used for the track and speed, seconds.
pub const TRACK_WINDOW_S: f64 = 20.0;
/// Seconds between the two fixes a slope is worked out from while the altitude is above the ground below: over hills,
/// one second's worth swung by up to 15° in a recorded glide, this by about 3°.
pub const SLOPE_OVER_GROUND_S: f64 = 2.5;
/// The shortest gap between two writes of Status.json while you move, seconds. The game writes it when something
/// changes, not on a clock: the position by a step, the altitude by about [`ALT_STEP_FRACTION`], the heading by about
/// 10°, a flag. Moving, writes come about every 1 to 2 s. UNMEASURED: reported in one place only (checked 2026-12).
pub const WRITE_INTERVAL_S: f64 = 1.0;
/// How much the altitude must change, as a share of itself, before Status.json is written again. UNMEASURED: stated in
/// one place only (checked 2026-12).
pub const ALT_STEP_FRACTION: f64 = 0.05;
/// No write for this long while the last fixes showed movement, and longer than [`STALE_GAPS`] times the gap the next
/// write was due in: the data is stale and calls stop. UNMEASURED placeholder.
pub const STALE_AFTER_S: f64 = 3.0;
/// How many expected gaps between writes may pass before the data counts as stale: a slow, straight flight reaches its
/// next position step only every few seconds, and that silence is normal. UNMEASURED placeholder.
pub const STALE_GAPS: f64 = 2.5;
/// Stale for this much longer: only the last distance is kept. UNMEASURED placeholder.
pub const LOST_AFTER_S: f64 = 15.0;
/// Where the glide begins, metres above the surface: the HUD's drop mark, and ships are down to the glide's speed by
/// then. Status.json's glide flag comes on late, between 23 and 15 km up (seven recorded descents).
pub const GLIDE_ALT_M: f64 = 25_000.0;
/// How fast the glide goes along its path (not over the ground), m/s. Measured at 2.5 km/s in six recorded
/// descents; the seventh, a Caspian Explorer with Mk II ablative armour, did 3.5 km/s, which isn't allowed for yet: such a
/// glide ends further on than worked out here.
pub const GLIDE_SPEED_MPS: f64 = 2_500.0;
/// Where the glide's full speed ends, metres above the ground: 5.4 to 7.3 km in seven recorded descents, with no clear
/// link to the body, the slope or the ship. The glide flag goes off about 3 s later.
pub const GLIDE_SLOW_M: f64 = 6_200.0;
/// How much higher or lower a glide may end than worked out, metres: enough for each recorded descent, predicted from
/// orbital cruise. Part of it is likely the ground's own relief: up there the altitude is from the average radius, and
/// lower down Status.json gives the ground only right below the ship.
pub const GLIDE_SLOW_SPREAD_M: f64 = 1_800.0;
/// The way covered along the path while slowing down, as seconds at the glide's full speed (1.5 to 1.8 recorded; the
/// slowing itself takes about 3 s).
pub const GLIDE_SLOWING_S: f64 = 1.7;
/// The slopes a glide holds, degrees below the horizon: shallower than about 12° to 15° it aborts, steeper than about
/// 60° too. UNMEASURED: the shallow end is reported twice, the steep end in one place only (checked 2026-12).
pub const GLIDE_SLOPE_DEG: (f64, f64) = (15.0, 60.0);
/// Higher than any pad, lower than any glide begins: below it an altitude from the average radius is not orbital cruise but
/// the moment after leaving a pad (recorded at -742 m).
const OFF_THE_PAD_M: f64 = 10_000.0;
/// Seconds the way left at the point to nose down should last at the speed flown there. Recorded approaches: 30 went
/// well, 9 was a scramble, 4 overshot (January 2027). A choice, not a limit of the game's.
pub const APPROACH_S: f64 = 10.0;
/// How steep to be when the glide begins: the count to nose down ends where a straight line to the glide's end has this
/// slope at [`GLIDE_ALT_M`]. A choice inside the 30° to 45° that descents into a glide are reported to take.
pub const DESCENT_DEG: f64 = 35.0;
/// Within this on the ground (landed, SRV, on foot) you are there: the SRV's position steps make any closer promise
/// false.
pub const THERE_GROUND_M: f64 = 25.0;
/// Within this from the air the call is to land: about one position step while flying.
pub const THERE_AIR_M: f64 = 500.0;

// ---------------------------------------------------------------------------------------------
// Words for figures

/// "640 m", "13.8 km", "2,950 km".
pub fn distance_words(m: f64) -> String {
    let m = m.abs();
    if m < 1000.0 {
        format!("{} m", m.round() as i64)
    } else if m < 100_000.0 {
        format!("{:.1} km", m / 1000.0)
    } else {
        format!("{} km", nexus_data::names::group_digits((m / 1000.0).round() as i64))
    }
}

/// "0:10", "3:28".
pub fn clock_words(secs: f64) -> String {
    let s = secs.max(0.0).round() as i64;
    format!("{}:{:02}", s / 60, s % 60)
}

/// "032°".
pub fn bearing_words(deg: f64) -> String {
    format!("{:03}°", (deg.round() as i64).rem_euclid(360))
}

/// An angle as -180 to 180.
pub fn wrap180(a: f64) -> f64 {
    let a = a.rem_euclid(360.0);
    if a > 180.0 { a - 360.0 } else { a }
}

// ---------------------------------------------------------------------------------------------
// Geometry

/// Where you end up going `dist_m` from `from` (degrees) on a bearing of `bearing` degrees, on a body of `radius_m`.
pub fn destination(from: (f64, f64), bearing: f64, dist_m: f64, radius_m: f64) -> (f64, f64) {
    let (f, l, t, a) = (from.0.to_radians(), from.1.to_radians(), bearing.to_radians(), dist_m / radius_m);
    let f2 = (f.sin() * a.cos() + f.cos() * a.sin() * t.cos()).asin();
    let l2 = l + (t.sin() * a.sin() * f.cos()).atan2(a.cos() - f.sin() * f2.sin());
    (f2.to_degrees(), wrap180(l2.to_degrees()))
}

/// How far along the surface you can see from `alt_m` up: the horizon, `R · acos(R / (R + h))`.
pub fn horizon_m(radius_m: f64, alt_m: f64) -> f64 {
    radius_m * (radius_m / (radius_m + alt_m.max(0.0))).clamp(-1.0, 1.0).acos()
}

/// How far below your horizon a place `dist_m` away is, degrees: `atan2((R + h) − R·cos θ, R·sin θ)`.
pub fn depression_deg(radius_m: f64, alt_m: f64, dist_m: f64) -> f64 {
    let th = dist_m / radius_m;
    ((radius_m + alt_m) - radius_m * th.cos()).atan2(radius_m * th.sin()).to_degrees()
}

/// The slope a straight line has at `to_alt_m`, degrees below the horizon there, when it is `slope` at `alt_m`: along a
/// straight line `(R + h) · cos(slope)` stays the same. None: the line never gets down that far, it passes over.
pub fn slope_at(radius_m: f64, alt_m: f64, slope: f64, to_alt_m: f64) -> Option<f64> {
    let c = (radius_m + alt_m) * slope.to_radians().cos() / (radius_m + to_alt_m);
    (slope > 0.0 && c <= 1.0).then(|| c.acos().to_degrees())
}

/// How high above the ground a glide of `slope` degrees down has slowed to normal flight.
pub fn glide_end_m(slope: f64) -> f64 {
    (GLIDE_SLOW_M - GLIDE_SLOWING_S * GLIDE_SPEED_MPS * slope.to_radians().sin()).max(500.0)
}

/// How far along the surface a glide that is `slope` degrees down at `alt_m` ends. None: it passes over and never ends.
pub fn glide_reach_m(radius_m: f64, alt_m: f64, slope: f64) -> Option<f64> {
    // The end's height depends on the slope there, which the planet's curve makes a little less than here.
    let mut end = slope_at(radius_m, alt_m, slope, glide_end_m(slope))?;
    end = slope_at(radius_m, alt_m, slope, glide_end_m(end))?;
    Some(radius_m * (slope - end).to_radians())
}

/// How far below the horizon to aim so the glide ends over a place `dist_m` away, degrees.
pub fn glide_aim_deg(radius_m: f64, alt_m: f64, dist_m: f64) -> f64 {
    let th = dist_m / radius_m;
    let to = |end_m: f64| ((radius_m + alt_m) - (radius_m + end_m) * th.cos()).atan2((radius_m + end_m) * th.sin()).to_degrees();
    // The steeper the glide, the lower it ends: halfway each time, so it settles close in too.
    let mut aim = to(GLIDE_SLOW_M);
    for _ in 0..12 {
        aim = (aim + to(glide_end_m(aim - th.to_degrees()))) / 2.0;
    }
    aim
}

/// How far below the horizon a straight line is at `alt_m` that is `entry` degrees down when the glide begins: more, the
/// higher up, by the planet's curve. Below the glide's start: `entry` itself.
pub fn slope_for_entry(radius_m: f64, alt_m: f64, entry: f64) -> f64 {
    if alt_m <= GLIDE_ALT_M { entry } else { slope_at(radius_m, GLIDE_ALT_M, entry, alt_m).unwrap_or(entry) }
}

/// How far before the place to nose down, along the surface: a straight line from there is [`DESCENT_DEG`] down as the
/// glide begins, and the glide ends over the place.
fn descent_reach_m(radius_m: f64, alt_m: f64) -> Option<f64> {
    glide_reach_m(radius_m, alt_m, slope_for_entry(radius_m, alt_m, DESCENT_DEG))
}

/// The fastest to come up to the point to nose down, m/s over the ground: the way left from there takes
/// [`APPROACH_S`]. Pitching down alone takes about six seconds, and the place swings aside ever faster close in.
pub fn approach_mps(radius_m: f64, alt_m: f64) -> Option<f64> {
    descent_reach_m(radius_m, alt_m).map(|r| r / APPROACH_S)
}

/// Seconds until it is time to nose down when flying level at `ground_mps` ([`descent_reach_m`]). Negative: it
/// is past.
pub fn descend_in_s(radius_m: f64, alt_m: f64, dist_m: f64, ground_mps: f64) -> f64 {
    (dist_m - descent_reach_m(radius_m, alt_m).unwrap_or(0.0)) / ground_mps
}

/// The slope flown, degrees down (positive while descending), from the ground and vertical speeds.
pub fn slope_deg(ground_mps: f64, vertical_mps: f64) -> f64 {
    (-vertical_mps).atan2(ground_mps).to_degrees()
}

/// Where a glide of `slope` degrees down from `alt_m` ends, against a place `dist_m` ahead: positive, that many metres
/// past it (long; infinite when it passes over and never ends); negative, short of it.
pub fn glide_long_m(radius_m: f64, alt_m: f64, slope: f64, dist_m: f64) -> f64 {
    glide_reach_m(radius_m, alt_m, slope).map_or(f64::INFINITY, |r| r - dist_m)
}

/// How far off along the surface a glide's end may be, either way, for the spread of [`GLIDE_SLOW_M`].
pub fn glide_spread_m(slope: f64) -> f64 {
    GLIDE_SLOW_SPREAD_M / slope.clamp(5.0, 85.0).to_radians().tan()
}

/// How far from the place the course passes (positive: it is on your right), the course being `off` degrees left of
/// the bearing to it. Spherical when far.
pub fn closest_pass_m(dist_m: f64, off: f64, radius_m: f64) -> f64 {
    let th = dist_m / radius_m;
    if th > 0.2 { (th.sin() * off.to_radians().sin()).asin() * radius_m } else { dist_m * off.to_radians().sin() }
}

/// Seconds to arrive at `ground_mps` with the course `off` degrees from the bearing; None while not closing in.
pub fn arrive_in_s(dist_m: f64, ground_mps: f64, off: f64) -> Option<f64> {
    let closing = ground_mps * off.to_radians().cos();
    (closing > 0.5).then_some(dist_m / closing)
}

// ---------------------------------------------------------------------------------------------
// Fixes, the track and staleness

/// One Status.json write with a position, and when it was read (seconds on any steady clock).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fix {
    pub t: f64,
    pub lat: f64,
    pub lon: f64,
    /// Above the ground, or above the body's average radius in orbital cruise; None on foot.
    pub alt: Option<f64>,
    /// `alt` is above the average radius, not the ground below: the two don't compare.
    pub from_average: bool,
    /// Where the nose (or you) points, degrees.
    pub heading: f64,
    pub radius: f64,
}

impl Fix {
    /// The position Status.json gives, read at `t`. None without one.
    pub fn of(st: &Status, t: f64) -> Option<Fix> {
        let (lat, lon) = st.lat_lon()?;
        let radius = st.planet_radius.filter(|r| r.is_finite() && *r > 0.0)?;
        let alt = st.altitude.filter(|a| a.is_finite() && !st.on_foot());
        Some(Fix { t, lat, lon, alt, from_average: st.has(flags::ALTITUDE_FROM_AVERAGE_RADIUS), heading: st.heading.filter(|h| h.is_finite()).unwrap_or(0.0), radius })
    }

    pub fn pos(&self) -> (f64, f64) {
        (self.lat, self.lon)
    }
}

/// What the last fixes say about how you move.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Motion {
    /// Which way you are going over the ground, degrees; None while the position hasn't moved [`TRACK_STEPS`] steps.
    pub track: Option<f64>,
    /// Over the ground, m/s, from the same fixes.
    pub ground_mps: Option<f64>,
    /// Up (positive) or down, m/s, from the altitude.
    pub vertical_mps: Option<f64>,
    /// How steep the way down is, degrees below the horizon (negative: climbing), from two fixes a second apart or, where
    /// the altitude is from the ground and hills disturb it, [`SLOPE_OVER_GROUND_S`]. None while there aren't two.
    pub slope: Option<f64>,
    /// The last fixes showed movement: silence now means stale data, not standing still.
    pub moving: bool,
    /// When the next write is due at this motion, seconds: the sooner of the next position step and the next
    /// [`ALT_STEP_FRACTION`] of altitude. None: no way to tell ([`WRITE_INTERVAL_S`] then).
    pub next_write_s: Option<f64>,
}

/// The last fixes. Positions come in steps ([`STEP_SHIP_DEG`]), so the track and speed are worked out between the
/// moments a new position first appeared ("edges"), not between consecutive writes: those would give 0, 0, a spike.
#[derive(Debug, Clone, Default)]
pub struct Track {
    fixes: VecDeque<Fix>,
    edges: VecDeque<Fix>,
    /// The step of the position in metres, for the vehicle the last fix came from.
    step_m: f64,
}

impl Track {
    /// A write read at `fix.t`, its position steps `step_deg` apart. A write for another body starts afresh.
    pub fn push(&mut self, fix: Fix, step_deg: f64) {
        if self.fixes.back().is_some_and(|l| (l.radius - fix.radius).abs() > 1.0 || fix.t < l.t) {
            self.clear();
        }
        self.step_m = step_deg.to_radians() * fix.radius;
        if self.edges.back().is_none_or(|e| e.lat != fix.lat || e.lon != fix.lon) {
            self.edges.push_back(fix);
        }
        self.fixes.push_back(fix);
        while self.fixes.front().is_some_and(|f| fix.t - f.t > TRACK_WINDOW_S) && self.fixes.len() > 1 {
            self.fixes.pop_front();
        }
        while self.edges.len() > 2 && self.edges.front().is_some_and(|f| fix.t - f.t > TRACK_WINDOW_S * 3.0) {
            self.edges.pop_front();
        }
    }

    pub fn clear(&mut self) {
        self.fixes.clear();
        self.edges.clear();
    }

    pub fn last(&self) -> Option<&Fix> {
        self.fixes.back()
    }

    /// How you move at `now`: the most recent pair of edges at least [`TRACK_STEPS`] steps apart. Sitting on the last
    /// edge for longer than the pair took means you have slowed: the speed is what the time since allows.
    pub fn motion(&self, now: f64) -> Motion {
        let mut m = Motion::default();
        let Some(newest) = self.fixes.back() else { return m };
        if let Some(last) = self.edges.back() {
            let far = self.edges.iter().rev().skip(1).filter(|e| last.t - e.t <= TRACK_WINDOW_S).find(|e| surface_distance(e.pos(), last.pos(), last.radius) >= TRACK_STEPS * self.step_m.max(0.01));
            if let Some(from) = far {
                let d = surface_distance(from.pos(), last.pos(), last.radius);
                let span = (last.t - from.t).max(0.2);
                let since = (now - from.t).max(span);
                m.track = Some(surface_bearing(from.pos(), last.pos()));
                m.ground_mps = Some(if now - last.t > span { d / since } else { d / span });
            }
        }
        // The altitude isn't stepped: the newest write against one at least half a second older, within three, measured
        // from the same surface (as a glide begins it changes from the average radius to the ground below, and a hill
        // would look like a dive).
        if let Some(h) = newest.alt
            && let Some(old) = self.fixes.iter().rev().find(|f| newest.t - f.t >= 0.5 && f.alt.is_some() && f.from_average == newest.from_average)
            && newest.t - old.t <= 3.0
            && let Some(h0) = old.alt
        {
            m.vertical_mps = Some((h - h0) / (newest.t - old.t));
        }
        // Position and altitude of the same two fixes: speeds from different moments would bend it.
        let apart = if newest.from_average { 0.8 } else { SLOPE_OVER_GROUND_S };
        if let Some(h) = newest.alt
            && let Some(old) = self.fixes.iter().rev().find(|f| newest.t - f.t >= apart && f.alt.is_some() && f.from_average == newest.from_average)
            && newest.t - old.t <= apart + 2.5
            && let Some(h0) = old.alt
        {
            let d = surface_distance(old.pos(), newest.pos(), newest.radius);
            if d > 50.0 {
                // Between the two it is halfway's slope; the planet has curved on since.
                let halfway = slope_deg(d * (newest.radius + (h + h0) / 2.0) / newest.radius, h - h0);
                m.slope = Some(halfway - (d / newest.radius / 2.0).to_degrees());
            }
        }
        m.moving = m.ground_mps.is_some_and(|v| v > 0.5) || m.vertical_mps.is_some_and(|v| v.abs() > 1.0);
        let by_step = m.ground_mps.filter(|v| *v > 0.5).map(|v| self.step_m / v);
        let by_alt = newest.alt.zip(m.vertical_mps).filter(|(_, v)| v.abs() > 1.0).map(|(h, v)| ALT_STEP_FRACTION * h.abs().max(1.0) / v.abs());
        m.next_write_s = match (by_step, by_alt) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        m
    }
}

/// How old the data is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Freshness {
    /// Fresh, or quiet while standing still (the game writes nothing then, and that is normal).
    Live,
    /// No write for `secs` while the last fixes showed movement: calls stop. `drift_m`: how far you may have gone since
    /// at the last speed.
    Stale { secs: f64, drift_m: Option<f64> },
    /// Silent for [`LOST_AFTER_S`] or more (later on a slow flight): only the last distance is kept.
    Lost { secs: f64 },
}

impl Freshness {
    /// From the time of the last write (any write counts, with or without a new position) and how you moved then.
    pub fn of(now: f64, last_write: f64, motion: &Motion) -> Freshness {
        let secs = (now - last_write).max(0.0);
        let stale = STALE_AFTER_S.max(STALE_GAPS * motion.next_write_s.unwrap_or(WRITE_INTERVAL_S).max(WRITE_INTERVAL_S));
        if !motion.moving || secs < stale {
            Freshness::Live
        } else if secs < stale + LOST_AFTER_S - STALE_AFTER_S {
            let speed = motion.ground_mps.unwrap_or(0.0).hypot(motion.vertical_mps.unwrap_or(0.0));
            Freshness::Stale { secs, drift_m: (speed > 0.0).then_some(speed * secs) }
        } else {
            Freshness::Lost { secs }
        }
    }

    pub fn live(&self) -> bool {
        matches!(self, Freshness::Live)
    }
}

// ---------------------------------------------------------------------------------------------
// The numbers for one target

/// Everything worked out from where you are, how you move and where the place is.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Numbers {
    /// Along the surface, m.
    pub dist_m: f64,
    /// Compass bearing to the place.
    pub bearing: f64,
    /// Degrees to turn from the nose: −180 to 180, right positive.
    pub turn: f64,
    /// The course: the track while the fixes resolve it, else the nose.
    pub course: f64,
    pub track_known: bool,
    /// The bearing against the course, −180 to 180.
    pub off: f64,
    /// How far from the place the course passes (positive: on your right).
    pub miss_m: f64,
    pub alt_m: Option<f64>,
    /// The body's radius, m.
    pub radius_m: f64,
    /// The place below your horizon, degrees.
    pub depression: Option<f64>,
    /// Where to aim below your horizon so the glide ends over the place, degrees: above the place itself. Not held to
    /// the slopes a glide holds.
    pub aim: Option<f64>,
    /// Your horizon along the surface, m.
    pub horizon_m: Option<f64>,
    /// The place is beyond your horizon: behind the planet.
    pub behind: bool,
    pub ground_mps: Option<f64>,
    pub vertical_mps: Option<f64>,
    /// The slope flown, degrees down, while descending.
    pub slope: Option<f64>,
    /// Where a glide on that slope ends against the place: positive long (infinite: it passes over), negative short.
    pub long_m: Option<f64>,
    /// Seconds to arrive, while closing in.
    pub arrive_s: Option<f64>,
    /// In the body's orbital cruise, as the journal says; None when it hasn't. The position starts far above it.
    pub in_cruise: Option<bool>,
    /// How high orbital cruise goes here, m: where the journal said it began. None until it has.
    pub cruise_top_m: Option<f64>,
}

impl Numbers {
    /// From your fix, how you move, and the place.
    pub fn of(here: &Fix, motion: &Motion, place: (f64, f64)) -> Numbers {
        let d = surface_distance(here.pos(), place, here.radius);
        let b = surface_bearing(here.pos(), place);
        let mut n = Numbers::from_parts(d, b, here.heading, motion.track, motion.ground_mps, motion.vertical_mps, here.alt, here.radius);
        // The slope from two fixes is truer than the one from the two speeds.
        n.slope = motion.slope;
        n.long_m = motion.slope.zip(here.alt).map(|(s, h)| glide_long_m(here.radius, h, s, d));
        n
    }

    /// From the figures themselves (the design's sample flight gives these).
    #[allow(clippy::too_many_arguments)]
    pub fn from_parts(dist_m: f64, bearing: f64, heading: f64, track: Option<f64>, ground_mps: Option<f64>, vertical_mps: Option<f64>, alt_m: Option<f64>, radius_m: f64) -> Numbers {
        let course = track.unwrap_or(heading);
        let off = wrap180(bearing - course);
        let mut n = Numbers {
            dist_m,
            bearing: bearing.rem_euclid(360.0),
            turn: wrap180(bearing - heading),
            course,
            track_known: track.is_some(),
            off,
            miss_m: closest_pass_m(dist_m, off, radius_m),
            alt_m,
            radius_m,
            ground_mps,
            vertical_mps,
            ..Numbers::default()
        };
        if let Some(h) = alt_m {
            n.depression = Some(depression_deg(radius_m, h, dist_m));
            n.aim = Some(glide_aim_deg(radius_m, h, dist_m));
            let hor = horizon_m(radius_m, h);
            n.horizon_m = Some(hor);
            n.behind = dist_m > hor;
        }
        if let (Some(gs), Some(vs), Some(h)) = (ground_mps, vertical_mps, alt_m)
            && vs < 0.0
            && gs > 0.0
        {
            // The ground speed is the track's along the surface: up here the ship covers more than that.
            let s = slope_deg(gs * (radius_m + h) / radius_m, vs);
            n.slope = Some(s);
            n.long_m = Some(glide_long_m(radius_m, h, s, dist_m));
        }
        n.arrive_s = arrive_in_s(dist_m, ground_mps.unwrap_or(0.0), off);
        n
    }
}

// ---------------------------------------------------------------------------------------------
// The sample rule: far enough from the samples taken

/// Where the next sample of a species counts: outside every earlier sample's colony range.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RuleView {
    /// The colony range, m.
    pub range: f64,
    /// How many samples the rule keeps away from.
    pub samples: usize,
    /// You are already outside every range.
    pub clear: bool,
    /// From the nearest earlier sample, m.
    pub nearest_sample_m: f64,
    /// How far along the way you face until you are outside every range, m (0 when clear).
    pub along_m: f64,
    /// The nearest point outside every range: how far, and its bearing.
    pub nearest_m: f64,
    pub nearest_bearing: f64,
}

/// The rule on a flat patch around you (x east, y north, metres; you at the origin), facing `heading`.
pub fn sample_rule_local(heading: f64, centres: &[(f64, f64)], range: f64) -> RuleView {
    let inside = |p: (f64, f64)| centres.iter().any(|c| (p.0 - c.0).hypot(p.1 - c.1) < range - 1e-6);
    let nearest_sample_m = centres.iter().map(|c| c.0.hypot(c.1)).fold(f64::INFINITY, f64::min);
    let (sin, cos) = heading.to_radians().sin_cos();
    // Along the way you face: the first point not inside any circle (circles you've left behind don't count).
    let mut spans: Vec<(f64, f64)> = centres
        .iter()
        .filter_map(|c| {
            let uc = c.0 * sin + c.1 * cos;
            let disc = uc * uc - (c.0 * c.0 + c.1 * c.1 - range * range);
            (disc > 0.0).then(|| (uc - disc.sqrt(), uc + disc.sqrt()))
        })
        .collect();
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut along = 0.0_f64;
    loop {
        let before = along;
        for (a, b) in &spans {
            if *a <= along + 1e-9 && along < *b {
                along = *b;
            }
        }
        if along == before {
            break;
        }
    }
    // The nearest point outside them all: on a circle's edge straight out from its centre, or where two edges cross.
    let mut cands: Vec<(f64, f64)> = Vec::new();
    for c in centres {
        let (ux, uy) = (-c.0, -c.1);
        let l = ux.hypot(uy);
        let (dx, dy) = if l < 1e-6 { (sin, cos) } else { (ux / l, uy / l) };
        cands.push((c.0 + dx * range, c.1 + dy * range));
    }
    for (i, a) in centres.iter().enumerate() {
        for b in &centres[i + 1..] {
            let d = (b.0 - a.0).hypot(b.1 - a.1);
            if d < 1e-6 || d > 2.0 * range {
                continue;
            }
            let h = (range * range - d * d / 4.0).max(0.0).sqrt();
            let (mx, my) = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
            let (px, py) = (-(b.1 - a.1) / d, (b.0 - a.0) / d);
            cands.push((mx + px * h, my + py * h));
            cands.push((mx - px * h, my - py * h));
        }
    }
    let clear = !inside((0.0, 0.0));
    let best = if clear { Some((0.0, 0.0)) } else { cands.into_iter().filter(|p| !inside(*p)).min_by(|a, b| a.0.hypot(a.1).total_cmp(&b.0.hypot(b.1))) };
    let (nearest_m, nearest_bearing) = match best {
        Some(p) if p.0.hypot(p.1) > 1e-6 => (p.0.hypot(p.1), p.0.atan2(p.1).to_degrees().rem_euclid(360.0)),
        _ => (0.0, heading.rem_euclid(360.0)),
    };
    RuleView { range, samples: centres.len(), clear, nearest_sample_m, along_m: if clear { 0.0 } else { along }, nearest_m, nearest_bearing }
}

/// The rule from where you are (degrees) facing `heading`, the samples' positions and the colony range, on a body of
/// `radius_m`. None without a sample.
pub fn sample_rule(here: (f64, f64), heading: f64, samples: &[(f64, f64)], range: f64, radius_m: f64) -> Option<RuleView> {
    if samples.is_empty() || range <= 0.0 {
        return None;
    }
    let centres: Vec<(f64, f64)> = samples
        .iter()
        .map(|s| {
            let d = surface_distance(here, *s, radius_m);
            let b = surface_bearing(here, *s).to_radians();
            (d * b.sin(), d * b.cos())
        })
        .collect();
    Some(sample_rule_local(heading, &centres, range))
}

// ---------------------------------------------------------------------------------------------
// The phase of the trip

/// Where a body's orbital cruise begins, learned on the way down through it. The journal says when, not how high, and its
/// clock and Status.json's agree to about a second: the slower the crossing, the closer, so the slowest is kept.
#[derive(Debug, Clone, Default)]
pub struct CruiseTop {
    /// The body last seen from above its orbital cruise.
    above: Option<String>,
    known: Option<Crossing>,
}

#[derive(Debug, Clone)]
struct Crossing {
    body: String,
    alt_m: f64,
    /// Up or down, m/s.
    rate_mps: f64,
}

impl CruiseTop {
    /// At `body`, `alt_m` up. Only a crossing seen from above counts: started inside, where it began isn't known.
    pub fn see(&mut self, body: &str, in_cruise: Option<bool>, alt_m: f64, vertical_mps: Option<f64>) {
        if in_cruise != Some(true) {
            if self.above.as_deref() != Some(body) {
                self.above = Some(body.to_string());
            }
        } else if self.above.take().as_deref() == Some(body) {
            let rate_mps = vertical_mps.map_or(f64::MAX, f64::abs);
            if self.known.as_ref().is_none_or(|k| k.body != body || rate_mps <= k.rate_mps) {
                self.known = Some(Crossing { body: body.to_string(), alt_m, rate_mps });
            }
        }
    }

    pub fn top_m(&self, body: &str) -> Option<f64> {
        self.known.as_ref().filter(|k| k.body == body).map(|k| k.alt_m)
    }
}

/// Where you are in the trip, from Status.json's flags.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Phase {
    /// In supercruise or space without a position on the body yet.
    Away,
    /// Orbital cruise: supercruise with a latitude and longitude, altitude from the average radius.
    Orbit,
    /// Gliding down after orbital cruise.
    Glide,
    /// Flying low in normal space.
    Flight,
    Landed,
    Srv,
    Foot,
    /// In a taxi or another commander's ship: you aren't flying.
    Passenger,
}

impl Phase {
    /// From Status.json. None when not in the game, docked, or in a station.
    pub fn of(st: &Status) -> Option<Phase> {
        if !st.is_in_game() || st.has(flags::DOCKED) || st.has2(flags2::ON_FOOT_IN_STATION | flags2::ON_FOOT_IN_HANGAR | flags2::ON_FOOT_SOCIAL_SPACE) {
            return None;
        }
        let has = st.has(flags::HAS_LAT_LONG);
        let high = st.has(flags::ALTITUDE_FROM_AVERAGE_RADIUS) && st.altitude.is_none_or(|h| h > OFF_THE_PAD_M);
        Some(if st.on_foot() {
            // A position counts on foot even without the flag: no recording says the game sets it there (the
            // exobiology radar reads the latitude and longitude alone).
            if !has && st.lat_lon().is_none() {
                return None;
            }
            Phase::Foot
        } else if st.has2(flags2::IN_TAXI | flags2::IN_MULTICREW) {
            Phase::Passenger
        } else if st.has(flags::IN_SRV) {
            Phase::Srv
        } else if st.has(flags::LANDED) {
            Phase::Landed
        } else if st.has2(flags2::GLIDE_MODE) {
            Phase::Glide
        } else if has && (st.has(flags::SUPERCRUISE) || high) {
            Phase::Orbit
        } else if has {
            Phase::Flight
        } else {
            Phase::Away
        })
    }

    /// The position step for this phase, degrees.
    pub fn step_deg(self) -> f64 {
        match self {
            Phase::Srv => STEP_SRV_DEG,
            Phase::Foot => STEP_FOOT_DEG,
            _ => STEP_SHIP_DEG,
        }
    }

    /// On the ground: landed, driving or walking.
    pub fn on_ground(self) -> bool {
        matches!(self, Phase::Landed | Phase::Srv | Phase::Foot)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The design's sample body.
    pub(crate) const R: f64 = 1_412_000.0;

    fn near(a: f64, b: f64, tol: f64) -> bool {
        (a - b).abs() <= tol
    }

    /// The sample flight's figures (kit.js `S`), as the design worked them out.
    pub(crate) fn kit(d: f64, brg: f64, hdg: f64, trk: Option<f64>, gs: f64, vs: Option<f64>, alt: Option<f64>) -> Numbers {
        Numbers::from_parts(d, brg, hdg, trk, Some(gs), vs, alt, R)
    }

    #[test]
    fn words_for_figures() {
        assert_eq!(distance_words(640.4), "640 m");
        assert_eq!(distance_words(13_804.0), "13.8 km");
        assert_eq!(distance_words(2_950_000.0), "2,950 km");
        assert_eq!(clock_words(9.78), "0:10");
        assert_eq!(clock_words(208.0), "3:28");
        assert_eq!(bearing_words(32.4), "032°");
        assert_eq!(bearing_words(-10.0), "350°");
        assert_eq!(wrap180(194.0), -166.0);
    }

    /// 1 · Orbital cruise on the wrong side: turn 52°, and the place is behind the planet.
    #[test]
    fn far_the_place_is_behind_the_planet() {
        let n = kit(2_950e3, 132.0, 80.0, Some(80.0), 14_200.0, Some(0.0), Some(310e3));
        assert_eq!(n.turn.round(), 52.0);
        let hor = n.horizon_m.expect("horizon");
        assert!(near(hor, 860_400.0, 1_000.0), "{hor}");
        assert!(n.behind);
        // About 3:28 at this speed.
        assert_eq!(clock_words(n.dist_m / 14_200.0), "3:28");
    }

    /// 2 · When to start down: about ten seconds of level flight left.
    #[test]
    fn drop_nose_down_in_ten_seconds() {
        let n = kit(90e3, 131.0, 134.0, Some(133.0), 3_100.0, Some(-40.0), Some(46e3));
        assert!(!n.behind);
        let w = descend_in_s(R, 46e3, 90e3, 3_100.0);
        assert!(near(w, 9.9, 0.1), "{w}");
        assert_eq!(clock_words(w), "0:10");
        assert_eq!(n.turn.round(), -3.0);
    }

    /// 3 · Glide: aim 30° down, above the place (37° down); at 21° the glide ends 10.7 km past it.
    #[test]
    fn glide_is_long_at_twenty_one_degrees() {
        let n = kit(23_000.0, 136.0, 135.0, Some(135.0), 2_334.0, Some(-896.0), Some(17_200.0));
        assert_eq!(n.depression.map(f64::round), Some(37.0));
        assert_eq!(n.aim.map(f64::round), Some(30.0));
        assert_eq!(n.slope.map(f64::round), Some(21.0));
        assert_eq!(n.long_m.map(distance_words).as_deref(), Some("10.7 km"));
        assert_eq!(n.arrive_s.map(clock_words).as_deref(), Some("0:10"));
        assert_eq!(n.turn.round(), 1.0);
    }

    /// Six recorded glides at 2.5 km/s (January 2027), from the last write in orbital cruise: the body's radius,
    /// the altitude, the slope there, and how far along the surface the ship then went until the glide flag went off.
    const RECORDED: [(f64, f64, f64, f64); 6] = [
        (849_438.0, 20_029.0, 40.99, 19_916.0),
        (8_079_398.0, 20_610.0, 46.10, 15_128.0),
        (3_359_783.0, 21_184.0, 34.40, 26_058.0),
        (3_359_783.0, 22_671.0, 19.45, 53_747.0),
        (3_359_783.0, 19_554.0, 54.26, 12_241.0),
        // Flown after the figures were set: not used for them.
        (3_359_783.0, 20_494.0, 46.86, 16_365.0),
    ];

    /// Each ended within the spread the calls give, and nearer than a straight line to the ground said.
    #[test]
    fn recorded_glides_end_where_worked_out() {
        for (r, h, slope, went) in RECORDED {
            let reach = glide_reach_m(r, h, slope).expect("it ends");
            let off = (reach - went).abs();
            assert!(off <= glide_spread_m(slope), "{slope}° on {r}: {reach} for {went}");
            assert!(off < (h / slope.to_radians().tan() - went).abs(), "{slope}° on {r}");
        }
    }

    /// Flying exactly the aim ends the glide over the place, on a body of any size: the aim, the prediction and the
    /// count to nose down are one geometry.
    #[test]
    fn the_aim_ends_over_the_place() {
        for r in [300e3, 600e3, 1_412e3, 3_000e3, 8_000e3] {
            for entry in [20.0, 25.0, 35.0, 45.0, 60.0] {
                for h in [12e3, 25e3, 46e3, 200e3, 800e3] {
                    let slope = slope_for_entry(r, h, entry);
                    let Some(d) = glide_reach_m(r, h, slope) else { continue };
                    let aim = glide_aim_deg(r, h, d);
                    assert!(near(aim, slope, 0.5), "R {r} h {h} entry {entry}: aim {aim}, slope {slope}");
                }
            }
            for h in [30e3, 46e3, 200e3, 800e3] {
                let d = glide_reach_m(r, h, slope_for_entry(r, h, DESCENT_DEG)).expect("reach");
                assert!(near(descend_in_s(r, h, d, 3_000.0), 0.0, 0.01));
                let began = slope_at(r, h, glide_aim_deg(r, h, d), GLIDE_ALT_M).expect("gets down");
                assert!(near(began, DESCENT_DEG, 0.5), "R {r} h {h}: {began}° when the glide begins");
            }
        }
        // Shallower than the horizon's edge, a line passes over and never comes down.
        assert_eq!(slope_at(300e3, 25e3, 15.0, 0.0), None);
        assert_eq!(glide_long_m(300e3, 25e3, 15.0, 90e3), f64::INFINITY);
    }

    /// As a glide begins the altitude changes from the average radius to the ground below: that jump is no dive.
    #[test]
    fn a_change_of_surface_is_no_dive() {
        let mut t = Track::default();
        let fix = |ts: f64, alt: f64, from_average: bool| Fix { t: ts, lat: 0.0, lon: 0.1 * ts, alt: Some(alt), from_average, heading: 90.0, radius: R };
        t.push(fix(0.0, 22_000.0, true), STEP_SHIP_DEG);
        t.push(fix(1.0, 20_500.0, true), STEP_SHIP_DEG);
        assert_eq!(t.motion(1.0).vertical_mps, Some(-1_500.0));
        t.push(fix(2.0, 17_800.0, false), STEP_SHIP_DEG);
        assert_eq!((t.motion(2.0).vertical_mps, t.motion(2.0).slope), (None, None));
        t.push(fix(3.0, 16_300.0, false), STEP_SHIP_DEG);
        assert_eq!(t.motion(3.0).vertical_mps, Some(-1_500.0));
        // Over the ground the slope waits for fixes far enough apart: 1,500 m down for every 2,464 along.
        assert_eq!(t.motion(3.0).slope, None);
        t.push(fix(4.0, 14_800.0, false), STEP_SHIP_DEG);
        t.push(fix(5.0, 13_300.0, false), STEP_SHIP_DEG);
        let s = t.motion(5.0).slope.expect("two fixes");
        assert!(near(s, 30.9, 0.3), "{s}");
    }

    /// The angle below the horizon falls by itself on a straight line, as recorded: 59.8° at 3,073 km, 46° at 25 km.
    #[test]
    fn the_angle_falls_with_the_planets_curve() {
        let at = slope_at(8_079_398.0, 3_073e3, 59.8, GLIDE_ALT_M).expect("gets down");
        assert!(near(at, 46.1, 0.4), "{at}");
    }

    /// 4 · Flying low: 8° right of the nose, 12.6 km, 0:41 at this speed.
    #[test]
    fn low_flight_turn_and_time() {
        let n = kit(12_600.0, 139.0, 131.0, Some(133.0), 310.0, Some(-12.0), Some(2_400.0));
        assert_eq!(n.turn, 8.0);
        assert_eq!(n.off, 6.0);
        assert_eq!(n.arrive_s.map(clock_words).as_deref(), Some("0:41"));
        assert!(near(n.miss_m, 12_600.0 * 6f64.to_radians().sin(), 0.01));
    }

    /// 5 · Landed 1.8 km short, the place behind on the left.
    #[test]
    fn landed_turn_from_the_nose() {
        let n = kit(1_800.0, 214.0, 20.0, None, 0.0, None, Some(0.0));
        assert_eq!(n.turn, -166.0);
        assert!(!n.track_known);
        assert_eq!(n.arrive_s, None, "not moving: no time to arrive");
    }

    /// 7 · On foot, third sample: 207 m along the way you face; the second sample is behind and doesn't count.
    #[test]
    fn foot_sample_rule_keep_going_207_m() {
        let at = |d: f64, b: f64| (d * b.to_radians().sin(), d * b.to_radians().cos());
        let r = sample_rule_local(40.0, &[at(310.0, 250.0), at(620.0, 170.0)], 500.0);
        assert!(!r.clear);
        assert_eq!(r.along_m.round(), 207.0);
        assert_eq!(r.nearest_sample_m.round(), 310.0);
    }

    /// The nearest valid point is outside every range, even where the way out of one circle lands in another.
    #[test]
    fn the_nearest_valid_point_is_outside_every_range() {
        let cases: &[&[(f64, f64)]] = &[
            &[(0.0, 100.0)],
            &[(-60.0, 0.0), (60.0, 0.0)],
            &[(0.0, -150.0), (0.0, 150.0)],
            &[(10.0, 0.0), (0.0, 50.0), (-80.0, -40.0)],
            &[(0.0, 0.0)],
        ];
        for centres in cases {
            let r = sample_rule_local(0.0, centres, 200.0);
            assert!(!r.clear);
            let p = (r.nearest_m * r.nearest_bearing.to_radians().sin(), r.nearest_m * r.nearest_bearing.to_radians().cos());
            for c in *centres {
                assert!((p.0 - c.0).hypot(p.1 - c.1) >= 200.0 - 1e-3, "{centres:?}: {p:?} inside {c:?}");
            }
            // And along the way you face, the point reached is outside them all too.
            let q = (0.0, r.along_m);
            for c in *centres {
                assert!((q.0 - c.0).hypot(q.1 - c.1) >= 200.0 - 1e-3, "{centres:?}: along {q:?}");
            }
        }
        // Two overlapping circles side by side: straight out of the first lands in the second, so the answer is further.
        let r = sample_rule_local(0.0, &[(-50.0, 0.0), (50.0, 0.0)], 200.0);
        assert!(r.nearest_m > 150.0, "{r:?}");
        // Already outside: you're there.
        let r = sample_rule_local(0.0, &[(0.0, 400.0)], 200.0);
        assert!(r.clear && r.nearest_m == 0.0 && r.along_m == 0.0);
    }

    #[test]
    fn the_rule_from_positions_matches_the_flat_patch() {
        let here = (-12.43, 44.13);
        let s1 = destination(here, 250.0, 310.0, R);
        let s2 = destination(here, 170.0, 620.0, R);
        let r = sample_rule(here, 40.0, &[s1, s2], 500.0, R).expect("samples");
        assert_eq!(r.along_m.round(), 207.0);
        assert!(sample_rule(here, 40.0, &[], 500.0, R).is_none());
    }

    /// The track comes from position edges at least two steps apart, not from consecutive writes.
    #[test]
    fn track_and_speed_from_stepped_fixes() {
        let mut t = Track::default();
        let step = STEP_SHIP_DEG.to_radians() * R;
        let start = (-12.0, 44.0);
        // Flying at 310 m/s on 133°, written every 0.5 s, the position rounded to the 0.02° step.
        let q = |v: f64| (v / STEP_SHIP_DEG).round() * STEP_SHIP_DEG;
        for i in 0..40 {
            let ts = f64::from(i) * 0.5;
            let p = destination(start, 133.0, 310.0 * ts, R);
            t.push(Fix { t: ts, lat: q(p.0), lon: q(p.1), alt: Some(2_400.0 - 12.0 * ts), from_average: false, heading: 131.0, radius: R }, STEP_SHIP_DEG);
        }
        let m = t.motion(19.5);
        let gs = m.ground_mps.expect("speed");
        assert!((200.0..450.0).contains(&gs), "{gs} (one step is {step} m)");
        let trk = m.track.expect("track");
        assert!(wrap180(trk - 133.0).abs() < 25.0, "{trk}");
        assert!(near(m.vertical_mps.expect("vs"), -12.0, 0.01));
        assert!(m.moving);
        // Two writes alone, one step apart: not enough for a track; the nose is used instead.
        let mut short = Track::default();
        short.push(Fix { t: 0.0, lat: 0.0, lon: 0.0, alt: Some(100.0), from_average: false, heading: 90.0, radius: R }, STEP_SHIP_DEG);
        short.push(Fix { t: 1.0, lat: 0.0, lon: STEP_SHIP_DEG, alt: Some(100.0), from_average: false, heading: 90.0, radius: R }, STEP_SHIP_DEG);
        assert_eq!(short.motion(1.0).track, None);
        let n = Numbers::of(short.last().expect("fix"), &short.motion(1.0), (0.0, 1.0));
        assert!(!n.track_known && n.course == 90.0);
    }

    /// Silence alone isn't stale: standing still, the game writes nothing.
    #[test]
    fn stale_only_after_movement() {
        let moving = Motion { ground_mps: Some(310.0), vertical_mps: Some(-12.0), moving: true, track: Some(133.0), next_write_s: Some(1.6), ..Motion::default() };
        assert_eq!(Freshness::of(12.0, 10.0, &moving), Freshness::Live);
        match Freshness::of(17.0, 10.0, &moving) {
            Freshness::Stale { secs, drift_m } => {
                assert_eq!(secs, 7.0);
                // About 2.2 km at the last speed (the design's 9 · The data stops).
                assert_eq!(drift_m.map(distance_words).as_deref(), Some("2.2 km"));
            }
            other => panic!("{other:?}"),
        }
        assert!(matches!(Freshness::of(30.0, 10.0, &moving), Freshness::Lost { .. }));
        assert_eq!(Freshness::of(300.0, 10.0, &Motion::default()), Freshness::Live, "still: silence is normal");
        // Slow and level: the game writes only at the next position step, about 9.9 s at 50 m/s, so 7 s of silence is
        // normal and 30 s is not.
        let slow = Motion { ground_mps: Some(50.0), vertical_mps: None, moving: true, track: Some(133.0), next_write_s: Some(493.0 / 50.0), ..Motion::default() };
        assert_eq!(Freshness::of(17.0, 10.0, &slow), Freshness::Live);
        assert!(matches!(Freshness::of(40.0, 10.0, &slow), Freshness::Stale { .. }));
    }

    /// The next write is due at the next position step or the next 5 % of altitude, whichever comes first.
    #[test]
    fn the_next_write_is_due_at_the_next_step() {
        let mut t = Track::default();
        for i in 0..20 {
            let ts = f64::from(i);
            let p = destination((0.0, 0.0), 90.0, 100.0 * ts, R);
            let q = |v: f64| (v / STEP_SHIP_DEG).round() * STEP_SHIP_DEG;
            t.push(Fix { t: ts, lat: q(p.0), lon: q(p.1), alt: Some(3_000.0), from_average: false, heading: 90.0, radius: R }, STEP_SHIP_DEG);
        }
        let due = t.motion(19.0).next_write_s.expect("due");
        assert!((3.0..8.0).contains(&due), "{due} s at about 100 m/s, 493 m steps");
    }

    #[test]
    fn phases_from_flags() {
        let st = |f: u32, f2: u32| Status { flags: f, flags2: f2, ..Status::default() };
        let ship = flags::IN_MAIN_SHIP;
        assert_eq!(Phase::of(&st(ship | flags::SUPERCRUISE, 0)), Some(Phase::Away));
        assert_eq!(Phase::of(&st(ship | flags::SUPERCRUISE | flags::HAS_LAT_LONG | flags::ALTITUDE_FROM_AVERAGE_RADIUS, 0)), Some(Phase::Orbit));
        assert_eq!(Phase::of(&st(ship | flags::HAS_LAT_LONG, flags2::GLIDE_MODE)), Some(Phase::Glide));
        assert_eq!(Phase::of(&st(ship | flags::HAS_LAT_LONG, 0)), Some(Phase::Flight));
        let off_the_pad = Status { altitude: Some(-742.0), ..st(ship | flags::HAS_LAT_LONG | flags::ALTITUDE_FROM_AVERAGE_RADIUS, 0) };
        assert_eq!(Phase::of(&off_the_pad), Some(Phase::Flight), "recorded, January 2027");
        assert_eq!(Phase::of(&st(ship | flags::HAS_LAT_LONG | flags::LANDED, 0)), Some(Phase::Landed));
        assert_eq!(Phase::of(&st(flags::IN_SRV | flags::HAS_LAT_LONG, 0)), Some(Phase::Srv));
        assert_eq!(Phase::of(&st(flags::HAS_LAT_LONG, flags2::ON_FOOT | flags2::ON_FOOT_ON_PLANET)), Some(Phase::Foot));
        // On foot with a position but not the flag (no recording says the game sets it there): on foot all the same.
        let foot = Status { latitude: Some(-12.4), longitude: Some(44.1), ..st(0, flags2::ON_FOOT | flags2::ON_FOOT_ON_PLANET) };
        assert_eq!(Phase::of(&foot), Some(Phase::Foot));
        assert_eq!(Phase::of(&st(0, flags2::ON_FOOT | flags2::ON_FOOT_ON_PLANET)), None, "no position at all");
        assert_eq!(Phase::of(&st(flags::HAS_LAT_LONG | ship, flags2::IN_TAXI)), Some(Phase::Passenger));
        assert_eq!(Phase::of(&st(ship | flags::DOCKED, 0)), None);
        assert_eq!(Phase::of(&st(0, 0)), None);
    }

    #[test]
    fn destination_and_distance_agree() {
        let a = (-12.431, 44.1265);
        let b = destination(a, 212.0, 1_100.0, R);
        assert!(near(surface_distance(a, b, R), 1_100.0, 0.01));
        assert!(near(surface_bearing(a, b), 212.0, 0.01));
    }
}
