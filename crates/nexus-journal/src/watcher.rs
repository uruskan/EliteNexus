//! Live tailing of the journal and companion files.
//!
//! Plain polling on a dedicated thread: the game keeps the journal open and appends to it, and
//! directory-change notifications on Windows are unreliable for that pattern. A stat call every
//! 100 ms on a dozen files is negligible CPU and gives ~100 ms worst-case latency, which beats
//! every tool that waits for change notifications or polls once a second.

use crate::companion::{Companion, CompanionKind};
use crate::events::Event;
use crate::paths::{list_journal_files, JournalFile};
use crate::raw::{LineSource, RawEvent};
use crossbeam_channel::Sender;
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

/// A journal event observed live (written after the watcher started).
#[derive(Debug, Clone)]
pub struct LiveEvent {
    pub raw: RawEvent,
    pub event: Event,
}

#[derive(Debug, Clone)]
pub enum WatchMsg {
    Event(LiveEvent),
    Companion(Companion),
    /// The watcher started tailing a (new) journal file.
    FileOpened(JournalFile),
    /// Another copy of the game is writing its own journal into the folder (true), or has been quiet for
    /// [`WatcherConfig::other_game_window`] (false). Sent when it changes. The companion files (`Status.json`,
    /// `Cargo.json`, `Market.json`, ...) name no commander and both games overwrite them: while this holds, a companion
    /// file may be the other game's.
    OtherGame(bool),
    Error(String),
}

#[derive(Debug, Clone)]
pub struct WatcherConfig {
    pub dir: PathBuf,
    pub poll: Duration,
    /// Continue tailing this file from this byte offset (where the history load stopped).
    pub resume: Option<(PathBuf, u64)>,
    /// Emit every companion file once at start-up so the consumer has the current state.
    pub emit_initial_companions: bool,
    /// Append each Status.json read whole, with when it was read, to this file ([`STATUS_RECORDING`]): a recording of a
    /// descent, for measuring how often the game writes and how its position moves. None: nothing is written.
    pub record_status: Option<PathBuf>,
    /// A journal other than the one followed that grew within this long means a second game is running. The game
    /// writes at least every few seconds while in play (Music, ReceiveText, Status changes come with journal lines),
    /// but can sit quiet for a minute or more in a menu or on a long supercruise: two minutes covers that, and a game
    /// closed for good stops counting two minutes after its last line.
    pub other_game_window: Duration,
}

/// The recorder's file name, in the data folder: one JSON object per line, `{"received_ms":…,"status":{…}}`.
pub const STATUS_RECORDING: &str = "status-recording.jsonl";

impl WatcherConfig {
    pub fn new(dir: PathBuf) -> Self {
        WatcherConfig { dir, poll: Duration::from_millis(100), resume: None, emit_initial_companions: true, other_game_window: Duration::from_secs(120), record_status: None }
    }
}

/// Whether another game is writing a journal of its own: the sizes of the journals not followed, and when one last grew.
#[derive(Default)]
struct OtherGames {
    sizes: HashMap<PathBuf, u64>,
    last_growth: Option<Instant>,
    live: bool,
}

impl OtherGames {
    /// Looks at the journals but `followed`; returns the new state when it changed.
    fn look(&mut self, files: &[JournalFile], followed: Option<&std::path::Path>, window: Duration) -> Option<bool> {
        for f in files.iter().filter(|f| Some(f.path.as_path()) != followed) {
            if let Some(before) = self.sizes.insert(f.path.clone(), f.size)
                && f.size > before
            {
                self.last_growth = Some(Instant::now());
            }
        }
        let live = self.last_growth.is_some_and(|t| t.elapsed() < window);
        (live != self.live).then(|| {
            self.live = live;
            live
        })
    }

    /// The followed journal is left for a newer one, read to its end: growth after that is another game's.
    fn left(&mut self, path: &std::path::Path, read_to: u64) {
        self.sizes.insert(path.to_path_buf(), read_to);
    }
}

pub struct Watcher {
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl Watcher {
    pub fn spawn(cfg: WatcherConfig, tx: Sender<WatchMsg>) -> std::io::Result<Self> {
        let stop = Arc::new(AtomicBool::new(false));
        let stop2 = stop.clone();
        let handle = std::thread::Builder::new()
            .name("journal-watcher".into())
            .spawn(move || run(cfg, tx, stop2))?;
        Ok(Watcher { stop, handle: Some(handle) })
    }

    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        self.stop();
    }
}

struct Tail {
    info: JournalFile,
    file: File,
    offset: u64,
    pending: Vec<u8>,
    file_index: u32,
}

impl Tail {
    fn open(info: JournalFile, offset: u64, file_index: u32) -> std::io::Result<Self> {
        let file = File::open(&info.path)?;
        // An offset past the end can't be where an earlier read stopped: starting over from 0 (as `read_lines` does for
        // a file cut short) would hand every line already read on as live, so start at the end.
        let len = file.metadata()?.len();
        let offset = if offset > len {
            tracing::warn!(file = %info.path.display(), offset, len, "resume offset past the journal's end; following it from its end");
            len
        } else {
            offset
        };
        Ok(Tail { info, file, offset, pending: Vec::new(), file_index })
    }

    /// Reads whatever the game appended and returns complete lines with their byte offsets.
    fn read_lines(&mut self) -> std::io::Result<Vec<(u64, String)>> {
        let len = self.file.metadata()?.len();
        if len < self.offset {
            // File was truncated/replaced (should not happen with journals) — start over.
            self.offset = 0;
            self.pending.clear();
        }
        if len == self.offset {
            return Ok(Vec::new());
        }
        self.file.seek(SeekFrom::Start(self.offset))?;
        let mut buf = Vec::with_capacity((len - self.offset) as usize);
        (&mut self.file).take(len - self.offset).read_to_end(&mut buf)?;
        let start_of_pending = self.offset - self.pending.len() as u64;
        self.offset += buf.len() as u64;
        self.pending.extend_from_slice(&buf);

        let mut out = Vec::new();
        let mut line_start = 0usize;
        while let Some(nl) = self.pending[line_start..].iter().position(|&b| b == b'\n') {
            let end = line_start + nl;
            let decoded = String::from_utf8_lossy(&self.pending[line_start..end]);
            let decoded = decoded.trim_end_matches('\r');
            // A byte order mark (a journal saved by an editor) would fail serde's parse of the whole line.
            let line = decoded.trim_start_matches('\u{feff}');
            let lead = (decoded.len() - line.len()) as u64;
            if !line.trim().is_empty() {
                out.push((start_of_pending + line_start as u64 + lead, line.to_string()));
            }
            line_start = end + 1;
        }
        self.pending.drain(..line_start);
        Ok(out)
    }
}

/// Appends one read of Status.json (already parsed whole, so never a half-written one) to the recording, with the time
/// it was read in milliseconds. A failure to write is logged once per read and never stops the watcher.
fn record_status(path: &std::path::Path, text: &str) {
    use std::io::Write;
    let Ok(status) = serde_json::from_str::<serde_json::Value>(text) else { return };
    let received_ms = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
    let line = serde_json::json!({ "received_ms": received_ms, "status": status });
    let written = std::fs::OpenOptions::new().create(true).append(true).open(path).and_then(|mut f| writeln!(f, "{line}"));
    if let Err(e) = written {
        tracing::warn!("{} not written: {e}", path.display());
    }
}

#[derive(Default)]
struct CompanionTracker {
    seen: HashMap<CompanionKind, (SystemTime, u64)>,
    /// [`WatcherConfig::record_status`].
    record: Option<PathBuf>,
}

impl CompanionTracker {
    /// Reads the file if it changed since we last parsed it successfully.
    fn check(&mut self, dir: &std::path::Path, kind: CompanionKind, force: bool) -> Option<Companion> {
        let path = dir.join(kind.file_name());
        let meta = std::fs::metadata(&path).ok()?;
        let stamp = (meta.modified().ok()?, meta.len());
        if !force && self.seen.get(&kind) == Some(&stamp) {
            return None;
        }
        let text = std::fs::read_to_string(&path).ok()?;
        let parsed = Companion::parse(kind, &text)?;
        // Only remember the stamp once the content parsed, so a half-written file is retried.
        self.seen.insert(kind, stamp);
        if kind == CompanionKind::Status
            && let Some(rec) = &self.record
        {
            record_status(rec, &text);
        }
        Some(parsed)
    }

    fn prime(&mut self, dir: &std::path::Path) {
        for kind in CompanionKind::ALL {
            let path = dir.join(kind.file_name());
            if let Ok(meta) = std::fs::metadata(&path)
                && let Ok(m) = meta.modified() {
                    self.seen.insert(kind, (m, meta.len()));
                }
        }
    }
}

fn run(cfg: WatcherConfig, tx: Sender<WatchMsg>, stop: Arc<AtomicBool>) {
    let mut companions = CompanionTracker { record: cfg.record_status.clone(), ..CompanionTracker::default() };
    if cfg.emit_initial_companions {
        for kind in CompanionKind::ALL {
            if let Some(c) = companions.check(&cfg.dir, kind, true)
                && tx.send(WatchMsg::Companion(c)).is_err() {
                    return;
                }
        }
    } else {
        companions.prime(&cfg.dir);
    }

    let mut tail: Option<Tail> = None;
    if let Some((path, offset)) = &cfg.resume {
        let file_name = path.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        if let Some((started, part)) = crate::paths::parse_journal_file_name(&file_name) {
            let info = JournalFile { path: path.clone(), file_name, started, part, size: 0 };
            match Tail::open(info, *offset, u32::MAX) {
                Ok(t) => tail = Some(t),
                Err(e) => {
                    let _ = tx.send(WatchMsg::Error(format!("cannot open {}: {e}", path.display())));
                }
            }
        }
    }

    // Without a resume point, a journal already there at start is followed from its end (only what is written from now
    // on is live), but one that appears later was written after the start, all of it: it is read from its first line.
    let at_start: Option<std::collections::HashSet<PathBuf>> =
        cfg.resume.is_none().then(|| list_journal_files(&cfg.dir).map(|files| files.into_iter().map(|f| f.path).collect()).unwrap_or_default());

    // None: scan at once. (Never `Instant::now() - 60 s`: on Windows that panics in the first minute after boot.)
    let mut last_scan: Option<Instant> = None;
    let mut others = OtherGames::default();

    while !stop.load(Ordering::Relaxed) {
        // 1. Newer journal file?
        if last_scan.is_none_or(|t| t.elapsed() >= Duration::from_millis(1000)) {
            last_scan = Some(Instant::now());
            match list_journal_files(&cfg.dir) {
                Ok(files) => {
                    // A second game: another journal growing (before any switch below, which would read it as ours).
                    if let Some(live) = others.look(&files, tail.as_ref().map(|t| t.info.path.as_path()), cfg.other_game_window)
                        && tx.send(WatchMsg::OtherGame(live)).is_err()
                    {
                        return;
                    }
                    let newest_index = files.len().saturating_sub(1) as u32;
                    if let Some(newest) = files.last() {
                        let is_new = match &tail {
                            None => true,
                            Some(t) => newest.path != t.info.path && (newest.started, newest.part) > (t.info.started, t.info.part),
                        };
                        if is_new {
                            // Drain the old file completely before switching.
                            if let Some(t) = tail.as_mut() {
                                emit_lines(t, &tx, &cfg, &mut companions);
                                others.left(&t.info.path, t.offset);
                            }
                            let there_at_start = at_start.as_ref().is_some_and(|s| s.contains(&newest.path));
                            let offset = if tail.is_none() && there_at_start { newest.size } else { 0 };
                            match Tail::open(newest.clone(), offset, newest_index) {
                                Ok(t) => {
                                    let _ = tx.send(WatchMsg::FileOpened(t.info.clone()));
                                    tail = Some(t);
                                }
                                Err(e) => {
                                    let _ = tx.send(WatchMsg::Error(format!("cannot open journal: {e}")));
                                }
                            }
                        }
                    }
                }
                Err(e) => {
                    let _ = tx.send(WatchMsg::Error(format!("cannot list journal folder {}: {e}", cfg.dir.display())));
                }
            }
        }

        // 2. New journal lines.
        if let Some(t) = tail.as_mut()
            && !emit_lines(t, &tx, &cfg, &mut companions) {
                return;
            }

        // 3. Companion files changed on their own (Status.json mostly).
        for kind in CompanionKind::ALL {
            if let Some(c) = companions.check(&cfg.dir, kind, false)
                && tx.send(WatchMsg::Companion(c)).is_err() {
                    return;
                }
        }

        std::thread::sleep(cfg.poll);
    }
}

/// Returns false when the receiver hung up.
fn emit_lines(t: &mut Tail, tx: &Sender<WatchMsg>, cfg: &WatcherConfig, companions: &mut CompanionTracker) -> bool {
    let lines = match t.read_lines() {
        Ok(l) => l,
        Err(e) => {
            let _ = tx.send(WatchMsg::Error(format!("read error on {}: {e}", t.info.path.display())));
            return true;
        }
    };
    for (offset, line) in lines {
        let Some(raw) = RawEvent::new(&line, LineSource { file: t.file_index, offset }) else { continue };
        let event = match crate::raw::parse_event_lenient(&raw.name, &raw.line) {
            Ok(e) => e,
            Err(err) => {
                tracing::debug!(%err, event = %raw.name, "live journal line failed typed parse");
                Event::Other
            }
        };
        let companion = CompanionKind::from_event_name(&raw.name);
        if tx.send(WatchMsg::Event(LiveEvent { raw, event })).is_err() {
            return false;
        }
        // The game writes the companion file just before the journal event; read it right away
        // so consumers see Market.json etc. together with the event that announced it.
        if let Some(kind) = companion
            && let Some(c) = companions.check(&cfg.dir, kind, true)
                && tx.send(WatchMsg::Companion(c)).is_err() {
                    return false;
                }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The recorder writes each Status.json read whole, with when it was read; a half-written file is never recorded.
    #[test]
    fn the_recorder_appends_whole_status_reads_only() {
        let dir = std::env::temp_dir().join(format!("nexus-record-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        let rec = dir.join(STATUS_RECORDING);
        let mut t = CompanionTracker { record: Some(rec.clone()), ..CompanionTracker::default() };
        std::fs::write(dir.join("Status.json"), r#"{ "timestamp":"2026-12-08T10:00:00Z", "event":"Status", "Flags":2097152, "Latitude":-12.43, "Longitude":44.12 }"#).expect("write");
        assert!(t.check(&dir, CompanionKind::Status, true).is_some());
        std::fs::write(dir.join("Status.json"), r#"{ "timestamp":"2026"#).expect("write");
        assert!(t.check(&dir, CompanionKind::Status, true).is_none());
        let text = std::fs::read_to_string(&rec).expect("recorded");
        let lines: Vec<serde_json::Value> = text.lines().map(|l| serde_json::from_str(l).expect("json line")).collect();
        assert_eq!(lines.len(), 1);
        assert!(lines[0]["received_ms"].as_i64().is_some_and(|ms| ms > 0));
        assert_eq!(lines[0]["status"]["Latitude"].as_f64(), Some(-12.43));
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("nexus-watch-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        dir
    }

    /// The names of the journal events that arrive within `wait`, stopping once `want` have.
    fn events_within(rx: &crossbeam_channel::Receiver<WatchMsg>, want: usize, wait: Duration) -> Vec<String> {
        let until = Instant::now() + wait;
        let mut names = Vec::new();
        while names.len() < want
            && let Some(left) = until.checked_duration_since(Instant::now())
        {
            match rx.recv_timeout(left) {
                Ok(WatchMsg::Event(e)) => names.push(e.raw.name.to_string()),
                Ok(_) => {}
                Err(_) => break,
            }
        }
        names
    }

    const LINES: &str = concat!(
        r#"{ "timestamp":"2026-12-08T10:00:00Z", "event":"Fileheader", "part":1, "language":"English/UK", "Odyssey":true, "gameversion":"4.0", "build":"r1" }"#, "\n",
        r#"{ "timestamp":"2026-12-08T10:00:05Z", "event":"Commander", "FID":"F1", "Name":"Jameson" }"#, "\n",
        r#"{ "timestamp":"2026-12-08T10:00:06Z", "event":"LoadGame", "FID":"F1", "Commander":"Jameson" }"#, "\n",
    );

    /// No journal when the watcher started (a new install, a new Wine prefix): the first one the game makes is read from
    /// its first line, every line of it written after the start.
    #[test]
    fn a_journal_that_appears_after_the_start_is_read_whole() {
        let dir = temp_dir("appears");
        let (tx, rx) = crossbeam_channel::unbounded();
        let cfg = WatcherConfig { poll: Duration::from_millis(10), emit_initial_companions: false, ..WatcherConfig::new(dir.clone()) };
        let mut w = Watcher::spawn(cfg, tx).expect("spawn");
        std::thread::sleep(Duration::from_millis(100));
        std::fs::write(dir.join("Journal.2026-12-08T100000.01.log"), LINES).expect("write");
        let names = events_within(&rx, 3, Duration::from_secs(10));
        w.stop();
        assert_eq!(names, ["Fileheader", "Commander", "LoadGame"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A resume point past the journal's end (an offset counted wrong) never hands the file's lines on again as live:
    /// the watcher follows the file from its end, and what the game writes next still arrives.
    #[test]
    fn a_resume_point_past_the_end_reads_nothing_old() {
        let dir = temp_dir("past-end");
        let path = dir.join("Journal.2026-12-08T100000.01.log");
        std::fs::write(&path, LINES).expect("write");
        let (tx, rx) = crossbeam_channel::unbounded();
        let resume = Some((path.clone(), LINES.len() as u64 + 40));
        let cfg = WatcherConfig { poll: Duration::from_millis(10), emit_initial_companions: false, resume, ..WatcherConfig::new(dir.clone()) };
        let mut w = Watcher::spawn(cfg, tx).expect("spawn");
        assert!(events_within(&rx, 1, Duration::from_millis(500)).is_empty(), "nothing already read comes again");
        {
            use std::io::Write;
            let mut f = std::fs::OpenOptions::new().append(true).open(&path).expect("open");
            writeln!(f, r#"{{ "timestamp":"2026-12-08T10:01:00Z", "event":"Music", "MusicTrack":"NoTrack" }}"#).expect("append");
        }
        let names = events_within(&rx, 1, Duration::from_secs(10));
        w.stop();
        assert_eq!(names, ["Music"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The history load's resume point in a journal holding a byte that isn't UTF-8 is the file's end: the watcher
    /// resuming there sends nothing again.
    #[test]
    fn resuming_after_a_byte_that_isnt_utf8_sends_nothing_again() {
        let dir = temp_dir("bad-byte");
        let path = dir.join("Journal.2026-12-08T100000.01.log");
        let mut bytes = LINES.as_bytes().to_vec();
        bytes.extend_from_slice(br#"{ "timestamp":"2026-12-08T10:00:07Z", "event":"ReceiveText", "From":"x"#);
        bytes.extend_from_slice(&[0xC3, 0x28, 0xFF]);
        bytes.extend_from_slice(b"\", \"Message\":\"hi\", \"Channel\":\"local\" }\n");
        std::fs::write(&path, &bytes).expect("write");
        let fe = crate::reader::read_journal_file(&path, 0).expect("read");
        assert_eq!(fe.consumed, bytes.len() as u64);
        let (tx, rx) = crossbeam_channel::unbounded();
        let cfg = WatcherConfig { poll: Duration::from_millis(10), emit_initial_companions: false, resume: Some((path, fe.consumed)), ..WatcherConfig::new(dir.clone()) };
        let mut w = Watcher::spawn(cfg, tx).expect("spawn");
        let names = events_within(&rx, 1, Duration::from_millis(500));
        w.stop();
        assert!(names.is_empty(), "{names:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn file(name: &str, size: u64) -> JournalFile {
        let (started, part) = crate::paths::parse_journal_file_name(name).expect("a journal name");
        JournalFile { path: PathBuf::from(name), file_name: name.to_string(), started, part, size }
    }

    /// Another journal that grows means a second game; one that only sits there (old sessions, the part a game left
    /// for its next) doesn't; quiet for the window, it stops counting.
    #[test]
    fn a_second_game_is_a_journal_that_grows() {
        // A window no test run outlasts, and one that is over as soon as it starts: which side of it a look falls on
        // never depends on how fast the runner is.
        let window = Duration::from_secs(3600);
        let over = Duration::ZERO;
        let followed = PathBuf::from("Journal.2026-12-08T100500.01.log");
        let mut o = OtherGames::default();
        let files = |a: u64, b: u64| vec![file("Journal.2026-12-07T090000.01.log", 5000), file("Journal.2026-12-08T100000.01.log", a), file("Journal.2026-12-08T100500.01.log", b)];
        assert_eq!(o.look(&files(100, 10), Some(&followed), window), None, "first look: sizes only");
        assert_eq!(o.look(&files(100, 50), Some(&followed), window), None, "the followed journal growing is the one game");
        assert_eq!(o.look(&files(160, 60), Some(&followed), window), Some(true), "another journal grew: a second game");
        assert_eq!(o.look(&files(160, 70), Some(&followed), window), None, "still within the window");
        assert_eq!(o.look(&files(160, 80), Some(&followed), over), Some(false), "quiet for the window: one game again");
        // A game rolling over to its next part: the part left behind was read to its end and doesn't grow.
        let mut o = OtherGames::default();
        let part1 = PathBuf::from("Journal.2026-12-08T100000.01.log");
        o.look(&[file("Journal.2026-12-08T100000.01.log", 900)], Some(&part1), window);
        o.left(&part1, 1000);
        let part2 = PathBuf::from("Journal.2026-12-08T120000.02.log");
        let rolled = vec![file("Journal.2026-12-08T100000.01.log", 1000), file("Journal.2026-12-08T120000.02.log", 40)];
        assert_eq!(o.look(&rolled, Some(&part2), window), None);
        assert_eq!(o.look(&rolled, Some(&part2), window), None, "one game");
    }
}