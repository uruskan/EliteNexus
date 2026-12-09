//! Community goals through the full model, from the sample journals the page's screenshots use
//! (`community_goals::sample`). No real `CommunityGoal` line has been seen (docs/research/community-goals.md): the lines
//! are built from the fields and example values of the journal's published JSON schemas.

use nexus_journal::{raw::scan_line, Event, EventCtx, Timestamp};
use nexus_model::community_goals::{sample, Asks, Stage};
use nexus_model::{Alert, Alerts, GameState, Model, Topic};

/// A fixed "now" for the samples.
const NOW: Timestamp = Timestamp(1_800_000_000);

fn feed(model: &mut Model, lines: &[String], live: bool) -> Vec<Alert> {
    let mut alerts = if live { Alerts::live() } else { Alerts::disabled() };
    for line in lines {
        let (ts, name) = scan_line(line).expect("valid journal line");
        let ev = Event::parse(name, line).unwrap_or_else(|e| panic!("{name}: {e}\n{line}"));
        let ctx = EventCtx { ts, name, line, live };
        model.apply(&ctx, &ev, &mut alerts);
    }
    alerts.items
}

fn state(name: &str) -> Model {
    let mut m = Model::default();
    feed(&mut m, &sample::journal(name, NOW), false);
    m
}

fn line(mins_ago: i64, event: &str, rest: &str) -> String {
    format!(r#"{{ "timestamp":"{}", "event":"{event}", {rest} }}"#, Timestamp(NOW.0 - mins_ago * 60).to_iso())
}

fn gs(m: &Model) -> &GameState {
    m.active().expect("a commander")
}

#[test]
fn every_sample_state_parses_and_plays() {
    for s in sample::STATES {
        let lines = sample::journal(s, NOW);
        assert!(!lines.is_empty(), "{s}");
        let m = state(s);
        assert_eq!(gs(&m).cmdr.name, "Sample", "{s}");
    }
}

/// A trade goal: the commodity learned from the reading after the first hand-in, hand-ins since the last reading
/// added to it, laps timed from hand-in to hand-in, the hold aboard.
#[test]
fn a_trade_goal() {
    let m = state("trade");
    let g = gs(&m);
    let cg = &g.community_goals;
    let running = cg.running(NOW);
    assert_eq!(running.len(), 1);
    let goal = running[0];
    assert_eq!(goal.station, "Marlowe Dock");
    assert_eq!(goal.asks, Some((Asks::Commodity { symbol: "powergenerators".into(), name: "Power Generators".into() }, true)));
    assert_eq!(goal.readings.len(), 2);
    assert_eq!(goal.contributed(), 2_256);
    assert_eq!(goal.since_reading(), 0);
    assert_eq!(goal.hand_in_count(), 3);
    let last = goal.last().unwrap();
    assert_eq!(last.band_words().as_deref(), Some("Top 50 %"));
    assert_eq!((last.tier, last.tiers, last.bonus), (Some(3), Some(8), Some(4_800_000)));
    let times = last.times_average().unwrap();
    assert!((times - 0.746).abs() < 0.01, "{times}");
    assert_eq!(goal.laps.len(), 2);
    assert_eq!(goal.lap_average(6), Some((24 * 60, 2)));
    assert_eq!(goal.laps[0].bought_at.as_deref(), Some("Halden Ring"));
    assert_eq!(goal.laps[0].profit(), Some((3950 - 2310) * 752));
    assert_eq!(g.inventory.cargo.count("powergenerators"), 752);
    assert_eq!(goal.secs_left(NOW), Some((2 * 1440 + 6 * 60) * 60));
}

/// A hand-in after the last reading counts on top of it until the next reading.
#[test]
fn hand_ins_since_the_reading_are_added() {
    let mut m = state("trade");
    feed(
        &mut m,
        &[
            line(5, "Docked", r#""StationName":"Marlowe Dock", "StationType":"Orbis", "StarSystem":"Kestrel Reach", "SystemAddress":7001, "MarketID":3700000001"#),
            line(4, "MarketSell", r#""MarketID":3700000001, "Type":"powergenerators", "Type_Localised":"Power Generators", "Count":752, "SellPrice":3950, "TotalSale":2970400, "AvgPricePaid":2310"#),
        ],
        false,
    );
    let goal = &gs(&m).community_goals.goals[&801];
    assert_eq!(goal.since_reading(), 752);
    assert_eq!(goal.contributed(), 3_008);
    assert_eq!(goal.laps.len(), 3, "the hold bought at Halden makes a lap");
}

/// A bounty goal: vouchers handed in at its station, then kills since; the vouchers are counted aboard and lost
/// with the ship; twice the rebuy is said once.
#[test]
fn a_bounty_goal() {
    let mut m = state("combat");
    {
        let cg = &gs(&m).community_goals;
        let goal = &cg.goals[&802];
        assert_eq!(goal.asks, Some((Asks::Bounties, true)));
        assert_eq!(goal.contributed(), 38_500_000);
        assert_eq!(cg.vouchers.bounty_total(), 6_800_000);
        assert_eq!(cg.vouchers.bounties.get("Federation"), Some(&402_000));
        assert_eq!(cg.vouchers.kills.len(), 11);
        assert_eq!(cg.vouchers.kills[3].target.as_deref(), Some("Anaconda"));
    }
    let bounty = |t: i64, r: i64| line(t, "Bounty", &format!(r#""Rewards":[ {{ "Faction":"Tarn's Hollow Alliance", "Reward":{r} }} ], "Target":"python", "TotalReward":{r}"#));
    let alerts = feed(&mut m, &[bounty(5, 1_000_000), bounty(4, 900_000), bounty(3, 500_000)], true);
    let said: Vec<_> = alerts.iter().filter(|a| a.topic == Topic::CgVouchers).collect();
    assert_eq!(said.len(), 1, "once, when 8.4 M is passed");
    assert_eq!(said[0].title, "8.7 M Cr aboard");
    assert!(said[0].speech.as_deref().unwrap_or_default().contains("twice your rebuy"));
    // Destroyed: the vouchers are gone.
    feed(&mut m, &[line(2, "Died", r#""KillerName":"Pirate""#)], true);
    assert_eq!(gs(&m).community_goals.vouchers.total(), 0);
}

/// Handing vouchers in clears that faction's; others stay.
#[test]
fn vouchers_handed_in_leave_the_rest() {
    let mut m = state("combat");
    feed(&mut m, &[line(5, "RedeemVoucher", r#""Type":"bounty", "Amount":6398000, "Factions":[ { "Faction":"Tarn's Hollow Alliance", "Amount":6398000 } ]"#)], false);
    let v = &gs(&m).community_goals.vouchers;
    assert_eq!(v.bounty_total(), 402_000);
    assert_eq!(v.kills.len(), 1);
}

/// Several goals: the one that ends first first.
#[test]
fn several_goals_at_once() {
    let m = state("several");
    let running = gs(&m).community_goals.running(NOW);
    let ids: Vec<u64> = running.iter().map(|g| g.id).collect();
    assert_eq!(ids, [803, 801, 802]);
    assert_eq!(running[0].asks, None, "nothing handed in at Foundry One: not known");
}

/// Nothing joined: no running goal, the earlier one with no reward line waits, the collected one is done.
#[test]
fn nothing_joined() {
    let m = state("none");
    let cg = &gs(&m).community_goals;
    assert!(cg.running(NOW).is_empty());
    let waiting: Vec<u64> = cg.waiting(NOW).iter().map(|g| g.id).collect();
    assert_eq!(waiting, [790]);
    let earlier: Vec<u64> = cg.earlier(NOW).iter().map(|g| g.id).collect();
    assert_eq!(earlier, [785]);
    assert_eq!(cg.goals[&785].reward.map(|r| r.1), Some(31_000_000));
}

/// Just joined: the goal runs, nothing handed in, no band, the ask unknown.
#[test]
fn just_joined() {
    let m = state("joined");
    let running = gs(&m).community_goals.running(NOW);
    assert_eq!(running.len(), 1);
    let g = running[0];
    assert!(g.joined.is_some());
    assert_eq!(g.contributed(), 0);
    assert_eq!(g.last().unwrap().band_words(), None);
    assert_eq!(g.last().unwrap().tier, None);
    assert_eq!(g.asks, None);
}

/// The last hours: 38 minutes left, six laps of 24 minutes, a hold aboard.
#[test]
fn the_last_hours() {
    let m = state("last");
    let g = gs(&m);
    let goal = g.community_goals.running(NOW)[0];
    assert_eq!(goal.secs_left(NOW), Some(38 * 60));
    assert_eq!(goal.lap_average(6), Some((24 * 60, 5)));
    assert_eq!(goal.contributed(), 4_512);
    assert_eq!(goal.first_in_band().map(|r| r.contribution), Some(3_760));
    assert_eq!(g.inventory.cargo.count("powergenerators"), 752);
}

/// A reward waiting: the goal ended two days ago with no reward line; passing within a jump says so once a session;
/// the reward line closes it.
#[test]
fn a_reward_waiting() {
    let mut m = state("reward");
    {
        let cg = &gs(&m).community_goals;
        let goal = &cg.goals[&801];
        assert_eq!(goal.stage(NOW), Stage::Waiting);
        assert!(goal.last().unwrap().complete);
        assert_eq!(goal.contributed(), 5_264);
        assert_eq!(goal.last().unwrap().bonus, Some(12_400_000));
        let waiting: Vec<u64> = cg.waiting(NOW).iter().map(|g| g.id).collect();
        assert_eq!(waiting, [801, 790]);
    }
    {
        // Two weeks after its end with no reward line, the game has more likely paid it: no alert passing near.
        let here = [100.0, 0.0, 0.0];
        let mut later = gs(&m).community_goals.clone();
        assert_eq!(later.waiting(Timestamp(NOW.0 + 15 * 86_400)).len(), 2, "still listed on the page");
        assert_eq!(later.reward_near(here, 20.0, Timestamp(NOW.0 + 15 * 86_400), |_| Some(here)), None);
        assert!(later.reward_near(here, 20.0, NOW, |_| Some(here)).is_some());
    }
    let jump = |t: i64, system: &str, addr: u64, pos: &str| line(t, "FSDJump", &format!(r#""StarSystem":"{system}", "SystemAddress":{addr}, "StarPos":{pos}, "JumpDist":11.8"#));
    let alerts = feed(&mut m, &[jump(6, "Halden", 7002, "[111.8,0.0,0.0]"), jump(5, "Kestrel Reach", 7001, "[100.0,0.0,0.0]"), jump(4, "Halden", 7002, "[111.8,0.0,0.0]")], true);
    let said: Vec<_> = alerts.iter().filter(|a| a.topic == Topic::CgReward).collect();
    assert_eq!(said.len(), 1, "{said:?}");
    assert_eq!(said[0].title, "12.4 M Cr: no reward line");
    assert!(said[0].speech.as_deref().is_some_and(|s| s.contains("Unless the game has paid it")), "{:?}", said[0].speech);
    assert!(said[0].detail.starts_with("Marlowe Dock, one jump from here"), "{}", said[0].detail);
    feed(&mut m, &[line(3, "CommunityGoalReward", r#""CGID":801, "Name":"Relief Supplies for the Kestrel Reach Shipyards", "System":"Kestrel Reach", "Reward":12400000"#)], false);
    assert_eq!(gs(&m).community_goals.goals[&801].stage(NOW), Stage::Done);
}

/// Leaving a goal takes it off the road.
#[test]
fn a_discarded_goal_is_done() {
    let mut m = state("joined");
    feed(&mut m, &[line(1, "CommunityGoalDiscard", r#""CGID":801, "Name":"x", "System":"Kestrel Reach""#)], false);
    assert!(gs(&m).community_goals.running(NOW).is_empty());
}

fn login(mins_ago: i64) -> String {
    line(mins_ago, "LoadGame", r#""FID":"F9", "Commander":"Sample", "Horizons":true, "Odyssey":true, "Ship":"type9", "ShipID":3, "ShipName":"", "ShipIdent":"", "FuelLevel":32.0, "FuelCapacity":32.0, "GameMode":"Solo", "Credits":412880300, "Loan":0"#)
}

/// A round trip isn't timed across a login: the first hand-in of a session would count the hours the game was closed.
/// The next one, all in the session, is.
#[test]
fn no_round_trip_across_a_login() {
    let mut m = state("trade");
    let laps = gs(&m).community_goals.goals[&801].laps.len();
    let buy = |t: i64| line(t, "MarketBuy", r#""MarketID":3700000002, "Type":"powergenerators", "Type_Localised":"Power Generators", "Count":752, "BuyPrice":2310, "TotalCost":1737120"#);
    let dock = |t: i64| line(t, "Docked", r#""StationName":"Marlowe Dock", "StationType":"Orbis", "StarSystem":"Kestrel Reach", "SystemAddress":7001, "MarketID":3700000001"#);
    let sell = |t: i64| line(t, "MarketSell", r#""MarketID":3700000001, "Type":"powergenerators", "Type_Localised":"Power Generators", "Count":752, "SellPrice":3950, "TotalSale":2970400, "AvgPricePaid":2310"#);
    feed(&mut m, &[login(60), buy(50), dock(35), sell(34)], false);
    let goal = &gs(&m).community_goals.goals[&801];
    assert_eq!(goal.laps.len(), laps, "the last hand-in before the login starts no lap");
    assert_eq!(goal.hand_in_count(), 4, "the hand-in still counts");
    feed(&mut m, &[buy(20), dock(6), sell(5)], false);
    let goal = &gs(&m).community_goals.goals[&801];
    assert_eq!(goal.laps.len(), laps + 1);
    assert_eq!(goal.laps.last().map(|l| l.secs()), Some(29 * 60));
}

/// Two goals at one station, a trade goal and a bounty goal: each hand-in goes to both until a reading says which
/// each counts, then each goal keeps its own.
#[test]
fn two_goals_at_one_station() {
    let goal = |id: u64, title: &str, mine: i64| {
        format!(r#"{{ "CGID":{id}, "Title":"{title}", "SystemName":"Kestrel Reach", "MarketName":"Marlowe Dock", "Expiry":"{}", "IsComplete":false, "CurrentTotal":1000000, "PlayerContribution":{mine}, "NumContributors":100, "TopTier":{{ "Name":"Tier 5", "Bonus":"" }}, "PlayerPercentileBand":100 }}"#, Timestamp(NOW.0 + 86_400).to_iso())
    };
    let reading = |t: i64, trade: i64, bounty: i64| line(t, "CommunityGoal", &format!(r#""CurrentGoals":[ {}, {} ]"#, goal(900, "Steel", trade), goal(901, "Pirates", bounty)));
    let mut m = Model::default();
    feed(
        &mut m,
        &[
            line(100, "Commander", r#""FID":"F9", "Name":"Sample""#),
            login(100),
            line(99, "Location", r#""Docked":true, "StationName":"Marlowe Dock", "StationType":"Orbis", "MarketID":3700000001, "StarSystem":"Kestrel Reach", "SystemAddress":7001, "StarPos":[100.0,0.0,0.0], "Population":5000000"#),
            line(98, "CommunityGoalJoin", r#""CGID":900, "Name":"Steel", "System":"Kestrel Reach""#),
            line(98, "CommunityGoalJoin", r#""CGID":901, "Name":"Pirates", "System":"Kestrel Reach""#),
            reading(97, 0, 0),
            line(90, "MarketSell", r#""MarketID":3700000001, "Type":"steel", "Count":720, "SellPrice":5000, "TotalSale":3600000, "AvgPricePaid":4000"#),
            line(89, "RedeemVoucher", r#""Type":"bounty", "Amount":20000000, "Factions":[ { "Faction":"Kestrel Alliance", "Amount":20000000 } ]"#),
            reading(80, 720, 20_000_000),
        ],
        false,
    );
    let cg = &gs(&m).community_goals;
    assert_eq!(cg.goals[&900].asks, Some((Asks::Commodity { symbol: "steel".into(), name: "Steel".into() }, true)));
    assert_eq!(cg.goals[&901].asks, Some((Asks::Bounties, true)));
    // Now each hand-in goes to the goal that counts it.
    feed(
        &mut m,
        &[
            line(70, "MarketSell", r#""MarketID":3700000001, "Type":"steel", "Count":100, "SellPrice":5000, "TotalSale":500000, "AvgPricePaid":4000"#),
            line(69, "RedeemVoucher", r#""Type":"bounty", "Amount":1000000, "Factions":[ { "Faction":"Kestrel Alliance", "Amount":1000000 } ]"#),
        ],
        false,
    );
    let cg = &gs(&m).community_goals;
    assert_eq!((cg.goals[&900].since_reading(), cg.goals[&900].hand_ins.len()), (100, 3));
    assert_eq!((cg.goals[&901].since_reading(), cg.goals[&901].hand_ins.len()), (1_000_000, 3));
}

/// A goal that ended below its first tier (its reading after the end has no tier reached): nothing to collect, so it
/// doesn't wait for a reward.
#[test]
fn a_goal_ended_with_nothing_to_collect_is_done() {
    let ended = Timestamp(NOW.0 - 3600);
    let reading = |t: i64, complete: bool| {
        line(t, "CommunityGoal", &format!(r#""CurrentGoals":[ {{ "CGID":950, "Title":"Steel", "SystemName":"Kestrel Reach", "MarketName":"Marlowe Dock", "Expiry":"{}", "IsComplete":{complete}, "CurrentTotal":1000, "PlayerContribution":50, "NumContributors":10, "TopTier":{{ "Name":"Tier 5", "Bonus":"" }}, "PlayerPercentileBand":50 }} ]"#, ended.to_iso()))
    };
    let mut m = Model::default();
    feed(&mut m, &[line(300, "Commander", r#""FID":"F9", "Name":"Sample""#), login(300), line(299, "CommunityGoalJoin", r#""CGID":950, "Name":"Steel", "System":"Kestrel Reach""#), reading(200, false)], false);
    assert_eq!(gs(&m).community_goals.goals[&950].stage(NOW), Stage::Waiting, "ended, read only before its end: the journal can't tell");
    feed(&mut m, &[reading(30, true)], false);
    let cg = &gs(&m).community_goals;
    assert_eq!(cg.goals[&950].stage(NOW), Stage::Done);
    assert!(cg.waiting(NOW).is_empty());
}

/// A goal whose end no reading gave (only its sign-up was read) runs six weeks from the last the journal saw of it,
/// not for good.
#[test]
fn a_goal_with_no_end_stops_running() {
    let mut m = Model::default();
    feed(
        &mut m,
        &[
            line(10, "Commander", r#""FID":"F9", "Name":"Sample""#),
            login(10),
            line(9, "Location", r#""Docked":true, "StationName":"Marlowe Dock", "StationType":"Orbis", "MarketID":3700000001, "StarSystem":"Kestrel Reach", "SystemAddress":7001, "StarPos":[100.0,0.0,0.0], "Population":5000000"#),
            line(9, "CommunityGoalJoin", r#""CGID":960, "Name":"Steel", "System":"Kestrel Reach""#),
            line(8, "MarketSell", r#""MarketID":3700000001, "Type":"steel", "Count":100, "SellPrice":5000, "TotalSale":500000, "AvgPricePaid":4000"#),
        ],
        false,
    );
    let cg = &gs(&m).community_goals;
    assert_eq!(cg.running(NOW).len(), 1);
    assert_eq!(cg.goals[&960].contributed(), 100, "a hand-in, no reading");
    assert_eq!(cg.running(Timestamp(NOW.0 + 4 * 7 * 86_400)).len(), 1, "four weeks on: still within any goal's run");
    let later = Timestamp(NOW.0 + 6 * 7 * 86_400);
    assert!(cg.running(later).is_empty(), "six weeks on: over");
    assert!(cg.waiting(later).is_empty(), "and no reading showed a tier: no reward waits");
}

/// Passing twice the rebuy in the history read at start says nothing and marks nothing said: the next voucher in the
/// live session warns.
#[test]
fn vouchers_crossed_in_the_history_still_warn_live() {
    let mut m = state("combat");
    let bounty = |t: i64, r: i64| line(t, "Bounty", &format!(r#""Rewards":[ {{ "Faction":"Tarn's Hollow Alliance", "Reward":{r} }} ], "Target":"python", "TotalReward":{r}"#));
    feed(&mut m, &[bounty(6, 1_000_000), bounty(5, 900_000)], false);
    assert!(!gs(&m).community_goals.vouchers_announced);
    let alerts = feed(&mut m, &[bounty(3, 500_000)], true);
    assert_eq!(alerts.iter().filter(|a| a.topic == Topic::CgVouchers).count(), 1);
}

/// A goal as a reading lists it, ending `ends_mins` minutes from NOW (negative: ended), with a reward reached.
fn goal_json(id: u64, ends_mins: i64, complete: bool) -> String {
    format!(r#"{{ "CGID":{id}, "Title":"Goal {id}", "SystemName":"Kestrel Reach", "MarketName":"Marlowe Dock", "Expiry":"{}", "IsComplete":{complete}, "CurrentTotal":1000000, "PlayerContribution":500, "NumContributors":100, "TopTier":{{ "Name":"Tier 5", "Bonus":"" }}, "TierReached":"Tier 3", "Bonus":48000000, "PlayerPercentileBand":25 }}"#, Timestamp(NOW.0 + ends_mins * 60).to_iso())
}

fn reading_of(mins_ago: i64, goals: &[String]) -> String {
    line(mins_ago, "CommunityGoal", &format!(r#""CurrentGoals":[ {} ]"#, goals.join(", ")))
}

/// Two goals joined and read while they ran: 970 ended 600 minutes before NOW, 971 runs on.
fn two_read(mut m: Model) -> Model {
    feed(
        &mut m,
        &[
            line(3000, "Commander", r#""FID":"F9", "Name":"Sample""#),
            login(3000),
            line(2999, "CommunityGoalJoin", r#""CGID":970, "Name":"Goal 970", "System":"Kestrel Reach""#),
            line(2999, "CommunityGoalJoin", r#""CGID":971, "Name":"Goal 971", "System":"Kestrel Reach""#),
            reading_of(2000, &[goal_json(970, -600, false), goal_json(971, 3000, false)]),
        ],
        false,
    );
    m
}

fn ids(goals: Vec<&nexus_model::community_goals::Goal>) -> Vec<u64> {
    goals.iter().map(|g| g.id).collect()
}

/// The reported case: the game paid an ended goal's reward by itself and wrote no reward line. A reading after its end
/// lists every goal the commander is still signed up to, and no longer this one: it is settled, not waiting.
#[test]
fn a_later_reading_without_an_ended_goal_settles_it() {
    let mut m = two_read(Model::default());
    assert_eq!(gs(&m).community_goals.goals[&970].stage(NOW), Stage::Waiting, "ended, no reward line, no later reading");
    feed(&mut m, &[reading_of(100, &[goal_json(971, 3000, false)])], false);
    let cg = &gs(&m).community_goals;
    assert_eq!(cg.goals[&970].gone, Some(Timestamp(NOW.0 - 100 * 60)));
    assert_eq!(cg.goals[&970].stage(NOW), Stage::Done);
    assert!(cg.waiting(NOW).is_empty());
    assert_eq!(ids(cg.earlier(NOW)), [970]);
    assert_eq!(cg.goals[&971].stage(NOW), Stage::Running);
    // Listed again (were the premise ever wrong): it waits again.
    feed(&mut m, &[reading_of(50, &[goal_json(970, -600, true), goal_json(971, 3000, false)])], false);
    assert_eq!(gs(&m).community_goals.goals[&970].stage(NOW), Stage::Waiting);
}

/// A reading taken before the goal ended, or one that still lists it, settles nothing; nor does an empty one.
#[test]
fn only_a_reading_after_the_end_that_leaves_it_out_settles_a_goal() {
    // Before its end (700 minutes ago; it ended 600 minutes ago), leaving it out.
    let mut m = two_read(Model::default());
    feed(&mut m, &[reading_of(700, &[goal_json(971, 3000, false)])], false);
    assert_eq!(gs(&m).community_goals.goals[&970].gone, None);
    assert_eq!(gs(&m).community_goals.goals[&970].stage(NOW), Stage::Waiting);
    // After its end, still listing it.
    let mut m = two_read(Model::default());
    feed(&mut m, &[reading_of(100, &[goal_json(970, -600, true), goal_json(971, 3000, false)])], false);
    assert_eq!(ids(gs(&m).community_goals.waiting(NOW)), [970]);
    // An empty reading, one with no list, and one with a goal without an id: they can't tell what they left out.
    let mut m = two_read(Model::default());
    feed(&mut m, &[line(100, "CommunityGoal", r#""CurrentGoals":[ ]"#), line(90, "CommunityGoal", r#""Other":1"#), reading_of(80, &[goal_json(0, 3000, false)])], false);
    let cg = &gs(&m).community_goals;
    assert_eq!(cg.goals[&970].gone, None);
    assert_eq!(ids(cg.waiting(NOW)), [970]);
}

/// "I have it": the goal is done everywhere: not waiting, and no alert passing near. Given before the journals are
/// read (a restart: settings.json keeps it) or while the app runs.
#[test]
fn a_goal_the_commander_has_is_done() {
    let near = |m: &mut Model| {
        let cg = &mut m.active_mut().expect("a commander").community_goals;
        cg.announced.clear();
        cg.reward_near([100.0, 0.0, 0.0], 20.0, NOW, |_| Some([100.0, 0.0, 0.0])).map(|(id, _)| id)
    };
    let mut live = two_read(Model::default());
    assert_eq!(near(&mut live), Some(970), "waiting: said passing near");
    live.cg_mark_received("F9", 970);
    let cg = &gs(&live).community_goals;
    assert!(cg.goals[&970].received);
    assert_eq!(cg.goals[&970].stage(NOW), Stage::Done);
    assert!(cg.waiting(NOW).is_empty());
    assert_eq!(near(&mut live), None);
    assert!(live.cg_received.get("F9").is_some_and(|s| s.contains(&970)));
    // A restart: the model starts with it, before any journal line names the goal.
    let mut again = two_read(Model::default().with_cg_received([("F9".to_string(), [970].into())].into()));
    assert_eq!(gs(&again).community_goals.goals[&970].stage(NOW), Stage::Done);
    assert_eq!(near(&mut again), None);
    // Another commander's mark isn't this one's.
    let other = two_read(Model::default().with_cg_received([("F2".to_string(), [970].into())].into()));
    assert_eq!(gs(&other).community_goals.goals[&970].stage(NOW), Stage::Waiting);
}

/// A reward line still wins: the amount collected shows, marked or no longer listed.
#[test]
fn a_reward_line_still_shows_what_was_collected() {
    let mut m = two_read(Model::default().with_cg_received([("F9".to_string(), [970].into())].into()));
    feed(&mut m, &[reading_of(100, &[goal_json(971, 3000, false)]), line(90, "CommunityGoalReward", r#""CGID":970, "Name":"Goal 970", "System":"Kestrel Reach", "Reward":51000000"#)], false);
    let g = &gs(&m).community_goals.goals[&970];
    assert_eq!(g.stage(NOW), Stage::Done);
    assert_eq!(g.reward, Some((Timestamp(NOW.0 - 90 * 60), 51_000_000)));
}

/// The `settled` sample: one goal no longer listed, one marked, one still with no reward line (the screenshot's card).
#[test]
fn the_settled_sample() {
    let mut m = Model::default().with_cg_received([("F9".to_string(), sample::received("settled"))].into());
    feed(&mut m, &sample::journal("settled", NOW), false);
    let cg = &gs(&m).community_goals;
    assert!(cg.goals[&811].gone.is_some());
    assert!(cg.goals[&812].received && cg.goals[&812].gone.is_none());
    assert_eq!(ids(cg.waiting(NOW)), [810]);
    assert_eq!(ids(cg.earlier(NOW)), [790, 812, 811, 785]);
}

/// Two kinds handed in at the goal's station before any reading: the page can't say what counts.
#[test]
fn two_kinds_handed_in_leave_the_ask_open() {
    let mut m = state("joined");
    feed(
        &mut m,
        &[
            line(1, "MarketSell", r#""MarketID":3700000001, "Type":"gold", "Count":10, "SellPrice":9000, "TotalSale":90000, "AvgPricePaid":8000"#),
            line(1, "MarketSell", r#""MarketID":3700000001, "Type":"silver", "Count":10, "SellPrice":5000, "TotalSale":50000, "AvgPricePaid":4000"#),
        ],
        false,
    );
    let g = &gs(&m).community_goals.goals[&801];
    assert_eq!(g.hand_ins.len(), 2);
    assert_eq!(g.asks, None);
    assert_eq!(g.since_reading(), 0);
}
