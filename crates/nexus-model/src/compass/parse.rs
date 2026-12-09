//! The one field for anything typed, pasted or shared: decimal degrees, N/S/E/W, degrees-minutes-seconds, labelled
//! ("lat … lon …") and the line Elite Nexus shares (`Body | lat, lon | name`). It says what it understood, and refuses
//! what it can't read rather than guess.

/// A place read from a line.
#[derive(Debug, Clone, PartialEq)]
pub struct Parsed {
    /// The body, when the line names it (a shared line does).
    pub body: Option<String>,
    pub lat: f64,
    pub lon: f64,
    /// The place's name, when the line gives one.
    pub name: Option<String>,
}

/// The line Elite Nexus shares for a place: `Body | -12.4310, 44.1265 | Name`.
pub fn share_line(body: &str, lat: f64, lon: f64, name: &str) -> String {
    let mut s = format!("{} | {lat:.4}, {lon:.4}", body.trim());
    if !name.trim().is_empty() {
        s.push_str(" | ");
        s.push_str(name.trim());
    }
    s
}

/// Every line of a paste that holds something: each read, or why it couldn't be.
pub fn parse_lines(text: &str) -> Vec<Result<Parsed, String>> {
    text.lines().map(str::trim).filter(|l| !l.is_empty()).map(parse_place).collect()
}

/// One line.
pub fn parse_place(line: &str) -> Result<Parsed, String> {
    let line = line.trim();
    if line.is_empty() {
        return Err("Nothing to read".into());
    }
    if line.contains('|') {
        let parts: Vec<&str> = line.split('|').map(str::trim).collect();
        // The shared line has them second; a body's name can hold two small numbers of its own ("Syst 3 4"), so the
        // second part is tried first.
        let mut order = std::iter::once(1).chain(0..parts.len()).filter(|i| *i < parts.len());
        let at = order.find(|i| coords(parts[*i]).is_ok()).ok_or_else(|| coords(parts.get(1).copied().unwrap_or(parts[0])).err().unwrap_or_default())?;
        let (lat, lon) = coords(parts[at])?;
        let text = |v: &[&str]| Some(v.join(" | ")).filter(|s| !s.trim().is_empty());
        return Ok(Parsed { body: text(&parts[..at]), lat, lon, name: text(&parts[at + 1..]) });
    }
    let (lat, lon) = coords(line)?;
    Ok(Parsed { body: None, lat, lon, name: None })
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Tok {
    Num(f64, bool),
    Deg,
    Min,
    Sec,
    Hemi(char),
    Lat,
    Lon,
    Sep,
    Word,
}

fn tokens(s: &str) -> Vec<Tok> {
    let chars: Vec<char> = s.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let next_digit = chars.get(i + 1).is_some_and(|n| n.is_ascii_digit() || *n == '.');
        if c.is_ascii_digit() || (matches!(c, '-' | '+' | '−') && next_digit) || (c == '.' && next_digit) {
            let neg = matches!(c, '-' | '−');
            let start = if matches!(c, '-' | '+' | '−') { i + 1 } else { i };
            let mut j = start;
            while j < chars.len() && (chars[j].is_ascii_digit() || chars[j] == '.') {
                j += 1;
            }
            let text: String = chars[start..j].iter().collect();
            match text.parse::<f64>() {
                Ok(v) => out.push(Tok::Num(v, neg)),
                Err(_) => out.push(Tok::Word),
            }
            i = j;
        } else if c.is_alphabetic() {
            let mut j = i;
            while j < chars.len() && (chars[j].is_alphanumeric() || chars[j] == '-' || chars[j] == '_') {
                j += 1;
            }
            let w: String = chars[i..j].iter().collect::<String>().to_lowercase();
            out.push(match w.as_str() {
                "n" | "north" => Tok::Hemi('N'),
                "s" | "south" => Tok::Hemi('S'),
                "e" | "east" => Tok::Hemi('E'),
                "w" | "west" => Tok::Hemi('W'),
                "lat" | "latitude" => Tok::Lat,
                "lon" | "long" | "lng" | "longitude" => Tok::Lon,
                "deg" | "degrees" => Tok::Deg,
                _ => Tok::Word,
            });
            i = j;
        } else {
            match c {
                '°' | 'º' | '˚' => out.push(Tok::Deg),
                '\'' | '′' | '’' | '‘' => {
                    if chars.get(i + 1).is_some_and(|n| matches!(n, '\'' | '′' | '’')) {
                        out.push(Tok::Sec);
                        i += 1;
                    } else {
                        out.push(Tok::Min);
                    }
                }
                '"' | '″' | '”' | '“' => out.push(Tok::Sec),
                ',' | ';' | '/' | '\t' => out.push(Tok::Sep),
                _ => {}
            }
            i += 1;
        }
    }
    out
}

#[derive(Debug, Default)]
struct Value {
    parts: Vec<f64>,
    neg: bool,
    hemi: Option<char>,
    label: Option<bool>,
    /// The last mark was degrees or minutes: the next number belongs to this value.
    open: bool,
    /// A separator came after it.
    closed: bool,
}

/// Latitude and longitude from text, or why not.
pub fn coords(s: &str) -> Result<(f64, f64), String> {
    // "-12,43": one number written with a decimal comma, not latitude -12 and longitude 43.
    let bare = s.trim().trim_start_matches(['-', '+', '−']);
    if let Some((a, b)) = bare.split_once(',')
        && [a, b].iter().all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
    {
        return Err("A decimal comma isn't read: write the number with a point (-12.43), or a space after the comma between latitude and longitude".into());
    }
    let mut values: Vec<Value> = Vec::new();
    let (mut hemi, mut label): (Option<char>, Option<bool>) = (None, None);
    for t in tokens(s) {
        match t {
            Tok::Num(v, neg) => match values.last_mut() {
                Some(cur) if cur.open && !cur.closed && !neg && cur.parts.len() < 3 => {
                    cur.parts.push(v);
                    cur.open = false;
                }
                _ => values.push(Value { parts: vec![v], neg, hemi: hemi.take(), label: label.take(), ..Value::default() }),
            },
            Tok::Deg => {
                if let Some(cur) = values.last_mut().filter(|c| c.parts.len() == 1) {
                    cur.open = true;
                }
            }
            Tok::Min => {
                if let Some(cur) = values.last_mut().filter(|c| c.parts.len() == 2) {
                    cur.open = true;
                }
            }
            Tok::Sec => {
                if let Some(cur) = values.last_mut() {
                    cur.open = false;
                }
            }
            Tok::Hemi(c) => match values.last_mut() {
                Some(cur) if cur.hemi.is_none() && !cur.closed && hemi.is_none() => {
                    cur.hemi = Some(c);
                    cur.open = false;
                }
                _ => hemi = Some(c),
            },
            Tok::Lat => label = Some(true),
            Tok::Lon => label = Some(false),
            Tok::Sep => {
                if let Some(cur) = values.last_mut() {
                    cur.closed = true;
                    cur.open = false;
                }
            }
            Tok::Word => {}
        }
    }
    if values.len() < 2 {
        return Err("Two numbers are needed: a latitude and a longitude".into());
    }
    if values.len() > 2 {
        return Err("More than two numbers: write it as latitude, longitude (a body's name goes before a |)".into());
    }
    let mut degs = [0.0; 2];
    for (k, v) in values.iter().enumerate() {
        if v.parts.iter().skip(1).any(|m| *m >= 60.0) {
            return Err("Minutes and seconds go up to 59".into());
        }
        let d = v.parts[0] + v.parts.get(1).copied().unwrap_or(0.0) / 60.0 + v.parts.get(2).copied().unwrap_or(0.0) / 3600.0;
        let south = matches!(v.hemi, Some('S' | 'W'));
        if v.neg && south {
            return Err("Both a minus sign and S or W: which is meant isn't clear".into());
        }
        degs[k] = if v.neg || south { -d } else { d };
    }
    // Which is which: by label, then by hemisphere letter, else latitude first.
    let is_lat = |v: &Value| v.label.or(match v.hemi {
        Some('N' | 'S') => Some(true),
        Some('E' | 'W') => Some(false),
        _ => None,
    });
    let (a, b) = (is_lat(&values[0]), is_lat(&values[1]));
    let (lat, lon) = match (a, b) {
        (Some(true), Some(true)) => return Err("Two latitudes: one must be a longitude (E or W)".into()),
        (Some(false), Some(false)) => return Err("Two longitudes: one must be a latitude (N or S)".into()),
        (Some(false), _) | (_, Some(true)) => (degs[1], degs[0]),
        _ => (degs[0], degs[1]),
    };
    if !(-90.0..=90.0).contains(&lat) {
        return Err(format!("A latitude of {lat} is refused: it goes from -90 to 90"));
    }
    if !(-180.0..=180.0).contains(&lon) {
        return Err(format!("A longitude of {lon} is refused: it goes from -180 to 180"));
    }
    Ok((lat, lon))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ll(s: &str) -> (f64, f64) {
        let (a, b) = coords(s).unwrap_or_else(|e| panic!("{s}: {e}"));
        ((a * 10_000.0).round() / 10_000.0, (b * 10_000.0).round() / 10_000.0)
    }

    #[test]
    fn reads_every_form_the_field_lists() {
        let want = (-12.431, 44.1265);
        assert_eq!(ll("-12.4310, 44.1265"), want);
        assert_eq!(ll("-12.4310 44.1265"), want);
        assert_eq!(ll("-12.4310 / 44.1265"), want);
        assert_eq!(ll("12.4310° S 44.1265° E"), want);
        assert_eq!(ll("12.4310S, 44.1265E"), want);
        assert_eq!(ll("S 12.4310, E 44.1265"), want);
        assert_eq!(ll("lat -12.431 lon 44.1265"), want);
        assert_eq!(ll("Lat: -12.431, Long: 44.1265"), want);
        assert_eq!(ll("lon 44.1265 lat -12.431"), want, "labels decide, not the order");
        assert_eq!(ll("44.1265 E, 12.431 S"), want, "letters decide, not the order");
        // Degrees, minutes and seconds, with typewriter or typographic marks.
        assert_eq!(ll("12°25'52\" S, 44°07'35\" E"), (-12.4311, 44.1264));
        assert_eq!(ll("12°25′52″S 44°07′35″E"), (-12.4311, 44.1264));
        assert_eq!(ll("12° 25' S, 44° 7.5' E"), (-12.4167, 44.125));
        assert_eq!(ll("−12.431, 44.1265"), want, "a typographic minus");
    }

    #[test]
    fn refuses_rather_than_guesses() {
        assert!(coords("12.4").is_err());
        assert!(coords("hello").is_err());
        assert!(coords("1, 2, 3").is_err());
        assert!(coords("95, 10").unwrap_err().contains("latitude"));
        assert!(coords("10, 190").unwrap_err().contains("longitude"));
        assert!(coords("12°75' N, 4 E").unwrap_err().contains("59"));
        assert!(coords("-12 S, 44 E").is_err());
        assert!(coords("12 N, 44 S").is_err());
        // A body's name with digits in front of the numbers: it must go before a |.
        assert!(coords("Col 285 Sector -12.43, 44.12").is_err());
        // One number with a decimal comma isn't a latitude and a longitude.
        assert!(coords("-12,43").unwrap_err().contains("decimal comma"));
        assert!(coords("12,43").unwrap_err().contains("decimal comma"));
        assert_eq!(ll("12, 43"), (12.0, 43.0), "a space after the comma: two numbers");
    }

    #[test]
    fn a_shared_line_names_its_body_and_place() {
        let p = parse_place("Col 285 Sector KM-V d2-71 4 a | -12.4310, 44.1265 | Crater rim").expect("shared");
        assert_eq!(p.body.as_deref(), Some("Col 285 Sector KM-V d2-71 4 a"));
        assert_eq!(p.name.as_deref(), Some("Crater rim"));
        assert_eq!((p.lat, p.lon), (-12.431, 44.1265));
        let back = parse_place(&share_line("Col 285 Sector KM-V d2-71 4 a", p.lat, p.lon, "Crater rim")).expect("round trip");
        assert_eq!(back, p);
        let bare = parse_place("  -12.4310, 44.1265 ").expect("bare");
        assert_eq!((bare.body, bare.name), (None, None));
        assert!(parse_place("Alpha 1 | nowhere | Rim").is_err());
        let small = parse_place("Syst 3 4 | 1.5, 2.5 | Rim").expect("a body with two small numbers");
        assert_eq!((small.body.as_deref(), small.lat, small.lon), (Some("Syst 3 4"), 1.5, 2.5));
        let lines = parse_lines("A 1 | 1, 2 | One\n\nA 1 | 3, 4 | Two\nnonsense");
        assert_eq!(lines.len(), 3);
        assert!(lines[0].is_ok() && lines[1].is_ok() && lines[2].is_err());
    }
}
