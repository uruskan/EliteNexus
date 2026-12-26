//! The commander's fleet carriers: their own, and their squadron's.

use nexus_journal::companion::commodity_symbol;
use nexus_journal::events as ev;
use nexus_journal::Timestamp;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Which of the commander's carriers something is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CarrierKind {
    /// Their own fleet carrier (`CarrierType` "FleetCarrier").
    #[default]
    Personal,
    /// Their squadron's carrier (`CarrierType` "SquadronCarrier", since Vanguards in August 2025).
    Squadron,
}

impl CarrierKind {
    /// The carrier a journal event is about, from its `CarrierType` and `CarrierID`. Since Vanguards
    /// every carrier event names its type. Events without one come from older journals, when only
    /// personal carriers existed, unless the id is the squadron carrier's. None for a type we don't
    /// know.
    pub fn of(carrier_type: Option<&str>, id: u64, squadron_id: Option<u64>) -> Option<CarrierKind> {
        match carrier_type {
            Some("FleetCarrier") => Some(CarrierKind::Personal),
            Some("SquadronCarrier") => Some(CarrierKind::Squadron),
            Some(_) => None,
            None if squadron_id == Some(id) => Some(CarrierKind::Squadron),
            None => Some(CarrierKind::Personal),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            CarrierKind::Personal => "Fleet carrier",
            CarrierKind::Squadron => "Squadron carrier",
        }
    }
}

/// A decommission the owner asked for (`CarrierDecommission`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Decommission {
    pub requested: Timestamp,
    /// When the carrier is scrapped and the refund paid.
    pub scrap_time: Timestamp,
    pub refund: i64,
}

#[derive(Debug, Clone, Default)]
pub struct CarrierJumpRecord {
    pub ts: Timestamp,
    pub system: String,
    pub body: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct PendingJump {
    pub system: String,
    pub system_address: u64,
    pub body: Option<String>,
    pub departure: Option<Timestamp>,
    pub requested: Timestamp,
}

/// Fleet carrier jump timings the journal doesn't carry. The countdown itself comes from the
/// journal (`CarrierJumpRequest.DepartureTime`, which already includes any wait for busy servers);
/// these fill in the rest. Sources are in `docs/research/journal.md` (§5.4).
pub mod timing {
    /// After a jump the carrier can't jump again for 5 minutes. Frontier's patch notes for update
    /// 1.43 (June 2020, when carriers launched): "Fleet Carriers take 15 minutes to prepare for a
    /// jump, and have a 5 minute cool-down after." No later change found.
    pub const COOLDOWN_SECS: i64 = 5 * 60;
    /// The usual countdown from request to departure (same notes). Busy servers set a later
    /// departure, so only route estimates use it, as a minimum.
    pub const PREPARE_SECS: i64 = 15 * 60;
    /// Pre-flight lockdown (pads close, services stop) starts 3 min 20 s before departure. From the
    /// community wiki, not Frontier; one player reports about 2 minutes.
    pub const LOCKDOWN_SECS: i64 = 3 * 60 + 20;
    /// The owner can cancel a jump until 10 minutes before departure (community wiki).
    pub const CANCEL_CUTOFF_SECS: i64 = 10 * 60;
}

/// A personal fleet carrier's weekly upkeep, which the journal doesn't record: the game's weekly costs as two samples of
/// Frontier's carrier data show them (the Companion API's `/fleetcarrier`, May 2025 and July 2026: `coreCost`, each
/// service crew's `salary`, `jumpsCost`); shipyard and outfitting are in the May 2025 one only. An estimate, not
/// Frontier's published list. What was checked and what isn't known: `docs/research/journal.md` (§5.4).
pub mod upkeep {
    /// The carrier itself, every week, whatever runs on it.
    pub const CORE: i64 = 5_000_000;
    /// Each jump, added to that week's bill.
    pub const JUMP: i64 = 100_000;

    /// A service's weekly cost while it runs, by its journal `CrewRole`: 0 for those every carrier has (captain,
    /// commodity market, tritium depot), None for one this table doesn't know. What a suspended service costs isn't in
    /// Frontier's data, so it isn't here.
    pub fn active(role: &str) -> Option<i64> {
        Some(match role.to_ascii_lowercase().as_str() {
            "captain" | "commodities" | "carrierfuel" => 0,
            "refuel" | "repair" | "rearm" | "vistagenomics" => 1_500_000,
            "shipyard" => 6_500_000,
            "outfitting" | "pioneersupplies" => 5_000_000,
            "blackmarket" => 2_000_000,
            "exploration" | "voucherredemption" => 1_850_000,
            "bartender" => 1_750_000,
            _ => return None,
        })
    }
}

/// A personal carrier's weekly upkeep from the services carrier management reported.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Upkeep {
    /// Credits a week: the core and the services running, suspended ones at their full rate (see `suspended`).
    pub weekly: i64,
    /// Services that are installed but suspended. They may cost less than when they run (community tables say so), but
    /// Frontier's data doesn't confirm it, so `weekly` counts them in full.
    pub suspended: Vec<String>,
    /// Services the table doesn't know: with any, there's no figure.
    pub unknown: Vec<String>,
}

impl Upkeep {
    /// How many weeks `balance` pays for; None when a service's cost isn't known or there's nothing to pay.
    pub fn weeks(&self, balance: i64) -> Option<f64> {
        (self.unknown.is_empty() && self.weekly > 0).then(|| balance.max(0) as f64 / self.weekly as f64)
    }
}

/// The jump the carrier made last, kept for the cooldown that follows it.
#[derive(Debug, Clone, Default)]
pub struct LastJump {
    pub system: String,
    pub body: Option<String>,
    /// When the journal saw the carrier arrive: `CarrierJump` (written to a commander aboard) or a
    /// `CarrierLocation` in the new system. None when only the departure time is known.
    pub arrived: Option<Timestamp>,
    pub departed: Option<Timestamp>,
}

/// What the carrier's jump drive is doing at a given moment.
#[derive(Debug, Clone, PartialEq)]
pub enum JumpTimer {
    /// A jump is scheduled. `departs` is None if the journal left the departure time out.
    Countdown { to: String, body: Option<String>, departs: Option<Timestamp> },
    /// The carrier jumped and can't jump again until `ready`. `estimated` when the journal didn't
    /// record the arrival (the commander wasn't aboard): then it's counted from the departure,
    /// and the real end comes a little later, by however long the jump itself took.
    Cooldown { at: String, body: Option<String>, ready: Timestamp, estimated: bool },
}

impl JumpTimer {
    /// Seconds until departure (countdown) or until the carrier can jump again (cooldown).
    pub fn left(&self, now: Timestamp) -> Option<i64> {
        match self {
            JumpTimer::Countdown { departs, .. } => departs.map(|d| (d.0 - now.0).max(0)),
            JumpTimer::Cooldown { ready, .. } => Some((ready.0 - now.0).max(0)),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct TradeOrder {
    /// In the game's language (`Commodity_Localised`; the English name when there's none): to show.
    pub commodity: String,
    pub purchase: Option<i64>,
    pub sale: Option<i64>,
    pub price: Option<i64>,
    pub black_market: bool,
    pub updated: Timestamp,
}

/// What moved goods into or out of the carrier's hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HoldSource {
    /// `CargoTransfer` while docked on the carrier: to the carrier, or back to the ship.
    Transfer,
    /// The commander sold to the carrier's market (`MarketSell` there): the goods go into its hold.
    Sold,
    /// The commander bought from the carrier's market (`MarketBuy` there): the goods leave its hold.
    Bought,
}

/// One change to the carrier's hold that the journal recorded.
#[derive(Debug, Clone)]
pub struct HoldMove {
    pub ts: Timestamp,
    /// The journal's symbol, lowercase (`steel`).
    pub symbol: String,
    /// Tonnes in (positive) or out (negative).
    pub delta: i64,
    pub source: HoldSource,
}

/// The commander's corrections to the carrier's hold, kept in the settings by carrier id: the journal can't see what
/// other commanders trade through the carrier's market, nor what was in the hold before the first journal read. Each
/// correction is a value at a moment, and the journal's later changes count on top of it, so reading the journals again
/// gives the same figures.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HoldCorrection {
    /// "Start from empty": every commodity is 0 at this moment.
    pub reset: Option<Timestamp>,
    /// A commodity set by hand to so many tonnes at a moment, by symbol.
    pub counts: BTreeMap<String, (i64, Timestamp)>,
}

/// The moment a correction made now stands for, on the journal's clock: the newest journal time read, so the changes the
/// journal writes after it count on top and the ones before don't, whatever this computer's clock says (ahead, it would
/// skip the next transfers; behind, it would count the last ones twice). The computer's clock only before any journal.
pub fn correction_time(last_event: Timestamp, now: Timestamp) -> Timestamp {
    if last_event.is_zero() { now } else { last_event }
}

impl HoldCorrection {
    /// The commodity was set by hand to `count` t at `at`.
    pub fn set(&mut self, symbol: &str, count: i64, at: Timestamp) {
        self.counts.insert(commodity_symbol(symbol), (count.max(0), at));
    }

    /// Everything is 0 at `at`: the corrections before it no longer matter.
    pub fn start_empty(&mut self, at: Timestamp) {
        self.reset = Some(at);
        self.counts.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.reset.is_none() && self.counts.is_empty()
    }
}

/// One commodity in the carrier's hold, as far as the journal and the commander's corrections tell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HoldLine {
    pub symbol: String,
    /// In the game's language when the journal named it, else the English name.
    pub name: String,
    pub count: i64,
    /// More went out than the journal saw come in: the hold had some before the journals Elite Nexus read, or others
    /// sold some to the carrier. The count stopped at 0 there, so it may be low.
    pub unknown_start: bool,
    /// The count starts from a correction the commander made.
    pub corrected: bool,
    /// When it last changed.
    pub changed: Timestamp,
}

/// The carrier's hold as the journal tells it, against carrier management's total.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HoldCheck {
    /// Tonnes the list accounts for.
    pub listed: i64,
    /// Carrier management's total (`CarrierStats.SpaceUsage.Cargo`) with the changes the journal saw since added:
    /// what the hold should hold now. None before carrier management was opened.
    pub expected: Option<i64>,
}

impl HoldCheck {
    /// Tonnes in the hold the list doesn't account for (negative: the list holds more than the hold).
    pub fn gap(&self) -> Option<i64> {
        self.expected.map(|e| e - self.listed)
    }
}

#[derive(Debug, Clone, Default)]
pub struct Carrier {
    pub id: Option<u64>,
    pub carrier_type: Option<String>,
    pub callsign: String,
    pub name: String,
    pub fuel: i64,
    pub jump_range_curr: f64,
    pub jump_range_max: f64,
    pub docking_access: String,
    pub allow_notorious: bool,
    /// The last `CarrierStats` said a decommission is pending.
    pub pending_decommission: bool,
    /// From `CarrierDecommission`, until it's cancelled. Past its scrap time the carrier is gone.
    pub decommission: Option<Decommission>,
    pub space: ev::CarrierSpaceUsage,
    pub finance: ev::CarrierFinanceInfo,
    pub crew: Vec<ev::CarrierCrewMember>,
    pub system: Option<String>,
    pub system_address: Option<u64>,
    pub body_id: Option<u32>,
    /// When the journal last placed the carrier in `system` (zero when it never has); after a jump nobody saw
    /// arrive, the departure time.
    pub located: Timestamp,
    pub pending_jump: Option<PendingJump>,
    pub last_jump: Option<LastJump>,
    pub jumps: Vec<CarrierJumpRecord>,
    /// Market orders the commander set, by commodity symbol (`steel`).
    pub trade_orders: BTreeMap<String, TradeOrder>,
    /// When carrier management last reported the carrier's space (`CarrierStats` with `SpaceUsage`).
    pub stats_updated: Timestamp,
    /// When `space` was reported: None until a `CarrierStats` brings it (a carrier just bought has none yet).
    pub space_at: Option<Timestamp>,
    /// When the journal last gave the balance: `CarrierStats`, `CarrierFinance` or a bank transfer.
    pub finance_at: Timestamp,
    /// Every change to the hold the journal recorded, oldest first.
    pub hold_moves: Vec<HoldMove>,
    /// The commodities' names in the game's language, by symbol.
    pub hold_names: BTreeMap<String, String>,
    /// The last time carrier management reported an empty hold: nothing before it counts.
    pub hold_empty_at: Option<Timestamp>,
}

impl Carrier {
    /// The journal has shown this carrier (it may since have been decommissioned: see [`Carrier::active`]).
    pub fn owned(&self) -> bool {
        self.id.is_some()
    }

    /// The carrier was scrapped: its decommission's scrap time has passed.
    pub fn decommissioned(&self, now: Timestamp) -> bool {
        self.decommission.is_some_and(|d| now.0 >= d.scrap_time.0)
    }

    /// Known and still there at `now`.
    pub fn active(&self, now: Timestamp) -> bool {
        self.owned() && !self.decommissioned(now)
    }

    fn mine(&self, id: u64) -> bool {
        self.id.is_none_or(|own| own == id)
    }

    pub fn on_stats(&mut self, s: &ev::CarrierStats, ts: Timestamp) {
        // Another carrier of this kind: the old one was scrapped, or the commander changed squadrons.
        if self.id.is_some_and(|id| id != s.carrier_id) {
            *self = Carrier::default();
        }
        self.id = Some(s.carrier_id);
        self.carrier_type = s.carrier_type.clone();
        self.callsign = s.callsign.clone();
        self.name = s.name.clone();
        self.fuel = s.fuel_level;
        self.jump_range_curr = s.jump_range_curr;
        self.jump_range_max = s.jump_range_max;
        self.docking_access = s.docking_access.clone();
        self.allow_notorious = s.allow_notorious;
        self.pending_decommission = s.pending_decommission;
        if !s.pending_decommission {
            self.decommission = None;
        }
        // Each block only when the event carries it: one left out keeps what an earlier event said.
        if let Some(space) = &s.space_usage {
            self.space = space.clone();
            self.stats_updated = ts;
            self.space_at = Some(ts);
            if space.total_capacity > 0 && space.cargo == 0 {
                self.hold_empty_at = Some(ts);
            }
        }
        if let Some(f) = &s.finance {
            self.finance = f.clone();
            self.finance_at = ts;
        }
        if let Some(crew) = &s.crew {
            self.crew = crew.clone();
        }
    }

    pub fn on_docking_permission(&mut self, p: &ev::CarrierDockingPermission) {
        if self.id.is_some_and(|id| id != p.carrier_id) {
            return;
        }
        self.id = Some(p.carrier_id);
        if p.carrier_type.is_some() {
            self.carrier_type.clone_from(&p.carrier_type);
        }
        self.docking_access = p.docking_access.clone();
        self.allow_notorious = p.allow_notorious;
    }

    /// Goods moved between the ship and this carrier, while docked on it (`CargoTransfer` names no carrier: the caller
    /// checks the station is this one). Transfers to the SRV aren't the carrier's.
    pub fn on_cargo_transfer(&mut self, t: &ev::CargoTransfer, ts: Timestamp) {
        for item in &t.transfers {
            let delta = match item.direction.to_ascii_lowercase().as_str() {
                "tocarrier" => item.count,
                "toship" => -item.count,
                _ => continue,
            };
            self.hold_move(ts, &item.kind, item.kind_localised.as_deref(), delta, HoldSource::Transfer);
        }
    }

    /// The commander traded with this carrier's market: what they sold goes into its hold, what they bought leaves it.
    pub fn on_market_trade(&mut self, kind: &str, localised: Option<&str>, delta: i64, ts: Timestamp) {
        let source = if delta >= 0 { HoldSource::Sold } else { HoldSource::Bought };
        self.hold_move(ts, kind, localised, delta, source);
    }

    fn hold_move(&mut self, ts: Timestamp, kind: &str, localised: Option<&str>, delta: i64, source: HoldSource) {
        if delta == 0 {
            return;
        }
        let symbol = commodity_symbol(kind);
        if let Some(name) = localised.filter(|n| !n.is_empty()) {
            self.hold_names.insert(symbol.clone(), name.to_string());
        }
        self.hold_moves.push(HoldMove { ts, symbol, delta, source });
    }

    /// What the hold holds, as far as the journal and `fix` tell: each commodity from its latest starting point (an
    /// empty hold in carrier management, the commander's "start from empty", or a count they set), with the journal's
    /// later changes on top. Most first; commodities at 0 are left out.
    pub fn hold(&self, fix: Option<&HoldCorrection>) -> Vec<HoldLine> {
        let base = [self.hold_empty_at, fix.and_then(|f| f.reset)].into_iter().flatten().max();
        // A count set by hand after the base starts its commodity there; the others start at the base. One stamped the
        // same moment as the base was made after it (corrections take the newest journal time, which stands still while
        // the game writes nothing, and "start from empty" clears every older count), so it counts.
        let set = |symbol: &str| fix.and_then(|f| f.counts.get(symbol)).filter(|(_, at)| base.is_none_or(|b| *at >= b)).copied();
        let mut lines: BTreeMap<&str, HoldLine> = BTreeMap::new();
        for symbol in fix.map(|f| f.counts.keys()).into_iter().flatten() {
            if let Some((count, at)) = set(symbol) {
                lines.insert(symbol, HoldLine { symbol: symbol.clone(), name: String::new(), count, unknown_start: false, corrected: true, changed: at });
            }
        }
        for m in &self.hold_moves {
            let start = set(&m.symbol).map(|(_, at)| at).or(base);
            if start.is_some_and(|s| m.ts <= s) {
                continue;
            }
            let line = lines.entry(&m.symbol).or_insert_with(|| HoldLine {
                symbol: m.symbol.clone(),
                name: String::new(),
                count: 0,
                unknown_start: false,
                corrected: false,
                changed: m.ts,
            });
            let next = line.count + m.delta;
            if next < 0 {
                line.unknown_start = true;
            }
            line.count = next.max(0);
            line.changed = line.changed.max(m.ts);
        }
        let mut out: Vec<HoldLine> = lines
            .into_values()
            .filter(|l| l.count > 0)
            .map(|mut l| {
                l.name = self.hold_names.get(&l.symbol).cloned().unwrap_or_else(|| nexus_data::commodities::display_name(&l.symbol));
                l
            })
            .collect();
        out.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.name.cmp(&b.name)));
        out
    }

    /// Tonnes of one commodity in the hold, as [`Carrier::hold`] counts them.
    pub fn hold_count(&self, symbol: &str, fix: Option<&HoldCorrection>) -> i64 {
        let symbol = commodity_symbol(symbol);
        self.hold(fix).into_iter().find(|l| l.symbol == symbol).map_or(0, |l| l.count)
    }

    /// The weekly upkeep from the services carrier management reported; None before it was opened. For a personal
    /// carrier only: a squadron carrier's core cost isn't confirmed.
    pub fn upkeep(&self) -> Option<Upkeep> {
        if self.crew.is_empty() {
            return None;
        }
        let mut u = Upkeep { weekly: upkeep::CORE, ..Default::default() };
        for m in self.crew.iter().filter(|m| m.activated) {
            match upkeep::active(&m.crew_role) {
                Some(cost) => {
                    u.weekly += cost;
                    if m.enabled == Some(false) && cost > 0 {
                        u.suspended.push(m.crew_role.clone());
                    }
                }
                None => u.unknown.push(m.crew_role.clone()),
            }
        }
        Some(u)
    }

    /// The list's total against carrier management's: its last total with the journal's changes since added.
    pub fn hold_check(&self, fix: Option<&HoldCorrection>) -> HoldCheck {
        let listed = self.hold(fix).iter().map(|l| l.count).sum();
        let expected = self.space_at.map(|at| {
            let since: i64 = self.hold_moves.iter().filter(|m| m.ts > at).map(|m| m.delta).sum();
            (self.space.cargo + since).max(0)
        });
        HoldCheck { listed, expected }
    }

    /// A new carrier: nothing of an earlier one carries over.
    pub fn on_buy(&mut self, b: &ev::CarrierBuy, ts: Timestamp) {
        *self = Carrier {
            id: Some(b.carrier_id),
            carrier_type: b.carrier_type.clone(),
            callsign: b.callsign.clone(),
            system: Some(b.location.clone()),
            system_address: Some(b.system_address),
            located: ts,
            stats_updated: ts,
            ..Carrier::default()
        };
    }

    pub fn on_decommission(&mut self, d: &ev::CarrierDecommission, ts: Timestamp) {
        if !self.mine(d.carrier_id) {
            return;
        }
        self.id.get_or_insert(d.carrier_id);
        self.pending_decommission = true;
        self.decommission = Some(Decommission { requested: ts, scrap_time: Timestamp(d.scrap_time), refund: d.scrap_refund });
    }

    pub fn on_cancel_decommission(&mut self, c: &ev::CarrierLocation) {
        if self.mine(c.carrier_id) {
            self.pending_decommission = false;
            self.decommission = None;
        }
    }

    pub fn on_jump_request(&mut self, r: &ev::CarrierJumpRequest, ts: Timestamp) {
        if !self.mine(r.carrier_id) {
            return;
        }
        self.id.get_or_insert(r.carrier_id);
        self.pending_jump = Some(PendingJump {
            system: r.system_name.clone(),
            system_address: r.system_address,
            body: r.body.clone(),
            departure: r.departure_time.as_deref().and_then(Timestamp::parse),
            requested: ts,
        });
    }

    pub fn on_jump_cancelled(&mut self, c: &ev::CarrierLocation) {
        if self.mine(c.carrier_id) {
            self.pending_jump = None;
        }
    }

    pub fn on_location(&mut self, l: &ev::CarrierLocation, ts: Timestamp) {
        if !self.mine(l.carrier_id) {
            return;
        }
        self.id.get_or_insert(l.carrier_id);
        let moved = self.system_address.is_some() && self.system_address != l.system_address;
        if moved
            && let Some(sys) = &l.star_system {
                self.jumps.push(CarrierJumpRecord { ts, system: sys.clone(), body: None });
            }
        if l.star_system.is_some() {
            self.system = l.star_system.clone();
            self.located = ts;
        }
        self.system_address = l.system_address.or(self.system_address);
        self.body_id = l.body_id;
        if self.pending_jump.as_ref().is_some_and(|p| Some(p.system_address) == l.system_address)
            && let Some(p) = self.pending_jump.take()
        {
            self.last_jump = Some(LastJump { system: p.system, body: p.body, arrived: Some(ts), departed: p.departure });
        }
    }

    /// The commander is docked on a carrier that jumped (CarrierJump event).
    pub fn on_carrier_jump(&mut self, a: &ev::SystemArrival, ts: Timestamp) {
        if a.market_id.is_some() && a.market_id == self.id {
            self.system = Some(a.star_system.clone());
            self.system_address = Some(a.system_address);
            self.body_id = a.body_id;
            self.located = ts;
            self.jumps.push(CarrierJumpRecord { ts, system: a.star_system.clone(), body: a.body.clone() });
            let departed = self.pending_jump.take().and_then(|p| p.departure);
            self.last_jump = Some(LastJump { system: a.star_system.clone(), body: a.body.clone(), arrived: Some(ts), departed });
        }
    }

    /// Our own carrier jump has departed long enough ago that it must have arrived.
    pub fn settle_pending(&mut self, now: Timestamp) {
        let arrived = self.pending_jump.as_ref().and_then(|p| p.departure).is_some_and(|d| now.0 > d.0 + 60 * 5);
        if arrived
            && let Some(p) = self.pending_jump.take() {
                self.system = Some(p.system.clone());
                self.system_address = Some(p.system_address);
                self.located = p.departure.unwrap_or(now);
                self.jumps.push(CarrierJumpRecord { ts: p.departure.unwrap_or(now), system: p.system.clone(), body: p.body.clone() });
                self.last_jump = Some(LastJump { system: p.system, body: p.body, arrived: None, departed: p.departure });
            }
    }

    /// The jump countdown or cooldown running at `now`; None when the carrier is free to jump.
    /// Once the departure time has passed the cooldown starts, counted from the departure until
    /// the journal shows the arrival.
    pub fn jump_timer(&self, now: Timestamp) -> Option<JumpTimer> {
        use timing::COOLDOWN_SECS;
        if let Some(p) = &self.pending_jump {
            return match p.departure {
                Some(d) if now.0 >= d.0 => {
                    let ready = Timestamp(d.0 + COOLDOWN_SECS);
                    (now.0 < ready.0).then(|| JumpTimer::Cooldown { at: p.system.clone(), body: p.body.clone(), ready, estimated: true })
                }
                departs => Some(JumpTimer::Countdown { to: p.system.clone(), body: p.body.clone(), departs }),
            };
        }
        let j = self.last_jump.as_ref()?;
        let from = j.arrived.or(j.departed)?;
        let ready = Timestamp(from.0 + COOLDOWN_SECS);
        (now.0 < ready.0).then(|| JumpTimer::Cooldown { at: j.system.clone(), body: j.body.clone(), ready, estimated: j.arrived.is_none() })
    }

    /// A rough time, in seconds, until `jumps` more jumps have arrived: whatever countdown or
    /// cooldown is running (a running countdown counts as the first of those jumps), then the
    /// usual 15-minute countdown for each jump and a 5-minute cooldown between them. Busy servers
    /// and the jumps themselves add time, so treat it as a minimum.
    pub fn route_estimate(&self, now: Timestamp, jumps: u32) -> i64 {
        use timing::{COOLDOWN_SECS, PREPARE_SECS};
        let n = i64::from(jumps);
        if n == 0 {
            return 0;
        }
        let rest = |legs: i64| legs * PREPARE_SECS + (legs - 1).max(0) * COOLDOWN_SECS;
        match self.jump_timer(now) {
            Some(t @ JumpTimer::Countdown { departs: Some(_), .. }) => t.left(now).unwrap_or(0) + (n - 1) * (COOLDOWN_SECS + PREPARE_SECS),
            Some(t @ JumpTimer::Cooldown { .. }) => t.left(now).unwrap_or(0) + rest(n),
            _ => rest(n),
        }
    }

    pub fn on_finance(&mut self, f: &ev::CarrierFinance, ts: Timestamp) {
        if !self.mine(f.carrier_id) {
            return;
        }
        self.finance_at = ts;
        self.finance.carrier_balance = f.carrier_balance;
        self.finance.reserve_balance = f.reserve_balance;
        self.finance.available_balance = f.available_balance;
        if f.reserve_percent.is_some() {
            self.finance.reserve_percent = f.reserve_percent;
        }
    }

    pub fn on_bank_transfer(&mut self, t: &ev::CarrierBankTransfer, ts: Timestamp) {
        if self.mine(t.carrier_id) {
            self.finance.carrier_balance = t.carrier_balance;
            self.finance_at = ts;
        }
    }

    pub fn on_deposit_fuel(&mut self, d: &ev::CarrierDepositFuel) {
        if self.mine(d.carrier_id) {
            self.fuel = d.total;
        }
    }

    /// Orders are kept by the journal's symbol (`steel`), whatever the game's language: a cancel finds its order
    /// even when it has no `Commodity_Localised`, or the language changed since the order was set.
    pub fn on_trade_order(&mut self, o: &ev::CarrierTradeOrder, ts: Timestamp) {
        if !self.mine(o.carrier_id) {
            return;
        }
        let symbol = commodity_symbol(&o.commodity);
        if o.cancel_trade.unwrap_or(false) {
            self.trade_orders.remove(&symbol);
            return;
        }
        let name = o.commodity_localised.clone().unwrap_or_else(|| nexus_data::commodities::display_name(&symbol));
        self.trade_orders.insert(
            symbol,
            TradeOrder {
                commodity: name,
                purchase: o.purchase_order,
                sale: o.sale_order,
                price: o.price,
                black_market: o.black_market,
                updated: ts,
            },
        );
    }

    pub fn on_name_change(&mut self, n: &ev::CarrierNameChange) {
        if self.mine(n.carrier_id) {
            self.name = n.name.clone();
            self.callsign = n.callsign.clone();
        }
    }

    pub fn on_crew_services(&mut self, c: &ev::CarrierCrewServices) {
        if !self.mine(c.carrier_id) {
            return;
        }
        self.id.get_or_insert(c.carrier_id);
        let entry = match self.crew.iter_mut().position(|m| m.crew_role == c.crew_role) {
            Some(i) => &mut self.crew[i],
            None => {
                self.crew.push(ev::CarrierCrewMember { crew_role: c.crew_role.clone(), ..Default::default() });
                self.crew.last_mut().expect("just pushed")
            }
        };
        match c.operation.as_str() {
            "Activate" => {
                entry.activated = true;
                entry.enabled = Some(true);
            }
            "Deactivate" => entry.activated = false,
            "Pause" => entry.enabled = Some(false),
            "Resume" => entry.enabled = Some(true),
            _ => {}
        }
        if c.crew_name.is_some() {
            entry.crew_name = c.crew_name.clone();
        }
    }

    /// Tritium burned per jump is roughly 5 t + 1 t per ~7.6 kt of mass… the game reports the
    /// range; for planning we use Spansh. Here: how many max-range jumps the tank allows (~ 90 t
    /// for a laden carrier is a common rule of thumb, so stay conservative).
    pub fn rough_jumps_on_fuel(&self) -> i64 {
        if self.fuel <= 0 { 0 } else { self.fuel / 90 }
    }
}

#[cfg(test)]
mod tests {
    use super::timing::{COOLDOWN_SECS, PREPARE_SECS};
    use super::*;

    const ID: u64 = 3_716_323_840;
    const T0: i64 = 1_790_000_000;

    fn at(secs: i64) -> Timestamp {
        Timestamp(T0 + secs)
    }

    fn own() -> Carrier {
        Carrier { id: Some(ID), system: Some("Alpha".into()), system_address: Some(100), ..Default::default() }
    }

    /// The owner schedules a jump to Beta at `t`, departing 15 minutes later.
    fn request(c: &mut Carrier, t: i64) {
        let departs = Timestamp(T0 + t + PREPARE_SECS).to_iso();
        let r = ev::CarrierJumpRequest {
            carrier_type: Some("FleetCarrier".into()),
            carrier_id: ID,
            system_name: "Beta".into(),
            body: Some("Beta A 1".into()),
            system_address: 200,
            body_id: Some(3),
            departure_time: Some(departs),
        };
        c.on_jump_request(&r, at(t));
    }

    #[test]
    fn request_then_cancel_clears_the_countdown() {
        let mut c = own();
        assert_eq!(c.jump_timer(at(0)), None, "no jump scheduled");
        request(&mut c, 0);
        let t = c.jump_timer(at(60)).expect("countdown");
        assert!(matches!(&t, JumpTimer::Countdown { to, departs: Some(d), .. } if to == "Beta" && *d == at(PREPARE_SECS)));
        assert_eq!(t.left(at(60)), Some(PREPARE_SECS - 60));
        c.on_jump_cancelled(&ev::CarrierLocation { carrier_id: ID, ..Default::default() });
        assert_eq!(c.jump_timer(at(61)), None, "a cancelled jump leaves nothing to count");
        assert!(c.last_jump.is_none());
    }

    #[test]
    fn request_jump_cooldown_ready() {
        let mut c = own();
        request(&mut c, 0);
        // Docked aboard: the journal writes CarrierJump on arrival, 40 s after departure.
        let arrival = PREPARE_SECS + 40;
        let a = ev::SystemArrival { star_system: "Beta".into(), system_address: 200, body: Some("Beta A 1".into()), market_id: Some(ID), ..Default::default() };
        c.on_carrier_jump(&a, at(arrival));
        assert!(c.pending_jump.is_none());
        assert_eq!(c.system.as_deref(), Some("Beta"));
        let t = c.jump_timer(at(arrival + 10)).expect("cooldown");
        assert_eq!(t, JumpTimer::Cooldown { at: "Beta".into(), body: Some("Beta A 1".into()), ready: at(arrival + COOLDOWN_SECS), estimated: false });
        assert_eq!(t.left(at(arrival + 10)), Some(COOLDOWN_SECS - 10));
        assert_eq!(c.jump_timer(at(arrival + COOLDOWN_SECS)), None, "ready to jump again");
    }

    #[test]
    fn departure_passed_without_arrival_starts_an_estimated_cooldown() {
        let mut c = own();
        request(&mut c, 0);
        // Not aboard: no CarrierJump. Past the departure time the cooldown runs from it.
        let t = c.jump_timer(at(PREPARE_SECS + 30)).expect("cooldown");
        assert_eq!(t, JumpTimer::Cooldown { at: "Beta".into(), body: Some("Beta A 1".into()), ready: at(PREPARE_SECS + COOLDOWN_SECS), estimated: true });
        // A later journal event settles the jump; the estimate stays the same.
        c.settle_pending(at(PREPARE_SECS + COOLDOWN_SECS + 1));
        assert_eq!(c.system.as_deref(), Some("Beta"));
        assert_eq!(c.jump_timer(at(PREPARE_SECS + COOLDOWN_SECS - 1)).and_then(|t| t.left(at(PREPARE_SECS + COOLDOWN_SECS - 1))), Some(1));
        assert_eq!(c.jump_timer(at(PREPARE_SECS + COOLDOWN_SECS)), None);
    }

    #[test]
    fn carrier_location_in_the_new_system_marks_the_arrival() {
        let mut c = own();
        request(&mut c, 0);
        let arrival = PREPARE_SECS + 50;
        c.on_location(&ev::CarrierLocation { carrier_type: Some("FleetCarrier".into()), carrier_id: ID, star_system: Some("Beta".into()), system_address: Some(200), body_id: Some(3) }, at(arrival));
        let t = c.jump_timer(at(arrival)).expect("cooldown");
        assert!(matches!(t, JumpTimer::Cooldown { ready, estimated: false, .. } if ready == at(arrival + COOLDOWN_SECS)));
        assert_eq!((c.system.as_deref(), c.located), (Some("Beta"), at(arrival)), "placed, and when");
    }

    #[test]
    fn a_jump_nobody_saw_arrive_is_placed_at_its_departure() {
        let mut c = own();
        request(&mut c, 0);
        c.settle_pending(at(PREPARE_SECS + COOLDOWN_SECS + 60));
        assert_eq!((c.system.as_deref(), c.located), (Some("Beta"), at(PREPARE_SECS)));
    }

    #[test]
    fn someone_elses_carrier_is_ignored() {
        let mut c = own();
        let r = ev::CarrierJumpRequest { carrier_id: ID + 1, system_name: "Gamma".into(), system_address: 300, departure_time: Some("2026-10-18T12:00:00Z".into()), ..Default::default() };
        c.on_jump_request(&r, at(0));
        assert_eq!(c.jump_timer(at(1)), None);
    }

    #[test]
    fn carrier_type_picks_the_carrier() {
        use CarrierKind::*;
        assert_eq!(CarrierKind::of(Some("FleetCarrier"), 1, Some(1)), Some(Personal), "the type wins over the id");
        assert_eq!(CarrierKind::of(Some("SquadronCarrier"), 1, None), Some(Squadron));
        assert_eq!(CarrierKind::of(None, 1, None), Some(Personal), "older journals only had personal carriers");
        assert_eq!(CarrierKind::of(None, 2, Some(2)), Some(Squadron));
        assert_eq!(CarrierKind::of(Some("SomethingNew"), 1, None), None);
    }

    fn decommission(c: &mut Carrier, t: i64, scrap: i64) {
        c.on_decommission(&ev::CarrierDecommission { carrier_id: ID, carrier_type: Some("FleetCarrier".into()), scrap_refund: 4_500_000_000, scrap_time: T0 + scrap }, at(t));
    }

    #[test]
    fn decommission_completes_at_the_scrap_time() {
        const WEEK: i64 = 7 * 24 * 3600;
        let mut c = own();
        decommission(&mut c, 0, WEEK);
        assert!(c.pending_decommission);
        assert!(c.active(at(WEEK - 1)), "still there until the scrap time");
        assert!(c.decommissioned(at(WEEK)));
        assert!(!c.active(at(WEEK)) && c.owned(), "gone, but remembered");
        assert_eq!(c.decommission.map(|d| d.refund), Some(4_500_000_000));
    }

    #[test]
    fn cancelled_decommission_keeps_the_carrier() {
        let mut c = own();
        decommission(&mut c, 0, 100);
        c.on_cancel_decommission(&ev::CarrierLocation { carrier_type: Some("FleetCarrier".into()), carrier_id: ID, ..Default::default() });
        assert!(c.active(at(1_000)) && !c.pending_decommission);
        // Carrier management showing no decommission cancels one we missed, too.
        decommission(&mut c, 0, 100);
        c.on_stats(&ev::CarrierStats { carrier_id: ID, ..Default::default() }, at(50));
        assert!(c.active(at(1_000)));
    }

    #[test]
    fn a_new_carrier_starts_clean() {
        let mut c = own();
        request(&mut c, 0);
        decommission(&mut c, 0, 100);
        c.jumps.push(CarrierJumpRecord { ts: at(0), system: "Alpha".into(), body: None });
        // The old one is scrapped; carrier management now shows another carrier.
        c.on_stats(&ev::CarrierStats { carrier_id: ID + 1, callsign: "NEW-001".into(), fuel_level: 800, ..Default::default() }, at(200));
        assert_eq!((c.id, c.callsign.as_str(), c.fuel), (Some(ID + 1), "NEW-001", 800));
        assert!(c.active(at(300)) && c.jumps.is_empty() && c.pending_jump.is_none() && c.decommission.is_none());
        // Same after a purchase.
        c.on_buy(&ev::CarrierBuy { carrier_id: ID + 2, callsign: "NEW-002".into(), location: "Gamma".into(), system_address: 300, ..Default::default() }, at(400));
        assert_eq!((c.id, c.fuel, c.system.as_deref()), (Some(ID + 2), 0, Some("Gamma")));
    }

    fn order(commodity: &str, localised: Option<&str>, purchase: Option<i64>, cancel: bool) -> ev::CarrierTradeOrder {
        ev::CarrierTradeOrder {
            carrier_id: ID,
            commodity: commodity.into(),
            commodity_localised: localised.map(str::to_string),
            purchase_order: purchase,
            price: purchase.map(|_| 250_000),
            cancel_trade: cancel.then_some(true),
            ..Default::default()
        }
    }

    /// Orders go by the journal's symbol: a cancel without `Commodity_Localised`, or written after the game's
    /// language changed, still finds the order it cancels.
    #[test]
    fn a_cancel_finds_its_order_in_any_language() {
        let mut c = own();
        c.on_trade_order(&order("buildingschematic", Some("Building Schematic"), Some(100), false), at(0));
        c.on_trade_order(&order("buildingschematic", None, None, true), at(10));
        assert!(c.trade_orders.is_empty(), "a cancel without the localised name");
        c.on_trade_order(&order("steel", Some("Steel"), Some(500), false), at(20));
        c.on_trade_order(&order("steel", Some("Stahl"), None, true), at(30));
        assert!(c.trade_orders.is_empty(), "a cancel in another language");
    }

    #[test]
    fn an_order_shows_the_games_name() {
        let mut c = own();
        // Tritium orders carry no localised name (seen in real journals): the English name stands in.
        c.on_trade_order(&order("tritium", None, Some(2500), false), at(0));
        c.on_trade_order(&order("steel", Some("Stahl"), Some(500), false), at(0));
        let names: Vec<&str> = c.trade_orders.values().map(|o| o.commodity.as_str()).collect();
        assert_eq!(names, ["Stahl", "Tritium"]);
        // A new order for the same commodity replaces the old one.
        c.on_trade_order(&order("tritium", Some("Tritium"), Some(1000), false), at(5));
        assert_eq!((c.trade_orders.len(), c.trade_orders["tritium"].purchase), (2, Some(1000)));
    }

    fn crew(role: &str, activated: bool, enabled: Option<bool>) -> ev::CarrierCrewMember {
        ev::CarrierCrewMember { crew_role: role.into(), activated, enabled, ..Default::default() }
    }

    /// A carrier management event that leaves a block out keeps what the last one said, and only one with its space
    /// moves the time the space was counted.
    #[test]
    fn stats_keep_the_blocks_an_event_leaves_out() {
        let mut c = own();
        let space = ev::CarrierSpaceUsage { total_capacity: 25_000, cargo: 900, ..Default::default() };
        let finance = ev::CarrierFinanceInfo { carrier_balance: 2_000_000_000, ..Default::default() };
        c.on_stats(&ev::CarrierStats { carrier_id: ID, space_usage: Some(space), finance: Some(finance), crew: Some(vec![crew("Refuel", true, Some(true))]), ..Default::default() }, at(0));
        // Finance only: the space, its time and the crew stay.
        let finance = ev::CarrierFinanceInfo { carrier_balance: 1_500_000_000, ..Default::default() };
        c.on_stats(&ev::CarrierStats { carrier_id: ID, finance: Some(finance), ..Default::default() }, at(60));
        assert_eq!((c.space.cargo, c.space_at, c.stats_updated, c.crew.len()), (900, Some(at(0)), at(0), 1));
        assert_eq!((c.finance.carrier_balance, c.finance_at), (1_500_000_000, at(60)));
        // Crew only: the finance stays.
        c.on_stats(&ev::CarrierStats { carrier_id: ID, crew: Some(vec![]), ..Default::default() }, at(120));
        assert_eq!((c.finance.carrier_balance, c.crew.len(), c.hold_empty_at), (1_500_000_000, 0, None), "no space block: not an empty hold");
    }

    #[test]
    fn upkeep_from_the_services_running() {
        let mut c = own();
        assert_eq!(c.upkeep(), None, "before carrier management");
        c.stats_updated = at(0);
        // As carrier management lists them: the core crew, three services running, the rest not installed.
        c.crew = vec![
            crew("Captain", true, Some(true)),
            crew("Commodities", true, Some(true)),
            crew("CarrierFuel", true, Some(true)),
            crew("Refuel", true, Some(true)),
            crew("Repair", true, Some(true)),
            crew("Rearm", true, Some(true)),
            crew("Shipyard", false, None),
            crew("BlackMarket", false, None),
        ];
        let u = c.upkeep().expect("upkeep");
        assert_eq!((u.weekly, u.suspended.len(), u.unknown.len()), (9_500_000, 0, 0));
        assert_eq!(u.weeks(95_000_000), Some(10.0));
        assert_eq!(u.weeks(-5), Some(0.0), "a carrier in debt covers nothing");
        // A suspended service counts in full: the most the week can cost.
        c.crew.push(crew("Shipyard", true, Some(false)));
        let u = c.upkeep().expect("upkeep");
        assert_eq!((u.weekly, u.suspended.as_slice()), (16_000_000, ["Shipyard".to_string()].as_slice()));
        // A service the table doesn't know: no figure.
        c.crew.push(crew("Hairdresser", true, Some(true)));
        assert_eq!(c.upkeep().and_then(|u| u.weeks(1_000_000_000)), None);
    }

    #[test]
    fn route_estimate_counts_the_running_timer_first() {
        let cycle = PREPARE_SECS + COOLDOWN_SECS;
        let mut c = own();
        assert_eq!(c.route_estimate(at(0), 0), 0);
        // Idle: three countdowns and the two cooldowns between them.
        assert_eq!(c.route_estimate(at(0), 3), 3 * PREPARE_SECS + 2 * COOLDOWN_SECS);
        // Counting down to the first of three jumps.
        request(&mut c, 0);
        assert_eq!(c.route_estimate(at(100), 3), PREPARE_SECS - 100 + 2 * cycle);
        // Cooling down after it: two jumps left.
        let a = ev::SystemArrival { star_system: "Beta".into(), system_address: 200, market_id: Some(ID), ..Default::default() };
        c.on_carrier_jump(&a, at(PREPARE_SECS));
        assert_eq!(c.route_estimate(at(PREPARE_SECS + 60), 2), COOLDOWN_SECS - 60 + 2 * PREPARE_SECS + COOLDOWN_SECS);
    }

    #[test]
    fn docking_permission_updates_access_and_notorious() {
        let mut c = own();
        c.on_docking_permission(&ev::CarrierDockingPermission {
            carrier_id: ID,
            carrier_type: Some("FleetCarrier".into()),
            docking_access: "squadronfriends".into(),
            allow_notorious: true,
        });
        assert_eq!(c.docking_access, "squadronfriends");
        assert!(c.allow_notorious);
        // Another carrier's event does not overwrite this carrier.
        c.on_docking_permission(&ev::CarrierDockingPermission {
            carrier_id: ID + 1,
            carrier_type: Some("FleetCarrier".into()),
            docking_access: "none".into(),
            allow_notorious: false,
        });
        assert_eq!(c.docking_access, "squadronfriends");
        assert!(c.allow_notorious);
    }
}
