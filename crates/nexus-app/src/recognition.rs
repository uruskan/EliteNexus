//! Settings and lifecycle for the optional local speech recognizer.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct VoiceCommand {
    pub enabled: bool,
    #[serde(deserialize_with = "input_variants")]
    pub phrases: Vec<String>,
    pub description: String,
    pub hotkeys: String,
    #[serde(alias = "reply", deserialize_with = "output_variants")]
    pub replies: Vec<String>,
    pub game_binding: Option<String>,
}

impl Default for VoiceCommand {
    fn default() -> Self {
        Self {
            enabled: true,
            phrases: Vec::new(),
            description: String::new(),
            hotkeys: String::new(),
            replies: Vec::new(),
            game_binding: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct RecognitionSettings {
    pub enabled: bool,
    pub microphone: String,
    pub compact_presets: bool,
    pub vosk_min_confidence: u8,
    pub commands: Vec<VoiceCommand>,
    pub presets_seeded: bool,
}

impl Default for RecognitionSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            microphone: String::new(),
            compact_presets: false,
            vosk_min_confidence: 80,
            presets_seeded: false,
            commands: vec![VoiceCommand {
                phrases: vec!["voice check".into()],
                description: "Voice check".into(),
                replies: vec!["Voice online.".into()],
                ..Default::default()
            }],
        }
    }
}

#[cfg(voice_commands)]
#[cfg(windows)]
mod hotkeys;
#[cfg(voice_commands)]
#[cfg(target_os = "linux")]
#[path = "recognition/linux_hotkeys.rs"]
mod hotkeys;
#[cfg(voice_commands)]
mod install;
#[cfg(voice_commands)]
mod service;

#[cfg(voice_commands)]
pub use self::service::*;
#[cfg(voice_commands)]
pub use install::download_mb;

#[cfg(voice_commands)]
mod matching;

#[cfg(voice_commands)]
pub mod presets;

#[derive(Deserialize)]
#[serde(untagged)]
enum StoredVariants {
    List(Vec<String>),
    Text(String),
}

fn input_variants<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<String>, D::Error> {
    Ok(match StoredVariants::deserialize(d)? {
        StoredVariants::List(items) => items,
        StoredVariants::Text(text) => text
            .split(';')
            .map(str::trim)
            .filter(|phrase| !phrase.is_empty())
            .map(str::to_owned)
            .collect(),
    })
}

fn output_variants<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<String>, D::Error> {
    Ok(match StoredVariants::deserialize(d)? {
        StoredVariants::List(items) => items,
        StoredVariants::Text(text) if text.trim().is_empty() => Vec::new(),
        StoredVariants::Text(text) => vec![text],
    })
}

#[cfg(voice_commands)]
impl VoiceCommand {
    pub fn random_reply(&self) -> Option<&str> {
        let replies = || {
            self.replies
                .iter()
                .map(|text| text.trim())
                .filter(|text| !text.is_empty())
        };
        let count = replies().count();
        match count {
            0 => None,
            1 => replies().next(),
            _ => {
                let index = getrandom::u64().map_or(0, |value| ((u128::from(value) * count as u128) >> 64) as usize);
                replies().nth(index)
            }
        }
    }
}
#[cfg(voice_commands)]
pub use matching::SpeechMatch;
