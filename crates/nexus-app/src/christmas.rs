//! Seasonal Christmas atmosphere (20 December – 2 January):
//! - Plush Santa hat on the sidebar's app tile and interactive spring-physics cockpit bobbleheads
//!   on the sidebar's commander shelf (Santa CMDR, Festive Thargoid, Cockpit Snowman, Hutton Mug).
//! - Dashboard "Sandra's Workshop · Frost Dock" panoramic holiday hero card with one-click route
//!   plotting to Njambalba and a Festive Flak Launcher firework trigger.
//! - Evergreen pine garland with glowing Gaussian header lights, delicate crystalline icicles,
//!   subtle frosted snow caps on top-level cards, and a festive top rim for the in-game overlay.
//! - 4-layer falling snow accumulating into a 2-layer wavy bottom snowbank, plus Festive Flak
//!   fireworks — pausing automatically (zero repaints) while Elite Nexus is unfocused or minimized.

use crate::theme::{corner, pal, role, space};
use crate::widgets;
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
const FROST_DOCK_HERO_JPG: &[u8] = include_bytes!("../../../data/christmas/frost-dock-hero.jpg");
const BOBBLE_CMDR_PNG: &[u8] = include_bytes!("../../../data/christmas/bobble-cmdr.png");
const BOBBLE_THARGOID_PNG: &[u8] = include_bytes!("../../../data/christmas/bobble-thargoid.png");
const BOBBLE_SNOWMAN_PNG: &[u8] = include_bytes!("../../../data/christmas/bobble-snowman.png");
const BOBBLE_MUG_PNG: &[u8] = include_bytes!("../../../data/christmas/bobble-mug.png");

const BINS: usize = 96;
const MAX_DRIFT: f32 = 24.0;
const FLAKES: usize = 95;

const BOBBLE_NAMES: [&str; 4] = [
    "Santa CMDR",
    "Festive Thargoid",
    "Cockpit Snowman",
    "Hutton Holiday Mug",
];

const FLAK_COLOURS: [Color32; 4] = [
    Color32::from_rgb(255, 74, 66),  // Festive Flak crimson
    Color32::from_rgb(52, 222, 104), // Festive Flak emerald
    Color32::from_rgb(255, 216, 74), // Festive Flak gold
    Color32::from_rgb(110, 219, 255),// Frost cyan
];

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

#[derive(Clone, Copy, Default)]
struct FrameFlags {
    active: bool,
    animate: bool,
    fixed_t: Option<f32>,
}

/// Records this frame's Christmas visual flags on `ctx` so `widgets::framed` can paint card frost caps cleanly.
pub fn set_frame_active(ctx: &egui::Context, active: bool, animate: bool, fixed_t: Option<f32>) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::new("christmas-frame-flags"), FrameFlags { active, animate, fixed_t }));
}

/// Whether Christmas visual decorations are active on this frame.
pub fn is_frame_active(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<FrameFlags>(egui::Id::new("christmas-frame-flags"))).is_some_and(|f| f.active)
}

/// Whether Christmas animations should run on this frame (false in screenshot runs and unfocused windows).
pub fn is_frame_animated(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<FrameFlags>(egui::Id::new("christmas-frame-flags"))).is_some_and(|f| f.animate)
}

fn frame_flags(ctx: &egui::Context) -> FrameFlags {
    ctx.data(|d| d.get_temp::<FrameFlags>(egui::Id::new("christmas-frame-flags"))).unwrap_or_default()
}

// ---------------------------------------------------------------------------------------------
// GPU textures (uploaded once per egui::Context)

struct ChristmasAssets {
    santa_hat: Option<TextureHandle>,
    holly: Option<TextureHandle>,
    frost_dock_hero: Option<TextureHandle>,
    bobbles: [Option<TextureHandle>; 4],
    glow: TextureHandle,
    orb: TextureHandle,
    crystal: TextureHandle,
}

fn decode_image_texture(ctx: &egui::Context, name: &str, bytes: &[u8]) -> Option<TextureHandle> {
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    let color_image = ColorImage::from_rgba_unmultiplied(size, img.as_raw());
    Some(ctx.load_texture(name, color_image, TextureOptions::LINEAR))
}

/// Smooth Gaussian radial bloom (64×64) for warm incandescent fairy lights, flak sparks and bokeh snow.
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
                let t = ((r - 0.38) / 0.62).clamp(0.0, 1.0);
                let falloff = 1.0 - t * t * (3.0 - 2.0 * t);
                let a = (falloff * 255.0).round() as u8;
                pixels[y * N + x] = Color32::from_white_alpha(a);
            }
        }
    }
    ColorImage { size: [N, N], source_size: Vec2::splat(N as f32), pixels }
}

/// Delicate 6-fold symmetric snow crystal (64×64, 2×2 supersampled) for hero foreground flakes.
fn build_crystal_image() -> ColorImage {
    const N: usize = 64;
    let mut pixels = vec![Color32::TRANSPARENT; N * N];
    let half = (N as f32 - 1.0) * 0.5;

    let dist_seg = |px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32| -> f32 {
        let abx = bx - ax;
        let aby = by - ay;
        let denom = (abx * abx + aby * aby).max(1e-6);
        let t = (((px - ax) * abx + (py - ay) * aby) / denom).clamp(0.0, 1.0);
        let dx = px - (ax + abx * t);
        let dy = py - (ay + aby * t);
        (dx * dx + dy * dy).sqrt()
    };

    let sample_alpha = |u: f32, v: f32| -> f32 {
        let r = (u * u + v * v).sqrt();
        if r >= 0.96 {
            return 0.0;
        }
        let sector = std::f32::consts::FRAC_PI_3;
        let angle = v.atan2(u).rem_euclid(sector);
        let a = if angle > sector * 0.5 { sector - angle } else { angle };
        let px = r * a.cos();
        let py = r * a.sin();

        let mut d = dist_seg(px, py, 0.0, 0.0, 0.84, 0.0);
        d = d.min(dist_seg(px, py, 0.34, 0.0, 0.50, 0.16));
        d = d.min(dist_seg(px, py, 0.58, 0.0, 0.72, 0.13));
        d = d.min((r - 0.12).max(0.0));

        let crystal = (1.0 - (d / 0.055).clamp(0.0, 1.0)).powf(1.3);
        let soft_halo = (-r * r * 5.0).exp() * 0.30;
        (crystal + soft_halo).clamp(0.0, 1.0)
    };

    for y in 0..N {
        for x in 0..N {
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
    let id = egui::Id::new("christmas-gpu-assets-v2");
    if let Some(a) = ctx.data(|d| d.get_temp::<Arc<ChristmasAssets>>(id)) {
        return a;
    }
    let a = Arc::new(ChristmasAssets {
        santa_hat: decode_image_texture(ctx, "christmas-santa-hat", SANTA_HAT_PNG),
        holly: decode_image_texture(ctx, "christmas-holly", HOLLY_PNG),
        frost_dock_hero: decode_image_texture(ctx, "christmas-frost-dock-hero", FROST_DOCK_HERO_JPG),
        bobbles: [
            decode_image_texture(ctx, "christmas-bobble-cmdr", BOBBLE_CMDR_PNG),
            decode_image_texture(ctx, "christmas-bobble-thargoid", BOBBLE_THARGOID_PNG),
            decode_image_texture(ctx, "christmas-bobble-snowman", BOBBLE_SNOWMAN_PNG),
            decode_image_texture(ctx, "christmas-bobble-mug", BOBBLE_MUG_PNG),
        ],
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
// Sidebar Santa hat, toolbar snowflake button, header garland + icicles, card frost caps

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

fn paint_icicle(p: &egui::Painter, x: f32, y_top: f32, half_w: f32, len: f32, alpha: u8) {
    let body = Color32::from_rgba_unmultiplied(186, 224, 255, alpha);
    let tip = pos2(x + half_w * 0.12, y_top + len);
    let left = pos2(x - half_w, y_top);
    let right = pos2(x + half_w, y_top);
    let mut mesh = egui::epaint::Mesh::default();
    mesh.vertices.push(egui::epaint::Vertex { pos: left, uv: egui::epaint::WHITE_UV, color: body });
    mesh.vertices.push(egui::epaint::Vertex { pos: right, uv: egui::epaint::WHITE_UV, color: Color32::from_rgba_unmultiplied(146, 194, 240, (alpha as f32 * 0.78) as u8) });
    mesh.vertices.push(egui::epaint::Vertex { pos: tip, uv: egui::epaint::WHITE_UV, color: Color32::from_rgba_unmultiplied(238, 250, 255, (alpha as f32 * 0.55) as u8) });
    mesh.indices.extend_from_slice(&[0, 1, 2]);
    p.add(Shape::mesh(mesh));
    p.line_segment([pos2(x - half_w * 0.55, y_top + 0.5), tip], Stroke::new(0.85, Color32::from_white_alpha((alpha as f32 * 0.85) as u8)));
}

/// Paints an evergreen pine garland with glowing warm incandescent fairy lights along the top
/// inner rim of the header bar, plus delicate crystalline icicle clusters hanging cleanly into
/// the empty margin beneath the bar (zero layout height added).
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

        let halo_r = 16.0 + 3.0 * pulse;
        let halo_rect = Rect::from_center_size(bulb_pos, Vec2::splat(halo_r * 2.0));
        p.image(a.glow.id(), halo_rect, uv, col.gamma_multiply(0.46 * pulse));

        p.rect_filled(Rect::from_center_size(pos2(xm, bulb_y - 3.0), Vec2::new(2.6, 2.2)), 0.6, socket_col);
        p.circle_filled(pos2(xm, bulb_y - 0.6), 2.3, col.gamma_multiply(0.95 * pulse));
        p.circle_filled(pos2(xm, bulb_y + 0.9), 2.6, col.gamma_multiply(pulse));
        p.circle_filled(pos2(xm - 0.6, bulb_y - 0.3), 1.0, Color32::from_white_alpha((215.0 * pulse) as u8));
    }

    // 3. Asymmetric natural clusters of translucent crystalline icicles beneath the header bar's bottom lip.
    let mut ip = ui.painter().clone();
    ip.set_clip_rect(ui.clip_rect().expand(14.0));
    let y_bot = bar.bottom() - 0.5;
    type IcicleSpec = (f32, f32, f32);
    let clusters: [(f32, &[IcicleSpec]); 4] = [
        (0.06, &[(-7.0, 1.3, 4.2), (-2.0, 1.8, 7.8), (3.5, 1.4, 5.4), (8.5, 1.1, 3.6)]),
        (0.31, &[(-4.5, 1.3, 4.5), (0.5, 1.7, 6.8), (5.5, 1.2, 3.8)]),
        (0.67, &[(-5.0, 1.2, 4.0), (0.0, 1.6, 6.5), (5.0, 1.4, 4.8)]),
        (0.93, &[(-8.0, 1.2, 3.8), (-2.5, 1.8, 7.5), (3.0, 1.5, 5.2), (8.0, 1.1, 3.4)]),
    ];
    for (u, icicles) in clusters {
        let cx = left + span * u;
        for &(dx, hw, len) in icicles {
            paint_icicle(&ip, cx + dx, y_bot, hw, len, 130);
        }
    }
}

/// Paints a subtle, organic frosted snow cap and 1–2 tiny translucent shoulder icicles along the
/// top edge of a card (`widgets::framed`). Keeps 12+ pt of clean margin above card titles and
/// adds zero layout shift.
pub fn paint_card_frost(ui: &Ui, rect: Rect) {
    if rect.width() < 180.0 || rect.height() < 68.0 {
        return;
    }
    let inset = 14.0;
    let left = rect.left() + inset;
    let right = rect.right() - inset;
    let span = right - left;
    if span < 60.0 {
        return;
    }

    // Deterministic per-card shape from dimensions only so scrolling never causes jitter.
    let seed = ((rect.width().round() as u64) << 16) ^ (rect.height().round() as u64) ^ 0x517C_C1B7;
    let phase1 = hash01(seed) * std::f32::consts::TAU;
    let phase2 = hash01(seed.wrapping_add(3)) * std::f32::consts::TAU;
    let samples = ((span / 10.0).round() as usize).clamp(16, 64);

    let p = ui.painter();
    let y_top = rect.top() + 0.5;
    let mut mesh = egui::epaint::Mesh::default();
    let mut crest = Vec::with_capacity(samples + 1);
    let top_col = Color32::from_rgba_unmultiplied(244, 250, 255, 225);
    let bot_col = Color32::from_rgba_unmultiplied(170, 202, 236, 155);

    for s in 0..=samples {
        let u = s as f32 / samples as f32;
        let x = left + u * span;
        let taper = (u * std::f32::consts::PI).sin().powf(0.55);
        let wave = 0.65 * (u * 9.5 + phase1).sin() + 0.40 * (u * 21.0 + phase2).cos();
        let h = ((2.7 + wave) * taper).clamp(0.0, 4.0);
        let p_top = pos2(x, y_top);
        let p_bot = pos2(x, y_top + h);
        crest.push(pos2(x, y_top + 0.4));
        let idx = (s * 2) as u32;
        mesh.vertices.push(egui::epaint::Vertex { pos: p_top, uv: egui::epaint::WHITE_UV, color: top_col });
        mesh.vertices.push(egui::epaint::Vertex { pos: p_bot, uv: egui::epaint::WHITE_UV, color: bot_col });
        if s > 0 {
            let prev = idx - 2;
            mesh.indices.extend_from_slice(&[prev, prev + 1, idx, prev + 1, idx + 1, idx]);
        }
    }
    p.add(Shape::mesh(mesh));
    p.add(Shape::line(crest, Stroke::new(1.0, Color32::from_white_alpha(235))));

    // 2 tiny delicate corner icicles near the card shoulders (well clear of titles and badges).
    paint_icicle(p, left + 10.0, y_top + 2.0, 1.15, 4.2 + hash01(seed + 11) * 1.4, 105);
    paint_icicle(p, right - 12.0, y_top + 2.0, 1.1, 3.6 + hash01(seed + 19) * 1.4, 98);
}

// ---------------------------------------------------------------------------------------------
// Dashboard "Sandra's Workshop · Frost Dock" panoramic holiday hero card

/// Actions triggered by buttons on the Dashboard holiday hero card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeroAction {
    /// Open Navigation and plot an exact route to Njambalba (Frost Dock).
    PlotFrostDock,
}

/// Panoramic Dashboard holiday hero card themed around Sandra's Workshop at Frost Dock (Njambalba).
pub fn dashboard_hero_banner(ui: &mut Ui, gs: &nexus_model::GameState) -> Option<HeroAction> {
    let ctx = ui.ctx().clone();
    let a = assets(&ctx);
    let flags = frame_flags(&ctx);
    let t = flags.fixed_t.unwrap_or_else(|| if flags.animate { ui.input(|i| i.time) as f32 } else { 0.0 });
    let cmdr_label = crate::cmdr_switch::label(gs);
    let in_njambalba = gs.location.system.eq_ignore_ascii_case("Njambalba");
    let has_festive_gifts = gs.inventory.cargo.items.iter().any(|c| {
        c.count > 0
            && (c.symbol.to_ascii_lowercase().contains("festive")
                || c.name.to_ascii_lowercase().contains("festive"))
    });

    let mut action = None;
    let avail_w = ui.available_width();
    // Transparent frame so the background slot (`bg_idx`) paints the card fill, Frost Dock
    // backdrop artwork, twinkling lights and warm gold border cleanly behind text and buttons.
    let frame = egui::Frame::new()
        .fill(Color32::TRANSPARENT)
        .corner_radius(corner::CARD)
        .inner_margin(Margin::same(space::CARD_PAD as i8));

    let bg_idx = ui.painter().add(Shape::Noop);
    let shown = frame.show(ui, |ui| {
        ui.set_width((avail_w - 2.0 * space::CARD_PAD).max(0.0));
        let text_max = if avail_w >= 700.0 {
            (avail_w * 0.54).clamp(320.0, 560.0)
        } else {
            ui.available_width()
        };
        ui.allocate_ui(Vec2::new(text_max, 0.0), |ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 7.0;
                if let Some(tex) = &a.holly {
                    let sz = tex.size_vec2();
                    let h = 16.0;
                    let w = if sz.y > 0.0 { h * (sz.x / sz.y) } else { 20.0 };
                    let (r, _) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
                    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                    ui.painter().image(tex.id(), r, uv, Color32::WHITE);
                }
                ui.label(role::CARD_TITLE.with_color(pal::GOLD).text("HOLIDAY EVENT · SANDRA'S WORKSHOP (UNTIL 4 JAN)"));
                if in_njambalba {
                    widgets::badge(ui, "In Njambalba", pal::GOOD);
                } else if has_festive_gifts {
                    widgets::badge(ui, "Festive Gifts aboard", pal::GOOD);
                }
            });
            ui.add(egui::Label::new(role::HEADING.text(format!("Merry Christmas, CMDR {cmdr_label}!"))).wrap());
            ui.add(
                egui::Label::new(role::SECONDARY.paragraph(
                    "GalNet's annual gift run is live in Njambalba: load Festive Gifts at Frost Dock (32,400 Ls, small & medium pads), scan Sandra's Postbox outside, and deliver before 4 January.",
                ))
                .wrap(),
            );
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if widgets::button(ui, &format!("{} Plot Frost Dock", icon::NAVIGATION_ARROW))
                    .on_hover_text("Open Navigation and plot an exact ship route to Njambalba (Frost Dock has small and medium landing pads)")
                    .clicked()
                {
                    action = Some(HeroAction::PlotFrostDock);
                }
                if widgets::button(ui, &format!("{} Festive Flak", icon::SPARKLE))
                    .on_hover_text("Fire a celebratory salvo of Sandra's Workshop Festive Flak fireworks")
                    .clicked()
                {
                    launch_festive_flak(&ctx);
                }
            });
        });
        ui.min_rect()
    });

    let card_rect = shown.response.rect;
    crate::layout_dump::frame(ui, "card", card_rect, shown.inner);

    // Draw the Frost Dock starport artwork right onto the card background layer (behind text & buttons).
    let mut p_shapes = Vec::new();
    p_shapes.push(Shape::rect_filled(card_rect, corner::CARD, pal::CARD));
    if let Some(tex) = &a.frost_dock_hero {
        let inner = card_rect.shrink(1.0);
        if let Some((backdrop_mesh, img_rect)) = build_hero_backdrop_shape(inner, tex, 11.0) {
            p_shapes.push(backdrop_mesh);
            // Subtle twinkling Gaussian light glints anchored to the Cobra canopy, tree star and fireworks.
            let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            let glints: [(f32, f32, Color32, f32); 5] = [
                (0.49, 0.27, Color32::from_rgb(100, 232, 255), 0.7), // holographic tree star
                (0.67, 0.44, Color32::from_rgb(255, 206, 78), 1.9),  // Cobra cockpit lights
                (0.71, 0.39, Color32::from_rgb(255, 86, 76), 3.1),   // Cobra canopy crimson
                (0.66, 0.14, Color32::from_rgb(66, 230, 120), 4.2),  // firework emerald shimmer
                (0.87, 0.14, Color32::from_rgb(255, 214, 88), 5.3),  // firework gold shimmer
            ];
            if card_rect.width() >= 660.0 {
                for (gx, gy, col, ph) in glints {
                    let pulse = (0.50 + 0.50 * (t * 2.4 + ph).sin()).clamp(0.0, 1.0);
                    let center = pos2(img_rect.left() + img_rect.width() * gx, img_rect.top() + img_rect.height() * gy);
                    if inner.contains(center) {
                        let r = 7.0 + 4.5 * pulse;
                        let mut m = egui::epaint::Mesh::with_texture(a.glow.id());
                        let rect = Rect::from_center_size(center, Vec2::splat(r * 2.0));
                        let tint = col.gamma_multiply((0.36 * pulse).clamp(0.0, 1.0));
                        m.add_rect_with_uv(rect, uv, tint);
                        p_shapes.push(Shape::mesh(m));
                    }
                }
            }
        }
    }
    p_shapes.push(Shape::rect_stroke(
        card_rect,
        corner::CARD,
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 214, 72, 78)),
        StrokeKind::Inside,
    ));
    ui.painter().set(bg_idx, Shape::Vec(p_shapes));

    // Subtle frosted snow cap along the hero card's top rim as well.
    paint_card_frost(ui, card_rect);
    action
}

fn build_hero_backdrop_shape(card_rect: Rect, tex: &TextureHandle, corner_r: f32) -> Option<(Shape, Rect)> {
    let cw = card_rect.width();
    let ch = card_rect.height();
    if cw < 80.0 || ch < 40.0 {
        return None;
    }
    let img_sz = tex.size_vec2();
    let img_aspect = if img_sz.y > 0.0 { img_sz.x / img_sz.y } else { 960.0 / 280.0 };
    // Fit the full vertical scene cleanly inside the card height (keeping fireworks, Cobra Mk III,
    // holographic tree and gift canisters uncropped) and anchor it to the card's right side.
    let draw_h = ch * 1.04;
    let draw_w = (draw_h * img_aspect).min(cw * 0.92).max(cw * 0.56);
    let final_h = (draw_w / img_aspect).max(ch);
    let img_rect = Rect::from_min_size(
        pos2(card_rect.right() - draw_w, card_rect.center().y - final_h * 0.5),
        Vec2::new(draw_w, final_h),
    );

    let r = corner_r.min(ch * 0.5).min(cw * 0.25);
    let x_start = img_rect.left().max(card_rect.left() + r);
    let x_full = (x_start + draw_w * 0.36).min(card_rect.right() - r);
    let alpha_at = |x: f32| -> u8 {
        let t = ((x - x_start) / (x_full - x_start).max(1.0)).clamp(0.0, 1.0);
        let smooth = t * t * (3.0 - 2.0 * t);
        (smooth * 250.0).round() as u8
    };
    let uv_at = |pos: Pos2| -> Pos2 {
        pos2(
            ((pos.x - img_rect.left()) / img_rect.width().max(1.0)).clamp(0.0, 1.0),
            ((pos.y - img_rect.top()) / img_rect.height().max(1.0)).clamp(0.0, 1.0),
        )
    };

    let mut xs: Vec<f32> = Vec::with_capacity(22);
    let flat_end = (card_rect.right() - r).max(x_start);
    for i in 0..=10 {
        let u = i as f32 / 10.0;
        xs.push(x_start + (flat_end - x_start) * u);
    }
    for i in 1..=8 {
        let a = (i as f32 / 8.0) * std::f32::consts::FRAC_PI_2;
        xs.push(card_rect.right() - r + r * a.sin());
    }

    let mut mesh = egui::epaint::Mesh::with_texture(tex.id());
    for (idx_col, &x) in xs.iter().enumerate() {
        let dx = (x - (card_rect.right() - r)).max(0.0).min(r);
        let dy_cut = if dx > 0.0 { r - (r * r - dx * dx).max(0.0).sqrt() } else { 0.0 };
        let top = pos2(x, card_rect.top() + dy_cut);
        let bot = pos2(x, card_rect.bottom() - dy_cut);
        let col = Color32::from_white_alpha(alpha_at(x));
        let v = (idx_col * 2) as u32;
        mesh.vertices.push(egui::epaint::Vertex { pos: top, uv: uv_at(top), color: col });
        mesh.vertices.push(egui::epaint::Vertex { pos: bot, uv: uv_at(bot), color: col });
        if idx_col > 0 {
            let prev = v - 2;
            mesh.indices.extend_from_slice(&[prev, prev + 1, v, prev + 1, v + 1, v]);
        }
    }
    Some((Shape::mesh(mesh), img_rect))
}

// ---------------------------------------------------------------------------------------------
// Physics-driven interactive 3D cockpit bobblehead (sidebar commander shelf)

#[derive(Default)]
struct BobbleSim {
    kind: usize,
    angle: f32,
    vel: f32,
    last_t: Option<f64>,
    last_hover_x: Option<f32>,
}

impl BobbleSim {
    fn kick(&mut self, impulse: f32) {
        self.vel = (self.vel + impulse).clamp(-6.5, 6.5);
    }

    /// Advances the 2nd-order damped spring oscillator; returns `true` while still moving.
    fn step(&mut self, dt: f32) -> bool {
        let dt = dt.clamp(0.0, 0.05);
        if dt <= 0.0 {
            return self.is_moving();
        }
        // Underdamped cockpit bobblehead spring (~2.1 Hz natural bounce, settles cleanly in ~1.5 s).
        let acc = -175.0 * self.angle - 5.0 * self.vel;
        self.vel += acc * dt;
        self.angle = (self.angle + self.vel * dt).clamp(-0.44, 0.44);
        if self.angle.abs() < 0.002 && self.vel.abs() < 0.008 {
            self.angle = 0.0;
            self.vel = 0.0;
            false
        } else {
            true
        }
    }

    fn is_moving(&self) -> bool {
        self.angle.abs() >= 0.002 || self.vel.abs() >= 0.008
    }
}

fn bobble_sim(ctx: &egui::Context) -> Arc<Mutex<BobbleSim>> {
    let id = egui::Id::new("christmas-bobble-sim");
    if let Some(arc) = ctx.data(|d| d.get_temp::<Arc<Mutex<BobbleSim>>>(id)) {
        return arc;
    }
    let arc = Arc::new(Mutex::new(BobbleSim::default()));
    ctx.data_mut(|d| d.insert_temp(id, arc.clone()));
    arc
}

/// Gives the sidebar cockpit bobblehead a G-force wobble impulse (e.g. on FSD jump or docking).
pub fn kick_bobblehead(ctx: &egui::Context, impulse: f32) {
    let sim_arc = bobble_sim(ctx);
    sim_arc.lock().kick(impulse);
    ctx.request_repaint();
}

/// Renders the interactive spring-mounted cockpit bobblehead perched at `shelf_right` on the
/// sidebar's Commander shelf. Click to cycle through 4 Elite Dangerous holiday bobbleheads;
/// brush with the mouse or jump in-game to make it wobble with real spring physics.
pub fn sidebar_bobblehead(ui: &mut Ui, shelf_right: Pos2, animate: bool) {
    let hit = Rect::from_min_size(pos2(shelf_right.x - 42.0, shelf_right.y - 46.0), Vec2::new(42.0, 46.0));
    let resp = ui
        .interact(hit, ui.id().with("sidebar-xmas-bobble"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);

    let ctx = ui.ctx();
    let sim_arc = bobble_sim(ctx);
    let now = ui.input(|i| i.time);
    let hover_pos = ui.input(|i| i.pointer.hover_pos());

    let (kind, angle, moving) = {
        let mut sim = sim_arc.lock();
        if animate {
            if resp.hovered() {
                if let Some(hp) = hover_pos {
                    if let Some(prev_x) = sim.last_hover_x {
                        let dx = hp.x - prev_x;
                        if dx.abs() > 0.5 {
                            sim.kick((dx * 0.14).clamp(-3.2, 3.2));
                        }
                    }
                    sim.last_hover_x = Some(hp.x);
                }
            } else {
                sim.last_hover_x = None;
            }
            if resp.clicked() {
                sim.kind = (sim.kind + 1) % BOBBLE_NAMES.len();
                sim.kick(4.4);
            }
            let dt = sim.last_t.map_or(0.0, |p| (now - p).clamp(0.0, 0.05) as f32);
            sim.last_t = Some(now);
            let moving = sim.step(dt);
            (sim.kind, sim.angle, moving)
        } else {
            sim.last_t = None;
            (sim.kind, -0.07, false)
        }
    };

    if animate && moving {
        ctx.request_repaint_after(Duration::from_millis(16));
    }

    let name = BOBBLE_NAMES[kind % BOBBLE_NAMES.len()];
    resp.on_hover_text(format!("Cockpit bobblehead: {name}\nClick to switch"));

    let mut p = ui.painter().clone();
    p.set_clip_rect(ui.clip_rect().expand(10.0));
    let base_cx = hit.center().x;
    let base_y = hit.bottom() - 2.0;

    // 1. Brushed dark-steel Elite cockpit mounting puck.
    let puck = Rect::from_center_size(pos2(base_cx, base_y - 2.0), Vec2::new(18.0, 4.5));
    p.rect_filled(puck, CornerRadius::same(2), Color32::from_rgb(48, 52, 60));
    p.rect_stroke(puck, CornerRadius::same(2), Stroke::new(0.8, Color32::from_rgb(104, 112, 124)), StrokeKind::Inside);

    // 2. Flexing 3-turn metallic coiled spring connecting puck to figure pivot.
    let spring_h = 6.5;
    let sway_x = angle.sin() * 4.5;
    let pivot = pos2(base_cx + sway_x, puck.top() - spring_h);
    let spring_stroke = Stroke::new(1.15, Color32::from_rgb(168, 178, 192));
    let s0 = pos2(base_cx, puck.top());
    let s1 = pos2(base_cx + sway_x * 0.25 - 3.2, puck.top() - spring_h * 0.25);
    let s2 = pos2(base_cx + sway_x * 0.55 + 3.2, puck.top() - spring_h * 0.55);
    let s3 = pos2(base_cx + sway_x * 0.85 - 2.6, puck.top() - spring_h * 0.82);
    p.add(Shape::line(vec![s0, s1, s2, s3, pivot], spring_stroke));

    // 3. Rotated 3D studio bobblehead figurine pivoting naturally on top of the spring.
    let a = assets(ctx);
    if let Some(tex) = &a.bobbles[kind % a.bobbles.len()] {
        let fig = 36.0;
        let offset = Vec2::new(angle.sin() * (fig * 0.42), -angle.cos() * (fig * 0.42));
        let center = pivot + offset;
        paint_rotated_tex(&p, tex, center, Vec2::splat(fig), angle, Color32::WHITE);
    }
}

// ---------------------------------------------------------------------------------------------
// Festive Flak Launcher fireworks (GPU Gaussian bloom star-bursts)

struct FlakShell {
    delay: f32,
    x: f32,
    y: f32,
    target_y: f32,
    vy: f32,
    colour: Color32,
}

struct FlakSpark {
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    age: f32,
    life: f32,
    colour: Color32,
    radius: f32,
    crackle_phase: f32,
}

struct FlakFlash {
    x: f32,
    y: f32,
    age: f32,
    colour: Color32,
}

#[derive(Default)]
struct FlakSim {
    shells: Vec<FlakShell>,
    sparks: Vec<FlakSpark>,
    flashes: Vec<FlakFlash>,
    rng: u64,
}

impl FlakSim {
    fn queue_salvo(&mut self, rect: Rect, bank_x: &RangeInclusive<f32>) {
        if self.shells.len() > 9 {
            return;
        }
        let left = *bank_x.start();
        let right = *bank_x.end();
        let span = (right - left).max(160.0);
        for i in 0..3 {
            self.rng = self.rng.wrapping_add(17);
            let u = 0.22 + (i as f32 * 0.28) + (hash01(self.rng) - 0.5) * 0.14;
            let x = left + span * u.clamp(0.14, 0.86);
            let target_y = rect.top() + rect.height() * (0.16 + hash01(self.rng + 5) * 0.18);
            let colour = FLAK_COLOURS[(self.rng as usize + i) % FLAK_COLOURS.len()];
            self.shells.push(FlakShell {
                delay: i as f32 * 0.18,
                x,
                y: rect.bottom() - 12.0,
                target_y,
                vy: -((rect.bottom() - target_y) / 0.38).clamp(480.0, 1400.0),
                colour,
            });
        }
    }

    fn detonate(&mut self, x: f32, y: f32, primary: Color32) {
        self.flashes.push(FlakFlash { x, y, age: 0.0, colour: primary });
        let accent = FLAK_COLOURS[(self.rng as usize + 2) % FLAK_COLOURS.len()];
        const COUNT: usize = 44;
        for i in 0..COUNT {
            self.rng = self.rng.wrapping_add(31);
            let a = (i as f32 / COUNT as f32) * std::f32::consts::TAU + (hash01(self.rng) - 0.5) * 0.12;
            let ring = if i % 3 == 0 { 0.58 } else { 1.0 };
            let speed = (105.0 + hash01(self.rng + 7) * 145.0) * ring;
            let colour = if i % 4 == 0 { accent } else { primary };
            self.sparks.push(FlakSpark {
                x,
                y,
                vx: a.cos() * speed,
                vy: a.sin() * speed,
                age: 0.0,
                life: 1.05 + hash01(self.rng + 13) * 0.65,
                colour,
                radius: 2.0 + hash01(self.rng + 19) * 1.4,
                crackle_phase: hash01(self.rng + 23) * std::f32::consts::TAU,
            });
        }
    }

    fn step(&mut self, dt: f32) {
        let mut detonations = Vec::new();
        for s in &mut self.shells {
            if s.delay > 0.0 {
                s.delay -= dt;
                continue;
            }
            s.y += s.vy * dt;
            if s.y <= s.target_y {
                detonations.push((s.x, s.target_y, s.colour));
            }
        }
        self.shells.retain(|s| s.delay > 0.0 || s.y > s.target_y);
        for (x, y, col) in detonations {
            self.detonate(x, y, col);
        }

        let drag = (-2.4 * dt).exp();
        for sp in &mut self.sparks {
            sp.age += dt;
            sp.vx *= drag;
            sp.vy = sp.vy * drag + 52.0 * dt;
            sp.x += sp.vx * dt;
            sp.y += sp.vy * dt;
        }
        self.sparks.retain(|sp| sp.age < sp.life);

        for fl in &mut self.flashes {
            fl.age += dt;
        }
        self.flashes.retain(|fl| fl.age < 0.28);
    }

    fn active(&self) -> bool {
        !self.shells.is_empty() || !self.sparks.is_empty() || !self.flashes.is_empty()
    }
}

fn flak_sim(ctx: &egui::Context) -> Arc<Mutex<FlakSim>> {
    let id = egui::Id::new("christmas-flak-sim");
    if let Some(arc) = ctx.data(|d| d.get_temp::<Arc<Mutex<FlakSim>>>(id)) {
        return arc;
    }
    let arc = Arc::new(Mutex::new(FlakSim { rng: 0xF1A4_2026_1225, ..Default::default() }));
    ctx.data_mut(|d| d.insert_temp(id, arc.clone()));
    arc
}

/// Launches a celebratory 3-shell salvo of Sandra's Workshop Festive Flak fireworks.
pub fn launch_festive_flak(ctx: &egui::Context) {
    let rect = ctx.content_rect();
    let left = (rect.left() + 260.0).min(rect.center().x - 80.0).max(rect.left() + 40.0);
    let right = (rect.right() - 40.0).max(left + 120.0);
    flak_sim(ctx).lock().queue_salvo(rect, &(left..=right));
    ctx.request_repaint();
}

fn paint_flak(p: &egui::Painter, sim: &FlakSim, glow: &TextureHandle) {
    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    for s in &sim.shells {
        if s.delay > 0.0 {
            continue;
        }
        let head = pos2(s.x, s.y);
        let tail = pos2(s.x, s.y + 18.0);
        p.line_segment([head, tail], Stroke::new(1.8, Color32::from_rgba_unmultiplied(255, 232, 160, 210)));
        p.image(glow.id(), Rect::from_center_size(head, Vec2::splat(16.0)), uv, Color32::from_rgba_unmultiplied(255, 224, 128, 175));
    }
    for fl in &sim.flashes {
        let k = (fl.age / 0.28).clamp(0.0, 1.0);
        let r = 24.0 + 42.0 * k;
        let a = ((1.0 - k) * (1.0 - k) * 0.55).clamp(0.0, 1.0);
        p.image(glow.id(), Rect::from_center_size(pos2(fl.x, fl.y), Vec2::splat(r * 2.0)), uv, fl.colour.gamma_multiply(a));
    }
    for sp in &sim.sparks {
        let k = (sp.age / sp.life).clamp(0.0, 1.0);
        let fade = (1.0 - k).powf(1.4);
        let crackle = if k > 0.55 {
            0.55 + 0.45 * (sp.age * 26.0 + sp.crackle_phase).sin()
        } else {
            1.0
        };
        let intensity = (fade * crackle).clamp(0.0, 1.0);
        let pos = pos2(sp.x, sp.y);
        let tail = pos2(sp.x - sp.vx * 0.045, sp.y - sp.vy * 0.045);
        p.line_segment([pos, tail], Stroke::new(1.5 * (1.0 - k * 0.5), sp.colour.gamma_multiply(0.75 * intensity)));
        let halo_r = sp.radius * 4.0;
        p.image(glow.id(), Rect::from_center_size(pos, Vec2::splat(halo_r * 2.0)), uv, sp.colour.gamma_multiply(0.55 * intensity));
        p.circle_filled(pos, sp.radius * 0.55, Color32::from_white_alpha((240.0 * intensity) as u8));
    }
}

// ---------------------------------------------------------------------------------------------
// In-game Overlay ("Dynamic Island") delicate festive top rim

/// Paints a restrained frost snow crest and steady micro cockpit fairy-light dots along the top
/// rim of the in-game overlay island. Never obscures content and never requests extra repaints.
pub fn paint_overlay_festive(p: &egui::Painter, rect: Rect, radius: f32, k: f32) {
    let inset = (radius * 0.88).max(12.0 * k);
    let left = rect.left() + inset;
    let right = rect.right() - inset;
    let span = right - left;
    if span < 28.0 * k {
        return;
    }

    let y_top = rect.top() + 0.4 * k;
    let samples = ((span / (6.0 * k)).round() as usize).clamp(10, 40);
    let mut mesh = egui::epaint::Mesh::default();
    let top_col = Color32::from_rgba_unmultiplied(245, 251, 255, 225);
    let bot_col = Color32::from_rgba_unmultiplied(166, 204, 240, 145);

    for s in 0..=samples {
        let u = s as f32 / samples as f32;
        let x = left + u * span;
        let taper = (u * std::f32::consts::PI).sin().powf(0.6);
        let h = (2.2 + 0.7 * (u * 13.0).sin()) * k * taper;
        let idx = (s * 2) as u32;
        mesh.vertices.push(egui::epaint::Vertex { pos: pos2(x, y_top), uv: egui::epaint::WHITE_UV, color: top_col });
        mesh.vertices.push(egui::epaint::Vertex { pos: pos2(x, y_top + h), uv: egui::epaint::WHITE_UV, color: bot_col });
        if s > 0 {
            let prev = idx - 2;
            mesh.indices.extend_from_slice(&[prev, prev + 1, idx, prev + 1, idx + 1, idx]);
        }
    }
    p.add(Shape::mesh(mesh));

    // Steady micro cockpit string-light bulbs along the snow rim.
    let bulbs = ((span / (28.0 * k)).round() as usize).clamp(3, 14);
    let step = span / bulbs as f32;
    for i in 0..bulbs {
        let bx = left + (i as f32 + 0.5) * step;
        let by = y_top + 2.3 * k;
        let col = FLAK_COLOURS[i % FLAK_COLOURS.len()];
        p.circle_filled(pos2(bx, by), 3.4 * k, col.gamma_multiply(0.24));
        p.circle_filled(pos2(bx, by), 1.45 * k, col.gamma_multiply(0.95));
        p.circle_filled(pos2(bx - 0.35 * k, by - 0.35 * k), 0.55 * k, Color32::from_white_alpha(210));
    }
}

// ---------------------------------------------------------------------------------------------
// 4-layer snowfall + mouse breeze + landing puffs + 2-layer accumulating bottom snowbank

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
        if (win.width() - self.last_size.x).abs() > 2.0 || (win.height() - self.last_size.y).abs() > 2.0 {
            let sx = win.width() / self.last_size.x.max(1.0);
            let sy = win.height() / self.last_size.y.max(1.0);
            for f in &mut self.flakes {
                f.x = win.left() + (f.x - win.left()) * sx;
                f.y = win.top() + (f.y - win.top()) * sy;
            }
            self.last_size = win.size();
        }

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

/// Paints 4-layer falling snow, Festive Flak fireworks, landing sparkle puffs, and the 2-layer
/// accumulating wavy snowbank along `bank_x` at the bottom of the window, plus the circular `×`
/// dismiss button in the bottom-right window margin. Pauses automatically while unfocused or
/// minimized so Elite Dangerous keeps its full frame rate. Returns `true` when `×` is clicked.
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

    let flak_arc = flak_sim(ctx);
    let mut step_dt = 0.0_f32;
    {
        let mut sim = sim_arc.lock();
        if !force_shot {
            if focused {
                if let Some(prev) = sim.last_t {
                    let dt = (raw_t - prev).clamp(0.0, 0.06) as f32;
                    step_dt = dt;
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
    {
        let mut flak = flak_arc.lock();
        if !force_shot && focused && step_dt > 0.0 && flak.active() {
            flak.step(step_dt);
        }
    }

    let sim = sim_arc.lock();
    let flak = flak_arc.lock();
    let elapsed = sim.elapsed;
    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));

    egui::Area::new(egui::Id::new("christmas-snow"))
        .fixed_pos(rect.min)
        .order(egui::Order::Foreground)
        .interactable(false)
        .show(ctx, |ui| {
            let p = ui.painter_at(rect);

            // 1. Falling snowflakes across 4 depth layers.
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

            // 2. Festive Flak Launcher fireworks (active bursts only).
            if flak.active() {
                paint_flak(&p, &flak, &a.glow);
            }

            // 3. 2-layer 3D wavy accumulating snowbank along the bottom edge.
            paint_snowbank(&p, rect.bottom(), &bank_x, &sim, elapsed, &a.glow);

            // 4. Soft bright landing puffs where snowflakes touch down on the snowbank.
            for puff in &sim.puffs {
                let k = (puff.age / puff.life).clamp(0.0, 1.0);
                let r = puff.max_r * (0.45 + 0.55 * k);
                let alpha = ((1.0 - k) * (1.0 - k) * 195.0) as u8;
                let pr = Rect::from_center_size(pos2(puff.x, puff.y), Vec2::splat(r * 2.0));
                p.image(a.glow.id(), pr, uv, Color32::from_white_alpha(alpha));
            }
        });

    drop(flak);
    drop(sim);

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

/// Paints a 2-layer 3D wavy snowbank along `bank_x` at `bottom_y`.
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
        assert_eq!(ymd_from_unix_secs(1_709_164_800), (2024, 2, 29));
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
        for (name, bytes) in [
            ("santa-hat.png", SANTA_HAT_PNG),
            ("holly.png", HOLLY_PNG),
            ("frost-dock-hero.jpg", FROST_DOCK_HERO_JPG),
            ("bobble-cmdr.png", BOBBLE_CMDR_PNG),
            ("bobble-thargoid.png", BOBBLE_THARGOID_PNG),
            ("bobble-snowman.png", BOBBLE_SNOWMAN_PNG),
            ("bobble-mug.png", BOBBLE_MUG_PNG),
        ] {
            let img = image::load_from_memory(bytes).expect(name);
            assert!(img.width() >= 64 && img.height() >= 64, "{name}: {}x{}", img.width(), img.height());
        }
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

    #[test]
    fn bobblehead_spring_oscillates_and_settles_to_rest() {
        let mut sim = BobbleSim::default();
        sim.kick(4.0);
        let mut saw_positive = false;
        let mut saw_negative = false;
        for _ in 0..240 {
            sim.step(0.016);
            if sim.angle > 0.05 {
                saw_positive = true;
            }
            if sim.angle < -0.02 {
                saw_negative = true;
            }
        }
        assert!(saw_positive && saw_negative, "bobblehead should oscillate back and forth");
        assert!(!sim.is_moving() && sim.angle == 0.0, "bobblehead should settle completely to zero repaints");
    }

    #[test]
    fn festive_flak_salvo_bursts_and_clears() {
        let win = Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 800.0));
        let mut flak = FlakSim::default();
        flak.queue_salvo(win, &(280.0..=1200.0));
        assert!(flak.active());
        let mut max_sparks = 0usize;
        for _ in 0..220 {
            flak.step(0.02);
            max_sparks = max_sparks.max(flak.sparks.len());
        }
        assert!(max_sparks >= 44, "salvo should detonate into flak sparks");
        assert!(!flak.active(), "flak particles should decay completely so repaints stop");
    }
}
