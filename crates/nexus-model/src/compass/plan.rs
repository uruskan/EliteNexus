//! The places the compass guides to: one model for every source (a pasted line, a deposit, a landing, a settlement,
//! the next sample), kept with the body so they are there again a week later. A body's places are an ordered plan:
//! the compass guides to the first one not reached yet, so a timed circuit later is this same list with a clock on it.

use nexus_journal::Timestamp;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// A place on a body.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Place {
    pub name: String,
    pub lat: f64,
    pub lon: f64,
    /// Where it came from, in words: "Pasted", "Touchdown, 30 Nov 21:14", "The Rhino refined here".
    pub from: String,
    /// Unix seconds.
    pub added: i64,
}

/// A rule instead of a point.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum Rule {
    /// The next sample of this species: far enough from the samples already taken, as the sampling stands now.
    Samples { species: String },
}

/// One stop of a plan.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Stop {
    pub place: Place,
    /// A rule replaces the place's position.
    pub rule: Option<Rule>,
    /// The place is your ship (it was added by itself as the way back).
    pub ship: bool,
    /// When it was reached (unix seconds).
    pub reached: Option<i64>,
}

impl Stop {
    pub fn at(place: Place) -> Stop {
        Stop { place, ..Stop::default() }
    }
}

/// A body's plan: its stops in order, and whether the compass guides along it.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Plan {
    /// The body's full name ("Col 285 Sector KM-V d2-71 4 a").
    pub body: String,
    /// Its system's address, when known (a pasted line names only the body).
    pub system_address: Option<u64>,
    pub stops: Vec<Stop>,
    /// The compass guides along it.
    pub guiding: bool,
}

impl Plan {
    /// The stop guided to: the first not reached.
    pub fn current(&self) -> Option<usize> {
        self.stops.iter().position(|s| s.reached.is_none())
    }

    /// The stop after the current one.
    pub fn after(&self) -> Option<&Stop> {
        let c = self.current()?;
        self.stops.iter().skip(c + 1).find(|s| s.reached.is_none())
    }

    /// Stops to go.
    pub fn left(&self) -> usize {
        self.stops.iter().filter(|s| s.reached.is_none()).count()
    }

    /// Adds a stop at the end; one at the same spot (within `same_m` on a body of `radius_m`, or with the same rule)
    /// isn't added twice. Returns its index.
    pub fn add(&mut self, stop: Stop) -> usize {
        if let Some(i) = self.stops.iter().position(|s| s.reached.is_none() && s.rule == stop.rule && s.ship == stop.ship && (stop.rule.is_some() || (s.place.lat - stop.place.lat).abs() < 1e-6 && (s.place.lon - stop.place.lon).abs() < 1e-6)) {
            return i;
        }
        self.stops.push(stop);
        self.stops.len() - 1
    }

    /// Puts stop `i` first among those not reached, so it's the one guided to now.
    pub fn go_to(&mut self, i: usize) {
        if i >= self.stops.len() {
            return;
        }
        self.stops[i].reached = None;
        let stop = self.stops.remove(i);
        let at = self.current().unwrap_or(self.stops.len());
        self.stops.insert(at, stop);
        self.guiding = true;
    }

    /// Moves stop `i` one place up or down.
    pub fn shift(&mut self, i: usize, up: bool) {
        let j = if up { i.checked_sub(1) } else { Some(i + 1) };
        if let Some(j) = j.filter(|j| *j < self.stops.len()) {
            self.stops.swap(i, j);
        }
    }

    /// Clears the reached marks: the plan starts again from the top.
    pub fn restart(&mut self) {
        for s in &mut self.stops {
            s.reached = None;
        }
    }

    /// The plan as text, one line per stop with a position ([`super::parse::share_line`]); pasted back it's the same
    /// plan.
    pub fn share(&self) -> String {
        self.stops.iter().filter(|s| s.rule.is_none()).map(|s| super::parse::share_line(&self.body, s.place.lat, s.place.lon, &s.place.name)).collect::<Vec<_>>().join("\n")
    }
}

/// Every body's plan, keyed by the body's name in lower case ([`body_key`]).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Plans {
    pub bodies: BTreeMap<String, Plan>,
}

/// A body's key: its full name in lower case. Body names are unique across the galaxy (they carry their system's name,
/// or are a world's own name), and a line someone shared names only the body.
pub fn body_key(body: &str) -> String {
    body.trim().to_lowercase()
}

impl Plans {
    pub fn get(&self, body: &str) -> Option<&Plan> {
        self.bodies.get(&body_key(body))
    }

    /// The body's plan, made when there's none.
    pub fn entry(&mut self, body: &str, system_address: Option<u64>) -> &mut Plan {
        let p = self.bodies.entry(body_key(body)).or_insert_with(|| Plan { body: body.trim().to_string(), ..Plan::default() });
        if system_address.is_some() {
            p.system_address = system_address;
        }
        p
    }

    /// Forgets plans left empty.
    pub fn tidy(&mut self) {
        self.bodies.retain(|_, p| !p.stops.is_empty());
    }
}

/// Places the journal wrote a position for, by body: where the ship touched down and the settlements approached.
/// Folded from the journal, so past visits are here too.
#[derive(Debug, Clone, Default)]
pub struct Visited {
    pub bodies: BTreeMap<String, BodyVisits>,
}

#[derive(Debug, Clone, Default)]
pub struct BodyVisits {
    pub system_address: u64,
    /// The last few touchdowns, oldest first: when, and where.
    pub landings: Vec<(Timestamp, f64, f64)>,
    /// Settlements approached: name, where, when last.
    pub settlements: Vec<(String, f64, f64, Timestamp)>,
}

/// Touchdowns kept per body.
const LANDINGS_KEPT: usize = 5;

impl Visited {
    pub fn landed(&mut self, ts: Timestamp, system_address: u64, body: &str, lat: f64, lon: f64) {
        if body.is_empty() || !lat.is_finite() || !lon.is_finite() {
            return;
        }
        let b = self.bodies.entry(body_key(body)).or_default();
        b.system_address = system_address;
        b.landings.push((ts, lat, lon));
        let excess = b.landings.len().saturating_sub(LANDINGS_KEPT);
        b.landings.drain(..excess);
    }

    pub fn settlement(&mut self, ts: Timestamp, system_address: u64, body: &str, name: &str, lat: f64, lon: f64) {
        if body.is_empty() || name.is_empty() || !lat.is_finite() || !lon.is_finite() {
            return;
        }
        let b = self.bodies.entry(body_key(body)).or_default();
        b.system_address = system_address;
        match b.settlements.iter_mut().find(|s| s.0 == name) {
            Some(s) => *s = (name.to_string(), lat, lon, ts),
            None => b.settlements.push((name.to_string(), lat, lon, ts)),
        }
    }

    pub fn of(&self, body: &str) -> Option<&BodyVisits> {
        self.bodies.get(&body_key(body))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(name: &str, lat: f64) -> Place {
        Place { name: name.into(), lat, lon: 44.0, from: "Pasted".into(), added: 1 }
    }

    #[test]
    fn a_plan_guides_to_the_first_stop_not_reached() {
        let mut plans = Plans::default();
        let p = plans.entry("Col 285 Sector KM-V d2-71 4 a", Some(7));
        p.add(Stop::at(place("Crater rim", -12.0)));
        p.add(Stop::at(place("Crater rim", -12.0)));
        p.add(Stop::at(place("Ridge", -11.0)));
        assert_eq!(p.stops.len(), 2, "the same spot isn't added twice");
        assert_eq!(p.current(), Some(0));
        p.stops[0].reached = Some(5);
        assert_eq!(p.current(), Some(1));
        assert_eq!(p.after(), None);
        p.add(Stop { rule: Some(Rule::Samples { species: "Bacterium Aurasus".into() }), ..Stop::at(place("Bacterium Aurasus, next sample", 0.0)) });
        assert_eq!(p.after().map(|s| s.place.name.as_str()), Some("Bacterium Aurasus, next sample"));
        // Guided to now: first among those to go.
        p.go_to(2);
        assert_eq!(p.stops[p.current().expect("current")].place.name, "Bacterium Aurasus, next sample");
        assert_eq!(p.left(), 2);
        // Kept by body, whatever the case of its name.
        assert!(plans.get("col 285 sector km-v d2-71 4 A").is_some());
    }

    #[test]
    fn plans_round_trip_through_json_and_old_files_still_read() {
        let mut plans = Plans::default();
        plans.entry("Alpha 1", None).add(Stop::at(place("Crater rim", -12.0)));
        let text = serde_json::to_string(&plans).expect("json");
        let back: Plans = serde_json::from_str(&text).expect("back");
        assert_eq!(back, plans);
        let sparse: Plans = serde_json::from_str(r#"{"bodies":{"alpha 1":{"stops":[{"place":{"lat":1.5}}]}}}"#).expect("sparse");
        assert_eq!(sparse.bodies["alpha 1"].stops[0].place.lat, 1.5);
    }

    #[test]
    fn the_plan_shares_as_lines() {
        let mut plans = Plans::default();
        let p = plans.entry("Col 285 Sector KM-V d2-71 4 a", None);
        p.add(Stop::at(Place { name: "Crater rim".into(), lat: -12.431, lon: 44.1265, ..Place::default() }));
        assert_eq!(p.share(), "Col 285 Sector KM-V d2-71 4 a | -12.4310, 44.1265 | Crater rim");
    }

    #[test]
    fn visits_keep_the_last_landings() {
        let mut v = Visited::default();
        for i in 0..8 {
            v.landed(Timestamp(i), 1, "Alpha 1", f64::from(i as i32), 0.0);
        }
        let b = v.of("alpha 1").expect("body");
        assert_eq!(b.landings.len(), LANDINGS_KEPT);
        assert_eq!(b.landings.last().map(|l| l.1), Some(7.0));
        v.settlement(Timestamp(1), 1, "Alpha 1", "Bakshi Prospect", 1.0, 2.0);
        v.settlement(Timestamp(2), 1, "Alpha 1", "Bakshi Prospect", 1.0, 2.0);
        assert_eq!(v.of("Alpha 1").map(|b| b.settlements.len()), Some(1));
    }
}
