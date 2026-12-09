//! What BGS & Powerplay › Faction draws with the painter: the field (every system as a dot, its lead against its
//! change), and the small marks its cards use (a then-and-now track, a trend line, a conflict's days, a share bar).
//! They follow docs/DESIGN.md › Charts: thin marks, a quiet frame, labels on the few points that matter; the page's
//! table of all systems is the field's table view.

use crate::pages::bgs_brief::{Brief, CLOSE, Row};
use crate::theme::{corner, pal, role};
use egui::{Align2, Color32, Pos2, Rect, Response, Sense, Stroke, Ui, Vec2};
use std::sync::Arc;

/// The colour of a faction that is pushing (the first data colour: it is a series, not a status).
pub const RIVAL: Color32 = pal::data::SERIES[0];

/// "+4.6" or "−4.6": a change in points with a real minus sign.
pub fn signed(v: f64) -> String {
    format!("{}{:.1}", if v < -0.049 { "\u{2212}" } else { "+" }, v.abs())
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
    /// Rows to name, the most important first; a name that would cover another is left out.
    pub named: Vec<usize>,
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

/// The field: one dot per system, across by the followed faction's lead over the strongest other, up by its change
/// over the period. Systems without a report at both ends of the period sit in a strip of their own under the plot,
/// never on the zero line; before any history is kept the dots only stack, since nothing can have changed.
pub fn field(ui: &mut Ui, rect: Rect, b: &Brief, m: &Marks) -> FieldOut {
    let mut out = FieldOut::default();
    let resp = ui.interact(rect, ui.id().with("bgs-field"), Sense::click());
    if !ui.is_rect_visible(rect) || b.rows.is_empty() {
        return out;
    }
    let p = ui.painter_at(rect.expand(1.0));
    let axis = role::AXIS;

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
    let unknown: Vec<usize> = if b.has_history { b.rows.iter().enumerate().filter(|(_, r)| r.change.is_none()).map(|(i, _)| i).collect() } else { Vec::new() };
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
            _ => {
                p.circle_stroke(c, 4.0, Stroke::new(1.0, pal::DIM.gamma_multiply(0.7)));
            }
        }
        p.galley(Pos2::new(lx + 18.0, ly + 9.0 - g.size().y / 2.0), g.clone(), pal::DIM);
        lx += w;
    }
    let legend_h = ly - rect.top() + 20.0 + 10.0;

    let strip_h = if unknown.is_empty() { 0.0 } else { 46.0 };
    let plot = Rect::from_min_max(Pos2::new(rect.left() + 38.0, rect.top() + legend_h), Pos2::new(rect.right() - 6.0, rect.bottom() - 40.0 - strip_h));
    if plot.width() < 80.0 || plot.height() < 60.0 {
        return out;
    }

    // Across: the lead, to round tens. Up: the change, the same room either side of zero.
    let (mut lo, mut hi) = b.rows.iter().fold((-10.0_f64, 10.0_f64), |(lo, hi), r| (lo.min(r.lead), hi.max(r.lead)));
    lo = (lo / 10.0).floor() * 10.0;
    hi = (hi / 10.0).ceil() * 10.0;
    let most = b.rows.iter().filter_map(|r| r.change).fold(0.0_f64, |a, c| a.max(c.abs()));
    let top = ((most * 1.12 / 2.0).ceil() * 2.0).max(6.0);
    let x = |lead: f64| plot.left() + ((lead - lo) / (hi - lo)) as f32 * plot.width();
    let mid = plot.center().y;
    let y = |change: f64| mid - (change / top) as f32 * plot.height() / 2.0;

    // Above the zero line a rise, under it a fall: a wash that fades towards the line, so the two halves read at a
    // glance and the middle stays calm.
    if b.has_history {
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
    let step = if hi - lo > 90.0 { 20.0 } else { 10.0 };
    let mut t = (lo / step).ceil() * step;
    while t <= hi + 0.01 {
        let px = x(t);
        if t.abs() > 0.01 {
            p.vline(px, plot.y_range(), hair);
        }
        let label = if t.abs() < 0.01 { "0".to_string() } else { format!("{}{:.0}", if t < 0.0 { "\u{2212}" } else { "+" }, t.abs()) };
        // Under its line, but inside the card: the last one ("+40") was cut by the card's edge.
        let g = p.layout_no_wrap(label, axis.font(), axis.color);
        let half = g.size().x / 2.0;
        p.galley(Pos2::new(px.clamp(rect.left() + half, rect.right() - half) - half, plot.bottom() + 6.0), g, axis.color);
        t += step;
    }
    p.vline(x(0.0), plot.y_range(), Stroke::new(1.0, pal::data::BASELINE));
    if b.has_history {
        for v in [-top, -top / 2.0, 0.0, top / 2.0, top] {
            let py = y(v);
            p.hline(plot.x_range(), py, if v == 0.0 { Stroke::new(1.0, pal::data::BASELINE) } else { hair });
            let label = if v == 0.0 { "0".to_string() } else { format!("{}{:.0}", if v < 0.0 { "\u{2212}" } else { "+" }, v.abs()) };
            p.text(Pos2::new(plot.left() - 8.0, py), Align2::RIGHT_CENTER, label, axis.font(), axis.color);
        }
        p.text(Pos2::new(plot.left() + 8.0, plot.top() + 6.0), Align2::LEFT_TOP, "Rose", axis.font(), axis.color);
        p.text(Pos2::new(plot.left() + 8.0, plot.bottom() - 6.0), Align2::LEFT_BOTTOM, "Fell", axis.font(), axis.color);
    } else {
        p.hline(plot.x_range(), plot.bottom(), Stroke::new(1.0, pal::data::BASELINE));
    }
    p.text(Pos2::new(band.center().x, plot.top() + 6.0), Align2::CENTER_TOP, "Close", axis.font(), axis.color);
    let under = plot.bottom() + 24.0 + strip_h;
    p.text(Pos2::new(plot.left(), under), Align2::LEFT_TOP, "\u{2190} Behind the strongest other", axis.font(), axis.color);
    p.text(Pos2::new(plot.right(), under), Align2::RIGHT_TOP, "Lead, points \u{2192}", axis.font(), axis.color);

    // Where each dot goes.
    let mut at: Vec<Pos2> = Vec::with_capacity(b.rows.len());
    if b.has_history {
        let strip_mid = plot.bottom() + 24.0 + strip_h / 2.0 + 4.0;
        for (i, r) in b.rows.iter().enumerate() {
            at.push(match r.change {
                Some(c) => Pos2::new(x(r.lead), y(c.clamp(-top, top))),
                // A steady scatter inside the strip, from the system's id: the height means nothing there.
                None => Pos2::new(x(r.lead), strip_mid + ((r.sys.id64.wrapping_mul(2_654_435_761).wrapping_add(i as u64) % 17) as f32 - 8.0)),
            });
        }
        if !unknown.is_empty() {
            let line = plot.bottom() + 24.0;
            p.hline(plot.x_range(), line, hair);
        }
    } else {
        // Nothing has changed yet: the dots stack from the baseline, a column per few points of lead.
        let mut columns: std::collections::BTreeMap<i32, f32> = std::collections::BTreeMap::new();
        for r in &b.rows {
            let px = x(r.lead);
            let col = (px / 9.0).round() as i32;
            let h = columns.entry(col).or_insert(0.0);
            let rad = radius(r);
            *h += rad + 1.5;
            at.push(Pos2::new(col as f32 * 9.0, (plot.bottom() - *h).max(plot.top() + rad)));
            *h += rad + 1.5;
        }
    }

    // The dot under the pointer.
    let hovered = resp.hover_pos().and_then(|pos| at.iter().enumerate().map(|(i, c)| (i, c.distance(pos))).filter(|(i, d)| *d < radius(&b.rows[*i]) + 7.0).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(i, _)| i));
    if resp.clicked() {
        out.clicked = hovered;
    }

    let pushing: &[usize] = m.pushing.as_ref().map_or(&[], |(_, rows)| rows.as_slice());
    let quiet = pal::DIM.gamma_multiply(0.42);
    for (i, r) in b.rows.iter().enumerate() {
        if pushing.contains(&i) || r.conflict.is_some() || m.here == Some(i) || m.selected == Some(i) {
            continue;
        }
        if b.has_history && r.change.is_none() {
            p.circle_stroke(at[i], radius(r) - 0.5, Stroke::new(1.0, pal::DIM.gamma_multiply(0.5)));
        } else {
            p.circle_filled(at[i], radius(r), quiet);
        }
    }
    for (i, r) in b.rows.iter().enumerate() {
        let (c, rad) = (at[i], radius(r));
        let rising = pushing.contains(&i);
        if !(rising || r.conflict.is_some() || m.here == Some(i) || m.selected == Some(i)) {
            continue;
        }
        if rising {
            p.circle_filled(c, rad + 7.0, RIVAL.gamma_multiply(0.14));
            p.circle_filled(c, rad + 1.5, pal::CARD);
            p.circle_filled(c, rad, RIVAL);
        } else {
            p.circle_filled(c, rad + 1.5, pal::CARD);
            p.circle_filled(c, rad, pal::DIM.gamma_multiply(0.8));
        }
        if r.conflict.is_some() {
            p.circle_filled(c, rad + 9.0, pal::BAD.gamma_multiply(0.10));
            p.circle_stroke(c, rad + 3.0, Stroke::new(2.0, pal::BAD));
        }
        if m.here == Some(i) {
            p.circle_stroke(c, rad + if r.conflict.is_some() { 6.5 } else { 3.0 }, Stroke::new(2.0, pal::ACCENT));
        }
        if m.selected == Some(i) {
            p.circle_stroke(c, rad + 9.5, Stroke::new(1.5, pal::TEXT));
        }
    }
    if let Some(i) = hovered {
        p.circle_stroke(at[i], radius(&b.rows[i]) + 4.0, Stroke::new(1.5, pal::TEXT));
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    // Names for the few that matter, each beside its dot where nothing else is.
    // Not over the axes' figures and words: the tick row under the plot (a name there hid two ticks), the words under
    // it, and the figures left of it.
    let mut taken: Vec<Rect> = vec![
        Rect::from_min_max(Pos2::new(rect.left(), plot.bottom() + 2.0), Pos2::new(rect.right(), plot.bottom() + 22.0)),
        Rect::from_min_max(Pos2::new(rect.left(), under - 2.0), Pos2::new(rect.right(), under + 18.0)),
        Rect::from_min_max(Pos2::new(rect.left(), plot.top()), Pos2::new(plot.left() - 2.0, plot.bottom())),
    ];
    let mut named: Vec<usize> = Vec::new();
    for i in m.selected.iter().chain(m.named.iter()).copied() {
        if named.contains(&i) || i >= b.rows.len() || named.len() >= 12 {
            continue;
        }
        let r = &b.rows[i];
        let strong = m.selected == Some(i) || r.conflict.is_some();
        let g = galley(ui, short(&r.sys.name, 26), if strong { role::LABEL.semibold().with_color(pal::TEXT) } else { role::LABEL.with_color(pal::TEXT) });
        let (c, off) = (at[i], radius(r) + 9.0);
        let size = g.size();
        let spots = [
            Pos2::new(c.x + off, c.y - size.y / 2.0),
            Pos2::new(c.x - off - size.x, c.y - size.y / 2.0),
            Pos2::new(c.x - size.x / 2.0, c.y - off - size.y),
            Pos2::new(c.x - size.x / 2.0, c.y + off),
            Pos2::new(c.x + off * 0.7, c.y - off - size.y * 0.6),
            Pos2::new(c.x + off * 0.7, c.y + off * 0.6),
        ];
        let free = spots.iter().map(|s| Rect::from_min_size(*s, size).expand(2.0)).find(|cand| {
            rect.contains_rect(*cand) && taken.iter().all(|t| !t.intersects(*cand)) && named.iter().all(|j| !cand.intersects(Rect::from_center_size(at[*j], Vec2::splat(2.0 * radius(&b.rows[*j]) + 8.0))))
        });
        if let Some(cand) = free {
            p.rect_filled(cand, corner::CHIP, pal::CARD.gamma_multiply(0.82));
            p.galley(cand.min + Vec2::splat(2.0), g.clone(), pal::TEXT);
            taken.push(cand);
            named.push(i);
        }
    }

    if let Some(i) = hovered {
        let r = &b.rows[i];
        tip(ui, resp.id, at[i], &r.sys.name, &hover_lines(b, r, m.now));
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Other, true, format!("{} systems by lead and change; the table of all systems lists them", b.rows.len())));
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
        assert_eq!(signed(0.0), "+0.0");
        assert_eq!(ago(40), "just now");
        assert_eq!(ago(3 * 3600 + 5), "3 h ago");
        assert_eq!(ago(9 * 86_400), "9 days ago");
    }
}
