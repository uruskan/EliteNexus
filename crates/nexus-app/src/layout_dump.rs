//! The layout of a screenshot run's last frame, as JSON beside its PNG (`<name>.layout.json`): every card and the
//! blocks between them, with their rectangles in points, so the spacing of every page can be measured instead of judged
//! by eye. Only a screenshot run switches it on (`enable`); in a normal run each call is one relaxed load.
//!
//! Nesting isn't recorded: a frame's rectangle is known only once its content is drawn, so a reader works it out from
//! the rectangles (a card inside a card lies inside it, on the same layer).

use egui::{Rect, Ui};
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};

static ON: AtomicBool = AtomicBool::new(false);

thread_local! {
    static RECS: RefCell<Vec<Rec>> = const { RefCell::new(Vec::new()) };
}

struct Rec {
    kind: &'static str,
    rect: Rect,
    inner: Option<Rect>,
    clip: Rect,
    layer: String,
}

/// Screenshot runs only.
pub fn enable() {
    ON.store(true, Ordering::Relaxed);
}

#[inline]
fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// At the start of each frame's drawing: the buffer then holds one frame.
pub fn begin_frame() {
    if on() {
        RECS.with(|r| r.borrow_mut().clear());
    }
}

/// A block of `kind` at `rect`.
#[inline]
pub fn mark(ui: &Ui, kind: &'static str, rect: Rect) {
    if on() {
        push(ui, kind, rect, None);
    }
}

/// A framed block (a card): its outer rect and the rect its content took inside the frame's margin.
#[inline]
pub fn frame(ui: &Ui, kind: &'static str, rect: Rect, inner: Rect) {
    if on() {
        push(ui, kind, rect, Some(inner));
    }
}

fn push(ui: &Ui, kind: &'static str, rect: Rect, inner: Option<Rect>) {
    if ui.is_sizing_pass() || !rect.is_finite() {
        return;
    }
    let layer = format!("{:?}", ui.layer_id().order);
    RECS.with(|r| r.borrow_mut().push(Rec { kind, rect, inner, clip: ui.clip_rect(), layer }));
}

fn rect_json(r: Rect) -> serde_json::Value {
    serde_json::json!([r.min.x, r.min.y, r.max.x, r.max.y])
}

/// Writes what the last frame recorded next to `png`, with `meta` (page, tab, window size, zoom...).
pub fn write(png: &std::path::Path, meta: serde_json::Value) {
    if !on() {
        return;
    }
    let rects: Vec<serde_json::Value> = RECS.with(|r| {
        r.borrow()
            .iter()
            .enumerate()
            .map(|(seq, r)| {
                let clip = if r.clip.is_finite() { rect_json(r.clip) } else { serde_json::Value::Null };
                serde_json::json!({ "seq": seq, "kind": r.kind, "rect": rect_json(r.rect), "inner": r.inner.map(rect_json), "clip": clip, "layer": r.layer })
            })
            .collect()
    });
    let out = serde_json::json!({ "meta": meta, "rects": rects });
    let path = png.with_extension("layout.json");
    match serde_json::to_string_pretty(&out).map_err(std::io::Error::other).and_then(|s| std::fs::write(&path, s)) {
        Ok(()) => tracing::info!(path = %path.display(), "layout saved"),
        Err(e) => tracing::error!(path = %path.display(), "layout save failed: {e}"),
    }
}
