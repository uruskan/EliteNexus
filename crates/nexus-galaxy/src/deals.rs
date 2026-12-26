//! "Deals": stations paying far above the galactic average for a commodity, or selling it far
//! below the average, ranked by what the difference is worth for one hold.
//!
//! 1. Candidate stations come from the in-memory station index (radius, pad, carriers, market age).
//! 2. Their market rows are loaded in parallel over several read connections.
//! 3. The average is the row's `mean` (the in-game galactic average). Fleet carriers report 0, so
//!    their rows use the average most other stations report for that commodity; when no other
//!    station in range has one, the commodity's average is looked up across the whole database.

use crate::error::Result;
use crate::index::{StationFilter, StationIndex, allow_carriers};
use crate::model::*;
use crate::query::{MAX_RADIUS, ReadPool, row_cutoff, station};
use crate::station::Pad;
use crate::util::{dist, now_unix};
use crate::writer::Shared;
use rayon::prelude::*;
use rusqlite::Connection;
use rustc_hash::FxHashMap;

/// Stations per parallel loading task.
const LOAD_CHUNK: usize = 192;

struct Row {
    market: i64,
    dist: Option<f64>,
    cid: i64,
    buy: i64,
    sell: i64,
    mean: i64,
    stock: i64,
    demand: i64,
    updated: i64,
}

struct Cand {
    row: usize,
    price: i64,
    average: i64,
    ratio: f64,
    quantity: i64,
    extra: i64,
    trade: i64,
}

/// Partial indexes over exactly the rows an abnormal-price scan reads: prices already 1.5× off
/// their galactic average, and every unpriced order (fleet carriers report no average, and most
/// abnormal prices are carrier orders). SQLite keeps them current on every write, so a whole-galaxy
/// scan touches only these rows. Created by `schema::open_writer`.
pub(crate) const ANOMALY_INDEXES: &str = "
CREATE INDEX IF NOT EXISTS market_sell_high ON market(updated) WHERE mean > 0 AND sell > 0 AND demand > 0 AND sell * 2 >= mean * 3;
CREATE INDEX IF NOT EXISTS market_buy_low ON market(updated) WHERE mean > 0 AND buy > 0 AND stock > 0 AND buy * 3 <= mean * 2;
CREATE INDEX IF NOT EXISTS market_unpriced_buyers ON market(updated) WHERE mean <= 0 AND sell > 0 AND demand > 0;
CREATE INDEX IF NOT EXISTS market_unpriced_sellers ON market(updated) WHERE mean <= 0 AND buy > 0 AND stock > 0;
";

/// The multiple from which the anomaly indexes hold every qualifying row.
const INDEXED_RATIO: f64 = 1.5;

/// The search's radius in light years, if it has one.
fn radius(q: &DealQuery) -> Option<f64> {
    q.max_distance_ly.filter(|d| d.is_finite() && *d >= 0.0).map(|d| d.min(MAX_RADIUS))
}

/// The oldest report a search reads (unix seconds).
fn cutoff(q: &DealQuery) -> i64 {
    match q.max_age_hours {
        Some(h) if h.is_finite() && h > 0.0 => now_unix() - (h * 3600.0) as i64,
        _ => 1,
    }
}

/// Market by market whenever the search has a radius: the markets in range are few, and their rows are read by
/// primary key (Abnormal prices at 720 h within 100 ly of the bubble: 31 MB read from a cold file). Only a whole-galaxy
/// search at 1.5× or more walks the anomaly indexes; their two "unpriced" ones hold nearly every row of a Spansh
/// import (2.1 M entries within 30 days, a table row read for each), which within a radius would be read only to be
/// thrown away.
pub(crate) fn price_deals(pool: &ReadPool, shared: &Shared, q: &DealQuery) -> Result<Vec<Deal>> {
    if q.min_ratio >= INDEXED_RATIO && radius(q).is_none() {
        return abnormal_prices(pool, shared, q);
    }
    by_market(pool, shared, q)
}

/// [`price_deals`] down one path whatever the search (`by_market_path` false: the anomaly indexes, which hold every
/// qualifying row only from 1.5×): for comparing the two.
pub(crate) fn price_deals_path(pool: &ReadPool, shared: &Shared, q: &DealQuery, by_market_path: bool) -> Result<Vec<Deal>> {
    if by_market_path { by_market(pool, shared, q) } else { abnormal_prices(pool, shared, q) }
}

/// Candidate stations from the station index, then their market rows.
fn by_market(pool: &ReadPool, shared: &Shared, q: &DealQuery) -> Result<Vec<Deal>> {
    let cutoff = cutoff(q);
    let filter = StationFilter {
        min_pad: match q.min_pad.and_then(Pad::from_char) {
            Some(Pad::Medium) => 2,
            Some(Pad::Large) => 3,
            _ => 0,
        },
        carriers: q.include_carriers,
        restricted_carriers: q.include_restricted_carriers,
        allow_carriers: allow_carriers(q.own_carriers),
        planetary: true,
        max_dist_ls: -1.0,
    };
    let radius = radius(q);

    // 1. candidate stations: id, distance, last market report
    let stations: Vec<(i64, Option<f64>, i64)> = {
        let idx = shared.stations.read();
        idx.iter()
            .filter_map(|(id, s)| {
                if s.n_commodities == 0 || s.market_updated < cutoff || !filter.passes(id, s) {
                    return None;
                }
                let d = match (q.origin, s.pos) {
                    (Some(o), Some(p)) => Some(dist(o, p)),
                    _ => None,
                };
                if let Some(r) = radius
                    && !d.is_some_and(|d| d <= r)
                {
                    return None;
                }
                Some((id, d, s.market_updated))
            })
            .collect()
    };

    // 2. market rows: every average reported in range is counted (the reference for rows without one), but only rows
    // that can still be a deal are kept, those of the search's side that report no average or are already far enough
    // off their own. Keeping every row would hold millions within 500 ly (over 700 MB at 720 h).
    let min_ratio = if q.min_ratio.is_finite() { q.min_ratio.max(1.0) } else { 1.0 };
    let selling = q.mode == TradeMode::SellToStation;
    let may_deal = |r: &Row| {
        if selling {
            r.sell > 0 && r.demand > 0 && (r.mean <= 0 || (r.sell as f64 >= r.mean as f64 * min_ratio && r.sell > r.mean))
        } else {
            r.buy > 0 && r.stock > 0 && (r.mean <= 0 || (r.buy as f64 * min_ratio <= r.mean as f64 && r.buy < r.mean))
        }
    };
    type Counts = FxHashMap<i64, FxHashMap<i64, u32>>;
    let parts: Vec<Result<(Vec<Row>, Counts)>> = stations
        .par_chunks(LOAD_CHUNK)
        .map(|chunk| {
            let conn = pool.get()?;
            let mut stmt = conn.prepare_cached(
                "SELECT commodity_id, buy, sell, mean, stock, demand, updated FROM market WHERE market_id = ?1",
            )?;
            let (mut out, mut counts) = (Vec::new(), Counts::default());
            for &(market, dist, reported) in chunk {
                let mut rows = stmt.query([market])?;
                while let Some(r) = rows.next()? {
                    let row = Row {
                        market,
                        dist,
                        cid: r.get(0)?,
                        buy: r.get(1)?,
                        sell: r.get(2)?,
                        mean: r.get(3)?,
                        stock: r.get(4)?,
                        demand: r.get(5)?,
                        updated: reported.max(r.get(6)?),
                    };
                    if row.mean > 0 {
                        *counts.entry(row.cid).or_default().entry(row.mean).or_default() += 1;
                    }
                    if may_deal(&row) {
                        out.push(row);
                    }
                }
            }
            // Each market is read once: its pages in this connection's cache (up to 32 MB, one connection per thread)
            // would only stay there, in the pool, after the search.
            conn.execute_batch("PRAGMA shrink_memory")?;
            Ok((out, counts))
        })
        .collect();
    let mut rows = Vec::new();
    let mut counts = Counts::default();
    for p in parts {
        let (r, c) = p?;
        rows.extend(r);
        for (cid, means) in c {
            let into = counts.entry(cid).or_default();
            for (mean, n) in means {
                *into.entry(mean).or_default() += n;
            }
        }
    }

    // 3. reference averages (for carrier rows that report 0): the one most markets in range report
    let mut reference: FxHashMap<i64, i64> = counts
        .into_iter()
        .filter_map(|(cid, m)| m.into_iter().max_by_key(|&(v, n)| (n, v)).map(|(v, _)| (cid, v)))
        .collect();
    let conn = pool.get()?;
    let missing: Vec<i64> = {
        let mut m: Vec<i64> = rows.iter().filter(|r| r.mean <= 0 && !reference.contains_key(&r.cid)).map(|r| r.cid).collect();
        m.sort_unstable();
        m.dedup();
        m
    };
    for cid in missing {
        if let Some(avg) = global_average(&conn, cid)? {
            reference.insert(cid, avg);
        }
    }

    // 4. deals
    let cap = q.cargo_capacity.max(1);
    let mut cands: Vec<Cand> = Vec::new();
    for (i, r) in rows.iter().enumerate() {
        let average = if r.mean > 0 { r.mean } else { reference.get(&r.cid).copied().unwrap_or(0) };
        if average <= 0 {
            continue;
        }
        match q.mode {
            TradeMode::SellToStation => {
                if r.sell <= 0 || r.demand <= 0 || (r.sell as f64) < average as f64 * min_ratio || r.sell <= average {
                    continue;
                }
                let t = r.demand.min(cap);
                cands.push(Cand {
                    row: i,
                    price: r.sell,
                    average,
                    ratio: r.sell as f64 / average as f64,
                    quantity: r.demand,
                    extra: r.sell.saturating_sub(average).saturating_mul(t),
                    trade: r.sell.saturating_mul(t),
                });
            }
            TradeMode::BuyFromStation => {
                if r.buy <= 0 || r.stock <= 0 || (r.buy as f64) * min_ratio > average as f64 || r.buy >= average {
                    continue;
                }
                let t = r.stock.min(cap);
                cands.push(Cand {
                    row: i,
                    price: r.buy,
                    average,
                    ratio: average as f64 / r.buy as f64,
                    quantity: r.stock,
                    extra: average.saturating_sub(r.buy).saturating_mul(t),
                    trade: r.buy.saturating_mul(t),
                });
            }
        }
    }
    cands.sort_by_key(|c| std::cmp::Reverse(c.extra));
    cands.truncate(q.limit.clamp(1, 500));

    // 5. names and station details for the winners
    finish(&conn, shared, &rows, cands)
}

/// Whole-database scan for prices at least `min_ratio` (≥ 1.5) off their galactic average, read
/// through the anomaly indexes. Unpriced rows (fleet carriers) are compared with the average the
/// stations report for that commodity.
fn abnormal_prices(pool: &ReadPool, shared: &Shared, q: &DealQuery) -> Result<Vec<Deal>> {
    let cutoff = cutoff(q);
    let filter = StationFilter {
        min_pad: match q.min_pad.and_then(Pad::from_char) {
            Some(Pad::Medium) => 2,
            Some(Pad::Large) => 3,
            _ => 0,
        },
        carriers: q.include_carriers,
        restricted_carriers: q.include_restricted_carriers,
        allow_carriers: allow_carriers(q.own_carriers),
        planetary: true,
        max_dist_ls: -1.0,
    };
    let radius = radius(q);
    // The WHERE clauses repeat the index conditions word for word, so SQLite uses the indexes.
    let (priced, unpriced) = match q.mode {
        TradeMode::SellToStation => (
            "SELECT market_id, commodity_id, buy, sell, mean, stock, demand, updated FROM market              WHERE mean > 0 AND sell > 0 AND demand > 0 AND sell * 2 >= mean * 3 AND updated >= ?1",
            "SELECT market_id, commodity_id, buy, sell, mean, stock, demand, updated FROM market              WHERE mean <= 0 AND sell > 0 AND demand > 0 AND updated >= ?1",
        ),
        TradeMode::BuyFromStation => (
            "SELECT market_id, commodity_id, buy, sell, mean, stock, demand, updated FROM market              WHERE mean > 0 AND buy > 0 AND stock > 0 AND buy * 3 <= mean * 2 AND updated >= ?1",
            "SELECT market_id, commodity_id, buy, sell, mean, stock, demand, updated FROM market              WHERE mean <= 0 AND buy > 0 AND stock > 0 AND updated >= ?1",
        ),
    };
    let conn = pool.get()?;
    let mut rows: Vec<Row> = Vec::new();
    {
        for sql in [priced, unpriced] {
            let mut stmt = conn.prepare_cached(sql)?;
            let mut it = stmt.query([row_cutoff(cutoff)])?;
            while let Some(r) = it.next()? {
                let market: i64 = r.get(0)?;
                // Station filters and distance from the in-memory index (no extra queries; its lock only per row).
                let Some(s) = StationIndex::lookup(&shared.stations, market) else { continue };
                let updated = s.reported(r.get(7)?);
                if updated < cutoff || !filter.passes(market, &s) {
                    continue;
                }
                let d = match (q.origin, s.pos) {
                    (Some(o), Some(p)) => Some(dist(o, p)),
                    _ => None,
                };
                if let Some(rad) = radius
                    && !d.is_some_and(|d| d <= rad)
                {
                    continue;
                }
                rows.push(Row {
                    market,
                    dist: d,
                    cid: r.get(1)?,
                    buy: r.get(2)?,
                    sell: r.get(3)?,
                    mean: r.get(4)?,
                    stock: r.get(5)?,
                    demand: r.get(6)?,
                    updated,
                });
            }
        }
    }
    // Averages for unpriced rows, one lookup per commodity.
    let mut reference: FxHashMap<i64, Option<i64>> = FxHashMap::default();
    let cap = q.cargo_capacity.max(1);
    let mut cands: Vec<Cand> = Vec::new();
    for (i, r) in rows.iter().enumerate() {
        let average = if r.mean > 0 {
            r.mean
        } else {
            let avg = match reference.get(&r.cid) {
                Some(a) => *a,
                None => {
                    let a = global_average(&conn, r.cid)?;
                    reference.insert(r.cid, a);
                    a
                }
            };
            match avg {
                Some(a) if a > 0 => a,
                _ => continue,
            }
        };
        match q.mode {
            TradeMode::SellToStation => {
                if (r.sell as f64) < average as f64 * q.min_ratio {
                    continue;
                }
                let t = r.demand.min(cap);
                cands.push(Cand { row: i, price: r.sell, average, ratio: r.sell as f64 / average as f64, quantity: r.demand, extra: r.sell.saturating_sub(average).saturating_mul(t), trade: r.sell.saturating_mul(t) });
            }
            TradeMode::BuyFromStation => {
                if (r.buy as f64) * q.min_ratio > average as f64 {
                    continue;
                }
                let t = r.stock.min(cap);
                cands.push(Cand { row: i, price: r.buy, average, ratio: average as f64 / r.buy as f64, quantity: r.stock, extra: average.saturating_sub(r.buy).saturating_mul(t), trade: r.buy.saturating_mul(t) });
            }
        }
    }
    cands.sort_by_key(|c| std::cmp::Reverse(c.extra));
    cands.truncate(q.limit.clamp(1, 500));
    finish(&conn, shared, &rows, cands)
}

/// Names and station details for the winning rows.
fn finish(conn: &Connection, shared: &Shared, rows: &[Row], cands: Vec<Cand>) -> Result<Vec<Deal>> {
    // The stations first, then the commodity list's lock for the names alone (never across SQL).
    let mut found = Vec::with_capacity(cands.len());
    for c in cands {
        if let Some(st) = station(conn, rows[c.row].market as u64)? {
            found.push((c, st));
        }
    }
    let commodities = shared.commodities.read();
    let mut out = Vec::with_capacity(found.len());
    for (c, st) in found {
        let r = &rows[c.row];
        let (symbol, name) = commodities
            .meta(r.cid)
            .map(|m| (m.symbol.clone(), m.name.clone()))
            .unwrap_or_else(|| (format!("#{}", r.cid), format!("Commodity {}", r.cid)));
        out.push(Deal {
            commodity: symbol,
            commodity_name: name,
            price: c.price,
            average: c.average,
            ratio: c.ratio,
            quantity: c.quantity,
            extra_value: c.extra,
            trade_value: c.trade,
            station: st.name,
            system: st.system,
            market_id: r.market as u64,
            distance_ly: r.dist,
            max_pad: st.max_pad,
            is_carrier: st.is_carrier,
            carrier_access: crate::query::carrier_access(st.is_carrier, st.carrier_docking_access),
            updated_unix: r.updated,
        });
    }
    Ok(out)
}

/// The averages [`global_average`] samples while the price index is missing: the commodity's range of the buyer and
/// seller indexes, a table row read for each entry (most rows of a Spansh import have no average, so one lookup can
/// read hundreds of thousands of rows).
pub(crate) const AVERAGE_SAMPLES: [&str; 2] = [
    "SELECT mean FROM market WHERE commodity_id = ?1 AND sell > 0 AND demand > 0 AND mean > 0 LIMIT 64",
    "SELECT mean FROM market WHERE commodity_id = ?1 AND buy > 0 AND stock > 0 AND mean > 0 LIMIT 64",
];

/// The averages [`global_average`] samples from the price index (`schema::PRICE_INDEX`): the newest 64 reported
/// anywhere, read from the index alone. `INDEXED BY` makes SQLite refuse rather than plan a scan of the whole table.
pub(crate) const AVERAGE_NEWEST: &str =
    "SELECT mean FROM market INDEXED BY market_means WHERE commodity_id = ?1 AND mean > 0 ORDER BY updated DESC LIMIT 64";

/// The most common average reported for a commodity anywhere: among the 64 newest reports that carry one, or, until
/// the price index is built, among up to 64 buyers' and 64 sellers' (the slow way, see [`AVERAGE_SAMPLES`]).
pub(crate) fn global_average(conn: &Connection, cid: i64) -> Result<Option<i64>> {
    let mut counts: FxHashMap<i64, u32> = FxHashMap::default();
    let samples: &[&str] = if crate::schema::has_price_index(conn)? { &[AVERAGE_NEWEST] } else { &AVERAGE_SAMPLES };
    for sql in samples {
        let mut stmt = conn.prepare_cached(sql)?;
        let mut rows = stmt.query([cid])?;
        while let Some(r) = rows.next()? {
            *counts.entry(r.get::<_, i64>(0)?).or_default() += 1;
        }
    }
    let best = counts.into_iter().max_by_key(|&(v, n)| (n, v)).map(|(v, _)| v);
    Ok(best)
}
