//! Times every read entry point of the galaxy database on a real file (a copy: it opens the writer, which may migrate).
//!
//! ```text
//! cargo run -p nexus-galaxy --release --example perf_audit -- <db path> --list
//! cargo run -p nexus-galaxy --release --example perf_audit -- <db path> [--only <part of a name>] [--exact <name>] [--runs 3]
//! cargo run -p nexus-galaxy --release --example perf_audit -- <db path> --writes [n=2000]   (live-feed write speed, with a reader timed beside it)
//! cargo run -p nexus-galaxy --release --example perf_audit -- <db path> --stall [hours=720] [--galaxy]  (a small search beside a long scan, 100 ly or the whole galaxy, and a write)
//! cargo run -p nexus-galaxy --release --example perf_audit -- <db path> --explain <file>     (the plan of each statement in the file)
//! cargo run -p nexus-galaxy --release --example perf_audit -- <db path> --counts             (rows walked: the same on a busy PC and a quiet one)
//! cargo run -p nexus-galaxy --release --example perf_audit -- <db path> --compare            (Abnormal prices with a radius down both paths, every difference)
//! cargo run -p nexus-galaxy --release --example perf_audit -- <db path> --unpriced           (the "unpriced" anomaly indexes: carriers' orders or stations' prices)
//! ```
//!
//! Run it on a copy of a database, never a player's own: `--writes` changes prices. Each test prints one line:
//! `name | open ms | open CPU ms | first ms | first CPU ms | first MB read | later runs ms | results`. Wall time
//! depends on what else the PC is doing and on what the operating system has cached; CPU time (this process's own,
//! every thread) and the megabytes read through file reads (pages that come through the memory map aren't counted)
//! say which of the two a slow run was waiting for. Windows only; zero elsewhere. For a cold first run, start one
//! process per test (`--exact`) after emptying the operating system's cache of the file; `tools/dev/perf-audit.ps1`
//! does both, repeats each test and notes the PC's load before each run.
//!
//! `--migrate` on a copy without the price index (as after an update): searches during its build and after it.

use nexus_galaxy::*;
use std::time::Instant;

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.0
}

/// CPU time this process has used so far (user and kernel, every thread) in milliseconds, and megabytes it has read
/// through file reads.
#[cfg(windows)]
fn used() -> (f64, f64) {
    use std::ffi::c_void;
    #[repr(C)]
    #[derive(Default)]
    struct FileTime {
        low: u32,
        high: u32,
    }
    #[repr(C)]
    #[derive(Default)]
    struct IoCounters {
        read_ops: u64,
        write_ops: u64,
        other_ops: u64,
        read_bytes: u64,
        write_bytes: u64,
        other_bytes: u64,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> *mut c_void;
        fn GetProcessTimes(process: *mut c_void, creation: *mut FileTime, exit: *mut FileTime, kernel: *mut FileTime, user: *mut FileTime) -> i32;
        fn GetProcessIoCounters(process: *mut c_void, counters: *mut IoCounters) -> i32;
    }
    let (mut creation, mut exit, mut kernel, mut user) = (FileTime::default(), FileTime::default(), FileTime::default(), FileTime::default());
    let mut io = IoCounters::default();
    // SAFETY: the pseudo-handle of this process is always valid, and each pointer is to a live struct of the layout
    // the call fills in.
    unsafe {
        let me = GetCurrentProcess();
        GetProcessTimes(me, &mut creation, &mut exit, &mut kernel, &mut user);
        GetProcessIoCounters(me, &mut io);
    }
    let ticks = |t: &FileTime| ((t.high as u64) << 32 | t.low as u64) as f64;
    ((ticks(&kernel) + ticks(&user)) / 10_000.0, io.read_bytes as f64 / 1e6)
}

#[cfg(not(windows))]
fn used() -> (f64, f64) {
    (0.0, 0.0)
}

const ORRERE: [f64; 3] = [68.84375, 48.75, 76.75];
const COLONIA: [f64; 3] = [-9530.5, -910.28125, 19808.125];

type Test = (String, Box<dyn Fn(&GalaxyDb) -> usize>);

fn tests(db: &GalaxyDb) -> Vec<Test> {
    let mut v: Vec<Test> = Vec::new();
    let mut add = |name: String, f: Box<dyn Fn(&GalaxyDb) -> usize>| v.push((name, f));
    let origins = [("Orrere", ORRERE), ("Colonia", COLONIA)];
    let radii = [Some(100.0), Some(500.0), None];
    let label = |r: Option<f64>| r.map_or("galaxy".to_string(), |r| format!("{r:.0}ly"));

    // Find commodity: summary, where to buy, where to sell, latest prices.
    for g in ["gold", "hydrogenfuel", "tritium"] {
        for age in [72.0, 720.0] {
            add(format!("summary {g} {age:.0}h"), Box::new(move |db| db.commodity_summary(g, Some(age)).ok().flatten().map_or(0, |_| 1)));
        }
        for (oname, o) in origins {
            for r in radii {
                for age in [72.0, 720.0] {
                    for mode in [TradeMode::BuyFromStation, TradeMode::SellToStation] {
                        let q = CommodityQuery { commodity: g.into(), mode, origin: Some(o), max_distance_ly: r, max_age_hours: Some(age), limit: 100, ..Default::default() };
                        add(format!("search {g} {mode:?} {oname} {} {age:.0}h", label(r)), Box::new(move |db| db.search_commodity(&q).map_or(0, |v| v.len())));
                    }
                    let q = CommodityQuery { commodity: g.into(), origin: Some(o), max_distance_ly: r, max_age_hours: Some(age), limit: 100, ..Default::default() };
                    add(format!("latest {g} {oname} {} {age:.0}h", label(r)), Box::new(move |db| db.latest_prices(&q).map_or(0, |v| v.len())));
                }
            }
            // Shopping trip, Run planner, Sell my cargo: nearest first, no radius.
            let q = CommodityQuery { commodity: g.into(), origin: Some(o), sort: Sort::Nearest, limit: 12, max_age_hours: Some(72.0), ..Default::default() };
            add(format!("nearest sellers {g} {oname}"), Box::new(move |db| db.search_commodity(&q).map_or(0, |v| v.len())));
            let q = CommodityQuery { commodity: g.into(), origin: Some(o), sort: Sort::Freshest, limit: 50, ..Default::default() };
            add(format!("freshest {g} {oname} no-age"), Box::new(move |db| db.search_commodity(&q).map_or(0, |v| v.len())));
        }
    }
    // Rare goods taken as one.
    for (oname, o) in origins {
        for r in radii {
            let q = CommodityQuery { origin: Some(o), max_distance_ly: r, max_age_hours: Some(720.0), limit: 100, ..Default::default() };
            let q2 = q.clone();
            add(format!("rare search {oname} {} 720h", label(r)), Box::new(move |db| db.search_rare_goods(None, &q).map_or(0, |v| v.len())));
            add(format!("rare latest {oname} {} 720h", label(r)), Box::new(move |db| db.latest_rare_prices(None, &q2).map_or(0, |v| v.len())));
        }
    }
    add("rare summary 720h".into(), Box::new(|db| db.rare_goods_summary(None, Some(720.0)).ok().flatten().map_or(0, |_| 1)));

    // Abnormal prices: at 2x (the anomaly indexes) and at 1.25x (below 1.5x: per-market path when a radius is set).
    for (oname, o) in origins {
        for r in radii {
            for age in [72.0, 720.0] {
                for ratio in [2.0, 1.25] {
                    for mode in [TradeMode::BuyFromStation, TradeMode::SellToStation] {
                        let q = DealQuery { mode, origin: Some(o), max_distance_ly: r, min_ratio: ratio, min_pad: None, include_carriers: true, max_age_hours: Some(age), cargo_capacity: 720, limit: 200, ..Default::default() };
                        add(format!("abnormal {mode:?} {oname} {} {age:.0}h x{ratio}", label(r)), Box::new(move |db| db.price_deals(&q).map_or(0, |v| v.len())));
                    }
                }
            }
        }
    }
    // Trade routes.
    for (oname, o) in origins {
        for (radius, hop) in [(25.0, 25.0), (100.0, 25.0), (100.0, 50.0), (250.0, 50.0)] {
            for age in [72.0, 720.0] {
                let q = TradeQuery { origin: o, radius_ly: radius, max_hop_ly: hop, cargo_capacity: 720, max_age_hours: Some(age), include_carriers: false, ..Default::default() };
                add(format!("routes {oname} r{radius:.0} hop{hop:.0} {age:.0}h"), Box::new(move |db| db.trade_routes(&q).map_or(0, |v| v.len())));
            }
        }
    }
    // Hotspots, stations with services, systems, conflicts.
    for (oname, o) in origins {
        for r in radii {
            let q = HotspotQuery { origin: o, signal: "lowtemperaturediamond".into(), max_distance_ly: r, min_count: 1, limit: 50 };
            add(format!("hotspots LTD {oname} {}", label(r)), Box::new(move |db| db.hotspots_near(&q).map_or(0, |v| v.len())));
            let q = StationQuery { origin: o, max_distance_ly: r, limit: 50, ..Default::default() };
            add(format!("stations near {oname} {}", label(r)), Box::new(move |db| db.stations_near(&q).map_or(0, |v| v.len())));
            let q = StationQuery { origin: o, max_distance_ly: r, material_trader: Some(MaterialTrader::Encoded), limit: 10, ..Default::default() };
            add(format!("stations encoded trader {oname} {}", label(r)), Box::new(move |db| db.stations_near(&q).map_or(0, |v| v.len())));
            let q = StationQuery { origin: o, max_distance_ly: r, services: Services::INTERSTELLAR_FACTORS, min_pad: Some('L'), include_carriers: true, limit: 10, ..Default::default() };
            add(format!("stations factors L {oname} {}", label(r)), Box::new(move |db| db.stations_near(&q).map_or(0, |v| v.len())));
            for days in [7, 30] {
                let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0) - days * 86_400;
                let q = ConflictQuery { origin: o, max_distance_ly: r, since_unix: since, elections: true, limit: 200 };
                add(format!("conflicts {oname} {} {days}d", label(r)), Box::new(move |db| db.conflicts_near(&q).map_or(0, |s| s.hits.len())));
            }
        }
        for (radius, limit) in [(30.0, 100), (100.0, 1000), (500.0, 5000)] {
            add(format!("systems near {oname} {radius:.0}ly limit {limit}"), Box::new(move |db| db.systems_near(o, radius, limit).map_or(0, |v| v.len())));
        }
    }

    // Lookups by key and by name: taken from the file itself.
    let recent = db.recent_markets(50).unwrap_or_default();
    let orrere = db.system_by_name("Orrere").ok().flatten();
    let sol = db.system_by_name("Sol").ok().flatten();
    if let Some(s) = recent.first().cloned() {
        let mid = s.market_id;
        add("station_market (newest market)".into(), Box::new(move |db| db.station_market(mid).ok().flatten().map_or(0, |m| m.items.len())));
        add("station (by id)".into(), Box::new(move |db| db.station(mid).ok().flatten().map_or(0, |_| 1)));
        add("price_history gold (newest market)".into(), Box::new(move |db| db.price_history(mid, "gold").map_or(0, |v| v.len())));
        add("price_since gold (newest market)".into(), Box::new(move |db| db.price_since(mid, "gold").ok().flatten().map_or(0, |_| 1)));
    }
    let ids: Vec<u64> = recent.iter().map(|s| s.market_id).collect();
    add("station_market x50 (newest markets)".into(), Box::new(move |db| ids.iter().map(|&m| db.station_market(m).ok().flatten().map_or(0, |m| m.items.len())).sum()));
    add("recent_markets 200".into(), Box::new(|db| db.recent_markets(200).map_or(0, |v| v.len())));
    for sys in [orrere, sol].into_iter().flatten() {
        let (id, name) = (sys.id64, sys.name.clone());
        add(format!("stations_in_system {name}"), Box::new(move |db| db.stations_in_system(id).map_or(0, |v| v.len())));
        add(format!("system_factions {name}"), Box::new(move |db| db.system_factions(id).map_or(0, |v| v.len())));
        add(format!("bodies_in_system {name}"), Box::new(move |db| db.bodies_in_system(id).map_or(0, |v| v.len())));
        add(format!("system_by_id {name}"), Box::new(move |db| db.system_by_id(id).ok().flatten().map_or(0, |_| 1)));
        let n = name.clone();
        add(format!("system_by_name {name}"), Box::new(move |db| db.system_by_name(&n).ok().flatten().map_or(0, |_| 1)));
        let n = format!("{name} ");
        add(format!("find_bodies '{name} '"), Box::new(move |db| db.find_bodies(&n, 20).map_or(0, |v| v.len())));
    }
    for prefix in ["s", "so", "orr", "col ", "zzz"] {
        add(format!("find_systems '{prefix}'"), Box::new(move |db| db.find_systems(prefix, 10).map_or(0, |v| v.len())));
        add(format!("find_stations '{prefix}'"), Box::new(move |db| db.find_stations(prefix, 10).map_or(0, |v| v.len())));
    }
    add("body_by_name 'Earth'".into(), Box::new(|db| db.body_by_name("Earth").ok().flatten().map_or(0, |_| 1)));
    add("body_by_name (missing)".into(), Box::new(|db| db.body_by_name("No Such Body 1 a").ok().flatten().map_or(0, |_| 1)));
    add("commodities()".into(), Box::new(|db| db.commodities().len()));
    add("commodity_symbol x1000".into(), Box::new(|db| (0..1000).filter(|_| db.commodity_symbol("Low Temperature Diamonds").is_some()).count()));
    add("stats()".into(), Box::new(|db| db.stats().map_or(0, |s| s.market_rows as usize)));
    v
}

/// Live-feed write speed: the newest `n` markets sent again as new snapshots, as EDDN sends them (each replaces the
/// market's rows), while this thread times a search every 50 ms.
fn writes(db: &GalaxyDb, n: usize, path: &str) {
    let recent = db.recent_markets(n).expect("recent");
    let mut snaps = Vec::new();
    for s in &recent {
        let Some(m) = db.station_market(s.market_id).expect("market") else { continue };
        snaps.push(MarketSnapshot {
            market_id: s.market_id,
            system_name: s.system.clone(),
            station_name: s.name.clone(),
            timestamp: m.items.iter().map(|i| i.updated_unix).max().unwrap_or(0) + 60,
            items: m.items.iter().map(|i| MarketItem { symbol: i.symbol.clone(), buy: i.buy + 1, sell: i.sell + 1, mean: i.mean, stock: i.stock, stock_bracket: None, demand: i.demand, demand_bracket: None }).collect(),
            source: Source::Eddn,
            ..Default::default()
        });
    }
    let rows: usize = snaps.iter().map(|s| s.items.len()).sum();
    let n = snaps.len();
    let q = CommodityQuery { commodity: "gold".into(), origin: Some(ORRERE), max_distance_ly: Some(100.0), max_age_hours: Some(720.0), limit: 100, ..Default::default() };
    let quiet: Vec<f64> = (0..20).map(|_| { let t = Instant::now(); let _ = db.search_commodity(&q); ms(t) }).collect();
    let wal = || std::fs::metadata(format!("{path}-wal")).map(|m| m.len()).unwrap_or(0) as f64 / 1e6;
    let wal_before = wal();
    let t = Instant::now();
    db.ingest_many(snaps.into_iter().map(Ingest::Market).collect());
    let w = db.clone();
    let flusher = std::thread::spawn(move || w.flush());
    let mut busy = Vec::new();
    let mut wal_max = wal_before;
    while !flusher.is_finished() {
        let t = Instant::now();
        let _ = db.search_commodity(&q);
        busy.push(ms(t));
        wal_max = wal_max.max(wal());
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let _ = flusher.join();
    let s = t.elapsed().as_secs_f64();
    let stat = |v: &mut Vec<f64>| {
        v.sort_by(|a, b| a.total_cmp(b));
        if v.is_empty() { (0.0, 0.0) } else { (v[v.len() / 2], v[v.len() - 1]) }
    };
    let (mut quiet, mut busy) = (quiet, busy);
    let (qm, qx) = stat(&mut quiet);
    let (bm, bx) = stat(&mut busy);
    println!("writes: {n} snapshots, {rows} rows in {s:.2} s = {:.0} snapshots/s, {:.0} rows/s", n as f64 / s, rows as f64 / s);
    println!("search beside them: quiet median {qm:.1} ms max {qx:.1} ms; while writing median {bm:.1} ms max {bx:.1} ms ({} searches)", busy.len());
    println!("wal: {wal_before:.1} MB before, {wal_max:.1} MB at most, {:.1} MB after", wal());
}

/// Does a long scan hold up everything else? An Abnormal prices scan runs on one thread; 100 ms in, one market
/// report is written (the writer then wants the station index for itself), and this thread times a small search
/// every 20 ms until the scan ends.
/// `radius` `None` scans the whole galaxy (Abnormal prices' default, read through the anomaly indexes).
fn stall(db: &GalaxyDb, hours: f64, radius: Option<f64>) {
    let scan = {
        let db = db.clone();
        std::thread::spawn(move || {
            let q = DealQuery { mode: TradeMode::BuyFromStation, origin: Some(ORRERE), max_distance_ly: radius, min_ratio: 2.0, min_pad: None, include_carriers: true, max_age_hours: Some(hours), cargo_capacity: 720, limit: 200, ..Default::default() };
            let t = Instant::now();
            let n = db.price_deals(&q).map_or(0, |v| v.len());
            (ms(t), n)
        })
    };
    let q = CommodityQuery { commodity: "gold".into(), origin: Some(ORRERE), max_distance_ly: Some(100.0), max_age_hours: Some(72.0), limit: 100, ..Default::default() };
    let started = Instant::now();
    let mut wrote = false;
    let (mut before, mut after) = (Vec::new(), Vec::new());
    while !scan.is_finished() {
        if !wrote && started.elapsed().as_millis() >= 100 {
            wrote = true;
            if let Some(s) = db.recent_markets(1).ok().and_then(|v| v.into_iter().next())
                && let Ok(Some(m)) = db.station_market(s.market_id)
            {
                db.ingest(Ingest::Market(MarketSnapshot {
                    market_id: s.market_id,
                    system_name: s.system.clone(),
                    station_name: s.name.clone(),
                    timestamp: m.items.iter().map(|i| i.updated_unix).max().unwrap_or(0) + 60,
                    items: m.items.iter().map(|i| MarketItem { symbol: i.symbol.clone(), buy: i.buy + 1, sell: i.sell + 1, mean: i.mean, stock: i.stock, stock_bracket: None, demand: i.demand, demand_bracket: None }).collect(),
                    source: Source::Eddn,
                    ..Default::default()
                }));
            }
        }
        let t = Instant::now();
        let _ = db.search_commodity(&q);
        if wrote { after.push(ms(t)) } else { before.push(ms(t)) }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let (took, n) = scan.join().unwrap_or((0.0, 0));
    let max = |v: &[f64]| v.iter().copied().fold(0.0, f64::max);
    println!("scan: {took:.0} ms, {n} results; writer queue at the end: {}", db.pending());
    println!("a small search beside it: before the write {} runs, slowest {:.1} ms; after the write {} runs, slowest {:.1} ms", before.len(), max(&before), after.len(), max(&after));
}

/// Abnormal prices with a radius, down both paths: through the anomaly indexes (what the search did before) and market
/// by market (what it does now). For each question, how many deals each found, how many they share and every
/// difference: a deal only one found, or the same deal with another price or average. Lists that reach the limit (500)
/// are compared above the lower of their last values only, where both are complete.
fn compare(db: &GalaxyDb) {
    let mut questions = Vec::new();
    for (oname, o) in [("Orrere", ORRERE), ("Colonia", COLONIA)] {
        for r in [100.0, 500.0] {
            for age in [72.0, 720.0] {
                for mode in [TradeMode::BuyFromStation, TradeMode::SellToStation] {
                    let ratios: &[f64] = if oname == "Orrere" && r == 100.0 { &[1.5, 2.0] } else { &[2.0] };
                    for &ratio in ratios {
                        questions.push((format!("{mode:?} {oname} {r:.0}ly {age:.0}h x{ratio}"), DealQuery { mode, origin: Some(o), max_distance_ly: Some(r), min_ratio: ratio, min_pad: None, include_carriers: true, max_age_hours: Some(age), cargo_capacity: 720, limit: 500, ..Default::default() }));
                    }
                }
            }
        }
    }
    let key = |d: &Deal| (d.market_id, d.commodity.clone());
    let show = |d: &Deal| {
        let age = (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|t| t.as_secs() as i64).unwrap_or(0) - d.updated_unix) as f64 / 3600.0;
        format!("{} at {} / {} ({}): price {} average {} x{:.2} extra {} {:.0} ly {:.1} h old{}", d.commodity, d.station, d.system, d.market_id, d.price, d.average, d.ratio, d.extra_value, d.distance_ly.unwrap_or(-1.0), age, if d.is_carrier { " carrier" } else { "" })
    };
    for (name, q) in questions {
        let t = Instant::now();
        let a = db.price_deals_path(&q, false).expect("index path");
        let ta = ms(t);
        let t = Instant::now();
        let b = db.price_deals_path(&q, true).expect("market path");
        let tb = ms(t);
        let full = |v: &[Deal]| v.len() >= q.limit;
        let cut = [(&a, full(&a)), (&b, full(&b))].iter().filter(|(_, f)| *f).filter_map(|(v, _)| v.last().map(|d| d.extra_value)).max();
        let keep = |v: &[Deal]| -> Vec<Deal> { v.iter().filter(|d| cut.is_none_or(|c| d.extra_value > c)).cloned().collect() };
        let (a2, b2) = (keep(&a), keep(&b));
        let am: std::collections::HashMap<_, _> = a2.iter().map(|d| (key(d), d)).collect();
        let bm: std::collections::HashMap<_, _> = b2.iter().map(|d| (key(d), d)).collect();
        let only_a: Vec<&Deal> = a2.iter().filter(|d| !bm.contains_key(&key(d))).collect();
        let only_b: Vec<&Deal> = b2.iter().filter(|d| !am.contains_key(&key(d))).collect();
        let differ: Vec<(&Deal, &Deal)> = a2.iter().filter_map(|d| bm.get(&key(d)).map(|e| (d, *e))).filter(|(d, e)| d.price != e.price || d.average != e.average).collect();
        let same = a2.len() - only_a.len() - differ.len();
        let cut_text = cut.map_or(String::new(), |c| format!(" (compared above extra {c})"));
        println!("compare {name} | index path {} in {ta:.0} ms | market path {} in {tb:.0} ms{cut_text} | same {same} | only index {} | only market {} | differ {}", a.len(), b.len(), only_a.len(), only_b.len(), differ.len());
        for d in only_a.iter().take(8) {
            println!("    only index: {}", show(d));
        }
        for d in only_b.iter().take(8) {
            println!("    only market: {}", show(d));
        }
        for (d, e) in differ.iter().take(8) {
            println!("    differ: index {} | market average {} price {}", show(d), e.average, e.price);
        }
    }
}

/// What the two "unpriced" anomaly indexes hold, for deciding whether to keep them: within 72 and 720 hours, their
/// entries split into fleet carriers' orders and stations' prices (the Spansh import reports no average), and how many
/// of each are at least 1.5× and 2× off the commodity's galactic average (the most common of its 64 newest, as the app
/// takes it). Needs the price index (run the app or `--migrate` first).
fn unpriced(path: &str) {
    let conn = rusqlite::Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).expect("open");
    conn.execute_batch("PRAGMA temp_store = MEMORY; PRAGMA mmap_size = 268435456; PRAGMA cache_size = -32768;").expect("pragmas");
    let mut averages: std::collections::HashMap<i64, Option<i64>> = std::collections::HashMap::new();
    let mut average = |cid: i64| -> Option<i64> {
        *averages.entry(cid).or_insert_with(|| {
            let mut stmt = conn.prepare_cached("SELECT mean FROM market INDEXED BY market_means WHERE commodity_id = ?1 AND mean > 0 ORDER BY updated DESC LIMIT 64").expect("price index");
            let mut counts: std::collections::HashMap<i64, u32> = std::collections::HashMap::new();
            for m in stmt.query_map([cid], |r| r.get::<_, i64>(0)).expect("query").flatten() {
                *counts.entry(m).or_default() += 1;
            }
            counts.into_iter().max_by_key(|&(v, n)| (n, v)).map(|(v, _)| v)
        })
    };
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    for hours in [72, 720] {
        for (index, selling) in [("market_unpriced_buyers", true), ("market_unpriced_sellers", false)] {
            let cond = if selling { "m.mean <= 0 AND m.sell > 0 AND m.demand > 0" } else { "m.mean <= 0 AND m.buy > 0 AND m.stock > 0" };
            let sql = format!("SELECT m.commodity_id, m.buy, m.sell, s.is_carrier FROM market AS m INDEXED BY {index} JOIN stations AS s ON s.market_id = m.market_id WHERE {cond} AND m.updated >= ?1");
            let rows: Vec<(i64, i64, i64, bool)> = {
                let mut stmt = conn.prepare(&sql).expect("prepare");
                stmt.query_map([now - hours * 3600], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get::<_, i64>(3)? != 0))).expect("query").flatten().collect()
            };
            // [carrier, station] x [entries, ≥1.5×, ≥2×]
            let mut n = [[0u64; 3]; 2];
            for (cid, buy, sell, carrier) in rows {
                let k = usize::from(!carrier);
                n[k][0] += 1;
                let Some(avg) = average(cid).filter(|a| *a > 0) else { continue };
                let ratio = if selling { sell as f64 / avg as f64 } else { avg as f64 / buy as f64 };
                n[k][1] += u64::from(ratio >= 1.5);
                n[k][2] += u64::from(ratio >= 2.0);
            }
            println!("{index} within {hours} h: carriers {} entries, {} at 1.5x or more, {} at 2x; stations {} entries, {} at 1.5x or more, {} at 2x", n[0][0], n[0][1], n[0][2], n[1][0], n[1][1], n[1][2]);
        }
    }
    // What the whole-galaxy search lists: carriers' orders, stations' prices without an average, or prices with one.
    let db = GalaxyDb::open(path).expect("open");
    for hours in [72.0, 720.0] {
        for mode in [TradeMode::BuyFromStation, TradeMode::SellToStation] {
            let q = DealQuery { mode, origin: Some(ORRERE), max_distance_ly: None, min_ratio: 2.0, min_pad: None, include_carriers: true, max_age_hours: Some(hours), cargo_capacity: 720, limit: 200, ..Default::default() };
            let deals = db.price_deals(&q).unwrap_or_default();
            let mut stmt = conn.prepare_cached("SELECT m.mean FROM market AS m JOIN commodities AS c ON c.id = m.commodity_id WHERE m.market_id = ?1 AND c.symbol = ?2").expect("prepare");
            let (mut carriers, mut unpriced, mut priced) = (0, 0, 0);
            for d in &deals {
                let mean: i64 = stmt.query_row(rusqlite::params![d.market_id as i64, d.commodity], |r| r.get(0)).unwrap_or(0);
                if d.is_carrier {
                    carriers += 1;
                } else if mean <= 0 {
                    unpriced += 1;
                } else {
                    priced += 1;
                }
            }
            println!("whole galaxy {mode:?} {hours:.0} h x2, best {}: {carriers} carriers' orders, {unpriced} stations' prices without an average, {priced} with one", deals.len());
        }
    }
}

/// `EXPLAIN QUERY PLAN` for each line of `file` (one statement a line, `?N` left unbound), from the SQLite the app is
/// built with, on a reader opened as the app opens one.
fn explain(path: &str, file: &str) {
    let conn = rusqlite::Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).expect("open");
    conn.execute_batch("PRAGMA temp_store = MEMORY; PRAGMA mmap_size = 268435456; PRAGMA cache_size = -32768;").expect("pragmas");
    for sql in std::fs::read_to_string(file).expect("statements").lines().map(str::trim).filter(|l| !l.is_empty()) {
        println!("{sql}");
        match conn.prepare(&format!("EXPLAIN QUERY PLAN {sql}")) {
            Ok(mut stmt) => {
                let n = stmt.parameter_count();
                let nulls: Vec<rusqlite::types::Null> = vec![rusqlite::types::Null; n];
                let mut rows = stmt.query(rusqlite::params_from_iter(nulls)).expect("plan");
                while let Ok(Some(r)) = rows.next() {
                    println!("    {}", r.get::<_, String>(3).unwrap_or_default());
                }
            }
            Err(e) => println!("    error: {e}"),
        }
    }
}

/// What the slow searches walk, counted: the same whatever else the PC is doing. For three commodities, the entries
/// of the buyer and seller indexes (a table row is read for each one `global_average` passes) and how many it passes
/// before it has its 64 averages; for Abnormal prices, the entries of each anomaly index inside 72 and 720 hours (a
/// table row each) and the commodities among the unpriced ones (an average looked up for each that gets through
/// the station filters).
fn counts(path: &str) {
    let conn = rusqlite::Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).expect("open");
    conn.execute_batch("PRAGMA temp_store = MEMORY; PRAGMA mmap_size = 268435456; PRAGMA cache_size = -32768;").expect("pragmas");
    for symbol in ["gold", "hydrogenfuel", "tritium"] {
        let Ok(id) = conn.query_row("SELECT id FROM commodities WHERE lower(symbol) = ?1", [symbol], |r| r.get::<_, i64>(0)) else {
            println!("{symbol}: not in this database");
            continue;
        };
        for (index, cond) in [("market_buyers", "sell > 0 AND demand > 0"), ("market_sellers", "buy > 0 AND stock > 0")] {
            let mut stmt = conn.prepare(&format!("SELECT mean FROM market INDEXED BY {index} WHERE commodity_id = ?1 AND {cond}")).expect("prepare");
            let mut rows = stmt.query([id]).expect("query");
            let (mut entries, mut with_average, mut walked) = (0u64, 0u64, None);
            while let Ok(Some(r)) = rows.next() {
                entries += 1;
                if r.get::<_, i64>(0).unwrap_or(0) > 0 {
                    with_average += 1;
                    if with_average == 64 {
                        walked = Some(entries);
                    }
                }
            }
            let walked = walked.map_or(format!("all {entries} (it never finds 64)"), |n| n.to_string());
            println!("{symbol} {index}: {entries} entries, {with_average} with an average; global_average reads {walked} table rows");
        }
    }
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    for hours in [72, 720] {
        for (index, cond) in [
            ("market_sell_high", "mean > 0 AND sell > 0 AND demand > 0 AND sell * 2 >= mean * 3"),
            ("market_unpriced_buyers", "mean <= 0 AND sell > 0 AND demand > 0"),
            ("market_buy_low", "mean > 0 AND buy > 0 AND stock > 0 AND buy * 3 <= mean * 2"),
            ("market_unpriced_sellers", "mean <= 0 AND buy > 0 AND stock > 0"),
        ] {
            let sql = format!("SELECT COUNT(*), COUNT(DISTINCT commodity_id) FROM market INDEXED BY {index} WHERE {cond} AND updated >= ?1");
            match conn.query_row(&sql, [now - hours * 3600], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))) {
                Ok((entries, commodities)) => println!("{index} within {hours} h: {entries} entries (a table row read each), {commodities} commodities among them"),
                Err(e) => println!("{index} within {hours} h: {e}"),
            }
        }
    }
}

/// The first open after an update, on a database without the price index: the open's own time, a summary and an
/// Abnormal search while the writer builds the index (averages the slow way), how long the build takes and how much
/// waits for the writer meanwhile, then the same searches with the index.
fn migrate(db: &GalaxyDb, open: f64) {
    let started = Instant::now();
    println!("open {open:.0} ms; price index {:?}", db.price_index());
    let summary = |db: &GalaxyDb| {
        let t = Instant::now();
        let avg = db.commodity_summary("gold", Some(72.0)).ok().flatten().and_then(|s| s.average);
        (ms(t), avg)
    };
    let abnormal = |db: &GalaxyDb| {
        let q = DealQuery { mode: TradeMode::BuyFromStation, origin: Some(ORRERE), max_distance_ly: Some(100.0), min_ratio: 2.0, min_pad: None, include_carriers: true, max_age_hours: Some(72.0), cargo_capacity: 720, limit: 200, ..Default::default() };
        let t = Instant::now();
        let n = db.price_deals(&q).map_or(0, |v| v.len());
        (ms(t), n)
    };
    let (t, avg) = summary(db);
    println!("during the build: summary gold 72h {t:.0} ms (average {avg:?}), price index {:?}", db.price_index());
    let (t, n) = abnormal(db);
    println!("during the build: abnormal Buy Orrere 100ly 72h x2 {t:.0} ms, {n} results, price index {:?}", db.price_index());
    while matches!(db.price_index(), PriceIndex::Preparing { .. }) {
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    println!("price index {:?} after {:.1} s; writer queue {}", db.price_index(), started.elapsed().as_secs_f64(), db.pending());
    for _ in 0..2 {
        let (t, avg) = summary(db);
        println!("after: summary gold 72h {t:.1} ms (average {avg:?})");
        let (t, n) = abnormal(db);
        println!("after: abnormal Buy Orrere 100ly 72h x2 {t:.1} ms, {n} results");
    }
}

fn main() {
    let _ = tracing_subscriber::fmt().with_env_filter("warn").try_init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(path) = args.first() else {
        eprintln!("usage: perf_audit <db path> [--list] [--only <part>] [--exact <name>] [--runs 3] [--writes [n]] [--stall [hours]] [--explain <file>] [--counts]");
        std::process::exit(2);
    };
    let arg = |k: &str| args.iter().position(|a| a == k).and_then(|i| args.get(i + 1)).cloned();
    let runs: usize = arg("--runs").and_then(|s| s.parse().ok()).unwrap_or(3);
    if let Some(file) = arg("--explain") {
        explain(path, &file);
        return;
    }
    if args.iter().any(|a| a == "--counts") {
        counts(path);
        return;
    }
    if args.iter().any(|a| a == "--unpriced") {
        unpriced(path);
        return;
    }
    let t = Instant::now();
    let db = GalaxyDb::open(path).expect("open");
    let open = ms(t);
    let open_cpu = used().0;
    if args.iter().any(|a| a == "--migrate") {
        migrate(&db, open);
        return;
    }
    if args.iter().any(|a| a == "--writes") {
        writes(&db, arg("--writes").and_then(|s| s.parse().ok()).unwrap_or(2000), path);
        return;
    }
    if args.iter().any(|a| a == "--compare") {
        compare(&db);
        return;
    }
    if args.iter().any(|a| a == "--stall") {
        let radius = if args.iter().any(|a| a == "--galaxy") { None } else { Some(100.0) };
        stall(&db, arg("--stall").and_then(|s| s.parse().ok()).unwrap_or(720.0), radius);
        return;
    }
    let all = tests(&db);
    if args.iter().any(|a| a == "--list") {
        for (name, _) in &all {
            println!("{name}");
        }
        return;
    }
    let (only, exact) = (arg("--only"), arg("--exact"));
    for (name, f) in &all {
        if only.as_ref().is_some_and(|o| !name.contains(o.as_str())) || exact.as_ref().is_some_and(|e| name != e) {
            continue;
        }
        let mut times = Vec::new();
        let mut n = 0;
        let (cpu0, read0) = used();
        let (mut cpu, mut read) = (0.0, 0.0);
        for run in 0..runs.max(1) {
            let t = Instant::now();
            n = f(&db);
            times.push(ms(t));
            if run == 0 {
                let (c, r) = used();
                (cpu, read) = (c - cpu0, r - read0);
            }
        }
        let rest: Vec<String> = times.iter().skip(1).map(|t| format!("{t:.1}")).collect();
        println!("{name} | {open:.0} | {open_cpu:.0} | {:.1} | {cpu:.0} | {read:.0} | {} | {n}", times[0], rest.join(", "));
    }
}
