//! Compact in-memory index of every station (position, pads, flags, services, market age).
//!
//! Commodity searches scan the commodity-clustered covering indexes (`market_sellers`,
//! `market_buyers`: contiguous pages, fast even with a cold cache) and filter the rows against this
//! index instead of doing one random station/market page lookup per candidate. `stations_near` and
//! the trade-route candidate search are plain scans of it. ~64 bytes per station.
//!
//! The writer thread refreshes the touched entries from the database after every commit, so the
//! index only ever reflects committed data.

use crate::error::Result;
use parking_lot::RwLock;
use rusqlite::Connection;
use rustc_hash::FxHashMap;

pub(crate) const F_CARRIER: u8 = 1;
pub(crate) const F_PLANETARY: u8 = 2;
pub(crate) const F_SETTLEMENT: u8 = 4;
pub(crate) const F_CARRIER_RESTRICTED: u8 = 8;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct StationLite {
    pub pos: Option<[f64; 3]>,
    pub services: u64,
    pub market_updated: i64,
    /// NaN when unknown.
    pub dist_ls: f32,
    pub n_commodities: u32,
    pub max_pad: u8,
    pub flags: u8,
    pub mat_trader: u8,
    pub tech_broker: u8,
}

impl StationLite {
    pub fn is_carrier(&self) -> bool {
        self.flags & F_CARRIER != 0
    }
    pub fn is_restricted_carrier(&self) -> bool {
        self.flags & F_CARRIER_RESTRICTED != 0
    }
    pub fn is_planetary(&self) -> bool {
        self.flags & F_PLANETARY != 0
    }
    /// When a market row of this station was last reported: with the market's last report, as a row it doesn't change
    /// keeps its old `updated`. The row's own is newer only for a report this index hasn't taken in yet.
    pub fn reported(&self, row_updated: i64) -> i64 {
        self.market_updated.max(row_updated)
    }
}

/// Station filters shared by the queries.
#[derive(Debug, Clone, Copy)]
pub(crate) struct StationFilter {
    /// 0 = any.
    pub min_pad: u8,
    pub carriers: bool,
    pub restricted_carriers: bool,
    /// Commander's own personal/squadron carrier IDs (0 = none): never treated as restricted when `carriers` is true.
    pub allow_carriers: [i64; 2],
    pub planetary: bool,
    /// Negative = no limit.
    pub max_dist_ls: f64,
}

/// Valid market IDs from an `own_carriers` pair, or `0` for absent/out-of-range slots.
pub(crate) fn allow_carriers(ids: [Option<u64>; 2]) -> [i64; 2] {
    ids.map(|id| id.filter(|&v| v > 0 && v <= i64::MAX as u64).map_or(0, |v| v as i64))
}

impl StationFilter {
    pub fn passes(&self, market_id: i64, s: &StationLite) -> bool {
        if self.min_pad > 0 && s.max_pad < self.min_pad {
            return false;
        }
        if s.is_carrier() {
            if !self.carriers {
                return false;
            }
            if !self.restricted_carriers
                && s.is_restricted_carrier()
                && market_id != self.allow_carriers[0]
                && market_id != self.allow_carriers[1]
            {
                return false;
            }
        }
        if !self.planetary && s.is_planetary() {
            return false;
        }
        // An unknown (NaN) arrival distance fails a distance limit.
        if self.max_dist_ls >= 0.0
            && (s.dist_ls.is_nan() || f64::from(s.dist_ls) > self.max_dist_ls)
        {
            return false;
        }
        true
    }
}

const COLS: &str = "market_id, x, y, z, services, market_updated, dist_ls, n_commodities, max_pad, is_carrier, \
     is_planetary, is_odyssey_settlement, mat_trader, tech_broker, carrier_access";

fn from_row(r: &rusqlite::Row) -> rusqlite::Result<(i64, StationLite)> {
    let pos = crate::query::opt_pos(r.get(1)?, r.get(2)?, r.get(3)?);
    let flag = |i: usize, f: u8| -> rusqlite::Result<u8> {
        Ok(if r.get::<_, i64>(i)? != 0 { f } else { 0 })
    };
    let is_carrier = r.get::<_, i64>(9)? != 0;
    let restricted = crate::query::carrier_access(is_carrier, r.get(14)?).is_some_and(|a| a != "all");
    Ok((
        r.get(0)?,
        StationLite {
            pos,
            services: r.get::<_, i64>(4)? as u64,
            market_updated: r.get(5)?,
            dist_ls: r.get::<_, Option<f64>>(6)?.map_or(f32::NAN, |d| d as f32),
            n_commodities: r.get::<_, i64>(7)?.clamp(0, i64::from(u32::MAX)) as u32,
            max_pad: r.get::<_, i64>(8)?.clamp(0, 3) as u8,
            flags: (if is_carrier { F_CARRIER } else { 0 })
                | flag(10, F_PLANETARY)?
                | flag(11, F_SETTLEMENT)?
                | (if restricted { F_CARRIER_RESTRICTED } else { 0 }),
            mat_trader: r.get::<_, i64>(12)?.clamp(0, 255) as u8,
            tech_broker: r.get::<_, i64>(13)?.clamp(0, 255) as u8,
        },
    ))
}

#[derive(Debug, Default)]
pub(crate) struct StationIndex {
    map: FxHashMap<i64, StationLite>,
}

impl StationIndex {
    pub fn load(conn: &Connection) -> Result<StationIndex> {
        let mut stmt = conn.prepare(&format!("SELECT {COLS} FROM stations"))?;
        let rows = stmt.query_map([], from_row)?;
        let mut map = FxHashMap::default();
        for r in rows {
            let (id, s) = r?;
            map.insert(id, s);
        }
        Ok(StationIndex { map })
    }

    /// The entries of `ids` as the database has them now (`None`: the station is gone), read without the index, so
    /// that its lock is taken only to [`Self::apply`] them.
    pub fn read_entries(conn: &Connection, ids: &[i64]) -> Result<Vec<(i64, Option<StationLite>)>> {
        let mut stmt =
            conn.prepare_cached(&format!("SELECT {COLS} FROM stations WHERE market_id = ?1"))?;
        let mut out = Vec::with_capacity(ids.len());
        for &id in ids {
            let mut rows = stmt.query([id])?;
            let entry = match rows.next()? {
                Some(r) => Some(from_row(r)?.1),
                None => None,
            };
            out.push((id, entry));
        }
        Ok(out)
    }

    /// Puts entries from [`Self::read_entries`] in place (removing the stations that are gone): memory only.
    pub fn apply(&mut self, entries: Vec<(i64, Option<StationLite>)>) {
        for (id, entry) in entries {
            match entry {
                Some(s) => self.map.insert(id, s),
                None => self.map.remove(&id),
            };
        }
    }

    pub fn get(&self, market_id: i64) -> Option<&StationLite> {
        self.map.get(&market_id)
    }

    /// One station's entry, copied out under the read lock for that moment only. Searches that step through SQL rows
    /// look stations up this way, never holding the lock while SQLite reads: after every commit the writer waits for
    /// the write lock, and while it waits `parking_lot` queues every new reader behind it, so one long scan holding
    /// the lock would stall the writer and every other search.
    pub fn lookup(index: &RwLock<StationIndex>, market_id: i64) -> Option<StationLite> {
        index.read().get(market_id).copied()
    }

    pub fn iter(&self) -> impl Iterator<Item = (i64, &StationLite)> {
        self.map.iter().map(|(k, v)| (*k, v))
    }
}
