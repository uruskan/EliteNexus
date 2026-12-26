//! End-to-end tests of the galaxy database through its public API.

use nexus_galaxy::*;
use serde_json::json;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

/// Unique temporary database under the cargo target dir (on the same drive as the build).
struct TempDb {
    dir: PathBuf,
    db: Option<GalaxyDb>,
}

impl TempDb {
    fn new(name: &str) -> TempDb {
        static N: AtomicU64 = AtomicU64::new(0);
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
            "galaxy-{name}-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let db = GalaxyDb::open(dir.join("galaxy.db")).expect("open db");
        TempDb { dir, db: Some(db) }
    }

    fn db(&self) -> &GalaxyDb {
        self.db.as_ref().expect("db")
    }

    fn reopen(&mut self) {
        let path = self.db().path().to_path_buf();
        self.db = None;
        self.db = Some(GalaxyDb::open(path).expect("reopen"));
    }
}

impl Drop for TempDb {
    fn drop(&mut self) {
        self.db = None;
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

const SYS_A: u64 = 1001;
const SYS_B: u64 = 1002;
const SYS_C: u64 = 1003;

fn system(id: u64, name: &str, pos: [f64; 3]) -> Ingest {
    Ingest::System(SystemUpdate {
        id64: id,
        name: name.into(),
        pos: Some(pos),
        timestamp: now() - 60,
        details: Some(SystemDetails {
            population: Some(1_000_000),
            economy: Some("Industrial".into()),
            security: Some("High".into()),
            ..Default::default()
        }),
        source: Source::Eddn,
    })
}

fn station(
    mid: u64,
    name: &str,
    sys: u64,
    sys_name: &str,
    kind: &str,
    services: &[&str],
    economy: &str,
) -> Ingest {
    Ingest::Station(StationUpdate {
        market_id: mid,
        name: name.into(),
        system_id64: Some(sys),
        system_name: Some(sys_name.into()),
        station_type: Some(kind.into()),
        dist_ls: Some(500.0),
        services: Some(Services::from_names(services)),
        primary_economy: Some(economy.into()),
        economies: Some(vec![(economy.to_string(), 1.0)]),
        timestamp: now() - 60,
        ..Default::default()
    })
}

/// (symbol, buy, sell, stock, demand)
fn market(
    mid: u64,
    sys_name: &str,
    name: &str,
    ts: i64,
    items: &[(&str, i64, i64, i64, i64)],
) -> Ingest {
    Ingest::Market(MarketSnapshot {
        market_id: mid,
        system_name: sys_name.into(),
        station_name: name.into(),
        timestamp: ts,
        items: items
            .iter()
            .map(|&(s, buy, sell, stock, demand)| MarketItem {
                symbol: s.into(),
                buy,
                sell,
                mean: 0,
                stock,
                stock_bracket: Some(2),
                demand,
                demand_bracket: Some(2),
            })
            .collect(),
        ..Default::default()
    })
}

/// A at the origin, B 10 ly away, C 100 ly away; five stations selling gold.
fn populate(db: &GalaxyDb) {
    let t = now() - 30;
    db.ingest_many(vec![
        system(SYS_A, "Alpha", [0.0, 0.0, 0.0]),
        system(SYS_B, "Beta", [10.0, 0.0, 0.0]),
        system(SYS_C, "Gamma", [0.0, 100.0, 0.0]),
        station(
            1,
            "A Port",
            SYS_A,
            "Alpha",
            "Coriolis",
            &["commodities", "materialtrader", "facilitator"],
            "Industrial",
        ),
        station(
            2,
            "B Outpost",
            SYS_B,
            "Beta",
            "Outpost",
            &["commodities", "techBroker"],
            "High Tech",
        ),
        station(
            3,
            "C Orbis",
            SYS_C,
            "Gamma",
            "Orbis",
            &["commodities", "materialtrader"],
            "High Tech",
        ),
        station(
            4,
            "B-CARRIER",
            SYS_B,
            "Beta",
            "FleetCarrier",
            &["commodities"],
            "Private Enterprise",
        ),
        station(
            5,
            "B Crater",
            SYS_B,
            "Beta",
            "CraterPort",
            &["commodities"],
            "Extraction",
        ),
        market(
            1,
            "Alpha",
            "A Port",
            t,
            &[("gold", 9000, 8900, 100, 0), ("silver", 0, 5000, 0, 400)],
        ),
        market(
            2,
            "Beta",
            "B Outpost",
            t,
            &[("gold", 8500, 8400, 50, 0), ("silver", 4000, 3900, 900, 0)],
        ),
        market(
            3,
            "Gamma",
            "C Orbis",
            t,
            &[("gold", 8000, 7900, 1000, 0), ("silver", 0, 6000, 0, 50)],
        ),
        market(4, "Beta", "B-CARRIER", t, &[("gold", 7000, 0, 10, 0)]),
        market(
            5,
            "Beta",
            "B Crater",
            t,
            &[("gold", 8200, 8100, 20, 0), ("tritium", 0, 60000, 0, 10000)],
        ),
    ]);
    db.flush().expect("flush");
}

fn ids(hits: &[CommodityHit]) -> Vec<u64> {
    hits.iter().map(|h| h.market_id).collect()
}

#[test]
fn commodity_search_filters_and_sorts() {
    let t = TempDb::new("search");
    let db = t.db();
    populate(db);
    let q = CommodityQuery {
        commodity: "gold".into(),
        ..Default::default()
    };
    assert_eq!(
        ids(&db.search_commodity(&q).expect("q")),
        vec![4, 3, 5, 2, 1]
    );
    // other spellings of the commodity
    for name in ["Gold", "$gold_name;", " GOLD "] {
        let q = CommodityQuery {
            commodity: name.into(),
            ..Default::default()
        };
        assert_eq!(db.search_commodity(&q).expect("q").len(), 5, "{name}");
    }
    let q = CommodityQuery {
        commodity: "gold".into(),
        include_carriers: false,
        ..Default::default()
    };
    assert_eq!(ids(&db.search_commodity(&q).expect("q")), vec![3, 5, 2, 1]);
    let q = CommodityQuery {
        commodity: "gold".into(),
        include_planetary: false,
        ..Default::default()
    };
    assert_eq!(ids(&db.search_commodity(&q).expect("q")), vec![4, 3, 2, 1]);
    let q = CommodityQuery {
        commodity: "gold".into(),
        min_pad: Some('L'),
        ..Default::default()
    };
    assert_eq!(
        ids(&db.search_commodity(&q).expect("q")),
        vec![4, 3, 5, 1],
        "outposts have no large pad"
    );
    let q = CommodityQuery {
        commodity: "gold".into(),
        min_quantity: 60,
        ..Default::default()
    };
    assert_eq!(ids(&db.search_commodity(&q).expect("q")), vec![3, 1]);
    let q = CommodityQuery {
        commodity: "gold".into(),
        origin: Some([0.0, 0.0, 0.0]),
        max_distance_ly: Some(50.0),
        ..Default::default()
    };
    let hits = db.search_commodity(&q).expect("q");
    assert_eq!(ids(&hits), vec![4, 5, 2, 1]);
    assert_eq!(hits[0].distance_ly, Some(10.0));
    assert_eq!(hits[0].system, "Beta");
    assert_eq!(hits[0].max_pad, Some('L'));
    assert!(hits[0].is_carrier);
    assert_eq!(hits[1].station_type.as_deref(), Some("Planetary Port"));
    assert!(hits[1].is_planetary);
    let q = CommodityQuery {
        commodity: "gold".into(),
        origin: Some([0.0, 0.0, 0.0]),
        sort: Sort::Nearest,
        limit: 2,
        ..Default::default()
    };
    let hits = db.search_commodity(&q).expect("q");
    assert_eq!(hits[0].market_id, 1);
    assert_eq!(hits[0].distance_ly, Some(0.0));
    assert_eq!(hits.len(), 2);
    // sell mode: best price first, needs demand
    let q = CommodityQuery {
        commodity: "silver".into(),
        mode: TradeMode::SellToStation,
        ..Default::default()
    };
    let hits = db.search_commodity(&q).expect("q");
    assert_eq!(ids(&hits), vec![3, 1]);
    assert_eq!(hits[0].price, 6000);
    assert_eq!(hits[0].quantity, 50);
    let q = CommodityQuery {
        commodity: "no such commodity".into(),
        ..Default::default()
    };
    assert!(db.search_commodity(&q).expect("q").is_empty());
}

/// A carrier's docking access, as its market reported it, reaches the list rows (in the journal's spelling, whatever
/// the source wrote); stations, and carriers whose access was never reported, have none.
#[test]
fn carrier_access_reaches_the_lists() {
    let t = TempDb::new("access");
    let db = t.db();
    populate(db);
    // The Spansh dump writes "Squadron Friends", the journal and EDDN "squadronfriends".
    db.ingest(Ingest::Market(MarketSnapshot {
        carrier_docking_access: Some("Squadron Friends".into()),
        ..match market(4, "Beta", "B-CARRIER", now() - 20, &[("gold", 7000, 0, 10, 0)]) {
            Ingest::Market(m) => m,
            _ => unreachable!("a market"),
        }
    }));
    db.flush().expect("flush");
    let q = CommodityQuery { commodity: "gold".into(), ..Default::default() };
    // Restricted carriers are left out by default, unless they are the commander's own or restricted carriers are opted in.
    assert!(db.search_commodity(&q).expect("q").iter().all(|h| h.market_id != 4));
    assert!(db.latest_prices(&q).expect("latest").iter().all(|l| l.market_id != 4));
    let own = CommodityQuery { own_carriers: [Some(4), None], ..q.clone() };
    assert_eq!(db.search_commodity(&own).expect("own").iter().find(|h| h.market_id == 4).and_then(|h| h.carrier_access.as_deref()), Some("squadronfriends"));
    let all = CommodityQuery { include_restricted_carriers: true, ..q };
    let hits = db.search_commodity(&all).expect("all");
    let access = |id: u64| hits.iter().find(|h| h.market_id == id).and_then(|h| h.carrier_access.clone());
    assert_eq!(access(4).as_deref(), Some("squadronfriends"));
    assert_eq!(access(1), None, "a station has none");
    let latest = db.latest_prices(&all).expect("latest");
    assert_eq!(latest.iter().find(|l| l.market_id == 4).and_then(|l| l.carrier_access.as_deref()), Some("squadronfriends"));
    assert!(latest.iter().filter(|l| l.market_id != 4).all(|l| l.carrier_access.is_none()));
}

#[test]
fn age_filter_and_freshest_sort() {
    let t = TempDb::new("age");
    let db = t.db();
    populate(db);
    db.ingest(market(
        2,
        "Beta",
        "B Outpost",
        now() - 10 * 86_400 + 100_000,
        &[("gold", 8500, 8400, 50, 0)],
    ));
    // that snapshot is older than the stored one, so it is ignored
    db.flush().expect("flush");
    assert_eq!(db.stats().expect("stats").stale_markets, 1);
    db.ingest(market(
        6,
        "Beta",
        "Old Station",
        now() - 10 * 86_400,
        &[("gold", 100, 0, 5, 0)],
    ));
    db.flush().expect("flush");
    let q = CommodityQuery {
        commodity: "gold".into(),
        max_age_hours: Some(48.0),
        ..Default::default()
    };
    assert!(!ids(&db.search_commodity(&q).expect("q")).contains(&6));
    let q = CommodityQuery {
        commodity: "gold".into(),
        ..Default::default()
    };
    assert_eq!(ids(&db.search_commodity(&q).expect("q"))[0], 6);
    let q = CommodityQuery {
        commodity: "gold".into(),
        sort: Sort::Freshest,
        ..Default::default()
    };
    assert_eq!(
        *ids(&db.search_commodity(&q).expect("q"))
            .last()
            .expect("hits"),
        6
    );
}

#[test]
fn station_market_and_history() {
    let t = TempDb::new("market");
    let db = t.db();
    populate(db);
    let ts = now() - 30;
    db.ingest(market(
        1,
        "Alpha",
        "A Port",
        ts + 10,
        &[("gold", 9100, 8900, 100, 0), ("silver", 0, 5000, 0, 400)],
    ));
    db.ingest(market(
        1,
        "Alpha",
        "A Port",
        ts + 20,
        &[("gold", 9100, 8900, 90, 0), ("silver", 0, 5000, 0, 400)],
    ));
    db.flush().expect("flush");
    let m = db.station_market(1).expect("q").expect("station");
    assert_eq!(m.station.name, "A Port");
    assert_eq!(m.station.station_type.as_deref(), Some("Coriolis Starport"));
    assert_eq!(m.station.commodity_count, 2);
    assert_eq!(m.station.market_updated_unix, ts + 20);
    assert_eq!(m.system.as_ref().map(|s| s.name.as_str()), Some("Alpha"));
    let gold = m.items.iter().find(|i| i.symbol == "gold").expect("gold");
    assert_eq!(gold.name, "Gold");
    assert_eq!(gold.category, "Metals");
    assert_eq!(gold.stock, 90);
    let h = db.price_history(1, "Gold").expect("history");
    assert_eq!(
        h.iter().map(|p| p.buy).collect::<Vec<_>>(),
        vec![9000, 9100],
        "{h:?}"
    );
    assert!(
        db.price_history(1, "silver").expect("history").is_empty(),
        "unchanged prices add no history"
    );
    assert!(db.station_market(999).expect("q").is_none());
}

/// The price history count shown on Market › Database is kept by the writer instead of counted on every look
/// (counting a month of live prices took seconds): it must match the rows stored, also after reopening.
#[test]
fn price_history_count_is_kept() {
    let mut t = TempDb::new("history-count");
    let db = t.db();
    populate(db);
    let ts = now() - 30;
    for (i, gold) in [(10, 9100), (20, 9100), (30, 9200)] {
        db.ingest(market(1, "Alpha", "A Port", ts + i, &[("gold", gold, 8900, 100, 0), ("silver", 0, 5000, 0, 400)]));
    }
    db.flush().expect("flush");
    let stored = db.price_history(1, "gold").expect("history").len() as u64;
    assert_eq!(stored, 4, "two changes, each with the price before and after");
    assert_eq!(db.stats().expect("stats").price_history_rows, Some(stored));
    t.reopen();
    t.db().flush().expect("flush");
    assert_eq!(t.db().stats().expect("stats").price_history_rows, Some(stored));
}

/// History older than the 30 days kept is pruned (in batches) when the writer starts, and the kept count follows.
#[test]
fn old_price_history_is_pruned_and_uncounted() {
    let mut t = TempDb::new("history-prune");
    let db = t.db();
    populate(db);
    let old = now() - 40 * 86_400;
    for (i, gold) in [(0, 9000), (10, 9100), (20, 9200)] {
        db.ingest(market(9, "Alpha", "Old Port", old + i, &[("gold", gold, 8900, 100, 0)]));
    }
    db.flush().expect("flush");
    // 9000 → 9100 → 9200: three points (each change stores the price before it, unless already there).
    assert_eq!(db.price_history(9, "gold").expect("history").len(), 3);
    t.reopen();
    t.db().flush().expect("flush");
    assert!(t.db().price_history(9, "gold").expect("history").is_empty());
    assert_eq!(t.db().stats().expect("stats").price_history_rows, Some(0));
}

/// A market report from a fleet carrier: (symbol, buy, sell, stock, demand).
fn carrier_report(mid: u64, sys_name: &str, name: &str, ts: i64, items: &[(&str, i64, i64, i64, i64)]) -> Ingest {
    match market(mid, sys_name, name, ts, items) {
        Ingest::Market(m) => Ingest::Market(MarketSnapshot { station_type: Some("FleetCarrier".into()), ..m }),
        other => other,
    }
}

/// How long a carrier's buy order has stood, from the reports the database compared: since a change, since it
/// appeared, at least since the market was first reported (or since the 30 days kept), or not known. A station's
/// prices aren't followed that way.
#[test]
fn how_long_an_order_stood() {
    let mut t = TempDb::new("since");
    let db = t.db();
    populate(db);
    let n = now();
    const D: i64 = 86_400;
    let carrier = |mid: u64, ts: i64, items: &[(&str, i64, i64, i64, i64)]| carrier_report(mid, "Beta", "B-CARRIER", ts, items);
    // Changed from 50,000 to 55,000 twelve days ago, reported unchanged since.
    for (ts, p) in [(n - 20 * D, 50_000), (n - 12 * D, 55_000), (n - 3 * D, 55_000), (n - 3600, 55_000)] {
        db.ingest(carrier(21, ts, &[("tritium", 0, p, 0, 9_000)]));
    }
    // The same price on every report for 25 days.
    for ts in [n - 25 * D, n - 10 * D, n - 7200] {
        db.ingest(carrier(22, ts, &[("tritium", 0, 101_000, 0, 8_000)]));
    }
    // A buy order that appeared since the report six days ago (which had only gold).
    db.ingest(carrier(23, n - 6 * D, &[("gold", 8_000, 0, 400, 0)]));
    db.ingest(carrier(23, n - 3 * 3600, &[("gold", 8_000, 0, 380, 0), ("tritium", 0, 62_000, 0, 5_000)]));
    // One report only.
    db.ingest(carrier(24, n - 5 * 3600, &[("tritium", 0, 58_000, 0, 2_500)]));
    // Followed for 40 days, changed 35 days ago: those changes are pruned (on the next start).
    for (ts, p) in [(n - 40 * D, 40_000), (n - 35 * D, 45_000), (n - 3600, 45_000)] {
        db.ingest(carrier(25, ts, &[("tritium", 0, p, 0, 1_000)]));
    }
    // A station, whose limpets come and go between reports.
    db.ingest(market(27, "Beta", "B Port", n - 2 * D, &[("gold", 9_000, 0, 100, 0)]));
    db.ingest(market(27, "Beta", "B Port", n - D, &[("gold", 9_000, 0, 100, 0), ("drones", 101, 0, 1_000, 0)]));
    db.flush().expect("flush");
    assert_eq!(db.price_since(27, "gold").expect("since").and_then(|s| s.buy), Some(Stood::Unknown), "a station isn't followed");
    assert!(db.price_history(27, "drones").expect("history").is_empty(), "nor are first appearances at a station recorded");
    let sell = |db: &GalaxyDb, mid: u64| db.price_since(mid, "tritium").expect("since").and_then(|s| s.sell);
    assert_eq!(sell(db, 21), Some(Stood::Since { since: n - 12 * D, before: n - 20 * D, previous: 50_000 }));
    assert_eq!(sell(db, 22), Some(Stood::AtLeast { since: n - 25 * D }));
    assert_eq!(sell(db, 23), Some(Stood::Since { since: n - 3 * 3600, before: n - 6 * D, previous: 0 }), "a new order");
    assert_eq!(sell(db, 24), Some(Stood::AtLeast { since: n - 5 * 3600 }));
    assert_eq!(db.price_since(21, "tritium").expect("since").and_then(|s| s.buy), None, "it doesn't sell tritium");
    assert_eq!(db.price_since(21, "gold").expect("since"), None, "not on its market");
    // The new order's points don't show as price changes of their own: the report before it lists nothing.
    let h = db.price_history(23, "tritium").expect("history");
    assert_eq!(h.iter().map(|p| (p.ts_unix, p.sell)).collect::<Vec<_>>(), vec![(n - 6 * D, 0), (n - 3 * 3600, 62_000)]);

    t.reopen();
    let db = t.db();
    db.flush().expect("flush");
    match sell(db, 25) {
        // At least the 30 days kept: what came before is gone.
        Some(Stood::AtLeast { since }) => assert!((since - (n - 30 * D)).abs() < 600, "{since} vs {}", n - 30 * D),
        other => panic!("{other:?}"),
    }
    assert_eq!(sell(db, 21), Some(Stood::Since { since: n - 12 * D, before: n - 20 * D, previous: 50_000 }), "kept");
}

/// A report stored by an older version, which records no first appearances and leaves `history_since` alone, breaks
/// the chain: the history starts afresh from that report, so an order that appeared in it isn't taken for one that
/// stood since the report before.
#[test]
fn an_older_version_breaks_the_chain() {
    let mut t = TempDb::new("since-gap");
    populate(t.db());
    let n = now();
    const D: i64 = 86_400;
    t.db().ingest(carrier_report(26, "Beta", "C-CARRIER", n - 10 * D, &[("gold", 8_000, 0, 400, 0)]));
    t.db().flush().expect("flush");
    // The older version stores the report of six days ago, where a tritium buy order appeared.
    let path = t.db().path().to_path_buf();
    t.db = None;
    rusqlite::Connection::open(&path)
        .expect("open")
        .execute_batch(&format!(
            "UPDATE stations SET market_updated = {ts} WHERE market_id = 26;
             DELETE FROM market WHERE market_id = 26;
             INSERT INTO market (market_id, commodity_id, buy, sell, mean, stock, demand, updated)
                 SELECT 26, id, 8000, 0, 0, 400, 0, {ts} FROM commodities WHERE symbol = 'gold';
             INSERT INTO market (market_id, commodity_id, buy, sell, mean, stock, demand, updated)
                 SELECT 26, id, 0, 62000, 0, 0, 5000, {ts} FROM commodities WHERE symbol = 'tritium';",
            ts = n - 6 * D
        ))
        .expect("the older version's report");
    t.db = Some(GalaxyDb::open(&path).expect("reopen"));
    t.db().ingest(carrier_report(26, "Beta", "C-CARRIER", n - 3600, &[("gold", 8_000, 0, 380, 0), ("tritium", 0, 62_000, 0, 5_000)]));
    t.db().flush().expect("flush");
    let sell = t.db().price_since(26, "tritium").expect("since").and_then(|s| s.sell);
    assert_eq!(sell, Some(Stood::AtLeast { since: n - 6 * D }), "from the older version's report, not ten days ago");
}

/// The live feed's "updates stored" counts what changed the database: not a bare rock it doesn't keep, a market
/// report older than the one stored, or a report that changes nothing.
#[test]
fn counted_ingest_counts_what_was_stored() {
    let t = TempDb::new("counted");
    let db = t.db();
    populate(db);
    let stored = std::sync::Arc::new(AtomicU64::new(0));
    let body = |id: u32, class: &str, bio: u32| {
        Ingest::Body(BodyUpdate {
            system_id64: SYS_A,
            body_id: id,
            name: Some(format!("Alpha {id}")),
            scan: Some(BodyScan { planet_class: class.into(), landable: true, ..Default::default() }),
            signals: (bio > 0).then(|| BodySignals { bio, ..Default::default() }),
            timestamp: now() - 100,
            source: Source::Eddn,
            ..Default::default()
        })
    };
    let rock = body(3, "Rocky body", 0);
    let bio = body(4, "Rocky body", 2);
    let fresh = market(1, "Alpha", "A Port", now() - 10, &[("gold", 9_200, 9_000, 100, 0)]);
    let stale = market(1, "Alpha", "A Port", now() - 20, &[("gold", 9_300, 9_100, 100, 0)]);
    db.ingest_counted(vec![rock.clone(), bio.clone(), fresh, stale], stored.clone());
    db.flush().expect("flush");
    assert_eq!(stored.load(Ordering::Relaxed), 2, "the biology body and the newer market");
    // The same bodies again: nothing changes.
    db.ingest_counted(vec![rock, bio], stored.clone());
    db.flush().expect("flush");
    assert_eq!(stored.load(Ordering::Relaxed), 2);
    // A new system counts; uncounted ingests leave the counter alone.
    db.ingest_counted(vec![system(SYS_C + 10, "Delta", [5.0, 5.0, 5.0])], stored.clone());
    db.ingest(system(SYS_C + 11, "Epsilon", [6.0, 6.0, 6.0]));
    db.flush().expect("flush");
    assert_eq!(stored.load(Ordering::Relaxed), 3);
}

/// Without price history, nothing can be said about how long a price stood.
#[test]
fn no_history_no_since() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("galaxy-nohistory-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    {
        let db = GalaxyDb::open_with(dir.join("galaxy.db"), GalaxyOptions { price_history: false, ..Default::default() }).expect("open");
        populate(&db);
        db.ingest(market(1, "Alpha", "A Port", now() - 10, &[("gold", 9_100, 8_900, 100, 0)]));
        db.flush().expect("flush");
        assert_eq!(db.price_since(1, "gold").expect("since").and_then(|s| s.buy), Some(Stood::Unknown));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn market_before_system_is_linked_later() {
    let t = TempDb::new("link");
    let db = t.db();
    db.ingest(market(
        42,
        "Nowhere",
        "Lonely Hub",
        now() - 5,
        &[("gold", 9000, 0, 10, 0)],
    ));
    db.flush().expect("flush");
    let st = db.station(42).expect("q").expect("station");
    assert_eq!(st.system_id64, None);
    let near = CommodityQuery {
        commodity: "gold".into(),
        origin: Some([500.0, 0.0, 0.0]),
        max_distance_ly: Some(20.0),
        ..Default::default()
    };
    assert!(db.search_commodity(&near).expect("q").is_empty());
    db.ingest(system(77, "NOWHERE", [500.0, 1.0, 0.0]));
    db.flush().expect("flush");
    let st = db.station(42).expect("q").expect("station");
    assert_eq!(st.system_id64, Some(77));
    assert_eq!(st.pos, Some([500.0, 1.0, 0.0]));
    let hits = db.search_commodity(&near).expect("q");
    assert_eq!(ids(&hits), vec![42]);
    assert_eq!(db.stations_in_system(77).expect("q").len(), 1);
}

#[test]
fn carrier_moves_with_its_market() {
    let t = TempDb::new("carrier");
    let db = t.db();
    populate(db);
    db.ingest(market(
        4,
        "Gamma",
        "B-CARRIER",
        now() - 1,
        &[("gold", 7000, 0, 10, 0)],
    ));
    db.flush().expect("flush");
    let st = db.station(4).expect("q").expect("carrier");
    assert_eq!(st.system, "Gamma");
    assert_eq!(st.system_id64, Some(SYS_C));
    assert!(st.is_carrier);
    let near_c = CommodityQuery {
        commodity: "gold".into(),
        origin: Some([0.0, 100.0, 0.0]),
        max_distance_ly: Some(1.0),
        ..Default::default()
    };
    assert_eq!(ids(&db.search_commodity(&near_c).expect("q")), vec![4, 3]);
}

#[test]
fn stations_near_with_services() {
    let t = TempDb::new("services");
    let db = t.db();
    populate(db);
    let base = StationQuery {
        origin: [0.0, 0.0, 0.0],
        include_carriers: true,
        ..Default::default()
    };
    let all = db.stations_near(&base).expect("q");
    assert_eq!(all.len(), 5);
    assert_eq!(all[0].station.market_id, 1);
    let q = StationQuery {
        material_trader: Some(MaterialTrader::Manufactured),
        ..base.clone()
    };
    let hits = db.stations_near(&q).expect("q");
    assert_eq!(
        hits.iter().map(|h| h.station.market_id).collect::<Vec<_>>(),
        vec![1]
    );
    let q = StationQuery {
        material_trader: Some(MaterialTrader::Encoded),
        ..base.clone()
    };
    let hits = db.stations_near(&q).expect("q");
    assert_eq!(
        hits.iter().map(|h| h.station.market_id).collect::<Vec<_>>(),
        vec![3]
    );
    assert_eq!(hits[0].distance_ly, 100.0);
    let q = StationQuery {
        tech_broker: Some(TechBroker::Guardian),
        ..base.clone()
    };
    assert_eq!(db.stations_near(&q).expect("q")[0].station.market_id, 2);
    let q = StationQuery {
        services: Services::INTERSTELLAR_FACTORS,
        ..base.clone()
    };
    assert_eq!(db.stations_near(&q).expect("q").len(), 1);
    let q = StationQuery {
        max_distance_ly: Some(50.0),
        min_pad: Some('L'),
        include_carriers: false,
        ..base.clone()
    };
    let ids: Vec<u64> = db
        .stations_near(&q)
        .expect("q")
        .iter()
        .map(|h| h.station.market_id)
        .collect();
    assert_eq!(ids, vec![1, 5]);
    let q = StationQuery {
        max_dist_ls: Some(100.0),
        ..base
    };
    assert!(db.stations_near(&q).expect("q").is_empty());
}

#[test]
fn trade_routes_find_the_best_hop() {
    let t = TempDb::new("trade");
    let db = t.db();
    let ts = now() - 60;
    db.ingest_many(vec![
        system(SYS_A, "Alpha", [0.0, 0.0, 0.0]),
        system(SYS_B, "Beta", [10.0, 0.0, 0.0]),
        system(SYS_C, "Gamma", [0.0, 100.0, 0.0]),
        station(
            1,
            "A Port",
            SYS_A,
            "Alpha",
            "Coriolis",
            &["commodities"],
            "Industrial",
        ),
        station(
            2,
            "B Port",
            SYS_B,
            "Beta",
            "Orbis",
            &["commodities"],
            "Refinery",
        ),
        station(
            3,
            "C Port",
            SYS_C,
            "Gamma",
            "Orbis",
            &["commodities"],
            "Refinery",
        ),
        market(
            1,
            "Alpha",
            "A Port",
            ts,
            &[
                ("gold", 9000, 8900, 1000, 0),
                ("silver", 4000, 3900, 1000, 0),
            ],
        ),
        market(
            2,
            "Beta",
            "B Port",
            ts,
            &[("gold", 0, 12000, 0, 1000), ("silver", 0, 4100, 0, 1000)],
        ),
        market(3, "Gamma", "C Port", ts, &[("gold", 0, 20000, 0, 1000)]),
    ]);
    db.flush().expect("flush");
    let q = TradeQuery {
        origin: [0.0, 0.0, 0.0],
        radius_ly: 50.0,
        max_hop_ly: 20.0,
        cargo_capacity: 100,
        ..Default::default()
    };
    let routes = db.trade_routes(&q).expect("routes");
    assert_eq!(routes.len(), 1, "one route per station pair: {routes:?}");
    let r = &routes[0];
    assert_eq!((r.from.market_id, r.to.market_id), (1, 2));
    assert_eq!(r.commodity, "gold");
    assert_eq!(r.commodity_name, "Gold");
    assert_eq!(r.profit_per_ton, 3000);
    assert_eq!(r.units, 100);
    assert_eq!(r.total_profit, 300_000);
    assert_eq!(r.hop_ly, 10.0);
    let q = TradeQuery {
        capital: Some(450_000),
        ..q.clone()
    };
    assert_eq!(db.trade_routes(&q).expect("routes")[0].units, 50);
    let q = TradeQuery {
        max_hop_ly: 5.0,
        ..q
    };
    assert!(db.trade_routes(&q).expect("routes").is_empty());
    // bigger radius: the far, better buyer is in reach of nothing within 20 ly, but within 150 ly
    let q = TradeQuery {
        origin: [0.0, 0.0, 0.0],
        radius_ly: 200.0,
        max_hop_ly: 150.0,
        cargo_capacity: 10,
        ..Default::default()
    };
    let routes = db.trade_routes(&q).expect("routes");
    assert_eq!((routes[0].from.market_id, routes[0].to.market_id), (1, 3));
    assert_eq!(routes[0].total_profit, 110_000);
}

#[test]
fn trade_routes_from_one_station() {
    let t = TempDb::new("trade-from");
    let db = t.db();
    let ts = now() - 60;
    let mut batch = vec![
        system(SYS_A, "Alpha", [0.0, 0.0, 0.0]),
        system(SYS_B, "Beta", [10.0, 0.0, 0.0]),
        station(1, "A Port", SYS_A, "Alpha", "Coriolis", &["commodities"], "Industrial"),
        station(2, "A Carrier", SYS_A, "Alpha", "FleetCarrier", &["commodities"], "Carrier"),
        // Two hours old.
        market(1, "Alpha", "A Port", ts - 7200, &[("gold", 9000, 8900, 1000, 0)]),
        market(2, "Alpha", "A Carrier", ts, &[("silver", 4000, 3900, 1000, 0)]),
    ];
    // Five buyers of gold (and silver) in Beta, the best price first.
    for i in 0..5u64 {
        let name = format!("B Port {i}");
        let sell = 12_000 - i as i64 * 100;
        batch.push(station(10 + i, &name, SYS_B, "Beta", "Orbis", &["commodities"], "Refinery"));
        batch.push(market(10 + i, "Beta", &name, ts, &[("gold", 0, sell, 0, 1000), ("silver", 0, 4500, 0, 1000)]));
    }
    db.ingest_many(batch);
    db.flush().expect("flush");
    let q = TradeQuery {
        origin: [0.0, 0.0, 0.0],
        radius_ly: 50.0,
        max_hop_ly: 20.0,
        cargo_capacity: 100,
        ..Default::default()
    };
    let ends = |q: &TradeQuery| -> Vec<(u64, u64, String)> {
        db.trade_routes(q)
            .expect("routes")
            .into_iter()
            .map(|r| (r.from.market_id, r.to.market_id, r.commodity))
            .collect()
    };
    let around = ends(&q);
    assert_eq!(around.len(), 3, "three buyers per seller: {around:?}");
    assert!(around.iter().all(|(from, _, c)| *from == 1 && c == "gold"), "carriers are left out: {around:?}");
    // From A Port, every buyer within reach.
    let here = ends(&TradeQuery { from_market: Some(1), ..q.clone() });
    assert_eq!(
        here.iter().map(|(_, to, _)| *to).collect::<Vec<_>>(),
        [10, 11, 12, 13, 14]
    );
    // Docked at the carrier: its routes, though the search leaves carriers out.
    let carrier = ends(&TradeQuery { from_market: Some(2), ..q.clone() });
    assert_eq!(carrier.len(), 5);
    assert!(carrier.iter().all(|(from, _, c)| *from == 2 && c == "silver"));
    // A station with no known market has none, nor one whose prices are older than the age limit.
    assert!(ends(&TradeQuery { from_market: Some(99), ..q.clone() }).is_empty());
    let hour = |from| TradeQuery {
        from_market: Some(from),
        max_age_hours: Some(1.0),
        ..q.clone()
    };
    assert!(ends(&hour(1)).is_empty(), "A Port's prices are two hours old");
    assert_eq!(ends(&hour(2)).len(), 5);
}

#[test]
fn systems_and_factions() {
    let t = TempDb::new("systems");
    let db = t.db();
    populate(db);
    let s = db.system_by_name("beta").expect("q").expect("beta");
    assert_eq!(s.id64, SYS_B);
    assert_eq!(s.population, Some(1_000_000));
    let near = db.systems_near([0.0, 0.0, 0.0], 50.0, 10).expect("q");
    assert_eq!(
        near.iter().map(|h| h.system.id64).collect::<Vec<_>>(),
        vec![SYS_A, SYS_B]
    );
    assert_eq!(db.find_systems("Ga", 10).expect("q")[0].name, "Gamma");
    // FSDJump from EDDN with factions, newer than populate()
    let ts = nexus_journal::Timestamp(now() - 5).to_iso();
    let v = json!({
        "$schemaRef": "https://eddn.edcd.io/schemas/journal/1",
        "header": {"uploaderID": "x", "softwareName": "test", "softwareVersion": "1"},
        "message": {"timestamp": ts, "event": "FSDJump", "StarSystem": "Beta", "SystemAddress": SYS_B,
            "StarPos": [10.0, 0.0, 0.0], "SystemAllegiance": "Federation", "SystemGovernment": "$government_Democracy;",
            "Population": 5000, "SystemFaction": {"Name": "Beta Party", "FactionState": "Boom"},
            "Factions": [{"Name": "Beta Party", "FactionState": "Boom", "Government": "Democracy", "Influence": 0.6,
                          "Allegiance": "Federation", "ActiveStates": [{"State": "Boom"}]},
                         {"Name": "Beta Pirates", "FactionState": "None", "Government": "Anarchy", "Influence": 0.4,
                          "Allegiance": "Independent"}]}
    });
    assert_eq!(db.ingest_eddn(&v), 1);
    db.flush().expect("flush");
    let s = db.system_by_id(SYS_B).expect("q").expect("beta");
    assert_eq!(s.controlling_faction.as_deref(), Some("Beta Party"));
    assert_eq!(s.controlling_faction_state.as_deref(), Some("Boom"));
    assert_eq!(s.population, Some(5000));
    assert_eq!(s.government.as_deref(), Some("Democracy"));
    let f = db.system_factions(SYS_B).expect("q");
    assert_eq!(f.len(), 2);
    assert_eq!(f[0].name, "Beta Party");
    assert_eq!(f[0].influence, Some(0.6));
    assert_eq!(f[0].active_states, vec!["Boom".to_string()]);
    // an older FSDJump does not overwrite newer state
    let mut old = v.clone();
    old["message"]["timestamp"] = json!(nexus_journal::Timestamp(now() - 3600).to_iso());
    old["message"]["Population"] = json!(1);
    db.ingest_eddn(&old);
    db.flush().expect("flush");
    assert_eq!(
        db.system_by_id(SYS_B).expect("q").expect("beta").population,
        Some(5000)
    );
}

#[test]
fn conflicts_follow_the_latest_report() {
    let t = TempDb::new("conflicts");
    let db = t.db();
    let jump = |age: i64, with_list: bool| {
        let mut v = json!({
            "$schemaRef": "https://eddn.edcd.io/schemas/journal/1",
            "header": {"uploaderID": "x", "softwareName": "test", "softwareVersion": "1"},
            "message": {"timestamp": nexus_journal::Timestamp(now() - age).to_iso(), "event": "FSDJump",
                "StarSystem": "Orrere", "SystemAddress": 77, "StarPos": [3.0, 4.0, 0.0], "Population": 3900014409u64,
                "SystemGovernment": "$government_Anarchy;", "SystemSecurity": "$GAlAXY_MAP_INFO_state_anarchy;",
                "Factions": [
                    {"Name": "Orrere Energy Company", "FactionState": "CivilWar", "Government": "Corporate", "Influence": 0.35,
                     "Allegiance": "Independent", "ActiveStates": [{"State": "CivilWar"}]},
                    {"Name": "Union of Orrere", "FactionState": "CivilWar", "Government": "Democracy", "Influence": 0.36,
                     "Allegiance": "Independent", "ActiveStates": [{"State": "CivilWar"}]}]}
        });
        if with_list {
            v["message"]["Conflicts"] = json!([{"WarType": "civilwar", "Status": "active",
                "Faction1": {"Name": "Orrere Energy Company", "Stake": "Kimbrough's Folly", "WonDays": 3},
                "Faction2": {"Name": "Union of Orrere", "Stake": "Fahlbusch's Mine", "WonDays": 2}}]);
        }
        v
    };
    let near = |elections: bool| {
        db.conflicts_near(&ConflictQuery { origin: [0.0; 3], max_distance_ly: Some(20.0), since_unix: now() - 86_400, elections, limit: 10 })
            .expect("query")
    };

    // The game's list: who fights whom, the stakes and the score.
    assert_eq!(db.ingest_eddn(&jump(600, true)), 1);
    db.flush().expect("flush");
    let scan = near(false);
    assert_eq!(scan.systems_reported, 1);
    let [hit] = scan.hits.as_slice() else { panic!("{scan:?}") };
    assert!(hit.detailed);
    assert_eq!((hit.system.as_str(), hit.kind, hit.status, hit.distance_ly), ("Orrere", ConflictKind::CivilWar, ConflictStatus::Active, 5.0));
    assert_eq!(hit.government.as_deref(), Some("Anarchy"));
    assert_eq!(hit.sides[0].stake.as_deref(), Some("Kimbrough's Folly"));
    assert_eq!((hit.sides[0].won_days, hit.sides[1].won_days), (Some(3), Some(2)));
    assert_eq!(hit.sides[1].influence, Some(0.36));

    // An older report changes nothing; a newer one without the list (factions still at war) falls back to the states.
    db.ingest_eddn(&jump(3_600, false));
    db.flush().expect("flush");
    assert!(near(false).hits[0].detailed);
    db.ingest_eddn(&jump(60, false));
    db.flush().expect("flush");
    let scan = near(false);
    let [hit] = scan.hits.as_slice() else { panic!("{scan:?}") };
    assert!(!hit.detailed);
    assert_eq!(hit.sides.iter().map(|s| (s.faction.as_str(), s.won_days)).collect::<Vec<_>>(), [("Union of Orrere", None), ("Orrere Energy Company", None)]);

    // The war is over: a report with peaceful factions and no list clears it.
    let mut peace = jump(10, false);
    for f in peace["message"]["Factions"].as_array_mut().expect("factions") {
        f["FactionState"] = json!("None");
        f.as_object_mut().expect("faction").remove("ActiveStates");
    }
    db.ingest_eddn(&peace);
    db.flush().expect("flush");
    assert!(near(true).hits.is_empty());
}

#[test]
fn factions_replace_on_newer_info() {
    let t = TempDb::new("factions");
    let db = t.db();
    let mk = |ts: i64, names: &[&str]| {
        Ingest::System(SystemUpdate {
            id64: 5,
            name: "Five".into(),
            pos: Some([1.0, 2.0, 3.0]),
            timestamp: ts,
            details: Some(SystemDetails {
                controlling_faction: Some(names[0].to_string()),
                factions: Some(
                    names
                        .iter()
                        .map(|n| FactionUpdate {
                            name: n.to_string(),
                            influence: Some(0.5),
                            ..Default::default()
                        })
                        .collect(),
                ),
                ..Default::default()
            }),
            source: Source::Eddn,
        })
    };
    db.ingest(mk(1000, &["One", "Two"]));
    db.ingest(mk(2000, &["Three"]));
    db.ingest(mk(1500, &["Stale"]));
    db.flush().expect("flush");
    let f = db.system_factions(5).expect("q");
    assert_eq!(
        f.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(),
        vec!["Three"]
    );
    assert_eq!(
        db.system_by_id(5)
            .expect("q")
            .expect("sys")
            .controlling_faction
            .as_deref(),
        Some("Three")
    );
}

/// A report of system `id`'s factions (name, influence 0..=1) at `ts`, from `source`; it is `id * 10 - 10` ly above
/// 3, 4, 0 (system 1 is 5 ly from the origin).
fn factions_report(id: u64, name: &str, ts: i64, source: Source, factions: &[(&str, f64)]) -> Ingest {
    Ingest::System(SystemUpdate {
        id64: 100 + id,
        name: name.into(),
        pos: Some([3.0, 4.0, id as f64 * 10.0 - 10.0]),
        timestamp: ts,
        details: Some(SystemDetails {
            population: Some(1_000_000),
            controlling_faction: factions.first().map(|f| f.0.to_string()),
            factions: Some(factions.iter().map(|&(n, i)| FactionUpdate { name: n.into(), influence: Some(i), ..Default::default() }).collect()),
            conflicts: Some(Vec::new()),
            ..Default::default()
        }),
        source,
    })
}

#[test]
fn a_followed_faction_keeps_each_tick_days_last_report() {
    let t = TempDb::new("following");
    let db = t.db();
    let now = now();
    let day = 86_400;
    // A tick hour half a day from now: a report an hour either side of `now - k days` is in that tick day.
    let hour = ((now / 3600 + 12) % 24) as u32;
    let today = tick_day(now, hour);
    db.follow_factions(vec!["mother gaia".into()], hour);
    db.ingest_many(vec![
        factions_report(1, "Near", now - 3 * day, Source::Eddn, &[("Mother Gaia", 0.30), ("Rival", 0.70)]),
        // Older, the same day: doesn't overwrite it.
        factions_report(1, "Near", now - 3 * day - 3600, Source::Eddn, &[("Mother Gaia", 0.20), ("Rival", 0.80)]),
        factions_report(1, "Near", now - 60, Source::Journal, &[("Mother Gaia", 0.35), ("Rival", 0.65)]),
        // EDDN's copy of the commander's own report.
        factions_report(1, "Near", now - 60, Source::Eddn, &[("Mother Gaia", 0.35), ("Rival", 0.65)]),
        // Late, and older than the stored report: still yesterday's.
        factions_report(1, "Near", now - day, Source::Eddn, &[("Mother Gaia", 0.33), ("Rival", 0.67)]),
        // A system without a followed faction keeps nothing.
        factions_report(2, "Other", now - 2 * day, Source::Eddn, &[("Somebody", 1.0)]),
        factions_report(2, "Other", now - 60, Source::Eddn, &[("Somebody", 1.0)]),
    ]);
    db.flush().expect("flush");

    let q = FactionQuery { faction: "Mother Gaia".into(), origin: Some([0.0; 3]), today, days: 7 };
    let o = db.faction_overview(&q).expect("overview");
    assert_eq!(o.systems.len(), 1);
    let near = &o.systems[0];
    assert_eq!((near.updated_unix, near.own_report, near.distance_ly), (now - 60, true, 5.0), "the commander's own report, though EDDN's copy came after it");
    let pct = |v: &[Option<f64>]| v.iter().map(|x| x.map(|p| p.round() as i64)).collect::<Vec<_>>();
    let gaia = near.mine("Mother Gaia").expect("there");
    assert_eq!(pct(&gaia.history), [Some(35), Some(33), None, Some(30), None, None, None], "today, yesterday, a gap, three days ago");
    assert_eq!(pct(&near.factions[0].history)[..4], [Some(65), Some(67), None, Some(70)], "every faction of its systems");
    assert_eq!(o.history_since, Some(today - 3));

    let other = db.faction_overview(&FactionQuery { faction: "Somebody".into(), ..q.clone() }).expect("other");
    assert_eq!(other.systems.len(), 1, "where it stands is known");
    assert!(other.systems[0].factions[0].history.iter().all(Option::is_none) && other.history_since.is_none(), "but nothing was kept");

    // Followed from now on: what's stored is kept at once, today's report.
    db.follow_factions(vec!["Mother Gaia".into(), "Somebody".into()], hour);
    db.flush().expect("flush");
    let other = db.faction_overview(&FactionQuery { faction: "Somebody".into(), ..q }).expect("other");
    assert_eq!(pct(&other.systems[0].factions[0].history)[..3], [Some(100), None, None]);
    assert_eq!(other.history_since, Some(today));
    assert_eq!(db.faction_search("some", 5).expect("search"), vec![FactionHit { name: "Somebody".into(), systems: 1, leads: 1 }]);
}

#[test]
fn ring_hotspots() {
    let t = TempDb::new("rings");
    let db = t.db();
    db.ingest(system(9, "Ringworld", [3.0, 4.0, 0.0]));
    let saa = json!({"timestamp": "2026-10-12T09:00:00Z", "event": "SAASignalsFound", "BodyName": "Ringworld 1 A Ring",
        "SystemAddress": 9, "BodyID": 7,
        "Signals": [{"Type": "Painite", "Count": 2}, {"Type": "LowTemperatureDiamond", "Count": 1}]});
    assert_eq!(db.ingest_journal("SAASignalsFound", &saa), 1);
    db.flush().expect("flush");
    let q = HotspotQuery {
        origin: [0.0, 0.0, 0.0],
        signal: "painite".into(),
        ..Default::default()
    };
    let hits = db.hotspots_near(&q).expect("q");
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].distance_ly, 5.0);
    assert_eq!(hits[0].count, 2);
    assert_eq!(hits[0].system, "Ringworld");
    let q = HotspotQuery {
        origin: [0.0, 0.0, 0.0],
        signal: "Low Temperature Diamonds".into(),
        ..Default::default()
    };
    assert_eq!(db.hotspots_near(&q).expect("q").len(), 1);
    let q = HotspotQuery {
        origin: [0.0, 0.0, 0.0],
        signal: "painite".into(),
        min_count: 3,
        ..Default::default()
    };
    assert!(db.hotspots_near(&q).expect("q").is_empty());
}

#[test]
fn updates_are_published_after_commit() {
    let t = TempDb::new("updates");
    let db = t.db();
    let rx = db.subscribe_updates();
    populate(db);
    let got: Vec<MarketUpdate> = rx.try_iter().collect();
    assert_eq!(got.len(), 5);
    let u = got.iter().find(|u| u.market_id == 3).expect("update for 3");
    assert_eq!(u.system, "Gamma");
    assert_eq!(u.pos, Some([0.0, 100.0, 0.0]));
    assert_eq!(u.commodities, 2);
    let st = db.stats().expect("stats");
    assert_eq!(st.stations, 5);
    assert_eq!(st.stations_with_market, 5);
    assert_eq!(st.market_rows, 9);
    assert_eq!(st.systems, 3);
    assert!(st.commodities > 350);
    assert!(st.db_bytes > 0);
    assert_eq!(db.recent_markets(2).expect("q").len(), 2);
    assert_eq!(db.find_stations("b", 10).expect("q").len(), 3);
    assert_eq!(db.find_stations("B cr", 10).expect("q")[0].market_id, 5);
    assert!(db.find_stations("100%", 10).expect("q").is_empty());
}

#[test]
fn eddn_messages_end_to_end() {
    let t = TempDb::new("eddn");
    let db = t.db();
    let fsd = json!({"$schemaRef": "https://eddn.edcd.io/schemas/journal/1", "header": {"uploaderID": "x", "softwareName": "t", "softwareVersion": "1"},
        "message": {"timestamp": "2026-10-12T09:00:00Z", "event": "FSDJump", "StarSystem": "Sol", "SystemAddress": 10477373803u64,
                    "StarPos": [0.0, 0.0, 0.0], "Population": 18320926115u64, "SystemEconomy": "$economy_Refinery;"}});
    let docked = json!({"$schemaRef": "https://eddn.edcd.io/schemas/journal/1", "header": {"uploaderID": "x", "softwareName": "t", "softwareVersion": "1"},
        "message": {"timestamp": "2026-10-12T09:01:00Z", "event": "Docked", "StationName": "Daedalus", "StationType": "Orbis",
                    "StarSystem": "Sol", "SystemAddress": 10477373803u64, "MarketID": 128016384u64, "StarPos": [0.0, 0.0, 0.0],
                    "StationServices": ["dock", "commodities", "shipyard", "outfitting", "blackmarket"],
                    "StationEconomy": "$economy_Refinery;", "DistFromStarLS": 230.4,
                    "LandingPads": {"Small": 10, "Medium": 13, "Large": 6}}});
    let commodity = json!({"$schemaRef": "https://eddn.edcd.io/schemas/commodity/3", "header": {"uploaderID": "x", "softwareName": "t", "softwareVersion": "1"},
        "message": {"systemName": "Sol", "stationName": "Daedalus", "marketId": 128016384u64, "timestamp": "2026-10-12T09:02:00Z",
                    "commodities": [{"name": "tritium", "meanPrice": 50000, "buyPrice": 0, "stock": 0, "stockBracket": 0,
                                     "sellPrice": 51000, "demand": 3000, "demandBracket": 2}]}});
    let mut test = commodity.clone();
    test["$schemaRef"] = json!("https://eddn.edcd.io/schemas/commodity/3/test");
    assert_eq!(db.ingest_eddn(&test), 0);
    db.ingest(Ingest::Raw(RawIngest::Eddn(fsd)));
    assert_eq!(db.ingest_eddn(&docked), 2);
    assert_eq!(db.ingest_eddn(&commodity), 1);
    db.flush().expect("flush");
    let m = db.station_market(128016384).expect("q").expect("Daedalus");
    assert_eq!(m.station.system_id64, Some(10477373803));
    assert_eq!(m.station.pos, Some([0.0, 0.0, 0.0]));
    assert_eq!(m.station.max_pad, Some('L'));
    assert_eq!(m.station.dist_ls, Some(230.4));
    assert!(
        m.station
            .services
            .contains(Services::SHIPYARD | Services::BLACK_MARKET)
    );
    assert_eq!(m.items.len(), 1);
    assert_eq!(
        m.system.as_ref().and_then(|s| s.economy.clone()).as_deref(),
        Some("Refinery")
    );
    let q = CommodityQuery {
        commodity: "Tritium".into(),
        mode: TradeMode::SellToStation,
        origin: Some([1.0, 1.0, 1.0]),
        max_distance_ly: Some(10.0),
        ..Default::default()
    };
    let hits = db.search_commodity(&q).expect("q");
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].price, 51000);
}

// ---------------------------------------------------------------------------------------------
// Bodies (footfall, signals)
// ---------------------------------------------------------------------------------------------

const SWOILZ: u64 = 908552967066;

fn eddn_msg(schema: &str, message: serde_json::Value) -> serde_json::Value {
    json!({"$schemaRef": format!("https://eddn.edcd.io/schemas/{schema}"),
           "header": {"uploaderID": "x", "softwareName": "t", "softwareVersion": "1", "gameversion": "4.4.1.1"},
           "message": message})
}

/// A landable planet `Scan` as EDDN relays it.
fn planet_scan(ts: i64, body_id: u32, name: &str, footfalled: bool) -> serde_json::Value {
    json!({"timestamp": nexus_journal::Timestamp(ts).to_iso(), "event": "Scan", "ScanType": "Detailed", "BodyName": name,
        "BodyID": body_id, "StarSystem": "Swoilz MH-W c17-3", "SystemAddress": SWOILZ, "DistanceFromArrivalLS": 1209.4,
        "TerraformState": "", "PlanetClass": "High metal content body", "Atmosphere": "thin carbon dioxide atmosphere",
        "AtmosphereType": "CarbonDioxide", "Volcanism": "", "SurfaceGravity": 0.876, "SurfaceTemperature": 165.2,
        "SurfacePressure": 1107.5, "Landable": true, "WasDiscovered": true, "WasMapped": false, "WasFootfalled": footfalled,
        "StarPos": [-28.8, -112.4, -96.9]})
}

#[test]
fn bodies_merge_footfall_and_signals() {
    let mut t = TempDb::new("bodies");
    let db = t.db();
    let t0 = now() - 10 * 86_400;
    let a4 = "Swoilz MH-W c17-3 A 4";
    // FSS signals arrive first (as in the journal), then the scan: a biology body, kept from EDDN.
    let fss = eddn_msg(
        "fssbodysignals/1",
        json!({"timestamp": nexus_journal::Timestamp(t0).to_iso(), "event": "FSSBodySignals", "BodyName": a4, "BodyID": 6,
            "SystemAddress": SWOILZ, "StarSystem": "Swoilz MH-W c17-3", "StarPos": [-28.8, -112.4, -96.9],
            "Signals": [{"Type": "$SAA_SignalType_Biological;", "Count": 4}]}),
    );
    assert_eq!(db.ingest_eddn(&fss), 1);
    assert_eq!(db.ingest_eddn(&eddn_msg("journal/1", planet_scan(t0 + 1, 6, a4, false))), 1);
    // Bare rock from EDDN is not kept; our own scan of it is.
    db.ingest_eddn(&eddn_msg("journal/1", planet_scan(t0 + 2, 7, "Swoilz MH-W c17-3 A 5", false)));
    db.ingest_journal("Scan", &planet_scan(t0 + 3, 8, "Swoilz MH-W c17-3 A 6", false));
    db.flush().expect("flush");

    let bodies = db.bodies_in_system(SWOILZ).expect("q");
    assert_eq!(bodies.iter().map(|b| b.body_id).collect::<Vec<_>>(), vec![6, 8], "{bodies:#?}");
    let b = &bodies[0];
    assert_eq!(b.name.as_deref(), Some(a4));
    assert_eq!(b.bio_signals, Some(4));
    assert_eq!(b.planet_class.as_deref(), Some("High metal content body"));
    assert_eq!(b.atmosphere_type.as_deref(), Some("CarbonDioxide"));
    assert!((b.gravity_g.expect("g") - 0.0893).abs() < 1e-3);
    assert_eq!(b.landable, Some(true));
    assert_eq!(b.was_footfalled, Some(Seen { value: false, at_unix: t0 + 1 }));
    assert_eq!(b.footfall_source, Some(Source::Eddn));
    assert_eq!(b.was_discovered.map(|s| s.value), Some(true));
    assert_eq!(bodies[1].source, Source::Journal);
    assert!(db.system_by_id(SWOILZ).expect("q").is_none(), "Scan/FSSBodySignals add no system rows");

    // DSS genera, then another commander samples organics there: footfalled.
    let dss = eddn_msg(
        "journal/1",
        json!({"timestamp": nexus_journal::Timestamp(t0 + 100).to_iso(), "event": "SAASignalsFound", "BodyName": a4,
            "SystemAddress": SWOILZ, "BodyID": 6, "StarSystem": "Swoilz MH-W c17-3", "StarPos": [-28.8, -112.4, -96.9],
            "Signals": [{"Type": "$SAA_SignalType_Biological;", "Count": 4}],
            "Genuses": [{"Genus": "$Codex_Ent_Bacterial_Genus_Name;"}, {"Genus": "$Codex_Ent_Stratum_Genus_Name;"},
                        {"Genus": "$Codex_Ent_Tubus_Genus_Name;"}, {"Genus": "$Codex_Ent_Tussocks_Genus_Name;"}]}),
    );
    db.ingest_eddn(&dss);
    let organic = eddn_msg(
        "scanorganic/1",
        json!({"timestamp": nexus_journal::Timestamp(t0 + 5000).to_iso(), "event": "ScanOrganic", "ScanType": "Log",
            "Genus": "$Codex_Ent_Stratum_Genus_Name;", "Species": "$Codex_Ent_Stratum_07_Name;", "SystemAddress": SWOILZ,
            "BodyID": 6, "StarSystem": "Swoilz MH-W c17-3", "StarPos": [-28.8, -112.4, -96.9]}),
    );
    db.ingest_eddn(&organic);
    // A scan made before the landing but delivered late (and a newer FSS count) can't undo it.
    db.ingest_eddn(&eddn_msg("journal/1", planet_scan(t0 + 4000, 6, a4, false)));
    db.ingest_eddn(&fss);
    db.flush().expect("flush");
    let b = db.body_by_name("swoilz mh-w c17-3 a 4").expect("q").expect("A 4");
    assert_eq!(b.genera.len(), 4);
    assert_eq!(b.was_footfalled, Some(Seen { value: true, at_unix: t0 + 5000 }));
    assert_eq!(b.updated_unix, t0 + 5000);
    // An EDDN scan of a body we already have (bare rock we scanned ourselves) updates it.
    db.ingest_eddn(&eddn_msg("journal/1", planet_scan(t0 + 6000, 8, "Swoilz MH-W c17-3 A 6", true)));
    db.flush().expect("flush");
    let a6 = db.body_by_name("Swoilz MH-W c17-3 A 6").expect("q").expect("A 6");
    assert_eq!(a6.was_footfalled, Some(Seen { value: true, at_unix: t0 + 6000 }));
    assert_eq!(a6.footfall_source, Some(Source::Eddn));
    assert!(db.body_by_name("Swoilz MH-W c17-3 A 5").expect("q").is_none());
    // Prefix search finds a system's bodies (e.g. when the system itself isn't stored).
    let found = db.find_bodies("SWOILZ MH-W C17-3 ", 10).expect("q");
    assert_eq!(found.len(), 2);
    assert!(db.find_bodies("Swoilz MH-W c17-30 ", 10).expect("q").is_empty());

    // Replaying the same observations (the journal history at every start) writes nothing new.
    let before = db.bodies_in_system(SWOILZ).expect("q");
    db.ingest_journal("Scan", &planet_scan(t0 + 3, 8, "Swoilz MH-W c17-3 A 6", false));
    db.ingest_eddn(&dss);
    db.flush().expect("flush");
    assert_eq!(db.bodies_in_system(SWOILZ).expect("q"), before);
    t.reopen();
    assert_eq!(t.db().bodies_in_system(SWOILZ).expect("q"), before);
}

#[test]
fn all_eddn_bodies_option_keeps_bare_rock() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("galaxy-allbodies-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    {
        let opts = GalaxyOptions { all_eddn_bodies: true, ..GalaxyOptions::default() };
        let db = GalaxyDb::open_with(dir.join("galaxy.db"), opts).expect("open");
        db.ingest_eddn(&eddn_msg("journal/1", planet_scan(now() - 60, 7, "Swoilz MH-W c17-3 A 5", false)));
        db.flush().expect("flush");
        assert_eq!(db.bodies_in_system(SWOILZ).expect("q").len(), 1);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn handle_is_clone_send_sync() {
    fn check<T: Clone + Send + Sync + 'static>() {}
    check::<GalaxyDb>();
    check::<MarketUpdate>();
}

#[test]
fn data_survives_reopen() {
    let mut t = TempDb::new("reopen");
    populate(t.db());
    t.reopen();
    assert_eq!(t.db().stats().expect("stats").stations, 5);
    let q = CommodityQuery {
        commodity: "gold".into(),
        ..Default::default()
    };
    assert_eq!(t.db().search_commodity(&q).expect("q").len(), 5);
}

#[test]
fn reads_run_while_writing() {
    let t = TempDb::new("concurrent");
    let db = t.db().clone();
    populate(&db);
    let writer = {
        let db = db.clone();
        std::thread::spawn(move || {
            for i in 0..400u64 {
                db.ingest(market(
                    1000 + i,
                    "Alpha",
                    &format!("Station {i}"),
                    now() - 5,
                    &[("gold", 9000 + i as i64, 0, 10, 0)],
                ));
            }
            db.flush().expect("flush");
        })
    };
    let q = CommodityQuery {
        commodity: "gold".into(),
        origin: Some([0.0; 3]),
        max_distance_ly: Some(20.0),
        ..Default::default()
    };
    for _ in 0..200 {
        db.search_commodity(&q).expect("query during writes");
    }
    writer.join().expect("writer thread");
    let q = CommodityQuery { limit: 1000, ..q };
    assert_eq!(db.search_commodity(&q).expect("q").len(), 404);
}

// ---------------------------------------------------------------------------------------------
// Spansh import
// ---------------------------------------------------------------------------------------------

fn sample(name: &str) -> serde_json::Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs/research/spansh-samples")
        .join(name);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    serde_json::from_str(&text).expect("sample json")
}

/// Records in the dump framing: `[`, one tab-indented record per line with trailing commas, `]`.
fn dump_framing(records: &[serde_json::Value]) -> Vec<u8> {
    let mut s = String::from("[\n");
    for (i, r) in records.iter().enumerate() {
        s.push('\t');
        s.push_str(&r.to_string());
        if i + 1 < records.len() {
            s.push(',');
        }
        s.push('\n');
    }
    s.push_str("]\n");
    s.into_bytes()
}

fn gzip(data: &[u8]) -> Vec<u8> {
    use std::io::Write;
    let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    e.write_all(data).expect("gzip");
    e.finish().expect("gzip")
}

#[test]
fn spansh_galaxy_records_import() {
    let t = TempDb::new("spansh");
    let db = t.db();
    let mut records = Vec::new();
    records.extend(
        sample("galaxy_populated.first_record.trimmed.json")
            .as_array()
            .cloned()
            .unwrap_or_default(),
    );
    records.extend(
        sample("galaxy_stations.first_record.trimmed.json")
            .as_array()
            .cloned()
            .unwrap_or_default(),
    );
    records.push(sample("dump_sol.response.trimmed.json")); // {"system": {...}} wrapper
    records.extend(
        sample("systems_1day.first_records.json")
            .as_array()
            .cloned()
            .unwrap_or_default(),
    );
    records.extend(
        sample("factions.first_record.trimmed.json")
            .as_array()
            .cloned()
            .unwrap_or_default(),
    );
    let data = gzip(&dump_framing(&records));
    let mut calls = 0;
    let summary = db
        .import_spansh_dump(&data[..], |p| {
            calls += 1;
            assert!(p.bytes_read > 0);
            true
        })
        .expect("import");
    assert!(calls >= 1);
    assert!(!summary.cancelled);
    assert_eq!(summary.stream_error, None);
    let p = &summary.progress;
    assert_eq!(p.parse_errors, 0);
    assert_eq!(p.records, records.len() as u64);
    assert_eq!(p.bytes_read, data.len() as u64);
    assert_eq!(p.systems, 6); // populated + stations + Sol + 3 systems records
    assert_eq!(p.stations, 2 + 3 + 3); // HD 219286 + carrier + Sol orbital + Mercury surface
    assert_eq!(p.faction_presences, 2);

    let sol = db.system_by_name("Sol").expect("q").expect("Sol");
    assert_eq!(sol.pos, Some([0.0, 0.0, 0.0]));
    assert_eq!(sol.controlling_power.as_deref(), Some("Jerome Archer"));
    assert_eq!(sol.powerplay_state.as_deref(), Some("Stronghold"));
    assert_eq!(sol.security.as_deref(), Some("High"));
    assert_eq!(sol.controlling_faction.as_deref(), Some("Mother Gaia"));
    let factions = db.system_factions(sol.id64).expect("q");
    assert_eq!(factions[0].name, "Mother Gaia");
    assert_eq!(
        factions[0].recovering_states,
        vec!["Public Holiday".to_string()]
    );

    let daedalus = db.station_market(128016384).expect("q").expect("Daedalus");
    assert_eq!(
        daedalus.station.station_type.as_deref(),
        Some("Orbis Starport")
    );
    assert_eq!(daedalus.station.max_pad, Some('L'));
    assert_eq!(daedalus.items.len(), 3);
    assert!(
        daedalus
            .items
            .iter()
            .any(|i| i.symbol == "advancedcatalysers" && i.sell == 3501 && i.demand == 2855292)
    );
    assert_eq!(daedalus.prohibited.len(), 3);
    let walz = db.station(3534389760).expect("q").expect("Walz Depot");
    assert!(walz.is_planetary);
    assert_eq!(walz.station_type.as_deref(), Some("Planetary Outpost"));
    let carrier = db.station(3708716800).expect("q").expect("carrier");
    assert!(carrier.is_carrier);
    assert_eq!(carrier.pos, Some([-34608.78125, 513.34375, 26058.59375]));
    let q = CommodityQuery {
        commodity: "tritium".into(),
        ..Default::default()
    };
    assert_eq!(ids(&db.search_commodity(&q).expect("q")), vec![3708716800]);
    // systems dump: coordinates only
    let ga = db
        .system_by_name("Great Annihilator")
        .expect("q")
        .expect("GA");
    assert_eq!(ga.pos, Some([354.84375, -42.4375, 22997.21875]));
    assert_eq!(ga.updated_unix, 0, "no state from a systems dump");
    // factions dump: presence + controlling faction (the system is only known from that dump)
    let hip = db
        .system_by_name("HIP 104256")
        .expect("q")
        .expect("HIP 104256");
    assert_eq!(
        hip.controlling_faction.as_deref(),
        Some("\"Fearless\" Bounty Hunters Corp.")
    );

    // importing the same dump again changes nothing (markets are not newer)
    let again = db.import_spansh_dump(&data[..], |_| true).expect("import");
    assert_eq!(again.stale_markets, p.markets);
}

#[test]
fn spansh_import_plain_cancel_and_truncation() {
    let t = TempDb::new("spansh2");
    let db = t.db();
    let records = sample("systems_1day.first_records.json")
        .as_array()
        .cloned()
        .unwrap_or_default();
    let plain = dump_framing(&records);
    let s = db
        .import_spansh_dump(&plain[..], |_| false)
        .expect("import");
    assert!(s.cancelled);
    assert_eq!(
        s.progress.systems, 3,
        "the first chunk is imported before the callback"
    );
    // truncated gzip: what was read is imported, the error is reported
    let gz = gzip(&dump_framing(&records));
    let s = db
        .import_spansh_dump(&gz[..gz.len() - 10], |_| true)
        .expect("import");
    assert!(s.stream_error.is_some());
    // garbage lines are counted, not fatal
    let s = db.import_spansh_dump(&b"[\n\t{\"id64\": 5, \"name\": \"X\", \"coords\": {\"x\": 1, \"y\": 2, \"z\": 3}},\n\tnot json,\n]\n"[..], |_| true)
        .expect("import");
    assert_eq!(s.progress.parse_errors, 1);
    assert_eq!(s.progress.systems, 1);
}

/// (symbol, buy, sell, mean, stock, demand)
fn priced(mid: u64, sys_name: &str, name: &str, kind: Option<&str>, items: &[(&str, i64, i64, i64, i64, i64)]) -> Ingest {
    Ingest::Market(MarketSnapshot {
        market_id: mid,
        system_name: sys_name.into(),
        station_name: name.into(),
        station_type: kind.map(Into::into),
        timestamp: now() - 30,
        items: items
            .iter()
            .map(|&(s, buy, sell, mean, stock, demand)| MarketItem {
                symbol: s.into(),
                buy,
                sell,
                mean,
                stock,
                stock_bracket: Some(2),
                demand,
                demand_bracket: Some(2),
            })
            .collect(),
        ..Default::default()
    })
}

#[test]
fn price_deals_rank_by_value_and_fill_carrier_averages() {
    let t = TempDb::new("deals");
    let db = t.db();
    let carrier = 3_700_000_001u64;
    db.ingest_many(vec![
        system(SYS_A, "Alpha", [0.0, 0.0, 0.0]),
        system(SYS_B, "Beta", [10.0, 0.0, 0.0]),
        system(SYS_C, "Gamma", [100.0, 0.0, 0.0]),
        station(11, "Alpha Port", SYS_A, "Alpha", "Coriolis", &["dock", "commodities"], "Industrial"),
        station(12, "Beta Hub", SYS_B, "Beta", "Coriolis", &["dock", "commodities"], "Industrial"),
        station(13, "Far Out", SYS_C, "Gamma", "Coriolis", &["dock", "commodities"], "Industrial"),
        station(carrier, "X9X-99X", SYS_B, "Beta", "FleetCarrier", &["dock", "commodities"], "Carrier"),
        // Alpha: gold only 20 % over average (below the threshold); painite 50 % over.
        priced(11, "Alpha", "Alpha Port", Some("Coriolis"), &[("gold", 0, 60_000, 50_000, 0, 1000), ("painite", 0, 600_000, 400_000, 0, 60)]),
        // Beta: gold 40 % over; silver sold at a fifth of the average; tritium sold slightly cheap.
        priced(
            12,
            "Beta",
            "Beta Hub",
            Some("Coriolis"),
            &[("gold", 0, 70_000, 50_000, 0, 2000), ("silver", 1_000, 0, 5_000, 10_000, 0), ("tritium", 40_000, 0, 50_000, 100, 0)],
        ),
        // The carrier pays double for tritium but reports no average (as carriers do).
        priced(carrier, "Beta", "X9X-99X", Some("FleetCarrier"), &[("tritium", 0, 100_000, 0, 0, 1000)]),
        // Far away: the best gold price, outside the radius.
        priced(13, "Gamma", "Far Out", Some("Coriolis"), &[("gold", 0, 200_000, 50_000, 0, 1000)]),
    ]);
    db.flush().expect("flush");

    let q = DealQuery { origin: Some([0.0; 3]), max_distance_ly: Some(50.0), cargo_capacity: 500, ..Default::default() };
    let sell = db.price_deals(&q).expect("deals");
    let names: Vec<(&str, &str)> = sell.iter().map(|d| (d.commodity.as_str(), d.station.as_str())).collect();
    assert_eq!(names, vec![("tritium", "X9X-99X"), ("painite", "Alpha Port"), ("gold", "Beta Hub")]);
    assert_eq!(sell[0].average, 50_000, "carrier row uses the average other stations report");
    assert_eq!(sell[0].extra_value, 50_000 * 500, "capped by the hold");
    assert_eq!(sell[1].extra_value, 200_000 * 60, "capped by demand");
    assert!((sell[2].ratio - 1.4).abs() < 1e-9);

    let no_carriers = db.price_deals(&DealQuery { include_carriers: false, ..q.clone() }).expect("deals");
    assert!(no_carriers.iter().all(|d| !d.is_carrier));

    let buy = db.price_deals(&DealQuery { mode: TradeMode::BuyFromStation, ..q.clone() }).expect("deals");
    let names: Vec<&str> = buy.iter().map(|d| d.commodity.as_str()).collect();
    assert_eq!(names, vec!["silver", "tritium"], "silver at a fifth of the average beats tritium at 80 %");
    assert_eq!(buy[0].extra_value, 4_000 * 500);

    let anywhere = db.price_deals(&DealQuery { max_distance_ly: None, ..q }).expect("deals");
    assert_eq!(anywhere[0].station, "Far Out", "150 000 Cr over average beats the carrier when distance does not matter");
}

#[test]
fn commodity_summary_and_latest_prices() {
    let t = TempDb::new("summary");
    let db = t.db();
    let carrier = 3_700_000_002u64;
    let ts = now() - 600;
    db.ingest_many(vec![
        system(SYS_A, "Alpha", [0.0, 0.0, 0.0]),
        system(SYS_B, "Beta", [10.0, 0.0, 0.0]),
        system(SYS_C, "Gamma", [100.0, 0.0, 0.0]),
        station(21, "Alpha Port", SYS_A, "Alpha", "Coriolis", &["dock", "commodities"], "Industrial"),
        station(22, "Beta Hub", SYS_B, "Beta", "Outpost", &["dock", "commodities"], "Industrial"),
        station(23, "Far Out", SYS_C, "Gamma", "Coriolis", &["dock", "commodities"], "Industrial"),
        station(carrier, "Q2Q-22Q", SYS_B, "Beta", "FleetCarrier", &["dock", "commodities"], "Carrier"),
        // Alpha sells gold, Beta and Far Out buy it, the carrier buys it too (no average reported).
        market(21, "Alpha", "Alpha Port", ts - 300, &[("gold", 9_000, 8_800, 500, 0)]),
        market(22, "Beta", "Beta Hub", ts - 200, &[("gold", 0, 9_500, 0, 40)]),
        market(23, "Gamma", "Far Out", ts - 100, &[("gold", 0, 9_900, 0, 2_000)]),
        market(carrier, "Beta", "Q2Q-22Q", ts, &[("gold", 0, 12_000, 0, 10)]),
    ]);
    // Alpha re-priced, listing its own gold the way the game does: demand 1, demand bracket 0 ("no demand").
    let mut producer = priced(21, "Alpha", "Alpha Port", Some("Coriolis"), &[("gold", 9_000, 8_800, 9_400, 500, 1)]);
    if let Ingest::Market(m) = &mut producer {
        m.items[0].demand_bracket = Some(0);
    }
    db.ingest(producer);
    db.flush().expect("flush");

    let s = db.commodity_summary("Gold", Some(72.0)).expect("summary").expect("known commodity");
    assert_eq!((s.symbol.as_str(), s.name.as_str(), s.category.as_str()), ("gold", "Gold", "Metals"));
    assert_eq!((s.sellers, s.carrier_sellers, s.buyers, s.carrier_buyers), (1, 0, 3, 1), "the producer's demand 1 is no demand");
    let sell = CommodityQuery { commodity: "gold".into(), mode: TradeMode::SellToStation, ..Default::default() };
    assert!(db.search_commodity(&sell).expect("sell").iter().all(|h| h.station != "Alpha Port"));
    assert_eq!((s.lowest_buy, s.highest_sell), (Some(9_000), Some(12_000)));
    assert_eq!(s.average, Some(9_400));
    assert!(db.commodity_summary("no such thing", None).expect("summary").is_none());
    // Thargoid salvage resolves by its display name although its symbol is UnknownArtifact2.
    let probe = db.commodity_summary("thargoid probe", None).expect("summary").expect("known");
    assert_eq!((probe.symbol.as_str(), probe.sellers, probe.buyers), ("unknownartifact2", 0, 0));

    // Newest first, one row per market with both prices.
    let q = CommodityQuery { commodity: "gold".into(), origin: Some([0.0; 3]), ..Default::default() };
    let latest = db.latest_prices(&q).expect("latest");
    let names: Vec<&str> = latest.iter().map(|l| l.station.as_str()).collect();
    assert_eq!(names, vec!["Alpha Port", "Q2Q-22Q", "Far Out", "Beta Hub"], "the re-priced Alpha Port is newest");
    assert_eq!((latest[0].buy, latest[0].sell, latest[0].stock, latest[0].demand, latest[0].mean), (9_000, 8_800, 500, 0, 9_400));
    assert_eq!(latest[2].distance_ly, Some(100.0));
    assert!(latest[1].is_carrier);
    // The commodity search filters apply.
    let near = db
        .latest_prices(&CommodityQuery { max_distance_ly: Some(50.0), include_carriers: false, min_pad: Some('L'), ..q.clone() })
        .expect("latest");
    let names: Vec<&str> = near.iter().map(|l| l.station.as_str()).collect();
    assert_eq!(names, vec!["Alpha Port"], "Far Out is too far, the carrier is excluded, the outpost has no large pad");
    let busy = db.latest_prices(&CommodityQuery { min_quantity: 100, ..q }).expect("latest");
    assert_eq!(busy.len(), 2, "stock or demand of at least 100: Alpha Port and Far Out");
}

/// Rare goods taken as one commodity: George Lucas sells two of them (Azure Milk is Foods, Leestian
/// Evil Juice Legal Drugs), each a row of its own that says which it is; a category narrows them;
/// normal goods stay out; the one-commodity search is unchanged. A carrier's row, which reports no
/// average, has its good's own.
#[test]
fn rare_goods_as_one_commodity() {
    let t = TempDb::new("rares");
    let db = t.db();
    let carrier = 3_700_000_033u64;
    db.ingest_many(vec![
        system(SYS_A, "Leesti", [0.0, 0.0, 0.0]),
        system(SYS_B, "Rusani", [10.0, 0.0, 0.0]),
        station(31, "George Lucas", SYS_A, "Leesti", "Coriolis", &["dock", "commodities"], "Industrial"),
        station(32, "Fernandes Market", SYS_B, "Rusani", "Coriolis", &["dock", "commodities"], "Industrial"),
        station(carrier, "K7K-77K", SYS_B, "Rusani", "FleetCarrier", &["dock", "commodities"], "Carrier"),
    ]);
    db.ingest(priced(31, "Leesti", "George Lucas", Some("Coriolis"), &[("bluemilk", 6_000, 0, 9_000, 20, 0), ("leestianeviljuice", 400, 0, 1_600, 40, 0), ("gold", 9_000, 0, 9_400, 500, 0)]));
    db.ingest(priced(32, "Rusani", "Fernandes Market", Some("Coriolis"), &[("rusanioldsmokey", 1_000, 0, 3_000, 10, 0), ("bluemilk", 0, 12_000, 9_000, 0, 50)]));
    db.ingest(priced(carrier, "Rusani", "K7K-77K", Some("FleetCarrier"), &[("leestianeviljuice", 0, 3_000, 0, 0, 100)]));
    db.flush().expect("flush");
    let rows = |hits: &[CommodityHit]| hits.iter().map(|h| (h.station.clone(), h.commodity.as_ref().map(|c| c.name.clone()).unwrap_or_default())).collect::<Vec<_>>();
    let row = |station: &str, name: &str| (station.to_string(), name.to_string());

    let q = CommodityQuery { origin: Some([0.0; 3]), mode: TradeMode::BuyFromStation, ..Default::default() };
    let buy = db.search_rare_goods(None, &q).expect("rares");
    assert_eq!(rows(&buy), vec![row("George Lucas", "Leestian Evil Juice"), row("Fernandes Market", "Rusani Old Smokey"), row("George Lucas", "Azure Milk")], "cheapest first, gold left out");
    assert_eq!(buy[0].commodity.as_ref().map(|c| (c.symbol.as_str(), c.mean)), Some(("leestianeviljuice", 1_600)), "with its own average");
    let legal = db.search_rare_goods(Some("Legal Drugs"), &q).expect("rares");
    assert_eq!(rows(&legal), vec![row("George Lucas", "Leestian Evil Juice"), row("Fernandes Market", "Rusani Old Smokey")]);
    let sell = db.search_rare_goods(None, &CommodityQuery { mode: TradeMode::SellToStation, ..q.clone() }).expect("rares");
    assert_eq!(rows(&sell), vec![row("Fernandes Market", "Azure Milk"), row("K7K-77K", "Leestian Evil Juice")]);
    let mean = |c: &Option<RowCommodity>| c.as_ref().map(|c| c.mean);
    assert_eq!(mean(&sell[1].commodity), Some(1_600), "the carrier reports none: Leestian Evil Juice's own, not one over all rare goods");

    // Latest prices: George Lucas twice (one row per market and commodity), Fernandes Market twice.
    let latest = db.latest_rare_prices(None, &q).expect("latest");
    let mut pairs: Vec<(String, String)> = latest.iter().map(|l| (l.station.clone(), l.commodity.as_ref().map(|c| c.name.clone()).unwrap_or_default())).collect();
    pairs.sort();
    assert_eq!(pairs, vec![row("Fernandes Market", "Azure Milk"), row("Fernandes Market", "Rusani Old Smokey"), row("George Lucas", "Azure Milk"), row("George Lucas", "Leestian Evil Juice"), row("K7K-77K", "Leestian Evil Juice")]);
    let on_carrier = latest.iter().find(|l| l.is_carrier).expect("carrier");
    assert_eq!((on_carrier.mean, mean(&on_carrier.commodity)), (0, Some(1_600)), "what the carrier reported, and its good's average");

    let s = db.rare_goods_summary(Some("Legal Drugs"), Some(72.0)).expect("summary").expect("rare goods");
    assert_eq!((s.category.as_str(), s.is_rare, s.sellers, s.buyers), ("Legal Drugs", true, 2, 1));
    assert_eq!((s.lowest_buy, s.average), (Some(400), Some(2_300)), "the average of 1 600 and 3 000");
    let all = db.rare_goods_summary(None, Some(72.0)).expect("summary").expect("rare goods");
    assert_eq!((all.sellers, all.buyers, all.highest_sell), (2, 2, Some(12_000)), "markets: George Lucas sells two rare goods");
    assert_eq!(all.average, Some(4_533), "each rare good's own counted once: 9 000, 1 600 and 3 000");

    // One commodity: no row commodity, as before.
    let gold = db.search_commodity(&CommodityQuery { commodity: "gold".into(), ..q }).expect("gold");
    assert_eq!(gold.len(), 1);
    assert!(gold[0].commodity.is_none());
}

/// Every rare good one by one at its home market, whatever the database has: George Lucas (FDevIDs' market of Azure
/// Milk and Leestian Evil Juice) with a report of Azure Milk sold out (which no search lists) and none of the juice;
/// Lave Station (Lavian Brandy's) unknown to the database.
#[test]
fn rare_goods_at_their_home_markets() {
    let t = TempDb::new("rare-homes");
    let db = t.db();
    let lucas = 128_639_992u64;
    db.ingest_many(vec![system(SYS_A, "Leesti", [0.0, 0.0, 0.0]), station(lucas, "George Lucas", SYS_A, "Leesti", "Coriolis", &["dock", "commodities"], "Industrial")]);
    db.ingest(priced(lucas, "Leesti", "George Lucas", Some("Coriolis"), &[("bluemilk", 6_000, 0, 9_000, 0, 0), ("gold", 9_000, 0, 9_400, 500, 0)]));
    db.flush().expect("flush");
    let homes = db.rare_homes().expect("homes");
    assert_eq!(homes.len(), 142, "every rare good of FDevIDs' list, sold now or not");
    let home = |symbol: &str| homes.iter().find(|h| h.symbol == symbol).expect(symbol);
    let milk = home("bluemilk");
    assert_eq!((milk.name.as_str(), milk.market_id), ("Azure Milk", Some(lucas)));
    assert_eq!(milk.station.as_ref().map(|s| (s.name.as_str(), s.system.as_str())), Some(("George Lucas", "Leesti")));
    let row = milk.row.as_ref().expect("its row, though none is in stock");
    assert_eq!((row.buy, row.stock, row.mean, row.name.as_str()), (6_000, 0, 9_000, "Azure Milk"));
    let juice = home("leestianeviljuice");
    assert!(juice.station.is_some() && juice.row.is_none(), "the station known, the good never reported there");
    let brandy = home("lavianbrandy");
    assert!(brandy.station.is_none() && brandy.row.is_none() && brandy.market_id == Some(128_106_744));
}

fn wal_bytes(db: &GalaxyDb) -> u64 {
    let mut wal = db.path().as_os_str().to_owned();
    wal.push("-wal");
    std::fs::metadata(&wal).map_or(0, |m| m.len())
}

/// At exit what the writer still holds is committed and the WAL folded into the file: Elite Nexus's threads keep their
/// handles to the last, so the writer never closes by itself, and every start used to read through the WAL first.
#[test]
fn settle_commits_the_queue_and_empties_the_wal() {
    let t = TempDb::new("settle");
    let db = t.db();
    populate(db);
    assert!(wal_bytes(db) > 0, "the commits so far are in the WAL");
    db.ingest(market(1, "Alpha", "A Port", now() - 10, &[("gold", 9_100, 9_000, 90, 0)]));
    assert!(db.settle(std::time::Duration::from_secs(30)));
    assert_eq!(wal_bytes(db), 0, "folded into the database file");
    let gold = db.station_market(1).expect("market").and_then(|m| m.items.into_iter().find(|i| i.symbol == "gold")).expect("gold");
    assert_eq!(gold.buy, 9_100, "the report queued last is in, with no flush");
}

/// A database busy at exit doesn't hold the exit up: with a search reading from before the last commit, the checkpoint
/// has to wait for it, and settle gives up on time. Once the reader is done, it goes through.
#[test]
fn settle_gives_up_on_time_when_a_reader_holds_the_wal() {
    let t = TempDb::new("settle-busy");
    let db = t.db();
    populate(db);
    let reader = rusqlite::Connection::open(db.path()).expect("open");
    reader.execute_batch("BEGIN").expect("begin");
    let stations: i64 = reader.query_row("SELECT COUNT(*) FROM stations", [], |r| r.get(0)).expect("read");
    assert_eq!(stations, 5);
    db.ingest(market(1, "Alpha", "A Port", now() - 10, &[("gold", 9_100, 9_000, 90, 0)]));
    let started = std::time::Instant::now();
    assert!(!db.settle(std::time::Duration::from_millis(300)), "the reader holds the checkpoint up");
    let took = started.elapsed();
    assert!(took < std::time::Duration::from_secs(3), "gave up on time: {took:?}");
    reader.execute_batch("COMMIT").expect("done reading");
    drop(reader);
    assert!(db.settle(std::time::Duration::from_secs(30)), "and goes through once it's done");
    assert_eq!(wal_bytes(db), 0);
}

/// Unchanged market rows keep their old `market.updated` for up to seven days to spare the disk,
/// yet every query sees them at their station's latest report (and `price_history` dates a change
/// from that report, not the row's old time). After seven days unchanged, the row refreshes.
#[test]
fn unchanged_market_rows_stay_fresh_and_refresh_after_a_week() {
    const D: i64 = 86_400;
    let t = TempDb::new("diff-rows");
    let db = t.db();
    let n = now();
    let (t0, t1, t2) = (n - 5 * D, n - 3600, n - 60);
    let (w0, w1, w2) = (n - 8 * D, n - 2 * D, n - 60);
    let snap = |mid: u64, name: &str, ts: i64, items: &[(&str, i64, i64, i64, i64, i64)]| {
        Ingest::Market(MarketSnapshot {
            market_id: mid,
            system_name: "Alpha".into(),
            station_name: name.into(),
            station_type: Some("Coriolis".into()),
            timestamp: ts,
            items: items
                .iter()
                .map(|&(s, buy, sell, mean, stock, demand)| MarketItem {
                    symbol: s.into(),
                    buy,
                    sell,
                    mean,
                    stock,
                    stock_bracket: Some(2),
                    demand,
                    demand_bracket: Some(2),
                })
                .collect(),
            ..Default::default()
        })
    };
    db.ingest_many(vec![
        system(SYS_A, "Alpha", [0.0, 0.0, 0.0]),
        station(51, "Steady Port", SYS_A, "Alpha", "Coriolis", &["dock", "commodities"], "Industrial"),
        station(52, "Stale Port", SYS_A, "Alpha", "Coriolis", &["dock", "commodities"], "Industrial"),
        station(53, "Weekly Port", SYS_A, "Alpha", "Coriolis", &["dock", "commodities"], "Industrial"),
        // Steady Port at t0 (5 days ago): gold, silver, and an abnormal painite buy price (3× mean).
        snap(51, "Steady Port", t0, &[
            ("gold", 9_000, 8_800, 9_000, 100, 0),
            ("silver", 4_000, 0, 4_000, 50, 0),
            ("painite", 0, 1_200_000, 400_000, 0, 50),
        ]),
        // Stale Port at 4 hours ago: inside the 7-day SQL window, but older than a 2-hour age limit.
        snap(52, "Stale Port", n - 4 * 3600, &[
            ("gold", 8_000, 0, 9_000, 100, 0),
            ("painite", 0, 1_200_000, 400_000, 0, 50),
        ]),
        // Steady Port at t1 (1 hour ago): gold and painite unchanged, silver gone, tritium added.
        snap(51, "Steady Port", t1, &[
            ("gold", 9_000, 8_800, 9_000, 100, 0),
            ("painite", 0, 1_200_000, 400_000, 0, 50),
            ("tritium", 50_000, 0, 50_000, 200, 0),
        ]),
        // Weekly Port: 8 days ago, then unchanged 2 days ago (6 days apart -> kept), then unchanged now (8 days -> refreshed).
        snap(53, "Weekly Port", w0, &[("cobalt", 1_000, 0, 1_000, 40, 0)]),
        snap(53, "Weekly Port", w1, &[("cobalt", 1_000, 0, 1_000, 40, 0)]),
    ]);
    db.flush().expect("flush");

    // Inspect raw `market.updated` in SQLite: unchanged rows kept their old timestamps, removed rows are gone.
    let raw_updated = |mid: i64, sym: &str| -> Option<i64> {
        let conn = rusqlite::Connection::open(db.path()).expect("sqlite");
        let mut stmt = conn
            .prepare("SELECT m.updated FROM market AS m JOIN commodities AS c ON c.id = m.commodity_id WHERE m.market_id = ?1 AND c.symbol = ?2")
            .expect("prep");
        let mut rows = stmt.query(rusqlite::params![mid, sym]).expect("query");
        rows.next().expect("row").map(|r| r.get(0).expect("ts"))
    };
    assert_eq!(raw_updated(51, "gold"), Some(t0), "unchanged gold row was not rewritten");
    assert_eq!(raw_updated(51, "painite"), Some(t0), "unchanged painite row was not rewritten");
    assert_eq!(raw_updated(51, "tritium"), Some(t1), "new tritium row carries the new report time");
    assert_eq!(raw_updated(51, "silver"), None, "commodity missing from the new report was deleted");
    assert_eq!(raw_updated(53, "cobalt"), Some(w0), "6 days unchanged is under the 7-day refresh bound");

    // Every query sees Steady Port's unchanged rows at t1 and excludes Stale Port under a 2-hour age limit.
    let q = CommodityQuery { commodity: "gold".into(), max_age_hours: Some(2.0), ..Default::default() };
    let hits = db.search_commodity(&q).expect("search");
    assert_eq!(hits.len(), 1);
    assert_eq!((hits[0].market_id, hits[0].updated_unix), (51, t1));

    let sum = db.commodity_summary("gold", Some(2.0)).expect("summary").expect("gold");
    assert_eq!((sum.sellers, sum.newest_unix), (1, Some(t1)));

    let latest = db.latest_prices(&q).expect("latest");
    assert_eq!(latest.len(), 1);
    assert_eq!((latest[0].market_id, latest[0].updated_unix), (51, t1));

    let sm = db.station_market(51).expect("station").expect("present");
    assert_eq!(sm.items.len(), 3);
    assert!(sm.items.iter().all(|i| i.updated_unix == t1));

    // Both deal paths: station scan (min_ratio < 1.5) and anomaly indexes (min_ratio >= 1.5).
    for min_ratio in [1.1, 2.0] {
        let deals = db
            .price_deals(&DealQuery {
                mode: TradeMode::SellToStation,
                origin: Some([0.0; 3]),
                min_ratio,
                max_age_hours: Some(2.0),
                cargo_capacity: 50,
                limit: 10,
                ..Default::default()
            })
            .expect("deals");
        assert_eq!(deals.len(), 1, "min_ratio={min_ratio}: only Steady Port is within 2 hours");
        assert_eq!((deals[0].market_id, deals[0].updated_unix), (51, t1), "min_ratio={min_ratio}");
    }

    // After an unchanged report at t1, a price change at t2 records t1 (the last report before it), not t0.
    db.ingest(snap(51, "Steady Port", t2, &[
        ("gold", 9_500, 8_800, 9_000, 100, 0),
        ("painite", 0, 1_200_000, 400_000, 0, 50),
        ("tritium", 50_000, 0, 50_000, 200, 0),
    ]));
    // Weekly Port reported unchanged again at w2 (8 days after w0 >= 7 days): row refreshes to w2.
    db.ingest(snap(53, "Weekly Port", w2, &[("cobalt", 1_000, 0, 1_000, 40, 0)]));
    db.flush().expect("flush");

    let hist = db.price_history(51, "gold").expect("history");
    assert_eq!(
        hist.iter().map(|p| (p.ts_unix, p.buy)).collect::<Vec<_>>(),
        vec![(t1, 9_000), (t2, 9_500)],
        "the price before the change is dated at the last report (t1), not the old row timestamp (t0)"
    );
    assert_eq!(raw_updated(51, "gold"), Some(t2), "changed row carries the new timestamp");
    assert_eq!(raw_updated(53, "cobalt"), Some(w2), "row unchanged for 7+ days refreshes its timestamp");
}

/// `pending()` counts queued items (not messages) so relay backpressure works, and live feed batches
/// wait for `feed_commit_interval` while the commander's own ingests still commit at `commit_interval`.
#[test]
fn pending_counts_items_and_feed_waits_for_its_own_interval() {
    use std::time::{Duration, Instant};

    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("galaxy-pending-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    {
        let db = GalaxyDb::open_with(
            dir.join("galaxy.db"),
            GalaxyOptions {
                commit_interval: Duration::from_millis(50),
                feed_commit_interval: Duration::from_secs(60),
                ..Default::default()
            },
        )
        .expect("open");
        // Establish `last_commit = now` so the next feed batch enters the gathering wait.
        db.flush().expect("flush");
        assert_eq!(db.pending(), 0);

        let stored = std::sync::Arc::new(AtomicU64::new(0));
        // One message carrying 3 items: `pending()` must report 3, not 1.
        db.ingest_feed(
            vec![
                system(9001, "Feed One", [1.0, 0.0, 0.0]),
                system(9002, "Feed Two", [2.0, 0.0, 0.0]),
                system(9003, "Feed Three", [3.0, 0.0, 0.0]),
            ],
            stored.clone(),
            false,
            None,
        );
        assert_eq!(db.pending(), 3, "pending counts items, not messages");
        // After longer than `commit_interval`, the feed batch is still waiting on `feed_commit_interval`.
        std::thread::sleep(Duration::from_millis(150));
        assert_eq!(db.pending(), 3, "feed batch waits for feed_commit_interval");
        assert_eq!(stored.load(Ordering::Relaxed), 0);

        // The commander's own ingest cuts the wait down to `commit_interval` and commits everything.
        let t0 = Instant::now();
        db.ingest(system(9004, "Own System", [4.0, 0.0, 0.0]));
        let deadline = Instant::now() + Duration::from_secs(2);
        while db.pending() > 0 && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(db.pending(), 0, "all items committed");
        assert!(t0.elapsed() < Duration::from_secs(2), "own ingest must not wait for feed_commit_interval");
        assert_eq!(stored.load(Ordering::Relaxed), 3);
        assert!(db.system_by_name("Own System").expect("sys").is_some());
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// GitHub #64: own-journal non-black-market `CarrierTradeOrder` updates the local market table directly (including
/// 0-stock buy orders like `thargoidtitandrivecomponent` that Market.json omits), and `CarrierStats` populates
/// docking access.
#[test]
fn own_carrier_trade_order_and_stats_update_local_market() {
    let t = TempDb::new("carrier-order");
    let db = t.db();
    let mut st = station(3_700_000_001, "T3H-N6T", SYS_A, "Alpha", "FleetCarrier", &["dock", "commodities"], "Private Enterprise");
    if let Ingest::Station(ref mut s) = st {
        s.timestamp = 1_700_000_000;
    }
    db.ingest_many(vec![system(SYS_A, "Alpha", [0.0, 0.0, 0.0]), st]);
    // CarrierStats records DockingAccess ("all") locally.
    let stats = serde_json::json!({
        "timestamp": "2026-12-25T10:00:00Z",
        "event": "CarrierStats",
        "CarrierID": 3_700_000_001u64,
        "Callsign": "T3H-N6T",
        "DockingAccess": "all"
    });
    assert_eq!(db.ingest_journal("CarrierStats", &stats), 1);

    // Purchase order for a 0-stock rare/salvage item (`thargoidtitandrivecomponent`).
    let order = serde_json::json!({
        "timestamp": "2026-12-25T10:00:10Z",
        "event": "CarrierTradeOrder",
        "CarrierID": 3_700_000_001u64,
        "BlackMarket": false,
        "Commodity": "thargoidtitandrivecomponent",
        "PurchaseOrder": 5,
        "Price": 35_000_000
    });
    assert_eq!(db.ingest_journal("CarrierTradeOrder", &order), 1);

    // Black-market orders are ignored.
    let bm = serde_json::json!({
        "timestamp": "2026-12-25T10:00:15Z",
        "event": "CarrierTradeOrder",
        "CarrierID": 3_700_000_001u64,
        "BlackMarket": true,
        "Commodity": "gold",
        "PurchaseOrder": 10,
        "Price": 50_000
    });
    assert_eq!(db.ingest_journal("CarrierTradeOrder", &bm), 0);
    db.flush().expect("flush");

    let hits = db
        .search_commodity(&CommodityQuery {
            commodity: "thargoidtitandrivecomponent".into(),
            mode: TradeMode::SellToStation,
            include_carriers: true,
            ..Default::default()
        })
        .expect("search");
    assert_eq!(hits.len(), 1);
    assert_eq!((hits[0].market_id, hits[0].price, hits[0].quantity), (3_700_000_001, 35_000_000, 5));
    assert_eq!(hits[0].carrier_access.as_deref(), Some("all"));

    // Cancelling removes it from the local market.
    let cancel = serde_json::json!({
        "timestamp": "2026-12-25T10:00:20Z",
        "event": "CarrierTradeOrder",
        "CarrierID": 3_700_000_001u64,
        "BlackMarket": false,
        "Commodity": "thargoidtitandrivecomponent",
        "CancelTrade": true
    });
    assert_eq!(db.ingest_journal("CarrierTradeOrder", &cancel), 1);
    db.flush().expect("flush");
    let after = db
        .search_commodity(&CommodityQuery {
            commodity: "thargoidtitandrivecomponent".into(),
            mode: TradeMode::SellToStation,
            include_carriers: true,
            ..Default::default()
        })
        .expect("search");
    assert!(after.is_empty());
}

#[test]
fn restricted_carriers_filtered_across_trade_routes_deals_stations_and_permission_updates() {
    let t = TempDb::new("restricted-carriers");
    let db = t.db();
    let ts = now() - 60;
    let mkt = |id: u64, sys: &str, name: &str, access: Option<&str>, rows: &[(&str, i64, i64, i64, i64, i64)]| {
        Ingest::Market(MarketSnapshot {
            market_id: id,
            system_name: sys.into(),
            station_name: name.into(),
            station_type: Some("FleetCarrier".into()),
            carrier_docking_access: access.map(String::from),
            timestamp: ts,
            items: rows
                .iter()
                .map(|&(sym, buy, sell, mean, stock, demand)| MarketItem {
                    symbol: sym.into(),
                    buy,
                    sell,
                    mean,
                    stock,
                    stock_bracket: None,
                    demand,
                    demand_bracket: None,
                })
                .collect(),
            source: Source::Eddn,
            ..Default::default()
        })
    };
    db.ingest_many(vec![
        system(SYS_A, "Alpha", [0.0, 0.0, 0.0]),
        system(SYS_B, "Beta", [10.0, 0.0, 0.0]),
        station(1, "Alpha Port", SYS_A, "Alpha", "Coriolis", &["commodities"], "Industrial"),
        station(2, "OPEN-01", SYS_B, "Beta", "FleetCarrier", &["commodities", "shipyard"], "Carrier"),
        station(3, "UNKN-02", SYS_B, "Beta", "FleetCarrier", &["commodities", "shipyard"], "Carrier"),
        station(4, "SQDF-03", SYS_B, "Beta", "FleetCarrier", &["commodities", "shipyard"], "Carrier"),
        match station(5, "OWNR-04", SYS_B, "Beta", "FleetCarrier", &["commodities", "shipyard"], "Carrier") {
            Ingest::Station(mut s) => {
                s.timestamp = 1_700_000_000;
                Ingest::Station(s)
            }
            other => other,
        },
        station(6, "FRND-05", SYS_B, "Beta", "FleetCarrier", &["commodities", "shipyard"], "Carrier"),
        station(7, "SQDN-06", SYS_B, "Beta", "FleetCarrier", &["commodities", "shipyard"], "Carrier"),
        Ingest::Market(MarketSnapshot {
            market_id: 1,
            system_name: "Alpha".into(),
            station_name: "Alpha Port".into(),
            station_type: Some("Coriolis".into()),
            timestamp: ts,
            items: vec![MarketItem { symbol: "gold".into(), buy: 40_000, sell: 39_000, mean: 45_000, stock: 1_000, stock_bracket: None, demand: 0, demand_bracket: None }],
            source: Source::Eddn,
            ..Default::default()
        }),
        mkt(2, "Beta", "OPEN-01", Some("All"), &[("gold", 0, 60_000, 0, 0, 500)]),
        mkt(3, "Beta", "UNKN-02", None, &[("gold", 0, 55_000, 0, 0, 500)]),
        mkt(4, "Beta", "SQDF-03", Some("Squadron Friends"), &[("gold", 1_000, 500_000, 0, 500, 500)]),
        mkt(5, "Beta", "OWNR-04", Some("None"), &[("gold", 0, 450_000, 0, 0, 500)]),
        mkt(6, "Beta", "FRND-05", Some("friends"), &[("gold", 0, 400_000, 0, 0, 500)]),
        mkt(7, "Beta", "SQDN-06", Some("squadron"), &[("gold", 0, 350_000, 0, 0, 500)]),
    ]);
    db.flush().expect("flush");

    // 1. Trade routes: open ("All") and unknown (None) pass; friends/squadron/squadronfriends/none are excluded by default.
    let base_trade = TradeQuery {
        origin: [0.0; 3],
        radius_ly: 50.0,
        max_hop_ly: 25.0,
        cargo_capacity: 100,
        include_carriers: true,
        ..Default::default()
    };
    let open_routes = db.trade_routes(&base_trade).expect("open routes");
    let to_ids: Vec<u64> = open_routes.iter().map(|r| r.to.market_id).collect();
    assert_eq!(to_ids, vec![2, 3], "only open and unknown carriers pass by default: {to_ids:?}");
    assert_eq!(open_routes[0].to.carrier_access.as_deref(), Some("all"));
    assert_eq!(open_routes[1].to.carrier_access, None);
    assert_eq!(open_routes[0].from.carrier_access, None);

    // Commander's own carrier is exempt even when restricted.
    let with_own = db.trade_routes(&TradeQuery { own_carriers: [Some(5), None], ..base_trade.clone() }).expect("own");
    assert_eq!(with_own[0].to.market_id, 5);
    assert_eq!(with_own[0].to.carrier_access.as_deref(), Some("none"));

    // Docked at a restricted carrier: from_market bypasses the filter for the starting carrier.
    let from_restricted = db.trade_routes(&TradeQuery { from_market: Some(4), ..base_trade.clone() }).expect("from");
    assert!(!from_restricted.is_empty() && from_restricted.iter().all(|r| r.from.market_id == 4 && r.from.carrier_access.as_deref() == Some("squadronfriends")));

    // Opting into restricted carriers returns all of them with their normalized access.
    let all_routes = db.trade_routes(&TradeQuery { include_restricted_carriers: true, ..base_trade.clone() }).expect("all");
    assert!(all_routes.iter().any(|r| r.to.market_id == 4 && r.to.carrier_access.as_deref() == Some("squadronfriends")));
    assert!(all_routes.iter().any(|r| r.to.market_id == 5 && r.to.carrier_access.as_deref() == Some("none")));
    assert!(all_routes.iter().any(|r| r.to.market_id == 6 && r.to.carrier_access.as_deref() == Some("friends")));
    assert!(all_routes.iter().any(|r| r.to.market_id == 7 && r.to.carrier_access.as_deref() == Some("squadron")));

    // 2. Price deals (both by-market with radius and whole-galaxy anomaly index) and stations_near respect the filter.
    for radius in [Some(50.0), None] {
        let dq = DealQuery { mode: TradeMode::SellToStation, origin: Some([0.0; 3]), max_distance_ly: radius, min_ratio: 1.5, include_carriers: true, ..Default::default() };
        assert!(db.price_deals(&dq).expect("deals").is_empty(), "all >=1.5x deals are on restricted carriers");
        let own_deals = db.price_deals(&DealQuery { own_carriers: [Some(4), None], ..dq.clone() }).expect("own deals");
        assert_eq!(own_deals.iter().map(|d| d.market_id).collect::<Vec<_>>(), vec![4]);
        let all_deals = db.price_deals(&DealQuery { include_restricted_carriers: true, ..dq }).expect("all deals");
        assert_eq!(all_deals.len(), 4);
    }
    let sq = StationQuery { origin: [0.0; 3], services: Services::SHIPYARD, include_carriers: true, ..Default::default() };
    let near_open: Vec<u64> = db.stations_near(&sq).expect("near").into_iter().map(|h| h.station.market_id).collect();
    assert_eq!(near_open, vec![2, 3]);
    let near_own: Vec<u64> = db.stations_near(&StationQuery { own_carriers: [Some(6), None], ..sq.clone() }).expect("near own").into_iter().map(|h| h.station.market_id).collect();
    assert_eq!(near_own, vec![2, 3, 6]);
    assert_eq!(db.stations_near(&StationQuery { include_restricted_carriers: true, ..sq }).expect("near all").len(), 6);

    // 3. Journal CarrierDockingPermission updates stations.carrier_access and refreshes StationIndex immediately.
    let fmt_ts = |secs: i64| nexus_journal::Timestamp(secs).to_iso();
    let perm_open = serde_json::json!({
        "timestamp": fmt_ts(ts + 30),
        "event": "CarrierDockingPermission",
        "CarrierID": 5u64,
        "CarrierType": "FleetCarrier",
        "DockingAccess": "all",
        "AllowNotorious": false
    });
    assert_eq!(db.ingest_journal("CarrierDockingPermission", &perm_open), 1);
    db.flush().expect("flush");
    let after_open = db.trade_routes(&base_trade).expect("after open");
    assert_eq!(after_open[0].to.market_id, 5, "carrier 5 opened via CarrierDockingPermission");
    assert_eq!(after_open[0].to.carrier_access.as_deref(), Some("all"));

    let perm_lock = serde_json::json!({
        "timestamp": fmt_ts(ts + 45),
        "event": "CarrierDockingPermission",
        "CarrierID": 5u64,
        "CarrierType": "FleetCarrier",
        "DockingAccess": "none",
        "AllowNotorious": false
    });
    assert_eq!(db.ingest_journal("CarrierDockingPermission", &perm_lock), 1);
    db.flush().expect("flush");
    let after_lock = db.trade_routes(&base_trade).expect("after lock");
    assert!(after_lock.iter().all(|r| r.to.market_id != 5), "carrier 5 locked again via CarrierDockingPermission");
}

#[test]
fn carrier_access_respects_timestamps_across_replay_docked_and_markets() {
    let t = TempDb::new("carrier-access-ts");
    let db = t.db();
    let ts = 1_790_000_000i64;
    db.ingest_many(vec![
        system(SYS_A, "Alpha", [0.0, 0.0, 0.0]),
        Ingest::Station(StationUpdate {
            market_id: 50,
            name: "TST-050".into(),
            system_id64: Some(SYS_A),
            system_name: Some("Alpha".into()),
            station_type: Some("FleetCarrier".into()),
            timestamp: ts,
            ..Default::default()
        }),
        Ingest::Market(MarketSnapshot {
            market_id: 50,
            system_name: "Alpha".into(),
            station_name: "TST-050".into(),
            station_type: Some("FleetCarrier".into()),
            carrier_docking_access: Some("None".into()),
            timestamp: ts,
            items: vec![MarketItem { symbol: "gold".into(), buy: 0, sell: 80_000, mean: 0, stock: 0, stock_bracket: None, demand: 100, demand_bracket: None }],
            source: Source::Eddn,
            ..Default::default()
        }),
    ]);
    db.flush().expect("flush");
    assert_eq!(db.station_market(50).expect("m").unwrap().station.carrier_docking_access.as_deref(), Some("none"));

    // 1. Older startup-replayed CarrierStats / CarrierDockingPermission must NOT overwrite newer market carrier_access.
    db.ingest(Ingest::Station(StationUpdate {
        market_id: 50,
        name: "TST-050".into(),
        station_type: Some("FleetCarrier".into()),
        carrier_docking_access: Some("all".into()),
        timestamp: ts - 10_000,
        ..Default::default()
    }));
    db.flush().expect("flush");
    assert_eq!(db.station_market(50).expect("m").unwrap().station.carrier_docking_access.as_deref(), Some("none"));

    // 2. A newer Docked event (carrier_docking_access: None) advances `updated`, but must not block a CarrierDockingPermission
    // whose timestamp is newer than `carrier_access_updated` (`ts`).
    db.ingest(Ingest::Station(StationUpdate {
        market_id: 50,
        name: "TST-050".into(),
        system_id64: Some(SYS_A),
        system_name: Some("Alpha".into()),
        station_type: Some("FleetCarrier".into()),
        carrier_docking_access: None,
        timestamp: ts + 300,
        ..Default::default()
    }));
    db.ingest(Ingest::Station(StationUpdate {
        market_id: 50,
        name: String::new(),
        station_type: Some("FleetCarrier".into()),
        carrier_docking_access: Some("all".into()),
        timestamp: ts + 120,
        ..Default::default()
    }));
    db.flush().expect("flush");
    assert_eq!(db.station_market(50).expect("m").unwrap().station.carrier_docking_access.as_deref(), Some("all"));

    // 3. A newer CarrierDockingPermission (`ts + 400`, "none") must NOT be overwritten by a market snapshot at `ts + 200`
    // (which is newer than `market_updated = ts`, so the market rows update, while `carrier_access` stays "none").
    db.ingest(Ingest::Station(StationUpdate {
        market_id: 50,
        name: String::new(),
        station_type: Some("FleetCarrier".into()),
        carrier_docking_access: Some("none".into()),
        timestamp: ts + 400,
        ..Default::default()
    }));
    db.flush().expect("flush");
    db.ingest(Ingest::Market(MarketSnapshot {
        market_id: 50,
        system_name: "Alpha".into(),
        station_name: "TST-050".into(),
        station_type: Some("FleetCarrier".into()),
        carrier_docking_access: Some("all".into()),
        timestamp: ts + 200,
        items: vec![MarketItem { symbol: "gold".into(), buy: 0, sell: 85_000, mean: 0, stock: 0, stock_bracket: None, demand: 100, demand_bracket: None }],
        source: Source::Eddn,
        ..Default::default()
    }));
    db.flush().expect("flush");
    let m = db.station_market(50).expect("m").unwrap();
    assert_eq!(m.station.carrier_docking_access.as_deref(), Some("none"));
    assert_eq!(m.items[0].sell, 85_000);
}
