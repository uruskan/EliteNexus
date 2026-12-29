//! Text-to-speech on a background thread. Windows: the engine chosen in Settings, Windows speech (WinRT speech
//! synthesis via the `tts` crate), SAPI 5, or Piper. Linux: Piper or system speech through `spd-say`,
//! `espeak-ng` or `espeak`. If none is installed, Settings explains why the app stays quiet.
//! macOS: the system's `say`, in the voice chosen in System Settings › Accessibility › Spoken Content.

use crossbeam_channel::{Receiver, Sender};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};

#[cfg(windows)]
mod sapi;
#[cfg(any(windows, target_os = "linux"))]
mod piper;
#[cfg(any(windows, target_os = "linux"))]
mod speech;
#[cfg(any(windows, target_os = "linux"))]
pub(crate) mod piper_install;
#[cfg(target_os = "linux")]
mod piper_linux;

/// A line waiting longer than this to be spoken is dropped when its turn comes, unless it is urgent: the commander has
/// moved on (the last system's bodies heard after arriving in the next).
const STALE_AFTER: Duration = Duration::from_secs(30);

/// A line to speak: when it was asked for, and whether it is spoken however late it comes (a critical alert).
pub struct Line {
    text: String,
    asked: Instant,
    urgent: bool,
}

/// The next line still worth speaking; older ones that aren't urgent are dropped.
fn next_line(lines: &mut VecDeque<Line>) -> Option<String> {
    while let Some(line) = lines.pop_front() {
        if line.urgent || line.asked.elapsed() < STALE_AFTER {
            return Some(line.text);
        }
        tracing::info!(text = %line.text, "not spoken: waited too long");
    }
    None
}

pub enum TtsCmd {
    Say(Line),
    /// Drops every line waiting and stops the one being spoken (voice switched off).
    Clear,
    Test(Line),
    #[cfg(any(windows, target_os = "linux"))]
    Piper(PiperAction),
    Rate(f32),
    Volume(f32),
    /// Speak through this engine on Windows and Linux.
    #[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
    Engine(EngineKind),
    /// Windows & macOS: the voice's id (empty: the engine's default voice).
    #[cfg_attr(target_os = "linux", allow(dead_code))]
    Voice(String),
    /// Windows: list the engine's voices again, so one installed while Elite Nexus runs shows up.
    ListVoices,
}

#[cfg(any(windows, target_os = "linux"))]
#[derive(Clone, Copy)]
pub enum PiperAction {
    Install,
    Remove,
}

pub fn piper_installed() -> bool {
    #[cfg(any(windows, target_os = "linux"))]
    { piper_install::installed().is_some() }
    #[cfg(not(any(windows, target_os = "linux")))]
    { false }
}

#[cfg(any(windows, target_os = "linux"))]
pub fn piper_data_present() -> bool {
    piper_install::has_files()
}

/// Which speech engine to use. The default represents system speech on every platform.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EngineKind {
    /// Windows speech (WinRT): the voices of Windows Settings › Time & language › Speech.
    #[default]
    WinRt,
    /// SAPI 5: Windows' desktop voices and the ones other programs install for it (IVONA, CereProc, …).
    Sapi,
    /// Offline neural synthesis installed on demand on Windows and Linux x64.
    Piper,
}

impl EngineKind {
    pub const ALL: [EngineKind; 3] = [EngineKind::WinRt, EngineKind::Sapi, EngineKind::Piper];
    pub const PIPER_SUPPORTED: bool = cfg!(all(target_arch = "x86_64", any(
        all(windows, target_env = "msvc"), all(target_os = "linux", target_env = "gnu"),
    )));

    pub fn available(self) -> bool {
        match self {
            Self::WinRt => true,
            Self::Sapi => cfg!(windows),
            Self::Piper => Self::PIPER_SUPPORTED,
        }
    }

    pub fn effective(self) -> Self {
        if self.available() { self } else { Self::default() }
    }

    /// As Settings and the voice line under Test voice name it.
    pub fn label(self) -> &'static str {
        match self {
            EngineKind::WinRt if cfg!(windows) => "Windows speech",
            EngineKind::WinRt => "System speech",
            EngineKind::Sapi => "SAPI",
            EngineKind::Piper => "Piper",
        }
    }
}

/// A voice the engine in use offers.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(target_os = "linux", allow(dead_code))]
pub struct VoiceInfo {
    /// The engine's id for it: what Settings keeps.
    pub id: String,
    /// As the engine names it.
    pub name: String,
}

/// Parses the output of macOS `/usr/bin/say -v '?'` into [`VoiceInfo`] entries.
/// Each line has the form `<Voice Name>  <locale>  # <sample sentence>`.
#[cfg_attr(any(windows, target_os = "linux"), allow(dead_code))]
pub(crate) fn parse_macos_say_voices(output: &str) -> Vec<VoiceInfo> {
    let mut out = Vec::new();
    for line in output.lines() {
        let left = line.split('#').next().unwrap_or("").trim();
        if left.is_empty() {
            continue;
        }
        let Some((name, locale)) = left.rsplit_once(char::is_whitespace) else {
            continue;
        };
        let name = name.trim();
        let locale = locale.trim();
        if name.is_empty() || locale.is_empty() {
            continue;
        }
        out.push(VoiceInfo {
            id: name.to_string(),
            name: format!("{name} ({locale})"),
        });
    }
    out
}

/// What happened the last time Elite Nexus tried to speak, for Settings (under Test voice).
#[derive(Debug, Clone, Default, PartialEq)]
pub enum VoiceStatus {
    #[default]
    Untried,
    /// Spoke through this engine.
    Spoke(&'static str),
    /// No speech program was found (Linux; macOS always has `say`, and Windows reports its speech failing instead).
    #[cfg_attr(windows, allow(dead_code))]
    Missing,
    /// This engine failed, with what it said.
    Failed(&'static str, String),
    #[cfg(any(windows, target_os = "linux"))]
    PiperNeedsInstall,
    #[cfg(any(windows, target_os = "linux"))]
    PiperInstalling(piper_install::Progress),
    #[cfg(any(windows, target_os = "linux"))]
    PiperReady,
    #[cfg(any(windows, target_os = "linux"))]
    PiperInstallFailed(String),
    #[cfg(any(windows, target_os = "linux"))]
    PiperRemoved,
    #[cfg(any(windows, target_os = "linux"))]
    PiperNothingToRemove,
    #[cfg(any(windows, target_os = "linux"))]
    PiperRemoveFailed(String),
}

#[derive(Clone)]
pub struct Speaker {
    tx: Sender<TtsCmd>,
    status: Arc<Mutex<VoiceStatus>>,
    /// The voices of the engine in use (Windows; empty elsewhere and until the engine has started).
    voices: Arc<Mutex<Vec<VoiceInfo>>>,
    /// Voice is switched on (Settings), as last told.
    on: Arc<std::sync::atomic::AtomicBool>,
}

impl Speaker {
    pub fn start() -> Speaker {
        let (tx, rx) = crossbeam_channel::unbounded();
        let status = Arc::new(Mutex::new(VoiceStatus::Untried));
        let voices = Arc::new(Mutex::new(Vec::new()));
        let st = status.clone();
        let vs = voices.clone();
        let _ = std::thread::Builder::new().name("nexus-tts".into()).spawn(move || run(rx, st, vs));
        Speaker { tx, status, voices, on: Arc::new(std::sync::atomic::AtomicBool::new(true)) }
    }

    /// Speaks a line after those already waiting; dropped if it waits more than half a minute.
    pub fn say(&self, text: impl Into<String>) {
        self.say_line(text, false);
    }

    /// `urgent`: spoken however long it waits (a critical alert).
    pub fn say_line(&self, text: impl Into<String>, urgent: bool) {
        let _ = self.tx.send(TtsCmd::Say(Line { text: text.into(), asked: Instant::now(), urgent }));
    }

    /// Voice switched on or off (Settings): switched off, the lines waiting are dropped and the one being spoken stops.
    /// Only on the change: a setting moved while voice is off doesn't cut Test voice short.
    pub fn set_enabled(&self, on: bool) {
        if self.on.swap(on, std::sync::atomic::Ordering::Relaxed) && !on {
            let _ = self.tx.send(TtsCmd::Clear);
        }
    }

    pub fn test(&self, phrase: &str) {
        let _ = self.tx.send(TtsCmd::Test(Line { text: phrase.into(), asked: Instant::now(), urgent: false }));
    }

    #[cfg(any(windows, target_os = "linux"))]
    pub fn piper_action(&self, action: PiperAction) {
        let _ = self.tx.send(TtsCmd::Piper(action));
    }

    pub fn set_rate(&self, rate: f32) {
        let _ = self.tx.send(TtsCmd::Rate(rate));
    }

    pub fn set_volume(&self, v: f32) {
        let _ = self.tx.send(TtsCmd::Volume(v));
    }

    /// The engine to speak through (started again only when it changes).
    pub fn set_engine(&self, engine: EngineKind) {
        let _ = self.tx.send(TtsCmd::Engine(engine.effective()));
    }

    /// Windows: the voice's id; empty for the engine's default voice.
    pub fn set_voice(&self, id: &str) {
        let _ = self.tx.send(TtsCmd::Voice(id.to_string()));
    }

    /// Windows: the engine lists its voices again (Settings asks when it opens and when its voice list is opened), so a
    /// voice installed since shows up without switching the engine.
    pub fn refresh_voices(&self) {
        let _ = self.tx.send(TtsCmd::ListVoices);
    }

    pub fn status(&self) -> VoiceStatus {
        self.status.lock().clone()
    }

    pub fn voices(&self) -> Vec<VoiceInfo> {
        self.voices.lock().clone()
    }
}

/// The engine speaking now.
#[cfg(any(windows, target_os = "linux"))]
enum Engine {
    /// With the id of the voice it started with (Windows' default), for going back to it.
    #[cfg(windows)]
    WinRt(tts::Tts, Option<String>),
    #[cfg(windows)]
    Sapi(sapi::Sapi),
    #[cfg(target_os = "linux")]
    System { program: Option<&'static str>, rate: f32, volume: f32 },
    Piper(piper::Piper),
}

#[cfg(any(windows, target_os = "linux"))]
impl Engine {
    fn open(kind: EngineKind) -> Result<Engine, String> {
        match kind {
            #[cfg(windows)]
            EngineKind::WinRt => {
                let tts = tts::Tts::default().map_err(|e| e.to_string())?;
                let default = tts.voice().ok().flatten().map(|v| v.id());
                Ok(Engine::WinRt(tts, default))
            }
            #[cfg(windows)]
            EngineKind::Sapi => sapi::Sapi::open().map(Engine::Sapi),
            #[cfg(target_os = "linux")]
            EngineKind::WinRt | EngineKind::Sapi => Ok(Engine::System {
                program: find_program(std::env::var_os("PATH"), PROGRAMS),
                rate: 1.0,
                volume: 1.0,
            }),
            EngineKind::Piper => piper::Piper::open().map(Engine::Piper),
        }
    }

    fn voices(&self) -> Vec<VoiceInfo> {
        match self {
            #[cfg(windows)]
            Engine::WinRt(tts, _) => match tts.voices() {
                Ok(voices) => voices.into_iter().map(|v| VoiceInfo { id: v.id(), name: v.name() }).collect(),
                Err(e) => {
                    tracing::warn!("Windows speech's voices couldn't be listed: {e}");
                    Vec::new()
                }
            },
            #[cfg(windows)]
            Engine::Sapi(sapi) => sapi.voices(),
            #[cfg(target_os = "linux")]
            Engine::System { .. } => Vec::new(),
            Engine::Piper(piper) => piper.voices(),
        }
    }

    /// The voices, listed again (SAPI keeps the list it read when it started; Windows speech lists them each time).
    fn reload_voices(&mut self) -> Vec<VoiceInfo> {
        #[cfg(windows)]
        if let Engine::Sapi(sapi) = self {
            sapi.reload();
        }
        self.voices()
    }

    /// The voice with this id (empty: the default one). One that isn't installed (any more) leaves the default
    /// speaking; Settings says so.
    fn set_voice(&mut self, id: &str) {
        if !self.try_voice(id) && !id.is_empty() {
            tracing::warn!("voice {id} isn't installed: speaking with the default voice");
            self.try_voice("");
        }
    }

    /// A voice installed since the engine started is found too.
    fn try_voice(&mut self, id: &str) -> bool {
        match self {
            #[cfg(windows)]
            Engine::WinRt(tts, default) => {
                let wanted = if id.is_empty() { default.clone() } else { Some(id.to_string()) };
                let Some(wanted) = wanted else { return false };
                let voice = tts.voices().ok().and_then(|voices| voices.into_iter().find(|v| v.id() == wanted));
                voice.is_some_and(|v| tts.set_voice(&v).is_ok())
            }
            #[cfg(windows)]
            Engine::Sapi(sapi) => sapi.set_voice(id),
            #[cfg(target_os = "linux")]
            Engine::System { .. } => true,
            Engine::Piper(piper) => piper.select(id),
        }
    }

    /// The speed setting, 1.0 = normal.
    fn set_rate(&mut self, rate: f32) {
        match self {
            #[cfg(windows)]
            Engine::WinRt(tts, _) => {
                let _ = tts.set_rate((tts.normal_rate() * rate).clamp(tts.min_rate(), tts.max_rate()));
            }
            #[cfg(windows)]
            Engine::Sapi(sapi) => sapi.set_rate(rate),
            #[cfg(target_os = "linux")]
            Engine::System { rate: current, .. } => *current = rate,
            Engine::Piper(piper) => piper.set_rate(rate),
        }
    }

    fn set_volume(&mut self, volume: f32) {
        match self {
            #[cfg(windows)]
            Engine::WinRt(tts, _) => {
                let _ = tts.set_volume(volume.clamp(0.0, 1.0));
            }
            #[cfg(windows)]
            Engine::Sapi(sapi) => sapi.set_volume(volume),
            #[cfg(target_os = "linux")]
            Engine::System { volume: current, .. } => *current = volume,
            Engine::Piper(piper) => piper.set_volume(volume),
        }
    }

    /// Queues rather than interrupts, so back-to-back alerts are all heard: the engine starts this line (`busy` until
    /// it ends) and the speech thread gives it the next one then.
    fn speak(&mut self, text: &str, #[cfg(target_os = "linux")] stop: impl FnMut() -> bool) -> Result<(), String> {
        match self {
            #[cfg(windows)]
            Engine::WinRt(tts, _) => tts.speak(text, false).map(|_| ()).map_err(|e| e.to_string()),
            #[cfg(windows)]
            Engine::Sapi(sapi) => sapi.speak(text),
            #[cfg(target_os = "linux")]
            Engine::System { program, rate, volume } => {
                program.map_or(Ok(()), |program| speak(program, text, "", *rate, *volume, stop))
            }
            Engine::Piper(piper) => piper.speak(text),
        }
    }

    /// Stops the line being spoken, and Windows speech's own queue with it.
    fn stop(&mut self) {
        #[cfg(windows)]
        match self {
            Engine::WinRt(tts, _) => {
                let _ = tts.stop();
            }
            Engine::Sapi(sapi) => sapi.stop(),
            _ => {}
        }
    }

    /// SAPI is speaking a line.
    fn speaking(&self) -> bool {
        #[cfg(windows)]
        { matches!(self, Engine::Sapi(sapi) if sapi.speaking()) }
        #[cfg(target_os = "linux")]
        { false }
    }

    /// Either engine is speaking a line: the next one waits in the speech thread's own queue, where a line too old
    /// is dropped and a Clear empties it, rather than in Windows speech's.
    fn busy(&self) -> bool {
        #[cfg(windows)]
        match self {
            Engine::Sapi(sapi) => sapi.speaking(),
            Engine::WinRt(tts, _) => tts.is_speaking().unwrap_or(false),
            _ => false,
        }
        #[cfg(target_os = "linux")]
        { false }
    }

    /// Waits up to `up_to` for SAPI's line: how it went once it has ended, None while it goes on. Windows speech says
    /// how a line went when it's handed over: this only waits.
    fn wait(&mut self, _up_to: std::time::Duration) -> Option<Result<(), String>> {
        #[cfg(windows)]
        match self {
            Engine::Sapi(sapi) => sapi.wait(_up_to),
            Engine::WinRt(..) => {
                std::thread::sleep(_up_to);
                None
            }
            _ => None,
        }
        #[cfg(target_os = "linux")]
        { None }
    }

    fn spoken(&self, kind: EngineKind, result: Result<(), String>) -> VoiceStatus {
        #[cfg(windows)]
        let label = kind.label();
        #[cfg(target_os = "linux")]
        let label = match self {
            Engine::System { program: Some(program), .. } => program,
            Engine::System { program: None, .. } => return VoiceStatus::Missing,
            _ => kind.label(),
        };
        match result {
            Ok(()) => VoiceStatus::Spoke(label),
            Err(why) => {
                tracing::warn!("text-to-speech ({label}) failed: {why}");
                VoiceStatus::Failed(label, why)
            }
        }
    }
}

#[cfg(any(windows, target_os = "linux"))]
fn run(rx: Receiver<TtsCmd>, status: Arc<Mutex<VoiceStatus>>, voices: Arc<Mutex<Vec<VoiceInfo>>>) {
    use crossbeam_channel::TryRecvError;
    #[cfg(windows)]
    let _com = sapi::Com::init();
    let (mut kind, mut voice, mut rate, mut volume) = (EngineKind::default(), String::new(), 1.0, 1.0);
    // Started by the first engine choice or line to speak. One that can't start says why on every line, and is tried
    // again at most once a minute (the speech service may not have been ready, at logon).
    let mut engine: Option<Result<Engine, String>> = None;
    // System speech used while Piper is selected but not installed yet so spoken alerts aren't silently dropped.
    let mut fallback: Option<Result<Engine, String>> = None;
    let mut opened_at = Instant::now();
    const RETRY_AFTER: Duration = Duration::from_secs(60);
    // Lines waiting while SAPI speaks one, and a voice chosen meanwhile, which takes over from the next line.
    let mut lines: VecDeque<Line> = VecDeque::new();
    let mut voice_due = false;
    let mut install = None;
    let no_install = crossbeam_channel::never();
    let mut pending_test = None;
    let open = |kind: EngineKind, voice: &str, rate: f32, volume: f32| {
        let mut engine = Engine::open(kind).inspect_err(|e| tracing::warn!("text-to-speech ({}) unavailable: {e}", kind.label()));
        *voices.lock() = engine.as_ref().map(Engine::voices).unwrap_or_default();
        if let Ok(e) = &mut engine {
            e.set_voice(voice);
            e.set_rate(rate);
            e.set_volume(volume);
        }
        engine
    };
    let start_install = |install: &mut Option<Receiver<Result<(), String>>>| {
        if install.is_none() {
            let (tx, rx) = crossbeam_channel::bounded(1);
            *status.lock() = VoiceStatus::PiperInstalling(piper_install::Progress::new(0));
            let progress = status.clone();
            std::thread::Builder::new().name("nexus-piper-install".into()).spawn(move || {
                let result = piper_install::install(|p| *progress.lock() = VoiceStatus::PiperInstalling(p)).map_err(|e| format!("{e:#}"));
                let _ = tx.send(result);
            }).map_err(|e| e.to_string())?;
            *install = Some(rx);
        }
        Ok::<(), String>(())
    };
    let install_failed = |why: String| {
        tracing::warn!("Piper installation failed: {why}");
        *status.lock() = VoiceStatus::PiperInstallFailed(why);
    };
    let mut pending: VecDeque<TtsCmd> = VecDeque::new();
    loop {
        let speaking = matches!(&engine, Some(Ok(e)) if e.busy()) || matches!(&fallback, Some(Ok(e)) if e.busy());
        let cmd = if let Some(cmd) = pending.pop_front() {
            cmd
        } else if speaking {
            // While a line is spoken, commands are taken between looks at it, 50 ms apart: a new rate or volume
            // reaches that line, a new voice (SAPI) the next one, and none waits for it to end.
            match rx.try_recv() {
                Ok(cmd) => cmd,
                Err(TryRecvError::Empty) => {
                    if let Some(Ok(e)) = &mut engine
                        && let Some(result) = e.wait(Duration::from_millis(50))
                    {
                        *status.lock() = e.spoken(kind, result);
                    } else if let Some(Ok(e)) = &mut fallback {
                        let _ = e.wait(Duration::from_millis(50));
                    }
                    continue;
                }
                Err(TryRecvError::Disconnected) => break,
            }
        } else if let Some(text) = next_line(&mut lines) {
            if kind == EngineKind::Piper && engine.is_none() {
                // Piper isn't installed yet: speak alerts through system speech without disturbing Piper's install status.
                if fallback.is_none() {
                    let mut fb = Engine::open(EngineKind::default())
                        .inspect_err(|e| tracing::warn!("text-to-speech fallback ({}) unavailable: {e}", EngineKind::default().label()));
                    if let Ok(e) = &mut fb {
                        e.set_rate(rate);
                        e.set_volume(volume);
                    }
                    fallback = Some(fb);
                }
                if let Some(Ok(e)) = fallback.as_mut() {
                    #[cfg(target_os = "linux")]
                    let _ = e.speak(&text, || {
                        while let Ok(cmd) = rx.try_recv() {
                            let stop = matches!(cmd, TtsCmd::Clear);
                            pending.push_back(cmd);
                            if stop { return true; }
                        }
                        false
                    });
                    #[cfg(windows)]
                    let _ = e.speak(&text);
                }
                continue;
            }
            if engine.is_none() || (matches!(engine, Some(Err(_))) && (kind == EngineKind::Piper || opened_at.elapsed() >= RETRY_AFTER)) {
                drop(engine.take());
                engine = Some(open(kind, &voice, rate, volume));
                opened_at = Instant::now();
                voice_due = false;
            }
            match engine.as_mut() {
                Some(Ok(e)) => {
                    if std::mem::take(&mut voice_due) {
                        e.set_voice(&voice);
                    }
                    #[cfg(target_os = "linux")]
                    let result = e.speak(&text, || {
                        while let Ok(cmd) = rx.try_recv() {
                            let stop = matches!(cmd, TtsCmd::Clear);
                            pending.push_back(cmd);
                            if stop { return true; }
                        }
                        false
                    });
                    #[cfg(windows)]
                    let result = e.speak(&text);
                    match result {
                        // SAPI says how the line went once it has ended (above); Windows speech queues it.
                        Ok(()) if e.speaking() => {}
                        result => *status.lock() = e.spoken(kind, result),
                    }
                }
                Some(Err(why)) => *status.lock() = VoiceStatus::Failed(kind.label(), why.clone()),
                None => {}
            }
            continue;
        } else {
            let install_rx = install.as_ref().unwrap_or(&no_install);
            let message = crossbeam_channel::select! {
                recv(rx) -> cmd => cmd,
                recv(install_rx) -> result => {
                    install = None;
                    if kind == EngineKind::Piper {
                        match result.unwrap_or_else(|_| Err("the installation stopped unexpectedly".into())) {
                            Ok(()) => {
                                drop(fallback.take());
                                engine = Some(open(kind, &voice, rate, volume));
                                *status.lock() = match &engine {
                                    Some(Err(e)) => VoiceStatus::Failed(kind.label(), e.clone()),
                                    _ => VoiceStatus::PiperReady,
                                };
                                if let Some(text) = pending_test.take() {
                                    lines.push_back(text);
                                }
                            }
                            Err(e) => {
                                pending_test = None;
                                install_failed(e);
                            }
                        }
                    }
                    continue;
                }
            };
            match message {
                Ok(cmd) => cmd,
                Err(_) => break,
            }
        };
        match cmd {
            TtsCmd::Clear => {
                pending_test = None;
                lines.clear();
                if let Some(Ok(e)) = &mut engine {
                    e.stop();
                }
                if let Some(Ok(e)) = &mut fallback {
                    e.stop();
                }
            }
            TtsCmd::Say(text) => lines.push_back(text),
            TtsCmd::Test(text) if kind == EngineKind::Piper && engine.is_none() => {
                if install.is_some() {
                    pending_test = Some(text);
                }
            }
            TtsCmd::Test(text) => lines.push_back(text),
            TtsCmd::Engine(k) if k != kind || (k != EngineKind::Piper && engine.is_none()) || (matches!(engine, Some(Err(_))) && opened_at.elapsed() >= RETRY_AFTER) => {
                kind = k;
                // One engine at a time: the old one goes (stopping a line it speaks) before the new one starts.
                drop(engine.take());
                drop(fallback.take());
                pending_test = None;
                *status.lock() = VoiceStatus::Untried;
                if kind == EngineKind::Piper && (install.is_some() || piper_install::installed().is_none()) {
                    lines.clear();
                    voices.lock().clear();
                    *status.lock() = if install.is_some() { VoiceStatus::PiperInstalling(piper_install::Progress::new(0)) } else { VoiceStatus::PiperNeedsInstall };
                } else {
                    engine = Some(open(kind, &voice, rate, volume));
                    opened_at = Instant::now();
                }
                voice_due = false;
            }
            TtsCmd::Engine(_) => {}
            TtsCmd::Piper(PiperAction::Install) => {
                if kind == EngineKind::Piper && engine.is_none()
                    && let Err(e) = start_install(&mut install)
                {
                    install_failed(e);
                }
            }
            TtsCmd::Piper(PiperAction::Remove) => {
                let result = if install.is_some() {
                    Err("Wait for the Piper download to finish, then try again.".into())
                } else {
                    piper_install::remove().map_err(|e| format!("{e:#}"))
                };
                *status.lock() = match result {
                    Ok(true) => VoiceStatus::PiperRemoved,
                    Ok(false) => VoiceStatus::PiperNothingToRemove,
                    Err(e) => VoiceStatus::PiperRemoveFailed(e),
                };
            }
            // Settings sends the voice with every change (every frame while a slider moves): only a new one is set.
            TtsCmd::Voice(v) if v != voice => {
                voice = v;
                match &mut engine {
                    // SAPI changes voice between lines: the line being spoken keeps its own.
                    Some(Ok(e)) if e.speaking() => voice_due = true,
                    Some(Ok(e)) => {
                        e.set_voice(&voice);
                        // A voice installed since the list was read may have been found.
                        *voices.lock() = e.voices();
                    }
                    _ => {}
                }
            }
            TtsCmd::Voice(_) => {}
            TtsCmd::Rate(r) if r != rate => {
                rate = r;
                if let Some(Ok(e)) = &mut engine {
                    e.set_rate(rate);
                }
                if let Some(Ok(e)) = &mut fallback {
                    e.set_rate(rate);
                }
            }
            TtsCmd::Volume(v) if v != volume => {
                volume = v;
                if let Some(Ok(e)) = &mut engine {
                    e.set_volume(volume);
                }
                if let Some(Ok(e)) = &mut fallback {
                    e.set_volume(volume);
                }
            }
            TtsCmd::Rate(_) | TtsCmd::Volume(_) => {}
            TtsCmd::ListVoices => {
                if let Some(Ok(e)) = &mut engine {
                    *voices.lock() = e.reload_voices();
                }
            }
        }
    }
    // The engine's COM objects go before COM does (a line it speaks is stopped first).
    drop(fallback);
    drop(engine);
}

/// Linux speech programs, in the order they're tried.
#[cfg(not(windows))]
const LINUX_PROGRAMS: [&str; 3] = ["spd-say", "espeak-ng", "espeak"];

/// This system's speech programs, in the order they're tried. macOS's own `say` by its full path: an app started
/// from Finder gets a minimal PATH.
#[cfg(not(windows))]
const PROGRAMS: &[&str] = if cfg!(target_os = "macos") { &["/usr/bin/say"] } else { &LINUX_PROGRAMS };

#[cfg(not(any(windows, target_os = "linux")))]
fn list_macos_voices(program: Option<&str>) -> Vec<VoiceInfo> {
    let Some(program) = program else { return Vec::new() };
    let Ok(out) = std::process::Command::new(program).args(["-v", "?"]).output() else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    parse_macos_say_voices(&String::from_utf8_lossy(&out.stdout))
}

#[cfg(not(any(windows, target_os = "linux")))]
fn run(rx: Receiver<TtsCmd>, status: Arc<Mutex<VoiceStatus>>, voices: Arc<Mutex<Vec<VoiceInfo>>>) {
    let program = find_program(std::env::var_os("PATH"), PROGRAMS);
    if program.is_none() {
        tracing::warn!("text-to-speech unavailable: none of {PROGRAMS:?} found");
    } else if cfg!(target_os = "macos") {
        *voices.lock() = list_macos_voices(program);
    }
    let (mut voice, mut rate, mut volume) = (String::new(), 1.0, 1.0);
    let mut lines: VecDeque<Line> = VecDeque::new();
    // Takes a command; a Clear empties the lines waiting and answers true (the line being spoken stops too).
    let take = |cmd: TtsCmd, lines: &mut VecDeque<Line>, voice: &mut String, rate: &mut f32, volume: &mut f32| -> bool {
        match cmd {
            TtsCmd::Say(line) | TtsCmd::Test(line) => lines.push_back(line),
            TtsCmd::Clear => {
                lines.clear();
                return true;
            }
            TtsCmd::Rate(r) => *rate = r,
            TtsCmd::Volume(v) => *volume = v,
            TtsCmd::Voice(v) => *voice = v,
            TtsCmd::ListVoices => {
                if cfg!(target_os = "macos") {
                    *voices.lock() = list_macos_voices(program);
                }
            }
            TtsCmd::Engine(_) => {}
        }
        false
    };
    loop {
        let Some(text) = next_line(&mut lines) else {
            match rx.recv() {
                Ok(cmd) => {
                    take(cmd, &mut lines, &mut voice, &mut rate, &mut volume);
                    continue;
                }
                Err(_) => break,
            }
        };
        let Some(program) = program else {
            *status.lock() = VoiceStatus::Missing;
            continue;
        };
        // Commands that come while the line is spoken are taken between looks at the program; a Clear stops it.
        let (vo, r, v) = (voice.clone(), rate, volume);
        let result = speak(program, &text, &vo, r, v, || {
            let mut stop = false;
            while let Ok(cmd) = rx.try_recv() {
                stop |= take(cmd, &mut lines, &mut voice, &mut rate, &mut volume);
            }
            stop
        });
        *status.lock() = match result {
            Ok(()) => VoiceStatus::Spoke(program),
            Err(e) => {
                tracing::warn!("text-to-speech ({program}) failed: {e}");
                VoiceStatus::Failed(program, e)
            }
        };
    }
}

/// The first of `programs` that can be run: a full path as it is, a name on `PATH`.
#[cfg(not(windows))]
fn find_program<'a>(path: Option<std::ffi::OsString>, programs: &[&'a str]) -> Option<&'a str> {
    use std::os::unix::fs::PermissionsExt;
    use std::path::{Path, PathBuf};
    let dirs: Vec<PathBuf> = path.map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
    let runnable = |p: &Path| std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0);
    programs.iter().copied().find(|p| if Path::new(p).is_absolute() { runnable(Path::new(p)) } else { dirs.iter().any(|d| runnable(&d.join(p))) })
}

/// How a speech program gets one line: its arguments, and what it reads on standard input (`None`: nothing, the text
/// is an argument). Text on standard input can't be taken for an option, even when it starts with "-".
#[cfg(not(windows))]
fn invocation(program: &str, text: &str, voice: &str, rate: f32, volume: f32) -> (Vec<String>, Option<String>) {
    match program {
        // -w waits until the line is spoken, so back-to-back alerts queue rather than interrupt.
        "spd-say" => (vec!["-w".into(), "-r".into(), spd_rate(rate).to_string(), "-i".into(), spd_volume(volume).to_string(), "--".into(), text.into()], None),
        // macOS: say returns once the line is spoken.
        "say" => {
            let mut args = Vec::new();
            if !voice.trim().is_empty() {
                args.push("-v".into());
                args.push(voice.trim().into());
            }
            if let Some(wpm) = say_rate(rate) {
                args.push("-r".into());
                args.push(wpm.to_string());
            }
            (args, Some(say_input(text, volume)))
        }
        _ => (vec!["-s".into(), espeak_wpm(rate).to_string(), "-a".into(), espeak_amplitude(volume).to_string(), "--stdin".into()], Some(text.into())),
    }
}

/// Speaks one line and waits for it (so back-to-back alerts queue rather than interrupt), up to 2 minutes (only a
/// stuck program takes that long). The error is what the program printed, or how it ended. `stop` is asked every
/// 50 ms meanwhile: true ends the program and the line (voice switched off).
#[cfg(not(windows))]
fn speak(program: &str, text: &str, voice: &str, rate: f32, volume: f32, mut stop: impl FnMut() -> bool) -> Result<(), String> {
    use std::io::{Read, Write};
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};
    let name = std::path::Path::new(program).file_name().and_then(|n| n.to_str()).unwrap_or(program);
    let (args, input) = invocation(name, text, voice, rate, volume);
    let mut cmd = Command::new(program);
    cmd.args(&args).stdout(Stdio::null()).stderr(Stdio::piped());
    if input.is_some() {
        cmd.stdin(Stdio::piped());
    }
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    // Written and closed before waiting: say and espeak read to the end of their input before they speak. A failed
    // write (the program quit early) still leaves its exit status to wait for.
    if let (Some(mut stdin), Some(input)) = (child.stdin.take(), input) {
        let _ = stdin.write_all(input.as_bytes());
    }
    let deadline = Instant::now() + Duration::from_secs(120);
    loop {
        match child.try_wait() {
            Ok(Some(exit)) if exit.success() => return Ok(()),
            Ok(Some(exit)) => {
                let mut said = String::new();
                if let Some(mut err) = child.stderr.take() {
                    let _ = err.read_to_string(&mut said);
                }
                let said = said.trim();
                return Err(if said.is_empty() { format!("it ended with {exit}") } else { said.to_string() });
            }
            Ok(None) if stop() => {
                let _ = child.kill();
                let _ = child.wait();
                return Ok(());
            }
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(50)),
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("it didn't finish within 2 minutes".into());
            }
            Err(e) => return Err(e.to_string()),
        }
    }
}

/// The speed setting (1.0 = normal) as spd-say's rate, -100 to 100 with 0 normal.
#[cfg(not(windows))]
fn spd_rate(rate: f32) -> i32 {
    ((rate - 1.0) * 100.0).clamp(-100.0, 100.0).round() as i32
}

/// The volume setting (0 to 1) as spd-say's, -100 (silent) to 100 (full).
#[cfg(not(windows))]
fn spd_volume(volume: f32) -> i32 {
    (volume.clamp(0.0, 1.0) * 200.0 - 100.0).round() as i32
}

/// The speed setting as espeak's words per minute (175 normal, 80 to 450).
#[cfg(not(windows))]
fn espeak_wpm(rate: f32) -> i32 {
    (175.0 * rate).clamp(80.0, 450.0).round() as i32
}

/// The volume setting as espeak's amplitude, 0 to 100 (its normal; above that it distorts).
#[cfg(not(windows))]
fn espeak_amplitude(volume: f32) -> i32 {
    (volume.clamp(0.0, 1.0) * 100.0).round() as i32
}

/// The speed setting (1.0 = normal) as `say`'s words per minute; `None` at normal speed, which keeps the rate set
/// for the voice in System Settings.
#[cfg(not(windows))]
fn say_rate(rate: f32) -> Option<u32> {
    /// About the rate macOS voices speak at by default.
    const NORMAL_WPM: f32 = 180.0;
    ((rate - 1.0).abs() > 0.01).then(|| (NORMAL_WPM * rate).clamp(90.0, 720.0).round() as u32)
}

/// The line for `say`: below full volume it starts with the `[[volm]]` speech command (0 to 1). Brackets in the
/// text itself are loosened so a name can't be read as a speech command.
#[cfg(not(windows))]
fn say_input(text: &str, volume: f32) -> String {
    let text = text.replace("[[", "[ [").replace("]]", "] ]");
    let volume = volume.clamp(0.0, 1.0);
    if volume < 0.995 { format!("[[volm {volume:.2}]] {text}") } else { text }
}

#[cfg(test)]
mod queue_tests {
    use super::*;

    /// A line that waited more than half a minute is dropped when its turn comes, unless it is urgent.
    #[test]
    fn stale_lines_are_dropped_unless_urgent() {
        let long_ago = Instant::now().checked_sub(Duration::from_secs(45)).unwrap_or_else(Instant::now);
        let line = |text: &str, asked: Instant, urgent: bool| Line { text: text.into(), asked, urgent };
        let mut lines: VecDeque<Line> =
            [line("Old body", long_ago, false), line("Hull critical", long_ago, true), line("Arrived", Instant::now(), false)].into_iter().collect();
        assert_eq!(next_line(&mut lines).as_deref(), Some("Hull critical"));
        assert_eq!(next_line(&mut lines).as_deref(), Some("Arrived"));
        assert_eq!(next_line(&mut lines), None);
    }

    #[test]
    fn parses_macos_say_voice_list() {
        let sample = "\
Samantha            en_US    # Hello, my name is Samantha.
Eddy (English (US)) en_US    # Hello! My name is Eddy.
Daniel              en_GB    # Hello, my name is Daniel.

# ignored comment
";
        let got = parse_macos_say_voices(sample);
        assert_eq!(
            got,
            vec![
                VoiceInfo { id: "Samantha".into(), name: "Samantha (en_US)".into() },
                VoiceInfo { id: "Eddy (English (US))".into(), name: "Eddy (English (US)) (en_US)".into() },
                VoiceInfo { id: "Daniel".into(), name: "Daniel (en_GB)".into() },
            ]
        );
    }
}

// Linux CI runs these too, the macOS ones included (say through a stand-in script).
#[cfg(all(test, not(windows)))]
mod tests {
    use super::*;

    /// A line being spoken stops when asked (voice switched off): the program is ended, not waited for.
    #[test]
    fn a_line_stops_when_asked() {
        let started = Instant::now();
        // `sleep` takes espeak's arguments as a time it can't read and fails at once; a script that waits doesn't.
        let dir = std::env::temp_dir().join(format!("nexus-stop-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        let script = dir.join("espeak");
        std::fs::write(&script, "#!/bin/sh\nsleep 30\n").expect("script");
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).expect("mode");
        }
        let mut asked = 0;
        assert_eq!(speak(&script.to_string_lossy(), "Old body", "", 1.0, 1.0, || { asked += 1; asked > 2 }), Ok(()));
        assert!(started.elapsed() < Duration::from_secs(10));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn spd_say_ranges() {
        assert_eq!((spd_rate(1.0), spd_rate(1.5), spd_rate(3.0), spd_rate(0.5)), (0, 50, 100, -50));
        assert_eq!((spd_volume(1.0), spd_volume(0.5), spd_volume(0.0)), (100, 0, -100));
    }

    #[test]
    fn espeak_ranges() {
        assert_eq!((espeak_wpm(1.0), espeak_wpm(2.0), espeak_wpm(0.1)), (175, 350, 80));
        assert_eq!((espeak_amplitude(1.0), espeak_amplitude(0.5), espeak_amplitude(2.0)), (100, 50, 100));
    }

    #[test]
    fn say_rate_and_volume() {
        assert_eq!((say_rate(1.0), say_rate(1.5), say_rate(0.5), say_rate(10.0)), (None, Some(270), Some(90), Some(720)));
        assert_eq!(say_input("Hull critical", 1.0), "Hull critical");
        assert_eq!(say_input("Hull critical", 0.5), "[[volm 0.50]] Hull critical");
        assert_eq!(say_input("Body [[rate 1]] A 1", 1.0), "Body [ [rate 1] ] A 1");
    }

    #[test]
    fn speech_program_from_path() {
        let root = std::env::temp_dir().join(format!("nexus-tts-{}", std::process::id()));
        let (a, b) = (root.join("a"), root.join("b"));
        std::fs::create_dir_all(&a).expect("dir");
        std::fs::create_dir_all(&b).expect("dir");
        let path = |dirs: &[&std::path::Path]| Some(std::env::join_paths(dirs).expect("PATH"));
        assert_eq!(find_program(path(&[&a, &b]), &LINUX_PROGRAMS), None);
        assert_eq!(find_program(None, &LINUX_PROGRAMS), None);
        let program = |file: std::path::PathBuf, mode: u32| {
            use std::os::unix::fs::PermissionsExt;
            std::fs::write(&file, "").expect("file");
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(mode)).expect("mode");
        };
        program(b.join("espeak-ng"), 0o755);
        assert_eq!(find_program(path(&[&a, &b]), &LINUX_PROGRAMS), Some("espeak-ng"));
        // A file that can't be run doesn't count.
        program(a.join("spd-say"), 0o644);
        assert_eq!(find_program(path(&[&a, &b]), &LINUX_PROGRAMS), Some("espeak-ng"));
        // speech-dispatcher first, wherever it is on PATH.
        program(b.join("spd-say"), 0o755);
        assert_eq!(find_program(path(&[&a, &b]), &LINUX_PROGRAMS), Some("spd-say"));
        // A full path is taken as it is, with or without a PATH.
        let say = root.join("say");
        program(say.clone(), 0o755);
        let full = say.to_string_lossy();
        assert_eq!(find_program(None, &[&*full]), Some(&*full));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// `say` gets the rate as arguments and the line on standard input (a stand-in script records both).
    #[test]
    fn say_gets_the_line_on_stdin() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("nexus-say-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        let (script, out) = (dir.join("say"), dir.join("heard.txt"));
        std::fs::write(&script, format!("#!/bin/sh\nprintf '%s|' \"$@\" > '{}'\ncat >> '{}'\n", out.display(), out.display())).expect("script");
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).expect("mode");
        speak(&script.to_string_lossy(), "-1 jump left", "", 1.5, 0.25, || false).expect("spoken");
        assert_eq!(std::fs::read_to_string(&out).expect("heard"), "-r|270|[[volm 0.25]] -1 jump left");
        speak(&script.to_string_lossy(), "Arrived", "Samantha", 1.5, 0.25, || false).expect("spoken with voice");
        assert_eq!(std::fs::read_to_string(&out).expect("heard"), "-v|Samantha|-r|270|[[volm 0.25]] Arrived");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failing_program_says_why() {
        // `false` exits with an error and prints nothing.
        let e = speak("false", "test", "", 1.0, 1.0, || false).expect_err("fails");
        assert!(e.starts_with("it ended with"), "{e}");
        assert!(speak("no-such-speech-program", "test", "", 1.0, 1.0, || false).is_err());
    }
}
