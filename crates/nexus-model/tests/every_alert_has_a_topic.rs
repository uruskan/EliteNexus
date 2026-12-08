//! Every alert the app builds says what it's about (`.about(Topic::…)`), so Settings › Voice › Speak these can switch
//! it: a new alert without a topic fails here, wherever it's built (the model, the app's own alerts, the market
//! watcher), not only those that pass `Alerts::push`. Test code (after a file's `#[cfg(test)]`) is left out.

use std::path::{Path, PathBuf};

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            rust_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

#[test]
fn every_alert_has_a_topic() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut files = Vec::new();
    for c in std::fs::read_dir(&crates).expect("crates folder").flatten() {
        rust_files(&c.path().join("src"), &mut files);
    }
    assert!(files.len() > 20, "the sources were found");
    let mut missing = Vec::new();
    let mut seen = 0;
    for f in &files {
        let text = std::fs::read_to_string(f).unwrap_or_default();
        let code = text.split("#[cfg(test)]").next().unwrap_or_default();
        let mut from = 0;
        while let Some(i) = code[from..].find("Alert::new(") {
            let at = from + i;
            let rest = &code[at + 1..];
            // The alert's expression: up to the statement's end, or the next alert built.
            let end = [rest.find(';'), rest.find("Alert::new(")].into_iter().flatten().min().unwrap_or(rest.len());
            seen += 1;
            if !rest[..end].contains(".about(") {
                let line = code[..at].lines().count();
                missing.push(format!("{}:{line}", f.display()));
            }
            from = at + 1;
        }
    }
    assert!(seen > 20, "alerts were found ({seen})");
    assert!(missing.is_empty(), "alerts without .about(Topic::…): {missing:#?}");
}
