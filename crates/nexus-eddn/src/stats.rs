//! Live subscriber statistics, shared with the UI through an `Arc`.

use parking_lot::Mutex;
use serde::Serialize;
use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};

/// One line for a UI ticker. Never contains uploader names or IDs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Headline {
    pub unix_ms: i64,
    /// Short schema name, e.g. `commodity/3`, `journal/1`.
    pub schema: String,
    pub text: String,
}

/// Counters of the EDDN subscriber. All methods are cheap and lock-free except the ones returning
/// collections.
#[derive(Debug)]
pub struct EddnStats {
    connected: AtomicBool,
    started_unix_ms: i64,
    total: AtomicU64,
    duplicates: AtomicU64,
    test_dropped: AtomicU64,
    decode_errors: AtomicU64,
    dropped_backlog: AtomicU64,
    ingested: AtomicU64,
    /// Filled by the database writer as it commits what the feed sent (see [`EddnStatsSnapshot::stored`]).
    stored: Arc<AtomicU64>,
    connects: AtomicU64,
    last_message_unix_ms: AtomicI64,
    /// When the socket last received a frame of any kind (duplicates, `/test` and ones that don't decode too); 0 = none.
    last_frame_unix_ms: AtomicI64,
    /// When the current (or last) connection was made; 0 = never.
    connected_unix_ms: AtomicI64,
    /// Connections in a row the watchdog ended for silence, each made at once: cleared by a frame, a connection that
    /// failed or a receive error. At 1 or more the silence has outlasted a fresh connection already.
    silent_drops: AtomicU64,
    /// True while replaying missed RogueBeacon history before reaching live tail.
    catching_up: AtomicBool,
    /// True when the current transport uses signed STH heartbeats (RogueBeacon WSS) rather than raw ZMQ silence.
    heartbeated: AtomicBool,
    /// Latest committed RogueBeacon log sequence number (0 when not using RogueBeacon or none yet).
    cursor_seq: AtomicU64,
    headline_capacity: usize,
    inner: Mutex<Inner>,
}

#[derive(Debug, Default)]
struct Inner {
    per_schema: BTreeMap<String, u64>,
    /// (unix second, messages in that second), newest at the back; covers the last minute.
    per_second: VecDeque<(i64, u32)>,
    headlines: VecDeque<Headline>,
    last_error: Option<String>,
    /// Active relay/mirror identifier (e.g. `"origin-eu1"` or `"mirror-eu2"`).
    server_id: Option<String>,
}

/// Plain copy of [`EddnStats`] for display.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct EddnStatsSnapshot {
    pub connected: bool,
    pub started_unix_ms: i64,
    /// Decoded messages (excluding `/test` schemas and duplicates).
    pub total_messages: u64,
    /// Messages in the last 60 seconds.
    pub messages_per_minute: u64,
    pub duplicates: u64,
    pub test_dropped: u64,
    pub decode_errors: u64,
    /// Frames dropped because the decoder fell behind.
    pub dropped_backlog: u64,
    /// Database items queued from EDDN.
    pub ingested: u64,
    /// Of those, the ones that changed the database, once committed: a scan of a body it doesn't keep (most are
    /// bare rock), a market report older than the one it has, or a report that changes nothing isn't counted.
    pub stored: u64,
    /// Successful connections (1 = connected once, never reconnected).
    pub connects: u64,
    pub last_message_unix_ms: Option<i64>,
    /// Per schema (`commodity/3`, `journal/1`, ...), most frequent first.
    pub per_schema: Vec<(String, u64)>,
    /// Newest first.
    pub recent_headlines: Vec<Headline>,
    pub last_error: Option<String>,
    /// Active RogueBeacon node id (`"origin-eu1"`, `"mirror-eu2"`, ...), if connected to RogueBeacon.
    pub server_id: Option<String>,
    /// Last verified RogueBeacon sequence number (0 when raw ZMQ or none yet).
    pub cursor_seq: u64,
}

/// How long the whole stream must stay silent before the feed counts as quiet ([`FeedState::Quiet`]).
///
/// A FIRST GUESS, not measured: nobody has recorded what the stream does during the game's weekly maintenance or an
/// EDDN outage (it may carry a trickle of stragglers rather than nothing). Don't ship it in a release until it has
/// been. What it rests on: normal traffic is about 8.5 messages a second (docs/research/eddn.md, "Volume"), so even a
/// quiet night hour sends hundreds a minute and two minutes without a single frame doesn't happen while the game and
/// EDDN are up; a merely slow minute is never this. The subscriber's watchdog drops a socket silent for 120 s and
/// connects again (`EddnConfig::watchdog`); quiet needs a connection made after the last frame (see [`feed_state`]),
/// so in practice it shows about 125 s into a silence (the watchdog, then its 5 s first backoff).
pub const QUIET_AFTER_MS: i64 = 120_000;

/// How long a fresh connection must carry nothing before a silence counts as quiet, unless the watchdog already ended
/// one for silence. Without it, the moment a dropped connection comes back after a long outage of this PC's own
/// network would read as quiet before the relay's first message arrived. At about 8.5 messages a second, 10 s of
/// nothing on a connection the relay accepted is no accident.
pub const FRESH_SILENT_MS: i64 = 10_000;

/// What the feed is doing, for the toolbar: connecting, live, or connected and silent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FeedState {
    /// Not connected: starting, or connecting again after the connection dropped (`again`).
    Connecting { again: bool },
    /// Connected and replaying missed RogueBeacon history up to the live tail.
    CatchingUp,
    /// Connected, and the stream has carried something within [`QUIET_AFTER_MS`] (or the connection is older than the
    /// last frame, so the watchdog hasn't had its say yet).
    Live,
    /// Connected on a connection made after the last frame, and nothing at all has arrived for [`QUIET_AFTER_MS`] or
    /// more. `since_unix_ms`: the last frame, or when listening started if none ever came (`heard` false).
    Quiet { since_unix_ms: i64, heard: bool },
}

/// What [`feed_state`] decides from (times in unix ms, 0 = never).
#[derive(Debug, Clone, Copy, Default)]
pub struct Counters {
    pub connected: bool,
    /// Successful connections so far.
    pub connects: u64,
    /// When the current (or last) connection was made.
    pub connected_ms: i64,
    /// Connections in a row the watchdog ended for silence, each reconnected at once (none failed in between).
    pub silent_drops: u64,
    pub last_frame_ms: i64,
    /// When the subscriber started listening.
    pub started_ms: i64,
}

/// [`FeedState`] from the counters, at `now_ms`.
///
/// Quiet only on a connection made after the last frame: a socket that went silent while open could be stale (this
/// PC's network dropped, it woke from sleep), and that isn't the stream going silent. A fresh connection that the relay
/// accepted and that still carries nothing is, once it has had [`FRESH_SILENT_MS`] to carry something, or at once when
/// the silence already outlasted a fresh connection (the watchdog ended one for silence and connecting again worked).
pub fn feed_state(c: Counters, now_ms: i64) -> FeedState {
    if !c.connected {
        return FeedState::Connecting { again: c.connects > 0 };
    }
    let heard = c.last_frame_ms > 0;
    let since = if heard { c.last_frame_ms } else { c.started_ms };
    let proven = c.silent_drops > 0 || now_ms - c.connected_ms >= FRESH_SILENT_MS;
    if c.connected_ms > c.last_frame_ms && proven && now_ms - since >= QUIET_AFTER_MS {
        FeedState::Quiet { since_unix_ms: since, heard }
    } else {
        FeedState::Live
    }
}

pub(crate) fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

impl EddnStats {
    pub(crate) fn new(headline_capacity: usize) -> EddnStats {
        EddnStats {
            connected: AtomicBool::new(false),
            started_unix_ms: now_ms(),
            total: AtomicU64::new(0),
            duplicates: AtomicU64::new(0),
            test_dropped: AtomicU64::new(0),
            decode_errors: AtomicU64::new(0),
            dropped_backlog: AtomicU64::new(0),
            ingested: AtomicU64::new(0),
            stored: Arc::new(AtomicU64::new(0)),
            connects: AtomicU64::new(0),
            last_message_unix_ms: AtomicI64::new(0),
            last_frame_unix_ms: AtomicI64::new(0),
            connected_unix_ms: AtomicI64::new(0),
            silent_drops: AtomicU64::new(0),
            catching_up: AtomicBool::new(false),
            heartbeated: AtomicBool::new(false),
            cursor_seq: AtomicU64::new(0),
            headline_capacity: headline_capacity.max(1),
            inner: Mutex::new(Inner::default()),
        }
    }

    pub fn is_connected(&self) -> bool {
        self.connected.load(Ordering::Relaxed)
    }

    /// Connecting, catching up, live or quiet, now (see [`feed_state`]).
    pub fn feed(&self) -> FeedState {
        self.feed_at(now_ms())
    }

    pub fn feed_at(&self, now_ms: i64) -> FeedState {
        let connected = self.is_connected();
        if !connected {
            return FeedState::Connecting { again: self.connects.load(Ordering::Relaxed) > 0 };
        }
        if self.catching_up.load(Ordering::Relaxed) {
            return FeedState::CatchingUp;
        }
        if self.heartbeated.load(Ordering::Relaxed) {
            // Heartbeated RogueBeacon transport: socket liveness is proven by 20 s signed STHs,
            // so upstream silence is determined directly from `last_frame_unix_ms` (which only
            // advances on real data events or verified STH `last_event_ms`, never on silent heartbeats).
            let last_ev = self.last_frame_unix_ms.load(Ordering::Relaxed);
            let connected_ms = self.connected_unix_ms.load(Ordering::Relaxed);
            let heard = last_ev > 0;
            let since = if heard { last_ev } else { self.started_unix_ms };
            if now_ms - connected_ms >= FRESH_SILENT_MS && now_ms - since >= QUIET_AFTER_MS {
                return FeedState::Quiet { since_unix_ms: since, heard };
            }
            return FeedState::Live;
        }
        feed_state(
            Counters {
                connected,
                connects: self.connects.load(Ordering::Relaxed),
                connected_ms: self.connected_unix_ms.load(Ordering::Relaxed),
                silent_drops: self.silent_drops.load(Ordering::Relaxed),
                last_frame_ms: self.last_frame_unix_ms.load(Ordering::Relaxed),
                started_ms: self.started_unix_ms,
            },
            now_ms,
        )
    }

    /// When the socket last received anything (unix ms; 0 = never).
    pub fn last_frame_unix_ms(&self) -> i64 {
        self.last_frame_unix_ms.load(Ordering::Relaxed)
    }

    pub fn total_messages(&self) -> u64 {
        self.total.load(Ordering::Relaxed)
    }

    /// Messages received in the last 60 seconds.
    pub fn messages_per_minute(&self) -> u64 {
        self.messages_per_minute_at(now_ms())
    }

    /// Messages received in the 60 seconds up to `now_ms`. Seconds after it (recorded before the clock was set back)
    /// don't count.
    fn messages_per_minute_at(&self, now_ms: i64) -> u64 {
        let now = now_ms / 1000;
        let inner = self.inner.lock();
        inner
            .per_second
            .iter()
            .filter(|(s, _)| *s > now - 60 && *s <= now)
            .map(|(_, n)| u64::from(*n))
            .sum()
    }

    /// Newest first.
    pub fn headlines(&self, max: usize) -> Vec<Headline> {
        self.inner
            .lock()
            .headlines
            .iter()
            .rev()
            .take(max)
            .cloned()
            .collect()
    }

    pub fn snapshot(&self) -> EddnStatsSnapshot {
        let mpm = self.messages_per_minute();
        let inner = self.inner.lock();
        let mut per_schema: Vec<(String, u64)> = inner
            .per_schema
            .iter()
            .map(|(k, v)| (k.clone(), *v))
            .collect();
        per_schema.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        let last = self.last_message_unix_ms.load(Ordering::Relaxed);
        EddnStatsSnapshot {
            connected: self.is_connected(),
            started_unix_ms: self.started_unix_ms,
            total_messages: self.total.load(Ordering::Relaxed),
            messages_per_minute: mpm,
            duplicates: self.duplicates.load(Ordering::Relaxed),
            test_dropped: self.test_dropped.load(Ordering::Relaxed),
            decode_errors: self.decode_errors.load(Ordering::Relaxed),
            dropped_backlog: self.dropped_backlog.load(Ordering::Relaxed),
            ingested: self.ingested.load(Ordering::Relaxed),
            stored: self.stored.load(Ordering::Relaxed),
            connects: self.connects.load(Ordering::Relaxed),
            last_message_unix_ms: (last > 0).then_some(last),
            per_schema,
            recent_headlines: inner.headlines.iter().rev().cloned().collect(),
            last_error: inner.last_error.clone(),
            server_id: inner.server_id.clone(),
            cursor_seq: self.cursor_seq.load(Ordering::Relaxed),
        }
    }

    // --- updates (crate-internal) ---

    pub(crate) fn set_heartbeated(&self, yes: bool) {
        self.heartbeated.store(yes, Ordering::Relaxed);
    }

    pub(crate) fn set_catching_up(&self, yes: bool) {
        self.catching_up.store(yes, Ordering::Relaxed);
    }

    pub(crate) fn set_server_id(&self, id: Option<String>) {
        self.inner.lock().server_id = id;
    }

    pub(crate) fn set_cursor_seq(&self, seq: u64) {
        self.cursor_seq.fetch_max(seq, Ordering::Relaxed);
    }

    /// Records verified upstream event activity (never called on silent heartbeats).
    pub(crate) fn upstream_activity(&self, at_ms: i64) {
        if at_ms > 0 {
            self.last_frame_unix_ms.fetch_max(at_ms, Ordering::Relaxed);
            self.silent_drops.store(0, Ordering::Relaxed);
        }
    }

    /// Records a replayed message without inflating the live 60-second `messages_per_minute` rate.
    pub(crate) fn replay_message(&self, schema: &str, at_ms: i64, headline: Option<String>) {
        self.total.fetch_add(1, Ordering::Relaxed);
        self.last_message_unix_ms.fetch_max(at_ms, Ordering::Relaxed);
        let mut inner = self.inner.lock();
        *inner.per_schema.entry(schema.to_string()).or_insert(0) += 1;
        if let Some(text) = headline {
            if inner.headlines.len() >= self.headline_capacity {
                inner.headlines.pop_front();
            }
            inner.headlines.push_back(Headline {
                unix_ms: at_ms,
                schema: schema.to_string(),
                text,
            });
        }
    }

    pub(crate) fn set_connected(&self, connected: bool) {
        self.set_connected_at(connected, now_ms());
    }

    pub(crate) fn set_connected_at(&self, connected: bool, at_ms: i64) {
        if connected && !self.connected.swap(true, Ordering::Relaxed) {
            self.connected_unix_ms.store(at_ms, Ordering::Relaxed);
            self.connects.fetch_add(1, Ordering::Relaxed);
        } else if !connected {
            self.connected.store(false, Ordering::Relaxed);
        }
    }

    pub(crate) fn set_error(&self, e: impl std::fmt::Display) {
        self.inner.lock().last_error = Some(e.to_string());
    }

    pub(crate) fn duplicate(&self) {
        self.duplicates.fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn test_dropped(&self) {
        self.test_dropped.fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn decode_error(&self) {
        self.decode_errors.fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn backlog_drop(&self) {
        self.dropped_backlog.fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn ingested(&self, n: usize) {
        self.ingested.fetch_add(n as u64, Ordering::Relaxed);
    }

    /// The counter the database writer adds the stored items to.
    pub(crate) fn stored_counter(&self) -> Arc<AtomicU64> {
        self.stored.clone()
    }

    /// The socket received a frame, whatever it holds: what the watchdog and [`FeedState::Quiet`] go by.
    pub(crate) fn frame(&self, at_ms: i64) {
        self.last_frame_unix_ms.store(at_ms, Ordering::Relaxed);
        self.silent_drops.store(0, Ordering::Relaxed);
    }

    /// The watchdog ended a connection that had carried nothing for its whole timeout.
    pub(crate) fn silent_drop(&self) {
        self.silent_drops.fetch_add(1, Ordering::Relaxed);
    }

    /// A connection failed or broke: what comes next proves nothing about the stream until it has had its moment.
    pub(crate) fn broken(&self) {
        self.silent_drops.store(0, Ordering::Relaxed);
    }

    /// The watchdog ended a connection after its timeout of silence. One that had `carried` frames went dead (the PC
    /// slept, the network changed, the relay restarted): broken, not the stream going silent. Only one that never
    /// carried anything says the stream is silent.
    pub(crate) fn watchdog(&self, carried: bool) {
        if carried { self.broken() } else { self.silent_drop() }
    }

    /// One accepted message of `schema`.
    pub(crate) fn message(&self, schema: &str, at_ms: i64, headline: Option<String>) {
        self.total.fetch_add(1, Ordering::Relaxed);
        self.last_message_unix_ms.store(at_ms, Ordering::Relaxed);
        let sec = at_ms / 1000;
        let mut inner = self.inner.lock();
        *inner.per_schema.entry(schema.to_string()).or_insert(0) += 1;
        match inner.per_second.back_mut() {
            Some((s, n)) if *s == sec => *n += 1,
            _ => inner.per_second.push_back((sec, 1)),
        }
        while inner
            .per_second
            .front()
            .is_some_and(|(s, _)| *s <= sec - 60)
        {
            inner.per_second.pop_front();
        }
        if let Some(text) = headline {
            if inner.headlines.len() >= self.headline_capacity {
                inner.headlines.pop_front();
            }
            inner.headlines.push_back(Headline {
                unix_ms: at_ms,
                schema: schema.to_string(),
                text,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rolling_rate_and_headlines() {
        let s = EddnStats::new(3);
        let now = now_ms();
        for i in 0..5 {
            s.message("journal/1", now - 1000 * i, Some(format!("h{i}")));
        }
        s.message("commodity/3", now - 120_000, None); // too old for the rolling rate
        assert_eq!(s.total_messages(), 6);
        // the old message evicted nothing (it arrived last but is older); count only the last minute
        assert_eq!(s.messages_per_minute(), 5);
        let snap = s.snapshot();
        assert_eq!(snap.per_schema[0], ("journal/1".to_string(), 5));
        assert_eq!(snap.recent_headlines.len(), 3);
        assert_eq!(snap.recent_headlines[0].text, "h4");
        s.set_connected(true);
        s.set_connected(true);
        s.set_connected(false);
        s.set_connected(true);
        assert_eq!(s.snapshot().connects, 2);
    }

    /// The clock set back half an hour: what arrived before counts no more in the rate.
    #[test]
    fn the_rate_leaves_out_seconds_after_now() {
        let s = EddnStats::new(1);
        for i in 0..5 {
            s.message("journal/1", T0 + 1000 * i, None);
        }
        assert_eq!(s.messages_per_minute_at(T0 + 5_000), 5);
        s.message("journal/1", T0 - 1_800_000, None);
        assert_eq!(s.messages_per_minute_at(T0 - 1_800_000 + 500), 1);
    }

    const T0: i64 = 1_800_000_000_000;

    /// Connected at `connected_ms`, the last frame at `last_frame_ms`, listening since T0.
    fn up(connected_ms: i64, last_frame_ms: i64, silent_drops: u64) -> Counters {
        Counters { connected: true, connects: 1 + silent_drops, connected_ms, silent_drops, last_frame_ms, started_ms: T0 }
    }

    #[test]
    fn quiet_only_after_the_threshold() {
        // Connected at T0 + 1 s, nothing ever arrived: silence counts from when listening started.
        let at = |now| feed_state(up(T0 + 1_000, 0, 0), now);
        assert_eq!(at(T0 + 60_000), FeedState::Live, "a slow or empty minute isn't quiet");
        assert_eq!(at(T0 + QUIET_AFTER_MS - 1), FeedState::Live);
        assert_eq!(at(T0 + QUIET_AFTER_MS), FeedState::Quiet { since_unix_ms: T0, heard: false });
        // Heard at T0 + 10 s; the watchdog ended that connection at + 130 s and connected again at + 135 s.
        let at = |now| feed_state(up(T0 + 135_000, T0 + 10_000, 1), now);
        assert_eq!(at(T0 + 135_000), FeedState::Quiet { since_unix_ms: T0 + 10_000, heard: true });
    }

    /// A silence that lasts: the watchdog ends a connection every two minutes and connects again at once. The first
    /// connection it ends had carried frames, so it may have gone stale: the next one gets its moment, then reads quiet.
    /// From then on (each connection it ends carried nothing) it never reads as live, before or after each reconnection.
    #[test]
    fn a_long_silence_stays_quiet_through_the_watchdog() {
        let s = EddnStats::new(1);
        let last = T0 + 10_000;
        s.set_connected_at(true, T0);
        s.frame(last);
        let mut connected = T0;
        let mut carried = true;
        for round in 0..3 {
            // The watchdog: 120 s after the last frame or connection, then 5 s of backoff.
            let dropped = connected.max(last) + 120_000;
            s.watchdog(std::mem::take(&mut carried));
            s.set_connected_at(false, dropped);
            assert!(matches!(s.feed_at(dropped + 1_000), FeedState::Connecting { again: true }));
            connected = dropped + 5_000;
            s.set_connected_at(true, connected);
            let quiet = FeedState::Quiet { since_unix_ms: last, heard: true };
            if round == 0 {
                for now in [connected, connected + 1, connected + FRESH_SILENT_MS - 1] {
                    assert_eq!(s.feed_at(now), FeedState::Live, "a stale connection, ended: at {}", now - T0);
                }
                assert_eq!(s.feed_at(connected + FRESH_SILENT_MS), quiet);
            } else {
                for now in [connected, connected + 1, connected + FRESH_SILENT_MS / 2, connected + 119_000] {
                    assert_eq!(s.feed_at(now), quiet, "at {}", now - T0);
                }
            }
        }
    }

    /// The PC slept (or the network changed): the connection that carried frames went dead, the watchdog ended it and
    /// connecting again worked. Not quiet while the relay's first frame on the new connection is on its way.
    #[test]
    fn a_stale_connection_ended_is_not_quiet() {
        let s = EddnStats::new(1);
        s.set_connected_at(true, T0);
        s.frame(T0 + 5_000);
        s.watchdog(true);
        s.set_connected(false);
        s.set_connected_at(true, T0 + 130_000);
        assert_eq!(s.feed_at(T0 + 130_200), FeedState::Live);
        // One that never carried anything is the stream's silence.
        s.watchdog(false);
        s.set_connected(false);
        s.set_connected_at(true, T0 + 260_000);
        assert!(matches!(s.feed_at(T0 + 260_200), FeedState::Quiet { .. }));
    }

    /// A run that has just started and connected, nothing arrived yet: live (the rate reads 0/min), never quiet, until
    /// the threshold of silence has passed since listening started.
    #[test]
    fn just_connected_is_not_quiet() {
        let s = EddnStats::new(1);
        let start = s.started_unix_ms;
        s.set_connected_at(true, start + 1_500);
        for after in [1_500, 2_000, 10_000, 60_000, QUIET_AFTER_MS - 1] {
            assert_eq!(s.feed_at(start + after), FeedState::Live, "{after} ms after starting");
        }
        // Slow to connect (40 s): still counted from when listening started, and only once the connection had its moment.
        let c = Counters { connected: true, connects: 1, connected_ms: T0 + 40_000, silent_drops: 0, last_frame_ms: 0, started_ms: T0 };
        assert_eq!(feed_state(c, T0 + 42_000), FeedState::Live);
    }

    #[test]
    fn coming_back_after_an_outage_is_not_quiet_at_once() {
        // This PC was offline ten minutes (connections failed, which clears the watchdog's count); the connection is
        // back a second ago and nothing has arrived yet.
        let c = up(T0 + 600_000, T0, 0);
        assert_eq!(feed_state(c, T0 + 601_000), FeedState::Live);
        assert_eq!(feed_state(c, T0 + 600_000 + FRESH_SILENT_MS - 1), FeedState::Live, "the fresh connection gets its moment");
        assert_eq!(feed_state(c, T0 + 600_000 + FRESH_SILENT_MS), FeedState::Quiet { since_unix_ms: T0, heard: true });
    }

    #[test]
    fn a_connection_older_than_the_last_frame_is_never_quiet() {
        // The socket that last carried something: silent for 3 minutes, but it may be stale (the watchdog decides).
        assert_eq!(feed_state(up(T0, T0 + 5_000, 0), T0 + 185_000), FeedState::Live);
    }

    #[test]
    fn never_quiet_while_disconnected() {
        // Silent for ten minutes, but between connections: connecting, again or for the first time.
        let gone = Counters { connected: false, connects: 3, connected_ms: T0 + 1_000, silent_drops: 2, last_frame_ms: 0, started_ms: T0 };
        assert_eq!(feed_state(gone, T0 + 600_000), FeedState::Connecting { again: true });
        assert_eq!(feed_state(Counters { started_ms: T0, ..Default::default() }, T0 + 600_000), FeedState::Connecting { again: false });
    }

    #[test]
    fn the_next_frame_makes_it_live_again() {
        let s = EddnStats::new(1);
        let start = s.started_unix_ms;
        s.set_connected_at(true, start + 1_000);
        assert!(matches!(s.feed_at(start + QUIET_AFTER_MS + 1_000), FeedState::Quiet { heard: false, .. }));
        s.silent_drop();
        s.frame(start + QUIET_AFTER_MS + 2_000);
        assert_eq!(s.feed_at(start + QUIET_AFTER_MS + 3_000), FeedState::Live);
        assert_eq!(s.silent_drops.load(Ordering::Relaxed), 0, "a frame clears the watchdog's count");
        // The subscriber stopped (the feed switched off): never quiet, however long since.
        s.set_connected(false);
        assert!(matches!(s.feed_at(start + 10 * QUIET_AFTER_MS), FeedState::Connecting { .. }));
    }

    #[test]
    fn heartbeated_stream_stays_quiet_without_oscillating_and_replay_does_not_skew_rate() {
        let s = EddnStats::new(4);
        let start = s.started_unix_ms;
        s.set_heartbeated(true);
        s.set_connected_at(true, start + 1_000);
        // Replay increments total messages without skewing the live 60-second rate.
        s.set_catching_up(true);
        assert_eq!(s.feed_at(start + 2_000), FeedState::CatchingUp);
        s.replay_message("commodity/3", start - 86_400_000, Some("Market Sol".into()));
        assert_eq!(s.total_messages(), 1);
        assert_eq!(s.messages_per_minute_at(start + 2_000), 0);

        // Catch-up finishes; real event arrives at +5s.
        s.set_catching_up(false);
        s.upstream_activity(start + 5_000);
        assert_eq!(s.feed_at(start + 15_000), FeedState::Live);

        // Two minutes of silent heartbeats: `upstream_activity` isn't called with newer timestamps,
        // so it transitions cleanly to Quiet once and stays Quiet.
        let quiet_t = start + 5_000 + QUIET_AFTER_MS;
        assert_eq!(s.feed_at(quiet_t), FeedState::Quiet { since_unix_ms: start + 5_000, heard: true });
        assert_eq!(s.feed_at(quiet_t + 20_000), FeedState::Quiet { since_unix_ms: start + 5_000, heard: true });

        // Next real event arrives -> Live again.
        s.upstream_activity(quiet_t + 25_000);
        assert_eq!(s.feed_at(quiet_t + 26_000), FeedState::Live);
    }
}
