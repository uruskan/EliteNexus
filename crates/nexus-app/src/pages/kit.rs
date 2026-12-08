//! The UI kit: every token, type role, component and state of docs/DESIGN.md with sample data, so a change to
//! `theme.rs` or `widgets.rs` is checked in a few screenshots (`tools\dev\shot.ps1 -Page Kit -Tab <tab>`). Hidden: not
//! in the sidebar, opened with `--page Kit`, needing no commander, and never the page the next start opens on.

use crate::theme::{corner, pal, role, space, Role, Weight};
use crate::widgets;
use egui::{Align, Color32, Layout, Rect, Sense, Stroke, Ui, Vec2};
use egui_phosphor::regular as icon;

/// The kit's sections, one screenful each at 1600×1000, so one screenshot shows a whole section.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Tab {
    #[default]
    Colour,
    Type,
    Space,
    Components,
    Choosing,
    Data,
    Tables,
    Messages,
    Charts,
    Patterns,
    Filters,
}

impl Tab {
    const ALL: [(Tab, &'static str); 11] = [
        (Tab::Colour, "Colour"),
        (Tab::Type, "Type"),
        (Tab::Space, "Space and shape"),
        (Tab::Components, "Buttons and fields"),
        (Tab::Choosing, "Choosing"),
        (Tab::Data, "Showing data"),
        (Tab::Tables, "Tables and lists"),
        (Tab::Messages, "Telling you things"),
        (Tab::Charts, "Charts"),
        (Tab::Patterns, "Patterns"),
        (Tab::Filters, "Filters and results"),
    ];

    /// `--tab` names: `colour` (or `foundations`, its name before it was split), `type`, `space`, `components`,
    /// `choosing`, `data`, `tables`, `messages`, `charts`, `patterns`, `filters`.
    fn from_name(name: &str) -> Option<Tab> {
        Some(match name.to_ascii_lowercase().as_str() {
            "colour" | "foundations" => Tab::Colour,
            "type" => Tab::Type,
            "space" => Tab::Space,
            "components" => Tab::Components,
            "choosing" => Tab::Choosing,
            "data" => Tab::Data,
            "tables" => Tab::Tables,
            "messages" => Tab::Messages,
            "charts" => Tab::Charts,
            "patterns" => Tab::Patterns,
            "filters" => Tab::Filters,
            _ => return None,
        })
    }
}

/// The kit's own state: the section shown and the sample controls' values.
pub struct KitUi {
    tab: Tab,
    period: u8,
    stats_tab: u8,
    /// The compact tabs' sample, one from its More menu to begin with.
    compact_tab: u8,
    /// The header bar's tabs' sample.
    bar_tab: usize,
    steps: u32,
    overlay: bool,
    upload: bool,
    carriers: bool,
    mapped: bool,
    planner: u8,
    to: String,
    typo: String,
    search: String,
    commodity: String,
    pad: u8,
    age: u8,
    radius: u32,
    jump: u32,
    from: String,
    range: f64,
    efficiency: u32,
    pad_pick: usize,
    theme: usize,
}

/// The landing pads the form fields' select offers.
const PADS: [&str; 3] = ["Small", "Medium", "Large"];

impl KitUi {
    pub fn new(tab: Option<&str>) -> KitUi {
        KitUi {
            tab: tab.and_then(Tab::from_name).unwrap_or_default(),
            period: 30,
            stats_tab: 1,
            compact_tab: 5,
            bar_tab: 1,
            steps: 3,
            overlay: true,
            upload: false,
            carriers: true,
            mapped: false,
            planner: 0,
            to: "Witch Head Sector GW-W c1-4".into(),
            typo: "Witch Head Sectr".into(),
            search: "plat".into(),
            commodity: "Gold".into(),
            pad: 2,
            age: 0,
            radius: 100,
            jump: 42,
            from: "Orrere".into(),
            range: 19.6,
            efficiency: 60,
            pad_pick: 2,
            theme: 1,
        }
    }
}

/// The kit's tabs and the one open, for the header bar (`widgets::page_tabs`).
pub fn bar_tabs(st: &KitUi) -> widgets::BarTabs {
    widgets::bar_tabs(&Tab::ALL, st.tab)
}

pub fn show(ui: &mut Ui, st: &mut KitUi) {
    if let Some(t) = widgets::page_tabs(ui, st.tab, &Tab::ALL) {
        st.tab = t;
    }
    match st.tab {
        Tab::Colour => colour(ui),
        Tab::Type => type_roles(ui),
        Tab::Space => space_and_shape(ui),
        Tab::Components => components(ui, st),
        Tab::Choosing => choosing(ui, st),
        Tab::Data => data(ui),
        Tab::Tables => tables(ui),
        Tab::Messages => messages(ui),
        Tab::Charts => charts(ui),
        Tab::Patterns => patterns(ui),
        Tab::Filters => filters(ui, st),
    }
    ui.add_space(space::S32);
}

/// A section's heading and what it's for.
fn heading(ui: &mut Ui, title: &str, note: &str) {
    ui.add_space(space::S8);
    ui.label(role::HEADING.text(title));
    if !note.is_empty() {
        ui.add(egui::Label::new(role::SECONDARY.paragraph(note)).wrap());
    }
    ui.add_space(space::S8);
}

/// A label over what follows, as the canvas's rows have it.
fn label(ui: &mut Ui, text: &str) {
    ui.label(role::LABEL.text(text));
}

fn hex(c: Color32) -> String {
    format!("#{:02X}{:02X}{:02X}", c.r(), c.g(), c.b())
}

// ---------------------------------------------------------------------------------------------
// Foundations: colour; type, space and shape.

fn colour(ui: &mut Ui) {
    heading(ui, "Colour", "theme::pal. A colour always means something; surfaces are neutral charcoal and only floating things get a shadow.");
    widgets::cards(ui, 2, 460.0, |c| {
        c.add(|ui| {
            widgets::card(ui, "Surfaces", |ui| {
                swatches(
                    ui,
                    &[
                        ("WINDOW", pal::WINDOW, "Behind everything"),
                        ("SIDEBAR", pal::SIDEBAR, "The floating sidebar"),
                        ("CARD", pal::CARD, "Cards, grouped lists"),
                        ("CARD_HI", pal::CARD_HI, "Chips, tiles, hairlines in a card"),
                        ("CONTROL", pal::CONTROL, "The selected segment"),
                        ("FIELD", pal::FIELD, "Fields, tracks, wells"),
                        ("SEPARATOR", pal::SEPARATOR, "Hairlines on the window"),
                    ],
                );
            });
        });
        c.add(|ui| {
            widgets::card(ui, "Text and accent", |ui| {
                swatches(
                    ui,
                    &[
                        ("TEXT", pal::TEXT, "Values, names: read first"),
                        ("DIM", pal::DIM, "Labels, units, card titles"),
                        ("FAINT", pal::FAINT, "Not for text: hairlines, disabled"),
                        ("QUIET_MARK", pal::QUIET_MARK, "Not for text: quiet lines and marks"),
                        ("ACCENT", pal::ACCENT, "The primary action, selection, you"),
                        ("ACCENT_SOFT", pal::ACCENT_SOFT, "Hover on an accent fill"),
                        ("ACCENT_BG", pal::ACCENT_BG, "Tinted chips and badges"),
                        ("ON_ACCENT", pal::ON_ACCENT, "Text on an accent fill"),
                    ],
                );
            });
        });
        c.add(|ui| {
            widgets::card(ui, "Meaning", |ui| {
                swatches(
                    ui,
                    &[
                        ("GOOD", pal::GOOD, "Fine, done, open, fresh"),
                        ("WARN", pal::WARN, "Check this: stale, low"),
                        ("BAD", pal::BAD, "Danger, loss, wanted"),
                        ("BAD_TEXT", pal::BAD_TEXT, "BAD as text"),
                        ("BLUE", pal::BLUE, "Information"),
                        ("BLUE_TEXT", pal::BLUE_TEXT, "BLUE as text"),
                        ("CYAN", pal::CYAN, "Neutron stars, fuel"),
                        ("INDIGO", pal::INDIGO, "Fleet carriers"),
                        ("GOLD", pal::GOLD, "Squadron carriers"),
                    ],
                );
            });
        });
        c.add(|ui| {
            widgets::card(ui, "Data colours (charts only)", |ui| {
                label(ui, "Series, in this order (pal::data::SERIES)");
                ui.horizontal_wrapped(|ui| {
                    for (i, c) in pal::data::SERIES.iter().enumerate() {
                        chip_swatch(ui, *c, &format!("{} {}", i + 1, hex(*c)));
                    }
                });
                ui.add_space(space::S12);
                label(ui, "Amount, none to most (pal::data::HEAT)");
                heat_strip(ui);
                ui.add_space(space::S12);
                label(ui, "In and out either side of the baseline (IN, OUT, BASELINE)");
                in_out(ui);
            });
        });
    });
}

fn type_roles(ui: &mut Ui) {
    heading(ui, "Type", "theme::role: Inter in its static weights; Hack for identifiers and times. Nothing is smaller than 12 pt; letter spacing only from 20 pt up.");
    widgets::split(ui, 0.62, 380.0, roles, tabular_figures);
}

fn roles(ui: &mut Ui) {
    widgets::card(ui, "Roles", |ui| {
        let roles: [(&str, Role, &str); 11] = [
            ("FIGURE", role::FIGURE, "27.63 B Cr"),
            ("PAGE_TITLE", role::PAGE_TITLE, "Dashboard"),
            ("PAGE_TITLE_COMPACT", role::PAGE_TITLE_COMPACT, "Dashboard"),
            ("HEADING", role::HEADING, "Kestrel Mk II"),
            ("PANEL_TITLE", role::PANEL_TITLE, "Money in and out"),
            ("CARD_TITLE", role::CARD_TITLE, "Commander"),
            ("BODY", role::BODY, "Prices from EDDN, at most 18 hours old"),
            ("SECONDARY", role::SECONDARY, "Docked at TCG BARBAROS in Orrere"),
            ("LABEL", role::LABEL, "Prices no older than"),
            ("MONO", role::MONO, "KFK-L3V · HNJ-12M · 14:31 · 2026-11-15"),
            ("AXIS", role::AXIS, "0   250   500   750   1,000"),
        ];
        egui::Grid::new("kit-roles").num_columns(3).spacing([space::S24, space::S12]).max_col_width(ui.available_width()).show(ui, |ui| {
            for (name, r, sample) in roles {
                ui.label(role::MONO.with_color(pal::DIM).text(format!("role::{name}")));
                ui.label(role::SECONDARY.text(spec(r)));
                ui.label(r.text(sample));
                ui.end_row();
            }
        });
        ui.add_space(space::S16);
        label(ui, "A value and its unit: the number reads first, the unit smaller and DIM (Role::format in a LayoutJob)");
        let mut job = egui::text::LayoutJob::default();
        job.append("27.63 B", 0.0, role::FIGURE.format());
        job.append("Cr", space::S8, role::HEADING.with_color(pal::DIM).format());
        ui.label(job);
    });
}

fn tabular_figures(ui: &mut Ui) {
    widgets::card(ui, "Tabular figures", |ui| {
        ui.add(egui::Label::new(role::SECONDARY.paragraph("Columns of numbers line up with tabular digits (role.tabular()); a big figure on its own keeps Inter's own.")).wrap());
        ui.add_space(space::S8);
        // Tops lined up (a `horizontal` row would centre each column on the row as it grows).
        ui.with_layout(Layout::left_to_right(Align::Min), |ui| {
            for (name, r) in [("Proportional", role::BODY), ("Tabular", role::BODY.tabular())] {
                ui.allocate_ui_with_layout(Vec2::new(120.0, 0.0), Layout::top_down(Align::Max), |ui| {
                    ui.spacing_mut().item_spacing.y = space::S4;
                    label(ui, name);
                    for n in ["1,111.11", "7,747.17", "10,480.00", "-0.42"] {
                        ui.label(r.text(n));
                    }
                });
                ui.add_space(space::S16);
            }
        });
    });
}

fn space_and_shape(ui: &mut Ui) {
    heading(ui, "Space and shape", "Spacing on a 4-pt base, and corners that nest: the smaller a thing, the smaller its corner.");
    widgets::cards(ui, 2, 300.0, |c| {
        c.add(|ui| {
            widgets::card(ui, "Space", |ui| {
                ui.add(egui::Label::new(role::SECONDARY.paragraph("theme::space, on a 4-pt base. Cards pad CARD_PAD and sit CARD_GAP apart.")).wrap());
                ui.add_space(space::S8);
                let steps = [
                    ("S4", space::S4),
                    ("S8", space::S8),
                    ("S12", space::S12),
                    ("S16", space::S16),
                    ("S20", space::S20),
                    ("S24", space::S24),
                    ("S32", space::S32),
                    ("S48", space::S48),
                    ("CARD_PAD", space::CARD_PAD),
                    ("CARD_GAP", space::CARD_GAP),
                ];
                for (name, v) in steps {
                    ui.horizontal(|ui| {
                        ui.allocate_ui_with_layout(Vec2::new(76.0, 16.0), Layout::left_to_right(Align::Center), |ui| {
                            ui.label(role::MONO.with_color(pal::DIM).text(name));
                        });
                        let (r, _) = ui.allocate_exact_size(Vec2::new(v, 12.0), Sense::hover());
                        ui.painter().rect_filled(r, corner::CHIP, pal::CONTROL);
                    });
                }
            });
        });
        c.add(|ui| {
            widgets::card(ui, "Corners", |ui| {
                ui.add(egui::Label::new(role::SECONDARY.paragraph("theme::corner: smaller things get smaller corners, so nested shapes stay concentric.")).wrap());
                ui.add_space(space::S8);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(space::S16, space::S12);
                    for (name, c) in [("CHIP", corner::CHIP), ("CONTROL", corner::CONTROL), ("CALLOUT", corner::CALLOUT), ("CARD", corner::CARD), ("SIDEBAR", corner::SIDEBAR), ("ROUND", corner::ROUND)] {
                        // Each as tall as it is (the shape, then its name), so the row lines them up.
                        ui.allocate_ui_with_layout(Vec2::new(72.0, 40.0 + space::S4 + role::MONO.line), Layout::top_down(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.y = space::S4;
                            let (r, _) = ui.allocate_exact_size(Vec2::new(64.0, 40.0), Sense::hover());
                            ui.painter().rect_filled(r, c, pal::CARD_HI);
                            ui.label(role::MONO.with_color(pal::DIM).text(name));
                        });
                    }
                });
            });
        });
    });
}

/// A role's size, line height, weight, letter spacing and colour, as DESIGN.md › Type lists them.
fn spec(r: Role) -> String {
    let weight = match r.weight {
        Weight::Regular => "Regular",
        Weight::Medium => "Medium",
        Weight::SemiBold => "SemiBold",
        Weight::Mono => "Hack",
    };
    let color = if r.color == pal::TEXT { "TEXT" } else if r.color == pal::DIM { "DIM" } else { "other" };
    let mut s = format!("{} / {} · {weight} · {color}", r.size, r.line);
    if r.tracking != 0.0 {
        s += &format!(" · {} em", r.tracking);
    }
    if r.tabular_figures {
        s += " · tabular";
    }
    s
}

/// Colour swatches with their token names, values and uses, two to a row.
fn swatches(ui: &mut Ui, items: &[(&str, Color32, &str)]) {
    let col = ((ui.available_width() - space::S16) / 2.0).max(150.0);
    egui::Grid::new(ui.next_auto_id()).num_columns(2).spacing([space::S16, space::S12]).min_col_width(col).max_col_width(col).show(ui, |ui| {
        for (i, (name, c, use_)) in items.iter().enumerate() {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = space::S12;
                let (r, _) = ui.allocate_exact_size(Vec2::new(40.0, 40.0), Sense::hover());
                ui.painter().rect_filled(r, corner::CONTROL, *c);
                ui.painter().rect_stroke(r, corner::CONTROL, Stroke::new(1.0, pal::CARD_HI), egui::StrokeKind::Inside);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.horizontal(|ui| {
                        ui.label(role::BODY.semibold().text(*name));
                        ui.label(role::MONO.with_color(pal::DIM).text(hex(*c)));
                    });
                    ui.add(egui::Label::new(role::SECONDARY.text(*use_)).truncate());
                });
            });
            if i % 2 == 1 {
                ui.end_row();
            }
        }
    });
}

/// A small swatch with a caption beside it, as one item, so a wrapping row moves it whole.
fn chip_swatch(ui: &mut Ui, c: Color32, caption: &str) {
    let text = ui.painter().layout_no_wrap(caption.to_owned(), role::MONO.font(), pal::DIM);
    let (r, _) = ui.allocate_exact_size(Vec2::new(24.0 + space::S8 + text.size().x, 24.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(Rect::from_min_size(r.min, Vec2::splat(24.0)), corner::CHIP, c);
    p.galley(egui::pos2(r.left() + 24.0 + space::S8, r.center().y - text.size().y / 2.0), text, pal::DIM);
}

fn heat_strip(ui: &mut Ui) {
    let w = (ui.available_width() / pal::data::HEAT.len() as f32).min(64.0);
    let (r, _) = ui.allocate_exact_size(Vec2::new(w * pal::data::HEAT.len() as f32, 24.0), Sense::hover());
    for (i, c) in pal::data::HEAT.iter().enumerate() {
        let cell = Rect::from_min_size(r.min + Vec2::new(i as f32 * w, 0.0), Vec2::new(w - 2.0, 24.0));
        ui.painter().rect_filled(cell, corner::CHIP, *c);
    }
}

/// In and out as bars either side of the baseline, as charts.rs will draw them.
fn in_out(ui: &mut Ui) {
    let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width().min(320.0), 64.0), Sense::hover());
    let p = ui.painter();
    let mid = r.center().y;
    let ins = [0.5, 0.8, 0.3, 0.9, 0.6, 0.4, 0.7, 1.0];
    let outs = [0.3, 0.2, 0.6, 0.4, 0.2, 0.7, 0.3, 0.5];
    let step = r.width() / ins.len() as f32;
    for (i, (a, b)) in ins.iter().zip(outs).enumerate() {
        let x = r.left() + i as f32 * step + step * 0.2;
        let w = (step * 0.6).min(24.0);
        p.rect_filled(Rect::from_min_max(egui::pos2(x, mid - a * 28.0), egui::pos2(x + w, mid - 1.0)), egui::CornerRadius { nw: 4, ne: 4, sw: 0, se: 0 }, pal::data::IN);
        p.rect_filled(Rect::from_min_max(egui::pos2(x, mid + 1.0), egui::pos2(x + w, mid + b * 28.0)), egui::CornerRadius { nw: 0, ne: 0, sw: 4, se: 4 }, pal::data::OUT);
    }
    p.hline(r.x_range(), mid, Stroke::new(1.0, pal::data::BASELINE));
}

// ---------------------------------------------------------------------------------------------
// Components: buttons and fields; choosing.

fn components(ui: &mut Ui, st: &mut KitUi) {
    heading(ui, "Buttons", "One orange action per view. Everything else is secondary or ghost; a destructive action says so in red.");
    widgets::card(ui, "", |ui| {
        label(ui, "Kinds");
        ui.add_space(space::S4);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = space::S12;
            widgets::primary_button(ui, "Plot route");
            widgets::button(ui, &format!("{} Copy build", icon::COPY));
            widgets::ghost_button(ui, "Cancel");
            widgets::destructive_button(ui, "Delete the route");
            widgets::icon_button(ui, icon::COPY, "Copy Orrere");
        });
        ui.add_space(space::S16);
        label(ui, "States");
        ui.add_space(space::S4);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = space::S24;
            use widgets::Look;
            for (look, name) in [(Look::Rest, "At rest"), (Look::Hovered, "Hovered"), (Look::Pressed, "Pressed"), (Look::Focused, "Keyboard focus"), (Look::Disabled, "Disabled")] {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = space::S8;
                    for kind in [widgets::Action::Primary, widgets::Action::Secondary, widgets::Action::Ghost, widgets::Action::Destructive] {
                        widgets::action(ui, "Plot route", kind, Some(look));
                    }
                    ui.label(role::LABEL.text(name));
                });
            }
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = space::S8;
                widgets::busy_button(ui, "Plotting");
                ui.label(role::LABEL.text("Busy"));
            });
        });
    });

    heading(ui, "Fields", "Labels sit above, help and errors below. A search is one box with its results grouped under it, never a picker in front of it.");
    widgets::cards(ui, 2, 420.0, |c| {
        c.add(|ui| {
            widgets::card(ui, "", |ui| {
                field(ui, "To", &mut st.to, "A system name. Suggestions come from systems you and EDDN have seen.", None);
                ui.add_space(space::S12);
                field(ui, "To", &mut st.typo, "", Some("No system by that name. Check the spelling or pick one from the list."));
            });
        });
        c.add(|ui| {
            widgets::card(ui, "", |ui| {
                label(ui, "Find commodity");
                ui.add_space(space::S4);
                widgets::search_field(ui, &mut st.search, "Commodity", ui.available_width().min(360.0));
                ui.add_space(space::S16);
                label(ui, "A form's row (Navigation's planners): fields 36 high, numbers you can type, drag or step");
                ui.add_space(space::S8);
                form_row(ui, st);
            });
        });
    });
}

/// A form's row as Navigation's planners draw it: each field under its label, the action at the end as tall as they are.
/// Two rows here, to fit half the kit's width (a wrapping layout would squeeze a field instead of moving it down).
fn form_row(ui: &mut Ui, st: &mut KitUi) {
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = space::S12;
        widgets::labelled(ui, "From", |ui| widgets::text_field(ui, &mut st.from, "Where you start", 200.0));
        widgets::labelled(ui, "To", |ui| widgets::text_field(ui, &mut st.to, "Destination system", 200.0));
    });
    ui.add_space(space::S12);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = space::S12;
        widgets::labelled(ui, "Jump range", |ui| widgets::number_field(ui, &mut st.range, 10.0..=100.0, widgets::Steps::By(1.0), 1, " ly"));
        widgets::labelled(ui, "Efficiency", |ui| widgets::whole_field(ui, &mut st.efficiency, 1..=100, widgets::Steps::By(5.0), " %"));
        widgets::labelled(ui, "Landing pad", |ui| {
            widgets::select(ui, "kit-pad", PADS[st.pad_pick], 120.0, |ui| {
                for (i, p) in PADS.iter().enumerate() {
                    ui.selectable_value(&mut st.pad_pick, i, *p);
                }
            })
        });
        // An empty label's room above it, so the button stands level with the fields.
        widgets::labelled(ui, " ", |ui| {
            if widgets::action_tall(ui, "Plot route", widgets::Action::Primary).clicked() {
                clicked(ui, "Plot route");
            }
        });
    });
}

fn choosing(ui: &mut Ui, st: &mut KitUi) {
    heading(ui, "Choosing", "Segments for a few exclusive options, tabs for sections of a page, switches for settings that act at once, checkboxes and chips for options inside a form.");
    widgets::cards(ui, 2, 420.0, |c| {
        c.add(|ui| {
            widgets::card(ui, "", |ui| {
                label(ui, "Segmented control");
                widgets::segmented(ui, &mut st.period, &[(7, "7 days"), (30, "30 days"), (90, "90 days"), (0, "All time")]);
                ui.add_space(space::S16);
                label(ui, "Tabs: a page's own tabs under the Roomy header, and tabs lower in a page; they wrap when they don't fit");
                if let Some(t) = widgets::tabs(ui, st.stats_tab, &[(0, "Career"), (1, "Activity"), (2, "Ships"), (3, "All statistics")]) {
                    st.stats_tab = t;
                }
                ui.add_space(space::S16);
                label(ui, "Tabs, compact (a small window): one row, the rest under More; the selected one always shows");
                let compact = [(0, "Career"), (1, "Activity"), (2, "Ships"), (3, "All statistics"), (4, "Combat"), (5, "Trade"), (6, "Exploration")];
                ui.scope(|ui| {
                    ui.set_max_width(ui.available_width().min(380.0));
                    if let Some(t) = widgets::tabs_compact(ui, st.compact_tab, &compact) {
                        st.compact_tab = t;
                    }
                });
                ui.add_space(space::S16);
                label(ui, "A page's own tabs in its header bar (Compact, the default): pills on the sidebar's material, the current one marked as the sidebar marks its page");
                let tabs = widgets::BarTabs { labels: vec!["Blueprint planner", "Materials", "Engineers", "Suits & weapons", "Synthesis"], selected: st.bar_tab };
                let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), widgets::BAR_TAB_H + 2.0 * space::S8), Sense::hover());
                ui.painter().rect_filled(rect, corner::SIDEBAR, pal::SIDEBAR);
                let inner = rect.shrink2(Vec2::new(space::S8, space::S8));
                // Too narrow for all five: one row with the rest under More, as a compact bar has it.
                let compact = widgets::bar_tabs_width(ui, &tabs.labels) > inner.width();
                if let Some(i) = widgets::bar_tab_row(ui, ui.id().with("kit-bar-tabs"), inner, &tabs, compact) {
                    st.bar_tab = i;
                }
                ui.add_space(space::S16);
                label(ui, "Stepper: the one number field, here stepping a count by 1 (number_field, whole_field)");
                widgets::stepper(ui, &mut st.steps, 1..=5);
            });
        });
        c.add(|ui| {
            widgets::card(ui, "", |ui| {
                widgets::group(ui, |g| {
                    g.switch(&mut st.overlay, "Overlay", "A small island at the top of the game's screen that says what's going on.");
                    g.switch(&mut st.upload, "Upload to EDDN", "Sends market, outfitting and exploration events as they happen. Never your history. Off until you switch it on.");
                });
                ui.add_space(space::S12);
                ui.horizontal_wrapped(|ui| {
                    ui.checkbox(&mut st.mapped, "Include mapped, never sampled");
                    widgets::chip_toggle(ui, &mut st.carriers, "Fleet carriers");
                });
                ui.add_space(space::S12);
                let options = [
                    widgets::Choice { value: 0, icon: icon::LIGHTNING, title: "Neutron", detail: "Fewest jumps on long trips" },
                    widgets::Choice { value: 1, icon: icon::PATH, title: "Exact plotter", detail: "Every jump, fuel and scooping" },
                ];
                if let Some(v) = widgets::choices(ui, st.planner, &options, 180.0) {
                    st.planner = v;
                }
                ui.add_space(space::S12);
                label(ui, "Colour choices");
                let names = ["Standard", "Ocean", "Teal", "Rose"];
                let tiles: Vec<widgets::ColourChoice> = names.iter().zip(pal::data::SERIES).enumerate().map(|(i, (n, c))| widgets::ColourChoice { colour: c, title: n, tip: "A theme: its colour and its name", picked: i == st.theme }).collect();
                for (i, r) in widgets::colour_choices(ui, &tiles, 140.0).into_iter().enumerate() {
                    if r.clicked() {
                        st.theme = i;
                    }
                }
                ui.add_space(space::S12);
                label(ui, "Monospaced well");
                widgets::mono_well(ui, |ui| {
                    ui.label("<MatrixRed> 1, 0, 0 </MatrixRed>");
                });
            });
        });
        c.add(|ui| {
            widgets::settings_card(ui, "A settings card", |ui| widgets::title_state(ui, pal::GOOD, "Live"), |g| {
                g.switch(&mut st.upload, "Upload to EDDN", "Rows straight on the card: title, one line saying what it does, the control at the right.");
                g.stacked("API key", "A control too wide for the row's right goes under its title, across the card: here a masked field.", |ui| {
                    widgets::text_edit_field(ui, egui::TextEdit::singleline(&mut st.typo).password(true), "Paste the key", ui.available_width());
                });
            });
        });
        c.add(|ui| {
            widgets::card(ui, "Choices that say what they do", |ui| {
                label(ui, "Choice tiles: a few side by side, each with what it gains or costs and its price");
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let tile = Vec2::new(((ui.available_width() - 4.0 * 6.0) / 5.0).floor(), 66.0);
                    for (rating, gain, ink, price, on) in [("E", "\u{2212}28.8 ly", pal::BAD_TEXT, "624 k Cr", false), ("D", "\u{2212}3.0 ly", pal::BAD_TEXT, "2.0 M Cr", false), ("C", "\u{2212}6.6 ly", pal::BAD_TEXT, "2.0 M Cr", false), ("B", "\u{2212}6.6 ly", pal::BAD_TEXT, "2.0 M Cr", false), ("A", "fitted", pal::DIM, "6.1 M Cr", true)] {
                        if widgets::choice_tile(ui, tile, on, rating, (gain, ink), price).clicked() {
                            clicked(ui, rating);
                        }
                    }
                });
                ui.add_space(space::S12);
                label(ui, "Choice rows: one of a list, its gain at the right, a tick when picked");
                ui.spacing_mut().item_spacing.y = space::S4;
                for (name, gain, on) in [("Faster FSD Boot Sequence", "+9.1 ly", false), ("Increased FSD Range", "+26.9 ly", true), ("Shielded FSD", "+8.3 ly", false)] {
                    if widgets::choice_row(ui, on, name, (gain, pal::GOOD)).clicked() {
                        clicked(ui, name);
                    }
                }
            });
        });
    });
    widgets::page_gap(ui);
    label(ui, "Figures strip (instruments): figures that stay in view while what they measure is changed; a change in its colour, a figure a pointed-at choice would change in ACCENT_SOFT, the one whose detail is open on CARD_HI");
    ui.add_space(space::S4);
    let figure = |label: &str, value: f64, decimals: usize, unit: &str, change: Option<(&str, bool)>, more: &str| widgets::Instrument {
        label: label.into(),
        value,
        decimals,
        unit: unit.into(),
        change: change.map(|(t, good)| (t.to_string(), good)),
        change_note: "against your ship".into(),
        same: "no change".into(),
        more: more.into(),
        ..widgets::Instrument::default()
    };
    let mut items = vec![
        figure("Jump range", 73.2, 1, "ly", Some(("+31.1", true)), "full tank 67.2 · laden 67.2"),
        figure("Speed", 296.0, 0, "m/s", Some(("\u{2212}1", false)), "boost 370 m/s"),
        figure("Shields", 308.0, 0, "MJ", None, "kin 40 % · therm \u{2212}20 %"),
        figure("Armour", 1454.0, 0, "", None, "hull 230 · hardness 55"),
        figure("Power, deployed", 12.5, 1, "/ 15.3 MW", Some(("+0.2", false)), "82 % · retracted 11.7"),
        figure("Cost", 26.0, 1, "M Cr", Some(("+4.1", false)), "mass 293.3 t · rebuy 1.3 M"),
    ];
    items[0].selected = true;
    items[1].preview = true;
    items[1].change_note = "if you pick it".into();
    items[4].meter = Some((0.82, widgets::neutral()));
    if let Some(i) = widgets::instruments(ui, "kit", &items) {
        clicked(ui, &items[i].label);
    }
}

/// A text field with its label above and its help, or its error, below.
fn field(ui: &mut Ui, caption: &str, text: &mut String, help: &str, error: Option<&str>) {
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = space::S4 + 2.0;
        label(ui, caption);
        let stroke = if error.is_some() { pal::BAD } else { pal::CARD_HI };
        egui::Frame::new().fill(pal::FIELD).stroke(Stroke::new(1.0, stroke)).corner_radius(corner::CONTROL).inner_margin(egui::Margin::symmetric(12, 8)).show(ui, |ui| {
            ui.add(egui::TextEdit::singleline(text).frame(egui::Frame::NONE).desired_width(f32::INFINITY));
        });
        match error {
            Some(e) => {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = space::S4 + 2.0;
                    ui.label(role::LABEL.with_color(pal::BAD_TEXT).text(icon::WARNING_CIRCLE));
                    ui.add(egui::Label::new(role::LABEL.with_color(pal::BAD_TEXT).text(e)).wrap());
                });
            }
            None if !help.is_empty() => {
                ui.add(egui::Label::new(role::SECONDARY.paragraph(help)).wrap());
            }
            None => {}
        }
    });
}

// ---------------------------------------------------------------------------------------------
// Showing data: figures, meters, badges, rows, tables.

/// Sample trends for the stat tiles, a month of days, oldest first.
const EARNED: [f64; 14] = [40.0, 55.0, 38.0, 70.0, 64.0, 90.0, 52.0, 48.0, 110.0, 95.0, 120.0, 88.0, 140.0, 128.0];
const PLAYED: [f64; 14] = [2.0, 3.5, 0.0, 1.0, 4.0, 2.5, 3.0, 0.5, 5.0, 2.0, 1.5, 3.0, 4.5, 2.0];
const SPENT: [f64; 14] = [10.0, 12.0, 9.0, 30.0, 14.0, 12.0, 40.0, 18.0, 20.0, 22.0, 48.0, 30.0, 35.0, 52.0];
const BALANCE: [f64; 14] = [25.5, 25.6, 25.6, 25.9, 26.0, 26.1, 26.1, 26.4, 26.6, 26.9, 27.0, 27.2, 27.4, 27.63];

fn data(ui: &mut Ui) {
    heading(ui, "Showing data", "Meters stay neutral until they need you. Names you might paste into the game carry a visible copy button.");
    // Four across, or two and two: never three and one left over. The trends sit level at the row's bottom, whatever
    // lines a tile has above them; Time in the game has a change and a detail line.
    widgets::cards(ui, 4, 300.0, |c| {
        c.add(|ui| widgets::StatTile::new("Earned", "1.24 B Cr").note("Sold, cashed in or handed in").trend(&EARNED).trend_at_bottom().show(ui));
        c.add(|ui| widgets::StatTile::new("Time in the game", "38h 20m").change("+132% on the 30 days before", true).detail("21 sessions over 26 days").trend(&PLAYED).trend_at_bottom().show(ui));
        c.add(|ui| widgets::StatTile::new("Spent", "386 M Cr").change("+18% on the 30 days before", false).trend(&SPENT).trend_at_bottom().show(ui));
        c.add(|ui| widgets::StatTile::new("Balance", "27.63 B Cr").change("+2.1 B Cr in the last 30 days", true).trend(&BALANCE).trend_at_bottom().show(ui));
    });
    widgets::page_gap(ui);
    widgets::cards(ui, 3, 340.0, |c| {
        c.add(|ui| {
            widgets::card(ui, "Meters", |ui| {
                for (name, value, frac, color, note) in [
                    ("Fuel", "15.6 / 16 t", 0.975, widgets::neutral(), "Neutral while all is well."),
                    ("Fuel", "3.1 / 16 t", 0.194, pal::WARN, "Low: scoop at the next K, G, B, F, O, A or M star."),
                    ("Hull", "18%", 0.18, pal::BAD, "Danger: repair before you jump."),
                ] {
                    let ink = match color {
                        c if c == pal::BAD => pal::BAD_TEXT,
                        c if c == pal::WARN => pal::WARN,
                        _ => pal::TEXT,
                    };
                    ui.horizontal(|ui| {
                        ui.label(role::SECONDARY.text(name));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(role::SECONDARY.semibold().tabular().with_color(ink).text(value));
                        });
                    });
                    widgets::bar(ui, frac, color, 6.0, None);
                    ui.label(role::LABEL.text(note));
                    ui.add_space(space::S8);
                }
                label(ui, "With its amount beside it");
                widgets::bar(ui, 0.62, widgets::neutral(), 12.0, Some("430 / 692 t"));
            });
        });
        c.add(|ui| {
            widgets::card(ui, "Figures and badges", |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = space::S24;
                    widgets::stat(ui, "Max jump", "19.6 ly", pal::TEXT);
                    widgets::stat(ui, "Value", "35.5 M Cr", pal::TEXT);
                    widgets::stat(ui, "Rebuy", "1.8 M Cr", pal::TEXT);
                });
                ui.add_space(space::S16);
                label(ui, "Badges");
                ui.horizontal_wrapped(|ui| {
                    widgets::badge(ui, "Open", pal::GOOD);
                    widgets::badge(ui, "Squadron", pal::GOLD);
                    widgets::badge(ui, "Wanted", pal::BAD);
                    widgets::badge(ui, "Docking unknown", pal::TEXT);
                    widgets::badge(ui, "First logged ×5", pal::ACCENT);
                    widgets::badge_dot(ui, "Live", pal::GOOD);
                    widgets::badge_dot(ui, "Offline", pal::GRAY);
                    widgets::badge_mono(ui, "KFK-L3V");
                });
            });
        });
        c.add(|ui| {
            widgets::card(ui, "Names, freshness, rows", |ui| {
                widgets::system_name(ui, "Col 285 Sector KS-T d3-41", role::PANEL_TITLE);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = space::S4;
                    ui.label(role::BODY.text("Orrere"));
                    widgets::copy_icon(ui, "Orrere");
                    ui.label(role::LABEL.text("on a board of names"));
                });
                ui.horizontal(|ui| {
                    widgets::copy_still(ui, "Orrere", false, false);
                    widgets::copy_still(ui, "Orrere", false, true);
                    widgets::copy_still(ui, "Orrere", true, false);
                    widgets::copy_still(ui, "Orrere", true, true);
                    ui.label(role::LABEL.text("at rest and copied"));
                });
                ui.add_space(space::S8);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = space::S16;
                    widgets::freshness(ui, 41 * 60);
                    widgets::freshness(ui, 3 * 3600);
                    widgets::freshness(ui, 18 * 3600);
                });
                ui.add_space(space::S8);
                widgets::kv_list(
                    ui,
                    [
                        ("Species analysed", egui::RichText::new("42")),
                        ("Sold to Vista Genomics", egui::RichText::new("1,284,330,500 Cr")),
                        ("Exobiologist rank", egui::RichText::new("Genome Mapper")),
                    ],
                );
                ui.add_space(space::S12);
                label(ui, "In a grid (widgets::kv): no hairlines, values left");
                egui::Grid::new("kit-kv").num_columns(2).spacing([space::S16, space::S8]).max_col_width(ui.available_width()).show(ui, |ui| {
                    widgets::kv(ui, "Species analysed", "42");
                    widgets::kv(ui, "Exobiologist rank", "Genome Mapper");
                });
            });
        });
    });
}

// ---------------------------------------------------------------------------------------------
// Tables and lists.

fn tables(ui: &mut Ui) {
    heading(ui, "Tables and lists", "Hairlines between rows instead of stripes; headings 12 pt DIM with the sort arrow; numbers right-aligned with tabular figures; a name over its system in a two-line cell.");
    widgets::panel(ui, "Table", "Rows at rest, hovered and selected; the amount sorted, biggest first", |_| {}, table);
    widgets::page_gap(ui);
    widgets::cards(ui, 3, 340.0, |c| {
        c.add(|ui| {
            widgets::card(ui, "A long list in a card", |ui| {
                label(ui, "24 systems: 200 pt at most, it scrolls inside");
                widgets::capped_list(ui, "kit-long", 200.0, |ui| list_rows(ui, &SYSTEMS));
            });
        });
        c.add(|ui| {
            widgets::card(ui, "A short one", |ui| {
                label(ui, "3 systems: only the room it needs");
                widgets::capped_list(ui, "kit-short", 200.0, |ui| list_rows(ui, &SYSTEMS[..3]));
            });
        });
        c.add(|ui| widgets::panel(ui, "Tags that wrap", "Each row as tall as its badges need", |_| {}, tags));
    });
}

/// Sample systems with their distance, for the lists.
const SYSTEMS: [(&str, &str); 24] = [
    ("Col 359 Sector AO-N c22-5", "212 ly"),
    ("Col 359 Sector LJ-H b26-0", "218 ly"),
    ("Synuefe XR-H d11-102", "226 ly"),
    ("HIP 21991", "231 ly"),
    ("Pleiades Sector HR-W d1-79", "236 ly"),
    ("Col 285 Sector KS-T d3-41", "240 ly"),
    ("Synuefe EN-H d11-96", "244 ly"),
    ("HIP 17044", "251 ly"),
    ("Mel 22 Sector BV-Y c13", "257 ly"),
    ("Col 359 Sector FY-P c21-12", "263 ly"),
    ("Hyades Sector AQ-Y d81", "268 ly"),
    ("Synuefe JA-J d10-54", "272 ly"),
    ("HIP 22350", "279 ly"),
    ("Pleiades Sector OD-S b4-0", "284 ly"),
    ("Col 285 Sector ZE-Q c5-17", "290 ly"),
    ("Synuefe CE-R c21-6", "297 ly"),
    ("HIP 23759", "301 ly"),
    ("Mel 22 Sector ON-T c3-7", "308 ly"),
    ("Col 359 Sector QX-B d14-23", "312 ly"),
    ("Hyades Sector FB-N b7-5", "319 ly"),
    ("Synuefe AL-N b48-1", "325 ly"),
    ("HIP 24812", "330 ly"),
    ("Pleiades Sector JM-W d1-57", "338 ly"),
    ("Col 285 Sector BQ-L c8-4", "344 ly"),
];

/// A list of names with a figure at the right, a hairline between rows, as the canvas draws one.
fn list_rows(ui: &mut Ui, rows: &[(&str, &str)]) {
    ui.spacing_mut().item_spacing.y = 0.0;
    ui.spacing_mut().interact_size.y = 0.0;
    for (i, (name, figure)) in rows.iter().enumerate() {
        if i > 0 {
            let r = ui.available_rect_before_wrap();
            ui.painter().hline(r.x_range(), r.top(), Stroke::new(1.0, pal::CARD_HI));
        }
        ui.add_space(space::S8);
        ui.horizontal(|ui| {
            ui.label(role::SECONDARY.with_color(pal::TEXT).text(*name));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.label(role::SECONDARY.tabular().text(*figure)));
        });
        ui.add_space(space::S8);
    }
}

/// Bodies and their tags, as Exobiology's table has them: the rows take their height from the badges, which wrap in
/// whatever width the column gets; a predicted species says on hover what it pays and how far apart to sample
/// (`badge_wrap_tips`).
fn tags(ui: &mut Ui) {
    /// A tag: its text, its colour and its tooltip.
    type Tag<'a> = (&'a str, Color32, &'a str);
    const PREDICTED: &str = "Predicted from the body's conditions: what it pays and how far apart its samples must be";
    let bodies: [(&str, &[Tag]); 3] = [
        ("A 2", &[("Stratum Tectonicas? 19 M", pal::CYAN, PREDICTED), ("Bacterium · 500 m", pal::CYAN, PREDICTED)]),
        (
            "A 4",
            &[
                ("Tussock Ventralis 2/3", pal::WARN, "Being sampled: two of three samples taken"),
                ("Fungoida Setisis", pal::GOOD, "Analysed"),
                ("Concha? 2.4 M", pal::CYAN, PREDICTED),
                ("Osseus · 800 m", pal::CYAN, PREDICTED),
                ("Frutexa? 1.6 M", pal::CYAN, PREDICTED),
            ],
        ),
        ("B 1", &[("Map with the DSS to reveal the genera", pal::GRAY, "")]),
    ];
    let ctx = ui.ctx().clone();
    widgets::table(ui, "kit-tags", |t| {
        t.column(egui_extras::Column::exact(44.0))
            .column(widgets::flex_column(160.0))
            .header(40.0, |mut h| {
                h.col(|ui| widgets::th(ui, "Body"));
                h.col(|ui| widgets::th(ui, "Genera and species"));
            })
            .body(|body| {
                let width = body.widths().get(1).copied().unwrap_or(160.0);
                // 8 pt above and below the badges; one line keeps the table's usual row.
                let heights: Vec<f32> = bodies.iter().map(|(_, tags)| (widgets::badge_wrap_height(&ctx, tags.iter().map(|(t, ..)| *t), width) + space::S16).max(40.0)).collect();
                body.heterogeneous_rows(heights.into_iter(), |mut row| {
                    let (name, tags) = bodies[row.index()];
                    row.col(|ui| {
                        ui.label(role::BODY.text(name));
                    });
                    row.col(|ui| widgets::badge_wrap_tips(ui, tags.iter().copied()));
                });
            });
    });
}

/// The table anatomy: a state, a name, a name over its system, a factor and a sorted amount; rows at rest, hovered
/// and selected. Columns of numbers go last, so a right-aligned figure never runs into the start of a name.
fn table(ui: &mut Ui) {
    let rows = [
        ("At rest", "Meta-Alloys", "HNJ-12M", "Zibal", "100.0×", "19,457,200"),
        ("Hovered", "Articulation Motors", "W8G-3XT", "Tionisla", "14.0×", "103,916"),
        ("Selected", "Bauxite", "Lazutkin Settlement", "Eme", "38.5×", "42,219"),
    ];
    let mut sort = widgets::TableSort { column: Some(4), descending: true };
    widgets::table(ui, "kit-table", |t| {
        // Clickable, as a table whose rows you pick: egui_extras fills a hovered row only then.
        t.sense(egui::Sense::click())
            .column(egui_extras::Column::exact(110.0))
            .column(egui_extras::Column::exact(220.0))
            .column(widgets::flex_column(160.0))
            .column(egui_extras::Column::exact(110.0))
            .column(egui_extras::Column::exact(140.0))
            .header(40.0, |mut h| {
                h.col(|ui| widgets::th(ui, "State shown"));
                h.col(|ui| widgets::th(ui, "Commodity"));
                h.col(|ui| widgets::th(ui, "Station"));
                h.col(|ui| widgets::right(ui, |ui| widgets::th(ui, "× average")));
                h.col(|ui| widgets::right(ui, |ui| widgets::th_sort(ui, "They pay, Cr", 4, &mut sort, "kit-table", true)));
            })
            .body(|mut body| {
                for (i, (state, c, station, system, x, pay)) in rows.into_iter().enumerate() {
                    body.row(54.0, |mut row| {
                        row.set_hovered(i == 1);
                        row.set_selected(i == 2);
                        row.col(|ui| {
                            ui.label(role::LABEL.text(state));
                        });
                        row.col(|ui| {
                            ui.label(role::BODY.text(c));
                        });
                        row.col(|ui| {
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 0.0;
                                ui.label(role::BODY.text(station));
                                ui.label(role::LABEL.text(system));
                            });
                        });
                        row.col(|ui| {
                            widgets::td_num(ui, x);
                        });
                        row.col(|ui| {
                            widgets::td_num(ui, role::BODY.semibold().text(pay));
                        });
                    });
                }
            });
    });
}

// ---------------------------------------------------------------------------------------------
// Telling you things: notes, empty and loading states.

fn messages(ui: &mut Ui) {
    heading(ui, "Telling you things", "Say what happened, what it means and what to do; name where data comes from and what it can't show.");
    // Held open, so screenshots compare; on a page its X closes it for good.
    widgets::info_banner_as(ui, "kit.banner", "Nothing leaves this PC unless you ask.", "Uploads to EDDN, EDSM and Inara are off until you switch each one on in Accounts & sync, and they only ever send what happens from then on.", widgets::GAP, false);
    widgets::progress_banner_as(ui, "kit.progress", "Preparing the price index.", "Price searches take longer until it's ready, a few minutes after the first start with a new database.", false);
    ui.add_space(space::S8);
    label(ui, "The same, closed while the work runs");
    ui.add_space(space::S4);
    widgets::progress_banner_as(ui, "kit.progress-closed", "Preparing the price index.", "Price searches take longer until it's ready, a few minutes after the first start with a new database.", true);
    widgets::page_gap(ui);
    widgets::banner_with(ui, widgets::Tone::Warn, "EDDN isn't connected.", "Prices stop updating until it reconnects; what you see is from 18 h ago.", |ui| {
        widgets::button(ui, "Reconnect");
    });
    widgets::page_gap(ui);
    widgets::banner(ui, widgets::Tone::Danger, "Hull at 18%.", "One more hard landing could destroy the ship; your rebuy is 1.8 M Cr. Repair before you jump.");
    widgets::page_gap(ui);
    widgets::cards(ui, 3, 340.0, |c| {
        c.add(|ui| {
            widgets::card(ui, "", |ui| {
                widgets::empty_with(ui, icon::NAVIGATION_ARROW, "No route plotted", "Plot one above, or in the game's galaxy map: either shows here.", Some("Plot a route"));
            });
        });
        c.add(|ui| {
            widgets::card(ui, "Loading", |ui| {
                // Held still a third of the way, so screenshots compare; `loading` slides it.
                widgets::loading_at(ui, 0.35, "Asking Spansh for planets…", "Results so far stay put", |ui| list_rows(ui, &SYSTEMS[..4]));
                ui.add_space(space::S16);
                label(ui, "Done: the results as they are");
                widgets::loading(ui, false, "Asking Spansh for planets…", "", |ui| list_rows(ui, &SYSTEMS[..2]));
            });
        });
        c.add(|ui| {
            widgets::card(ui, "Toast, tooltip, source note", |ui| {
                widgets::toast_pill(ui, "Copied Orrere");
                ui.add_space(space::S16);
                label(ui, "A tooltip as egui draws one today: the canvas's is 12 pt on CARD_HI, 240 wide");
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_max_width(ui.spacing().tooltip_width.min(ui.available_width()));
                    ui.label("Bars use a log scale: 10× is halfway, 100× is full.");
                });
                ui.add_space(space::S16);
                widgets::footnote(ui, "Checked on Spansh against everything commanders have shared. No record isn't proof: someone who doesn't share data may have been there first.");
                ui.add_space(space::S16);
                label(ui, "An explanation, at the end of the card it explains: closed until clicked, remembered (explain)");
                widgets::explain(
                    ui,
                    "kit-explain",
                    "Where these figures come from",
                    "Prices come from the live market feed (EDDN), the markets you open yourself and the Spansh import, newest first.\n\nA price can change before you arrive: the Updated column says how old each one is.",
                );
                ui.add_space(space::S8);
                // Held open, to show it opened.
                ui.data_mut(|d| d.insert_persisted(egui::Id::new(("explain", "kit-explain-open")), true));
                widgets::explain(
                    ui,
                    "kit-explain-open",
                    "How the run is planned",
                    "Each stop is the best price for what's left to buy within the distance you set.\n\nCarriers come last: their markets change without notice.",
                );
            });
        });
    });
}

// ---------------------------------------------------------------------------------------------
// Charts: charts.rs's own kit.

fn charts(ui: &mut Ui) {
    heading(ui, "Charts", "Every chart form in charts.rs with sample data: hover one, or Tab to it and use the arrow keys.");
    crate::charts::kit(ui);
}

// ---------------------------------------------------------------------------------------------
// Patterns: the redesign canvas's blocks, as the Dashboard uses them.

/// What a sample link says when it's clicked: in the app it opens a page.
fn clicked(ui: &Ui, what: &str) {
    widgets::toast(ui.ctx(), format!("Would open {what}"));
}

fn patterns(ui: &mut Ui) {
    heading(ui, "Patterns", "The blocks pages are built from: a hero figure, figure rows and facts; what closes a card sits at its bottom, level with the cards beside it; a callout explains, a link goes somewhere; the feed says what happened.");
    widgets::cards(ui, 3, 320.0, |c| {
        c.add(|ui| {
            widgets::card(ui, "Hero figure and footer", |ui| {
                ui.label(role::HEADING.text("CMDR Jameson"));
                ui.add_space(space::S8);
                widgets::hero(ui, "27.63 B Cr", "27,625,680,057 Cr", Some(widgets::Change { amount: "\u{2212}115 Cr", good: false, period: "this session" }));
                ui.add_space(space::S12);
                widgets::hero(ui, "4.80 B Cr", "", Some(widgets::Change { amount: "+64.3 M Cr", good: true, period: "in 30 days" }));
                ui.add_space(space::S8);
                label(ui, "One hero figure a view at most; the change says over when");
                if widgets::card_footer(ui, "5 engineers unlocked", "Engineering") {
                    clicked(ui, "Engineering");
                }
            });
        });
        c.add(|ui| {
            widgets::card(ui, "Figure rows", |ui| {
                widgets::figure_row(
                    ui,
                    &[
                        widgets::Figure::new("19.6 ly", "Max jump").tip("With no cargo and the fuel for one jump"),
                        widgets::Figure::new("35.5 M Cr", "Value"),
                        widgets::Figure::new("0 Cr", "Rebuy").zero(true),
                    ],
                );
                ui.add_space(space::S16);
                label(ui, "A change in the colour that says which way it went");
                ui.add_space(space::S4);
                widgets::figure_row(ui, &[widgets::Figure::new("+64.3 M Cr", "Income").color(pal::GOOD), widgets::Figure::new("\u{2212}1.2 M Cr", "Spent").color(pal::BAD_TEXT), widgets::Figure::new("0", "Missions").zero(true)]);
                if widgets::card_footer(ui, "Loadout seen 4 Nov 2026", "Fleet") {
                    clicked(ui, "Fleet");
                }
            });
        });
        c.add(|ui| {
            widgets::card(ui, "Facts, meters, chips at the bottom", |ui| {
                widgets::facts(
                    ui,
                    [
                        ("Population", egui::RichText::new("17,120")),
                        ("Allegiance", egui::RichText::new("Independent")),
                        ("Economy", egui::RichText::new("Agriculture, Colony")),
                        ("From Sol", egui::RichText::new("156.4 ly")),
                    ],
                );
                widgets::divider(ui);
                ui.scope(|ui| {
                    ui.spacing_mut().item_spacing.y = 14.0;
                    widgets::meter(ui, "Tritium in the tank", "306 / 1,000 t", 0.306, None);
                    widgets::meter(ui, "Hull", "Low · 18%", 0.18, Some(pal::BAD));
                });
                widgets::block_gap(ui);
                widgets::card_bottom(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        widgets::badge(ui, "Fleet carrier", pal::TEXT);
                        widgets::badge(ui, "Market", pal::TEXT);
                        widgets::badge(ui, "Pads L8 · M4 · S4", pal::TEXT);
                    });
                });
            });
        });
    });
    widgets::page_gap(ui);
    widgets::cards(ui, 2, 460.0, |c| {
        c.add(|ui| {
            widgets::card(ui, "Callouts, links, icon tiles", |ui| {
                let detail = "Every body here was discovered long ago, so scanning pays very little. Explorers earn in unpopulated space.";
                if widgets::callout(ui, widgets::Tone::Info, "Orrere is populated.", detail, "Find valuable bodies") {
                    clicked(ui, "Find valuable bodies");
                }
                ui.add_space(space::S12);
                widgets::callout(ui, widgets::Tone::Warn, "Prices are 18 h old.", "EDDN isn't connected; they update when it reconnects.", "");
                ui.add_space(space::S16);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = space::S12;
                    widgets::icon_tile(ui, icon::STOREFRONT, 28.0, pal::TEXT);
                    widgets::icon_tile(ui, icon::PATH, 30.0, pal::TEXT);
                    widgets::icon_tile(ui, icon::ANCHOR, 36.0, pal::ACCENT);
                    label(ui, "Icon tiles: 28 in a table, 30 in a feed, 36 beside two lines");
                });
                ui.add_space(space::S12);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = space::S12;
                    if widgets::link(ui, "Open the logbook").clicked() {
                        clicked(ui, "the logbook");
                    }
                    label(ui, "A link goes to another page or tab; an action is a button");
                });
            });
        });
        c.add(|ui| {
            widgets::card_with(
                ui,
                "Activity",
                |ui| {
                    if widgets::link(ui, "Open the logbook").clicked() {
                        clicked(ui, "the logbook");
                    }
                },
                |ui| {
                    widgets::FeedRow::new("14:33", icon::COINS, "Sold 412 t of Gold").meta("+21.6 M Cr").show(ui);
                    widgets::FeedRow::new("14:20", icon::PATH, "Jumped 18.42 ly to").system("Col 285 Sector KS-T d3-41").meta("Pop 0").time_tip("Sunday 15 November 2026, 14:20").show(ui);
                    widgets::FeedRow::new("14:02", icon::ANCHOR, "Docked at TCG BARBAROS in").system("Orrere").show(ui);
                    widgets::FeedRow::new("13:51", icon::SKULL, "Ship destroyed").ink(pal::BAD_TEXT).meta("Rebuy 1.8 M Cr").show(ui);
                },
            );
        });
    });
    widgets::page_gap(ui);
    label(ui, "A stat strip heads a list with a few figures in one slim row; its note goes behind an info icon when the row is full");
    ui.add_space(space::S8);
    let strip = [
        widgets::Figure::new("51,294 Cr", "Galactic average"),
        widgets::Figure::new("2,586 Cr", "Cheapest within 100 ly"),
        widgets::Figure::new("77,406 Cr", "Best sale within 100 ly"),
        widgets::Figure::new("265 · 329", "Markets selling · buying"),
    ];
    widgets::StatStrip::new("Tritium", &strip)
        .chip("Chemicals", "")
        .note("Whole database: cheapest anywhere 2,565 Cr · best price anywhere 128,606 Cr · newest price 2 min ago.")
        .show(ui);
    widgets::page_gap(ui);
    widgets::card(ui, "A road and a pit wall", |ui| {
        label(ui, "A road follows one thing through its stops (Community goals); the stop that waits for the commander is lit. Beside it, calls on what is coming");
        ui.add_space(space::S12);
        widgets::cards_weighted(ui, &[3.0, 1.0], &[480.0, 260.0], |c| {
            c.add(|ui| {
                let stops = [
                    widgets::Stop { title: "Out there", caption: "to fetch", waiting: false, holds: true },
                    widgets::Stop { title: "Aboard", caption: "not counted yet", waiting: true, holds: true },
                    widgets::Stop { title: "Handed in", caption: "counted", waiting: false, holds: true },
                    widgets::Stop { title: "Yours", caption: "paid when it ends", waiting: false, holds: false },
                ];
                widgets::road(ui, &stops, 220.0, |ui, i| {
                    let (v, u) = [("114,750", "t"), ("752", "t"), ("2,256", "t"), ("4.8 M", "Cr")][i];
                    ui.horizontal(|ui| {
                        ui.label(role::HEADING.text(v));
                        ui.label(role::SECONDARY.text(u));
                    });
                });
            });
            c.add(|ui| {
                widgets::call(ui, icon::CLOCK, pal::TEXT, "Time: none in sight", "2 d 6 h left: about 135 more round trips.");
                widgets::hairline(ui);
                widgets::call(ui, icon::WARNING, pal::WARN, "Vouchers at risk", "8.7 M Cr aboard, twice your rebuy.");
            });
        });
    });
    widgets::page_gap(ui);
    widgets::card(ui, "Summary beside a table", |ui| {
        widgets::beside(
            ui,
            |ui| {
                ui.label(role::HEADING.text("Hadley Terminal"));
                ui.add_space(space::S8);
                widgets::figure_row(ui, &[widgets::Figure::new("83.4 %", "Progress"), widgets::Figure::new("1,422 t", "Still needed"), widgets::Figure::new("9,022 t", "In all")]);
                ui.add_space(space::S12);
                widgets::bar(ui, 0.834, widgets::neutral(), 6.0, None);
                ui.add_space(space::S12);
                label(ui, "From 980 pt of card the table sits beside the summary; below, under it");
            },
            |ui| {
                widgets::table(ui, "kit-beside", |t| {
                    t.vscroll(false)
                        .column(widgets::flex_column(120.0))
                        .column(egui_extras::Column::exact(96.0))
                        .column(egui_extras::Column::exact(96.0))
                        .header(40.0, |mut h| {
                            h.col(|ui| widgets::th(ui, "Commodity"));
                            h.col(|ui| widgets::right(ui, |ui| widgets::th(ui, "To go")));
                            h.col(|ui| widgets::right(ui, |ui| widgets::th(ui, "Paid / t")));
                        })
                        .body(|mut body| {
                            for (name, to_go, paid) in [("Steel", "720 t", "5,057 Cr"), ("CMM Composite", "420 t", "6,788 Cr"), ("Polymers", "260 t", "682 Cr")] {
                                body.row(40.0, |mut row| {
                                    row.col(|ui| {
                                        ui.label(role::BODY.text(name));
                                    });
                                    row.col(|ui| {
                                        widgets::td_num(ui, to_go);
                                    });
                                    row.col(|ui| {
                                        widgets::td_num(ui, paid);
                                    });
                                });
                            }
                        });
                });
            },
        );
    });
}

fn filters(ui: &mut Ui, st: &mut KitUi) {
    heading(ui, "Filters and results", "A view's filters in one card above what they scope, each under its label; a line saying what the view shows; names over their systems.");
    widgets::filter_card(ui, |f| {
        f.field("Commodity", "", |ui| widgets::search_field(ui, &mut st.commodity, "Find a commodity", 220.0));
        f.field("Landing pad", "The smallest pad your ship fits", |ui| widgets::segmented(ui, &mut st.pad, &[(0, "Small"), (1, "Medium"), (2, "Large")]));
        f.field("Prices no older than", "", |ui| widgets::segmented(ui, &mut st.age, &[(0, "1 day"), (1, "1 week"), (2, "Any age")]));
        f.field("Within", "Searches the local database: the whole galaxy if you like", |ui| widgets::whole_field(ui, &mut st.radius, 10..=1000, widgets::Steps::By(10.0), " ly"));
        f.action(|ui| {
            if widgets::search_action(ui, "Search", None) {
                widgets::toast(ui.ctx(), "Would search");
            }
        });
    });
    widgets::page_gap(ui);
    let count = widgets::results_count(12, Some(std::time::Duration::from_micros(160_300)));
    const NOTE: &str = "Stations that buy Gold within 100 ly of Orrere, with prices seen in the last day. Carriers last: their markets change without notice.";
    const FACT: &str = "The first 100 are listed.";
    widgets::results_note_as(ui, "kit.note", NOTE, FACT, &count, false);
    ui.add_space(space::S8);
    label(ui, "Closed with no room in a card right above: the icon and the count, their tooltip the note and the fact; a line that says what to do keeps its row; a closed note with no count");
    ui.add_space(space::S4);
    widgets::results_note_as(ui, "kit.note-closed", NOTE, FACT, &count, true);
    ui.add_space(space::S8);
    widgets::results_line_open(ui, "Nothing ticked to buy: tick what you need on the shopping list.", "");
    ui.add_space(space::S8);
    widgets::results_note_as(ui, "kit.note-alone", "Pick a commodity and a range, then Search.", "", "", true);
    ui.add_space(space::S8);
    ui.horizontal(|ui| {
        label(ui, "The closed note's icon on its own, for a compact row");
        widgets::note_icon(ui, "kit.note-icon", NOTE);
    });
    ui.add_space(space::S12);
    label(ui, "Closed right under a filter card, a fact and all: the icon and the count move to the right end of its last row, and the row goes");
    ui.add_space(space::S4);
    widgets::filter_card(ui, |f| {
        f.field("Commodity", "", |ui| widgets::search_field(ui, &mut st.commodity, "Find a commodity", 220.0));
    });
    widgets::page_gap(ui);
    widgets::results_note_as(ui, "kit.note-card", NOTE, FACT, &count, true);
    widgets::page_gap(ui);
    widgets::panel(ui, "Name cells, ratio bars, states", "Each name over its system with a copy button; a factor with a bar to compare; a state as a dot and a word", |_| {}, name_table);
    ui.add_space(space::S16);
    label(ui, "A control under its label, outside a filter card");
    ui.add_space(space::S4);
    widgets::labelled(ui, "Jump range", |ui| widgets::whole_field(ui, &mut st.jump, 10..=100, widgets::Steps::By(1.0), " ly"));
}

/// Stations as Market's tables show them.
fn name_table(ui: &mut Ui) {
    // Icon, name, a callsign?, tag, system, factor, state, price.
    let rows = [
        (icon::STOREFRONT, "Lazutkin Settlement", false, Some(("Open", pal::GOOD)), "Eme", 38.5_f32, "38.5×", (pal::GOOD, "Fresh"), "64,219"),
        (icon::PLANET, "Herzfeld Landing", false, Some(("Squadron", pal::GOLD)), "Col 285 Sector KS-T d3-41", 14.0, "14.0×", (pal::GOOD, "Fresh"), "63,950"),
        (icon::ANCHOR, "KFK-L3V", true, Some(("Docking unknown", pal::TEXT)), "Orrere", 6.2, "6.2×", (pal::WARN, "Stale"), "63,100"),
        (icon::STOREFRONT, "Gagarin Gateway with a name long enough to be cut short", false, None, "Tionisla", 1.1, "1.1×", (pal::GRAY, "Unknown"), "61,402"),
    ];
    widgets::table(ui, "kit-names", |t| {
        t.column(widgets::flex_column(260.0))
            .column(egui_extras::Column::exact(150.0))
            .column(egui_extras::Column::exact(130.0))
            .column(egui_extras::Column::exact(130.0))
            .header(44.0, |mut h| {
                h.col(|ui| widgets::th(ui, "Station"));
                h.col(|ui| widgets::right(ui, |ui| widgets::th(ui, "× average")));
                h.col(|ui| widgets::th(ui, "Price"));
                h.col(|ui| widgets::right(ui, |ui| widgets::th(ui, "They pay, Cr")));
            })
            .body(|mut body| {
                for (glyph, name, mono, tag, system, factor, factor_text, (dot, word), pay) in rows {
                    body.row(58.0, |mut row| {
                        row.col(|ui| {
                            let mut cell = widgets::NameCell::new(glyph, name).system(system);
                            if mono {
                                cell = cell.mono();
                            }
                            if let Some((t, c)) = tag {
                                cell = cell.tag(t, c);
                            }
                            // The last row's name opens nothing: plain, with no pointing hand or underline.
                            if system == "Tionisla" {
                                cell = cell.plain();
                            }
                            if cell.show(ui).clicked() {
                                clicked(ui, name);
                            }
                        });
                        row.col(|ui| {
                            widgets::right(ui, |ui| {
                                ui.spacing_mut().item_spacing.x = 10.0;
                                // A log scale: 100× fills it.
                                widgets::ratio_bar(ui, factor.log10() / 2.0, pal::BLUE);
                                ui.label(role::BODY.semibold().tabular().text(factor_text));
                            });
                        });
                        row.col(|ui| {
                            widgets::status_dot(ui, dot, word);
                        });
                        row.col(|ui| {
                            widgets::td_num(ui, role::BODY.semibold().text(pay));
                        });
                    });
                }
            });
    });
}
