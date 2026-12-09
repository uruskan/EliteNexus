//! What BGS & Powerplay › Faction draws with the painter: the field (every system as a dot, its lead against its
//! change), and the small marks its cards use (a then-and-now track, a trend line, a conflict's days, a share bar).
//! They follow docs/DESIGN.md › Charts: thin marks, a quiet frame, labels on the few points that matter; the page's
//! table of all systems is the field's table view.

use crate::pages::bgs_brief::{Brief, CLOSE, Row, Up};
use crate::theme::{corner, pal, role};
use egui::{Align2, Color32, Pos2, Rect, Response, Sense, Stroke, Ui, Vec2};
use std::sync::Arc;

/// The colour of a faction that is pushing (the first data colour: it is a series, not a status).
pub const RIVAL: Color32 = pal::data::SERIES[0];

/// "+4.6" or "−4.6": a change in points with a real minus sign. No change is "0.0", with no sign.
pub fn signed(v: f64) -> String {
    if v.abs() < 0.05 {
        return "0.0".into();
    }
    format!("{}{:.1}", if v < 0.0 { "\u{2212}" } else { "+" }, v.abs())
}

/// How long ago, in a few words: "12 min ago", "3 h ago", "9 days ago".
pub fn ago(secs: i64) -> String {
    match secs.max(0) {
        s if s < 90 => "just now".into(),
        s if s < 3600 => format!("{} min ago", s / 60),
        s if s < 2 * 86_400 => format!("{} h ago", s / 3600),
        s => format!("{} days ago", s / 86_400),
    }
}

fn galley(ui: &Ui, text: impl Into<String>, r: crate::theme::Role) -> Arc<egui::Galley> {
    ui.painter().layout_no_wrap(text.into(), r.font(), r.color)
}

/// Which dots of the field stand out.
pub struct Marks<'a> {
    /// The row of the system the ship is in.
    pub here: Option<usize>,
    pub selected: Option<usize>,
    /// The faction pushing hardest, and the rows where it rose.
    pub pushing: Option<(&'a str, Vec<usize>)>,
    /// Rows that are always named when a name fits anywhere near their dot, the most important first.
    pub named: Vec<usize>,
    /// Rows named only where a name sits clear of every other dot.
    pub more: Vec<usize>,
    pub now: i64,
}

/// What the pointer did on the field.
#[derive(Default)]
pub struct FieldOut {
    pub clicked: Option<usize>,
}

/// A dot's radius from the system's population: 3 pt for a hundred thousand, 7.5 for billions.
fn radius(r: &Row) -> f32 {
    let p = r.sys.population.filter(|p| *p > 0).map_or(6.0, |p| (p as f64).log10());
    3.0 + ((p.clamp(5.0, 9.6) - 5.0) / 4.6 * 4.5) as f32
}

/// Dots that share one line, stacked so they don't cover each other: for each dot how far its centre stands above the
/// line's floor, and its radius.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Swarm {
    pub up: Vec<f32>,
    pub radius: Vec<f32>,
    /// The height the rows take.
    pub height: f32,
}

/// Stacks `dots` (each its place across, its radius and how far its rings reach past that) over one floor, `gap`
/// apart: taken left to right, each dot sinks to the lowest height where it and its rings clear every dot already
/// there, so a ringed dot takes only its own room and its neighbours close up around it. When the stack needs more
/// than `room`, the dots shrink (to half at most; their rings keep their width) until it fits. Should even that not
/// fit, the dots over the top are held at the top: the only case where two dots may touch, and never one where a dot
/// leaves the strip.
pub fn swarm(dots: &[(f32, f32, f32)], gap: f32, room: f32) -> Swarm {
    const SCALES: [f32; 4] = [1.0, 0.8, 0.62, 0.5];
    let mut order: Vec<usize> = (0..dots.len()).collect();
    order.sort_by(|a, b| dots[*a].0.total_cmp(&dots[*b].0));
    for (n, scale) in SCALES.iter().enumerate() {
        let rad = |i: usize| (dots[i].1 * scale).max(1.5);
        let reach = |i: usize| rad(i) + dots[i].2;
        let mut up = vec![0.0_f32; dots.len()];
        let mut placed: Vec<usize> = Vec::with_capacity(dots.len());
        let mut height = 0.0_f32;
        for &i in &order {
            // The dots it could touch, and the heights at which it would just clear each: on the floor, or resting on
            // one of them. The lowest of those that clears them all is its place.
            let near: Vec<(f32, f32, f32)> = placed.iter().map(|j| (dots[*j].0 - dots[i].0, up[*j], reach(i) + reach(*j) + gap)).filter(|(dx, _, apart)| dx.abs() < *apart).collect();
            let mut tries: Vec<f32> = std::iter::once(reach(i)).chain(near.iter().map(|(dx, y, apart)| y + (apart * apart - dx * dx).sqrt())).collect();
            tries.sort_by(f32::total_cmp);
            let clear = |y: f32| near.iter().all(|(dx, at, apart)| dx * dx + (y - at) * (y - at) >= apart * apart - 0.01);
            up[i] = tries.iter().copied().find(|y| *y >= reach(i) && clear(*y)).unwrap_or(reach(i));
            height = height.max(up[i] + reach(i));
            placed.push(i);
        }
        if height <= room || n + 1 == SCALES.len() {
            let top = room.max(0.0);
            for (i, y) in up.iter_mut().enumerate() {
                *y = y.min((top - reach(i)).max(top / 2.0));
            }
            return Swarm { up, radius: (0..dots.len()).map(rad).collect(), height: height.min(top) };
        }
    }
    Swarm::default()
}
/// A name that wants a place beside its mark.
#[derive(Debug, Clone, Copy)]
pub struct Want {
    /// The mark's centre, and the radius around it the name stays out of (the dot with its rings).
    pub at: Pos2,
    pub clear: f32,
    /// The name's size as drawn, with its padding.
    pub size: Vec2,
    /// A shorter form's size (the name without its figure), tried where the whole doesn't fit.
    pub short: Option<Vec2>,
    /// Named wherever it fits, even over a plain dot; otherwise only where it covers nothing.
    pub must: bool,
}

/// Where a name went.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placed {
    pub rect: Rect,
    /// The shorter form was the one that fitted.
    pub short: bool,
}

/// The places a name of `size` is tried in around a mark, each clear of the square `off` around its centre: right,
/// left, above, under and the four corners ([`BESIDE`] of them, right beside the mark), then a row and two rows
/// further out, where a thin line ties the name back to its mark.
fn spots(at: Pos2, off: f32, size: Vec2) -> [Pos2; 22] {
    let (w, h) = (size.x, size.y);
    [
        Pos2::new(at.x + off, at.y - h / 2.0),
        Pos2::new(at.x - off - w, at.y - h / 2.0),
        Pos2::new(at.x - w / 2.0, at.y - off - h),
        Pos2::new(at.x - w / 2.0, at.y + off),
        Pos2::new(at.x + off, at.y - off - h),
        Pos2::new(at.x + off, at.y + off),
        Pos2::new(at.x - off - w, at.y - off - h),
        Pos2::new(at.x - off - w, at.y + off),
        Pos2::new(at.x + off, at.y - 1.5 * h - 2.0),
        Pos2::new(at.x + off, at.y + 0.5 * h + 2.0),
        Pos2::new(at.x - off - w, at.y - 1.5 * h - 2.0),
        Pos2::new(at.x - off - w, at.y + 0.5 * h + 2.0),
        Pos2::new(at.x - w / 2.0, at.y - off - 2.0 * h - 2.0),
        Pos2::new(at.x - w / 2.0, at.y + off + h + 2.0),
        Pos2::new(at.x + off, at.y - off - 2.0 * h - 2.0),
        Pos2::new(at.x + off, at.y + off + h + 2.0),
        Pos2::new(at.x - off - w, at.y - off - 2.0 * h - 2.0),
        Pos2::new(at.x - off - w, at.y + off + h + 2.0),
        Pos2::new(at.x + off, at.y - 2.5 * h - 4.0),
        Pos2::new(at.x + off, at.y + 1.5 * h + 4.0),
        Pos2::new(at.x - off - w, at.y - 2.5 * h - 4.0),
        Pos2::new(at.x - off - w, at.y + 1.5 * h + 4.0),
    ]
}

/// The first of [`spots`] are right beside the mark: its four sides and its four corners.
const BESIDE: usize = 8;

/// Places names beside their marks, the first in `wants` first (the field's dots and the map's discs share it). A name
/// never leaves `bounds`, never touches a name placed before it or any of `hard` (markers, rings, the marks that
/// matter, the chart's own words), and never covers the mark it names. A `must` name takes the place that covers the
/// fewest of `soft` (every other mark); any other name is placed only right beside its mark where it covers none, and only
/// `most_extra` of those are. A name that fits nowhere gets `None`: its mark still answers the pointer.
pub fn place_labels(bounds: Rect, wants: &[Want], hard: &[Rect], soft: &[Rect], most_extra: usize) -> Vec<Option<Placed>> {
    let mut taken: Vec<Rect> = Vec::new();
    let mut out = Vec::with_capacity(wants.len());
    let mut extra = 0;
    for w in wants {
        if !w.must && extra >= most_extra {
            out.push(None);
            continue;
        }
        let mut best: Option<(usize, Placed)> = None;
        'sizes: for (short, size) in std::iter::once((false, w.size)).chain(w.short.map(|s| (true, s))) {
            let all = spots(w.at, w.clear + 2.0, size);
            for min in &all[..if w.must { all.len() } else { BESIDE }] {
                let rect = Rect::from_min_size(*min, size);
                if !bounds.contains_rect(rect) || hard.iter().chain(taken.iter()).any(|t| t.intersects(rect)) {
                    continue;
                }
                let covers = soft.iter().filter(|s| s.intersects(rect)).count();
                if best.is_none_or(|(n, _)| covers < n) {
                    best = Some((covers, Placed { rect, short }));
                }
                if covers == 0 {
                    break 'sizes;
                }
            }
        }
        let placed = best.filter(|(covers, _)| w.must || *covers == 0).map(|(_, p)| p);
        if let Some(p) = placed {
            taken.push(p.rect);
            extra += usize::from(!w.must);
        }
        out.push(placed);
    }
    out
}

/// A thin line from a mark to its name, where the name had to sit a row away from it.
pub fn leader(p: &egui::Painter, at: Pos2, clear: f32, name: Rect) {
    let to = name.clamp(at);
    let d = to - at;
    if d.length() > clear + 6.0 {
        p.line_segment([at + d.normalized() * clear, to], Stroke::new(1.0, pal::QUIET_MARK.gamma_multiply(0.6)));
    }
}

/// The field: one dot per system, across by the followed faction's lead over the strongest other, up by its change
/// over the period. Systems without a report at both ends of the period sit in a strip of their own under the plot,
/// stacked so each shows, never on the zero line. While next to no change is known ([`Up::Influence`]: the first
/// days, or a period no report reaches across) up is the faction's influence instead, and the chart says why.
pub fn field(ui: &mut Ui, rect: Rect, b: &Brief, m: &Marks) -> FieldOut {
    let mut out = FieldOut::default();
    let resp = ui.interact(rect, ui.id().with("bgs-field"), Sense::click());
    if !ui.is_rect_visible(rect) || b.rows.is_empty() {
        return out;
    }
    let p = ui.painter_at(rect.expand(1.0));
    let axis = role::AXIS;
    let up = b.up();
    let unknown: Vec<usize> = if up == Up::Change { b.rows.iter().enumerate().filter(|(_, r)| r.change.is_none()).map(|(i, _)| i).collect() } else { Vec::new() };

    // The legend, wrapping when the card is narrow.
    let mut items: Vec<(u8, String)> = vec![(0, "A system, sized by population".into())];
    if let Some((name, _)) = &m.pushing {
        items.push((1, format!("{name} rose here")));
    }
    if !b.conflicts.is_empty() {
        items.push((2, "Conflict".into()));
    }
    if m.here.is_some() {
        items.push((3, "You are here".into()));
    }
    if m.selected.is_some() {
        items.push((5, "Selected".into()));
    }
    if !unknown.is_empty() {
        items.push((4, format!("Change unknown ({})", unknown.len())));
    }
    let (mut lx, mut ly) = (rect.left(), rect.top());
    for (kind, text) in &items {
        let g = galley(ui, text.clone(), role::LABEL);
        let w = 18.0 + g.size().x + 18.0;
        if lx + w - 18.0 > rect.right() && lx > rect.left() {
            lx = rect.left();
            ly += 20.0;
        }
        let c = Pos2::new(lx + 6.0, ly + 9.0);
        match kind {
            0 => {
                p.circle_filled(c, 4.5, pal::DIM.gamma_multiply(0.55));
            }
            1 => {
                p.circle_filled(c, 4.5, RIVAL);
            }
            2 => {
                p.circle_stroke(c, 4.5, Stroke::new(2.0, pal::BAD));
            }
            3 => {
                p.circle_stroke(c, 4.5, Stroke::new(2.0, pal::ACCENT));
            }
            5 => {
                p.circle_filled(c, 2.0, pal::DIM.gamma_multiply(0.8));
                p.circle_stroke(c, 5.0, Stroke::new(1.5, pal::TEXT));
            }
            _ => {
                p.circle_stroke(c, 4.0, Stroke::new(1.0, pal::DIM.gamma_multiply(0.7)));
            }
        }
        p.galley(Pos2::new(lx + 18.0, ly + 9.0 - g.size().y / 2.0), g.clone(), pal::DIM);
        lx += w;
    }
    let mut top = ly + 20.0 + 6.0;
    // Why there is no change to look at, in the chart's own words.
    if up == Up::Influence {
        let look = role::SECONDARY;
        let g = ui.painter().layout(b.no_change_words(), look.font(), look.color, rect.width());
        top += g.size().y + 6.0;
        p.galley(Pos2::new(rect.left(), top - g.size().y - 6.0), g, look.color);
    }
    top += 4.0;

    // Across: the lead, to round tens.
    const TICKS: f32 = 24.0;
    const WORDS: f32 = 22.0;
    const HEAD: f32 = 22.0;
    let (left, right) = (rect.left() + 38.0, rect.right() - 6.0);
    let (mut lo, mut hi) = b.rows.iter().fold((-10.0_f64, 10.0_f64), |(lo, hi), r| (lo.min(r.lead), hi.max(r.lead)));
    lo = (lo / 10.0).floor() * 10.0;
    hi = (hi / 10.0).ceil() * 10.0;
    let x = |lead: f64| left + ((lead - lo) / (hi - lo)) as f32 * (right - left);

    let pushing: &[usize] = m.pushing.as_ref().map_or(&[], |(_, rows)| rows.as_slice());
    let marked = |i: usize| pushing.contains(&i) || b.rows[i].conflict.is_some() || m.here == Some(i) || m.selected == Some(i);
    // How far a dot's rings reach past its radius.
    let ring = |i: usize| {
        let r = &b.rows[i];
        if m.selected == Some(i) {
            10.5
        } else if m.here == Some(i) {
            if r.conflict.is_some() { 7.5 } else { 4.0 }
        } else if r.conflict.is_some() {
            4.0
        } else if pushing.contains(&i) {
            1.5
        } else {
            0.0
        }
    };

    // The systems whose change isn't known, stacked in a strip that grows with them to a third of the chart. A dot
    // takes the room of its rings too, so a conflict's ring never lies over its neighbour.
    let strip = (!unknown.is_empty()).then(|| swarm(&unknown.iter().map(|i| (x(b.rows[*i].lead), radius(&b.rows[*i]), ring(*i))).collect::<Vec<_>>(), 2.0, (rect.height() / 3.0 - HEAD).max(24.0)));
    let strip_h = strip.as_ref().map_or(0.0, |s| HEAD + s.height + 6.0);
    let plot = Rect::from_min_max(Pos2::new(left, top), Pos2::new(right, rect.bottom() - TICKS - strip_h - WORDS));
    if plot.width() < 80.0 || plot.height() < 60.0 {
        return out;
    }

    // Up: the change, the same room either side of zero; or the influence, from 0 at the bottom.
    let most = b.rows.iter().filter_map(|r| r.change).fold(0.0_f64, |a, c| a.max(c.abs()));
    let span = ((most * 1.12 / 2.0).ceil() * 2.0).max(6.0);
    let high = ((b.rows.iter().fold(0.0_f64, |a, r| a.max(r.mine)) / 20.0).ceil() * 20.0).clamp(20.0, 100.0);
    let mid = plot.center().y;
    let y_change = |change: f64| mid - (change / span) as f32 * plot.height() / 2.0;
    let y_influence = |v: f64| plot.bottom() - (v / high) as f32 * plot.height();

    // The words on the plot and under it, which names keep clear of.
    let mut words: Vec<Rect> = Vec::new();
    // Above the zero line a rise, under it a fall: a wash that fades towards the line, so the two halves read at a
    // glance and the middle stays calm.
    if up == Up::Change {
        let wash = |from: f32, c: Color32| {
            let mut mesh = egui::Mesh::default();
            for (pos, ink) in [(Pos2::new(plot.left(), from), c), (Pos2::new(plot.right(), from), c), (Pos2::new(plot.right(), mid), Color32::TRANSPARENT), (Pos2::new(plot.left(), mid), Color32::TRANSPARENT)] {
                mesh.colored_vertex(pos, ink);
            }
            mesh.add_triangle(0, 1, 2);
            mesh.add_triangle(0, 2, 3);
            p.add(egui::Shape::mesh(mesh));
        };
        wash(plot.top(), pal::GOOD.gamma_multiply(0.09));
        wash(plot.bottom(), pal::BAD.gamma_multiply(0.11));
    }
    // The close band: a lead (or a deficit) small enough for a conflict to start.
    let band = Rect::from_min_max(Pos2::new(x(-CLOSE), plot.top()), Pos2::new(x(CLOSE), plot.bottom()));
    p.rect_filled(band, 0.0, pal::TEXT.gamma_multiply(0.04));
    let hair = Stroke::new(1.0, pal::CARD_HI);
    // A tick every 10 points of lead where they stand 44 pt apart or more, else every 20 or 50. A tick's figure stays
    // inside the chart: the first starts at the axis, the last ends at the card's edge.
    let step = [10.0, 20.0, 50.0].into_iter().find(|s| plot.width() / ((hi - lo) / s) as f32 >= 44.0).unwrap_or(50.0);
    let mut t = (lo / step).ceil() * step;
    while t <= hi + 0.01 {
        let px = x(t);
        if t.abs() > 0.01 {
            p.vline(px, plot.y_range(), hair);
        }
        let g = galley(ui, if t.abs() < 0.01 { "0".to_string() } else { format!("{}{:.0}", if t < 0.0 { "\u{2212}" } else { "+" }, t.abs()) }, axis);
        let gx = (px - g.size().x / 2.0).clamp(plot.left(), (rect.right() - g.size().x).max(plot.left()));
        p.galley(Pos2::new(gx, plot.bottom() + 6.0), g, axis.color);
        t += step;
    }
    words.push(Rect::from_min_max(Pos2::new(rect.left(), plot.bottom() + 1.0), Pos2::new(rect.right(), plot.bottom() + TICKS)));
    p.vline(x(0.0), plot.y_range(), Stroke::new(1.0, pal::data::BASELINE));
    // The figures up the side. The lowest sits on its line and the highest hangs from it, so neither leaves the plot's
    // height and the lowest doesn't meet the first figure of the axis under it.
    let side = |v: f64, py: f32, text: String, end: i8| {
        p.hline(plot.x_range(), py, if v == 0.0 { Stroke::new(1.0, pal::data::BASELINE) } else { hair });
        let anchor = match end {
            -1 => Align2::RIGHT_BOTTOM,
            1 => Align2::RIGHT_TOP,
            _ => Align2::RIGHT_CENTER,
        };
        p.text(Pos2::new(plot.left() - 8.0, py), anchor, text, axis.font(), axis.color);
    };
    match up {
        Up::Change => {
            for (n, v) in [-span, -span / 2.0, 0.0, span / 2.0, span].into_iter().enumerate() {
                let text = if v == 0.0 { "0".to_string() } else { format!("{}{:.0}", if v < 0.0 { "\u{2212}" } else { "+" }, v.abs()) };
                side(v, y_change(v), text, [-1, 0, 0, 0, 1][n]);
            }
            words.push(p.text(Pos2::new(plot.left() + 8.0, plot.top() + 6.0), Align2::LEFT_TOP, "Rose, points", axis.font(), axis.color));
            words.push(p.text(Pos2::new(plot.left() + 8.0, plot.bottom() - 6.0), Align2::LEFT_BOTTOM, "Fell", axis.font(), axis.color));
        }
        Up::Influence => {
            let by = if high > 60.0 { 20.0 } else { 10.0 };
            let mut v = 0.0;
            while v <= high + 0.01 {
                side(v, y_influence(v), format!("{v:.0}"), if v == 0.0 { -1 } else if v + by > high + 0.01 { 1 } else { 0 });
                v += by;
            }
            words.push(p.text(Pos2::new(plot.left() + 8.0, plot.top() + 6.0), Align2::LEFT_TOP, "Your influence, %", axis.font(), axis.color));
        }
    }
    words.push(p.text(Pos2::new(band.center().x, plot.top() + 6.0), Align2::CENTER_TOP, "Close", axis.font(), axis.color));
    let under = plot.bottom() + TICKS + strip_h + 4.0;
    p.text(Pos2::new(plot.left(), under), Align2::LEFT_TOP, "\u{2190} Behind the strongest other", axis.font(), axis.color);
    p.text(Pos2::new(plot.right(), under), Align2::RIGHT_TOP, "Lead, points \u{2192}", axis.font(), axis.color);

    // Where each dot goes, and how big it is (the strip's dots shrink when it is crowded).
    let mut at: Vec<Pos2> = b.rows.iter().map(|r| Pos2::new(x(r.lead), match up {
        Up::Change => y_change(r.change.unwrap_or(0.0).clamp(-span, span)),
        Up::Influence => y_influence(r.mine.clamp(0.0, high)),
    })).collect();
    let mut rad: Vec<f32> = b.rows.iter().map(radius).collect();
    if let Some(s) = &strip {
        let line = plot.bottom() + TICKS;
        p.hline(plot.x_range(), line, hair);
        let text = if plot.width() >= 560.0 { format!("Change unknown ({}): no report at both ends of the period, so these have no height", unknown.len()) } else { format!("Change unknown ({})", unknown.len()) };
        words.push(p.text(Pos2::new(plot.left(), line + 4.0), Align2::LEFT_TOP, text, axis.font(), axis.color));
        let floor = line + HEAD + s.height + 2.0;
        for (k, &i) in unknown.iter().enumerate() {
            at[i].y = floor - s.up[k];
            rad[i] = s.radius[k];
        }
    }

    // The dot under the pointer.
    let hovered = resp.hover_pos().and_then(|pos| at.iter().enumerate().map(|(i, c)| (i, c.distance(pos))).filter(|(i, d)| *d < rad[*i] + 7.0).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(i, _)| i));
    if resp.clicked() {
        out.clicked = hovered;
    }

    let quiet = pal::DIM.gamma_multiply(0.42);
    for (i, r) in b.rows.iter().enumerate() {
        if marked(i) {
            continue;
        }
        if up == Up::Change && r.change.is_none() {
            p.circle_stroke(at[i], rad[i] - 0.5, Stroke::new(1.0, pal::DIM.gamma_multiply(0.5)));
        } else {
            p.circle_filled(at[i], rad[i], quiet);
        }
    }
    for (i, r) in b.rows.iter().enumerate() {
        if !marked(i) {
            continue;
        }
        let (c, rd) = (at[i], rad[i]);
        if pushing.contains(&i) {
            p.circle_filled(c, rd + 7.0, RIVAL.gamma_multiply(0.14));
            p.circle_filled(c, rd + 1.5, pal::CARD);
            p.circle_filled(c, rd, RIVAL);
        } else {
            p.circle_filled(c, rd + 1.5, pal::CARD);
            p.circle_filled(c, rd, pal::DIM.gamma_multiply(0.8));
        }
        if r.conflict.is_some() {
            p.circle_filled(c, rd + 9.0, pal::BAD.gamma_multiply(0.10));
            p.circle_stroke(c, rd + 3.0, Stroke::new(2.0, pal::BAD));
        }
        if m.here == Some(i) {
            p.circle_stroke(c, rd + if r.conflict.is_some() { 6.5 } else { 3.0 }, Stroke::new(2.0, pal::ACCENT));
        }
        if m.selected == Some(i) {
            p.circle_stroke(c, rd + 9.5, Stroke::new(1.5, pal::TEXT));
        }
    }
    if let Some(i) = hovered {
        p.circle_stroke(at[i], rad[i] + 4.0, Stroke::new(1.5, pal::TEXT));
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    // Names: the selected system, where you are, what needs you, then the rest where a name covers nothing. Each sits
    // beside its dot clear of every other name, of the rings and of the chart's own words; one that fits nowhere is
    // left out, and its dot still says its name under the pointer.
    const PAD: Vec2 = Vec2::new(3.0, 1.0);
    let mut order: Vec<(usize, bool)> = Vec::new();
    for (i, must) in m.selected.iter().chain(m.here.iter()).chain(m.named.iter()).map(|i| (*i, true)).chain(m.more.iter().map(|i| (*i, false))) {
        if i < b.rows.len() && order.iter().all(|(j, _)| *j != i) && (!must || order.len() < 16) {
            order.push((i, must));
        }
    }
    let galleys: Vec<Arc<egui::Galley>> = order.iter().map(|(i, _)| galley(ui, short(&b.rows[*i].sys.name, 26), if m.selected == Some(*i) || b.rows[*i].conflict.is_some() { role::LABEL.semibold().with_color(pal::TEXT) } else { role::LABEL.with_color(pal::TEXT) })).collect();
    let wants: Vec<Want> = order.iter().zip(&galleys).map(|((i, must), g)| Want { at: at[*i], clear: rad[*i] + ring(*i) + 2.0, size: g.size() + 2.0 * PAD, short: None, must: *must }).collect();
    let square = |i: usize, extra: f32| Rect::from_center_size(at[i], Vec2::splat(2.0 * (rad[i] + extra)));
    let hard: Vec<Rect> = words.iter().copied().chain((0..b.rows.len()).filter(|i| marked(*i)).map(|i| square(i, ring(i)))).collect();
    let soft: Vec<Rect> = (0..b.rows.len()).map(|i| square(i, 0.0)).collect();
    let bounds = Rect::from_min_max(Pos2::new(plot.left() + 2.0, plot.top()), Pos2::new(rect.right(), plot.bottom() + TICKS + strip_h));
    for (((i, _), g), placed) in order.iter().zip(&galleys).zip(place_labels(bounds, &wants, &hard, &soft, 8)) {
        let Some(placed) = placed else { continue };
        leader(&p, at[*i], rad[*i] + ring(*i), placed.rect);
        p.rect_filled(placed.rect, corner::CHIP, pal::CARD.gamma_multiply(0.9));
        p.galley(placed.rect.min + PAD, g.clone(), pal::TEXT);
    }

    if let Some(i) = hovered {
        let r = &b.rows[i];
        tip(ui, resp.id, at[i], &r.sys.name, &hover_lines(b, r, m.now));
    }
    let what = match up {
        Up::Change => "lead and change",
        Up::Influence => "lead and influence",
    };
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Other, true, format!("{} systems by {what}; the table of all systems lists them", b.rows.len())));
    out
}

/// A name cut to `max` characters with an ellipsis in the middle, so a sector name keeps its end.
pub fn short(name: &str, max: usize) -> String {
    let n = name.chars().count();
    if n <= max {
        return name.to_string();
    }
    let keep = max.saturating_sub(1);
    let (head, tail) = (keep * 3 / 5, keep - keep * 3 / 5);
    format!("{}\u{2026}{}", name.chars().take(head).collect::<String>().trim_end(), name.chars().skip(n - tail).collect::<String>().trim_start())
}

/// What hovering a system's mark says (the field's dot, the map's disc): the followed faction's standing, the
/// strongest other, the change over the period or that it isn't known, and how old the report is.
pub fn hover_lines(b: &Brief, r: &Row, now: i64) -> Vec<String> {
    let mut lines = vec![format!("{} {:.1}%, {} the strongest other", b.faction, r.mine, if r.lead >= 0.0 { format!("{:.1} ahead of", r.lead) } else { format!("{:.1} behind", r.lead.abs()) })];
    if !r.other.is_empty() {
        lines.push(format!("{} {:.1}%{}", r.other, r.other_influence, r.other_change.map_or(String::new(), |c| format!(" ({})", signed(c)))));
    }
    lines.push(match r.change {
        Some(c) => format!("{} over {}", signed(c), b.span().to_lowercase()),
        None if b.has_history => "No report at both ends of the period: its change isn\u{2019}t known".into(),
        None => "Nothing kept before today".into(),
    });
    lines.push(format!("Reported {}{}", ago(now - r.sys.updated_unix), if r.sys.own_report { " by your own journal" } else { "" }));
    lines
}

/// A tooltip beside a mark, on a popover's surface: its title, then its lines.
pub fn tip(ui: &Ui, id: egui::Id, at: Pos2, title: &str, lines: &[String]) {
    let pad = Vec2::new(12.0, 9.0);
    let head = galley(ui, title, role::LABEL.semibold().with_color(pal::TEXT));
    let rows: Vec<Arc<egui::Galley>> = lines.iter().map(|l| galley(ui, l.clone(), role::SECONDARY)).collect();
    let w = rows.iter().map(|g| g.size().x).fold(head.size().x, f32::max) + 2.0 * pad.x;
    let h = head.size().y + rows.iter().map(|g| g.size().y + 3.0).sum::<f32>() + 2.0 * pad.y + 2.0;
    let screen = ui.ctx().content_rect().shrink(4.0);
    let mut min = Pos2::new(at.x + 16.0, at.y - h / 2.0);
    if min.x + w > screen.right() {
        min.x = at.x - 16.0 - w;
    }
    let min = Pos2::new(min.x.clamp(screen.left(), (screen.right() - w).max(screen.left())), min.y.clamp(screen.top(), (screen.bottom() - h).max(screen.top())));
    let r = Rect::from_min_size(min, Vec2::new(w, h));
    let p = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, id.with("tip")));
    p.add(ui.style().visuals.popup_shadow.as_shape(r, corner::CALLOUT));
    p.rect_filled(r, corner::CALLOUT, pal::CARD_HI);
    let mut y = r.top() + pad.y;
    p.galley(Pos2::new(r.left() + pad.x, y), head.clone(), pal::TEXT);
    y += head.size().y + 5.0;
    for g in rows {
        p.galley(Pos2::new(r.left() + pad.x, y), g.clone(), pal::DIM);
        y += g.size().y + 3.0;
    }
}

/// A faction then and now on one track from 0 to `most` percent, with the followed faction's place on the same track:
/// a hollow dot where the rival stood, a line to the filled dot where it stands, and the followed faction as an accent
/// dot ("you").
pub fn track(ui: &mut Ui, size: Vec2, range: (f64, f64), then: Option<f64>, now: f64, me: f64) -> Response {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let (l, r, y) = (rect.left() + 8.0, rect.right() - 8.0, rect.center().y);
        let x = |v: f64| l + ((v - range.0) / (range.1 - range.0).max(1.0)).clamp(0.0, 1.0) as f32 * (r - l);
        p.hline(l..=r, y, Stroke::new(2.0, pal::CARD_HI));
        if let Some(then) = then {
            p.line_segment([Pos2::new(x(then), y), Pos2::new(x(now), y)], Stroke::new(2.0, RIVAL));
            p.circle_filled(Pos2::new(x(then), y), 4.0, pal::CARD);
            p.circle_stroke(Pos2::new(x(then), y), 3.5, Stroke::new(1.5, RIVAL));
        }
        p.circle_filled(Pos2::new(x(now), y), 6.5, pal::CARD);
        p.circle_filled(Pos2::new(x(now), y), 5.0, RIVAL);
        // The followed faction as a tick, so it shows even where the two stand on the same spot.
        let tick = Rect::from_center_size(Pos2::new(x(me), y), Vec2::new(3.0, 18.0));
        p.rect_filled(tick.expand(1.5), corner::CHIP, pal::CARD);
        p.rect_filled(tick, corner::ROUND, pal::ACCENT);
    }
    resp
}

/// The key to [`track`], for a card's title row.
pub fn track_key(ui: &mut Ui) {
    let parts = [(0u8, "then"), (1, "now"), (2, "you")];
    let galleys: Vec<Arc<egui::Galley>> = parts.iter().map(|(_, t)| galley(ui, *t, role::LABEL)).collect();
    let w: f32 = galleys.iter().map(|g| 14.0 + g.size().x + 12.0).sum::<f32>() - 12.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 20.0), Sense::hover());
    let p = ui.painter();
    let mut x = rect.left();
    for ((kind, _), g) in parts.iter().zip(galleys) {
        let c = Pos2::new(x + 5.0, rect.center().y);
        match kind {
            0 => {
                p.circle_stroke(c, 3.5, Stroke::new(1.5, RIVAL));
            }
            1 => {
                p.circle_filled(c, 4.5, RIVAL);
            }
            _ => {
                p.rect_filled(Rect::from_center_size(c, Vec2::new(3.0, 14.0)), corner::ROUND, pal::ACCENT);
            }
        }
        p.galley(Pos2::new(x + 14.0, rect.center().y - g.size().y / 2.0), g.clone(), pal::DIM);
        x += 14.0 + g.size().x + 12.0;
    }
}

/// A trend over the kept ticks, oldest at the left: a thin line that breaks where no report was kept, its newest
/// point as a dot.
pub fn spark(ui: &mut Ui, size: Vec2, history: &[Option<f64>], color: Color32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    let known: Vec<f64> = history.iter().flatten().copied().collect();
    if !ui.is_rect_visible(rect) || known.len() < 2 {
        return resp;
    }
    let p = ui.painter();
    let (lo, hi) = known.iter().fold((f64::MAX, f64::MIN), |(lo, hi), v| (lo.min(*v), hi.max(*v)));
    let span = (hi - lo).max(2.0);
    let centre = (hi + lo) / 2.0;
    let n = history.len().max(2);
    let inner = rect.shrink2(Vec2::new(4.0, 4.0));
    let at = |i: usize, v: f64| Pos2::new(inner.right() - i as f32 / (n - 1) as f32 * inner.width(), inner.center().y - ((v - centre) / span) as f32 * inner.height());
    let mut last: Option<Pos2> = None;
    for (i, v) in history.iter().enumerate() {
        match v {
            Some(v) => {
                let pos = at(i, *v);
                if let Some(prev) = last {
                    p.line_segment([prev, pos], Stroke::new(1.5, color));
                }
                last = Some(pos);
            }
            None => last = None,
        }
    }
    if let Some((i, v)) = history.iter().enumerate().find_map(|(i, v)| v.map(|v| (i, v))) {
        p.circle_filled(at(i, v), 2.5, pal::TEXT);
    }
    resp
}

/// A conflict's days: a filled dot for each day won, a ring for each day lost, in the order they went when
/// `order` knows it (true = won), and faint dots for the days still to come. A conflict runs to four days of seven.
pub fn days(ui: &mut Ui, won: (u32, u32), order: &[bool]) -> Response {
    const SLOTS: usize = 7;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(SLOTS as f32 * 18.0 - 6.0, 14.0), Sense::hover());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let played = (won.0 + won.1) as usize;
        let seq: Vec<bool> = if order.len() == played { order.to_vec() } else { (0..played).map(|i| i < won.0 as usize).collect() };
        for i in 0..SLOTS {
            let c = Pos2::new(rect.left() + 6.0 + i as f32 * 18.0, rect.center().y);
            match seq.get(i) {
                Some(true) => {
                    p.circle_filled(c, 6.0, pal::TEXT);
                }
                Some(false) => {
                    p.circle_stroke(c, 5.0, Stroke::new(2.0, pal::DIM));
                }
                None => {
                    p.circle_filled(c, 2.5, pal::CONTROL);
                }
            }
        }
    }
    resp
}

/// Parts of a whole as one rounded bar, 2 pt between the parts.
pub fn share(ui: &mut Ui, parts: &[(f64, Color32)], height: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());
    let total: f64 = parts.iter().map(|p| p.0).sum();
    if ui.is_rect_visible(rect) && total > 0.0 {
        let p = ui.painter().with_clip_rect(rect);
        p.rect_filled(rect, corner::CHIP, pal::CARD_HI);
        let shown: Vec<&(f64, Color32)> = parts.iter().filter(|p| p.0 > 0.0).collect();
        let room = rect.width() - 2.0 * shown.len().saturating_sub(1) as f32;
        let mut x = rect.left();
        for (n, (v, c)) in shown.iter().enumerate() {
            let w = (*v / total) as f32 * room;
            let (first, last) = (n == 0, n + 1 == shown.len());
            let r = egui::CornerRadius { nw: if first { 6 } else { 0 }, sw: if first { 6 } else { 0 }, ne: if last { 6 } else { 0 }, se: if last { 6 } else { 0 } };
            p.rect_filled(Rect::from_min_size(Pos2::new(x, rect.top()), Vec2::new(w, height)), r, *c);
            x += w + 2.0;
        }
    }
    resp
}

/// A faction's influence as a thin bar across the room, of 100%.
pub fn influence_bar(ui: &mut Ui, percent: f64, color: Color32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 4.0), Sense::hover());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        p.rect_filled(rect, corner::ROUND, pal::CARD_HI);
        let w = ((percent / 100.0).clamp(0.0, 1.0) as f32 * rect.width()).max(4.0);
        p.rect_filled(Rect::from_min_size(rect.min, Vec2::new(w, rect.height())), corner::ROUND, color);
    }
    resp
}

/// A numbered disc, for the order of a list.
pub fn number(ui: &mut Ui, n: usize) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::hover());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        p.circle_filled(rect.center(), 12.0, pal::CARD_HI);
        p.text(rect.center(), Align2::CENTER_CENTER, n.to_string(), role::LABEL.semibold().tabular().font(), pal::TEXT);
    }
    resp
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_name_keeps_both_ends() {
        assert_eq!(short("Novana", 26), "Novana");
        let s = short("Lyncis Sector KM-W c1-10 extra long", 20);
        assert!(s.chars().count() <= 20, "{s}");
        assert!(s.starts_with("Lyncis") && s.ends_with("long"), "{s}");
    }

    #[test]
    fn changes_read_with_a_sign() {
        assert_eq!(signed(4.56), "+4.6");
        assert_eq!(signed(-4.56), "\u{2212}4.6");
        assert_eq!(signed(0.0), "0.0", "no change has no sign");
        assert_eq!(signed(-0.04), "0.0");
        assert_eq!(signed(0.05), "+0.1");
        assert_eq!(ago(40), "just now");
        assert_eq!(ago(3 * 3600 + 5), "3 h ago");
        assert_eq!(ago(9 * 86_400), "9 days ago");
    }

    /// Dots made the same way on every run: across 0 to `width`, radius 3 to 7.5, every ninth with a ring 4 wide.
    fn dots(n: usize, width: f32) -> Vec<(f32, f32, f32)> {
        let mut seed = 12_345_u32;
        let mut next = move || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as f32 / 16_777_216.0
        };
        (0..n).map(|i| (next() * width, 3.0 + next() * 4.5, if i % 9 == 4 { 4.0 } else { 0.0 })).collect()
    }

    #[test]
    fn stacked_dots_never_overlap() {
        // 178 systems on one line 1,200 pt wide (a tester's first day), and 90 on a narrow card: no two touch.
        for (n, width) in [(178, 1200.0), (90, 420.0), (1, 300.0), (0, 300.0)] {
            let d = dots(n, width);
            let s = swarm(&d, 2.0, 10_000.0);
            assert_eq!((s.up.len(), s.radius.len()), (n, n));
            for i in 0..n {
                assert_eq!(s.radius[i], d[i].1, "with room, every dot keeps its size");
                assert!(s.up[i] >= s.radius[i] + d[i].2 && s.up[i] + s.radius[i] + d[i].2 <= s.height + 0.01, "inside the strip, rings and all");
                for j in 0..i {
                    let apart = Pos2::new(d[i].0, s.up[i]).distance(Pos2::new(d[j].0, s.up[j]));
                    assert!(apart >= s.radius[i] + d[i].2 + s.radius[j] + d[j].2, "{i} and {j}: {apart}");
                }
            }
        }
        // The same place 40 times: one above another, 2 apart.
        let pile: Vec<(f32, f32, f32)> = (0..40).map(|_| (100.0, 4.0, 0.0)).collect();
        let s = swarm(&pile, 2.0, 10_000.0);
        assert!((s.height - (40.0 * 8.0 + 39.0 * 2.0)).abs() < 0.01, "{}", s.height);
        // Far apart: all on the floor.
        let row: Vec<(f32, f32, f32)> = (0..10).map(|i| (i as f32 * 40.0, 4.0, 0.0)).collect();
        assert_eq!(swarm(&row, 2.0, 10_000.0).height, 8.0);
    }

    /// A ring (a conflict, the selected system) takes its own room and no more: the other dots keep their size, and
    /// the strip grows by no more than the ringed dot's own height. Clicking a dot in the strip must not reshuffle it.
    #[test]
    fn one_ringed_dot_does_not_spread_the_strip() {
        let plain: Vec<(f32, f32, f32)> = dots(200, 900.0).into_iter().map(|(x, r, _)| (x, r, 0.0)).collect();
        let before = swarm(&plain, 2.0, 400.0);
        let mut ringed = plain.clone();
        ringed[77].2 = 10.5;
        let after = swarm(&ringed, 2.0, 400.0);
        assert_eq!(after.radius, before.radius, "nobody shrinks for one ring");
        assert!(after.height <= before.height + 2.0 * (ringed[77].1 + 10.5) + 2.0, "{} after {}", after.height, before.height);
        // To the left of the ringed dot nothing moves at all (dots are placed left to right).
        for i in 0..200 {
            if plain[i].0 < plain[77].0 - 40.0 {
                assert_eq!(after.up[i], before.up[i], "{i}");
            }
        }
    }

    #[test]
    fn a_crowded_strip_shrinks_its_dots_and_keeps_them_inside() {
        let d = dots(178, 600.0);
        let free = swarm(&d, 2.0, 10_000.0);
        // Room for a little less than the rows need: the dots shrink, and still none overlaps.
        let tight = swarm(&d, 2.0, free.height * 0.7);
        assert!(tight.height <= free.height * 0.7 + 0.01, "{} in {}", tight.height, free.height * 0.7);
        assert!(tight.radius.iter().zip(&d).all(|(r, d)| *r < d.1 && *r >= 1.5));
        for i in 0..d.len() {
            for j in 0..i {
                assert!(Pos2::new(d[i].0, tight.up[i]).distance(Pos2::new(d[j].0, tight.up[j])) >= tight.radius[i] + d[i].2 + tight.radius[j] + d[j].2, "a ring keeps its width when its dot shrinks");
            }
        }
        // No room at all for them: they fold onto the rows there are, and none leaves the strip.
        let none = swarm(&d, 2.0, 30.0);
        assert!(none.height <= 30.0);
        assert!(none.up.iter().zip(&none.radius).zip(&d).all(|((up, r), d)| *up - *r - d.2 >= -0.01 && *up + *r + d.2 <= none.height + 0.01));
    }

    #[test]
    fn names_never_overlap_each_other_or_a_marker() {
        let bounds = Rect::from_min_size(Pos2::ZERO, Vec2::new(900.0, 420.0));
        // Eight conflicts within a few points of each other (a tester's first day), then 170 more systems around.
        let d = dots(178, 900.0);
        let at: Vec<Pos2> = d.iter().enumerate().map(|(i, (x, r, _))| if i < 8 { Pos2::new(300.0 + i as f32 * 11.0, 200.0 + (i % 3) as f32 * 9.0) } else { Pos2::new(*x, 20.0 + r * 50.0) }).collect();
        let soft: Vec<Rect> = at.iter().zip(&d).map(|(c, (_, r, _))| Rect::from_center_size(*c, Vec2::splat(2.0 * r))).collect();
        // Markers: a ring around each of the eight, a numbered disc beside the first four, and a corner of the chart.
        let mut hard: Vec<Rect> = (0..8).map(|i| Rect::from_center_size(at[i], Vec2::splat(2.0 * (d[i].1 + 4.0)))).collect();
        hard.extend((0..4).map(|i| Rect::from_center_size(at[i] + Vec2::new(-12.0, -12.0), Vec2::splat(18.0))));
        hard.push(Rect::from_min_size(Pos2::new(750.0, 0.0), Vec2::new(150.0, 52.0)));
        let wants: Vec<Want> = (0..178).map(|i| Want { at: at[i], clear: d[i].1 + if i < 8 { 6.0 } else { 2.0 }, size: Vec2::new(60.0 + (i % 7) as f32 * 22.0, 18.0), short: (i < 8).then_some(Vec2::new(60.0, 18.0)), must: i < 20 }).collect();
        let placed = place_labels(bounds, &wants, &hard, &soft, 30);
        let rects: Vec<(usize, Rect)> = placed.iter().enumerate().filter_map(|(i, p)| p.map(|p| (i, p.rect))).collect();
        assert!(placed[..8].iter().filter(|p| p.is_some()).count() >= 6, "most of what matters is named: {:?}", &placed[..8]);
        assert!(rects.iter().filter(|(i, _)| *i >= 20).count() <= 30, "no more extras than asked");
        for (n, (i, r)) in rects.iter().enumerate() {
            assert!(bounds.contains_rect(*r), "{i} inside the chart");
            assert!(hard.iter().all(|h| !h.intersects(*r)), "{i} clear of every marker");
            assert!(!r.intersects(Rect::from_center_size(at[*i], Vec2::splat(2.0 * wants[*i].clear))), "{i} clear of its own dot");
            assert!(rects[..n].iter().all(|(_, o)| !o.intersects(*r)), "{i} clear of every other name");
            if *i >= 20 {
                assert!(soft.iter().all(|s| !s.intersects(*r)), "{i}: a name that needn't be there covers no dot");
            }
        }
        // Nowhere to go: no name, not a name on top of something.
        let walled = place_labels(Rect::from_min_size(Pos2::ZERO, Vec2::new(40.0, 20.0)), &wants[..3], &hard, &soft, 30);
        assert!(walled.iter().all(Option::is_none));
    }
}
