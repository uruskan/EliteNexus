//! The surface compass as the app runs it: one owner for the fixes, the last call and the plans, read by the overlay,
//! Navigation › Surface and voice alike. `App::logic` ticks it every frame; the maths and the words are
//! `nexus_model::compass`'s.

use nexus_model::compass::call::{Call, Caller, Goal, Kind, Phrase, Situation, Speech};
use nexus_model::compass::plan::{body_key, Place, Plans, Rule, Stop};
use nexus_model::compass::{sample_rule, wrap180, CruiseTop, Fix, Freshness, Numbers, Phase, Track};
use nexus_model::GameState;
use std::path::{Path, PathBuf};

/// Where the plans are kept, in the data folder.
pub const FILE: &str = "surface-places.json";
/// "You are there" stays this long before the plan moves on, seconds.
const THERE_HOLD_S: f64 = 6.0;
/// At most one spoken call every this many seconds.
const SPEAK_GAP_S: f64 = 2.5;
/// A turn is said again once the bearing said is this far out, degrees: close in the place swings away.
const SAY_BEARING_DEG: f64 = 10.0;

/// A "Guide" button's request: a page puts it here, the app takes it after the frame.
#[derive(Debug, Clone, PartialEq)]
pub struct GuideRequest {
    /// The body's full name.
    pub body: String,
    pub system_address: Option<u64>,
    pub stop: Stop,
}

fn requests_id() -> egui::Id {
    egui::Id::new("surface-compass-guide")
}

/// Asks the compass to guide to `stop` on `body` now.
pub fn request(ctx: &egui::Context, r: GuideRequest) {
    ctx.data_mut(|d| d.get_temp_mut_or_default::<Vec<GuideRequest>>(requests_id()).push(r));
}

/// The requests made this frame.
pub fn take_requests(ctx: &egui::Context) -> Vec<GuideRequest> {
    ctx.data_mut(|d| d.remove_temp::<Vec<GuideRequest>>(requests_id())).unwrap_or_default()
}

/// A "Guide" button for a point on a body (the Mining radar's marks, a landing, a settlement).
pub fn guide_button(ui: &mut egui::Ui, body: &str, system_address: Option<u64>, place: Place) -> egui::Response {
    let resp = crate::widgets::button(ui, "Guide").on_hover_text("The overlay calls the way there, from orbit to the spot (Navigation › Surface keeps it with the body)");
    if resp.clicked() {
        request(ui.ctx(), GuideRequest { body: body.to_string(), system_address, stop: Stop::at(place) });
    }
    resp
}

/// What the compass shows now.
#[derive(Debug, Clone, PartialEq, Hash)]
pub struct CompassView {
    pub call: Call,
    pub phase: Phase,
    /// The place guided to.
    pub target: String,
    /// The body's full name.
    pub body: String,
}

/// The call said last.
#[derive(Debug)]
struct Said {
    kind: Kind,
    /// When, seconds.
    at: f64,
    bearing: Option<i64>,
}

/// The compass's state.
#[derive(Debug, Default)]
pub struct CompassRun {
    pub plans: Plans,
    /// None: never saved (screenshot and test runs).
    path: Option<PathBuf>,
    dirty: bool,
    track: Track,
    caller: Caller,
    seen_writes: u64,
    /// When the last Status.json was read, seconds.
    last_write: Option<f64>,
    /// The stop guided to: the body's key and the stop's index.
    goal: Option<(String, usize)>,
    /// The species being sampled and its stage, as last seen.
    sampling: Option<(String, u8)>,
    /// The body where the way back was added after a third sample.
    samples_done: Option<String>,
    there_since: Option<f64>,
    cruise_top: CruiseTop,
    /// The phrases to say once that were, on this approach.
    told: Vec<String>,
    spoken: Option<Said>,
    pub view: Option<CompassView>,
}

impl CompassRun {
    /// The plans kept in `dir`; `save` false never writes them (screenshot and test runs).
    pub fn load(dir: &Path, save: bool) -> Self {
        let path = dir.join(FILE);
        let plans = std::fs::read_to_string(&path)
            .ok()
            .and_then(|t| match serde_json::from_str::<Plans>(&t) {
                Ok(p) => Some(p),
                Err(e) => {
                    tracing::warn!("{FILE} not read: {e}");
                    None
                }
            })
            .unwrap_or_default();
        CompassRun { plans, path: save.then_some(path), ..CompassRun::default() }
    }

    /// Writes the plans when they changed.
    pub fn save_if_dirty(&mut self) {
        if !std::mem::take(&mut self.dirty) {
            return;
        }
        let Some(path) = &self.path else { return };
        self.plans.tidy();
        let saved = serde_json::to_string_pretty(&self.plans).map_err(std::io::Error::other).and_then(|s| {
            let tmp = path.with_extension("json.tmp");
            std::fs::write(&tmp, s)?;
            std::fs::rename(&tmp, path)
        });
        if let Err(e) = saved {
            tracing::warn!("{FILE} not saved: {e}");
        }
    }

    /// The plans changed (the page edited them).
    pub fn changed(&mut self) {
        self.dirty = true;
        self.caller.reset();
        self.there_since = None;
    }

    /// Guides to the request's stop now.
    pub fn apply(&mut self, r: GuideRequest) {
        let plan = self.plans.entry(&r.body, r.system_address);
        let i = plan.add(r.stop);
        plan.go_to(i);
        self.changed();
    }

    /// Once per frame. `now`: unix seconds. Returns words to speak when the call changed and has some.
    pub fn tick(&mut self, gs: &GameState, now: f64) -> Option<String> {
        let Some(st) = gs.status.as_deref() else {
            self.view = None;
            return None;
        };
        let phase = Phase::of(st);
        if gs.status_writes != self.seen_writes {
            self.seen_writes = gs.status_writes;
            let t = gs.status_read_ms.map_or(now, |ms| ms as f64 / 1000.0);
            self.last_write = Some(t);
            match (phase, Fix::of(st, t)) {
                (Some(p), Some(fix)) => self.track.push(fix, p.step_deg()),
                _ => self.track.clear(),
            }
        }
        self.follow_samples(gs);
        let view = phase.and_then(|p| self.call(gs, st, p, now));
        let mut say = None;
        if let Some(v) = &view {
            let kind = v.call.kind;
            let (words, last) = (&v.call.spoken, self.spoken.as_ref());
            let quiet = last.is_some_and(|s| now - s.at < SPEAK_GAP_S);
            let swung = last.and_then(|s| s.bearing).zip(words.bearing).is_some_and(|(a, b)| wrap180((a - b) as f64).abs() >= SAY_BEARING_DEG);
            let due = swung || last.is_none_or(|s| s.kind != kind);
            if due && !words.phrases.is_empty() && !quiet {
                self.spoken = Some(Said { kind, at: now, bearing: words.bearing });
                say = Some(self.news(words));
            }
            if kind == Kind::OnBody {
                self.told.clear();
            }
        } else {
            self.spoken = None;
            self.told.clear();
        }
        self.view = view;
        say
    }

    /// The words for a call, without what was said already on this approach.
    fn news(&mut self, words: &Speech) -> String {
        let fresh: Vec<&Phrase> = words.phrases.iter().filter(|p| !p.once || !self.told.contains(&p.text)).collect();
        self.told.extend(fresh.iter().filter(|p| p.once).map(|p| p.text.clone()));
        // Nothing new but that the turn is done.
        if fresh.is_empty() { "On course.".into() } else { fresh.iter().map(|p| p.text.as_str()).collect::<Vec<_>>().join(" ") }
    }

    /// The call for the stop guided to on the body you're at, or heading for (supercruise with it targeted).
    fn call(&mut self, gs: &GameState, st: &nexus_journal::companion::Status, phase: Phase, now: f64) -> Option<CompassView> {
        let body = if phase == Phase::Away { st.destination.as_ref().map(|d| d.name.clone()).filter(|n| !n.is_empty())? } else { st.body_name.clone().filter(|n| !n.is_empty()).or_else(|| gs.location.body.clone())? };
        let key = body_key(&body);
        let plan = self.plans.bodies.get(&key).filter(|p| p.guiding)?;
        let idx = plan.current()?;
        if self.goal.as_ref() != Some(&(key.clone(), idx)) {
            self.goal = Some((key.clone(), idx));
            self.caller.reset();
            self.told.clear();
            self.there_since = None;
        }
        let stop = &plan.stops[idx];
        let after = plan.after().map(|s| s.place.name.clone());
        let short = short_body(&body, &gs.location.system);
        let fix = self.track.last().copied().filter(|_| phase != Phase::Away);
        let motion = self.track.motion(now);
        let fresh = match (self.last_write, fix) {
            // Landed, parked or standing, the game writes nothing until something changes: that silence is the normal
            // case, not data lost, so the call stays live (else every stop turned into "No position" after seconds).
            (Some(_), Some(_)) if matches!(phase, Phase::Landed | Phase::Srv | Phase::Foot) => Freshness::Live,
            (Some(t), Some(_)) => Freshness::of(now, t, &self.track.motion(t)),
            _ => Freshness::Live,
        };
        let heading = st.heading.unwrap_or(0.0);
        let rule = match &stop.rule {
            Some(Rule::Samples { species }) => {
                let cur = gs.exobio.current.as_ref().filter(|c| c.species.eq_ignore_ascii_case(species))?;
                let f = fix?;
                let points: Vec<(f64, f64)> = cur.points.iter().map(|p| (p.lat, p.lon)).collect();
                Some(sample_rule(f.pos(), heading, &points, f64::from(cur.colony_range_m?), f.radius)?)
            }
            None => None,
        };
        let in_cruise = gs.location.orbital_cruise;
        if let Some(h) = fix.filter(|_| phase == Phase::Orbit).and_then(|f| f.alt) {
            self.cruise_top.see(&key, in_cruise, h, motion.vertical_mps);
        }
        let cruise_top_m = self.cruise_top.top_m(&key);
        let numbers = match (&stop.rule, fix) {
            (None, Some(f)) => Some(Numbers { in_cruise, cruise_top_m, ..Numbers::of(&f, &motion, (stop.place.lat, stop.place.lon)) }),
            _ => None,
        };
        let goal = Goal {
            name: &stop.place.name,
            body: &short,
            ship: stop.ship,
            samples_done: stop.ship && self.samples_done.as_deref() == Some(key.as_str()),
            rule,
            after: after.as_deref(),
        };
        let call = self.caller.call(&Situation { phase, goal, numbers, heading, fresh });
        let target = stop.place.name.clone();
        // There: said for a few seconds, then the plan moves on.
        if call.kind == Kind::There {
            let since = *self.there_since.get_or_insert(now);
            if now - since >= THERE_HOLD_S
                && let Some(p) = self.plans.bodies.get_mut(&key)
                && let Some(s) = p.stops.get_mut(idx)
            {
                s.reached = Some(now as i64);
                self.dirty = true;
            }
        } else if !call.stale {
            // A moment without data doesn't start "You are there" over; only another call does.
            self.there_since = None;
        }
        Some(CompassView { call, phase, target, body })
    }

    /// A sampled species analysed (or given up) ends its "next sample" stop; after the third sample, the way back to
    /// the ship is added when nothing else is left to do on that body.
    fn follow_samples(&mut self, gs: &GameState) {
        let cur = gs.exobio.current.as_ref().map(|c| (c.species.clone(), c.stage));
        if cur == self.sampling {
            return;
        }
        let was = std::mem::replace(&mut self.sampling, cur.clone());
        let Some((species, _)) = was.filter(|(s, _)| cur.as_ref().is_none_or(|(c, _)| c != s)) else { return };
        let analysed = cur.is_none() && gs.exobio.unsold.last().is_some_and(|r| r.species.eq_ignore_ascii_case(&species));
        let rule = Some(Rule::Samples { species: species.clone() });
        let now = nexus_journal::Timestamp::now().0;
        let loc = &gs.location;
        let ship = gs.mining.here.as_ref().filter(|h| h.key.system_address == loc.system_address && Some(h.key.body_id) == loc.body_id).and_then(|h| h.ship);
        let mut back = None;
        for (key, plan) in &mut self.plans.bodies {
            let mut ended = false;
            for s in plan.stops.iter_mut().filter(|s| s.reached.is_none() && s.rule == rule) {
                s.reached = Some(now);
                ended = true;
            }
            if !ended {
                continue;
            }
            self.dirty = true;
            let here = loc.body.as_deref().is_some_and(|b| body_key(b) == *key);
            if analysed && plan.guiding && plan.left() == 0 && here && let Some((lat, lon)) = ship {
                let when = gs.visited.of(&plan.body).and_then(|v| v.landings.last()).map(|l| l.0.to_local_string("%H:%M"));
                let from = when.map_or_else(|| "Where it touched down".to_string(), |w| format!("Where it touched down, {w}"));
                plan.add(Stop { ship: true, ..Stop::at(Place { name: "Your ship".into(), lat, lon, from, added: now }) });
                back = Some(key.clone());
            }
        }
        if back.is_some() {
            self.samples_done = back;
            self.caller.reset();
        }
    }
}

/// The overlay's sample moments (`--overlay compass-glide`, ...): the design's sample flight, one body of 1,412 km,
/// a place on it, then two samples and the walk back. The calls come from the same figures the tests check.
#[cfg(test)]
pub const DEMOS: &[&str] = &["compass-arrive", "compass-far", "compass-drop", "compass-glide", "compass-low", "compass-landed", "compass-srv", "compass-foot", "compass-return", "compass-stale", "compass-taxi"];

/// A sample moment's view.
pub fn demo(name: &str) -> Option<CompassView> {
    use nexus_model::compass::Motion;
    const R: f64 = 1_412_000.0;
    let kit = |d: f64, brg: f64, hdg: f64, trk: Option<f64>, gs: f64, vs: Option<f64>, alt: Option<f64>| Some(Numbers::from_parts(d, brg, hdg, trk, Some(gs), vs, alt, R));
    let body = "Col 285 Sector KM-V d2-71 4 a".to_string();
    let goal = |name: &'static str| Goal { name, body: "4 a", ship: false, samples_done: false, rule: None, after: None };
    let at = |d: f64, b: f64| (d * b.to_radians().sin(), d * b.to_radians().cos());
    let mut caller = Caller::default();
    let (phase, goal, numbers, heading, fresh) = match name {
        "compass-arrive" => (Phase::Away, goal("Crater rim"), None, 0.0, Freshness::Live),
        "compass-far" => (Phase::Orbit, goal("Crater rim"), kit(2_950e3, 132.0, 80.0, Some(80.0), 14_200.0, Some(0.0), Some(310e3)), 80.0, Freshness::Live),
        "compass-drop" => (Phase::Orbit, goal("Crater rim"), kit(90e3, 131.0, 134.0, Some(133.0), 3_100.0, Some(-40.0), Some(46e3)), 134.0, Freshness::Live),
        "compass-glide" => (Phase::Glide, goal("Crater rim"), kit(23_000.0, 136.0, 135.0, Some(135.0), 2_334.0, Some(-896.0), Some(17_200.0)), 135.0, Freshness::Live),
        "compass-low" | "compass-stale" => (Phase::Flight, goal("Crater rim"), kit(12_600.0, 139.0, 131.0, Some(133.0), 310.0, Some(-12.0), Some(2_400.0)), 131.0, Freshness::Live),
        "compass-taxi" => (Phase::Passenger, goal("Crater rim"), kit(12_600.0, 139.0, 131.0, Some(133.0), 310.0, Some(-12.0), Some(2_400.0)), 131.0, Freshness::Live),
        "compass-landed" => (Phase::Landed, goal("Crater rim"), kit(1_800.0, 214.0, 20.0, None, 0.0, None, Some(0.0)), 20.0, Freshness::Live),
        "compass-srv" => (Phase::Srv, goal("Crater rim"), kit(1_100.0, 214.0, 200.0, Some(203.0), 18.0, None, Some(2.0)), 200.0, Freshness::Live),
        "compass-foot" => {
            let rule = nexus_model::compass::sample_rule_local(40.0, &[at(310.0, 250.0), at(620.0, 170.0)], 500.0);
            (Phase::Foot, Goal { rule: Some(rule), ..goal("Bacterium Aurasus") }, None, 40.0, Freshness::Live)
        }
        "compass-return" => (Phase::Foot, Goal { ship: true, samples_done: true, ..goal("Your ship") }, Some(Numbers::from_parts(640.0, 251.0, 79.0, None, Some(0.0), None, None, R)), 79.0, Freshness::Live),
        _ => return None,
    };
    let mut call = caller.call(&Situation { phase, goal: goal.clone(), numbers, heading, fresh });
    // The data stops 7 s after that call, while flying at 310 m/s.
    if name == "compass-stale" {
        let moving = Motion { ground_mps: Some(310.0), vertical_mps: Some(-12.0), track: Some(133.0), moving: true, ..Motion::default() };
        call = caller.call(&Situation { phase, goal: goal.clone(), numbers, heading, fresh: Freshness::of(17.0, 10.0, &moving) });
    }
    Some(CompassView { call, phase, target: goal.name.to_string(), body })
}

/// The body you're on, or flying over with a position: Status.json's BodyName, else the journal's body.
pub fn body_here(gs: &GameState) -> Option<String> {
    let st = gs.status.as_deref()?;
    let fixed = st.lat_lon().is_some();
    st.body_name.clone().filter(|n| !n.is_empty() && fixed).or_else(|| gs.location.body.clone().filter(|_| fixed || gs.location.landed))
}

/// The body's name without its system's: "4 a".
pub fn short_body(body: &str, system: &str) -> String {
    body.strip_prefix(system).map(str::trim).filter(|s| !s.is_empty()).unwrap_or(body).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use nexus_journal::companion::{flags, Status};
    use std::sync::Arc;

    fn status(lat: f64, lon: f64, heading: f64, extra_flags: u32) -> Arc<Status> {
        Arc::new(Status {
            flags: flags::IN_SRV | flags::HAS_LAT_LONG | extra_flags,
            latitude: Some(lat),
            longitude: Some(lon),
            heading: Some(heading),
            altitude: Some(0.0),
            planet_radius: Some(1_412_000.0),
            body_name: Some("Alpha 1".into()),
            ..Status::default()
        })
    }

    fn feed(run: &mut CompassRun, gs: &mut GameState, st: Arc<Status>, t: f64) -> Option<String> {
        gs.status = Some(st);
        gs.status_writes += 1;
        gs.status_read_ms = Some((t * 1000.0) as i64);
        run.tick(gs, t)
    }

    #[test]
    fn guides_to_a_requested_place_and_moves_on_once_there() {
        let mut run = CompassRun::default();
        let mut gs = GameState::default();
        let target = nexus_model::compass::destination((10.0, 20.0), 90.0, 1_000.0, 1_412_000.0);
        run.apply(GuideRequest { body: "Alpha 1".into(), system_address: None, stop: Stop::at(Place { name: "Rim".into(), lat: target.0, lon: target.1, ..Place::default() }) });
        assert!(run.dirty);
        let said = feed(&mut run, &mut gs, status(10.0, 20.0, 0.0, 0), 100.0);
        let v = run.view.clone().expect("guiding");
        assert_eq!((v.call.verb.as_str(), v.target.as_str()), ("Turn right 90°", "Rim"));
        assert_eq!(said.as_deref(), Some("Turn right 90 degrees. 1.0 kilometres."));
        // The same call again: nothing more is said.
        assert_eq!(feed(&mut run, &mut gs, status(10.0, 20.0, 1.0, 0), 101.0), None);
        // There: said, then after a few seconds the stop is reached and nothing is left to guide to.
        feed(&mut run, &mut gs, status(target.0, target.1, 90.0, 0), 110.0);
        assert_eq!(run.view.as_ref().map(|v| v.call.kind), Some(Kind::There));
        feed(&mut run, &mut gs, status(target.0, target.1, 90.0, 0), 117.0);
        assert!(run.plans.get("Alpha 1").and_then(|p| p.current()).is_none());
        feed(&mut run, &mut gs, status(target.0, target.1, 90.0, 0), 118.0);
        assert!(run.view.is_none());
    }

    /// Audit, 2026-12-09: the SRV driven up to the place and parked. The game writes nothing more while it stands still,
    /// which isn't lost data: the call stays "You are there" (not "No position") and the stop is reached.
    #[test]
    fn standing_still_at_the_place_reaches_it() {
        let mut run = CompassRun::default();
        let mut gs = GameState::default();
        let target = nexus_model::compass::destination((10.0, 20.0), 90.0, 200.0, 1_412_000.0);
        run.apply(GuideRequest { body: "Alpha 1".into(), system_address: None, stop: Stop::at(Place { name: "Rim".into(), lat: target.0, lon: target.1, ..Place::default() }) });
        // Driving east at about 20 m/s, a write every step, the last one at the place.
        for n in 0..=10 {
            let p = nexus_model::compass::destination((10.0, 20.0), 90.0, 20.0 * f64::from(n), 1_412_000.0);
            feed(&mut run, &mut gs, status(p.0, p.1, 90.0, 0), 100.0 + f64::from(n));
        }
        assert_eq!(run.view.as_ref().map(|v| v.call.kind), Some(Kind::There));
        // Parked: no more writes, the app ticks on.
        for s in 1..=8 {
            run.tick(&gs, 110.0 + f64::from(s));
            assert_ne!(run.view.as_ref().map(|v| v.call.kind), Some(Kind::NoPosition), "{s} s after the last write");
        }
        assert!(run.plans.get("Alpha 1").and_then(|p| p.current()).is_none(), "reached");
    }

    #[test]
    fn nothing_without_a_plan_or_when_it_is_stopped() {
        let mut run = CompassRun::default();
        let mut gs = GameState::default();
        feed(&mut run, &mut gs, status(10.0, 20.0, 0.0, 0), 1.0);
        assert!(run.view.is_none());
        run.apply(GuideRequest { body: "Alpha 1".into(), system_address: None, stop: Stop::at(Place { name: "Rim".into(), lat: 10.1, lon: 20.0, ..Place::default() }) });
        feed(&mut run, &mut gs, status(10.0, 20.0, 0.0, 0), 2.0);
        assert!(run.view.is_some());
        run.plans.bodies.get_mut("alpha 1").expect("plan").guiding = false;
        run.changed();
        feed(&mut run, &mut gs, status(10.0, 20.0, 0.0, 0), 3.0);
        assert!(run.view.is_none());
        assert_eq!(run.plans.get("Alpha 1").map(|p| p.stops.len()), Some(1), "its places are kept");
    }

    /// In the air a turn is said with its bearing, and again only once that is well out.
    #[test]
    fn a_turn_is_said_again_when_its_bearing_is_out() {
        let mut run = CompassRun::default();
        let mut gs = GameState::default();
        let at = |deg: f64| nexus_model::compass::destination((10.0, 20.0), deg, 5_000.0, 1_412_000.0);
        run.apply(GuideRequest { body: "Alpha 1".into(), system_address: None, stop: Stop::at(Place { name: "Rim".into(), lat: 10.0, lon: 20.0, ..Place::default() }) });
        // Seen from `deg` of it, the place bears the other way; the nose is held 60 degrees left of that.
        let st = |deg: f64| {
            let (lat, lon) = at(deg);
            let st = status(lat, lon, (deg + 120.0) % 360.0, 0);
            Arc::new(Status { flags: flags::HAS_LAT_LONG | flags::IN_MAIN_SHIP, altitude: Some(3_000.0), ..(*st).clone() })
        };
        let first = feed(&mut run, &mut gs, st(270.0), 10.0).expect("said");
        assert!(first.starts_with("Turn right to 0 9 0. "), "{first}");
        assert_eq!(feed(&mut run, &mut gs, st(274.0), 20.0), None, "4 degrees on: still about right");
        let again = feed(&mut run, &mut gs, st(285.0), 30.0).expect("said again");
        assert!(again.starts_with("Turn right to 1 0 5. "), "{again}");
    }

    /// Test flight, 2027-01-02: "It is behind the planet" after every turn, eight times in a minute.
    #[test]
    fn what_holds_is_said_once() {
        let mut run = CompassRun::default();
        let mut gs = GameState::default();
        run.apply(GuideRequest { body: "Alpha 1".into(), system_address: None, stop: Stop::at(Place { name: "Rim".into(), lat: -70.0, lon: 20.0, ..Place::default() }) });
        let st = |heading: f64| Arc::new(Status { flags: flags::HAS_LAT_LONG | flags::IN_MAIN_SHIP | flags::SUPERCRUISE, altitude: Some(300e3), ..(*status(10.0, 20.0, heading, 0)).clone() });
        let mut say = |heading: f64, t: f64| feed(&mut run, &mut gs, st(heading), t);
        assert_eq!(say(120.0, 10.0).as_deref(), Some("It is behind the planet. Turn right to 1 8 0."));
        assert_eq!(say(180.0, 20.0).as_deref(), Some("Stay high."));
        assert_eq!(say(210.0, 30.0).as_deref(), Some("Turn left to 1 8 0."));
        assert_eq!(say(180.0, 40.0).as_deref(), Some("On course."));
        assert_eq!(say(173.0, 50.0), None, "7 degrees off can wait");
    }

    /// Where orbital cruise begins is learned on the way down through it, not when the app starts inside it.
    #[test]
    fn the_top_of_orbital_cruise_is_learned_coming_down() {
        let orbit = |lat: f64, alt: f64| {
            let st = status(lat, 20.0, 180.0, 0);
            Arc::new(Status { flags: flags::HAS_LAT_LONG | flags::SUPERCRUISE | flags::ALTITUDE_FROM_AVERAGE_RADIUS, altitude: Some(alt), ..(*st).clone() })
        };
        let guided = || {
            let mut run = CompassRun::default();
            run.apply(GuideRequest { body: "Alpha 1".into(), system_address: None, stop: Stop::at(Place { name: "Hill Base".into(), lat: -60.0, lon: 20.0, ..Place::default() }) });
            run
        };
        let (mut run, mut gs) = (guided(), GameState::default());
        feed(&mut run, &mut gs, orbit(10.0, 800e3), 1.0);
        gs.location.orbital_cruise = Some(true);
        feed(&mut run, &mut gs, orbit(9.0, 735e3), 2.0);
        feed(&mut run, &mut gs, orbit(8.0, 600e3), 3.0);
        assert_eq!(run.cruise_top.top_m(&body_key("Alpha 1")), Some(735e3));
        // Faster the next time: the slower crossing stays.
        gs.location.orbital_cruise = Some(false);
        feed(&mut run, &mut gs, orbit(7.0, 900e3), 4.0);
        gs.location.orbital_cruise = Some(true);
        feed(&mut run, &mut gs, orbit(6.0, 650e3), 5.0);
        assert_eq!(run.cruise_top.top_m(&body_key("Alpha 1")), Some(735e3));
        let mut inside = guided();
        feed(&mut inside, &mut gs, orbit(8.0, 600e3), 1.0);
        feed(&mut inside, &mut gs, orbit(7.0, 500e3), 2.0);
        assert_eq!(inside.cruise_top.top_m(&body_key("Alpha 1")), None);
    }

    /// After the third sample of the species guided to, the way back to the ship is added by itself and guided to.
    /// The ship's position is the last Touchdown's, which every landing sets, by a mining location or not.
    #[test]
    fn after_the_third_sample_it_turns_to_the_ship() {
        use nexus_model::exobio::{BioRecord, SampleInProgress};
        let mut run = CompassRun::default();
        let mut gs = GameState::default();
        gs.location.body = Some("Alpha 1".into());
        gs.location.system_address = 7;
        gs.location.body_id = Some(3);
        gs.mining.here = Some(nexus_model::mining::Here { key: nexus_model::mining::SiteKey { system_address: 7, body_id: 3, location: None }, ship: Some((10.0, 20.01)), dropped: false });
        let sampling = |stage| SampleInProgress { genus: "Bacterium".into(), species: "Bacterium Aurasus".into(), species_symbol: String::new(), variant: None, system_address: 7, body_id: 3, body_name: "Alpha 1".into(), points: Vec::new(), stage, started: nexus_journal::Timestamp(0), colony_range_m: Some(500), value: None };
        gs.exobio.current = Some(sampling(2));
        run.apply(GuideRequest { body: "Alpha 1".into(), system_address: Some(7), stop: Stop { rule: Some(Rule::Samples { species: "Bacterium Aurasus".into() }), ..Stop::at(Place { name: "Bacterium Aurasus, next sample".into(), ..Place::default() }) } });
        feed(&mut run, &mut gs, status(10.0, 20.0, 0.0, 0), 1.0);
        // The third sample: analysed, off the current sample and onto the unsold list.
        gs.exobio.current = None;
        gs.exobio.unsold.push(BioRecord { ts: nexus_journal::Timestamp(0), genus: "Bacterium".into(), species: "Bacterium Aurasus".into(), species_symbol: String::new(), variant: None, system_address: 7, system: "Alpha".into(), body_id: 3, body_name: "Alpha 1".into(), value: 1, bonus_expected: false });
        feed(&mut run, &mut gs, status(10.0, 20.0, 0.0, 0), 2.0);
        let plan = run.plans.get("Alpha 1").expect("plan");
        assert_eq!(plan.stops.last().map(|s| (s.ship, s.place.name.as_str())), Some((true, "Your ship")));
        let v = run.view.clone().expect("guiding to the ship");
        assert_eq!(v.target, "Your ship");
        assert_eq!(v.call.why, "Your ship · bearing 090°");
    }
}