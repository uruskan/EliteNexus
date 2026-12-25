//! Seasonal Christmas atmosphere (20 December – 2 January): a studio-shaded Santa hat on the
//! sidebar's app tile, evergreen pine garland with glowing incandescent header lights, a Dashboard
//! "Merry Christmas, CMDR" holly badge, and lush 4-layer falling snow that accumulates into a
//! 2-layer 3D wavy snowbank along the bottom edge — pausing automatically (zero repaints) while
//! Elite Nexus is in the background so Elite Dangerous keeps its full frame rate.

use crate::theme::{corner, pal, role};
use egui::{
    Align2, Color32, ColorImage, CornerRadius, Margin, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind,
    TextureHandle, TextureOptions, Ui, Vec2, pos2,
};
use egui_phosphor::regular as icon;
use parking_lot::Mutex;
use std::ops::RangeInclusive;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const SANTA_HAT_PNG: &[u8] = include_bytes!("../../../data/christmas/santa-hat.png");
const HOLLY_PNG: &[u8] = include_bytes!("../../../data/christmas/holly.png");

const BINS: usize = 96;
const MAX_DRIFT: f32 = 24.0;
const FLAKES: usize = 95;

/// Converts UTC Unix seconds to `(year, month, day)` using Howard Hinnant's civil-from-days algorithm.
pub fn ymd_from_unix_secs(secs: i64) -> (i32, u32, u32) {
    let days = secs.div_euclid(86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = (z - era * 146_097) as u32;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(m <= 2);
    (year as i32, m, d)
}

/// True from 20 December through 2 January inclusive.
pub fn is_christmas_date(month: u32, day: u32) -> bool {
    (month == 12 && (20..=31).contains(&day)) || (month == 1 && (1..=2).contains(&day))
}

/// Whether today's UTC date falls inside the Christmas season (20 December – 2 January).
pub fn in_season() -> bool {
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    let (_, month, day) = ymd_from_unix_secs(secs);
    is_christmas_date(month, day)
}

fn shot_requests_christmas(shot_tab: Option<&str>) -> bool {
    shot_tab.is_some_and(|t| t.split(',').any(|p| p.trim().eq_ignore_ascii_case("christmas")))
}

/// Whether Christmas effects should paint this frame.
/// Screenshot runs keep them off unless `--tab christmas` is requested so layout checks stay deterministic.
pub fn active(enabled: bool, is_shot: bool, shot_tab: Option<&str>) -> bool {
    if is_shot { shot_requests_christmas(shot_tab) } else { enabled && in_season() }
}

/// Whether the one-click toggles (sidebar icon, toolbar snowflake button, Settings › Display switch) should appear.
pub fn show_controls(enabled: bool, is_shot: bool, shot_tab: Option<&str>) -> bool {
    if is_shot { shot_requests_christmas(shot_tab) } else { in_season() || !enabled }
}

// ---------------------------------------------------------------------------------------------
// GPU textures (uploaded once per egui::Context)

struct ChristmasAssets {
    santa_hat: Option<TextureHandle>,
    holly: Option<TextureHandle>,
    glow: TextureHandle,
    orb: TextureHandle,
    crystal: TextureHandle,
}

fn decode_png_texture(ctx: &egui::Context, name: &str, bytes: &[u8]) -> Option<TextureHandle> {
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    let color_image = ColorImage::from_rgba_unmultiplied(size, img.as_raw());
    Some(ctx.load_texture(name, color_image, TextureOptions::LINEAR))
}

/// Smooth Gaussian radial bloom (64×64) for warm incandescent fairy lights and luminous bokeh snow.
fn build_glow_image() -> ColorImage {
    const N: usize = 64;
    let mut pixels = vec![Color32::TRANSPARENT; N * N];
    let half = (N as f32 - 1.0) * 0.5;
    for y in 0..N {
        for x in 0..N {
            let dx = (x as f32 - half) / half;
            let dy = (y as f32 - half) / half;
            let r2 = dx * dx + dy * dy;
            if r2 < 1.0 {
                let r = r2.sqrt();
                let edge = (1.0 - r).clamp(0.0, 1.0);
                let smooth = edge * edge * (3.0 - 2.0 * edge);
                let g = (-r2 * 4.4).exp() * smooth;
                let a = (g.clamp(0.0, 1.0) * 255.0).round() as u8;
                pixels[y * N + x] = Color32::from_white_alpha(a);
            }
        }
    }
    ColorImage { size: [N, N], source_size: Vec2::splat(N as f32), pixels }
}

/// Bright crisp snow orb with a smooth feathered halo (64×64).
fn build_orb_image() -> ColorImage {
    const N: usize = 64;
    let mut pixels = vec![Color32::TRANSPARENT; N * N];
    let half = (N as f32 - 1.0) * 0.5;
    for y in 0..N {
        for x in 0..N {
            let dx = (x as f32 - half) / half;
            let dy = (y as f32 - half) / half;
            let r = (dx * dx + dy * dy).sqrt();
            if r < 1.0 {
                // Bright solid core up to r=0.45, smooth snowy falloff to r=1.0.
                let alpha = if r <= 0.42 {
                    1.0
                } else {
                    let t = ((1.0 - r) / 0.58).clamp(0.0, 1.0);
                    t * t * (3.0 - 2.0 * t)
                };
                let a = (alpha * 255.0).round() as u8;
                pixels[y * N + x] = Color32::from_white_alpha(a);
            }
        }
    }
    ColorImage { size: [N, N], source_size: Vec2::splat(N as f32), pixels }
}

/// Distance from point `(px, py)` to segment `(ax, ay)-(bx, by)`.
fn seg_dist(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let (vx, vy) = (bx - ax, by - ay);
    let (wx, wy) = (px - ax, py - ay);
    let len2 = vx * vx + vy * vy;
    let t = if len2 > 1e-6 { ((wx * vx + wy * vy) / len2).clamp(0.0, 1.0) } else { 0.0 };
    let (cx, cy) = (ax + t * vx, ay + t * vy);
    ((px - cx).powi(2) + (py - cy).powi(2)).sqrt()
}

/// Supersampled 6-fold symmetric smooth ice-crystal snowflake sprite (64×64).
fn build_crystal_image() -> ColorImage {
    const N: usize = 64;
    let mut pixels = vec![Color32::TRANSPARENT; N * N];
    let half = (N as f32 - 1.0) * 0.5;

    let sample_alpha = |u: f32, v: f32| -> f32 {
        let r = (u * u + v * v).sqrt();
        if r > 0.96 {
            return 0.0;
        }
        // Fold into 60-degree wedge symmetric across the +X axis.
        let mut ang = v.atan2(u).rem_euclid(std::f32::consts::FRAC_PI_3);
        if ang > std::f32::consts::FRAC_PI_6 {
            ang = std::f32::consts::FRAC_PI_3 - ang;
        }
        let px = r * ang.cos();
        let py = r * ang.sin();

        // Main arm along +X, two crisp V-branches, and hexagonal core.
        let d_arm = seg_dist(px, py, 0.0, 0.0, 0.86, 0.0) - 0.044;
        let d_b1 = seg_dist(px, py, 0.38, 0.0, 0.58, 0.22) - 0.032;
        let d_b2 = seg_dist(px, py, 0.62, 0.0, 0.77, 0.16) - 0.028;
        let d_core = (r - 0.15).max(0.0);
        let d = d_arm.min(d_b1).min(d_b2).min(d_core - 0.01);

        let crystal = (1.0 - (d / 0.055).clamp(0.0, 1.0)).powf(1.3);
        let soft_halo = (-r * r * 5.0).exp() * 0.30;
        (crystal + soft_halo).clamp(0.0, 1.0)
    };

    for y in 0..N {
        for x in 0..N {
            // 2×2 supersampling for silky antialiased crystal branches.
            let mut acc = 0.0_f32;
            for sy in 0..2 {
                for sx in 0..2 {
                    let u = ((x as f32 + (sx as f32 + 0.5) * 0.5) - half) / half;
                    let v = ((y as f32 + (sy as f32 + 0.5) * 0.5) - half) / half;
                    acc += sample_alpha(u, v);
                }
            }
            let a = ((acc * 0.25) * 255.0).round() as u8;
            pixels[y * N + x] = Color32::from_white_alpha(a);
        }
    }
    ColorImage { size: [N, N], source_size: Vec2::splat(N as f32), pixels }
}

fn assets(ctx: &egui::Context) -> Arc<ChristmasAssets> {
    let id = egui::Id::new("christmas-gpu-assets");
    if let Some(a) = ctx.data(|d| d.get_temp::<Arc<ChristmasAssets>>(id)) {
        return a;
    }
    let a = Arc::new(ChristmasAssets {
        santa_hat: decode_png_texture(ctx, "christmas-santa-hat", SANTA_HAT_PNG),
        holly: decode_png_texture(ctx, "christmas-holly", HOLLY_PNG),
        glow: ctx.load_texture("christmas-glow", build_glow_image(), TextureOptions::LINEAR),
        orb: ctx.load_texture("christmas-orb", build_orb_image(), TextureOptions::LINEAR),
        crystal: ctx.load_texture("christmas-crystal", build_crystal_image(), TextureOptions::LINEAR),
    });
    ctx.data_mut(|d| d.insert_temp(id, a.clone()));
    a
}

fn paint_rotated_tex(p: &egui::Painter, tex: &TextureHandle, center: Pos2, size: Vec2, angle: f32, tint: Color32) {
    let (s, c) = angle.sin_cos();
    let hw = size.x * 0.5;
    let hh = size.y * 0.5;
    let rot = |dx: f32, dy: f32| pos2(center.x + dx * c - dy * s, center.y + dx * s + dy * c);
    let mut mesh = egui::epaint::Mesh::with_texture(tex.id());
    mesh.vertices.push(egui::epaint::Vertex { pos: rot(-hw, -hh), uv: pos2(0.0, 0.0), color: tint });
    mesh.vertices.push(egui::epaint::Vertex { pos: rot(hw, -hh), uv: pos2(1.0, 0.0), color: tint });
    mesh.vertices.push(egui::epaint::Vertex { pos: rot(hw, hh), uv: pos2(1.0, 1.0), color: tint });
    mesh.vertices.push(egui::epaint::Vertex { pos: rot(-hw, hh), uv: pos2(0.0, 1.0), color: tint });
    mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
    p.add(Shape::mesh(mesh));
}

// ---------------------------------------------------------------------------------------------
// Sidebar Santa hat, header evergreen garland & lights, toolbar snowflake button, Dashboard badge

/// Paints the studio-shaded plush Santa hat perched jauntily over the top of the sidebar app tile.
pub fn paint_santa_hat(ui: &Ui, tile: Rect) {
    let mut p = ui.painter().clone();
    p.set_clip_rect(ui.clip_rect().expand(22.0));
    let w = tile.width();

    if let Some(tex) = &assets(ui.ctx()).santa_hat {
        let sz = tex.size_vec2();
        let aspect = if sz.x > 0.0 { sz.y / sz.x } else { 0.85 };
        let draw_w = w * 1.44;
        let draw_h = draw_w * aspect;
        let rect = Rect::from_min_size(pos2(tile.left() - w * 0.06, tile.top() - draw_h * 0.56), Vec2::new(draw_w, draw_h));
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        p.image(tex.id(), rect, uv, Color32::WHITE);
    }
}

/// Round header toolbar button with a crisp custom-drawn 6-point snowflake icon.
pub fn toolbar_snowflake_button(ui: &mut Ui, tip: &str, on: bool) -> Response {
    const CAP_H: f32 = 36.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(CAP_H), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, true, on, tip));
    let p = ui.painter();
    let hovered = resp.hovered() || resp.has_focus();
    let fill = if hovered { ui.visuals().widgets.hovered.weak_bg_fill } else { pal::CARD };
    p.rect_filled(rect, corner::ROUND, fill);
    p.rect_stroke(rect, corner::ROUND, Stroke::new(1.0, pal::CARD_HI), StrokeKind::Inside);

    let ink = if on {
        pal::CYAN
    } else if hovered {
        pal::TEXT
    } else {
        pal::DIM
    };
    let c = rect.center();
    let r = 8.2;
    let main_s = Stroke::new(1.4, ink);
    let tick_s = Stroke::new(1.15, ink);
    for spoke in 0..3 {
        let a = spoke as f32 * std::f32::consts::FRAC_PI_3 - std::f32::consts::FRAC_PI_2;
        let dir = Vec2::new(a.cos(), a.sin());
        p.line_segment([c - dir * r, c + dir * r], main_s);
    }
    for arm in 0..6 {
        let a = arm as f32 * std::f32::consts::FRAC_PI_3 - std::f32::consts::FRAC_PI_2;
        let base = c + Vec2::new(a.cos(), a.sin()) * (r * 0.56);
        for side in [-0.68_f32, 0.68_f32] {
            let b = a + side;
            p.line_segment([base, base + Vec2::new(b.cos(), b.sin()) * (r * 0.34)], tick_s);
        }
    }
    p.circle_filled(c, 1.6, ink);
    resp.on_hover_text(tip)
}

/// Paints an evergreen pine garland with glowing warm incandescent fairy lights along the top
/// inner rim of the header bar (zero layout height added).
pub fn paint_header_lights(ui: &Ui, bar: Rect, animate: bool, fixed_t: Option<f32>) {
    let left = bar.left() + 16.0;
    let right = bar.right() - 16.0;
    let span = right - left;
    if span < 60.0 {
        return;
    }

    const BULB_COLOURS: [Color32; 5] = [
        Color32::from_rgb(255, 76, 66),  // warm crimson
        Color32::from_rgb(52, 218, 102), // pine emerald
        Color32::from_rgb(255, 218, 72), // warm gold
        Color32::from_rgb(106, 216, 255),// ice cyan
        Color32::from_rgb(255, 168, 42), // warm amber
    ];

    let a = assets(ui.ctx());
    let p = ui.painter();
    let t = fixed_t.unwrap_or_else(|| if animate { ui.input(|i| i.time) as f32 } else { 0.0 });
    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));

    let count = ((span / 38.0).round() as usize).clamp(4, 48);
    let step = span / count as f32;
    let y_base = bar.top() + 1.5;
    let sag = 3.8;

    let pine_dark = Stroke::new(1.5, Color32::from_rgba_unmultiplied(24, 72, 44, 195));
    let pine_mid = Stroke::new(1.15, Color32::from_rgba_unmultiplied(44, 114, 68, 175));
    let wire_col = Stroke::new(1.0, Color32::from_rgba_unmultiplied(46, 62, 50, 200));
    let socket_col = Color32::from_rgb(54, 66, 56);

    // 1. Subtle layered pine-needle garland woven along the scalloped cord.
    for i in 0..count {
        let x0 = left + i as f32 * step;
        let mut pts = Vec::with_capacity(7);
        for s in 0..=6 {
            let u = s as f32 / 6.0;
            let x = x0 + step * u;
            let y = y_base + sag * 4.0 * u * (1.0 - u);
            pts.push(pos2(x, y));
            if s > 0 && s < 6 {
                let dir = if (i + s) % 2 == 0 { 1.0 } else { -1.0 };
                p.line_segment([pos2(x, y), pos2(x + dir * 3.8, y + 3.0)], pine_dark);
                p.line_segment([pos2(x, y), pos2(x - dir * 3.2, y + 2.2)], pine_mid);
            }
        }
        p.add(Shape::line(pts, wire_col));
    }

    // 2. Warm incandescent teardrop bulbs with true GPU Gaussian bloom halos.
    for i in 0..count {
        let xm = left + (i as f32 + 0.5) * step;
        let bulb_y = y_base + sag + 2.6;
        let bulb_pos = pos2(xm, bulb_y);
        let col = BULB_COLOURS[i % BULB_COLOURS.len()];
        let pulse = if animate || fixed_t.is_some() {
            0.76 + 0.24 * (t * 2.1 + i as f32 * 1.43).sin()
        } else {
            0.90
        };

        // Soft Gaussian warm halo casting coloured light down onto the header bar.
        let halo_r = 16.0 + 3.0 * pulse;
        let halo_rect = Rect::from_center_size(bulb_pos, Vec2::splat(halo_r * 2.0));
        p.image(a.glow.id(), halo_rect, uv, col.gamma_multiply(0.46 * pulse));

        // Socket + glass teardrop bulb + hot white filament glint.
        p.rect_filled(Rect::from_center_size(pos2(xm, bulb_y - 3.0), Vec2::new(2.6, 2.2)), 0.6, socket_col);
        p.circle_filled(pos2(xm, bulb_y - 0.6), 2.3, col.gamma_multiply(0.95 * pulse));
        p.circle_filled(pos2(xm, bulb_y + 0.9), 2.6, col.gamma_multiply(pulse));
        p.circle_filled(pos2(xm - 0.6, bulb_y - 0.3), 1.0, Color32::from_white_alpha((215.0 * pulse) as u8));
    }
}

/// Festive greeting pill shown inside Dashboard's Commander card during the Christmas season.
pub fn commander_greeting(ui: &mut Ui, cmdr_label: &str) {
    let a = assets(ui.ctx());
    let fill = Color32::from_rgba_unmultiplied(32, 92, 54, 58);
    let border = Color32::from_rgba_unmultiplied(255, 214, 72, 108);
    egui::Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1.0, border))
        .corner_radius(CornerRadius::same(9))
        .inner_margin(Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 7.0;
                if let Some(tex) = &a.holly {
                    let sz = tex.size_vec2();
                    let h = 18.0;
                    let w = if sz.y > 0.0 { h * (sz.x / sz.y) } else { 22.0 };
                    let (r, _) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
                    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                    ui.painter().image(tex.id(), r, uv, Color32::WHITE);
                } else {
                    ui.label(role::SECONDARY.semibold().with_color(pal::GOLD).text(icon::SPARKLE));
                }
                ui.label(role::SECONDARY.semibold().with_color(pal::TEXT).text(format!("Merry Christmas, CMDR {cmdr_label}!")));
            });
        });
}

// ---------------------------------------------------------------------------------------------
// 4-layer lush snowfall + mouse breeze + landing puffs + 2-layer accumulating bottom snowbank

#[derive(Clone, Copy)]
enum FlakeKind {
    FarSpeck,
    MidOrb,
    NearBokeh,
    Crystal,
}

#[derive(Clone)]
struct Flake {
    x: f32,
    y: f32,
    vx: f32,
    radius: f32,
    speed: f32,
    sway_amp: f32,
    sway_freq: f32,
    phase: f32,
    alpha: f32,
    kind: FlakeKind,
    spin_dir: f32,
    tint_ice: bool,
}

#[derive(Clone)]
struct Puff {
    x: f32,
    y: f32,
    age: f32,
    life: f32,
    max_r: f32,
}

struct SnowSim {
    bins: [f32; BINS],
    flakes: Vec<Flake>,
    puffs: Vec<Puff>,
    elapsed: f32,
    last_t: Option<f64>,
    last_mouse: Option<Pos2>,
    last_size: Vec2,
    rng: u64,
}

impl SnowSim {
    fn new(win: Rect) -> Self {
        let mut bins = [0.0_f32; BINS];
        // Start immediately with a lush, clearly visible 10.5..15.5 pt wavy snowbank so the bottom
        // drift is unmistakable from the very first frame, then grow smoothly up to 24 pt as flakes land.
        for (i, b) in bins.iter_mut().enumerate() {
            let u = i as f32 / (BINS - 1) as f32;
            let wave = 2.0 * (u * 13.5 + 0.4).sin()
                + 1.35 * (u * 29.0 + 1.7).cos()
                + 0.75 * (u * 53.0 + 0.2).sin();
            *b = (12.8 + wave).clamp(9.5, 16.5);
        }

        let w = win.width().max(400.0);
        let h = win.height().max(300.0);
        let mut flakes = Vec::with_capacity(FLAKES);
        for i in 0..FLAKES {
            let h0 = hash01(i as u64 * 5 + 1);
            let h1 = hash01(i as u64 * 5 + 2);
            let h2 = hash01(i as u64 * 5 + 3);
            let h3 = hash01(i as u64 * 5 + 4);
            let h4 = hash01(i as u64 * 5 + 5);
            let (kind, radius, speed, sway_amp, alpha) = if i < 46 {
                (FlakeKind::FarSpeck, 1.0 + h2 * 0.5, 24.0 + h3 * 14.0, 10.0 + h2 * 8.0, 85.0 + h3 * 55.0)
            } else if i < 76 {
                (FlakeKind::MidOrb, 1.9 + h2 * 1.1, 35.0 + h3 * 19.0, 15.0 + h2 * 11.0, 125.0 + h3 * 50.0)
            } else if i < 88 {
                (FlakeKind::NearBokeh, 3.2 + h2 * 1.6, 46.0 + h3 * 22.0, 20.0 + h2 * 12.0, 135.0 + h3 * 45.0)
            } else {
                (FlakeKind::Crystal, 4.8 + h2 * 2.2, 30.0 + h3 * 16.0, 18.0 + h2 * 12.0, 120.0 + h3 * 45.0)
            };
            flakes.push(Flake {
                x: win.left() + h0 * w,
                y: win.top() + h1 * h,
                vx: 0.0,
                radius,
                speed,
                sway_amp,
                sway_freq: 0.55 + h3 * 0.65,
                phase: h0 * std::f32::consts::TAU,
                alpha,
                kind,
                spin_dir: if i % 2 == 0 { 1.0 } else { -1.0 },
                tint_ice: h4 > 0.65,
            });
        }
        Self {
            bins,
            flakes,
            puffs: Vec::new(),
            elapsed: 0.0,
            last_t: None,
            last_mouse: None,
            last_size: win.size(),
            rng: 0x2026_1225_9E37_79B9,
        }
    }

    fn deposit(&mut self, u: f32, amount: f32) {
        let center = (u.clamp(0.0, 1.0) * (BINS - 1) as f32).round() as isize;
        let weights = [(-3isize, 0.14_f32), (-2, 0.36), (-1, 0.72), (0, 1.0), (1, 0.72), (2, 0.36), (3, 0.14)];
        for (offset, w) in weights {
            let idx = center + offset;
            if (0..BINS as isize).contains(&idx) {
                let i = idx as usize;
                let headroom = (1.0 - self.bins[i] / MAX_DRIFT).clamp(0.0, 1.0);
                self.bins[i] = (self.bins[i] + amount * w * headroom).min(MAX_DRIFT);
            }
        }
        // Smooth neighboring bins slightly so mounds stay lush and pillowy.
        let lo = (center - 4).max(1) as usize;
        let hi = (center + 4).min(BINS as isize - 2) as usize;
        if lo <= hi {
            let prev = self.bins;
            for i in lo..=hi {
                self.bins[i] = prev[i] * 0.78 + (prev[i - 1] + prev[i + 1]) * 0.11;
            }
        }
    }

    fn step(&mut self, dt: f32, win: Rect, bank_x: &RangeInclusive<f32>, mouse: Option<Pos2>) {
        // Rescale flake positions proportionally if the user resized the window.
        if (win.width() - self.last_size.x).abs() > 2.0 || (win.height() - self.last_size.y).abs() > 2.0 {
            let sx = win.width() / self.last_size.x.max(1.0);
            let sy = win.height() / self.last_size.y.max(1.0);
            for f in &mut self.flakes {
                f.x = win.left() + (f.x - win.left()) * sx;
                f.y = win.top() + (f.y - win.top()) * sy;
            }
            self.last_size = win.size();
        }

        // Compute gentle breeze impulse from pointer movement.
        let mouse_vel = match (mouse, self.last_mouse) {
            (Some(cur), Some(prev)) if dt > 1e-4 => {
                let dv = (cur - prev) / dt;
                Vec2::new(dv.x.clamp(-420.0, 420.0), dv.y.clamp(-240.0, 240.0))
            }
            _ => Vec2::ZERO,
        };
        self.last_mouse = mouse;

        self.elapsed += dt;
        let win_w = win.width().max(1.0);
        let bank_left = *bank_x.start();
        let bank_right = *bank_x.end();
        let bank_w = (bank_right - bank_left).max(1.0);
        let wind = 10.0 + 9.0 * (self.elapsed * 0.32).sin();

        let bins = &self.bins;
        let rng = &mut self.rng;
        let elapsed = self.elapsed;
        let mut landings: Vec<(f32, f32, Pos2)> = Vec::new();

        for f in &mut self.flakes {
            let sway_vx = (elapsed * f.sway_freq + f.phase).cos() * f.sway_amp * f.sway_freq;
            // Subtle cursor swirl when moving the mouse through the snow.
            if let Some(m) = mouse
                && mouse_vel.length_sq() > 200.0
            {
                let d = pos2(f.x, f.y) - m;
                let dist2 = d.length_sq();
                if dist2 < 90.0 * 90.0 {
                    let k = 1.0 - dist2.sqrt() / 90.0;
                    f.vx = (f.vx + mouse_vel.x * 0.35 * k * dt * 8.0).clamp(-160.0, 160.0);
                }
            }
            f.vx *= (1.0 - 2.6 * dt).clamp(0.0, 1.0);
            f.x += (wind * 0.45 + sway_vx + f.vx) * dt;
            if f.x < win.left() - 10.0 {
                f.x += win_w + 20.0;
            } else if f.x > win.right() + 10.0 {
                f.x -= win_w + 20.0;
            }
            f.y += f.speed * dt;

            let in_bank = f.x >= bank_left && f.x <= bank_right;
            let u = if in_bank { (f.x - bank_left) / bank_w } else { 0.0 };
            let surface_y = if in_bank {
                win.bottom() - height_at_bins(bins, u)
            } else {
                win.bottom() + 8.0
            };

            if f.y >= surface_y {
                if in_bank {
                    let amt = match f.kind {
                        FlakeKind::Crystal => 0.55,
                        FlakeKind::NearBokeh => 0.46,
                        FlakeKind::MidOrb => 0.32,
                        FlakeKind::FarSpeck => 0.18,
                    };
                    landings.push((u, amt, pos2(f.x, surface_y)));
                }
                *rng = rng.wrapping_add(1);
                f.x = win.left() + hash01(*rng) * win_w;
                f.y = win.top() - 8.0 - hash01(rng.wrapping_add(7)) * 18.0;
                f.vx = 0.0;
            }
        }

        for (u, amt, pos) in landings {
            self.deposit(u, amt);
            if self.puffs.len() < 36 {
                self.puffs.push(Puff { x: pos.x, y: pos.y, age: 0.0, life: 0.36, max_r: 4.5 + amt * 9.0 });
            }
        }
        for puff in &mut self.puffs {
            puff.age += dt;
        }
        self.puffs.retain(|p| p.age < p.life);
    }

    fn prewarmed(win: Rect, bank_x: &RangeInclusive<f32>) -> Self {
        let mut sim = Self::new(win);
        for _ in 0..90 {
            sim.step(0.05, win, bank_x, None);
        }
        sim
    }
}

/// Paints lush 4-layer falling snow, landing sparkle puffs, and a 2-layer accumulating wavy
/// snowbank along `bank_x` at the bottom of the window, plus a non-overlapping circular `×`
/// button in the bottom-right window margin. Pauses automatically (zero repaints) while unfocused
/// or minimized so Elite Dangerous keeps 100% of its frame rate. Returns `true` when `×` is clicked.
pub fn paint_snow(ctx: &egui::Context, bank_x: RangeInclusive<f32>, force_shot: bool) -> bool {
    let rect = ctx.content_rect();
    if rect.width() < 100.0 || rect.height() < 100.0 {
        return false;
    }

    let focused = !force_shot && ctx.input(|i| i.focused && i.viewport().minimized != Some(true));
    let raw_t = ctx.input(|i| i.time);
    let mouse = ctx.input(|i| i.pointer.hover_pos());
    let a = assets(ctx);

    let sim_arc = if force_shot {
        Arc::new(Mutex::new(SnowSim::prewarmed(rect, &bank_x)))
    } else {
        let id = egui::Id::new("christmas-snow-sim-v2");
        let existing = ctx.data(|d| d.get_temp::<Arc<Mutex<SnowSim>>>(id));
        match existing {
            Some(arc) => arc,
            None => {
                let arc = Arc::new(Mutex::new(SnowSim::new(rect)));
                ctx.data_mut(|d| d.insert_temp(id, arc.clone()));
                arc
            }
        }
    };

    {
        let mut sim = sim_arc.lock();
        if !force_shot {
            if focused {
                if let Some(prev) = sim.last_t {
                    let dt = (raw_t - prev).clamp(0.0, 0.06) as f32;
                    if dt > 0.0 {
                        sim.step(dt, rect, &bank_x, mouse);
                    }
                }
                sim.last_t = Some(raw_t);
                ctx.request_repaint_after(Duration::from_millis(16));
            } else {
                sim.last_t = None;
                sim.last_mouse = None;
            }
        }
    }

    let sim = sim_arc.lock();
    let elapsed = sim.elapsed;
    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));

    egui::Area::new(egui::Id::new("christmas-snow"))
        .fixed_pos(rect.min)
        .order(egui::Order::Foreground)
        .interactable(false)
        .show(ctx, |ui| {
            let p = ui.painter_at(rect);

            // 1. Falling snowflakes across 4 rich depth layers.
            for f in &sim.flakes {
                if f.y < rect.top() - 10.0 || f.y > rect.bottom() + 4.0 {
                    continue;
                }
                let pos = pos2(f.x, f.y);
                let base_rgb = if f.tint_ice { (228u8, 242u8, 255u8) } else { (255u8, 255u8, 255u8) };
                let col = Color32::from_rgba_unmultiplied(base_rgb.0, base_rgb.1, base_rgb.2, f.alpha as u8);
                match f.kind {
                    FlakeKind::FarSpeck => {
                        p.circle_filled(pos, f.radius, col);
                    }
                    FlakeKind::MidOrb => {
                        let r = Rect::from_center_size(pos, Vec2::splat(f.radius * 2.4));
                        p.image(a.orb.id(), r, uv, col);
                    }
                    FlakeKind::NearBokeh => {
                        let halo = Rect::from_center_size(pos, Vec2::splat(f.radius * 3.6));
                        p.image(a.glow.id(), halo, uv, Color32::from_rgba_unmultiplied(230, 244, 255, (f.alpha * 0.45) as u8));
                        let core = Rect::from_center_size(pos, Vec2::splat(f.radius * 2.0));
                        p.image(a.orb.id(), core, uv, col);
                    }
                    FlakeKind::Crystal => {
                        let spin = f.phase + elapsed * 0.48 * f.spin_dir;
                        let halo = Rect::from_center_size(pos, Vec2::splat(f.radius * 2.8));
                        p.image(a.glow.id(), halo, uv, Color32::from_rgba_unmultiplied(220, 240, 255, (f.alpha * 0.30) as u8));
                        paint_rotated_tex(&p, &a.crystal, pos, Vec2::splat(f.radius * 2.0), spin, col);
                    }
                }
            }

            // 2. 2-layer 3D wavy accumulating snowbank along the bottom edge.
            paint_snowbank(&p, rect.bottom(), &bank_x, &sim, elapsed, &a.glow);

            // 3. Soft bright landing puffs where snowflakes touch down on the snowbank.
            for puff in &sim.puffs {
                let k = (puff.age / puff.life).clamp(0.0, 1.0);
                let r = puff.max_r * (0.45 + 0.55 * k);
                let alpha = ((1.0 - k) * (1.0 - k) * 195.0) as u8;
                let pr = Rect::from_center_size(pos2(puff.x, puff.y), Vec2::splat(r * 2.0));
                p.image(a.glow.id(), pr, uv, Color32::from_white_alpha(alpha));
            }
        });

    drop(sim);

    // Compact circular `×` button tucked neatly in the far bottom-right window margin so it never overlaps card text.
    let btn_size = 20.0;
    let btn_pos = pos2((rect.right() - btn_size - 6.0).max(rect.left() + 8.0), (rect.bottom() - btn_size - 6.0).max(rect.top() + 8.0));
    egui::Area::new(egui::Id::new("christmas-snow-close"))
        .fixed_pos(btn_pos)
        .order(egui::Order::Foreground)
        .interactable(true)
        .show(ctx, |ui| {
            let (btn_rect, resp) = ui.allocate_exact_size(Vec2::splat(btn_size), Sense::click());
            let resp = resp
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text("Turn off Christmas effects");
            let hovered = resp.hovered() || resp.has_focus();
            let fill = if hovered { pal::CARD_HI } else { Color32::from_rgba_unmultiplied(32, 34, 38, 225) };
            let p = ui.painter();
            p.circle_filled(btn_rect.center(), btn_size * 0.5, fill);
            p.circle_stroke(btn_rect.center(), btn_size * 0.5, Stroke::new(1.0, pal::SEPARATOR));
            p.text(
                btn_rect.center(),
                Align2::CENTER_CENTER,
                icon::X,
                egui::FontId::proportional(10.5),
                if hovered { pal::TEXT } else { pal::DIM },
            );
            resp.clicked()
        })
        .inner
}

/// Paints a lush 2-layer 3D wavy snowbank along `bank_x` at `bottom_y`:
/// a moonlit cool-blue rear ridge peeking behind a bright luminous snow-white foreground drift.
fn paint_snowbank(p: &egui::Painter, bottom_y: f32, bank_x: &RangeInclusive<f32>, sim: &SnowSim, elapsed: f32, glow: &TextureHandle) {
    let left = *bank_x.start();
    let right = *bank_x.end();
    let width = right - left;
    if width < 40.0 {
        return;
    }

    const SAMPLES: usize = 160;
    let taper_px = 26.0_f32.min(width * 0.14);
    let taper_at = |x: f32| -> f32 {
        let d = (x - left).min(right - x);
        if d < taper_px { ((d / taper_px) * std::f32::consts::FRAC_PI_2).sin() } else { 1.0 }
    };

    // Layer 1 (Back ridge): cool moonlit ice-blue drift peeking behind for depth.
    let mut back_mesh = egui::epaint::Mesh::default();
    let back_top = Color32::from_rgba_unmultiplied(150, 178, 214, 145);
    let back_bot = Color32::from_rgba_unmultiplied(92, 114, 148, 155);
    for s in 0..=SAMPLES {
        let u = s as f32 / SAMPLES as f32;
        let x = left + u * width;
        let shifted = (u + 0.17).rem_euclid(1.0);
        let extra = 3.8 + 2.2 * (u * 11.0 + 1.3).sin() + 1.1 * (u * 25.0).cos();
        let h = (height_at_bins(&sim.bins, shifted) * 0.85 + extra) * taper_at(x);
        let idx = (s * 2) as u32;
        back_mesh.vertices.push(egui::epaint::Vertex { pos: pos2(x, bottom_y - h), uv: egui::epaint::WHITE_UV, color: back_top });
        back_mesh.vertices.push(egui::epaint::Vertex { pos: pos2(x, bottom_y), uv: egui::epaint::WHITE_UV, color: back_bot });
        if s > 0 {
            let prev = idx - 2;
            back_mesh.indices.extend_from_slice(&[prev, prev + 1, idx, prev + 1, idx + 1, idx]);
        }
    }
    p.add(Shape::mesh(back_mesh));

    // Layer 2 (Front ridge): bright snow-white main accumulating snowbank with 3-stop shading.
    let mut front_mesh = egui::epaint::Mesh::default();
    let mut crest_pts = Vec::with_capacity(SAMPLES + 1);
    let mut halo_pts = Vec::with_capacity(SAMPLES + 1);
    let crest_col = Color32::from_rgba_unmultiplied(250, 253, 255, 250);
    let mid_col = Color32::from_rgba_unmultiplied(216, 230, 246, 245);
    let base_col = Color32::from_rgba_unmultiplied(166, 186, 212, 242);

    for s in 0..=SAMPLES {
        let u = s as f32 / SAMPLES as f32;
        let x = left + u * width;
        let h = height_at_bins(&sim.bins, u) * taper_at(x);
        let top = pos2(x, bottom_y - h);
        let mid = pos2(x, bottom_y - h * 0.45);
        let bot = pos2(x, bottom_y);

        crest_pts.push(top);
        halo_pts.push(pos2(x, bottom_y - h - 1.5));

        let idx = (s * 3) as u32;
        front_mesh.vertices.push(egui::epaint::Vertex { pos: top, uv: egui::epaint::WHITE_UV, color: crest_col });
        front_mesh.vertices.push(egui::epaint::Vertex { pos: mid, uv: egui::epaint::WHITE_UV, color: mid_col });
        front_mesh.vertices.push(egui::epaint::Vertex { pos: bot, uv: egui::epaint::WHITE_UV, color: base_col });
        if s > 0 {
            let prev = idx - 3;
            front_mesh.indices.extend_from_slice(&[
                prev, prev + 1, idx, prev + 1, idx + 1, idx,
                prev + 1, prev + 2, idx + 1, prev + 2, idx + 2, idx + 1,
            ]);
        }
    }

    p.add(Shape::line(halo_pts, Stroke::new(4.0, Color32::from_rgba_unmultiplied(210, 232, 255, 58))));
    p.add(Shape::mesh(front_mesh));
    p.add(Shape::line(crest_pts, Stroke::new(1.75, Color32::from_white_alpha(252))));

    // Subtle twinkling frost glints along the snow crest.
    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    for g in 0..10 {
        let u = (g as f32 + 0.5) / 10.0;
        let x = left + u * width;
        let h = height_at_bins(&sim.bins, u) * taper_at(x);
        let twinkle = (0.5 + 0.5 * (elapsed * 1.9 + g as f32 * 2.13).sin()).powi(3);
        if twinkle > 0.25 && h > 4.0 {
            let gp = pos2(x, bottom_y - h + 1.5);
            let r = 3.5 + 3.5 * twinkle;
            p.image(glow.id(), Rect::from_center_size(gp, Vec2::splat(r * 2.0)), uv, Color32::from_white_alpha((twinkle * 210.0) as u8));
        }
    }
}

fn height_at_bins(bins: &[f32; BINS], u: f32) -> f32 {
    let clamped = u.clamp(0.0, 1.0);
    let f = clamped * (BINS - 1) as f32;
    let i0 = (f.floor() as usize).min(BINS - 1);
    let i1 = (i0 + 1).min(BINS - 1);
    let frac = f - i0 as f32;
    let smooth = 0.5 - 0.5 * (frac * std::f32::consts::PI).cos();
    bins[i0] * (1.0 - smooth) + bins[i1] * smooth
}

fn hash01(mut x: u64) -> f32 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 31;
    ((x >> 40) as f32) / ((1u64 << 24) as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unix_timestamp_converts_to_expected_calendar_dates() {
        assert_eq!(ymd_from_unix_secs(0), (1970, 1, 1));
        assert_eq!(ymd_from_unix_secs(1_766_620_800), (2025, 12, 25));
        assert_eq!(ymd_from_unix_secs(1_798_156_800), (2026, 12, 25));
        assert_eq!(ymd_from_unix_secs(1_709_164_800), (2024, 2, 29)); // leap day
        assert_eq!(ymd_from_unix_secs(1_798_761_600), (2027, 1, 1));
    }

    #[test]
    fn christmas_window_spans_dec_20_through_jan_2() {
        assert!(!is_christmas_date(12, 19));
        assert!(is_christmas_date(12, 20));
        assert!(is_christmas_date(12, 25));
        assert!(is_christmas_date(12, 31));
        assert!(is_christmas_date(1, 1));
        assert!(is_christmas_date(1, 2));
        assert!(!is_christmas_date(1, 3));
        assert!(!is_christmas_date(7, 4));
    }

    #[test]
    fn screenshot_runs_only_enable_christmas_when_requested() {
        assert!(!active(true, true, None));
        assert!(!active(true, true, Some("history")));
        assert!(active(false, true, Some("christmas")));
        assert!(active(true, true, Some("header-roomy,christmas")));
        assert!(!show_controls(true, true, None));
        assert!(show_controls(true, true, Some("christmas")));
    }

    #[test]
    fn embedded_holiday_sprites_decode_cleanly() {
        let hat = image::load_from_memory(SANTA_HAT_PNG).expect("santa-hat.png");
        assert!(hat.width() > 32 && hat.height() > 32);
        let holly = image::load_from_memory(HOLLY_PNG).expect("holly.png");
        assert!(holly.width() > 32 && holly.height() > 32);
    }

    #[test]
    fn snow_accumulates_into_bounded_drifts_as_flakes_land() {
        let win = Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 800.0));
        let bank_x = 280.0..=1160.0;
        let mut sim = SnowSim::new(win);
        let initial_sum: f32 = sim.bins.iter().sum();
        assert!(initial_sum / BINS as f32 >= 10.0, "initial snowbank should be clearly visible immediately");
        for _ in 0..160 {
            sim.step(0.05, win, &bank_x, None);
        }
        let after_sum: f32 = sim.bins.iter().sum();
        assert!(after_sum > initial_sum, "snowbank should grow as flakes land");
        assert!(sim.bins.iter().all(|&h| (0.0..=MAX_DRIFT + 1e-4).contains(&h)));
    }
}
