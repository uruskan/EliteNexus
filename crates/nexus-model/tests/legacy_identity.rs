//! Historical journal identity regression tests, using synthetic journals from both sides of 3.3.

use nexus_journal::{list_journal_files, load_history, CommanderIds, Event, EventCtx, Timestamp};
use nexus_model::{Alerts, Model};
use std::path::PathBuf;

struct Journals(PathBuf);

impl Journals {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("nexus-legacy-identity-{}-{name}", std::process::id()));
        std::fs::create_dir(&path).expect("create fixture directory");
        Self(path)
    }

    fn write(&self, name: &str, lines: &[&str]) {
        let text = lines.join("\n") + "\n";
        std::fs::write(self.0.join(name), text).expect("write fixture journal");
    }

    fn replay(&self) -> Model {
        let files = list_journal_files(&self.0).expect("list fixture journals");
        let mut model = Model::default().with_commander_ids(CommanderIds::from_journals(&files));
        let mut quiet = Alerts::disabled();
        // A batch of one also exercises resolving a name against IDs in a later batch.
        load_history(&files, 1, |_, fe| {
            for e in &fe.events {
                model.apply(&EventCtx { ts: e.ts, name: fe.name(e), line: fe.line(e), live: false }, &e.event, &mut quiet);
            }
        });
        model
    }
}

impl Drop for Journals {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn legacy_journal_history_joins_the_later_fid_in_chronological_order() {
    let journals = Journals::new("continuous");
    let old_name = "Journal.170601143644.01.log";
    journals.write(old_name, &[
        r#"{ "timestamp":"2017-06-01T14:36:44Z", "event":"Fileheader", "part":1, "language":"English\\UK", "gameversion":"2.3.02", "build":"r143095/r0 " }"#,
        r#"{ "timestamp":"2017-06-01T14:37:40Z", "event":"LoadGame", "Commander":"Test", "Ship":"SideWinder", "ShipID":0, "GameMode":"Solo", "Credits":10000, "Loan":0 }"#,
        r#"{ "timestamp":"2017-06-01T14:38:00Z", "event":"FSDJump", "StarSystem":"Alpha", "StarPos":[0.0,0.0,0.0], "JumpDist":5.0, "FuelUsed":0.5, "FuelLevel":1.5 }"#,
        r#"{ "timestamp":"2017-06-01T14:40:00Z", "event":"Shutdown" }"#,
    ]);
    journals.write("Journal.181221022542.01.log", &[
        r#"{ "timestamp":"2018-12-21T02:25:42Z", "event":"Fileheader", "part":1, "gameversion":"3.3.01" }"#,
        r#"{ "timestamp":"2018-12-21T02:30:29Z", "event":"Commander", "Name":"Test", "FID":"F1" }"#,
        r#"{ "timestamp":"2018-12-21T02:30:29Z", "event":"LoadGame", "Commander":"Test", "FID":"F1", "Ship":"SideWinder", "ShipID":0, "GameMode":"Solo", "Credits":20000, "Loan":0 }"#,
        r#"{ "timestamp":"2018-12-21T02:31:00Z", "event":"FSDJump", "StarSystem":"Beta", "SystemAddress":200, "StarPos":[10.0,0.0,0.0], "JumpDist":10.0, "FuelUsed":0.5, "FuelLevel":1.0 }"#,
    ]);
    let original = std::fs::read(journals.0.join(old_name)).unwrap();
    let model = journals.replay();
    assert_eq!(model.commanders.len(), 1);
    assert_eq!(model.active.as_deref(), Some("F1"));
    let gs = model.active().unwrap();
    assert_eq!(gs.cmdr.name, "Test");
    assert_eq!(gs.cmdr.fid, "F1");
    assert_eq!(gs.cmdr.credits, 20000);
    assert_eq!(gs.history.first(), Timestamp::parse("2017-06-01T14:37:40Z"));
    assert_eq!(gs.history.credit_samples.iter().map(|(_, c)| *c).collect::<Vec<_>>(), [10000, 20000]);
    assert_eq!(gs.history.jumps.iter().map(|j| j.system.as_str()).collect::<Vec<_>>(), ["Alpha", "Beta"]);
    assert_eq!(gs.history.total_distance_ly, 15.0);
    assert_eq!(std::fs::read(journals.0.join(old_name)).unwrap(), original, "original journal is unchanged");
}

#[test]
fn ambiguous_and_unknown_names_stay_separate_and_explicit_ids_win() {
    let journals = Journals::new("ambiguous");
    journals.write("Journal.170601143644.01.log", &[
        r#"{ "timestamp":"2017-06-01T14:37:40Z", "event":"LoadGame", "Commander":"Shared", "Credits":100 }"#,
        r#"{ "timestamp":"2017-06-01T14:38:40Z", "event":"LoadGame", "Commander":"LegacyOnly", "Credits":200 }"#,
        r#"{ "timestamp":"2017-06-01T14:39:40Z", "event":"LoadGame", "Commander":"Unique", "Credits":300 }"#,
    ]);
    journals.write("Journal.181221022542.01.log", &[
        r#"{ "timestamp":"2018-12-21T02:30:29Z", "event":"LoadGame", "Commander":"Shared", "FID":"F1", "Credits":400 }"#,
        r#"{ "timestamp":"2018-12-21T02:31:29Z", "event":"LoadGame", "Commander":"Unique", "FID":"F3", "Credits":500 }"#,
    ]);
    journals.write("Journal.181222022542.01.log", &[
        r#"{ "timestamp":"2018-12-22T02:30:29Z", "event":"LoadGame", "Commander":"Shared", "FID":"F2", "Credits":600 }"#,
    ]);
    let mut model = journals.replay();
    assert_eq!(model.commanders.len(), 5);
    for (key, credits) in [("Shared", 100), ("LegacyOnly", 200), ("F1", 400), ("F2", 600), ("F3", 500)] {
        assert_eq!(model.commanders[key].cmdr.credits, credits, "{key}");
    }
    assert_eq!(model.commanders["F3"].history.credit_samples.iter().map(|(_, c)| *c).collect::<Vec<_>>(), [300, 500]);
    assert_eq!(model.active.as_deref(), Some("F2"));

    // In particular, a live event missing an ID must not inherit the historical mapping.
    let line = r#"{ "timestamp":"2018-12-22T02:31:29Z", "event":"LoadGame", "Commander":"Unique", "Credits":700 }"#;
    let (ts, name) = nexus_journal::raw::scan_line(line).unwrap();
    let event = Event::parse(name, line).unwrap();
    model.apply(&EventCtx { ts, name, line, live: true }, &event, &mut Alerts::disabled());
    assert_eq!(model.active.as_deref(), Some("Unique"));
    assert!(model.active().unwrap().cmdr.fid.is_empty());
    assert_eq!(model.commanders["F3"].cmdr.credits, 500);
}
