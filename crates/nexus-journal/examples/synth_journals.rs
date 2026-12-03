//! Writes a made-up commander's journals, for measuring start-up, memory and frame times at a size a few real
//! journal folders reach: an explorer who jumps, scans, maps, samples and now and then docks and trades.
//!
//!     cargo run --release -p nexus-journal --example synth_journals -- <target dir> [events=1000000]
//!
//! Every system and body has its own name and address, so what the app keeps per system grows as it would for a
//! real commander. About 420 bytes a line; one file per 4,000 events.

use std::io::Write;

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
    fn f(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * ((self.next() >> 11) as f64 / (1u64 << 53) as f64)
    }
    fn pick<'a>(&mut self, of: &[&'a str]) -> &'a str {
        of[self.below(of.len() as u64) as usize]
    }
}

const CLASSES: [&str; 8] = ["High metal content body", "Rocky body", "Icy body", "Rocky ice body", "Metal rich body", "Water world", "Earthlike body", "Sudarsky class I gas giant"];
const ATMOS: [(&str, &str); 4] = [("", "None"), ("thin carbon dioxide atmosphere", "CarbonDioxide"), ("thin ammonia atmosphere", "Ammonia"), ("thin argon atmosphere", "Argon")];
const GOODS: [&str; 6] = ["gold", "silver", "tritium", "bertrandite", "indite", "hydrogenfuel"];
const GENERA: [(&str, &str, &str); 4] = [
    ("$Codex_Ent_Bacterial_Genus_Name;", "Bacterium", "$Codex_Ent_Bacterial_01_Name;"),
    ("$Codex_Ent_Stratum_Genus_Name;", "Stratum", "$Codex_Ent_Stratum_02_Name;"),
    ("$Codex_Ent_Osseus_Genus_Name;", "Osseus", "$Codex_Ent_Osseus_01_Name;"),
    ("$Codex_Ent_Tussocks_Genus_Name;", "Tussock", "$Codex_Ent_Tussocks_03_Name;"),
];

struct Out {
    dir: std::path::PathBuf,
    file: Option<std::io::BufWriter<std::fs::File>>,
    in_file: usize,
    written: usize,
    bytes: u64,
    t: i64,
}

impl Out {
    fn stamp(&self) -> String {
        chrono::DateTime::from_timestamp(self.t, 0).map(|d| d.format("%Y-%m-%dT%H:%M:%SZ").to_string()).unwrap_or_default()
    }
    /// One journal line: `fields` is the JSON after the timestamp and event name, without braces.
    fn line(&mut self, event: &str, fields: &str, rng: &mut Rng) {
        if self.file.is_none() || self.in_file >= 4000 {
            self.t += 6 * 3600;
            let name = chrono::DateTime::from_timestamp(self.t, 0).map(|d| d.format("Journal.%Y-%m-%dT%H%M%S.01.log").to_string()).unwrap_or_default();
            self.file = std::fs::File::create(self.dir.join(name)).ok().map(std::io::BufWriter::new);
            self.in_file = 0;
            let stamp = self.stamp();
            self.raw(&format!(r#"{{ "timestamp":"{stamp}", "event":"Fileheader", "part":1, "language":"English/UK", "Odyssey":true, "gameversion":"4.1.2.100", "build":"r312744/r0 " }}"#));
            self.raw(&format!(r#"{{ "timestamp":"{stamp}", "event":"Commander", "FID":"F1234567", "Name":"Synth" }}"#));
            self.raw(&format!(r#"{{ "timestamp":"{stamp}", "event":"LoadGame", "FID":"F1234567", "Commander":"Synth", "Horizons":true, "Odyssey":true, "Ship":"Asp", "Ship_Localised":"Asp Explorer", "ShipID":7, "ShipName":"Audit", "ShipIdent":"AU-01", "FuelLevel":32.0, "FuelCapacity":32.0, "GameMode":"Solo", "Credits":250000000, "Loan":0, "language":"English/UK", "gameversion":"4.1.2.100", "build":"r312744/r0 " }}"#));
        }
        self.t += 1 + rng.below(20) as i64;
        let stamp = self.stamp();
        let sep = if fields.is_empty() { "" } else { ", " };
        self.raw(&format!(r#"{{ "timestamp":"{stamp}", "event":"{event}"{sep}{fields} }}"#));
    }
    fn raw(&mut self, line: &str) {
        if let Some(f) = &mut self.file {
            let _ = writeln!(f, "{line}");
        }
        self.in_file += 1;
        self.written += 1;
        self.bytes += line.len() as u64 + 1;
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let Some(dir) = args.next() else {
        eprintln!("usage: synth_journals <target dir> [events=1000000]");
        std::process::exit(2);
    };
    let events: usize = args.next().and_then(|s| s.parse().ok()).unwrap_or(1_000_000);
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("target dir");
    let mut rng = Rng(0x00E1_17E0);
    // Starts five years back, so the last file is still in the past.
    let mut out = Out { dir, file: None, in_file: 0, written: 0, bytes: 0, t: 1_640_000_000 };
    let (mut systems, mut bodies) = (0u64, 0u64);
    let mut pos = [0.0f64, 0.0, 0.0];
    let mut mission = 900_000_000u64;
    while out.written < events {
        systems += 1;
        let addr = 10_000_000_000 + systems * 4_099;
        let name = format!("Synth {}{}-{} {}{}-{}", (b'A' + (systems % 26) as u8) as char, (b'A' + (systems / 26 % 26) as u8) as char, (b'A' + (systems / 676 % 26) as u8) as char, (b'a' + (systems % 8) as u8) as char, systems / 17_576, systems % 97);
        for p in &mut pos {
            *p += rng.f(-30.0, 30.0);
        }
        let n_bodies = 1 + rng.below(18);
        out.line("StartJump", &format!(r#""JumpType":"Hyperspace", "Taxi":false, "StarSystem":"{name}", "SystemAddress":{addr}, "StarClass":"K""#), &mut rng);
        out.line("FSDJump", &format!(r#""Taxi":false, "Multicrew":false, "StarSystem":"{name}", "SystemAddress":{addr}, "StarPos":[{:.5},{:.5},{:.5}], "SystemAllegiance":"", "SystemEconomy":"$economy_None;", "SystemEconomy_Localised":"None", "SystemSecondEconomy":"$economy_None;", "SystemSecondEconomy_Localised":"None", "SystemGovernment":"$government_None;", "SystemGovernment_Localised":"None", "SystemSecurity":"$GAlAXY_MAP_INFO_state_anarchy;", "SystemSecurity_Localised":"Anarchy", "Population":0, "Body":"{name} A", "BodyID":0, "BodyType":"Star", "JumpDist":{:.3}, "FuelUsed":{:.6}, "FuelLevel":{:.6}"#, pos[0], pos[1], pos[2], rng.f(20.0, 60.0), rng.f(1.0, 5.0), rng.f(10.0, 32.0)), &mut rng);
        out.line("Music", r#""MusicTrack":"Supercruise""#, &mut rng);
        out.line("FuelScoop", &format!(r#""Scooped":{:.6}, "Total":32.000000"#, rng.f(0.5, 5.0)), &mut rng);
        out.line("FSSDiscoveryScan", &format!(r#""Progress":{:.6}, "BodyCount":{n_bodies}, "NonBodyCount":{}, "SystemName":"{name}", "SystemAddress":{addr}"#, rng.f(0.1, 1.0), rng.below(12)), &mut rng);
        out.line("Scan", &format!(r#""ScanType":"AutoScan", "BodyName":"{name} A", "BodyID":0, "StarSystem":"{name}", "SystemAddress":{addr}, "DistanceFromArrivalLS":0.000000, "StarType":"K", "Subclass":{}, "StellarMass":{:.6}, "Radius":{:.6}, "AbsoluteMagnitude":{:.6}, "Age_MY":{}, "SurfaceTemperature":{:.6}, "Luminosity":"V", "RotationPeriod":{:.6}, "AxialTilt":0.000000, "WasDiscovered":{}, "WasMapped":false"#, rng.below(9), rng.f(0.3, 1.2), rng.f(3e8, 8e8), rng.f(4.0, 9.0), rng.below(12_000), rng.f(3000.0, 6000.0), rng.f(1e5, 5e5), rng.below(4) == 0), &mut rng);
        let mut bio: Option<(String, u64)> = None;
        for b in 1..=n_bodies {
            bodies += 1;
            let body = format!("{name} {b}");
            let class = rng.pick(&CLASSES);
            let (atmo, atmo_type) = ATMOS[rng.below(4) as usize];
            let landable = !class.contains("gas giant") && !class.contains("world") && !class.contains("Earthlike");
            out.line("Scan", &format!(r#""ScanType":"Detailed", "BodyName":"{body}", "BodyID":{b}, "Parents":[ {{"Star":0}} ], "StarSystem":"{name}", "SystemAddress":{addr}, "DistanceFromArrivalLS":{:.6}, "TidalLock":false, "TerraformState":"{}", "PlanetClass":"{class}", "Atmosphere":"{atmo}", "AtmosphereType":"{atmo_type}", "Volcanism":"", "MassEM":{:.6}, "Radius":{:.6}, "SurfaceGravity":{:.6}, "SurfaceTemperature":{:.6}, "SurfacePressure":{:.6}, "Landable":{landable}, "Materials":[ {{ "Name":"iron", "Percent":{:.6} }}, {{ "Name":"nickel", "Percent":{:.6} }}, {{ "Name":"sulphur", "Percent":{:.6} }}, {{ "Name":"carbon", "Percent":{:.6} }} ], "Composition":{{ "Ice":0.000000, "Rock":0.670000, "Metal":0.330000 }}, "SemiMajorAxis":{:.6}, "Eccentricity":{:.6}, "OrbitalInclination":{:.6}, "Periapsis":{:.6}, "OrbitalPeriod":{:.6}, "AscendingNode":{:.6}, "MeanAnomaly":{:.6}, "RotationPeriod":{:.6}, "AxialTilt":{:.6}, "WasDiscovered":{}, "WasMapped":false"#, rng.f(5.0, 5000.0), if rng.below(12) == 0 { "Terraformable" } else { "" }, rng.f(0.001, 5.0), rng.f(3e5, 9e6), rng.f(0.3, 30.0), rng.f(50.0, 900.0), rng.f(0.0, 9e4), rng.f(10.0, 25.0), rng.f(5.0, 20.0), rng.f(5.0, 20.0), rng.f(5.0, 20.0), rng.f(1e9, 1e12), rng.f(0.0, 0.3), rng.f(-10.0, 10.0), rng.f(0.0, 360.0), rng.f(1e5, 1e9), rng.f(0.0, 360.0), rng.f(0.0, 360.0), rng.f(1e4, 1e6), rng.f(0.0, 1.0), rng.below(5) == 0), &mut rng);
            if landable && atmo_type != "None" && rng.below(3) == 0 {
                let count = 1 + rng.below(4);
                out.line("FSSBodySignals", &format!(r#""BodyName":"{body}", "BodyID":{b}, "SystemAddress":{addr}, "Signals":[ {{ "Type":"$SAA_SignalType_Biological;", "Type_Localised":"Biological", "Count":{count} }} ]"#), &mut rng);
                bio = Some((body.clone(), b));
            }
            if rng.below(6) == 0 {
                out.line("SAAScanComplete", &format!(r#""BodyName":"{body}", "SystemAddress":{addr}, "BodyID":{b}, "ProbesUsed":{}, "EfficiencyTarget":{}"#, 4 + rng.below(8), 6 + rng.below(4)), &mut rng);
            }
            if rng.below(3) == 0 {
                out.line("ReceiveText", r#""From":"", "Message":"$COMMS_entered:#name=Synth;", "Message_Localised":"Entered channel: Synth", "Channel":"npc""#, &mut rng);
            }
        }
        out.line("FSSAllBodiesFound", &format!(r#""SystemName":"{name}", "SystemAddress":{addr}, "Count":{n_bodies}"#), &mut rng);
        if let Some((body, b)) = bio.filter(|_| rng.below(3) == 0) {
            let (genus, genus_name, species) = GENERA[rng.below(4) as usize];
            out.line("Touchdown", &format!(r#""PlayerControlled":true, "Taxi":false, "Multicrew":false, "StarSystem":"{name}", "SystemAddress":{addr}, "Body":"{body}", "BodyID":{b}, "OnStation":false, "OnPlanet":true, "Latitude":{:.6}, "Longitude":{:.6}"#, rng.f(-80.0, 80.0), rng.f(-180.0, 180.0)), &mut rng);
            for kind in ["Log", "Sample", "Analyse"] {
                out.line("ScanOrganic", &format!(r#""ScanType":"{kind}", "Genus":"{genus}", "Genus_Localised":"{genus_name}", "Species":"{species}", "Species_Localised":"{genus_name} Synth", "SystemAddress":{addr}, "Body":{b}"#), &mut rng);
            }
            out.line("Liftoff", &format!(r#""PlayerControlled":true, "Taxi":false, "Multicrew":false, "StarSystem":"{name}", "SystemAddress":{addr}, "Body":"{body}", "BodyID":{b}, "OnStation":false, "OnPlanet":true, "Latitude":0.000000, "Longitude":0.000000"#), &mut rng);
        }
        // Now and then a stop at a station: a market, a trade, a mission, exploration data sold.
        if systems % 40 == 0 {
            let market = 3_200_000_000 + systems;
            let station = format!("Synth Port {systems}");
            out.line("Docked", &format!(r#""StationName":"{station}", "StationType":"Coriolis", "Taxi":false, "Multicrew":false, "StarSystem":"{name}", "SystemAddress":{addr}, "MarketID":{market}, "StationFaction":{{ "Name":"Synth Faction {}" }}, "StationGovernment":"$government_Democracy;", "StationGovernment_Localised":"Democracy", "StationServices":[ "dock", "autodock", "commodities", "contacts", "exploration", "missions", "outfitting", "rearm", "refuel", "repair", "shipyard" ], "StationEconomy":"$economy_Industrial;", "StationEconomy_Localised":"Industrial", "StationEconomies":[ {{ "Name":"$economy_Industrial;", "Name_Localised":"Industrial", "Proportion":1.000000 }} ], "DistFromStarLS":{:.6}, "LandingPads":{{ "Small":8, "Medium":12, "Large":6 }}"#, systems % 500, rng.f(10.0, 3000.0)), &mut rng);
            let good = rng.pick(&GOODS);
            let price = 1000 + rng.below(50_000);
            out.line("MarketBuy", &format!(r#""MarketID":{market}, "Type":"{good}", "Count":64, "BuyPrice":{price}, "TotalCost":{}"#, price * 64), &mut rng);
            out.line("MarketSell", &format!(r#""MarketID":{market}, "Type":"{good}", "Count":64, "SellPrice":{}, "TotalSale":{}, "AvgPricePaid":{price}"#, price + 900, (price + 900) * 64), &mut rng);
            mission += 1;
            out.line("MissionAccepted", &format!(r#""Faction":"Synth Faction {}", "Name":"Mission_Courier", "LocalisedName":"Courier job", "TargetFaction":"Synth Faction 2", "DestinationSystem":"{name}", "DestinationStation":"{station}", "Expiry":"2030-01-01T00:00:00Z", "Wing":false, "Influence":"+", "Reputation":"+", "Reward":120000, "MissionID":{mission}"#, systems % 500), &mut rng);
            out.line("MissionCompleted", &format!(r#""Faction":"Synth Faction {}", "Name":"Mission_Courier_name", "LocalisedName":"Courier job", "MissionID":{mission}, "TargetFaction":"Synth Faction 2", "DestinationSystem":"{name}", "DestinationStation":"{station}", "Reward":120000, "FactionEffects":[  ]"#, systems % 500), &mut rng);
            out.line("MultiSellExplorationData", &format!(r#""Discovered":[ {{ "SystemName":"{name}", "NumBodies":{n_bodies} }} ], "BaseValue":{}, "Bonus":{}, "TotalEarnings":{}"#, 250_000 + rng.below(4_000_000), rng.below(900_000), 300_000 + rng.below(5_000_000)), &mut rng);
            out.line("Undocked", &format!(r#""StationName":"{station}", "StationType":"Coriolis", "MarketID":{market}, "Taxi":false, "Multicrew":false"#), &mut rng);
        }
    }
    if let Some(mut f) = out.file.take() {
        let _ = f.flush();
    }
    println!("{} events, {systems} systems, {bodies} bodies, {:.1} MB in {}", out.written, out.bytes as f64 / 1e6, out.dir.display());
}
