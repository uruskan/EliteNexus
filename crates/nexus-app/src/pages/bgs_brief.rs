//! What BGS & Powerplay › Faction says about a followed faction: the reading of a [`FactionOverview`] that the page
//! draws. No UI here.
//!
//! The rules are Elite Nexus's own and deliberately few. A faction "pushes" when it rose [`MOVE`] points or more in
//! two or more systems shared with the followed faction over the same period (one system is enough for a rival the
//! commander follows). A change is only ever read where both ends of the period were reported: everything else counts
//! as unknown, never as "no change".

use nexus_galaxy::ConflictStatus;
use nexus_galaxy::faction::{FactionConflict, FactionOverview, FactionSystem};
use std::collections::BTreeMap;

/// A lead (or a deficit) within this many points is close.
pub const CLOSE: f64 = 5.0;
/// A rise or fall of this many points over the period is worth a line.
pub const MOVE: f64 = 3.0;
/// Rules of thumb, not the game's published figures: a faction this low is near the retreat line (about 2.5%), and
/// from about this high an expansion may be pending.
pub const LOW: f64 = 5.0;
pub const RETREAT: f64 = 2.5;
pub const EXPANSION: f64 = 75.0;

/// The followed faction in one system.
#[derive(Debug, Clone)]
pub struct Row<'a> {
    pub sys: &'a FactionSystem,
    /// Its influence, percent.
    pub mine: f64,
    /// Its influence minus the strongest other's.
    pub lead: f64,
    /// Its change over the period; `None` when either end wasn't reported.
    pub change: Option<f64>,
    pub other: &'a str,
    pub other_influence: f64,
    pub other_change: Option<f64>,
    /// Its active or pending conflict here.
    pub conflict: Option<&'a FactionConflict>,
    /// Whether a report arrived since the last tick.
    pub reported: bool,
}

impl Row<'_> {
    pub fn at_war(&self) -> bool {
        self.conflict.is_some_and(|c| c.status == ConflictStatus::Active)
    }
}

/// One system of a push: the faction pushing there.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PushAt {
    pub row: usize,
    pub influence: f64,
    pub gain: f64,
}

/// A faction that rose in several shared systems at once.
#[derive(Debug, Clone)]
pub struct Push<'a> {
    pub faction: &'a str,
    /// Systems it shares with the followed faction.
    pub shared: usize,
    /// Where it rose, the biggest rise first.
    pub at: Vec<PushAt>,
}

/// What the briefing's chart draws upwards.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Up {
    /// The followed faction's change over the period, for the systems where it is known.
    Change,
    /// Its influence in each system today: what can be drawn while next to no change is known.
    Influence,
}

/// What the chart can draw upwards when `known` of `systems` have a change: the change once one system in ten has
/// one, the influence until then (the first days after following a faction, or a period no report reaches across). A
/// change axis over a few known systems would be an empty plot above a pile of unknown ones.
pub fn up(known: usize, systems: usize) -> Up {
    if known * 10 < systems.max(1) { Up::Influence } else { Up::Change }
}

/// A place to go, and why.
#[derive(Debug, Clone, PartialEq)]
pub struct Stop {
    pub row: usize,
    pub why: String,
}

/// The reading of one overview over one period.
#[derive(Debug, Clone)]
pub struct Brief<'a> {
    pub faction: &'a str,
    /// The period, in ticks (1 = since the last tick).
    pub ticks: usize,
    /// Whether any system has two kept tick days: without that nothing can be said to have changed (day one).
    pub has_history: bool,
    /// The most tick days kept for the followed faction in any one system, of the days the overview reads.
    pub kept_days: usize,
    /// Tick days since its first kept history, today included (0: none kept), however many the overview reads.
    pub history_days: usize,
    /// Every system, nearest first (the overview's order).
    pub rows: Vec<Row<'a>>,
    /// Rows with an active or pending conflict, active first, then nearest.
    pub conflicts: Vec<usize>,
    pub pushes: Vec<Push<'a>>,
    /// Fell or rose [`MOVE`] or more outside any push, the biggest move first.
    pub fell: Vec<usize>,
    pub rose: Vec<usize>,
    /// Leads within [`CLOSE`] with no conflict, the thinnest first.
    pub close: Vec<usize>,
    /// At or under [`LOW`], the lowest first; at or over [`EXPANSION`], the highest first.
    pub low: Vec<usize>,
    pub high: Vec<usize>,
    pub led: usize,
    /// Systems with a report at both ends of the period, and those of them that moved less than a point.
    pub known: usize,
    pub quiet: usize,
    /// Systems reported since the last tick.
    pub reported: usize,
    pub go_first: Vec<Stop>,
}

impl<'a> Brief<'a> {
    pub fn new(o: &'a FactionOverview, ticks: usize, rivals: &[String]) -> Brief<'a> {
        let ticks = ticks.max(1);
        let me = o.faction.as_str();
        let mut rows = Vec::with_capacity(o.systems.len());
        for sys in &o.systems {
            let Some(mine) = sys.mine(me) else { continue };
            let other = sys.strongest_other(me);
            rows.push(Row {
                sys,
                mine: mine.influence,
                lead: mine.influence - other.map_or(0.0, |f| f.influence),
                change: mine.change(ticks),
                other: other.map_or("", |f| f.name.as_str()),
                other_influence: other.map_or(0.0, |f| f.influence),
                other_change: other.and_then(|f| f.change(ticks)),
                conflict: sys.conflicts.iter().find(|c| c.status == ConflictStatus::Active).or_else(|| sys.conflicts.iter().find(|c| c.status == ConflictStatus::Pending)),
                reported: sys.reported_today(me),
            });
        }
        // Two kept days for one faction in one system: the least a change needs. One older day per system (what
        // following a faction stores at first: each system's last report, at its own day) isn't history yet.
        let has_history = rows.iter().any(|r| r.sys.factions.iter().any(|f| f.history.iter().flatten().count() >= 2));
        let kept_days = rows.iter().filter_map(|r| r.sys.mine(me)).map(|f| f.history.iter().flatten().count()).max().unwrap_or(0);

        // Who rose where, and how many systems each shares with the followed faction.
        let mut shared: BTreeMap<&str, usize> = BTreeMap::new();
        let mut rises: BTreeMap<&str, Vec<PushAt>> = BTreeMap::new();
        for (i, r) in rows.iter().enumerate() {
            for f in r.sys.factions.iter().filter(|f| !f.name.eq_ignore_ascii_case(me)) {
                *shared.entry(f.name.as_str()).or_default() += 1;
                if let Some(gain) = f.change(ticks).filter(|g| *g >= MOVE) {
                    rises.entry(f.name.as_str()).or_default().push(PushAt { row: i, influence: f.influence, gain });
                }
            }
        }
        let followed = |name: &str| rivals.iter().any(|r| r.eq_ignore_ascii_case(name));
        let mut pushes: Vec<Push> = rises
            .into_iter()
            .filter(|(name, at)| at.len() >= 2 || followed(name))
            .map(|(faction, mut at)| {
                at.sort_by(|a, b| b.gain.total_cmp(&a.gain));
                Push { faction, shared: shared.get(faction).copied().unwrap_or(at.len()), at }
            })
            .collect();
        pushes.sort_by(|a, b| b.at.len().cmp(&a.at.len()).then(a.faction.cmp(b.faction)));
        let pushed: Vec<usize> = pushes.iter().flat_map(|p| p.at.iter().map(|a| a.row)).collect();

        let order = |mut v: Vec<usize>, key: &dyn Fn(&Row) -> f64| {
            v.sort_by(|a, b| key(&rows[*a]).total_cmp(&key(&rows[*b])));
            v
        };
        let pick = |keep: &dyn Fn(usize, &Row) -> bool| -> Vec<usize> { rows.iter().enumerate().filter(|(i, r)| keep(*i, r)).map(|(i, _)| i).collect() };
        let mut conflicts = pick(&|_, r| r.conflict.is_some());
        conflicts.sort_by(|a, b| rows[*b].at_war().cmp(&rows[*a].at_war()).then(rows[*a].sys.distance_ly.total_cmp(&rows[*b].sys.distance_ly)));
        let fell = order(pick(&|i, r| !pushed.contains(&i) && r.conflict.is_none() && r.change.is_some_and(|c| c <= -MOVE)), &|r| r.change.unwrap_or(0.0));
        let rose = order(pick(&|_, r| r.change.is_some_and(|c| c >= MOVE)), &|r| -r.change.unwrap_or(0.0));
        let close = order(pick(&|_, r| r.conflict.is_none() && r.lead.abs() < CLOSE), &|r| r.lead.abs());
        let low = order(pick(&|_, r| r.conflict.is_none() && r.mine <= LOW), &|r| r.mine);
        let high = order(pick(&|_, r| r.mine >= EXPANSION), &|r| -r.mine);
        let known = rows.iter().filter(|r| r.change.is_some()).count();
        let quiet = rows.iter().filter(|r| r.change.is_some_and(|c| c.abs() < 1.0)).count();

        let mut brief = Brief {
            faction: me,
            ticks,
            has_history,
            kept_days,
            history_days: o.history_since.map_or(0, |since| usize::try_from(o.today - since + 1).unwrap_or(0)),
            led: rows.iter().filter(|r| r.lead > 0.0).count(),
            reported: rows.iter().filter(|r| r.reported).count(),
            rows,
            conflicts,
            pushes,
            fell,
            rose,
            close,
            low,
            high,
            known,
            quiet,
            go_first: Vec::new(),
        };
        brief.go_first = brief.stops();
        brief
    }

    /// Where to go, in this order: the fights (nearest first), then the thin leads someone is closing on, then the
    /// biggest falls. Four at most: a list longer than a session's flying is no help.
    fn stops(&self) -> Vec<Stop> {
        let mut out: Vec<Stop> = Vec::new();
        for &i in &self.conflicts {
            let r = &self.rows[i];
            let Some(c) = r.conflict else { continue };
            let what = kind_word(c);
            let why = match (c.status, c.won) {
                // A score from before the last tick is said as what it is: a day may have been decided since.
                (ConflictStatus::Active, Some((a, b))) if !r.reported => format!("{what} against {}, {a}\u{2013}{b} when last reported, before the last tick.", c.opponent),
                (ConflictStatus::Active, Some((a, b))) => format!("{what} against {}, {a}\u{2013}{b}. Only {} counts until it ends.", c.opponent, if what == "Election" { "non-combat work" } else { "fighting" }),
                (ConflictStatus::Active, None) => format!("{what} against {}.", c.opponent),
                _ => format!("{what} against {} is declared and starts with a coming tick.", c.opponent),
            };
            out.push(Stop { row: i, why });
        }
        let mut closing: Vec<usize> = self.close.iter().copied().filter(|i| self.rows[*i].lead > 0.0 && (self.rows[*i].other_change.is_some_and(|c| c > 0.5) || self.rows[*i].change.is_some_and(|c| c < -0.5))).collect();
        closing.sort_by(|a, b| self.rows[*a].lead.total_cmp(&self.rows[*b].lead));
        for i in closing {
            let r = &self.rows[i];
            out.push(Stop { row: i, why: format!("{} is {:.1} behind you and closing. A conflict starts when the two meet.", r.other, r.lead) });
        }
        if !self.has_history {
            for &i in self.close.iter().filter(|i| self.rows[**i].lead > 0.0).take(2) {
                let r = &self.rows[i];
                out.push(Stop { row: i, why: format!("Your thinnest lead: {:.1} ahead of {}.", r.lead, r.other) });
            }
        }
        for &i in self.fell.iter().take(2) {
            let r = &self.rows[i];
            out.push(Stop { row: i, why: format!("You fell {:.1} with nobody rising to match.", r.change.unwrap_or(0.0).abs()) });
        }
        let mut seen = Vec::new();
        out.retain(|s| !seen.contains(&s.row) && { seen.push(s.row); true });
        out.truncate(4);
        out
    }

    /// What the chart draws upwards for this period (see [`up`]).
    pub fn up(&self) -> Up {
        up(self.known, self.rows.len())
    }

    /// Why the chart draws influence and not change ([`Up::Influence`]), in a sentence.
    pub fn no_change_words(&self) -> String {
        let n = self.rows.len();
        if !self.has_history {
            "Change can\u{2019}t be drawn yet: nothing was kept before today, so it fills in after the next tick. Until then, up is your influence in each system.".into()
        } else if self.known == 0 {
            format!("Change can\u{2019}t be drawn for this period yet: none of the {} has a report at both ends of it. It fills in tick by tick; until then, up is your influence in each system.", count(n, "system"))
        } else {
            format!("Change can\u{2019}t be drawn for this period yet: only {} of the {} {} a report at both ends of it (the table lists {}). Until more do, up is your influence in each system.", self.known, count(n, "system"), if self.known == 1 { "has" } else { "have" }, if self.known == 1 { "it" } else { "them" })
        }
    }

    /// How much history is kept, in words: "up to 12 tick days for one system so far", or once it has been kept longer
    /// than the days the overview reads, for how long (the count of those days alone would stop at their number).
    pub fn kept_words(&self) -> String {
        let read = self.rows.iter().filter_map(|r| r.sys.mine(self.faction)).map(|f| f.history.len()).max().unwrap_or(0);
        if read > 0 && self.kept_days >= read && self.history_days > read {
            format!("{} for this faction so far, of which this page reads the last {read}", count(self.history_days, "tick day"))
        } else {
            format!("up to {} for one system so far", count(self.kept_days, "tick day"))
        }
    }

    /// The period in words: "One tick", "Two ticks", "7 ticks".
    pub fn span(&self) -> String {
        match self.ticks {
            1 => "One tick".into(),
            2 => "Two ticks".into(),
            n => format!("{n} ticks"),
        }
    }

    /// The page's headline: the most that can be said in one sentence.
    pub fn headline(&self, since_look: bool) -> String {
        let n = self.rows.len();
        if n == 0 {
            return format!("{} isn\u{2019}t in any system this PC knows yet.", self.faction);
        }
        let wars = self.conflicts.iter().filter(|i| self.rows[**i].at_war()).count();
        if !self.has_history {
            let mut s = format!("{} today: you lead {} of {}", self.faction, self.led, count(n, "system"));
            if wars > 0 {
                s += &format!(", {} running", if wars == 1 { "one conflict is".to_string() } else { format!("{wars} conflicts are") });
            }
            let thin = self.close.iter().filter(|i| self.rows[**i].lead > 0.0).count();
            if thin > 0 {
                s += &format!(", and {} within five points", if thin == 1 { "one lead is".to_string() } else { format!("{thin} of your leads are") });
            }
            return s + ".";
        }
        let mut parts: Vec<String> = Vec::new();
        if let Some(p) = self.pushes.first() {
            parts.push(if p.at.len() == 1 { format!("{} rose {:.1} in {}", p.faction, p.at[0].gain, self.rows[p.at[0].row].sys.name) } else { format!("{} gained on you in {} at once", p.faction, count(p.at.len(), "system")) });
        }
        // The nearest conflict reported since the tick; one known only from an older report is said as that.
        let wars = || self.conflicts.iter().map(|i| &self.rows[*i]).filter(|r| r.at_war());
        if let Some(r) = wars().find(|r| r.reported).or_else(|| wars().next()) {
            let c = r.conflict.expect("a row in conflicts has one");
            parts.push(match c.won {
                _ if !r.reported => format!("a {} ran in {} at its last report", kind_word(c).to_lowercase(), r.sys.name),
                Some((a, b)) if a > b => format!("you lead the {} in {} {a}\u{2013}{b}", kind_word(c).to_lowercase(), r.sys.name),
                Some((a, b)) if a < b => format!("you trail in the {} in {} {a}\u{2013}{b}", kind_word(c).to_lowercase(), r.sys.name),
                Some((a, b)) => format!("the {} in {} is level at {a}\u{2013}{b}", kind_word(c).to_lowercase(), r.sys.name),
                None => format!("a {} runs in {}", kind_word(c).to_lowercase(), r.sys.name),
            });
        }
        if !self.fell.is_empty() {
            parts.push(format!("you fell {MOVE:.0} points or more in {}", count(self.fell.len(), "system")));
        } else if !self.rose.is_empty() && parts.len() < 2 {
            parts.push(format!("you rose {MOVE:.0} points or more in {}", count(self.rose.len(), "system")));
        }
        let lead = if since_look { format!("{} since you looked", self.span()) } else { format!("Over {}", self.span().to_lowercase()) };
        let body = match parts.len() {
            0 => format!("nothing moved {MOVE:.0} points or more"),
            1 => parts.remove(0),
            2 => format!("{}, and {}", parts[0], parts[1]),
            _ => format!("{}, {}, and {}", parts[0], parts[1], parts[2]),
        };
        format!("{lead}: {body}.")
    }

    /// Under the headline: how much stood still, and how much can't be known. Empty before any history is kept.
    pub fn still(&self) -> String {
        if !self.has_history || self.rows.is_empty() {
            return String::new();
        }
        let unknown = self.rows.len() - self.known;
        if self.known == 0 {
            return "No system has a report both before and after this period yet, so no change is known: unknown, not unchanged. Today\u{2019}s standing is what the page shows.".into();
        }
        let mut s = format!("Of the {} with a report before and after, {} didn\u{2019}t move a point.", count(self.known, "system"), self.quiet);
        if unknown > 0 {
            s += &format!(" For {} there is no report at one end: unknown, not unchanged.", count(unknown, "system"));
        }
        s
    }

    /// The briefing as plain text to paste for a squadron: what to do first, then why.
    pub fn orders(&self) -> String {
        let mut s = format!("{}: {} systems, leads {}.\n", self.faction, self.rows.len(), self.led);
        if !self.go_first.is_empty() {
            s += "\nGo first:\n";
            for (n, stop) in self.go_first.iter().enumerate() {
                s += &format!("{}. {}: {}\n", n + 1, self.rows[stop.row].sys.name, stop.why);
            }
        }
        for p in &self.pushes {
            s += &format!("\n{} rose in {} of the {} systems we share:\n", p.faction, p.at.len(), p.shared);
            for a in &p.at {
                let r = &self.rows[a.row];
                s += &format!("- {}: them {:.1}% (+{:.1}), us {:.1}%\n", r.sys.name, a.influence, a.gain, r.mine);
            }
        }
        if !self.fell.is_empty() {
            s += "\nWe fell, with nobody rising to match:\n";
            for &i in &self.fell {
                s += &format!("- {}: {:.1}% ({:+.1})\n", self.rows[i].sys.name, self.rows[i].mine, self.rows[i].change.unwrap_or(0.0));
            }
        }
        s += &format!("\n{} of {} systems reported since the tick; a system without a report shows its last known figures.\n", self.reported, self.rows.len());
        s
    }
}

/// "War", "Civil war" or "Election".
pub fn kind_word(c: &FactionConflict) -> &'static str {
    match c.kind {
        nexus_galaxy::ConflictKind::War => "War",
        nexus_galaxy::ConflictKind::CivilWar => "Civil war",
        nexus_galaxy::ConflictKind::Election => "Election",
    }
}

/// "1 system", "5 systems".
pub fn count(n: usize, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pages::bgs_sample::{Kind, sample};

    #[test]
    fn one_faction_rising_in_several_systems_is_one_push() {
        let (o, _) = sample(Kind::Big);
        let b = Brief::new(&o, 1, &[]);
        assert_eq!(b.rows.len(), 316);
        let p = b.pushes.first().expect("a push");
        assert_eq!(p.faction, "Caballeros de Sion");
        assert_eq!(p.at.len(), 5, "five systems, one line");
        assert!(p.at.windows(2).all(|w| w[0].gain >= w[1].gain), "the biggest rise first");
        assert!(p.shared >= p.at.len());
        // The systems of a push aren't also listed as plain falls.
        assert!(b.fell.iter().all(|i| p.at.iter().all(|a| a.row != *i)));
        assert!(b.headline(true).starts_with("One tick since you looked: Caballeros de Sion gained on you in 5 systems at once"), "{}", b.headline(true));
    }

    #[test]
    fn a_followed_rival_needs_only_one_system() {
        let (o, _) = sample(Kind::Big);
        assert!(Brief::new(&o, 1, &[]).pushes.iter().all(|p| p.faction != "CROSS Corp"));
        assert!(Brief::new(&o, 1, &["cross corp".into()]).pushes.iter().any(|p| p.faction == "CROSS Corp" && p.at.len() == 1));
    }

    #[test]
    fn unknown_is_not_quiet() {
        let (o, _) = sample(Kind::Big);
        let b = Brief::new(&o, 1, &[]);
        assert!(b.known < b.rows.len(), "some systems have no report at one end");
        assert!(b.quiet <= b.known);
        assert_eq!(b.reported, b.rows.iter().filter(|r| r.reported).count());
    }

    /// The chart draws change only once it has systems to draw it for: none, or fewer than one in ten, gives influence.
    #[test]
    fn next_to_no_known_change_draws_influence() {
        assert_eq!(up(0, 178), Up::Influence);
        assert_eq!(up(17, 178), Up::Influence, "fewer than one in ten");
        assert_eq!(up(18, 178), Up::Change);
        assert_eq!(up(178, 178), Up::Change);
        assert_eq!(up(0, 3), Up::Influence);
        assert_eq!(up(1, 3), Up::Change);
        assert_eq!(up(0, 0), Up::Influence, "nothing to draw is never a change");
        // The day a faction is followed, and a first real run (history kept, no report across one tick): influence,
        // each with its own honest reason. A month of history: change.
        let (o, _) = sample(Kind::DayOne);
        let b = Brief::new(&o, 1, &[]);
        assert_eq!(b.up(), Up::Influence);
        assert!(b.no_change_words().contains("nothing was kept before today"), "{}", b.no_change_words());
        let (o, _) = sample(Kind::Crowd);
        let b = Brief::new(&o, 1, &[]);
        assert!(b.has_history && b.known == 0);
        assert_eq!(b.up(), Up::Influence);
        assert!(b.no_change_words().contains("none of the 178 systems has a report at both ends"), "{}", b.no_change_words());
        assert!(b.still().starts_with("No system has a report both before and after"), "{}", b.still());
        assert_eq!(b.conflicts.len(), 8);
        let week = Brief::new(&o, 7, &[]);
        assert!(week.known > 0);
        let (o, _) = sample(Kind::Big);
        assert_eq!(Brief::new(&o, 1, &[]).up(), Up::Change);
    }

    #[test]
    fn day_one_states_the_standing_and_claims_no_change() {
        let (o, _) = sample(Kind::DayOne);
        let b = Brief::new(&o, 1, &[]);
        assert!(!b.has_history);
        assert!(b.pushes.is_empty() && b.fell.is_empty() && b.rose.is_empty());
        assert!(b.headline(true).starts_with("CHIMERA today: you lead "), "{}", b.headline(true));
        assert!(!b.go_first.is_empty(), "the wars and the thinnest leads still need you");
    }

    #[test]
    fn one_kept_day_per_system_is_still_day_one() {
        // What following a faction stores at first: each system's last report, at the day it was made.
        let (mut o, _) = sample(Kind::Big);
        for (n, sys) in o.systems.iter_mut().enumerate() {
            for f in &mut sys.factions {
                let v = f.influence;
                f.history.iter_mut().for_each(|h| *h = None);
                f.history[n % 20] = Some(v);
            }
        }
        let b = Brief::new(&o, 1, &[]);
        assert!(!b.has_history, "an older report alone isn't a change");
        assert_eq!(b.kept_days, 1);
        assert_eq!(b.known, 0);
        assert!(b.headline(true).starts_with("CHIMERA today: you lead "), "{}", b.headline(true));
        assert!(b.still().is_empty());
    }

    /// Kept longer than the days the overview reads, the history says for how long, not just the days read.
    #[test]
    fn history_past_the_days_read_says_how_long() {
        let (mut o, _) = sample(Kind::Big);
        for sys in &mut o.systems {
            for f in &mut sys.factions {
                let v = f.influence;
                f.history.iter_mut().for_each(|h| *h = Some(v));
            }
        }
        let read = o.systems[0].factions[0].history.len();
        o.history_since = Some(o.today - 99);
        let b = Brief::new(&o, 1, &[]);
        assert_eq!((b.kept_days, b.history_days), (read, 100));
        assert!(b.kept_words().starts_with("100 tick days for this faction so far"), "{}", b.kept_words());
        // Within the days read, the most kept for one system, as before.
        o.history_since = Some(o.today - 3);
        assert!(Brief::new(&o, 1, &[]).kept_words().starts_with("up to "));
    }

    #[test]
    fn wars_come_first_in_where_to_go() {
        let (o, _) = sample(Kind::Big);
        let b = Brief::new(&o, 1, &[]);
        assert!(b.rows[b.go_first[0].row].at_war());
        assert!(b.go_first.len() <= 4);
        let orders = b.orders();
        assert!(orders.contains("Go first:") && orders.contains("Caballeros de Sion rose in 5 of the"), "{orders}");
    }

    #[test]
    fn a_small_faction_reads_too() {
        let (o, _) = sample(Kind::Small);
        let b = Brief::new(&o, 1, &[]);
        assert_eq!(b.rows.len(), 3);
        assert!(b.headline(true).contains("since you looked"));
    }
}
