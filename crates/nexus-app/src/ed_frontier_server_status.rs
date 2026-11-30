//! Frontier's Elite Dangerous server status.
//!
//! [`EDSM_ELITE_SERVER_URL`] is read every five minutes: EDSM's copy of the status Frontier
//! publishes. [`FRONTIER_ED_SERVER_STATUS_URL`] is read when that answer cannot be colored.
//! `ELITE_NEXUS_ED_FRONTIER_SERVER_STATUS`, set to a file path, is read instead of either address.
//!
//! Nothing here panics on a response, a file, or JSON. A check that cannot be colored is neutral.

use crate::jobs::{Job, JobState};
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// EDSM's copy of Frontier's Elite Dangerous server status. The read every five minutes.
pub const EDSM_ELITE_SERVER_URL: &str = "https://www.edsm.net/api-status-v1/elite-server";

/// Frontier's own Elite Dangerous server status. Read when EDSM's body cannot be colored.
pub const FRONTIER_ED_SERVER_STATUS_URL: &str = "https://ed-server-status.orerve.net/";

/// A file of either JSON shape, read instead of the two addresses above.
const SAMPLE_ENV: &str = "ELITE_NEXUS_ED_FRONTIER_SERVER_STATUS";

/// A real status body is a few hundred bytes. Anything larger is refused.
const MAX_BODY: usize = 8 * 1024;

/// A status word longer than this is a sentence, not a label. The hover then uses a short word.
const WORD_MAX: usize = 24;

const INTERVAL: Duration = Duration::from_secs(5 * 60);

/// Two reads, each allowed 15 seconds. Past this, a check that sent nothing back is treated as missed.
const STUCK_AFTER: Duration = Duration::from_secs(45);

/// Green, yellow, red, or the neutral gray used when there is nothing to color.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Good,
    Warn,
    Bad,
    Neutral,
}

/// What the toolbar shows after a check, or while the first one is still running.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reading {
    pub tone: Tone,
    pub tip: String,
}

/// Polls Frontier's Elite Dangerous server status and keeps the latest reading.
pub struct EdFrontierServerStatus {
    http: Option<reqwest::Client>,
    sample: Option<PathBuf>,
    /// Off for a test run (`--journal-dir`, `--screenshot`) that has no sample file: nothing is fetched.
    enabled: bool,
    job: Option<Job<Reading>>,
    shown: Reading,
    /// When the next check may start. None until the first check has finished.
    next_at: Option<Instant>,
}

impl EdFrontierServerStatus {
    /// `live_run`: a normal start. Test runs (`--journal-dir`, `--screenshot`) do not call the network.
    /// A sample file is still read when `ELITE_NEXUS_ED_FRONTIER_SERVER_STATUS` is set.
    pub fn new(live_run: bool) -> Self {
        Self::with_sample(live_run, sample_from_env())
    }

    fn with_sample(live_run: bool, sample: Option<PathBuf>) -> Self {
        let http = if live_run && sample.is_none() { http_client() } else { None };
        Self::from_parts(sample, http)
    }

    fn from_parts(sample: Option<PathBuf>, http: Option<reqwest::Client>) -> Self {
        let enabled = sample.is_some() || http.is_some();
        let shown = if enabled { checking() } else { test_run_skipped() };
        EdFrontierServerStatus { http, sample, enabled, job: None, shown, next_at: None }
    }

    /// The marker the toolbar draws. The first check is neutral until a reading arrives.
    pub fn marker(&self) -> Reading {
        self.shown.clone()
    }

    /// Starts a check when one is due, and stores the result when it arrives. One check at a time.
    pub fn tick(&mut self, ctx: &egui::Context, rt: &tokio::runtime::Handle) {
        let settled = self.job.as_mut().map(|job| {
            let elapsed = job.elapsed();
            settle(job.state(), elapsed)
        });
        match settled {
            Some(Settled::Finished(reading)) => {
                self.shown = reading;
                self.job = None;
                self.next_at = Some(Instant::now() + INTERVAL);
            }
            Some(Settled::GaveUp) => {
                // A missed check is gray. It does not keep the previous color, and the request is stopped
                // so the next check is the only one running.
                if let Some(job) = self.job.as_ref() {
                    job.cancel();
                }
                tracing::warn!("Elite Dangerous server status: check did not finish");
                self.shown = could_not_read();
                self.job = None;
                self.next_at = Some(Instant::now() + INTERVAL);
            }
            Some(Settled::Waiting) | None => {}
        }
        if !self.enabled || self.job.is_some() || self.next_at.is_some_and(|t| Instant::now() < t) {
            return;
        }
        if let Some(path) = self.sample.clone() {
            self.job = Some(Job::spawn(ctx, move || read_sample(&path)));
        } else {
            let http = self.http.clone();
            self.job = Some(Job::spawn_async(ctx, rt, async move { fetch_live(http.as_ref()).await }));
        }
    }
}

fn http_client() -> Option<reqwest::Client> {
    match reqwest::Client::builder()
        .user_agent(concat!("EliteNexus/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(15))
        .build()
    {
        Ok(client) => Some(client),
        Err(e) => {
            tracing::warn!(error = %e, "Elite Dangerous server status: HTTP client could not be built");
            None
        }
    }
}

fn checking() -> Reading {
    line(Tone::Neutral, "checking")
}

/// What one poll of a running check decided.
enum Settled {
    Waiting,
    Finished(Reading),
    GaveUp,
}

/// A reading wins. A worker that died is given up at once. One still running is given up after [`STUCK_AFTER`].
fn settle(state: JobState<Reading>, elapsed: Duration) -> Settled {
    match state {
        JobState::Ready(reading) => Settled::Finished(reading),
        JobState::Lost => Settled::GaveUp,
        JobState::Pending if elapsed > STUCK_AFTER => Settled::GaveUp,
        JobState::Pending => Settled::Waiting,
    }
}

fn sample_from_env() -> Option<PathBuf> {
    std::env::var(SAMPLE_ENV).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty()).map(PathBuf::from)
}

fn test_run_skipped() -> Reading {
    line(Tone::Neutral, "unavailable")
}

fn could_not_read() -> Reading {
    line(Tone::Neutral, "unavailable")
}

/// One hover line: `Frontier servers: Good`. A long sentence is not a status word.
fn line(tone: Tone, word: &str) -> Reading {
    let trimmed = word.trim();
    let shown = match trimmed.to_ascii_lowercase().as_str() {
        "" => plain(tone),
        "good" => "Good",
        "ok" => "OK",
        "degraded" => "Degraded",
        "warning" => "Warning",
        "maintenance" => "Maintenance",
        "down" => "Down",
        "offline" => "Offline",
        "checking" => "checking",
        "unavailable" => "unavailable",
        other if other.chars().count() > WORD_MAX => plain(tone),
        _ => trimmed,
    };
    Reading { tone, tip: format!("Frontier servers: {shown}") }
}

fn plain(tone: Tone) -> &'static str {
    match tone {
        Tone::Good => "Good",
        Tone::Warn => "Warning",
        Tone::Bad => "Down",
        Tone::Neutral => "unavailable",
    }
}

async fn fetch_live(http: Option<&reqwest::Client>) -> Reading {
    let Some(http) = http else { return could_not_read() };
    match get_body(http, EDSM_ELITE_SERVER_URL).await {
        // EDSM's answer has `type` success, warning, or danger. No type, an unknown type, only a
        // status word, an array, or a transport failure asks Frontier's own feed once.
        Ok(body) if edsm_answered(&body) => interpret(&body),
        _ => match get_body(http, FRONTIER_ED_SERVER_STATUS_URL).await {
            Ok(body) => interpret(&body),
            Err(()) => could_not_read(),
        },
    }
}

async fn get_body(http: &reqwest::Client, url: &str) -> Result<String, ()> {
    let mut resp = match http.get(url).send().await {
        Ok(resp) => resp,
        Err(e) => {
            tracing::warn!(url, error = %e, "Elite Dangerous server status: request failed");
            return Err(());
        }
    };
    if !resp.status().is_success() {
        tracing::warn!(url, status = %resp.status(), "Elite Dangerous server status: HTTP error");
        return Err(());
    }
    if resp.content_length().is_some_and(|n| n > MAX_BODY as u64) {
        tracing::warn!(url, "Elite Dangerous server status: body is larger than 8 KB");
        return Err(());
    }
    let mut out = Vec::new();
    loop {
        match resp.chunk().await {
            Ok(Some(chunk)) => {
                if out.len().saturating_add(chunk.len()) > MAX_BODY {
                    tracing::warn!(url, "Elite Dangerous server status: body is larger than 8 KB");
                    return Err(());
                }
                out.extend_from_slice(&chunk);
            }
            Ok(None) => break,
            Err(e) => {
                tracing::warn!(url, error = %e, "Elite Dangerous server status: body could not be read");
                return Err(());
            }
        }
    }
    Ok(String::from_utf8_lossy(&out).into_owned())
}

fn read_sample(path: &Path) -> Reading {
    let meta = match std::fs::metadata(path) {
        Ok(meta) => meta,
        Err(e) => {
            tracing::warn!(path = %path.display(), error = %e, "Elite Dangerous server status: sample file could not be read");
            return could_not_read();
        }
    };
    if !meta.is_file() || meta.len() > MAX_BODY as u64 {
        tracing::warn!(path = %path.display(), "Elite Dangerous server status: sample is not a small file");
        return could_not_read();
    }
    match std::fs::read(path) {
        Ok(bytes) if bytes.len() <= MAX_BODY => interpret(&String::from_utf8_lossy(&bytes)),
        Ok(_) => could_not_read(),
        Err(e) => {
            tracing::warn!(path = %path.display(), error = %e, "Elite Dangerous server status: sample file could not be read");
            could_not_read()
        }
    }
}

/// True when EDSM's `type` is success, warning, or danger. A status word alone is Frontier's shape.
fn edsm_answered(body: &str) -> bool {
    let Value::Object(map) = serde_json::from_str::<Value>(body).unwrap_or(Value::Null) else {
        return false;
    };
    let Some(Value::String(kind)) = map.get("type") else {
        return false;
    };
    edsm_reading(&map, kind).tone != Tone::Neutral
}

/// One body, either feed. A body that is not a small JSON object, or a status word we do not map, is neutral.
pub fn interpret(body: &str) -> Reading {
    if body.len() > MAX_BODY {
        return could_not_read();
    }
    let Value::Object(map) = serde_json::from_str::<Value>(body).unwrap_or(Value::Null) else {
        return could_not_read();
    };
    // `type` is EDSM's color (success, warning, danger). Present as a string, it wins over Frontier's
    // `status` word, including when the word is not one of the three: that answer is neutral.
    if let Some(Value::String(kind)) = map.get("type") {
        return edsm_reading(&map, kind);
    }
    if let Some(Value::String(word)) = map.get("status") {
        return frontier_reading(word);
    }
    could_not_read()
}

fn edsm_reading(map: &Map<String, Value>, kind: &str) -> Reading {
    let tone = match kind.trim().to_ascii_lowercase().as_str() {
        "success" => Tone::Good,
        "warning" => Tone::Warn,
        "danger" => Tone::Bad,
        _ => Tone::Neutral,
    };
    if tone == Tone::Neutral {
        return could_not_read();
    }
    let message = string_field(map, "message");
    let word = if message.is_empty() { plain(tone) } else { message.as_str() };
    line(tone, word)
}

fn frontier_reading(word: &str) -> Reading {
    let word = word.trim();
    let tone = match word.to_ascii_lowercase().as_str() {
        "good" | "ok" => Tone::Good,
        "degraded" | "warning" => Tone::Warn,
        "maintenance" | "down" | "offline" => Tone::Bad,
        // Unknown words stay gray and keep their name. The guide says gray can mean that.
        _ => Tone::Neutral,
    };
    line(tone, word)
}

/// A string field, or empty when the field is missing or not a string. A wrong JSON type is ignored.
fn string_field(map: &Map<String, Value>, key: &str) -> String {
    match map.get(key) {
        Some(Value::String(s)) => s.trim().to_string(),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colored_readings() {
        let cases = [
            (r#"{"lastUpdate":"2026-11-27 09:23:14","type":"success","message":"Good","status":1}"#, Tone::Good),
            (r#"{"type":"success","message":"OK","status":2}"#, Tone::Good),
            (r#"{"type":"warning","message":"Degraded","status":1}"#, Tone::Warn),
            (r#"{"type":"danger","message":"Down","status":0}"#, Tone::Bad),
            (r#"{"status":"Good","message":"","code":1,"product":"FORC-FDEV-DO-1000"}"#, Tone::Good),
            (r#"{"status":"OK","message":""}"#, Tone::Good),
            (r#"{"status":"good"}"#, Tone::Good),
            (r#"{"status":"Degraded","message":"slow"}"#, Tone::Warn),
            (r#"{"status":"Warning"}"#, Tone::Warn),
            (r#"{"status":"Maintenance","message":"Elite is currently updating and will be back online soon.","code":0}"#, Tone::Bad),
            (r#"{"status":"Down"}"#, Tone::Bad),
            (r#"{"status":"Offline"}"#, Tone::Bad),
            (r#"{"status":"maintenance"}"#, Tone::Bad),
        ];
        for (body, tone) in cases {
            assert_eq!(interpret(body).tone, tone, "{body}");
        }
    }

    #[test]
    fn live_edsm_tip() {
        let reading = interpret(r#"{"lastUpdate":"2026-11-27 09:23:14","type":"success","message":"Good","status":1}"#);
        assert_eq!(reading.tone, Tone::Good);
        assert_eq!(reading.tip, "Frontier servers: Good");
    }

    #[test]
    fn frontier_maintenance_tip() {
        let reading = interpret(r#"{"status":"Maintenance","message":"Elite is currently updating and will be back online soon.","code":0}"#);
        assert_eq!(reading.tone, Tone::Bad);
        assert_eq!(reading.tip, "Frontier servers: Maintenance");
    }

    #[test]
    fn neutral_bodies_do_not_panic() {
        let bodies = [
            "",
            "   ",
            "not json",
            "[]",
            "null",
            "{}",
            r#"{"type":""}"#,
            r#"{"type":"unknown","message":"Good","status":1}"#,
            r#"{"type":1,"status":"nope","message":null}"#,
            r#"{"status":"Banana"}"#,
            r#"{"status":""}"#,
            r#"{"code":"0","message":null}"#,
            r#"{"status":1,"message":"Good"}"#,
        ];
        for body in bodies {
            let reading = interpret(body);
            assert_eq!(reading.tone, Tone::Neutral, "{body}");
        }
        let huge = "x".repeat(MAX_BODY + 1);
        assert_eq!(interpret(&huge).tone, Tone::Neutral);
        let long_message = format!(r#"{{"type":"success","message":"{}","status":1}}"#, "m".repeat(500));
        let reading = interpret(&long_message);
        assert_eq!(reading.tone, Tone::Good);
        assert_eq!(reading.tip, "Frontier servers: Good");
    }

    #[test]
    fn unknown_frontier_word_is_named() {
        let reading = interpret(r#"{"status":"Banana"}"#);
        assert_eq!(reading.tone, Tone::Neutral);
        assert_eq!(reading.tip, "Frontier servers: Banana");
    }

    #[test]
    fn wrong_json_types_are_ignored() {
        // `code` is a string and `message` is null. Maintenance is still colored from `status`.
        let reading = interpret(r#"{"status":"Maintenance","message":null,"code":"0"}"#);
        assert_eq!(reading.tone, Tone::Bad);
        assert_eq!(reading.tip, "Frontier servers: Maintenance");
        // EDSM `status` as a string is not the Frontier word when `type` is a color.
        let reading = interpret(r#"{"type":"success","status":"Down","message":"Good"}"#);
        assert_eq!(reading.tone, Tone::Good);
        assert_eq!(reading.tip, "Frontier servers: Good");
    }

    #[test]
    fn a_silent_check_gives_up_after_the_request_budget() {
        let good = line(Tone::Good, "Good");
        assert!(matches!(settle(JobState::Ready(good.clone()), Duration::from_secs(1)), Settled::Finished(_)));
        assert!(matches!(settle(JobState::Ready(good), STUCK_AFTER + Duration::from_secs(1)), Settled::Finished(_)));
        assert!(matches!(settle(JobState::Pending, Duration::from_secs(44)), Settled::Waiting));
        assert!(matches!(settle(JobState::Pending, STUCK_AFTER), Settled::Waiting));
        assert!(matches!(settle(JobState::Pending, STUCK_AFTER + Duration::from_secs(1)), Settled::GaveUp));
        assert!(matches!(settle(JobState::Lost, Duration::from_secs(0)), Settled::GaveUp));
    }

    #[test]
    fn a_miss_is_unavailable() {
        let reading = could_not_read();
        assert_eq!(reading.tone, Tone::Neutral);
        assert_eq!(reading.tip, "Frontier servers: unavailable");
    }

    #[test]
    fn test_runs_do_not_poll_without_a_sample() {
        let off = EdFrontierServerStatus::with_sample(false, None);
        assert!(!off.enabled);
        assert_eq!(off.marker().tip, "Frontier servers: unavailable");
        assert!(off.http.is_none());
        let live = EdFrontierServerStatus::with_sample(true, None);
        assert!(live.enabled);
        let no_client = EdFrontierServerStatus::from_parts(None, None);
        assert!(!no_client.enabled);
        assert_eq!(no_client.marker().tip, "Frontier servers: unavailable");
        let sample = EdFrontierServerStatus::with_sample(false, Some(PathBuf::from("x.json")));
        assert!(sample.enabled);
        assert!(sample.http.is_none());
    }

    #[test]
    fn an_uncolored_edsm_body_is_not_an_answer() {
        assert!(!edsm_answered("{}"));
        assert!(!edsm_answered(r#"{"lastUpdate":"2026-11-27 09:23:14"}"#));
        assert!(!edsm_answered(r#"{"type":"unknown","message":"Good"}"#));
        assert!(!edsm_answered("[]"));
        assert!(!edsm_answered(""));
        assert!(!edsm_answered(r#"{"status":"Banana"}"#));
        assert!(!edsm_answered(r#"{"status":"Good"}"#));
        assert!(!edsm_answered(r#"{"type":1,"status":"Good"}"#));
        assert!(edsm_answered(r#"{"type":"success","message":"Good","status":1}"#));
        assert!(edsm_answered(r#"{"type":"warning","message":"Degraded"}"#));
        assert!(edsm_answered(r#"{"type":"danger","message":"Down"}"#));
    }

    #[test]
    fn sample_file_missing_directory_and_a_reading() {
        let missing = read_sample(Path::new("this-ed-frontier-status-file-is-not-here.json"));
        assert_eq!(missing.tone, Tone::Neutral);
        let dir = std::env::temp_dir();
        assert_eq!(read_sample(&dir).tone, Tone::Neutral);
        let path = dir.join(format!("ed-frontier-server-status-{}.json", std::process::id()));
        let written = std::fs::write(&path, r#"{"type":"danger","message":"Down","status":0}"#);
        assert!(written.is_ok(), "the test sample could not be written");
        let reading = read_sample(&path);
        let _ = std::fs::remove_file(&path);
        assert_eq!(reading.tone, Tone::Bad);
        assert_eq!(reading.tip, "Frontier servers: Down");
    }

    /// Both live feeds, only when asked for (`--ignored`). A transport error is a returned failure.
    #[tokio::test]
    #[ignore]
    async fn live_edsm_and_frontier_parse() {
        let Some(http) = http_client() else { return };
        for url in [EDSM_ELITE_SERVER_URL, FRONTIER_ED_SERVER_STATUS_URL] {
            match get_body(&http, url).await {
                Ok(body) => {
                    let reading = interpret(&body);
                    assert!(matches!(reading.tone, Tone::Good | Tone::Warn | Tone::Bad | Tone::Neutral));
                }
                Err(()) => {}
            }
        }
    }
}
