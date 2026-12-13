//! Status.json identifies a hyperdrive charge before the journal commits to a system.
//! StartJump names that system. FSDJump ends the trip even if the status flags lag behind.
use super::{Alert, AlertKind, Alerts, GameState, Priority, Timestamp, Topic, ev, flags};
use nexus_journal::companion::{Status, flags2};

#[derive(Debug, Clone, Default)]
pub(super) struct JumpVoice {
    pub(super) course: Option<String>,
    charging: bool,
    warned: Option<String>,
    fuel_due: bool,
}

fn hazard(class: &str) -> Option<&'static str> {
    match class {
        "N" => Some("Neutron star"),
        "H" => Some("Black hole"),
        "SupermassiveBlackHole" => Some("Supermassive black hole"),
        d if d.starts_with('D') => Some("White dwarf"),
        _ => None,
    }
}

fn known(class: &str) -> bool {
    !class.is_empty() && !class.eq_ignore_ascii_case("unknown")
}

fn same_system(address: u64, name: &str, other: u64, other_name: &str) -> bool {
    if address != 0 && other != 0 { address == other } else { name.eq_ignore_ascii_case(other_name) }
}

impl GameState {
    pub(super) fn course_set(&mut self, ts: Timestamp, system: &str, alerts: &mut Alerts) {
        use nexus_journal::companion::GuiFocus;
        if !alerts.enabled || self.location.hyperspace || self.jump_voice.charging
            || system.trim().is_empty() || system == self.location.system
            || self.jump_voice.course.as_deref() == Some(system)
            || !self.status.as_ref().is_some_and(|s| s.gui_focus() == GuiFocus::GalaxyMap) {
            return;
        }
        self.jump_voice.course = Some(system.to_owned());
        let title = format!("Set course to {system}");
        alerts.push(Alert::new(ts, AlertKind::Navigation, Priority::Normal, &title)
            .about(Topic::CourseSet).speak(format!("{title}.")));
    }

    /// A target or route can arrive a few frames after charging started.
    pub(super) fn warn_while_charging(&mut self, ts: Timestamp, alerts: &mut Alerts) {
        if !alerts.enabled || !self.jump_voice.charging || self.location.hyperspace || self.location.riding() {
            return;
        }
        let route = self.route_remaining();
        let (system, class) = if let Some(t) = &self.location.fsd_target {
            let class = if known(&t.star_class) {
                t.star_class.as_str()
            } else {
                route.iter().find(|h| same_system(t.system_address, &t.name, h.system_address, &h.star_system))
                    .map_or("", |h| h.star_class.as_str())
            };
            (t.name.as_str(), class)
        } else if let Some(h) = route.first() {
            (h.star_system.as_str(), h.star_class.as_str())
        } else {
            return;
        };
        if system.is_empty() || !known(class) || nexus_data::exploration::is_scoopable(class)
            || self.jump_voice.warned.as_deref() == Some(system) {
            return;
        }
        alerts.push(Alert::new(ts, AlertKind::Navigation, Priority::High, "Next star is not scoopable")
            .about(Topic::NotScoopable)
            .detail(format!("{system} — {}", nexus_data::exploration::star_description(class)))
            .speak("Warning. Next star is not scoopable."));
        Self::star_warning(ts, system, class, alerts);
        self.jump_voice.warned = Some(system.to_owned());
    }

    fn star_warning(ts: Timestamp, system: &str, class: &str, alerts: &mut Alerts) {
        if let Some(name) = hazard(class) {
            alerts.push_with(|| Alert::new(ts, AlertKind::Navigation, Priority::Normal, format!("Next: {name}"))
                .about(Topic::StarAhead).detail(system).speak(format!("Caution. {name} ahead.")));
        }
    }

    pub(super) fn start_hyperspace(&mut self, ts: Timestamp, jump: &ev::StartJump, alerts: &mut Alerts) {
        self.jump_voice.charging = false;
        let Some(system) = jump.star_system.as_deref().filter(|s| !s.is_empty()) else {
            self.location.hyperspace = true;
            self.pending_star_class = None;
            return;
        };
        if self.jumping_to().is_some_and(|(name, _)| name == system) {
            return;
        }
        self.location.hyperspace = true;
        let address = jump.system_address.unwrap_or_default();
        let target = self.location.fsd_target.as_ref()
            .filter(|t| same_system(address, system, t.system_address, &t.name));
        let route = self.route_remaining();
        let index = route.iter().position(|h| same_system(address, system, h.system_address, &h.star_system));
        let class = jump.star_class.as_deref().filter(|c| known(c))
            .or_else(|| target.map(|t| t.star_class.as_str()).filter(|c| known(c)))
            .or_else(|| index.map(|i| route[i].star_class.as_str())).unwrap_or_default();
        if alerts.enabled {
            // The next hop can become the target before arrival. Snapshot this leg now.
            let left = index.map(|i| route.len() - i - 1).or_else(|| {
                target?.remaining_jumps?.checked_sub(1).map(|n| n as usize)
            });
            // A special star may first be identified by StartJump. Never repeat the charge warning.
            if self.jump_voice.warned.as_deref() != Some(system) {
                Self::star_warning(ts, system, class, alerts);
            }
            let title = format!("Arriving at {system}");
            let mut speech = format!("{title}.");
            if nexus_data::exploration::is_scoopable(class) {
                speech.push_str(" This system has a scoopable star.");
            }
            match left {
                Some(0) => speech.push_str(" This is the final jump."),
                Some(1) => speech.push_str(" One jump remaining after this."),
                Some(n) => speech.push_str(&format!(" {n} jumps remaining after this.")),
                None => {}
            }
            alerts.push(Alert::new(ts, AlertKind::Navigation, Priority::Low, title)
                .about(Topic::Arrived).detail(nexus_data::exploration::star_description(class)).speak(speech));
        }
        self.pending_star_class = Some((system.to_owned(), class.to_owned()));
    }

    pub(super) fn jump_status(&mut self, st: &Status, fuel_rising: bool, alerts: &mut Alerts) {
        let charging = st.has2(flags2::FSD_HYPERDRIVE_CHARGING) && !self.location.hyperspace;
        if !charging && !st.has(flags::FSD_JUMP) && !self.location.hyperspace {
            self.jump_voice.warned = None;
        }
        self.jump_voice.charging = charging;
        self.warn_while_charging(st.timestamp, alerts);
        if self.location.riding() || !st.has(flags::LOW_FUEL) {
            self.jump_voice.fuel_due = false;
        } else if fuel_rising || self.jump_voice.fuel_due {
            // A cancelled charge releases the warning too. A late Status after arrival
            // may still have the jump bit set in supercruise.
            self.jump_voice.fuel_due = charging || self.location.hyperspace
                || (st.has(flags::FSD_JUMP) && !st.has(flags::SUPERCRUISE));
            if !self.jump_voice.fuel_due {
                self.fuel_warning(st.timestamp, alerts);
            }
        }
    }

    pub(super) fn finish_jump(&mut self, ts: Timestamp, alerts: &mut Alerts) {
        if self.jump_voice.fuel_due && !self.location.riding() {
            self.fuel_warning(ts, alerts);
        }
        self.jump_voice = JumpVoice::default();
        self.pending_star_class = None;
    }

    fn fuel_warning(&self, ts: Timestamp, alerts: &mut Alerts) {
        alerts.push_with(|| Alert::new(ts, AlertKind::Navigation, Priority::High, "Fuel low")
            .about(Topic::FuelLow).detail(format!("{:.1} t remaining", self.fleet.fuel_main))
            .speak("Warning. Fuel low."));
    }
}
