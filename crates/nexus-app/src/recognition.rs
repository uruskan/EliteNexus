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
    pub hold_ms: u32,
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
            hold_ms: 55,
            replies: Vec::new(),
            game_binding: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum WaylandHotkeyBackend {
    #[default]
    Auto,
    Uinput,
    RemoteDesktopPortal,
    XWaylandXTest,
}

#[cfg(all(voice_commands, target_os = "linux"))]
impl WaylandHotkeyBackend {
    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Automatic",
            Self::Uinput => "/dev/uinput (kernel virtual keyboard)",
            Self::RemoteDesktopPortal => "XDG RemoteDesktop portal",
            Self::XWaylandXTest => "XWayland XTest (libXtst)",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::Auto => "Automatic",
            Self::Uinput => "/dev/uinput",
            Self::RemoteDesktopPortal => "XDG RemoteDesktop portal",
            Self::XWaylandXTest => "XWayland XTest",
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
    pub wayland_hotkey_backend: WaylandHotkeyBackend,
    pub portal_restore_token: Option<String>,
}

impl Default for RecognitionSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            microphone: String::new(),
            compact_presets: false,
            vosk_min_confidence: 80,
            presets_seeded: false,
            wayland_hotkey_backend: WaylandHotkeyBackend::Auto,
            portal_restore_token: None,
            commands: vec![VoiceCommand {
                phrases: vec!["voice check".into()],
                description: "Voice check".into(),
                replies: vec!["Voice online.".into()],
                ..Default::default()
            }],
        }
    }
}

#[cfg(all(voice_commands, windows))]
pub const SPECIAL_KEYS: &[&str] = &[
    "Mouse 1", "Mouse 2", "Mouse 3", "Mouse 4", "Mouse 5",
    "Num 0", "Num 1", "Num 2", "Num 3", "Num 4", "Num 5", "Num 6", "Num 7", "Num 8", "Num 9",
    "Num Decimal", "Num Add", "Num Subtract", "Num Multiply", "Num Divide", "Num Enter",
];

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timed_shortcut_preserves_legacy_taps() {
        let mut cmd: VoiceCommand = serde_json::from_str(r#"{"hotkeys":"C"}"#).unwrap();
        assert_eq!(cmd.hold_ms, 55);
        cmd.hold_ms = 1500;
        cmd.hotkeys = "Ctrl + Mouse 5".into();
        let saved = serde_json::to_string(&cmd).unwrap();
        let restored: VoiceCommand = serde_json::from_str(&saved).unwrap();
        assert_eq!((restored.hold_ms, restored.hotkeys.as_str()), (1500, "Ctrl + Mouse 5"));
    }

    #[test]
    fn recognition_settings_default_and_roundtrip_wayland_fields() {
        let legacy: RecognitionSettings = serde_json::from_str(r#"{ "enabled": true }"#).expect("legacy settings");
        assert!(legacy.enabled);
        assert_eq!(legacy.wayland_hotkey_backend, WaylandHotkeyBackend::Auto);
        assert_eq!(legacy.portal_restore_token, None);

        let updated = RecognitionSettings {
            wayland_hotkey_backend: WaylandHotkeyBackend::Uinput,
            portal_restore_token: Some("tok-123".into()),
            ..legacy
        };
        let encoded = serde_json::to_string(&updated).expect("encode");
        let decoded: RecognitionSettings = serde_json::from_str(&encoded).expect("decode");
        assert_eq!(decoded.wayland_hotkey_backend, WaylandHotkeyBackend::Uinput);
        assert_eq!(decoded.portal_restore_token.as_deref(), Some("tok-123"));
    }
}
