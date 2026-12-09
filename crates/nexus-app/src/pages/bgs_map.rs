//! BGS & Powerplay › Faction › Map: the followed faction's systems drawn where they are in space. A disc is a system:
//! its size the faction's influence there, filled where it leads and a ring where it doesn't, green or red where it
//! rose or fell over the page's period, dashed grey where that change isn't known (never drawn as "steady"). A red
//! ring is a conflict, small coloured dots are the rivals, the accent is the commander.
//!
//! Space is flattened onto one of three planes (seen from above, as the game's galaxy map, unless the systems spread
//! clearly wider seen from a side); the map says which, and that the third direction isn't drawn. The camera, the
//! grid, the scale and the "you" mark are the Galaxy map's (`galaxy_map.rs`). The page's table of all systems is the
//! map's table view, and lists the systems whose coordinates this PC doesn't know.

use crate::pages::bgs_brief::{Brief, Row, kind_word};
use crate::pages::bgs_field::{self as field, short, signed};
use crate::pages::galaxy_map::{self, Camera, Frame};
use crate::theme::{corner, pal, role};
use egui::{Align2, Color32, Pos2, Rect, Sense, Stroke, Ui, Vec2};
use nexus_galaxy::ConflictStatus;
use std::sync::Arc;

/// The colours of the rivals drawn (docs/DESIGN.md › Data colours: a map takes the first three series colours, and the
/// second is the accent's hue, which is the commander's here). Two at most: a third is in the table.
pub const RIVAL_INKS: [Color32; 2] = [pal::data::SERIES[0], pal::data::SERIES[2]];
/// Scale limits, points per light year: a faction in the bubble and in Colonia still fits, and two systems a light
/// year apart still come apart.
const SCALES: (f64, f64) = (0.01, 80.0);
/// The room kept clear around the territory when it is framed: names beside the outer discs, the buttons at the top,
/// the scale and the note at the bottom.
const FRAME: Frame = Frame { side: 56.0, top: 44.0, bottom: 52.0 };
/// The least a framed map spans, ly: three systems a few light years apart don't fill the card edge to edge.
const LEAST: f64 = 12.0;
/// A change under this many points either way is steady (as the page's figures colour it).
const STEADY: f64 = 0.5;

/// The plane space is flattened onto.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Plane {
    /// x across, z up: seen from above, as the game's galaxy map.
    #[default]
    Above,
    /// x across, y up: seen from the side, looking towards the galaxy's centre.
    Front,
    /// z across, y up: seen from the side, the galaxy's centre to the right.
    Side,
}

impl Plane {
    /// Where a point in space lands on the plane (across, up), in light years.
    pub fn flat(self, p: [f64; 3]) -> [f64; 2] {
        match self {
            Plane::Above => [p[0], p[2]],
            Plane::Front => [p[0], p[1]],
            Plane::Side => [p[2], p[1]],
        }
    }

    /// The plane that spreads `pts` most. From above unless a side view is clearly wider (half as wide again), so the
    /// map looks like the game's whenever it can.
    pub fn best(pts: &[[f64; 3]]) -> Plane {
        if pts.len() < 2 {
            return Plane::Above;
        }
        let n = pts.len() as f64;
        let mut sd = [0.0_f64; 3];
        for (axis, out) in sd.iter_mut().enumerate() {
            let mean = pts.iter().map(|p| p[axis]).sum::<f64>() / n;
            *out = (pts.iter().map(|p| (p[axis] - mean).powi(2)).sum::<f64>() / n).sqrt();
        }
        // The area the points cover, with a little for their length: systems in a line still prefer the view that
        // shows the line longest.
        let spread = |a: f64, b: f64| a * b + 0.05 * (a + b).powi(2);
        let above = spread(sd[0], sd[2]);
        let (plane, side) = if spread(sd[0], sd[1]) >= spread(sd[2], sd[1]) { (Plane::Front, spread(sd[0], sd[1])) } else { (Plane::Side, spread(sd[2], sd[1])) };
        if side.is_finite() && side > above * 1.5 { plane } else { Plane::Above }
    }

    /// What the map says about its view.
    pub fn words(self) -> &'static str {
        match self {
            Plane::Above => "Seen from above, the galaxy\u{2019}s centre towards the top. Height isn\u{2019}t drawn.",
            Plane::Front => "Seen from the side, looking towards the galaxy\u{2019}s centre: these systems spread widest this way. Depth isn\u{2019}t drawn.",
            Plane::Side => "Seen from the side, the galaxy\u{2019}s centre to the right: these systems spread widest this way. Depth isn\u{2019}t drawn.",
        }
    }
}

/// Coordinates a map can use: known, and real numbers.
pub fn known(pos: Option<[f64; 3]>) -> Option<[f64; 3]> {
    pos.filter(|p| p.iter().all(|v| v.is_finite()))
}

/// Splits systems by whether their coordinates are known: (index, where it lands on `plane`) for those that are, and
/// the indexes of those that aren't. Every index is in exactly one of the two.
pub fn place(positions: impl Iterator<Item = Option<[f64; 3]>>, plane: Plane) -> (Vec<(usize, [f64; 2])>, Vec<usize>) {
    let (mut placed, mut unplaced) = (Vec::new(), Vec::new());
    for (i, pos) in positions.enumerate() {
        match known(pos) {
            Some(p) => placed.push((i, plane.flat(p))),
            None => unplaced.push(i),
        }
    }
    (placed, unplaced)
}

/// The rows of `b` that can't be drawn: no coordinates known.
pub fn unplaced(b: &Brief) -> Vec<usize> {
    place(b.rows.iter().map(|r| r.sys.pos), Plane::Above).1
}

/// The camera that shows all of `pts` (and `you`, when the commander is in or near them: a commander across the
/// galaxy would shrink the territory to a dot, and is pointed to at the map's edge instead).
pub fn frame(pts: &[[f64; 2]], you: Option<[f64; 2]>, rect: Rect) -> Option<([f64; 2], f64)> {
    let first = pts.first()?;
    let (mut lo, mut hi) = (*first, *first);
    for p in pts {
        lo = [lo[0].min(p[0]), lo[1].min(p[1])];
        hi = [hi[0].max(p[0]), hi[1].max(p[1])];
    }
    let centre = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
    let reach = (((hi[0] - lo[0]).powi(2) + (hi[1] - lo[1]).powi(2)).sqrt() / 2.0).max(LEAST);
    let mut all = pts.to_vec();
    if let Some(y) = you.filter(|y| ((y[0] - centre[0]).powi(2) + (y[1] - centre[1]).powi(2)).sqrt() <= reach * 1.5) {
        all.push(y);
    }
    galaxy_map::fit_within(&all, rect, FRAME, LEAST, SCALES)
}

/// What a disc's colour says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trend {
    Rose,
    Fell,
    Steady,
    /// No report at both ends of the period.
    Unknown,
    /// Nothing is kept yet (the day the faction was followed): no disc can have changed.
    NoHistory,
}

/// A system's trend over the period: a change that isn't known is `Unknown`, never `Steady`.
pub fn trend(change: Option<f64>, has_history: bool) -> Trend {
    match change {
        _ if !has_history => Trend::NoHistory,
        None => Trend::Unknown,
        Some(c) if c >= STEADY => Trend::Rose,
        Some(c) if c <= -STEADY => Trend::Fell,
        Some(_) => Trend::Steady,
    }
}

/// A disc's radius from the faction's influence there, so its area follows the influence: 4 pt for next to nothing,
/// 12 pt for all of it.
pub fn radius(influence: f64) -> f32 {
    3.5 + (influence.clamp(0.0, 100.0) / 100.0).sqrt() as f32 * 8.5
}

fn ink(t: Trend) -> Color32 {
    match t {
        Trend::Rose => pal::GOOD,
        Trend::Fell => pal::BAD,
        Trend::Steady | Trend::NoHistory | Trend::Unknown => pal::QUIET_MARK,
    }
}

fn dashed_ring(p: &egui::Painter, c: Pos2, rad: f32, stroke: Stroke) {
    let n = 28;
    let pts: Vec<Pos2> = (0..=n).map(|i| c + Vec2::angled(i as f32 / n as f32 * std::f32::consts::TAU) * rad).collect();
    p.extend(egui::Shape::dashed_line(&pts, stroke, 3.0, 2.5));
}

/// How much the discs shrink so a crowded view stays apart: full size while a system's nearest neighbour on screen is
/// typically 16 points away or more, down to a little over half where they sit closer. Zooming in gives them room again.
pub fn crowding(at: &[Pos2]) -> f32 {
    if at.len() < 2 {
        return 1.0;
    }
    let mut nearest: Vec<f32> = at.iter().enumerate().map(|(i, a)| at.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, b)| a.distance(*b)).fold(f32::MAX, f32::min)).collect();
    nearest.sort_by(f32::total_cmp);
    (nearest[nearest.len() / 2] / 16.0).clamp(0.55, 1.0)
}

/// One system's disc on `ground` (the surface it is drawn on, which a ring lets through).
fn disc(p: &egui::Painter, c: Pos2, rad: f32, leads: bool, t: Trend, ground: Color32) {
    let ink = ink(t);
    p.circle_filled(c, rad + 1.0, ground);
    match (leads, t == Trend::Unknown) {
        (true, false) => {
            p.circle_filled(c, rad, ink);
        }
        (false, false) => {
            p.circle_stroke(c, rad - 1.0, Stroke::new(2.0, ink));
        }
        (true, true) => {
            p.circle_filled(c, rad, ink.gamma_multiply(0.3));
            dashed_ring(p, c, rad - 0.5, Stroke::new(1.5, ink));
        }
        (false, true) => dashed_ring(p, c, rad - 0.5, Stroke::new(1.5, ink)),
    }
}

/// What the map keeps while the app runs: its view. The overview reloads every minute, so the view is chosen once
/// for a faction and then only moves when the commander moves it.
#[derive(Clone, Default)]
pub struct MapState {
    faction: String,
    plane: Plane,
    center: [f64; 2],
    scale: f64,
    /// A button's press, carried out on the next frame.
    pub pending: Option<Cmd>,
}

/// What the map's buttons ask.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cmd {
    In,
    Out,
    /// Back to the whole territory.
    Whole,
    /// Close in on the selected system (a screenshot run).
    Focus,
}

/// What the map draws besides the systems.
pub struct MapIn<'a> {
    pub b: &'a Brief<'a>,
    /// The row of the system the ship is in, and where the ship is.
    pub here: Option<usize>,
    pub you: Option<[f64; 3]>,
    pub selected: Option<usize>,
    /// The rivals to draw, two at most, in the order of [`RIVAL_INKS`].
    pub rivals: &'a [&'a str],
    /// The "Go first" stops, in their order.
    pub stops: &'a [usize],
    /// Rows to name first; the rest are named where room is left.
    pub named: &'a [usize],
    pub now: i64,
}

fn galley(ui: &Ui, text: impl Into<String>, r: crate::theme::Role) -> Arc<egui::Galley> {
    ui.painter().layout_no_wrap(text.into(), r.font(), r.color)
}

/// Where rival `n`'s dot sits on a disc's rim.
fn rival_spot(c: Pos2, rad: f32, n: usize) -> Pos2 {
    c + Vec2::angled(if n == 0 { -0.25 } else { -0.75 } * std::f32::consts::PI) * rad
}

/// Whether a rival is in a row's system, and if so whether it is ahead of the followed faction there.
fn rival_ahead(r: &Row, name: &str) -> Option<bool> {
    r.sys.factions.iter().find(|f| f.name.eq_ignore_ascii_case(name)).map(|f| f.influence > r.mine)
}

/// The map's key: only the marks this map shows, each with its word. Wraps when the card is narrow.
pub fn legend(ui: &mut Ui, m: &MapIn) {
    #[derive(Clone, Copy)]
    enum Key {
        Disc(bool, Trend),
        Conflict(Color32),
        Rival(usize),
        Ahead,
        You,
        Stop,
        Selected,
    }
    let b = m.b;
    let mut items: Vec<(Key, String)> = vec![(Key::Disc(true, Trend::Steady), "You lead (size: your influence)".into()), (Key::Disc(false, Trend::Steady), "Present, not leading".into())];
    if b.has_history {
        let count = |t: Trend| b.rows.iter().filter(|r| known(r.sys.pos).is_some() && trend(r.change, true) == t).count();
        let (rose, fell, unknown) = (count(Trend::Rose), count(Trend::Fell), count(Trend::Unknown));
        if rose > 0 {
            items.push((Key::Disc(true, Trend::Rose), format!("Rose ({rose})")));
        }
        if fell > 0 {
            items.push((Key::Disc(true, Trend::Fell), format!("Fell ({fell})")));
        }
        if unknown > 0 {
            items.push((Key::Disc(false, Trend::Unknown), format!("Change unknown ({unknown})")));
        }
    }
    if b.conflicts.iter().any(|i| b.rows[*i].at_war()) {
        items.push((Key::Conflict(pal::BAD), "Conflict".into()));
    }
    if b.conflicts.iter().any(|i| !b.rows[*i].at_war()) {
        items.push((Key::Conflict(pal::WARN), "Conflict declared".into()));
    }
    for (n, name) in m.rivals.iter().enumerate().take(RIVAL_INKS.len()) {
        items.push((Key::Rival(n), short(name, 28)));
    }
    if !m.rivals.is_empty() {
        items.push((Key::Ahead, "bigger dot: ahead of you there".into()));
    }
    if !m.stops.is_empty() {
        items.push((Key::Stop, "Go first".into()));
    }
    if m.here.is_some() || known(m.you).is_some() {
        items.push((Key::You, "You are here".into()));
    }
    if m.selected.is_some() {
        items.push((Key::Selected, "Selected".into()));
    }

    const LINE: f32 = 22.0;
    let width = ui.available_width();
    let galleys: Vec<Arc<egui::Galley>> = items.iter().map(|(_, t)| galley(ui, t.clone(), role::LABEL)).collect();
    // Where each item starts, wrapping whole items.
    let (mut x, mut y) = (0.0_f32, 0.0_f32);
    let mut at: Vec<Vec2> = Vec::with_capacity(items.len());
    for g in &galleys {
        let w = 20.0 + g.size().x;
        if x > 0.0 && x + w > width {
            x = 0.0;
            y += LINE;
        }
        at.push(Vec2::new(x, y));
        x += w + 18.0;
    }
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, y + LINE), Sense::hover());
    if !ui.is_rect_visible(rect) {
        return;
    }
    let p = ui.painter();
    for (((key, _), g), off) in items.iter().zip(&galleys).zip(&at) {
        let c = rect.min + *off + Vec2::new(7.0, LINE / 2.0);
        match *key {
            Key::Disc(leads, t) => disc(p, c, 5.5, leads, t, pal::CARD),
            Key::Conflict(ink) => {
                p.circle_filled(c, 2.5, pal::QUIET_MARK);
                p.circle_stroke(c, 5.5, Stroke::new(2.0, ink));
            }
            Key::Rival(n) => {
                p.circle_filled(c, 4.0, RIVAL_INKS[n.min(RIVAL_INKS.len() - 1)]);
            }
            Key::Ahead => {
                p.circle_filled(c - Vec2::new(3.0, 0.0), 2.5, pal::QUIET_MARK);
                p.circle_filled(c + Vec2::new(4.0, 0.0), 4.0, pal::QUIET_MARK);
            }
            Key::You => {
                p.circle_filled(c, 5.5, pal::TEXT);
                p.circle_filled(c, 4.0, pal::ACCENT);
            }
            Key::Stop => stop_mark(p, c, 1),
            Key::Selected => {
                p.circle_filled(c, 2.5, pal::QUIET_MARK);
                p.circle_stroke(c, 6.0, Stroke::new(1.5, pal::TEXT));
            }
        }
        p.galley(rect.min + *off + Vec2::new(20.0, (LINE - g.size().y) / 2.0), g.clone(), pal::DIM);
    }
}

/// A "Go first" stop's number, on a light disc.
fn stop_mark(p: &egui::Painter, c: Pos2, n: usize) {
    let look = role::LABEL.semibold().tabular();
    p.circle_filled(c, 8.0, pal::TEXT);
    p.text(c, Align2::CENTER_CENTER, n.to_string(), look.font(), pal::WINDOW);
}

/// The map. Returns the row of the system clicked.
pub fn map(ui: &mut Ui, size: Vec2, m: &MapIn, st: &mut MapState) -> Option<usize> {
    let b = m.b;
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click_and_drag());
    let cmd = st.pending.take();

    // A new faction: choose the view once. The buttons and a first show frame the whole territory.
    let fresh = !st.faction.eq_ignore_ascii_case(b.faction) || st.scale <= 0.0;
    if fresh {
        st.faction = b.faction.to_string();
        st.plane = Plane::best(&b.rows.iter().filter_map(|r| known(r.sys.pos)).collect::<Vec<_>>());
    }
    let (placed, _) = place(b.rows.iter().map(|r| r.sys.pos), st.plane);
    let you = known(m.you).map(|p| st.plane.flat(p));
    let whole = frame(&placed.iter().map(|(_, at)| *at).collect::<Vec<_>>(), you, rect);
    if fresh || matches!(cmd, Some(Cmd::Whole | Cmd::Focus)) {
        (st.center, st.scale) = whole.unwrap_or(([0.0, 0.0], 1.0));
    }
    if cmd == Some(Cmd::Focus)
        && let Some((_, at)) = m.selected.and_then(|sel| placed.iter().find(|(i, _)| *i == sel))
    {
        st.center = *at;
        st.scale = (st.scale * 3.0).min(SCALES.1);
    }

    // Drag to pan, scroll or pinch to zoom around the pointer, double-click to zoom in; the buttons zoom about the
    // middle. The page scrolls under the map, so the wheel is taken while the pointer is over it.
    let mut cam = Camera { rect, center: st.center, scale: st.scale };
    if resp.dragged() {
        let d = resp.drag_delta();
        cam.center[0] -= f64::from(d.x) / cam.scale;
        cam.center[1] += f64::from(d.y) / cam.scale;
    }
    let zoom = |cam: &mut Camera, about: Pos2, factor: f64| {
        let before = cam.to_world(about);
        cam.scale = (cam.scale * factor).clamp(SCALES.0, SCALES.1);
        let after = cam.to_world(about);
        cam.center[0] += before[0] - after[0];
        cam.center[1] += before[1] - after[1];
    };
    if let Some(hover) = resp.hover_pos() {
        let (scroll, pinch) = ui.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
        let mut factor = f64::from(pinch) * (f64::from(scroll) / 300.0).exp();
        if resp.double_clicked() {
            factor *= 2.0;
        }
        if scroll != 0.0 {
            ui.input_mut(|i| i.smooth_scroll_delta = Vec2::ZERO);
        }
        if (factor - 1.0).abs() > 1e-4 {
            zoom(&mut cam, hover, factor);
        }
    }
    match cmd {
        Some(Cmd::In) => zoom(&mut cam, rect.center(), 1.6),
        Some(Cmd::Out) => zoom(&mut cam, rect.center(), 1.0 / 1.6),
        _ => {}
    }
    (st.center, st.scale) = (cam.center, cam.scale);
    if !ui.is_rect_visible(rect) {
        return None;
    }

    let p = ui.painter_at(rect);
    p.rect_filled(rect, corner::CALLOUT, pal::FIELD);
    if placed.is_empty() {
        let look = role::SECONDARY;
        p.text(rect.center(), Align2::CENTER_CENTER, "This PC doesn\u{2019}t know where any of these systems are: the table lists them.", look.font(), look.color);
        return None;
    }
    galaxy_map::grid(&p, &cam);

    // The discs in view, shrunk while many share it so a crowded territory stays apart; zooming in gives them room.
    let view = rect.expand(16.0);
    let seen: Vec<(usize, Pos2)> = placed.iter().map(|(i, at)| (*i, cam.to_screen(*at))).filter(|(_, s)| view.contains(*s)).collect();
    let crowd = crowding(&seen.iter().map(|(_, s)| *s).collect::<Vec<_>>());
    let rad = |i: usize| radius(b.rows[i].mine) * crowd;
    let marked = |i: usize| b.rows[i].conflict.is_some() || m.here == Some(i) || m.selected == Some(i) || m.stops.contains(&i);

    let hovered = resp.hover_pos().and_then(|pos| seen.iter().map(|(i, c)| (*i, *c, c.distance(pos))).filter(|(i, _, d)| *d < rad(*i) + 6.0).min_by(|a, b| a.2.total_cmp(&b.2)).map(|(i, c, _)| (i, c)));
    // A double-click zooms in: its second click doesn't undo the selection its first one made.
    let clicked = if resp.clicked() && !resp.double_clicked() { hovered.map(|(i, _)| i) } else { None };

    // The biggest first, so a small disc is never under a big one; what needs the commander on top of the rest.
    let mut order: Vec<(usize, Pos2)> = seen.clone();
    order.sort_by(|a, b| marked(a.0).cmp(&marked(b.0)).then(rad(b.0).total_cmp(&rad(a.0))));
    for &(i, c) in &order {
        let r = &b.rows[i];
        let rd = rad(i);
        if let Some(conflict) = r.conflict {
            let ring = if conflict.status == ConflictStatus::Active { pal::BAD } else { pal::WARN };
            p.circle_filled(c, rd + 9.0, ring.gamma_multiply(0.10));
            p.circle_stroke(c, rd + 3.5, Stroke::new(2.0, ring));
        }
        disc(&p, c, rd, r.lead > 0.0, trend(r.change, b.has_history), pal::FIELD);
        for (n, name) in m.rivals.iter().enumerate().take(RIVAL_INKS.len()) {
            if let Some(ahead) = rival_ahead(r, name) {
                let (spot, dot) = (rival_spot(c, rd, n), if ahead { 4.0 } else { 2.5 } * crowd.max(0.8));
                p.circle_filled(spot, dot + 1.0, pal::FIELD);
                p.circle_filled(spot, dot, RIVAL_INKS[n]);
            }
        }
        if m.here == Some(i) {
            p.circle_stroke(c, rd + if r.conflict.is_some() { 7.0 } else { 3.5 }, Stroke::new(2.0, pal::ACCENT));
        }
        if m.selected == Some(i) {
            p.circle_stroke(c, rd + 10.0, Stroke::new(1.5, pal::TEXT));
        }
    }
    // The stops' numbers, over the discs; names keep clear of them (and of everything else in `taken`).
    let mut taken: Vec<Rect> = Vec::new();
    for (n, &i) in m.stops.iter().enumerate() {
        if let Some((_, c)) = seen.iter().find(|(j, _)| *j == i) {
            let at = *c + Vec2::new(-(rad(i) + 7.0) * 0.72, -(rad(i) + 7.0) * 0.72);
            stop_mark(&p, at, n + 1);
            taken.push(Rect::from_center_size(at, Vec2::splat(18.0)));
        }
    }

    // The commander: a ring on the system they are in (above), or the Galaxy map's mark where the ship is; out of
    // view, an arrow at the map's edge.
    let inner = rect.shrink(14.0);
    let you_at = match m.here.and_then(|h| placed.iter().find(|(i, _)| *i == h)) {
        Some((_, at)) => Some((cam.to_screen(*at), true)),
        None => you.map(|at| (cam.to_screen(at), false)),
    };
    if let Some((s, on_disc)) = you_at {
        if rect.contains(s) {
            if !on_disc {
                galaxy_map::you_are_here(&p, s);
                taken.push(Rect::from_center_size(s, Vec2::splat(28.0)));
            }
        } else {
            let d = s - rect.center();
            let edge = rect.shrink(26.0);
            let t = (edge.width() / 2.0 / d.x.abs().max(0.001)).min(edge.height() / 2.0 / d.y.abs().max(0.001));
            let (tip, dir) = (rect.center() + d * t, d.normalized());
            let side = dir.rot90() * 5.0;
            p.add(egui::Shape::convex_polygon(vec![tip + dir * 9.0, tip + side, tip - side], pal::ACCENT, Stroke::NONE));
            let g = galley(ui, "You", role::LABEL.semibold().with_color(pal::TEXT));
            let at = (tip - dir * 12.0 - g.size() / 2.0).clamp(inner.min, inner.max - g.size());
            let back = Rect::from_min_size(at, g.size()).expand2(Vec2::new(5.0, 2.0));
            p.rect_filled(back, corner::CHIP, pal::FIELD.gamma_multiply(0.9));
            p.galley(at, g, pal::TEXT);
            taken.push(back);
        }
    }

    // What sits over the map's corners, which names keep clear of: the buttons, the scale, the note.
    taken.push(Rect::from_min_max(Pos2::new(rect.right() - 150.0, rect.top()), Pos2::new(rect.right(), rect.top() + 52.0)));
    taken.push(Rect::from_min_max(Pos2::new(rect.right() - 170.0, rect.bottom() - 44.0), rect.max));
    let note = ui.painter().layout(st.plane.words().to_string(), role::AXIS.font(), role::AXIS.color, (inner.width() - 190.0).max(120.0));
    let note_at = Pos2::new(inner.left(), inner.bottom() - note.size().y);
    taken.push(Rect::from_min_size(note_at, note.size()).expand(4.0));

    // Names: what matters first with its figure (the selected system, the stops, where you are, the conflicts, what
    // moved), then every other system that has room, the strongest first. The field's placement puts them: no name
    // on another name, on a stop's number, on your mark, on a ring or on the map's own words; a name that matters may
    // cover a plain disc where nothing else is free, any other is left out. A disc without a name still says it under
    // the pointer.
    const PAD: Vec2 = Vec2::new(4.0, 1.0);
    let spot = |i: usize| seen.iter().find(|(j, _)| *j == i).map(|(_, c)| *c);
    let mut first: Vec<usize> = Vec::new();
    for i in m.selected.iter().chain(m.stops.iter()).chain(m.here.iter()).chain(b.conflicts.iter()).chain(m.named.iter()).copied() {
        if !first.contains(&i) && first.len() < 16 && spot(i).is_some() {
            first.push(i);
        }
    }
    let mut rest: Vec<usize> = seen.iter().map(|(i, _)| *i).filter(|i| !first.contains(i)).collect();
    rest.sort_by(|x, y| b.rows[*y].mine.total_cmp(&b.rows[*x].mine));
    // How far a disc's rings reach past it.
    let ring = |i: usize| {
        let conflict = b.rows[i].conflict.is_some();
        if m.selected == Some(i) {
            11.0
        } else if m.here == Some(i) {
            if conflict { 8.0 } else { 4.5 }
        } else if conflict {
            4.5
        } else {
            0.0
        }
    };
    struct Name {
        row: usize,
        at: Pos2,
        whole: Arc<egui::Galley>,
        /// Without its figure, for where the whole doesn't fit.
        bare: Option<Arc<egui::Galley>>,
    }
    let mut names: Vec<Name> = Vec::with_capacity(seen.len());
    let mut wants: Vec<field::Want> = Vec::with_capacity(seen.len());
    for (n, i) in first.iter().chain(rest.iter()).copied().enumerate() {
        let Some(at) = spot(i) else { continue };
        // With a handful in view each name carries its figure; in a crowd only what matters does.
        let (must, strong) = (n < first.len(), n < first.len() || seen.len() <= 12);
        let r = &b.rows[i];
        let look = if strong { role::LABEL.semibold().with_color(pal::TEXT) } else { role::LABEL.with_color(pal::TEXT) };
        let mut job = egui::text::LayoutJob::default();
        job.append(&short(&r.sys.name, 26), 0.0, look.format());
        let bare = strong.then(|| ui.painter().layout_job(job.clone()));
        if strong {
            let what = match (r.conflict, r.change) {
                (Some(conflict), _) => match (conflict.status, conflict.won) {
                    (ConflictStatus::Active, Some((a, z))) => format!("{:.1}% \u{00b7} {} {a}\u{2013}{z}", r.mine, kind_word(conflict)),
                    (ConflictStatus::Active, None) => format!("{:.1}% \u{00b7} {}", r.mine, kind_word(conflict)),
                    _ => format!("{:.1}% \u{00b7} {} declared", r.mine, kind_word(conflict)),
                },
                (None, Some(change)) if b.has_history => format!("{:.1}% \u{00b7} {}", r.mine, signed(change)),
                _ => format!("{:.1}%", r.mine),
            };
            job.append(&what, 8.0, role::LABEL.tabular().format());
        }
        let whole = ui.painter().layout_job(job);
        wants.push(field::Want { at, clear: rad(i) + ring(i) + 2.0, size: whole.size() + 2.0 * PAD, short: bare.as_ref().map(|g| g.size() + 2.0 * PAD), must });
        names.push(Name { row: i, at, whole, bare });
    }
    let hard: Vec<Rect> = taken.iter().copied().chain(seen.iter().filter(|(i, _)| ring(*i) > 0.0).map(|(i, c)| Rect::from_center_size(*c, Vec2::splat(2.0 * (rad(*i) + ring(*i)))))).collect();
    let soft: Vec<Rect> = seen.iter().map(|(i, c)| Rect::from_center_size(*c, Vec2::splat(2.0 * rad(*i)))).collect();
    let put = field::place_labels(inner, &wants, &hard, &soft, if seen.len() > 120 { 24 } else { 40 });
    for (name, placed) in names.iter().zip(put) {
        let Some(placed) = placed else { continue };
        field::leader(&p, name.at, rad(name.row) + ring(name.row), placed.rect);
        p.rect_filled(placed.rect, corner::CHIP, pal::FIELD.gamma_multiply(0.9));
        let g = if placed.short { name.bare.clone().unwrap_or_else(|| name.whole.clone()) } else { name.whole.clone() };
        p.galley(placed.rect.min + PAD, g, pal::TEXT);
    }

    // The note and the scale on the map's own ground, solid: a disc under them is hidden, not drawn through the words.
    p.rect_filled(Rect::from_min_size(note_at, note.size()).expand(4.0), corner::CHIP, pal::FIELD);
    p.rect_filled(Rect::from_min_max(Pos2::new(inner.right() - 128.0, inner.bottom() - 30.0), inner.max).expand(4.0), corner::CHIP, pal::FIELD);
    p.galley(note_at, note, role::AXIS.color);
    galaxy_map::scale_bar(&p, &cam, inner);

    if let Some((i, c)) = hovered {
        p.circle_stroke(c, rad(i) + 4.0, Stroke::new(1.5, pal::TEXT));
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        let r = &b.rows[i];
        let mut lines = field::hover_lines(b, r, m.now);
        for name in m.rivals {
            if let Some(f) = r.sys.factions.iter().find(|f| f.name.eq_ignore_ascii_case(name)).filter(|f| !f.name.eq_ignore_ascii_case(r.other)) {
                lines.insert(lines.len().saturating_sub(2), format!("{} {:.1}%{}", f.name, f.influence, f.change(b.ticks).map_or(String::new(), |c| format!(" ({})", signed(c)))));
            }
        }
        field::tip(ui, resp.id, c, &r.sys.name, &lines);
    } else if resp.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Other, true, format!("A map of {} systems; the table of all systems lists them", placed.len())));
    clicked
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pages::bgs_sample::{Kind, sample};

    #[test]
    fn the_view_is_from_above_unless_a_side_is_clearly_wider() {
        // A disc in the galactic plane: from above.
        let flat: Vec<[f64; 3]> = (0..40).map(|i| [f64::from(i % 8) * 12.0, f64::from(i % 3), f64::from(i / 8) * 15.0]).collect();
        assert_eq!(Plane::best(&flat), Plane::Above);
        // A wall across x and y, a few light years deep: from the front.
        let wall: Vec<[f64; 3]> = (0..40).map(|i| [f64::from(i % 8) * 12.0, f64::from(i / 8) * 15.0, f64::from(i % 3)]).collect();
        assert_eq!(Plane::best(&wall), Plane::Front);
        // The same wall turned a quarter: from the side.
        let turned: Vec<[f64; 3]> = wall.iter().map(|p| [p[2], p[1], p[0]]).collect();
        assert_eq!(Plane::best(&turned), Plane::Side);
        // A ball: no side is clearly wider, so from above.
        let ball: Vec<[f64; 3]> = (0..27).map(|i| [f64::from(i % 3) * 10.0, f64::from(i / 3 % 3) * 10.0, f64::from(i / 9) * 10.0]).collect();
        assert_eq!(Plane::best(&ball), Plane::Above);
        // Three systems one above another are a dot from above and a line from a side.
        assert_ne!(Plane::best(&[[5.0, -20.0, 9.0], [5.0, 0.0, 9.0], [5.0, 31.0, 9.0]]), Plane::Above);
        // Nothing, one system, the same place twice: from above, and no NaN on the way.
        assert_eq!(Plane::best(&[]), Plane::Above);
        assert_eq!(Plane::best(&[[1.0, 2.0, 3.0]]), Plane::Above);
        assert_eq!(Plane::best(&[[1.0, 2.0, 3.0], [1.0, 2.0, 3.0]]), Plane::Above);
    }

    #[test]
    fn each_plane_drops_one_direction() {
        let p = [10.0, 20.0, 30.0];
        assert_eq!(Plane::Above.flat(p), [10.0, 30.0]);
        assert_eq!(Plane::Front.flat(p), [10.0, 20.0]);
        assert_eq!(Plane::Side.flat(p), [30.0, 20.0]);
    }

    #[test]
    fn a_system_without_coordinates_is_listed_not_dropped() {
        let positions = [Some([1.0, 2.0, 3.0]), None, Some([f64::NAN, 0.0, 0.0]), Some([4.0, 5.0, 6.0])];
        let (placed, unplaced) = place(positions.into_iter(), Plane::Above);
        assert_eq!(placed, vec![(0, [1.0, 3.0]), (3, [4.0, 6.0])]);
        assert_eq!(unplaced, vec![1, 2], "unknown and unusable coordinates alike");
        // The sample: every system is on the map or in the list, and a few are in the list.
        let (o, _) = sample(Kind::Big);
        let b = Brief::new(&o, 1, &[]);
        let (placed, off) = place(b.rows.iter().map(|r| r.sys.pos), Plane::Above);
        assert_eq!(placed.len() + off.len(), b.rows.len());
        assert!(!off.is_empty() && off.len() < 10, "{}", off.len());
        assert_eq!(unplaced_names(&b), off.iter().map(|i| b.rows[*i].sys.name.clone()).collect::<Vec<_>>());
    }

    fn unplaced_names(b: &Brief) -> Vec<String> {
        unplaced(b).into_iter().map(|i| b.rows[i].sys.name.clone()).collect()
    }

    #[test]
    fn the_sample_systems_are_as_far_as_they_say() {
        for kind in [Kind::Big, Kind::Small] {
            let (o, here) = sample(kind);
            let you = o.systems.iter().find(|s| s.name == here).and_then(|s| s.pos).expect("the ship's system has coordinates");
            for s in o.systems.iter().filter(|s| s.pos.is_some()) {
                let p = s.pos.unwrap_or_default();
                let d = ((p[0] - you[0]).powi(2) + (p[1] - you[1]).powi(2) + (p[2] - you[2]).powi(2)).sqrt();
                assert!((d - s.distance_ly).abs() < 0.01, "{}: {d} against {}", s.name, s.distance_ly);
            }
        }
    }

    #[test]
    fn the_whole_territory_fits_the_map() {
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(900.0, 560.0));
        let inside = |pts: &[[f64; 2]], you: Option<[f64; 2]>| {
            let (center, scale) = frame(pts, you, rect).expect("points to frame");
            assert!(scale.is_finite() && scale > 0.0);
            let cam = Camera { rect, center, scale };
            for p in pts {
                let s = cam.to_screen(*p);
                assert!(s.x >= FRAME.side - 0.5 && s.x <= rect.right() - FRAME.side + 0.5 && s.y >= FRAME.top - 0.5 && s.y <= rect.bottom() - FRAME.bottom + 0.5, "{s:?}");
            }
            cam
        };
        // Three systems a few light years apart, one system alone, and 300 ly across.
        inside(&[[0.0, 0.0], [7.9, 1.0], [-3.0, 11.0]], None);
        inside(&[[40.0, -12.0]], None);
        let wide: Vec<[f64; 2]> = (0..60).map(|i| [f64::from(i % 10) * 30.0, f64::from(i / 10) * 55.0]).collect();
        // A commander among the systems is framed with them; one across the galaxy isn't, or the territory would be a dot.
        let near = inside(&wide, Some([300.0, 200.0]));
        assert!(rect.contains(near.to_screen([300.0, 200.0])));
        let far = inside(&wide, Some([-9530.0, 19_808.0]));
        assert!(!rect.contains(far.to_screen([-9530.0, 19_808.0])));
        assert!(far.scale > 1.0, "{}", far.scale);
        assert!(frame(&[], Some([0.0, 0.0]), rect).is_none());
    }

    #[test]
    fn an_unknown_change_is_never_steady() {
        assert_eq!(trend(None, true), Trend::Unknown);
        assert_eq!(trend(Some(0.0), true), Trend::Steady);
        assert_eq!(trend(Some(0.6), true), Trend::Rose);
        assert_eq!(trend(Some(-4.6), true), Trend::Fell);
        // Before anything is kept nothing can have changed, and nothing is "unknown" either.
        assert_eq!(trend(None, false), Trend::NoHistory);
        assert!(radius(0.0) >= 3.5 && radius(100.0) <= 12.0 && radius(60.0) > radius(20.0));
        // Discs keep their size with room around them and shrink in a crowd, never to nothing.
        let grid = |step: f32| (0..100).map(|i| Pos2::new((i % 10) as f32 * step, (i / 10) as f32 * step)).collect::<Vec<_>>();
        assert_eq!(crowding(&grid(40.0)), 1.0);
        assert_eq!(crowding(&grid(12.0)), 0.75);
        assert_eq!(crowding(&grid(2.0)), 0.55);
        assert_eq!(crowding(&[]), 1.0);
        assert_eq!(crowding(&[Pos2::ZERO]), 1.0);
    }
}
