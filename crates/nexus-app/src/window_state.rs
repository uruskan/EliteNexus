//! The main window's size and place between runs. eframe keeps them in `ui-state.ron` under "window" and writes them at
//! every save, whatever state the window is in: on Windows a minimised window has no inside (0x0, at -32000,-32000), so
//! a copy closed while minimised saved that, and the next start made a 64x64 window in the screen's corner (eframe's
//! smallest; the minimum size below didn't hold, as egui-winit asks for the saved size again after setting it).
//!
//! Two guards, both by size, whatever the cause: a state too small to restore never replaces the window's real one
//! (`keep_good`, after eframe's own write), and one already saved is dropped before the window opens (`heal`), so
//! eframe opens it at the default size as at a first start.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;

/// The smallest window the pages are laid out for, in points.
pub const MIN_SIZE: egui::Vec2 = egui::vec2(880.0, 600.0);
/// The window's size at a first start, in points.
pub const DEFAULT_SIZE: egui::Vec2 = egui::vec2(1480.0, 920.0);
/// eframe's key for the window in its storage.
const KEY: &str = "window";
/// Rounding between physical pixels, points and the text size: a window at its minimum can read a point under it.
const SLACK: f32 = 2.0;

/// eframe's saved window (`egui_winit::WindowSettings`, whose fields are private), field for field: read to check a
/// saved state, written for the size the window had before it was minimised.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    inner_position_pixels: Option<Xy>,
    outer_position_pixels: Option<Xy>,
    fullscreen: bool,
    maximized: bool,
    inner_size_points: Option<Xy>,
}

/// egui's `Pos2` and `Vec2` as eframe writes them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Xy {
    x: f32,
    y: f32,
}

impl Saved {
    fn parse(text: &str) -> Option<Self> {
        ron::from_str(text).ok()
    }

    /// Whether the window can come back as saved: as big as the minimum lets a window be, maximised and full-screen
    /// windows included (theirs is the screen's; one minimised from maximised saved 0x0 like any other). `zoom` is the
    /// text size it was saved at: eframe divides the size by it. The minimum is set in points when the window opens, at
    /// that start's text size, and stays in screen units when the text size changes, so a window can be as small as
    /// the minimum at the smallest text size, in screen units, and no smaller.
    pub fn restorable(&self, zoom: f32) -> bool {
        let smallest = crate::pages::settings::UI_SCALES[0].0 * MIN_SIZE - egui::Vec2::splat(SLACK);
        self.inner_size_points.is_some_and(|s| s.x * zoom >= smallest.x && s.y * zoom >= smallest.y)
    }

    /// The window state eframe saved, if it can be restored (`zoom` as for `restorable`).
    pub fn from_storage(storage: &dyn eframe::Storage, zoom: f32) -> Option<Self> {
        storage.get_string(KEY).as_deref().and_then(Self::parse).filter(|s| s.restorable(zoom))
    }

    /// The window as it is now, as eframe would save it; none while minimised or before winit has said where it is
    /// (some Linux desktops never say whether it's minimised: `restorable` then keeps a minimised size out).
    pub fn from_viewport(info: &egui::ViewportInfo, zoom: f32) -> Option<Self> {
        if info.minimized == Some(true) {
            return None;
        }
        let inner = info.inner_rect?;
        let ppp = zoom * info.native_pixels_per_point?;
        let px = |p: egui::Pos2| Xy { x: p.x * ppp, y: p.y * ppp };
        Some(Self {
            inner_position_pixels: Some(px(inner.min)),
            outer_position_pixels: info.outer_rect.map(|r| px(r.min)),
            fullscreen: info.fullscreen.unwrap_or(false),
            maximized: info.maximized.unwrap_or(false),
            inner_size_points: Some(Xy { x: inner.width(), y: inner.height() }),
        })
    }
}

/// After eframe has written the window (`App::save` runs after that and before the file is written): a state too small
/// to restore is replaced by `last` (the window before it was minimised), or by nothing, which opens the next start at
/// the default size. Storage without a window (persistence off) is left alone.
pub fn keep_good(storage: &mut dyn eframe::Storage, zoom: f32, last: Option<&Saved>) {
    let Some(text) = storage.get_string(KEY) else { return };
    if let Some(good) = checked(&text, zoom, last) {
        storage.set_string(KEY, good);
    }
}

/// The text to put in place of `text`, if it can't be restored.
fn checked(text: &str, zoom: f32, last: Option<&Saved>) -> Option<String> {
    if Saved::parse(text).is_some_and(|s| s.restorable(zoom)) {
        return None;
    }
    Some(last.and_then(|s| ron::to_string(s).ok()).unwrap_or_default())
}

/// Before the window opens: drops a saved window too small to restore from `ui-state.ron` (a copy of 0.9.0-beta.1 closed
/// while minimised saved one), so eframe opens it at the default size, on screen. `zoom` is the saved text size. Says
/// whether it dropped one.
pub fn heal(path: &Path, zoom: f32) -> bool {
    let Some(healed) = std::fs::read_to_string(path).ok().and_then(|t| healed(&t, zoom)) else { return false };
    let tmp = path.with_extension("ron.tmp");
    std::fs::write(&tmp, healed).and_then(|()| std::fs::rename(&tmp, path)).is_ok()
}

/// `ui-state.ron`'s text without its window, if that can't be restored; none if it can, or the file can't be read.
fn healed(text: &str, zoom: f32) -> Option<String> {
    let mut map: HashMap<String, String> = ron::from_str(text).ok()?;
    if Saved::parse(map.get(KEY)?).is_some_and(|s| s.restorable(zoom)) {
        return None;
    }
    map.remove(KEY);
    ron::ser::to_string_pretty(&map, ron::ser::PrettyConfig::default()).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The entry from the maintainer's `ui-state.ron`, written by 0.9.0-beta.1 after a start at 64x64.
    const BROKEN: &str = "(inner_position_pixels:Some((x:8.0,y:31.0)),outer_position_pixels:Some((x:0.0,y:0.0)),fullscreen:false,maximized:false,inner_size_points:Some((x:64.0,y:64.0)))";
    /// What a close while minimised saves on Windows (read from a real run).
    const MINIMISED: &str = "(inner_position_pixels:Some((x:-32000.0,y:-32000.0)),outer_position_pixels:Some((x:-32000.0,y:-32000.0)),fullscreen:false,maximized:false,inner_size_points:Some((x:0.0,y:0.0)))";
    const NORMAL: &str = "(inner_position_pixels:Some((x:320.0,y:343.0)),outer_position_pixels:Some((x:312.0,y:312.0)),fullscreen:false,maximized:false,inner_size_points:Some((x:1480.0,y:920.0)))";
    const MAXIMISED: &str = "(inner_position_pixels:Some((x:0.0,y:0.0)),outer_position_pixels:Some((x:-8.0,y:-8.0)),fullscreen:false,maximized:true,inner_size_points:Some((x:2560.0,y:1369.0)))";

    #[test]
    fn reads_eframes_fields() {
        let s = Saved::parse(BROKEN).expect("parses");
        assert_eq!(s.inner_size_points, Some(Xy { x: 64.0, y: 64.0 }));
        assert_eq!(s.outer_position_pixels, Some(Xy { x: 0.0, y: 0.0 }));
        assert!(Saved::parse(MAXIMISED).is_some_and(|s| s.maximized));
        // Written back in the same form, so eframe reads it.
        assert_eq!(Saved::parse(&ron::to_string(&s).expect("writes")), Some(s));
    }

    #[test]
    fn too_small_is_rejected() {
        assert!(!Saved::parse(BROKEN).expect("parses").restorable(1.0));
        assert!(!Saved::parse(MINIMISED).expect("parses").restorable(1.0));
        assert!(!Saved::default().restorable(1.0), "no size");
    }

    #[test]
    fn normal_and_maximised_are_kept() {
        assert!(Saved::parse(NORMAL).expect("parses").restorable(1.0));
        assert!(Saved::parse(MAXIMISED).expect("parses").restorable(1.0));
        assert_eq!(checked(NORMAL, 1.0, None), None);
        assert_eq!(checked(MAXIMISED, 1.0, None), None);
    }

    #[test]
    fn the_minimum_holds_at_every_text_size() {
        let size = |x: f32, y: f32| Saved { inner_size_points: Some(Xy { x, y }), ..Default::default() };
        // Text size changed to 125 % after the window opened at 100 %: a window at its minimum is 704x480 points.
        assert!(size(880.0 / 1.25, 600.0 / 1.25 - 0.4).restorable(1.25));
        // Opened at 90 %: the minimum is 880x600 points, 792x540 on screen.
        assert!(size(880.0, 600.0).restorable(0.9));
        // Changed to 90 % after opening at 100 %: 880x600 on screen, 978x667 points.
        assert!(size(978.0, 667.0).restorable(0.9));
        // Smaller than any text size allows.
        assert!(!size(700.0, 480.0).restorable(1.0));
        assert!(!size(64.0, 64.0).restorable(1.75));
    }

    #[test]
    fn text_that_does_not_parse_is_none() {
        assert_eq!(Saved::parse("not ron"), None);
        assert_eq!(Saved::parse(""), None);
        assert_eq!(checked("", 1.0, None), Some(String::new()));
        assert_eq!(healed("not ron", 1.0), None);
    }

    #[test]
    fn a_bad_save_gets_the_window_before_it_was_minimised() {
        let last = Saved::parse(NORMAL).expect("parses");
        let put = checked(MINIMISED, 1.0, Some(&last)).expect("replaced");
        assert_eq!(Saved::parse(&put), Some(last));
        assert_eq!(checked(MINIMISED, 1.0, None), Some(String::new()), "nothing to restore: the default size");
    }

    #[test]
    fn heal_drops_only_a_broken_window() {
        let file = |w: &str| {
            let map: HashMap<String, String> = [("window".to_string(), w.to_string()), ("page".to_string(), "\"Market\"".to_string())].into();
            ron::ser::to_string_pretty(&map, ron::ser::PrettyConfig::default()).expect("writes")
        };
        let out = healed(&file(BROKEN), 1.0).expect("healed");
        let map: HashMap<String, String> = ron::from_str(&out).expect("reads");
        assert_eq!(map.get("window"), None);
        assert_eq!(map.get("page").map(String::as_str), Some("\"Market\""));
        assert_eq!(healed(&file(NORMAL), 1.0), None);
        assert_eq!(healed(&file(MAXIMISED), 1.0), None);
    }

    #[test]
    fn the_window_now_round_trips_through_egui_units() {
        let info = egui::ViewportInfo {
            minimized: Some(false),
            maximized: Some(false),
            fullscreen: Some(false),
            native_pixels_per_point: Some(1.5),
            inner_rect: Some(egui::Rect::from_min_size(egui::pos2(200.0, 100.0), egui::vec2(1000.0, 700.0))),
            outer_rect: Some(egui::Rect::from_min_size(egui::pos2(195.0, 80.0), egui::vec2(1010.0, 725.0))),
            ..Default::default()
        };
        let s = Saved::from_viewport(&info, 1.0).expect("window");
        assert_eq!(s.inner_size_points, Some(Xy { x: 1000.0, y: 700.0 }));
        assert_eq!(s.inner_position_pixels, Some(Xy { x: 300.0, y: 150.0 }));
        assert!(Saved::from_viewport(&egui::ViewportInfo { minimized: Some(true), ..info.clone() }, 1.0).is_none());
    }
}
