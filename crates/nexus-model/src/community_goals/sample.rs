//! Sample journals for the Community goals page's states: its screenshot runs, the UI kit and the tests read the same
//! lines. Made-up goals, stations and figures, in the shape the journal schemas give (docs/research/community-goals.md);
//! never a real commander's. Times are minutes before `now`, so a state looks the same whenever it is drawn.

use nexus_journal::Timestamp;

/// The states, by name. `settled`: three goals ended about three weeks ago with no reward line: one a later reading
/// no longer lists, one the commander said they have (see [`received`]), one still with no line.
pub const STATES: &[&str] = &["trade", "combat", "several", "none", "joined", "last", "reward", "settled"];

/// The goals the sample commander said they have the reward of ("I have it"), as settings.json would give them.
pub fn received(state: &str) -> std::collections::BTreeSet<u64> {
    match state {
        "settled" => [812].into(),
        _ => Default::default(),
    }
}

const MARLOWE: (&str, u64) = ("Marlowe Dock", 3_700_000_001);
const HALDEN: (&str, u64) = ("Halden Ring", 3_700_000_002);
const TARNS_PORT: (&str, u64) = ("Tarn's Port", 3_700_000_010);
const KESTREL: &str = "Relief Supplies for the Kestrel Reach Shipyards";
const PIRATES: &str = "Clearing the Pirates of Tarn's Hollow";

/// A goal as one reading lists it.
#[derive(Clone)]
struct G {
    id: u64,
    title: &'static str,
    system: &'static str,
    station: &'static str,
    /// Minutes from now (negative: ended).
    ends_in: i64,
    total: i64,
    mine: i64,
    people: i64,
    band: i64,
    tier: u32,
    tiers: u32,
    bonus: i64,
}

fn kestrel(ends_in: i64, total: i64, mine: i64, people: i64, band: i64, tier: u32, bonus: i64) -> G {
    G { id: 801, title: KESTREL, system: "Kestrel Reach", station: MARLOWE.0, ends_in, total, mine, people, band, tier, tiers: 8, bonus }
}

fn pirates(total: i64, mine: i64, band: i64, bonus: i64) -> G {
    G { id: 802, title: PIRATES, system: "Tarn's Hollow", station: TARNS_PORT.0, ends_in: (5 * 24 + 2) * 60, total, mine, people: 3_100, band, tier: 4, tiers: 6, bonus }
}

fn orlov() -> G {
    G { id: 790, title: "Defence of the Orlov Convoys", system: "Orlov", station: "Orlov Port", ends_in: -12 * 1440, total: 9_800_000_000, mine: 41_000_000, people: 2_400, band: 25, tier: 5, tiers: 6, bonus: 6_200_000 }
}

/// The `settled` state's goals, ended three weeks ago: `id` 810, 811 or 812.
fn old_goal(id: u64) -> G {
    let (title, system, station, ends_days) = match id {
        810 => ("Medical Supplies for Brannock", "Brannock", "Hale Terminal", 20),
        811 => ("Brannock Security Drive", "Brannock", "Hale Terminal", 21),
        _ => ("Ceramic Composites for Vance", "Vance", "Foundry One", 20),
    };
    G { id, title, system, station, ends_in: -ends_days * 1440, total: 52_000_000, mine: 9_400, people: 6_200, band: 25, tier: 6, tiers: 8, bonus: 48_000_000 }
}

fn vance() -> G {
    G { id: 803, title: "Vance Platinum Drive", system: "Vance", station: "Foundry One", ends_in: 220, total: 380_000, mine: 96, people: 1_900, band: 75, tier: 2, tiers: 5, bonus: 1_200_000 }
}

struct Sample {
    now: Timestamp,
    l: Vec<String>,
}

impl Sample {
    fn at(&self, mins_ago: i64) -> String {
        Timestamp(self.now.0 - mins_ago * 60).to_iso()
    }

    fn push(&mut self, t: i64, event: &str, rest: &str) {
        let line = format!(r#"{{ "timestamp":"{}", "event":"{event}"{}{rest} }}"#, self.at(t), if rest.is_empty() { "" } else { ", " });
        self.l.push(line);
    }

    fn login(&mut self, t: i64, system: &str, docked: Option<(&str, u64)>) {
        self.push(t, "Fileheader", r#""part":1, "language":"English/UK", "Odyssey":true, "gameversion":"4.4.1.1", "build":"r1 ""#);
        self.push(t, "Commander", r#""FID":"F9", "Name":"Sample""#);
        self.push(t, "LoadGame", r#""FID":"F9", "Commander":"Sample", "Horizons":true, "Odyssey":true, "Ship":"type9", "ShipID":3, "ShipName":"", "ShipIdent":"", "FuelLevel":32.0, "FuelCapacity":32.0, "GameMode":"Solo", "Credits":412880300, "Loan":0"#);
        self.push(t, "Loadout", r#""Ship":"type9", "ShipID":3, "ShipName":"", "ShipIdent":"", "CargoCapacity":752, "MaxJumpRange":19.6, "Rebuy":4200000, "Modules":[]"#);
        let (a, p) = (addr(system), pos(system));
        match docked {
            Some((station, id)) => self.push(t, "Location", &format!(r#""Docked":true, "StationName":"{station}", "StationType":"Orbis", "MarketID":{id}, "StarSystem":"{system}", "SystemAddress":{a}, "StarPos":{p}, "Population":5000000"#)),
            None => self.push(t, "Location", &format!(r#""Docked":false, "StarSystem":"{system}", "SystemAddress":{a}, "StarPos":{p}, "Population":5000000"#)),
        }
    }

    fn jump(&mut self, t: i64, system: &str) {
        self.push(t, "FSDJump", &format!(r#""StarSystem":"{system}", "SystemAddress":{}, "StarPos":{}, "Population":5000000, "JumpDist":11.8, "FuelUsed":2.0, "FuelLevel":30.0"#, addr(system), pos(system)));
    }

    fn dock(&mut self, t: i64, (station, id): (&str, u64), system: &str) {
        self.push(t, "Docked", &format!(r#""StationName":"{station}", "StationType":"Orbis", "StarSystem":"{system}", "SystemAddress":{}, "MarketID":{id}, "StationServices":["dock","commodities"], "DistFromStarLS":412.0"#, addr(system)));
    }

    fn undock(&mut self, t: i64, (station, id): (&str, u64)) {
        self.push(t, "Undocked", &format!(r#""StationName":"{station}", "StationType":"Orbis", "MarketID":{id}"#));
    }

    fn buy(&mut self, t: i64, id: u64, n: i64, price: i64) {
        self.push(t, "MarketBuy", &format!(r#""MarketID":{id}, "Type":"powergenerators", "Type_Localised":"Power Generators", "Count":{n}, "BuyPrice":{price}, "TotalCost":{}"#, n * price));
        self.cargo(t, n);
    }

    fn sell(&mut self, t: i64, n: i64, price: i64) {
        self.push(t, "MarketSell", &format!(r#""MarketID":{}, "Type":"powergenerators", "Type_Localised":"Power Generators", "Count":{n}, "SellPrice":{price}, "TotalSale":{}, "AvgPricePaid":2310"#, MARLOWE.1, n * price));
        self.cargo(t, 0);
    }

    fn cargo(&mut self, t: i64, n: i64) {
        let inv = if n > 0 { format!(r#"{{ "Name":"powergenerators", "Name_Localised":"Power Generators", "Count":{n}, "Stolen":0 }}"#) } else { String::new() };
        self.push(t, "Cargo", &format!(r#""Vessel":"Ship", "Count":{n}, "Inventory":[ {inv} ]"#));
    }

    fn reading(&mut self, t: i64, goals: &[G]) {
        let at = self.now.0 - t * 60;
        let list: Vec<String> = goals
            .iter()
            .map(|g| {
                let expiry = Timestamp(self.now.0 + g.ends_in * 60);
                let tier = if g.tier > 0 { format!(r#", "TierReached":"Tier {}", "Bonus":{}"#, g.tier, g.bonus) } else { String::new() };
                format!(
                    r#"{{ "CGID":{}, "Title":"{}", "SystemName":"{}", "MarketName":"{}", "Expiry":"{}", "IsComplete":{}, "CurrentTotal":{}, "PlayerContribution":{}, "NumContributors":{}, "TopTier":{{ "Name":"Tier {}", "Bonus":"" }}, "TopRankSize":10, "PlayerInTopRank":false{tier}, "PlayerPercentileBand":{} }}"#,
                    g.id, g.title, g.system, g.station, expiry.to_iso(), at >= expiry.0, g.total, g.mine, g.people, g.tiers, g.band
                )
            })
            .collect();
        self.push(t, "CommunityGoal", &format!(r#""CurrentGoals":[ {} ]"#, list.join(", ")));
    }

    fn join(&mut self, t: i64, id: u64, title: &str, system: &str) {
        self.push(t, "CommunityGoalJoin", &format!(r#""CGID":{id}, "Name":"{title}", "System":"{system}""#));
    }

    fn reward(&mut self, t: i64, id: u64, title: &str, system: &str, amount: i64) {
        self.push(t, "CommunityGoalReward", &format!(r#""CGID":{id}, "Name":"{title}", "System":"{system}", "Reward":{amount}"#));
    }

    fn bounty(&mut self, t: i64, target: &str, faction: &str, reward: i64) {
        self.push(t, "Bounty", &format!(r#""Rewards":[ {{ "Faction":"{faction}", "Reward":{reward} }} ], "Target":"{target}", "TotalReward":{reward}, "VictimFaction":"Tarn's Hollow Raiders""#));
    }

    /// Two goals that ended before: one collected, the other (`collected`) too or not.
    fn earlier(&mut self, collected: bool) {
        self.earlier_with(collected, &[], &[]);
    }

    /// [`earlier`](Self::earlier), with other goals the commander is signed up to in its two readings (a reading lists
    /// every goal they are signed up to).
    fn earlier_with(&mut self, collected: bool, also_first: &[G], also_second: &[G]) {
        let hesper = G { id: 785, title: "Tritium for the Hesper Yards", system: "Hesper", station: "Hesper Yards", ends_in: -26 * 1440, total: 31_000_000, mine: 21_000, people: 4_000, band: 10, tier: 6, tiers: 8, bonus: 31_000_000 };
        let orlov = orlov();
        self.join(40 * 1440, 785, hesper.title, "Hesper");
        self.reading(27 * 1440, &[&[hesper][..], also_first].concat());
        self.reward(25 * 1440, 785, "Tritium for the Hesper Yards", "Hesper", 31_000_000);
        self.join(19 * 1440, 790, orlov.title, "Orlov");
        self.reading(13 * 1440, &[&[orlov][..], also_second].concat());
        if collected {
            self.reward(11 * 1440, 790, "Defence of the Orlov Convoys", "Orlov", 6_200_000);
        }
    }

    /// A round trip that starts undocking from Marlowe Dock `t` minutes ago: a hold bought at Halden Ring, handed in
    /// 21 minutes later.
    fn lap(&mut self, t: i64) {
        self.undock(t, MARLOWE);
        self.jump(t - 2, "Halden");
        self.dock(t - 7, HALDEN, "Halden");
        self.buy(t - 8, HALDEN.1, 752, 2310);
        self.undock(t - 9, HALDEN);
        self.jump(t - 11, "Kestrel Reach");
        self.dock(t - 20, MARLOWE, "Kestrel Reach");
        self.sell(t - 21, 752, 3950);
    }

    /// The next hold bought, waiting at Halden: `t` minutes ago it left Marlowe Dock.
    fn outbound(&mut self, t: i64) {
        self.undock(t, MARLOWE);
        self.jump(t - 2, "Halden");
        self.dock(t - 7, HALDEN, "Halden");
        self.buy(t - 8, HALDEN.1, 752, 2310);
        self.undock(t - 9, HALDEN);
    }

    /// The combat goal: signed up yesterday, a hand-in, a reading, then eleven kills since.
    fn pirates(&mut self) {
        self.login(2000, "Tarn's Hollow", Some(TARNS_PORT));
        self.join(1999, 802, PIRATES, "Tarn's Hollow");
        self.push(1990, "RedeemVoucher", r#""Type":"bounty", "Amount":38500000, "Factions":[ { "Faction":"Tarn's Hollow Alliance", "Amount":38500000 } ]"#);
        self.reading(1985, &[pirates(74_600_000_000, 38_500_000, 25, 9_100_000)]);
        self.undock(1980, TARNS_PORT);
        self.login(140, "Tarn's Hollow", None);
        let kills = [
            (130, "asp", 218_900),
            (124, "federation_gunship", 402_000),
            (118, "vulture", 310_400),
            (100, "anaconda", 1_486_000),
            (80, "python", 742_150),
            (62, "ferdelance", 1_104_300),
            (50, "cobramkiii", 160_000),
            (40, "viper", 120_000),
            (30, "krait_mkii", 1_050_000),
            (20, "adder", 64_000),
            (12, "asp", 1_142_250),
        ];
        for (t, ship, reward) in kills {
            let faction = if ship == "federation_gunship" { "Federation" } else { "Tarn's Hollow Alliance" };
            self.bounty(t, ship, faction, reward);
        }
    }
}

/// Journal lines for a state, timed against `now`, in time order.
pub fn journal(state: &str, now: Timestamp) -> Vec<String> {
    let mut s = Sample { now, l: Vec::new() };
    // A session weeks ago, where the earlier goals were signed up to.
    s.login(41 * 1440, "Halden", None);
    match state {
        "none" => {
            s.earlier(false);
            s.login(30, "Halden", None);
        }
        "joined" => {
            s.earlier(true);
            s.login(10, "Kestrel Reach", Some(MARLOWE));
            s.join(2, 801, KESTREL, "Kestrel Reach");
            s.reading(2, &[kestrel(6 * 1440 + 6 * 60, 4_100_000, 0, 6_100, 100, 0, 0)]);
        }
        "trade" | "several" => {
            s.earlier(true);
            s.login(200, "Kestrel Reach", Some(MARLOWE));
            s.join(199, 801, KESTREL, "Kestrel Reach");
            let ends = 2 * 1440 + 6 * 60;
            s.lap(190);
            s.reading(168, &[kestrel(ends, 21_300_000, 752, 7_900, 75, 2, 1_900_000)]);
            s.lap(166);
            s.lap(142);
            s.reading(28, &[kestrel(ends, 24_600_000, 2_256, 8_140, 50, 3, 4_800_000)]);
            s.outbound(118);
            if state == "several" {
                s.pirates();
                s.join(15, 803, "Vance Platinum Drive", "Vance");
                s.reading(14, &[kestrel(ends, 24_600_000, 2_256, 8_140, 50, 3, 4_800_000), pirates(74_600_000_000, 38_500_000, 25, 9_100_000), vance()]);
            }
        }
        "last" => {
            s.earlier(true);
            s.login(300, "Kestrel Reach", Some(MARLOWE));
            s.join(299, 801, KESTREL, "Kestrel Reach");
            for (i, t) in [290, 266, 242, 218, 194, 170].into_iter().enumerate() {
                s.lap(t);
                if i == 4 {
                    s.reading(t - 22, &[kestrel(38, 29_800_000, 3_760, 9_400, 25, 5, 7_900_000)]);
                }
            }
            s.reading(44, &[kestrel(38, 30_400_000, 4_512, 9_600, 25, 5, 7_900_000)]);
            s.outbound(20);
        }
        "combat" => {
            s.earlier(true);
            s.pirates();
        }
        "settled" => {
            for id in [810, 811, 812] {
                let g = old_goal(id);
                s.join(30 * 1440, id, g.title, g.system);
            }
            // Read while they ran; then, after their end, a reading lists 810 and 812 but no longer 811.
            s.earlier_with(true, &[old_goal(810), old_goal(811), old_goal(812)], &[old_goal(810), old_goal(812)]);
            s.login(30, "Halden", None);
        }
        "reward" => {
            s.earlier(false);
            s.login(9 * 1440, "Kestrel Reach", Some(MARLOWE));
            s.join(9 * 1440 - 1, 801, KESTREL, "Kestrel Reach");
            let end = -2 * 1440;
            for (i, t) in [7 * 1440, 5 * 1440, 5 * 1440 - 60, 5 * 1440 - 120, 4 * 1440, 3 * 1440].into_iter().enumerate() {
                s.lap(t + 21);
                let n = i as i64 + 1;
                let band = if n <= 2 { 75 } else if n <= 4 { 50 } else { 25 };
                // Orlov's reward has no line: a reading still lists it, as it lists every goal the commander is signed up to.
                s.reading(t - 1, &[kestrel(end, 20_000_000 + n * 2_000_000, 752 * n, 9_000 + n * 150, band, 2 + n as u32 / 2, 1_200_000 + n * 1_100_000), orlov()]);
            }
            s.lap(2 * 1440 + 200);
            s.reading(2 * 1440 - 30, &[kestrel(end, 31_600_000, 5_264, 9_870, 25, 5, 12_400_000), orlov()]);
            s.buy(2 * 1440 - 60, HALDEN.1, 96, 2310);
            s.login(20, "Orlov", None);
        }
        _ => {}
    }
    // A journal runs in time order (a stable sort keeps a minute's lines in the order written).
    s.l.sort_by_key(|line| nexus_journal::raw::scan_line(line).map_or(0, |(ts, _)| ts.0));
    s.l
}

fn addr(system: &str) -> u64 {
    match system {
        "Kestrel Reach" => 7001,
        "Halden" => 7002,
        "Tarn's Hollow" => 7003,
        "Orlov" => 7004,
        "Vance" => 7005,
        "Hesper" => 7006,
        _ => 7000,
    }
}

fn pos(system: &str) -> &'static str {
    match system {
        "Kestrel Reach" => "[100.0,0.0,0.0]",
        "Halden" => "[111.8,0.0,0.0]",
        "Tarn's Hollow" => "[130.0,10.0,0.0]",
        "Orlov" => "[150.0,40.0,30.0]",
        "Vance" => "[95.0,5.0,0.0]",
        "Hesper" => "[60.0,0.0,20.0]",
        _ => "[0.0,0.0,0.0]",
    }
}
