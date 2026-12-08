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
    let jump = |t: i64, system: &str, addr: u64, pos: &str| line(t, "FSDJump", &format!(r#""StarSystem":"{system}", "SystemAddress":{addr}, "StarPos":{pos}, "JumpDist":11.8"#));
    let alerts = feed(&mut m, &[jump(6, "Halden", 7002, "[111.8,0.0,0.0]"), jump(5, "Kestrel Reach", 7001, "[100.0,0.0,0.0]"), jump(4, "Halden", 7002, "[111.8,0.0,0.0]")], true);
    let said: Vec<_> = alerts.iter().filter(|a| a.topic == Topic::CgReward).collect();
    assert_eq!(said.len(), 1, "{said:?}");
    assert_eq!(said[0].title, "12.4 M Cr waiting");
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
