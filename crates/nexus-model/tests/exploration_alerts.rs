//! Which scanned bodies raise an exploration alert and with which spoken line (NetworX, Frontier
//! Forums: a gas giant was spoken at "worth 10k credits", an Earth-like world or a high metal content world was
//! not). Made-up journal lines, as the FSS and the discovery scan write them.
//!
//! What these show: every scan alert is High priority, so Speak from priority Low, Normal or High speaks them all and
//! Critical none. A gas giant with life is announced for its kind whatever it's worth (about 11 to 13 thousand
//! credits); so are Earth-like, water and ammonia worlds and terraformables. A plain high metal content world (about
//! 0.2 M Cr) is announced only when it's worth at least Settings › Exploration › High-value body, which until now the
//! alert never read: it counted from a fixed 1 M Cr.

use nexus_journal::{raw::scan_line, Event, EventCtx};
use nexus_model::{Alert, Alerts, Model, Priority};

fn feed(model: &mut Model, lines: &[String], high_value: i64) -> Vec<Alert> {
    let mut alerts = Alerts::live().with_high_value(high_value);
    for line in lines {
        let (ts, name) = scan_line(line).expect("valid journal line");
        let ev = Event::parse(name, line).expect("typed parse");
        let ctx = EventCtx { ts, name, line, live: true };
        model.apply(&ctx, &ev, &mut alerts);
    }
    alerts.items
}

fn login() -> Vec<String> {
    [
        r#"{ "timestamp":"2026-10-01T10:00:01Z", "event":"Commander", "FID":"F1", "Name":"Test" }"#,
        r#"{ "timestamp":"2026-10-01T10:00:02Z", "event":"LoadGame", "FID":"F1", "Commander":"Test", "Horizons":true, "Odyssey":true, "Ship":"explorer_nx", "ShipID":22, "ShipName":"", "ShipIdent":"", "FuelLevel":64.0, "FuelCapacity":64.0, "GameMode":"Solo", "Credits":1000000, "Loan":0 }"#,
        r#"{ "timestamp":"2026-10-01T10:00:03Z", "event":"Location", "Docked":false, "StarSystem":"Alpha", "SystemAddress":100, "StarPos":[0.0,0.0,0.0], "Population":0, "Body":"Alpha", "BodyID":0, "BodyType":"Star" }"#,
    ]
    .iter()
    .map(|s| s.to_string())
    .collect()
}

/// A planet's Scan line: `scan_type` "Detailed" as the FSS writes it, "AutoScan" as the discovery scan does for a
/// body close by.
fn scan(scan_type: &str, id: u32, class: &str, terraform: &str, mass: f64) -> String {
    format!(
        r#"{{ "timestamp":"2026-10-01T10:10:00Z", "event":"Scan", "ScanType":"{scan_type}", "BodyName":"Alpha {id}", "BodyID":{id}, "Parents":[ {{"Star":0}} ], "StarSystem":"Alpha", "SystemAddress":100, "DistanceFromArrivalLS":500.0, "TidalLock":false, "TerraformState":"{terraform}", "PlanetClass":"{class}", "Atmosphere":"", "Volcanism":"", "MassEM":{mass}, "Radius":6000000.0, "SurfaceGravity":9.8, "SurfaceTemperature":290.0, "Landable":false, "SemiMajorAxis":1.5e11, "Eccentricity":0.01, "OrbitalInclination":0.0, "Periapsis":0.0, "OrbitalPeriod":3.1e7, "RotationPeriod":86400.0, "AxialTilt":0.1, "WasDiscovered":false, "WasMapped":false }}"#
    )
}

/// What a detailed surface scan writes when the body is mapped.
fn mapped(id: u32) -> String {
    format!(r#"{{ "timestamp":"2026-10-01T10:20:00Z", "event":"SAAScanComplete", "BodyName":"Alpha {id}", "SystemAddress":100, "BodyID":{id}, "ProbesUsed":5, "EfficiencyTarget":6 }}"#)
}

/// The bodies, each with its id, as (class, terraform state, mass).
const BODIES: &[(&str, &str, f64)] = &[
    ("Sudarsky class I gas giant", "", 300.0),
    ("Sudarsky class II gas giant", "", 300.0),
    ("Gas giant with water based life", "", 300.0),
    ("Earthlike body", "", 1.0),
    ("Water world", "", 1.0),
    ("Water world", "Terraformable", 1.0),
    ("Ammonia world", "", 1.0),
    ("High metal content body", "", 0.1),
    ("High metal content body", "Terraformable", 0.1),
    ("Metal rich body", "", 1.0),
];

/// A body's outcome: the scan's alert as what its title says and its spoken line, the alerts from mapping, its mapped
/// value.
type Row = (Option<(String, String)>, usize, i64);

/// Each body scanned (FSS), then mapped.
fn run(scan_type: &str, high_value: i64) -> Vec<Row> {
    let mut m = Model::default();
    feed(&mut m, &login(), high_value);
    BODIES
        .iter()
        .enumerate()
        .map(|(i, (class, tf, mass))| {
            let id = i as u32 + 1;
            let fss = feed(&mut m, &[scan(scan_type, id, class, tf, *mass)], high_value);
            let dss = feed(&mut m, &[mapped(id)], high_value);
            assert!(fss.len() <= 1, "{class}: one alert a scan");
            if let Some(a) = fss.first() {
                assert_eq!(a.priority, Priority::High, "{class}");
            }
            let value = m.active().expect("commander").exploration.systems[&100].bodies[&id].value.mapped;
            (fss.first().map(|a| (a.title.split_once(": ").map_or(a.title.clone(), |x| x.1.to_string()), a.speech.clone().unwrap_or_default())), dss.len(), value)
        })
        .collect()
}

fn topics(r: &[Row]) -> Vec<Option<&str>> {
    r.iter().map(|x| x.0.as_ref().map(|a| a.0.as_str())).collect()
}

#[test]
fn which_worlds_are_announced() {
    // At the default 1 M Cr, as NetworX has it.
    let r = run("Detailed", 1_000_000);
    assert_eq!(
        topics(&r),
        [None, None, Some("Gas giant with life"), Some("Earth-like world, High value"), Some("Water world, High value"), Some("Water world, Terraformable, High value"), Some("Ammonia world, High value"), None, Some("Terraformable, High value"), None]
    );
    // The gas giant with life that NetworX heard, and an Earth-like world, which is announced too.
    assert_eq!(r[2].0.as_ref().map(|a| a.1.as_str()), Some("Gas giant with life. Worth about 13 thousand credits when mapped."));
    assert_eq!(r[3].0.as_ref().map(|a| a.1.as_str()), Some("Earth-like world, High value. Worth about 4.4 million credits when mapped."));
    // A plain high metal content world is worth about 0.2 M Cr: under 1 M, not announced.
    assert!(r[7].2 > 150_000 && r[7].2 < 300_000, "{}", r[7].2);
    // Mapping a body announces nothing more.
    assert!(r.iter().all(|x| x.1 == 0));

    // The discovery scan's AutoScan of a body close by announces it the same way.
    assert_eq!(topics(&run("AutoScan", 1_000_000)), topics(&r));

    // High-value body at 0.2 M Cr: the plain high metal content world, the class II gas giant and the metal-rich body
    // are announced for their value. (Before, the alert ignored the setting and stayed silent for them.)
    let low = run("Detailed", 200_000);
    assert_eq!(
        topics(&low),
        [None, Some("High value"), Some("Gas giant with life"), Some("Earth-like world, High value"), Some("Water world, High value"), Some("Water world, Terraformable, High value"), Some("Ammonia world, High value"), Some("High value"), Some("Terraformable, High value"), Some("High value")]
    );
    assert_eq!(low[7].0.as_ref().map(|a| a.1.as_str()), Some("High value. Worth about 205 thousand credits when mapped."));

    // At 5 M Cr an Earth-like world worth 4.4 M is still announced for its kind, no longer as high value.
    let high = run("Detailed", 5_000_000);
    assert_eq!(high[3].0.as_ref().map(|a| (a.0.clone(), a.1.as_str())), Some(("Earth-like world".to_string(), "Earth-like world. Worth about 4.4 million credits when mapped.")));
}
