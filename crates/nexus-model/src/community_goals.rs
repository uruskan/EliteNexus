//! Community goals: the goals the commander signed up to, each as one road with four stops (out there, aboard,
//! handed in, yours), and the bounty vouchers and combat bonds they carry.
//!
//! The game writes a goal only to commanders signed up to it, and only when it fetches goals and something changed
//! (`CommunityGoal`; docs/research/community-goals.md). So every figure of a goal is a *reading* with its own time.
//! What the commander handed in since the last reading is counted from their own sales and vouchers at the goal's
//! station. The journal never says what a goal asks for: it is learned from the first reading after a hand-in (the
//! contribution grew by what was handed in).

pub mod sample;

use crate::location::distance;
use nexus_journal::events as ev;
use nexus_journal::Timestamp;
use std::collections::{BTreeMap, BTreeSet};

/// Readings kept per goal, the newest.
const READINGS_KEPT: usize = 200;
/// Hand-ins and laps kept per goal, the newest.
const HAND_INS_KEPT: usize = 500;
/// Kills kept for the voucher list, the newest.
const KILLS_KEPT: usize = 200;
/// A goal no reading gave an end to ends this long after the journal last saw it: six weeks, longer than goals run
/// (one to a few weeks), so it never ends one early; it only stops one running for good.
pub const NO_EXPIRY_ENDS_SECS: i64 = 6 * 7 * 24 * 3600;

/// A goal that ended this long ago with no reward line is more likely paid by the game or lapsed than waiting.
pub const OLD_WAIT_SECS: i64 = 14 * 86_400;

/// What a goal asks commanders to bring.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Asks {
    /// A commodity, in tonnes: its symbol (lower case) and display name.
    Commodity { symbol: String, name: String },
    /// Bounty vouchers, in credits.
    Bounties,
    /// Combat bonds, in credits.
    CombatBonds,
    /// Exploration data, in credits.
    ExplorationData,
}

impl Asks {
    /// Counted in tonnes (else credits).
    pub fn tonnes(&self) -> bool {
        matches!(self, Asks::Commodity { .. })
    }

    /// In a few words: "Power Generators", "bounty vouchers".
    pub fn words(&self) -> &str {
        match self {
            Asks::Commodity { name, .. } => name,
            Asks::Bounties => "bounty vouchers",
            Asks::CombatBonds => "combat bonds",
            Asks::ExplorationData => "exploration data",
        }
    }

    /// The kind of work, for the goal's line: "Delivering goods", "Bounty hunting".
    pub fn kind(&self) -> &'static str {
        match self {
            Asks::Commodity { .. } => "Delivering goods",
            Asks::Bounties => "Bounty hunting",
            Asks::CombatBonds => "Combat zones",
            Asks::ExplorationData => "Exploration data",
        }
    }
}

/// One `CommunityGoal` reading of a goal.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Reading {
    pub ts: Timestamp,
    pub total: i64,
    pub contribution: i64,
    pub contributors: i64,
    /// `PlayerPercentileBand`: 0 in the top rank, 100 with nothing handed in (or the last band).
    pub band: Option<i64>,
    pub top_rank_size: Option<i64>,
    pub in_top_rank: bool,
    /// The tier reached ("Tier 3" → 3) and the top tier.
    pub tier: Option<u32>,
    pub tiers: Option<u32>,
    /// The reward at this band and tier.
    pub bonus: Option<i64>,
    pub complete: bool,
}

impl Reading {
    /// The goal's average hand-in: everything handed in over the commanders signed up.
    pub fn average(&self) -> Option<f64> {
        (self.contributors > 0 && self.total > 0).then_some(self.total as f64 / self.contributors as f64)
    }

    /// How many times the goal's average the commander's contribution was.
    pub fn times_average(&self) -> Option<f64> {
        self.average().filter(|_| self.contribution > 0).map(|a| self.contribution as f64 / a)
    }

    /// The band in words: "Top 25 %", "Top 10 commanders"; None with nothing handed in.
    pub fn band_words(&self) -> Option<String> {
        match self.band {
            Some(0) if self.in_top_rank || self.top_rank_size.is_some() => Some(match self.top_rank_size {
                Some(n) => format!("Top {n} commanders"),
                None => "Top commanders".into(),
            }),
            Some(b) if (1..100).contains(&b) => Some(format!("Top {b} %")),
            Some(100) if self.contribution > 0 => Some("Top 100 %".into()),
            _ => None,
        }
    }
}

/// Something the commander handed in at a goal's station.
#[derive(Debug, Clone, PartialEq)]
pub struct HandIn {
    pub ts: Timestamp,
    pub asks: Asks,
    /// Tonnes, or credits.
    pub amount: i64,
}

/// A round trip for a trade goal: from one hand-in to the next, with a purchase of the goal's commodity between.
#[derive(Debug, Clone, PartialEq)]
pub struct Lap {
    pub start: Timestamp,
    pub end: Timestamp,
    pub tonnes: i64,
    /// When and where it was bought (the last purchase of the lap).
    pub bought: Option<Timestamp>,
    pub bought_at: Option<String>,
    /// What the purchase cost a tonne.
    pub buy_price: Option<i64>,
    /// What the goal's station paid a tonne.
    pub sell_price: i64,
}

impl Lap {
    pub fn secs(&self) -> i64 {
        self.end.secs_since(self.start)
    }

    /// From the purchase to the hand-in: the way back.
    pub fn back_secs(&self) -> Option<i64> {
        self.bought.map(|b| self.end.secs_since(b))
    }

    pub fn profit(&self) -> Option<i64> {
        self.buy_price.map(|b| (self.sell_price - b) * self.tonnes)
    }
}

/// One goal.
#[derive(Debug, Clone, Default)]
pub struct Goal {
    pub id: u64,
    pub title: String,
    pub system: String,
    /// The goal's station (`MarketName`), once a reading or the station signed up at says it.
    pub station: String,
    pub expiry: Option<Timestamp>,
    pub joined: Option<Timestamp>,
    pub discarded: Option<Timestamp>,
    pub readings: Vec<Reading>,
    pub hand_ins: Vec<HandIn>,
    /// What it asks for, and whether a reading confirmed it (else it is the only kind handed in there so far).
    pub asks: Option<(Asks, bool)>,
    pub laps: Vec<Lap>,
    /// The reward collected: when, and how much.
    pub reward: Option<(Timestamp, i64)>,
    /// No longer among the commander's goals: a reading after its end (`CommunityGoal` lists every goal the commander
    /// is signed up to) left it out, with no reward line. The game paid it by itself, or it lapsed; the journal
    /// doesn't say which. A later reading that lists it again takes this back.
    pub gone: Option<Timestamp>,
    /// The commander said they have its reward (the page's "I have it"): the game pays some rewards by itself and
    /// writes no line for them.
    pub received: bool,
}

/// Where a goal is on its road.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// Running: hand-ins count.
    Running,
    /// Ended, with no reward line in the journal (the game may still have paid it by itself).
    Waiting,
    /// Ended and collected, left, no longer among the commander's goals, or marked received by the commander.
    Done,
}

impl Goal {
    pub fn last(&self) -> Option<&Reading> {
        self.readings.last()
    }

    /// Ended: its expiry passed, or the last reading says so. A goal whose end no reading gave (only its sign-up was
    /// read, or its reading didn't parse) counts as ended [`NO_EXPIRY_ENDS_SECS`] after the last the journal saw of it.
    pub fn ended(&self, now: Timestamp) -> bool {
        self.expiry.is_some_and(|e| now >= e)
            || self.last().is_some_and(|r| r.complete)
            || (self.expiry.is_none() && self.last_seen().is_some_and(|t| now.secs_since(t) >= NO_EXPIRY_ENDS_SECS))
    }

    /// The last the journal saw of it: its sign-up, a reading or a hand-in.
    fn last_seen(&self) -> Option<Timestamp> {
        [self.joined, self.last().map(|r| r.ts), self.hand_ins.last().map(|h| h.ts)].into_iter().flatten().max()
    }

    /// Ended with nothing to collect: a reading at or after its end with no tier reached (the game writes `TierReached`
    /// and `Bonus` once the first tier is) or a bonus of 0.
    /// A goal whose end no reading gave (ended by [`NO_EXPIRY_ENDS_SECS`]) has a reward only if a reading showed a tier.
    pub fn nothing_to_collect(&self) -> bool {
        match self.last() {
            Some(r) if r.complete || self.expiry.is_some_and(|e| r.ts >= e) => r.tier.is_none() || r.bonus == Some(0),
            last if self.expiry.is_none() => !last.is_some_and(|r| r.tier.is_some()),
            _ => false,
        }
    }

    /// Ended [`OLD_WAIT_SECS`] ago or more: with no reward line, more likely paid by the game or lapsed than waiting.
    pub fn long_ended(&self, now: Timestamp) -> bool {
        self.expiry.is_some_and(|e| now.secs_since(e) > OLD_WAIT_SECS)
    }

    pub fn stage(&self, now: Timestamp) -> Stage {
        if self.discarded.is_some() || self.reward.is_some() || self.gone.is_some() || self.received {
            Stage::Done
        } else if !self.ended(now) {
            Stage::Running
        } else if self.contributed() > 0 && !self.nothing_to_collect() {
            Stage::Waiting
        } else {
            Stage::Done
        }
    }

    /// Seconds left, while it runs.
    pub fn secs_left(&self, now: Timestamp) -> Option<i64> {
        self.expiry.filter(|_| !self.ended(now)).map(|e| e.secs_since(now))
    }

    /// The hand-ins that count for it: of what it asks for, if known.
    fn counting(&self) -> impl Iterator<Item = &HandIn> {
        let asks = self.asks.as_ref().map(|(a, _)| a);
        self.hand_ins.iter().filter(move |h| asks.is_some_and(|a| *a == h.asks))
    }

    /// Handed in after the last reading (none known before the goal's ask is).
    pub fn since_reading(&self) -> i64 {
        let after = self.last().map_or(Timestamp(0), |r| r.ts);
        self.counting().filter(|h| h.ts > after).map(|h| h.amount).sum()
    }

    /// Hand-ins after the last reading.
    pub fn hand_ins_since_reading(&self) -> usize {
        let after = self.last().map_or(Timestamp(0), |r| r.ts);
        self.counting().filter(|h| h.ts > after).count()
    }

    /// Everything the commander handed in: the last reading and what came after.
    pub fn contributed(&self) -> i64 {
        self.last().map_or(0, |r| r.contribution) + self.since_reading()
    }

    /// Hand-ins that count, all told.
    pub fn hand_in_count(&self) -> usize {
        self.counting().count()
    }

    /// The first reading in the band of the last one, for "when first read in Top 25 %".
    pub fn first_in_band(&self) -> Option<&Reading> {
        let band = self.last()?.band?;
        let mut first = None;
        for r in self.readings.iter().rev() {
            if r.band == Some(band) {
                first = Some(r);
            } else {
                break;
            }
        }
        first
    }

    /// The average round trip and the number timed, over the last `n` laps.
    pub fn lap_average(&self, n: usize) -> Option<(i64, usize)> {
        let laps: Vec<i64> = self.laps.iter().rev().take(n).map(Lap::secs).filter(|s| *s > 0).collect();
        (!laps.is_empty()).then(|| (laps.iter().sum::<i64>() / laps.len() as i64, laps.len()))
    }

    /// The fastest and slowest of the last `n` laps.
    pub fn lap_range(&self, n: usize) -> Option<(i64, i64)> {
        let laps: Vec<i64> = self.laps.iter().rev().take(n).map(Lap::secs).filter(|s| *s > 0).collect();
        Some((*laps.iter().min()?, *laps.iter().max()?))
    }

    fn reading(&mut self, g: &ev::CurrentGoal, ts: Timestamp) {
        let tier_no = |s: &str| s.split_whitespace().last().and_then(|w| w.parse::<u32>().ok());
        let r = Reading {
            ts,
            total: g.current_total,
            contribution: g.player_contribution,
            contributors: g.num_contributors,
            band: g.player_percentile_band,
            top_rank_size: g.top_rank_size,
            in_top_rank: g.player_in_top_rank.unwrap_or(false),
            tier: g.tier_reached.as_deref().and_then(tier_no),
            tiers: g.top_tier.as_ref().and_then(|t| tier_no(&t.name)),
            bonus: g.bonus,
            complete: g.is_complete,
        };
        // What was handed in between the two readings tells what the goal counts.
        let before = self.last().map_or(0, |p| p.contribution);
        let after_ts = self.last().map_or(Timestamp(0), |p| p.ts);
        let grew = r.contribution - before;
        if grew > 0 && !self.asks.as_ref().is_some_and(|(_, sure)| *sure) {
            let mut sums: BTreeMap<&Asks, i64> = BTreeMap::new();
            for h in self.hand_ins.iter().filter(|h| h.ts > after_ts && h.ts <= ts) {
                *sums.entry(&h.asks).or_default() += h.amount;
            }
            // Credits are counted as paid, which a broker's cut or a rounding can shift a little.
            let matched = sums.iter().find(|(a, s)| if a.tonnes() { **s == grew } else { (**s - grew).abs() * 100 <= grew }).map(|(a, _)| (*a).clone());
            if let Some(a) = matched {
                self.asks = Some((a, true));
            }
        }
        if !g.title.is_empty() {
            self.title.clone_from(&g.title);
        }
        if !g.system_name.is_empty() {
            self.system.clone_from(&g.system_name);
        }
        if !g.market_name.is_empty() {
            self.station.clone_from(&g.market_name);
        }
        if let Some(e) = Timestamp::parse(&g.expiry) {
            self.expiry = Some(e);
        }
        // Listed again: still the commander's.
        self.gone = None;
        // The same figures again add nothing.
        if self.last().is_some_and(|p| Reading { ts: p.ts, ..r.clone() } == *p) {
            return;
        }
        self.readings.push(r);
        if self.readings.len() > READINGS_KEPT {
            self.readings.remove(0);
        }
    }

    fn hand_in(&mut self, ts: Timestamp, asks: Asks, amount: i64) {
        if !self.asks.as_ref().is_some_and(|(_, sure)| *sure) {
            // Until a reading says, the one kind handed in here is likely what it counts; two kinds, nothing.
            let kinds: BTreeSet<&Asks> = self.hand_ins.iter().map(|h| &h.asks).chain(std::iter::once(&asks)).collect();
            self.asks = (kinds.len() == 1).then(|| (asks.clone(), false));
        }
        self.hand_ins.push(HandIn { ts, asks, amount });
        if self.hand_ins.len() > HAND_INS_KEPT {
            self.hand_ins.remove(0);
        }
    }
}

/// A kill whose voucher or bond the commander still holds.
#[derive(Debug, Clone, PartialEq)]
pub struct Kill {
    pub ts: Timestamp,
    /// The ship, as the journal names it ("Python"), when it does.
    pub target: Option<String>,
    pub faction: String,
    pub reward: i64,
    pub bond: bool,
}

/// Bounty vouchers and combat bonds held: since they were last handed in, lost with the ship.
#[derive(Debug, Clone, Default)]
pub struct Vouchers {
    /// Credits by the faction that pays them.
    pub bounties: BTreeMap<String, i64>,
    pub bonds: BTreeMap<String, i64>,
    /// The kills behind them, oldest first.
    pub kills: Vec<Kill>,
}

impl Vouchers {
    pub fn bounty_total(&self) -> i64 {
        self.bounties.values().sum()
    }

    pub fn bond_total(&self) -> i64 {
        self.bonds.values().sum()
    }

    pub fn total(&self) -> i64 {
        self.bounty_total() + self.bond_total()
    }

    fn kill(&mut self, k: Kill) {
        *if k.bond { &mut self.bonds } else { &mut self.bounties }.entry(k.faction.clone()).or_default() += k.reward;
        self.kills.push(k);
        if self.kills.len() > KILLS_KEPT {
            self.kills.remove(0);
        }
    }

    fn on_bounty(&mut self, b: &ev::Bounty, ts: Timestamp) {
        let target = b.target_localised.clone().or_else(|| b.target.clone().map(|t| nexus_data::ships::ship_name(&t)));
        if b.rewards.is_empty() {
            if let (Some(f), Some(r)) = (&b.faction, b.reward) {
                self.kill(Kill { ts, target, faction: f.clone(), reward: r, bond: false });
            }
        } else {
            for r in &b.rewards {
                self.kill(Kill { ts, target: target.clone(), faction: r.faction.clone(), reward: r.reward, bond: false });
            }
        }
    }

    fn on_redeem(&mut self, r: &ev::RedeemVoucher) {
        let (held, bond) = match r.kind.to_ascii_lowercase().as_str() {
            "bounty" => (&mut self.bounties, false),
            "combatbond" => (&mut self.bonds, true),
            _ => return,
        };
        let factions: Vec<String> = if r.factions.is_empty() { r.faction.iter().filter(|f| !f.is_empty()).cloned().collect() } else { r.factions.iter().map(|f| f.faction.clone()).collect() };
        if factions.is_empty() {
            held.clear();
            self.kills.retain(|k| k.bond != bond);
        } else {
            for f in &factions {
                held.remove(f);
            }
            self.kills.retain(|k| k.bond != bond || !factions.contains(&k.faction));
        }
    }

    fn clear(&mut self) {
        *self = Vouchers::default();
    }
}

/// Every goal in the commander's journals, and the vouchers they carry.
#[derive(Debug, Clone, Default)]
pub struct CommunityGoals {
    pub goals: BTreeMap<u64, Goal>,
    pub vouchers: Vouchers,
    /// The last purchase of each commodity (symbol): when, where, at what price; for timing laps.
    bought: BTreeMap<String, (Timestamp, String, i64)>,
    /// Goals whose waiting reward was announced this session (passing near).
    pub announced: BTreeSet<u64>,
    /// The vouchers were announced as twice the rebuy, until handed in or lost.
    pub vouchers_announced: bool,
    /// The last login: no round trip is timed across it (the game was closed in between, for all the journal knows).
    pub last_login: Option<Timestamp>,
    /// Goals whose reward the commander said they have ([`Goal::received`]), kept by the app: set before the journals
    /// are read and whenever the commander says so, given to each goal as the journal brings it.
    received: BTreeSet<u64>,
}

/// The goal `id`, made if new; a new one carries the commander's "I have it".
fn goal_entry<'a>(goals: &'a mut BTreeMap<u64, Goal>, received: &BTreeSet<u64>, id: u64) -> &'a mut Goal {
    goals.entry(id).or_insert_with(|| Goal { id, received: received.contains(&id), ..Default::default() })
}

/// Where the commander is docked, for hand-ins.
pub struct At<'a> {
    pub station: &'a str,
    pub system: &'a str,
}

impl CommunityGoals {
    /// Goals whose reward the commander said they have ("I have it"): each is done, wherever it shows.
    pub fn with_received(received: BTreeSet<u64>) -> CommunityGoals {
        CommunityGoals { received, ..Default::default() }
    }

    /// The commander's "I have it" for these goals, in place of the ones before.
    pub fn set_received(&mut self, received: BTreeSet<u64>) {
        for g in self.goals.values_mut() {
            g.received = received.contains(&g.id);
        }
        self.received = received;
    }

    /// A reading lists every goal the commander is signed up to (docs/research/community-goals.md). So a goal that had
    /// ended by then, was read before it, has no reward line and isn't in it, is no longer theirs ([`Goal::gone`]). A
    /// reading with no goals, or one whose goal has no id, marks nothing: it can't tell what it left out.
    pub fn on_reading(&mut self, c: &ev::CommunityGoal, ts: Timestamp) {
        let listed: BTreeSet<u64> = c.current_goals.iter().map(|g| g.cgid).collect();
        if !listed.is_empty() && !listed.contains(&0) {
            for goal in self.goals.values_mut() {
                if goal.reward.is_none() && goal.discarded.is_none() && goal.gone.is_none() && !listed.contains(&goal.id) && goal.last().is_some_and(|r| r.ts < ts) && goal.ended(ts) {
                    goal.gone = Some(ts);
                }
            }
        }
        for g in c.current_goals.iter().filter(|g| g.cgid != 0) {
            goal_entry(&mut self.goals, &self.received, g.cgid).reading(g, ts);
        }
    }

    /// Signed up: at the goal's station, so that's its station until a reading says.
    pub fn on_join(&mut self, e: &ev::CommunityGoalEvent, ts: Timestamp, at: Option<At<'_>>) {
        if e.cgid == 0 {
            return;
        }
        let goal = goal_entry(&mut self.goals, &self.received, e.cgid);
        goal.joined = Some(ts);
        goal.discarded = None;
        goal.gone = None;
        if goal.title.is_empty() {
            goal.title.clone_from(&e.name);
        }
        if goal.system.is_empty() {
            goal.system.clone_from(&e.system);
        }
        if goal.station.is_empty()
            && let Some(at) = at.filter(|a| a.system.eq_ignore_ascii_case(&e.system))
        {
            goal.station = at.station.to_string();
        }
    }

    pub fn on_discard(&mut self, e: &ev::CommunityGoalEvent, ts: Timestamp) {
        if let Some(g) = self.goals.get_mut(&e.cgid) {
            g.discarded = Some(ts);
        }
    }

    pub fn on_reward(&mut self, e: &ev::CommunityGoalEvent, ts: Timestamp) {
        let goal = self.goals.entry(e.cgid).or_insert_with(|| Goal { id: e.cgid, title: e.name.clone(), system: e.system.clone(), received: self.received.contains(&e.cgid), ..Default::default() });
        goal.reward = Some((ts, e.reward.unwrap_or(0)));
    }

    /// The running goals at this station that a hand-in of `asks` goes to: those a reading showed count it, else every one
    /// whose ask no reading confirmed yet (two goals can share a station, a trade goal and a bounty goal; each one's next
    /// reading tells which hand-ins it counted).
    fn goals_at(&mut self, at: &At<'_>, ts: Timestamp, asks: &Asks) -> Vec<&mut Goal> {
        let here: Vec<&mut Goal> = self
            .goals
            .values_mut()
            .filter(|g| g.discarded.is_none() && !g.ended(ts) && !g.station.is_empty() && g.station.eq_ignore_ascii_case(at.station) && g.system.eq_ignore_ascii_case(at.system))
            .collect();
        let sure = |g: &Goal| g.asks.as_ref().filter(|(_, sure)| *sure).map(|(a, _)| a.clone());
        if here.iter().any(|g| sure(g).as_ref() == Some(asks)) {
            here.into_iter().filter(|g| sure(g).as_ref() == Some(asks)).collect()
        } else {
            here.into_iter().filter(|g| sure(g).is_none()).collect()
        }
    }

    pub fn on_buy(&mut self, b: &ev::MarketBuy, ts: Timestamp, station: &str) {
        let symbol = nexus_journal::companion::commodity_symbol(&b.kind);
        self.bought.insert(symbol, (ts, station.to_string(), b.buy_price));
    }

    /// A sale; at a goal's station it is a hand-in. Returns the goal's id.
    pub fn on_sell(&mut self, s: &ev::MarketSell, ts: Timestamp, at: &At<'_>) -> Option<u64> {
        let symbol = nexus_journal::companion::commodity_symbol(&s.kind);
        let name = s.kind_localised.clone().unwrap_or_else(|| nexus_data::names::humanize_symbol(&s.kind));
        let bought = self.bought.get(&symbol).cloned();
        let login = self.last_login;
        let asks = Asks::Commodity { symbol, name };
        let mut first = None;
        for goal in self.goals_at(at, ts, &asks) {
            // A lap: from the last hand-in of this commodity to this one, with a purchase of it between, all in this
            // session (a lap across a login would count the hours the game was closed).
            if let Some(prev) = goal.hand_ins.iter().rev().find(|h| h.asks == asks).map(|h| h.ts)
                && login.is_none_or(|l| prev >= l)
                && let Some((bts, where_, price)) = bought.clone().filter(|(bts, _, _)| *bts > prev)
            {
                goal.laps.push(Lap { start: prev, end: ts, tonnes: s.count, bought: Some(bts), bought_at: Some(where_), buy_price: Some(price), sell_price: s.sell_price });
                if goal.laps.len() > HAND_INS_KEPT {
                    goal.laps.remove(0);
                }
            }
            goal.hand_in(ts, asks.clone(), s.count);
            first = first.or(Some(goal.id));
        }
        first
    }

    pub fn on_redeem(&mut self, r: &ev::RedeemVoucher, ts: Timestamp, at: Option<&At<'_>>) {
        let asks = match r.kind.to_ascii_lowercase().as_str() {
            "bounty" => Some(Asks::Bounties),
            "combatbond" => Some(Asks::CombatBonds),
            _ => None,
        };
        if let (Some(asks), Some(at)) = (asks, at) {
            for goal in self.goals_at(at, ts, &asks) {
                goal.hand_in(ts, asks.clone(), r.amount);
            }
        }
        self.vouchers.on_redeem(r);
        if self.vouchers.total() == 0 {
            self.vouchers_announced = false;
        }
    }

    pub fn on_exploration_sale(&mut self, credits: i64, ts: Timestamp, at: Option<&At<'_>>) {
        if let Some(at) = at
            && credits > 0
        {
            for goal in self.goals_at(at, ts, &Asks::ExplorationData) {
                goal.hand_in(ts, Asks::ExplorationData, credits);
            }
        }
    }

    pub fn on_bounty(&mut self, b: &ev::Bounty, ts: Timestamp) {
        self.vouchers.on_bounty(b, ts);
    }

    pub fn on_bond(&mut self, k: &ev::KillBond, ts: Timestamp) {
        self.vouchers.kill(Kill { ts, target: None, faction: k.awarding_faction.clone(), reward: k.reward, bond: true });
    }

    /// Destroyed: vouchers and bonds go with the ship.
    pub fn on_death(&mut self) {
        self.vouchers.clear();
        self.vouchers_announced = false;
    }

    /// A new session: a waiting reward may be announced again.
    pub fn on_login(&mut self) {
        self.announced.clear();
    }

    /// A new session at `ts` ([`on_login`](Self::on_login)); round trips are timed from here on.
    pub fn on_login_at(&mut self, ts: Timestamp) {
        self.on_login();
        self.last_login = Some(ts);
    }

    /// Running goals, the one that ends first first.
    pub fn running(&self, now: Timestamp) -> Vec<&Goal> {
        let mut v: Vec<&Goal> = self.goals.values().filter(|g| g.stage(now) == Stage::Running).collect();
        v.sort_by_key(|g| (g.expiry.unwrap_or(Timestamp(i64::MAX)), g.id));
        v
    }

    /// Ended goals with a reward and no reward line, not settled otherwise ([`Stage::Waiting`]), the latest first.
    pub fn waiting(&self, now: Timestamp) -> Vec<&Goal> {
        let mut v: Vec<&Goal> = self.goals.values().filter(|g| g.stage(now) == Stage::Waiting).collect();
        v.sort_by_key(|g| std::cmp::Reverse(g.expiry.unwrap_or(Timestamp(0))));
        v
    }

    /// Goals over and done (collected, ended with nothing handed in, no longer among the commander's goals, or marked
    /// received), the latest first.
    pub fn earlier(&self, now: Timestamp) -> Vec<&Goal> {
        let mut v: Vec<&Goal> = self.goals.values().filter(|g| g.stage(now) == Stage::Done && g.discarded.is_none()).collect();
        v.sort_by_key(|g| std::cmp::Reverse(g.expiry.unwrap_or(Timestamp(0))));
        v
    }

    /// A goal with no reward line within `range_ly` of `pos` (the goal's system's position from `visited`), not yet
    /// announced this session: marks it announced and returns it. Never one that ended long ago ([`Goal::long_ended`]):
    /// the game has more likely paid it than not.
    pub fn reward_near(&mut self, pos: [f64; 3], range_ly: f64, now: Timestamp, where_is: impl Fn(&str) -> Option<[f64; 3]>) -> Option<(u64, f64)> {
        let found = self.waiting(now).into_iter().filter(|g| !g.long_ended(now) && !self.announced.contains(&g.id)).find_map(|g| {
            let d = distance(pos, where_is(&g.system)?);
            (d <= range_ly).then_some((g.id, d))
        });
        if let Some((id, _)) = found {
            self.announced.insert(id);
        }
        found
    }
}

/// What a goal asks for, held aboard: tonnes of its commodity, or credits of its vouchers or data.
pub fn aboard(asks: &Asks, cargo: impl Fn(&str) -> i64, vouchers: &Vouchers, exploration: i64) -> i64 {
    match asks {
        Asks::Commodity { symbol, .. } => cargo(symbol),
        Asks::Bounties => vouchers.bounty_total(),
        Asks::CombatBonds => vouchers.bond_total(),
        Asks::ExplorationData => exploration,
    }
}

