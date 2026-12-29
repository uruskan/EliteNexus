use std::io::{Read, Write};
use crossbeam_channel::{bounded, Sender, Receiver};
use std::time::Duration;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

#[cfg(windows)]
#[link(name = "winmm")]
unsafe extern "system" {
    fn PlaySoundW(sound: *const u16, module: *mut core::ffi::c_void, flags: u32) -> i32;
}

pub(super) struct Piper {
    folder: PathBuf,
    voice: String,
    worker: Option<Worker>,
    rate: f32,
    volume: f32,
    _install_lock: std::fs::File,
}

impl Piper {
    pub(super) fn open() -> Result<Self, String> {
        let root = crate::settings::data_dir();
        let lock = super::piper_install::lock_file(&root).map_err(|e| format!("{e:#}"))?;
        lock.try_lock_shared().map_err(|e| e.to_string())?;
        let folder = super::piper_install::installed().ok_or("Piper is not installed")?;
        let folder = std::path::absolute(folder).map_err(|e| e.to_string())?;
        // Load the model at selection and keep it warm. Each utterance is synthesized on demand.
        Ok(Self { folder, voice: String::new(), worker: None, rate: 1.0, volume: 1.0, _install_lock: lock })
    }

    pub(super) fn voices(&self) -> Vec<super::VoiceInfo> {
        crate::flight_audio::VOICES.iter().filter(|(id, _)| {
            let dir = self.folder.join("voices").join(id);
            dir.join(format!("{id}.onnx")).is_file() && dir.join("tokens.txt").is_file() && dir.join("espeak-ng-data").is_dir()
        }).map(|(id, name)| super::VoiceInfo { id: id.to_string(), name: name.to_string() }).collect()
    }

    pub(super) fn select(&mut self, id: &str) -> bool {
        if !id.is_empty() && !self.voices().iter().any(|v| v.id == id) { return false; }
        if self.voice != id || self.worker.is_none() {
            let Ok(worker) = Worker::start(&self.folder, id) else { return false };
            self.voice = id.to_owned();
            self.worker = Some(worker);
        }
        true
    }

    pub(super) fn set_rate(&mut self, rate: f32) {
        self.rate = if rate.is_finite() { rate.clamp(0.5, 2.0) } else { 1.0 };
    }

    pub(super) fn set_volume(&mut self, volume: f32) {
        self.volume = if volume.is_finite() { volume.clamp(0.0, 1.0) } else { 1.0 };
    }

    pub(super) fn speak(&mut self, text: &str) -> Result<(), String> {
        let localized = super::speech::translate(&self.voice, text);
        let text: String = localized.chars().take(400).map(|c| if c.is_control() { ' ' } else { c }).collect();
        let text = text.trim();
        if text.is_empty() || self.volume == 0.0 {
            return Ok(());
        }
        let wav = self.synthesize(text)?;
        play(&wav, self.volume)
    }

    fn synthesize(&mut self, text: &str) -> Result<Vec<u8>, String> {
        // Keep a healthy process across alerts. An idle process can exit or stop reading its pipe.
        for attempt in 0..2 {
            if self.worker.is_none() {
                self.worker = Some(Worker::start(&self.folder, &self.voice)?);
            }
            match self.worker.as_mut().ok_or("Piper did not start")?.generate(text, self.rate) {
                Ok(wav) => return Ok(wav),
                Err(err) => {
                    self.worker = None;
                    if attempt > 0 {
                        return Err(err);
                    }
                    tracing::warn!(%err, "Restarting the Piper worker");
                }
            }
        }
        unreachable!()
    }
}

const MAX_WAV_BYTES: usize = 4 * 1024 * 1024;

fn valid_wav(wav: &[u8]) -> bool {
    if !(46..=MAX_WAV_BYTES).contains(&wav.len()) || !wav.len().is_multiple_of(2) {
        return false;
    }
    let rate = u32::from_le_bytes([wav[24], wav[25], wav[26], wav[27]]);
    &wav[..4] == b"RIFF"
        && wav[4..8] == (wav.len() as u32 - 8).to_le_bytes()
        && &wav[8..24] == b"WAVEfmt \x10\0\0\0\x01\0\x01\0"
        && (8000..=48000).contains(&rate)
        && wav[28..32] == (rate * 2).to_le_bytes()
        && &wav[32..40] == b"\x02\0\x10\0data"
        && wav[40..44] == (wav.len() as u32 - 44).to_le_bytes()
}

struct Worker {
    process: Child,
    requests: Sender<String>,
    replies: Receiver<Result<Vec<u8>, String>>,
}

impl Worker {
    fn start(folder: &Path, voice: &str) -> Result<Self, String> {
        let helper = folder.join(super::piper_install::HELPER);
        if !helper.is_file() || !folder.join("model/en_US-kristin-medium.onnx").is_file() {
            return Err("the Piper installation is incomplete".into());
        }
        let mut command = Command::new(helper);
        if !voice.is_empty() { command.arg(voice); }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0020); // CREATE_NO_WINDOW | NORMAL_PRIORITY_CLASS
        }
        let mut process = command
            .current_dir(folder)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn().map_err(|e| e.to_string())?;
        let (Some(input), Some(output)) = (process.stdin.take(), process.stdout.take()) else {
            let _ = process.kill();
            let _ = process.wait();
            return Err("couldn't open the Piper audio pipe".into());
        };
        let (requests, lines) = bounded::<String>(1);
        let (tx, replies) = bounded(1);
        let worker = Self { process, requests, replies };
        // Both writes and reads may block. The owner can still time out and reap the child.
        std::thread::Builder::new().name("piper-pipe".into()).spawn(move || {
            let (mut input, mut output) = (input, output);
            for line in lines {
                if tx.send(Self::exchange(&mut input, &mut output, &line)).is_err() {
                    break;
                }
            }
        }).map_err(|e| e.to_string())?;
        Ok(worker)
    }

    fn generate(&mut self, text: &str, rate: f32) -> Result<Vec<u8>, String> {
        self.requests.try_send(format!("{rate} 1 {text}")).map_err(|e| e.to_string())?;
        self.replies.recv_timeout(Duration::from_secs(20)).map_err(|e| format!("Piper stopped responding ({e})"))?
    }

    fn exchange(input: &mut ChildStdin, output: &mut ChildStdout, line: &str) -> Result<Vec<u8>, String> {
        writeln!(input, "{line}").map_err(|e| e.to_string())?;
        let mut len = [0; 4];
        output.read_exact(&mut len).map_err(|e| format!("Piper stopped before returning audio ({e})"))?;
        let len = u32::from_le_bytes(len) as usize;
        if !(46..=MAX_WAV_BYTES).contains(&len) {
            return Err("Piper returned no valid audio".into());
        }
        let mut wav = vec![0; len];
        output.read_exact(&mut wav).map_err(|e| e.to_string())?;
        if !valid_wav(&wav) {
            return Err("Piper returned an invalid WAV header".into());
        }
        Ok(wav)
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

#[cfg(windows)]
fn play(wav: &[u8], volume: f32) -> Result<(), String> {
    // Keep the header intact and scale only the PCM samples.
    let mut audio: Vec<u16> = wav.as_chunks::<2>().0.iter().copied().map(u16::from_le_bytes).collect();
    if volume < 1.0 {
        for sample in &mut audio[22..] {
            *sample = (f32::from(*sample as i16) * volume) as i16 as u16;
        }
    }
    // SAFETY: SND_MEMORY | SND_NODEFAULT, synchronous over the aligned WAV buffer above.
    if unsafe { PlaySoundW(audio.as_ptr(), std::ptr::null_mut(), 0x0006) } == 0 {
        return Err("Windows couldn't play the Piper audio".into());
    }
    Ok(())
}

#[cfg(target_os = "linux")]
use super::piper_linux::play;

#[cfg(all(test, voice_commands))]
mod tests {
    use super::*;
    use crate::tts::piper_install;

    #[test]
    #[ignore = "requires ELITE_NEXUS_HOME pointing to a fresh empty test directory, downloads Piper"]
    fn piper_package_roundtrip() -> anyhow::Result<()> {
        let root = PathBuf::from(std::env::var_os("ELITE_NEXUS_HOME").ok_or_else(|| anyhow::anyhow!("needs isolated home"))?);
        anyhow::ensure!(root.read_dir()?.next().is_none() && !piper_install::has_files(), "use an empty test directory without portable assets");
        let mut last = (0, 0);
        piper_install::install(|progress| {
            assert!(progress.received >= last.0 && progress.received <= progress.total);
            last = (progress.received, progress.total);
        })?;
        assert!(last.0 > 0 && last.0 == last.1);
        let mut piper = Piper::open().map_err(anyhow::Error::msg)?;
        assert!(piper.select(""));
        let pid = piper.worker.as_ref().expect("loaded").process.id();
        for _ in 0..3 {
            assert!(valid_wav(&piper.synthesize("Voice check.").map_err(anyhow::Error::msg)?));
            assert_eq!(piper.worker.as_ref().expect("loaded").process.id(), pid);
        }
        assert!(!root.join("piper-audio").exists());
        piper.worker.as_mut().expect("loaded").process.kill()?;
        assert!(valid_wav(&piper.synthesize("Voice check.").map_err(anyhow::Error::msg)?));
        assert_ne!(piper.worker.as_ref().expect("restarted").process.id(), pid);
        assert!(piper_install::remove().is_err());
        drop(piper);
        assert!(piper_install::remove()?);
        assert!(!piper_install::has_files());
        Ok(())
    }
}
