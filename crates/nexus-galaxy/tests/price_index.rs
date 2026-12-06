//! The price index (`market_means`): created at once on an empty database, built by the writer thread after the open
//! on one that holds prices without it (never inside `GalaxyDb::open`), built again after an interrupted build, and
//! read for the galactic average once it's there.

use nexus_galaxy::*;
use rusqlite::Connection;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> TempDir {
        static N: AtomicU64 = AtomicU64::new(0);
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("price-index-{name}-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        TempDir(dir)
    }
    fn db(&self) -> PathBuf {
        self.0.join("galaxy.db")
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

fn has_index(path: &Path) -> bool {
    let conn = Connection::open(path).expect("open");
    conn.prepare("SELECT 1 FROM sqlite_master WHERE type = 'index' AND name = 'market_means'").expect("prepare").exists([]).expect("query")
}

/// A database holding gold prices from 140 markets: the 70 cheapest buyers reported the old average (40,000) long ago,
/// the 70 newest report today's (45,000). Without the price index the average is sampled from the cheapest buyers;
/// with it, from the newest reports.
fn database_with_prices(path: &Path) {
    let db = GalaxyDb::open(path).expect("open");
    let mut items = vec![Ingest::System(SystemUpdate { id64: 1, name: "Alpha".into(), pos: Some([0.0; 3]), timestamp: now() - 60, ..Default::default() })];
    for i in 0..140_u64 {
        let old = i < 70;
        items.push(Ingest::Market(MarketSnapshot {
            market_id: 100 + i,
            system_name: "Alpha".into(),
            station_name: format!("Station {i}"),
            station_type: Some("Coriolis".into()),
            timestamp: now() - if old { 20 * 86_400 } else { 3600 } + i as i64,
            items: vec![MarketItem { symbol: "gold".into(), buy: 0, sell: if old { 40_000 } else { 46_000 } + i as i64, mean: if old { 40_000 } else { 45_000 }, stock: 0, stock_bracket: Some(0), demand: 500, demand_bracket: Some(2) }],
            ..Default::default()
        }));
    }
    db.ingest_many(items);
    db.flush().expect("flush");
}

fn average(db: &GalaxyDb) -> Option<i64> {
    db.commodity_summary("gold", None).expect("summary").expect("gold").average
}

/// Waits for the writer to finish what it started at the open (the build comes before anything sent to it).
fn settle(db: &GalaxyDb) {
    db.flush().expect("flush");
}

#[test]
fn an_empty_database_gets_the_price_index_at_once() {
    let t = TempDir::new("empty");
    let db = GalaxyDb::open(t.db()).expect("open");
    assert_eq!(db.price_index(), PriceIndex::Ready);
    assert!(has_index(&t.db()));
}

#[test]
fn a_database_with_prices_gets_it_from_the_writer_after_the_open() {
    let t = TempDir::new("migrate");
    database_with_prices(&t.db());
    // As a database from before the price index: the rows are there, the index isn't.
    Connection::open(t.db()).expect("open").execute_batch("DROP INDEX market_means").expect("drop");
    assert!(!has_index(&t.db()));

    let db = GalaxyDb::open(t.db()).expect("open");
    // The open itself never builds it: it is either still being prepared or already done by the writer.
    match db.price_index() {
        PriceIndex::Preparing { since_unix } => assert!((since_unix - now()).abs() < 60),
        PriceIndex::Ready => {}
        PriceIndex::Unavailable => panic!("the build failed"),
    }
    settle(&db);
    assert_eq!(db.price_index(), PriceIndex::Ready);
    assert!(has_index(&t.db()));
    assert_eq!(average(&db), Some(45_000), "the newest reports' average, read from the index");
}

#[test]
fn without_the_index_averages_are_still_found_the_slow_way() {
    let t = TempDir::new("slow");
    database_with_prices(&t.db());
    let db = GalaxyDb::open(t.db()).expect("open");
    assert_eq!(average(&db), Some(45_000));
    // A reader sees the index go (as it never would in the app): the old sample, the cheapest buyers, answers.
    Connection::open(t.db()).expect("open").execute_batch("DROP INDEX market_means").expect("drop");
    assert_eq!(average(&db), Some(40_000), "sampled from the buyers in price order");
}

#[test]
fn an_interrupted_build_is_rolled_back_and_built_again() {
    let t = TempDir::new("interrupted");
    database_with_prices(&t.db());
    {
        // A build that never committed, as when the app is closed or killed in the middle of it.
        let conn = Connection::open(t.db()).expect("open");
        conn.execute_batch("DROP INDEX market_means").expect("drop");
        conn.execute_batch("BEGIN; CREATE INDEX market_means ON market(commodity_id, updated, mean) WHERE mean > 0;").expect("half a build");
        // dropped without COMMIT: SQLite rolls it back
    }
    assert!(!has_index(&t.db()), "nothing of the half build is left");
    let db = GalaxyDb::open(t.db()).expect("open");
    settle(&db);
    assert_eq!(db.price_index(), PriceIndex::Ready);
    assert!(has_index(&t.db()));
}

#[test]
fn closing_during_a_build_neither_hangs_nor_breaks_the_database() {
    let t = TempDir::new("close");
    database_with_prices(&t.db());
    {
        // Enough rows that the build takes a moment: closing may catch it in the middle (then it's interrupted and
        // rolled back) or after it (then it's done); either way the next open ends with the index.
        let conn = Connection::open(t.db()).expect("open");
        conn.execute_batch("DROP INDEX market_means").expect("drop");
        let tx = conn.unchecked_transaction().expect("tx");
        {
            let mut stmt = tx.prepare("INSERT INTO market (market_id, commodity_id, buy, sell, mean, stock, demand, updated) VALUES (?1, ?2, 10, 20, 15, 1, 1, ?3)").expect("insert");
            for m in 0..4_000_i64 {
                // commodity ids no commodity has: gold's average stays as it was
                for c in 90_001..=90_100_i64 {
                    stmt.execute([1_000_000 + m, c, now() - m]).expect("row");
                }
            }
        }
        tx.commit().expect("commit");
    }
    let started = Instant::now();
    drop(GalaxyDb::open(t.db()).expect("open"));
    assert!(started.elapsed() < Duration::from_secs(60), "closing waits for the build at most until it's interrupted");
    let db = GalaxyDb::open(t.db()).expect("open");
    settle(&db);
    assert_eq!(db.price_index(), PriceIndex::Ready);
    assert!(has_index(&t.db()));
    assert_eq!(average(&db), Some(45_000));
}
