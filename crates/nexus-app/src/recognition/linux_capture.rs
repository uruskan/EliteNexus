//! PulseAudio / PipeWire capture. The child can be stopped even if the sound server is unresponsive.
use super::*;
use std::io::Read;

pub(super) fn refresh_devices(status: &mut Status) {
    status.devices.clear();
    if let Ok(list) = Command::new("pactl").args(["list", "short", "sources"]).output() {
        for line in String::from_utf8_lossy(&list.stdout).lines() {
            if let Some(name) = line.split_whitespace().nth(1)
                && !name.ends_with(".monitor")
            {
                status.devices.push(name.to_owned());
            }
        }
    }
}

pub(super) struct PulseCapture(Child);

impl Drop for PulseCapture {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Session {
    pub(super) fn open(root: &Path, mic: &str, grammar: &str) -> Result<Self, String> {
        let rate = 16000;
        let lock = install::lock(root).map_err(|e| e.to_string())?;
        lock.try_lock_shared().map_err(|e| e.to_string())?;
        let worker = Worker::open(&install::folder(root), rate, grammar)?;
        let mut command = Command::new("parec");
        command.args([
            "--raw",
            "--format=s16le",
            "--rate=16000",
            "--channels=1",
            "--latency-msec=50",
        ]);
        if !mic.is_empty() {
            command.arg(format!("--device={mic}"));
        }
        let mut stream = PulseCapture(
            command
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|e| format!("Vosk needs parec (pulseaudio-utils): {e}"))?,
        );
        let mut reader = stream.0.stdout.take().ok_or("Could not read the microphone")?;
        let (tx, audio) = bounded(60);
        let (err, errors) = bounded(1);
        let capture = Arc::new(CaptureStats::new());
        let stats = capture.clone();
        std::thread::Builder::new()
            .name("vosk-pulse".into())
            .spawn(move || {
                let mut bytes = [0; 1600];
                while reader.read_exact(&mut bytes).is_ok() {
                    let samples: Vec<_> = bytes
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .map(|b| f32::from(i16::from_le_bytes(*b)) / 32768.0)
                        .collect();
                    let peak = samples.iter().fold(0.0_f32, |p, v| p.max(v.abs()));
                    stats.peak.store(peak.to_bits(), Ordering::Relaxed);
                    stats.last_packet_ms.store(stats.now_ms(), Ordering::Relaxed);
                    if let Err(e) = tx.try_send(samples) {
                        if e.is_disconnected() {
                            return;
                        }
                        stats.dropped.fetch_add(1, Ordering::Relaxed);
                    }
                }
                let _ = err.try_send("Microphone disconnected. Check the PulseAudio source.".into());
            })
            .map_err(|e| e.to_string())?;
        Ok(Self {
            _stream: stream,
            worker,
            audio,
            errors,
            capture,
            partial_open: false,
            rate,
            _lock: lock,
        })
    }
}
