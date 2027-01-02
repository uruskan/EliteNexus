// Licence: GPL-3.0-or-later, with additional terms under its section 7: see LICENSE-ADDITIONAL-TERMS.md at the repository root.
//! Local galaxy / market database for Elite Nexus.
//!
//! A SQLite (WAL) database of systems, stations, markets, factions and their conflicts, ring hotspots and planets
//! (footfall / discovery flags, biological signals; see [`BodyUpdate`]), fed by EDDN
//! ([`Ingest::from_eddn`]), the player's own journal ([`Ingest::from_journal_event`]) and Spansh
//! dumps ([`GalaxyDb::import_spansh_dump`]).
//!
//! * **Writes** go through one dedicated writer thread: [`GalaxyDb::ingest`] only sends the item over
//!   a channel (never blocks on I/O); the writer commits batches in one transaction at most every
//!   ~250 ms and then notifies [`GalaxyDb::subscribe_updates`] receivers.
//! * **Reads** run on the caller's thread on pooled `query_only` connections; with WAL they never wait
//!   for the writer. Commodity queries scan the commodity-clustered partial covering indexes
//!   (`market_sellers`, `market_buyers`) and filter them against an in-memory station index
//!   (position, pads, flags, services), which the writer refreshes after every commit; station
//!   searches scan that index; `systems_near` uses an R*Tree.
//!
//! ```no_run
//! # fn main() -> nexus_galaxy::Result<()> {
//! use nexus_galaxy::*;
//! let db = GalaxyDb::open("galaxy.db")?;
//! let hits = db.search_commodity(&CommodityQuery {
//!     commodity: "tritium".into(),
//!     mode: TradeMode::SellToStation,
//!     origin: Some([0.0, 0.0, 0.0]),
//!     max_distance_ly: Some(50.0),
//!     min_pad: Some('L'),
//!     ..Default::default()
//! })?;
//! # Ok(()) }
//! ```

mod bodies;
mod commodities;
mod conflicts;
mod convert;
mod deals;
mod error;
pub mod faction;
mod following;
mod index;
mod model;
mod names;
mod query;
mod schema;
mod services;
mod spansh;
mod station;
mod trade;
mod util;
mod writer;

pub use commodities::normalize_symbol;
pub use convert::{eddn_schema_name, journal_line_useful};
pub use error::{GalaxyError, Result};
pub use faction::{FactionConflict, FactionHit, FactionOverview, FactionQuery, FactionStanding, FactionSystem, tick_day};
pub use model::*;
pub use names::clean_station_name;
pub use services::{MaterialTrader, Services, TechBroker};
pub use spansh::{ImportProgress, ImportSummary};
pub use station::{Pad, StationKind};

/// Progress reported by [`GalaxyDb::import_spansh_dump`].
pub type Progress = ImportProgress;

use crossbeam_channel::{Receiver, Sender};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;
use writer::{Shared, WriterMsg};

/// Tuning knobs for [`GalaxyDb::open_with`].
#[derive(Debug, Clone)]
pub struct GalaxyOptions {
    /// Minimum time between two commits of the commander's own data.
    pub commit_interval: Duration,
    /// The same for the live feed. Each commit writes every page it touched, so this is what keeps a busy feed from
    /// writing to the disk all the time; it's also how long a price alert may come after its report.
    pub feed_commit_interval: Duration,
    /// Record price changes of live market snapshots in `price_history`.
    pub price_history: bool,
    /// Minimum relative change (0.01 = 1 %) of the buy or sell price to record a history point;
    /// 0 records every change.
    pub price_history_min_change: f64,
    /// History older than this is pruned (hourly).
    pub price_history_days: i64,
    /// Idle read connections kept open.
    pub read_pool_size: usize,
    /// Capacity of each [`GalaxyDb::subscribe_updates`] channel (updates are dropped when full).
    pub update_channel_capacity: usize,
    /// Also store EDDN scans of landable bodies without biological signals (roughly ten times more
    /// rows, ~100 000 a day: mostly bare rock whose footfall only earns a tag). Off by default:
    /// from EDDN the bodies table keeps biology bodies, Earth-like / water / ammonia worlds,
    /// terraformables and on-foot evidence; the commander's own journal is kept whole.
    pub all_eddn_bodies: bool,
}

impl Default for GalaxyOptions {
    fn default() -> Self {
        GalaxyOptions {
            commit_interval: Duration::from_millis(250),
            feed_commit_interval: Duration::from_secs(10),
            price_history: true,
            price_history_min_change: 0.0,
            price_history_days: 30,
            read_pool_size: 8,
            update_channel_capacity: 4096,
            all_eddn_bodies: false,
        }
    }
}

/// Handle to the galaxy database. Cheap to clone; `Send + Sync`. The writer thread stops (after
/// committing everything queued) when the last handle is dropped.
#[derive(Clone)]
pub struct GalaxyDb {
    inner: Arc<Inner>,
}

struct Inner {
    path: PathBuf,
    tx: Option<Sender<WriterMsg>>,
    shared: Arc<Shared>,
    pool: query::ReadPool,
    opts: GalaxyOptions,
    writer: parking_lot::Mutex<Option<std::thread::JoinHandle<()>>>,
}

impl Drop for Inner {
    fn drop(&mut self) {
        // A price index build would hold the writer for minutes: one that hasn't started won't, and one that has is
        // stopped (it's built again at the next open). Only while it runs, under the lock the writer clears it with,
        // so an ordinary commit is never interrupted; again until it's over, since an interrupt that comes before
        // SQLite starts the statement does nothing.
        self.shared.closing.store(true, Ordering::SeqCst);
        loop {
            match self.shared.building.lock().as_ref() {
                Some(h) => h.interrupt(),
                None => break,
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        // Closing the channel makes the writer commit what it has and exit.
        drop(self.tx.take());
        if let Some(h) = self.writer.lock().take()
            && h.join().is_err()
        {
            tracing::error!("galaxy writer thread panicked");
        }
    }
}

impl std::fmt::Debug for GalaxyDb {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GalaxyDb")
            .field("path", &self.inner.path)
            .finish()
    }
}

impl GalaxyDb {
    /// Opens (creating if needed) the database at `path` and starts the writer thread.
    pub fn open(path: impl AsRef<Path>) -> Result<GalaxyDb> {
        GalaxyDb::open_with(path, GalaxyOptions::default())
    }

    pub fn open_with(path: impl AsRef<Path>, opts: GalaxyOptions) -> Result<GalaxyDb> {
        let path = path.as_ref().to_path_buf();
        if let Some(dir) = path.parent()
            && !dir.as_os_str().is_empty()
        {
            std::fs::create_dir_all(dir)?;
        }
        let conn = schema::open_writer(&path)?;
        let shared = Arc::new(Shared::default());
        if !schema::has_price_index(&conn)? {
            // Built by the writer thread, never here: the window may be waiting for this open.
            shared.set_price_index(PriceIndex::Preparing { since_unix: util::now_unix() });
        }
        shared.load_commodities(&conn)?;
        *shared.stations.write() = index::StationIndex::load(&conn)?;
        let (tx, rx) = crossbeam_channel::unbounded();
        let w = writer::Writer::new(conn, rx, shared.clone(), opts.clone());
        let handle = std::thread::Builder::new()
            .name("galaxy-writer".into())
            .spawn(move || w.run())?;
        tracing::info!(path = %path.display(), "galaxy database open");
        Ok(GalaxyDb {
            inner: Arc::new(Inner {
                pool: query::ReadPool::new(path.clone(), opts.read_pool_size),
                path,
                tx: Some(tx),
                shared,
                opts,
                writer: parking_lot::Mutex::new(Some(handle)),
            }),
        })
    }

    pub fn path(&self) -> &Path {
        &self.inner.path
    }

    fn send(&self, msg: WriterMsg) -> Result<()> {
        let tx = self.inner.tx.as_ref().ok_or(GalaxyError::WriterGone)?;
        // Counted before it's sent: the writer takes it off again once it's committed.
        let items = msg.queued();
        self.inner.shared.queued.fetch_add(items, Ordering::Relaxed);
        tx.send(msg).map_err(|_| {
            self.inner.shared.queued.fetch_sub(items, Ordering::Relaxed);
            GalaxyError::WriterGone
        })
    }

    // -----------------------------------------------------------------------------------------
    // Writes
    // -----------------------------------------------------------------------------------------

    /// Queues one item for the writer thread (non-blocking).
    pub fn ingest(&self, item: Ingest) {
        self.ingest_many(vec![item]);
    }

    /// Queues several items for the writer thread (non-blocking).
    pub fn ingest_many(&self, items: Vec<Ingest>) {
        if items.is_empty() {
            return;
        }
        if self
            .send(WriterMsg::Ingest {
                items,
                stored: None,
                notify_alerts: true,
                cursor: None,
                feed: false,
            })
            .is_err()
        {
            tracing::warn!("galaxy writer stopped; dropping ingest");
        }
    }

    /// Queues the live feed's items, committed at most every [`GalaxyOptions::feed_commit_interval`], and, once they're committed, adds to `stored` how many of them
    /// changed the database. A market report older than the stored one, a body the database doesn't keep (see
    /// [`GalaxyOptions::all_eddn_bodies`]) or a report that changes nothing isn't counted.
    pub fn ingest_counted(&self, items: Vec<Ingest>, stored: Arc<std::sync::atomic::AtomicU64>) {
        if items.is_empty() {
            return;
        }
        if self
            .send(WriterMsg::Ingest {
                items,
                stored: Some(stored),
                notify_alerts: true,
                cursor: None,
                feed: true,
            })
            .is_err()
        {
            tracing::warn!("galaxy writer stopped; dropping ingest");
        }
    }

    /// Queues items from a cursored feed (RogueBeacon), suppressing price alerts during replay while still recording
    /// price history, and advancing `feed_cursors` atomically in the same SQLite transaction.
    pub fn ingest_feed(
        &self,
        items: Vec<Ingest>,
        stored: Arc<std::sync::atomic::AtomicU64>,
        is_replay: bool,
        cursor: Option<(String, u64, [u8; 32])>,
    ) {
        if items.is_empty() && cursor.is_none() {
            return;
        }
        let cursor = cursor.map(|(log_id, seq, entry_hash)| writer::FeedCursor {
            log_id,
            seq,
            entry_hash,
            updated: util::now_unix(),
        });
        if self
            .send(WriterMsg::Ingest {
                items,
                stored: Some(stored),
                notify_alerts: !is_replay,
                cursor,
                feed: true,
            })
            .is_err()
        {
            tracing::warn!("galaxy writer stopped; dropping feed batch");
        }
    }

    /// Returns the last committed `(seq, entry_hash)` for `log_id`, or `None` on a fresh database.
    pub fn feed_cursor(&self, log_id: &str) -> Result<Option<(u64, [u8; 32])>> {
        use rusqlite::OptionalExtension;
        let conn = self.inner.pool.get()?;
        let row: Option<(i64, Option<Vec<u8>>)> = conn
            .prepare_cached("SELECT seq, entry_hash FROM feed_cursors WHERE log_id = ?1")?
            .query_row([log_id], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        Ok(row.and_then(|(seq, hash)| {
            let seq = u64::try_from(seq).ok()?;
            let mut h = [0u8; 32];
            if let Some(b) = hash
                && b.len() == 32
            {
                h.copy_from_slice(&b);
            }
            Some((seq, h))
        }))
    }

    /// Converts and queues an EDDN envelope; returns the number of items queued.
    pub fn ingest_eddn(&self, envelope: &serde_json::Value) -> usize {
        let items = Ingest::from_eddn(envelope);
        let n = items.len();
        self.ingest_many(items);
        n
    }

    /// Converts and queues one of the player's journal events (or Market.json); returns the number
    /// of items queued.
    pub fn ingest_journal(&self, event: &str, json: &serde_json::Value) -> usize {
        let items = Ingest::from_journal_event(event, json);
        let n = items.len();
        self.ingest_many(items);
        n
    }

    /// Follows minor factions (BGS & Powerplay › Faction), replacing the set followed before: from now on every report
    /// of a system holding one of them (any case) keeps each of its factions' influence and its conflicts' days won at
    /// the report's tick day, the last report of each day, for 400 days ([`FactionStanding::history`]). Systems without
    /// a followed faction keep nothing. A name not followed before gets what's stored now: each of its systems' last
    /// report, at that report's own tick day. The set lives as long as the writer, so call this at every start (again
    /// changes nothing kept already); it only queues a message.
    pub fn follow_factions(&self, names: Vec<String>, tick_hour_utc: u32) {
        if self.send(WriterMsg::Follow(names, tick_hour_utc)).is_err() {
            tracing::warn!("galaxy writer stopped; not following factions");
        }
    }

    /// Factions whose name holds `text` (any case), in the most systems first, with how many of them each controls.
    /// One pass over the faction name index: about a tenth of a second on a database of a million faction rows, the
    /// same for any text, so run it off the UI thread.
    pub fn faction_search(&self, text: &str, limit: usize) -> Result<Vec<FactionHit>> {
        following::search(&*self.inner.pool.get()?, text, limit)
    }

    /// One faction in every system it is in, nearest first, with every faction there, its conflicts and what each kept
    /// tick day said (see [`FactionOverview`]). The name is matched as stored, or without case when it isn't.
    pub fn faction_overview(&self, q: &FactionQuery) -> Result<FactionOverview> {
        following::overview(&*self.inner.pool.get()?, q)
    }

    /// The systems `faction` is known to be in only by name, with no influence figure (from Spansh's factions dump, which
    /// gives none and dates nothing), by name. [`Self::faction_overview`] leaves them out instead of showing 0 %.
    pub fn faction_without_figures(&self, faction: &str) -> Result<Vec<String>> {
        following::without_figures(&*self.inner.pool.get()?, faction)
    }

    /// Blocks until everything queued before this call is committed.
    pub fn flush(&self) -> Result<()> {
        let (tx, rx) = crossbeam_channel::bounded(1);
        self.send(WriterMsg::Flush(tx))?;
        rx.recv().map_err(|_| GalaxyError::WriterGone)
    }

    /// Commits everything queued before this call and folds the WAL into the database file, waiting at most `within`:
    /// true once both are done. For a process about to end, whose threads keep their handles to the last, so the writer
    /// never closes by itself (the last handle's drop commits and checkpoints, but waits for the writer without a bound).
    /// Never waits longer than `within`, whatever holds the writer up (an import's batch, the price index build, a search
    /// the checkpoint has to wait for); the handle stays usable, and SQLite recovers what's unfinished at the next open.
    pub fn settle(&self, within: Duration) -> bool {
        let (tx, rx) = crossbeam_channel::bounded(1);
        if self.send(WriterMsg::Checkpoint(tx)).is_err() {
            return false;
        }
        rx.recv_timeout(within).unwrap_or(false)
    }

    /// Items queued and not committed yet: items, not the messages they were sent in (one of the relay's holds up to
    /// 2,000), so a feed that waits for this to drop keeps no more than that in memory.
    pub fn pending(&self) -> usize {
        self.inner.shared.queued.load(Ordering::Relaxed)
    }

    /// Streams a Spansh dump (gzip or plain JSON, one record per line) into the database with
    /// bounded memory. `progress` is called after every chunk (~24 MB of JSON); return `false` to
    /// cancel (what was read so far stays imported). Blocks the calling thread; run it off the UI
    /// thread. Live ingestion continues in parallel through the same writer.
    pub fn import_spansh_dump<R: Read>(
        &self,
        reader: R,
        progress: impl FnMut(&ImportProgress) -> bool,
    ) -> Result<ImportSummary> {
        let tx = self.inner.tx.as_ref().ok_or(GalaxyError::WriterGone)?;
        spansh::import(tx, &self.inner.shared, reader, progress)
    }

    /// Receives a [`MarketUpdate`] after each committed live (EDDN / journal) market snapshot.
    /// Updates are dropped for a receiver whose channel is full; drop the receiver to unsubscribe.
    pub fn subscribe_updates(&self) -> Receiver<MarketUpdate> {
        let (tx, rx) = crossbeam_channel::bounded(self.inner.opts.update_channel_capacity.max(1));
        self.inner.shared.subscribers.lock().push(tx);
        rx
    }

    // -----------------------------------------------------------------------------------------
    // Queries
    // -----------------------------------------------------------------------------------------

    /// Best stations to buy from / sell to for one commodity.
    pub fn search_commodity(&self, q: &CommodityQuery) -> Result<Vec<CommodityHit>> {
        let cid = self.inner.shared.commodities.read().resolve(&q.commodity);
        let Some(cid) = cid else {
            return Ok(Vec::new());
        };
        query::search_commodity(
            &*self.inner.pool.get()?,
            &self.inner.shared.stations,
            query::Goods::One(cid),
            q,
        )
    }

    /// Rare goods taken as one commodity: those of one category (`Some("Legal Drugs")`) or all of them
    /// (`None`), searched as [`Self::search_commodity`] does. Each row says which commodity it is;
    /// `q.commodity` is ignored.
    pub fn search_rare_goods(&self, category: Option<&str>, q: &CommodityQuery) -> Result<Vec<CommodityHit>> {
        query::search_commodity(
            &*self.inner.pool.get()?,
            &self.inner.shared.stations,
            query::Goods::Rare(category),
            q,
        )
    }

    /// Galaxy-wide facts about one commodity: its galactic average, how many markets sell and buy
    /// it (prices up to `max_age_hours` old), the cheapest and best prices. `None` when the name
    /// is not a known commodity.
    pub fn commodity_summary(
        &self,
        commodity: &str,
        max_age_hours: Option<f64>,
    ) -> Result<Option<CommoditySummary>> {
        // The commodity list's lock only for the lookup, never across SQL: the writer takes it to add a commodity, and
        // the UI thread reads it every frame, which would then wait for the whole query.
        let found = {
            let cache = self.inner.shared.commodities.read();
            cache.resolve(commodity).map(|cid| (cid, cache.meta(cid).cloned()))
        };
        let Some((cid, meta)) = found else {
            return Ok(None);
        };
        let conn = self.inner.pool.get()?;
        query::commodity_summary(&conn, &self.inner.shared.stations, meta.as_ref(), query::Goods::One(cid), max_age_hours)
    }

    /// [`Self::commodity_summary`] for rare goods taken as one (see [`Self::search_rare_goods`]). Its
    /// symbol and name are empty: the caller names it. The average is the mean of each rare good's own.
    pub fn rare_goods_summary(&self, category: Option<&str>, max_age_hours: Option<f64>) -> Result<Option<CommoditySummary>> {
        let conn = self.inner.pool.get()?;
        query::commodity_summary(&conn, &self.inner.shared.stations, None, query::Goods::Rare(category), max_age_hours)
    }

    /// Every rare good FDevIDs' list knows (it names each one's home market), with its home station as the database
    /// has it and the good's last reported row there, however old: rare goods one by one, whether or not they're on
    /// sale now. In the list's order.
    pub fn rare_homes(&self) -> Result<Vec<RareHome>> {
        // The commodity ids first, under the commodity list's lock for that moment only: never across SQL.
        let goods: Vec<(&'static nexus_data::commodities::Commodity, Option<i64>)> = {
            let cache = self.inner.shared.commodities.read();
            nexus_data::commodities::all().iter().filter(|c| c.rare).map(|c| (c, cache.id_by_symbol(&c.symbol))).collect()
        };
        let conn = self.inner.pool.get()?;
        let mut out = Vec::with_capacity(goods.len());
        for (c, cid) in goods {
            let station = match c.market_id {
                Some(id) => query::station(&conn, id)?,
                None => None,
            };
            let row = match (c.market_id, cid) {
                (Some(id), Some(cid)) => query::market_row(&conn, id, cid)?,
                _ => None,
            };
            let row = row.map(|r| MarketRow { symbol: c.symbol.clone(), name: c.name.clone(), category: c.category.clone(), ..r });
            out.push(RareHome { symbol: c.symbol.clone(), name: c.name.clone(), category: c.category.clone(), market_id: c.market_id, station, row });
        }
        Ok(out)
    }

    /// Every market trading one commodity, newest update first, with both its prices (the query's
    /// `mode` and `sort` are ignored).
    pub fn latest_prices(&self, q: &CommodityQuery) -> Result<Vec<CommodityQuote>> {
        let cid = self.inner.shared.commodities.read().resolve(&q.commodity);
        let Some(cid) = cid else {
            return Ok(Vec::new());
        };
        query::latest_prices(
            &*self.inner.pool.get()?,
            &self.inner.shared.stations,
            query::Goods::One(cid),
            q,
        )
    }

    /// [`Self::latest_prices`] for rare goods taken as one (see [`Self::search_rare_goods`]): one row per
    /// market and rare commodity.
    pub fn latest_rare_prices(&self, category: Option<&str>, q: &CommodityQuery) -> Result<Vec<CommodityQuote>> {
        query::latest_prices(
            &*self.inner.pool.get()?,
            &self.inner.shared.stations,
            query::Goods::Rare(category),
            q,
        )
    }

    /// Station details + system + every market row with commodity names.
    pub fn station_market(&self, market_id: u64) -> Result<Option<StationMarket>> {
        let conn = self.inner.pool.get()?;
        let Some((mut m, cids)) = query::station_market(&conn, market_id)? else {
            return Ok(None);
        };
        // Names from the commodity list once the rows are read: its lock is never held across SQL.
        let cache = self.inner.shared.commodities.read();
        for (item, cid) in m.items.iter_mut().zip(cids) {
            if let Some(meta) = cache.meta(cid) {
                item.symbol.clone_from(&meta.symbol);
                item.name.clone_from(&meta.name);
                item.category.clone_from(&meta.category);
            } else {
                item.symbol = format!("#{cid}");
                item.name.clone_from(&item.symbol);
            }
        }
        // prohibited lists hold symbols (EDDN) or display names (Spansh): show names
        for p in &mut m.prohibited {
            if let Some(meta) = cache.resolve(p).and_then(|id| cache.meta(id)) {
                p.clone_from(&meta.name);
            }
        }
        drop(cache);
        m.items.sort_by(|a, b| a.category.cmp(&b.category).then_with(|| a.name.cmp(&b.name)));
        Ok(Some(m))
    }

    pub fn station(&self, market_id: u64) -> Result<Option<StationInfo>> {
        query::station(&*self.inner.pool.get()?, market_id)
    }

    pub fn stations_in_system(&self, system_id64: u64) -> Result<Vec<StationInfo>> {
        query::stations_in_system(&*self.inner.pool.get()?, system_id64)
    }

    /// Stations whose name starts with `prefix` (case-insensitive), most recently updated first.
    pub fn find_stations(&self, prefix: &str, limit: usize) -> Result<Vec<StationInfo>> {
        query::find_stations(&*self.inner.pool.get()?, prefix, limit)
    }

    /// Most recently updated markets (for a "latest updates" feed).
    pub fn recent_markets(&self, limit: usize) -> Result<Vec<StationInfo>> {
        query::recent_markets(&*self.inner.pool.get()?, limit)
    }

    /// Nearest stations with the requested services / trader types / pad size.
    pub fn stations_near(&self, q: &StationQuery) -> Result<Vec<StationHit>> {
        query::stations_near(&*self.inner.pool.get()?, &self.inner.shared.stations, q)
    }

    /// Case-insensitive exact name lookup (prefers a system with known coordinates).
    pub fn system_by_name(&self, name: &str) -> Result<Option<SystemInfo>> {
        query::system_by_name(&*self.inner.pool.get()?, name)
    }

    pub fn system_by_id(&self, id64: u64) -> Result<Option<SystemInfo>> {
        query::system_by_id(&*self.inner.pool.get()?, id64)
    }

    /// Systems whose name starts with `prefix`, for autocompletion.
    pub fn find_systems(&self, prefix: &str, limit: usize) -> Result<Vec<SystemInfo>> {
        query::find_systems(&*self.inner.pool.get()?, prefix, limit)
    }

    /// Systems within `radius_ly` of `pos`, nearest first.
    pub fn systems_near(
        &self,
        pos: [f64; 3],
        radius_ly: f64,
        limit: usize,
    ) -> Result<Vec<SystemHit>> {
        query::systems_near(&*self.inner.pool.get()?, pos, radius_ly, limit)
    }

    /// Factions present in a system, highest influence first.
    pub fn system_factions(&self, system_id64: u64) -> Result<Vec<FactionInfo>> {
        query::system_factions(&*self.inner.pool.get()?, system_id64)
    }

    /// Planets and moons stored for a system, by body id (what is kept: see [`BodyUpdate`]).
    pub fn bodies_in_system(&self, system_id64: u64) -> Result<Vec<BodyInfo>> {
        bodies::in_system(&*self.inner.pool.get()?, system_id64)
    }

    /// Case-insensitive exact body name (`Synuefe BR-L c24-23 2 a`).
    pub fn body_by_name(&self, name: &str) -> Result<Option<BodyInfo>> {
        bodies::by_name(&*self.inner.pool.get()?, name)
    }

    /// Bodies whose name starts with `prefix` (case-insensitive, used as given: `"Sol "` finds the
    /// bodies of Sol, not of Solati), in name order.
    pub fn find_bodies(&self, prefix: &str, limit: usize) -> Result<Vec<BodyInfo>> {
        bodies::find(&*self.inner.pool.get()?, prefix, limit)
    }

    /// Wars, civil wars (and, if asked, elections) near a position, nearest first: the game's own conflict list where
    /// the system's last report carried it, otherwise what its faction states say ([`ConflictHit::detailed`]).
    pub fn conflicts_near(&self, q: &ConflictQuery) -> Result<ConflictScan> {
        conflicts::conflicts_near(&*self.inner.pool.get()?, q)
    }

    /// Ring hotspots of one commodity near a position.
    pub fn hotspots_near(&self, q: &HotspotQuery) -> Result<Vec<HotspotHit>> {
        let signal = self
            .commodity_symbol(&q.signal)
            .unwrap_or_else(|| normalize_symbol(&q.signal));
        query::hotspots_near(&*self.inner.pool.get()?, &signal, q)
    }

    /// Best single-hop trade routes near an origin.
    pub fn trade_routes(&self, q: &TradeQuery) -> Result<Vec<TradeRoute>> {
        trade::trade_routes(&self.inner.pool, &self.inner.shared, q)
    }

    /// Whether commodities' galactic averages can be read from the price index yet (see [`PriceIndex`]). Reads an
    /// atomic: cheap enough for every frame.
    pub fn price_index(&self) -> PriceIndex {
        self.inner.shared.price_index()
    }

    /// Prices far better than the galactic average near an origin, best value for one hold first.
    pub fn price_deals(&self, q: &DealQuery) -> Result<Vec<Deal>> {
        deals::price_deals(&self.inner.pool, &self.inner.shared, q)
    }

    /// [`Self::price_deals`] down one path whatever the search: market by market (`true`, as with a radius) or through
    /// the anomaly indexes (`false`, as for the whole galaxy at 1.5× or more). For comparing the two (`perf_audit
    /// --compare`, tests); the app calls `price_deals`.
    #[doc(hidden)]
    pub fn price_deals_path(&self, q: &DealQuery, by_market: bool) -> Result<Vec<Deal>> {
        deals::price_deals_path(&self.inner.pool, &self.inner.shared, q, by_market)
    }

    /// Recorded price changes of one commodity at one station, oldest first.
    pub fn price_history(&self, market_id: u64, commodity: &str) -> Result<Vec<PricePoint>> {
        let Some(cid) = self.inner.shared.commodities.read().resolve(commodity) else {
            return Ok(Vec::new());
        };
        query::price_history(&*self.inner.pool.get()?, market_id, cid)
    }

    /// How long a market's prices for one commodity have stood, as far as the price history can tell: since a
    /// change (or since the commodity appeared there), at least since the history of this market begins, or not
    /// known. `None` when the market doesn't list the commodity. The history keeps every change of a market it
    /// compared reports of, for [`GalaxyOptions::price_history_days`].
    pub fn price_since(&self, market_id: u64, commodity: &str) -> Result<Option<PriceSince>> {
        let Some(cid) = self.inner.shared.commodities.read().resolve(commodity) else {
            return Ok(None);
        };
        let kept_from = util::now_unix() - self.inner.opts.price_history_days.max(1) * 86_400;
        query::price_since(&*self.inner.pool.get()?, market_id, cid, kept_from)
    }

    /// All known commodities, sorted by category and name.
    pub fn commodities(&self) -> Vec<CommodityInfo> {
        let cache = self.inner.shared.commodities.read();
        let mut v: Vec<CommodityInfo> = cache
            .iter()
            .map(|(_, m)| CommodityInfo {
                symbol: m.symbol.clone(),
                name: m.name.clone(),
                category: m.category.clone(),
                is_rare: m.rare,
            })
            .collect();
        v.sort_by(|a, b| {
            a.category
                .cmp(&b.category)
                .then_with(|| a.name.cmp(&b.name))
        });
        v
    }

    /// Resolves a commodity symbol / journal name / display name to its canonical symbol.
    pub fn commodity_symbol(&self, input: &str) -> Option<String> {
        let cache = self.inner.shared.commodities.read();
        cache
            .resolve(input)
            .and_then(|id| cache.meta(id))
            .map(|m| m.symbol.clone())
    }

    /// Row counts, newest market update, file size and writer counters.
    pub fn stats(&self) -> Result<DbStats> {
        let mut s = query::stats(&*self.inner.pool.get()?, &self.inner.shared.stations)?;
        let size = |p: &Path| std::fs::metadata(p).map(|m| m.len()).unwrap_or(0);
        let mut wal = self.inner.path.clone().into_os_string();
        wal.push("-wal");
        s.db_bytes = size(&self.inner.path) + size(Path::new(&wal));
        let sh = &self.inner.shared;
        s.pending_writes = self.pending() as u64;
        s.ingested = sh.ingested.load(Ordering::Relaxed);
        s.market_snapshots = sh.market_snapshots.load(Ordering::Relaxed);
        s.stale_markets = sh.stale_markets.load(Ordering::Relaxed);
        s.commits = sh.commits.load(Ordering::Relaxed);
        s.price_history_rows = sh.history_counted.load(Ordering::Relaxed).then(|| sh.history_rows.load(Ordering::Relaxed).max(0) as u64);
        Ok(s)
    }
}

#[cfg(test)]
mod feed_cursor_tests {
    use super::*;
    use std::sync::atomic::AtomicU64;

    #[test]
    fn feed_cursor_atomic_replay_alert_suppression_and_ring_timestamp_guard() {
        let dir = std::env::temp_dir().join(format!("nexus-galaxy-cursor-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let db = GalaxyDb::open(dir.join("g.db")).expect("open");
        let updates = db.subscribe_updates();
        let stored = Arc::new(AtomicU64::new(0));

        // 1. Fresh DB has no saved cursor.
        assert_eq!(db.feed_cursor("rb-live-v1").unwrap(), None);

        // 2. Replay batch commits market + monotonic cursor, suppresses live price alerts.
        let mkt = MarketSnapshot {
            market_id: 900_001,
            station_name: "Daedalus".into(),
            system_name: "Sol".into(),
            station_type: Some("Orbis Starport".into()),
            carrier_docking_access: None,
            timestamp: 1_790_000_100,
            prohibited: None,
            economies: None,
            source: Source::Eddn,
            items: vec![MarketItem {
                symbol: "gold".into(),
                buy: 45_000,
                sell: 48_000,
                mean: 46_000,
                stock: 1000,
                stock_bracket: Some(2),
                demand: 500,
                demand_bracket: Some(1),
            }],
        };
        let hash1 = [0x11u8; 32];
        db.ingest_feed(
            vec![Ingest::Market(mkt.clone())],
            stored.clone(),
            true, // is_replay
            Some(("rb-live-v1".into(), 42, hash1)),
        );
        db.flush().unwrap();
        assert_eq!(db.feed_cursor("rb-live-v1").unwrap(), Some((42, hash1)));
        assert!(updates.try_recv().is_err(), "replayed market must not emit live price alert");
        assert!(db.station_market(900_001).unwrap().is_some());

        // 3. Monotonic cursor refuses regression (seq 10 < 42).
        db.ingest_feed(
            Vec::new(),
            stored.clone(),
            false,
            Some(("rb-live-v1".into(), 10, [0x22u8; 32])),
        );
        db.flush().unwrap();
        assert_eq!(db.feed_cursor("rb-live-v1").unwrap(), Some((42, hash1)));

        // 4. Live batch (is_replay = false) advances cursor AND emits MarketUpdate for price alerts.
        let mut mkt2 = mkt;
        mkt2.timestamp = 1_790_000_200;
        mkt2.items[0].sell = 52_000;
        let hash2 = [0x33u8; 32];
        db.ingest_feed(
            vec![Ingest::Market(mkt2)],
            stored.clone(),
            false,
            Some(("rb-live-v1".into(), 43, hash2)),
        );
        db.flush().unwrap();
        assert_eq!(db.feed_cursor("rb-live-v1").unwrap(), Some((43, hash2)));
        assert!(updates.try_recv().is_ok(), "live market must notify price watcher");

        // 5. Ring hotspot timestamp guard: older replayed ring scan must not overwrite newer hotspots.
        db.ingest(Ingest::System(SystemUpdate {
            id64: 10_477_373_803,
            name: "Sol".into(),
            pos: Some([0.0, 0.0, 0.0]),
            details: None,
            timestamp: 1_790_000_000,
            source: Source::Journal,
        }));
        let newer = RingSignalsUpdate {
            system_id64: 10_477_373_803,
            system_name: Some("Sol".into()),
            body_name: "Sol 6 A Ring".into(),
            ring_type: Some("Metallic".into()),
            signals: vec![("Platinum".into(), 3)],
            timestamp: 1_790_000_500,
        };
        let older = RingSignalsUpdate {
            signals: vec![("Painite".into(), 1)],
            timestamp: 1_790_000_100,
            ..newer.clone()
        };
        db.ingest(Ingest::RingSignals(newer));
        db.ingest(Ingest::RingSignals(older));
        db.flush().unwrap();
        let hits = db
            .hotspots_near(&HotspotQuery {
                signal: "Platinum".into(),
                origin: [0.0, 0.0, 0.0],
                max_distance_ly: Some(100.0),
                limit: 10,
                ..Default::default()
            })
            .unwrap();
        assert_eq!(hits.len(), 1, "newer Platinum hotspot must survive older ring replay");

        drop(db);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 0.8.3 to 0.8.5 created `feed_cursors` with other column names (issue #94).
    #[test]
    fn feed_position_of_an_0_8_5_database_survives_the_update() {
        const LOG: &str = "rb-live-v1";
        let dir = std::env::temp_dir().join(format!("nexus-galaxy-cursor-085-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("g.db");
        let save = |db: &GalaxyDb, seq: u64, hash: [u8; 32]| {
            db.ingest_feed(Vec::new(), Arc::new(AtomicU64::new(0)), true, Some((LOG.into(), seq, hash)));
            db.flush().unwrap();
        };

        // A new database: a position is saved and is still there at the next start.
        let db = GalaxyDb::open(&path).expect("new");
        db.ingest(Ingest::Market(MarketSnapshot {
            market_id: 900_002,
            station_name: "Daedalus".into(),
            system_name: "Sol".into(),
            station_type: Some("Orbis Starport".into()),
            carrier_docking_access: None,
            timestamp: 1_790_000_100,
            prohibited: None,
            economies: None,
            source: Source::Eddn,
            items: vec![MarketItem {
                symbol: "gold".into(),
                buy: 45_000,
                sell: 48_000,
                mean: 46_000,
                stock: 1000,
                stock_bracket: Some(2),
                demand: 500,
                demand_bracket: Some(1),
            }],
        }));
        save(&db, 7, [0x07; 32]);
        drop(db);
        let db = GalaxyDb::open(&path).expect("new, again");
        assert_eq!(db.feed_cursor(LOG).unwrap(), Some((7, [0x07; 32])));
        drop(db);

        // The table exactly as 0.8.5 created it, with a saved position.
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.execute_batch(
            "DROP TABLE feed_cursors;
             CREATE TABLE IF NOT EXISTS feed_cursors (
                 log_id          TEXT PRIMARY KEY,
                 last_seq        INTEGER NOT NULL,
                 last_entry_hash BLOB NOT NULL,
                 updated         INTEGER NOT NULL
             );",
        )
        .unwrap();
        conn.execute("INSERT INTO feed_cursors VALUES (?1, 42, ?2, 1790000100)", rusqlite::params![LOG, [0x11u8; 32].as_slice()]).unwrap();
        drop(conn);

        // The position and the market data survive, and newer positions replace it (an older one doesn't).
        let db = GalaxyDb::open(&path).expect("update");
        assert_eq!(db.feed_cursor(LOG).unwrap(), Some((42, [0x11; 32])));
        assert_eq!(db.station_market(900_002).unwrap().expect("market kept").items.len(), 1);
        save(&db, 43, [0x22; 32]);
        save(&db, 10, [0x33; 32]);
        assert_eq!(db.feed_cursor(LOG).unwrap(), Some((43, [0x22; 32])));
        drop(db);

        // The next start has nothing left to change.
        let db = GalaxyDb::open(&path).expect("again");
        assert_eq!(db.feed_cursor(LOG).unwrap(), Some((43, [0x22; 32])));
        assert!(db.station_market(900_002).unwrap().is_some());
        save(&db, 44, [0x44; 32]);
        assert_eq!(db.feed_cursor(LOG).unwrap(), Some((44, [0x44; 32])));

        drop(db);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn spansh_faction_import_preserves_same_second_conflicts_and_adds_missing_systems() {
        let dir = std::env::temp_dir().join(format!("nexus-galaxy-spansh-faction-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let db = GalaxyDb::open(dir.join("galaxy.db")).unwrap();
        db.follow_factions(vec!["CHIMERA".into()], 13);

        // System 1: already reported by the commander's journal with war won-days and stake at t = 1_790_001_000.
        let t_same = 1_790_001_000;
        db.ingest(Ingest::System(SystemUpdate {
            id64: 1001,
            name: "Shivis".into(),
            pos: Some([10.0, 0.0, 0.0]),
            timestamp: t_same,
            source: Source::Journal,
            details: Some(SystemDetails {
                population: Some(1_000_000),
                controlling_faction: Some("CHIMERA".into()),
                factions: Some(vec![
                    FactionUpdate { name: "CHIMERA".into(), influence: Some(0.42), active_states: vec!["War".into()], ..Default::default() },
                    FactionUpdate { name: "Rival Union".into(), influence: Some(0.42), active_states: vec!["War".into()], ..Default::default() },
                ]),
                conflicts: Some(vec![ConflictUpdate {
                    kind: ConflictKind::War,
                    status: ConflictStatus::Active,
                    sides: [
                        ConflictSideUpdate { faction: "CHIMERA".into(), stake: Some("Frost Keep".into()), won_days: 2 },
                        ConflictSideUpdate { faction: "Rival Union".into(), stake: Some("Union Port".into()), won_days: 1 },
                    ],
                }]),
                ..Default::default()
            }),
        }));
        db.flush().unwrap();

        // Spansh import brings Shivis at the exact same timestamp (without Conflicts[]) plus a missing system HIP 23093.
        let mut shivis_spansh = SystemUpdate {
            id64: 1001,
            name: "Shivis".into(),
            pos: Some([10.0, 0.0, 0.0]),
            timestamp: t_same,
            source: Source::Spansh,
            details: Some(SystemDetails {
                factions: Some(vec![
                    FactionUpdate { name: "CHIMERA".into(), influence: Some(0.42), active_states: vec!["War".into()], ..Default::default() },
                    FactionUpdate { name: "Rival Union".into(), influence: Some(0.42), active_states: vec!["War".into()], ..Default::default() },
                ]),
                conflicts: None,
                ..Default::default()
            }),
        };
        shivis_spansh.normalize_spansh(None);

        let mut hip = SystemUpdate {
            id64: 1002,
            name: "HIP 23093".into(),
            pos: Some([-141.875, 60.09375, -221.1875]),
            timestamp: 0,
            source: Source::Spansh,
            details: Some(SystemDetails {
                population: Some(500_000),
                controlling_faction: Some("CHIMERA".into()),
                factions: Some(vec![
                    FactionUpdate { name: "CHIMERA".into(), influence: Some(0.51), pending_states: vec!["Expansion".into()], ..Default::default() },
                    FactionUpdate { name: "Nagii Union".into(), influence: Some(0.49), ..Default::default() },
                ]),
                conflicts: None,
                ..Default::default()
            }),
        };
        hip.normalize_spansh(Some("2026-11-19T06:03:54Z"));

        db.ingest_many(vec![Ingest::System(shivis_spansh), Ingest::System(hip)]);
        db.flush().unwrap();

        let ov = db
            .faction_overview(&faction::FactionQuery {
                faction: "chimera".into(),
                origin: Some([0.0, 0.0, 0.0]),
                today: faction::tick_day(t_same, 13),
                days: 30,
            })
            .unwrap();
        assert_eq!(ov.systems.len(), 2, "both journal and Spansh-imported systems appear");
        let shivis = ov.systems.iter().find(|s| s.name == "Shivis").expect("Shivis");
        assert!(shivis.own_report, "same-second Spansh snapshot must keep journal own_report");
        assert_eq!(shivis.conflicts.len(), 1);
        assert_eq!(shivis.conflicts[0].won, Some((2, 1)), "same-second Spansh snapshot must not wipe war score");
        assert_eq!(shivis.conflicts[0].my_stake.as_deref(), Some("Frost Keep"));
        let hip_sys = ov.systems.iter().find(|s| s.name == "HIP 23093").expect("HIP 23093");
        assert!(!hip_sys.own_report);

        drop(db);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
