//! Texts the commander closed: a sentence that only describes a page (`widgets::results_note`), an info banner
//! (`widgets::info_banner`) or a banner about work in progress (`widgets::progress_banner`), each by a key that names
//! it, never by its words (which carry figures that change).
//!
//! Kept in settings.json (`Settings::texts`), so it survives a restart, a damaged file falls back to "everything open"
//! with the settings' own recovery, and Settings › Display can forget it all. While the window draws, a copy lives
//! in egui's context ([`install`]), so a widget needs no settings passed down; the app copies a change back
//! ([`changed`]) only in a live run, so a screenshot or `--journal-dir` run never writes what it closed.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// What a key names: an explanation follows "Hide explanations"; a banner carries news, so only its own close counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Explanation,
    Banner,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TextPrefs {
    /// Settings › Display › Hide explanations: every explanation starts closed, its info icon still there.
    pub hide_explanations: bool,
    /// Texts closed (true) or opened again (false) by hand, by key. One not listed is open, or closed for an
    /// explanation while `hide_explanations` is on.
    pub closed: BTreeMap<String, bool>,
}

impl TextPrefs {
    pub fn is_closed(&self, key: &str, kind: Kind) -> bool {
        self.closed.get(key).copied().unwrap_or(kind == Kind::Explanation && self.hide_explanations)
    }

    /// Closes or opens one text by hand; the choice outlasts "Hide explanations" going on or off.
    pub fn set_closed(&mut self, key: &str, closed: bool) {
        self.closed.insert(key.to_owned(), closed);
    }

    /// "Show closed texts again": every text back as "Hide explanations" says.
    pub fn forget_all(&mut self) {
        self.closed.clear();
    }

    /// Whether anything was closed by hand (Show closed texts again has something to do).
    pub fn any_closed(&self) -> bool {
        self.closed.values().any(|&c| c)
    }
}

/// The context's copy, and a count of its changes for [`changed`].
#[derive(Clone, Default)]
struct Mirror {
    prefs: TextPrefs,
    rev: u64,
}

fn mirror_id() -> egui::Id {
    egui::Id::new("nexus-closed-texts")
}

/// Puts the settings' closed texts in the context, at start. Without it every text is open.
pub fn install(ctx: &egui::Context, prefs: TextPrefs) {
    ctx.data_mut(|d| d.insert_temp(mirror_id(), Mirror { prefs, rev: 0 }));
}

/// Reads the closed texts.
pub fn read<R>(ctx: &egui::Context, f: impl FnOnce(&TextPrefs) -> R) -> R {
    ctx.data_mut(|d| f(&d.get_temp_mut_or_default::<Mirror>(mirror_id()).prefs))
}

/// Changes them; the app saves the change (in a live run).
pub fn update(ctx: &egui::Context, f: impl FnOnce(&mut TextPrefs)) {
    ctx.data_mut(|d| {
        let m = d.get_temp_mut_or_default::<Mirror>(mirror_id());
        f(&mut m.prefs);
        m.rev += 1;
    });
}

pub fn is_closed(ctx: &egui::Context, key: &str, kind: Kind) -> bool {
    read(ctx, |p| p.is_closed(key, kind))
}

pub fn set_closed(ctx: &egui::Context, key: &str, closed: bool) {
    update(ctx, |p| p.set_closed(key, closed));
}

/// The closed texts, if they changed since `seen` (which this moves on).
pub fn changed(ctx: &egui::Context, seen: &mut u64) -> Option<TextPrefs> {
    ctx.data_mut(|d| {
        let m = d.get_temp_mut_or_default::<Mirror>(mirror_id());
        (m.rev != *seen).then(|| {
            *seen = m.rev;
            m.prefs.clone()
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn close_reopen_hide_and_forget() {
        let mut p = TextPrefs::default();
        assert!(!p.is_closed("market.find", Kind::Explanation));
        p.set_closed("market.find", true);
        assert!(p.is_closed("market.find", Kind::Explanation));
        assert!(p.any_closed());
        // Hide explanations: every explanation closed, banners not.
        p.hide_explanations = true;
        assert!(p.is_closed("market.abnormal", Kind::Explanation));
        assert!(!p.is_closed("accounts.promise", Kind::Banner));
        // Opened by hand while hidden: stays open, also once hiding goes off and on again.
        p.set_closed("market.abnormal", false);
        assert!(!p.is_closed("market.abnormal", Kind::Explanation));
        p.hide_explanations = false;
        assert!(p.is_closed("market.find", Kind::Explanation), "a close by hand outlasts the switch");
        assert!(!p.is_closed("market.abnormal", Kind::Explanation));
        // Show closed texts again: everything as the switch says.
        p.set_closed("accounts.promise", true);
        assert!(p.is_closed("accounts.promise", Kind::Banner));
        p.forget_all();
        assert!(!p.any_closed());
        assert!(!p.is_closed("market.find", Kind::Explanation));
        assert!(!p.is_closed("accounts.promise", Kind::Banner));
        p.hide_explanations = true;
        assert!(p.is_closed("market.find", Kind::Explanation));
    }

    #[test]
    fn the_context_copy_reports_its_changes_once() {
        let ctx = egui::Context::default();
        // Nothing installed: everything open.
        assert!(!is_closed(&ctx, "x", Kind::Explanation));
        install(&ctx, TextPrefs { hide_explanations: true, ..Default::default() });
        let mut seen = 0;
        assert!(changed(&ctx, &mut seen).is_none(), "installing isn't a change to save");
        assert!(is_closed(&ctx, "x", Kind::Explanation));
        set_closed(&ctx, "x", false);
        let saved = changed(&ctx, &mut seen).expect("a change");
        assert_eq!(saved.closed.get("x"), Some(&false));
        assert!(changed(&ctx, &mut seen).is_none());
    }

    #[test]
    fn a_damaged_store_opens_everything() {
        let dir = std::env::temp_dir().join(format!("nexus-texts-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        // `closed` of the wrong type: every other setting stays, the closes fall back to none.
        std::fs::write(dir.join("settings.json"), r#"{ "welcomed": true, "tts_rate": 1.5, "texts": { "hide_explanations": true, "closed": ["market.find"] } }"#).expect("write");
        let (s, problem) = crate::settings::Settings::load(&dir);
        assert!(problem.is_some());
        assert_eq!(s.tts_rate, 1.5);
        assert!(s.texts.hide_explanations);
        assert!(s.texts.closed.is_empty());
        // Not an object at all.
        std::fs::write(dir.join("settings.json"), r#"{ "texts": 7 }"#).expect("write");
        let (s, _) = crate::settings::Settings::load(&dir);
        assert_eq!(s.texts, TextPrefs::default());
        // A key closed with a non-bool value: the same.
        std::fs::write(dir.join("settings.json"), r#"{ "texts": { "closed": { "market.find": "yes" } } }"#).expect("write");
        let (s, _) = crate::settings::Settings::load(&dir);
        assert_eq!(s.texts, TextPrefs::default());
        // Read back as written.
        let mut t = TextPrefs::default();
        t.set_closed("market.find", true);
        let json = serde_json::to_string(&t).expect("json");
        assert_eq!(serde_json::from_str::<TextPrefs>(&json).expect("read"), t);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
