//! Per-service counters shown in the UI.

use nexus_journal::Timestamp;
use parking_lot::Mutex;
use serde::Serialize;

/// State of one upload service.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct ServiceStatus {
    /// Enabled in the configuration (and credentials present where required).
    pub enabled: bool,
    /// Messages/events waiting in the persistent queue.
    pub queued: usize,
    /// Messages/events accepted by the service.
    pub sent: u64,
    /// Messages/events rejected by the service or dropped after retries/expiry.
    pub failed: u64,
    /// The most recent error (rejection text, HTTP status, transport error), and when it happened.
    pub last_error: Option<String>,
    pub last_error_at: Option<Timestamp>,
    /// The service accepted something after that error.
    pub recovered: bool,
    /// When the service last accepted something.
    pub last_success: Option<Timestamp>,
    /// Set while sending is suspended (bad credentials, blocked software, rate limit, backoff).
    pub paused: Option<String>,
    /// `paused` is a stop until the settings change (a rejected key, a refused app), not a wait that ends by itself.
    pub stopped: bool,
    /// The account the service confirmed for the key (Inara: the commander and its profile).
    pub account: Option<Account>,
    /// A connection check is waiting for its turn (rate limits apply to checks too).
    pub checking: bool,
    /// The check can't be asked yet: Inara wants the commander's name with it, and no journal session in the live
    /// galaxy has given one so far (journals still being read, a beta or Legacy session, crewing for someone).
    pub waiting_for_commander: bool,
    /// EDSM and Inara: which commander the key uploads for (None for the services without an account, or no key).
    pub owner: Option<KeyOwner>,
    /// Events of another commander than the key's owner, left out (the normal state with two commanders, not an
    /// error), and the latest such commander.
    pub skipped: u64,
    pub skipped_cmdr: Option<String>,
    /// Events that waited for the user to say whose key it is and expired first (kept 7 days), apart from `failed`.
    pub held_expired: u64,
    /// EDDN only, while it is on: every message goes to EDDN's test schemas, which no listener reads, so nothing sent
    /// reaches anyone; and why (None: they go to the live schemas, but for a beta game client's).
    pub test_schemas: Option<TestSchemas>,
}

/// Why EDDN messages go to its test schemas ([`ServiceStatus::test_schemas`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum TestSchemas {
    /// This is a pre-release build of Elite Nexus (its version has a `-`, such as `0.9.0-beta.7`): its messages always
    /// go to the test schemas, whatever the Test mode switch says.
    PreRelease,
    /// The user switched Test mode on.
    TestMode,
}

/// Which commander an EDSM account or Inara key uploads for (see `owner.rs` for the rules).
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct KeyOwner {
    /// Uploads go for this commander only; None: for nobody until the user chooses (or Inara answers).
    pub cmdr: Option<String>,
    /// How that was decided (None with no `cmdr`).
    pub how: Option<crate::owner::OwnerHow>,
    /// The commanders in the journals, to choose from.
    pub commanders: Vec<String>,
    /// Their Frontier IDs, in the same order (empty where the journals give none): two commanders of one name are told
    /// apart by it, and [`crate::Uplink::choose_commander`] takes one.
    pub fids: Vec<String>,
    /// What tells them apart when two share a name (from the app: last played, ship), in the same order.
    pub notes: Vec<String>,
    /// The owner's Frontier ID (empty from journals that give none): which of two same-named commanders it is.
    pub cmdr_fid: Option<String>,
    /// Whom the key uploaded for before, when that is no longer sure (a hint for the choice).
    pub previous: Option<String>,
    /// No `cmdr` yet because Inara hasn't answered whose key it is (the check is on its way).
    pub asking_inara: bool,
    /// Inara refused to say whose key it is when asked naming no commander (its commander protection wants a name, and
    /// a key that may be another commander's is never told one): the user chooses.
    pub inara_needs_name: bool,
    /// Inara refused the key check that named no commander, in words that may or may not be its commander protection
    /// (`stopped` shows them): the page lets the user say whose key it is all the same, which asks again naming them.
    pub inara_refused_nameless: bool,
}

/// Who a service says the API key belongs to.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Account {
    pub name: String,
    /// Public profile page.
    pub url: Option<String>,
    /// The account's in-game commander name, when the service gave one (Inara's `commanderName`; `name` may be the
    /// user name instead, which is no commander's).
    pub cmdr_name: Option<String>,
}

/// Snapshot of every service, from [`crate::Uplink::status`].
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct UplinkStatus {
    pub eddn: ServiceStatus,
    pub edsm: ServiceStatus,
    pub inara: ServiceStatus,
    pub edastro: ServiceStatus,
    /// A second copy of the game is writing its own journal: nothing is taken from the companion files meanwhile.
    pub two_games: bool,
    /// Nothing went anywhere from the last live line, and why: [`crate::session::CREW`] (crewing another commander's
    /// ship), [`crate::session::CQC`] or [`crate::session::NOT_MAIN_GAME`] (an Operation, or a mode the game named that
    /// isn't the main game). None when it could go (or nothing was played yet).
    pub held_back: Option<&'static str>,
}

/// Live counters for one service (the `queued`/`enabled` fields are filled in at snapshot time).
#[derive(Debug, Default)]
pub(crate) struct Counters {
    inner: Mutex<ServiceStatus>,
}

impl Counters {
    pub fn sent(&self, n: u64) {
        let mut s = self.inner.lock();
        s.sent += n;
        s.last_success = Some(Timestamp::now());
        s.recovered = s.last_error.is_some();
    }

    pub fn failed(&self, n: u64, error: impl Into<String>) {
        let mut s = self.inner.lock();
        s.failed += n;
        s.last_error = Some(error.into());
        s.last_error_at = Some(Timestamp::now());
        s.recovered = false;
    }

    pub fn error(&self, error: impl Into<String>) {
        let mut s = self.inner.lock();
        s.last_error = Some(error.into());
        s.last_error_at = Some(Timestamp::now());
        s.recovered = false;
    }

    /// `n` events of `cmdr` left out: the key is another commander's.
    pub fn skipped(&self, n: u64, cmdr: &str) {
        let mut s = self.inner.lock();
        s.skipped += n;
        s.skipped_cmdr = Some(cmdr.to_string());
    }

    /// `n` events that waited for an owner to be named expired first.
    pub fn held_expired(&self, n: u64) {
        self.inner.lock().held_expired += n;
    }

    pub fn clear_skipped(&self) {
        let mut s = self.inner.lock();
        s.skipped = 0;
        s.skipped_cmdr = None;
    }

    /// Paused for a while (rate limit, backoff), or (None) sending again.
    pub fn set_paused(&self, reason: Option<String>) {
        let mut s = self.inner.lock();
        s.paused = reason;
        s.stopped = false;
    }

    /// Stopped until the settings change (a rejected key, a refused app).
    pub fn set_stopped(&self, reason: String) {
        let mut s = self.inner.lock();
        s.paused = Some(reason);
        s.stopped = true;
    }

    pub fn snapshot(&self, enabled: bool, queued: usize) -> ServiceStatus {
        let mut s = self.inner.lock().clone();
        s.enabled = enabled;
        s.queued = queued;
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_error_followed_by_a_success_is_history() {
        let c = Counters::default();
        c.error("connection reset");
        let s = c.snapshot(true, 0);
        assert!(s.last_error_at.is_some() && !s.recovered);
        c.sent(3);
        let s = c.snapshot(true, 0);
        assert!(s.recovered, "{s:?}");
        assert_eq!(s.last_error.as_deref(), Some("connection reset"), "kept, to show as earlier");
        // Accepted and rejected in one batch: the rejection is the news.
        c.sent(2);
        c.failed(1, "rejected");
        assert!(!c.snapshot(true, 0).recovered);
        // A success with no error before it isn't a recovery.
        let fresh = Counters::default();
        fresh.sent(1);
        assert!(!fresh.snapshot(true, 0).recovered);
    }
}
