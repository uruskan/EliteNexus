//! Render the application's English speech templates in the active Piper voice's language.
//! Columns: English, pt-PT, pt-BR, es-ES, fr-FR, de-DE, it-IT, id-ID.
//! $ captures a literal game name, # a number, @ another catalogue phrase.
//! Each % consumes one capture. Never re-translate a substituted proper name.
use std::sync::LazyLock;

const SOURCE: &str = include_str!("speech.tsv");
static ROWS: LazyLock<Vec<[&str; 8]>> = LazyLock::new(|| SOURCE.lines()
    .map(|line| line.split('\t').collect::<Vec<_>>().try_into().expect("speech catalogue width"))
    .collect());

pub(super) fn translate(voice: &str, text: &str) -> String {
    let index = crate::flight_audio::column(voice);
    if index == 0 { return text.to_owned(); }
    let input = text.trim();
    let bare = input.strip_suffix('.').unwrap_or(input);
    let lang = Language(index);
    // Custom replies are user content. Don't discard or rewrite an unrecognised sentence.
    match lang.render(bare, 0) {
        Some(mut out) => {
            if input.ends_with('.') { out.push('.'); }
            out
        }
        None => text.to_owned(),
    }
}

struct Language(usize);

impl Language {
    fn render(&self, s: &str, depth: usize) -> Option<String> {
        if depth > 7 || s.is_empty() { return None; }
        let sub = |part: &str| self.render(part, depth + 1);
        let join = |a: &str, sep: &str, b: &str| Some(format!("{}{sep}{}", sub(a)?, sub(b)?));
        if let Some(row) = ROWS.iter().find(|row| row[0] == s) {
            return Some(row[self.0].into());
        }
        // Separate optional clauses before a free-text slot can swallow them.
        if s.starts_with("Arriving at ") {
            for marker in [". This system has ", ". This is the final ", ". One jump "] {
                if let Some((first, rest)) = s.split_once(marker) {
                    return join(first, ". ", &format!("{}{rest}", &marker[2..]));
                }
            }
            if s.ends_with(" jumps remaining after this") && let Some((first, rest)) = s.rsplit_once(". ") {
                return join(first, ". ", rest);
            }
        }
        if s.starts_with("Your journals show ") && let Some((left, right)) = s.split_once(". Unless ") {
            let first = if let Some((head, amount)) = left.split_once(", ") {
                join(head, ", ", amount)?
            } else { sub(left)? };
            return Some(format!("{first}. {}", sub(&format!("Unless {right}"))?));
        }
        if let Some((first, last)) = s.rsplit_once(", ")
            && (last.ends_with(" light years away") || matches!(last, "in this system" | "one jump from here")) {
            return join(first, ", ", last);
        }
        if let Some(first) = s.strip_suffix(" and stay high") {
            return join(first, ". ", "Stay high");
        }
        if let Some((first, last)) = s.split_once(". Worth about ") {
            return join(first, ". ", &format!("Worth about {last}"));
        }
        if let Some((first, last)) = s.split_once(". Likely worth ") {
            return join(first, ". ", &format!("Likely worth {last}"));
        }
        if let Some(rest) = s.strip_prefix("Docking denied. ") {
            let reason = sub(rest).unwrap_or_else(|| rest.to_owned());
            return Some(format!("{}. {reason}", sub("Docking denied")?));
        }
        if let Some(rest) = s.strip_suffix(" command acknowledged, Commander") {
            return Some(format!("{}. {rest}", sub("Acknowledged")?));
        }
        if let Some(rest) = s.strip_prefix("Understood. ").and_then(|v| v.strip_suffix(" command")) {
            return Some(format!("{}. {rest}", sub("Understood")?));
        }
        if let Some(rest) = s.strip_prefix("Copy that, Commander. ") {
            return Some(format!("{}. {rest}", sub("Copy")?));
        }
        if s == "Recognition online, Commander" { return sub("Voice online"); }
        if let Some(tail) = s.strip_prefix("Left ").or_else(|| s.strip_prefix("Right "))
            && tail.ends_with(" degrees") {
            return sub(&s.to_ascii_lowercase());
        }
        for row in ROWS.iter() {
            if let Some(result) = self.fill(row, s, depth) { return Some(result); }
        }
        if let Some((a,b)) = s.split_once(". ") { return join(a, ". ", b); }
        if let Some((a,b)) = s.split_once(", ") { return join(a, ", ", b); }
        None
    }

    fn fill(&self, row: &[&str; 8], input: &str, depth: usize) -> Option<String> {
        let pattern = row[0];
        let slots = ['#', '$', '@'];
        let first = pattern.find(slots)?;
        let mut tail = input.strip_prefix(&pattern[..first])?;
        let mut spec = &pattern[first..];
        let mut output = row[self.0].split('%');
        let mut result = output.next()?.to_owned();
        while !spec.is_empty() {
            let kind = spec.as_bytes()[0];
            spec = &spec[1..];
            let end = spec.find(slots).unwrap_or(spec.len());
            let delimiter = &spec[..end];
            let (value, rest) = if delimiter.is_empty() { (tail, "") }
                else if end == spec.len() { (tail.strip_suffix(delimiter)?, "") }
                else { tail.split_once(delimiter)? };
            if value.is_empty() { return None; }
            match kind {
                b'#' => {
                    if !value.chars().all(|c| c.is_ascii_digit() || matches!(c, '.' | ',' | '-' | ' ' | '\u{202f}')) { return None; }
                    result.push_str(&value.replace([',', '\u{202f}'], "").replace('.', ","));
                }
                b'@' => result.push_str(&self.render(value, depth + 1)?),
                _ => result.push_str(value),
            }
            result.push_str(output.next()?);
            spec = &spec[end..];
            tail = rest;
        }
        Some(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flight_audio::VOICES;

    #[test]
    fn every_template_renders_in_all_installed_languages() {
        let mut keys = std::collections::HashSet::new();
        for row in ROWS.iter() {
            assert!(keys.insert(row[0]));
            let slots = row[0].matches(['#', '$', '@']).count();
            for voice in VOICES {
                let i = crate::flight_audio::column(voice.0);
                if i == 0 { continue; }
                let lang = Language(i);
                assert!(!row[i].is_empty());
                assert_eq!(row[i].matches('%').count(), slots, "{}", row[0]);
                let sample = row[0].replace('$', "Sol").replace('#', "32").replace('@', "Combat");
                assert!(lang.render(&sample, 0).is_some(), "{} / {}", voice.0, sample);
            }
        }
    }

    #[test]
    fn built_in_replies_are_available_for_every_voice() {
        for v in VOICES {
            for reply in ["Gear toggled.", "Scoop toggled.", "Lights toggled.", "Assist toggled.",
                "Boosting.", "Cruise requested.", "Jump requested.", "Drive requested.",
                "Voice online.", "Acknowledged.", "Understood.", "Copy."] {
                if v.0.starts_with("en_") { assert_eq!(translate(v.0, reply), reply); continue; }
                assert_ne!(translate(v.0, reply), reply, "{}: {reply}", v.0);
            }
        }
    }

    #[test]
    fn compound_calls_keep_values_and_names() {
        let examples = [
            "Arriving at Alpha Centauri. This system has a scoopable star. 12 jumps remaining after this.",
            "Arriving at Sol. One jump remaining after this.",
            "Caution. White dwarf ahead.",
            "Earth-like world, Terraformable, High value. Worth about 2.4 million credits when mapped.",
            "3 biological signals on A 4 b. Likely worth 350 thousand credits.",
            "Analysis complete. Stratum Tectonicas. 19.0 million credits",
            "4 genera mapped. Worth about 1.2 billion credits.",
            "Docking denied. too far away: ask again within 7.5 km.",
            "Docking granted. Pad 36.",
            "The community goal ends in 9 minutes, with 22 tonnes aboard. Hand in at Galileo, 12 light years away.",
            "Your journals show no payment of your community goal reward, 4.5 million credits. Unless the game has paid it, it is at Galileo, one jump from here.",
            "Gold sells for 33 thousand credits at Jameson Memorial, 10 light years away.",
            "Congratulations commander. Combat rank: Elite",
            "Samples done. Your ship: Left 5 degrees. 12.6 kilometres.",
            "It is behind the planet. Turn right 15 degrees and stay high.",
            "Hold level. Nose down in 12.",
            "It is ahead, left. 207 metres.",
            "Steeper. Aim 25 down.",
            "Keep going, 207 metres.",
            "You are carrying 2.5 million credits in bounties and bonds, more than twice your rebuy.",
        ];
        for v in VOICES {
            let i = crate::flight_audio::column(v.0);
            if i == 0 { continue; }
            for s in examples {
                let result = translate(v.0, s);
                assert_ne!(s, result, "{s} for {}", v.0);
                assert!(!result.contains("credits") && !result.contains("jumps remaining") && !result.contains("light years away"), "{result}");
                assert!(Language(i).render(s.trim_end_matches('.'),0).is_some());
            }
        }
        for (id, _) in VOICES {
            if id.starts_with("pt_PT-") {
                assert_eq!(translate(id, "Warning. Fuel low."), "Atenção. Pouco combustível.");
            }
        }
        let pt = "pt_PT-tugao-medium";
        assert_eq!(translate(pt,"Docking granted. Pad 36."), "Acoplagem autorizada. Plataforma 36.");
        assert_eq!(translate(pt,"Warning. Fuel low."), "Atenção. Pouco combustível.");
        assert_eq!(translate(pt,"Arriving at Sol. This is the final jump."), "A chegar a Sol. Este é o último salto.");
        assert_eq!(translate(pt,"Set course to Trade."), "Rota definida para Trade.");
        assert_eq!(translate(pt,"My personal reply."), "My personal reply.");
        assert_eq!(translate("", "Warning. Fuel low."), "Warning. Fuel low.");
    }
}
