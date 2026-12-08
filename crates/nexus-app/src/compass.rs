//! The surface compass as the app runs it: one owner for the fixes, the last call and the plans, read by the overlay,
//! Navigation › Surface and voice alike. `App::logic` ticks it every frame; the maths and the words are
//! `nexus_model::compass`'s.

use nexus_model::compass::call::{Call, Caller, Goal, Kind, Situation};
use nexus_model::compass::plan::{body_key, Place, Plans, Rule, Stop};
use nexus_model::compass::{sample_rule, Fix, Freshness, Numbers, Phase, Track};
use nexus_model::GameState;
use std::path::{Path, PathBuf};

/// Where the plans are kept, in the data folder.
pub const FILE: &str = "surface-places.json";
/// "You are there" stays this long before the plan moves on, seconds.
const THERE_HOLD_S: f64 = 6.0;
/// At most one spoken call every this many seconds.
const SPEAK_GAP_S: f64 = 2.5;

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
    spoken: Option<(Kind, f64)>,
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
            let quiet = self.spoken.is_some_and(|(_, at)| now - at < SPEAK_GAP_S);
            if self.spoken.is_none_or(|(k, _)| k != kind) && !v.call.spoken.is_empty() && !quiet {
                self.spoken = Some((kind, now));
                say = Some(v.call.spoken.clone());
            }
        } else {
            self.spoken = None;
        }
        self.view = view;
        say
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
            self.there_since = None;
        }
        let stop = &plan.stops[idx];
        let after = plan.after().map(|s| s.place.name.clone());
        let short = short_body(&body, &gs.location.system);
        let fix = self.track.last().copied().filter(|_| phase != Phase::Away);
        let motion = self.track.motion(now);
        let fresh = match (self.last_write, fix) {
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
        let numbers = match (&stop.rule, fix) {
            (None, Some(f)) => Some(Numbers::of(&f, &motion, (stop.place.lat, stop.place.lon))),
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
        } else {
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
}
