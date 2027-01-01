//! Optional live Journal sounds, independent of the speech queue.
use crate::settings::Settings;
use nexus_journal::events::Event;
use std::{collections::BTreeMap, path::PathBuf};

// The locale, not the position of a model in the picker, selects a speech catalogue.
#[cfg(any(windows, target_os = "linux", test))]
pub const VOICES: &[(&str, &str)] = &[
    ("pt_PT-dii-high", "Dii · High"),
    ("pt_PT-miro-high", "Miro · High"),
    ("pt_PT-tugao-medium", "Tugão · Medium"),
    ("pt_BR-cadu-medium", "Cadu · Medium"),
    ("pt_BR-faber-medium", "Faber · Medium"),
    ("pt_BR-jeff-medium", "Jeff · Medium"),
    ("en_US-lessac-high", "Lessac · High"),
    ("en_US-ryan-high", "Ryan · High"),
    ("en_GB-cori-high", "Cori · High"),
    ("en_GB-alan-medium", "Alan · Medium"),
    ("es_ES-davefx-medium", "Davefx · Medium"),
    ("es_ES-miro-high", "Miro · High"),
    ("es_ES-sharvard-medium", "Sharvard · Medium"),
    ("fr_FR-siwis-medium", "Siwis · Medium"),
    ("fr_FR-tom-medium", "Tom · Medium"),
    ("fr_FR-miro-high", "Miro · High"),
    ("de_DE-thorsten-medium", "Thorsten · Medium"),
    ("de_DE-thorsten-high", "Thorsten · High"),
    ("de_DE-miro-high", "Miro · High"),
    ("it_IT-paola-medium", "Paola · Medium"),
    ("it_IT-dii-high", "Dii · High"),
    ("it_IT-miro-high", "Miro · High"),
    ("id_ID-news_tts-medium", "News · Medium"),
];

// Locale, picker label, speech.tsv column, preview.
pub const LANGUAGES: &[(&str, &str, usize, &str)] = &[
    ("pt_PT", "Português (Portugal)", 1, "Teste de voz. Acoplagem autorizada. Plataforma trinta e seis."),
    ("pt_BR", "Português (Brasil)", 2, "Teste de voz. Todos os sistemas estão funcionando."),
    ("en_US", "English (US)", 0, "Voice check. All systems nominal."),
    ("en_GB", "English (UK)", 0, "Voice check. All systems nominal."),
    ("es_ES", "Español", 3, "Prueba de voz. Todos los sistemas funcionan."),
    ("fr_FR", "Français", 4, "Test vocal. Tous les systèmes sont opérationnels."),
    ("de_DE", "Deutsch", 5, "Sprachtest. Alle Systeme sind bereit."),
    ("it_IT", "Italiano", 6, "Prova vocale. Tutti i sistemi sono operativi."),
    ("id_ID", "Bahasa Indonesia", 7, "Tes suara. Semua sistem berfungsi normal."),
];

pub fn locale(id: &str) -> &str {
    id.split_once('-').map_or("en_US", |v| v.0)
}

#[cfg(any(windows, target_os = "linux"))]
pub fn column(id: &str) -> usize {
    LANGUAGES.iter().find(|r| r.0 == locale(id)).map_or(0, |r| r.2)
}

pub fn preview(s: &Settings) -> &'static str {
    if s.tts_engine == crate::tts::EngineKind::Piper
        && let Some(row) = LANGUAGES.iter().find(|r| r.0 == locale(&s.tts_voice)) {
        return row.3;
    }
    "Voice check. All systems nominal."
}

const EVENTS: &[(&str, &str)] = &[
    ("DockingRequested", "Docking requested"), ("DockingGranted", "Docking granted"),
    ("DockingDenied", "Docking denied"), ("DockingCancelled", "Docking cancelled"),
    ("DockingTimeout", "Permission expired"), ("Docked", "Docked"), ("Undocked", "Undocked"),
    ("Touchdown", "Planetary landing"), ("Liftoff", "Planetary liftoff"),
    ("SupercruiseEntry", "Enter supercruise"), ("SupercruiseExit", "Exit supercruise"),
    ("StartJump", "Hyperspace jump started"), ("FSDJump", "System arrival"),
    ("CarrierJumpRequest", "Carrier jump requested"), ("CarrierJumpCancelled", "Carrier jump cancelled"),
    ("CarrierJump", "Carrier arrival"), ("Interdicted", "Interdicted"), ("HullDamage", "Hull damage"),
    ("JetConeBoost", "Jet cone boost"), ("ScanOrganic", "Organic scan"),
];

pub fn event_key(e: &Event) -> Option<&'static str> {
    match e {
        Event::StartJump(j) if j.jump_type != "Hyperspace" => return None,
        Event::Touchdown(t) | Event::Liftoff(t) if t.taxi == Some(true) || t.multicrew == Some(true)
            || t.on_station == Some(true) || t.on_planet == Some(false) || t.player_controlled == Some(false) => return None,
        _ => {}
    }
    EVENTS.iter().find(|r| r.0 == e.name()).map(|r| r.0)
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Sounds {
    enabled: bool,
    volume: u32,
    files: BTreeMap<String, PathBuf>,
}
impl Default for Sounds {
    fn default() -> Self { Self { enabled: false, volume: 70, files: BTreeMap::new() } }
}

impl Sounds {
    pub fn trigger(&self, key: &str) {
        #[cfg(all(windows, voice_commands))]
        if self.enabled && let Some(file) = self.files.get(key) { playback::enqueue(file, self.volume); }
        #[cfg(not(all(windows, voice_commands)))]
        let _ = key;
    }
}

#[cfg(all(windows, voice_commands))]
pub fn show(ui: &mut egui::Ui, sounds: &mut Sounds) -> bool {
    use crate::widgets::{self, Steps};
    widgets::settings_card(ui, "Event sounds", |_| {}, |g| {
        let mut changed = g.switch(&mut sounds.enabled, "Play sounds", "Live events only. Independent of spoken alerts.");
        g.row("Effects volume", "", |ui| {
            changed |= widgets::whole_field(ui, &mut sounds.volume, 0..=100, Steps::By(5.0), " %").changed();
        });
        g.content(|ui| {
            widgets::footnote(ui, "Choose a local WAV file per event. PCM 16-bit, mono or stereo, up to 10 seconds. Preview works even when sounds are off.");
            if let Some(message) = playback::ERROR.lock().clone() {
                ui.colored_label(crate::theme::pal::WARN, message);
            }
        });
        for &(key, title) in EVENTS {
            let path = sounds.files.get(key).cloned();
            let name = path.as_ref().and_then(|p| p.file_name()).and_then(|n| n.to_str()).unwrap_or("Silent");
            g.row(title, name, |ui| {
                ui.push_id(key, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        if widgets::button(ui, "WAV…").clicked()
                            && let Some(file) = rfd::FileDialog::new().add_filter("PCM audio", &["wav"]).pick_file() {
                            match playback::decode(&file) {
                                Ok(_) => {
                                    *playback::ERROR.lock() = None;
                                    sounds.files.insert(key.to_owned(), file);
                                    changed = true;
                                }
                                Err(e) => *playback::ERROR.lock() = Some(e.to_string()),
                            }
                        }
                        if let Some(file) = &path {
                            if widgets::button(ui, "Play").clicked() { playback::enqueue(file, sounds.volume); }
                            if widgets::button(ui, "Clear").clicked() {
                                sounds.files.remove(key);
                                changed = true;
                            }
                        }
                    });
                });
            });
        }
        changed
    })
}

#[cfg(all(windows, voice_commands))]
mod playback {
    use anyhow::{Result, ensure, Context};
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use std::{io::Read, path::{Path, PathBuf}, sync::OnceLock, time::{Duration,Instant}};
    pub(super) static ERROR: parking_lot::Mutex<Option<String>> = parking_lot::Mutex::new(None);
    type Job = (PathBuf, u32, Instant);
    pub(super) fn enqueue(path: &Path, volume: u32) {
        static QUEUE: OnceLock<crossbeam_channel::Sender<Job>> = OnceLock::new();
        if volume == 0 { return; }
        let tx = QUEUE.get_or_init(|| {
            let (tx, rx) = crossbeam_channel::bounded::<Job>(4);
            let _ = std::thread::Builder::new().name("journal-audio".into()).spawn(move || {
                for (file, gain, at) in rx {
                    if at.elapsed() > Duration::from_secs(2) { continue; }
                    *ERROR.lock() = play(&file, gain).err().map(|e| format!("Event sound: {e}"));
                }
            });
            tx
        });
        if tx.try_send((path.into(), volume.min(100), Instant::now())).is_err() {
            tracing::warn!("Dropped an event sound because the player was busy");
        }
    }

    pub(super) struct Clip { frames: Vec<[f32;2]>, rate: u32 }
    pub(super) fn decode(path: &Path) -> Result<Clip> {
        let mut b = Vec::new();
        std::fs::File::open(path).context("Cannot open WAV file")?.take(4_194_305).read_to_end(&mut b)?;
        parse(&b)
    }
    fn parse(b: &[u8]) -> Result<Clip> {
        ensure!(b.len() <= 4_194_304 && b.starts_with(b"RIFF") && b.get(8..12) == Some(b"WAVE"), "Choose a WAV file up to 4 MiB");
        let u32at = |p:usize| u32::from_le_bytes([b[p], b[p+1], b[p+2], b[p+3]]);
        let mut fmt = None;
        let mut data = None;
        let mut i = 12;
        while i + 8 <= b.len() {
            let n = u32at(i+4) as usize;
            let block = b.get(i+8..i+8+n).context("Truncated WAV chunk")?;
            match &b[i..i+4] {
                b"fmt " if n >= 16 => {
                    ensure!(block[..2] == [1,0] && block[14..16] == [16,0] && matches!(&block[2..4], [1,0] | [2,0]), "Use mono or stereo 16-bit PCM WAV");
                    fmt = Some((block[2] as usize, u32at(i+12)));
                }
                b"data" => data = Some(block),
                _ => {}
            }
            i += 8 + n + n%2;
        }
        let (channels, rate) = fmt.context("Missing WAV format")?;
        let data = data.context("Missing WAV samples")?;
        ensure!((8000..=96000).contains(&rate) && !data.is_empty() && data.len().is_multiple_of(2*channels)
            && data.len() <= rate as usize*channels*20, "Use a clip up to 10 seconds at 8–96 kHz");
        let frames = data.chunks_exact(2*channels).map(|p| {
            let sample = |i:usize| i16::from_le_bytes([p[i],p[i+1]]) as f32 / 32768.0;
            [sample(0), sample(2*(channels-1))]
        }).collect();
        Ok(Clip { frames, rate })
    }
    fn play(file: &Path, gain: u32) -> Result<()> {
        let clip = decode(file)?;
        let device = cpal::default_host().default_output_device().context("No output device")?;
        let supported = device.default_output_config()?;
        let config = supported.config();
        let channels = config.channels as usize;
        let hz = config.sample_rate.0 as usize;
        ensure!(channels > 0 && hz > 0, "Invalid playback device");
        let duration = Duration::from_secs_f64(clip.frames.len() as f64 / clip.rate as f64);
        let mut pos = 0usize;
        let stream = device.build_output_stream(&config, move |out: &mut [f32], _| {
            for frame in out.chunks_exact_mut(channels) {
                let idx = pos * clip.rate as usize / hz;
                pos += 1;
                frame.fill(0.0);
                if let Some([l,r]) = clip.frames.get(idx) {
                    let scale = gain as f32 / 100.0;
                    frame[0] = if channels == 1 { (l+r)*0.5*scale } else { l*scale };
                    if channels > 1 { frame[1] = r*scale; }
                }
            }
        }, |e| tracing::warn!(%e, "Event audio stream"), None)?;
        stream.play()?;
        std::thread::sleep(duration + Duration::from_millis(150));
        Ok(())
    }

    #[test]
    fn wav_chunks_and_limits() {
        let mut bytes = b"RIFF....WAVEfmt ".to_vec();
        bytes.extend(16u32.to_le_bytes());
        for v in [1u16,2,44100,0,0,0,4,16] { bytes.extend(v.to_le_bytes()); }
        bytes.extend(b"JUNK"); bytes.extend(2u32.to_le_bytes()); bytes.extend([0,0]);
        bytes.extend(b"data"); bytes.extend(4u32.to_le_bytes()); bytes.extend([0,64,0,192]);
        assert_eq!(parse(&bytes).unwrap().frames, [[0.5,-0.5]]);
        bytes.pop();
        assert!(parse(&bytes).is_err());
        assert!(parse(&[0;12]).is_err());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn voice_and_sound_mapping() {
        let mut s = Settings { tts_engine: crate::tts::EngineKind::Piper, ..Default::default() };
        let mut ids = std::collections::HashSet::new();
        for &(id, _) in VOICES {
            assert!(ids.insert(id));
            let phrase = LANGUAGES.iter().find(|r| r.0 == locale(id)).unwrap().3;
            s.tts_voice = id.into();
            assert_eq!(preview(&s), phrase);
            assert!(!phrase.is_empty());
        }
        assert_eq!(event_key(&Event::Docked(Default::default())), Some("Docked"));
        assert_eq!(event_key(&Event::StartJump(Default::default())), None);
        assert!(!s.flight_sounds.enabled);
    }
}
