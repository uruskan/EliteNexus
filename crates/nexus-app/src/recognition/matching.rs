use super::VoiceCommand;
use std::time::{Duration, Instant};

pub enum Hypothesis {
    #[cfg(test)]
    Partial(String),
    #[cfg(test)]
    Final(String),
    Vosk(VoskUpdate),
    Reset,
}

pub struct VoskUpdate {
    pub text: String,
    pub terminal: bool,
    pub words: Vec<WordScore>,
    pub verification: Vec<WordScore>,
}

#[derive(Default, serde::Deserialize)]
#[serde(default)]
pub struct WordScore {
    pub word: String,
    pub conf: f32,
    pub start: f32,
    pub end: f32,
}
impl WordScore {
    fn matches(&self, wanted: &str, threshold: f32, min_duration: f32) -> bool {
        normalize(&self.word) == wanted && self.conf >= threshold && self.end - self.start >= min_duration
    }
}

impl VoskUpdate {
    fn accepts(&self, start: usize, target: &[&str], threshold: f32, tokens: usize) -> bool {
        if self.words.len() != tokens {
            return false;
        }
        let matched = &self.words[start..start + target.len()];
        // Reject word matches based on very short events such as keyboard taps.
        if !matched
            .iter()
            .zip(target)
            .all(|(word, wanted)| word.matches(wanted, threshold, 0.029))
            || matched[matched.len() - 1].end - matched[0].start < 0.22
        {
            return false;
        }
        if target.len() > 1 {
            return true;
        }
        // For short, ambiguous commands, verify the same audio independently without the grammar.
        self.verification
            .iter()
            .any(|word| word.matches(target[0], threshold, 0.22) && (word.end - matched[0].end).abs() <= 0.24)
    }
}

pub fn normalize(text: &str) -> String {
    text.replace('’', "'")
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .map(|word| word.trim_matches('\''))
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn grammar(commands: &[VoiceCommand]) -> String {
    let mut phrases: Vec<_> = commands
        .iter()
        .filter(|command| command.enabled)
        .flat_map(|command| command.phrases.iter().map(String::as_str))
        .map(normalize)
        .filter(|phrase| !phrase.is_empty())
        .collect();
    phrases.sort_unstable();
    phrases.dedup();
    phrases.push("[unk]".into());
    serde_json::to_string(&phrases).expect("command phrase strings serialize")
}

#[derive(Default)]
pub struct SpeechMatch {
    fired: bool,
    pending: Option<(usize, Instant)>,
}

impl SpeechMatch {
    pub fn recognize(&mut self, update: Hypothesis, commands: &[VoiceCommand], confidence: u8) -> Option<usize> {
        if matches!(update, Hypothesis::Reset) {
            *self = Self::default();
            return None;
        }
        let (text, terminal, vosk) = match &update {
            #[cfg(test)]
            Hypothesis::Partial(text) => (text.as_str(), false, None),
            #[cfg(test)]
            Hypothesis::Final(text) => (text.as_str(), true, None),
            Hypothesis::Vosk(result) => (result.text.as_str(), result.terminal, Some(result)),
            Hypothesis::Reset => unreachable!(),
        };
        let threshold = f32::from(confidence.clamp(50, 99)) / 100.0;
        let candidate = (!self.fired)
            .then(|| candidate(text, terminal, commands, vosk, threshold))
            .flatten();
        if terminal {
            *self = Self::default();
            return candidate;
        }
        let Some(index) = candidate else {
            self.pending = None;
            return None;
        };
        if let Some((old, since)) = self.pending
            && old == index
        {
            if since.elapsed() >= Duration::from_millis(75) {
                self.fired = true;
                return Some(index);
            }
        } else {
            self.pending = Some((index, Instant::now()));
        }
        None
    }
}

fn candidate(
    text: &str,
    terminal: bool,
    commands: &[VoiceCommand],
    vosk: Option<&VoskUpdate>,
    threshold: f32,
) -> Option<usize> {
    let text = normalize(text);
    let words: Vec<_> = text.split_whitespace().collect();
    let phrases: Vec<_> = commands
        .iter()
        .enumerate()
        .filter(|(_, command)| command.enabled)
        .flat_map(|(index, command)| command.phrases.iter().map(move |phrase| (index, normalize(phrase))))
        .filter(|(_, phrase)| !phrase.is_empty())
        .collect();
    let mut best = None;
    let mut longest = 0;
    for (index, phrase) in &phrases {
        let target: Vec<_> = phrase.split_whitespace().collect();
        if target.len() <= longest || target.len() > words.len() {
            continue;
        }
        for (start, group) in words.windows(target.len()).enumerate() {
            if group != target || vosk.is_some_and(|v| !v.accepts(start, &target, threshold, words.len())) {
                continue;
            }
            if !terminal
                && phrases.iter().any(|(_, other)| {
                    let other: Vec<_> = other.split_whitespace().collect();
                    other.len() > target.len()
                        && other.starts_with(&target)
                        && other.len() > words.len() - start
                        && other.starts_with(&words[start..])
                })
            {
                continue;
            }
            best = Some(*index);
            longest = target.len();
            break;
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(text: &str, terminal: bool, commands: &[VoiceCommand]) -> Option<usize> {
        candidate(text, terminal, commands, None, 0.8)
    }

    #[test]
    fn continuous_respects_word_boundaries_and_longer_aliases() {
        let mut commands = vec![
            VoiceCommand {
                phrases: vec!["lights".into()],
                ..Default::default()
            },
            VoiceCommand {
                phrases: vec!["lights on".into()],
                ..Default::default()
            },
            VoiceCommand {
                phrases: vec!["voice check".into()],
                ..Default::default()
            },
        ];
        assert_eq!(plain("lights", false, &commands), None);
        assert_eq!(plain("lights on", false, &commands), Some(1));
        assert_eq!(plain("my headlights", true, &commands), None);
        assert_eq!(plain("please lights on", true, &commands), Some(1));
        assert_eq!(plain("voice check", false, &commands), Some(2));
        assert_eq!(plain("voice check", true, &commands), Some(2));
        commands[0].enabled = false;
        assert_eq!(plain("please lights on", true, &commands), Some(1));
        assert_eq!(grammar(&commands), r#"["lights on","voice check","[unk]"]"#);
    }

    #[test]
    fn vosk_requires_clear_and_independently_confirmed_single_words() {
        let commands = [VoiceCommand {
            phrases: vec!["hello".into()],
            ..Default::default()
        }];
        let word = |name: &str, conf, start, end| WordScore {
            word: name.into(),
            conf,
            start,
            end,
        };
        let mut data = VoskUpdate {
            text: "hello".into(),
            terminal: false,
            words: vec![word("hello", 0.99, 1.0, 1.15)],
            verification: vec![word("hello", 0.97, 1.0, 1.35)],
        };
        assert_eq!(candidate(&data.text, false, &commands, Some(&data), 0.8), None);
        data.words[0].end = 1.34;
        data.verification = vec![word("yellow", 0.97, 1.0, 1.35)];
        assert_eq!(candidate(&data.text, false, &commands, Some(&data), 0.8), None);
        data.verification.push(word("hello", 0.65, 1.0, 1.35));
        assert_eq!(candidate(&data.text, false, &commands, Some(&data), 0.8), None);
        data.verification[1].conf = 0.94;
        assert_eq!(candidate(&data.text, false, &commands, Some(&data), 0.8), Some(0));
    }

    #[test]
    fn early_dispatch_does_not_fire_again_on_final_text() {
        let commands = [VoiceCommand {
            phrases: vec!["voice check".into()],
            ..Default::default()
        }];
        let mut matcher = SpeechMatch::default();
        assert_eq!(
            matcher.recognize(Hypothesis::Partial("voice check".into()), &commands, 80),
            None
        );
        matcher.pending = Some((0, Instant::now() - Duration::from_millis(100)));
        assert_eq!(
            matcher.recognize(Hypothesis::Partial("voice check".into()), &commands, 80),
            Some(0)
        );
        assert_eq!(
            matcher.recognize(Hypothesis::Final("voice check".into()), &commands, 80),
            None
        );
        assert_eq!(
            matcher.recognize(Hypothesis::Final("voice check".into()), &commands, 80),
            Some(0)
        );
    }
}
