//! The right side of Plan a loadout: what the build comes to, in panels. Overview (the main figures as tiles),
//! Defence (shields and armour against each damage type, recharge), Weapons (damage, draw, heat, ammunition), Power &
//! heat (priority groups, switching modules, heat), Travel (jump range, speed and turning by pips) and Compare (beside
//! another build). The pips, what's carried and a discount sit in a card above the panels they change.

use super::compare::{Choice, Pick};
use crate::charts;
use crate::theme::{corner, pal, role, space, Role};
use crate::widgets::{self, card, footnote, short_credits, Figure, Tone};
use egui::{Label, Rect, Response, RichText, Sense, Ui, Vec2};
use egui_extras::Column;
use egui_phosphor::regular as icon;
use nexus_data::fitting::{self, Figures, Hull, Pips, Plan, Resistances, Setup, Shield};
use nexus_data::outfitting;

/// The panels of the right side.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Panel {
    #[default]
    Overview,
    Defence,
    Weapons,
    Power,
    Travel,
    Compare,
}

impl Panel {
    /// Pips, what's carried or a discount change its figures.
    pub fn uses_setup(self) -> bool {
        matches!(self, Panel::Overview | Panel::Defence | Panel::Weapons | Panel::Travel)
    }
}

pub fn tabs(ui: &mut Ui, panel: &mut Panel) {
    if let Some(p) = widgets::tabs(ui, *panel, &[(Panel::Overview, "Overview"), (Panel::Defence, "Defence"), (Panel::Weapons, "Weapons"), (Panel::Power, "Power & heat"), (Panel::Travel, "Travel"), (Panel::Compare, "Compare")]) {
        *panel = p;
    }
}

/// A table's heading row and its rows: 44 and 48 points, as the Fleet page's tables have them (a two-line cell fits).
pub const HEAD_H: f32 = 44.0;
const ROW_H: f32 = 48.0;
/// A one-line table row.
pub const LINE_ROW_H: f32 = 36.0;

/// A note in a card, wrapping: `look` is `role::SECONDARY` (or `BODY` for a figure's sentence), in a colour that means
/// something when it isn't `DIM`.
fn note(ui: &mut Ui, look: Role, text: &str) {
    ui.add(Label::new(look.paragraph(text)).wrap());
}

// ---------------------------------------------------------------------------------------------
// Pips, what's carried, a discount

/// The pips, and what `panel` shows besides (the cargo and fuel carried on Travel, a discount on Overview), in a
/// card above the panel, each under its label (docs/DESIGN.md › Filters). True when something changed.
pub fn setup_bar(ui: &mut Ui, setup: &mut Setup, f: &Figures, panel: Panel) -> bool {
    let mut changed = false;
    let carried = panel == Panel::Travel;
    widgets::filter_card(ui, |bar| {
        bar.field("Pips", "Systems, engines, weapons: a click moves a pip there, as the game's buttons do. Systems pips harden the shields and recharge them, engine pips speed the ship and its turns, weapon pips recharge the weapons capacitor.", |ui| {
            changed |= pips(ui, &mut setup.pips);
        });
        if panel == Panel::Overview {
            bar.field("Discount", "Stations in some systems sell ships and modules for less than their list price: the hull's and modules' prices, and the rebuy, are worked out at this discount.", |ui| {
                let mut pct = (setup.discount * 100.0).round();
                if widgets::number_field(ui, &mut pct, 0.0..=50.0, widgets::Steps::Through(&[0.0, 5.0, 10.0, 15.0, 20.0, 25.0, 30.0]), 0, " %").changed() {
                    setup.discount = (pct / 100.0).clamp(0.0, 0.5);
                    changed = true;
                }
            });
        }
        if carried && f.cargo > 0.0 {
            bar.field("Cargo carried", "Tonnes in the hold: the jump range and speed below are for this much", |ui| {
                let mut c = setup.cargo.min(f.cargo);
                if widgets::number_field(ui, &mut c, 0.0..=f.cargo, widgets::Steps::By((f.cargo / 4.0).max(1.0).round()), 0, " t").changed() {
                    setup.cargo = c;
                    changed = true;
                }
            });
        }
        if carried && f.fuel > 0.0 {
            bar.field("Fuel", "Tonnes in the tanks: the jump range and speed below are for this much", |ui| {
                let mut fuel = setup.fuel.unwrap_or(f.fuel).min(f.fuel);
                if widgets::number_field(ui, &mut fuel, 0.0..=f.fuel, widgets::Steps::By((f.fuel / 4.0).max(1.0).round()), 0, " t").changed() {
                    setup.fuel = if (fuel - f.fuel).abs() < 1e-9 { None } else { Some(fuel) };
                    changed = true;
                }
            });
        }
    });
    changed
}

/// The game's pip panel: a column of four pips (in halves) over each of SYS, ENG and WEP, and RST. A click on a column
/// moves a pip there. True when the pips changed.
pub fn pips(ui: &mut Ui, pips: &mut Pips) -> bool {
    // A pip is 6 points high: the theme's corners are for controls, so a pip's are its own.
    const PIP_ROUND: egui::CornerRadius = egui::CornerRadius::same(2);
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        for (i, (name, value)) in [("SYS", pips.sys), ("ENG", pips.eng), ("WEP", pips.wep)].into_iter().enumerate() {
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(38.0, 52.0), Sense::click());
            let resp = resp.on_hover_text(format!("{name}: {value} pips. Click to move a pip here")).on_hover_cursor(egui::CursorIcon::PointingHand);
            if resp.clicked() {
                pips.press(i);
                changed = true;
            }
            if ui.is_rect_visible(rect) {
                let p = ui.painter();
                // The column under the pointer one step lighter, as a table's row is.
                if resp.hovered() {
                    p.rect_filled(rect, corner::CONTROL, pal::CARD_HI.gamma_multiply(0.5));
                }
                // Four pips from the bottom up, each empty, half or full: the pips set are the selection, in the accent.
                for j in 0..4 {
                    let y = rect.bottom() - 16.0 - (j as f32 + 1.0) * 8.0;
                    let pip = Rect::from_min_size(egui::pos2(rect.left() + 5.0, y), Vec2::new(28.0, 6.0));
                    p.rect_filled(pip, PIP_ROUND, pal::CARD_HI);
                    let fill = (value - j as f64).clamp(0.0, 1.0) as f32;
                    if fill > 0.0 {
                        let lit_rect = Rect::from_min_size(pip.min, Vec2::new(pip.width() * fill, pip.height()));
                        p.rect_filled(lit_rect, PIP_ROUND, pal::ACCENT);
                    }
                }
                p.text(egui::pos2(rect.center().x, rect.bottom() - 6.0), egui::Align2::CENTER_CENTER, name, role::LABEL.font(), pal::DIM);
            }
        }
        if widgets::button(ui, "Reset").on_hover_text("Two pips each").clicked() && *pips != Pips::default() {
            *pips = Pips::default();
            changed = true;
        }
    });
    changed
}

// ---------------------------------------------------------------------------------------------
// Overview

/// The game's own figures for a ship of the commander's, to show beside the sums while the plan is that ship.
#[derive(Clone, Copy)]
pub struct Reported {
    pub mass: f64,
    pub range: f64,
    pub value: i64,
    pub rebuy: i64,
}

/// A change against `before` as "+1.25 ly", and whether it's for the better; None when there's nothing to compare or
/// no change.
fn diff(now: f64, was: Option<f64>, decimals: usize, more_is_better: bool, unit: &str) -> Option<(String, bool)> {
    let was = was?;
    let d = now - was;
    if !d.is_finite() || d.abs() < 0.5 * 10f64.powi(-(decimals as i32)) {
        return None;
    }
    Some((format!("{}{}{unit}", if d > 0.0 { "+" } else { "" }, widgets::grouped(d, decimals)), (d > 0.0) == more_is_better))
}

/// The main figures as tiles: how each changed against `before` (what the plan is measured against; `compared` says
/// what that is), and the game's own figures for the commander's ship (`game`) while it's unchanged.
pub fn overview(ui: &mut Ui, hull: &Hull, plan: &Plan, f: &Figures, before: Option<&Figures>, compared: &str, game: Option<Reported>) {
    let says = |what: f64, unit: &str, decimals: usize| if what > 0.0 { format!("The game reports {what:.decimals$}{unit} for this ship") } else { String::new() };
    let missing = |slot: &str, none: &str, newer: &str| match plan.module_in(slot) {
        None => Some(none.to_string()),
        Some(m) if fitting::module(&m.item).is_none() => Some(newer.to_string()),
        Some(_) => None,
    };
    widgets::cards(ui, 2, 200.0, |c| {
        c.add(|ui| match missing("FrameShiftDrive", "No frame shift drive fitted", "This frame shift drive is newer than this version's data") {
            Some(why) => tile(ui, "Jump range", "No figures", true, None, compared, &[why]),
            None => tile(ui, "Jump range", &format!("{:.2} ly", f.max_range), false, diff(f.max_range, before.map(|b| b.max_range), 2, true, " ly"), compared, &[
                format!("Full tank {:.2} ly · laden {:.2} ly", f.full_tank_range, f.laden_range),
                format!("{} ly on one tank", widgets::grouped(f.total_range, 0)),
                game.map(|g| says(g.range, " ly", 2)).unwrap_or_default(),
            ]),
        });
        c.add(|ui| match missing("MainEngines", "No thrusters fitted", "These thrusters are newer than this version's data") {
            Some(why) => tile(ui, "Speed", "No figures", true, None, compared, &[why]),
            None => {
                let speed = if f.speed > 0.0 { format!("{:.0} m/s", f.speed) } else { "Too heavy".into() };
                tile(ui, "Speed", &speed, false, diff(f.speed, before.map(|b| b.speed), 0, true, " m/s"), compared, &[boost_line(f, f.speed, f.boost), "Four pips to engines, full tank, empty hold".into()]);
            }
        });
        c.add(|ui| match f.shield {
            Some(s) => tile(ui, "Shields", &format!("{} MJ", widgets::grouped(s.strength, 0)), false, diff(s.strength, before.and_then(|b| b.shield).map(|b| b.strength), 0, true, " MJ"), compared, &[
                res_line(&s.res, false),
                if s.cells > 0.0 { format!("Shield cells add {} MJ", widgets::grouped(s.cells, 0)) } else { String::new() },
            ]),
            None => tile(ui, "Shields", "None", true, None, compared, &["No shield generator fitted, or it's switched off".into()]),
        });
        c.add(|ui| {
            tile(ui, "Armour", &widgets::grouped(f.armour, 0), false, diff(f.armour, before.map(|b| b.armour), 0, true, ""), compared, &[
                res_line(&f.hull_res, false),
                if f.module_protection > 0.0 { format!("Modules protected {:.0} %", f.module_protection * 100.0) } else { format!("Hardness {:.0}", hull.hardness) },
            ]);
        });
        c.add(|ui| power_tile(ui, f));
        c.add(|ui| {
            tile(ui, "Mass, unladen", &format!("{} t", widgets::grouped(f.unladen_mass, 1)), false, diff(f.unladen_mass, before.map(|b| b.unladen_mass), 1, false, " t"), compared, &[
                format!("Laden {} t", widgets::grouped(f.unladen_mass + f.fuel + f.cargo, 1)),
                format!("Cargo {} t · fuel {:.0} t{}", widgets::grouped(f.cargo, 0), f.fuel, if f.passengers > 0.0 { format!(" · {:.0} passengers", f.passengers) } else { String::new() }),
                game.map(|g| says(g.mass, " t", 1)).unwrap_or_default(),
            ]);
        });
        if !f.weapons.is_empty() {
            c.add(|ui| {
                let sdps: f64 = f.weapons.iter().map(|w| w.sustained_dps).sum();
                let was = before.map(|b| b.weapons.iter().map(|w| w.sustained_dps).sum::<f64>());
                tile(ui, "Firepower", &format!("{sdps:.1} DPS"), false, diff(sdps, was, 1, true, ""), compared, &[
                    format!("{} weapons · {:.1} DPS while the clips last", f.weapons.len(), f.weapons.iter().map(|w| w.dps).sum::<f64>()),
                    drain_line(f),
                ]);
            });
        }
        c.add(|ui| {
            tile(ui, "Cost", &short_credits(f.total_cost() as i64), false, before.and_then(|b| super::credits_change(f.total_cost(), b.total_cost())), compared, &[
                format!("Hull {} · modules {}{}", short_credits(f.hull_cost as i64), short_credits(f.modules_cost as i64), if f.setup.discount > 0.0 { format!(", {:.0}\u{a0}% off", f.setup.discount * 100.0) } else { String::new() }),
                format!("Rebuy {}{}", short_credits(f.rebuy() as i64), if f.ammo_cost > 0.0 { format!(" · ammunition {}", short_credits(f.ammo_cost as i64)) } else { String::new() }),
                // What the commander paid can differ from list prices.
                game.filter(|g| g.value > 0).map(|g| format!("The game values this ship at {}, rebuy {}", short_credits(g.value), short_credits(g.rebuy))).unwrap_or_default(),
            ]);
        });
    });
}

/// "Boost 418 m/s, every 6.2 s at 2 engine pips", or why it can't, for a ship at `speed` boosting to `boost`.
fn boost_line(f: &Figures, speed: f64, boost: f64) -> String {
    if speed <= 0.0 {
        return "More than these thrusters can move".into();
    }
    if boost <= 0.0 {
        return format!("Can't boost: the power distributor's engines capacitor holds {:.0} MJ, a boost takes {:.0} MJ", f.engines_capacity, f.boost_energy);
    }
    match f.boost_interval {
        Some(t) => format!("Boost {boost:.0} m/s, every {t:.1} s at {} engine pips", pips_text(f.setup.pips.eng)),
        None => format!("Boost {boost:.0} m/s"),
    }
}

/// "How long the weapons capacitor lasts with everything firing".
fn drain_line(f: &Figures) -> String {
    match f.wep.time_to_empty {
        Some(t) => format!("All firing, the weapons capacitor lasts {t:.0} s at {} weapon pips", pips_text(f.setup.pips.wep)),
        None => format!("All firing, the weapons capacitor keeps up at {} weapon pips", pips_text(f.setup.pips.wep)),
    }
}

/// "5 s", "2.5 s".
fn seconds(s: f64) -> String {
    if (s - s.round()).abs() < 0.05 { format!("{s:.0}\u{a0}s") } else { format!("{s:.1}\u{a0}s") }
}

/// 2, 2.5.
fn pips_text(p: f64) -> String {
    if p.fract().abs() < 1e-9 { format!("{p:.0}") } else { format!("{p:.1}") }
}

/// "Kinetic 40 % · thermal -20 % · explosive 50 %" (and caustic for armour), each figure kept with its sign when the
/// line wraps.
fn res_line(r: &Resistances, caustic: bool) -> String {
    let mut s = format!("Kinetic\u{a0}{:.0}\u{a0}% · thermal\u{a0}{:.0}\u{a0}% · explosive\u{a0}{:.0}\u{a0}%", r.kinetic * 100.0, r.thermal * 100.0, r.explosive * 100.0);
    if caustic {
        s.push_str(&format!(" · caustic\u{a0}{:.0}\u{a0}%", r.caustic * 100.0));
    }
    s
}

/// Figures as rows: a name on the left, its value at the right, hairlines between (docs/DESIGN.md › Key and value rows).
fn facts(ui: &mut Ui, rows: &[(&str, String)]) {
    widgets::kv_list(ui, rows.iter().map(|(k, v)| (*k, RichText::new(v))));
}

/// A figure tile, a card of the Overview: the figure with what it is under it, as a figure row has them (`zero`: none
/// to show, in `DIM`); how it changed (an arrow and the change in `GOOD` or `BAD_TEXT`, with `compared` on hover); then
/// a few notes.
fn tile(ui: &mut Ui, label: &str, value: &str, zero: bool, change: Option<(String, bool)>, compared: &str, lines: &[String]) {
    card(ui, "", |ui| {
        widgets::figure_row(ui, &[Figure::new(value, label).zero(zero)]);
        ui.spacing_mut().item_spacing.y = space::S4;
        if let Some((text, good)) = change {
            // The arrow takes the sign's place, as under a hero figure.
            let (arrow, amount) = match text.strip_prefix('-') {
                Some(rest) => (icon::ARROW_DOWN_RIGHT, rest),
                None => (icon::ARROW_UP_RIGHT, text.strip_prefix('+').unwrap_or(text.as_str())),
            };
            let ink = if good { pal::GOOD } else { pal::BAD_TEXT };
            ui.add(Label::new(role::SECONDARY.semibold().with_color(ink).text(format!("{arrow} {amount}")))).on_hover_text(compared);
        }
        for l in lines.iter().filter(|l| !l.is_empty()) {
            note(ui, role::SECONDARY, l);
        }
    });
}

/// Power: what's drawn against what the power plant makes, retracted and deployed, with a meter that stays neutral
/// until the draw comes close to the plant's output (docs/DESIGN.md › Meter).
fn power_tile(ui: &mut Ui, f: &Figures) {
    card(ui, "", |ui| {
        let plant = f.power_generated.max(0.01);
        let share = f.power_deployed / plant;
        let over = f.power_deployed > f.power_generated + 1e-9;
        let close = !over && share > 0.9;
        let value = format!("{:.1} / {:.1} MW", f.power_deployed, f.power_generated);
        widgets::figure_row(ui, &[Figure::new(&value, "Power, deployed").color(if over { pal::BAD_TEXT } else { pal::TEXT })]);
        ui.spacing_mut().item_spacing.y = space::S4;
        ui.add_space(space::S4);
        let fill = if over { pal::BAD } else if close { pal::WARN } else { widgets::neutral() };
        widgets::bar(ui, share.min(1.0) as f32, fill, 6.0, None);
        let words = if close { ", near all the plant makes" } else { "" };
        note(ui, role::SECONDARY, &format!("Deployed {:.0} %{words} · retracted {:.0} %", share * 100.0, f.power_retracted / plant * 100.0));
        if over {
            note(ui, role::SECONDARY.with_color(pal::BAD_TEXT), "More than the power plant makes: the lowest priority groups switch off when you deploy hardpoints. See Power & heat.");
        }
    });
}

// ---------------------------------------------------------------------------------------------
// Defence

/// Shields and armour against each damage type, and how fast the shields come back.
pub fn defence(ui: &mut Ui, f: &Figures) {
    widgets::cards(ui, 1, 300.0, |c| {
        c.add(|ui| match f.shield {
            Some(s) => shields_card(ui, f, &s),
            None => {
                card(ui, "Shields", |ui| {
                    note(ui, role::BODY.with_color(pal::DIM), "No shield generator fitted, or it's switched off.");
                });
            }
        });
        c.add(|ui| armour_card(ui, f));
    });
}

fn shields_card(ui: &mut Ui, f: &Figures, s: &Shield) {
    card(ui, "Shields", |ui| {
        let (strength, regen, broken) = (format!("{} MJ", widgets::grouped(s.strength, 0)), format!("{:.1} MJ/s", s.regen), format!("{:.1} MJ/s", s.broken_regen));
        widgets::figure_row(ui, &[Figure::new(&strength, "Strength"), Figure::new(&regen, "Regenerates"), Figure::new(&broken, "While broken")]);
        let mut parts = vec![format!("generator {} MJ", widgets::grouped(s.generator, 0))];
        if s.boosters > 0.0 {
            parts.push(format!("boosters {} MJ", widgets::grouped(s.boosters, 0)));
        }
        if s.addition > 0.0 {
            parts.push(format!("Guardian reinforcement {} MJ", widgets::grouped(s.addition, 0)));
        }
        if s.cells > 0.0 {
            parts.push(format!("and {} MJ of shield cells", widgets::grouped(s.cells, 0)));
        }
        note(ui, role::SECONDARY, &capitalise(&parts.join(" · ")));
        widgets::block_gap(ui);
        let sys = pips_text(f.setup.pips.sys);
        damage_table(ui, "plan-shield-types", &[
            ("Kinetic", s.res.kinetic, s.against(s.res.kinetic)),
            ("Thermal", s.res.thermal, s.against(s.res.thermal)),
            ("Explosive", s.res.explosive, s.against(s.res.explosive)),
            ("Absolute", 0.0, s.against(0.0)),
        ], &format!("MJ to break at {sys} systems pips"));
        widgets::block_gap(ui);
        let when = |t: Option<f64>| t.map_or_else(|| "never at these pips".to_string(), |t| format!("{t:.0} s"));
        note(ui, role::BODY, &format!("Half to full in {} · broken back to half in {}", when(s.recharge), when(s.recover)));
        footnote(ui, &format!("At {sys} systems pips: they harden the shields by {:.0} % on top of their resistances and refill the systems capacitor the shields regenerate from. Coming back from broken takes 16 seconds before it starts.", s.sys_res * 100.0));
    });
}

fn armour_card(ui: &mut Ui, f: &Figures) {
    card(ui, "Armour", |ui| {
        let (armour, hardness, kept) = (widgets::grouped(f.armour, 0), format!("{:.0}", f.hardness), format!("{:.0} %", f.module_protection * 100.0));
        let mut figures = vec![Figure::new(&armour, "Hull points"), Figure::new(&hardness, "Hardness")];
        if f.module_protection > 0.0 {
            figures.push(Figure::new(&kept, "Modules protected"));
        }
        widgets::figure_row(ui, &figures);
        widgets::block_gap(ui);
        let r = f.hull_res;
        let against = |res: f64| if res < 1.0 { f.armour / (1.0 - res) } else { f64::INFINITY };
        damage_table(ui, "plan-armour-types", &[
            ("Kinetic", r.kinetic, against(r.kinetic)),
            ("Thermal", r.thermal, against(r.thermal)),
            ("Explosive", r.explosive, against(r.explosive)),
            ("Caustic", r.caustic, against(r.caustic)),
            ("Absolute", 0.0, f.armour),
        ], "Damage to destroy the hull");
        widgets::block_gap(ui);
        note(ui, role::BODY, &format!("Hardness {:.0}: weapons that pierce less do less to the hull", f.hardness));
        if f.module_protection > 0.0 {
            note(ui, role::BODY, &format!("Module reinforcements take {:.0} % of the damage to modules, {} in all", f.module_protection * 100.0, widgets::grouped(f.module_armour, 0)));
        }
    });
}

/// Damage type, resistance, and what it takes of that type (`what` heads its column), as a table: a resistance below
/// zero, a weakness, in `BAD_TEXT` with its minus sign.
fn damage_table(ui: &mut Ui, id: &str, rows: &[(&str, f64, f64)], what: &str) {
    // The last column as wide as its heading, so the table fits the card of a narrow window's column.
    let head_w = widgets::th_width(ui, what);
    widgets::table(ui, id, |t| {
        t.vscroll(false)
            .column(widgets::flex_column(90.0))
            .column(Column::exact(84.0))
            .column(Column::exact((head_w + space::S8).ceil().max(96.0)))
            .header(HEAD_H, |mut h| {
                h.col(|ui| widgets::th(ui, "Damage"));
                h.col(|ui| widgets::right(ui, |ui| widgets::th(ui, "Resistance")));
                h.col(|ui| widgets::right(ui, |ui| widgets::th(ui, what)));
            })
            .body(|body| {
                body.rows(LINE_ROW_H, rows.len(), |mut row| {
                    let Some((name, res, total)) = rows.get(row.index()) else { return };
                    row.col(|ui| {
                        ui.label(*name);
                    });
                    row.col(|ui| {
                        widgets::td_num(ui, RichText::new(format!("{:.1} %", res * 100.0)).color(if *res < 0.0 { pal::BAD_TEXT } else { pal::TEXT }));
                    });
                    row.col(|ui| {
                        widgets::td_num(ui, if total.is_finite() { widgets::grouped(*total, 0) } else { "all of it".into() });
                    });
                });
            });
    });
}

fn capitalise(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

// ---------------------------------------------------------------------------------------------
// Weapons

/// Each weapon's damage, draw, heat, range and ammunition, what they come to together, and against a target (`target`:
/// what's typed to pick one; `chosen`: its name and figures; `options`: what can be picked). Returns a target picked,
/// and the name it was picked by.
pub fn weapons(ui: &mut Ui, f: &Figures, target: &mut String, chosen: Option<(&str, &Figures)>, options: &[Choice]) -> Option<(Pick, String)> {
    if f.weapons.is_empty() {
        card(ui, "Weapons", |ui| {
            note(ui, role::BODY.with_color(pal::DIM), "No weapons fitted.");
        });
        return None;
    }
    let sdps: f64 = f.weapons.iter().map(|w| w.sustained_dps).sum();
    let dps: f64 = f.weapons.iter().map(|w| w.dps).sum();
    let share = |pick: fn(&fitting::DamageDist) -> f64| f.weapons.iter().map(|w| w.sustained_dps * pick(&w.dist)).sum::<f64>();
    // Each damage type keeps the series colour of its place here, whichever of them the weapons deal.
    let parts = [
        (share(|d| d.kinetic), "Kinetic"),
        (share(|d| d.thermal), "Thermal"),
        (share(|d| d.explosive), "Explosive"),
        (share(|d| d.absolute), "Absolute"),
        (share(|d| d.caustic), "Caustic"),
    ];
    widgets::cards(ui, 2, 220.0, |c| {
        c.add(|ui| {
            card(ui, "Firepower", |ui| {
                let (over_time, clips) = (format!("{sdps:.1} DPS"), format!("{dps:.1} DPS"));
                widgets::figure_row(ui, &[Figure::new(&over_time, "Over time, reloads included"), Figure::new(&clips, "While the clips last")]);
                widgets::block_gap(ui);
                let pct = |v: f64| format!("{:.0} %", v / sdps.max(1e-9) * 100.0);
                let bars: Vec<charts::Share> = parts.iter().map(|(v, name)| charts::Share { name: (*name).into(), value: *v, detail: format!("{v:.1} DPS · {}", pct(*v)) }).collect();
                charts::share_bar(ui, "plan-firepower", &bars, false);
                ui.add_space(space::S4);
                let names: Vec<(usize, String)> = parts.iter().enumerate().filter(|(_, p)| p.0 > 0.0).map(|(i, (v, name))| (i, format!("{name} {}", pct(*v)))).collect();
                charts::legend(ui, &names.iter().map(|(i, n)| (*i, n.as_str())).collect::<Vec<_>>(), charts::Mark::Square);
            });
        });
        c.add(|ui| {
            card(ui, "Weapons capacitor", |ui| {
                let w = f.wep;
                let lasts = match w.time_to_empty {
                    Some(t) => format!("{t:.0} s"),
                    None => "Keeps up".into(),
                };
                widgets::figure_row(ui, &[Figure::new(&lasts, "All weapons firing")]);
                ui.spacing_mut().item_spacing.y = space::S4;
                note(ui, role::SECONDARY, &format!("{:.0} MJ, refilling {:.1} MJ/s at {} weapon pips; all firing draws {:.1} MJ/s", w.capacity, w.recharge, pips_text(f.setup.pips.wep), w.drain));
            });
        });
    });
    widgets::page_gap(ui);
    widgets::panel(ui, "Each weapon", "Damage over time, draw and heat while firing, range, and ammunition", |_| {}, |ui| {
        let rows = &f.weapons;
        // A narrow window keeps four columns: the range goes under the weapon, the heat under its draw.
        let narrow = ui.available_width() < 540.0;
        let columns: Vec<Column> = if narrow {
            vec![widgets::flex_column(120.0), Column::exact(48.0), Column::exact(58.0), Column::exact(108.0).clip(true)]
        } else {
            vec![widgets::flex_column(140.0), Column::exact(50.0), Column::exact(50.0), Column::exact(44.0), Column::exact(88.0), Column::exact(120.0).clip(true)]
        };
        let heads: &[&str] = if narrow { &["Weapon", "DPS", "Draw", "Ammunition"] } else { &["Weapon", "DPS", "Draw", "Heat", "Range", "Ammunition"] };
        widgets::table(ui, if narrow { "plan-weapons-narrow" } else { "plan-weapons" }, |t| {
            let mut t = t.vscroll(false);
            for c in columns {
                t = t.column(c);
            }
            t.header(HEAD_H, |mut h| {
                    for (i, t) in heads.iter().enumerate() {
                        // Every column but the weapon's holds numbers, against its right edge.
                        h.col(|ui| if i == 0 { widgets::th(ui, t) } else { widgets::right(ui, |ui| widgets::th(ui, t)) });
                    }
                })
                .body(|body| {
                    body.rows(ROW_H, rows.len(), |mut row| {
                        let Some(w) = rows.get(row.index()) else { return };
                        // Two lines against the cell's right edge: a figure over what it comes to.
                        let two = |ui: &mut Ui, top: String, under: String| -> Response { super::super::right_lines(ui, &[(role::BODY.tabular(), &top), (role::SECONDARY.tabular(), &under)]) };
                        let falls = if w.range <= 0.0 {
                            String::new()
                        } else if w.falloff < w.range {
                            format!("Full damage to {} m, then less and less to {} m", widgets::grouped(w.falloff, 0), widgets::grouped(w.range, 0))
                        } else {
                            format!("Full damage to {} m", widgets::grouped(w.range, 0))
                        };
                        row.col(|ui| {
                            let under = if narrow && w.range > 0.0 { format!("{} · {}\u{a0}m", w.dist.describe(), widgets::grouped(w.range, 0)) } else { w.dist.describe() };
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 1.0;
                                ui.add(Label::new(outfitting::display_name(&w.item)).truncate());
                                ui.add(Label::new(role::SECONDARY.text(under)).truncate());
                            })
                            .response
                            .on_hover_text(format!("{} · {}{}", outfitting::display_name(&w.item), outfitting::slot_display(&w.slot), if narrow && !falls.is_empty() { format!("\n{falls}") } else { String::new() }));
                        });
                        row.col(|ui| {
                            widgets::td_num(ui, format!("{:.1}", w.sustained_dps)).on_hover_text(format!("{:.1} while the clip lasts, {:.2} shots a second", w.dps, w.rate));
                        });
                        row.col(|ui| {
                            if narrow {
                                two(ui, format!("{:.2}", w.eps), format!("{:.1} heat", w.hps)).on_hover_text("Draw on the weapons capacitor, MJ a second, and heat a second, while firing");
                            } else {
                                widgets::td_num(ui, format!("{:.2}", w.eps));
                            }
                        });
                        if !narrow {
                            row.col(|ui| {
                                widgets::td_num(ui, format!("{:.1}", w.hps));
                            });
                            row.col(|ui| {
                                if w.range > 0.0 {
                                    two(ui, format!("{}\u{a0}m", widgets::grouped(w.range, 0)), format!("full to {}\u{a0}m", widgets::grouped(w.falloff, 0))).on_hover_text(falls.clone());
                                } else {
                                    widgets::td_num(ui, "—");
                                }
                            });
                        }
                        row.col(|ui| {
                            // Clip and reserve over how long they last firing and the reload; the whole of it on hover.
                            let reload = if w.reload > 0.0 { format!(" · {}\u{a0}reload", seconds(w.reload)) } else { String::new() };
                            let whole = format!("Clip {}, reserve {}{}{}", widgets::grouped(w.clip, 0), widgets::grouped(w.ammo, 0), w.time_to_empty.map(|t| format!(": {} of firing", widgets::duration(t.round() as i64))).unwrap_or_default(), if w.reload > 0.0 { format!(", reloading in {}", seconds(w.reload)) } else { String::new() });
                            let r = match w.time_to_empty {
                                Some(t) => two(ui, format!("{} + {}", widgets::grouped(w.clip, 0), widgets::grouped(w.ammo, 0)), format!("{}{reload}", widgets::duration(t.round() as i64))),
                                None if w.clip > 0.0 => two(ui, "Unlimited".into(), format!("clip {:.0}{reload}", w.clip)),
                                None => widgets::td_num(ui, "Unlimited"),
                            };
                            if w.clip > 0.0 {
                                r.on_hover_text(whole);
                            }
                        });
                    });
                });
        });
        footnote(ui, "DPS over time, reloads included; draw on the weapons capacitor in MJ a second and heat a second, while firing; the range it reaches and how far its damage stays full; clip and reserve, how long they last firing, and the reload.");
    });
    widgets::page_gap(ui);
    against_card(ui, f, target, chosen, options)
}

/// "45 s", "3m 05s".
fn span(secs: f64) -> String {
    if secs < 59.5 { format!("{secs:.0}\u{a0}s") } else { widgets::duration(secs.round() as i64) }
}

/// How long the weapons take to break a target's shields and destroy its hull: a ship as a shipyard sells it, a saved
/// build or one of the commander's (`options`, picked by typing in `text`; `chosen`: its name and figures). Returns the
/// name of one picked.
fn against_card(ui: &mut Ui, f: &Figures, text: &mut String, chosen: Option<(&str, &Figures)>, options: &[Choice]) -> Option<(Pick, String)> {
    let mut picked = None;
    card(ui, "Against a target", |ui| {
        note(ui, role::SECONDARY, "Pick a ship as a shipyard sells it, a saved build or one of yours: how long your weapons take to break its shields and destroy its hull.");
        ui.add_space(space::S4);
        let width = (ui.available_width() - 44.0).clamp(200.0, 380.0);
        let hint = chosen.map_or("A ship: Anaconda, Python, Federal Corvette…", |(label, _)| label);
        let done = ui
            .horizontal(|ui| {
                widgets::combobox_grouped(ui, "plan-target", text, hint, width, |typed| super::compare::rows(options, typed))
            })
            .inner;
        if let Some(c) = done.picked.and_then(|name| options.iter().find(|c| c.label == name)) {
            text.clear();
            picked = Some((c.pick.clone(), c.label.clone()));
        }
        let Some((label, t)) = chosen else { return };
        let a = fitting::against(&f.weapons, t.shield.as_ref(), t.armour, &t.hull_res, t.hardness);
        widgets::block_gap(ui);
        ui.label(role::PANEL_TITLE.text(label));
        let shields = match (t.shield, a.shield_secs) {
            (None, _) => "None".to_string(),
            (Some(s), Some(secs)) => format!("{} MJ, broken in {}", widgets::grouped(s.strength, 0), span(secs)),
            (Some(s), None) => format!("{} MJ, nothing gets through", widgets::grouped(s.strength, 0)),
        };
        let hull = match a.hull_secs {
            Some(secs) => format!("{}, then destroyed in {}", widgets::grouped(t.armour, 0), span(secs)),
            None => format!("{}, nothing gets through", widgets::grouped(t.armour, 0)),
        };
        let total = match (t.shield.is_some(), a.shield_secs, a.hull_secs) {
            (false, _, Some(h)) => Some(h),
            (true, Some(s), Some(h)) => Some(s + h),
            _ => None,
        };
        facts(ui, &[
            ("Shields", shields),
            ("On its shields", format!("{:.1} damage a second", a.shield_dps)),
            ("Hull", hull),
            ("On its hull", format!("{:.1} a second, hardness {:.0}", a.hull_dps, t.hardness)),
            ("In all", total.map_or_else(|| "Never, with these weapons".to_string(), span)),
        ]);
        let capacitor = match f.wep.time_to_empty {
            Some(secs) => format!(" Your weapons capacitor lasts {} at {} weapon pips: past that, weapons that draw on it fire slower.", span(secs), pips_text(f.setup.pips.wep)),
            None => String::new(),
        };
        // Weapons whose ammunition runs out before the end stop then, and the sums count that: say which.
        let end = total.unwrap_or(f64::INFINITY);
        let mut dry: Vec<String> = Vec::new();
        for w in &f.weapons {
            if let Some(t) = w.time_to_empty.filter(|t| *t < end) {
                let line = format!("{} after {}", outfitting::display_name(&w.item), span(t));
                if !dry.contains(&line) {
                    dry.push(line);
                }
            }
        }
        let ammo = if dry.is_empty() { String::new() } else { format!(" Out of ammunition first, and stopped from then: {}.", dry.join(", ")) };
        footnote(ui, &format!("Every weapon firing and hitting at full damage, reloads included, until its ammunition runs out, against its resistances and two systems pips; its shields don't regenerate meanwhile, and shield cells aren't counted.{ammo}{capacitor}"));
    });
    picked
}

// ---------------------------------------------------------------------------------------------
// Power and heat

/// A change to a module's power: its priority group or whether it's on.
pub enum PowerEdit {
    Priority(String, u8),
    On(String, bool),
    HatchPriority(u8),
    Hatch(bool),
}

/// Power by priority group, and every module's draw, group and switch; then heat. Returns a change made.
pub fn power(ui: &mut Ui, plan: &Plan, f: &Figures) -> Option<PowerEdit> {
    let mut edit = None;
    let plant = f.power_generated.max(0.01);
    let intro = format!("The power plant makes {:.1} MW. When the ship draws more, the highest-numbered groups switch off first, so give what you can't lose a low number. Each group counts what it and the groups before it draw.", f.power_generated);
    widgets::panel(ui, "Power by priority", &intro, |_| {}, |ui| {
        // One row a group: its number, what it and the groups before draw deployed as a meter of the plant's output
        // (neutral until it comes close), and the figures retracted and deployed.
        widgets::table(ui, "plan-power-groups", |t| {
            t.vscroll(false)
                .column(Column::exact(56.0))
                .column(widgets::flex_column(80.0))
                .column(Column::exact(90.0))
                .column(Column::exact(90.0))
                .header(HEAD_H, |mut h| {
                    h.col(|ui| widgets::th(ui, "Group"));
                    h.col(|ui| widgets::th(ui, "Of the plant, deployed"));
                    h.col(|ui| widgets::right(ui, |ui| widgets::th(ui, "Retracted")));
                    h.col(|ui| widgets::right(ui, |ui| widgets::th(ui, "Deployed")));
                })
                .body(|body| {
                    body.rows(LINE_ROW_H, f.power_groups.len(), |mut row| {
                        let i = row.index();
                        let Some(g) = f.power_groups.get(i) else { return };
                        let over = g.deployed > f.power_generated + 1e-9;
                        let fill = if over { pal::BAD } else if g.deployed / plant > 0.9 { pal::WARN } else { widgets::neutral() };
                        row.col(|ui| {
                            ui.label(format!("{}", i + 1));
                        });
                        row.col(|ui| {
                            // The share in words beside the meter: its colour says it's close or over, the figure how far.
                            let word = if over { " · over" } else if g.deployed / plant > 0.9 { " · near the limit" } else { "" };
                            let pct = format!("{:.0} %{word}", g.deployed / plant * 100.0);
                            widgets::bar(ui, (g.deployed / plant).min(1.0) as f32, fill, 6.0, Some(&pct));
                        });
                        row.col(|ui| {
                            widgets::td_num(ui, format!("{:.1}\u{a0}MW", g.retracted));
                        });
                        row.col(|ui| {
                            // Past what the plant makes: the callout under the table says which groups switch off.
                            widgets::td_num(ui, RichText::new(format!("{:.1}\u{a0}MW", g.deployed)).color(if over { pal::BAD_TEXT } else { pal::TEXT }));
                        });
                    });
                });
        });
        if f.power_deployed > f.power_generated + 1e-9 {
            let first_off = f.power_groups.iter().position(|g| g.deployed > f.power_generated + 1e-9).map_or(5, |i| i + 1);
            widgets::block_gap(ui);
            widgets::callout(ui, Tone::Danger, "Deployed, the ship draws more than the plant makes:", &format!("groups {first_off} to 5 switch off."), "");
        }
    });
    widgets::page_gap(ui);
    widgets::panel(ui, "Modules", "What each draws, its priority group, and whether it's on", |_| {}, |ui| {
        let lives: Vec<(String, String, f64, u8, bool)> = std::iter::once(("CargoHatch".to_string(), "Cargo hatch".to_string(), 0.6, plan.hatch_priority, plan.hatch))
            .chain(plan.fitted.iter().filter_map(|m| {
                let l = fitting::Live::of(m)?;
                let power = l.get("power");
                (power > 0.0).then(|| (m.slot.clone(), outfitting::display_name(&m.item), power, m.priority, m.on))
            }))
            .collect();
        widgets::table(ui, "plan-power", |t| {
            t.vscroll(false)
                // The module's name gives way first (it truncates): the table fits a narrow window's column.
                .column(widgets::flex_column(96.0))
                .column(Column::exact(60.0))
                .column(Column::exact(136.0))
                .column(Column::exact(58.0))
                .header(HEAD_H, |mut h| {
                    h.col(|ui| widgets::th(ui, "Module"));
                    h.col(|ui| widgets::right(ui, |ui| widgets::th(ui, "MW")));
                    // Set off from the figures before them.
                    h.col(|ui| {
                        ui.add_space(space::S16);
                        widgets::th(ui, "Group");
                    });
                    h.col(|ui| widgets::th(ui, "On"));
                })
                .body(|body| {
                    body.rows(ROW_H, lives.len(), |mut row| {
                        let Some((slot, name, power, priority, on)) = lives.get(row.index()) else { return };
                        row.col(|ui| {
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 1.0;
                                // Off: `DIM`, with its switch saying so beside it.
                                ui.add(Label::new(if *on { role::BODY.text(name) } else { role::BODY.with_color(pal::DIM).text(name) }).truncate());
                                ui.add(Label::new(role::SECONDARY.text(outfitting::slot_display(slot))).truncate());
                            });
                        });
                        row.col(|ui| {
                            widgets::td_num(ui, format!("{power:.2}"));
                        });
                        row.col(|ui| {
                            ui.add_space(space::S16);
                            let mut g = u32::from(*priority) + 1;
                            if widgets::stepper(ui, &mut g, 1..=5) {
                                let p = (g.clamp(1, 5) - 1) as u8;
                                edit = Some(if slot == "CargoHatch" { PowerEdit::HatchPriority(p) } else { PowerEdit::Priority(slot.clone(), p) });
                            }
                        });
                        row.col(|ui| {
                            // Core modules stay on: a ship without them doesn't fly.
                            if outfitting::slot_kind(slot) == outfitting::SlotKind::Core {
                                ui.label(role::BODY.with_color(pal::DIM).text("Always")).on_hover_text("Core modules stay on");
                                return;
                            }
                            let mut v = *on;
                            if widgets::switch(ui, &mut v).changed() {
                                edit = Some(if slot == "CargoHatch" { PowerEdit::Hatch(v) } else { PowerEdit::On(slot.clone(), v) });
                            }
                        });
                    });
                });
        });
    });
    widgets::page_gap(ui);
    heat_card(ui, f);
    edit
}

fn heat_card(ui: &mut Ui, f: &Figures) {
    let h = f.heat;
    card(ui, "Heat", |ui| {
        let holds = format!("{:.0}", h.capacity);
        widgets::figure_row(ui, &[Figure::new(&holds, "What the ship holds")]);
        ui.spacing_mut().item_spacing.y = space::S4;
        widgets::block_gap(ui);
        let share = |x: f64| if h.capacity > 0.0 { format!(", {:.1} % of what it holds", x / h.capacity * 100.0) } else { String::new() };
        let mut lines = vec![format!("The power plant makes {:.1} heat a second retracted, {:.1} deployed (what's drawn × its heat efficiency)", h.plant_retracted, h.plant_deployed)];
        if h.weapons > 0.0 {
            lines.push(format!("Every weapon firing adds {:.1} a second{}", h.weapons, share(h.weapons)));
        }
        if h.cell > 0.0 {
            lines.push(format!("A shield cell adds {:.0} at once{}", h.cell, share(h.cell)));
        }
        if h.sinks > 0 {
            lines.push(format!("{} heat sinks to vent it", h.sinks));
        }
        for l in lines {
            note(ui, role::BODY, &l);
        }
        footnote(ui, "How fast a hull sheds heat isn't in this data, so the heat level over time and the time to overheat aren't worked out.");
    });
}

// ---------------------------------------------------------------------------------------------
// Travel

/// Jump range with what's carried, speed and turning by pips, mass.
pub fn travel(ui: &mut Ui, f: &Figures) {
    widgets::cards(ui, 2, 240.0, |c| {
        c.add(|ui| {
            card(ui, "Jump range", |ui| {
                let range = format!("{:.2} ly", f.range_carrying);
                widgets::figure_row(ui, &[Figure::new(&range, "With what's carried")]);
                ui.spacing_mut().item_spacing.y = space::S4;
                note(ui, role::SECONDARY, &format!("With {} t of cargo and {:.1} t of fuel", widgets::grouped(f.setup.cargo.min(f.cargo), 0), f.setup.fuel.unwrap_or(f.fuel).min(f.fuel)));
                widgets::block_gap(ui);
                facts(ui, &[
                    ("The game's maximum", format!("{:.2} ly", f.max_range)),
                    ("Full tank, empty hold", format!("{:.2} ly", f.full_tank_range)),
                    ("Full tank, full hold", format!("{:.2} ly", f.laden_range)),
                    ("On one tank", format!("{} ly", widgets::grouped(f.total_range, 0))),
                    ("Fuel a jump, at most", format!("{:.2} t", f.max_fuel_per_jump)),
                ]);
                // One jump boosted: a neutron star's or white dwarf's cone supercharges the drive, FSD injection
                // (synthesis) boosts it; each multiplies the drive's own range with what's carried. A Guardian FSD
                // booster's light years are added after, the lower of the two ways the game may count them.
                if f.range_carrying > 0.0 {
                    let own = (f.range_carrying - f.booster).max(0.0);
                    let boosted = |k: f64| format!("{:.2} ly", own * k + f.booster);
                    let times = |k: f64| if k.fract() == 0.0 { format!("{k:.0}") } else { format!("{k}") };
                    let neutron = format!("Neutron star, ×{}", times(f.neutron_boost));
                    let white = f.white_dwarf_boost.map(|k| format!("White dwarf, ×{}", times(k)));
                    let mut rows: Vec<(&str, String)> = vec![(neutron.as_str(), boosted(f.neutron_boost))];
                    if let Some(w) = &white {
                        rows.push((w.as_str(), boosted(f.white_dwarf_boost.unwrap_or(1.0))));
                    }
                    rows.extend([("Basic FSD injection, +25\u{a0}%", boosted(1.25)), ("Standard, +50\u{a0}%", boosted(1.5)), ("Premium, +100\u{a0}%", boosted(2.0))]);
                    widgets::block_gap(ui);
                    widgets::th(ui, "One jump boosted");
                    facts(ui, &rows);
                    let mut notes = Vec::new();
                    if f.booster > 0.0 {
                        notes.push(format!("The Guardian FSD booster's {:.2} ly are added after the boost, not multiplied with the drive's range: the lower reading, as it isn't settled here whether the game boosts them too.", f.booster));
                    }
                    if white.is_none() {
                        notes.push("How far a white dwarf supercharges this drive isn't known here.".to_string());
                    }
                    if !notes.is_empty() {
                        footnote(ui, &notes.join(" "));
                    }
                }
            });
        });
        c.add(|ui| {
            card(ui, "Speed", |ui| {
                let eng = f.setup.pips.eng;
                let at = |p: f64| {
                    let lo = f.speed_by_pips[p.floor().clamp(0.0, 4.0) as usize];
                    let hi = f.speed_by_pips[p.ceil().clamp(0.0, 4.0) as usize];
                    lo + (hi - lo) * p.fract()
                };
                let speed = if f.speed > 0.0 { format!("{:.0} m/s", at(eng)) } else { "Too heavy".into() };
                widgets::figure_row(ui, &[Figure::new(&speed, "Top speed")]);
                ui.spacing_mut().item_spacing.y = space::S4;
                note(ui, role::SECONDARY, &format!("At {} engine pips, with what's carried", pips_text(eng)));
                widgets::block_gap(ui);
                // Its top speed at each number of engine pips, the pips across: narrow columns, so all five fit a card
                // as narrow as a row of cards makes it (at 1,000 pt a floor of 30 pushed the card 6 pt past its column;
                // three digits need 24).
                let each = ((ui.available_width() - 44.0) / 5.0 - ui.spacing().item_spacing.x).clamp(24.0, 44.0);
                widgets::table(ui, "plan-speed-pips", |t| {
                    let mut t = t.vscroll(false).column(widgets::flex_column(36.0));
                    for _ in 0..5 {
                        t = t.column(Column::exact(each));
                    }
                    t.header(HEAD_H, |mut h| {
                        h.col(|ui| widgets::th(ui, "Pips"));
                        for p in 0..5 {
                            h.col(|ui| widgets::right(ui, |ui| widgets::th(ui, &p.to_string())));
                        }
                    })
                    .body(|mut body| {
                        body.row(LINE_ROW_H, |mut row| {
                            row.col(|ui| {
                                ui.label(role::BODY.with_color(pal::DIM).text("m/s"));
                            });
                            for s in f.speed_by_pips {
                                row.col(|ui| {
                                    widgets::td_num(ui, format!("{s:.0}"));
                                });
                            }
                        });
                    });
                });
                widgets::block_gap(ui);
                note(ui, role::BODY, &boost_line(f, f.speed_by_pips[4], f.boost_carrying));
                note(ui, role::BODY, &format!("Turns: pitch {:.1}°/s, yaw {:.1}°/s, roll {:.1}°/s", f.pitch, f.yaw, f.roll));
            });
        });
        c.add(|ui| {
            card(ui, "Mass and hold", |ui| {
                let mass = format!("{} t", widgets::grouped(f.unladen_mass, 1));
                widgets::figure_row(ui, &[Figure::new(&mass, "Unladen")]);
                ui.spacing_mut().item_spacing.y = space::S4;
                note(ui, role::SECONDARY, "Hull and modules, no fuel or cargo");
                widgets::block_gap(ui);
                facts(ui, &[
                    ("The hull alone", format!("{} t", widgets::grouped(f.hull_mass, 1))),
                    ("Laden, full tank and hold", format!("{} t", widgets::grouped(f.unladen_mass + f.fuel + f.cargo, 1))),
                    ("Cargo", format!("{} t", widgets::grouped(f.cargo, 0))),
                    ("Fuel", format!("{:.0} t", f.fuel)),
                    ("Passengers", format!("{:.0}", f.passengers)),
                    ("Crew seats", format!("{}", f.crew)),
                    ("Mass lock factor", format!("{:.0}", f.masslock)),
                ]);
            });
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A change keeps its sign, which the tile turns into its arrow, and is grouped: "-0.25 ly", "+1,190 MJ".
    #[test]
    fn a_change_keeps_its_sign() {
        assert_eq!(diff(19.39, Some(19.64), 2, true, " ly"), Some(("-0.25 ly".to_string(), false)));
        assert_eq!(diff(2_380.0, Some(1_190.0), 0, true, " MJ"), Some(("+1,190 MJ".to_string(), true)));
        assert_eq!(diff(5.0, Some(5.0), 0, true, ""), None);
    }
}
