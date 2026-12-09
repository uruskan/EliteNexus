//! Galaxy map: a pannable, zoomable map of the Milky Way, oriented like the in-game map (galactic
//! centre up), with your travels, the active route, your carriers and ships, and landmarks.
//! Drag to pan, scroll or pinch to zoom, double-click to zoom in, click a system for details.
//!
//! The galaxy itself is painted procedurally (a barred spiral fitted to Elite's coordinates), so no
//! game artwork is bundled. What floats over it is the app's own: the toolbar's round buttons and capsule, popover
//! cards for the layers, the legend and what's picked (docs/DESIGN.md).

use crate::pages::navigation::Waypoint;
use crate::theme::{corner, pal, role, space};
use crate::widgets;
use egui::{Align, Align2, Color32, FontId, Layout, Pos2, Rect, Sense, Stroke, Ui, Vec2, pos2, vec2};
use egui_phosphor::regular as icon;
use nexus_journal::Timestamp;
use nexus_model::GameState;
use nexus_model::carrier::CarrierKind;
use nexus_model::location::distance;
use std::sync::Arc;

/// Well-known places and where they are (x, y, z, ly).
const LANDMARKS: &[(&str, [f64; 3])] = &[
    ("Sol", [0.0, 0.0, 0.0]),
    ("Shinrarta Dezhra", [55.71875, 17.59375, 27.15625]),
    ("Colonia", [-9530.5, -910.28125, 19808.125]),
    ("Sagittarius A*", [25.21875, -20.90625, 25899.96875]),
    ("Beagle Point", [-1111.5625, -134.21875, 65269.75]),
];

/// World area covered by the background image (x and z, ly) and the galactic centre.
const GX: (f64, f64) = (-46_000.0, 46_000.0);
const GZ: (f64, f64) = (-20_000.0, 72_000.0);
const CORE: (f64, f64) = (25.2, 25_900.0);
const TEX: usize = 1024;
/// Deep-space backdrop behind the galaxy: part of the picture, like the galaxy's own colours.
const SPACE: Color32 = Color32::from_rgb(9, 10, 16);
/// Scale limits, screen points per light year.
const MIN_SCALE: f64 = 0.004;
const MAX_SCALE: f64 = 40.0;

/// The map's marks (docs/DESIGN.md › Data colours: a map takes the first three, which stay apart for colour-blind
/// readers). Where you are is the accent's; carriers keep their own colours (fleet carriers indigo, squadron carriers
/// gold); ships and landmarks are neutral.
const VISITED: Color32 = pal::data::SERIES[0];
const TRAVELS: Color32 = pal::data::SERIES[1];
const ROUTE: Color32 = pal::data::SERIES[2];

/// The round buttons and the search field over the map: the toolbar's 36, its icons 18.
const CONTROL_H: f32 = 36.0;
const BUTTON_ICON: f32 = 18.0;
/// A pin's radius and its icon.
const PIN_R: f32 = 12.0;
const PIN_ICON: f32 = 13.0;
/// The cards over the map: the layers, what's picked, the legend at most.
const LAYERS_W: f32 = 250.0;
const PICKED_W: f32 = 330.0;
const LEGEND_W: f32 = 420.0;

pub enum MapAction {
    /// Open Navigation with this system as the destination.
    PlotTo(String),
}

#[derive(Clone, Debug, PartialEq)]
enum PickKind {
    Here,
    Visited { visits: u32, last: Timestamp },
    /// A stop of the active route, counted from 1.
    Route { stop: usize },
    Carrier(CarrierKind),
    Ship { in_transit: bool },
    Landmark,
}

#[derive(Clone, Debug)]
struct Pick {
    /// What it is: a system's name, or a carrier's or a ship's.
    name: String,
    /// The system it's in, to copy and to plot a route to: a system's own name.
    system: String,
    /// More about it: where you are docked, a carrier's callsign.
    detail: String,
    pos: [f64; 3],
    kind: PickKind,
}

impl Pick {
    fn system(name: &str, pos: [f64; 3], kind: PickKind) -> Self {
        Pick { name: name.to_string(), system: name.to_string(), detail: String::new(), pos, kind }
    }

    /// Where it is on the map: x and z.
    fn flat(&self) -> [f64; 2] {
        flat(self.pos)
    }

    /// A system, not something in one.
    fn is_system(&self) -> bool {
        !matches!(self.kind, PickKind::Carrier(_) | PickKind::Ship { .. })
    }

    /// What it is, in a line: "3 visits, last 12 Nov 2026", "Fleet carrier · KFK-L3V".
    fn what(&self) -> String {
        match &self.kind {
            PickKind::Here if self.detail.is_empty() => "Where you are".to_string(),
            PickKind::Here => format!("Where you are · {}", self.detail),
            PickKind::Visited { visits, last } => format!("{} visit{}, last {}", visits, if *visits == 1 { "" } else { "s" }, last.to_local_string("%-d %b %Y")),
            PickKind::Route { stop } => format!("Stop {stop} of your route"),
            PickKind::Carrier(k) if self.detail.is_empty() => k.label().to_string(),
            PickKind::Carrier(k) => format!("{} · {}", k.label(), self.detail),
            PickKind::Ship { in_transit: true } => "Your ship, in transit".to_string(),
            PickKind::Ship { in_transit: false } => "Your ship".to_string(),
            PickKind::Landmark => "Landmark".to_string(),
        }
    }

    /// How far it is from `here`, ly, in a line; nothing for where you are.
    fn away(&self, here: Option<[f64; 3]>) -> Option<String> {
        let h = here.filter(|_| self.kind != PickKind::Here)?;
        Some(format!("{} ly from you", widgets::grouped(distance(h, self.pos), 1)))
    }
}

/// A position on the map: x and z.
fn flat(p: [f64; 3]) -> [f64; 2] {
    [p[0], p[2]]
}

/// A carrier's colour on the map.
fn carrier_colour(kind: CarrierKind) -> Color32 {
    match kind {
        CarrierKind::Personal => pal::INDIGO,
        CarrierKind::Squadron => pal::GOLD,
    }
}

pub struct MapUi {
    pub show_route: bool,
    pub show_labels: bool,
    pub show_landmarks: bool,
    pub show_assets: bool,
    /// Camera centre (x, z in ly) and scale (screen points per ly).
    center: [f64; 2],
    scale: f64,
    /// Where the camera is flying to (centre, scale).
    flight: Option<([f64; 2], f64)>,
    selected: Option<Pick>,
    search: String,
    show_layers: bool,
    framed: bool,
    image: Arc<parking_lot::Mutex<Option<egui::ColorImage>>>,
    painting: bool,
    texture: Option<egui::TextureHandle>,
    /// Open on the whole galaxy instead of your travels.
    start_wide: bool,
}

impl MapUi {
    /// `start_wide`: open on the whole galaxy instead of your travels.
    pub fn new(start_wide: bool) -> Self {
        MapUi { start_wide, ..Default::default() }
    }

    /// Another commander is shown: the place picked was the one before's, and the map frames the new one's travels.
    pub fn forget_commander(&mut self) {
        self.selected = None;
        self.framed = false;
        self.flight = None;
    }
}

impl Default for MapUi {
    fn default() -> Self {
        MapUi {
            show_route: true,
            show_labels: true,
            show_landmarks: true,
            show_assets: true,
            center: [0.0, 0.0],
            scale: 0.5,
            flight: None,
            selected: None,
            search: String::new(),
            show_layers: false,
            framed: false,
            image: Arc::default(),
            painting: false,
            texture: None,
            start_wide: false,
        }
    }
}

/// A flat map's view: the screen rectangle, the world point at its middle and the scale (points per light year).
/// BGS & Powerplay > Faction's map uses it too.
pub(crate) struct Camera {
    pub(crate) rect: Rect,
    pub(crate) center: [f64; 2],
    pub(crate) scale: f64,
}

impl Camera {
    pub(crate) fn to_screen(&self, p: [f64; 2]) -> Pos2 {
        let c = self.rect.center();
        pos2(c.x + ((p[0] - self.center[0]) * self.scale) as f32, c.y - ((p[1] - self.center[1]) * self.scale) as f32)
    }
    pub(crate) fn to_world(&self, s: Pos2) -> [f64; 2] {
        let c = self.rect.center();
        [self.center[0] + f64::from(s.x - c.x) / self.scale, self.center[1] - f64::from(s.y - c.y) / self.scale]
    }
}

/// What the map shows, for its legend.
#[derive(Clone, Copy, PartialEq)]
enum Mark {
    You,
    Visited,
    Travels,
    Route,
    Carrier(CarrierKind),
    Ships,
    Landmark,
}

impl Mark {
    fn label(self) -> &'static str {
        match self {
            Mark::You => "You",
            Mark::Visited => "Systems you've visited",
            Mark::Travels => "Your travels",
            Mark::Route => "Route",
            Mark::Carrier(k) => k.label(),
            Mark::Ships => "Your ships",
            Mark::Landmark => "Landmarks",
        }
    }
}

pub fn show(ui: &mut Ui, gs: &GameState, st: &mut MapUi, route: &[Waypoint]) -> Option<MapAction> {
    let mut action = None;
    let avail = ui.available_rect_before_wrap();
    // A gutter short of the page's edge, where the header bar ends.
    let rect = Rect::from_min_max(avail.min, pos2(avail.max.x - widgets::GUTTER, avail.max.y.max(avail.min.y + 420.0)));
    let resp = ui.allocate_rect(rect, Sense::click_and_drag());
    let here = gs.location.star_pos;
    ensure_galaxy(ui.ctx(), st);

    // Gather what to draw.
    let pos_of = |name: &str| -> Option<[f64; 3]> { gs.history.visited.values().find(|v| v.name.eq_ignore_ascii_case(name)).and_then(|v| v.pos) };
    let mut picks: Vec<Pick> = Vec::new();
    for v in gs.history.visited.values() {
        if let Some(p) = v.pos {
            picks.push(Pick::system(&v.name, p, PickKind::Visited { visits: v.visits, last: v.last }));
        }
    }
    let route_pts: Vec<(usize, [f64; 3], &str)> = route.iter().enumerate().filter_map(|(i, w)| w.pos.map(|p| (i, p, w.system.as_str()))).collect();
    if st.show_route {
        for (i, p, name) in &route_pts {
            picks.push(Pick::system(name, *p, PickKind::Route { stop: i + 1 }));
        }
    }
    // The commander's carriers (their own and their squadron's) and their other ships.
    let mut carriers: Vec<([f64; 3], CarrierKind, String)> = Vec::new();
    let mut ships: Vec<([f64; 3], Vec<String>)> = Vec::new();
    if st.show_assets {
        for (kind, c) in gs.carriers(Timestamp::now()) {
            let Some(system) = c.system.clone() else { continue };
            let Some(p) = pos_of(&system) else { continue };
            let name = crate::pages::carrier::carrier_name(kind, c);
            let detail = if c.callsign.is_empty() || c.callsign == name { String::new() } else { c.callsign.clone() };
            picks.push(Pick { name: name.clone(), system, detail, pos: p, kind: PickKind::Carrier(kind) });
            carriers.push((p, kind, name));
        }
        for s in gs.fleet.ships.values() {
            if Some(s.id) == gs.fleet.current_ship_id {
                continue;
            }
            let Some(system) = s.location.system.clone() else { continue };
            let Some(p) = pos_of(&system) else { continue };
            match ships.iter_mut().find(|(q, _)| *q == p) {
                Some((_, names)) => names.push(s.display_name()),
                None => ships.push((p, vec![s.display_name()])),
            }
            picks.push(Pick { name: s.display_name(), system, detail: String::new(), pos: p, kind: PickKind::Ship { in_transit: s.location.in_transit } });
        }
    }
    if st.show_landmarks {
        for (n, p) in LANDMARKS {
            picks.push(Pick::system(n, *p, PickKind::Landmark));
        }
    }
    if let Some(h) = here {
        picks.push(Pick { name: gs.location.system.clone(), system: gs.location.system.clone(), detail: gs.location.situation(), pos: h, kind: PickKind::Here });
    }

    // First view: frame your travels.
    if !st.framed {
        st.framed = true;
        let mut pts: Vec<[f64; 2]> = picks.iter().filter(|p| !matches!(p.kind, PickKind::Landmark)).map(Pick::flat).collect();
        if st.start_wide {
            pts = vec![[GX.0 + 6000.0, GZ.0 + 4000.0], [GX.1 - 6000.0, GZ.1 - 4000.0]];
        }
        let (c, s) = fit(&pts, rect).unwrap_or(([0.0, 0.0], 0.5));
        st.center = c;
        st.scale = s;
    }

    // Input: drag to pan, scroll / pinch to zoom around the cursor, double-click to zoom in.
    let mut cam = Camera { rect, center: st.center, scale: st.scale };
    if resp.dragged() {
        let d = resp.drag_delta();
        cam.center[0] -= f64::from(d.x) / cam.scale;
        cam.center[1] += f64::from(d.y) / cam.scale;
        st.flight = None;
    }
    if let Some(hover) = resp.hover_pos() {
        let (scroll, pinch) = ui.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
        let mut factor = f64::from(pinch) * (f64::from(scroll) / 300.0).exp();
        if resp.double_clicked() {
            factor *= 2.5;
        }
        if (factor - 1.0).abs() > 1e-4 {
            let before = cam.to_world(hover);
            cam.scale = (cam.scale * factor).clamp(MIN_SCALE, MAX_SCALE);
            let after = cam.to_world(hover);
            cam.center[0] += before[0] - after[0];
            cam.center[1] += before[1] - after[1];
            st.flight = None;
        }
    }
    // Smooth camera flights (locate, search, fit).
    if let Some((tc, ts)) = st.flight {
        let k = 0.18;
        cam.center[0] += (tc[0] - cam.center[0]) * k;
        cam.center[1] += (tc[1] - cam.center[1]) * k;
        cam.scale *= (ts / cam.scale).powf(k);
        let close = ((tc[0] - cam.center[0]).abs() * cam.scale) < 0.5 && ((tc[1] - cam.center[1]).abs() * cam.scale) < 0.5 && (ts / cam.scale - 1.0).abs() < 0.002;
        if close {
            cam.center = tc;
            cam.scale = ts;
            st.flight = None;
        }
        ui.ctx().request_repaint();
    }
    st.center = cam.center;
    st.scale = cam.scale;

    // Paint: space, the galaxy, a fine grid when close in, then the overlays.
    let p = ui.painter_at(rect);
    p.rect_filled(rect, corner::CARD, SPACE);
    crate::layout_dump::mark(ui, "card_raw", rect);
    if let Some(tex) = &st.texture {
        // Only where the image reaches: past its edge the sampler repeats the edge's pixels, which drew a lighter
        // strip above and below the disc in the whole-galaxy view.
        let image = Rect::from_two_pos(cam.to_screen([GX.0, GZ.1]), cam.to_screen([GX.1, GZ.0]));
        let shown = rect.intersect(image);
        if shown.is_positive() {
            let a = cam.to_world(shown.min);
            let b = cam.to_world(shown.max);
            let u = |x: f64| ((x - GX.0) / (GX.1 - GX.0)) as f32;
            let v = |z: f64| ((GZ.1 - z) / (GZ.1 - GZ.0)) as f32;
            let uv = Rect::from_min_max(pos2(u(a[0]), v(a[1])), pos2(u(b[0]), v(b[1])));
            // White leaves the texture's own colours as they are.
            p.add(egui::epaint::RectShape::filled(shown, corner::CARD, Color32::WHITE).with_texture(tex.id(), uv));
        }
    }
    grid(&p, &cam);

    let mut marks: Vec<Mark> = Vec::new();
    let dot = (cam.scale * 4.0).clamp(1.6, 4.0) as f32;
    if st.show_route {
        // Your travels: a thin trail, jump by jump.
        let trail = Stroke::new(1.4, TRAVELS.gamma_multiply(0.8));
        let mut last: Option<Pos2> = None;
        let mut any = false;
        for j in &gs.history.jumps {
            let Some(pp) = j.pos else { continue };
            let s = cam.to_screen(flat(pp));
            if let Some(l) = last
                && (rect.contains(l) || rect.contains(s))
                && l.distance(s) > 0.5
            {
                p.line_segment([l, s], trail);
                any = true;
            }
            last = Some(s);
        }
        if any {
            marks.push(Mark::Travels);
        }
    }
    let mut visited_any = false;
    for v in gs.history.visited.values() {
        if let Some(pp) = v.pos {
            let s = cam.to_screen(flat(pp));
            if rect.expand(4.0).contains(s) {
                p.circle_filled(s, dot, VISITED.gamma_multiply(0.9));
                visited_any = true;
            }
        }
    }
    if visited_any {
        marks.insert(0, Mark::Visited);
    }
    // The active route: a dashed line with its stops, the next one filled.
    if st.show_route && !route_pts.is_empty() {
        let mut prev = here.map(|h| cam.to_screen(flat(h)));
        for (n, (_, wp, _)) in route_pts.iter().enumerate() {
            let s = cam.to_screen(flat(*wp));
            if let Some(a) = prev {
                p.extend(egui::Shape::dashed_line(&[a, s], Stroke::new(2.0, ROUTE), 6.0, 4.0));
            }
            let r = if n == 0 { 5.5 } else { 4.0 };
            p.circle(s, r, if n == 0 { ROUTE } else { SPACE }, Stroke::new(2.0, ROUTE));
            prev = Some(s);
        }
        marks.push(Mark::Route);
    }
    // Declutter: where you are keeps its place, pins step aside, labels never overlap.
    let mut spots: Vec<Pos2> = Vec::new();
    let mut labels: Vec<Rect> = Vec::new();
    let here_s = here.map(|h| cam.to_screen(flat(h)));
    if let Some(h) = here_s {
        spots.push(h);
        labels.push(Rect::from_center_size(h, Vec2::splat(22.0)));
        marks.insert(0, Mark::You);
    }
    // Pins: where, the icon, its disc and ink, the name under it.
    let mut pins: Vec<(Pos2, &str, Color32, Color32, String)> = Vec::new();
    for (cp, kind, name) in &carriers {
        pins.push((cam.to_screen(flat(*cp)), icon::ANCHOR, carrier_colour(*kind), pal::WINDOW, name.clone()));
        if !marks.contains(&Mark::Carrier(*kind)) {
            marks.push(Mark::Carrier(*kind));
        }
    }
    if st.show_route
        && let Some((_, last, name)) = route_pts.last()
    {
        pins.push((cam.to_screen(flat(*last)), icon::FLAG_CHECKERED, ROUTE, pal::WINDOW, (*name).to_string()));
    }
    for (sp, names) in &ships {
        let label = if names.len() == 1 { names[0].clone() } else { format!("{} ships", names.len()) };
        pins.push((cam.to_screen(flat(*sp)), icon::ROCKET, pal::CONTROL, pal::TEXT, label));
    }
    if !ships.is_empty() {
        marks.push(Mark::Ships);
    }
    let mut drawn: Vec<(Pos2, &str, Color32, Color32, String)> = Vec::new();
    for (s, glyph, fill, ink, name) in pins {
        let mut at = s;
        let mut k = 0;
        while spots.iter().any(|q| q.distance(at) < 24.0) && k < 8 {
            k += 1;
            at = s + vec2(26.0 * k as f32, 0.0);
        }
        spots.push(at);
        if at != s {
            p.line_segment([s, at], Stroke::new(1.0, pal::TEXT.gamma_multiply(0.35)));
        }
        drawn.push((at, glyph, fill, ink, name));
    }
    if st.show_landmarks {
        for (n, lp) in LANDMARKS {
            let s = cam.to_screen(flat(*lp));
            if rect.expand(60.0).contains(s) {
                let d = 5.0;
                p.add(egui::Shape::convex_polygon(vec![s + vec2(0.0, -d), s + vec2(d, 0.0), s + vec2(0.0, d), s + vec2(-d, 0.0)], pal::TEXT, Stroke::new(1.0, pal::ISLAND.gamma_multiply(0.5))));
                if st.show_labels {
                    label(&p, &mut labels, s + vec2(0.0, 9.0), n);
                }
            }
        }
        marks.push(Mark::Landmark);
    }
    for (at, glyph, fill, ink, name) in &drawn {
        pin(&p, *at, glyph, *fill, *ink);
        if st.show_labels {
            label(&p, &mut labels, *at + vec2(0.0, 16.0), name);
        }
    }
    if let Some(h) = here_s {
        you_are_here(&p, h);
    }

    // Hover and click: the nearest thing within reach of the pointer.
    let hovered = resp.hover_pos().and_then(|hp| nearest(&picks, &cam, hp, 14.0));
    if let Some(h) = &hovered
        && !resp.dragged()
    {
        let s = cam.to_screen(h.flat());
        p.circle_stroke(s, dot + 5.0, Stroke::new(2.0, pal::TEXT));
        tooltip(&p, ui.visuals().popup_shadow, rect.shrink(space::S8), s, h, here);
    }
    if resp.clicked() {
        st.selected = hovered.cloned();
    }

    // What floats over the map, 16 in from its edges: search at the top left, the map's buttons at the top right, the
    // legend (or what's picked) at the bottom left, the scale at the bottom right.
    let inner = rect.shrink(space::S16);
    let buttons = 6.0 * CONTROL_H + 5.0 * space::S8;
    let search_w = (inner.width() - buttons - space::S16).clamp(140.0, 320.0);
    let mut top = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(inner.min, vec2(inner.width(), CONTROL_H))).layout(Layout::left_to_right(Align::Center)));
    if let Some(target) = search_box(&mut top, &mut st.search, &picks, search_w) {
        st.flight = Some((target.flat(), st.scale.max(0.6)));
        st.selected = Some(target);
    }
    top.with_layout(Layout::right_to_left(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = space::S8;
        if round_button(ui, icon::STACK, "Layers: what the map shows", st.show_layers).clicked() {
            st.show_layers = !st.show_layers;
        }
        if round_button(ui, icon::CORNERS_OUT, "Show all your travels", false).clicked() {
            let pts: Vec<[f64; 2]> = picks.iter().filter(|p| !matches!(p.kind, PickKind::Landmark)).map(Pick::flat).collect();
            if let Some(f) = fit(&pts, rect) {
                st.flight = Some(f);
            }
        }
        if round_button(ui, icon::GLOBE_HEMISPHERE_WEST, "Whole galaxy", false).clicked() {
            st.flight = fit(&[[GX.0 + 6000.0, GZ.0 + 4000.0], [GX.1 - 6000.0, GZ.1 - 4000.0]], rect);
        }
        if let Some(h) = here
            && round_button(ui, icon::NAVIGATION_ARROW, "Where you are", false).clicked()
        {
            st.flight = Some((flat(h), st.scale.max(1.0)));
        }
        if round_button(ui, icon::MINUS, "Zoom out", false).clicked() {
            st.flight = Some((st.center, (st.scale / 2.0).max(MIN_SCALE)));
        }
        if round_button(ui, icon::PLUS, "Zoom in", false).clicked() {
            st.flight = Some((st.center, (st.scale * 2.0).min(MAX_SCALE)));
        }
    });
    if st.show_layers {
        egui::Area::new(ui.id().with("map-layers"))
            .pivot(Align2::RIGHT_TOP)
            .fixed_pos(pos2(inner.right(), inner.top() + CONTROL_H + space::S8))
            .constrain_to(rect)
            .show(ui.ctx(), |ui| {
                widgets::popover_frame(ui.style()).show(ui, |ui| {
                    ui.set_width(LAYERS_W.min(inner.width()) - 2.0 * space::S16);
                    ui.label(role::CARD_TITLE.text("Show on the map"));
                    ui.add_space(space::S4);
                    widgets::toggle(ui, &mut st.show_route, "Travels and route");
                    widgets::toggle(ui, &mut st.show_assets, "Carriers and ships");
                    widgets::toggle(ui, &mut st.show_landmarks, "Landmarks");
                    widgets::toggle(ui, &mut st.show_labels, "Names");
                });
            });
    }
    scale_bar(&p, &cam, inner);

    // The bottom left: what's picked, or else the legend.
    let corner_at = pos2(inner.left(), inner.bottom());
    if let Some(sel) = st.selected.clone() {
        let w = PICKED_W.min(inner.width());
        egui::Area::new(ui.id().with("map-picked")).pivot(Align2::LEFT_BOTTOM).fixed_pos(corner_at).constrain_to(rect).show(ui.ctx(), |ui| {
            widgets::popover_frame(ui.style()).show(ui, |ui| {
                ui.set_width(w - 2.0 * space::S16);
                let (close, plot) = picked_card(ui, &sel, here);
                if close {
                    st.selected = None;
                }
                if let Some(system) = plot {
                    action = Some(MapAction::PlotTo(system));
                }
            });
        });
    } else {
        let w = LEGEND_W.min(inner.width() - buttons.min(inner.width() / 2.0));
        egui::Area::new(ui.id().with("map-legend")).pivot(Align2::LEFT_BOTTOM).fixed_pos(corner_at).constrain_to(rect).interactable(false).show(ui.ctx(), |ui| {
            widgets::popover_frame(ui.style()).inner_margin(egui::Margin::symmetric(space::S16 as i8, space::S12 as i8)).show(ui, |ui| {
                ui.set_max_width(w - 2.0 * space::S16);
                legend_card(ui, gs, &marks);
            });
        });
    }
    action
}

/// The room the map's overlays take at its edges when it frames something: at either side, at the top (the search and
/// the buttons) and at the bottom (the legend).
const FRAME_SIDE: f32 = 64.0;
const FRAME_TOP: f32 = 80.0;
const FRAME_BOTTOM: f32 = 136.0;

/// Camera that fits `pts` into `rect`, clear of what floats over the map.
fn fit(pts: &[[f64; 2]], rect: Rect) -> Option<([f64; 2], f64)> {
    fit_within(pts, rect, Frame { side: FRAME_SIDE, top: FRAME_TOP, bottom: FRAME_BOTTOM }, 60.0, (MIN_SCALE, MAX_SCALE))
}

/// The room a map keeps clear at its edges when it frames something, in points.
#[derive(Clone, Copy)]
pub(crate) struct Frame {
    pub(crate) side: f32,
    pub(crate) top: f32,
    pub(crate) bottom: f32,
}

/// The camera (centre, scale) that fits `pts` into `rect` clear of `frame`: never closer than `least` light years
/// across, the scale within `scales`. `None` without points.
pub(crate) fn fit_within(pts: &[[f64; 2]], rect: Rect, frame: Frame, least: f64, scales: (f64, f64)) -> Option<([f64; 2], f64)> {
    let first = pts.first()?;
    let (mut x0, mut x1, mut z0, mut z1) = (first[0], first[0], first[1], first[1]);
    for p in pts {
        x0 = x0.min(p[0]);
        x1 = x1.max(p[0]);
        z0 = z0.min(p[1]);
        z1 = z1.max(p[1]);
    }
    let w = (x1 - x0).max(least);
    let h = (z1 - z0).max(least);
    let room = Vec2::new((rect.width() - 2.0 * frame.side).max(60.0), (rect.height() - frame.top - frame.bottom).max(60.0));
    let s = (f64::from(room.x) / w).min(f64::from(room.y) / h).clamp(scales.0, scales.1);
    // The room's middle is above the map's (more is covered at the bottom): the camera looks that much further south,
    // so the points' middle lands in the room's.
    let below = f64::from((frame.top - frame.bottom) / 2.0);
    Some(([(x0 + x1) / 2.0, (z0 + z1) / 2.0 + below / s], s))
}

/// How a kind of pick ranks when several are within reach: where you are first, landmarks and visited systems last.
fn rank(k: &PickKind) -> u8 {
    match k {
        PickKind::Here => 0,
        PickKind::Carrier(_) | PickKind::Ship { .. } => 1,
        PickKind::Route { .. } => 2,
        PickKind::Landmark => 3,
        PickKind::Visited { .. } => 4,
    }
}

fn nearest<'a>(picks: &'a [Pick], cam: &Camera, at: Pos2, reach: f32) -> Option<&'a Pick> {
    picks
        .iter()
        .filter_map(|p| {
            let d = cam.to_screen(p.flat()).distance(at);
            (d <= reach).then_some((d + f32::from(rank(&p.kind)) * 2.0, p))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, p)| p)
}

/// Faint grid at 1 / 10 / 100 / 1000 ly steps once the galaxy image runs out of detail.
pub(crate) fn grid(p: &egui::Painter, cam: &Camera) {
    if cam.scale < 0.02 {
        return;
    }
    // Pick a step that is 60–600 points on screen.
    let mut step = 1.0;
    while step * cam.scale < 70.0 {
        step *= 10.0;
    }
    let a = cam.to_world(cam.rect.min);
    let b = cam.to_world(cam.rect.max);
    let alpha = ((cam.scale - 0.02) / 0.2).clamp(0.0, 1.0) as f32;
    let stroke = Stroke::new(1.0, pal::TEXT.gamma_multiply(0.04 * alpha));
    let mut x = (a[0] / step).floor() * step;
    while x <= b[0] {
        let sx = cam.to_screen([x, 0.0]).x;
        p.vline(sx, cam.rect.y_range(), stroke);
        x += step;
    }
    let mut z = (b[1] / step).floor() * step;
    while z <= a[1] {
        let sy = cam.to_screen([0.0, z]).y;
        p.hline(cam.rect.x_range(), sy, stroke);
        z += step;
    }
}

/// Where you are: the accent's dot in a light ring, on a soft halo (static: no idle repaints).
pub(crate) fn you_are_here(p: &egui::Painter, s: Pos2) {
    p.circle_filled(s, 18.0, pal::ACCENT.gamma_multiply(0.16));
    p.circle_filled(s + vec2(0.0, 1.0), 9.0, pal::ISLAND.gamma_multiply(0.3));
    p.circle_filled(s, 8.5, pal::TEXT);
    p.circle_filled(s, 6.5, pal::ACCENT);
}

/// A map pin: a disc in its colour with a light rim, a soft shadow and an icon.
fn pin(p: &egui::Painter, s: Pos2, glyph: &str, fill: Color32, ink: Color32) {
    p.circle_filled(s + vec2(0.0, 1.5), PIN_R, pal::ISLAND.gamma_multiply(0.35));
    p.circle_filled(s, PIN_R, fill);
    p.circle_stroke(s, PIN_R, Stroke::new(1.5, pal::TEXT));
    p.text(s, Align2::CENTER_CENTER, glyph, FontId::proportional(PIN_ICON), ink);
}

/// A name on the map, 12 pt on a dark pill, left out when it would overlap one already placed.
fn label(p: &egui::Painter, placed: &mut Vec<Rect>, top: Pos2, text: &str) {
    let look = role::LABEL.with_color(pal::TEXT);
    let g = p.layout_no_wrap(text.to_owned(), look.font(), look.color);
    let pad = vec2(space::S8, 2.0);
    let r = Rect::from_center_size(top + vec2(0.0, g.size().y / 2.0 + pad.y), g.size() + 2.0 * pad);
    if placed.iter().any(|q| q.expand(2.0).intersects(r)) {
        return;
    }
    placed.push(r);
    p.rect_filled(r, corner::ROUND, pal::WINDOW.gamma_multiply(0.85));
    p.galley(r.min + pad, g, look.color);
}

/// What the pointer is over: its name and what it is, on a floating card beside it, kept inside `bounds`.
fn tooltip(p: &egui::Painter, shadow: egui::Shadow, bounds: Rect, s: Pos2, pick: &Pick, here: Option<[f64; 3]>) {
    let mut sub = pick.what();
    if !pick.is_system() {
        sub = format!("{sub} · in {}", pick.system);
    }
    if let Some(away) = pick.away(here) {
        sub = format!("{sub} · {away}");
    }
    let title = p.layout_no_wrap(pick.name.clone(), role::BODY.semibold().font(), pal::TEXT);
    let detail = p.layout_no_wrap(sub, role::SECONDARY.font(), pal::DIM);
    let pad = vec2(space::S12, space::S8);
    let w = title.size().x.max(detail.size().x) + 2.0 * pad.x;
    let th = title.size().y;
    let h = th + 2.0 + detail.size().y + 2.0 * pad.y;
    let mut r = Rect::from_min_size(s + vec2(14.0, -h - 10.0), vec2(w, h));
    if r.right() > bounds.right() {
        r = r.translate(vec2(-(w + 28.0), 0.0));
    }
    if r.top() < bounds.top() {
        r = r.translate(vec2(0.0, h + 20.0));
    }
    p.add(shadow.as_shape(r, corner::CALLOUT));
    p.rect_filled(r, corner::CALLOUT, pal::CARD);
    p.rect_stroke(r, corner::CALLOUT, Stroke::new(1.0, pal::CARD_HI), egui::StrokeKind::Inside);
    p.galley(r.min + pad, title, pal::TEXT);
    p.galley(r.min + pad + vec2(0.0, th + 2.0), detail, pal::DIM);
}

/// Distance scale, bottom right.
pub(crate) fn scale_bar(p: &egui::Painter, cam: &Camera, inner: Rect) {
    let target = 110.0 / cam.scale;
    let pow = 10f64.powf(target.log10().floor());
    let step = [1.0, 2.0, 5.0].iter().map(|m| m * pow).rfind(|s| *s <= target).unwrap_or(pow);
    let w = (step * cam.scale) as f32;
    let y = inner.bottom() - 6.0;
    let x1 = inner.right();
    let x0 = x1 - w;
    let s = Stroke::new(2.0, pal::TEXT.gamma_multiply(0.8));
    p.line_segment([pos2(x0, y), pos2(x1, y)], s);
    p.line_segment([pos2(x0, y - 4.0), pos2(x0, y + 1.0)], s);
    p.line_segment([pos2(x1, y - 4.0), pos2(x1, y + 1.0)], s);
    let text = if step >= 1000.0 { format!("{} ly", nexus_data::names::group_digits(step as i64)) } else { format!("{step} ly") };
    let look = role::LABEL.tabular().with_color(pal::TEXT);
    p.text(pos2(x1, y - 7.0), Align2::RIGHT_BOTTOM, text, look.font(), look.color);
}

/// The legend card: how far you've been, and what the map's marks are (those it shows).
fn legend_card(ui: &mut Ui, gs: &GameState, marks: &[Mark]) {
    let figure = role::SECONDARY.semibold().with_color(pal::TEXT);
    let mut job = egui::text::LayoutJob::default();
    job.append(&nexus_data::names::group_digits(gs.history.visited.len() as i64), 0.0, figure.format());
    job.append(" systems visited · ", 0.0, role::SECONDARY.format());
    job.append(&nexus_data::names::group_digits(gs.history.total_distance_ly as i64), 0.0, figure.format());
    job.append(" ly travelled", 0.0, role::SECONDARY.format());
    ui.add(egui::Label::new(job).wrap());
    if marks.is_empty() {
        return;
    }
    ui.add_space(space::S8 - ui.spacing().item_spacing.y);
    marks_row(ui, marks);
}

/// The marks of the legend, each its swatch and its name, 12 pt `DIM`; 16 apart, wrapping onto lines 6 apart.
fn marks_row(ui: &mut Ui, marks: &[Mark]) {
    const SWATCH: f32 = 16.0;
    let line = role::LABEL.line;
    let look = role::LABEL.with_color(pal::DIM);
    let avail = ui.available_width();
    let laid: Vec<_> = marks
        .iter()
        .map(|m| {
            let g = ui.painter().layout_no_wrap(m.label().to_owned(), look.font(), look.color);
            let w = SWATCH + 6.0 + g.size().x;
            (*m, g, w)
        })
        .collect();
    let mut at = Vec::with_capacity(laid.len());
    let (mut x, mut y, mut width) = (0.0_f32, 0.0_f32, 0.0_f32);
    for (_, _, w) in &laid {
        if x > 0.0 && x + w > avail {
            x = 0.0;
            y += line + 6.0;
        }
        at.push(vec2(x, y));
        x += w + space::S16;
        width = width.max(x - space::S16);
    }
    let (rect, _) = ui.allocate_exact_size(vec2(width.min(avail), y + line), Sense::hover());
    let p = ui.painter();
    for ((m, g, _), off) in laid.into_iter().zip(at) {
        let top = rect.min + off;
        let c = pos2(top.x + SWATCH / 2.0, top.y + line / 2.0);
        swatch(p, c, m);
        p.galley(pos2(top.x + SWATCH + 6.0, c.y - g.size().y / 2.0), g, look.color);
    }
}

/// A mark as the map draws it, small, centred on `c`.
fn swatch(p: &egui::Painter, c: Pos2, m: Mark) {
    match m {
        Mark::You => {
            p.circle_filled(c, 6.0, pal::TEXT);
            p.circle_filled(c, 4.5, pal::ACCENT);
        }
        Mark::Visited => {
            p.circle_filled(c, 3.5, VISITED);
        }
        Mark::Travels => {
            p.line_segment([c - vec2(8.0, 0.0), c + vec2(8.0, 0.0)], Stroke::new(1.5, TRAVELS));
        }
        Mark::Route => {
            let s = Stroke::new(2.0, ROUTE);
            p.line_segment([c - vec2(8.0, 0.0), c - vec2(2.0, 0.0)], s);
            p.line_segment([c + vec2(2.0, 0.0), c + vec2(8.0, 0.0)], s);
        }
        Mark::Carrier(k) => {
            p.circle_filled(c, 6.0, carrier_colour(k));
            p.circle_stroke(c, 6.0, Stroke::new(1.0, pal::TEXT));
        }
        Mark::Ships => {
            p.circle_filled(c, 6.0, pal::CONTROL);
            p.circle_stroke(c, 6.0, Stroke::new(1.0, pal::TEXT));
        }
        Mark::Landmark => {
            let d = 4.5;
            p.add(egui::Shape::convex_polygon(vec![c + vec2(0.0, -d), c + vec2(d, 0.0), c + vec2(0.0, d), c + vec2(-d, 0.0)], pal::TEXT, Stroke::NONE));
        }
    }
}

/// The card of what's picked on the map: its name (a system's with a copy button), what it is, the system it's in for
/// a carrier or a ship (with its copy button), how far it is, and Plot route. Returns whether it was closed, and the
/// system to plot a route to.
fn picked_card(ui: &mut Ui, sel: &Pick, here: Option<[f64; 3]>) -> (bool, Option<String>) {
    let mut close = false;
    let mut plot = None;
    ui.horizontal(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if widgets::icon_button(ui, icon::X, "Close").clicked() {
                close = true;
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                if sel.is_system() {
                    widgets::system_name(ui, &sel.name, role::PANEL_TITLE);
                } else {
                    ui.add(egui::Label::new(role::PANEL_TITLE.text(&sel.name)).truncate());
                }
            });
        });
    });
    ui.spacing_mut().item_spacing.y = space::S4;
    ui.add(egui::Label::new(role::SECONDARY.text(sel.what())).wrap());
    if !sel.is_system() {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = space::S8;
            ui.label(role::SECONDARY.text(icon::MAP_PIN));
            widgets::system_name(ui, &sel.system, role::BODY);
        });
    }
    if let Some(away) = sel.away(here) {
        ui.label(role::SECONDARY.text(away));
    }
    if sel.kind != PickKind::Here && !sel.system.is_empty() {
        ui.add_space(space::S12 - ui.spacing().item_spacing.y);
        if widgets::primary_button(ui, &format!("{} Plot route", icon::NAVIGATION_ARROW)).on_hover_text(format!("Opens Navigation with {} as the destination", sel.system)).clicked() {
            plot = Some(sel.system.clone());
        }
    }
    (close, plot)
}

/// A round button over the map, as the toolbar's: its icon in the accent while what it opens is open.
fn round_button(ui: &mut Ui, glyph: &str, tip: &str, on: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(CONTROL_H), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, true, on, tip));
    let hovered = resp.hovered() || resp.has_focus();
    let p = ui.painter();
    // It floats over the map: the popovers' shadow under it.
    p.add(ui.visuals().popup_shadow.as_shape(rect, corner::ROUND));
    p.rect_filled(rect, corner::ROUND, if hovered { ui.visuals().widgets.hovered.weak_bg_fill } else { pal::CARD });
    p.rect_stroke(rect, corner::ROUND, Stroke::new(1.0, pal::CARD_HI), egui::StrokeKind::Inside);
    let ink = if on {
        pal::ACCENT
    } else if hovered {
        pal::TEXT
    } else {
        pal::DIM
    };
    p.text(rect.center(), Align2::CENTER_CENTER, glyph, FontId::proportional(BUTTON_ICON), ink);
    resp.on_hover_text(tip)
}

/// What a search finds: anything on the map whose name holds the words typed (visited systems, your route, carriers and
/// ships, landmarks), names that start with them first, each name once, six at most.
fn search_hits(picks: &[Pick], typed: &str) -> Vec<Pick> {
    let q = typed.trim().to_lowercase();
    if q.chars().count() < 2 {
        return Vec::new();
    }
    let mut hits: Vec<&Pick> = picks.iter().filter(|p| p.name.to_lowercase().contains(&q)).collect();
    hits.sort_by_key(|h| (!h.name.to_lowercase().starts_with(&q), rank(&h.kind), h.name.len()));
    let mut seen = std::collections::HashSet::new();
    hits.into_iter().filter(|h| seen.insert(h.name.to_lowercase())).take(6).cloned().collect()
}

/// The search field over the map, as the toolbar's capsule, with what it finds in a popover under it. Enter takes the
/// first. Returns the place picked.
fn search_box(ui: &mut Ui, text: &mut String, picks: &[Pick], width: f32) -> Option<Pick> {
    const ICON: f32 = 15.0;
    let (rect, back) = ui.allocate_exact_size(vec2(width, CONTROL_H), Sense::click());
    let back = back.on_hover_cursor(egui::CursorIcon::Text);
    // The capsule goes under the text, once it's known whether the field has focus.
    let under = ui.painter().add(egui::Shape::Noop);
    let field = Rect::from_min_max(pos2(rect.left() + space::S12 + ICON + space::S8, rect.top()), pos2(rect.right() - space::S12, rect.bottom()));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(field).layout(Layout::left_to_right(Align::Center)));
    let edit = child.add(
        egui::TextEdit::singleline(text)
            .frame(egui::Frame::NONE)
            .font(role::BODY.font())
            .text_color(pal::TEXT)
            .hint_text(role::BODY.with_color(pal::DIM).text("Search your galaxy"))
            .desired_width(field.width())
            .vertical_align(Align::Center),
    );
    if back.clicked() {
        edit.request_focus();
    }
    let rim = if edit.has_focus() {
        pal::ACCENT
    } else if back.hovered() || edit.hovered() {
        pal::CONTROL
    } else {
        pal::CARD_HI
    };
    let capsule: Vec<egui::Shape> = vec![
        ui.visuals().popup_shadow.as_shape(rect, corner::ROUND).into(),
        egui::epaint::RectShape::filled(rect, corner::ROUND, pal::CARD).into(),
        egui::epaint::RectShape::stroke(rect, corner::ROUND, Stroke::new(1.0, rim), egui::StrokeKind::Inside).into(),
    ];
    ui.painter().set(under, capsule);
    ui.painter().text(pos2(rect.left() + space::S12 + ICON / 2.0, rect.center().y), Align2::CENTER_CENTER, icon::MAGNIFYING_GLASS, FontId::proportional(ICON), pal::DIM);
    let hits = search_hits(picks, text);
    if text.trim().chars().count() < 2 {
        return None;
    }
    let mut chosen = None;
    if edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
        chosen = hits.first().cloned();
    }
    egui::Area::new(ui.id().with("map-search"))
        .fixed_pos(rect.left_bottom() + vec2(0.0, space::S8))
        .order(egui::Order::Foreground)
        .show(ui.ctx(), |ui| {
            widgets::popover_frame(ui.style()).inner_margin(egui::Margin::same(space::S8 as i8)).show(ui, |ui| {
                let w = width.max(280.0) - 2.0 * space::S8;
                ui.set_width(w);
                ui.spacing_mut().item_spacing.y = 0.0;
                if hits.is_empty() {
                    ui.add_space(space::S8);
                    ui.horizontal(|ui| {
                        ui.add_space(space::S8);
                        ui.label(role::SECONDARY.text("Nothing on the map by that name"));
                    });
                    ui.add_space(space::S8);
                }
                for h in &hits {
                    if hit_row(ui, h, w).clicked() {
                        chosen = Some(h.clone());
                    }
                }
            });
        });
    if chosen.is_some() {
        text.clear();
    }
    chosen
}

/// One place in the search's list: its name and, at the right, what it is.
fn hit_row(ui: &mut Ui, h: &Pick, width: f32) -> egui::Response {
    const H: f32 = 34.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(width, H), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        if resp.hovered() || resp.has_focus() {
            p.rect_filled(rect, corner::CONTROL, pal::CARD_HI);
        }
        let kind = match &h.kind {
            PickKind::Here => "Where you are".to_string(),
            PickKind::Visited { .. } => "Visited".to_string(),
            PickKind::Route { .. } => "On your route".to_string(),
            PickKind::Carrier(k) => k.label().to_string(),
            PickKind::Ship { .. } => "Your ship".to_string(),
            PickKind::Landmark => "Landmark".to_string(),
        };
        let kind = p.layout_no_wrap(kind, role::SECONDARY.font(), pal::DIM);
        let room = (rect.width() - kind.size().x - 3.0 * space::S8).max(40.0);
        let mut job = egui::text::LayoutJob::single_section(h.name.clone(), role::BODY.with_color(pal::TEXT).format());
        job.wrap = egui::text::TextWrapping::truncate_at_width(room);
        let name = p.layout_job(job);
        p.galley(pos2(rect.left() + space::S8, rect.center().y - name.size().y / 2.0), name, pal::TEXT);
        p.galley(pos2(rect.right() - space::S8 - kind.size().x, rect.center().y - kind.size().y / 2.0), kind, pal::DIM);
    }
    resp
}

/// Starts painting the galaxy on a worker thread the first time, then uploads it as a texture.
fn ensure_galaxy(ctx: &egui::Context, st: &mut MapUi) {
    if st.texture.is_some() {
        return;
    }
    if let Some(img) = st.image.lock().take() {
        st.texture = Some(ctx.load_texture("galaxy", img, egui::TextureOptions::LINEAR));
        return;
    }
    if !st.painting {
        st.painting = true;
        let slot = st.image.clone();
        let ctx = ctx.clone();
        let _ = std::thread::Builder::new().name("galaxy-paint".into()).spawn(move || {
            *slot.lock() = Some(galaxy_image());
            ctx.request_repaint();
        });
    }
}

/// Hash-based value noise in [0, 1].
fn noise(x: f64, y: f64) -> f64 {
    fn h(i: i64, j: i64) -> f64 {
        let mut n = (i.wrapping_mul(374_761_393) ^ j.wrapping_mul(668_265_263)) as u64;
        n = (n ^ (n >> 13)).wrapping_mul(1_274_126_177);
        ((n ^ (n >> 16)) & 0xffff) as f64 / 65535.0
    }
    let (xi, yi) = (x.floor() as i64, y.floor() as i64);
    let (xf, yf) = (x - x.floor(), y - y.floor());
    let s = |t: f64| t * t * (3.0 - 2.0 * t);
    let (u, v) = (s(xf), s(yf));
    let a = h(xi, yi) + (h(xi + 1, yi) - h(xi, yi)) * u;
    let b = h(xi, yi + 1) + (h(xi + 1, yi + 1) - h(xi, yi + 1)) * u;
    a + (b - a) * v
}

fn fbm(x: f64, y: f64) -> f64 {
    let mut sum = 0.0;
    let mut amp = 0.5;
    let mut f = 1.0;
    for _ in 0..4 {
        sum += amp * noise(x * f, y * f);
        f *= 2.03;
        amp *= 0.5;
    }
    sum
}

/// A barred spiral matching Elite's galaxy: the core at Sagittarius A*, Sol near the rim, Colonia
/// and Beagle Point where they belong.
fn galaxy_image() -> egui::ColorImage {
    let mut px = vec![Color32::TRANSPARENT; TEX * TEX];
    let bar_angle: f64 = 0.45;
    let (bs, bc) = bar_angle.sin_cos();
    let pitch: f64 = 12.5f64.to_radians();
    let k = 1.0 / pitch.tan();
    for j in 0..TEX {
        let z = GZ.1 - (j as f64 + 0.5) / TEX as f64 * (GZ.1 - GZ.0);
        for i in 0..TEX {
            let x = GX.0 + (i as f64 + 0.5) / TEX as f64 * (GX.1 - GX.0);
            let (dx, dz) = (x - CORE.0, z - CORE.1);
            let r = (dx * dx + dz * dz).sqrt().max(1.0);
            let theta = dz.atan2(dx);
            // Bulge and bar.
            let bulge = (-(r / 2600.0).powf(1.5)).exp();
            let (u, v) = (dx * bc + dz * bs, -dx * bs + dz * bc);
            let bar = (-(u / 8200.0).powi(2) - (v / 2300.0).powi(2)).exp();
            // Logarithmic spiral arms: two major, two minor.
            let phase = theta - k * (r / 4000.0).ln();
            let major = (0.5 + 0.5 * (2.0 * phase).cos()).powi(5);
            let minor = (0.5 + 0.5 * (2.0 * phase + std::f64::consts::FRAC_PI_2).cos()).powi(7) * 0.55;
            let arms = (major + minor) * (((r - 5000.0) / 4000.0).clamp(0.0, 1.0));
            // Dust lane on the inside edge of each major arm.
            let dust = (0.5 + 0.5 * (2.0 * (phase + 0.32)).cos()).powi(9) * ((r - 4000.0) / 6000.0).clamp(0.0, 1.0);
            let disk = (-r / 13_500.0).exp() * (1.0 - ((r - 40_000.0) / 7000.0).clamp(0.0, 1.0));
            let n = fbm(x / 2600.0, z / 2600.0);
            let clumps = fbm(x / 900.0 + 31.0, z / 900.0 - 17.0);
            let arm_light = disk * (0.20 + 1.05 * arms * (0.55 + 0.9 * clumps)) * (0.75 + 0.5 * n) * (1.0 - 0.55 * dust);
            let core_light = bulge * 1.25 + bar * 0.7;
            let total = (arm_light * 1.6 + core_light).min(1.4);
            if total < 0.004 {
                continue;
            }
            // Warm core, blue-white arms, a touch of pink star-forming regions in the arms.
            let warm = (core_light / (core_light + arm_light + 1e-6)).clamp(0.0, 1.0);
            let pink = ((clumps - 0.62) * 6.0).clamp(0.0, 1.0) * arms * 0.6;
            let (cr, cg, cb) = (
                170.0 * (1.0 - warm) + 255.0 * warm,
                190.0 * (1.0 - warm) + 222.0 * warm,
                255.0 * (1.0 - warm) + 170.0 * warm,
            );
            let (cr, cg, cb) = (cr + (255.0 - cr) * pink, cg * (1.0 - 0.35 * pink), cb * (1.0 - 0.15 * pink));
            let a = (total.powf(0.8) * 255.0).clamp(0.0, 255.0);
            px[j * TEX + i] = Color32::from_rgba_unmultiplied(cr as u8, cg as u8, cb as u8, a as u8);
        }
    }
    // A sprinkle of bright stars across the disc.
    let mut seed: u64 = 0x9e37_79b9_7f4a_7c15;
    for _ in 0..9000 {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        let i = (seed % TEX as u64) as usize;
        let j = ((seed >> 20) % TEX as u64) as usize;
        let cur = px[j * TEX + i];
        if cur.a() > 20 {
            let b = (cur.a() as f32 / 255.0 * 1.6).min(1.0);
            px[j * TEX + i] = Color32::from_rgba_unmultiplied(255, 255, 255, (200.0 * b + 55.0) as u8);
        }
    }
    egui::ColorImage::new([TEX, TEX], px)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(name: &str, kind: PickKind) -> Pick {
        Pick::system(name, [0.0, 0.0, 0.0], kind)
    }

    #[test]
    fn a_search_finds_each_name_once_starts_first() {
        let picks = vec![
            at("Colonia", PickKind::Landmark),
            at("Col 285 Sector KS-T d3-41", PickKind::Visited { visits: 1, last: Timestamp::ZERO }),
            at("Col 285 Sector KS-T d3-41", PickKind::Route { stop: 2 }),
            at("Eol Prou RS-T d3-19", PickKind::Visited { visits: 2, last: Timestamp::ZERO }),
        ];
        let hits = search_hits(&picks, "col");
        let names: Vec<_> = hits.iter().map(|h| (h.name.as_str(), rank(&h.kind))).collect();
        // Both start with "col": the route's stop ranks before the same system visited, and the landmark after it.
        assert_eq!(names, vec![("Col 285 Sector KS-T d3-41", 2), ("Colonia", 3)]);
        assert!(search_hits(&picks, "c").is_empty(), "one letter finds nothing yet");
        assert_eq!(search_hits(&picks, "prou").len(), 1);
    }

    #[test]
    fn framing_keeps_clear_of_the_controls_and_the_legend() {
        let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(1000.0, 700.0));
        let pts = [[0.0, 0.0], [100.0, 300.0], [-40.0, 120.0]];
        let (center, scale) = fit(&pts, rect).expect("points to frame");
        let cam = Camera { rect, center, scale };
        for p in pts {
            let s = cam.to_screen(p);
            assert!(s.y >= FRAME_TOP - 0.5 && s.y <= rect.height() - FRAME_BOTTOM + 0.5, "{s:?}");
            assert!(s.x >= FRAME_SIDE - 0.5 && s.x <= rect.width() - FRAME_SIDE + 0.5, "{s:?}");
        }
    }

    #[test]
    fn distances_are_the_real_ones_not_the_maps() {
        // Shinrarta Dezhra from Sol: the map shows x and z only, the card says the whole distance.
        let here = Some([0.0, 0.0, 0.0]);
        let shinrarta = at("Shinrarta Dezhra", PickKind::Landmark);
        let shinrarta = Pick { pos: LANDMARKS[1].1, ..shinrarta };
        assert_eq!(shinrarta.away(here).as_deref(), Some("64.4 ly from you"));
        assert_eq!(at("Sol", PickKind::Here).away(here), None, "where you are is no distance away");
    }
}
