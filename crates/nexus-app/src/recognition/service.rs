use super::{
    VoiceCommand, install,
    matching::{Hypothesis, VoskUpdate, WordScore, grammar},
};
#[cfg(windows)]
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use crossbeam_channel::{Receiver, Sender, bounded, never, select_biased, unbounded};
use parking_lot::Mutex;
use std::{
    fs::File,
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicU32, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

#[derive(Clone, Default)]
pub struct Status {
    pub devices: Vec<String>,
    pub installed: bool,
    pub present: bool,
    pub progress: Option<crate::tts::piper_install::Progress>,
    pub busy: bool,
    pub listening: bool,
    pub input_active: bool,
    pub level: f32,
    pub sample_rate: u32,
    pub dropped_frames: u64,
    capture: Option<Arc<CaptureStats>>,
    pub note: String,
    pub phrase: String,
}

#[cfg(target_os = "linux")]
pub use super::hotkeys::{HotkeyStatus, PortalState};

enum Request {
    Configure(bool, String),
    Grammar(String),
    Refresh,
    Install(String),
    Remove,
}

pub struct Recognition {
    hotkeys: super::hotkeys::GameHotkeys,
    requests: Sender<Request>,
    hypotheses: Receiver<(Instant, Hypothesis)>,
    status: Arc<Mutex<Status>>,
}

impl Recognition {
    pub fn start(root: PathBuf, ctx: egui::Context) -> Self {
        let (requests, rx) = unbounded();
        let (tx, hypotheses) = bounded(64);
        let status = Arc::new(Mutex::new(Status::default()));
        let state = status.clone();
        #[cfg(target_os = "linux")]
        let hotkeys = super::hotkeys::GameHotkeys::start(ctx.clone());
        #[cfg(not(target_os = "linux"))]
        let hotkeys = super::hotkeys::GameHotkeys::start();
        if let Err(err) = std::thread::Builder::new()
            .name("nexus-recognition".into())
            .spawn(move || run(&root, &ctx, &rx, &state, &tx))
        {
            status.lock().note = err.to_string();
        }
        Self {
            hotkeys,
            requests,
            hypotheses,
            status,
        }
    }

    pub fn status(&self) -> Status {
        let mut status = self.status.lock().clone();
        if let Some(capture) = &status.capture {
            let last = capture.last_packet_ms.load(Ordering::Relaxed);
            status.input_active = last > 0 && capture.now_ms().saturating_sub(last) < 750;
            let peak = f32::from_bits(capture.peak.load(Ordering::Relaxed));
            if status.input_active && peak > 0.0 {
                status.level = ((20.0 * peak.log10() + 60.0) / 60.0).clamp(0.0, 1.0);
            }
            status.dropped_frames = capture.dropped.load(Ordering::Relaxed);
        }
        status
    }

    pub fn configure(&self, enabled: bool, mic: &str) {
        #[cfg(target_os = "linux")]
        self.hotkeys.invalidate();
        let _ = self.requests.send(Request::Configure(enabled, mic.into()));
    }

    pub fn refresh(&self) {
        let _ = self.requests.send(Request::Refresh);
    }
    pub fn install(&self, mic: &str) {
        let _ = self.requests.send(Request::Install(mic.into()));
    }
    pub fn remove(&self) {
        #[cfg(target_os = "linux")]
        self.hotkeys.invalidate();
        let _ = self.requests.send(Request::Remove);
    }

    pub fn update_profile(&self, commands: &[VoiceCommand]) {
        let _ = self.requests.send(Request::Grammar(grammar(commands)));
    }

    pub fn trigger_hotkey(&self, command: &VoiceCommand) {
        #[cfg(windows)]
        self.hotkeys.trigger(&command.hotkeys, command.hold_ms);
        #[cfg(target_os = "linux")]
        self.hotkeys.trigger(&command.hotkeys);
    }

    #[cfg(target_os = "linux")]
    pub fn configure_hotkeys(&self, backend: super::WaylandHotkeyBackend, restore_token: Option<String>) {
        self.hotkeys.configure(backend, restore_token);
    }

    #[cfg(target_os = "linux")]
    pub fn hotkey_status(&self) -> HotkeyStatus {
        self.hotkeys.status()
    }

    #[cfg(target_os = "linux")]
    pub fn recheck_hotkeys(&self) {
        self.hotkeys.recheck();
    }

    #[cfg(target_os = "linux")]
    pub fn authorize_portal(&self) {
        self.hotkeys.authorize_portal();
    }

    #[cfg(target_os = "linux")]
    pub fn take_portal_restore_token(&self) -> Option<String> {
        self.hotkeys.take_restore_token()
    }

    pub fn hypotheses(&self) -> impl Iterator<Item = Hypothesis> + '_ {
        // Never replay old commands when the app resumes from sleep or a blocked UI.
        self.hypotheses.try_iter().map(|(when, update)| {
            if when.elapsed() > Duration::from_secs(2) {
                Hypothesis::Reset
            } else {
                update
            }
        })
    }
}

fn run(
    root: &Path,
    ctx: &egui::Context,
    rx: &Receiver<Request>,
    state: &Mutex<Status>,
    hypotheses: &Sender<(Instant, Hypothesis)>,
) {
    let mut enabled = false;
    let mut mic = String::new();
    let mut recovery = Recovery::default();
    let mut grammar = grammar(&[]);
    let mut session: Option<Session> = None;
    let mut status = Status {
        installed: install::installed(root),
        present: install::present(root),
        ..Default::default()
    };
    refresh_devices(&mut status);
    publish(&status, state, ctx);

    enum Event {
        Request(Request),
        Audio(Vec<f32>),
        Fault(String),
        Exit,
        Check,
    }

    let no_audio = never();
    let no_errors = never();
    loop {
        let audio = session.as_ref().map_or(&no_audio, |active| &active.audio);
        let errors = session.as_ref().map_or(&no_errors, |active| &active.errors);
        let check_after = if session.is_some() {
            Duration::from_secs(4)
        } else {
            recovery.retry_at.map_or(Duration::from_secs(3600), |t| {
                t.saturating_duration_since(Instant::now())
            })
        };
        let event = select_biased! {
            recv(rx) -> msg => msg.map_or(Event::Exit, Event::Request),
            recv(errors) -> msg => Event::Fault(msg.unwrap_or_else(|_| "Microphone capture stopped.".into())),
            recv(audio) -> msg => msg.map_or_else(
                |_| Event::Fault("Microphone audio stopped.".into()), Event::Audio
            ),
            default(check_after) => Event::Check,
        };
        let event = match event {
            Event::Check if session.is_some() => Event::Fault("No microphone packets for four seconds.".into()),
            Event::Check if enabled && recovery.retry_at.is_some() => Event::Request(Request::Refresh),
            Event::Check => continue,
            event => event,
        };
        if let Event::Exit = event {
            return;
        }
        if let Event::Request(request) = event {
            // Only rebuild the Vosk decoding graph when the enabled phrase list changes.
            let request = if let Request::Grammar(next) = request {
                if grammar == next {
                    continue;
                }
                grammar = next;
                if !enabled {
                    continue;
                }
                Request::Configure(enabled, mic.clone())
            } else {
                if matches!(&request, Request::Configure(on, name) if *on == enabled && *name == mic && (!enabled || session.is_some()))
                {
                    continue;
                }
                request
            };
            let _ = hypotheses.try_send((Instant::now(), Hypothesis::Reset));
            session = None;
            status.listening = false;
            status.capture = None;
            status.phrase.clear();
            status.note.clear();
            recovery.retry_at = None;
            match request {
                Request::Grammar(_) => unreachable!(),
                Request::Configure(on, name) => {
                    enabled = on;
                    mic = name;
                    recovery = Recovery::default();
                }
                Request::Refresh => refresh_devices(&mut status),
                Request::Install(name) => {
                    enabled = true;
                    mic = name;
                    status.busy = true;
                    status.note = "Installing Vosk…".into();
                    publish(&status, state, ctx);
                    status.note = match install::install(root, |p| {
                        status.progress = Some(p);
                        publish(&status, state, ctx);
                    }) {
                        Ok(()) => "Vosk installed.".into(),
                        Err(err) => format!("{err:#}"),
                    };
                    status.progress = None;
                    status.busy = false;
                }
                Request::Remove => {
                    enabled = false;
                    status.busy = true;
                    status.note = "Removing Vosk…".into();
                    publish(&status, state, ctx);
                    status.note = match install::remove(root) {
                        Ok(()) => "Vosk removed. Your commands are saved.".into(),
                        Err(err) => format!("{err:#}"),
                    };
                    status.busy = false;
                }
            }
            status.installed = install::installed(root);
            status.present = install::present(root);
            if enabled && status.installed {
                status.note = "Opening microphone and model…".into();
                publish(&status, state, ctx);
                match Session::open(root, &mic, &grammar) {
                    Ok(opened) => {
                        status.sample_rate = opened.rate;
                        status.capture = Some(opened.capture.clone());
                        session = Some(opened);
                        status.listening = true;
                        status.note = "Listening locally.".into();
                    }
                    Err(err) => status.note = recovery.schedule(err),
                }
            }
            publish(&status, state, ctx);
            continue;
        }

        let fault = match event {
            Event::Audio(mut samples) => {
                let Some(active) = &mut session else { continue };
                if active.capture.started.elapsed() > Duration::from_secs(30) {
                    recovery.failures = 0;
                }
                // If inference fell behind, combine queued frames to reduce pipe round trips.
                // The helper accepts no more than 65536 samples in a single packet.
                let extra = (65536 / samples.len()).clamp(1, 4) - 1;
                for next in active.audio.try_iter().take(extra) {
                    samples.extend(next);
                }
                match active.worker.decode(active.rate, &samples).and_then(parse_hypothesis) {
                    Ok(Some(update)) => {
                        let (text, terminal) = match &update {
                            #[cfg(test)]
                            Hypothesis::Partial(text) => (text.as_str(), false),
                            #[cfg(test)]
                            Hypothesis::Final(text) => (text.as_str(), true),
                            Hypothesis::Vosk(data) => (data.text.as_str(), data.terminal),
                            Hypothesis::Reset => ("", true),
                        };
                        if !terminal && text.is_empty() && !active.partial_open {
                            continue;
                        }
                        active.partial_open = !terminal && !text.is_empty();
                        if terminal && !text.is_empty() {
                            status.phrase = text.to_owned();
                            publish(&status, state, ctx);
                        }
                        let _ = hypotheses.try_send((Instant::now(), update));
                        ctx.request_repaint();
                        None
                    }
                    Ok(None) => None,
                    Err(err) => Some(err),
                }
            }
            Event::Fault(err) => Some(err),
            Event::Request(_) | Event::Exit | Event::Check => None,
        };
        if let Some(err) = fault {
            let _ = hypotheses.try_send((Instant::now(), Hypothesis::Reset));
            tracing::warn!(reason = %err, "Voice recognition stopped");
            status.note = recovery.schedule(err);
            status.listening = false;
            status.capture = None;
            status.phrase.clear();
            session = None;
            publish(&status, state, ctx);
        }
    }
}

fn publish(status: &Status, state: &Mutex<Status>, ctx: &egui::Context) {
    *state.lock() = status.clone();
    ctx.request_repaint();
}

#[derive(Default)]
struct Recovery {
    failures: u32,
    retry_at: Option<Instant>,
}

impl Recovery {
    fn schedule(&mut self, reason: String) -> String {
        let delay = (1_u64 << self.failures.min(5)).min(30);
        self.failures = self.failures.saturating_add(1);
        self.retry_at = Some(Instant::now() + Duration::from_secs(delay));
        format!("{reason} Retrying in {delay} s.")
    }
}

#[cfg(windows)]
fn refresh_devices(status: &mut Status) {
    match cpal::default_host().input_devices() {
        Ok(devices) => {
            status.devices = devices.filter_map(|device| device.name().ok()).collect();
            status.devices.sort();
            status.devices.dedup();
        }
        Err(err) => {
            status.devices.clear();
            status.note = format!("Could not list microphones: {err}");
        }
    }
}

struct Session {
    #[cfg(windows)]
    _stream: cpal::Stream,
    #[cfg(target_os = "linux")]
    _stream: PulseCapture,
    worker: Worker,
    audio: Receiver<Vec<f32>>,
    errors: Receiver<String>,
    capture: Arc<CaptureStats>,
    partial_open: bool,
    rate: u32,
    _lock: File,
}

#[cfg(windows)]
impl Session {
    fn open(root: &Path, mic: &str, grammar: &str) -> Result<Self, String> {
        let host = cpal::default_host();
        let device = if mic.is_empty() {
            host.default_input_device()
        } else {
            host.input_devices()
                .map_err(|e| e.to_string())?
                .find(|device| device.name().is_ok_and(|name| name == mic))
        }
        .ok_or("Microphone unavailable. Select an input or refresh the list.")?;
        let supported = device.default_input_config().map_err(|e| e.to_string())?;
        let format = supported.sample_format();
        let config: cpal::StreamConfig = supported.into();
        let rate = config.sample_rate.0;
        let lock = install::lock(root).map_err(|e| e.to_string())?;
        lock.try_lock_shared().map_err(|e| e.to_string())?;
        let worker = Worker::open(&install::folder(root), rate, grammar)?;
        // At 50 ms per frame this absorbs up to three seconds of short CPU stalls.
        let (audio_tx, audio) = bounded(60);
        let (err_tx, errors) = bounded(1);
        let stats = Arc::new(CaptureStats::new());
        let stream = match format {
            cpal::SampleFormat::F32 => capture(&device, &config, audio_tx, err_tx, stats.clone(), |v: f32| v),
            cpal::SampleFormat::I16 => capture(&device, &config, audio_tx, err_tx, stats.clone(), |v: i16| {
                f32::from(v) / 32768.0
            }),
            cpal::SampleFormat::U16 => capture(&device, &config, audio_tx, err_tx, stats.clone(), |v: u16| {
                f32::from(v) / 32768.0 - 1.0
            }),
            cpal::SampleFormat::I32 => capture(&device, &config, audio_tx, err_tx, stats.clone(), |v: i32| {
                v as f32 / 2147483648.0
            }),
            _ => return Err(format!("Unsupported microphone sample format: {format}")),
        }
        .map_err(|e| e.to_string())?;
        stream.play().map_err(|e| e.to_string())?;
        tracing::info!(
            model = "Vosk",
            rate,
            channels = config.channels,
            ?format,
            "Voice recognition input opened"
        );
        Ok(Self {
            _stream: stream,
            worker,
            audio,
            errors,
            capture: stats,
            partial_open: false,
            rate,
            _lock: lock,
        })
    }
}

// The audio callback owns the meter updates. Drawing it never waits for inference.
struct CaptureStats {
    started: Instant,
    last_packet_ms: AtomicU64,
    peak: AtomicU32,
    dropped: AtomicU64,
}

impl CaptureStats {
    fn new() -> Self {
        Self {
            started: Instant::now(),
            last_packet_ms: AtomicU64::new(0),
            peak: AtomicU32::new(0),
            dropped: AtomicU64::new(0),
        }
    }

    fn now_ms(&self) -> u64 {
        self.started.elapsed().as_millis() as u64 + 1
    }
}

#[cfg(windows)]
fn capture<T: cpal::SizedSample + Copy>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    tx: Sender<Vec<f32>>,
    errors: Sender<String>,
    stats: Arc<CaptureStats>,
    convert: impl Fn(T) -> f32 + Send + 'static,
) -> Result<cpal::Stream, cpal::BuildStreamError> {
    let channels = usize::from(config.channels.max(1));
    let frame_size = (config.sample_rate.0 as usize / 20).clamp(1, 65536);
    let mut frame = Vec::with_capacity(frame_size);
    let mut peak = 0.0_f32;
    let mut meter = 0.0_f32;
    let mut channel = 0;
    device.build_input_stream(
        config,
        move |audio: &[T], _| {
            if audio.len() < channels {
                return;
            }
            stats.last_packet_ms.store(stats.now_ms(), Ordering::Relaxed);
            if channels > 1 {
                // Prefer a channel carrying the voice. Averaging opposite-phase or inactive
                // channels can make the microphone appear silent.
                let strength = |index| {
                    audio
                        .iter()
                        .skip(index)
                        .step_by(channels)
                        .copied()
                        .map(&convert)
                        .filter(|s| s.is_finite())
                        .fold(0.0_f32, |p, x| p.max(x.abs()))
                };
                let mut best = strength(channel);
                for index in 0..channels {
                    if index != channel {
                        let candidate = strength(index);
                        if candidate > best * 1.25 {
                            channel = index;
                            best = candidate;
                        }
                    }
                }
            }
            for samples in audio.chunks_exact(channels) {
                let mono = convert(samples[channel]);
                let mono = if mono.is_finite() { mono.clamp(-1.0, 1.0) } else { 0.0 };
                peak = peak.max(mono.abs());
                frame.push(mono);
                if frame.len() == frame_size {
                    meter = peak.max(meter * 0.82);
                    stats.peak.store(meter.to_bits(), Ordering::Relaxed);
                    peak = 0.0;
                    if tx
                        .try_send(std::mem::replace(&mut frame, Vec::with_capacity(frame_size)))
                        .is_err_and(|err| err.is_full())
                    {
                        stats.dropped.fetch_add(1, Ordering::Relaxed);
                    }
                }
            }
        },
        move |err| {
            let _ = errors.try_send(format!("Microphone disconnected or unavailable: {err}"));
        },
        None,
    )
}

struct Worker {
    child: Child,
    input: Sender<Vec<u8>>,
    output: Receiver<String>,
}

impl Worker {
    fn open(folder: &Path, rate: u32, grammar: &str) -> Result<Self, String> {
        let folder = std::path::absolute(folder).map_err(|e| e.to_string())?;
        let helper = install::worker(&folder).map_err(|e| format!("{e:#}"))?;
        let startup = {
            let phrases: Vec<String> = serde_json::from_str(grammar).map_err(|err| err.to_string())?;
            let verify = phrases
                .iter()
                .any(|phrase| phrase != "[unk]" && phrase.split_whitespace().count() == 1);
            format!("{rate} {}\n{grammar}\n", u8::from(verify))
        };
        let mut command = Command::new(helper);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000);
        }
        let mut child = command
            .current_dir(&folder)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| e.to_string())?;
        let (Some(mut stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Could not open recognition worker pipes".into());
        };
        let (input, frames) = bounded::<Vec<u8>>(1);
        let (replies, output) = bounded(1);
        let worker = Self { child, input, output };
        // Keep both pipe operations off the capture thread. The caller can time out and kill the
        // child even if it stops reading or writing.
        std::thread::Builder::new()
            .name("recognition-pipe".into())
            .spawn(move || {
                if stdin.write_all(startup.as_bytes()).is_err() {
                    return;
                }
                let mut lines = BufReader::new(stdout).lines();
                let send_reply = |line| match line {
                    Some(Ok(line)) => replies.send(line).is_ok(),
                    _ => false,
                };
                if !send_reply(lines.next()) {
                    return;
                }
                for frame in frames {
                    if stdin.write_all(&frame).is_err() || !send_reply(lines.next()) {
                        break;
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        if worker.output.recv_timeout(Duration::from_secs(15)).as_deref() != Ok("ready") {
            return Err("Could not start Vosk. Try reinstalling the model.".into());
        }
        Ok(worker)
    }

    fn decode(&mut self, rate: u32, samples: &[f32]) -> Result<String, String> {
        let mut frame = Vec::with_capacity(8 + samples.len() * 4);
        frame.extend_from_slice(&rate.to_le_bytes());
        frame.extend_from_slice(&(samples.len() as u32).to_le_bytes());
        for sample in samples {
            frame.extend_from_slice(&sample.to_le_bytes());
        }
        self.input
            .try_send(frame)
            .map_err(|e| format!("Recognition audio pipe stopped: {e}"))?;
        self.output
            .recv_timeout(Duration::from_secs(2))
            .map_err(|e| format!("Recognition worker stopped responding: {e}"))
    }
}

fn parse_hypothesis(line: String) -> Result<Option<Hypothesis>, String> {
    if line.is_empty() {
        return Ok(None);
    }
    let (kind, payload) = line
        .split_once('\t')
        .ok_or("Recognition worker returned an invalid event")?;
    match kind {
        "j" | "J" => {
            #[derive(Default, serde::Deserialize)]
            #[serde(default)]
            struct ResultJson {
                text: String,
                partial: String,
                result: Vec<WordScore>,
                partial_result: Vec<WordScore>,
            }
            let (primary, independent) = payload.split_once('\t').map_or((payload, None), |(a, b)| (a, Some(b)));
            let primary: ResultJson = serde_json::from_str(primary).map_err(|e| e.to_string())?;
            let terminal = kind == "J";
            let verification = independent
                .map(serde_json::from_str::<ResultJson>)
                .transpose()
                .map_err(|e| e.to_string())?
                .map_or_else(
                    Vec::new,
                    |data| if terminal { data.result } else { data.partial_result },
                );
            let (text, words) = if terminal {
                (primary.text, primary.result)
            } else {
                (primary.partial, primary.partial_result)
            };
            Ok(Some(Hypothesis::Vosk(VoskUpdate {
                text,
                terminal,
                words,
                verification,
            })))
        }
        _ => Err("Recognition worker returned an unknown event".into()),
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(target_os = "linux")]
#[path = "linux_capture.rs"]
mod linux_capture;
#[cfg(target_os = "linux")]
use linux_capture::{PulseCapture, refresh_devices};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retry_after_loss_and_stop_on_disable() {
        let mut recovery = Recovery::default();
        for delay in [1, 2, 4, 8, 16, 30, 30] {
            let since = Instant::now();
            let note = recovery.schedule("Offline".into());
            assert!(note.ends_with(&format!("in {delay} s.")));
            assert!(recovery.retry_at.is_some_and(|t| t >= since + Duration::from_secs(delay)));
        }
        recovery = Recovery::default();
        assert!(recovery.retry_at.is_none());
    }
}
