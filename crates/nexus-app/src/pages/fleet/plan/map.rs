//! Plan a loadout's map of the ship: every slot of the hull as a part to tap, drawn by one rule for every hull.
//! Hardpoints sit under the nose's two edges, the largest nearest the tip; utility mounts, the core internals and the
//! bulkheads run down the spine; the optional internals fill two wings, each as tall as its size. Sizes are to scale,
//! the places are not the real ship's: hull geometry isn't in the data, and the page says so.
//!
//! [`layout`] is a pure function of the hull and the room, so a test lays out every hull at several sizes; [`show`]
//! paints it and takes the clicks.

use crate::theme::{corner, pal, role, Role, Weight};
use egui::{Color32, CornerRadius, Pos2, Rect, Sense, Shadow, Stroke, Ui, Vec2};
use egui_phosphor::regular as icon;
use nexus_data::fitting::{self, Fitted, Hull, Live, Plan};
use nexus_data::outfitting::{self, SlotKind};

/// The bulkheads' part: the journal's slot name for them.
pub const ARMOUR: &str = "Armour";

/// Between two parts of a column.
const GAP: f32 = 6.0;
/// The least a cell is tall (one 13-pt line) and a disc is wide.
pub const CELL_MIN: f32 = 30.0;
const DISC_MIN: f32 = 38.0;
/// From this tall a cell has two lines, and from this tall its rating bar.
const TWO_LINES: f32 = 44.0;
const WITH_BAR: f32 = 52.0;
/// The column of a cell that holds its class and rating ("5D").
const CODE_W: f32 = 50.0;
const CODE_W_NARROW: f32 = 42.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    /// A core or optional internal, or the bulkheads.
    Cell,
    /// A hardpoint.
    Disc,
    /// A utility mount.
    Pill,
}

/// Where a part is drawn, from the map's top left.
#[derive(Clone, Debug)]
pub struct Place {
    /// The slot's name, or [`ARMOUR`].
    pub slot: String,
    pub rect: Rect,
    pub shape: Shape,
}

#[derive(Clone, Debug)]
pub struct Layout {
    pub places: Vec<Place>,
    /// The hull's plate behind the parts: a convex outline, the nose at the top.
    pub plate: Vec<Pos2>,
    /// Where "Optional internals" is written, over the left wing.
    pub wings_label: Pos2,
    /// The height the parts need at their smallest: in less, the map scrolls.
    pub needed: f32,
    /// Narrow: tighter cells, names on two lines.
    pub narrow: bool,
}

/// Lays `hull`'s slots out in `size`. The steps between sizes shrink until everything fits; `needed` says how tall
/// the map must be for the smallest steps.
pub fn layout(hull: &Hull, size: Vec2) -> Layout {
    let (w, h) = (size.x.max(360.0), size.y);
    let narrow = w < 700.0;
    let cx = w / 2.0;
    let spine_w = (w * 0.305).clamp(150.0, 280.0);
    let wing_gap = if narrow { 8.0 } else { 16.0 };
    // The plate reaches 8 past the wings on each side, and stays inside the map.
    let wing_w = ((w - spine_w) / 2.0 - wing_gap - 10.0).min(300.0);
    // The plate's half width, and how far down its shoulders are: the nose's two edges run from the tip to them.
    let half = spine_w / 2.0 + wing_gap + wing_w;
    let shoulder = (half * 0.42).clamp(70.0, 180.0);
    let roof = |dx: f32| shoulder * (dx / half).clamp(0.0, 1.0);
    let mut places = Vec::with_capacity(hull.slots.len() + 1);

    // Hardpoints: largest first, alternating sides from the tip outwards, each under the nose's edge.
    let mut hps: Vec<_> = hull.slots.iter().filter(|s| s.kind == SlotKind::Hardpoint).collect();
    hps.sort_by_key(|s| std::cmp::Reverse(s.size));
    let sides: [Vec<_>; 2] = [hps.iter().step_by(2).copied().collect(), hps.iter().skip(1).step_by(2).copied().collect()];
    let most = sides[0].len().max(1) as f32;
    let centre = 5.0;
    // The outermost may sit on the plate's rim, past the wings' edge. Five a side in a narrow map stand closer.
    let span = half + 6.0 - centre;
    let between = if most > 1.0 { ((span - most * DISC_MIN) / (most - 1.0)).clamp(2.0, 8.0) } else { 8.0 };
    let room = span - (most - 1.0) * between;
    let steps: f32 = sides.iter().map(|s| s.iter().map(|x| f32::from(x.size.max(1) - 1)).sum::<f32>()).fold(0.0, f32::max);
    let base = 46f32.min(room / most).max(DISC_MIN);
    let step = if steps > 0.0 { ((room - most * base) / steps).clamp(0.0, if narrow { 6.0 } else { 10.0 }) } else { 0.0 };
    let mut discs: Vec<Rect> = Vec::new();
    for (side, list) in sides.iter().enumerate() {
        let dir = if side == 0 { -1.0 } else { 1.0 };
        let mut dx = centre;
        for s in list {
            let d = base + step * f32::from(s.size.max(1) - 1);
            // A hull's only hardpoint sits on the centre line.
            let mid = if hps.len() == 1 { 0.0 } else { dx + d / 2.0 };
            let top = roof(mid) + 6.0;
            let rect = Rect::from_min_size(Pos2::new(cx + dir * mid - d / 2.0, top), Vec2::splat(d));
            discs.push(rect);
            places.push(Place { slot: s.name.clone(), rect, shape: Shape::Disc });
            dx += d + between;
        }
    }
    let under = |x0: f32, x1: f32| discs.iter().filter(|r| r.right() > x0 - 4.0 && r.left() < x1 + 4.0).map(|r| r.bottom() + 8.0).fold(0.0, f32::max);

    // The spine: utility mounts in pairs, the core internals, the bulkheads.
    let spine_x = cx - spine_w / 2.0;
    let mut y = under(spine_x, spine_x + spine_w).max(roof(spine_w / 2.0) + 6.0);
    let pill_h = if narrow { 28.0 } else { 30.0 };
    let pill_w = (spine_w - 8.0) / 2.0;
    let utils: Vec<_> = hull.slots.iter().filter(|s| s.kind == SlotKind::Utility).collect();
    for (i, s) in utils.iter().enumerate() {
        // An odd one out sits in the middle.
        let alone = i + 1 == utils.len() && i % 2 == 0;
        let x = if alone { cx - pill_w / 2.0 } else { spine_x + (i % 2) as f32 * (pill_w + 8.0) };
        places.push(Place { slot: s.name.clone(), rect: Rect::from_min_size(Pos2::new(x, y + (i / 2) as f32 * (pill_h + 4.0)), Vec2::new(pill_w, pill_h)), shape: Shape::Pill });
    }
    y += utils.len().div_ceil(2) as f32 * (pill_h + 4.0) + if utils.is_empty() { 0.0 } else { 2.0 };
    let cores: Vec<_> = hull.slots.iter().filter(|s| s.kind == SlotKind::Core).collect();
    let n = cores.len().max(1) as f32;
    let armour_h = 34.0;
    let tail_pad = 14.0;
    let core_h = ((h - tail_pad - armour_h - GAP - y - (n - 1.0) * GAP) / n).clamp(CELL_MIN, 62.0);
    let spine_needed = y + n * CELL_MIN + (n - 1.0) * GAP + GAP + armour_h + tail_pad;
    for s in &cores {
        places.push(Place { slot: s.name.clone(), rect: Rect::from_min_size(Pos2::new(spine_x, y), Vec2::new(spine_w, core_h)), shape: Shape::Cell });
        y += core_h + GAP;
    }
    places.push(Place { slot: ARMOUR.into(), rect: Rect::from_min_size(Pos2::new(spine_x, y), Vec2::new(spine_w, armour_h)), shape: Shape::Cell });
    let spine_bottom = y + armour_h;

    // The wings: optional internals in the hull's order, each to the wing that holds less so far.
    let wing_x = [cx - half, cx + spine_w / 2.0 + wing_gap];
    let wings_top = under(wing_x[0], wing_x[0] + wing_w).max(under(wing_x[1], wing_x[1] + wing_w)).max(shoulder + 4.0) + 20.0;
    let mut wings: [Vec<&fitting::SlotDef>; 2] = [Vec::new(), Vec::new()];
    let mut held = [0u32; 2];
    for s in hull.slots.iter().filter(|s| matches!(s.kind, SlotKind::Optional | SlotKind::Military)) {
        let side = usize::from(held[1] < held[0]);
        held[side] += u32::from(s.size.max(1));
        wings[side].push(s);
    }
    // The plate's sides end 6 % above its tail.
    let wing_limit = h * 0.94 - 8.0;
    let rise = wings
        .iter()
        .zip(held)
        .filter(|(list, _)| !list.is_empty())
        .map(|(list, sum)| (wing_limit - wings_top - list.len() as f32 * CELL_MIN - (list.len() as f32 - 1.0) * GAP) / sum.max(1) as f32)
        .fold(10.0, f32::min)
        .max(0.0);
    let mut wings_bottom = wings_top;
    let mut wings_needed = 0f32;
    for (side, list) in wings.iter().enumerate() {
        let mut y = wings_top;
        for s in list {
            let cell_h = CELL_MIN + rise * f32::from(s.size.max(1));
            places.push(Place { slot: s.name.clone(), rect: Rect::from_min_size(Pos2::new(wing_x[side], y), Vec2::new(wing_w, cell_h)), shape: Shape::Cell });
            y += cell_h + GAP;
        }
        wings_bottom = wings_bottom.max(y - GAP);
        wings_needed = wings_needed.max((wings_top + list.len() as f32 * (CELL_MIN + GAP) + 2.0) / 0.94);
    }

    // The plate hugs what's on it: its tail under the spine, its sides under the wings.
    let tail = (spine_bottom + tail_pad).max(wings_bottom + 8.0);
    let sides_end = (wings_bottom + 8.0).max(tail - 0.06 * h).min(tail);
    let plate = vec![
        Pos2::new(cx, 0.0),
        Pos2::new(cx + half + 8.0, shoulder),
        Pos2::new(cx + half + 8.0, sides_end),
        Pos2::new(cx + spine_w / 2.0 + wing_gap, tail),
        Pos2::new(cx - spine_w / 2.0 - wing_gap, tail),
        Pos2::new(cx - half - 8.0, sides_end),
        Pos2::new(cx - half - 8.0, shoulder),
    ];
    Layout { places, plate, wings_label: Pos2::new(wing_x[0] + 2.0, wings_top - 19.0), needed: spine_needed.max(wings_needed).ceil(), narrow }
}

/// What the map is drawn from.
pub struct MapIn<'a> {
    pub hull: &'a Hull,
    pub plan: &'a Plan,
    /// The plan a part is marked changed against (the same hull's), if any.
    pub marks: Option<&'a Plan>,
    /// The part whose card is open.
    pub selected: Option<&'a str>,
    /// Parts a pointed-at choice would change too ("Same on the other 3"): ringed.
    pub also: &'a [String],
}

/// A part's second line and its colour.
type Line = Option<(String, Color32)>;

/// What a part says.
struct Words {
    code: String,
    name: String,
    line: Line,
    /// Filled segments of the five-step rating bar (E to A).
    bar: Option<usize>,
    empty: bool,
    off: bool,
    changed: bool,
    tip: String,
}

const NAME: Role = Role { weight: Weight::Medium, color: pal::TEXT, ..role::SECONDARY };
const SUB: Role = Role { weight: Weight::Regular, ..role::LABEL };
const DISC_CODE: Role = role::PANEL_TITLE;

/// Short names for what goes on a hardpoint or a utility mount, where a disc or a pill has room for a word.
fn short(m: &fitting::ModuleData) -> String {
    let known = match m.grp.as_str() {
        "pl" => "Pulse",
        "bl" => "Burst",
        "ul" => "Beam",
        "mc" => "Multi-c.",
        "c" => "Cannon",
        "fc" => "Frag",
        "rg" => "Rail",
        "pa" => "Plasma",
        "mr" => "Missiles",
        "tp" => "Torpedo",
        "nl" => "Mines",
        "ml" => "Mining",
        "sb" => "Booster",
        "hs" => "Heat sink",
        "ch" => "Chaff",
        "po" => "Point def.",
        "ec" => "ECM",
        "kw" => "Warrant",
        "ws" => "Wake",
        "cs" => "Manifest",
        _ => "",
    };
    if known.is_empty() { super::kind_name(m) } else { known.to_string() }
}

/// "G5 Increased FSD Range · Mass Manager": what's planned for a module (in the accent) or what the game reported on it.
fn engineering_line(f: &Fitted) -> Line {
    let effect = |x: Option<&str>| x.and_then(nexus_data::engineering::experimental).map(|e| format!(" · {}", e.name)).unwrap_or_default();
    match (&f.goal, &f.blueprint) {
        (Some(g), _) => Some((format!("Plan: G{} {}{}", g.grade, nexus_data::engineering::blueprint_name(&f.item, &g.blueprint), effect(g.experimental.as_deref())), pal::ACCENT_SOFT)),
        (None, Some((bp, grade))) => Some((format!("G{grade} {}{}", nexus_data::engineering::blueprint_name(&f.item, bp), effect(f.experimental.as_deref())), pal::TEXT)),
        (None, None) => None,
    }
}

/// Whether two modules in a slot differ in what the map shows of them: the module, its planned engineering, its switch.
fn differs(a: Option<&Fitted>, b: Option<&Fitted>) -> bool {
    match (a, b) {
        (None, None) => false,
        (Some(a), Some(b)) => a.item != b.item || a.goal != b.goal || a.on != b.on,
        _ => true,
    }
}

/// Whether the plan's part `slot` differs from `marks`'s.
pub fn changed(plan: &Plan, marks: &Plan, slot: &str) -> bool {
    if slot == ARMOUR {
        return plan.bulkheads != marks.bulkheads || plan.bulkheads_goal != marks.bulkheads_goal;
    }
    differs(plan.module_in(slot), marks.module_in(slot))
}

fn words(input: &MapIn, slot: &str) -> Words {
    let changed = input.marks.is_some_and(|m| changed(input.plan, m, slot));
    if slot == ARMOUR {
        let b = input.hull.bulkheads.iter().find(|b| b.symbol == input.plan.bulkheads).or_else(|| input.hull.bulkheads.first());
        let name = b.map_or_else(|| "Bulkheads".to_string(), |b| b.name.clone());
        let line = match (&input.plan.bulkheads_goal, input.plan.bulkheads_done(), b) {
            (Some(g), _, Some(b)) => Some((format!("Plan: G{} {}", g.grade, nexus_data::engineering::blueprint_name(&b.symbol, &g.blueprint)), pal::ACCENT_SOFT)),
            (None, Some((bp, grade)), Some(b)) => Some((format!("G{grade} {}", nexus_data::engineering::blueprint_name(&b.symbol, &bp)), pal::TEXT)),
            _ => None,
        };
        let tip = format!("Bulkheads: {name}{}", line.as_ref().map(|(l, _)| format!("\n{l}")).unwrap_or_default());
        return Words { code: icon::SHIELD.into(), name, line, bar: None, empty: false, off: false, changed, tip };
    }
    let def = input.hull.slot(slot);
    let size = def.map_or(0, |s| s.size);
    let label = def.map(super::slot_label).unwrap_or_else(|| outfitting::slot_display(slot));
    let Some(f) = input.plan.module_in(slot) else {
        let line = Some((label.clone(), pal::DIM));
        return Words { code: if size > 0 { size.to_string() } else { "+".into() }, name: "Empty".into(), line, bar: None, empty: true, off: false, changed, tip: format!("{label}\nEmpty") };
    };
    let name = outfitting::display_name(&f.item);
    let Some(m) = fitting::module(&f.item) else {
        let tip = format!("{label}\n{name}\nNewer than the figures in this version of Elite Nexus: its mass, power and the rest aren't counted.");
        return Words { code: "?".into(), name, line: Some(("No figures".into(), pal::WARN)), bar: None, empty: false, off: !f.on, changed, tip };
    };
    let rated = "EDCBA".find(m.rating);
    let code = if rated.is_some() || m.rating.is_ascii_alphabetic() && m.rating != 'I' { format!("{}{}", m.class, m.rating) } else { m.class.to_string() };
    let figures = super::figure_line(&Live::new(f, m));
    let engineering = engineering_line(f);
    let mut tip = format!("{label}\n{name}");
    if let Some((e, _)) = &engineering {
        tip.push_str(&format!("\n{e}"));
    }
    if !figures.is_empty() {
        tip.push_str(&format!("\n{figures}"));
    }
    let line = engineering.or_else(|| (!f.on).then(|| ("Switched off".to_string(), pal::DIM))).or_else(|| Some((if def.is_some_and(|s| s.kind == SlotKind::Core) { format!("size {size}") } else { label }, pal::DIM)));
    Words { code, name: super::kind_name(m), line, bar: rated.map(|i| i + 1), empty: false, off: !f.on, changed, tip }
}

/// Text in at most `rows` lines of `width`, ending in an ellipsis where it's cut.
fn fit(p: &egui::Painter, text: &str, r: Role, width: f32, rows: usize) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::single_section(text.to_owned(), egui::TextFormat { line_height: Some(r.line), ..r.format() });
    job.wrap = egui::text::TextWrapping { max_width: width.max(8.0), max_rows: rows, break_anywhere: false, overflow_character: Some('…') };
    p.layout_job(job)
}

/// Draws the map in `rect` and returns the part clicked.
pub fn show(ui: &mut Ui, rect: Rect, lay: &Layout, input: &MapIn) -> Option<String> {
    let at = rect.min.to_vec2();
    let base = ui.id().with("plan-map");
    let mut clicked = None;
    {
        // The hull's plate: lighter at the nose, as if lit from ahead.
        let p = ui.painter_at(rect);
        let mut mesh = egui::Mesh::default();
        let bottom = lay.plate.iter().map(|q| q.y).fold(1.0, f32::max);
        for q in &lay.plate {
            let t = (q.y / bottom).clamp(0.0, 1.0);
            let (a, b, k) = (pal::CARD_HI.gamma_multiply(0.55), pal::CARD.gamma_multiply(0.9), (t / 0.45).min(1.0));
            let mix = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * k).round() as u8;
            let c = Color32::from_rgba_premultiplied(mix(a.r(), b.r()), mix(a.g(), b.g()), mix(a.b(), b.b()), mix(a.a(), b.a()));
            mesh.colored_vertex(*q + at, c);
        }
        for i in 1..lay.plate.len() as u32 - 1 {
            mesh.add_triangle(0, i, i + 1);
        }
        p.add(egui::Shape::mesh(mesh));
        if let Some(tip) = lay.plate.first() {
            p.vline(tip.x + at.x, (tip.y + at.y + 6.0)..=(at.y + bottom * 0.5), Stroke::new(1.0, pal::CARD_HI.gamma_multiply(0.6)));
        }
        if !lay.narrow {
            p.text(lay.wings_label + at, egui::Align2::LEFT_TOP, "Optional internals", role::LABEL.font(), pal::DIM);
        }
    }
    for place in &lay.places {
        let r = place.rect.translate(at);
        let w = words(input, &place.slot);
        let selected = input.selected == Some(place.slot.as_str());
        let also = input.also.iter().any(|s| s == &place.slot);
        let resp = ui.interact(r, base.with(&place.slot), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, true, selected, &w.tip));
        if resp.clicked() {
            clicked = Some(place.slot.clone());
        }
        // The part picked grows a little and lifts; the others step back.
        let lift = ui.ctx().animate_bool_with_time(base.with((&place.slot, "sel")), selected, 0.16);
        let r = r.expand(lift * if place.shape == Shape::Cell { 3.0 } else { 2.0 });
        if !ui.is_rect_visible(r.expand(12.0)) {
            continue;
        }
        let mut p = ui.painter().clone();
        if input.selected.is_some() && !selected && !also {
            p.multiply_opacity(0.62);
        }
        let round = match place.shape {
            Shape::Cell => corner::CALLOUT,
            _ => corner::ROUND,
        };
        if lift > 0.0 {
            p.add(Shadow { offset: [0, 8], blur: 22, spread: 0, color: Color32::from_black_alpha((110.0 * lift) as u8) }.as_shape(r, round));
        }
        let fill = if selected {
            pal::ACCENT_BG
        } else if resp.hovered() {
            pal::CONTROL
        } else if w.empty {
            pal::CARD_HI.gamma_multiply(0.35)
        } else {
            pal::CARD_HI
        };
        p.rect_filled(r, round, fill);
        if selected {
            p.rect_stroke(r, round, Stroke::new(2.0, pal::ACCENT), egui::StrokeKind::Outside);
        } else if also {
            p.rect_stroke(r, round, Stroke::new(2.0, pal::ACCENT_SOFT), egui::StrokeKind::Outside);
        } else if w.empty && !resp.hovered() {
            p.rect_stroke(r, round, Stroke::new(1.0, pal::FAINT), egui::StrokeKind::Inside);
        }
        let name_ink = if w.empty || w.off { pal::DIM } else { pal::TEXT };
        match place.shape {
            Shape::Disc => {
                let (top, under) = match input.plan.module_in(&place.slot).and_then(|f| fitting::module(&f.item)) {
                    Some(m) => (w.code.clone(), short(m)),
                    None if w.empty => ("+".to_string(), format!("size {}", w.code)),
                    None => (w.code.clone(), w.name.clone()),
                };
                let a = fit(&p, &top, DISC_CODE.with_color(name_ink), r.width() - 6.0, 1);
                let b = fit(&p, &under, SUB, r.width() - 6.0, 1);
                let total = a.size().y + b.size().y;
                p.galley(Pos2::new(r.center().x - a.size().x / 2.0, r.center().y - total / 2.0), a.clone(), name_ink);
                p.galley(Pos2::new(r.center().x - b.size().x / 2.0, r.center().y - total / 2.0 + a.size().y), b, pal::DIM);
            }
            Shape::Pill => {
                let text = match input.plan.module_in(&place.slot).and_then(|f| fitting::module(&f.item)) {
                    Some(m) if m.grp == "sb" => format!("{} {}", m.rating, short(m)),
                    Some(m) => short(m),
                    None if w.empty => "+ utility".to_string(),
                    None => w.name.clone(),
                };
                let g = fit(&p, &text, SUB.with_color(name_ink), r.width() - 14.0, 1);
                p.galley(r.center() - g.size() / 2.0, g, name_ink);
            }
            Shape::Cell => {
                let code_w = if lay.narrow { CODE_W_NARROW } else { CODE_W };
                let code_role = if place.slot == ARMOUR { Role { size: 18.0, weight: Weight::Regular, ..role::HEADING } } else { role::HEADING };
                let code_ink = if w.empty || place.slot == ARMOUR { pal::DIM } else { pal::TEXT };
                let g = fit(&p, &w.code, code_role.with_color(code_ink), code_w, 1);
                p.galley(Pos2::new(r.left() + (code_w - g.size().x) / 2.0, r.center().y - g.size().y / 2.0), g, code_ink);
                let x = r.left() + code_w;
                let room = r.right() - 12.0 - x;
                let bar = w.bar.filter(|_| r.height() >= WITH_BAR);
                let body = Rect::from_min_max(Pos2::new(x, r.top()), Pos2::new(r.right() - 12.0, r.bottom() - if bar.is_some() { 7.0 } else { 0.0 }));
                let two = r.height() >= TWO_LINES;
                // What's engineered stays on its line; else a name too long for one line takes the second.
                let keep_line = w.line.as_ref().is_some_and(|(_, c)| *c != pal::DIM);
                let one = fit(&p, &w.name, NAME.with_color(name_ink), room, 1);
                let wraps = one.elided && two && !keep_line;
                let name = if wraps { fit(&p, &w.name, NAME.with_color(name_ink), room, 2) } else { one };
                let line = w.line.as_ref().filter(|_| two && !wraps).map(|(l, c)| fit(&p, l, SUB.with_color(*c), room, 1));
                let total = name.size().y + line.as_ref().map_or(0.0, |l| l.size().y);
                let mut y = body.center().y - total / 2.0;
                let name_h = name.size().y;
                p.galley(Pos2::new(x, y), name, name_ink);
                y += name_h;
                if let Some(l) = line {
                    p.galley(Pos2::new(x, y), l, pal::DIM);
                }
                if let Some(filled) = bar {
                    let seg = (room - 4.0 * 2.0) / 5.0;
                    for i in 0..5 {
                        let s = Rect::from_min_size(Pos2::new(x + i as f32 * (seg + 2.0), r.bottom() - 8.0), Vec2::new(seg, 3.0));
                        p.rect_filled(s, CornerRadius::same(2), if i < filled { pal::TEXT.gamma_multiply(0.75) } else { pal::TEXT.gamma_multiply(0.1) });
                    }
                }
            }
        }
        if w.changed {
            let c = match place.shape {
                Shape::Disc => r.center() + Vec2::angled(-std::f32::consts::FRAC_PI_4) * (r.width() / 2.0 - 2.0),
                _ => Pos2::new(r.right() - 9.0, r.top() + 9.0),
            };
            p.circle_filled(c, 3.5, pal::ACCENT);
        }
        resp.on_hover_text(w.tip);
    }
    clicked
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every hull, in a wide, a middling and a narrow map and one as short as the page lets it be: every slot and the
    /// bulkheads have a place, inside the map, none on top of another, none smaller than its text.
    #[test]
    fn every_hull_fits_its_map() {
        for hull in fitting::hulls() {
            for size in [Vec2::new(878.0, 650.0), Vec2::new(1100.0, 720.0), Vec2::new(700.0, 520.0), Vec2::new(550.0, 470.0), Vec2::new(430.0, 400.0)] {
                let first = layout(hull, size);
                let h = size.y.max(first.needed);
                let lay = layout(hull, Vec2::new(size.x, h));
                let what = format!("{} at {}x{h}", hull.name, size.x);
                assert_eq!(lay.places.len(), hull.slots.len() + 1, "{what}: a place for every slot and the bulkheads");
                let map = Rect::from_min_size(Pos2::ZERO, Vec2::new(size.x, h));
                for (i, a) in lay.places.iter().enumerate() {
                    assert!(map.contains_rect(a.rect), "{what}: {} at {:?} is outside the map", a.slot, a.rect);
                    match a.shape {
                        Shape::Cell => assert!(a.rect.height() >= CELL_MIN - 0.01 && a.rect.width() >= 110.0, "{what}: {} is {:?}", a.slot, a.rect.size()),
                        Shape::Disc => assert!(a.rect.width() >= DISC_MIN - 0.01, "{what}: {} is {:?}", a.slot, a.rect.size()),
                        Shape::Pill => assert!(a.rect.width() >= 60.0, "{what}: {} is {:?}", a.slot, a.rect.size()),
                    }
                    for b in &lay.places[i + 1..] {
                        assert!(!a.rect.shrink(0.5).intersects(b.rect.shrink(0.5)), "{what}: {} and {} overlap ({:?}, {:?})", a.slot, b.slot, a.rect, b.rect);
                    }
                }
            }
        }
    }

    /// At 1600x1000 the map is about 880 by 650: no hull needs more height than that, so none scrolls.
    #[test]
    fn no_hull_scrolls_at_1600x1000() {
        for hull in fitting::hulls() {
            let lay = layout(hull, Vec2::new(878.0, 650.0));
            assert!(lay.needed <= 650.0, "{} needs {}", hull.name, lay.needed);
        }
    }
}
