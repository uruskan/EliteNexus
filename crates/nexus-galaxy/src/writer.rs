//! The single writer thread: receives [`Ingest`] items over a channel and commits them in batches: the commander's
//! own data at most every `commit_interval` (250 ms), the live feed every `feed_commit_interval` (10 s). Every commit
//! writes each page it touched, so a feed that commits several times a second writes the same busy pages over and over.

use crate::GalaxyOptions;
use crate::bodies;
use crate::commodities::{CommodityCache, CommodityMeta, fallback_name, normalize_symbol};
use crate::error::Result;
use crate::following::{self, Following};
use crate::index::StationIndex;
use crate::model::*;
use crate::names::clean_station_name;
use crate::services::{MaterialTrader, Services, TechBroker};
use crate::station::{Pad, StationKind};
use crossbeam_channel::{Receiver, RecvTimeoutError, Sender, TrySendError};
use parking_lot::{Mutex, RwLock};
use rusqlite::{Connection, InterruptHandle, OptionalExtension, Transaction, TransactionBehavior, params};
use rustc_hash::FxHashMap;
use std::cell::{Cell, RefCell};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU8, AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

/// Ingest items after which a transaction is committed whatever the interval: one that outgrows the page cache
/// spills into the WAL and writes its pages again.
const MAX_BATCH_ITEMS: usize = 2_000;
/// How long a market row that doesn't change may keep its old `updated`. A report leaves the rows it doesn't change
/// alone (rewriting them means rewriting their index entries too, several pages a row), so a row's age is its
/// station's `market_updated`; writing it again after this long keeps the indexes on `updated` useful, as a row is
/// never further behind its station than this (`query::row_cutoff`).
pub(crate) const ROW_REFRESH_SECS: i64 = 7 * 86_400;
const PRUNE_EVERY: Duration = Duration::from_secs(3600);

/// Monotonic feed cursor stored atomically in `feed_cursors` with each committed batch.
#[derive(Debug, Clone)]
pub(crate) struct FeedCursor {
    pub log_id: String,
    pub seq: u64,
    pub entry_hash: [u8; 32],
    pub updated: i64,
}

pub(crate) enum WriterMsg {
    /// Live or replayed items, optional committed counter, whether markets trigger price alerts, and an optional
    /// monotonic feed cursor persisted in the same transaction.
    Ingest {
        items: Vec<Ingest>,
        stored: Option<Arc<AtomicU64>>,
        notify_alerts: bool,
        cursor: Option<FeedCursor>,
        /// The live feed's: may wait for `feed_commit_interval`.
        feed: bool,
    },
    Import(ImportBatch),
    /// Reply once everything sent before it is committed.
    Flush(Sender<()>),
    /// Commit, then `PRAGMA wal_checkpoint(TRUNCATE)`; the reply says whether the checkpoint went through.
    Checkpoint(Sender<bool>),
    /// The minor factions to keep the history of, and the tick hour (UTC) their days start at
    /// ([`crate::GalaxyDb::follow_factions`]).
    Follow(Vec<String>, u32),
}

impl WriterMsg {
    fn weight(&self) -> usize {
        match self {
            WriterMsg::Ingest { items, .. } => items.len(),
            WriterMsg::Import(b) => b.ops.len(),
            WriterMsg::Flush(_) | WriterMsg::Checkpoint(_) | WriterMsg::Follow(..) => 0,
        }
    }

    /// Items it adds to [`Shared::queued`].
    pub fn queued(&self) -> usize {
        match self {
            WriterMsg::Ingest { items, .. } => items.len(),
            _ => 0,
        }
    }

    /// Whether it can wait for the longer interval of the live feed.
    fn can_wait(&self) -> bool {
        matches!(self, WriterMsg::Ingest { feed: true, .. })
    }

    /// Messages that end the gathering phase immediately.
    fn urgent(&self) -> bool {
        !matches!(self, WriterMsg::Ingest { .. })
    }
}

/// A chunk of a dump import.
pub(crate) struct ImportBatch {
    pub ops: Vec<ImportOp>,
    pub hints: Vec<CommodityHint>,
    pub done: Sender<ImportAck>,
}

#[derive(Debug)]
pub(crate) enum ImportOp {
    /// Boxed: an `Ingest` is several times the size of a faction presence.
    Ingest(Box<Ingest>),
    FactionPresence(FactionPresence),
}

impl From<Ingest> for ImportOp {
    fn from(i: Ingest) -> ImportOp {
        ImportOp::Ingest(Box::new(i))
    }
}

/// Commodity metadata seen in a dump (fills in commodities missing from the seed list).
#[derive(Debug, Clone)]
pub(crate) struct CommodityHint {
    pub symbol: String,
    pub name: String,
    pub category: String,
    pub fdev_id: Option<i64>,
}

/// One row of the Spansh factions dump.
#[derive(Debug, Clone)]
pub(crate) struct FactionPresence {
    pub system_id64: u64,
    pub system_name: String,
    pub pos: Option<[f64; 3]>,
    pub faction: String,
    pub allegiance: Option<String>,
    pub government: Option<String>,
    pub controlling: bool,
    pub timestamp: i64,
}

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct ImportAck {
    pub stale_markets: u64,
    pub errors: u64,
    pub committed: bool,
}

/// State shared between the writer thread and the [`crate::GalaxyDb`] handles.
#[derive(Default)]
pub(crate) struct Shared {
    pub subscribers: Mutex<Vec<Sender<MarketUpdate>>>,
    pub commodities: RwLock<CommodityCache>,
    pub stations: RwLock<StationIndex>,
    pub ingested: AtomicU64,
    pub market_snapshots: AtomicU64,
    pub stale_markets: AtomicU64,
    pub commits: AtomicU64,
    pub write_errors: AtomicU64,
    /// Ingest items sent to the writer and not committed yet.
    pub queued: AtomicUsize,
    /// Rows in `price_history`, kept up to date by the writer: counting the table can take seconds once it holds
    /// a month of live prices. Only meaningful once `history_counted` (the writer counts once when it starts,
    /// before its first prune).
    pub history_rows: AtomicI64,
    pub history_counted: AtomicBool,
    /// The price index ([`PriceIndex`]): 0 ready, 1 being built, 2 unavailable; and since when it's being built.
    price_index: AtomicU8,
    price_index_since: AtomicI64,
    /// The writer connection's interrupt handle while it builds the price index, so that closing the database stops
    /// the build (SQLite rolls it back, and the next open builds it again) instead of waiting minutes for it.
    pub building: Mutex<Option<InterruptHandle>>,
    /// The last handle is gone: a price index build that hasn't started doesn't start. Set before `building` is
    /// locked, and read under that lock, so a build either sees it or is interrupted.
    pub closing: AtomicBool,
}

impl Shared {
    pub fn price_index(&self) -> PriceIndex {
        match self.price_index.load(Ordering::Acquire) {
            1 => PriceIndex::Preparing { since_unix: self.price_index_since.load(Ordering::Relaxed) },
            2 => PriceIndex::Unavailable,
            _ => PriceIndex::Ready,
        }
    }

    pub fn set_price_index(&self, state: PriceIndex) {
        let code = match state {
            PriceIndex::Ready => 0,
            PriceIndex::Preparing { since_unix } => {
                self.price_index_since.store(since_unix, Ordering::Relaxed);
                1
            }
            PriceIndex::Unavailable => 2,
        };
        self.price_index.store(code, Ordering::Release);
    }

    pub fn load_commodities(&self, conn: &Connection) -> Result<()> {
        let mut cache = CommodityCache::default();
        let mut stmt =
            conn.prepare("SELECT id, symbol, name, category, is_rare FROM commodities")?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                CommodityMeta {
                    symbol: r.get(1)?,
                    name: r.get(2)?,
                    category: r.get(3)?,
                    rare: r.get::<_, i64>(4)? != 0,
                },
            ))
        })?;
        for row in rows {
            let (id, meta) = row?;
            cache.insert(id, meta);
        }
        *self.commodities.write() = cache;
        Ok(())
    }
}

pub(crate) struct Writer {
    conn: Connection,
    rx: Receiver<WriterMsg>,
    ctx: Ctx,
}

/// Everything the apply functions need besides the transaction.
struct Ctx {
    shared: Arc<Shared>,
    opts: GalaxyOptions,
    last_prune: Option<Instant>,
    /// Stations written in the current transaction (refreshed in the index after commit).
    dirty: RefCell<Vec<i64>>,
    /// Price history rows written in the current transaction (added to the shared count after commit).
    history_added: Cell<i64>,
    /// The followed factions, whose systems' reports are kept by tick day (`following`).
    following: Following,
}

#[derive(Default)]
struct BatchOutcome {
    updates: Vec<MarketUpdate>,
    stale: u64,
    errors: u64,
}

impl Writer {
    pub fn new(
        conn: Connection,
        rx: Receiver<WriterMsg>,
        shared: Arc<Shared>,
        opts: GalaxyOptions,
    ) -> Writer {
        Writer {
            conn,
            rx,
            ctx: Ctx {
                shared,
                opts,
                last_prune: None,
                dirty: RefCell::new(Vec::new()),
                history_added: Cell::new(0),
                following: Following::default(),
            },
        }
    }

    pub fn run(mut self) {
        let interval = self.ctx.opts.commit_interval;
        let feed_interval = self.ctx.opts.feed_commit_interval.max(interval);
        let mut last_commit = Instant::now()
            .checked_sub(feed_interval)
            .unwrap_or_else(Instant::now);
        // Counted once, here, before anything changes the table; kept up to date from then on. Items queue meanwhile.
        match self.conn.query_row("SELECT COUNT(*) FROM price_history", [], |r| r.get::<_, i64>(0)) {
            Ok(n) => {
                self.ctx.shared.history_rows.fetch_add(n, Ordering::Relaxed);
                self.ctx.shared.history_counted.store(true, Ordering::Relaxed);
            }
            Err(e) => tracing::warn!(error = %e, "couldn't count the price history"),
        }
        self.ctx.maybe_prune(&mut self.conn);
        if matches!(self.ctx.shared.price_index(), PriceIndex::Preparing { .. }) {
            self.build_price_index();
        }
        loop {
            let Ok(first) = self.rx.recv() else { break };
            let mut weight = first.weight();
            let mut urgent = first.urgent();
            let mut can_wait = first.can_wait();
            let mut batch = vec![first];
            let mut disconnected = false;
            if !urgent {
                while weight < MAX_BATCH_ITEMS {
                    let deadline = (last_commit + if can_wait { feed_interval } else { interval }).max(Instant::now());
                    match self.rx.recv_deadline(deadline) {
                        Ok(m) => {
                            weight += m.weight();
                            urgent = m.urgent();
                            can_wait &= m.can_wait();
                            batch.push(m);
                            if urgent {
                                break;
                            }
                        }
                        Err(RecvTimeoutError::Timeout) => break,
                        Err(RecvTimeoutError::Disconnected) => {
                            disconnected = true;
                            break;
                        }
                    }
                }
            }
            let queued: usize = batch.iter().map(WriterMsg::queued).sum();
            self.process(batch);
            self.ctx.shared.queued.fetch_sub(queued, Ordering::Relaxed);
            last_commit = Instant::now();
            if disconnected {
                break;
            }
        }
        if let Err(e) = self.conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);") {
            tracing::debug!(error = %e, "final WAL checkpoint failed");
        }
        tracing::debug!("galaxy writer stopped");
    }

    /// Builds the price index on a database that holds prices without it (`schema::PRICE_INDEX`). It holds SQLite's
    /// write lock for as long as it reads the market table (minutes on a full database), so it runs here, where
    /// everything sent meanwhile simply waits in the channel and is committed afterwards; searches go on reading
    /// beside it. Closing the database interrupts it (`Inner::drop`); SQLite then rolls it back, as it does when the
    /// process ends mid-build, and the next open builds it again.
    fn build_price_index(&mut self) {
        let shared = &self.ctx.shared;
        {
            let mut building = shared.building.lock();
            if shared.closing.load(Ordering::SeqCst) {
                tracing::info!("not preparing the price index: the database is closing; the next start builds it");
                return;
            }
            *building = Some(self.conn.get_interrupt_handle());
        }
        tracing::info!("preparing the price index (once; minutes on a large database)");
        let started = Instant::now();
        let built = self.conn.execute_batch(crate::schema::PRICE_INDEX);
        *shared.building.lock() = None;
        let secs = started.elapsed().as_secs_f64();
        let queued = self.rx.len();
        match built {
            Ok(()) => {
                shared.set_price_index(PriceIndex::Ready);
                tracing::info!(secs, queued, "price index ready");
            }
            Err(rusqlite::Error::SqliteFailure(e, _)) if e.code == rusqlite::ErrorCode::OperationInterrupted => {
                tracing::info!(secs, queued, "price index build stopped by closing; the next start builds it again");
            }
            Err(e) => {
                shared.set_price_index(PriceIndex::Unavailable);
                tracing::warn!(error = %e, secs, queued, "couldn't build the price index; averages are found the slow way until the next start");
            }
        }
    }

    fn process(&mut self, batch: Vec<WriterMsg>) {
        let mut flushers = Vec::new();
        let mut checkpoints = Vec::new();
        let mut acks: Vec<(Sender<ImportAck>, ImportAck)> = Vec::new();
        // How many items of a counted message changed the database, added to its counter once committed.
        let mut counted: Vec<(Arc<AtomicU64>, u64)> = Vec::new();
        let mut outcome = BatchOutcome::default();
        let started = Instant::now();
        let committed = match self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
        {
            Ok(tx) => {
                for msg in batch {
                    match msg {
                        WriterMsg::Ingest {
                            items,
                            stored: counter,
                            notify_alerts,
                            cursor,
                            feed: _,
                        } => {
                            let mut stored = 0;
                            for item in items {
                                for it in item.expand() {
                                    self.ctx.shared.ingested.fetch_add(1, Ordering::Relaxed);
                                    stored += u64::from(self.ctx.apply_logged(&tx, &it, true, notify_alerts, &mut outcome));
                                }
                            }
                            if let Some(c) = cursor
                                && let Err(e) = self.ctx.save_cursor(&tx, &c)
                            {
                                outcome.errors += 1;
                                tracing::warn!(error = %e, log_id = c.log_id, seq = c.seq, "feed cursor update failed");
                            }
                            if let Some(c) = counter {
                                counted.push((c, stored));
                            }
                        }
                        WriterMsg::Import(b) => {
                            let mut local = BatchOutcome::default();
                            for h in &b.hints {
                                if let Err(e) = self.ctx.apply_hint(&tx, h) {
                                    tracing::warn!(error = %e, symbol = h.symbol, "commodity hint failed");
                                    local.errors += 1;
                                }
                            }
                            for op in &b.ops {
                                match op {
                                    ImportOp::Ingest(it) => {
                                        self.ctx.apply_logged(&tx, it, false, false, &mut local);
                                    }
                                    ImportOp::FactionPresence(f) => {
                                        if let Err(e) = self
                                            .ctx
                                            .savepoint(&tx, |c| c.apply_faction_presence(&tx, f))
                                        {
                                            tracing::warn!(error = %e, "faction presence failed");
                                            local.errors += 1;
                                        }
                                    }
                                }
                            }
                            acks.push((
                                b.done,
                                ImportAck {
                                    stale_markets: local.stale,
                                    errors: local.errors,
                                    committed: false,
                                },
                            ));
                            outcome.errors += local.errors;
                        }
                        WriterMsg::Flush(s) => flushers.push(s),
                        WriterMsg::Checkpoint(s) => checkpoints.push(s),
                        WriterMsg::Follow(names, tick_hour) => {
                            // A faction not followed before gets what's stored now; the set lives as long as the writer,
                            // so each start does it again, which changes nothing that's kept already.
                            for name in self.ctx.following.set(&names, tick_hour) {
                                match self.ctx.savepoint(&tx, |c| following::backfill(&tx, &c.following, &name)) {
                                    Ok(n) => tracing::debug!(faction = name, systems = n, "following a faction"),
                                    Err(e) => {
                                        outcome.errors += 1;
                                        tracing::warn!(error = %e, faction = name, "couldn't keep a followed faction's past");
                                    }
                                }
                            }
                        }
                    }
                }
                match tx.commit() {
                    Ok(()) => true,
                    Err(e) => {
                        tracing::error!(error = %e, "galaxy database commit failed");
                        false
                    }
                }
            }
            Err(e) => {
                tracing::error!(error = %e, "could not start a galaxy database transaction");
                false
            }
        };
        let shared = &self.ctx.shared;
        let mut dirty = std::mem::take(&mut *self.ctx.dirty.borrow_mut());
        let history_added = self.ctx.history_added.take();
        if committed {
            shared.commits.fetch_add(1, Ordering::Relaxed);
            for (c, n) in counted {
                c.fetch_add(n, Ordering::Relaxed);
            }
            shared.history_rows.fetch_add(history_added, Ordering::Relaxed);
            shared
                .stale_markets
                .fetch_add(outcome.stale, Ordering::Relaxed);
            shared
                .write_errors
                .fetch_add(outcome.errors, Ordering::Relaxed);
            if !dirty.is_empty() {
                dirty.sort_unstable();
                dirty.dedup();
                // Read first, then lock: searches wait for the write lock only while memory is updated.
                match StationIndex::read_entries(&self.conn, &dirty) {
                    Ok(entries) => shared.stations.write().apply(entries),
                    Err(e) => {
                        tracing::error!(error = %e, "station index refresh failed; reloading it");
                        match StationIndex::load(&self.conn) {
                            Ok(idx) => *shared.stations.write() = idx,
                            Err(e) => tracing::error!(error = %e, "station index reload failed"),
                        }
                    }
                }
            }
            self.ctx.publish(std::mem::take(&mut outcome.updates));
        } else {
            // Anything cached during the failed transaction (new commodity ids) may be gone.
            if let Err(e) = shared.load_commodities(&self.conn) {
                tracing::error!(error = %e, "could not reload commodities");
            }
        }
        let elapsed = started.elapsed();
        if elapsed > Duration::from_secs(2) {
            tracing::debug!(ms = elapsed.as_millis() as u64, "long galaxy transaction");
        }
        let checkpointed = !checkpoints.is_empty() && self.checkpoint();
        for f in flushers {
            let _ = f.send(());
        }
        for c in checkpoints {
            let _ = c.send(checkpointed);
        }
        for (done, mut ack) in acks {
            ack.committed = committed;
            let _ = done.send(ack);
        }
        self.ctx.maybe_prune(&mut self.conn);
    }

    /// `PRAGMA wal_checkpoint(TRUNCATE)`: the whole WAL into the database file, and the WAL emptied. False when it failed,
    /// or when a reader kept it from finishing (SQLite waits for readers for the busy timeout, then gives up and says so
    /// in its answer rather than as an error).
    fn checkpoint(&self) -> bool {
        match self.conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| r.get::<_, i64>(0)) {
            Ok(0) => true,
            Ok(_) => {
                tracing::info!("WAL checkpoint held up by a reader; the next one catches up");
                false
            }
            Err(e) => {
                tracing::warn!(error = %e, "WAL checkpoint failed");
                false
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Station rows
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
struct StationRow {
    market_id: i64,
    system_id64: Option<i64>,
    system_name: String,
    system_name_lower: String,
    name: String,
    kind: Option<String>,
    dist_ls: Option<f64>,
    max_pad: i64,
    is_planetary: bool,
    is_carrier: bool,
    is_settlement: bool,
    services: i64,
    mat_trader: i64,
    tech_broker: i64,
    economy: Option<String>,
    second_economy: Option<String>,
    economies: Option<String>,
    faction: Option<String>,
    faction_state: Option<String>,
    government: Option<String>,
    allegiance: Option<String>,
    carrier_access: Option<String>,
    pos: Option<[f64; 3]>,
    updated: i64,
    market_updated: i64,
    n_commodities: i64,
    prohibited: Option<String>,
    /// The market report since which the price history has every change at this market (see the schema).
    history_since: Option<i64>,
    /// The report this version stored with `history_since` (see the schema).
    history_at: Option<i64>,
    /// When `carrier_access` was last reported (unix seconds); `None` on legacy rows.
    carrier_access_updated: Option<i64>,
}

const STATION_ROW_COLS: &str = "market_id, system_id64, system_name, system_name_lower, name, type, dist_ls, max_pad, \
     is_planetary, is_carrier, is_odyssey_settlement, services, mat_trader, tech_broker, economy, second_economy, \
     economies, faction, faction_state, government, allegiance, carrier_access, x, y, z, updated, market_updated, \
     n_commodities, prohibited, history_since, history_at, carrier_access_updated";

fn opt_pos(x: Option<f64>, y: Option<f64>, z: Option<f64>) -> Option<[f64; 3]> {
    Some([x?, y?, z?])
}

impl StationRow {
    fn new(market_id: i64, name: &str, system_name: &str) -> StationRow {
        StationRow {
            market_id,
            system_id64: None,
            system_name: system_name.to_string(),
            system_name_lower: system_name.to_lowercase(),
            name: name.to_string(),
            kind: None,
            dist_ls: None,
            max_pad: 0,
            is_planetary: false,
            is_carrier: false,
            is_settlement: false,
            services: 0,
            mat_trader: 0,
            tech_broker: 0,
            economy: None,
            second_economy: None,
            economies: None,
            faction: None,
            faction_state: None,
            government: None,
            allegiance: None,
            carrier_access: None,
            pos: None,
            updated: 0,
            market_updated: 0,
            n_commodities: 0,
            prohibited: None,
            history_since: None,
            history_at: None,
            carrier_access_updated: None,
        }
    }

    fn load(tx: &Transaction, market_id: i64) -> Result<Option<StationRow>> {
        let sql = format!("SELECT {STATION_ROW_COLS} FROM stations WHERE market_id = ?1");
        let row = tx
            .prepare_cached(&sql)?
            .query_row([market_id], |r| {
                Ok(StationRow {
                    market_id: r.get(0)?,
                    system_id64: r.get(1)?,
                    system_name: r.get(2)?,
                    system_name_lower: r.get(3)?,
                    name: r.get(4)?,
                    kind: r.get(5)?,
                    dist_ls: r.get(6)?,
                    max_pad: r.get(7)?,
                    is_planetary: r.get::<_, i64>(8)? != 0,
                    is_carrier: r.get::<_, i64>(9)? != 0,
                    is_settlement: r.get::<_, i64>(10)? != 0,
                    services: r.get(11)?,
                    mat_trader: r.get(12)?,
                    tech_broker: r.get(13)?,
                    economy: r.get(14)?,
                    second_economy: r.get(15)?,
                    economies: r.get(16)?,
                    faction: r.get(17)?,
                    faction_state: r.get(18)?,
                    government: r.get(19)?,
                    allegiance: r.get(20)?,
                    carrier_access: r.get(21)?,
                    pos: opt_pos(r.get(22)?, r.get(23)?, r.get(24)?),
                    updated: r.get(25)?,
                    market_updated: r.get(26)?,
                    n_commodities: r.get(27)?,
                    prohibited: r.get(28)?,
                    history_since: r.get(29)?,
                    history_at: r.get(30)?,
                    carrier_access_updated: r.get(31)?,
                })
            })
            .optional()?;
        Ok(row)
    }

    /// Inserts or updates the row and marks it for the in-memory index refresh.
    fn save(
        &self,
        tx: &Transaction,
        previous: Option<&StationRow>,
        dirty: &mut Vec<i64>,
    ) -> Result<()> {
        let (x, y, z) = match self.pos {
            Some([x, y, z]) => (Some(x), Some(y), Some(z)),
            None => (None, None, None),
        };
        let sql = if previous.is_some() {
            "UPDATE stations SET system_id64 = ?2, system_name = ?3, system_name_lower = ?4, name = ?5, type = ?6, \
             dist_ls = ?7, max_pad = ?8, is_planetary = ?9, is_carrier = ?10, is_odyssey_settlement = ?11, \
             services = ?12, mat_trader = ?13, tech_broker = ?14, economy = ?15, second_economy = ?16, \
             economies = ?17, faction = ?18, faction_state = ?19, government = ?20, allegiance = ?21, \
             carrier_access = ?22, x = ?23, y = ?24, z = ?25, updated = ?26, market_updated = ?27, \
             n_commodities = ?28, prohibited = ?29, history_since = ?30, history_at = ?31, carrier_access_updated = ?32 WHERE market_id = ?1"
                .to_string()
        } else {
            format!(
                "INSERT INTO stations ({STATION_ROW_COLS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, \
                 ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25, ?26, ?27, ?28, ?29, ?30, ?31, ?32)"
            )
        };
        tx.prepare_cached(&sql)?.execute(params![
            self.market_id,
            self.system_id64,
            self.system_name,
            self.system_name_lower,
            self.name,
            self.kind,
            self.dist_ls,
            self.max_pad,
            self.is_planetary as i64,
            self.is_carrier as i64,
            self.is_settlement as i64,
            self.services,
            self.mat_trader,
            self.tech_broker,
            self.economy,
            self.second_economy,
            self.economies,
            self.faction,
            self.faction_state,
            self.government,
            self.allegiance,
            self.carrier_access,
            x,
            y,
            z,
            self.updated,
            self.market_updated,
            self.n_commodities,
            self.prohibited,
            self.history_since,
            self.history_at,
            self.carrier_access_updated,
        ])?;
        dirty.push(self.market_id);
        Ok(())
    }

    /// Updates `carrier_access` when `incoming` is non-empty and `ts` is at least as new as the stored access.
    fn apply_carrier_access(&mut self, incoming: Option<&str>, ts: i64, existing: Option<&StationRow>) -> bool {
        let Some(a) = incoming.map(str::trim).filter(|a| !a.is_empty()) else {
            return false;
        };
        let prev_ts = existing.or(Some(&*self)).and_then(|e| {
            e.carrier_access.as_ref()?;
            Some(e.carrier_access_updated.unwrap_or(if e.market_updated > 0 { e.market_updated } else { e.updated }))
        });
        if prev_ts.is_none_or(|p| ts >= p) {
            let changed = self.carrier_access.as_deref() != Some(a) || self.carrier_access_updated != Some(ts);
            self.carrier_access = Some(a.to_string());
            self.carrier_access_updated = Some(ts);
            return changed;
        }
        false
    }

    fn apply_type(&mut self, raw: &str) {
        let Some(kind) = StationKind::parse(raw) else {
            return;
        };
        self.kind = StationKind::display_for(raw);
        if kind != StationKind::Other {
            self.is_carrier = kind.is_carrier();
            self.is_planetary = kind.is_planetary();
            self.is_settlement = kind.is_settlement();
        }
        if self.max_pad == 0
            && let Some(p) = kind.default_max_pad()
        {
            self.max_pad = p.code();
        }
    }

    /// `economies` sorted highest proportion first.
    fn set_economies(&mut self, economies: &[(String, f64)], primary: Option<&str>) {
        if let Some(p) = primary.or_else(|| economies.first().map(|(n, _)| n.as_str())) {
            self.economy = Some(p.to_string());
            self.second_economy = economies
                .iter()
                .map(|(n, _)| n)
                .find(|n| n.as_str() != p)
                .cloned();
        }
        if !economies.is_empty() {
            let map: serde_json::Map<String, serde_json::Value> = economies
                .iter()
                .map(|(n, p)| (n.clone(), serde_json::json!(p)))
                .collect();
            self.economies = Some(serde_json::Value::Object(map).to_string());
        }
    }

    fn recompute_traders(&mut self) {
        let svc = Services(self.services as u64);
        self.mat_trader = if svc.contains(Services::MATERIAL_TRADER) {
            MaterialTrader::infer(self.economy.as_deref(), self.second_economy.as_deref())
                .map_or(0, MaterialTrader::code)
        } else {
            0
        };
        self.tech_broker = if svc.contains(Services::TECH_BROKER) {
            TechBroker::infer(self.economy.as_deref(), self.second_economy.as_deref()).code()
        } else {
            0
        };
    }

    fn set_system(&mut self, id: Option<i64>, name: &str, pos: Option<[f64; 3]>) {
        self.system_id64 = id;
        if !name.is_empty() {
            self.system_name = name.to_string();
            self.system_name_lower = name.to_lowercase();
        }
        self.pos = pos;
    }
}

fn system_rtree_set(tx: &Transaction, id64: i64, pos: [f64; 3]) -> Result<()> {
    tx.prepare_cached(
        "INSERT OR REPLACE INTO systems_rtree (id, min_x, max_x, min_y, max_y, min_z, max_z) \
         VALUES (?1, ?2, ?2, ?3, ?3, ?4, ?4)",
    )?
    .execute(params![id64, pos[0], pos[1], pos[2]])?;
    Ok(())
}

/// (id64, name, position) of a stored system.
type SystemRef = (i64, String, Option<[f64; 3]>);

/// Most plausible system for a name: one with a known position, most recently updated.
fn resolve_system(tx: &Transaction, name_lower: &str) -> Result<Option<SystemRef>> {
    let row = tx
        .prepare_cached(
            "SELECT id64, name, x, y, z FROM systems WHERE name_lower = ?1 ORDER BY (x IS NULL), updated DESC LIMIT 1",
        )?
        .query_row([name_lower], |r| Ok((r.get(0)?, r.get(1)?, opt_pos(r.get(2)?, r.get(3)?, r.get(4)?))))
        .optional()?;
    Ok(row)
}

/// Name and position of a system; creates a position-less placeholder when it is unknown and a name is given.
fn ensure_system(
    tx: &Transaction,
    id64: i64,
    name: Option<&str>,
    dirty: &mut Vec<i64>,
) -> Result<(String, Option<[f64; 3]>)> {
    let row: Option<(String, Option<[f64; 3]>)> = tx
        .prepare_cached("SELECT name, x, y, z FROM systems WHERE id64 = ?1")?
        .query_row([id64], |r| {
            Ok((r.get(0)?, opt_pos(r.get(1)?, r.get(2)?, r.get(3)?)))
        })
        .optional()?;
    if let Some(r) = row {
        return Ok(r);
    }
    let Some(name) = name.map(str::trim).filter(|n| !n.is_empty()) else {
        return Ok((String::new(), None));
    };
    let lower = name.to_lowercase();
    tx.prepare_cached(
        "INSERT INTO systems (id64, name, name_lower, updated) VALUES (?1, ?2, ?3, 0)",
    )?
    .execute(params![id64, name, lower])?;
    link_unlinked_stations(tx, id64, &lower, None, dirty)?;
    Ok((name.to_string(), None))
}

/// Stations that were waiting for this system (market data arrived before the system) get linked.
fn link_unlinked_stations(
    tx: &Transaction,
    id64: i64,
    name_lower: &str,
    pos: Option<[f64; 3]>,
    dirty: &mut Vec<i64>,
) -> Result<()> {
    let ids: Vec<i64> = tx
        .prepare_cached(
            "SELECT market_id FROM stations WHERE system_id64 IS NULL AND system_name_lower = ?1",
        )?
        .query_map([name_lower], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    if ids.is_empty() {
        return Ok(());
    }
    let (x, y, z) = split_pos(pos);
    tx.prepare_cached(
        "UPDATE stations SET system_id64 = ?1, x = ?2, y = ?3, z = ?4 WHERE system_id64 IS NULL AND system_name_lower = ?5",
    )?
    .execute(params![id64, x, y, z, name_lower])?;
    dirty.extend(ids);
    Ok(())
}

/// Propagates a system's (new) position and name to its stations.
fn refresh_linked_stations(
    tx: &Transaction,
    id64: i64,
    name: &str,
    pos: Option<[f64; 3]>,
    dirty: &mut Vec<i64>,
) -> Result<()> {
    let ids: Vec<i64> = tx
        .prepare_cached("SELECT market_id FROM stations WHERE system_id64 = ?1")?
        .query_map([id64], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    if ids.is_empty() {
        return Ok(());
    }
    let (x, y, z) = split_pos(pos);
    tx.prepare_cached(
        "UPDATE stations SET x = ?2, y = ?3, z = ?4, system_name = ?5, system_name_lower = ?6 WHERE system_id64 = ?1",
    )?
    .execute(params![id64, x, y, z, name, name.to_lowercase()])?;
    dirty.extend(ids);
    Ok(())
}

fn split_pos(pos: Option<[f64; 3]>) -> (Option<f64>, Option<f64>, Option<f64>) {
    match pos {
        Some([x, y, z]) => (Some(x), Some(y), Some(z)),
        None => (None, None, None),
    }
}

fn json_list(v: &[String]) -> Option<String> {
    (!v.is_empty()).then(|| serde_json::to_string(v).unwrap_or_default())
}

/// Replaces a system's conflicts along with its factions. `None` (a report without the game's list, such as a Spansh
/// dump) forgets them, since the stored conflicts no longer go with the stored faction states.
fn replace_conflicts(tx: &Transaction, id64: i64, conflicts: Option<&[ConflictUpdate]>, ts: i64) -> Result<()> {
    tx.prepare_cached("DELETE FROM system_conflicts WHERE system_id64 = ?1")?.execute([id64])?;
    tx.prepare_cached("UPDATE systems SET conflicts_updated = ?2 WHERE id64 = ?1")?.execute(params![id64, conflicts.map(|_| ts)])?;
    let mut ins = tx.prepare_cached(
        "INSERT OR REPLACE INTO system_conflicts (system_id64, faction1, faction2, kind, status, stake1, stake2, won1, won2, updated) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
    )?;
    for c in conflicts.into_iter().flatten() {
        let [a, b] = &c.sides;
        let (fa, fb) = (a.faction.trim(), b.faction.trim());
        if fa.is_empty() || fb.is_empty() || fa == fb {
            continue;
        }
        ins.execute(params![id64, fa, fb, c.kind.token(), c.status.token(), a.stake, b.stake, a.won_days, b.won_days, ts])?;
    }
    Ok(())
}

/// What a market row says, without when: buy, sell, mean, stock and its bracket, demand and its bracket.
type RowValues = (i64, i64, i64, i64, Option<i64>, i64, Option<i64>);

fn price_changed(old: i64, new: i64, min_rel: f64) -> bool {
    if old == new {
        return false;
    }
    if min_rel <= 0.0 {
        return true;
    }
    let base = old.max(new).max(1) as f64;
    ((new - old).abs() as f64 / base) >= min_rel
}

// ---------------------------------------------------------------------------------------------
// Apply
// ---------------------------------------------------------------------------------------------

impl Ctx {
    /// Applies one item inside a savepoint, so a failing statement can't leave it half-applied. Returns whether it
    /// changed the database.
    fn apply_logged(
        &self,
        tx: &Transaction,
        item: &Ingest,
        record_history: bool,
        notify_alerts: bool,
        out: &mut BatchOutcome,
    ) -> bool {
        match self.savepoint(tx, |ctx| ctx.apply_item(tx, item, record_history, notify_alerts, out)) {
            Ok(stored) => stored,
            Err(e) => {
                out.errors += 1;
                tracing::warn!(error = %e, "galaxy ingest failed");
                false
            }
        }
    }

    fn save_cursor(&self, tx: &Transaction, c: &FeedCursor) -> Result<()> {
        let seq = i64::try_from(c.seq).unwrap_or(i64::MAX);
        tx.prepare_cached(
            "INSERT INTO feed_cursors (log_id, seq, entry_hash, updated) VALUES (?1, ?2, ?3, ?4) \
             ON CONFLICT(log_id) DO UPDATE SET seq = excluded.seq, entry_hash = excluded.entry_hash, updated = excluded.updated \
             WHERE excluded.seq > feed_cursors.seq",
        )?
        .execute(params![c.log_id, seq, c.entry_hash.as_slice(), c.updated])?;
        Ok(())
    }

    fn savepoint<T>(&self, tx: &Transaction, f: impl FnOnce(&Ctx) -> Result<T>) -> Result<T> {
        tx.prepare_cached("SAVEPOINT item")?.execute([])?;
        let history_before = self.history_added.get();
        match f(self) {
            Ok(v) => {
                tx.prepare_cached("RELEASE item")?.execute([])?;
                Ok(v)
            }
            Err(e) => {
                tx.execute_batch("ROLLBACK TO item; RELEASE item;")?;
                self.history_added.set(history_before);
                // a commodity created inside the rolled-back part is gone again
                self.shared.load_commodities(tx)?;
                Err(e)
            }
        }
    }

    /// Applies one item; returns whether it changed the database (a market older than the stored one, a body it
    /// doesn't keep, or a report that changes nothing don't).
    fn apply_item(
        &self,
        tx: &Transaction,
        item: &Ingest,
        record_history: bool,
        notify_alerts: bool,
        out: &mut BatchOutcome,
    ) -> Result<bool> {
        match item {
            Ingest::Market(m) => match self.apply_market(tx, m, record_history) {
                Ok(MarketResult::Stored(u)) => {
                    self.shared.market_snapshots.fetch_add(1, Ordering::Relaxed);
                    if notify_alerts {
                        out.updates.push(u);
                    }
                    Ok(true)
                }
                Ok(MarketResult::Stale) => {
                    out.stale += 1;
                    Ok(false)
                }
                Ok(MarketResult::Ignored) => Ok(false),
                Err(e) => Err(e),
            },
            Ingest::CarrierOrder(o) => self.apply_carrier_order(tx, o),
            Ingest::System(s) => self.apply_system(tx, s),
            Ingest::Station(s) => self.apply_station(tx, s),
            Ingest::RingSignals(r) => self.apply_rings(tx, r),
            Ingest::Body(b) => self.apply_body(tx, b),
            Ingest::Raw(_) => Ok(false), // expanded before we get here
        }
    }

    /// Merges one observation of a planet or moon into its row (created only for what
    /// [`bodies::admits`] keeps); writes only when something changed, and says whether it did.
    fn apply_body(&self, tx: &Transaction, u: &BodyUpdate) -> Result<bool> {
        if u.system_id64 <= 1 || u.system_id64 > i64::MAX as u64 {
            return Ok(false);
        }
        let existing = bodies::load(tx, u.system_id64, u.body_id)?;
        let mut row = match &existing {
            Some(r) => r.clone(),
            None if bodies::admits(u, self.opts.all_eddn_bodies) => BodyInfo {
                system_id64: u.system_id64,
                body_id: u.body_id,
                ..BodyInfo::default()
            },
            None => return Ok(false),
        };
        bodies::merge(&mut row, u);
        let changed = existing.as_ref() != Some(&row);
        if changed {
            bodies::save(tx, &row)?;
        }
        Ok(changed)
    }

    fn commodity_id(&self, tx: &Transaction, symbol: &str) -> Result<i64> {
        if let Some(id) = self.shared.commodities.read().id_by_symbol(symbol) {
            return Ok(id);
        }
        self.insert_commodity(tx, symbol, &fallback_name(symbol), "", None)
    }

    fn insert_commodity(
        &self,
        tx: &Transaction,
        symbol: &str,
        name: &str,
        category: &str,
        fdev_id: Option<i64>,
    ) -> Result<i64> {
        tx.prepare_cached("INSERT OR IGNORE INTO commodities (symbol, name, category, fdev_id) VALUES (?1, ?2, ?3, ?4)")?
            .execute(params![symbol, name, category, fdev_id])?;
        let id: i64 = tx
            .prepare_cached("SELECT id FROM commodities WHERE symbol = ?1")?
            .query_row([symbol], |r| r.get(0))?;
        tracing::debug!(symbol, name, id, "new commodity");
        self.shared.commodities.write().insert(
            id,
            CommodityMeta {
                symbol: symbol.to_string(),
                name: name.to_string(),
                category: category.to_string(),
                rare: false,
            },
        );
        Ok(id)
    }

    fn apply_hint(&self, tx: &Transaction, h: &CommodityHint) -> Result<()> {
        let symbol = normalize_symbol(&h.symbol);
        if symbol.is_empty()
            || self
                .shared
                .commodities
                .read()
                .id_by_symbol(&symbol)
                .is_some()
        {
            return Ok(());
        }
        let name = if h.name.trim().is_empty() {
            fallback_name(&symbol)
        } else {
            h.name.trim().to_string()
        };
        self.insert_commodity(tx, &symbol, &name, h.category.trim(), h.fdev_id)?;
        Ok(())
    }

    fn apply_market(
        &self,
        tx: &Transaction,
        m: &MarketSnapshot,
        live: bool,
    ) -> Result<MarketResult> {
        if m.market_id == 0 || m.market_id > i64::MAX as u64 || m.station_name.trim().is_empty() {
            return Ok(MarketResult::Ignored);
        }
        let mid = m.market_id as i64;
        let existing = StationRow::load(tx, mid)?;
        if let Some(e) = &existing
            && e.market_updated > 0
            && e.market_updated >= m.timestamp
        {
            return Ok(MarketResult::Stale);
        }
        let name = clean_station_name(&m.station_name);
        let mut row = existing
            .clone()
            .unwrap_or_else(|| StationRow::new(mid, &name, &m.system_name));
        row.name = name;
        let sys_lower = m.system_name.trim().to_lowercase();
        let same_system = existing
            .as_ref()
            .is_some_and(|e| e.system_id64.is_some() && e.system_name_lower == sys_lower);
        if !same_system && !sys_lower.is_empty() {
            match resolve_system(tx, &sys_lower)? {
                Some((id, name, pos)) => row.set_system(Some(id), &name, pos),
                None => row.set_system(None, m.system_name.trim(), None),
            }
        }
        if let Some(t) = &m.station_type {
            row.apply_type(t);
        }
        row.apply_carrier_access(m.carrier_docking_access.as_deref(), m.timestamp, existing.as_ref());
        if let Some(p) = &m.prohibited {
            row.prohibited = Some(serde_json::to_string(p).unwrap_or_default());
        }
        if let Some(e) = &m.economies
            && !e.is_empty()
        {
            row.set_economies(e, None);
        }
        row.market_updated = m.timestamp;

        let history = live
            && self.opts.price_history
            && existing.as_ref().is_some_and(|e| e.n_commodities > 0);
        // Since when the history has every change here, for fleet carriers only: theirs is the "since when" the
        // Market page tells, and a station's rows that aren't for sale (limpets) come and go with whoever sent the
        // report. Compared with the last report, it goes on from where it began, if this version stored that report
        // too (`history_at`: an older one stores reports without first appearances and leaves both columns alone);
        // otherwise, or for a market stored before this was kept, from that last report. A market seen for the first
        // time, or replaced without comparing (an import), starts afresh with this report.
        let follow = self.opts.price_history && row.is_carrier;
        row.history_since = match &existing {
            Some(e) if history && follow => match e.history_since {
                Some(since) if e.history_at == Some(e.market_updated) => Some(since),
                _ => Some(e.market_updated),
            },
            _ if follow => Some(m.timestamp),
            _ => None,
        };
        row.history_at = row.history_since.map(|_| m.timestamp);
        // The market as stored: only what differs is written (see `ROW_REFRESH_SECS`).
        let mut old: FxHashMap<i64, (RowValues, i64)> = FxHashMap::default();
        if existing.is_some() {
            let mut stmt = tx.prepare_cached(
                "SELECT commodity_id, buy, sell, mean, stock, stock_bracket, demand, demand_bracket, updated \
                 FROM market WHERE market_id = ?1",
            )?;
            let rows = stmt.query_map([mid], |r| {
                let values = (r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?);
                Ok((r.get::<_, i64>(0)?, (values, r.get(8)?)))
            })?;
            for r in rows {
                let (cid, v) = r?;
                old.insert(cid, v);
            }
        }
        // When the stored prices were last reported (a row's own `updated` may be older).
        let last_report = existing.as_ref().map_or(0, |e| e.market_updated);

        let mut n = 0i64;
        {
            let mut ins = tx.prepare_cached(
                "INSERT OR REPLACE INTO market (market_id, commodity_id, buy, sell, mean, stock, stock_bracket, demand, \
                 demand_bracket, updated) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            )?;
            let mut hist_old = tx.prepare_cached(
                "INSERT OR IGNORE INTO price_history (market_id, commodity_id, ts, buy, sell) VALUES (?1, ?2, ?3, ?4, ?5)",
            )?;
            // A new point, or the prices of one already stored for that snapshot (not counted as a new row).
            let mut hist_new = tx.prepare_cached(
                "INSERT OR IGNORE INTO price_history (market_id, commodity_id, ts, buy, sell) VALUES (?1, ?2, ?3, ?4, ?5)",
            )?;
            let mut hist_set = tx.prepare_cached(
                "UPDATE price_history SET buy = ?4, sell = ?5 WHERE market_id = ?1 AND commodity_id = ?2 AND ts = ?3",
            )?;
            let mut seen = rustc_hash::FxHashSet::default();
            for it in &m.items {
                if it.symbol.is_empty() {
                    continue;
                }
                let cid = self.commodity_id(tx, &it.symbol)?;
                if !seen.insert(cid) {
                    continue; // duplicate entry in one snapshot: first one wins
                }
                let now: RowValues = (
                    it.buy,
                    it.sell,
                    it.mean,
                    it.stock,
                    it.stock_bracket.map(i64::from),
                    crate::schema::real_demand(it.demand, it.demand_bracket),
                    it.demand_bracket.map(i64::from),
                );
                // Taken out of `old`: what is left there afterwards is no longer on the market.
                let was = old.remove(&cid);
                if !was.is_some_and(|(v, updated)| v == now && m.timestamp.saturating_sub(updated) < ROW_REFRESH_SECS) {
                    ins.execute(params![mid, cid, now.0, now.1, now.2, now.3, now.4, now.5, now.6, m.timestamp])?;
                }
                n += 1;
                // A change: the price before it (at its report) and this one. New on a carrier's market reported
                // before (a new order): its last report, without it (0, 0), and this one.
                let before = match was {
                    _ if !history => None,
                    Some(((ob, os, ..), _)) => {
                        let min = self.opts.price_history_min_change;
                        (price_changed(ob, it.buy, min) || price_changed(os, it.sell, min)).then_some((last_report, ob, os))
                    }
                    None => (follow && (it.buy > 0 || it.sell > 0)).then_some((last_report, 0, 0)),
                };
                if let Some((ou, ob, os)) = before {
                    let mut rows = hist_old.execute(params![mid, cid, ou, ob, os])?;
                    let point = params![mid, cid, m.timestamp, it.buy, it.sell];
                    match hist_new.execute(point)? {
                        0 => _ = hist_set.execute(point)?,
                        n => rows += n,
                    }
                    self.history_added.set(self.history_added.get() + rows as i64);
                }
            }
        }
        for cid in old.keys() {
            tx.prepare_cached("DELETE FROM market WHERE market_id = ?1 AND commodity_id = ?2")?
                .execute([mid, *cid])?;
        }
        row.n_commodities = n;
        row.recompute_traders();
        row.save(tx, existing.as_ref(), &mut self.dirty.borrow_mut())?;
        Ok(MarketResult::Stored(MarketUpdate {
            market_id: m.market_id,
            station: row.name.clone(),
            system: row.system_name.clone(),
            system_id64: row.system_id64.map(|i| i as u64),
            pos: row.pos,
            commodities: n as usize,
            updated_unix: m.timestamp,
            is_carrier: row.is_carrier,
            source: m.source,
        }))
    }

    /// Applies one non-black-market `CarrierTradeOrder` from the commander's own journal to the local `market` table
    /// (never sent to EDDN). Updates or removes that single commodity row and refreshes `n_commodities`.
    fn apply_carrier_order(&self, tx: &Transaction, o: &CarrierOrderUpdate) -> Result<bool> {
        if o.market_id == 0 || o.market_id > i64::MAX as u64 || o.symbol.is_empty() {
            return Ok(false);
        }
        let mid = o.market_id as i64;
        let Some(existing) = StationRow::load(tx, mid)? else {
            return Ok(false);
        };
        if o.timestamp < existing.market_updated {
            return Ok(false);
        }
        let cid = self.commodity_id(tx, &o.symbol)?;
        let row_updated: Option<i64> = tx
            .prepare_cached("SELECT updated FROM market WHERE market_id = ?1 AND commodity_id = ?2")?
            .query_row([mid, cid], |r| r.get(0))
            .optional()?;
        if let Some(ts) = row_updated
            && o.timestamp < ts
        {
            return Ok(false);
        }
        if o.cancel || (o.buy <= 0 && o.sell <= 0) || (o.stock <= 0 && o.demand <= 0) {
            let deleted = tx
                .prepare_cached("DELETE FROM market WHERE market_id = ?1 AND commodity_id = ?2")?
                .execute([mid, cid])?;
            if deleted == 0 {
                return Ok(false);
            }
        } else {
            let stock_bracket = if o.stock > 0 { Some(2i64) } else { Some(0i64) };
            let demand_bracket = if o.demand > 0 { Some(2i64) } else { Some(0i64) };
            tx.prepare_cached(
                "INSERT OR REPLACE INTO market (market_id, commodity_id, buy, sell, mean, stock, stock_bracket, demand, \
                 demand_bracket, updated) VALUES (?1, ?2, ?3, ?4, 0, ?5, ?6, ?7, ?8, ?9)",
            )?
            .execute(params![mid, cid, o.buy, o.sell, o.stock, stock_bracket, o.demand, demand_bracket, o.timestamp])?;
        }
        let n: i64 = tx
            .prepare_cached("SELECT COUNT(*) FROM market WHERE market_id = ?1")?
            .query_row([mid], |r| r.get(0))?;
        let mut row = existing.clone();
        row.n_commodities = n;
        row.market_updated = row.market_updated.max(o.timestamp);
        row.save(tx, Some(&existing), &mut self.dirty.borrow_mut())?;
        Ok(true)
    }

    /// Adds or updates a system; returns whether anything changed (a new system, its name or position, or newer
    /// state).
    fn apply_system(&self, tx: &Transaction, s: &SystemUpdate) -> Result<bool> {
        let name = s.name.trim();
        if s.id64 <= 1 || s.id64 > i64::MAX as u64 || name.is_empty() {
            return Ok(false);
        }
        let mut changed = false;
        let id = s.id64 as i64;
        let lower = name.to_lowercase();
        let existing: Option<(String, Option<[f64; 3]>, i64)> = tx
            .prepare_cached("SELECT name, x, y, z, updated FROM systems WHERE id64 = ?1")?
            .query_row([id], |r| {
                Ok((
                    r.get(0)?,
                    opt_pos(r.get(1)?, r.get(2)?, r.get(3)?),
                    r.get(4)?,
                ))
            })
            .optional()?;
        let details_newer = match &existing {
            None => true,
            Some((_, _, updated)) if *updated == 0 => true,
            // An EDDN or journal arrival carries Conflicts[] and Happiness, which Spansh strips from the same timestamp.
            Some((_, _, updated)) if s.source == Source::Spansh => s.timestamp > *updated,
            Some((_, _, updated)) => s.timestamp >= *updated,
        };
        match &existing {
            None => {
                changed = true;
                let (x, y, z) = split_pos(s.pos);
                tx.prepare_cached("INSERT INTO systems (id64, name, name_lower, x, y, z, updated) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0)")?
                    .execute(params![id, name, lower, x, y, z])?;
                if let Some(p) = s.pos {
                    system_rtree_set(tx, id, p)?;
                }
                link_unlinked_stations(tx, id, &lower, s.pos, &mut self.dirty.borrow_mut())?;
                refresh_linked_stations(tx, id, name, s.pos, &mut self.dirty.borrow_mut())?;
            }
            Some((old_name, old_pos, _)) => {
                let new_pos = s.pos.or(*old_pos);
                let pos_changed = new_pos != *old_pos;
                if old_name != name || pos_changed {
                    changed = true;
                    let (x, y, z) = split_pos(new_pos);
                    tx.prepare_cached("UPDATE systems SET name = ?2, name_lower = ?3, x = ?4, y = ?5, z = ?6 WHERE id64 = ?1")?
                        .execute(params![id, name, lower, x, y, z])?;
                    if let Some(p) = new_pos
                        && pos_changed
                    {
                        system_rtree_set(tx, id, p)?;
                    }
                    if old_name.to_lowercase() != lower {
                        link_unlinked_stations(
                            tx,
                            id,
                            &lower,
                            new_pos,
                            &mut self.dirty.borrow_mut(),
                        )?;
                    }
                    refresh_linked_stations(tx, id, name, new_pos, &mut self.dirty.borrow_mut())?;
                }
            }
        }
        if let Some(d) = &s.details
            && details_newer
        {
            changed = true;
            tx.prepare_cached(
                "UPDATE systems SET population = ?2, allegiance = ?3, government = ?4, economy = ?5, second_economy = ?6, \
                 security = ?7, controlling_faction = ?8, controlling_faction_state = ?9, controlling_power = ?10, \
                 powerplay_state = ?11, powers = ?12, updated = ?13 WHERE id64 = ?1",
            )?
            .execute(params![
                id,
                d.population.map(|p| p.min(i64::MAX as u64) as i64),
                d.allegiance,
                d.government,
                d.economy,
                d.second_economy,
                d.security,
                d.controlling_faction,
                d.controlling_faction_state,
                d.controlling_power,
                d.powerplay_state,
                json_list(&d.powers),
                s.timestamp
            ])?;
            if let Some(factions) = &d.factions {
                // The commander's own report, or EDDN's copy of it (the same time) arriving after it, which mustn't make
                // it someone else's.
                let own = s.source == Source::Journal
                    || tx
                        .prepare_cached("SELECT 1 FROM system_factions WHERE system_id64 = ?1 AND updated = ?2 AND own = 1")?
                        .exists(params![id, s.timestamp])?;
                tx.prepare_cached("DELETE FROM system_factions WHERE system_id64 = ?1")?
                    .execute([id])?;
                let mut ins = tx.prepare_cached(
                    "INSERT OR REPLACE INTO system_factions (system_id64, faction, influence, state, government, allegiance, \
                     happiness, active_states, pending_states, recovering_states, updated, own) \
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                )?;
                for f in factions {
                    if f.name.trim().is_empty() {
                        continue;
                    }
                    ins.execute(params![
                        id,
                        f.name.trim(),
                        f.influence,
                        f.state,
                        f.government,
                        f.allegiance,
                        f.happiness,
                        json_list(&f.active_states),
                        json_list(&f.pending_states),
                        json_list(&f.recovering_states),
                        s.timestamp,
                        i64::from(own)
                    ])?;
                }
            }
            if d.factions.is_some() || d.conflicts.is_some() {
                replace_conflicts(tx, id, d.conflicts.as_deref(), s.timestamp)?;
            }
        }
        // A followed faction's systems keep each tick day's last report, an older one than the stored too when its day
        // has none; any other system keeps nothing (`following`).
        if let Some(d) = &s.details
            && let Some(factions) = &d.factions
        {
            following::keep_report(tx, &self.following, id, s.timestamp, s.source == Source::Journal, factions, d.conflicts.as_deref())?;
        }
        Ok(changed)
    }

    /// Adds or updates a station's details; returns whether anything changed.
    fn apply_station(&self, tx: &Transaction, st: &StationUpdate) -> Result<bool> {
        if st.market_id == 0 || st.market_id > i64::MAX as u64 {
            return Ok(false);
        }
        let mid = st.market_id as i64;
        let existing = StationRow::load(tx, mid)?;
        let cleaned = clean_station_name(&st.name);
        let name = if cleaned.is_empty() {
            match &existing {
                Some(e) if !e.name.is_empty() => e.name.as_str(),
                _ => return Ok(false),
            }
        } else {
            cleaned.as_str()
        };
        if let Some(e) = &existing
            && st.timestamp < e.updated
        {
            // Apply newer (or previously missing) carrier docking access without rolling back `updated`.
            let mut row = e.clone();
            if row.apply_carrier_access(st.carrier_docking_access.as_deref(), st.timestamp, Some(e)) {
                row.save(tx, Some(e), &mut self.dirty.borrow_mut())?;
                return Ok(true);
            }
            return Ok(false); // older than what we have
        }
        let mut row = existing.clone().unwrap_or_else(|| {
            StationRow::new(mid, name, st.system_name.as_deref().unwrap_or_default())
        });
        row.name = name.to_string();
        if let Some(id) = st.system_id64.filter(|i| *i > 1 && *i <= i64::MAX as u64) {
            let (sys_name, pos) = ensure_system(
                tx,
                id as i64,
                st.system_name.as_deref(),
                &mut self.dirty.borrow_mut(),
            )?;
            let name = if sys_name.is_empty() {
                st.system_name.clone().unwrap_or_default()
            } else {
                sys_name
            };
            row.set_system(Some(id as i64), &name, pos);
        } else if let Some(sys) = st
            .system_name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let lower = sys.to_lowercase();
            if row.system_id64.is_none() || row.system_name_lower != lower {
                match resolve_system(tx, &lower)? {
                    Some((id, n, pos)) => row.set_system(Some(id), &n, pos),
                    None => row.set_system(None, sys, None),
                }
            }
        }
        if let Some(t) = &st.station_type {
            row.apply_type(t);
        }
        if st.planetary == Some(true) {
            row.is_planetary = true;
        }
        if let Some(d) = st.dist_ls {
            row.dist_ls = Some(d);
        }
        if let Some(p) = st.landing_pads
            && let Some(pad) = Pad::from_counts(p.small, p.medium, p.large)
        {
            row.max_pad = pad.code();
        }
        if let Some(s) = st.services {
            row.services = s.bits() as i64;
        }
        match (&st.economies, &st.primary_economy) {
            (Some(e), p) if !e.is_empty() => row.set_economies(e, p.as_deref()),
            (_, Some(p)) => {
                if row.economy.as_deref() != Some(p.as_str()) {
                    row.second_economy = None;
                }
                row.economy = Some(p.clone());
            }
            _ => {}
        }
        if st.faction.is_some() {
            row.faction.clone_from(&st.faction);
            row.faction_state.clone_from(&st.faction_state);
        }
        if st.government.is_some() {
            row.government.clone_from(&st.government);
        }
        if st.allegiance.is_some() {
            row.allegiance.clone_from(&st.allegiance);
        }
        row.apply_carrier_access(st.carrier_docking_access.as_deref(), st.timestamp, existing.as_ref());
        row.updated = row.updated.max(st.timestamp);
        row.recompute_traders();
        let changed = existing.as_ref() != Some(&row);
        if changed {
            row.save(tx, existing.as_ref(), &mut self.dirty.borrow_mut())?;
        }
        Ok(changed)
    }

    fn resolve_signal(&self, raw: &str) -> String {
        let cache = self.shared.commodities.read();
        cache
            .resolve(raw)
            .and_then(|id| cache.meta(id))
            .map(|m| m.symbol.clone())
            .unwrap_or_else(|| normalize_symbol(raw))
    }

    /// Replaces a ring's hotspots if this scan isn't older than what's already stored.
    fn apply_rings(&self, tx: &Transaction, r: &RingSignalsUpdate) -> Result<bool> {
        let body = r.body_name.trim();
        if r.system_id64 <= 1 || r.system_id64 > i64::MAX as u64 || body.is_empty() {
            return Ok(false);
        }
        let id = r.system_id64 as i64;
        let existing_updated: Option<i64> = tx
            .prepare_cached("SELECT MAX(updated) FROM ring_signals WHERE system_id64 = ?1 AND body_name = ?2")?
            .query_row(params![id, body], |row| row.get(0))?;
        if existing_updated.is_some_and(|u| r.timestamp < u) {
            return Ok(false);
        }
        ensure_system(
            tx,
            id,
            r.system_name.as_deref(),
            &mut self.dirty.borrow_mut(),
        )?;
        tx.prepare_cached("DELETE FROM ring_signals WHERE system_id64 = ?1 AND body_name = ?2")?
            .execute(params![id, body])?;
        let mut ins = tx.prepare_cached(
            "INSERT OR REPLACE INTO ring_signals (system_id64, body_name, signal, count, ring_type, updated) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        )?;
        for (sig, count) in &r.signals {
            let sym = self.resolve_signal(sig);
            if sym.is_empty() {
                continue;
            }
            ins.execute(params![id, body, sym, count, r.ring_type, r.timestamp])?;
        }
        Ok(true)
    }

    fn apply_faction_presence(&self, tx: &Transaction, f: &FactionPresence) -> Result<()> {
        if f.system_id64 <= 1 || f.system_id64 > i64::MAX as u64 || f.faction.trim().is_empty() {
            return Ok(());
        }
        self.apply_system(
            tx,
            &SystemUpdate {
                id64: f.system_id64,
                name: f.system_name.clone(),
                pos: f.pos,
                timestamp: f.timestamp,
                details: None,
                source: Source::Spansh,
            },
        )?;
        let id = f.system_id64 as i64;
        tx.prepare_cached(
            "INSERT OR IGNORE INTO system_factions (system_id64, faction, government, allegiance, updated) \
             VALUES (?1, ?2, ?3, ?4, ?5)",
        )?
        .execute(params![id, f.faction.trim(), f.government, f.allegiance, f.timestamp])?;
        if f.controlling {
            tx.prepare_cached("UPDATE systems SET controlling_faction = ?2 WHERE id64 = ?1 AND controlling_faction IS NULL")?
                .execute(params![id, f.faction.trim()])?;
        }
        Ok(())
    }

    fn publish(&self, updates: Vec<MarketUpdate>) {
        if updates.is_empty() {
            return;
        }
        let mut subs = self.shared.subscribers.lock();
        subs.retain(|s| {
            for u in &updates {
                match s.try_send(u.clone()) {
                    Ok(()) | Err(TrySendError::Full(_)) => {}
                    Err(TrySendError::Disconnected(_)) => return false,
                }
            }
            true
        });
    }

    fn maybe_prune(&mut self, conn: &mut Connection) {
        if self.last_prune.is_some_and(|t| t.elapsed() < PRUNE_EVERY) {
            return;
        }
        self.last_prune = Some(Instant::now());
        let cutoff = crate::util::now_unix() - self.opts.price_history_days.max(1) * 86_400;
        // In batches, each its own transaction: after a long break the first prune removes days of live prices, and
        // one statement would hold the writer (and grow the WAL) until it's done.
        let mut pruned = 0;
        loop {
            match conn.execute(
                "DELETE FROM price_history WHERE (market_id, commodity_id, ts) IN \
                 (SELECT market_id, commodity_id, ts FROM price_history WHERE ts < ?1 LIMIT 5000)",
                [cutoff],
            ) {
                Ok(0) => break,
                Ok(n) => {
                    pruned += n;
                    self.shared.history_rows.fetch_sub(n as i64, Ordering::Relaxed);
                }
                Err(e) => {
                    tracing::warn!(error = %e, "price history pruning failed");
                    break;
                }
            }
        }
        if pruned > 0 {
            tracing::info!(rows = pruned, "pruned old price history");
        }
        // The followed factions' past: a few thousand rows a month, so in one go.
        match following::prune(conn, &self.following) {
            Ok(0) => {}
            Ok(n) => tracing::info!(rows = n, "pruned old faction history"),
            Err(e) => tracing::warn!(error = %e, "faction history pruning failed"),
        }
    }
}

enum MarketResult {
    Stored(MarketUpdate),
    Stale,
    Ignored,
}
