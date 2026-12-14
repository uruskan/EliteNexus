//! Systems and bodies the commander has scanned, unsold cartographic data, and "interesting"
//! body detection.

use nexus_data::exploration as xv;
use nexus_journal::events as ev;
use nexus_journal::Timestamp;
use rustc_hash::FxHashMap;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BodyKind {
    Star,
    Planet,
    BeltCluster,
    Ring,
    Barycentre,
    Unknown,
}

#[derive(Debug, Clone, Default)]
pub struct RingInfo {
    pub name: String,
    pub class: String,
    pub mass_mt: f64,
    pub inner_rad: f64,
    pub outer_rad: f64,
    /// Hotspots / signals found by DSS-mapping this ring.
    pub signals: Vec<(String, u32)>,
}

#[derive(Debug, Clone, Default)]
pub struct OrganicSpecies {
    /// As the game's language names it (`Genus_Localised`).
    pub genus: String,
    /// The journal's codex symbol of the genus (`$Codex_Ent_Stratum_Genus_Name;`): the same in every language.
    pub genus_symbol: String,
    pub species: String,
    pub variant: Option<String>,
    /// Codex symbol of the species (`$Codex_Ent_Stratum_07_Name;`).
    pub species_symbol: String,
    /// 0 = only seen/predicted, 1..3 = samples taken.
    pub samples: u8,
    pub analysed: bool,
    /// Latest `ScanOrganic.WasLogged` seen for this species on this body (None before sampling or in older journals).
    pub was_logged: Option<bool>,
}

impl OrganicSpecies {
    /// The genus it belongs to, for counting genera, the same in every language: the exobiology data's genus for a
    /// known species (right where the journal names the genus oddly, as for Stratum Araneamus), else for the journal's
    /// genus symbol, else that symbol itself, else the species' own.
    pub fn genus_key(&self) -> &str {
        if let Some(s) = nexus_data::exobio::species(&self.species_symbol) {
            return s.genus;
        }
        if let Some(g) = nexus_data::exobio::genus(&self.genus_symbol) {
            return g.name;
        }
        if self.genus_symbol.is_empty() { &self.species_symbol } else { &self.genus_symbol }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct BodyValue {
    /// Value if only FSS-scanned.
    pub fss: i64,
    /// Value if (efficiently) mapped.
    pub mapped: i64,
    /// What it is worth right now given what we've done.
    pub current: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScanActivityKind {
    Scan,
    AutoScan,
    Basic,
    Mapping,
}

#[derive(Debug, Clone, Copy)]
pub struct ScanActivity {
    pub time: Timestamp,
    /// Journal order breaks ties between events written in the same second.
    pub sequence: u64,
    pub kind: ScanActivityKind,
}

impl ScanActivity {
    pub fn order_key(self) -> (Timestamp, u64) {
        (self.time, self.sequence)
    }
}

#[derive(Debug, Clone)]
pub struct Body {
    pub id: u32,
    pub name: String,
    pub kind: BodyKind,
    pub parents: Vec<(String, u32)>,
    pub distance_ls: f64,
    pub star_type: Option<String>,
    pub star_subclass: Option<u32>,
    pub luminosity: Option<String>,
    pub stellar_mass: Option<f64>,
    pub age_my: Option<f64>,
    pub absolute_magnitude: Option<f64>,
    pub planet_class: Option<String>,
    pub terraform_state: Option<String>,
    pub atmosphere: Option<String>,
    pub atmosphere_type: Option<String>,
    pub atmosphere_composition: Vec<(String, f64)>,
    pub volcanism: Option<String>,
    pub mass_em: Option<f64>,
    pub radius_m: Option<f64>,
    /// Surface gravity in m/s² (as in the journal); divide by 9.80665 for g.
    pub gravity_ms2: Option<f64>,
    pub temperature_k: Option<f64>,
    /// Surface pressure in pascals (as in the journal).
    pub pressure_pa: Option<f64>,
    pub landable: bool,
    pub materials: Vec<(String, f64)>,
    pub composition: Option<(f64, f64, f64)>,
    pub rings: Vec<RingInfo>,
    pub reserve_level: Option<String>,
    pub tidal_lock: bool,
    pub rotation_period_s: Option<f64>,
    pub orbital_period_s: Option<f64>,
    pub semi_major_axis_m: Option<f64>,
    pub eccentricity: Option<f64>,
    pub inclination: Option<f64>,
    pub axial_tilt: Option<f64>,
    pub was_discovered: Option<bool>,
    pub was_mapped: Option<bool>,
    pub was_footfalled: Option<bool>,
    pub scan_type: String,
    pub scanned: Timestamp,
    pub recent_scan: Option<ScanActivity>,
    /// We have a detailed scan (not just a signal or name).
    pub has_scan: bool,
    pub mapped: bool,
    pub probes_used: Option<u32>,
    pub efficiency_target: Option<u32>,
    /// Signals the FSS or DSS found on the body, as the game's language names them (`Type_Localised`), with their
    /// counts: for showing.
    pub signals: Vec<(String, u32)>,
    /// The same signals' journal symbols (`$SAA_SignalType_Guardian;`), in the same order: the same in every language,
    /// so the model tells signals apart by these.
    pub signal_symbols: Vec<String>,
    pub bio_signals: u32,
    pub geo_signals: u32,
    /// Planetary mining locations (Rhino surface mining), from the FSS or DSS.
    pub mining_locations: u32,
    /// Genera a DSS scan revealed, as the game's language names them (`Genus_Localised`): for showing.
    pub genuses: Vec<String>,
    /// The same genera's codex symbols (`$Codex_Ent_Stratum_Genus_Name;`), in the same order: the same in every
    /// language, so the exobiology data (English) is looked up by these. See [`Body::dss_genus`].
    pub genus_symbols: Vec<String>,
    pub organics: Vec<OrganicSpecies>,
    pub footfall: bool,
    pub value: BodyValue,
    /// Holds cartographic data not sold yet: scanned for the first time, or mapped, since the system's last sale (or
    /// the ship's loss). Universal Cartographics buys data by the body, so a system sold before counts only these.
    pub unsold: bool,
    /// Its mapping went with a sale: mapping it again is no new data (a scan sold is no new data scanned again either).
    pub map_sold: bool,
    /// Likely species (bodies with biological signals), best first.
    pub predictions: Vec<nexus_data::bio_predict::Prediction>,
}

impl Body {
    fn record_scan_activity(&mut self, activity: ScanActivity) {
        if self.recent_scan.is_none_or(|previous| activity.order_key() >= previous.order_key()) {
            self.recent_scan = Some(activity);
        }
    }

    fn placeholder(id: u32, name: &str) -> Self {
        Body {
            id,
            name: name.to_string(),
            kind: BodyKind::Unknown,
            parents: Vec::new(),
            distance_ls: 0.0,
            star_type: None,
            star_subclass: None,
            luminosity: None,
            stellar_mass: None,
            age_my: None,
            absolute_magnitude: None,
            planet_class: None,
            terraform_state: None,
            atmosphere: None,
            atmosphere_type: None,
            atmosphere_composition: Vec::new(),
            volcanism: None,
            mass_em: None,
            radius_m: None,
            gravity_ms2: None,
            temperature_k: None,
            pressure_pa: None,
            landable: false,
            materials: Vec::new(),
            composition: None,
            rings: Vec::new(),
            reserve_level: None,
            tidal_lock: false,
            rotation_period_s: None,
            orbital_period_s: None,
            semi_major_axis_m: None,
            eccentricity: None,
            inclination: None,
            axial_tilt: None,
            was_discovered: None,
            was_mapped: None,
            was_footfalled: None,
            scan_type: String::new(),
            scanned: Timestamp::ZERO,
            recent_scan: None,
            has_scan: false,
            mapped: false,
            probes_used: None,
            efficiency_target: None,
            signals: Vec::new(),
            signal_symbols: Vec::new(),
            bio_signals: 0,
            geo_signals: 0,
            mining_locations: 0,
            genuses: Vec::new(),
            genus_symbols: Vec::new(),
            organics: Vec::new(),
            footfall: false,
            value: BodyValue::default(),
            unsold: false,
            map_sold: false,
            predictions: Vec::new(),
        }
    }

    pub fn gravity_g(&self) -> Option<f64> {
        self.gravity_ms2.map(|g| g / 9.806_65)
    }

    pub fn pressure_atm(&self) -> Option<f64> {
        self.pressure_pa.map(|p| p / 101_325.0)
    }

    pub fn is_terraformable(&self) -> bool {
        self.terraform_state.as_deref().is_some_and(|t| t.eq_ignore_ascii_case("Terraformable") || t.eq_ignore_ascii_case("Terraforming"))
    }

    pub fn has_atmosphere(&self) -> bool {
        self.atmosphere_type.as_deref().is_some_and(|a| !a.is_empty() && a != "None")
            || self.atmosphere.as_deref().is_some_and(|a| !a.is_empty() && !a.eq_ignore_ascii_case("No atmosphere"))
    }

    pub fn first_discovery(&self) -> bool {
        self.was_discovered == Some(false)
    }

    /// Name without the system prefix ("Synuefe BR-L c24-23 2 a" -> "2 a").
    pub fn short_name<'a>(&'a self, system: &str) -> &'a str {
        let n = self.name.strip_prefix(system).map(str::trim_start).unwrap_or(&self.name);
        if n.is_empty() { "Main star" } else { n }
    }

    pub fn is_mappable(&self) -> bool {
        self.kind == BodyKind::Planet
    }

    /// Nothing biological left to do here: no biological signals, or a species analysed in as many genera as there are
    /// signals (each signal is a genus). Genera are counted, not species: Brain Trees and Sinuous Tubers can grow
    /// several species on one body, so two of them analysed don't make up for a genus not yet found.
    pub fn bio_done(&self) -> bool {
        if self.bio_signals == 0 {
            return true;
        }
        let mut genera: Vec<&str> = Vec::new();
        for o in self.organics.iter().filter(|o| o.analysed) {
            let g = o.genus_key();
            if !genera.contains(&g) {
                genera.push(g);
            }
        }
        genera.len() >= self.bio_signals as usize
    }

    pub fn recompute_value(&mut self, odyssey: bool) {
        self.value = match self.kind {
            BodyKind::Star => {
                let v = xv::star_value(
                    self.star_type.as_deref().unwrap_or(""),
                    self.stellar_mass.unwrap_or(1.0),
                    self.first_discovery(),
                );
                BodyValue { fss: v, mapped: v, current: v }
            }
            BodyKind::Planet => {
                let k = xv::planet_k(self.planet_class.as_deref().unwrap_or(""), self.is_terraformable());
                let mass = self.mass_em.unwrap_or(0.0);
                let base = xv::ValueOptions {
                    first_discoverer: self.first_discovery(),
                    first_mapped: self.was_mapped == Some(false),
                    odyssey,
                    ..Default::default()
                };
                let fss = xv::planet_value(k, mass, base);
                let efficient = match (self.probes_used, self.efficiency_target) {
                    (Some(p), Some(t)) => p <= t,
                    _ => true,
                };
                let mapped = xv::planet_value(k, mass, xv::ValueOptions { mapped: true, efficient, ..base });
                BodyValue { fss, mapped, current: if self.mapped { mapped } else { fss } }
            }
            _ => BodyValue::default(),
        };
    }

    fn apply_scan(&mut self, s: &ev::Scan, ts: Timestamp, odyssey: bool) {
        self.name = s.body_name.clone();
        self.kind = if s.is_star() {
            BodyKind::Star
        } else if s.is_planet() {
            BodyKind::Planet
        } else if s.body_name.contains("Belt Cluster") {
            BodyKind::BeltCluster
        } else {
            BodyKind::Ring
        };
        self.parents = s.parents.iter().flat_map(|m| m.iter().map(|(k, v)| (k.clone(), *v))).collect();
        self.distance_ls = s.distance_from_arrival_ls;
        self.star_type = s.star_type.clone();
        self.star_subclass = s.subclass;
        self.luminosity = s.luminosity.clone();
        self.stellar_mass = s.stellar_mass;
        self.age_my = s.age_my;
        self.absolute_magnitude = s.absolute_magnitude;
        self.planet_class = s.planet_class.clone();
        self.terraform_state = s.terraform_state.clone().filter(|t| !t.is_empty());
        self.atmosphere = s.atmosphere.clone().filter(|t| !t.is_empty());
        self.atmosphere_type = s.atmosphere_type.clone().filter(|t| !t.is_empty());
        self.atmosphere_composition = s.atmosphere_composition.iter().map(|a| (a.name.clone(), a.percent)).collect();
        self.volcanism = s.volcanism.clone().filter(|t| !t.is_empty());
        self.mass_em = s.mass_em;
        self.radius_m = s.radius;
        self.gravity_ms2 = s.surface_gravity;
        self.temperature_k = s.surface_temperature;
        self.pressure_pa = s.surface_pressure;
        self.landable = s.landable.unwrap_or(false);
        self.materials = s.materials.iter().map(|m| (m.name.to_ascii_lowercase(), m.percent)).collect();
        self.composition = s.composition.as_ref().map(|c| (c.ice, c.rock, c.metal));
        // keep ring signals found earlier
        let old_rings = std::mem::take(&mut self.rings);
        self.rings = s
            .rings
            .iter()
            .map(|r| RingInfo {
                name: r.name.clone(),
                class: r.ring_class.clone(),
                mass_mt: r.mass_mt,
                inner_rad: r.inner_rad,
                outer_rad: r.outer_rad,
                signals: old_rings.iter().find(|o| o.name == r.name).map(|o| o.signals.clone()).unwrap_or_default(),
            })
            .collect();
        self.reserve_level = s.reserve_level.clone();
        self.tidal_lock = s.tidal_lock.unwrap_or(false);
        self.rotation_period_s = s.rotation_period;
        self.orbital_period_s = s.orbital_period;
        self.semi_major_axis_m = s.semi_major_axis;
        self.eccentricity = s.eccentricity;
        self.inclination = s.orbital_inclination;
        self.axial_tilt = s.axial_tilt;
        // Keep what the FIRST scan said: later rescans reflect our own discovery/landing.
        if self.was_discovered.is_none() {
            self.was_discovered = s.was_discovered;
        }
        if self.was_mapped.is_none() {
            self.was_mapped = s.was_mapped;
        }
        if self.was_footfalled.is_none() {
            self.was_footfalled = s.was_footfalled;
        }
        self.scan_type = s.scan_type.clone();
        self.scanned = ts;
        self.has_scan = true;
        self.recompute_value(odyssey);
    }
}

#[derive(Debug, Clone)]
pub struct FssSignal {
    /// Tells signals apart: the journal's own name (which numbers conflict zones that share a shown name), and an
    /// unidentified signal source's type and threat.
    pub key: String,
    pub name: String,
    pub kind: Option<String>,
    pub uss_type: Option<String>,
    pub is_station: bool,
    pub threat: Option<u32>,
    pub faction: Option<String>,
    /// When it was last logged (fleet carriers come and go between visits).
    pub ts: Timestamp,
}

#[derive(Debug, Clone)]
pub struct CodexRecord {
    pub ts: Timestamp,
    pub name: String,
    pub category: String,
    pub sub_category: String,
    /// As the game's language names it (`Region_Localised`): for showing.
    pub region: String,
    /// The journal's region symbol (`$Codex_RegionName_18;`): the same in every language. See [`Exploration::region_of`].
    pub region_symbol: String,
    pub system: String,
    pub body_id: Option<u32>,
    pub new_entry: bool,
    pub voucher: Option<i64>,
}

#[derive(Debug, Clone)]
pub struct SystemScan {
    pub address: u64,
    pub name: String,
    pub star_pos: Option<[f64; 3]>,
    pub first_visit: Timestamp,
    pub last_visit: Timestamp,
    pub fss_body_count: Option<u32>,
    pub fss_non_body_count: Option<u32>,
    pub fss_progress: f64,
    pub all_bodies_found: bool,
    pub nav_beacon: bool,
    pub bodies: BTreeMap<u32, Body>,
    pub signals: Vec<FssSignal>,
    /// Nothing held here is left to sell: the data went with a sale, or with the ship. Which bodies hold data not sold
    /// yet is [`Body::unsold`].
    pub sold: bool,
    /// When a sale last took this system's data (Universal Cartographics).
    pub sold_at: Option<Timestamp>,
    /// Data held here was lost when the ship was destroyed, after the last sale.
    pub lost: bool,
    /// Scanned before a sale but not included in it. The game sells everything it will buy, so
    /// this data is very likely not sellable (shown separately, excluded from unsold totals).
    pub skipped_in_sale: bool,
}

/// Where a system's cartographic data stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DataStatus {
    Unsold,
    Sold(Timestamp),
    /// Sold then; scanned or mapped there since, and that much isn't sold yet.
    SoldThenUnsold(Timestamp),
    /// Sold then; what was scanned or mapped there since was lost with the ship.
    SoldThenLost(Timestamp),
    /// Left out of a sale: the game won't buy it.
    NotSellable,
    /// Lost with the ship.
    Lost,
}

/// One sale of cartographic data.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DataSale {
    pub ts: Timestamp,
    pub systems: usize,
    pub earnings: i64,
}

impl SystemScan {
    fn new(address: u64, name: &str, ts: Timestamp) -> Self {
        SystemScan {
            address,
            name: name.to_string(),
            star_pos: None,
            first_visit: ts,
            last_visit: ts,
            fss_body_count: None,
            fss_non_body_count: None,
            fss_progress: 0.0,
            all_bodies_found: false,
            nav_beacon: false,
            bodies: BTreeMap::new(),
            signals: Vec::new(),
            sold: false,
            sold_at: None,
            lost: false,
            skipped_in_sale: false,
        }
    }

    /// What became of the data scanned here. A sale and what came after it are told apart: sold, then a planet mapped
    /// is [`DataStatus::SoldThenUnsold`], not unsold as a whole.
    pub fn status(&self) -> DataStatus {
        match (self.sold, self.sold_at) {
            (false, _) if self.skipped_in_sale => DataStatus::NotSellable,
            (false, None) => DataStatus::Unsold,
            (false, Some(ts)) => DataStatus::SoldThenUnsold(ts),
            (true, Some(ts)) if self.lost => DataStatus::SoldThenLost(ts),
            (true, Some(ts)) => DataStatus::Sold(ts),
            (true, None) if self.lost => DataStatus::Lost,
            (true, None) => DataStatus::Unsold,
        }
    }

    /// Estimated value of what we've scanned here (current state), plus full-scan/map bonuses.
    pub fn value(&self) -> i64 {
        self.bodies.values().map(|b| b.value.current).sum::<i64>() + self.bonuses()
    }

    /// The full-scan and full-map bonuses, once earned.
    fn bonuses(&self) -> i64 {
        let mut v = 0;
        if self.all_bodies_found {
            v += xv::FULL_SCAN_BONUS_PER_BODY * self.fss_body_count.unwrap_or(0) as i64;
        }
        let mappable = self.bodies.values().filter(|b| b.is_mappable()).count();
        if mappable > 0 && self.all_bodies_found && self.bodies.values().filter(|b| b.is_mappable()).all(|b| b.mapped) {
            v += xv::FULL_MAP_BONUS_PER_BODY * mappable as i64;
        }
        v
    }

    /// Value if every planet worth mapping got mapped.
    pub fn potential_value(&self) -> i64 {
        self.bodies.values().map(|b| b.value.mapped.max(b.value.current)).sum()
    }

    /// Nothing scanned here has been sold or lost yet.
    fn all_held(&self) -> bool {
        self.sold_at.is_none() && !self.lost
    }

    /// Estimated value of the data held here that isn't sold yet: everything, bonuses included, while nothing here
    /// has been sold or lost; after that, only the bodies scanned or mapped since ([`Body::unsold`]). A planet mapped
    /// after its scan was sold counts at its mapped value, and the full-scan and full-map bonuses aren't counted
    /// again: the research doesn't say what Universal Cartographics pays for either.
    pub fn unsold_value(&self) -> i64 {
        if self.all_held() {
            return self.value();
        }
        self.bodies.values().filter(|b| b.unsold).map(|b| b.value.current).sum()
    }

    /// What the data not sold yet would be worth with every planet among it mapped.
    pub fn unsold_potential_value(&self) -> i64 {
        if self.all_held() {
            return self.potential_value();
        }
        self.bodies.values().filter(|b| b.unsold).map(|b| b.value.mapped.max(b.value.current)).sum()
    }

    pub fn scanned_bodies(&self) -> usize {
        self.bodies.values().filter(|b| b.has_scan && matches!(b.kind, BodyKind::Star | BodyKind::Planet)).count()
    }

    /// The scanned bodies (as [`SystemScan::scanned_bodies`] counts them) whose data isn't sold yet.
    pub fn unsold_bodies(&self) -> usize {
        if self.all_held() {
            return self.scanned_bodies();
        }
        self.bodies.values().filter(|b| b.unsold && b.has_scan && matches!(b.kind, BodyKind::Star | BodyKind::Planet)).count()
    }

    pub fn bio_signal_total(&self) -> u32 {
        self.bodies.values().map(|b| b.bio_signals).sum()
    }

    /// Nothing left worth doing here: the FSS found every body, every planet worth at least `high_value`
    /// credits once mapped has been mapped, and every body with biological signals has all of them analysed.
    /// Planets below the threshold don't need mapping. `high_value` is the Settings "High-value body" threshold.
    pub fn fully_explored(&self, high_value: i64) -> bool {
        self.all_bodies_found
            && self.bodies.values().all(|b| b.mapped || !b.is_mappable() || b.value.mapped < high_value)
            && self.bodies.values().all(Body::bio_done)
    }

    pub fn body_mut(&mut self, id: u32, name: &str) -> &mut Body {
        self.bodies.entry(id).or_insert_with(|| Body::placeholder(id, name))
    }
}

/// Why a body is worth a look (Observatory-style checks).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Interest {
    EarthLike,
    WaterWorld,
    AmmoniaWorld,
    Terraformable,
    GasGiantLife,
    HighValue,
    FirstDiscovery,
    FirstFootfallOpportunity,
    LandableAtmosphere,
    BioSignals,
    GeoSignals,
    GuardianOrThargoid,
    CloseRings,
    WideRings,
    FastRotation,
    FastOrbit,
    HighEccentricity,
    TinyBody,
    LargeLandable,
    ShepherdMoon,
    NestedMoon,
    Jumponium,
    HotLandable,
}

impl Interest {
    pub fn label(self) -> &'static str {
        match self {
            Interest::EarthLike => "Earth-like world",
            Interest::WaterWorld => "Water world",
            Interest::AmmoniaWorld => "Ammonia world",
            Interest::Terraformable => "Terraformable",
            Interest::GasGiantLife => "Gas giant with life",
            Interest::HighValue => "High value",
            Interest::FirstDiscovery => "First discovery",
            Interest::FirstFootfallOpportunity => "First footfall possible",
            Interest::LandableAtmosphere => "Landable with atmosphere",
            Interest::BioSignals => "Biological signals",
            Interest::GeoSignals => "Geological signals",
            Interest::GuardianOrThargoid => "Guardian/Thargoid signals",
            Interest::CloseRings => "Rings very close to surface",
            Interest::WideRings => "Very wide rings",
            Interest::FastRotation => "Fast rotation",
            Interest::FastOrbit => "Fast orbit",
            Interest::HighEccentricity => "Highly eccentric orbit",
            Interest::TinyBody => "Tiny body",
            Interest::LargeLandable => "Large landable",
            Interest::ShepherdMoon => "Shepherd moon (orbits inside rings)",
            Interest::NestedMoon => "Moon of a moon",
            Interest::Jumponium => "FSD boost materials (jumponium)",
            Interest::HotLandable => "Very hot landable",
        }
    }
}

/// Settings › Exploration › High-value body's default (credits).
pub const HIGH_VALUE_THRESHOLD: i64 = 1_000_000;

/// Worth at least `high_value` (Settings › Exploration › High-value body) once mapped, or as it is now: what the scan
/// alert announces as high value and the pages tag so, one rule for both.
pub fn is_high_value(body: &Body, high_value: i64) -> bool {
    body.value.mapped.max(body.value.current) >= high_value
}

/// What makes a scanned body notable for its kind, whatever it's worth (the scan alert announces these): an Earth-like,
/// water or ammonia world, a gas giant with life, terraformable. None before its class is known.
pub fn notable_kinds(body: &Body) -> impl Iterator<Item = Interest> {
    let kind = match body.planet_class.as_deref().unwrap_or("") {
        "Earthlike body" => Some(Interest::EarthLike),
        "Water world" => Some(Interest::WaterWorld),
        "Ammonia world" => Some(Interest::AmmoniaWorld),
        "Gas giant with water based life" | "Gas giant with ammonia based life" | "Water giant with life" => Some(Interest::GasGiantLife),
        _ => None,
    };
    kind.into_iter().chain(body.is_terraformable().then_some(Interest::Terraformable))
}

/// Why a body is worth a look; `high_value` is Settings › Exploration › High-value body.
pub fn interesting(body: &Body, system: &SystemScan, high_value: i64) -> Vec<Interest> {
    let mut out = Vec::new();
    if !body.has_scan {
        if body.bio_signals > 0 {
            out.push(Interest::BioSignals);
        }
        return out;
    }
    out.extend(notable_kinds(body));
    if is_high_value(body, high_value) {
        out.push(Interest::HighValue);
    }
    if body.first_discovery() && body.kind != BodyKind::Ring && body.kind != BodyKind::BeltCluster {
        out.push(Interest::FirstDiscovery);
    }
    if body.landable && body.was_footfalled == Some(false) {
        out.push(Interest::FirstFootfallOpportunity);
    }
    if body.landable && body.has_atmosphere() {
        out.push(Interest::LandableAtmosphere);
    }
    if body.bio_signals > 0 {
        out.push(Interest::BioSignals);
    }
    if body.geo_signals > 0 {
        out.push(Interest::GeoSignals);
    }
    // By the signal's symbol (`$SAA_SignalType_Guardian;`, `$SAA_SignalType_Thargoid;`), the same in every language; by
    // its name only where the journal gave no symbol.
    if body.signals.iter().enumerate().any(|(i, (label, _))| {
        let k = body.signal_symbols.get(i).filter(|k| !k.is_empty()).unwrap_or(label).to_ascii_lowercase();
        k.contains("guardian") || k.contains("thargoid")
    }) {
        out.push(Interest::GuardianOrThargoid);
    }
    // Ring checks only make sense for planets (stars' asteroid belts are always "wide").
    if let (BodyKind::Planet, Some(r), Some(first)) = (body.kind, body.radius_m, body.rings.first()) {
        if first.inner_rad > 0.0 && first.inner_rad < r * 1.1 {
            out.push(Interest::CloseRings);
        }
        if body.rings.iter().any(|ring| ring.outer_rad - ring.inner_rad > r * 5.0) {
            out.push(Interest::WideRings);
        }
    }
    if body.kind == BodyKind::Planet && body.rotation_period_s.is_some_and(|p| p.abs() < 3_600.0 * 2.0) && !body.tidal_lock {
        out.push(Interest::FastRotation);
    }
    if body.orbital_period_s.is_some_and(|p| p.abs() < 3_600.0 * 8.0) && body.orbital_period_s.is_some_and(|p| p > 0.0) {
        out.push(Interest::FastOrbit);
    }
    if body.eccentricity.is_some_and(|e| e > 0.9) {
        out.push(Interest::HighEccentricity);
    }
    if body.kind == BodyKind::Planet && body.radius_m.is_some_and(|r| r < 300_000.0) {
        out.push(Interest::TinyBody);
    }
    if body.landable && body.radius_m.is_some_and(|r| r > 15_000_000.0) {
        out.push(Interest::LargeLandable);
    }
    if body.landable && body.temperature_k.is_some_and(|t| t > 1_800.0) {
        out.push(Interest::HotLandable);
    }
    // Moon-of-a-moon: the nearest parent is a planet that itself has a planet parent.
    if let Some((kind, pid)) = body.parents.first()
        && kind == "Planet"
            && let Some(parent) = system.bodies.get(pid) {
                if parent.parents.first().is_some_and(|(k, _)| k == "Planet") {
                    out.push(Interest::NestedMoon);
                }
                // Shepherd moon: orbit inside the parent's ring system.
                if let (Some(a), Some(outer)) = (body.semi_major_axis_m, parent.rings.iter().map(|r| r.outer_rad).reduce(f64::max))
                    && a < outer {
                        out.push(Interest::ShepherdMoon);
                    }
            }
    if body.landable {
        const JUMPONIUM: [&str; 6] = ["arsenic", "germanium", "niobium", "polonium", "vanadium", "yttrium"];
        let have = JUMPONIUM.iter().filter(|j| body.materials.iter().any(|(m, _)| m == *j)).count();
        if have >= 4 {
            out.push(Interest::Jumponium);
        }
    }
    out
}

/// What the exploration module holds.
#[derive(Debug, Clone, Default)]
pub struct Exploration {
    pub systems: FxHashMap<u64, SystemScan>,
    pub current: Option<u64>,
    pub codex: Vec<CodexRecord>,
    pub sold_total: i64,
    /// Every sale of cartographic data, oldest first.
    pub sales: Vec<DataSale>,
    pub odyssey: bool,
    scan_sequence: u64,
}

impl Exploration {
    fn scan_activity(&mut self, time: Timestamp, kind: ScanActivityKind) -> ScanActivity {
        self.scan_sequence += 1;
        ScanActivity { time, sequence: self.scan_sequence, kind }
    }

    pub fn system_mut(&mut self, address: u64, name: &str, ts: Timestamp) -> &mut SystemScan {
        let s = self.systems.entry(address).or_insert_with(|| SystemScan::new(address, name, ts));
        if s.name.is_empty() && !name.is_empty() {
            s.name = name.to_string();
        }
        s
    }

    /// The system an event belongs to: the one its line names, or the one the commander is in when the line names none
    /// (older versions of the game left the address out of several of these lines). None when neither is known:
    /// nothing is filed under a system 0, where every such system's bodies would land on top of each other.
    fn filed_under(&self, address: u64) -> Option<u64> {
        if address != 0 { Some(address) } else { self.current }
    }

    pub fn current_system(&self) -> Option<&SystemScan> {
        self.current.and_then(|a| self.systems.get(&a))
    }

    pub fn enter_system(&mut self, address: u64, name: &str, pos: Option<[f64; 3]>, ts: Timestamp) {
        // Journals from before the game gave systems an address: nothing to file the system under (every one of them
        // would be system 0).
        if address == 0 {
            self.current = None;
            return;
        }
        let s = self.system_mut(address, name, ts);
        s.last_visit = ts;
        if pos.is_some() {
            s.star_pos = pos;
        }
        self.current = Some(address);
    }

    /// Returns (system address, body id) of the scanned body.
    pub fn on_scan(&mut self, s: &ev::Scan, ts: Timestamp) -> (u64, u32) {
        let kind = match s.scan_type.as_str() {
            "Detailed" => Some(ScanActivityKind::Scan),
            "AutoScan" => Some(ScanActivityKind::AutoScan),
            "Basic" => Some(ScanActivityKind::Basic),
            _ => None,
        };
        let activity = kind.map(|kind| self.scan_activity(ts, kind));
        let odyssey = self.odyssey;
        let sys = self.system_mut(s.system_address, &s.star_system, ts);
        let held = !sys.sold;
        let body = sys.body_mut(s.body_id, &s.body_name);
        let first = !body.has_scan;
        let was_scanned = body.has_scan && body.scan_type != "NavBeaconDetail";
        body.apply_scan(s, ts, odyssey);
        if let Some(activity) = activity {
            body.record_scan_activity(activity);
        }
        // A body scanned for the first time is new data, also in a system we sold data for and came back to; one scanned
        // again (the arrival star on a return visit) isn't. A nav beacon's scan counts only alongside data not sold.
        let new_data = !was_scanned && s.scan_type != "NavBeaconDetail";
        if new_data || (first && held) {
            body.unsold = true;
        }
        if new_data {
            sys.sold = false;
            sys.skipped_in_sale = false;
        }
        let is_star = s.is_star();
        let has_bio = sys.bodies.get(&s.body_id).is_some_and(|b| b.bio_signals > 0);
        if is_star {
            // Parent-star facts changed for every bio body of the system.
            self.update_predictions(s.system_address, None);
        } else if has_bio {
            self.update_predictions(s.system_address, Some(s.body_id));
        }
        // Rings of this body may already carry signals from SAASignalsFound on the ring itself.
        (s.system_address, s.body_id)
    }

    pub fn on_fss_discovery(&mut self, f: &ev::FSSDiscoveryScan, ts: Timestamp) {
        let Some(address) = self.filed_under(f.system_address) else { return };
        let sys = self.system_mut(address, &f.system_name, ts);
        sys.fss_body_count = Some(f.body_count);
        sys.fss_non_body_count = Some(f.non_body_count);
        sys.fss_progress = f.progress.clamp(0.0, 1.0);
    }

    /// Returns the address of the system it was filed under.
    pub fn on_all_bodies_found(&mut self, f: &ev::FSSAllBodiesFound, ts: Timestamp) -> Option<u64> {
        let address = self.filed_under(f.system_address)?;
        let sys = self.system_mut(address, &f.system_name, ts);
        sys.all_bodies_found = true;
        sys.fss_progress = 1.0;
        if sys.fss_body_count.is_none() {
            sys.fss_body_count = Some(f.count);
        }
        Some(address)
    }

    pub fn on_body_signals(&mut self, b: &ev::BodySignals, from_dss: bool, ts: Timestamp) {
        let Some(address) = self.filed_under(b.system_address) else { return };
        let sys = self.system_mut(address, "", ts);
        // Ring hotspots are reported against the ring's own name/ID.
        if b.body_name.ends_with(" Ring") {
            let ring_name = b.body_name.clone();
            let sigs: Vec<(String, u32)> =
                b.signals.iter().map(|s| (s.kind_localised.clone().unwrap_or_else(|| s.kind.clone()), s.count)).collect();
            for body in sys.bodies.values_mut() {
                if let Some(r) = body.rings.iter_mut().find(|r| r.name == ring_name) {
                    r.signals = sigs.clone();
                }
            }
            // Keep a ring record too so we know about rings whose parent we haven't scanned.
            let ring = sys.body_mut(b.body_id, &b.body_name);
            ring.kind = BodyKind::Ring;
            ring.signals = sigs;
            ring.signal_symbols = b.signals.iter().map(|s| s.kind.clone()).collect();
            return;
        }
        let body = sys.body_mut(b.body_id, &b.body_name);
        for s in &b.signals {
            let label = s.kind_localised.clone().unwrap_or_else(|| nexus_data::names::humanize_symbol(&s.kind));
            // The same signal found again (FSS, then DSS): by its symbol, else by its name.
            let known = body.signal_symbols.iter().zip(&body.signals).position(|(k, (l, _))| if s.kind.is_empty() { *l == label } else { *k == s.kind });
            match known {
                Some(i) => body.signals[i] = (label, s.count),
                None => {
                    body.signals.push((label, s.count));
                    body.signal_symbols.push(s.kind.clone());
                }
            }
            let k = s.kind.to_ascii_lowercase();
            if k.contains("biological") {
                body.bio_signals = s.count;
            } else if k.contains("geological") {
                body.geo_signals = s.count;
            } else if k.contains("planetarymininglocation") {
                body.mining_locations = s.count;
            }
        }
        let (addr, id) = (address, b.body_id);
        if from_dss {
            for g in &b.genuses {
                let name = g.genus_localised.clone().unwrap_or_else(|| nexus_data::names::humanize_symbol(&g.genus));
                if !body.genuses.contains(&name) {
                    body.genuses.push(name);
                    body.genus_symbols.push(g.genus.clone());
                }
            }
        }
        self.update_predictions(addr, Some(id));
    }

    /// Returns the address of the system it was filed under.
    pub fn on_saa_complete(&mut self, s: &ev::SAAScanComplete, ts: Timestamp) -> Option<u64> {
        let address = self.filed_under(s.system_address)?;
        let activity = self.scan_activity(ts, ScanActivityKind::Mapping);
        let odyssey = self.odyssey;
        let sys = self.system_mut(address, "", ts);
        let body = sys.body_mut(s.body_id, &s.body_name);
        body.record_scan_activity(activity);
        body.mapped = true;
        body.probes_used = Some(s.probes_used);
        body.efficiency_target = Some(s.efficiency_target);
        body.recompute_value(odyssey);
        // Mapping a body is new data, also where its scan was sold; not where its mapping was sold already. Probing a ring
        // isn't: the model gives rings no value (the research has none for them), so it leaves the system as it was.
        if !body.map_sold && !(s.body_name.ends_with(" Ring") || matches!(body.kind, BodyKind::Ring | BodyKind::BeltCluster)) {
            body.unsold = true;
            sys.sold = false;
        }
        Some(address)
    }

    pub fn on_fss_signal(&mut self, f: &ev::FSSSignalDiscovered, system_name: &str, ts: Timestamp) {
        let Some(address) = self.filed_under(f.system_address) else { return };
        let sys = self.system_mut(address, system_name, ts);
        let signal = FssSignal {
            key: format!("{}|{}|{}", f.signal_name, f.uss_type.as_deref().unwrap_or_default(), f.threat_level.map(|t| t.to_string()).unwrap_or_default()),
            name: f.signal_name_localised.clone().unwrap_or_else(|| f.signal_name.clone()),
            kind: f.signal_type.clone(),
            uss_type: f.uss_type_localised.clone().or_else(|| f.uss_type.clone()),
            is_station: f.is_station.unwrap_or(false),
            threat: f.threat_level,
            faction: f.spawning_faction.clone(),
            ts,
        };
        match sys.signals.iter_mut().find(|s| s.key == signal.key) {
            // Seen again (another visit): as it is now, and when, since fleet carriers come and go.
            Some(s) => *s = FssSignal { ts: s.ts.max(ts), ..signal },
            None => sys.signals.push(signal),
        }
    }

    pub fn on_nav_beacon(&mut self, n: &ev::NavBeaconScan, system_name: &str, ts: Timestamp) {
        let Some(address) = self.filed_under(n.system_address) else { return };
        let sys = self.system_mut(address, system_name, ts);
        sys.nav_beacon = true;
        if sys.fss_body_count.is_none() {
            sys.fss_body_count = Some(n.num_bodies);
        }
    }

    pub fn on_codex(&mut self, c: &ev::CodexEntry, ts: Timestamp) {
        let known_region = self.region_of(&c.system).is_some();
        self.codex.push(CodexRecord {
            ts,
            name: c.name_localised.clone().unwrap_or_else(|| c.name.clone()),
            category: c.category_localised.clone().unwrap_or_else(|| c.category.clone()),
            sub_category: c.sub_category_localised.clone().unwrap_or_else(|| c.sub_category.clone()),
            region: c.region_localised.clone().unwrap_or_else(|| c.region.clone()),
            region_symbol: c.region.clone(),
            system: c.system.clone(),
            body_id: c.body_id,
            new_entry: c.is_new_entry.unwrap_or(false),
            voucher: c.voucher_amount,
        });
        if !known_region && c.body_id.is_some() {
            self.update_predictions(c.system_address, None);
        }
    }

    pub fn on_footfall(&mut self, system_address: u64, body_id: u32) {
        if let Some(b) = self.systems.get_mut(&system_address).and_then(|s| s.bodies.get_mut(&body_id)) {
            b.footfall = true;
        }
    }

    /// Selling marks the listed systems as sold, with everything held there; returns the number matched. Systems
    /// scanned before the sale that the game did not buy are flagged `skipped_in_sale` (verified on real journals:
    /// data the game refuses stays unlisted across every later sale).
    pub fn on_sell(&mut self, systems: &[String], earnings: i64, ts: Timestamp) -> usize {
        self.sold_total += earnings;
        self.sales.push(DataSale { ts, systems: systems.len(), earnings });
        let mut matched = 0;
        // Looked up once per known system (tens of thousands for an explorer), under the model's write lock.
        let sold: std::collections::HashSet<String> = systems.iter().map(|n| n.to_ascii_lowercase()).collect();
        let mut name = String::new();
        for s in self.systems.values_mut() {
            name.clear();
            name.push_str(&s.name);
            name.make_ascii_lowercase();
            if sold.contains(&name) {
                for b in s.bodies.values_mut() {
                    // A mapping held went with it; one lost with the ship before didn't.
                    b.map_sold |= b.mapped && b.unsold;
                    b.unsold = false;
                }
                s.sold = true;
                s.sold_at = Some(ts);
                s.lost = false;
                s.skipped_in_sale = false;
                matched += 1;
            } else if !s.sold && s.last_visit <= ts && s.scanned_bodies() > 0 && self.current != Some(s.address) {
                s.skipped_in_sale = true;
            }
        }
        matched
    }

    /// Unsold cartographic data is lost on death: what was sold before stays sold.
    pub fn on_death(&mut self) {
        for s in self.systems.values_mut() {
            if !s.sold {
                for b in s.bodies.values_mut() {
                    b.unsold = false;
                }
                s.sold = true;
                s.lost = s.scanned_bodies() > 0;
            }
        }
    }

    /// Every system with scanned bodies, whatever became of the data.
    pub fn history(&self) -> impl Iterator<Item = &SystemScan> {
        self.systems.values().filter(|s| s.scanned_bodies() > 0)
    }

    pub fn last_sale(&self) -> Option<&DataSale> {
        self.sales.last()
    }

    pub fn unsold(&self) -> impl Iterator<Item = &SystemScan> {
        self.systems.values().filter(|s| !s.sold && !s.skipped_in_sale && s.scanned_bodies() > 0)
    }

    /// Data the game left out of a previous sale (probably not sellable).
    pub fn skipped(&self) -> impl Iterator<Item = &SystemScan> {
        self.systems.values().filter(|s| !s.sold && s.skipped_in_sale)
    }

    /// Estimated value of the cartographic data not sold yet: of a system sold before, only what was scanned or
    /// mapped there since.
    pub fn unsold_value(&self) -> i64 {
        self.unsold().map(SystemScan::unsold_value).sum()
    }

    pub fn set_odyssey(&mut self, odyssey: bool) {
        if self.odyssey != odyssey {
            self.odyssey = odyssey;
            for s in self.systems.values_mut() {
                for b in s.bodies.values_mut() {
                    b.recompute_value(odyssey);
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Exobiology predictions
// ---------------------------------------------------------------------------------------------

use nexus_data::bio_predict::{self as bp, BodyFacts, ParentRef, StarFacts, SystemStar};

fn parent_ref(kind: &str, id: u32) -> ParentRef {
    match kind {
        "Star" => ParentRef::Star(id),
        "Planet" => ParentRef::Planet(id),
        "Ring" => ParentRef::Ring(id),
        _ => ParentRef::Barycentre(id),
    }
}

fn star_facts(b: &Body) -> Option<StarFacts> {
    Some(StarFacts { star_type: b.star_type.clone()?, luminosity: b.luminosity.clone(), subclass: b.star_subclass })
}

/// Builds the prediction input for a body from what the model knows about it and its system.
pub fn body_facts(b: &Body, sys: &SystemScan, region: Option<String>) -> Option<BodyFacts> {
    let planet_class = b.planet_class.clone()?;
    let stars: Vec<SystemStar> = sys
        .bodies
        .values()
        .filter_map(|s| {
            Some(SystemStar {
                body_id: s.id,
                parent: s.parents.first().map(|(k, id)| parent_ref(k, *id)),
                distance_ls: s.distance_ls,
                facts: star_facts(s)?,
            })
        })
        .collect();
    let parents: Vec<ParentRef> = b.parents.iter().map(|(k, id)| parent_ref(k, *id)).collect();
    Some(BodyFacts {
        planet_class,
        atmosphere_type: b.atmosphere_type.clone(),
        atmosphere: b.atmosphere.clone(),
        atmosphere_composition: b.atmosphere_composition.clone(),
        gravity_g: b.gravity_ms2.map(|g| g / nexus_data::exobio::JOURNAL_G_MS2),
        temperature_k: b.temperature_k,
        pressure_atm: b.pressure_pa.map(|p| p / nexus_data::exobio::JOURNAL_ATM_PA),
        volcanism: b.volcanism.clone(),
        landable: b.landable,
        materials: b.materials.clone(),
        parent_stars: bp::resolve_parent_stars(&parents, &stars),
        distance_from_arrival_ls: b.distance_ls,
        system_name: sys.name.clone(),
        star_pos: sys.star_pos,
        region,
        bio_signal_count: (b.bio_signals > 0).then_some(b.bio_signals),
        system_stars: stars.into_iter().map(|s| s.facts).collect(),
        system_body_classes: sys.bodies.values().filter_map(|x| x.planet_class.clone()).collect(),
        orbital_period_s: b.orbital_period_s,
        ..Default::default()
    })
}

impl Exploration {
    /// Codex region known for a system (from a codex entry logged there), if any, as the exobiology data names it
    /// ("Inner Orion Spur") whatever the game's language: found by the entry's region symbol, which is the same in every
    /// language, else by its name (English names only). A region the data doesn't know keeps the name the game wrote.
    /// The Codex tab shows [`CodexRecord::region`], in the game's language.
    pub fn region_of(&self, system: &str) -> Option<String> {
        let c = self.codex.iter().rev().find(|c| c.system.eq_ignore_ascii_case(system) && !(c.region.is_empty() && c.region_symbol.is_empty()))?;
        let id = nexus_data::exobio::region_id(&c.region_symbol).or_else(|| nexus_data::exobio::region_id(&c.region));
        match id.and_then(nexus_data::exobio::region_name) {
            Some(name) => Some(name.to_string()),
            None => Some(if c.region.is_empty() { c.region_symbol.clone() } else { c.region.clone() }),
        }
    }

    /// (Re)computes species predictions for bio bodies of a system (all of them, or one).
    pub fn update_predictions(&mut self, address: u64, only: Option<u32>) {
        let Some(sys) = self.systems.get(&address) else { return };
        let region = self.region_of(&sys.name);
        let mut results: Vec<(u32, Vec<bp::Prediction>)> = Vec::new();
        for b in sys.bodies.values() {
            if b.bio_signals == 0 || only.is_some_and(|id| id != b.id) {
                continue;
            }
            if let Some(facts) = body_facts(b, sys, region.clone()) {
                results.push((b.id, bp::predict(&facts, &b.genera_for_prediction())));
            }
        }
        if let Some(sys) = self.systems.get_mut(&address) {
            for (id, preds) in results {
                if let Some(b) = sys.bodies.get_mut(&id) {
                    b.predictions = preds;
                }
            }
        }
    }
}

impl Body {
    /// Expected Vista Genomics value of the body: likelihood-weighted over all predictions.
    pub fn predicted_value(&self, bonus: bool) -> i64 {
        self.predictions.iter().map(|p| bp::expected_value(p, bonus)).sum()
    }

    /// The exobiology data's genus for the DSS genus at `i` in [`Body::genuses`]: by its codex symbol, which is the same
    /// in every language, else by its name (English names only).
    pub fn dss_genus(&self, i: usize) -> Option<&'static nexus_data::exobio::Genus> {
        self.genus_symbols
            .get(i)
            .and_then(|s| nexus_data::exobio::genus(s))
            .or_else(|| self.genuses.get(i).and_then(|n| nexus_data::exobio::genus(n)))
    }

    /// The DSS genera to predict species from: each one's codex symbol where the exobiology data knows it, else its
    /// name as the game wrote it (which then shows as a genus with no predictable species, as before).
    pub fn genera_for_prediction(&self) -> Vec<String> {
        self.genuses
            .iter()
            .enumerate()
            .map(|(i, name)| match self.genus_symbols.get(i) {
                Some(s) if nexus_data::exobio::genus(s).is_some() => s.clone(),
                _ => name.clone(),
            })
            .collect()
    }

    /// Most likely species per genus (what you'll probably find), best first.
    pub fn likely_species(&self) -> Vec<&bp::Prediction> {
        let mut seen: Vec<&str> = Vec::new();
        let mut out = Vec::new();
        for p in &self.predictions {
            if !seen.contains(&p.genus.as_str()) {
                seen.push(&p.genus);
                out.push(p);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn signal(ex: &mut Exploration, json: &str, ts: i64) {
        let f: ev::FSSSignalDiscovered = serde_json::from_str(json).expect("signal");
        ex.on_fss_signal(&f, "Orrere", Timestamp(ts));
    }

    /// A sale matches the systems it lists by name in any case, and only those.
    #[test]
    fn a_sale_marks_the_systems_it_lists() {
        let mut ex = Exploration::default();
        ex.enter_system(1, "Orrere", None, Timestamp(10));
        ex.enter_system(2, "Leesti", None, Timestamp(20));
        ex.enter_system(3, "Lave", None, Timestamp(30));
        assert_eq!(ex.on_sell(&["ORRERE".into(), "lave".into(), "Nowhere".into()], 1000, Timestamp(40)), 2);
        assert_eq!([1, 2, 3].map(|a| ex.systems[&a].sold), [true, false, true]);
    }

    /// Lines as the game wrote them (Orrere, November 2026), and an unidentified source seen twice.
    #[test]
    fn signals_sharing_a_name_stay_apart_and_take_their_latest_details() {
        let mut ex = Exploration::default();
        for (i, ts) in [(1, 100), (2, 100), (1, 200)] {
            let zone = format!(r#"{{ "SystemAddress":5306667012834, "SignalName":"$Warzone_Powerplay_Med:#index={i};", "SignalName_Localised":"Power Conflict Zone [Medium Intensity]", "SignalType":"Combat" }}"#);
            signal(&mut ex, &zone, ts);
        }
        let uss = |threat: u32| format!(r#"{{ "SystemAddress":5306667012834, "SignalName":"$USS;", "SignalName_Localised":"Unidentified signal source", "SignalType":"USS", "USSType":"$USS_Type_Salvage;", "USSType_Localised":"Degraded emissions", "SpawningFaction":"Alliance Rapid-reaction Corps", "ThreatLevel":{threat} }}"#);
        signal(&mut ex, &uss(0), 100);
        signal(&mut ex, &uss(2), 150);
        signal(&mut ex, &uss(0), 300);
        signal(&mut ex, r#"{ "SystemAddress":5306667012834, "SignalName":"BLUESTAR HAVEN [ROTV] T9V-NQH", "SignalType":"FleetCarrier", "IsStation":true }"#, 100);
        signal(&mut ex, r#"{ "SystemAddress":5306667012834, "SignalName":"BLUESTAR HAVEN [ROTV] T9V-NQH", "SignalType":"FleetCarrier", "IsStation":true }"#, 400);
        let sys = &ex.systems[&5306667012834];
        let count = |kind: &str| sys.signals.iter().filter(|s| s.kind.as_deref() == Some(kind)).count();
        assert_eq!((count("Combat"), count("USS"), count("FleetCarrier")), (2, 2, 1), "two zones, two sources (threat 0 and 2), one carrier");
        let zone = sys.signals.iter().find(|s| s.key.contains("index=1")).expect("zone 1");
        assert_eq!(zone.ts, Timestamp(200), "seen again later");
        let calm = sys.signals.iter().find(|s| s.threat == Some(0)).expect("threat 0");
        assert_eq!((calm.ts, calm.uss_type.as_deref()), (Timestamp(300), Some("Degraded emissions")));
        assert_eq!(sys.signals.iter().find(|s| s.kind.as_deref() == Some("FleetCarrier")).map(|s| s.ts), Some(Timestamp(400)));
    }
}
