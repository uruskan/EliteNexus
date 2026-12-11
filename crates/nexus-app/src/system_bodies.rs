//! The planets and moons known in a system before the commander scans them: the galaxy database (the commander's
//! journal and EDDN), Spansh's dump of the system and the commander's own scans, merged per body, with the species
//! likely to grow there and whether anybody has set foot on them. The assistant's `system_bodies` tool shapes the
//! result into JSON; Exploration › Current system lists it on arrival ([`survey`]).
//!
//! Spansh and the archived EDDN scans (EDGalaxyData) are asked over the network and block: call from a worker thread.

use crate::ai_tools::{SPANSH_TIMEOUT, STANDARD_ATM, STANDARD_G, journal_planet_class, journal_star_type, parent_ref};
use nexus_data::bio_predict::{self as bp, BodyFacts, ParentRef, Prediction, SystemStar, StarFacts};
use nexus_galaxy::{BodyInfo, BodyUpdate, GalaxyDb, Ingest, Seen, Source};
use nexus_model::exploration::{Body as OwnBody, SystemScan};
use nexus_spansh::{Spansh, dump};
use parking_lot::Mutex;
use serde_json::Value;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};
use tokio::runtime::Handle;

const SPANSH_CACHE_TTL: Duration = Duration::from_secs(600);

/// Recently fetched Spansh dumps (the model often asks about the same system twice).
static SPANSH_SYSTEMS: Mutex<Vec<(u64, Instant, Arc<SpanshSystem>)>> = Mutex::new(Vec::new());

/// Footfall lookups in EDGalaxyData's EDDN index (archived EDDN messages per body), made on demand by
/// `system_bodies` for biology bodies whose footfall is unknown locally. It is a Patreon-funded
/// service without published limits, so: a few bodies per call, one request at a time, a day's
/// cache. Store `false` to switch the lookups off (e.g. from a setting); off in unit tests.
pub(crate) static ONLINE_FOOTFALL_LOOKUP: AtomicBool = AtomicBool::new(!cfg!(test));
/// Held during each EDGalaxyData request: Ask and an AI agent never ask it at the same time.
static EDGD_ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
const EDGD_URL: &str = "https://edgalaxydata.space/eddn-lookup-v2";
/// `WasFootfalled` first appears in EDDN scans with game 4.2.1.0, on 2025-09-29.
const FOOTFALL_KEY_SINCE: &str = "2025-09-29T00:00:00Z";
const LOOKUPS_PER_CALL: usize = 6;
/// Archived scans fetched per body at most (the newest that can carry the flag).
const EXTRACTS_PER_BODY: usize = 2;
const LOOKUP_AGAIN_AFTER_S: i64 = 86_400;
const LOOKUP_BUDGET: Duration = Duration::from_secs(20);
/// Uploaders that strip `WasFootfalled` (lower-case parts of `softwareName`).
const STRIPS_FOOTFALL: [&str; 4] = ["eddiscovery", "eddlite", "materials helper", "edomh"];
/// Odyssey's launch, 2021-05-19 (unix seconds): on-foot play, and so footfall, began then.
const ODYSSEY_LAUNCH: i64 = 1_621_382_400;

/// HTTP client for EDGalaxyData (TLS 1.3 only: rustls handles it, Windows 10's Schannel can't).
pub(crate) static EDGD_HTTP: LazyLock<Option<reqwest::Client>> = LazyLock::new(|| {
    reqwest::Client::builder()
        .user_agent(concat!("EliteNexus/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(8))
        .build()
        .inspect_err(|e| tracing::warn!("EDGalaxyData client: {e}"))
        .ok()
});

/// The planets and moons of a Spansh system dump, in journal terms.
#[derive(Debug, Clone)]
pub(crate) struct SpanshSystem {
    pub(crate) name: String,
    pub(crate) population: Option<u64>,
    pub(crate) pos: [f64; 3],
    pub(crate) bodies: Vec<SpanshBody>,
}

#[derive(Debug, Clone)]
pub(crate) struct SpanshBody {
    pub(crate) body_id: u32,
    pub(crate) name: String,
    /// Journal `PlanetClass`.
    pub(crate) class: Option<String>,
    pub(crate) landable: bool,
    pub(crate) distance_ls: Option<f64>,
    /// Standard g.
    pub(crate) gravity_g: Option<f64>,
    pub(crate) temperature_k: Option<f64>,
    /// Spansh's text ("Thin Carbon dioxide").
    pub(crate) atmosphere: Option<String>,
    /// Journal style ("minor rocky magma volcanism").
    pub(crate) volcanism: Option<String>,
    pub(crate) terraform: Option<String>,
    pub(crate) bio: u32,
    pub(crate) geo: u32,
    pub(crate) genera: Vec<String>,
    /// Newest data Spansh has on the body (unix seconds).
    pub(crate) updated_unix: Option<i64>,
    /// Prediction input (without the region, which comes from elsewhere).
    pub(crate) facts: BodyFacts,
}

impl SpanshSystem {
    fn from_dump(d: &dump::System) -> SpanshSystem {
        let stars: Vec<SystemStar> = d
            .bodies
            .iter()
            .filter(|b| b.is_star())
            .filter_map(|b| {
                Some(SystemStar {
                    body_id: b.body_id?,
                    parent: b.parents.first().map(parent_ref),
                    distance_ls: b.distance_to_arrival.unwrap_or(0.0),
                    facts: StarFacts {
                        star_type: journal_star_type(b.sub_type.as_deref()?)?,
                        luminosity: b.luminosity.clone(),
                        subclass: b.spectral_class.as_deref().and_then(|c| c.chars().last()?.to_digit(10)),
                    },
                })
            })
            .collect();
        let planets: Vec<&dump::Body> = d.bodies.iter().filter(|b| b.body_type.as_deref() == Some("Planet")).collect();
        let classes: Vec<String> = planets.iter().filter_map(|b| b.sub_type.as_deref().map(journal_planet_class)).collect();
        let pos = [d.coords.x, d.coords.y, d.coords.z];
        let bodies = planets
            .iter()
            .filter_map(|b| {
                let body_id = b.body_id.or_else(|| u32::try_from(b.id64 >> 55).ok().filter(|_| b.id64 > 0))?;
                let class = b.sub_type.as_deref().map(journal_planet_class);
                let volcanism = b
                    .volcanism_type
                    .as_deref()
                    .map(str::trim)
                    .filter(|v| !v.is_empty() && !v.eq_ignore_ascii_case("No volcanism"))
                    .map(|v| format!("{} volcanism", v.to_ascii_lowercase()));
                let (bio, geo) = (b.signal_count("Biological"), b.signal_count("Geological"));
                let parents: Vec<ParentRef> = b.parents.iter().map(parent_ref).collect();
                let facts = BodyFacts {
                    planet_class: class.clone().unwrap_or_default(),
                    atmosphere: b.atmosphere_type.clone(),
                    atmosphere_composition: b.atmosphere_composition.iter().map(|(g, p)| (g.replace(' ', ""), *p)).collect(),
                    gravity_g: b.gravity.map(|g| g * STANDARD_G / bp::JOURNAL_G_MS2),
                    temperature_k: b.surface_temperature,
                    pressure_atm: b.surface_pressure.map(|p| p * STANDARD_ATM / bp::JOURNAL_ATM_PA),
                    volcanism: volcanism.clone(),
                    landable: b.is_landable == Some(true),
                    materials: b.materials.iter().map(|(m, p)| (m.to_ascii_lowercase(), *p)).collect(),
                    parent_stars: bp::resolve_parent_stars(&parents, &stars),
                    distance_from_arrival_ls: b.distance_to_arrival.unwrap_or(0.0),
                    system_name: d.name.clone(),
                    star_pos: Some(pos),
                    bio_signal_count: (bio > 0).then_some(bio),
                    system_stars: stars.iter().map(|s| s.facts.clone()).collect(),
                    system_body_classes: classes.clone(),
                    orbital_period_s: b.orbital_period.map(|days| days * 86_400.0),
                    ..BodyFacts::default()
                };
                Some(SpanshBody {
                    body_id,
                    name: b.name.clone(),
                    class,
                    landable: b.is_landable == Some(true),
                    distance_ls: b.distance_to_arrival,
                    gravity_g: b.gravity,
                    temperature_k: b.surface_temperature,
                    atmosphere: b.atmosphere_type.clone().filter(|t| !t.eq_ignore_ascii_case("No atmosphere")),
                    volcanism,
                    terraform: b.terraforming_state.clone().filter(|t| nexus_galaxy::is_terraformable(Some(t))),
                    bio,
                    geo,
                    genera: b.signals.as_ref().map(|s| s.genuses.clone()).unwrap_or_default(),
                    updated_unix: [b.update_time.as_deref(), b.signals.as_ref().and_then(|s| s.update_time.as_deref())]
                        .into_iter()
                        .flatten()
                        .chain(b.timestamps.values().map(String::as_str))
                        .filter_map(nexus_spansh::parse_timestamp)
                        .max(),
                    facts,
                })
            })
            .collect();
        SpanshSystem { name: d.name.clone(), population: d.population, pos, bodies }
    }
}

/// One planet or moon as known from the galaxy database (footfall, discovery, signals: EDDN and the
/// commander's journal), Spansh (physics, signals, parent stars) and the commander's own scans.
pub(crate) struct Planet<'a> {
    pub(crate) id: u32,
    pub(crate) db: Option<&'a BodyInfo>,
    pub(crate) sp: Option<&'a SpanshBody>,
    pub(crate) own: Option<&'a OwnBody>,
}

impl Planet<'_> {
    pub(crate) fn known_name(&self) -> Option<String> {
        self.db
            .and_then(|d| d.name.clone())
            .or_else(|| self.sp.map(|s| s.name.clone()))
            .or_else(|| self.own.map(|o| o.name.clone()))
            .filter(|n| !n.is_empty())
    }

    pub(crate) fn name(&self) -> String {
        self.known_name().unwrap_or_else(|| format!("body {}", self.id))
    }

    pub(crate) fn own_scan(&self) -> Option<&OwnBody> {
        self.own.filter(|o| o.has_scan)
    }

    pub(crate) fn class(&self) -> Option<String> {
        self.db
            .and_then(|d| d.planet_class.clone())
            .or_else(|| self.own_scan().and_then(|o| o.planet_class.clone()))
            .or_else(|| self.sp.and_then(|s| s.class.clone()))
    }

    pub(crate) fn landable(&self) -> Option<bool> {
        self.db.and_then(|d| d.landable).or_else(|| self.own_scan().map(|o| o.landable)).or_else(|| self.sp.map(|s| s.landable))
    }

    pub(crate) fn terraform(&self) -> Option<String> {
        self.db
            .and_then(|d| d.terraform_state.clone())
            .or_else(|| self.own_scan().and_then(|o| o.terraform_state.clone()))
            .or_else(|| self.sp.and_then(|s| s.terraform.clone()))
            .filter(|t| nexus_galaxy::is_terraformable(Some(t)))
    }

    /// Signals found by anyone.
    pub(crate) fn bio(&self) -> u32 {
        let db = self.db.and_then(|d| d.bio_signals).unwrap_or(0);
        db.max(self.own.map_or(0, |o| o.bio_signals)).max(self.sp.map_or(0, |s| s.bio))
    }

    pub(crate) fn geo(&self) -> u32 {
        let db = self.db.and_then(|d| d.geo_signals).unwrap_or(0);
        db.max(self.own.map_or(0, |o| o.geo_signals)).max(self.sp.map_or(0, |s| s.geo))
    }

    /// Genera revealed by a DSS scan (codex symbols or English names).
    pub(crate) fn genera(&self) -> Vec<String> {
        [
            self.db.map(|d| d.genera.clone()),
            self.own.map(|o| o.genera_for_prediction()),
            self.sp.map(|s| s.genera.clone()),
        ]
        .into_iter()
        .flatten()
        .find(|g| !g.is_empty())
        .unwrap_or_default()
    }

    /// Distance from the arrival star, ls.
    fn distance_ls(&self) -> Option<f64> {
        self.sp.and_then(|s| s.distance_ls).or_else(|| self.db.and_then(|d| d.distance_ls)).or_else(|| self.own_scan().map(|o| o.distance_ls))
    }

    fn notable(&self) -> bool {
        self.class().is_some_and(|c| nexus_galaxy::is_notable_class(&c)) || self.terraform().is_some()
    }

    fn relevant(&self) -> bool {
        self.landable() == Some(true) || self.bio() > 0 || self.geo() > 0 || self.notable()
    }
}

/// Footfall of one body, from the best source that knows it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Footfall {
    /// First footfall is impossible in populated systems (the game's flag stays false there).
    Populated,
    /// The game's `WasFootfalled` as observed: our journal or EDDN (galaxy database), an archive lookup.
    Known { seen: Seen, source: Source },
    /// The commander disembarked there (own scans; no time recorded).
    Landed,
    /// The commander took the first footfall: their first scan said nobody had landed, then they did
    /// (unix seconds when that was first seen; 0 = unknown).
    Yours { at: i64 },
    /// Spansh's newest data on the body predates Odyssey (unix seconds of it).
    PreOdyssey { last: i64 },
    Unknown,
}

impl Footfall {
    /// Steps 1-3: populated system; the galaxy database (our journal, authoritative, and EDDN);
    /// else the commander's own scans.
    pub(crate) fn local(p: &Planet, populated: bool) -> Footfall {
        if populated {
            return Footfall::Populated;
        }
        // The commander's first scan of the body (the model keeps the first one) and their landing.
        let first_scan_unclaimed = p.own.is_some_and(|o| o.was_footfalled == Some(false));
        let you_landed = p.own.is_some_and(|o| o.footfall);
        if let Some(d) = p.db
            && let Some(seen) = d.was_footfalled
        {
            if seen.value && first_scan_unclaimed && you_landed {
                return Footfall::Yours { at: seen.at_unix };
            }
            return Footfall::Known { seen, source: d.footfall_source.unwrap_or_default() };
        }
        match p.own {
            Some(_) if you_landed && first_scan_unclaimed => Footfall::Yours { at: 0 },
            Some(_) if you_landed => Footfall::Landed,
            Some(o) => o.was_footfalled.map_or(Footfall::Unknown, |value| Footfall::Known { seen: Seen { value, at_unix: o.scanned.0 }, source: Source::Journal }),
            None => Footfall::Unknown,
        }
    }

    /// Step 5, a rule of thumb: nobody has sent Spansh anything about the body since Odyssey
    /// brought on-foot play, so probably nobody has walked on it.
    pub(crate) fn pre_odyssey(p: &Planet) -> Footfall {
        let seen_since = p.db.is_some_and(|d| d.updated_unix >= ODYSSEY_LAUNCH) || p.own.is_some();
        match p.sp.and_then(|s| s.updated_unix) {
            Some(last) if last < ODYSSEY_LAUNCH && !seen_since => Footfall::PreOdyssey { last },
            _ => Footfall::Unknown,
        }
    }

    /// Whether somebody else had set foot there before the commander could (the first-logged bonus
    /// heuristic).
    pub(crate) fn footfalled(self) -> Option<bool> {
        match self {
            Footfall::Known { seen, .. } => Some(seen.value),
            Footfall::Landed => Some(true),
            Footfall::Yours { .. } | Footfall::PreOdyssey { .. } => Some(false),
            Footfall::Populated | Footfall::Unknown => None,
        }
    }
}

/// Footfall of one body in archived EDDN messages (EDGalaxyData's EDDN index, messages since the flag
/// exists): the newest `ScanOrganic` (somebody was on foot there with a genetic sampler) or the newest
/// `Scan` that kept `WasFootfalled`, as an observation to merge. `Ok(None)`: nothing usable;
/// `Err`: the service didn't answer.
pub(crate) async fn archive_footfall(http: &reqwest::Client, system_id64: u64, body_id: u32) -> Result<Option<BodyUpdate>, String> {
    let url = format!("{EDGD_URL}/bodies/{system_id64}/{body_id}?minDate={FOOTFALL_KEY_SINCE}&limitMatches=5");
    let list = get_json(http, &url).await?;
    let mut matches: Vec<(i64, &Value)> = list
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|b| b.get("Matches").and_then(Value::as_array).into_iter().flatten())
        .filter_map(|m| Some((nexus_spansh::parse_timestamp(m.get("Timestamp")?.as_str()?)?, m)))
        .collect();
    matches.sort_by_key(|m| std::cmp::Reverse(m.0));
    let mut fetched = 0;
    for (ts, m) in matches {
        let text = |k: &str| m.get(k).and_then(Value::as_str).unwrap_or_default();
        let event = text("EventType");
        if event.eq_ignore_ascii_case("ScanOrganic") {
            return Ok(Some(BodyUpdate { system_id64, body_id, was_footfalled: Some(true), timestamp: ts, source: Source::EddnArchive, ..BodyUpdate::default() }));
        }
        let software = text("SoftwareName").to_ascii_lowercase();
        if !event.eq_ignore_ascii_case("Scan") || STRIPS_FOOTFALL.iter().any(|s| software.contains(s)) || !carries_footfall(text("GameVersion")) {
            continue;
        }
        let extract = text("Extract");
        if !extract.starts_with(EDGD_URL) {
            continue;
        }
        if fetched == EXTRACTS_PER_BODY {
            break;
        }
        fetched += 1;
        let envelope = get_json(http, extract).await?;
        let scan = Ingest::from_eddn(&envelope).into_iter().find_map(|i| match i {
            Ingest::Body(b) if b.system_id64 == system_id64 && b.body_id == body_id && b.was_footfalled.is_some() => Some(b),
            _ => None,
        });
        if let Some(mut b) = scan {
            b.source = Source::EddnArchive;
            return Ok(Some(b));
        }
    }
    Ok(None)
}

async fn get_json(http: &reqwest::Client, url: &str) -> Result<Value, String> {
    let resp = http.get(url).send().await.map_err(|e| e.to_string())?;
    resp.error_for_status().map_err(|e| e.to_string())?.json::<Value>().await.map_err(|e| e.to_string())
}

/// A journal game version that writes `WasFootfalled` (4.2.1 or newer); unparsable ones get a try.
pub(crate) fn carries_footfall(game_version: &str) -> bool {
    let v: Vec<u32> = game_version.split('.').map_while(|p| p.trim().parse().ok()).take(3).collect();
    v.len() < 2 || v >= vec![4, 2, 1]
}

/// What the predictions (and `system_bodies`' reply) need to know about the system.
pub(crate) struct PlanetCtx<'a> {
    pub(crate) system: &'a str,
    pub(crate) pos: Option<[f64; 3]>,
    pub(crate) region: Option<&'a str>,
    pub(crate) populated: bool,
    pub(crate) own: Option<&'a SystemScan>,
}

/// Likely species of a bio body: the commander's own predictions when they scanned it, else the
/// prediction engine fed from Spansh (parent stars, materials) or the galaxy database.
pub(crate) fn predictions(p: &Planet, ctx: &PlanetCtx) -> Vec<Prediction> {
    let bio = p.bio();
    if bio == 0 {
        return Vec::new();
    }
    if let Some(o) = p.own
        && !o.predictions.is_empty()
    {
        return o.predictions.clone();
    }
    let facts = if let Some(s) = p.sp {
        let mut f = s.facts.clone();
        // the journal's exact atmosphere type beats parsing Spansh's text
        if let Some(t) = p.db.and_then(|d| d.atmosphere_type.clone()) {
            f.atmosphere_type = Some(t);
        }
        Some(f)
    } else if let Some(d) = p.db.filter(|d| d.planet_class.is_some()) {
        Some(BodyFacts {
            planet_class: d.planet_class.clone().unwrap_or_default(),
            atmosphere_type: d.atmosphere_type.clone(),
            atmosphere: d.atmosphere.clone(),
            gravity_g: d.gravity_g.map(|g| g * STANDARD_G / bp::JOURNAL_G_MS2),
            temperature_k: d.temperature_k,
            pressure_atm: d.pressure_atm.map(|x| x * STANDARD_ATM / bp::JOURNAL_ATM_PA),
            volcanism: d.volcanism.clone(),
            distance_from_arrival_ls: d.distance_ls.unwrap_or(0.0),
            system_name: ctx.system.to_string(),
            star_pos: ctx.pos,
            ..BodyFacts::default()
        })
    } else {
        p.own.zip(ctx.own).and_then(|(o, sys)| nexus_model::exploration::body_facts(o, sys, None))
    };
    let Some(mut facts) = facts else { return Vec::new() };
    facts.landable = true; // biology needs a surface
    facts.bio_signal_count = Some(bio);
    if facts.region.is_none() {
        facts.region = ctx.region.map(str::to_string);
    }
    bp::predict(&facts, &p.genera())
}

/// Why Spansh gave no dump of a system.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum NoDump {
    /// Spansh doesn't know the system: nobody has sent it anything about it.
    Unknown(String),
    /// Spansh didn't answer, or not in time.
    Failed(String),
}

/// Spansh's dump of a system in planet form, cached for a few minutes.
pub(crate) fn spansh_system(spansh: &Spansh, rt: &Handle, id64: u64) -> Result<Arc<SpanshSystem>, String> {
    spansh_dump(spansh, rt, id64).map_err(|e| match e {
        NoDump::Unknown(text) | NoDump::Failed(text) => text,
    })
}

/// [`spansh_system`], telling a system Spansh doesn't know from Spansh not answering.
fn spansh_dump(spansh: &Spansh, rt: &Handle, id64: u64) -> Result<Arc<SpanshSystem>, NoDump> {
    {
        let mut cache = SPANSH_SYSTEMS.lock();
        cache.retain(|(_, t, _)| t.elapsed() < SPANSH_CACHE_TTL);
        if let Some((_, _, s)) = cache.iter().find(|(id, _, _)| *id == id64) {
            return Ok(s.clone());
        }
    }
    let dumped = rt
        .block_on(async { tokio::time::timeout(SPANSH_TIMEOUT, spansh.dump(id64)).await })
        .map_err(|_| NoDump::Failed("no answer in time".to_string()))?
        .map_err(|e| match e {
            nexus_spansh::Error::NotFound { .. } => NoDump::Unknown(e.to_string()),
            e => NoDump::Failed(e.to_string()),
        })?;
    let sys = Arc::new(SpanshSystem::from_dump(&dumped));
    let mut cache = SPANSH_SYSTEMS.lock();
    cache.push((id64, Instant::now(), sys.clone()));
    if cache.len() > 8 {
        cache.remove(0);
    }
    Ok(sys)
}

/// One entry per body id, from whichever sources know it: the planets and moons worth describing (landable,
/// with signals, or a notable or terraformable world).
pub(crate) fn planets<'a>(rows: &'a [BodyInfo], spansh: Option<&'a SpanshSystem>, own: Option<&'a SystemScan>) -> Vec<Planet<'a>> {
    let mut ids: Vec<u32> = rows.iter().map(|b| b.body_id).collect();
    ids.extend(spansh.iter().flat_map(|s| s.bodies.iter().map(|b| b.body_id)));
    ids.extend(own.iter().flat_map(|s| s.bodies.keys().copied()));
    ids.sort_unstable();
    ids.dedup();
    ids.into_iter()
        .map(|id| Planet {
            id,
            db: rows.iter().find(|b| b.body_id == id),
            sp: spansh.and_then(|s| s.bodies.iter().find(|b| b.body_id == id)),
            own: own.and_then(|s| s.bodies.get(&id)).filter(|b| b.kind == nexus_model::exploration::BodyKind::Planet || b.bio_signals > 0),
        })
        .filter(|p| p.db.is_some() || p.sp.is_some() || p.own.is_some())
        .filter(Planet::relevant)
        .collect()
}

/// Footfall of the planets, best source first: populated system, our journal / EDDN (galaxy database), archived
/// EDDN messages online (on demand, the most valuable `preds` first), Spansh having only pre-Odyssey data, else
/// unknown. Returns it with the number of bodies looked up online.
pub(crate) fn footfall(db: Option<&GalaxyDb>, rt: &Handle, system_id64: u64, shown: &[&Planet], preds: &[Vec<Prediction>], populated: bool) -> (Vec<Footfall>, usize) {
    let mut footfall: Vec<Footfall> = shown.iter().map(|p| Footfall::local(p, populated)).collect();
    let looked_up = lookup_footfall(db, rt, system_id64, shown, preds, &mut footfall);
    for (p, f) in shown.iter().zip(footfall.iter_mut()) {
        if matches!(f, Footfall::Unknown) {
            *f = Footfall::pre_odyssey(p);
        }
    }
    (footfall, looked_up)
}

/// Footfall step 4: archived EDDN scans (EDGalaxyData) for the most valuable shown biology bodies
/// whose footfall is still unknown, a few per call, one at a time. Every answer is cached in the
/// galaxy database (also "nothing found"), so a body is not asked about again within a day;
/// failures leave it unknown. Returns the number of bodies looked up.
fn lookup_footfall(db: Option<&GalaxyDb>, rt: &Handle, system_id64: u64, shown: &[&Planet], preds: &[Vec<Prediction>], footfall: &mut [Footfall]) -> usize {
    // Without the database there is no cache, and the service would be asked again every time.
    if !ONLINE_FOOTFALL_LOOKUP.load(Ordering::Relaxed) || db.is_none() {
        return 0;
    }
    let Some(http) = EDGD_HTTP.as_ref() else { return 0 };
    let now = nexus_journal::Timestamp::now().0;
    let mut order: Vec<usize> = (0..shown.len())
        .filter(|&i| matches!(footfall[i], Footfall::Unknown) && shown[i].bio() > 0 && shown[i].landable() != Some(false))
        .filter(|&i| shown[i].db.and_then(|d| d.checked_online_unix).is_none_or(|t| now - t >= LOOKUP_AGAIN_AFTER_S))
        .collect();
    order.sort_by_key(|&i| std::cmp::Reverse(preds[i].iter().map(|p| bp::expected_value(p, false)).sum::<i64>()));
    order.truncate(LOOKUPS_PER_CALL);
    let started = Instant::now();
    let mut done = 0;
    for i in order {
        if started.elapsed() > LOOKUP_BUDGET {
            break;
        }
        let p = shown[i];
        // One request at a time across Ask and AI agents too.
        let one = EDGD_ONE_AT_A_TIME.lock();
        let asked = rt.block_on(archive_footfall(http, system_id64, p.id));
        drop(one);
        let found = match asked {
            Ok(found) => found,
            Err(e) => {
                // unreachable or failing: don't keep knocking
                tracing::debug!("EDGalaxyData footfall lookup failed: {e}");
                break;
            }
        };
        done += 1;
        let mut update = found.unwrap_or_else(|| BodyUpdate { system_id64, body_id: p.id, source: Source::EddnArchive, ..BodyUpdate::default() });
        update.checked_online = Some(now);
        if update.name.is_none() {
            update.name = p.known_name();
        }
        if let Some(value) = update.was_footfalled {
            footfall[i] = Footfall::Known { seen: Seen { value, at_unix: update.timestamp }, source: Source::EddnArchive };
        }
        if let Some(db) = db {
            db.ingest(Ingest::Body(update));
        }
    }
    done
}

/// One planet or moon of a [`Survey`], as the Exploration page shows it.
#[derive(Debug, Clone)]
pub(crate) struct KnownPlanet {
    pub(crate) id: u32,
    pub(crate) name: String,
    /// Journal `PlanetClass`.
    pub(crate) class: Option<String>,
    pub(crate) distance_ls: Option<f64>,
    pub(crate) landable: Option<bool>,
    pub(crate) terraformable: bool,
    pub(crate) bio: u32,
    pub(crate) geo: u32,
    /// The likeliest species of each genus, the likeliest first, four at most.
    pub(crate) species: Vec<Prediction>,
    /// What its species are likely to pay together, with the first-logged bonus when `bonus`.
    pub(crate) expected_cr: i64,
    pub(crate) bonus: bool,
    pub(crate) footfall: Footfall,
}

/// The planets and moons known in a system before the commander scans them.
#[derive(Debug, Clone, Default)]
pub(crate) struct Survey {
    /// Biology first, the most valuable first, then by distance from the arrival star.
    pub(crate) planets: Vec<KnownPlanet>,
    /// Why Spansh had nothing to add; None when it answered.
    pub(crate) spansh: Option<NoDump>,
    /// Bodies whose footfall was looked up in archived EDDN scans.
    pub(crate) looked_up: usize,
}

/// What is known of a system's planets and moons before the commander scans them: the galaxy database, Spansh and their
/// own scans merged per body, with the likely species, their value and the footfall, as `system_bodies` finds them.
pub(crate) fn survey(spansh: &Spansh, rt: &Handle, db: Option<&GalaxyDb>, system_id64: u64, ctx: &PlanetCtx) -> Survey {
    let (dump, no_dump) = match spansh_dump(spansh, rt, system_id64) {
        Ok(s) => (Some(s), None),
        Err(e) => (None, Some(e)),
    };
    let rows: Vec<BodyInfo> = db.and_then(|d| d.bodies_in_system(system_id64).inspect_err(|e| tracing::warn!("galaxy database: {e}")).ok()).unwrap_or_default();
    let found = planets(&rows, dump.as_deref(), ctx.own);
    let shown: Vec<&Planet> = found.iter().collect();
    let preds: Vec<Vec<Prediction>> = shown.iter().map(|p| predictions(p, ctx)).collect();
    let (feet, looked_up) = footfall(db, rt, system_id64, &shown, &preds, ctx.populated);
    let mut known: Vec<KnownPlanet> = shown.iter().zip(feet).zip(preds).map(|((p, f), pr)| KnownPlanet::new(p, f, pr, ctx.populated)).collect();
    known.sort_by(|a, b| (b.bio > 0).cmp(&(a.bio > 0)).then(b.expected_cr.cmp(&a.expected_cr)).then(a.distance_ls.unwrap_or(f64::MAX).total_cmp(&b.distance_ls.unwrap_or(f64::MAX))));
    Survey { planets: known, spansh: no_dump, looked_up }
}

impl KnownPlanet {
    fn new(p: &Planet, footfall: Footfall, preds: Vec<Prediction>, populated: bool) -> KnownPlanet {
        let bonus = bp::first_logged_bonus_likely(footfall.footfalled(), populated, None);
        let expected_cr = preds.iter().map(|x| bp::expected_value(x, bonus)).sum();
        let mut species: Vec<Prediction> = Vec::new();
        for x in preds {
            if species.len() < 4 && !species.iter().any(|s| s.genus == x.genus) {
                species.push(x);
            }
        }
        KnownPlanet {
            id: p.id,
            name: p.name(),
            class: p.class(),
            distance_ls: p.distance_ls(),
            landable: p.landable(),
            terraformable: p.terraform().is_some(),
            bio: p.bio(),
            geo: p.geo(),
            species,
            expected_cr,
            bonus,
            footfall,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nexus_journal::{Event, EventCtx, raw::scan_line};
    use nexus_model::{Alerts, Model};

    const SYS: u64 = 908552967066;
    const SYSTEM: &str = "Swoilz MH-W c17-3";

    /// The commander's own scans of the system after these journal lines.
    fn own_scans(lines: &[String]) -> SystemScan {
        let start = [
            r#"{ "timestamp":"2026-12-01T10:00:00Z", "event":"Commander", "FID":"F1", "Name":"Tester" }"#.to_string(),
            r#"{ "timestamp":"2026-12-01T10:00:00Z", "event":"LoadGame", "FID":"F1", "Commander":"Tester", "Horizons":true, "Odyssey":true, "Ship":"Mandalay", "ShipID":1, "GameMode":"Solo", "Credits":1000, "Loan":0 }"#.to_string(),
            format!(r#"{{ "timestamp":"2026-12-01T10:01:00Z", "event":"FSDJump", "StarSystem":"{SYSTEM}", "SystemAddress":{SYS}, "StarPos":[-28.8,-112.4,-96.9], "Population":0 }}"#),
        ];
        let mut m = Model::default();
        let mut quiet = Alerts::disabled();
        for line in start.iter().chain(lines) {
            let (ts, name) = scan_line(line).expect("line");
            let ev = Event::parse(name, line).expect("event");
            m.apply(&EventCtx { ts, name, line, live: false }, &ev, &mut quiet);
        }
        m.active().and_then(|gs| gs.exploration.systems.get(&SYS).cloned()).expect("the system is scanned")
    }

    fn scan(id: u32, footfalled: bool) -> String {
        format!(
            r#"{{ "timestamp":"2026-12-01T10:02:00Z", "event":"Scan", "ScanType":"Detailed", "BodyName":"{SYSTEM} A {id}", "BodyID":{id}, "StarSystem":"{SYSTEM}", "SystemAddress":{SYS}, "DistanceFromArrivalLS":1209.4, "PlanetClass":"Rocky body", "Atmosphere":"", "AtmosphereType":"None", "Volcanism":"", "SurfaceGravity":0.876, "SurfaceTemperature":165.16, "Landable":true, "WasDiscovered":true, "WasMapped":false, "WasFootfalled":{footfalled} }}"#
        )
    }

    fn disembark(id: u32) -> String {
        format!(
            r#"{{ "timestamp":"2026-12-01T10:05:00Z", "event":"Disembark", "SRV":false, "Taxi":false, "Multicrew":false, "StarSystem":"{SYSTEM}", "SystemAddress":{SYS}, "Body":"{SYSTEM} A {id}", "BodyID":{id}, "OnStation":false, "OnPlanet":true }}"#
        )
    }

    fn spansh_body(body_id: u32, bio: u32, updated_unix: Option<i64>) -> SpanshBody {
        SpanshBody {
            body_id,
            name: format!("{SYSTEM} B {body_id}"),
            class: Some("Rocky body".into()),
            landable: true,
            distance_ls: Some(500.0),
            gravity_g: None,
            temperature_k: None,
            atmosphere: None,
            volcanism: None,
            terraform: None,
            bio,
            geo: 0,
            genera: Vec::new(),
            updated_unix,
            facts: BodyFacts::default(),
        }
    }

    fn spansh_system(bodies: Vec<SpanshBody>) -> SpanshSystem {
        SpanshSystem { name: SYSTEM.into(), population: Some(0), pos: [-28.8, -112.4, -96.9], bodies }
    }

    fn row(body_id: u32, landable: bool, bio: Option<u32>) -> BodyInfo {
        BodyInfo {
            system_id64: SYS,
            body_id,
            name: Some(format!("{SYSTEM} B {body_id}")),
            planet_class: Some("Icy body".into()),
            landable: Some(landable),
            bio_signals: bio,
            ..BodyInfo::default()
        }
    }

    /// One planet per body id, whichever sources know it; bodies of no interest are left out.
    #[test]
    fn planets_merge_every_source_per_body() {
        // the database: a landable moon and a bare one nobody can land on
        let rows = vec![row(1, true, None), row(2, false, None)];
        // Spansh: the same moon with biology, and a planet only Spansh knows
        let spansh = spansh_system(vec![spansh_body(1, 2, None), spansh_body(3, 0, None)]);
        // the commander's own scan of another one
        let own = own_scans(&[scan(6, false)]);
        let found = planets(&rows, Some(&spansh), Some(&own));
        assert_eq!(found.iter().map(|p| p.id).collect::<Vec<_>>(), vec![1, 3, 6], "body 2: not landable, no signals");
        let moon = &found[0];
        assert!(moon.db.is_some() && moon.sp.is_some() && moon.own.is_none());
        assert_eq!(moon.bio(), 2, "signals found by anyone");
        assert_eq!(moon.class().as_deref(), Some("Icy body"), "the database before Spansh");
        assert_eq!(found[2].name(), format!("{SYSTEM} A 6"));
        assert!(planets(&[], None, None).is_empty());
    }

    /// The commander's own landing beats what the scan said.
    #[test]
    fn footfall_from_the_commanders_own_landing() {
        let own = own_scans(&[scan(6, false), disembark(6), scan(7, true), disembark(7), scan(8, false)]);
        fn planet<'a>(own: &'a SystemScan, id: u32, db: Option<&'a BodyInfo>) -> Planet<'a> {
            Planet { id, db, sp: None, own: own.bodies.get(&id) }
        }
        assert_eq!(Footfall::local(&planet(&own, 6, None), false), Footfall::Yours { at: 0 }, "unclaimed at the first scan, then landed");
        assert_eq!(Footfall::local(&planet(&own, 7, None), false), Footfall::Landed, "landed where someone already had");
        assert!(matches!(Footfall::local(&planet(&own, 8, None), false), Footfall::Known { seen: Seen { value: false, .. }, source: Source::Journal }));
        // the galaxy database saw it footfalled after the commander's landing: still theirs, with the time
        let seen = BodyInfo { was_footfalled: Some(Seen { value: true, at_unix: 1_764_583_500 }), ..row(6, true, None) };
        assert_eq!(Footfall::local(&planet(&own, 6, Some(&seen)), false), Footfall::Yours { at: 1_764_583_500 });
        assert_eq!(Footfall::local(&planet(&own, 6, Some(&seen)), true), Footfall::Populated);
        assert_eq!(Footfall::Yours { at: 0 }.footfalled(), Some(false), "the bonus is the commander's");
    }

    /// Offline (no database, no lookups in tests), the footfall falls back to Spansh's age of the data.
    #[test]
    fn footfall_offline_falls_back_to_spansh_age() {
        assert!(!ONLINE_FOOTFALL_LOOKUP.load(Ordering::Relaxed), "no network in unit tests");
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime");
        let spansh = spansh_system(vec![spansh_body(1, 1, Some(1_558_000_000)), spansh_body(2, 1, Some(ODYSSEY_LAUNCH + 86_400)), spansh_body(3, 1, None)]);
        let found = planets(&[], Some(&spansh), None);
        let shown: Vec<&Planet> = found.iter().collect();
        let preds = vec![Vec::new(); shown.len()];
        let (unpopulated, looked_up) = footfall(None, rt.handle(), SYS, &shown, &preds, false);
        assert_eq!(looked_up, 0);
        assert_eq!(unpopulated, vec![Footfall::PreOdyssey { last: 1_558_000_000 }, Footfall::Unknown, Footfall::Unknown]);
        let (populated, _) = footfall(None, rt.handle(), SYS, &shown, &preds, true);
        assert!(populated.iter().all(|f| *f == Footfall::Populated));
    }

    /// The Exploration page's lookup with Spansh offline: the galaxy database's bodies, biology first, and Spansh's
    /// silence told apart from a system it doesn't know.
    #[test]
    fn survey_lists_biology_first_with_spansh_offline() {
        let t = crate::testutil::TempDb::new("survey");
        let db = t.db();
        let planet = |id: u32, class: &str, atmosphere: (&str, &str)| {
            serde_json::json!({ "timestamp": "2026-12-01T10:02:00Z", "event": "Scan", "ScanType": "Detailed", "BodyName": format!("{SYSTEM} A {id}"), "BodyID": id,
                "StarSystem": SYSTEM, "SystemAddress": SYS, "DistanceFromArrivalLS": 1209.4 + f64::from(id), "TerraformState": "", "PlanetClass": class,
                "Atmosphere": atmosphere.0, "AtmosphereType": atmosphere.1, "Volcanism": "", "SurfaceGravity": 0.876, "SurfaceTemperature": 165.16,
                "SurfacePressure": 1107.5, "Landable": true, "WasDiscovered": true, "WasMapped": false, "WasFootfalled": false })
        };
        db.ingest_journal("Scan", &planet(3, "Icy body", ("", "None")));
        db.ingest_journal("Scan", &planet(4, "High metal content body", ("thin carbon dioxide atmosphere", "CarbonDioxide")));
        db.ingest_journal("FSSBodySignals", &serde_json::json!({ "timestamp": "2026-12-01T10:03:00Z", "event": "FSSBodySignals", "BodyName": format!("{SYSTEM} A 4"),
            "BodyID": 4, "SystemAddress": SYS, "Signals": [{ "Type": "$SAA_SignalType_Biological;", "Count": 2 }] }));
        db.flush().expect("flush");
        // multi-thread, like the app's: Handle::block_on can't drive IO on a current-thread runtime
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().expect("runtime");
        let offline = Spansh::builder().base_url("http://127.0.0.1:9").connect_timeout(Duration::from_millis(500)).build().expect("client");
        let ctx = PlanetCtx { system: SYSTEM, pos: Some([-28.8, -112.4, -96.9]), region: None, populated: false, own: None };
        let found = survey(&offline, rt.handle(), Some(db), SYS, &ctx);
        assert!(matches!(found.spansh, Some(NoDump::Failed(_))), "unreachable, not unknown: {:?}", found.spansh);
        assert_eq!(found.planets.iter().map(|p| p.id).collect::<Vec<_>>(), vec![4, 3], "biology first");
        let bio = &found.planets[0];
        assert_eq!((bio.bio, bio.landable, bio.class.as_deref()), (2, Some(true), Some("High metal content body")));
        assert!(!bio.species.is_empty() && bio.species.len() <= 4 && bio.expected_cr > 0, "{bio:?}");
        assert!(bio.bonus, "nobody had landed, unpopulated: the first-logged bonus is counted");
        assert!(matches!(bio.footfall, Footfall::Known { seen: Seen { value: false, .. }, source: Source::Journal }));
        assert_eq!(found.looked_up, 0, "no lookups in unit tests");
        let populated = survey(&offline, rt.handle(), Some(db), SYS, &PlanetCtx { populated: true, ..ctx });
        assert!(populated.planets.iter().all(|p| p.footfall == Footfall::Populated && !p.bonus));
    }

    /// Species are predicted only with biology, from the commander's own predictions first.
    #[test]
    fn predictions_need_biology_and_prefer_the_commanders_own() {
        let ctx = PlanetCtx { system: SYSTEM, pos: None, region: None, populated: false, own: None };
        let bare = spansh_body(1, 0, None);
        assert!(predictions(&Planet { id: 1, db: None, sp: Some(&bare), own: None }, &ctx).is_empty(), "no biology");
        let unknown_physics = BodyInfo { planet_class: None, ..row(2, true, Some(2)) };
        assert!(predictions(&Planet { id: 2, db: Some(&unknown_physics), sp: None, own: None }, &ctx).is_empty(), "nothing to predict from");
        let mine = Prediction {
            genus: "Stratum".into(),
            species: "Stratum Tectonicas".into(),
            value: 19_010_800,
            colony_range_m: 500,
            likelihood: 0.97,
            variant: None,
            reasons: Vec::new(),
        };
        let mut body = own_scans(&[scan(6, false)]).bodies.remove(&6).expect("body 6");
        body.bio_signals = 1;
        body.predictions = vec![mine.clone()];
        let with_spansh = spansh_body(6, 1, None);
        assert_eq!(predictions(&Planet { id: 6, db: None, sp: Some(&with_spansh), own: Some(&body) }, &ctx), vec![mine]);
    }
}
