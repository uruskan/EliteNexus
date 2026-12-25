//! Persists each commander's active planner/tour route in `nexus-data/routes.json` so a plotted route
//! survives restarts (GitHub #54). Writes atomically (`routes.json.tmp` -> `routes.json`) and never panics
//! on missing or corrupt files.

use super::{PlannedRoute, Waypoint};
use nexus_journal::Timestamp;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

const FILE: &str = "routes.json";
const TMP: &str = "routes.json.tmp";

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct SavedRoutes {
    version: u32,
    routes: BTreeMap<String, SavedRoute>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct SavedRoute {
    kind: String,
    summary: String,
    web_url: String,
    waypoints: Vec<SavedWaypoint>,
    how: String,
    plotted: i64,
    fuel: Option<f64>,
    done: usize,
    at: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct SavedWaypoint {
    system: String,
    pos: Option<[f64; 3]>,
    star_class: Option<String>,
    jumps: u32,
    neutron: bool,
    refuel: bool,
    scoopable: Option<bool>,
    value: Option<u64>,
    note: String,
}

/// Maps saved kind strings back to the static strings used across Navigation.
fn static_kind(s: &str) -> &'static str {
    match s {
        "Neutron" => "Neutron",
        "Exact" => "Exact",
        "Carrier" => "Carrier",
        "Squadron carrier" => "Squadron carrier",
        "Road to Riches" => "Road to Riches",
        "Exobiology" => "Exobiology",
        "Mining" => "Mining",
        "Shopping" => "Shopping",
        "Tour" => "Tour",
        _ => "Route",
    }
}

impl From<&Waypoint> for SavedWaypoint {
    fn from(w: &Waypoint) -> Self {
        SavedWaypoint {
            system: w.system.clone(),
            pos: w.pos,
            star_class: w.star_class.clone(),
            jumps: w.jumps,
            neutron: w.neutron,
            refuel: w.refuel,
            scoopable: w.scoopable,
            value: w.value,
            note: w.note.clone(),
        }
    }
}

impl From<SavedWaypoint> for Waypoint {
    fn from(w: SavedWaypoint) -> Self {
        Waypoint {
            system: w.system,
            pos: w.pos,
            star_class: w.star_class,
            jumps: w.jumps,
            neutron: w.neutron,
            refuel: w.refuel,
            scoopable: w.scoopable,
            value: w.value,
            note: w.note,
        }
    }
}

impl From<&PlannedRoute> for SavedRoute {
    fn from(r: &PlannedRoute) -> Self {
        SavedRoute {
            kind: r.kind.to_string(),
            summary: r.summary.clone(),
            web_url: r.web_url.clone(),
            waypoints: r.waypoints.iter().map(SavedWaypoint::from).collect(),
            how: r.how.clone(),
            plotted: r.plotted.0,
            fuel: r.fuel,
            done: r.done,
            at: r.at.clone(),
        }
    }
}

impl From<SavedRoute> for PlannedRoute {
    fn from(r: SavedRoute) -> Self {
        let waypoints: Vec<Waypoint> = r.waypoints.into_iter().map(Waypoint::from).collect();
        let done = r.done.min(waypoints.len());
        PlannedRoute {
            kind: static_kind(&r.kind),
            summary: r.summary,
            web_url: r.web_url,
            waypoints,
            how: r.how,
            plotted: Timestamp(r.plotted),
            fuel: r.fuel,
            done,
            at: r.at,
        }
    }
}

/// Loads saved routes per commander from `data_dir/routes.json`. Missing or unreadable files return an empty map.
pub(super) fn load(data_dir: &Path) -> BTreeMap<String, PlannedRoute> {
    let path = data_dir.join(FILE);
    let Ok(text) = std::fs::read_to_string(&path) else {
        return BTreeMap::new();
    };
    let parsed: SavedRoutes = match serde_json::from_str(&text) {
        Ok(p) => p,
        Err(e) => {
            tracing::warn!(error = %e, path = %path.display(), "ignoring unreadable saved routes");
            return BTreeMap::new();
        }
    };
    parsed
        .routes
        .into_iter()
        .filter(|(k, r)| !k.is_empty() && !r.waypoints.is_empty())
        .map(|(k, r)| (k, PlannedRoute::from(r)))
        .filter(|(_, r)| !r.complete())
        .collect()
}

/// Saves every commander's unfinished route atomically to `data_dir/routes.json`.
pub(super) fn save(data_dir: &Path, routes: &BTreeMap<String, &PlannedRoute>) {
    let saved = SavedRoutes {
        version: 1,
        routes: routes
            .iter()
            .filter(|(k, r)| !k.is_empty() && !r.waypoints.is_empty() && !r.complete())
            .map(|(k, r)| (k.clone(), SavedRoute::from(*r)))
            .collect(),
    };
    let path = data_dir.join(FILE);
    if saved.routes.is_empty() {
        let _ = std::fs::remove_file(&path);
        return;
    }
    let Ok(json) = serde_json::to_string_pretty(&saved) else { return };
    if let Err(e) = std::fs::create_dir_all(data_dir) {
        tracing::warn!(error = %e, "could not create data dir for routes.json");
        return;
    }
    let tmp = data_dir.join(TMP);
    if let Err(e) = std::fs::write(&tmp, json) {
        tracing::warn!(error = %e, "could not write routes.json.tmp");
        return;
    }
    if let Err(e) = std::fs::rename(&tmp, &path) {
        // On Windows rename can fail if destination exists on older filesystems; remove and retry once.
        let _ = std::fs::remove_file(&path);
        if let Err(e2) = std::fs::rename(&tmp, &path) {
            tracing::warn!(error = %e, retry = %e2, "could not replace routes.json");
            let _ = std::fs::remove_file(&tmp);
        }
    }
}

/// Cheap fingerprint of every active/parked route so the app writes only when routes or progress actually change.
pub(super) fn fingerprint(owner: Option<&str>, planned: Option<&PlannedRoute>, parked: &BTreeMap<String, PlannedRoute>) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = rustc_hash::FxHasher::default();
    let hash_route = |h: &mut rustc_hash::FxHasher, k: &str, r: &PlannedRoute| {
        k.hash(h);
        r.kind.hash(h);
        r.summary.hash(h);
        r.plotted.0.hash(h);
        r.done.hash(h);
        r.at.hash(h);
        r.waypoints.len().hash(h);
        if let Some(first) = r.waypoints.first() {
            first.system.hash(h);
        }
        if let Some(last) = r.waypoints.last() {
            last.system.hash(h);
        }
    };
    if let (Some(k), Some(r)) = (owner, planned)
        && !r.complete()
    {
        hash_route(&mut h, k, r);
    }
    for (k, r) in parked {
        if !r.complete() {
            hash_route(&mut h, k, r);
        }
    }
    h.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_route() -> PlannedRoute {
        let wps = vec![
            Waypoint { system: "Sol".into(), pos: Some([0.0, 0.0, 0.0]), star_class: Some("G".into()), jumps: 0, neutron: false, refuel: true, scoopable: Some(true), value: None, note: String::new() },
            Waypoint { system: "Colonia".into(), pos: Some([-9530.5, -910.28, 19808.12]), star_class: Some("N".into()), jumps: 42, neutron: true, refuel: false, scoopable: Some(false), value: Some(1_500_000), note: "ELW".into() },
        ];
        PlannedRoute::new("Exact", "Sol to Colonia".into(), "https://spansh.co.uk/exact-plotter/results/abc".into(), wps)
            .planned_as("Plotted at 72.4 ly".into())
            .with_fuel(128.5)
    }

    #[test]
    fn round_trip_and_corrupt_file_resilience() {
        let dir = std::env::temp_dir().join(format!("nexus-routes-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");

        let mut r = sample_route();
        r.advance("Sol");
        assert_eq!(r.reached(), 1);
        let mut map = BTreeMap::new();
        map.insert("F12345".to_string(), &r);
        save(&dir, &map);

        let loaded = load(&dir);
        let back = loaded.get("F12345").expect("restored route");
        assert_eq!(back.kind, "Exact");
        assert_eq!(back.summary, "Sol to Colonia");
        assert_eq!(back.how, "Plotted at 72.4 ly");
        assert_eq!(back.fuel, Some(128.5));
        assert_eq!(back.reached(), 1);
        assert_eq!(back.remaining().len(), 1);
        assert_eq!(back.remaining()[0].system, "Colonia");

        // Clearing removes routes.json cleanly.
        save(&dir, &BTreeMap::new());
        assert!(!dir.join(FILE).exists());
        assert!(load(&dir).is_empty());

        // Corrupt JSON never panics.
        std::fs::write(dir.join(FILE), "{not json").expect("write");
        assert!(load(&dir).is_empty());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
