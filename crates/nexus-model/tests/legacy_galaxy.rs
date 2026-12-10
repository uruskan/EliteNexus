//! A commander who plays both the live galaxy (4.x clients) and Legacy (the Horizons 3.8 client, a galaxy of its own
//! since Update 14, 29 November 2022): each galaxy is its own profile. Synthetic journals, written to a folder and read
//! as the app reads them. The Legacy lines follow the formats in docs/research/eddn-schemas/Developers.md (a 3.8
//! `Fileheader` says `"Odyssey":false`, its `LoadGame` gives no `gameversion`); they aren't copied from a real Legacy
//! journal, and that Legacy writes the same FID as the live game is believed, not seen.

use nexus_journal::{list_journal_files, load_history, CommanderIds, EventCtx, Timestamp};
use nexus_model::commander::{is_legacy_session, LEGACY_SPLIT};
use nexus_model::{Alerts, GameState, Model};
use std::path::PathBuf;

struct Journals(PathBuf);

impl Journals {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("nexus-legacy-galaxy-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir(&path).expect("create fixture directory");
        Self(path)
    }

    fn write(&self, name: &str, lines: &[&str]) {
        let text = lines.join("\n") + "\n";
        std::fs::write(self.0.join(name), text).expect("write fixture journal");
    }

    fn replay_with(&self, model: Model) -> Model {
        let files = list_journal_files(&self.0).expect("list fixture journals");
        let mut model = model.with_commander_ids(CommanderIds::from_journals(&files));
        let mut quiet = Alerts::disabled();
        load_history(&files, 1, |_, fe| {
            for e in &fe.events {
                model.apply(&EventCtx { ts: e.ts, name: fe.name(e), line: fe.line(e), live: false }, &e.event, &mut quiet);
            }
        });
        model
    }

    fn replay(&self) -> Model {
        self.replay_with(Model::default())
    }
}

impl Drop for Journals {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A live-galaxy session: Jameson scans a body in Alpha (unsold data) and jumps to Beta.
const LIVE: &[&str] = &[
    r#"{ "timestamp":"2026-10-01T10:00:00Z", "event":"Fileheader", "part":1, "language":"English/UK", "Odyssey":true, "gameversion":"4.4.1.1", "build":"r332841/r0 " }"#,
    r#"{ "timestamp":"2026-10-01T10:00:01Z", "event":"Commander", "FID":"F1", "Name":"Jameson" }"#,
    r#"{ "timestamp":"2026-10-01T10:00:02Z", "event":"LoadGame", "FID":"F1", "Commander":"Jameson", "Horizons":true, "Odyssey":true, "Ship":"explorer_nx", "ShipID":22, "ShipName":"", "ShipIdent":"", "FuelLevel":64.0, "FuelCapacity":64.0, "GameMode":"Solo", "Credits":5000000, "Loan":0, "language":"English/UK", "gameversion":"4.4.1.1", "build":"r332841/r0 " }"#,
    r#"{ "timestamp":"2026-10-01T10:00:03Z", "event":"Location", "Docked":false, "StarSystem":"Alpha", "SystemAddress":100, "StarPos":[0.0,0.0,0.0], "Population":0, "Body":"Alpha", "BodyID":0, "BodyType":"Star" }"#,
    r#"{ "timestamp":"2026-10-01T10:02:00Z", "event":"Scan", "ScanType":"Detailed", "BodyName":"Alpha 1", "BodyID":1, "StarSystem":"Alpha", "SystemAddress":100, "PlanetClass":"Rocky body", "DistanceFromArrivalLS":12.0 }"#,
    r#"{ "timestamp":"2026-10-01T10:05:00Z", "event":"FSDJump", "StarSystem":"Beta", "SystemAddress":200, "StarPos":[10.0,0.0,0.0], "Population":0, "JumpDist":10.0, "FuelUsed":1.0, "FuelLevel":63.0 }"#,
    r#"{ "timestamp":"2026-10-01T10:30:00Z", "event":"Shutdown" }"#,
];

/// A Legacy session's first part (an old-style file name, as the 3.8 client writes): the same FID, other credits and
/// ship, a jump to Delta and a death.
const LEGACY: &[&str] = &[
    r#"{ "timestamp":"2026-10-02T10:00:00Z", "event":"Fileheader", "part":1, "language":"English/UK", "Odyssey":false, "gameversion":"3.8.0.407", "build":"r269000/r0 " }"#,
    r#"{ "timestamp":"2026-10-02T10:00:01Z", "event":"Music", "MusicTrack":"MainMenu" }"#,
    r#"{ "timestamp":"2026-10-02T10:00:05Z", "event":"Commander", "FID":"F1", "Name":"Jameson" }"#,
    r#"{ "timestamp":"2026-10-02T10:00:06Z", "event":"LoadGame", "FID":"F1", "Commander":"Jameson", "Horizons":true, "Ship":"SideWinder", "ShipID":1, "ShipName":"", "ShipIdent":"", "FuelLevel":2.0, "FuelCapacity":2.0, "GameMode":"Solo", "Credits":70000, "Loan":0 }"#,
    r#"{ "timestamp":"2026-10-02T10:00:07Z", "event":"Location", "Docked":false, "StarSystem":"Gamma", "SystemAddress":300, "StarPos":[100.0,0.0,0.0], "Population":0, "Body":"Gamma", "BodyID":0, "BodyType":"Star" }"#,
    r#"{ "timestamp":"2026-10-02T10:05:00Z", "event":"FSDJump", "StarSystem":"Delta", "SystemAddress":400, "StarPos":[107.0,0.0,0.0], "Population":0, "JumpDist":7.0, "FuelUsed":0.5, "FuelLevel":1.5 }"#,
    r#"{ "timestamp":"2026-10-02T10:10:00Z", "event":"Died", "KillerName":"Pirate", "KillerShip":"viper", "KillerRank":"Elite" }"#,
    r#"{ "timestamp":"2026-10-02T10:59:59Z", "event":"Continued", "Part":2 }"#,
];

/// The same Legacy session's second part: a header, and no new Commander or LoadGame.
const LEGACY_PART_2: &[&str] = &[
    r#"{ "timestamp":"2026-10-02T11:00:00Z", "event":"Fileheader", "part":2, "language":"English/UK", "Odyssey":false, "gameversion":"3.8.0.407", "build":"r269000/r0 " }"#,
    r#"{ "timestamp":"2026-10-02T11:05:00Z", "event":"FSDJump", "StarSystem":"Epsilon", "SystemAddress":500, "StarPos":[110.0,0.0,0.0], "Population":0, "JumpDist":3.0, "FuelUsed":0.3, "FuelLevel":1.2 }"#,
    r#"{ "timestamp":"2026-10-02T11:30:00Z", "event":"Shutdown" }"#,
];

/// Back in the live galaxy the next day.
const LIVE_AGAIN: &[&str] = &[
    r#"{ "timestamp":"2026-10-03T10:00:00Z", "event":"Fileheader", "part":1, "language":"English/UK", "Odyssey":true, "gameversion":"4.4.1.1", "build":"r332841/r0 " }"#,
    r#"{ "timestamp":"2026-10-03T10:00:01Z", "event":"Commander", "FID":"F1", "Name":"Jameson" }"#,
    r#"{ "timestamp":"2026-10-03T10:00:02Z", "event":"LoadGame", "FID":"F1", "Commander":"Jameson", "Horizons":true, "Odyssey":true, "Ship":"explorer_nx", "ShipID":22, "ShipName":"", "ShipIdent":"", "FuelLevel":63.0, "FuelCapacity":64.0, "GameMode":"Solo", "Credits":5100000, "Loan":0, "language":"English/UK", "gameversion":"4.4.1.1", "build":"r332841/r0 " }"#,
    r#"{ "timestamp":"2026-10-03T10:05:00Z", "event":"FSDJump", "StarSystem":"Zeta", "SystemAddress":600, "StarPos":[14.0,0.0,0.0], "Population":0, "JumpDist":4.0, "FuelUsed":0.4, "FuelLevel":62.6 }"#,
];

fn jumps(gs: &GameState) -> Vec<&str> {
    gs.history.jumps.iter().map(|j| j.system.as_str()).collect()
}

fn unsold_systems(gs: &GameState) -> Vec<u64> {
    gs.exploration.unsold().map(|s| s.address).collect()
}

/// (a), (c), (d): one FID across a live journal and a Legacy one. Legacy's death, credits and jumps land in the Legacy
/// profile and leave the live one alone; Legacy's second part stays Legacy; a live file after it is live again.
#[test]
fn legacy_play_is_its_own_profile() {
    let journals = Journals::new("split");
    journals.write("Journal.2026-10-01T100000.01.log", LIVE);
    journals.write("Journal.261002100000.01.log", LEGACY);
    journals.write("Journal.261002100000.02.log", LEGACY_PART_2);
    let cleared = Timestamp::parse("2026-10-02T09:00:00Z").expect("a time");
    let model = journals.replay_with(Model::default().with_exobio_cleared([("F1#legacy".to_string(), cleared)].into()));

    assert_eq!(model.commanders.keys().map(String::as_str).collect::<Vec<_>>(), ["F1", "F1#legacy"]);
    assert_eq!(model.active.as_deref(), Some("F1#legacy"), "the second part goes on with the Legacy session");
    let live = &model.commanders["F1"];
    let legacy = &model.commanders["F1#legacy"];

    // Legacy: its own commander, credits, jumps, death and ship.
    assert!(legacy.cmdr.legacy && !live.cmdr.legacy);
    assert_eq!((legacy.cmdr.name.as_str(), legacy.cmdr.fid.as_str(), legacy.cmdr.key()), ("Jameson", "F1", "F1#legacy".to_string()));
    assert_eq!(legacy.cmdr.credits, 70_000);
    assert_eq!(jumps(legacy), ["Delta", "Epsilon"]);
    assert_eq!(legacy.history.deaths.len(), 1);
    assert_eq!(legacy.fleet.current().map(|s| s.ship_type.as_str()), Some("sidewinder"));
    assert_eq!(legacy.cmdr.game_version, "3.8.0.407", "its LoadGame gives none: the header's");
    assert!(legacy.game_closed);
    assert_eq!(legacy.exobio.cleared, Some(cleared), "settings kept for the Legacy profile are its own");

    // Live: untouched by any Legacy line, the header's included.
    assert_eq!(live.cmdr.credits, 5_000_000);
    assert_eq!(jumps(live), ["Beta"]);
    assert!(live.history.deaths.is_empty(), "a death in Legacy is no death here");
    assert_eq!(unsold_systems(live), [100], "the live unsold data survives Legacy's death");
    assert_eq!(live.fleet.current().map(|s| s.ship_type.as_str()), Some("explorer_nx"));
    assert_eq!((live.cmdr.game_version.as_str(), live.cmdr.odyssey), ("4.4.1.1", true));
    assert!(!live.at_main_menu, "Legacy's main menu music before its commander is named isn't the live profile's");
    assert_eq!(live.exobio.cleared, None);
    assert_eq!(live.last_event, Timestamp::parse("2026-10-01T10:30:00Z").expect("a time"));

    // (d) Back to the live galaxy: the live profile again, the Legacy one as it was.
    journals.write("Journal.2026-10-03T100000.01.log", LIVE_AGAIN);
    let model = journals.replay();
    assert_eq!(model.commanders.len(), 2);
    assert_eq!(model.active.as_deref(), Some("F1"));
    let live = &model.commanders["F1"];
    let legacy = &model.commanders["F1#legacy"];
    assert_eq!(live.cmdr.credits, 5_100_000);
    assert_eq!(jumps(live), ["Beta", "Zeta"]);
    assert_eq!(unsold_systems(live), [100]);
    assert_eq!((live.cmdr.game_version.as_str(), live.cmdr.odyssey), ("4.4.1.1", true));
    assert_eq!(legacy.cmdr.credits, 70_000);
    assert_eq!(jumps(legacy), ["Delta", "Epsilon"]);
    assert_eq!(legacy.cmdr.game_version, "3.8.0.407", "the live header isn't Legacy's either");
    assert_eq!(live.history.total_distance_ly, 14.0);
    assert_eq!(legacy.history.total_distance_ly, 10.0);
}

/// (b) Journals from before the split are one galaxy's history, 3.x or not: they merge with the same FID's live play,
/// as they always did.
#[test]
fn journals_from_before_the_split_stay_with_the_live_profile() {
    let journals = Journals::new("before");
    journals.write("Journal.210601100000.01.log", &[
        r#"{ "timestamp":"2021-06-01T10:00:00Z", "event":"Fileheader", "part":1, "language":"English/UK", "Odyssey":false, "gameversion":"3.8.0.300", "build":"r250000/r0 " }"#,
        r#"{ "timestamp":"2021-06-01T10:00:01Z", "event":"Commander", "FID":"F1", "Name":"Jameson" }"#,
        r#"{ "timestamp":"2021-06-01T10:00:02Z", "event":"LoadGame", "FID":"F1", "Commander":"Jameson", "Horizons":true, "Ship":"SideWinder", "ShipID":1, "GameMode":"Solo", "Credits":1000, "Loan":0 }"#,
        r#"{ "timestamp":"2021-06-01T10:05:00Z", "event":"FSDJump", "StarSystem":"Old", "SystemAddress":700, "StarPos":[1.0,0.0,0.0], "Population":0, "JumpDist":1.0, "FuelUsed":0.1, "FuelLevel":1.9 }"#,
    ]);
    // The last day before the split: a 3.8 client, still the one galaxy.
    journals.write("Journal.221128235959.01.log", &[
        r#"{ "timestamp":"2022-11-28T23:59:59Z", "event":"Fileheader", "part":1, "language":"English/UK", "Odyssey":false, "gameversion":"3.8.0.407", "build":"r269000/r0 " }"#,
        r#"{ "timestamp":"2022-11-29T00:00:01Z", "event":"Commander", "FID":"F1", "Name":"Jameson" }"#,
        r#"{ "timestamp":"2022-11-29T00:00:02Z", "event":"LoadGame", "FID":"F1", "Commander":"Jameson", "Horizons":true, "Ship":"SideWinder", "ShipID":1, "GameMode":"Solo", "Credits":2000, "Loan":0 }"#,
    ]);
    journals.write("Journal.2026-10-01T100000.01.log", LIVE);
    let model = journals.replay();
    assert_eq!(model.commanders.keys().map(String::as_str).collect::<Vec<_>>(), ["F1"]);
    let gs = model.active().expect("Jameson");
    assert!(!gs.cmdr.legacy);
    assert_eq!(jumps(gs), ["Old", "Beta"]);
    assert_eq!(gs.history.credit_samples.iter().map(|(_, c)| *c).collect::<Vec<_>>(), [1000, 2000, 5_000_000]);
}

/// The rule, at its edges: a pre-4 header on or after the split's first second is Legacy; before it, or with no version
/// to read, it isn't; a 4.x header never is.
#[test]
fn a_legacy_session_by_its_header() {
    let header = |v: &str| nexus_journal::events::Fileheader { part: 1, gameversion: v.to_string(), ..Default::default() };
    let at = |s: &str| Timestamp::parse(s).expect("a time");
    assert_eq!(Some(LEGACY_SPLIT), Timestamp::parse("2022-11-29T00:00:00Z"));
    assert!(is_legacy_session(&header("3.8.0.407"), at("2022-11-29T00:00:00Z")));
    assert!(is_legacy_session(&header("3.8.0.407"), at("2026-12-01T10:00:00Z")));
    assert!(!is_legacy_session(&header("3.8.0.407"), at("2022-11-28T23:59:59Z")));
    assert!(!is_legacy_session(&header("2.3.02"), at("2017-06-01T14:36:44Z")));
    assert!(!is_legacy_session(&header(""), at("2026-12-01T10:00:00Z")), "a header without a version isn't");
    assert!(!is_legacy_session(&header("4.0.0.1450"), at("2026-12-01T10:00:00Z")));
    assert!(!is_legacy_session(&header("4.4.1.1"), at("2026-12-01T10:00:00Z")));
}

/// Live, as the app follows it: a Legacy game starts after a live session. Its Status.json (its balance) written before
/// its journal names the commander isn't the live profile's; once it does, it's the Legacy profile's.
#[test]
fn legacy_companion_files_never_reach_the_live_profile() {
    use nexus_journal::{raw::scan_line, Companion, CompanionKind, Event};
    let mut model = Model::default();
    let mut alerts = Alerts::disabled();
    let mut feed = |model: &mut Model, lines: &[&str]| {
        for line in lines {
            let (ts, name) = scan_line(line).expect("a journal line");
            let ev = Event::parse(name, line).expect("parses");
            model.apply(&EventCtx { ts, name, line, live: true }, &ev, &mut alerts);
        }
    };
    let status = |balance: i64| {
        let text = format!(r#"{{ "timestamp":"2026-10-02T10:00:03Z", "event":"Status", "Flags":16777240, "Flags2":0, "Balance":{balance} }}"#);
        Companion::parse(CompanionKind::Status, &text).expect("a Status.json")
    };
    feed(&mut model, LIVE);
    feed(&mut model, &LEGACY[..2]);
    model.apply_companion(&status(70_000), true, &mut Alerts::disabled());
    assert_eq!(model.active.as_deref(), Some("F1"), "the Legacy game hasn't named its commander yet");
    assert_eq!(model.commanders["F1"].cmdr.credits, 5_000_000, "Legacy's balance isn't the live one's");
    feed(&mut model, &LEGACY[2..4]);
    model.apply_companion(&status(71_000), true, &mut Alerts::disabled());
    assert_eq!(model.commanders["F1#legacy"].cmdr.credits, 71_000);
    assert_eq!(model.commanders["F1"].cmdr.credits, 5_000_000);
}

/// A Legacy-only commander (another FID, nothing in the live galaxy) gets a Legacy profile of their own, beside the live
/// commander: never merged into theirs.
#[test]
fn a_legacy_only_commander_is_their_own_legacy_profile() {
    let journals = Journals::new("other");
    journals.write("Journal.2026-10-01T100000.01.log", LIVE);
    journals.write("Journal.261002100000.01.log", &[
        r#"{ "timestamp":"2026-10-02T10:00:00Z", "event":"Fileheader", "part":1, "language":"English/UK", "Odyssey":false, "gameversion":"3.8.0.407", "build":"r269000/r0 " }"#,
        r#"{ "timestamp":"2026-10-02T10:00:05Z", "event":"Commander", "FID":"F7", "Name":"Old Timer" }"#,
        r#"{ "timestamp":"2026-10-02T10:00:06Z", "event":"LoadGame", "FID":"F7", "Commander":"Old Timer", "Horizons":true, "Ship":"SideWinder", "ShipID":1, "GameMode":"Solo", "Credits":900, "Loan":0 }"#,
    ]);
    let model = journals.replay();
    assert_eq!(model.commanders.keys().map(String::as_str).collect::<Vec<_>>(), ["F1", "F7#legacy"]);
    assert!(model.commanders["F7#legacy"].cmdr.legacy);
    assert_eq!(model.commanders["F1"].cmdr.credits, 5_000_000);
}
