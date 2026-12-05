//! Journals older than the fields the model files things under: a system's address and a body's id.

use nexus_journal::{raw::scan_line, Event, EventCtx};
use nexus_model::{history::Deed, Alerts, Model};

fn replay(lines: &[&str]) -> Model {
    let mut model = Model::default();
    let mut quiet = Alerts::disabled();
    for line in lines {
        let (ts, name) = scan_line(line).expect("a journal line");
        let event = Event::parse(name, line).expect("a known event");
        model.apply(&EventCtx { ts, name, line, live: false }, &event, &mut quiet);
    }
    model
}

/// 2017: no system has an address and no body an id. Nothing of it can be filed, and nothing lands on a system 0.
#[test]
fn scans_without_any_address_are_left_out() {
    let model = replay(&[
        r#"{ "timestamp":"2017-06-01T14:37:40Z", "event":"LoadGame", "Commander":"Test", "Ship":"Asp", "ShipID":3, "GameMode":"Solo", "Credits":1000000, "Loan":0 }"#,
        r#"{ "timestamp":"2017-06-01T14:37:45Z", "event":"Location", "Docked":false, "StarSystem":"Alpha", "StarPos":[0.0,0.0,0.0], "Body":"Alpha A", "BodyType":"Star" }"#,
        r#"{ "timestamp":"2017-06-01T14:38:00Z", "event":"Scan", "BodyName":"Alpha A", "DistanceFromArrivalLS":0.0, "StarType":"K", "StellarMass":0.7, "Radius":500000000.0, "AbsoluteMagnitude":6.5, "Age_MY":3000, "SurfaceTemperature":4500.0 }"#,
        r#"{ "timestamp":"2017-06-01T14:39:00Z", "event":"Scan", "BodyName":"Alpha 1", "DistanceFromArrivalLS":350.0, "TerraformState":"", "PlanetClass":"Earthlike body", "MassEM":1.1, "Radius":6500000.0, "SurfaceGravity":10.2, "Landable":false }"#,
        r#"{ "timestamp":"2017-06-01T14:45:00Z", "event":"FSDJump", "StarSystem":"Beta", "StarPos":[10.0,0.0,0.0], "JumpDist":10.0, "FuelUsed":1.0, "FuelLevel":30.0 }"#,
        r#"{ "timestamp":"2017-06-01T14:47:00Z", "event":"Scan", "BodyName":"Beta 3", "DistanceFromArrivalLS":900.0, "TerraformState":"Terraformable", "PlanetClass":"Water world", "MassEM":2.5, "Radius":8000000.0, "SurfaceGravity":12.0, "Landable":false }"#,
    ]);
    let gs = model.active().expect("a commander");
    assert!(gs.exploration.systems.is_empty(), "{:?}", gs.exploration.systems.keys().collect::<Vec<_>>());
    assert_eq!(gs.exploration.unsold_value(), 0);
    assert_eq!(gs.exploration.current, None);
    assert_eq!(gs.history.jumps.len(), 1, "the jump itself still counts");
    let mut visited: Vec<&str> = gs.history.visited.values().map(|v| v.name.as_str()).collect();
    visited.sort();
    assert_eq!(visited, ["Alpha", "Beta"], "two systems, not one system 0");
}

/// A system the old journals name without an address, visited again once the game wrote one: one system, known by its
/// address from then on, first visited back then.
#[test]
fn a_system_known_by_name_takes_the_address_a_later_journal_gives() {
    let model = replay(&[
        r#"{ "timestamp":"2017-06-01T14:37:40Z", "event":"LoadGame", "Commander":"Test", "Ship":"Asp", "ShipID":3, "GameMode":"Solo", "Credits":1000000, "Loan":0 }"#,
        r#"{ "timestamp":"2017-06-01T14:37:45Z", "event":"Location", "Docked":false, "StarSystem":"Alpha", "StarPos":[0.0,0.0,0.0], "Body":"Alpha A", "BodyType":"Star" }"#,
        r#"{ "timestamp":"2017-06-01T14:45:00Z", "event":"FSDJump", "StarSystem":"Beta", "StarPos":[10.0,0.0,0.0], "JumpDist":10.0, "FuelUsed":1.0, "FuelLevel":30.0 }"#,
        r#"{ "timestamp":"2019-03-01T10:00:00Z", "event":"FSDJump", "StarSystem":"ALPHA", "SystemAddress":5000, "StarPos":[0.0,0.0,0.0], "JumpDist":10.0, "FuelUsed":1.0, "FuelLevel":29.0 }"#,
        r#"{ "timestamp":"2019-03-01T10:10:00Z", "event":"FSDJump", "StarSystem":"Gamma", "SystemAddress":6000, "StarPos":[20.0,0.0,0.0], "JumpDist":20.0, "FuelUsed":2.0, "FuelLevel":27.0 }"#,
    ]);
    let h = &model.active().expect("a commander").history;
    assert_eq!(h.visited.len(), 3, "{:?}", h.visited);
    let alpha = &h.visited[&5000];
    assert_eq!((alpha.visits, alpha.first.to_iso().as_str()), (2, "2017-06-01T14:37:45Z"));
    assert_eq!(h.visit_key(0, "Alpha"), 5000, "the old jumps find it too");
    assert_ne!(h.visit_key(0, "Beta"), 0);
    assert!(h.visited.contains_key(&h.visit_key(0, "Beta")));
    assert!(!h.visited.contains_key(&0));
}

/// A scan that has a body id but names no system belongs to the system the commander is in; one without a body id
/// can't be told from the system's other bodies and is left out. A honk and a mapping that name no system go there
/// too, and selling that system's data sells them.
#[test]
fn a_scan_that_names_no_system_goes_to_the_system_you_are_in() {
    let mut lines = vec![
        r#"{ "timestamp":"2018-12-21T02:30:30Z", "event":"LoadGame", "FID":"F1", "Commander":"Test", "Ship":"Asp", "ShipID":3, "GameMode":"Solo", "Credits":5000000, "Loan":0 }"#,
        r#"{ "timestamp":"2018-12-21T02:30:35Z", "event":"Location", "Docked":false, "StarSystem":"Delta", "SystemAddress":2000, "StarPos":[30.0,0.0,0.0], "Body":"Delta A", "BodyID":0, "BodyType":"Star" }"#,
        r#"{ "timestamp":"2018-12-21T02:31:00Z", "event":"Scan", "ScanType":"Detailed", "BodyName":"Delta 2", "BodyID":4, "DistanceFromArrivalLS":500.0, "TerraformState":"", "PlanetClass":"High metal content body", "MassEM":0.3, "Radius":4000000.0, "SurfaceGravity":7.0, "Landable":true }"#,
        r#"{ "timestamp":"2018-12-21T02:32:00Z", "event":"Scan", "ScanType":"Detailed", "BodyName":"Delta 3", "DistanceFromArrivalLS":700.0, "TerraformState":"", "PlanetClass":"Rocky body", "MassEM":0.1, "Radius":2000000.0, "SurfaceGravity":3.0, "Landable":true }"#,
        r#"{ "timestamp":"2018-12-21T02:33:00Z", "event":"Scan", "ScanType":"Detailed", "BodyName":"Delta 5", "BodyID":9, "StarSystem":"Delta", "SystemAddress":2000, "DistanceFromArrivalLS":900.0, "TerraformState":"", "PlanetClass":"Icy body", "MassEM":0.2, "Radius":3000000.0, "SurfaceGravity":2.0, "Landable":true }"#,
        r#"{ "timestamp":"2018-12-21T02:34:00Z", "event":"FSSDiscoveryScan", "Progress":0.5, "BodyCount":7, "NonBodyCount":3 }"#,
        r#"{ "timestamp":"2018-12-21T02:40:00Z", "event":"SAAScanComplete", "BodyName":"Delta 2", "BodyID":4, "ProbesUsed":5, "EfficiencyTarget":6 }"#,
    ];
    let model = replay(&lines);
    let gs = model.active().expect("a commander");
    assert_eq!(gs.exploration.systems.keys().copied().collect::<Vec<_>>(), [2000], "no system 0");
    let delta = &gs.exploration.systems[&2000];
    assert_eq!(delta.name, "Delta");
    let mut bodies: Vec<(u32, &str, bool)> = delta.bodies.values().map(|b| (b.id, b.name.as_str(), b.unsold)).collect();
    bodies.sort();
    assert_eq!(bodies, [(4, "Delta 2", true), (9, "Delta 5", true)]);
    assert!(gs.exploration.unsold_value() > 0);
    assert_eq!(delta.fss_body_count, Some(7));
    assert!(delta.bodies[&4].mapped);
    assert!(gs.history.deeds.iter().any(|d| matches!(d.deed, Deed::Map { .. })), "the mapping counts: {:?}", gs.history.deeds);

    lines.push(r#"{ "timestamp":"2018-12-21T03:00:00Z", "event":"MultiSellExplorationData", "Discovered":[ { "SystemName":"Delta", "NumBodies":2 } ], "BaseValue":20000, "Bonus":0, "TotalEarnings":20000 }"#);
    let model = replay(&lines);
    let gs = model.active().expect("a commander");
    assert_eq!(gs.exploration.unsold_value(), 0, "sold with the system it was filed under");
    assert_eq!(gs.exploration.unsold().count(), 0);
}
