//! One minor faction across every system it is in (BGS & Powerplay › Faction): where it stands in each, who else is
//! there, its conflicts, and what each kept tick said.
//!
//! The standing comes from the latest report of each system (`system_factions`, `system_conflicts`). The past comes
//! from `faction_history`, which the writer fills from the day a faction is followed ([`crate::GalaxyDb::follow_factions`]):
//! one row per system, faction and tick day, the last report of that day. A day with no report has no row, and
//! everything here keeps that apart from "no change": [`FactionSystem::change`] is `None` when either end is missing.

use crate::model::{ConflictKind, ConflictStatus};

/// The tick day a moment falls in: whole days since the Unix epoch, counted from the commander's tick hour (UTC).
pub fn tick_day(unix: i64, tick_hour_utc: u32) -> i64 {
    (unix - i64::from(tick_hour_utc.min(23)) * 3600).div_euclid(86_400)
}

/// A faction found by name, for the picker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FactionHit {
    pub name: String,
    /// Systems this database knows it in.
    pub systems: usize,
    /// Of those, the systems it controls.
    pub leads: usize,
}

/// What to load for [`crate::GalaxyDb::faction_overview`].
#[derive(Debug, Clone, PartialEq)]
pub struct FactionQuery {
    pub faction: String,
    /// Where distances are measured from (the ship); `None` leaves them at 0.
    pub origin: Option<[f64; 3]>,
    /// Today's tick day ([`tick_day`] of now).
    pub today: i64,
    /// How many tick days of history to load, today included (30).
    pub days: usize,
}

/// A followed faction in every system it is in.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FactionOverview {
    pub faction: String,
    pub today: i64,
    /// Nearest first.
    pub systems: Vec<FactionSystem>,
    /// The first tick day with any kept history for this faction; `None` before the first is kept.
    pub history_since: Option<i64>,
}

/// One system the faction is in.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FactionSystem {
    pub id64: u64,
    pub name: String,
    pub pos: Option<[f64; 3]>,
    pub distance_ly: f64,
    pub population: Option<u64>,
    /// Unix seconds of the system's latest faction report.
    pub updated_unix: i64,
    /// Whether that report came from the commander's own journal (otherwise EDDN or a dump).
    pub own_report: bool,
    /// Every minor faction present, strongest first; influence in percent (0 to 100).
    pub factions: Vec<FactionStanding>,
    /// The followed faction's conflicts here, active or pending.
    pub conflicts: Vec<FactionConflict>,
}

/// One faction in one system.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FactionStanding {
    pub name: String,
    /// Percent, from the latest report.
    pub influence: f64,
    pub active_states: Vec<String>,
    pub pending_states: Vec<String>,
    /// Percent at each of the last `days` tick days: index 0 is today, 1 yesterday; `None` where no report was kept.
    pub history: Vec<Option<f64>>,
}

/// A conflict the followed faction is in. `mine` is always the followed faction's side.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FactionConflict {
    pub kind: ConflictKind,
    pub status: ConflictStatus,
    pub opponent: String,
    /// Days won, when the game's own list was reported; `None` when only the states are known.
    pub won: Option<(u32, u32)>,
    /// What the followed faction stands to lose, and what its opponent does.
    pub my_stake: Option<String>,
    pub their_stake: Option<String>,
    /// (mine, theirs) days won as kept at each of the last tick days, index 0 today: the order the days went.
    pub won_history: Vec<Option<(u32, u32)>>,
}

impl FactionStanding {
    /// The change over `ticks` tick days, in points: the newest kept value within the period against the value kept
    /// `ticks` days ago (or the nearest older one, up to three days further back). `None` when either end is missing.
    pub fn change(&self, ticks: usize) -> Option<f64> {
        let newest = self.history.iter().take(ticks).position(Option::is_some)?;
        let then = self.history.iter().skip(ticks).take(4).find_map(|v| *v)?;
        Some(self.history[newest]? - then)
    }
}

impl FactionSystem {
    /// The followed faction's standing here.
    pub fn mine<'a>(&'a self, faction: &str) -> Option<&'a FactionStanding> {
        self.factions.iter().find(|f| f.name.eq_ignore_ascii_case(faction))
    }

    /// The strongest other faction.
    pub fn strongest_other<'a>(&'a self, faction: &str) -> Option<&'a FactionStanding> {
        self.factions.iter().find(|f| !f.name.eq_ignore_ascii_case(faction))
    }

    /// The followed faction's influence minus the strongest other's, in points: positive when it leads.
    pub fn lead(&self, faction: &str) -> Option<f64> {
        let mine = self.mine(faction)?.influence;
        Some(mine - self.strongest_other(faction).map_or(0.0, |f| f.influence))
    }

    /// Whether a report arrived on tick day `today` (index 0 of the history).
    pub fn reported_today(&self, faction: &str) -> bool {
        self.mine(faction).is_some_and(|f| f.history.first().is_some_and(Option::is_some))
    }

    /// An active war, civil war or election of the followed faction here.
    pub fn active_conflict(&self) -> Option<&FactionConflict> {
        self.conflicts.iter().find(|c| c.status == ConflictStatus::Active)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn standing(history: &[Option<f64>]) -> FactionStanding {
        FactionStanding { name: "A".into(), influence: history.iter().flatten().next().copied().unwrap_or(0.0), history: history.to_vec(), ..Default::default() }
    }

    #[test]
    fn a_tick_day_starts_at_the_tick_hour() {
        let noon = 12 * 3600;
        assert_eq!(tick_day(noon, 13), -1, "before the first tick hour is the day before");
        assert_eq!(tick_day(13 * 3600, 13), 0);
        assert_eq!(tick_day(86_400 + 13 * 3600 - 1, 13), 0);
        assert_eq!(tick_day(86_400 + 13 * 3600, 13), 1);
    }

    #[test]
    fn a_missing_end_is_unknown_not_zero() {
        // Reported today and yesterday: a change over one tick.
        assert_eq!(standing(&[Some(31.0), Some(35.0)]).change(1), Some(-4.0));
        // Nothing today: the change since the last tick isn't known.
        assert_eq!(standing(&[None, Some(35.0)]).change(1), None);
        // Nothing kept yesterday, but the day before: the nearest older value stands in.
        assert_eq!(standing(&[Some(31.0), None, Some(33.0)]).change(1), Some(-2.0));
        // Over seven ticks: the newest within the week against the value seven ticks back.
        let week = standing(&[None, Some(30.0), None, None, None, None, None, Some(25.0)]);
        assert_eq!(week.change(7), Some(5.0));
        // No history at all (day one).
        assert_eq!(standing(&[Some(31.0)]).change(1), None);
    }

    #[test]
    fn the_lead_is_against_the_strongest_other() {
        let sys = FactionSystem { factions: vec![standing(&[Some(40.0)]), FactionStanding { name: "B".into(), influence: 31.5, ..Default::default() }], ..Default::default() };
        assert_eq!(sys.lead("a"), Some(8.5));
        assert_eq!(sys.lead("B"), Some(-8.5));
        assert_eq!(sys.lead("C"), None);
    }
}
