//! Visual identity: palette, type scale and egui style, modelled on macOS 26 in dark mode.
//!
//! Charcoal layers rather than pure black, Apple's system colours for meaning, one accent (Elite
//! orange, which is also Apple's system orange), hairline separators instead of boxes, and a clear
//! type scale set in Inter (bundled; the open typeface closest to Apple's SF Pro).
//!
//! docs/DESIGN.md says how each token is used: `pal`, `space`, `corner` and the type roles in `role`.

use egui::{Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, RichText, Shadow, Stroke, TextFormat, TextStyle};
use std::sync::Arc;

pub mod pal {
    use egui::Color32;

    // Surfaces, back to front.
    /// Window background (content area).
    pub const WINDOW: Color32 = Color32::from_rgb(28, 28, 30);
    /// The floating sidebar.
    pub const SIDEBAR: Color32 = Color32::from_rgb(40, 40, 43);
    /// Cards, grouped lists, popovers.
    pub const CARD: Color32 = Color32::from_rgb(44, 44, 46);
    /// Controls on a card (buttons, segmented control track), hover.
    pub const CARD_HI: Color32 = Color32::from_rgb(58, 58, 60);
    /// Pressed controls, the selected segment.
    pub const CONTROL: Color32 = Color32::from_rgb(78, 78, 82);
    /// Text fields and wells.
    pub const FIELD: Color32 = Color32::from_rgb(33, 33, 36);
    /// Hairlines between rows and around fields.
    pub const SEPARATOR: Color32 = Color32::from_rgb(60, 60, 63);

    // Older names, kept so every page shares one palette.
    pub const BORDER: Color32 = SEPARATOR;

    // Labels: primary, secondary, tertiary.
    pub const TEXT: Color32 = Color32::from_rgb(245, 245, 247);
    /// Secondary text and icons. Light enough for 12 to 13 pt text at 1x (APCA Lc 63 on `CARD`; reading text needs
    /// Lc 60), with a clear step under `TEXT`.
    pub const DIM: Color32 = Color32::from_rgb(190, 190, 194);
    pub const FAINT: Color32 = Color32::from_rgb(110, 110, 115);
    /// Lines and marks that should stay quiet next to data, not text: Mining's map scale and landing rings, the
    /// trailing side of a conflict, the overlay's place on the screen. The grey `DIM` was before it got lighter.
    pub const QUIET_MARK: Color32 = Color32::from_rgb(152, 152, 157);

    // Accent: Apple's system orange, close to Elite's HUD orange.
    pub const ACCENT: Color32 = Color32::from_rgb(255, 159, 10);
    pub const ACCENT_SOFT: Color32 = Color32::from_rgb(255, 179, 64);
    pub const ACCENT_BG: Color32 = Color32::from_rgb(74, 52, 20);
    /// Text on an accent fill.
    pub const ON_ACCENT: Color32 = Color32::from_rgb(32, 20, 2);

    // Apple system colours (dark appearance).
    pub const BLUE: Color32 = Color32::from_rgb(10, 132, 255);
    pub const CYAN: Color32 = Color32::from_rgb(100, 210, 255);
    // Kept with the palette, though no page uses it now (data colour 3 is its darker step).
    #[allow(dead_code)]
    pub const TEAL: Color32 = Color32::from_rgb(64, 200, 224);
    pub const MINT: Color32 = Color32::from_rgb(102, 212, 207);
    pub const GOOD: Color32 = Color32::from_rgb(48, 209, 88);
    pub const WARN: Color32 = Color32::from_rgb(255, 214, 10);
    pub const BAD: Color32 = Color32::from_rgb(255, 69, 58);
    pub const PINK: Color32 = Color32::from_rgb(255, 55, 95);
    pub const PURPLE: Color32 = Color32::from_rgb(191, 90, 242);
    pub const GOLD: Color32 = Color32::from_rgb(255, 204, 0);
    pub const GRAY: Color32 = Color32::from_rgb(142, 142, 147);
    /// Apple's indigo, in its lighter accessible tone: fleet carriers.
    pub const INDIGO: Color32 = Color32::from_rgb(125, 122, 255);

    // Text tones of the two system colours too dark for text on a card (`BAD` is 4.1:1 there, `BLUE` 3.8:1); these
    // reach 4.9:1.
    /// `BAD` as text: danger, loss, wanted.
    pub const BAD_TEXT: Color32 = Color32::from_rgb(255, 105, 97);
    /// `BLUE` as text: information.
    pub const BLUE_TEXT: Color32 = Color32::from_rgb(64, 156, 255);

    // The overlay's island: pure black, white text, and opaque equivalents of Apple's translucent greys on black.
    pub const ISLAND: Color32 = Color32::BLACK;
    /// Secondary text on the island (62 % white).
    pub const ISLAND_DIM: Color32 = Color32::from_rgb(146, 146, 152);
    /// The hairline around the island, over whatever is behind it.
    pub const ISLAND_HAIR: Color32 = Color32::from_rgba_premultiplied(23, 23, 23, 23);
    /// A radar dial's face, its rings, and a progress ring's track.
    pub const ISLAND_DIAL: Color32 = Color32::from_rgb(28, 28, 30);
    pub const ISLAND_LINE: Color32 = Color32::from_rgb(58, 58, 60);
    pub const ISLAND_TRACK: Color32 = Color32::from_rgb(41, 41, 42);

    /// Fleet › Plan a loadout's ship map: the hull's plate at the nose (`CARD_HI` at 55 %) shading to its colour from
    /// 45 % down (`CARD` at 90 %), as if lit from ahead; and the shadow under the part picked as it lifts.
    pub const PLATE_NOSE: Color32 = Color32::from_rgba_premultiplied(32, 32, 33, 140);
    pub const PLATE: Color32 = Color32::from_rgba_premultiplied(40, 40, 41, 230);
    pub const LIFT_SHADOW: Color32 = Color32::from_rgba_premultiplied(0, 0, 0, 110);

    /// Chart colours (docs/DESIGN.md › Data colours), for charts only: a status colour never stands for a series, and
    /// a series colour never stands for a status.
    pub mod data {
        use super::{BLUE, CARD_HI, PINK, PURPLE};
        use egui::Color32;

        /// Series take these in this order and keep them when a filter removes others. One series is `SERIES[0]`; a
        /// scatter or a map uses only the first three, which stay apart for colour-blind readers too. More than six
        /// series: fold the rest into "Other" or split the chart. Orange, teal and gold are a step darker than the
        /// system colours, so they don't outweigh blue.
        pub const SERIES: [Color32; 6] = [
            BLUE,
            Color32::from_rgb(206, 127, 6), // #CE7F06, the accent's hue
            Color32::from_rgb(1, 166, 189), // #01A6BD, teal
            PINK,
            PURPLE,
            Color32::from_rgb(180, 143, 0), // #B48F00, gold
        ];
        /// An amount on a heat map, none to most.
        pub const HEAT: [Color32; 6] = [
            CARD_HI,
            Color32::from_rgb(0, 67, 137),   // #004389
            Color32::from_rgb(0, 88, 176),   // #0058B0
            Color32::from_rgb(5, 111, 216),  // #056FD8
            Color32::from_rgb(23, 134, 255), // #1786FF
            Color32::from_rgb(99, 166, 254), // #63A6FE
        ];
        /// In against out: bars either side of `BASELINE`.
        pub const IN: Color32 = SERIES[0];
        pub const OUT: Color32 = SERIES[1];
        /// A chart's baseline (its grid is hairlines in `CARD_HI`).
        pub const BASELINE: Color32 = Color32::from_rgb(72, 72, 74);
    }
}

/// Semibold: headings, numbers, emphasis.
pub fn display_family() -> FontFamily {
    FontFamily::Name(SEMIBOLD.into())
}

/// Semibold text of `size` (headings, figures, emphasis).
pub fn display(size: f32) -> FontId {
    FontId::new(size, display_family())
}

/// Bold text of `size` (large titles).
pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(BOLD.into()))
}

/// Medium text of `size` (the overlay's secondary lines).
pub fn medium(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(MEDIUM.into()))
}

// Font families of the bundled Inter: one per weight, and copies of three weights with tabular figures.
const MEDIUM: &str = "medium";
const SEMIBOLD: &str = "semibold";
const BOLD: &str = "bold";
const TABULAR: &str = "tabular";
const TABULAR_MEDIUM: &str = "tabular-medium";
const TABULAR_SEMIBOLD: &str = "tabular-semibold";

/// The family of a weight, with Inter's tabular figures or its proportional ones.
fn family(weight: Weight, tabular: bool) -> FontFamily {
    match (weight, tabular) {
        (Weight::Mono, _) => FontFamily::Monospace,
        (Weight::Regular, false) => FontFamily::Proportional,
        (Weight::Regular, true) => FontFamily::Name(TABULAR.into()),
        (Weight::Medium, false) => FontFamily::Name(MEDIUM.into()),
        (Weight::Medium, true) => FontFamily::Name(TABULAR_MEDIUM.into()),
        (Weight::SemiBold, false) => FontFamily::Name(SEMIBOLD.into()),
        (Weight::SemiBold, true) => FontFamily::Name(TABULAR_SEMIBOLD.into()),
    }
}

/// Phosphor's filled icons at `size` (the overlay's glyphs; `egui_phosphor::fill` names them).
pub fn icon_fill(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(ICON_FILL.into()))
}

/// The font family of Phosphor's filled icons.
const ICON_FILL: &str = "phosphor-fill";

/// Type scale (points), after Apple's text styles, sized for reading at arm's length on a desktop
/// monitor. Nothing in the app is smaller than `CAPTION`.
pub mod size {
    pub const TITLE3: f32 = 19.0;
    pub const HEADLINE: f32 = 15.5;
    pub const BODY: f32 = 14.5;
    pub const CALLOUT: f32 = 14.0;
    pub const FOOTNOTE: f32 = 13.0;
    pub const CAPTION: f32 = 12.0;
}

/// Spacing on a 4-pt base (docs/DESIGN.md › Space and shape). Each step is named for its value in points.
pub mod space {
    pub const S4: f32 = 4.0;
    pub const S8: f32 = 8.0;
    pub const S12: f32 = 12.0;
    pub const S16: f32 = 16.0;
    pub const S20: f32 = 20.0;
    pub const S24: f32 = 24.0;
    pub const S32: f32 = 32.0;
    pub const S48: f32 = 48.0;
    /// Inside a card, on every side.
    pub const CARD_PAD: f32 = S16;
    /// Between cards.
    pub const CARD_GAP: f32 = S16;
}

/// Corner radii (docs/DESIGN.md › Space and shape): smaller things get smaller corners, so nested shapes stay
/// concentric.
pub mod corner {
    use egui::CornerRadius;

    pub const CHIP: CornerRadius = CornerRadius::same(6);
    /// Buttons, fields, the segmented control.
    pub const CONTROL: CornerRadius = CornerRadius::same(8);
    /// Callouts and wells inside a card.
    pub const CALLOUT: CornerRadius = CornerRadius::same(10);
    pub const CARD: CornerRadius = CornerRadius::same(14);
    pub const SIDEBAR: CornerRadius = CornerRadius::same(16);
    /// Pills and the round toolbar buttons: egui keeps a corner to half the shape's shorter side, so this is as round
    /// as the shape allows.
    pub const ROUND: CornerRadius = CornerRadius::same(u8::MAX);
}

/// A weight of the bundled Inter, or the monospace face.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Weight {
    Regular,
    Medium,
    SemiBold,
    /// Hack, egui's own monospace font: the same on every system.
    Mono,
}

/// A type role of docs/DESIGN.md › Type: size, line height, weight, letter spacing and colour together, so code names
/// a role rather than a size. The roles are in [`role`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Role {
    /// Points.
    pub size: f32,
    /// Line height in points, for wrapped text ([`Role::paragraph`]). A single line keeps the font's own height: egui
    /// puts a taller line's extra room under the text, so it would sit high beside other text.
    pub line: f32,
    pub weight: Weight,
    /// Letter spacing in em (negative is tighter); only the roles from 20 pt up have any.
    pub tracking: f32,
    pub color: Color32,
    /// Every digit equally wide (Inter's tabular figures), so numbers in a column and on a chart's axis line up. A big
    /// figure on its own keeps Inter's proportional digits.
    pub tabular_figures: bool,
}

impl Role {
    /// This role with tabular figures.
    pub const fn tabular(self) -> Role {
        Role { tabular_figures: true, ..self }
    }

    /// This role in SemiBold: the value that reads first in a row or a legend.
    pub const fn semibold(self) -> Role {
        Role { weight: Weight::SemiBold, ..self }
    }

    /// This role in another colour, one that means something (`pal::GOOD` for a gain, `pal::BAD_TEXT` for a loss).
    pub const fn with_color(self, color: Color32) -> Role {
        Role { color, ..self }
    }

    pub fn font(self) -> FontId {
        FontId::new(self.size, family(self.weight, self.tabular_figures))
    }

    /// Letter spacing in points.
    pub fn letter_spacing(self) -> f32 {
        self.tracking * self.size
    }

    /// `text` in this role: its font, colour and letter spacing.
    pub fn text(self, text: impl Into<String>) -> RichText {
        RichText::new(text).font(self.font()).color(self.color).extra_letter_spacing(self.letter_spacing())
    }

    /// Wrapped text in this role, lines the role's line height apart.
    pub fn paragraph(self, text: impl Into<String>) -> RichText {
        self.text(text).line_height(Some(self.line))
    }

    /// A section of an `egui::text::LayoutJob` in this role (a value and its unit, for one).
    pub fn format(self) -> TextFormat {
        TextFormat { font_id: self.font(), color: self.color, extra_letter_spacing: self.letter_spacing(), ..Default::default() }
    }
}

/// The type roles of docs/DESIGN.md › Type. The canvas's weights 550 and 650 are Medium and SemiBold here.
pub mod role {
    use super::{Role, Weight, pal};
    use egui::Color32;

    const fn role(size: f32, line: f32, weight: Weight, tracking: f32, color: Color32) -> Role {
        Role { size, line, weight, tracking, color, tabular_figures: false }
    }

    /// The one big figure of a card or a view (`27.63 B Cr`).
    pub const FIGURE: Role = role(28.0, 34.0, Weight::SemiBold, -0.025, pal::TEXT);
    /// A page's title in its header.
    pub const PAGE_TITLE: Role = role(24.0, 30.0, Weight::SemiBold, -0.02, pal::TEXT);
    /// A page's title in a compact header (a small window, or Settings › Display › Header and tabs).
    pub const PAGE_TITLE_COMPACT: Role = role(20.0, 26.0, Weight::SemiBold, -0.015, pal::TEXT);
    /// The name a card is about: the ship, the system.
    pub const HEADING: Role = role(20.0, 26.0, Weight::SemiBold, -0.015, pal::TEXT);
    /// The title of a panel, a card that holds a chart or a table ("Money in and out").
    pub const PANEL_TITLE: Role = role(15.0, 20.0, Weight::SemiBold, 0.0, pal::TEXT);
    /// The title of a summary card ("Commander").
    pub const CARD_TITLE: Role = role(13.0, 18.0, Weight::SemiBold, 0.0, pal::DIM);
    pub const BODY: Role = role(14.0, 20.0, Weight::Regular, 0.0, pal::TEXT);
    /// What qualifies the text above it ("Docked at TCG BARBAROS in Orrere"), notes and captions.
    pub const SECONDARY: Role = role(13.0, 18.0, Weight::Regular, 0.0, pal::DIM);
    /// The label of a control or a value ("Prices no older than").
    pub const LABEL: Role = role(12.0, 16.0, Weight::Medium, 0.0, pal::DIM);
    /// Identifiers and times only (`KFK-L3V`, `14:31`).
    pub const MONO: Role = role(12.0, 16.0, Weight::Mono, 0.0, pal::TEXT);
    /// A chart's axis labels (docs/DESIGN.md › Charts): 12 pt, `DIM`, tabular figures.
    pub const AXIS: Role = role(12.0, 16.0, Weight::Regular, 0.0, pal::DIM).tabular();
}

/// The first font file found among `names`, in the user's or the system's font folder.
fn find_font(names: &[&str]) -> Option<Vec<u8>> {
    let mut dirs = Vec::new();
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        dirs.push(std::path::PathBuf::from(local).join("Microsoft").join("Windows").join("Fonts"));
    }
    if let Some(w) = std::env::var_os("WINDIR") {
        dirs.push(std::path::PathBuf::from(w).join("Fonts"));
    }
    names.iter().find_map(|n| dirs.iter().find_map(|d| std::fs::read(d.join(n)).ok()))
}

/// Inter (SIL OFL 1.1, data/fonts/inter): the closest open match to Apple's SF Pro, compiled in so
/// every PC gets the same type.
const INTER_REGULAR: &[u8] = include_bytes!("../../../data/fonts/inter/Inter-Regular.ttf");
const INTER_MEDIUM: &[u8] = include_bytes!("../../../data/fonts/inter/Inter-Medium.ttf");
const INTER_SEMIBOLD: &[u8] = include_bytes!("../../../data/fonts/inter/Inter-SemiBold.ttf");
const INTER_BOLD: &[u8] = include_bytes!("../../../data/fonts/inter/Inter-Bold.ttf");
/// Inter with tabular figures: copies whose character map sends the digits to Inter's tabular ones
/// (tools/fonts/freeze_tabular.py), for numbers in columns and on chart axes.
const INTER_REGULAR_TNUM: &[u8] = include_bytes!("../../../data/fonts/inter/Inter-Regular-tnum.ttf");
const INTER_MEDIUM_TNUM: &[u8] = include_bytes!("../../../data/fonts/inter/Inter-Medium-tnum.ttf");
const INTER_SEMIBOLD_TNUM: &[u8] = include_bytes!("../../../data/fonts/inter/Inter-SemiBold-tnum.ttf");

/// The app's fonts: Inter for text, each weight and each tabular copy a family of its own; Phosphor's icons; Segoe UI
/// and Segoe UI Emoji as fallbacks where the system has them. Monospace is Hack, egui's own (eframe's
/// `default_fonts`, which `FontDefinitions::default` puts first), so it's the same on every system.
fn font_definitions() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);

    fonts.font_data.insert("ui".into(), Arc::new(FontData::from_static(INTER_REGULAR)));
    if let Some(f) = fonts.families.get_mut(&FontFamily::Proportional) {
        // Inter first for text. Its private-use mappings were removed (tools/fonts), so icon code
        // points fall through to Phosphor.
        f.insert(0, "ui".into());
    }
    // Segoe UI as a fallback for glyphs Inter lacks, then emoji.
    if let Some(bytes) = find_font(&["segoeui.ttf"]) {
        fonts.font_data.insert("segoe".into(), Arc::new(FontData::from_owned(bytes)));
        if let Some(f) = fonts.families.get_mut(&FontFamily::Proportional) {
            f.push("segoe".into());
        }
    }
    if let Some(bytes) = find_font(&["seguiemj.ttf"]) {
        fonts.font_data.insert("emoji".into(), Arc::new(FontData::from_owned(bytes)));
        if let Some(f) = fonts.families.get_mut(&FontFamily::Proportional) {
            f.push("emoji".into());
        }
    }
    // Each weight falls back to the regular stack (icons, emoji, missing glyphs).
    let proportional = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let weights = [
        (MEDIUM, INTER_MEDIUM),
        (SEMIBOLD, INTER_SEMIBOLD),
        (BOLD, INTER_BOLD),
        (TABULAR, INTER_REGULAR_TNUM),
        (TABULAR_MEDIUM, INTER_MEDIUM_TNUM),
        (TABULAR_SEMIBOLD, INTER_SEMIBOLD_TNUM),
    ];
    for (family, bytes) in weights {
        fonts.font_data.insert(family.into(), Arc::new(FontData::from_static(bytes)));
        let mut stack = vec![family.to_string()];
        stack.extend(proportional.iter().cloned());
        fonts.families.insert(FontFamily::Name(family.into()), stack);
    }
    // The filled icons share the regular set's code points, so they get a family of their own instead of joining the
    // text's fallbacks (Inter first: it answers for letters, the icons fall through to Phosphor).
    egui_phosphor::add_font_bytes_as_family(&mut fonts, ICON_FILL, egui_phosphor::Variant::Fill.font_bytes());
    fonts
}

pub fn install(ctx: &egui::Context) {
    ctx.set_fonts(font_definitions());
    // A dark native title bar, so the window frame matches the app.
    ctx.send_viewport_cmd(egui::ViewportCommand::SetTheme(egui::SystemTheme::Dark));

    ctx.all_styles_mut(|style| {
        style.text_styles = [
            (TextStyle::Heading, display(size::TITLE3)),
            (TextStyle::Body, FontId::proportional(size::BODY)),
            (TextStyle::Button, FontId::proportional(size::CALLOUT)),
            (TextStyle::Small, FontId::proportional(size::FOOTNOTE)),
            (TextStyle::Monospace, FontId::monospace(13.0)),
        ]
        .into();
        let sp = &mut style.spacing;
        sp.item_spacing = egui::vec2(8.0, 8.0);
        sp.button_padding = egui::vec2(12.0, 5.0);
        sp.interact_size = egui::vec2(40.0, 28.0);
        sp.window_margin = Margin::same(16);
        sp.menu_margin = Margin::same(6);
        sp.indent = 18.0;
        sp.icon_width = 16.0;
        sp.icon_width_inner = 10.0;
        sp.icon_spacing = 8.0;
        sp.combo_height = 340.0;
        sp.slider_width = 160.0;
        sp.slider_rail_height = 4.0;
        sp.text_edit_width = 240.0;
        sp.scroll = egui::style::ScrollStyle::floating();
        sp.scroll.bar_width = 7.0;
        // A table or a list that scrolls inside a card keeps room beside its bar while the bar shows, so the bar never
        // covers its last column (a page keeps a fixed gutter instead: `widgets::page_scroll`).
        sp.scroll.floating_allocated_width = sp.scroll.bar_width + 4.0;

        let v = &mut style.visuals;
        *v = egui::Visuals::dark();
        v.dark_mode = true;
        v.panel_fill = pal::WINDOW;
        v.window_fill = Color32::from_rgb(40, 40, 43);
        v.extreme_bg_color = pal::FIELD;
        v.text_edit_bg_color = Some(pal::FIELD);
        v.faint_bg_color = Color32::from_white_alpha(5);
        v.code_bg_color = pal::FIELD;
        v.hyperlink_color = pal::BLUE;
        v.warn_fg_color = pal::WARN;
        v.error_fg_color = pal::BAD;
        v.window_corner_radius = CornerRadius::same(14);
        v.menu_corner_radius = CornerRadius::same(10);
        v.window_stroke = Stroke::new(1.0, Color32::from_white_alpha(18));
        v.window_shadow = Shadow { offset: [0, 14], blur: 44, spread: 0, color: Color32::from_black_alpha(140) };
        v.popup_shadow = Shadow { offset: [0, 10], blur: 30, spread: 0, color: Color32::from_black_alpha(130) };
        v.selection.bg_fill = Color32::from_rgb(110, 72, 16);
        v.selection.stroke = Stroke::new(1.5, pal::ACCENT);
        v.text_cursor.stroke = Stroke::new(2.0, pal::ACCENT);
        v.override_text_color = None;
        v.striped = false;
        v.slider_trailing_fill = true;
        v.handle_shape = egui::style::HandleShape::Circle;
        v.collapsing_header_frame = false;
        v.indent_has_left_vline = false;
        v.interact_cursor = None;

        let w = &mut v.widgets;
        let r = CornerRadius::same(8);
        // Static surfaces: separators and frames use this stroke, labels this text colour.
        w.noninteractive.bg_fill = pal::CARD;
        w.noninteractive.weak_bg_fill = pal::CARD;
        w.noninteractive.bg_stroke = Stroke::new(1.0, pal::SEPARATOR);
        w.noninteractive.fg_stroke = Stroke::new(1.0, pal::TEXT);
        w.noninteractive.corner_radius = r;
        // Buttons, combo boxes, slider rails, checkboxes.
        w.inactive.bg_fill = Color32::from_rgb(72, 72, 76);
        w.inactive.weak_bg_fill = pal::CARD_HI;
        w.inactive.bg_stroke = Stroke::NONE;
        w.inactive.fg_stroke = Stroke::new(1.0, pal::TEXT);
        w.inactive.corner_radius = r;
        w.inactive.expansion = 0.0;
        w.hovered.bg_fill = Color32::from_rgb(86, 86, 90);
        w.hovered.weak_bg_fill = Color32::from_rgb(68, 68, 71);
        w.hovered.bg_stroke = Stroke::NONE;
        w.hovered.fg_stroke = Stroke::new(1.0, Color32::WHITE);
        w.hovered.corner_radius = r;
        w.hovered.expansion = 0.0;
        w.active.bg_fill = Color32::from_rgb(96, 96, 100);
        w.active.weak_bg_fill = pal::CONTROL;
        w.active.bg_stroke = Stroke::NONE;
        w.active.fg_stroke = Stroke::new(1.0, Color32::WHITE);
        w.active.corner_radius = r;
        w.active.expansion = 0.0;
        w.open.bg_fill = pal::CARD_HI;
        w.open.weak_bg_fill = pal::CARD_HI;
        w.open.bg_stroke = Stroke::NONE;
        w.open.fg_stroke = Stroke::new(1.0, pal::TEXT);
        w.open.corner_radius = r;
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::epaint::text::{Fonts, TextOptions};

    /// Laid-out widths through egui's own shaping (HarfRust), so kerning and contextual alternates count too.
    fn widths(fonts: &mut Fonts, pixels_per_point: f32, font: &FontId, texts: &[&str]) -> Vec<f32> {
        let mut view = fonts.with_pixels_per_point(pixels_per_point);
        texts.iter().map(|t| view.layout_no_wrap(t.to_string(), font.clone(), Color32::WHITE).size().x).collect()
    }

    #[test]
    fn monospace_is_hack_on_every_system() {
        let fonts = font_definitions();
        assert_eq!(fonts.families[&FontFamily::Monospace].first().map(String::as_str), Some("Hack"));
    }

    #[test]
    fn tabular_figures_line_up() {
        let mut fonts = Fonts::new(TextOptions::default(), font_definitions());
        let groups: [&[&str]; 3] = [&["0000", "1111", "1471", "7474"], &["1,111.11", "7,747.17", "0,000.00"], &["11:11", "00:00"]];
        for pixels_per_point in [1.0, 1.25] {
            for weight in [Weight::Regular, Weight::Medium, Weight::SemiBold] {
                let font = FontId::new(14.0, family(weight, true));
                for group in groups {
                    let w = widths(&mut fonts, pixels_per_point, &font, group);
                    assert!(w.iter().all(|x| (x - w[0]).abs() < 0.01), "{weight:?} at {pixels_per_point}x: {group:?} are {w:?} wide");
                }
            }
        }
        // Inter's own digits differ in width, so the test can tell the two apart.
        let w = widths(&mut fonts, 1.0, &FontId::new(14.0, family(Weight::Regular, false)), &["1111", "0000"]);
        assert!((w[0] - w[1]).abs() > 1.0, "proportional 1111 and 0000: {w:?}");
    }

    #[test]
    fn every_role_has_its_fonts() {
        let mut fonts = Fonts::new(TextOptions::default(), font_definitions());
        let mut view = fonts.with_pixels_per_point(1.0);
        let roles = [role::FIGURE, role::PAGE_TITLE, role::PAGE_TITLE_COMPACT, role::HEADING, role::PANEL_TITLE, role::CARD_TITLE, role::BODY, role::SECONDARY, role::LABEL, role::MONO, role::AXIS];
        for r in roles {
            assert!(r.size >= size::CAPTION, "{r:?} is below 12 pt");
            for font in [r.font(), r.tabular().font(), r.semibold().font()] {
                // A family egui doesn't know panics here.
                assert!(view.layout_no_wrap("Ag 0".into(), font.clone(), r.color).size().x > 0.0, "{font:?}");
                // egui's has_glyph says no for every glyph of the font that also holds the replacement glyph, as Hack
                // does for monospace, so only Inter's families are asked.
                if font.family != FontFamily::Monospace {
                    assert!(view.has_glyphs(&font, "Ag 0"), "{font:?}");
                }
            }
        }
        // Mono is monospaced.
        let w = widths(&mut fonts, 1.0, &role::MONO.font(), &["Ag 0", "MMMM", "iiii"]);
        assert!(w.iter().all(|x| (x - w[0]).abs() < 0.01), "monospace: {w:?}");
    }
}
