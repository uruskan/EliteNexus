//! The local galaxy/market database and the live EDDN feed that keeps it current.
//!
//! Fed from three sides: the EDDN relay (every commander's market, station and ring data, when
//! "Receive the live market feed" is on), the commander's own journal history at start-up, and
//! live journal events / Market.json while playing. Queries run in background jobs (pages/market.rs).

use crate::core::{Core, HistorySink, LiveMsg};
use crate::jobs::Job;
use crate::settings::PriceWatch;
use crossbeam_channel::{Receiver, Sender};
use nexus_eddn::{EddnConfig, EddnHandle, EddnStatsSnapshot, EddnSubscriber, FeedState};
use nexus_galaxy::{DbStats, GalaxyDb, ImportProgress, ImportSummary, MarketUpdate, StationMarket};
use nexus_journal::{Companion, Timestamp};
use nexus_model::{Alert, AlertKind, Priority};
use parking_lot::{Mutex, RwLock};
use rustc_hash::FxHashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How often the database counters are counted again while a page shows them.
pub(crate) const STATS_EVERY: Duration = Duration::from_secs(10);

/// Daily Spansh dump of every system with stations: services, pads, markets (about 4.5 GB gzip).
pub const SPANSH_STATIONS_URL: &str = "https://downloads.spansh.co.uk/galaxy_stations.json.gz";

/// Journal events the galaxy database learns from (plus Market.json as "Market"). Scan /
/// FSSBodySignals / SAASignalsFound / Disembark feed the planets (footfall, biology).
/// CarrierTradeOrder, CarrierStats and CarrierDockingPermission update the local database only (never EDDN).
const RELEVANT: [&str; 13] =
    ["FSDJump", "Location", "CarrierJump", "Docked", "SAASignalsFound", "ApproachSettlement", "Market", "Scan", "FSSBodySignals", "Disembark", "CarrierTradeOrder", "CarrierStats", "CarrierDockingPermission"];

/// Whether a journal line is worth parsing for the galaxy database. `Scan` is frequent and mostly
/// stars, belt clusters and planets nobody lands on: those are skipped before they are copied.
pub(crate) fn relevant(event: &str, line: &str) -> bool {
    RELEVANT.contains(&event) && nexus_galaxy::journal_line_useful(event, line)
}

/// Whether the galaxy database is still opening ([`MarketService::open`]), for the pages to say so rather than that it
/// couldn't be opened.
static OPENING: AtomicBool = AtomicBool::new(false);

/// True while the galaxy database is opening: a page that needs it says it's opening, not that it's unavailable.
pub fn db_opening() -> bool {
    OPENING.load(Ordering::Relaxed)
}

/// The galaxy database as it opens on a thread of its own: a big one on a cold disk took 80 s, all of it before the
/// window's first frame while it opened on the window's thread. The threads that feed it wait here for it.
#[derive(Default)]
struct DbSlot {
    state: Mutex<Option<Result<GalaxyDb, String>>>,
    ready: parking_lot::Condvar,
}

impl DbSlot {
    fn set(&self, opened: Result<GalaxyDb, String>) {
        *self.state.lock() = Some(opened);
        self.ready.notify_all();
    }

    /// An error in the slot if the opening thread ended without an answer (a panic on it): nobody waits for ever.
    fn fail_if_unset(&self) {
        let mut state = self.state.lock();
        if state.is_none() {
            *state = Some(Err("Cannot open the market database: opening it stopped unexpectedly".to_string()));
            drop(state);
            self.ready.notify_all();
        }
    }

    /// The database once it's open, or None if it couldn't be; waits until then.
    fn wait(&self) -> Option<GalaxyDb> {
        let mut state = self.state.lock();
        while state.is_none() {
            self.ready.wait(&mut state);
        }
        state.as_ref().and_then(|s| s.as_ref().ok()).cloned()
    }

    /// The database or why it couldn't be opened, once that's known; never waits for the open (the lock is only ever held
    /// for a moment: the threads that wait for the open take it as they wake).
    fn get(&self) -> Option<Result<GalaxyDb, String>> {
        self.state.lock().clone()
    }
}

pub struct MarketService {
    /// None while it opens ([`db_opening`]) and when it couldn't be opened (`db_error` says why).
    pub db: Option<GalaxyDb>,
    pub db_error: Option<String>,
    slot: Arc<DbSlot>,
    /// What the commander last asked for, applied once the database is open: the live feed, the price alerts.
    listen: bool,
    eddn_direct: bool,
    eddn_catch_up: bool,
    watches: Vec<PriceWatch>,
    eddn: Option<EddnHandle>,
    /// The last database counters, counted on a worker thread: the counts scan big tables, which froze the window
    /// for a second or more while the live feed was filling them.
    stats: Option<DbStats>,
    stats_job: Option<Job<Result<DbStats, String>>>,
    stats_at: Option<Instant>,
    /// Why the last count gave no figures, as a clause ("failed: …"); cleared by the next that does.
    stats_error: Option<String>,
    import: Option<ImportJob>,
    watch: Arc<RwLock<WatchState>>,
    /// Price alerts raised by the watcher thread (drained by the app with the core's alerts).
    pub alerts: Receiver<Alert>,
    ctx: egui::Context,
}

impl MarketService {
    /// Starts opening the galaxy database on a thread of its own and returns at once: `db` is None until
    /// [`Self::poll`] finds it open. `first` runs on that thread with the open database before anything else is sent to
    /// it (the factions to follow, so the commander's own reports in the journals are kept by them too).
    pub fn open(data_dir: &Path, ctx: &egui::Context, first: impl FnOnce(&GalaxyDb) + Send + 'static) -> MarketService {
        let watch = Arc::new(RwLock::new(WatchState::default()));
        let (tx, alerts) = crossbeam_channel::unbounded();
        let slot = Arc::new(DbSlot::default());
        OPENING.store(true, Ordering::Relaxed);
        let (path, opened, ready) = (data_dir.join("galaxy.db"), slot.clone(), ctx.clone());
        let watcher = watch.clone();
        let spawned = std::thread::Builder::new().name("galaxy-open".into()).spawn(move || {
            /// Answers the slot when the thread ends, however it ends.
            struct Answer(Arc<DbSlot>, egui::Context);
            impl Drop for Answer {
                fn drop(&mut self) {
                    self.0.fail_if_unset();
                    self.1.request_repaint();
                }
            }
            let _answer = Answer(opened.clone(), ready.clone());
            let started = Instant::now();
            let result = match GalaxyDb::open(&path) {
                Ok(db) => {
                    tracing::info!(ms = started.elapsed().as_millis() as u64, "galaxy database ready");
                    first(&db);
                    start_watcher(db.clone(), watcher, tx, ready.clone());
                    Ok(db)
                }
                Err(e) => {
                    tracing::error!("galaxy database: {e}");
                    Err(format!("Cannot open the market database: {e}"))
                }
            };
            opened.set(result);
            ready.request_repaint();
        });
        if let Err(e) = spawned {
            tracing::error!("galaxy: cannot start the thread that opens the database: {e}");
            slot.set(Err(format!("Cannot open the market database: {e}")));
        }
        MarketService { db: None, db_error: None, slot, listen: false, eddn_direct: false, eddn_catch_up: false, watches: Vec::new(), eddn: None, stats: None, stats_job: None, stats_at: None, stats_error: None, import: None, watch, alerts, ctx: ctx.clone() }
    }

    /// Call every frame: takes the database once it's open (or why it couldn't be), then applies what was asked for
    /// meanwhile (the live feed, the price alerts). Returns the database on the frame it arrives, for the rest of the app.
    pub fn poll(&mut self, rt: &tokio::runtime::Handle) -> Option<GalaxyDb> {
        if self.db.is_some() || self.db_error.is_some() {
            return None;
        }
        let opened = self.slot.get()?;
        // Cleared here, with `db` or `db_error` set in the same step: a page never sees "not opening" and no database
        // for a frame, which it would read as "couldn't be opened".
        OPENING.store(false, Ordering::Relaxed);
        match opened {
            Ok(db) => {
                self.db = Some(db.clone());
                self.set_watches(&self.watches.clone());
                self.set_listen(self.listen, self.eddn_direct, self.eddn_catch_up, rt);
                Some(db)
            }
            Err(e) => {
                self.db_error = Some(e);
                None
            }
        }
    }

    /// Waits until the database is open, then [`Self::poll`]s: screenshot runs show a page as it is with the database.
    pub fn wait_open(&mut self, rt: &tokio::runtime::Handle) -> Option<GalaxyDb> {
        if self.db.is_none() && self.db_error.is_none() {
            self.slot.wait();
        }
        self.poll(rt)
    }

    /// Replaces the price-alert rules (call when they change).
    pub fn set_watches(&mut self, watches: &[PriceWatch]) {
        self.watches = watches.to_vec();
        let rules = watches
            .iter()
            .map(|w| (w.clone(), self.db.as_ref().and_then(|db| db.commodity_symbol(&w.commodity))))
            .collect();
        self.watch.write().rules = rules;
    }

    /// The commander's position and own active carriers, for the rules' distance and carrier-access filters.
    pub fn set_origin(&self, origin: Option<[f64; 3]>, own_carriers: [Option<u64>; 2]) {
        let changed = {
            let s = self.watch.read();
            s.origin != origin || s.own_carriers != own_carriers
        };
        if changed {
            let mut s = self.watch.write();
            s.origin = origin;
            s.own_carriers = own_carriers;
        }
    }

    /// Whether a rule's commodity name is known (for the editor).
    pub fn resolves(&self, commodity: &str) -> bool {
        self.db.as_ref().is_none_or(|db| db.commodity_symbol(commodity).is_some())
    }

    /// For [`Core::start`]: the commander's own history seeds stations, systems and hotspots.
    /// Parsing happens on a separate thread so the history load is not slowed down; lines read before the database
    /// is open wait for it.
    pub fn history_sink(&self) -> Option<HistorySink> {
        if self.db_error.is_some() {
            return None;
        }
        let tx = ingest_thread(self.slot.clone(), "galaxy-history");
        Some(Box::new(move |name: &str, line: &str| {
            if relevant(name, line) {
                let _ = tx.send((name.to_string(), line.to_string()));
            }
        }))
    }

    /// Follows live journal events and Market.json updates of a (re)started core; those that come before the database
    /// is open wait for it.
    pub fn attach(&self, core: &Core) {
        if self.db_error.is_some() {
            return;
        }
        let slot = self.slot.clone();
        let rx: Receiver<LiveMsg> = core.subscribe();
        let spawned = std::thread::Builder::new().name("galaxy-live".into()).spawn(move || {
            let Some(db) = slot.wait() else { return };
            // Ends when the core stops (its senders drop).
            for msg in rx {
                let (event, text) = match &msg {
                    LiveMsg::Event(e, _) if relevant(&e.raw.name, &e.raw.line) => (&*e.raw.name, &*e.raw.line),
                    LiveMsg::Companion(Companion::Market(_, raw), _) => ("Market", &**raw),
                    _ => continue,
                };
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(text) {
                    db.ingest_journal(event, &v);
                }
            }
        });
        if let Err(e) = spawned {
            tracing::error!("galaxy: cannot start the live feed thread: {e}");
        }
    }

    /// Starts, stops or switches the EDDN subscriber between the signed RogueBeacon relay (default)
    /// and the manual direct-EDDN ZeroMQ fallback (once the database is open, when it's still opening).
    /// `catch_up` (the relay fetches what was missed since the last run) counts when the subscriber starts:
    /// changing it doesn't restart a running one.
    pub fn set_listen(&mut self, on: bool, direct_fallback: bool, catch_up: bool, rt: &tokio::runtime::Handle) {
        self.listen = on;
        self.eddn_catch_up = catch_up;
        if !on {
            self.eddn = None;
            self.eddn_direct = direct_fallback;
            return;
        }
        if self.eddn.is_some() && self.eddn_direct == direct_fallback {
            return;
        }
        self.eddn = None;
        self.eddn_direct = direct_fallback;
        if let Some(db) = &self.db {
            let cfg = if direct_fallback { EddnConfig::direct_eddn() } else { EddnConfig { catch_up, ..EddnConfig::default() } };
            self.eddn = Some(EddnSubscriber::spawn_with(rt, db.clone(), cfg));
        }
    }

    /// (connecting, live or quiet; messages per minute) while the feed is on; cheap enough for every frame.
    pub fn feed_state(&self) -> Option<(FeedState, u64)> {
        let s = self.eddn.as_ref()?.stats();
        Some((s.feed(), s.messages_per_minute()))
    }

    /// When the feed's socket last received anything (unix ms; 0 = never or the feed is off).
    pub fn feed_last_frame(&self) -> i64 {
        self.eddn.as_ref().map_or(0, |e| e.stats().last_frame_unix_ms())
    }

    /// (connected, "N msgs/min · …") while the feed is on. "Updates stored" are those that changed the database:
    /// most scanned bodies aren't kept, and a market report older than the stored one isn't either.
    pub fn feed_summary(&self) -> Option<(bool, String)> {
        let s = self.eddn.as_ref()?.stats().snapshot();
        let mut line = format!(
            "{} msgs/min · {} received · {} updates stored",
            s.messages_per_minute,
            nexus_data::names::group_digits(s.total_messages as i64),
            nexus_data::names::group_digits(s.stored as i64)
        );
        if !s.connected
            && let Some(e) = &s.last_error
        {
            line = format!("{line} · {e}");
        }
        Some((s.connected, line))
    }

    /// The last database counters; asking counts them again on a worker thread every [`STATS_EVERY`] at most.
    pub fn db_stats(&mut self) -> Option<&DbStats> {
        if let Some(job) = self.stats_job.as_mut() {
            // A count that failed, or whose thread died, keeps the last figures and says why; the next is asked for on time.
            if let Some(s) = job.poll_or(|| Err("stopped unexpectedly; crash.log in the data folder says why".into())) {
                self.stats_job = None;
                match s {
                    Ok(s) => (self.stats, self.stats_error) = (Some(s), None),
                    Err(e) => self.stats_error = Some(e),
                }
            } else if job.elapsed() > Duration::from_secs(120) {
                // Never answered (stuck): count again.
                self.stats_job = None;
            }
        }
        if self.stats_job.is_none()
            && self.stats_at.is_none_or(|t| t.elapsed() > STATS_EVERY)
            && let Some(db) = self.db.clone()
        {
            self.stats_at = Some(Instant::now());
            self.stats_job = Some(Job::spawn(&self.ctx, move || db.stats().map_err(|e| format!("failed: {e}"))));
        }
        self.stats.as_ref()
    }

    /// Why the last count of the database's figures gave none, as a clause ("failed: …", "stopped unexpectedly; …").
    pub fn db_stats_error(&self) -> Option<&str> {
        self.stats_error.as_deref()
    }

    pub fn feed_snapshot(&self) -> Option<EddnStatsSnapshot> {
        self.eddn.as_ref().map(|h| h.stats().snapshot())
    }

    /// As the window closes (the app's `on_exit`): has the database's writer commit what it still holds and fold the WAL
    /// into the file ([`GalaxyDb::settle`]), on a thread of its own, so the window closes as fast as ever; [`wait_settled`]
    /// gives it the rest of [`SETTLE_AT_EXIT`] at the end of the run. Nothing when the database isn't open (still opening,
    /// or it couldn't be).
    pub fn settle_at_exit(&self) {
        let Some(db) = self.db.clone() else { return };
        let (tx, rx) = crossbeam_channel::bounded(1);
        let started = Instant::now();
        let spawned = std::thread::Builder::new().name("galaxy-settle".into()).spawn(move || {
            let settled = db.settle(SETTLE_AT_EXIT);
            tracing::info!(settled, ms = started.elapsed().as_millis() as u64, "galaxy database at exit");
            let _ = tx.send(settled);
        });
        match spawned {
            Ok(_) => {
                if let Ok(mut s) = SETTLING.lock() {
                    *s = Some((rx, started + SETTLE_AT_EXIT));
                }
            }
            Err(e) => tracing::warn!("galaxy: cannot settle the database at exit: {e}"),
        }
    }
}

/// How long the end of a run gives the galaxy database to settle ([`MarketService::settle_at_exit`]), from when the window
/// starts closing. The commit and checkpoint take a fraction of it; a database busier than that (an import's batch, a
/// long search the checkpoint waits for) is left to SQLite's recovery at the next start, as every exit was before.
const SETTLE_AT_EXIT: Duration = Duration::from_secs(1);

/// The settling begun as the window closed, and until when the end of the run waits for it.
static SETTLING: std::sync::Mutex<Option<(Receiver<bool>, Instant)>> = std::sync::Mutex::new(None);

/// At the very end of a run (main.rs; never on an update's exit, which puts the new version in place at once): waits
/// for [`MarketService::settle_at_exit`] until [`SETTLE_AT_EXIT`] after it began at most, then lets the process end,
/// whatever the database is doing.
pub fn wait_settled() {
    let Some((rx, until)) = SETTLING.lock().ok().and_then(|mut s| s.take()) else { return };
    let _ = rx.recv_deadline(until);
}

/// A thread that parses (event, json) pairs and hands them to the database writer, once it's open.
fn ingest_thread(slot: Arc<DbSlot>, name: &str) -> Sender<(String, String)> {
    let (tx, rx) = crossbeam_channel::unbounded::<(String, String)>();
    let spawned = std::thread::Builder::new().name(name.into()).spawn(move || {
        let Some(db) = slot.wait() else { return };
        for (event, line) in rx {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&line) {
                db.ingest_journal(&event, &v);
            }
        }
    });
    if let Err(e) = spawned {
        tracing::error!("galaxy: cannot start {name}: {e}");
    }
    tx
}

// ---------------------------------------------------------------------------------------------
// Price alerts: every committed live market (EDDN or own journal) is checked against the rules
// ---------------------------------------------------------------------------------------------

#[derive(Default)]
struct WatchState {
    /// Each rule with its resolved commodity symbol (None = unknown commodity).
    rules: Vec<(PriceWatch, Option<String>)>,
    origin: Option<[f64; 3]>,
    own_carriers: [Option<u64>; 2],
}

/// The same rule does not fire again for the same station within this time.
const WATCH_COOLDOWN: Duration = Duration::from_secs(3600);

fn start_watcher(db: GalaxyDb, state: Arc<RwLock<WatchState>>, tx: Sender<Alert>, ctx: egui::Context) {
    let updates = db.subscribe_updates();
    let spawned = std::thread::Builder::new().name("price-alerts".into()).spawn(move || {
        let mut fired: FxHashMap<(usize, u64), Instant> = FxHashMap::default();
        for u in updates {
            let now_unix = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs() as i64);
            if now_unix > 0 && now_unix - u.updated_unix > 900 {
                continue;
            }
            let (rules, origin, own_carriers) = {
                let s = state.read();
                if !s.rules.iter().any(|(w, sym)| w.enabled && sym.is_some()) {
                    continue;
                }
                (s.rules.clone(), s.origin, s.own_carriers)
            };
            let dist = origin.zip(u.pos).map(|(a, b)| ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt());
            let mut market: Option<Option<StationMarket>> = None;
            for (i, (w, sym)) in rules.iter().enumerate() {
                let Some(sym) = sym.as_deref().filter(|_| w.enabled) else { continue };
                if !rule_applies(w, &u, dist) {
                    continue;
                }
                // One station lookup per update, only when some rule could match.
                let Some(m) = market.get_or_insert_with(|| db.station_market(u.market_id).ok().flatten()) else { break };
                let Some(alert) = check_rule(w, sym, &u, m, dist, own_carriers) else { continue };
                if fired.get(&(i, u.market_id)).is_some_and(|t| t.elapsed() < WATCH_COOLDOWN) {
                    continue;
                }
                fired.insert((i, u.market_id), Instant::now());
                if tx.send(alert).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
            if fired.len() > 10_000 {
                fired.retain(|_, t| t.elapsed() < WATCH_COOLDOWN);
            }
        }
    });
    if let Err(e) = spawned {
        tracing::error!("galaxy: cannot start the price-alert thread: {e}");
    }
}

/// Cheap checks that need no database lookup.
fn rule_applies(w: &PriceWatch, u: &MarketUpdate, dist: Option<f64>) -> bool {
    (w.carriers || !u.is_carrier) && (w.max_ly <= 0.0 || dist.is_some_and(|d| d <= w.max_ly))
}

fn pad_rank(p: char) -> u8 {
    match p.to_ascii_uppercase() {
        'S' => 1,
        'M' => 2,
        'L' => 3,
        _ => 0,
    }
}

/// One alert when the EDDN stream goes quiet and one when it comes back, per silence. A silence outlasts the
/// subscriber's watchdog reconnecting (connecting again between quiet spells is the same silence); it ends when something
/// arrives again, or quietly when the feed is switched off.
#[derive(Debug, Default)]
pub struct QuietWatch {
    /// The open silence: since when (unix ms).
    since: Option<i64>,
}

impl QuietWatch {
    /// `feed`: the feed's state, `None` while it's switched off. `last_frame_ms`: when the socket last received anything
    /// (0 = never). Times in unix ms.
    pub fn step(&mut self, feed: Option<FeedState>, last_frame_ms: i64, now_ms: i64) -> Option<Alert> {
        let Some(feed) = feed else {
            self.since = None;
            return None;
        };
        if let FeedState::Quiet { since_unix_ms, heard } = feed {
            if self.since == Some(since_unix_ms) {
                return None;
            }
            self.since = Some(since_unix_ms);
            return Some(quiet_alert(since_unix_ms, heard, now_ms));
        }
        if matches!(feed, FeedState::CatchingUp) {
            return None;
        }
        // Back only when something arrived after the silence began: never on a state that merely isn't quiet for a
        // moment (connecting between the watchdog's tries, say).
        match self.since {
            Some(since) if last_frame_ms > since => {
                self.since = None;
                Some(back_alert(since, now_ms))
            }
            _ => None,
        }
    }
}

/// "14:02" in local time, for a unix ms.
pub fn local_clock(unix_ms: i64) -> String {
    Timestamp(unix_ms / 1000).to_local_string("%H:%M")
}

/// "2 min", "1 h 05 min": how long, in plain words.
pub fn span(ms: i64) -> String {
    let m = (ms.max(0) / 60_000).max(1);
    if m < 60 { format!("{m} min") } else { format!("{} h {:02} min", m / 60, m % 60) }
}

fn quiet_alert(since: i64, heard: bool, now: i64) -> Alert {
    let from = if heard { format!("Nothing at all since {} ({})", local_clock(since), span(now - since)) } else { format!("Nothing at all since Elite Nexus started listening at {}", local_clock(since)) };
    Alert::new(Timestamp(now / 1000), AlertKind::System, Priority::Low, "EDDN quiet")
        .about(nexus_model::Topic::EddnQuiet)
        .detail(format!("{from}. The game's servers may be down for maintenance, or EDDN itself stopped: Elite Nexus can't tell which."))
        .speak("EDDN has gone quiet.")
}

fn back_alert(since: i64, now: i64) -> Alert {
    Alert::new(Timestamp(now / 1000), AlertKind::System, Priority::Low, "EDDN is back")
        .about(nexus_model::Topic::EddnQuiet)
        .detail(format!("Messages arrive again, after {} of silence since {}.", span(now - since), local_clock(since)))
        .speak("EDDN is back.")
}

/// Normalized carrier docking access (`all`, `none`, `friends`, `squadron`, `squadronfriends`), or `None` when absent.
fn normalized_access(raw: Option<&str>) -> Option<String> {
    let a: String = raw?.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_ascii_lowercase();
    (!a.is_empty()).then_some(a)
}

/// The alert a rule raises for a freshly updated market, if it matches.
fn check_rule(w: &PriceWatch, symbol: &str, u: &MarketUpdate, m: &StationMarket, dist: Option<f64>, own_carriers: [Option<u64>; 2]) -> Option<Alert> {
    // Every station has a small pad: S asks for nothing, as in the market searches (M and L need the pad reported).
    if let Some(p) = w.min_pad.filter(|p| pad_rank(*p) > 1)
        && !m.station.max_pad.is_some_and(|have| pad_rank(have) >= pad_rank(p))
    {
        return None;
    }
    let access = m.station.is_carrier.then(|| normalized_access(m.station.carrier_docking_access.as_deref())).flatten();
    if m.station.is_carrier
        && !w.restricted_carriers
        && !own_carriers.contains(&Some(m.station.market_id))
        && access.as_deref().is_some_and(|a| a != "all")
    {
        return None;
    }
    let row = m.items.iter().find(|r| r.symbol == symbol)?;
    let min_qty = w.min_qty.max(1);
    let (price, qty) = if w.sell {
        (row.sell >= w.price && row.demand >= min_qty).then_some((row.sell, row.demand))?
    } else {
        (row.buy > 0 && row.buy <= w.price && row.stock >= min_qty).then_some((row.buy, row.stock))?
    };
    let digits = nexus_data::names::group_digits;
    let where_ = match dist {
        Some(d) => format!("{} · {} · {d:.1} ly", u.station, u.system),
        None => format!("{} · {}", u.station, u.system),
    };
    let (verb, qty_word) = if w.sell { ("sells for", "demand") } else { ("can be bought for", "stock") };
    let carrier = if u.is_carrier {
        match access.as_deref() {
            Some("all") => " · fleet carrier (open)".to_string(),
            Some("none") => " · fleet carrier (owner only)".to_string(),
            Some("friends") => " · fleet carrier (friends)".to_string(),
            Some("squadron") => " · fleet carrier (squadron)".to_string(),
            Some("squadronfriends") => " · fleet carrier (squadron, friends)".to_string(),
            _ => " · fleet carrier".to_string(),
        }
    } else {
        String::new()
    };
    let spoken_dist = dist.map(|d| format!(", {d:.0} light years away")).unwrap_or_default();
    Some(
        Alert::new(Timestamp::now(), AlertKind::Trade, Priority::High, format!("{} {verb} {} Cr", row.name, digits(price)))
            .about(nexus_model::Topic::PriceAlert)
            .detail(format!("{where_} · {qty_word} {}{carrier}", digits(qty)))
            .speak(format!("{} {verb} {} at {}{spoken_dist}.", row.name, spoken_credits(price), u.station)),
    )
}

/// "62 thousand", "1.4 million" (TTS reads "62,000 Cr" poorly).
fn spoken_credits(v: i64) -> String {
    if v >= 1_000_000 {
        format!("{:.1} million credits", v as f64 / 1e6)
    } else if v >= 10_000 {
        format!("{} thousand credits", v / 1000)
    } else {
        format!("{v} credits")
    }
}

// ---------------------------------------------------------------------------------------------
// Baseline import (Spansh dump, streamed: nothing is written to disk but the database)
// ---------------------------------------------------------------------------------------------

pub enum ImportSource {
    Url(String),
    File(PathBuf),
}

#[derive(Default)]
pub struct ImportStatus {
    pub source: String,
    /// Compressed size, when known (progress = bytes_read / total).
    pub total_bytes: Option<u64>,
    pub progress: ImportProgress,
    pub started: Option<Instant>,
    pub finished: Option<Result<ImportSummary, String>>,
}

pub struct ImportJob {
    pub status: Arc<Mutex<ImportStatus>>,
    cancel: Arc<AtomicBool>,
}

impl ImportJob {
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    pub fn running(&self) -> bool {
        self.status.lock().finished.is_none()
    }
}

impl MarketService {
    pub fn import(&self) -> Option<&ImportJob> {
        self.import.as_ref()
    }

    /// Streams a dump into the database on a background thread (live EDDN data keeps flowing;
    /// markets the database already has newer data for are skipped).
    pub fn start_import(&mut self, src: ImportSource, ctx: &egui::Context, rt: &tokio::runtime::Handle) {
        let Some(db) = self.db.clone() else { return };
        if self.import.as_ref().is_some_and(ImportJob::running) {
            return;
        }
        let label = match &src {
            ImportSource::Url(u) => u.clone(),
            ImportSource::File(p) => p.display().to_string(),
        };
        let status = Arc::new(Mutex::new(ImportStatus { source: label, started: Some(Instant::now()), ..Default::default() }));
        let cancel = Arc::new(AtomicBool::new(false));
        let (st, stop, ctx, rt) = (status.clone(), cancel.clone(), ctx.clone(), rt.clone());
        let spawned = std::thread::Builder::new().name("galaxy-import".into()).spawn(move || {
            let opened: Result<(Box<dyn Read + Send>, Option<u64>), String> = match src {
                ImportSource::Url(url) => http_reader(&url, &rt).map(|(r, n)| (Box::new(r) as Box<dyn Read + Send>, n)),
                ImportSource::File(path) => std::fs::File::open(&path)
                    .map(|f| {
                        let n = f.metadata().ok().map(|m| m.len());
                        (Box::new(f) as Box<dyn Read + Send>, n)
                    })
                    .map_err(|e| format!("{}: {e}", path.display())),
            };
            let result = opened.and_then(|(reader, total)| {
                st.lock().total_bytes = total;
                db.import_spansh_dump(reader, |p| {
                    st.lock().progress = p.clone();
                    ctx.request_repaint();
                    !stop.load(Ordering::Relaxed)
                })
                .map_err(|e| e.to_string())
            });
            if let Err(e) = &result {
                tracing::warn!("galaxy import failed: {e}");
            }
            st.lock().finished = Some(result);
            ctx.request_repaint();
        });
        match spawned {
            Ok(_) => self.import = Some(ImportJob { status, cancel }),
            Err(e) => tracing::error!("galaxy: cannot start the import thread: {e}"),
        }
    }
}

/// An HTTP body as a blocking `Read`, downloaded on the shared runtime with back-pressure (at most
/// 64 chunks buffered), so a 4.5 GB dump never sits in memory or on disk.
fn http_reader(url: &str, rt: &tokio::runtime::Handle) -> Result<(BodyReader, Option<u64>), String> {
    let (meta_tx, meta_rx) = tokio::sync::oneshot::channel::<Result<Option<u64>, String>>();
    let (tx, rx) = tokio::sync::mpsc::channel::<Result<Vec<u8>, String>>(64);
    let url = url.to_string();
    rt.spawn(async move {
        let client = reqwest::Client::builder()
            .user_agent(concat!("EliteNexus/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(Duration::from_secs(20))
            .read_timeout(Duration::from_secs(90))
            .build();
        let sent = match client {
            Ok(c) => c.get(&url).send().await.and_then(|r| r.error_for_status()),
            Err(e) => Err(e),
        };
        let mut resp = match sent {
            Ok(r) => r,
            Err(e) => {
                let _ = meta_tx.send(Err(e.to_string()));
                return;
            }
        };
        let _ = meta_tx.send(Ok(resp.content_length()));
        loop {
            let item = match resp.chunk().await {
                Ok(Some(b)) => Ok(b.to_vec()),
                Ok(None) => return,
                Err(e) => Err(e.to_string()),
            };
            let failed = item.is_err();
            // The reader went away (import finished or cancelled): stop downloading.
            if tx.send(item).await.is_err() || failed {
                return;
            }
        }
    });
    let total = meta_rx.blocking_recv().map_err(|_| "download task stopped".to_string())??;
    Ok((BodyReader { rx, buf: Vec::new(), pos: 0 }, total))
}

struct BodyReader {
    rx: tokio::sync::mpsc::Receiver<Result<Vec<u8>, String>>,
    buf: Vec<u8>,
    pos: usize,
}

impl Read for BodyReader {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        while self.pos >= self.buf.len() {
            match self.rx.blocking_recv() {
                Some(Ok(b)) => {
                    self.buf = b;
                    self.pos = 0;
                }
                Some(Err(e)) => return Err(std::io::Error::other(e)),
                None => return Ok(0),
            }
        }
        let n = out.len().min(self.buf.len() - self.pos);
        out[..n].copy_from_slice(&self.buf[self.pos..self.pos + n]);
        self.pos += n;
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::{TempDb, good, station};
    use serde_json::json;

    /// One alert per silence, however often the watchdog reconnects in it; "back" on the next message; nothing when the
    /// feed is switched off meanwhile.
    #[test]
    fn eddn_quiet_alerts_once_per_silence() {
        const T: i64 = 1_800_000_000_000;
        let quiet = Some(FeedState::Quiet { since_unix_ms: T, heard: true });
        let live = Some(FeedState::Live);
        let mut w = QuietWatch::default();
        assert!(w.step(live, T, T).is_none(), "live and never quiet: nothing to say");
        let first = w.step(quiet, T, T + 130_000).expect("goes quiet");
        assert_eq!(first.title, "EDDN quiet");
        assert!(first.detail.contains("maintenance") && first.detail.contains("can't tell"), "{}", first.detail);
        assert!(w.step(quiet, T, T + 131_000).is_none());
        // The watchdog drops the silent socket and connects again, and the state isn't quiet for a moment (connecting,
        // or live on a connection still having its moment): the same silence, nothing arrived.
        assert!(w.step(Some(FeedState::Connecting { again: true }), T, T + 250_000).is_none());
        assert!(w.step(live, T, T + 255_000).is_none());
        assert!(w.step(quiet, T, T + 265_000).is_none());
        let back = w.step(live, T + 600_000, T + 600_000).expect("comes back with a frame");
        assert_eq!(back.title, "EDDN is back");
        assert!(back.detail.contains("10 min"), "{}", back.detail);
        assert!(w.step(live, T + 601_000, T + 601_000).is_none());
        // A new silence alerts again; switching the feed off ends it without a word.
        assert!(w.step(Some(FeedState::Quiet { since_unix_ms: T + 700_000, heard: true }), T + 700_000, T + 830_000).is_some());
        assert!(w.step(None, 0, T + 840_000).is_none());
        assert!(w.step(live, T + 900_000, T + 900_000).is_none(), "switched off and on: no \"back\"");
    }

    /// The database opens on a thread of its own: `first` runs there with it, a journal line read meanwhile waits and
    /// lands once it's open (its thread waits for the open, which ends after `first`); a database that can't be opened
    /// takes no lines and says why.
    #[test]
    fn journal_read_while_the_database_opens_waits_for_it() {
        let dir = std::env::temp_dir().join(format!("nexus-app-test-opening-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let (gate, held) = crossbeam_channel::bounded::<()>(1);
        let ran = Arc::new(AtomicBool::new(false));
        let first_ran = ran.clone();
        let mut svc = MarketService::open(&dir, &egui::Context::default(), move |_| {
            // Held until the line below is read, so it's read while the database is still opening.
            let _ = held.recv_timeout(Duration::from_secs(10));
            first_ran.store(true, Ordering::SeqCst);
        });
        let mut sink = svc.history_sink().expect("lines are taken while it opens");
        sink("FSDJump", r#"{ "timestamp":"2026-12-01T10:00:00Z", "event":"FSDJump", "StarSystem":"Waiting Star", "SystemAddress":424242, "StarPos":[1.0,2.0,3.0], "Population":0 }"#);
        assert!(db_opening() && svc.poll(rt.handle()).is_none() && svc.db.is_none(), "still opening");
        gate.send(()).unwrap();
        let db = svc.wait_open(rt.handle()).unwrap_or_else(|| panic!("it opens: {:?}", svc.db_error));
        assert!(ran.load(Ordering::SeqCst) && !db_opening());
        assert!(svc.poll(rt.handle()).is_none(), "the database is handed over once");
        let mut found = None;
        for _ in 0..100 {
            db.flush().unwrap();
            found = db.system_by_id(424242).unwrap();
            if found.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(found.map(|s| s.name).as_deref(), Some("Waiting Star"));
        drop((sink, svc, db));
        let _ = std::fs::remove_dir_all(&dir);

        // A file where the data folder should be: the database can't be opened.
        let file = std::env::temp_dir().join(format!("nexus-app-test-not-a-folder-{}", std::process::id()));
        std::fs::write(&file, "not a folder").unwrap();
        let mut svc = MarketService::open(&file, &egui::Context::default(), |_| panic!("never opened"));
        assert!(svc.wait_open(rt.handle()).is_none());
        assert!(svc.db.is_none() && svc.db_error.as_deref().is_some_and(|e| e.starts_with("Cannot open the market database")));
        assert!(svc.history_sink().is_none());
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn price_alert_fires_for_the_matching_market_only() {
        let t = TempDb::new("alerts");
        let db = t.db();
        let rule = PriceWatch { commodity: "Gold".into(), sell: true, price: 50_000, max_ly: 20.0, min_pad: Some('L'), carriers: false, restricted_carriers: false, min_qty: 10, enabled: true };
        let state = Arc::new(RwLock::new(WatchState { rules: vec![(rule, db.commodity_symbol("Gold"))], origin: Some([0.0; 3]), own_carriers: [None; 2] }));
        let (tx, rx) = crossbeam_channel::unbounded();
        start_watcher(db.clone(), state, tx, egui::Context::default());

        station(db, ("Far", 1003, 100.0), "Far Port", 5003, json!([good("gold", 0, 0, 70_000, 80)])); // too far
        station(db, ("Beta", 1002, 10.0), "Beta Hub", 5002, json!([good("gold", 0, 0, 40_000, 80)])); // too cheap
        station(db, ("Gamma", 1004, 5.0), "Gamma Dock", 5004, json!([good("gold", 0, 0, 65_000, 5)])); // demand too low
        station(db, ("Alpha", 1001, 0.0), "Alpha Port", 5001, json!([good("gold", 0, 0, 60_000, 80)])); // match
        db.flush().unwrap();

        let a = rx.recv_timeout(Duration::from_secs(5)).expect("an alert for Alpha Port");
        assert_eq!(a.title, "Gold sells for 60,000 Cr");
        assert!(a.detail.contains("Alpha Port") && a.detail.contains("0.0 ly"), "{}", a.detail);
        assert!(a.speech.as_deref().is_some_and(|s| s.contains("60 thousand credits")));
        // The same market again within the cooldown stays quiet.
        station(db, ("Alpha", 1001, 0.0), "Alpha Port", 5001, json!([good("gold", 0, 0, 61_000, 80)]));
        db.flush().unwrap();
        assert!(rx.recv_timeout(Duration::from_millis(700)).is_err(), "only one alert");
    }

    #[test]
    fn price_alert_skips_restricted_carriers_unless_own_or_opted_in() {
        let t = TempDb::new("alerts-carriers");
        let db = t.db();
        let now = nexus_journal::Timestamp::now().0;
        let rule = PriceWatch { commodity: "Gold".into(), sell: true, price: 50_000, max_ly: 20.0, min_pad: Some('L'), carriers: true, restricted_carriers: false, min_qty: 10, enabled: true };
        let state = Arc::new(RwLock::new(WatchState { rules: vec![(rule.clone(), db.commodity_symbol("Gold"))], origin: Some([0.0; 3]), own_carriers: [Some(6002), None] }));
        let (tx, rx) = crossbeam_channel::unbounded();
        start_watcher(db.clone(), state.clone(), tx, egui::Context::default());

        let carrier_market = |id: u64, name: &str, access: &str, price: i64| {
            let sys = nexus_galaxy::Ingest::System(nexus_galaxy::SystemUpdate { id64: 2001, name: "Alpha".into(), pos: Some([0.0; 3]), timestamp: now, details: None, source: nexus_galaxy::Source::Eddn });
            let mkt = nexus_galaxy::Ingest::Market(nexus_galaxy::MarketSnapshot {
                market_id: id,
                system_name: "Alpha".into(),
                station_name: name.into(),
                station_type: Some("FleetCarrier".into()),
                carrier_docking_access: Some(access.into()),
                timestamp: now,
                items: vec![nexus_galaxy::MarketItem { symbol: "gold".into(), buy: 0, sell: price, mean: 0, stock: 0, stock_bracket: None, demand: 100, demand_bracket: Some(2) }],
                source: nexus_galaxy::Source::Eddn,
                ..Default::default()
            });
            db.ingest_many(vec![sys, mkt]);
        };

        // Someone else's restricted carrier stays silent.
        carrier_market(6001, "LOCK-01", "none", 90_000);
        db.flush().unwrap();
        assert!(rx.recv_timeout(Duration::from_millis(500)).is_err(), "restricted carrier skipped");

        // Commander's own restricted carrier still alerts, and an open carrier alerts too.
        carrier_market(6002, "MINE-02", "none", 91_000);
        carrier_market(6003, "OPEN-03", "all", 92_000);
        db.flush().unwrap();
        let mut fired = [rx.recv_timeout(Duration::from_secs(5)).expect("first alert"), rx.recv_timeout(Duration::from_secs(5)).expect("second alert")];
        fired.sort_by(|a, b| a.detail.cmp(&b.detail));
        assert!(fired[0].detail.contains("MINE-02") && fired[0].detail.contains("owner only"), "{}", fired[0].detail);
        assert!(fired[1].detail.contains("OPEN-03") && fired[1].detail.contains("(open)"), "{}", fired[1].detail);

        // Opting into restricted carriers allows alerts from other restricted carriers.
        state.write().rules = vec![(PriceWatch { restricted_carriers: true, ..rule }, db.commodity_symbol("Gold"))];
        carrier_market(6004, "SQDN-04", "squadron", 93_000);
        db.flush().unwrap();
        let a = rx.recv_timeout(Duration::from_secs(5)).expect("restricted alert when opted in");
        assert!(a.detail.contains("SQDN-04") && a.detail.contains("squadron"), "{}", a.detail);
    }

    /// Start-up history replay into the galaxy database with and without the body events, on this
    /// PC's journals plus a synthetic heavy explorer (the commander's planet scans repeated across
    /// many systems). `cargo test -p nexus-app -- --ignored history_replay_cost --nocapture`
    #[test]
    #[ignore]
    fn history_replay_cost() {
        const OLD: [&str; 7] = ["FSDJump", "Location", "CarrierJump", "Docked", "SAASignalsFound", "ApproachSettlement", "Market"];
        let Some(dir) = nexus_journal::default_journal_dir() else { return };
        let files = nexus_journal::list_journal_files(&dir).unwrap_or_default();
        let mut lines: Vec<(String, String)> = Vec::new();
        for f in &files {
            let Ok(text) = std::fs::read_to_string(&f.path) else { continue };
            for line in text.lines() {
                if let Some((_, name)) = nexus_journal::raw::scan_line(line) {
                    lines.push((name.to_string(), line.to_string()));
                }
            }
        }
        // What the core thread pays in the sink (filter + copy), and what the galaxy-history thread and
        // the writer pay (parse + convert + commit), for a filter.
        let replay = |label: &str, input: &[(String, String)], keep: &dyn Fn(&str, &str) -> bool| {
            let t = TempDb::new(&format!("replay-{label}"));
            let db = t.db();
            let started = Instant::now();
            let sent: Vec<(String, String)> = input.iter().filter(|(n, l)| keep(n, l)).map(|(n, l)| (n.clone(), l.clone())).collect();
            let sink = started.elapsed();
            let started = Instant::now();
            let mut items = 0;
            for (name, line) in &sent {
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(line) {
                    items += db.ingest_journal(name, &v);
                }
            }
            let parse = started.elapsed();
            db.flush().unwrap();
            let total = started.elapsed();
            let id64s: rustc_hash::FxHashSet<u64> = sent
                .iter()
                .filter_map(|(_, l)| serde_json::from_str::<serde_json::Value>(l).ok()?.get("SystemAddress")?.as_u64())
                .collect();
            let bodies: usize = id64s.iter().map(|id| db.bodies_in_system(*id).map(|b| b.len()).unwrap_or(0)).sum();
            println!(
                "{label:>14}: {} lines -> {} forwarded ({:.1} ms sink), {items} items, parse+convert {:.0} ms, committed after {:.0} ms; {bodies} body rows",
                input.len(),
                sent.len(),
                sink.as_secs_f64() * 1e3,
                parse.as_secs_f64() * 1e3,
                total.as_secs_f64() * 1e3
            );
        };
        replay("before", &lines, &|n, _| OLD.contains(&n));
        replay("with bodies", &lines, &|n, l| relevant(n, l));
        replay("no pre-filter", &lines, &|n, _| RELEVANT.contains(&n));
        // A heavy explorer: every Scan line of this history, repeated in 400 different systems.
        let scans: Vec<&(String, String)> = lines.iter().filter(|(n, _)| n == "Scan").collect();
        let mut heavy: Vec<(String, String)> = Vec::new();
        for k in 0..400u64 {
            for (n, l) in &scans {
                let Ok(mut v) = serde_json::from_str::<serde_json::Value>(l) else { continue };
                let addr = v["SystemAddress"].as_u64().unwrap_or(0) + k * 1_000_003;
                v["SystemAddress"] = serde_json::json!(addr);
                heavy.push((n.clone(), v.to_string()));
            }
        }
        replay("heavy explorer", &heavy, &|n, l| relevant(n, l));
    }

    /// Streams Spansh's small daily systems dump (~4 MB) through the HTTP reader into a scratch
    /// database. Needs the network: `cargo test -p nexus-app -- --ignored streams_spansh`.
    #[test]
    #[ignore]
    fn streams_spansh_dump_over_http() {
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
        let dir = std::env::temp_dir().join(format!("nexus-import-test-{}", std::process::id()));
        let db = GalaxyDb::open(dir.join("galaxy.db")).unwrap();
        let (reader, total) = http_reader("https://downloads.spansh.co.uk/systems_1day.json.gz", rt.handle()).unwrap();
        let t = Instant::now();
        let sum = db.import_spansh_dump(reader, |_| true).unwrap();
        println!("{total:?} bytes -> {} systems in {:?}", sum.progress.systems, t.elapsed());
        assert!(total.unwrap_or(0) > 1_000_000);
        assert_eq!(sum.progress.bytes_read, total.unwrap());
        assert!(sum.progress.systems > 10_000, "{sum:?}");
        assert!(sum.stream_error.is_none(), "{sum:?}");
        drop(db);
        let _ = std::fs::remove_dir_all(dir);
    }
}
