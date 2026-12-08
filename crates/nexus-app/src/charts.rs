//! Charts, drawn as docs/DESIGN.md › Charts says. Six forms, each with a table view and the same quiet frame:
//!
//! * [`line`]: a trend; an area for a single series (a wash under 25 % that fades downwards), lines and a [`legend`]
//!   for more. A crosshair snaps to the nearest day and lists every series.
//! * [`columns`]: amounts by day, at most 24 points wide with 4-point rounded tops and 2-point gaps; the highest is
//!   labelled and each column has its own tooltip.
//! * [`bars`]: amounts by name, ranked or in their own order, each bar followed by its amount.
//! * [`in_out`]: in against out, bars either side of a baseline; [`in_out_table`] heads it as a table.
//! * [`share_bar`] and [`share_list`]: a part of a whole as a segmented bar, never a doughnut.
//! * [`heat_map`]: an amount over a grid of days.
//!
//! One y axis per chart, a hairline grid in `CARD_HI`, the baseline in `pal::data::BASELINE`, 3 to 5 ticks at round
//! values ([`ticks`], [`log_ticks`]) and axis labels in `role::AXIS`. Only the last point or the extreme is labelled.
//! Pages hand over values and words; this module picks the colours from `pal::data`, so a status colour never stands
//! for a series. [`table_view`] is the Chart/Table switch every chart has and [`table`] the table it switches to.
//! Keyboard focus shows what hovering does: Tab to a chart, then the arrow keys (Home and End go to the ends).
//! [`kit`] shows every form with sample data, for the Kit page.
//!
//! **Painter, not egui_plot.** Every chart is drawn with egui's painter, as the sampling radar is. egui_plot's look is
//! its own: a grid at each power of ten whose labels fade out closer than 20 points, 5 % of room around the data,
//! square bars, a tooltip by the pointer that it places itself, and no gradient fill. The pages carried helpers that
//! worked around each of those (marks at round steps, a bar tooltip that fits, a date axis), and these rules would
//! have overridden nearly all of the rest: rounded column tops, gaps, a fading wash, a crosshair that snaps to a day
//! and lists every series, the last point labelled, keyboard focus. Drawn here, a chart does exactly what the rules
//! say, in less code than the workarounds took, and nexus-app no longer depends on egui_plot.

use crate::theme::{Role, corner, pal, role};
use crate::widgets;
use egui::{Align, Color32, CornerRadius, Galley, Id, Key, LayerId, Layout, Mesh, Order, Pos2, Rect, Response, RichText, Sense, Shape, Stroke, StrokeKind, Ui, UiBuilder, Vec2, WidgetInfo, WidgetType};
use std::fmt::Debug;
use std::hash::Hash;
use std::sync::Arc;

// ---------------------------------------------------------------------------------------------
// The rules

/// Lines are 2 points wide.
const LINE: f32 = 2.0;
/// Columns are at most 24 points wide, with tops rounded by 4.
const COLUMN_MAX: f32 = 24.0;
const COLUMN_ROUND: f32 = 4.0;
/// Touching marks keep 2 points apart.
const GAP: f32 = 2.0;
/// A single line's area: the series colour this strong under its highest point, fading to nothing at the bottom.
const WASH: f32 = 0.24;
/// Between the y axis's labels and the plot.
const AXIS_GAP: f32 = 8.0;
/// Under the plot, for the x axis's labels.
const X_BAND: f32 = 26.0;
/// The least room between two labels along the x axis.
const LABEL_ROOM: f32 = 24.0;
/// A row of a chart's table, and its header.
const ROW: f32 = 34.0;
const HEAD: f32 = 32.0;

/// A legend's names and a tooltip's title: 12 pt, `DIM`.
const SMALL: Role = Role { tabular_figures: false, ..role::AXIS };
/// A tooltip's value, read first: 14 pt semibold, tabular figures.
const VALUE: Role = role::BODY.semibold().tabular();
/// A tooltip's other lines.
const MORE: Role = role::BODY.tabular();
/// The value a mark carries (the last point, the highest column): 12 pt semibold `TEXT`.
const MARK_LABEL: Role = role::LABEL.semibold().tabular().with_color(pal::TEXT);
/// Figures in a chart's table and beside its bars.
const FIGURE: Role = role::SECONDARY.tabular().with_color(pal::TEXT);
/// A column's heading over a chart drawn as a table ([`in_out_table`]): 12 pt SemiBold `DIM`, as a table's.
const TH: Role = role::LABEL.semibold();

/// The colour of series `i`, in docs/DESIGN.md's order (`pal::data::SERIES`). A chart shows six at most: more are
/// folded into "Other" first.
pub fn series_color(i: usize) -> Color32 {
    pal::data::SERIES[i.min(pal::data::SERIES.len() - 1)]
}

/// A mark under the pointer or the keyboard: its colour, a step towards `TEXT`.
fn lit(c: Color32) -> Color32 {
    let mix = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * 0.22).round() as u8;
    Color32::from_rgb(mix(c.r(), pal::TEXT.r()), mix(c.g(), pal::TEXT.g()), mix(c.b(), pal::TEXT.b()))
}

fn text(ui: &Ui, s: impl Into<String>, r: Role) -> Arc<Galley> {
    ui.painter().layout_no_wrap(s.into(), r.font(), r.color)
}

/// A hairline: a whole number of physical pixels, about a point, so it stays sharp at 125 % and 150 %.
fn hairline(ui: &Ui) -> f32 {
    let ppp = ui.ctx().pixels_per_point();
    ppp.round().max(1.0) / ppp
}

/// `v` moved to where a line `width` points wide (a whole number of pixels) covers whole pixels.
fn sharp(ui: &Ui, v: f32, width: f32) -> f32 {
    let ppp = ui.ctx().pixels_per_point();
    if (width * ppp).round() as i32 % 2 == 1 { ((v * ppp).floor() + 0.5) / ppp } else { (v * ppp).round() / ppp }
}

// ---------------------------------------------------------------------------------------------
// Axes

/// The smallest of 1, 2, 2.5 and 5 times a power of ten that is at least `least` and a whole number of `unit`s (a
/// power of ten: the finest step the labels write). 2.5 times a power of ten only from 25 units up: 25 or 250 merits,
/// never 2.5.
pub fn round_step(least: f64, unit: f64) -> f64 {
    let least = least.max(unit);
    if !(least.is_finite() && least > 0.0) {
        return 1.0;
    }
    let mut power = 10f64.powf(least.log10().floor());
    loop {
        for m in [1.0, 2.0, 2.5, 5.0] {
            // A hair's leeway: 200 can come out of the logarithm as 199.99…
            if (m != 2.5 || power >= 10.0 * unit * (1.0 - 1e-9)) && m * power >= least * (1.0 - 1e-9) {
                return m * power;
            }
        }
        power *= 10.0;
    }
}

/// The ticks up a linear axis for values from `lo` to `hi`: 3 to 5 round values (see [`round_step`]; `unit` is the
/// finest step the labels tell apart), the first at or below `lo` and the last at or above `hi`, so the grid starts
/// and ends on a tick. A flat line gets a step below and above it.
pub fn ticks(lo: f64, hi: f64, unit: f64) -> Vec<f64> {
    let unit = if unit.is_finite() && unit > 0.0 { unit } else { 1.0 };
    let (lo, hi) = if lo.is_finite() && hi.is_finite() { (lo.min(hi), lo.max(hi)) } else { (0.0, 1.0) };
    let mut step = round_step((hi - lo) / 4.0, unit);
    loop {
        let a = (lo / step + 1e-9).floor() * step;
        let b = (hi / step - 1e-9).ceil() * step;
        let steps = ((b - a) / step).round().max(0.0) as usize;
        if steps <= 4 {
            return match steps {
                0 => vec![a - step, a, a + step],
                1 => vec![a, b, b + step],
                _ => (0..=steps).map(|i| a + i as f64 * step).collect(),
            };
        }
        step = round_step(step * (1.0 + 1e-6), unit);
    }
}

/// The ticks up a logarithmic axis for values from `lo` to `hi` (from 1 up): 3 to 5 round values, the first at or
/// below `lo` and the last at or above `hi`. Within a power of ten, round steps as on a linear axis (2, 3, 4 and 5 B);
/// over more, 1, 2 and 5 times powers of ten, else powers of ten, every one or every second, third and so on.
pub fn log_ticks(lo: f64, hi: f64, unit: f64) -> Vec<f64> {
    let lo = if lo.is_finite() { lo.max(1.0) } else { 1.0 };
    let hi = if hi.is_finite() { hi.max(lo) } else { lo };
    let linear = ticks(lo, hi, unit);
    if hi < lo * 10.0 && linear.first().is_some_and(|t| *t >= 1.0) {
        return linear;
    }
    let (a, b) = (lo.log10(), hi.log10());
    let mut tiered: Vec<f64> = Vec::new();
    for p in (a.floor() as i32 - 1)..=(b.ceil() as i32 + 1) {
        for m in [1.0, 2.0, 5.0] {
            tiered.push(m * 10f64.powi(p));
        }
    }
    let first = tiered.iter().rposition(|t| *t <= lo * (1.0 + 1e-9)).unwrap_or(0);
    let last = tiered.iter().position(|t| *t >= hi * (1.0 - 1e-9)).unwrap_or(tiered.len() - 1).max(first + 1);
    if last - first < 5 {
        return tiered[first..=last.min(tiered.len() - 1)].to_vec();
    }
    let first = (a + 1e-9).floor() as i32;
    let mut k = 1;
    loop {
        let steps = ((b - f64::from(first)) / f64::from(k) - 1e-9).ceil().max(1.0) as i32;
        if steps <= 4 {
            return (0..=steps).map(|i| 10f64.powi(first + i * k)).collect();
        }
        k += 1;
    }
}

/// The finest step `nexus_data::names::compact_credits` tells apart up to `v`, for [`Y::unit`]: 0.01 B among billions,
/// 0.1 M among millions, 1 k from 10 k, single credits below that.
pub fn compact_unit(v: f64) -> f64 {
    match v.abs() {
        a if a >= 1e9 => 1e7,
        a if a >= 1e6 => 1e5,
        a if a >= 1e4 => 1e3,
        _ => 1.0,
    }
}

/// A chart's y axis.
pub struct Y<'a> {
    /// Logarithmic: each step up is ten times more (values below 1 count as 1).
    pub log: bool,
    /// The finest step its labels tell apart: 1 for counts, 0.1 for hours written "2.5 h", a hundredth of a billion
    /// for a balance written "1.23 B".
    pub unit: f64,
    /// Values the axis reaches besides the data's: a band around a flat line, so the line sits in the middle.
    pub reach: Option<(f64, f64)>,
    /// A tick's label ("1.20 B", "250", "2.5 h").
    pub label: &'a dyn Fn(f64) -> String,
}

impl Y<'_> {
    /// The ticks up this axis for values from `lo` to `hi` and what it reaches besides ([`ticks`], or on a log scale
    /// [`log_ticks`]): those a chart draws.
    pub fn ticks(&self, lo: f64, hi: f64) -> Vec<f64> {
        let (mut lo, mut hi) = (lo, hi);
        if let Some((a, b)) = self.reach {
            (lo, hi) = (lo.min(a), hi.max(b));
        }
        if !(lo.is_finite() && hi.is_finite()) {
            (lo, hi) = (0.0, 1.0);
        }
        if self.log { log_ticks(lo, hi, self.unit) } else { ticks(lo, hi, self.unit) }
    }
}

/// Where a value sits up a plot: 0 at its first tick, 1 at its last.
struct Scale {
    a: f64,
    b: f64,
    log: bool,
}

impl Scale {
    fn new(ticks: &[f64], log: bool) -> Scale {
        let f = |v: f64| if log { v.max(1.0).log10() } else { v };
        let a = f(ticks.first().copied().unwrap_or(0.0));
        let b = f(ticks.last().copied().unwrap_or(1.0));
        Scale { a, b: if b > a { b } else { a + 1.0 }, log }
    }

    fn at(&self, v: f64) -> f32 {
        let v = if self.log { v.max(1.0).log10() } else { v };
        ((v - self.a) / (self.b - self.a)) as f32
    }
}

/// The plot's frame: a hairline at each tick (the baseline, at zero or else the lowest tick, a step darker) and the y
/// axis's labels to its left.
fn grid(ui: &Ui, plot: Rect, ticks: &[f64], labels: &[Arc<Galley>], scale: &Scale) {
    let hair = hairline(ui);
    let step = ticks.windows(2).map(|w| w[1] - w[0]).fold(f64::INFINITY, f64::min);
    let base = ticks.iter().position(|t| t.abs() < step * 1e-6).unwrap_or(0);
    let p = ui.painter();
    for (i, (t, g)) in ticks.iter().zip(labels).enumerate() {
        let y = sharp(ui, plot.bottom() - scale.at(*t) * plot.height(), hair);
        p.hline(plot.x_range(), y, Stroke::new(hair, if i == base { pal::data::BASELINE } else { pal::CARD_HI }));
        p.galley(Pos2::new(plot.left() - AXIS_GAP - g.size().x, y - g.size().y / 2.0), g.clone(), pal::DIM);
    }
}

/// Which of `n` places along the x axis get a label: the first, the last and evenly between them, as many as fit
/// `span` points with labels `width` wide, five at most.
fn label_picks(n: usize, span: f32, width: f32) -> Vec<usize> {
    if n <= 1 {
        return (0..n).collect();
    }
    let fit = ((span + LABEL_ROOM) / (width + LABEL_ROOM)).floor().clamp(2.0, 5.0) as usize;
    let parts = (fit - 1).min(n - 1);
    let mut v: Vec<usize> = (0..=parts).map(|j| (j as f64 / parts as f64 * (n - 1) as f64).round() as usize).collect();
    v.dedup();
    v
}

/// The x axis's labels under `n` places: `label(i)` under place `i` at `x(i)`, for as many places as fit `span`, each
/// centred on its place and kept inside `bounds` and apart from the one before. The first and the last label are taken
/// to be as wide as any (dates are).
fn x_labels(ui: &Ui, bounds: Rect, y: f32, n: usize, span: f32, x: impl Fn(usize) -> f32, label: &dyn Fn(usize) -> String) {
    if n == 0 {
        return;
    }
    let width = text(ui, label(0), role::AXIS).size().x.max(text(ui, label(n - 1), role::AXIS).size().x);
    let mut end = f32::NEG_INFINITY;
    for i in label_picks(n, span, width) {
        let (x, g) = (x(i), text(ui, label(i), role::AXIS));
        let w = g.size().x;
        let left = (x - w / 2.0).clamp(bounds.left(), (bounds.right() - w).max(bounds.left()));
        if left < end + LABEL_ROOM / 2.0 {
            continue;
        }
        end = left + w;
        ui.painter().galley(Pos2::new(left, y), g, pal::DIM);
    }
}

// ---------------------------------------------------------------------------------------------
// Hover, focus and tooltips

/// The place a chart shows as hovered: the pointer's; with the keyboard focus on the chart, the one the arrow keys
/// moved to (Home and End go to the ends; it starts at the last); else `pinned`.
fn selection(ui: &Ui, resp: &Response, n: usize, pointer: Option<usize>, pinned: Option<usize>) -> Option<usize> {
    if n == 0 {
        return None;
    }
    let key = resp.id.with("selected");
    if resp.has_focus() {
        ui.memory_mut(|m| m.set_focus_lock_filter(resp.id, egui::EventFilter { tab: false, horizontal_arrows: true, vertical_arrows: false, escape: false }));
        let mut i = pointer.or_else(|| ui.data(|d| d.get_temp::<usize>(key))).unwrap_or(n - 1).min(n - 1);
        ui.input(|inp| {
            if inp.key_pressed(Key::ArrowLeft) {
                i = i.saturating_sub(1);
            }
            if inp.key_pressed(Key::ArrowRight) {
                i = (i + 1).min(n - 1);
            }
            if inp.key_pressed(Key::Home) {
                i = 0;
            }
            if inp.key_pressed(Key::End) {
                i = n - 1;
            }
        });
        ui.data_mut(|d| d.insert_temp(key, i));
        return Some(i);
    }
    pointer.or(pinned).filter(|i| *i < n)
}

/// Where a tooltip goes from the point it's tied to: right or left of a crosshair, or above a mark.
#[derive(Clone, Copy, PartialEq)]
enum Place {
    Right,
    Left,
    Above,
}

/// One line of a tooltip: the mark of its series, if it has one, and its words.
type TipLine = (Option<Color32>, String);

/// What a page's tooltip says: its title, then its lines.
pub type Tip = (String, Vec<String>);

/// A chart's tooltip, floating over everything on a popover's surface: `title` small and dim, then its lines, the
/// first (or with `all_strong`, every one) in semibold, each after its series' mark, drawn as the chart's legend draws
/// it. Kept on the screen, and inside `clip` when given.
#[allow(clippy::too_many_arguments, reason = "one call per chart form, each passing its own")]
fn tooltip(ui: &Ui, id: Id, at: Pos2, place: Place, title: &str, lines: &[TipLine], mark: Mark, all_strong: bool, clip: Option<Rect>) {
    let pad = Vec2::new(12.0, 9.0);
    let head = text(ui, title, SMALL);
    let rows: Vec<(Option<Color32>, Arc<Galley>)> = lines.iter().enumerate().map(|(i, (c, s))| (*c, text(ui, s.clone(), if i == 0 || all_strong { VALUE } else { MORE }))).collect();
    let room = if rows.iter().any(|r| r.0.is_some()) { 20.0 } else { 0.0 };
    let w = rows.iter().map(|r| r.1.size().x + room).fold(head.size().x, f32::max) + 2.0 * pad.x;
    let h = head.size().y + rows.iter().map(|r| r.1.size().y + 3.0).sum::<f32>() + 2.0 * pad.y;
    let screen = ui.ctx().content_rect().shrink(4.0);
    let min = match place {
        Place::Right if at.x + 12.0 + w <= screen.right() => Pos2::new(at.x + 12.0, at.y),
        Place::Right | Place::Left if at.x - 12.0 - w >= screen.left() => Pos2::new(at.x - 12.0 - w, at.y),
        Place::Right | Place::Left => Pos2::new(at.x + 12.0, at.y),
        Place::Above => Pos2::new(at.x - w / 2.0, at.y - 8.0 - h),
    };
    let min = Pos2::new(min.x.clamp(screen.left(), (screen.right() - w).max(screen.left())), min.y.clamp(screen.top(), (screen.bottom() - h).max(screen.top())));
    let r = Rect::from_min_size(min, Vec2::new(w, h));
    let mut p = ui.ctx().layer_painter(LayerId::new(Order::Tooltip, id.with("tooltip")));
    if let Some(c) = clip {
        p.set_clip_rect(c);
    }
    p.add(ui.style().visuals.popup_shadow.as_shape(r, corner::CALLOUT));
    p.rect_filled(r, corner::CALLOUT, pal::CARD_HI);
    let mut y = r.top() + pad.y;
    p.galley(Pos2::new(r.left() + pad.x, y), head.clone(), pal::DIM);
    y += head.size().y + 3.0;
    for (c, g) in rows {
        let x = r.left() + pad.x;
        if let Some(c) = c {
            paint_mark(&p, Pos2::new(x, y + g.size().y / 2.0), mark, c);
        }
        p.galley(Pos2::new(x + room, y), g.clone(), pal::TEXT);
        y += g.size().y + 3.0;
    }
}

/// What a chart says to a screen reader: what it shows, then what's hovered.
fn describe(resp: &Response, what: &str, hovered: Option<(&str, &[String])>) {
    let mut s = what.to_string();
    if let Some((title, lines)) = hovered {
        s.push_str(&format!(". {title}: {}", lines.join(", ")));
    }
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Other, true, s.clone()));
}

/// A point on a line under the crosshair: a disc in its colour with a ring of the card around it, so it stands off
/// the line.
fn dot(p: &egui::Painter, at: Pos2, r: f32, c: Color32) {
    p.circle_filled(at, r + 2.0, pal::CARD);
    p.circle_filled(at, r, c);
}

fn nearest(xs: &[f32], x: f32) -> usize {
    xs.iter().enumerate().min_by(|a, b| (a.1 - x).abs().total_cmp(&(b.1 - x).abs())).map_or(0, |(i, _)| i)
}

// ---------------------------------------------------------------------------------------------
// Lines

/// A line: its name (in the legend and the tooltip), its colour (an index into the series colours, kept when a filter
/// removes other series), its points in x order (a value that isn't a number breaks the line: there's no value there),
/// and what its last point says ("1.93 B Cr"), if anything.
pub struct Series {
    pub name: String,
    pub color: usize,
    pub points: Vec<[f64; 2]>,
    pub last: Option<String>,
}

/// A line chart: an area for a single series; for more, a line each, with a [`legend`] above.
pub struct Line<'a> {
    pub series: &'a [Series],
    /// The x axis's extent: the period shown.
    pub x: (f64, f64),
    /// Where the crosshair snaps (a day each), in x order.
    pub snaps: &'a [f64],
    /// What the x axis writes under snap `i` ("05 Nov"); asked only for the snaps it labels.
    pub label: &'a dyn Fn(usize) -> String,
    /// The tooltip at snap `i`, given each series' value there ([`value_at`]): its title, then a line for each series
    /// (`lines[k]` for series `k`, shown where it has a value). Asked only for the snap hovered.
    pub tip: &'a dyn Fn(usize, &[Option<f64>]) -> Tip,
    pub y: Y<'a>,
    /// With the dates under it.
    pub height: f32,
    /// A snap shown as hovered while the pointer and the keyboard are elsewhere (the Kit page shows the crosshair that
    /// way).
    pub pinned: Option<usize>,
}

/// The value at `x` of a line that holds each value until its next point (`points` in x order; a step is two points
/// at one x): the last point at or before `x`; none before the first, nor where the line is broken.
pub fn value_at(points: &[[f64; 2]], x: f64) -> Option<f64> {
    let i = points.partition_point(|p| p[0] <= x);
    (i > 0).then(|| points[i - 1][1]).filter(|v| v.is_finite())
}

/// `pts` with four points at most in a pixel column (the first, the highest, the lowest and the last, in order), so a
/// line of a hundred thousand points draws as fast as one of a thousand, and looks the same.
fn thin(pts: Vec<Pos2>, ppp: f32) -> Vec<Pos2> {
    if pts.len() < 4_000 {
        return pts;
    }
    let mut out = Vec::new();
    let mut i = 0;
    while i < pts.len() {
        let column = (pts[i].x * ppp).floor();
        let (mut j, mut high, mut low) = (i, i, i);
        while j + 1 < pts.len() && (pts[j + 1].x * ppp).floor() == column {
            j += 1;
            if pts[j].y < pts[high].y {
                high = j;
            }
            if pts[j].y > pts[low].y {
                low = j;
            }
        }
        let mut last = usize::MAX;
        for k in [i, high.min(low), high.max(low), j] {
            if k != last {
                out.push(pts[k]);
                last = k;
            }
        }
        i = j + 1;
    }
    out
}

/// A line chart (see [`Line`]): the last point labelled, a crosshair that snaps to the nearest day.
pub fn line(ui: &mut Ui, id: impl Hash + Debug, c: &Line) -> Response {
    let (_, rect) = ui.allocate_space(Vec2::new(ui.available_width().max(120.0), c.height));
    let resp = ui.interact(rect, Id::new(("chart", id)), Sense::hover() | Sense::FOCUSABLE);
    if !ui.is_rect_visible(rect) {
        return resp;
    }
    let single = c.series.len() == 1;
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    for q in c.series.iter().flat_map(|s| &s.points).filter(|q| q[1].is_finite()) {
        lo = lo.min(q[1]);
        hi = hi.max(q[1]);
    }
    let ticks = c.y.ticks(lo, hi);
    let scale = Scale::new(&ticks, c.y.log);
    let labels: Vec<Arc<Galley>> = ticks.iter().map(|t| text(ui, (c.y.label)(*t), role::AXIS)).collect();
    let gutter = labels.iter().map(|g| g.size().x).fold(0.0, f32::max) + AXIS_GAP;
    let ends: Vec<Option<Arc<Galley>>> = c.series.iter().map(|s| s.last.as_ref().map(|t| text(ui, t.clone(), MARK_LABEL))).collect();
    // A single line's label sits over its end; several lines' labels go to the right of the plot.
    let right = if single { 6.0 } else { ends.iter().flatten().map(|g| g.size().x + 14.0).fold(6.0, f32::max) };
    let half = labels.first().map_or(8.0, |g| g.size().y / 2.0);
    // A single line's label goes over its end, so there's room for it above a line that ends at the top.
    let headroom = match ends.first() {
        Some(Some(g)) if single => (g.size().y + 13.0).max(half),
        _ => half,
    };
    let plot = Rect::from_min_max(Pos2::new(rect.left() + gutter, rect.top() + headroom), Pos2::new(rect.right() - right, rect.bottom() - X_BAND));
    let span = (c.x.1 - c.x.0).max(1e-9);
    let px = |x: f64| plot.left() + ((x - c.x.0) / span) as f32 * plot.width();
    let py = |v: f64| plot.bottom() - scale.at(v) * plot.height();
    grid(ui, plot, &ticks, &labels, &scale);

    let n = c.snaps.len();
    let xs: Vec<f32> = c.snaps.iter().map(|x| px(*x)).collect();
    x_labels(ui, rect, plot.bottom() + 8.0, n, plot.width(), |i| xs[i], c.label);

    let p = ui.painter().with_clip_rect(plot.expand(LINE + 6.0).intersect(rect));
    let ppp = ui.ctx().pixels_per_point();
    for s in c.series {
        let colour = series_color(s.color);
        // The wash fades from just under the line's highest point, all along it.
        let top = py(s.points.iter().map(|q| q[1]).filter(|v| v.is_finite()).fold(f64::NEG_INFINITY, f64::max));
        for run in s.points.split(|q| !q[1].is_finite()) {
            let pts = thin(run.iter().map(|q| Pos2::new(px(q[0]), py(q[1]))).collect(), ppp);
            if pts.len() >= 2 {
                if single {
                    p.add(wash(&pts, top, plot.bottom(), colour));
                }
                p.add(Shape::line(pts, Stroke::new(LINE, colour)));
            }
        }
    }
    // The last points, and what they say.
    let mut tags: Vec<(f32, Arc<Galley>)> = Vec::new();
    for (s, end) in c.series.iter().zip(&ends) {
        let Some(q) = s.points.iter().rev().find(|q| q[1].is_finite()) else { continue };
        let at = Pos2::new(px(q[0]), py(q[1]));
        // Without the ring the crosshair's dots have: the line runs into its end, so a step at the last point shows
        // (a price that changed at the newest report steps at the chart's right edge).
        p.circle_filled(at, if single { 5.0 } else { 4.0 }, series_color(s.color));
        if let Some(g) = end {
            if single {
                // A pill over the end (under it when there's no room above).
                let size = g.size() + Vec2::new(14.0, 4.0);
                let top = if at.y - 9.0 - size.y >= rect.top() { at.y - 9.0 - size.y } else { at.y + 9.0 };
                let left = ((at.x + 7.0).min(rect.right()) - size.x).max(plot.left());
                let pill = Rect::from_min_size(Pos2::new(left, top), size);
                let paint = ui.painter().with_clip_rect(rect);
                paint.rect_filled(pill, corner::CHIP, pal::FIELD);
                paint.galley(pill.min + Vec2::new(7.0, 2.0), g.clone(), pal::TEXT);
            } else {
                tags.push((at.y, g.clone()));
            }
        }
    }
    // Several lines' labels in a column to the right, kept apart.
    tags.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut below = rect.top();
    for (y, g) in tags {
        let top = (y - g.size().y / 2.0).max(below).min(plot.bottom() - g.size().y / 2.0);
        ui.painter().galley(Pos2::new(plot.right() + 12.0, top), g.clone(), pal::TEXT);
        below = top + g.size().y + 2.0;
    }

    let pointer = resp.hover_pos().filter(|_| n > 0).map(|q| nearest(&xs, q.x));
    let sel = selection(ui, &resp, n, pointer, c.pinned);
    let what = c.series.iter().map(|s| s.name.as_str()).collect::<Vec<_>>().join(", ");
    if let Some(i) = sel {
        let hair = hairline(ui);
        let x = sharp(ui, xs[i], hair);
        p.vline(x, plot.y_range(), Stroke::new(hair, pal::FAINT));
        let values: Vec<Option<f64>> = c.series.iter().map(|s| value_at(&s.points, c.snaps[i])).collect();
        let (title, words) = (c.tip)(i, &values);
        let mut lines: Vec<TipLine> = Vec::new();
        for (k, ser) in c.series.iter().enumerate() {
            if let Some(v) = values[k] {
                dot(&p, Pos2::new(x, py(v)), 5.0, series_color(ser.color));
                if let Some(l) = words.get(k).filter(|l| !l.is_empty()) {
                    // A mark says which line a value is on, where there are several.
                    lines.push(((!single).then(|| series_color(ser.color)), l.clone()));
                }
            }
        }
        let place = if x > plot.left() + plot.width() * 0.6 { Place::Left } else { Place::Right };
        let clip = c.pinned.is_some().then(|| ui.clip_rect());
        tooltip(ui, resp.id, Pos2::new(x, plot.top() + 6.0), place, &title, &lines, Mark::Line, true, clip);
        let said: Vec<String> = lines.into_iter().map(|l| l.1).collect();
        describe(&resp, &what, Some((&title, &said)));
    } else {
        describe(&resp, &what, None);
    }
    resp
}

/// The area under a single line: its colour at `WASH` at `top` (just under the line's highest point), fading to
/// nothing at `bottom`. A mesh with a colour at each corner, so the fade is exact: the strength is linear in the
/// height, and a triangle blends its corners linearly.
fn wash(pts: &[Pos2], top: f32, bottom: f32, colour: Color32) -> Shape {
    let depth = (bottom - top).max(1.0);
    let at = |y: f32| colour.gamma_multiply(WASH * ((bottom - y) / depth).clamp(0.0, 1.0));
    let mut mesh = Mesh::default();
    for w in pts.windows(2) {
        let (a, b) = (w[0], w[1]);
        if b.x <= a.x {
            continue;
        }
        let i = mesh.vertices.len() as u32;
        mesh.colored_vertex(a, at(a.y));
        mesh.colored_vertex(b, at(b.y));
        mesh.colored_vertex(Pos2::new(b.x, bottom), Color32::TRANSPARENT);
        mesh.colored_vertex(Pos2::new(a.x, bottom), Color32::TRANSPARENT);
        mesh.add_triangle(i, i + 1, i + 2);
        mesh.add_triangle(i, i + 2, i + 3);
    }
    Shape::mesh(mesh)
}

// ---------------------------------------------------------------------------------------------
// Columns

/// Columns, one a slot (a day), in one series' colour, up from zero; a value below zero hangs under the baseline.
pub struct Columns<'a> {
    /// What the chart shows, for a screen reader ("Jumps by day").
    pub name: &'a str,
    /// A value a slot, in order.
    pub values: &'a [f64],
    /// What the x axis writes under slot `i` ("05 Nov"); asked only for the slots it labels.
    pub label: &'a dyn Fn(usize) -> String,
    /// What the chart writes over slot `i`'s column when it's the highest ("61").
    pub mark: &'a dyn Fn(usize) -> String,
    /// Slot `i`'s tooltip: its title, then lines, the first read first. Asked only for the slot hovered.
    pub tip: &'a dyn Fn(usize) -> Tip,
    /// A linear axis from zero: `log` is not for columns.
    pub y: Y<'a>,
    /// With the dates under it.
    pub height: f32,
    /// An index into the series colours.
    pub color: usize,
    /// A slot shown as hovered while the pointer and the keyboard are elsewhere (the Kit page).
    pub pinned: Option<usize>,
}

/// A column's width in a slot `slot` points wide: about 70 % of it, at most 24 points, keeping 2 points between
/// columns while the slot allows; in slots narrower than about 5 points the columns get thinner rather than vanish.
fn column_width(slot: f32) -> f32 {
    (slot * 0.72).min(slot - GAP).max(slot * 0.5).min(COLUMN_MAX)
}

/// A column chart (see [`Columns`]): the highest column labelled, each slot (an empty day too) with its tooltip.
pub fn columns(ui: &mut Ui, id: impl Hash + Debug, c: &Columns) -> Response {
    let (_, rect) = ui.allocate_space(Vec2::new(ui.available_width().max(120.0), c.height));
    let resp = ui.interact(rect, Id::new(("chart", id)), Sense::hover() | Sense::FOCUSABLE);
    if !ui.is_rect_visible(rect) || c.values.is_empty() {
        return resp;
    }
    let n = c.values.len();
    let (lo, hi) = c.values.iter().filter(|v| v.is_finite()).fold((0.0f64, 0.0f64), |(lo, hi), v| (lo.min(*v), hi.max(*v)));
    let ticks = Y { log: false, ..c.y }.ticks(lo, hi);
    let scale = Scale::new(&ticks, false);
    let labels: Vec<Arc<Galley>> = ticks.iter().map(|t| text(ui, (c.y.label)(*t), role::AXIS)).collect();
    let gutter = labels.iter().map(|g| g.size().x).fold(0.0, f32::max) + AXIS_GAP;
    let tag_h = text(ui, "0", MARK_LABEL).size().y;
    let plot = Rect::from_min_max(Pos2::new(rect.left() + gutter, rect.top() + tag_h + 6.0), Pos2::new(rect.right(), rect.bottom() - X_BAND));
    let slot = plot.width() / n as f32;
    let w = column_width(slot);
    let round = COLUMN_ROUND.min(w / 2.0).round() as u8;
    let py = |v: f64| plot.bottom() - scale.at(v) * plot.height();
    let zero = py(0.0);
    let centre = |i: usize| plot.left() + (i as f32 + 0.5) * slot;
    let band = |i: usize| Rect::from_x_y_ranges((plot.left() + i as f32 * slot)..=(plot.left() + (i + 1) as f32 * slot), plot.y_range());

    let pointer = resp.hover_pos().filter(|q| q.x >= plot.left() && q.x < plot.right()).map(|q| (((q.x - plot.left()) / slot) as usize).min(n - 1));
    let sel = selection(ui, &resp, n, pointer, c.pinned);
    let p = ui.painter().with_clip_rect(rect);
    if let Some(i) = sel {
        // The hovered day's slot, so an empty day answers too.
        p.rect_filled(band(i), CornerRadius::same(4), pal::CARD_HI.gamma_multiply(0.5));
        if resp.has_focus() {
            p.rect_stroke(band(i), CornerRadius::same(4), Stroke::new(2.0, pal::ACCENT), StrokeKind::Inside);
        }
    }
    grid(ui, plot, &ticks, &labels, &scale);
    // Each column's top: rounded at its end away from the baseline, at least 1.5 points from it so a small value shows.
    let ends = |v: f64| if v > 0.0 { (py(v).min(zero - 1.5), zero) } else { (zero, py(v).max(zero + 1.5)) };
    for (i, v) in c.values.iter().enumerate() {
        if *v == 0.0 || !v.is_finite() {
            continue;
        }
        let (top, bottom) = ends(*v);
        let r = if *v > 0.0 { CornerRadius { nw: round, ne: round, sw: 0, se: 0 } } else { CornerRadius { nw: 0, ne: 0, sw: round, se: round } };
        let colour = if sel == Some(i) { lit(series_color(c.color)) } else { series_color(c.color) };
        p.rect_filled(Rect::from_x_y_ranges((centre(i) - w / 2.0)..=(centre(i) + w / 2.0), top..=bottom), r, colour);
    }
    // The extreme: the highest column, or with none above zero, the lowest.
    if let Some((i, v)) = extreme(c.values) {
        let g = text(ui, (c.mark)(i), MARK_LABEL);
        let (top, bottom) = ends(v);
        let y = if v > 0.0 { top - 4.0 - g.size().y } else { bottom + 4.0 };
        let left = (centre(i) - g.size().x / 2.0).clamp(rect.left(), (rect.right() - g.size().x).max(rect.left()));
        p.galley(Pos2::new(left, y), g, pal::TEXT);
    }
    x_labels(ui, rect, plot.bottom() + 8.0, n, plot.width(), centre, c.label);

    if let Some(i) = sel {
        let v = c.values[i];
        let top = if v > 0.0 { ends(v).0 } else { zero };
        let (title, words) = (c.tip)(i);
        let lines: Vec<TipLine> = words.iter().map(|l| (None, l.clone())).collect();
        let clip = c.pinned.is_some().then(|| ui.clip_rect());
        tooltip(ui, resp.id, Pos2::new(centre(i), top.max(plot.top())), Place::Above, &title, &lines, Mark::Square, false, clip);
        describe(&resp, c.name, Some((&title, &words)));
    } else {
        describe(&resp, c.name, None);
    }
    resp
}

/// The column a chart labels: the first highest above zero, or with none above zero, the first lowest.
fn extreme(values: &[f64]) -> Option<(usize, f64)> {
    let mut best: Option<(usize, f64)> = None;
    for (i, v) in values.iter().enumerate().filter(|(_, v)| v.is_finite() && **v != 0.0) {
        best = match best {
            // A higher column above zero, or with none above zero yet, a lower one below, takes over.
            Some((_, b)) if (b > 0.0 && *v <= b) || (b < 0.0 && *v < 0.0 && *v >= b) => best,
            _ => Some((i, *v)),
        };
    }
    best
}

// ---------------------------------------------------------------------------------------------
// In and out

/// One row of in against out: its name, the amounts in and out (zero or more), and how each reads beside its bar
/// ("+1.86 B", "−120 M").
pub struct Flow {
    pub name: String,
    pub inflow: f64,
    pub outflow: f64,
    pub in_text: String,
    pub out_text: String,
}

/// In against out on one scale, so a big trade run and a small repair bill compare honestly: out to the left of a
/// baseline, in to the right, each row's figures by its bars; `names` are what in and out are called ("Money in",
/// "Money out"), in the legend and the tooltips.
pub fn in_out(ui: &mut Ui, id: impl Hash + Debug, names: (&str, &str), rows: &[Flow]) -> Response {
    legend_of(ui, &[(pal::data::IN, names.0), (pal::data::OUT, names.1)], Mark::Square);
    ui.add_space(8.0);
    let what = format!("{} and {} by category", names.0, names.1);
    flow_rows(ui, id, rows, FlowLook { row_h: 32.0, names: 0.3, head: None }, &|_| (names.0.to_string(), names.1.to_string()), &what)
}

/// [`in_out`] as a table, the way the redesign canvas draws Money in and out: a heading row over the rows (`head`: the
/// rows' column, then out's and in's: "Category", "Out", "In") in place of the legend, since the figures above it
/// carry the colour keys; names get up to 40 % of the width. `sides(i)` says what in and out are called in row `i`'s
/// tooltip ("Trade profit", "Trade at a loss"), and `what` says what the chart shows, for a screen reader.
pub fn in_out_table(ui: &mut Ui, id: impl Hash + Debug, head: [&str; 3], rows: &[Flow], sides: &dyn Fn(usize) -> (String, String), what: &str) -> Response {
    flow_rows(ui, id, rows, FlowLook { row_h: 30.0, names: 0.4, head: Some(head) }, sides, what)
}

/// How [`flow_rows`] lays out in against out: a row's height, the most of the width names take, and the heading row
/// if there is one.
struct FlowLook<'a> {
    row_h: f32,
    names: f32,
    head: Option<[&'a str; 3]>,
}

/// The rows of [`in_out`] and [`in_out_table`]: a name, out's bar to the left of the baseline, in's to the right, each
/// with its figure; the hovered row (or the keyboard's) with its tooltip.
fn flow_rows(ui: &mut Ui, id: impl Hash + Debug, rows: &[Flow], look: FlowLook, sides: &dyn Fn(usize) -> (String, String), what: &str) -> Response {
    let row_h = look.row_h;
    let width = ui.available_width().max(160.0);
    let name_w = rows.iter().map(|r| text(ui, r.name.clone(), FIGURE).size().x).fold(0.0, f32::max).min(width * look.names) + 10.0;
    let half = (width - name_w) / 2.0;
    if let Some([rows_head, out_head, in_head]) = look.head {
        // The heading row: the names' column, out's heading against the baseline, in's after it.
        let (_, top) = ui.allocate_space(Vec2::new(width, text(ui, "0", TH).size().y + 6.0));
        let mid = sharp(ui, top.left() + name_w + half, hairline(ui));
        let p = ui.painter();
        for (s, x, right) in [(rows_head, top.left(), false), (out_head, mid - 8.0, true), (in_head, mid + 8.0, false)] {
            let g = text(ui, s, TH);
            p.galley(Pos2::new(if right { x - g.size().x } else { x }, top.top()), g, pal::DIM);
        }
        ui.add_space(-ui.spacing().item_spacing.y);
    }
    let (_, rect) = ui.allocate_space(Vec2::new(width, row_h * rows.len() as f32));
    let resp = ui.interact(rect, Id::new(("chart", id)), Sense::hover() | Sense::FOCUSABLE);
    if !ui.is_rect_visible(rect) || rows.is_empty() {
        return resp;
    }
    let mid = sharp(ui, rect.left() + name_w + half, hairline(ui));
    let most = rows.iter().map(|r| r.inflow.max(r.outflow)).fold(0.0, f64::max).max(1e-9);
    // The longest bar takes 70 % of its side, or less in a narrow card, so the widest figure still fits after it.
    let widest = rows.iter().flat_map(|r| [&r.in_text, &r.out_text]).filter(|w| !w.is_empty()).map(|w| text(ui, w.clone(), role::AXIS).size().x).fold(0.0, f32::max);
    let room = (half * 0.7).min(half - 6.0 - widest).max(8.0);
    let len = |v: f64| if v > 0.0 { ((v / most) as f32 * room).max(2.0) } else { 0.0 };
    let pointer = resp.hover_pos().map(|q| (((q.y - rect.top()) / row_h) as usize).min(rows.len() - 1));
    let sel = selection(ui, &resp, rows.len(), pointer, None);
    let p = ui.painter().with_clip_rect(rect);
    for (i, r) in rows.iter().enumerate() {
        let y = rect.top() + (i as f32 + 0.5) * row_h;
        if sel == Some(i) {
            p.rect_filled(Rect::from_x_y_ranges(rect.x_range(), (y - row_h / 2.0)..=(y + row_h / 2.0)), CornerRadius::same(4), pal::CARD_HI.gamma_multiply(0.5));
        }
        let mut job = egui::text::LayoutJob::single_section(r.name.clone(), FIGURE.format());
        job.wrap = egui::text::TextWrapping::truncate_at_width(name_w - 10.0);
        let g = p.layout_job(job);
        p.galley(Pos2::new(rect.left(), y - g.size().y / 2.0), g, pal::TEXT);
        for (amount, words, colour, left) in [(r.outflow, &r.out_text, pal::data::OUT, true), (r.inflow, &r.in_text, pal::data::IN, false)] {
            let l = len(amount);
            if l > 0.0 {
                let bar = if left { Rect::from_x_y_ranges((mid - l)..=mid, (y - 7.0)..=(y + 7.0)) } else { Rect::from_x_y_ranges(mid..=(mid + l), (y - 7.0)..=(y + 7.0)) };
                let r4 = COLUMN_ROUND as u8;
                let round = if left { CornerRadius { nw: r4, sw: r4, ne: 0, se: 0 } } else { CornerRadius { nw: 0, sw: 0, ne: r4, se: r4 } };
                p.rect_filled(bar, round, if sel == Some(i) { lit(colour) } else { colour });
            }
            if !words.is_empty() {
                let g = text(ui, words.clone(), role::AXIS);
                let x = if left { mid - l - 6.0 - g.size().x } else { mid + l + 6.0 };
                p.galley(Pos2::new(x, y - g.size().y / 2.0), g, pal::DIM);
            }
        }
    }
    p.vline(mid, rect.y_range(), Stroke::new(hairline(ui), pal::data::BASELINE));
    if let Some(i) = sel {
        let r = &rows[i];
        let (in_name, out_name) = sides(i);
        let mut lines: Vec<TipLine> = Vec::new();
        if r.inflow > 0.0 {
            lines.push((Some(pal::data::IN), format!("{in_name} {}", r.in_text)));
        }
        if r.outflow > 0.0 {
            lines.push((Some(pal::data::OUT), format!("{out_name} {}", r.out_text)));
        }
        tooltip(ui, resp.id, Pos2::new(mid, rect.top() + i as f32 * row_h), Place::Above, &r.name, &lines, Mark::Square, true, None);
    }
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Other, true, what));
    resp
}

// ---------------------------------------------------------------------------------------------
// Bars

/// One bar of a [`bars`] chart: what it stands for, its amount, how the amount reads beside the bar ("1,204",
/// "41.2 M Cr"), and what its tooltip says ("1,204 delivered · 38 % of them").
pub struct Bar {
    pub name: String,
    pub value: f64,
    pub text: String,
    pub detail: String,
}

/// A row of [`bars`].
const BAR_ROW: f32 = 28.0;
/// A bar's thickness: thinner than in against out's, as the rows are.
const BAR_H: f32 = 12.0;

/// Amounts compared as bars, one a row in the order given: largest first for a ranking ("Who you carried most"), or
/// their own order when it means something (grades 1 to 5). Each row has its name, a bar from a baseline against the
/// largest amount, rounded at its end, and its amount after the bar. One series, so one colour and no legend. Hovering
/// a row, or the arrow keys with the chart focused, shows its tooltip.
pub fn bars(ui: &mut Ui, id: impl Hash + Debug, rows: &[Bar]) -> Response {
    let width = ui.available_width().max(160.0);
    let (_, rect) = ui.allocate_space(Vec2::new(width, BAR_ROW * rows.len() as f32));
    let resp = ui.interact(rect, Id::new(("chart", id)), Sense::hover() | Sense::FOCUSABLE);
    if !ui.is_rect_visible(rect) || rows.is_empty() {
        return resp;
    }
    let name_w = rows.iter().map(|r| text(ui, r.name.clone(), FIGURE).size().x).fold(0.0, f32::max).min(width * 0.4) + 12.0;
    let amounts: Vec<Arc<Galley>> = rows.iter().map(|r| text(ui, r.text.clone(), role::AXIS)).collect();
    let amount_w = amounts.iter().map(|g| g.size().x).fold(0.0, f32::max);
    let base = sharp(ui, rect.left() + name_w, hairline(ui));
    let room = (rect.right() - base - 6.0 - amount_w).max(8.0);
    let most = rows.iter().map(|r| r.value).filter(|v| v.is_finite()).fold(0.0, f64::max).max(1e-9);
    let len = |v: f64| if v > 0.0 && v.is_finite() { ((v / most) as f32 * room).max(2.0) } else { 0.0 };
    let pointer = resp.hover_pos().map(|q| (((q.y - rect.top()) / BAR_ROW) as usize).min(rows.len() - 1));
    let sel = selection(ui, &resp, rows.len(), pointer, None);
    let p = ui.painter().with_clip_rect(rect);
    let r4 = COLUMN_ROUND as u8;
    for (i, (r, amount)) in rows.iter().zip(amounts).enumerate() {
        let y = rect.top() + (i as f32 + 0.5) * BAR_ROW;
        if sel == Some(i) {
            p.rect_filled(Rect::from_x_y_ranges(rect.x_range(), (y - BAR_ROW / 2.0)..=(y + BAR_ROW / 2.0)), CornerRadius::same(4), pal::CARD_HI.gamma_multiply(0.5));
        }
        let mut job = egui::text::LayoutJob::single_section(r.name.clone(), FIGURE.format());
        job.wrap = egui::text::TextWrapping::truncate_at_width(name_w - 12.0);
        let g = p.layout_job(job);
        p.galley(Pos2::new(rect.left(), y - g.size().y / 2.0), g, pal::TEXT);
        let l = len(r.value);
        if l > 0.0 {
            let colour = if sel == Some(i) { lit(series_color(0)) } else { series_color(0) };
            p.rect_filled(Rect::from_x_y_ranges(base..=(base + l), (y - BAR_H / 2.0)..=(y + BAR_H / 2.0)), CornerRadius { nw: 0, sw: 0, ne: r4, se: r4 }, colour);
        }
        p.galley(Pos2::new(base + l + 6.0, y - amount.size().y / 2.0), amount, pal::DIM);
    }
    p.vline(base, rect.y_range(), Stroke::new(hairline(ui), pal::data::BASELINE));
    let words: Vec<String> = rows.iter().map(|r| format!("{} {}", r.name, r.text)).collect();
    if let Some(i) = sel {
        let r = &rows[i];
        let at = Pos2::new(base + len(r.value) / 2.0, rect.top() + i as f32 * BAR_ROW);
        tooltip(ui, resp.id, at, Place::Above, &r.name, &[(Some(series_color(0)), r.detail.clone())], Mark::Square, true, None);
    }
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Other, true, words.join(", ")));
    resp
}

// ---------------------------------------------------------------------------------------------
// Parts of a whole

/// One part of a whole: its name, its amount, and what its tooltip says of it ("1,234,567 Cr · 37%").
pub struct Share {
    pub name: String,
    pub value: f64,
    pub detail: String,
}

/// How wide each part of a share bar is: its share of `width` less the gaps between parts, at least `least` for any
/// part above zero (the room comes off the widest), none for the rest.
fn share_widths(values: &[f64], width: f32, gap: f32, least: f32) -> Vec<f32> {
    let values: Vec<f64> = values.iter().map(|v| if v.is_finite() { v.max(0.0) } else { 0.0 }).collect();
    let total: f64 = values.iter().sum();
    let parts = values.iter().filter(|v| **v > 0.0).count();
    if total <= 0.0 || parts == 0 {
        return vec![0.0; values.len()];
    }
    let room = (width - gap * (parts - 1) as f32).max(0.0);
    let mut w: Vec<f32> = values.iter().map(|v| if *v > 0.0 { ((v / total) as f32 * room).max(least) } else { 0.0 }).collect();
    let over = w.iter().sum::<f32>() - room;
    if over > 0.0
        && let Some(widest) = (0..w.len()).max_by(|a, b| w[*a].total_cmp(&w[*b]))
    {
        w[widest] = (w[widest] - over).max(least);
    }
    w
}

/// "37%", or "<1%" for a sliver.
pub fn share_text(value: f64, total: f64) -> String {
    let p = value * 100.0 / total.max(1e-9);
    if p > 0.0 && p < 1.0 { "<1%".into() } else { format!("{p:.0}%") }
}

/// A part of a whole as one bar, never a doughnut: each part as wide as its share, in the series colours in order, 2
/// points apart; a small share keeps a sliver, so it still shows. Thin (8 points, round ends) beside a list that gives
/// the figures ([`share_list`]); `tall` (28) with each share written in it, when it stands alone. Six parts at most:
/// fold the rest into one first. Hovering a part shows its name and figures.
pub fn share_bar(ui: &mut Ui, id: impl Hash + Debug, parts: &[Share], tall: bool) -> Response {
    let height = if tall { 28.0 } else { 8.0 };
    let (_, rect) = ui.allocate_space(Vec2::new(ui.available_width().max(40.0), height));
    let resp = ui.interact(rect, Id::new(("chart", id)), Sense::hover() | Sense::FOCUSABLE);
    if !ui.is_rect_visible(rect) {
        return resp;
    }
    let values: Vec<f64> = parts.iter().map(|s| s.value).collect();
    let total: f64 = values.iter().filter(|v| v.is_finite() && **v > 0.0).sum();
    let widths = share_widths(&values, rect.width(), GAP, if tall { 8.0 } else { 6.0 });
    let shown: Vec<usize> = (0..parts.len()).filter(|i| widths[*i] > 0.0).collect();
    let mut segs: Vec<(usize, Rect)> = Vec::new();
    let mut x = rect.left();
    for &i in &shown {
        segs.push((i, Rect::from_min_size(Pos2::new(x, rect.top()), Vec2::new(widths[i], height))));
        x += widths[i] + GAP;
    }
    let pointer = resp.hover_pos().and_then(|q| segs.iter().position(|(_, r)| q.x >= r.left() - GAP / 2.0 && q.x <= r.right() + GAP / 2.0));
    let sel = selection(ui, &resp, segs.len(), pointer, None);
    let p = ui.painter();
    let end = (height / 2.0).round() as u8;
    for (n, (i, r)) in segs.iter().enumerate() {
        let round = if tall {
            CornerRadius::same(COLUMN_ROUND as u8)
        } else {
            // A thin bar is a capsule: only its two ends are round.
            let (first, last) = (n == 0, n + 1 == segs.len());
            CornerRadius { nw: if first { end } else { 0 }, sw: if first { end } else { 0 }, ne: if last { end } else { 0 }, se: if last { end } else { 0 } }
        };
        let colour = if sel == Some(n) { lit(series_color(*i)) } else { series_color(*i) };
        p.rect_filled(*r, round, colour);
        if tall {
            let g = text(ui, share_text(parts[*i].value, total), role::LABEL.semibold().with_color(pal::WINDOW));
            if g.size().x + 16.0 <= r.width() {
                p.galley(Pos2::new(r.left() + 8.0, r.center().y - g.size().y / 2.0), g, pal::WINDOW);
            }
        }
    }
    if let Some(n) = sel {
        let (i, r) = segs[n];
        tooltip(ui, resp.id, Pos2::new(r.center().x, r.top()), Place::Above, &parts[i].name, &[(Some(series_color(i)), parts[i].detail.clone())], Mark::Square, true, None);
    }
    let words: Vec<String> = parts.iter().map(|s| format!("{} {}", s.name, share_text(s.value, total))).collect();
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Other, true, words.join(", ")));
    resp
}

/// A row of a [`share_list`]: a part's name, its amount, how its amount and share read ("1.2 M Cr", "37%"), and what
/// its tooltip says.
pub struct ShareRow {
    pub name: String,
    pub value: f64,
    pub amount: String,
    pub share: String,
    pub detail: String,
}

/// A part of a whole with its figures: a thin [`share_bar`], then a line a part, its colour, name, amount and share.
/// Six parts at most: fold the rest into one ("3 more") first.
pub fn share_list(ui: &mut Ui, id: impl Hash + Debug, rows: &[ShareRow]) {
    let parts: Vec<Share> = rows.iter().map(|r| Share { name: r.name.clone(), value: r.value, detail: r.detail.clone() }).collect();
    share_bar(ui, id, &parts, false);
    ui.add_space(6.0);
    for (i, r) in rows.iter().enumerate() {
        ui.horizontal(|ui| {
            ui.set_min_height(26.0);
            let (key, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
            ui.painter().rect_filled(Rect::from_center_size(key.center(), Vec2::splat(8.0)), CornerRadius::same(2), series_color(i));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.allocate_ui_with_layout(Vec2::new(40.0, 18.0), Layout::right_to_left(Align::Center), |ui| {
                    ui.label(role::SECONDARY.tabular().text(&r.share));
                });
                ui.label(FIGURE.semibold().text(&r.amount));
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.add(egui::Label::new(role::SECONDARY.with_color(pal::TEXT).text(&r.name)).truncate());
                });
            });
        });
    }
}

// ---------------------------------------------------------------------------------------------
// Legend

/// What a legend draws before a series' name, and a tooltip before its value: a short line for lines, a square for
/// bars and areas.
#[derive(Clone, Copy, PartialEq)]
pub enum Mark {
    Line,
    Square,
}

/// A series' mark in colour `c`, from `at` (the middle of its left end): a line 14 points long, or a square of 10 in
/// the middle of 12.
fn paint_mark(p: &egui::Painter, at: Pos2, mark: Mark, c: Color32) {
    let (shape, round) = match mark {
        Mark::Line => (Rect::from_min_size(Pos2::new(at.x, at.y - 1.0), Vec2::new(14.0, 2.0)), 1),
        Mark::Square => (Rect::from_min_size(Pos2::new(at.x + 1.0, at.y - 5.0), Vec2::splat(10.0)), 3),
    };
    p.rect_filled(shape, CornerRadius::same(round), c);
}

/// A legend, for a chart of two series or more: each series' mark in its colour (`items`: its colour index and name),
/// the names `DIM`, in a row that wraps.
pub fn legend(ui: &mut Ui, items: &[(usize, &str)], mark: Mark) {
    let items: Vec<(Color32, &str)> = items.iter().map(|(i, name)| (series_color(*i), *name)).collect();
    legend_of(ui, &items, mark);
}

/// A [`legend`] of colours from `pal::data` other than the series', such as in and out.
fn legend_of(ui: &mut Ui, items: &[(Color32, &str)], mark: Mark) {
    let mark_w = if mark == Mark::Line { 14.0 } else { 12.0 };
    ui.scope(|ui| {
        // Rows as tall as the names rather than a control's 28 points, so a legend that wraps stays one block.
        ui.spacing_mut().interact_size.y = 16.0;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(16.0, 6.0);
            for (colour, name) in items {
                // One allocation an item, mark and name together: a row that runs out of room moves the whole item
                // to the next, where a nested `horizontal` would be cut off at the card's edge.
                let g = text(ui, *name, SMALL);
                let (r, resp) = ui.allocate_exact_size(Vec2::new(mark_w + 7.0 + g.size().x, g.size().y.max(12.0)), Sense::hover());
                resp.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, *name));
                if !ui.is_rect_visible(r) {
                    continue;
                }
                paint_mark(ui.painter(), Pos2::new(r.left(), r.center().y), mark, *colour);
                ui.painter().galley(Pos2::new(r.left() + mark_w + 7.0, r.center().y - g.size().y / 2.0), g, SMALL.color);
            }
        });
    });
}

// ---------------------------------------------------------------------------------------------
// Heat map

/// A day on a [`heat_map`]: how much (0 for none, 1 to 5 from least to most: see [`heat_level`]) and its tooltip.
pub struct HeatDay {
    pub level: u8,
    pub tip: String,
}

/// How much `v` is of `most`, for a heat map: 0 for nothing, else 1 to 5 by fifths.
pub fn heat_level(v: f64, most: f64) -> u8 {
    if !(v > 0.0 && most > 0.0) {
        return 0;
    }
    ((v / most * 5.0).ceil() as u8).clamp(1, 5)
}

/// An amount over a grid of days: a column a week, Monday at the top, grey for none and brighter blue for more
/// (`pal::data::HEAT`); `months` label the weeks they start in; `note` sums it up beside the key. A day outside the
/// period is `None`.
pub fn heat_map(ui: &mut Ui, id: impl Hash + Debug, weeks: &[[Option<HeatDay>; 7]], months: &[(usize, String)], note: &str) -> Response {
    let days = ["Mon", "", "Wed", "", "Fri", "", "Sun"];
    let side = days.iter().map(|d| text(ui, *d, role::AXIS).size().x).fold(0.0, f32::max) + 8.0;
    let head = 20.0;
    let width = ui.available_width();
    let cell = ((width - side) / weeks.len().max(1) as f32 - 3.0).clamp(8.0, 14.0);
    let pitch = cell + 3.0;
    let (_, rect) = ui.allocate_space(Vec2::new(width, head + 7.0 * pitch));
    let resp = ui.interact(rect, Id::new(("chart", id)), Sense::hover() | Sense::FOCUSABLE);
    let p = ui.painter().with_clip_rect(rect);
    let origin = Pos2::new(rect.left() + side, rect.top() + head);
    for (k, d) in days.iter().enumerate() {
        if !d.is_empty() {
            let g = text(ui, *d, role::AXIS);
            p.galley(Pos2::new(rect.left(), origin.y + k as f32 * pitch + cell / 2.0 - g.size().y / 2.0), g, pal::DIM);
        }
    }
    for (w, label) in months {
        p.galley(Pos2::new(origin.x + *w as f32 * pitch, rect.top()), text(ui, label.clone(), role::AXIS), pal::DIM);
    }
    let cell_at = |w: usize, k: usize| Rect::from_min_size(origin + Vec2::new(w as f32 * pitch, k as f32 * pitch), Vec2::splat(cell));
    let mut hovered = None;
    for (w, week) in weeks.iter().enumerate() {
        for (k, day) in week.iter().enumerate() {
            let Some(day) = day else { continue };
            let r = cell_at(w, k);
            p.rect_filled(r, CornerRadius::same(3), pal::data::HEAT[usize::from(day.level.min(5))]);
            if resp.hover_pos().is_some_and(|q| r.expand(1.5).contains(q)) {
                hovered = Some((w, k));
            }
        }
    }
    if let Some((w, k)) = hovered
        && let Some(day) = &weeks[w][k]
    {
        let r = cell_at(w, k);
        p.rect_stroke(r, CornerRadius::same(3), Stroke::new(1.5, pal::TEXT), StrokeKind::Outside);
        let (title, rest) = day.tip.split_once(": ").unwrap_or((day.tip.as_str(), ""));
        tooltip(ui, resp.id, Pos2::new(r.center().x, r.top()), Place::Above, title, &[(None, rest.to_string())], Mark::Square, true, None);
    }
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Other, true, note.to_string()));
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.label(SMALL.text("Fewer"));
        for c in pal::data::HEAT {
            let (r, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
            ui.painter().rect_filled(r, CornerRadius::same(3), c);
        }
        ui.label(SMALL.text("More"));
        ui.add_space(12.0);
        ui.label(SMALL.text(note));
    });
    resp
}

// ---------------------------------------------------------------------------------------------
// Table view

/// The Chart/Table switch every chart has (docs/DESIGN.md › Charts), for its card's title row; remembered between
/// runs under `id`. True when the table shows.
pub fn table_view(ui: &mut Ui, id: impl Hash + Debug) -> bool {
    let id = Id::new(("chart-view", id));
    let mut table: bool = ui.data_mut(|d| *d.get_persisted_mut_or(id, false));
    if widgets::segmented(ui, &mut table, &[(false, "Chart"), (true, "Table")]) {
        ui.data_mut(|d| d.insert_persisted(id, table));
    }
    table
}

/// Sets the Chart/Table switch of the chart [`table_view`] remembers under `id` (as `table_view` keys it): a
/// screenshot run of a table view.
pub fn set_table_view(ctx: &egui::Context, id: impl Hash + Debug, table: bool) {
    ctx.data_mut(|d| d.insert_persisted(Id::new(("chart-view", id)), table));
}

/// A chart's table: its header and `rows` rows (`row(i)`, asked only for the rows in view) in a well as tall as the
/// chart (so the card keeps its height), scrolling past that. The first column (the day) is left-aligned and dim; the
/// others hold figures, right-aligned with tabular figures. Columns keep fixed widths.
pub fn table(ui: &mut Ui, id: impl Hash + Debug, head: &[&str], rows: usize, row: &dyn Fn(usize) -> Vec<String>, height: f32) {
    let id = Id::new(("chart-table", id));
    let width = ui.available_width().max(160.0);
    let (_, rect) = ui.allocate_space(Vec2::new(width, height));
    ui.painter().rect_filled(rect, corner::CALLOUT, pal::FIELD);
    // Room on the right for the scroll bar, which floats over the figures.
    let inner = Rect::from_min_max(rect.min + Vec2::new(14.0, 0.0), rect.max - Vec2::new(18.0, 4.0));
    let cols = head.len().max(1);
    let first = if cols == 1 { inner.width() } else { (inner.width() * 0.34).clamp(96.0_f32.min(inner.width() * 0.5), inner.width() * 0.5) };
    let rest = if cols > 1 { (inner.width() - first) / (cols - 1) as f32 } else { 0.0 };
    let column = |r: Rect, k: usize| {
        let left = if k == 0 { r.left() } else { r.left() + first + (k - 1) as f32 * rest };
        let right = if k == 0 { r.left() + first - 8.0 } else { left + rest };
        Rect::from_x_y_ranges(left..=right, r.y_range())
    };
    let cell = |ui: &mut Ui, r: Rect, k: usize, t: RichText| {
        let layout = if k == 0 { Layout::left_to_right(Align::Center) } else { Layout::right_to_left(Align::Center) };
        ui.scope_builder(UiBuilder::new().max_rect(r).layout(layout), |ui| ui.add(egui::Label::new(t).truncate()));
    };
    let hair = hairline(ui);
    let mut child = ui.new_child(UiBuilder::new().id_salt(id).max_rect(inner).layout(Layout::top_down(Align::Min)));
    let (_, top) = child.allocate_space(Vec2::new(inner.width(), HEAD));
    for (k, h) in head.iter().enumerate() {
        cell(&mut child, column(top, k), k, role::LABEL.semibold().text(*h));
    }
    egui::ScrollArea::vertical().id_salt(id.with("rows")).max_height(inner.height() - HEAD).auto_shrink([false, false]).show_rows(&mut child, ROW, rows, |ui, range| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for i in range {
            let (_, r) = ui.allocate_space(Vec2::new(inner.width(), ROW));
            ui.painter().hline(r.x_range(), sharp(ui, r.top(), hair), Stroke::new(hair, pal::CARD));
            for (k, v) in row(i).iter().enumerate().take(cols) {
                let t = if k == 0 { role::SECONDARY.tabular().text(v) } else { FIGURE.text(v) };
                cell(ui, column(r, k), k, t);
            }
        }
    });
}

// ---------------------------------------------------------------------------------------------
// Kit

/// Sample data for the Kit page: a small generator that always gives the same numbers.
struct Seed(u64);

impl Seed {
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// Every chart form with sample data, for the Kit page: the data colours, a line with its table, lines with a legend,
/// columns, in and out, parts of a whole, a heat map, bars and in and out as a table. The line and the columns show their crosshair and tooltip
/// without a pointer, so a screenshot shows them too.
pub fn kit(ui: &mut Ui) {
    use nexus_data::names::{compact_credits, group_digits};
    use nexus_journal::time::LocalDays;
    let mut seed = Seed(90_210);
    // Sample days up to 5 Nov 2026, as the redesign canvas has them.
    let end = LocalDays::default().day(nexus_journal::Timestamp(1_793_880_000));
    let date = |d: i64| LocalDays::label(d, "%d %b");
    let long = |d: i64| LocalDays::label(d, "%d %b %Y");

    let colours_note = "Series take these in order; status colours never stand in for a series. Amounts on a heat map go from grey for none to the brightest blue; in and out are two hues either side of a grey line.";
    widgets::panel(ui, "Data colours", colours_note, |_| {}, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
            for (i, name) in ["Blue", "Orange", "Teal", "Pink", "Purple", "Gold"].iter().enumerate() {
                ui.vertical(|ui| {
                    let (r, _) = ui.allocate_exact_size(Vec2::new(96.0, 40.0), Sense::hover());
                    ui.painter().rect_filled(r, corner::CONTROL, series_color(i));
                    ui.label(role::LABEL.semibold().with_color(pal::TEXT).text(format!("{} {name}", i + 1)));
                    let c = series_color(i);
                    ui.label(role::MONO.with_color(pal::DIM).text(format!("#{:02X}{:02X}{:02X}", c.r(), c.g(), c.b())));
                });
            }
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.label(SMALL.text("None"));
            for c in pal::data::HEAT {
                let (r, _) = ui.allocate_exact_size(Vec2::new(40.0, 20.0), Sense::hover());
                ui.painter().rect_filled(r, CornerRadius::same(4), c);
            }
            ui.label(SMALL.text("Most"));
            ui.add_space(24.0);
            ui.label(SMALL.text("Out"));
            let (r, _) = ui.allocate_exact_size(Vec2::new(122.0, 20.0), Sense::hover());
            let mid = r.center().x;
            ui.painter().rect_filled(Rect::from_x_y_ranges(r.left()..=(mid - 1.0), (r.center().y - 7.0)..=(r.center().y + 7.0)), CornerRadius { nw: 4, sw: 4, ne: 0, se: 0 }, pal::data::OUT);
            ui.painter().rect_filled(Rect::from_x_y_ranges((mid + 1.0)..=r.right(), (r.center().y - 7.0)..=(r.center().y + 7.0)), CornerRadius { nw: 0, sw: 0, ne: 4, se: 4 }, pal::data::IN);
            ui.painter().vline(mid, r.y_range(), Stroke::new(2.0, pal::data::BASELINE));
            ui.label(SMALL.text("In"));
        });
    });
    widgets::page_gap(ui);

    // A balance over 30 days: the end of each day, up a few hundred million on some days.
    let mut v = 26.32e9;
    let mut balance: Vec<f64> = Vec::new();
    for _ in 0..30 {
        v += if seed.next() < 0.35 { 120e6 + seed.next() * 220e6 } else { -seed.next() * 40e6 + seed.next() * 30e6 };
        balance.push(v);
    }
    let shift = 27_625_680_057.0 - v;
    for b in &mut balance {
        *b = (*b + shift).round();
    }
    let first = end - 29;
    let mut points = vec![[first as f64, balance[0]]];
    points.extend(balance.iter().enumerate().map(|(i, b)| [(first + i as i64 + 1) as f64, *b]));
    // The crosshair snaps to the end of each day.
    let days: Vec<f64> = (0..30).map(|i| (first + i + 1) as f64).collect();
    let series = [Series { name: "Balance".into(), color: 0, points, last: Some(format!("{} Cr", compact_credits(*balance.last().unwrap_or(&0.0) as i64))) }];
    let money = |v: f64| compact_credits(v.round() as i64);
    let lines3 = [
        ("Trade", [120.0, 180.0, 90.0, 260.0, 310.0, 200.0, 280.0, 350.0, 240.0, 410.0, 380.0, 460.0]),
        ("Exobiology", [20.0, 45.0, 60.0, 30.0, 80.0, 95.0, 40.0, 110.0, 70.0, 60.0, 120.0, 95.0]),
        ("Exploration", [5.0, 12.0, 8.0, 20.0, 6.0, 15.0, 25.0, 10.0, 18.0, 9.0, 14.0, 22.0]),
    ];
    let week = |i: usize| end - (11 - i as i64) * 7;
    let several: Vec<Series> = lines3.iter().enumerate().map(|(k, (name, v))| Series { name: (*name).into(), color: k, points: v.iter().enumerate().map(|(i, y)| [i as f64, *y]).collect(), last: Some(format!("{} M", v[11])) }).collect();
    let weeks: Vec<f64> = (0..12).map(f64::from).collect();
    let jumps = [12.0, 0.0, 31.0, 44.0, 18.0, 0.0, 0.0, 52.0, 61.0, 27.0, 9.0, 38.0, 0.0, 24.0];
    let jump_day = |i: usize| end - 13 + i as i64;
    let count = |v: f64| group_digits(v.round() as i64);
    widgets::cards(ui, 2, 420.0, |cs| {
        cs.add(|ui| {
            let show_table = std::cell::Cell::new(false);
            let note = "Balance at the end of each day for 30 days. The crosshair snaps to the day; the last point carries its value.";
            widgets::panel(ui, "Line, one series", note, |ui| show_table.set(table_view(ui, "kit-line")), |ui| {
                if show_table.get() {
                    // Newest first.
                    let row = |r: usize| {
                        let i = balance.len() - 1 - r;
                        let change = if i == 0 { 0.0 } else { balance[i] - balance[i - 1] };
                        vec![long(first + i as i64), group_digits(balance[i] as i64), format!("{}{}", if change > 0.0 { "+" } else { "" }, money(change))]
                    };
                    table(ui, "kit-line", &["Day", "Balance, Cr", "Change, Cr"], balance.len(), &row, 240.0);
                } else {
                    let label = |i: usize| date(first + i as i64);
                    let tip = |i: usize, v: &[Option<f64>]| (format!("{}, end of day", long(first + i as i64)), v.iter().map(|v| v.map_or(String::new(), |v| format!("{} Cr", group_digits(v as i64)))).collect());
                    let y = Y { log: false, unit: 1e7, reach: None, label: &money };
                    line(ui, "kit-line", &Line { series: &series, x: (first as f64, (end + 1) as f64), snaps: &days, label: &label, tip: &tip, y, height: 240.0, pinned: Some(21) });
                }
            });
        });
        cs.add(|ui| {
            widgets::panel(ui, "Lines, several series", "Earned a week, M Cr. The legend says which is which; the ends carry their values.", |_| {}, |ui| {
                legend(ui, &lines3.iter().enumerate().map(|(k, (n, _))| (k, *n)).collect::<Vec<_>>(), Mark::Line);
                ui.add_space(6.0);
                let label = |i: usize| date(week(i));
                let tip = |i: usize, v: &[Option<f64>]| (format!("Week to {}", long(week(i))), lines3.iter().zip(v).map(|((n, _), v)| v.map_or(String::new(), |v| format!("{n} {v} M Cr"))).collect());
                let y = Y { log: false, unit: 1.0, reach: None, label: &count };
                line(ui, "kit-lines", &Line { series: &several, x: (0.0, 11.0), snaps: &weeks, label: &label, tip: &tip, y, height: 216.0, pinned: None });
            });
        });
        cs.add(|ui| {
            widgets::panel(ui, "Columns", "Jumps a day. The highest column is labelled; each has its own tooltip.", |_| {}, |ui| {
                let label = |i: usize| date(jump_day(i));
                let mark = |i: usize| count(jumps[i]);
                let tip = |i: usize| (long(jump_day(i)), vec![if jumps[i] == 1.0 { "1 jump".to_string() } else { format!("{} jumps", jumps[i]) }]);
                let y = Y { log: false, unit: 1.0, reach: None, label: &count };
                columns(ui, "kit-columns", &Columns { name: "Jumps by day", values: &jumps, label: &label, mark: &mark, tip: &tip, y, height: 216.0, color: 0, pinned: Some(3) });
            });
        });
        cs.add(|ui| {
            widgets::panel(ui, "In and out", "Money by category on one scale, so a big trade run and a small repair bill compare honestly.", |_| {}, |ui| {
                let m = |v: f64| if v >= 1000.0 { format!("{:.2} B", v / 1000.0) } else { format!("{v} M") };
                let rows: Vec<Flow> = [("Trade", 1860.0, 120.0), ("Ships", 0.0, 301.0), ("Exobiology", 241.0, 0.0), ("Outfitting", 0.0, 227.0), ("Fleet carrier", 0.0, 172.0), ("Repairs", 0.0, 7.0)]
                    .iter()
                    .map(|(n, i, o)| Flow { name: (*n).into(), inflow: *i, outflow: *o, in_text: if *i > 0.0 { format!("+{}", m(*i)) } else { String::new() }, out_text: if *o > 0.0 { format!("\u{2212}{}", m(*o)) } else { String::new() } })
                    .collect();
                in_out(ui, "kit-in-out", ("Money in", "Money out"), &rows);
            });
        });
        cs.add(|ui| {
            widgets::panel(ui, "Parts of a whole", "A bar, not a doughnut: tall when it stands alone, thin beside a list that gives the figures.", |_| {}, |ui| {
                let tall = [("Raw", 739.0), ("Manufactured", 879.0), ("Encoded", 221.0)];
                let total: f64 = tall.iter().map(|t| t.1).sum();
                let parts: Vec<Share> = tall.iter().map(|(n, v)| Share { name: (*n).into(), value: *v, detail: format!("{} · {}", count(*v), share_text(*v, total)) }).collect();
                share_bar(ui, "kit-tall", &parts, true);
                ui.add_space(8.0);
                let names: Vec<String> = tall.iter().map(|(n, v)| format!("{n} · {}", count(*v))).collect();
                legend(ui, &names.iter().enumerate().map(|(i, n)| (i, n.as_str())).collect::<Vec<_>>(), Mark::Square);
                ui.add_space(12.0);
                let thin = [("Ships", 301.0), ("Outfitting", 227.0), ("Fleet carrier", 172.0), ("Trade, cargo not yet sold", 120.0), ("Other", 13.0)];
                let total: f64 = thin.iter().map(|t| t.1).sum();
                let rows: Vec<ShareRow> = thin
                    .iter()
                    .map(|(n, v)| ShareRow { name: (*n).into(), value: *v, amount: format!("{v} M Cr"), share: share_text(*v, total), detail: format!("{v} M Cr · {}", share_text(*v, total)) })
                    .collect();
                share_list(ui, "kit-thin", &rows);
            });
        });
        cs.add(|ui| {
            widgets::panel(ui, "Heat map", "Jumps a day over 26 weeks: grey for none, brighter blue for more.", |_| {}, |ui| {
                // Whole weeks from a Monday, the last one up to `end`.
                let monday = end - (end + 3).rem_euclid(7);
                let start = monday - 25 * 7;
                let mut weeks: Vec<[Option<HeatDay>; 7]> = Vec::new();
                let mut months: Vec<(usize, String)> = Vec::new();
                let (mut total, mut active) = (0.0, 0);
                for w in 0..26 {
                    let mut days: [Option<HeatDay>; 7] = Default::default();
                    for (k, slot) in days.iter_mut().enumerate() {
                        let d = start + (w * 7 + k) as i64;
                        if d > end {
                            continue;
                        }
                        let j = if seed.next() < 0.56 { (seed.next() * seed.next() * 80.0).round() } else { 0.0 };
                        total += j;
                        active += usize::from(j > 0.0);
                        *slot = Some(HeatDay { level: heat_level(j, 64.0), tip: format!("{}: {}", long(d), if j == 1.0 { "1 jump".into() } else { format!("{j} jumps") }) });
                    }
                    let month = LocalDays::label(start + (w * 7) as i64, "%b");
                    if months.last().is_none_or(|m| m.1 != month) {
                        months.push((w, month));
                    }
                    weeks.push(days);
                }
                heat_map(ui, "kit-heat", &weeks, &months, &format!("{} jumps on {active} days", count(total)));
            });
        });
        cs.add(|ui| {
            widgets::panel(ui, "Bars", "Engineering rolls by grade, in the grades' own order; a ranking goes largest first. One series, so one colour and no legend.", |_| {}, |ui| {
                let grades = [412.0, 318.0, 205.0, 96.0, 41.0];
                let total: f64 = grades.iter().sum();
                let rows: Vec<Bar> = grades.iter().enumerate().map(|(g, v)| Bar { name: format!("Grade {}", g + 1), value: *v, text: count(*v), detail: format!("{} rolls · {}", count(*v), share_text(*v, total)) }).collect();
                bars(ui, "kit-bars", &rows);
            });
        });
        cs.add(|ui| {
            widgets::panel(ui, "In and out, as a table", "Headed like a table, under figures that carry the colour keys (Statistics › Activity's Money in and out).", |_| {}, |ui| {
                widgets::key_figures(
                    ui,
                    &[widgets::Figure::new("+2.10 B Cr", "In").key(pal::data::IN), widgets::Figure::new("\u{2212}655 M Cr", "Out").key(pal::data::OUT), widgets::Figure::new("+1.45 B Cr", "Net").color(pal::GOOD)],
                );
                ui.add_space(16.0 - ui.spacing().item_spacing.y);
                widgets::hairline(ui);
                ui.add_space(12.0);
                let m = |v: f64| if v >= 1000.0 { format!("{:.2} B", v / 1000.0) } else { format!("{v} M") };
                let rows: Vec<Flow> = [("Trade", 1860.0, 120.0), ("Ships", 0.0, 301.0), ("Exobiology", 241.0, 0.0), ("Outfitting", 0.0, 227.0), ("Repairs", 0.0, 7.0)]
                    .iter()
                    .map(|(n, i, o)| Flow { name: (*n).into(), inflow: *i, outflow: *o, in_text: if *i > 0.0 { format!("+{}", m(*i)) } else { String::new() }, out_text: if *o > 0.0 { format!("\u{2212}{}", m(*o)) } else { String::new() } })
                    .collect();
                let sides = |i: usize| if i == 0 { ("Sold at a profit".to_string(), "Sold at a loss".to_string()) } else { ("In".to_string(), "Out".to_string()) };
                in_out_table(ui, "kit-in-out-table", ["Category", "Out", "In"], &rows, &sides, "Money in and out by category");
            });
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ticks_are_three_to_five_round_values_around_the_data() {
        // A merits chart up to 800 a day: 0, 200, 400, 600 and 800. Jumps up to 61: every 20 up to 80.
        assert_eq!(ticks(0.0, 800.0, 1.0), [0.0, 200.0, 400.0, 600.0, 800.0]);
        assert_eq!(ticks(0.0, 61.0, 1.0), [0.0, 20.0, 40.0, 60.0, 80.0]);
        // Hours, written in tenths: by half hours up to 2 h, by hours past that (six half hours are too many ticks).
        assert_eq!(ticks(0.0, 1.8, 0.1), [0.0, 0.5, 1.0, 1.5, 2.0]);
        assert_eq!(ticks(0.0, 2.2, 0.1), [0.0, 1.0, 2.0, 3.0]);
        // A day of losses goes under the baseline, with zero on a tick.
        assert!(ticks(-30e6, 120e6, 1.0).contains(&0.0));
        // Counts from one to a million: whole numbers, 3 to 5 of them, around the data.
        let mut top = 1.0;
        while top < 1e6 {
            let t = ticks(0.0, top, 1.0);
            assert!((3..=5).contains(&t.len()) && t.iter().all(|v| v.fract() == 0.0), "up to {top}: {t:?}");
            assert!(t[0] <= 0.0 && *t.last().unwrap() >= top, "up to {top}: {t:?}");
            top = (top * 1.13).ceil();
        }
        // Nothing at all still gets an axis.
        assert_eq!(ticks(0.0, 0.0, 1.0).len(), 3);
        assert_eq!(ticks(f64::NAN, 1.0, 1.0), [0.0, 1.0, 2.0]);
    }

    #[test]
    fn steps_are_round() {
        // 1, 2, 2.5 and 5 times a power of ten, whole numbers of the unit: 2.5 only from 25 units up.
        for (least, unit, step) in [(0.3, 1.0, 1.0), (1.5, 1.0, 2.0), (2.01, 1.0, 5.0), (7.0, 1.0, 10.0), (21.0, 1.0, 25.0), (216.0, 1.0, 250.0), (0.3, 0.1, 0.5), (2.2e5, 1e5, 5e5), (2.2e6, 1e5, 2.5e6)] {
            assert!((round_step(least, unit) - step).abs() < 1e-9 * step, "{least} in units of {unit}: {}", round_step(least, unit));
        }
    }

    #[test]
    fn a_log_axis_is_always_labelled() {
        // Within a power of ten: round steps, as on a linear axis. A balance between 2.1 and 4.6 billion reaches no
        // power of ten, and labelled at those only, it had none.
        assert_eq!(log_ticks(2.1e9, 4.6e9, 1e7), [2e9, 3e9, 4e9, 5e9]);
        // Over more: 1, 2 and 5 times powers of ten while they're five at most, then powers of ten, then every second.
        assert_eq!(log_ticks(1.5e6, 9e6, 1e5), [1e6, 2e6, 5e6, 1e7]);
        assert_eq!(log_ticks(1e6, 3e7, 1e5), [1e6, 1e7, 1e8]);
        assert_eq!(log_ticks(1e3, 1e9, 1e7), [1e3, 1e5, 1e7, 1e9]);
        // From 1 Cr to a trillion, flat or climbing up to ten thousandfold: 3 to 5 ticks around the data, all different.
        let mut v = 1.0;
        while v < 1e12 {
            for k in [1.0, 1.001, 2.5, 30.0, 1e4] {
                let t = log_ticks(v, v * k, 1.0);
                assert!((2..=5).contains(&t.len()) && t.windows(2).all(|w| w[0] < w[1]), "{v} x{k}: {t:?}");
                assert!(t[0] <= v * 1.000_001 && *t.last().unwrap() >= v * k * 0.999_999 && t[0] >= 1.0, "{v} x{k}: {t:?}");
            }
            v = (v * 1.07 + 1.0).round();
        }
    }

    #[test]
    fn a_value_holds_until_the_next_point() {
        let pts = [[1.0, 10.0], [2.0, 10.0], [2.0, 20.0], [3.0, 20.0]];
        assert_eq!(value_at(&pts, 0.5), None);
        assert_eq!(value_at(&pts, 1.5), Some(10.0));
        assert_eq!(value_at(&pts, 2.0), Some(20.0), "a step at x counts from x");
        assert_eq!(value_at(&pts, 9.0), Some(20.0));
        // A break in the line: no value until the next point.
        let gap = [[1.0, 10.0], [2.0, f64::NAN], [3.0, 30.0]];
        assert_eq!(value_at(&gap, 2.5), None);
        assert_eq!(value_at(&gap, 3.5), Some(30.0));
    }

    #[test]
    fn a_dense_line_keeps_its_shape() {
        // A thousand points a pixel column: four kept in each, the first, the highest, the lowest and the last.
        let pts: Vec<Pos2> = (0..10_000).map(|i| Pos2::new(i as f32 / 1_000.0, if i % 7 == 0 { 0.0 } else { 50.0 + (i % 13) as f32 })).collect();
        let thin = thin(pts.clone(), 1.0);
        assert!(thin.len() <= 40, "{}", thin.len());
        assert_eq!((thin.first(), thin.last()), (pts.first(), pts.last()));
        assert_eq!(thin.iter().map(|p| p.y).fold(f32::INFINITY, f32::min), 0.0);
        assert_eq!(thin.iter().map(|p| p.y).fold(f32::NEG_INFINITY, f32::max), 62.0);
        assert!(thin.windows(2).all(|w| w[0].x <= w[1].x));
    }

    #[test]
    fn the_extreme_is_the_highest_or_the_lowest() {
        assert_eq!(extreme(&[3.0, 9.0, 0.0, 9.0, -20.0]), Some((1, 9.0)), "the first highest above zero");
        assert_eq!(extreme(&[0.0, -3.0, -9.0, -9.0]), Some((2, -9.0)), "with none above zero, the first lowest");
        assert_eq!(extreme(&[-5.0, 2.0]), Some((1, 2.0)));
        assert_eq!(extreme(&[0.0, f64::NAN]), None);
    }

    #[test]
    fn shares_keep_a_sliver_and_fill_the_bar() {
        // 304 points less the two gaps between the three parts above zero: 300.
        let w = share_widths(&[90.0, 9.0, 1.0, 0.0], 304.0, 2.0, 6.0);
        assert_eq!(w[3], 0.0);
        assert!((w.iter().sum::<f32>() - 300.0).abs() < 1e-3, "{w:?}");
        // The 1 % part keeps a sliver; the room comes off the widest.
        assert!(w[2] >= 6.0 && w[0] > w[1] && w[1] > w[2], "{w:?}");
        assert!(share_widths(&[0.0, 0.0], 100.0, 2.0, 6.0).iter().all(|x| *x == 0.0));
        assert!(share_widths(&[f64::NAN, 1.0], 100.0, 2.0, 6.0)[1] == 100.0);
        assert_eq!(share_text(1.0, 300.0), "<1%");
        assert_eq!(share_text(111.0, 300.0), "37%");
    }

    #[test]
    fn columns_never_vanish_and_keep_their_gap() {
        for slot in [0.5f32, 1.0, 2.0, 3.0, 5.0, 8.0, 20.0, 40.0, 200.0] {
            let w = column_width(slot);
            assert!(w > 0.0 && w <= COLUMN_MAX && w <= slot, "{slot}: {w}");
            if slot >= 5.0 {
                assert!(slot - w >= GAP - 1e-4, "{slot}: {w}");
            }
        }
    }

    #[test]
    fn the_axis_labels_the_ends_and_between() {
        assert_eq!(label_picks(30, 900.0, 44.0), [0, 7, 15, 22, 29]);
        assert_eq!(label_picks(30, 200.0, 44.0), [0, 15, 29]);
        assert_eq!(label_picks(30, 60.0, 44.0), [0, 29]);
        assert_eq!(label_picks(2, 900.0, 44.0), [0, 1]);
        assert_eq!(label_picks(1, 900.0, 44.0), [0]);
        assert!(label_picks(0, 900.0, 44.0).is_empty());
        assert_eq!(heat_level(0.0, 10.0), 0);
        assert_eq!(heat_level(0.1, 10.0), 1);
        assert_eq!(heat_level(10.0, 10.0), 5);
        assert_eq!(heat_level(99.0, 10.0), 5);
    }

    /// Draws the Kit page's charts as an app frame would, pointer over them and not, the tables too: nothing panics.
    #[test]
    fn the_kit_draws() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let frame = |ctx: &egui::Context, pointer: Option<Pos2>| {
            let mut input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1400.0, 2400.0))), ..Default::default() };
            if let Some(p) = pointer {
                input.events.push(egui::Event::PointerMoved(p));
            }
            let mut out = ctx.run_ui(input, |ui| {
                egui::ScrollArea::vertical().show(ui, kit);
            });
            // Nothing is painted here: the font atlas egui would upload is dropped.
            out.textures_delta.clear();
        };
        for pointer in [None, Some(Pos2::new(400.0, 600.0)), Some(Pos2::new(1000.0, 900.0)), Some(Pos2::new(300.0, 1400.0)), Some(Pos2::new(900.0, 1500.0))] {
            frame(&ctx, pointer);
            frame(&ctx, pointer);
        }
        // The line's table.
        ctx.data_mut(|d| d.insert_persisted(Id::new(("chart-view", "kit-line")), true));
        frame(&ctx, Some(Pos2::new(400.0, 500.0)));
        frame(&ctx, Some(Pos2::new(400.0, 500.0)));
    }

    /// A column chart's tooltip is as wide as what it says, wherever the pointer went before (nhok0169, issue 4: on
    /// BGS & Powerplay's merits chart in 0.8.0, egui_plot's tooltip grew as the pointer moved from bar to bar).
    #[test]
    fn a_column_tooltip_never_grows_as_the_pointer_moves() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let values = [3.0, 120.0, 0.0, 45_000.0, 7.0];
        let draw = |x: f32| -> Option<Rect> {
            let mut input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 400.0))), ..Default::default() };
            input.events.push(egui::Event::PointerMoved(Pos2::new(x, 200.0)));
            let mut out = ctx.run_ui(input, |ui| {
                let label = |i: usize| format!("{:02} Nov", i + 1);
                let mark = |i: usize| format!("{}", values[i]);
                let tip = |i: usize| (format!("{:02} Nov", i + 1), vec![if values[i] == 0.0 { "no merits".to_string() } else { format!("{} merits", values[i]) }]);
                let count = |v: f64| format!("{v}");
                let y = Y { log: false, unit: 1.0, reach: None, label: &count };
                columns(ui, "tip-test", &Columns { name: "Merits by day", values: &values, label: &label, mark: &mark, tip: &tip, y, height: 300.0, color: 0, pinned: None });
            });
            out.textures_delta.clear();
            // The tooltip's surface: the only shape filled with CARD_HI itself (the hovered slot's band is paler).
            out.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Rect(r) if r.fill == pal::CARD_HI => Some(r.rect),
                _ => None,
            })
        };
        // Across every slot and back, twice: each slot's tooltip is the same size each time.
        let xs = [100.0, 250.0, 400.0, 550.0, 700.0];
        let mut first: Vec<Rect> = Vec::new();
        for round in 0..2 {
            for (i, x) in xs.iter().chain(xs.iter().rev()).enumerate() {
                draw(*x);
                let r = draw(*x).expect("a tooltip while hovered");
                if round == 0 && i < xs.len() {
                    first.push(r);
                } else {
                    let slot = if i < xs.len() { i } else { 2 * xs.len() - 1 - i };
                    assert_eq!(r.size(), first[slot].size(), "slot {slot}");
                }
            }
        }
        // And no wider than its words need.
        assert!(first.iter().all(|r| r.width() < 160.0), "{first:?}");
    }

    #[test]
    fn a_legend_wraps_whole_items_in_rows_as_tall_as_the_names() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let items = [(0, "Kinetic 25 %"), (1, "Thermal 44 %"), (2, "Explosive 12 %"), (3, "Absolute 18 %")];
        let mut rect = Rect::NOTHING;
        for _ in 0..2 {
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(600.0, 400.0))), ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| {
                rect = ui
                    .scope(|ui| {
                        ui.set_max_width(200.0);
                        legend(ui, &items, Mark::Square);
                    })
                    .response
                    .rect;
            });
            out.textures_delta.clear();
        }
        // Too wide for one row of 200 points: it wraps inside them, at most four rows of 16 points 6 apart.
        assert!(rect.width() <= 200.5, "{rect:?}");
        assert!(rect.height() > 16.0 + 6.0 && rect.height() <= 4.0 * 16.0 + 3.0 * 6.0 + 0.5, "{rect:?}");
    }
}
