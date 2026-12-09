//! Sample factions for the Faction tab's screenshot runs (`--tab faction`, `faction-day1`, ...) and its tests: one in
//! 316 systems, one in 178 as a commander's first real days showed it, and one in 3. System names as commanders' own screens show them; every figure is made up, and the same
//! on every run.

use nexus_galaxy::faction::{FactionConflict, FactionOverview, FactionStanding, FactionSystem};
use nexus_galaxy::{ConflictKind, ConflictStatus};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// 316 systems, 30 ticks kept.
    Big,
    /// The same on the day the faction was followed: nothing kept before today.
    DayOne,
    /// Three systems.
    Small,
    /// 178 systems a day or two after the faction was followed, as a tester's first real run showed it: each system
    /// has its last report from before (at that report's own day, a week or more back) and, where someone has been
    /// since the tick, today's. So history exists, but no system has a report at both ends of one tick. Eight
    /// conflicts stand within a few points of lead of each other, one of them in a report three days old.
    Crowd,
}

/// [`Kind::Crowd`]'s conflicts: the system, the followed faction's influence there, the opponent, the days won, hours
/// since the report, and whether it is an election and whether it has begun.
type CrowdWar = (&'static str, f64, &'static str, (u32, u32), f64, bool, bool);
const CROWD_WARS: [CrowdWar; 8] = [
    ("Novana", 10.7, "Revolutionary Novana Free", (0, 0), 0.2, false, true),
    ("Shivis", 14.8, "Uley Corporation", (2, 1), 3.0, false, true),
    ("HIP 23913", 8.2, "Claws of the West", (1, 0), 5.0, false, true),
    ("Taka", 9.8, "Purple Cosmos Corp", (3, 0), 80.0, false, true),
    ("Hima", 6.9, "Hima Alliance", (2, 0), 30.0, false, true),
    ("Negi", 12.4, "Negi Family", (0, 1), 4.0, false, true),
    ("Bella", 16.0, "Bella Dominion", (1, 1), 2.0, true, true),
    ("Agrippa", 18.5, "Agrippa Defence Force", (0, 0), 50.0, false, false),
];

pub const DAYS: usize = 30;
/// The sample's "today" (a tick day) and its clock: six hours after a tick at 13:00 UTC.
pub const TODAY: i64 = 20_795;
pub const NOW: i64 = TODAY * 86_400 + 19 * 3600;

struct Rng(u32);
impl Rng {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x6D2B_79F5);
        let mut t = self.0;
        t = (t ^ (t >> 15)).wrapping_mul(t | 1);
        t ^= t.wrapping_add((t ^ (t >> 7)).wrapping_mul(t | 61));
        f64::from(t ^ (t >> 14)) / 4_294_967_296.0
    }
}

fn r1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

const SUFFIX: [&str; 12] = ["Gold Partners", "Purple Dynamic", "Jet Brothers", "Labour Union", "Silver Universal", "Citizens Forum", "Crimson Ring", "Blue Major Corp", "Free Miners", "Systems Group", "Vision Holdings", "Coalition"];
const RIVALS: [&str; 5] = ["Caballeros de Sion", "CROSS Corp", "Claws of the West", "Uley Corporation", "Order of Enblackenment"];
const KNOWN: [&str; 30] = [
    "Selgeth", "HIP 54598", "Col 285 Sector VE-Y c1-12", "Col 285 Sector EM-S b5-2", "Col 285 Sector YZ-X c1-6", "Lyncis Sector MN-T b3-3", "Col 285 Sector XZ-X c1-3", "Lyncis Sector IR-W c1-20", "HIP 25880",
    "Mel 111 Sector DG-X b1-0", "HIP 54190", "Lyncis Sector FW-W c1-6", "Lyncis Sector CL-Y d70", "Lyncis Sector WJ-R b4-0", "Lyncis Sector HH-V b2-4", "2 Camelopardalis", "HIP 21229", "Col 285 Sector JJ-M b9-0",
    "Lyncis Sector ZU-P b5-4", "Lyncis Sector TT-R b4-4", "Baroju", "Lyncis Sector JM-W d1-143", "Lu Pardan", "Pongkala", "Amy-Charlotte", "BD+54 886", "Oisi", "Guanatamas", "Baliscii", "Lyncis Sector FG-Y d90",
];

/// A scripted system: name, ly from the ship, my influence, my change at the last tick, the strongest other, its
/// influence and change, hours since its report, whether that was the commander's own.
type Script = (&'static str, f64, f64, f64, &'static str, f64, f64, f64, bool);
const SCRIPT: [Script; 15] = [
    ("Novana", 0.0, 22.1, -4.6, "CROSS Corp", 36.3, 8.7, 0.2, true),
    ("Shivis", 27.0, 14.8, 0.0, "Shivis Gold Major Organisation", 38.2, -3.6, 3.0, false),
    ("HIP 23913", 45.5, 8.2, 0.0, "HIP 23913 Purple Dynamic", 41.0, 0.3, 5.0, false),
    ("Lyncis Sector KM-W c1-10", 18.4, 31.0, -4.1, "Caballeros de Sion", 30.2, 6.5, 2.0, false),
    ("Allowini", 37.8, 41.0, -3.0, "Caballeros de Sion", 25.5, 5.2, 4.0, false),
    ("Lyncis Sector IR-W c1-15", 27.6, 38.4, -2.6, "Caballeros de Sion", 27.3, 4.1, 3.0, false),
    ("Lalande 9428", 22.9, 52.3, -1.4, "Caballeros de Sion", 18.8, 3.6, 5.0, false),
    ("BD+47 1285", 33.0, 44.6, -2.1, "Caballeros de Sion", 21.9, 3.3, 1.0, false),
    ("Lyncis Sector JR-W c1-12", 51.2, 57.4, -0.4, "Claws of the West", 19.6, 2.2, 4.0, false),
    ("Toxanda", 12.3, 47.9, 4.8, "Toxanda Jet Brothers", 22.4, -2.9, 1.5, true),
    ("Agrippa", 64.0, 61.2, -4.5, "Order of Enblackenment", 17.0, 1.4, 2.0, false),
    ("Negi", 88.5, 33.4, -5.0, "Negi Coalition", 36.9, 1.9, 4.0, false),
    ("Bella", 41.7, 55.0, -3.1, "Bella Labour Union", 20.3, 0.8, 5.0, false),
    ("Taka", 24.3, 4.3, -0.6, "Taka Silver Universal", 44.0, 0.2, 3.0, false),
    ("Hima", 35.6, 3.1, -0.4, "Hima Citizens Forum", 51.5, 0.1, 30.0, false),
];

/// Values back in time from today's: `d1` is the change at the last tick, the rest a quiet walk.
fn walk(now: f64, d1: f64, rng: &mut Rng, vol: f64) -> Vec<f64> {
    let mut a = vec![now, r1(now - d1)];
    for d in 2..DAYS {
        let mut st = (rng.next() - 0.5) * vol;
        if rng.next() < 0.06 {
            st *= 5.0;
        }
        a.push(r1((a[d - 1] - st).clamp(1.0, 96.0)));
    }
    a
}

struct Seed {
    name: String,
    dist: f64,
    me: f64,
    d1: f64,
    top: String,
    top_inf: f64,
    top_d: f64,
    age_h: f64,
    own: bool,
    scripted: bool,
    vol: f64,
}

/// Where a sample system is: `dist` light years from the ship's system, in a direction made from its index by a
/// generator of its own (so every figure of the sample stays what it was), a little flatter than a ball. Three systems
/// outside the script have no coordinates, as a system the database knows only by name: the map lists those.
fn position(kind: Kind, n: usize, dist: f64, scripted: bool) -> Option<[f64; 3]> {
    if !scripted && n % 97 == 41 {
        return None;
    }
    let home = if kind == Kind::Small { [61.2, -14.5, 33.8] } else { [-58.4, 96.3, -141.7] };
    let mut rng = Rng(0x9E37_79B9_u32.wrapping_mul(n as u32 + 1));
    let (turn, lift) = (rng.next() * std::f64::consts::TAU, (rng.next() * 2.0 - 1.0) * 0.55);
    let flat = (1.0 - lift * lift).sqrt();
    Some([home[0] + dist * flat * turn.cos(), home[1] + dist * lift, home[2] + dist * flat * turn.sin()])
}

/// The sample overview, and the name of the system the ship is in.
pub fn sample(kind: Kind) -> (FactionOverview, &'static str) {
    let (me, here, stored) = match kind {
        Kind::Big => ("CHIMERA", "Novana", DAYS),
        Kind::DayOne => ("CHIMERA", "Novana", 0),
        Kind::Small => ("Kestrel Concord", "Aldera", DAYS),
        Kind::Crowd => ("CHIMERA", "Novana", DAYS),
    };
    let total = if kind == Kind::Crowd { 178 } else { 316 };
    let mut rng = Rng(if kind == Kind::Small { 3 } else { total as u32 });
    let mut seeds: Vec<Seed> = Vec::new();
    if kind == Kind::Small {
        for (name, dist, inf, d1, top, top_inf, top_d, age_h, own) in [("Aldera", 0.0, 52.4, 1.3, "Aldera Gold Partners", 21.6, -0.4, 0.3, true), ("Brannoc", 7.9, 18.6, -0.6, "Brannoc Purple Dynamic", 33.0, 0.9, 26.0, false), ("Eskan", 11.4, 28.4, 1.4, "Eskan Gold Partners", 31.0, -1.2, 3.0, false)] {
            seeds.push(Seed { name: name.into(), dist, me: inf, d1, top: top.into(), top_inf, top_d, age_h, own, scripted: true, vol: 1.1 });
        }
    } else {
        for (name, dist, inf, d1, top, top_inf, top_d, age_h, own) in SCRIPT {
            // A crowd's conflicts stand close together: each a point or two further behind the strongest other.
            let war = CROWD_WARS.iter().position(|w| w.0 == name).filter(|_| kind == Kind::Crowd);
            let (inf, top_inf, age_h) = war.map_or((inf, top_inf, age_h), |k| (CROWD_WARS[k].1, CROWD_WARS[k].1 + 1.5 * (k + 1) as f64, CROWD_WARS[k].4));
            seeds.push(Seed { name: name.into(), dist, me: inf, d1, top: top.into(), top_inf, top_d, age_h, own, scripted: true, vol: 0.5 });
        }
        let mut names: Vec<String> = KNOWN.iter().map(|s| s.to_string()).collect();
        let pre = ["Lyncis Sector", "Col 285 Sector", "Mel 111 Sector", "Camelopardalis Sector"];
        let letters: Vec<char> = "ABCDEFGHJKLMNPQRSTUVWXYZ".chars().collect();
        let letter = |rng: &mut Rng| letters[(rng.next() * 24.0) as usize % 24];
        while names.len() < total - SCRIPT.len() {
            let r = rng.next();
            let n = if r < 0.7 {
                let p = pre[(rng.next() * 4.0) as usize % 4];
                let (a, b, c) = (letter(&mut rng), letter(&mut rng), letter(&mut rng));
                let mass = ['b', 'c', 'd'][(rng.next() * 3.0) as usize % 3];
                format!("{p} {a}{b}-{c} {mass}{}-{}", 1 + (rng.next() * 9.0) as u32, (rng.next() * 30.0) as u32)
            } else if r < 0.9 {
                format!("HIP {}", 20_000 + (rng.next() * 40_000.0) as u32)
            } else {
                format!("BD+{} {}", 40 + (rng.next() * 20.0) as u32, 500 + (rng.next() * 1500.0) as u32)
            };
            if !names.contains(&n) && SCRIPT.iter().all(|s| s.0 != n) {
                names.push(n);
            }
        }
        let high = [("Col 285 Sector VE-Y c1-12", 90.3), ("Col 285 Sector EM-S b5-2", 75.8), ("Selgeth", 68.7)];
        for (i, name) in names.into_iter().enumerate() {
            let fixed = high.iter().find(|h| h.0 == name).map(|h| h.1);
            let lead = fixed.is_some() || rng.next() < 0.68;
            let inf = fixed.unwrap_or_else(|| if lead { 44.0 + rng.next().powf(2.2) * 36.0 } else { 5.0 + rng.next() * 26.0 });
            let rest = 100.0 - inf;
            let top_inf = if lead { (inf - 2.0 - rng.next() * 8.0).min(rest * (0.35 + rng.next() * 0.4)) } else { (rest * 0.75).min(inf + 1.5 + rng.next() * 30.0) };
            let mut top = format!("{} {}", name.split(' ').next().unwrap_or(""), SUFFIX[i % SUFFIX.len()]);
            let rr = rng.next();
            if rr < 0.11 {
                top = RIVALS[((rr / 0.11) * RIVALS.len() as f64) as usize % RIVALS.len()].to_string();
            }
            let mut d1 = (rng.next() - 0.5) * 0.9;
            let top_d = (rng.next() - 0.5) * 0.9;
            if rng.next() < 0.05 {
                d1 *= 3.2;
            }
            let dist = r1(4.0 + rng.next().powf(1.6) * 290.0);
            let ar = rng.next();
            let age_h = if ar < 0.36 { 0.5 + rng.next() * 5.0 } else if ar < 0.8 { 7.0 + rng.next() * 60.0 } else { 72.0 + rng.next() * 200.0 };
            let own = rng.next() < 0.05;
            seeds.push(Seed { name, dist, me: r1(inf), d1: r1(d1), top, top_inf: r1(top_inf.max(2.0)), top_d: r1(top_d), age_h, own, scripted: false, vol: 1.5 });
        }
    }

    let mut systems: Vec<FactionSystem> = Vec::with_capacity(seeds.len());
    for (n, s) in seeds.iter().enumerate() {
        let mine = walk(s.me, s.d1, &mut rng, s.vol);
        let theirs = walk(s.top_inf, s.top_d, &mut rng, s.vol);
        // Which ticks reached this PC: the newest only when the report is younger than the tick (6 h ago).
        let seen: Vec<bool> = (0..DAYS)
            .map(|d| {
                let r = rng.next();
                if d == 0 {
                    s.age_h <= 6.0
                } else if kind == Kind::Crowd {
                    // The one older day: the report the system had when the faction was followed, 5 to 12 days back.
                    d == 5 + n % 8
                } else if d > stored {
                    false
                } else if s.scripted {
                    s.name != "Hima" && (d < 4 || r < 0.8)
                } else {
                    r < if s.dist < 60.0 { 0.62 } else { 0.4 }
                }
            })
            .collect();
        let history = |v: &[f64]| -> Vec<Option<f64>> { v.iter().zip(&seen).map(|(v, s)| s.then_some(*v)).collect() };
        let crowd = CROWD_WARS.iter().find(|w| w.0 == s.name).filter(|_| kind == Kind::Crowd);
        let war = match (kind, s.name.as_str()) {
            (Kind::Small, _) => None,
            (Kind::Crowd, _) => crowd.map(|w| (w.2, w.3, vec![w.3], "Grabe Dock", "Fisher Station")),
            (_, "Shivis") => Some(("Uley Corporation", (2, 1), vec![(2, 1), (1, 1), (1, 0)], "Grabe Dock", "Fisher Station")),
            (_, "HIP 23913") => Some(("Claws of the West", (1, 1), vec![(1, 1), (0, 1)], "Hennepin Hub", "Coye Terminal")),
            _ => None,
        };
        let (war_kind, war_status) = crowd.map_or((ConflictKind::War, ConflictStatus::Active), |w| (if w.5 { ConflictKind::Election } else { ConflictKind::War }, if w.6 { ConflictStatus::Active } else { ConflictStatus::Pending }));
        let state = if war_kind == ConflictKind::Election { "Election" } else { "War" };
        let mut factions = vec![
            FactionStanding { name: me.into(), influence: s.me, history: history(&mine), ..Default::default() },
            FactionStanding { name: s.top.clone(), influence: s.top_inf, history: history(&theirs), ..Default::default() },
        ];
        if let Some((opponent, ..)) = &war {
            let states = |f: &mut FactionStanding| if war_status == ConflictStatus::Active { f.active_states = vec![state.into()] } else { f.pending_states = vec![state.into()] };
            states(&mut factions[0]);
            let flat: Vec<f64> = vec![s.me; DAYS];
            let mut other = FactionStanding { name: (*opponent).into(), influence: s.me, history: history(&flat), ..Default::default() };
            states(&mut other);
            factions.push(other);
        }
        let taken: f64 = factions.iter().map(|f| f.influence).sum();
        let extra = 2 + (rng.next() * 3.0) as usize;
        let weights: Vec<f64> = (0..extra).map(|_| 0.3 + rng.next()).collect();
        let total: f64 = weights.iter().sum();
        let first = s.name.split(' ').next().unwrap_or("");
        for (j, w) in weights.iter().enumerate() {
            let mut name = format!("{first} {}", SUFFIX[(s.name.len() * 3 + j * 5 + n) % SUFFIX.len()]);
            if kind == Kind::Small && j == 0 {
                name = "Orrin Free Traders".into();
            }
            if factions.iter().any(|f| f.name == name) {
                name = format!("{first} {}", SUFFIX[(s.name.len() * 3 + j * 5 + n + 7) % SUFFIX.len()]);
            }
            let inf = r1(((100.0 - taken) * w / total).max(1.0));
            let wobble: Vec<f64> = (0..DAYS).map(|d| r1(inf + ((d as f64) * 1.7 + inf).sin() * 0.5)).collect();
            factions.push(FactionStanding { name, influence: inf, history: history(&wobble), ..Default::default() });
        }
        factions.sort_by(|a, b| b.influence.total_cmp(&a.influence));
        let conflicts = war
            .map(|(opponent, won, days, mine, theirs)| {
                let mut won_history: Vec<Option<(u32, u32)>> = days.iter().map(|d| Some(*d)).collect();
                if stored == 0 {
                    won_history.truncate(1);
                }
                vec![FactionConflict { kind: war_kind, status: war_status, opponent: opponent.into(), won: (war_status == ConflictStatus::Active).then_some(won), my_stake: Some(mine.into()), their_stake: Some(theirs.into()), won_history }]
            })
            .unwrap_or_default();
        let population = Some(10f64.powf(5.0 + rng.next() * 4.6) as u64);
        systems.push(FactionSystem { id64: 1000 + n as u64, name: s.name.clone(), pos: position(kind, n, s.dist, s.scripted), distance_ly: s.dist, population, updated_unix: NOW - (s.age_h * 3600.0) as i64, own_report: s.own, factions, conflicts });
    }
    systems.sort_by(|a, b| a.distance_ly.total_cmp(&b.distance_ly));
    (FactionOverview { faction: me.into(), today: TODAY, systems, history_since: Some(TODAY - stored as i64) }, here)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_samples_are_whole() {
        let (big, here) = sample(Kind::Big);
        assert_eq!(big.systems.len(), 316);
        assert!(big.systems.iter().any(|s| s.name == here));
        for s in &big.systems {
            assert!(s.mine("CHIMERA").is_some(), "{}", s.name);
            assert!(s.factions.windows(2).all(|w| w[0].influence >= w[1].influence), "{} strongest first", s.name);
            assert!(s.factions.iter().all(|f| f.history.len() == DAYS));
        }
        assert_eq!(big.systems.iter().filter(|s| s.active_conflict().is_some()).count(), 2);
        let (day1, _) = sample(Kind::DayOne);
        assert!(day1.systems.iter().all(|s| s.mine("CHIMERA").is_some_and(|f| f.change(1).is_none())));
        assert_eq!(sample(Kind::Small).0.systems.len(), 3);
        // The crowd: history is kept, yet no system has a report at both ends of one tick, as a first real run had it.
        let (crowd, _) = sample(Kind::Crowd);
        assert_eq!(crowd.systems.len(), 178);
        assert_eq!(crowd.systems.iter().filter(|s| !s.conflicts.is_empty()).count(), CROWD_WARS.len());
        assert!(crowd.systems.iter().all(|s| s.mine("CHIMERA").is_some_and(|f| f.change(1).is_none())));
        assert!(crowd.systems.iter().any(|s| s.mine("CHIMERA").is_some_and(|f| f.history.iter().flatten().count() >= 2)));
        assert!(crowd.systems.iter().any(|s| s.mine("CHIMERA").is_some_and(|f| f.change(7).is_some())), "over a week some are known");
    }
}
