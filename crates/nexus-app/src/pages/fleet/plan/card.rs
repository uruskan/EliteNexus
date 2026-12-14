//! The card beside Plan a loadout's map. With a part picked: its kind, mount, size and rating as buttons that say what
//! each gains or costs, every module that fits behind a search, and its engineering as plain picks. With none: what
//! changed, the core modules all at once, the materials. Or what to buy, or the name to save under.
//!
//! Pointing at a choice sets `PlanUi::hover` to the plan it would make: the strip under the map shows what it would do.

use super::map::ARMOUR;
use super::panels::Panel;
use super::{exact_figures, engineers_line, figure_line, kind_name, slot_label, PlanOut, PlanUi, Side, NAME};
use crate::theme::{pal, role, space};
use crate::widgets::{self, short_credits, Tone};
use egui::{Align, Color32, Label, Layout, Rect, Ui, Vec2};
use egui_phosphor::regular as icon;
use nexus_data::fitting::{self, Figures, Fitted, Goal, Hull, Live, ModuleData, Plan, Setup, SlotDef};
use nexus_data::outfitting::{self, SlotKind};
use nexus_model::GameState;
use rustc_hash::FxHashMap;

/// What a choice gains or costs, as its button says it ("+26.9 ly"), and whether that's for the better.
pub type Gain = Option<(String, bool)>;

/// The gains of the choices on show, worked out once for a plan and its pips: each takes the whole build's sums.
#[derive(Default)]
pub struct Gains {
    of: Option<(Plan, Setup)>,
    now: Option<Figures>,
    known: FxHashMap<String, Gain>,
    /// The figures of other plans gains are measured from (a module without its engineering), by key.
    bases: FxHashMap<String, Option<Figures>>,
}

impl Gains {
    /// Forgets what it knows when the plan or the pips changed.
    pub fn follow(&mut self, plan: &Plan, setup: &Setup, figures: &Figures) {
        if self.of.as_ref().is_none_or(|(p, s)| p != plan || s != setup) {
            self.of = Some((plan.clone(), *setup));
            self.now = Some(figures.clone());
            self.known.clear();
            self.bases.clear();
        }
    }

    /// What `make`'s plan gains over the plan as it is, for a module of `grp`. `key` names the choice.
    fn gain(&mut self, key: &str, grp: &str, make: impl FnOnce() -> Plan) -> Gain {
        if let Some(g) = self.known.get(key) {
            return g.clone();
        }
        let setup = self.of.as_ref().map(|(_, s)| *s).unwrap_or_default();
        let g = self.now.as_ref().zip(fitting::figures_with(&make(), &setup)).and_then(|(a, b)| headline(grp, a, &b));
        self.known.insert(key.to_string(), g.clone());
        g
    }

    /// What `make`'s plan gains over `base`'s (named by `base_key`).
    fn gain_over(&mut self, key: &str, grp: &str, base_key: &str, base: impl FnOnce() -> Plan, make: impl FnOnce() -> Plan) -> Gain {
        if let Some(g) = self.known.get(key) {
            return g.clone();
        }
        let setup = self.of.as_ref().map(|(_, s)| *s).unwrap_or_default();
        let from = self.bases.entry(base_key.to_string()).or_insert_with(|| fitting::figures_with(&base(), &setup)).clone();
        let g = from.zip(fitting::figures_with(&make(), &setup)).and_then(|(a, b)| headline(grp, &a, &b));
        self.known.insert(key.to_string(), g.clone());
        g
    }
}

/// The one change worth a button's line: the figure this kind of module is for, else the first that moves, the mass
/// last.
pub fn headline(grp: &str, a: &Figures, b: &Figures) -> Gain {
    let dps = |f: &Figures| f.weapons.iter().map(|w| w.sustained_dps).sum::<f64>();
    let shield = |f: &Figures| f.shield.map_or(0.0, |s| s.strength);
    // (key, before, after, decimals, unit, more is better)
    let all = [
        ("range", a.max_range, b.max_range, 1, " ly", true),
        ("speed", a.speed, b.speed, 0, " m/s", true),
        ("shield", shield(a), shield(b), 0, " MJ", true),
        ("armour", a.armour, b.armour, 0, " armour", true),
        ("pgen", a.power_generated, b.power_generated, 1, " MW", true),
        ("dps", dps(a), dps(b), 1, " DPS", true),
        ("cargo", a.cargo, b.cargo, 0, " t cargo", true),
        ("fuel", a.fuel, b.fuel, 0, " t fuel", true),
        ("wep", a.wep.recharge, b.wep.recharge, 1, " MJ/s weapons", true),
        ("boost", a.boost, b.boost, 0, " m/s boost", true),
        ("draw", a.power_deployed, b.power_deployed, 2, " MW drawn", false),
        ("mass", a.unladen_mass, b.unladen_mass, 1, " t", false),
    ];
    let want = match grp {
        "fsd" | "gfsb" => "range",
        "t" => "speed",
        "pp" => "pgen",
        "pd" => "wep",
        "sg" | "bsg" | "psg" | "sb" | "gsrp" => "shield",
        "hr" | "ghrp" | "mahr" | "bh" => "armour",
        "cr" => "cargo",
        "ft" => "fuel",
        _ => "dps",
    };
    let moved = |c: &&(&str, f64, f64, usize, &str, bool)| (c.2 - c.1).is_finite() && (c.2 - c.1).abs() >= 0.5 * 10f64.powi(-(c.3 as i32));
    let pick = all.iter().filter(moved).find(|c| c.0 == want).or_else(|| all.iter().find(moved))?;
    let d = pick.2 - pick.1;
    Some((format!("{}{}{}", if d > 0.0 { "+" } else { "\u{2212}" }, widgets::grouped(d.abs(), pick.3), pick.4), (d > 0.0) == pick.5))
}

/// A gain as a button's line and its colour; none: `nothing`, in `DIM`.
fn say(g: &Gain, nothing: &'static str) -> (String, Color32) {
    match g {
        Some((text, good)) => (text.clone(), if *good { pal::GOOD } else { pal::BAD_TEXT }),
        None => (nothing.to_string(), pal::DIM),
    }
}

/// `plan` with `item` in `slot` (none: empty). The module the plan started with comes back as it was there,
/// engineering and all. Another keeps the engineering planned for the one it replaces only where the game offers that
/// blueprint, at that grade, for it (another size or rating of the same drive, say), and the experimental effect only
/// where it takes that effect; the values typed for the old one go. Otherwise it comes plain.
/// A module of a kind the ship takes one of (`fitting::ONE_PER_SHIP`: a shield generator, a fuel scoop...) that another
/// slot holds already leaves the plan as it is: the picker never offers one.
pub fn with_module(start: Option<&Plan>, plan: &Plan, slot: &str, item: Option<&str>) -> Plan {
    let mut p = plan.clone();
    if item.is_some_and(|i| kind_elsewhere(plan, slot, i).is_some()) {
        return p;
    }
    let was = start.and_then(|b| b.module_in(slot)).filter(|w| item == Some(w.item.as_str())).cloned();
    match (was, item) {
        (Some(w), _) => p.put(w),
        (None, Some(item)) => {
            let goal = plan.module_in(slot).and_then(|f| f.goal.clone()).filter(|g| nexus_data::engineering::blueprints_for_module(item).iter().any(|b| b.merc_module.is_none() && b.is(&g.blueprint) && g.grade >= b.min_grade() && g.grade <= b.max_grade()));
            let mut f = Fitted::new(slot, item);
            f.goal = goal.map(|g| {
                let experimental = g.experimental.filter(|x| nexus_data::engineering::experimentals_for(item).iter().any(|e| e.symbol == *x));
                Goal { exact: Vec::new(), experimental, ..g }
            });
            p.put(f);
        }
        (None, None) => p.set(slot, None),
    }
    p
}

/// `plan` with `goal` planned for the module in `slot`.
fn with_goal(plan: &Plan, slot: &str, goal: Option<Goal>) -> Plan {
    let mut p = plan.clone();
    if slot == ARMOUR {
        p.bulkheads_goal = goal;
    } else if let Some(f) = p.fitted.iter_mut().find(|f| f.slot.eq_ignore_ascii_case(slot)) {
        f.goal = goal;
    }
    p
}

/// `plan` with other bulkheads: the ones it started with come back as they were there, others plain.
fn with_bulkheads(start: Option<&Plan>, plan: &Plan, symbol: &str) -> Plan {
    let mut p = plan.clone();
    p.bulkheads = symbol.to_string();
    match start.filter(|s| s.bulkheads == symbol) {
        Some(s) => {
            p.bulkheads_engineered = s.bulkheads_engineered.clone();
            p.bulkheads_engineering = s.bulkheads_engineering.clone();
            p.bulkheads_goal = s.bulkheads_goal.clone();
        }
        None => {
            p.bulkheads_engineered.clear();
            p.bulkheads_engineering = None;
            p.bulkheads_goal = None;
        }
    }
    p
}

/// The core slots' modules all of one rating (`'D'`: the lightest the game sells; `'A'`: the best), each of its slot's
/// own size and of the kind in it now; the fuel tank stays. None: every core module as the plan started.
pub fn with_core(start: Option<&Plan>, hull: &Hull, plan: &Plan, rating: Option<char>) -> Plan {
    let mut p = plan.clone();
    for s in hull.slots.iter().filter(|s| s.kind == SlotKind::Core) {
        let Some(rating) = rating else {
            match start.and_then(|b| b.module_in(&s.name)) {
                Some(w) => p.put(w.clone()),
                None => p.set(&s.name, None),
            }
            continue;
        };
        let Some(now) = plan.module_in(&s.name).and_then(|f| fitting::module(&f.item)) else { continue };
        if now.grp == "ft" {
            continue;
        }
        let kind = kind_name(now);
        if let Some(m) = hull.fits(s).into_iter().find(|m| m.class == s.size && m.rating == rating && kind_name(m) == kind)
            && m.symbol != now.symbol
        {
            p = with_module(start, &p, &s.name, Some(&m.symbol));
        }
    }
    p
}

/// The card's top: `title` over `sub`, and a close mark at the right when `close`. True when it's clicked.
fn head(ui: &mut Ui, title: &str, sub: &str, close: Option<&str>) -> bool {
    let mut closed = false;
    ui.horizontal(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
            if let Some(tip) = close {
                closed = widgets::icon_button(ui, icon::X, tip).clicked();
            }
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.add(Label::new(role::PANEL_TITLE.paragraph(title)).wrap());
                if !sub.is_empty() {
                    ui.add(Label::new(role::SECONDARY.paragraph(sub)).wrap());
                }
            });
        });
    });
    ui.add_space(space::S4);
    closed
}

/// A small heading over a group of choices, with `right` at its right end.
fn caption(ui: &mut Ui, text: &str, right: impl FnOnce(&mut Ui)) {
    ui.add_space(space::S8);
    ui.horizontal(|ui| {
        ui.label(role::LABEL.text(text));
        ui.with_layout(Layout::right_to_left(Align::Center), right);
    });
}

/// Draws the card in `rect`. Returns what a click asks the Fleet page for.
#[allow(clippy::too_many_arguments)]
pub fn show(ui: &mut Ui, rect: Rect, gs: &GameState, st: &mut PlanUi, hull: &'static Hull, plan: &Plan, figures: &Figures, marks: &Plan, marks_label: &str, rolls: [u32; 5]) -> Option<PlanOut> {
    let mut out = None;
    let pad = if rect.width() < 340.0 { space::S16 } else { space::CARD_PAD };
    ui.painter().rect_filled(rect, crate::theme::corner::CARD, pal::CARD);
    let inner = rect.shrink(pad);
    crate::layout_dump::frame(ui, "card", rect, inner);
    st.gains.follow(plan, &st.setup, figures);
    let part = st.open.clone().filter(|_| st.side == Side::Changes);
    // "Same on the others" stays at the card's foot, whatever is scrolled.
    let like = part.as_deref().map(|slot| others_like(plan, slot)).unwrap_or_default();
    let foot_h = if like.is_empty() { 0.0 } else { 30.0 + space::S12 };
    let body = Rect::from_min_max(inner.min, egui::pos2(inner.right(), inner.bottom() - foot_h));
    let key = match (&st.side, &part) {
        (Side::Buy, _) => "buy".to_string(),
        (Side::Save, _) => "save".to_string(),
        (_, Some(p)) => p.clone(),
        (_, None) => "changes".to_string(),
    };
    // The card comes in from the right when it opens on something else; a pick inside it leaves it still.
    let t = ui.ctx().animate_bool_with_time(ui.id().with(("plan-card", &key)), true, 0.18);
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(body.translate(Vec2::new((1.0 - t) * 18.0, 0.0))).layout(Layout::top_down(Align::Min)));
    child.set_clip_rect(rect.intersect(ui.clip_rect()));
    child.multiply_opacity(t);
    // The slot whose module card is shown (it says itself when it's one of two of a kind).
    let shown_slot = part.clone().filter(|p| p != ARMOUR);
    let shown = egui::ScrollArea::vertical().id_salt(("plan-card", &key)).auto_shrink([false, false]).show(&mut child, |ui| {
        ui.set_width(ui.available_width());
        out = match (&st.side, part.as_deref()) {
            (Side::Buy, _) => buy(ui, st, hull, plan, rolls),
            (Side::Save, _) => {
                save(ui, gs, st, hull, plan);
                None
            }
            (_, Some(ARMOUR)) => {
                armour(ui, gs, st, hull, plan, rolls);
                None
            }
            (_, Some(slot)) => match hull.slot(slot) {
                Some(s) => module(ui, gs, st, hull, plan, s, rolls),
                None => {
                    st.open = None;
                    None
                }
            },
            (_, None) => {
                changes(ui, gs, st, hull, plan, marks, marks_label, rolls);
                None
            }
        };
        // Modules this version has no figures for, whatever the card shows: the sums leave them out.
        if !figures.unknown.is_empty() {
            ui.add_space(space::S12);
            let names: Vec<String> = figures.unknown.iter().map(|s| outfitting::display_name(s)).collect();
            widgets::callout(ui, Tone::Warn, &format!("No figures for {}:", names.join(", ")), "newer than this version's data, so their mass, power and the rest aren't counted. Their engineering can still be planned, for its materials.", "");
        }
        // Two of a kind the game fits one of, as a build was saved or pasted: both stay, said plainly (at the top of
        // either one's own card).
        let open = |f: &Fitted| shown_slot.as_deref().is_some_and(|s| f.slot.eq_ignore_ascii_case(s));
        for (first, second) in doubled(plan).into_iter().filter(|(a, b)| !open(a) && !open(b)) {
            ui.add_space(space::S12);
            doubled_callout(ui, hull, plan, first, second);
        }
    });
    // How tall it all came to, for the narrow layout, where the card is as tall as its content.
    st.card_h = shown.content_size.y + 2.0 * pad + foot_h;
    if let (Some(slot), false) = (part.as_deref(), like.is_empty())
        && let Some(goal) = goal_in(plan, slot)
    {
        let foot = Rect::from_min_max(egui::pos2(inner.left(), inner.bottom() - 30.0), inner.max);
        ui.painter().hline(rect.x_range(), foot.top() - space::S12 / 2.0 - 3.0, egui::Stroke::new(1.0, pal::CARD_HI));
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(foot).layout(Layout::left_to_right(Align::Center)));
        let kind = plan.module_in(slot).and_then(|f| fitting::module(&f.item)).map(|m| kind_name(m).to_lowercase()).unwrap_or_default();
        let n = like.len();
        // "Same on the other hull reinforcement package", "Same on the other 3 …s"; short, "Same on the other one".
        let long = if n == 1 { format!("Same on the other {kind}") } else { format!("Same on the other {n} {kind}s") };
        let short = if n == 1 { "Same on the other one".to_string() } else { format!("Same on the other {n}") };
        let text = if !kind.is_empty() && ui.painter().layout_no_wrap(long.clone(), role::BODY.font(), pal::TEXT).size().x + 30.0 <= foot.width() { long } else { short };
        let r = widgets::button(&mut ui, &text).on_hover_text("Plans this blueprint, grade, roll and experimental effect for the other modules of this kind too. Values typed in for this one aren't copied.");
        let all = || {
            let mut p = plan.clone();
            let shared = Goal { exact: Vec::new(), ..goal.clone() };
            for f in p.fitted.iter_mut().filter(|f| like.contains(&f.slot)) {
                f.goal = Some(shared.clone());
            }
            p
        };
        if r.hovered() {
            st.hover = Some(all());
            st.also = like.clone();
        }
        if r.clicked() {
            st.commit(all());
            widgets::toast(ui.ctx(), format!("Planned on {} modules", n + 1));
        }
    }
    out
}

/// `plan` with the part `slot` as it was in `start`, the plan's start: "Put it back".
pub fn put_back(start: &Plan, plan: &Plan, slot: &str) -> Plan {
    let mut p = plan.clone();
    if slot == ARMOUR {
        p.bulkheads = start.bulkheads.clone();
        p.bulkheads_engineered = start.bulkheads_engineered.clone();
        p.bulkheads_engineering = start.bulkheads_engineering.clone();
        p.bulkheads_goal = start.bulkheads_goal.clone();
    } else {
        match start.module_in(slot) {
            Some(w) => p.put(w.clone()),
            None => p.set(slot, None),
        }
    }
    p
}

/// The engineering planned for the part `slot`.
fn goal_in<'a>(plan: &'a Plan, slot: &str) -> Option<&'a Goal> {
    if slot == ARMOUR { plan.bulkheads_goal.as_ref() } else { plan.module_in(slot).and_then(|f| f.goal.as_ref()) }
}

/// The slots of the other modules of the kind in `slot` that its planned engineering could go on and isn't on yet.
fn others_like(plan: &Plan, slot: &str) -> Vec<String> {
    let Some(f) = plan.module_in(slot) else { return Vec::new() };
    let (Some(m), Some(goal)) = (fitting::module(&f.item), f.goal.as_ref()) else { return Vec::new() };
    let shared = Goal { exact: Vec::new(), ..goal.clone() };
    plan.fitted
        .iter()
        .filter(|o| !o.slot.eq_ignore_ascii_case(slot))
        .filter(|o| fitting::module(&o.item).is_some_and(|x| x.grp == m.grp))
        .filter(|o| nexus_data::engineering::blueprint_for(&o.item, &goal.blueprint).is_some_and(|b| goal.grade <= b.max_grade()))
        .filter(|o| o.goal.as_ref() != Some(&shared))
        .map(|o| o.slot.clone())
        .collect()
}

/// The kind a ship takes one of that the module in `f` is, if it is one.
fn one_kind(f: &Fitted) -> Option<&'static [&'static str]> {
    fitting::module(&f.item).and_then(fitting::one_per_ship)
}

/// The module in a slot other than `slot` of the kind `item` is, where that's a kind a ship takes one of and `slot`
/// doesn't hold one of it already: a slot of a build saved with two still changes within its kind.
fn kind_elsewhere<'a>(plan: &'a Plan, slot: &str, item: &str) -> Option<&'a Fitted> {
    let kind = fitting::module(item).and_then(fitting::one_per_ship)?;
    if plan.module_in(slot).and_then(one_kind) == Some(kind) {
        return None;
    }
    plan.fitted.iter().filter(|f| !f.slot.eq_ignore_ascii_case(slot)).find(|f| one_kind(f) == Some(kind))
}

/// Why "Put it back" can't put `slot`'s module back as the plan started: a ship takes one of its kind, and another slot
/// holds one now.
pub fn put_back_refused(start: &Plan, plan: &Plan, slot: &str) -> Option<String> {
    let was = start.module_in(slot)?;
    let other = kind_elsewhere(plan, slot, &was.item)?;
    Some(format!("A ship takes one of these: the {} is fitted already. Empty its slot first.", outfitting::display_name(&other.item)))
}

/// Modules of a kind a ship takes one of that the plan holds more of (a build saved or pasted that way): each after the
/// first of its kind in slot order, with that first one.
pub(super) fn doubled(plan: &Plan) -> Vec<(&Fitted, &Fitted)> {
    plan.fitted
        .iter()
        .enumerate()
        .filter_map(|(i, f)| {
            let k = one_kind(f)?;
            plan.fitted[..i].iter().find(|o| one_kind(o) == Some(k)).map(|first| (first, f))
        })
        .collect()
}

/// Says that `first` and `second` can't both be fitted, and which counts.
fn doubled_callout(ui: &mut Ui, hull: &Hull, plan: &Plan, first: &Fitted, second: &Fitted) {
    let name = |f: &Fitted| format!("{} ({})", outfitting::display_name(&f.item), hull.slot(&f.slot).map(slot_label).unwrap_or_default().to_lowercase());
    let is_sg = |f: &Fitted| fitting::module(&f.item).is_some_and(|m| matches!(m.grp.as_str(), "sg" | "bsg" | "psg"));
    // As `fitting::figures` reads them: the first switched on, in slot order.
    let counted = plan.fitted.iter().filter(|f| f.on).find(|f| is_sg(f));
    let detail = match counted {
        Some(c) if is_sg(first) => format!("the game fits one of their kind a ship; empty one of the slots. Both count for mass and power; the shields are the {}'s, the first switched on.", outfitting::display_name(&c.item)),
        _ => "the game fits one of their kind a ship; empty one of the slots. Both count for mass and power.".to_string(),
    };
    widgets::callout(ui, Tone::Warn, &format!("{} and {} can't both be fitted:", name(first), name(second)), &detail, "");
}

/// The modules that fit `s` with what the rest of the plan holds: one shield generator, one fuel scoop, one Guardian FSD
/// booster a ship. A slot holding one of those kinds lists that kind whatever else holds one (a build saved with two).
pub(super) fn fits(hull: &'static Hull, plan: &Plan, s: &SlotDef) -> Vec<&'static ModuleData> {
    let own = plan.module_in(&s.name).and_then(one_kind);
    let taken: Vec<&[&str]> = plan.fitted.iter().filter(|f| !f.slot.eq_ignore_ascii_case(&s.name)).filter_map(one_kind).filter(|k| Some(*k) != own).collect();
    hull.fits(s).into_iter().filter(|m| fitting::one_per_ship(m).is_none_or(|kind| !taken.contains(&kind))).collect()
}

fn mount_name(m: char) -> &'static str {
    match m {
        'F' => "Fixed",
        'G' => "Gimballed",
        'T' => "Turreted",
        _ => "Other",
    }
}

/// A kind's name short enough for a segment.
fn kind_short(kind: &str) -> String {
    kind.replace("Frame Shift Drive", "FSD").replace("Guardian Hybrid Power Plant", "Guardian hybrid").replace("Guardian Power Distributor", "Guardian").replace("Shield Generator", "Shields")
}

/// A module's card: what it is, the kinds, mounts, sizes and ratings that fit its slot, its engineering.
fn module(ui: &mut Ui, gs: &GameState, st: &mut PlanUi, hull: &'static Hull, plan: &Plan, s: &SlotDef, rolls: [u32; 5]) -> Option<PlanOut> {
    let mut out = None;
    let fitted = plan.module_in(&s.name);
    let data = fitted.and_then(|f| fitting::module(&f.item));
    let start = st.start.clone();
    let was = start.as_ref().and_then(|b| b.module_in(&s.name)).filter(|w| fitted.is_none_or(|f| f.item != w.item)).map(|w| format!(" · was {}", outfitting::display_name(&w.item))).unwrap_or_default();
    let title = fitted.map_or_else(|| "Empty".to_string(), |f| outfitting::display_name(&f.item));
    if head(ui, &title, &format!("{}{was}", slot_label(s)), Some("Close (Esc)")) {
        st.open = None;
        return None;
    }
    for (first, second) in doubled(plan).into_iter().filter(|(a, b)| [a, b].iter().any(|f| f.slot.eq_ignore_ascii_case(&s.name))) {
        doubled_callout(ui, hull, plan, first, second);
        ui.add_space(space::S8);
    }
    if let Some(f) = fitted {
        if let Some(m) = data {
            let line = figure_line(&Live::new(f, m));
            if !line.is_empty() {
                ui.add(Label::new(role::SECONDARY.paragraph(line)).wrap());
            }
        }
        if !f.on {
            ui.add(Label::new(role::SECONDARY.paragraph("Switched off: Power & heat has its switch.")).wrap());
        }
    }
    let all = fits(hull, plan, s);
    let mut kinds: Vec<String> = all.iter().map(|m| kind_name(m)).collect();
    kinds.sort();
    kinds.dedup();
    let kind = match data {
        _ if st.type_open => None,
        Some(m) => Some(kind_name(m)).filter(|k| kinds.contains(k)),
        None if fitted.is_none() && kinds.len() == 1 => kinds.first().cloned(),
        None => None,
    };
    let pick = |st: &mut PlanUi, item: Option<&str>| {
        let p = with_module(start.as_ref(), plan, &s.name, item);
        st.commit(p);
        st.type_open = false;
        st.filter.clear();
    };
    // A module this version has no figures for: its engineering can still be planned (for the materials), then
    // anything that fits can replace it.
    if let (Some(f), None) = (fitted, data) {
        let slot = s.name.clone();
        let apply = |g: Option<Goal>| with_goal(plan, &slot, g);
        if let Some(goal) = engineering(ui, gs, st, &slot, "", &f.item, f.goal.as_ref(), f.blueprint.as_ref(), f.experimental.as_deref(), rolls, &apply) {
            st.commit(with_goal(plan, &slot, goal));
        }
        caption(ui, "Change it", |_| {});
        st.flat = true;
        every_module(ui, st, plan, s, fitted, &all, &kinds, start.as_ref());
        return None;
    }
    // An empty slot lists everything that fits it at once; a kind picked from Change, or a search, too.
    if fitted.is_none() {
        st.flat = true;
    }
    let Some(kind) = kind.filter(|_| fitted.is_some()) else {
        every_module(ui, st, plan, s, fitted, &all, &kinds, start.as_ref());
        return None;
    };
    // The kind of module: a few as segments, more behind Change.
    ui.add_space(space::S4);
    if (2..=3).contains(&kinds.len()) {
        let labels: Vec<String> = kinds.iter().map(|k| kind_short(k)).collect();
        let options: Vec<(usize, &str)> = labels.iter().map(String::as_str).enumerate().collect();
        let mut at = kinds.iter().position(|k| *k == kind).unwrap_or(0);
        if widgets::segmented(ui, &mut at, &options)
            && let Some(m) = default_of(&all, &kinds[at], data)
        {
            pick(st, Some(&m.symbol));
        }
    } else if kinds.len() > 3 {
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::button(ui, &format!("Change {}", icon::CARET_DOWN)).on_hover_text(format!("Every kind of module that fits this slot, and a search of all {}", all.len())).clicked() {
                    st.type_open = true;
                    st.filter.clear();
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.add(Label::new(NAME.text(&kind)).truncate());
                });
            });
        });
    }
    let of_kind: Vec<&'static ModuleData> = all.iter().copied().filter(|m| kind_name(m) == kind).collect();
    let mut mounts: Vec<char> = of_kind.iter().filter_map(|m| m.mount).collect();
    mounts.sort_by_key(|c| "FGT".find(*c).unwrap_or(9));
    mounts.dedup();
    let mut sizes: Vec<u8> = of_kind.iter().map(|m| m.class).collect();
    sizes.sort_by(|a, b| b.cmp(a));
    sizes.dedup();
    let mine = data.filter(|m| kind_name(m) == kind);
    let size = mine.map_or_else(|| sizes.first().copied().unwrap_or(0), |m| m.class);
    let mount = mine.and_then(|m| m.mount).filter(|m| mounts.contains(m)).or_else(|| mounts.first().copied());
    let rating = mine.map(|m| m.rating);
    if mounts.len() > 1 {
        caption(ui, "Mount", |_| {});
        let options: Vec<(char, &str)> = mounts.iter().map(|m| (*m, mount_name(*m))).collect();
        let mut at = mount.unwrap_or('F');
        if widgets::segmented(ui, &mut at, &options) {
            let m = of_kind.iter().find(|m| m.mount == Some(at) && m.class == size && Some(m.rating) == rating).or_else(|| of_kind.iter().find(|m| m.mount == Some(at) && m.class == size)).or_else(|| of_kind.iter().find(|m| m.mount == Some(at)));
            if let Some(m) = m {
                pick(st, Some(&m.symbol));
            }
        }
    }
    let mut rated: Vec<&'static ModuleData> = of_kind.iter().copied().filter(|m| m.class == size && (mount.is_none() || m.mount == mount)).collect();
    rated.sort_by_key(|m| ("EDCBA".find(m.rating).unwrap_or(9), m.rating, m.symbol.clone()));
    let mut resize = None;
    caption(ui, if rated.len() > 1 { "Rating" } else { "Size" }, |ui| {
        if sizes.len() > 1 {
            ui.spacing_mut().item_spacing.x = space::S4;
            // Right to left: smallest first, so the largest ends up at the left.
            for c in sizes.iter().rev() {
                if widgets::pill(ui, *c == size, &c.to_string()).clicked() && *c != size {
                    resize = Some(*c);
                }
            }
            if rated.len() > 1 {
                ui.label(role::LABEL.text("size"));
            }
        } else {
            ui.label(role::LABEL.text(if rated.len() > 1 { format!("size {size}") } else { size.to_string() }));
        }
    });
    if let Some(c) = resize {
        let m = of_kind.iter().find(|m| m.class == c && Some(m.rating) == rating && (mount.is_none() || m.mount == mount)).or_else(|| of_kind.iter().find(|m| m.class == c && (mount.is_none() || m.mount == mount))).or_else(|| of_kind.iter().find(|m| m.class == c));
        if let Some(m) = m {
            pick(st, Some(&m.symbol));
        }
    }
    if rated.len() > 1 || fitted.is_none() {
        // A row of tiles, five across at most.
        // A tile narrower than its gain ("-12.4 ly") takes two rows instead.
        let gap = 6.0;
        let across = if (ui.available_width() - 4.0 * gap) / 5.0 < 58.0 { 3 } else { 5 };
        let per = rated.len().clamp(1, across);
        let tile = Vec2::new(((ui.available_width() - gap * (per as f32 - 1.0)) / per as f32).floor(), 66.0);
        for row in rated.chunks(per) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for m in row {
                    let on = fitted.is_some_and(|f| f.item == m.symbol);
                    let make = || with_module(start.as_ref(), plan, &s.name, Some(&m.symbol));
                    let gain = if on { ("fitted".to_string(), pal::DIM) } else { say(&st.gains.gain(&format!("{}|{}", s.name, m.symbol), &m.grp, make), "\u{2013}") };
                    let title = if rated.len() > 1 { m.rating.to_string() } else { format!("{}{}", m.class, m.rating) };
                    let r = widgets::choice_tile(ui, tile, on, &title, (&gain.0, gain.1), &short_credits(m.cost as i64));
                    let plain = Fitted::new(&s.name, &m.symbol);
                    let r = r.on_hover_text(format!("{}\n{}{}", m.display_name(), figure_line(&Live::new(&plain, m)), m.description.as_ref().map(|d| format!("\n{d}")).unwrap_or_default()));
                    if r.hovered() && !on {
                        st.hover = Some(make());
                    }
                    if r.clicked() && !on {
                        pick(st, Some(&m.symbol));
                    }
                }
            });
        }
    }
    // Its engineering, as plain picks.
    if let (Some(f), Some(m)) = (fitted, data) {
        let slot = s.name.clone();
        let apply = |g: Option<Goal>| with_goal(plan, &slot, g);
        if let Some(goal) = engineering(ui, gs, st, &slot, &m.grp, &f.item, f.goal.as_ref(), f.blueprint.as_ref(), f.experimental.as_deref(), rolls, &apply) {
            st.commit(with_goal(plan, &slot, goal));
        }
    }
    ui.add_space(space::S12);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::splat(space::S8);
        if let Some(f) = fitted {
            if widgets::button(ui, &format!("{} Where to buy this one", icon::STOREFRONT)).on_hover_text("Find the nearest stations that sell the module in this slot").clicked() {
                out = Some(PlanOut::BuyOne(f.item.clone()));
            }
            if s.kind != SlotKind::Core && widgets::button(ui, "Empty the slot").clicked() {
                pick(st, None);
            }
        }
        if all.len() > rated.len() && widgets::button(ui, "List every module").on_hover_text(format!("All {} modules that fit this slot, with a search", all.len())).clicked() {
            st.type_open = true;
            st.flat = true;
            st.filter.clear();
        }
    });
    if s.kind == SlotKind::Hardpoint && fitted.is_some() {
        ui.add_space(space::S4);
        if widgets::link(ui, "Weapons, and against a target").clicked() {
            st.sheet = Some(Panel::Weapons);
        }
    }
    out
}

/// The module of `kind` to start from: the size and rating of the one in the slot where that kind has it, else the
/// largest that fits, D-rated where there is one (the lightest).
fn default_of(all: &[&'static ModuleData], kind: &str, now: Option<&ModuleData>) -> Option<&'static ModuleData> {
    let of_kind: Vec<&'static ModuleData> = all.iter().copied().filter(|m| kind_name(m) == kind).collect();
    let top = of_kind.iter().map(|m| m.class).max()?;
    now.and_then(|n| of_kind.iter().find(|m| m.class == n.class && m.rating == n.rating && m.mount == n.mount))
        .or_else(|| of_kind.iter().find(|m| m.class == top && m.rating == 'D'))
        .or_else(|| of_kind.iter().find(|m| m.class == top))
        .copied()
}

/// Every kind of module that fits the slot, to pick one by its kind; or, typed into the search or asked for, every
/// module as a list with its figures and price.
#[allow(clippy::too_many_arguments)]
fn every_module(ui: &mut Ui, st: &mut PlanUi, plan: &Plan, s: &SlotDef, fitted: Option<&Fitted>, all: &[&'static ModuleData], kinds: &[String], start: Option<&Plan>) {
    ui.add_space(space::S4);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = space::S8;
        let back = fitted.is_some() && fitting::module(&fitted.map(|f| f.item.clone()).unwrap_or_default()).is_some();
        let w = ui.available_width() - if back { 70.0 } else { 0.0 };
        widgets::search_field(ui, &mut st.filter, &format!("Search the {} that fit: 5A, scoop, gimballed…", all.len()), w);
        if back && widgets::ghost_button(ui, "Back").clicked() {
            st.type_open = false;
            st.flat = false;
            st.filter.clear();
        }
    });
    let words: Vec<String> = st.filter.split_whitespace().map(nexus_data::commodities::name_key).filter(|w| !w.is_empty()).collect();
    ui.add_space(space::S4);
    if words.is_empty() && !st.flat && kinds.len() > 1 {
        ui.spacing_mut().item_spacing.y = space::S4;
        let mut picked = None;
        for k in kinds {
            let n = all.iter().filter(|m| kind_name(m) == *k).count();
            let count = if n == 1 { String::new() } else { format!("{n} sizes and ratings") };
            let r = widgets::choice_row(ui, false, k, (&count, pal::DIM));
            if let Some(m) = default_of(all, k, None) {
                if r.hovered() {
                    st.hover = Some(with_module(start, plan, &s.name, Some(&m.symbol)));
                }
                if r.clicked() {
                    picked = Some(m.symbol.clone());
                }
            }
        }
        ui.add_space(space::S8);
        if widgets::link(ui, "List every module").on_hover_text("One list of them all, biggest and best first, with each one's figures and price").clicked() {
            st.flat = true;
        }
        if let Some(item) = picked {
            st.commit(with_module(start, plan, &s.name, Some(&item)));
            st.type_open = false;
            st.flat = false;
        }
        return;
    }
    let mut list: Vec<&'static ModuleData> = all.iter().copied().filter(|m| words.iter().all(|w| nexus_data::commodities::name_key(&m.display_name()).contains(w.as_str()))).collect();
    // By kind of module, then biggest and best first.
    list.sort_by(|a, b| kind_name(a).cmp(&kind_name(b)).then(b.class.cmp(&a.class)).then(a.rating.cmp(&b.rating)).then(a.mount.cmp(&b.mount)));
    if list.is_empty() {
        ui.add(Label::new(role::BODY.with_color(pal::DIM).paragraph("Nothing that fits here matches. The list holds only what the game lets you fit in this slot.")).wrap());
        return;
    }
    ui.spacing_mut().item_spacing.y = 2.0;
    let mut last = String::new();
    let mut picked = None;
    for m in list {
        let kind = kind_name(m);
        if kind != last {
            widgets::section(ui, &kind);
            last = kind;
        }
        let current = fitted.is_some_and(|f| f.item == m.symbol);
        let r = super::pick_block(ui, current.then_some(pal::ACCENT_BG), crate::theme::corner::CONTROL, egui::Margin::symmetric(8, 5), |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add(Label::new(role::BODY.tabular().text(short_credits(m.cost as i64))).selectable(false));
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        ui.add(Label::new(NAME.text(m.display_name())).truncate().selectable(false));
                    });
                });
            });
            let plain = Fitted::new(&s.name, &m.symbol);
            ui.add(Label::new(role::SECONDARY.text(figure_line(&Live::new(&plain, m)))).wrap().selectable(false));
        });
        let r = match &m.description {
            Some(d) => r.on_hover_text(d.as_str()),
            None => r,
        };
        if r.hovered() && !current {
            st.hover = Some(with_module(start, plan, &s.name, Some(&m.symbol)));
        }
        if r.clicked() && !current {
            picked = Some(m.symbol.clone());
        }
    }
    if let Some(item) = picked {
        st.commit(with_module(start, plan, &s.name, Some(&item)));
        st.type_open = false;
        st.flat = false;
        st.filter.clear();
    }
}

/// Engineering to plan for a module (`item`, the bulkheads' too), as picks: each blueprint a row saying what it gains
/// at its top grade, then the grade to reach, how far its rolls get, the experimental effect, the engineers who offer
/// that grade, the materials it takes and its figures to type over. `done` and `done_experimental`: the engineering the
/// game reported on it, which a goal of the same blueprint keeps. Returns the goal picked (None in it: none).
#[allow(clippy::too_many_arguments)]
fn engineering(ui: &mut Ui, gs: &GameState, st: &mut PlanUi, slot: &str, grp: &str, item: &str, goal: Option<&Goal>, done: Option<&(String, u8)>, done_experimental: Option<&str>, rolls: [u32; 5], apply: &dyn Fn(Option<Goal>) -> Plan) -> Option<Option<Goal>> {
    let blueprints: Vec<_> = nexus_data::engineering::blueprints_for_module(item).into_iter().filter(|b| b.merc_module.is_none()).collect();
    if blueprints.is_empty() {
        ui.add_space(space::S8);
        ui.add(Label::new(role::SECONDARY.paragraph("No engineering for this module.")).wrap());
        return None;
    }
    let mut edit = None;
    caption(ui, "Engineering to plan", |_| {});
    if let Some((bp, grade)) = done {
        let effect = done_experimental.and_then(nexus_data::engineering::experimental).map(|e| format!(" · {}", e.name)).unwrap_or_default();
        ui.add(Label::new(role::SECONDARY.paragraph(format!("On it now, as the game reported it: G{grade} {}{effect}", nexus_data::engineering::blueprint_name(item, bp)))).wrap());
    }
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = space::S4;
        let none = if done.is_some() { "Nothing more" } else { "None" };
        if widgets::choice_row(ui, goal.is_none(), none, ("", pal::DIM)).clicked() && goal.is_some() {
            edit = Some(None);
        }
        let base_key = format!("{slot}|{item}|plain");
        for bp in &blueprints {
            let on = goal.is_some_and(|g| bp.is(&g.blueprint));
            // To the top grade, rolled all the way, as most engineering aims. More of the blueprint a module has keeps
            // its experimental effect, as the game does; another blueprint starts it afresh.
            let same = done.is_some_and(|(d, _)| bp.is(d));
            let grade = match done {
                Some((_, g)) if same && *g >= bp.max_grade() => *g,
                _ => bp.max_grade(),
            };
            let fresh = Goal { experimental: if same { done_experimental.map(str::to_string) } else { goal.and_then(|g| g.experimental.clone()).filter(|_| done.is_none()) }, ..Goal::new(&bp.symbol, grade) };
            let shown = if on { goal.cloned().unwrap_or_else(|| fresh.clone()) } else { fresh.clone() };
            let value = if !fitting::has_figures(item, &bp.symbol, shown.grade) {
                ("no figures".to_string(), pal::DIM)
            } else {
                let key = format!("{slot}|{item}|{}|{}|{}|{:?}|{:?}", bp.symbol, shown.grade, shown.roll, shown.experimental, shown.exact);
                say(&st.gains.gain_over(&key, grp, &base_key, || apply(None), || apply(Some(shown.clone()))), "")
            };
            let r = widgets::choice_row(ui, on, &bp.name, (&value.0, value.1));
            if r.hovered() && !on {
                st.hover = Some(apply(Some(fresh.clone())));
            }
            if r.clicked() && !on {
                edit = Some(Some(fresh));
            }
        }
    });
    let Some(g) = goal else { return edit };
    let Some(bp) = blueprints.iter().find(|b| b.is(&g.blueprint)) else { return edit };
    ui.add_space(space::S8);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(8.0, 6.0);
        let labels: Vec<String> = (bp.min_grade()..=bp.max_grade()).map(|n| format!("G{n}")).collect();
        let options: Vec<(u8, &str)> = (bp.min_grade()..=bp.max_grade()).zip(labels.iter().map(String::as_str)).collect();
        // A new grade, roll or effect works its figures out afresh: values typed in for the old one go.
        let mut grade = g.grade;
        if widgets::segmented(ui, &mut grade, &options) {
            edit = Some(Some(Goal { grade, exact: Vec::new(), ..g.clone() }));
        }
        // How far the rolls get, always in view while a blueprint is planned.
        let range = 0.0..=100.0;
        let pair = ui.painter().layout_no_wrap("Rolled".into(), role::SECONDARY.font(), pal::TEXT).size().x + ui.spacing().item_spacing.x + widgets::number_field_width(ui, &range, 0, " %");
        if ui.available_size_before_wrap().x < pair {
            ui.end_row();
        }
        ui.label(role::SECONDARY.text("Rolled")).on_hover_text("How far through the grade's range its rolls get: 100 % is a full roll, the most the grade gives");
        let mut pct = (g.roll * 100.0).round();
        let r = widgets::number_field(ui, &mut pct, range, widgets::Steps::Through(&[0.0, 25.0, 50.0, 75.0, 100.0]), 0, " %");
        st.field_step(&r, format!("{slot}|roll"));
        if r.changed() {
            edit = Some(Some(Goal { roll: (pct / 100.0).clamp(0.0, 1.0), exact: Vec::new(), ..g.clone() }));
        }
    });
    let experimentals = nexus_data::engineering::experimentals_for(item);
    if !experimentals.is_empty() {
        caption(ui, "Experimental effect", |_| {});
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
            if widgets::pill(ui, g.experimental.is_none(), "None").clicked() && g.experimental.is_some() {
                edit = Some(Some(Goal { experimental: None, exact: Vec::new(), ..g.clone() }));
            }
            for x in experimentals {
                let on = g.experimental.as_deref() == Some(x.symbol.as_str());
                let with = Goal { experimental: Some(x.symbol.clone()), exact: Vec::new(), ..g.clone() };
                let r = widgets::pill(ui, on, &x.name);
                if r.hovered() && !on {
                    st.hover = Some(apply(Some(with.clone())));
                }
                if r.clicked() && !on {
                    edit = Some(Some(with));
                }
            }
        });
    }
    engineers_line(ui, gs, bp, g.grade);
    // What this module's engineering takes, against what the commander holds.
    let alone = {
        let mut p = apply(Some(g.clone()));
        if slot == ARMOUR {
            p.fitted.clear();
        } else {
            p.fitted.retain(|f| f.slot.eq_ignore_ascii_case(slot));
            p.bulkheads_goal = None;
        }
        p
    };
    let need = fitting::goal_materials_with(&alone, &rolls);
    if !need.is_empty() {
        let have = |symbol: &str| gs.inventory.materials.count(symbol).max(0) as u32;
        let short: Vec<String> = need.iter().filter(|(s, n)| have(s) < *n).map(|(s, n)| nexus_data::engineering::Ingredient { symbol: s.clone(), count: *n }.name()).collect();
        ui.add_space(space::S4);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(5.0, 2.0);
            ui.label(role::SECONDARY.text(format!("Takes {} materials ({}),", need.len(), super::rolls_words(&rolls))));
            if short.is_empty() {
                ui.label(role::SECONDARY.with_color(pal::GOOD).text("you have them all"));
            } else {
                let names = format!("{}{}", short.iter().take(2).cloned().collect::<Vec<_>>().join(", "), if short.len() > 2 { "…" } else { "" });
                ui.label(role::SECONDARY.with_color(pal::WARN).text(format!("short of {}:", short.len()))).on_hover_text(short.join("\n"));
                ui.add(Label::new(role::SECONDARY.text(names)).wrap()).on_hover_text(short.join("\n"));
            }
        });
    }
    if !fitting::has_figures(item, &g.blueprint, g.grade) {
        ui.add_space(space::S4);
        ui.add(Label::new(role::SECONDARY.with_color(pal::WARN).paragraph(format!("{} This version's data has no figures for this blueprint at this grade: it adds up its materials, but the figures stay as they are.", icon::INFO))).wrap());
    } else if let Some(x) = g.experimental.as_deref().filter(|x| !fitting::effect_has_figures(x)) {
        let name = nexus_data::engineering::experimental(x).map_or_else(|| x.to_string(), |e| e.name.clone());
        ui.add_space(space::S4);
        ui.add(Label::new(role::SECONDARY.paragraph(format!("{} {name} changes what the figures here don't show (how the weapon behaves), so it adds up its materials only.", icon::INFO))).wrap());
    }
    if let Some(e) = exact_figures(ui, st, slot, item, g) {
        edit = Some(Some(e));
    }
    edit
}

/// [`widgets::choice_row`] when the name and the value fit on its line; else the name gets the row's whole width and
/// the value goes on a line under it ("Mirrored Surface Composite" and "Military Grade Composite" cut to "Mirrore…"
/// and "Military G…" couldn't be told apart).
fn name_first_row(ui: &mut Ui, selected: bool, name: &str, value: (&str, Color32)) -> egui::Response {
    let p = ui.painter().clone();
    let name_w = p.layout_no_wrap(name.to_owned(), role::BODY.semibold().font(), pal::TEXT).size().x;
    let value_w = p.layout_no_wrap(value.0.to_owned(), role::SECONDARY.tabular().font(), value.1).size().x;
    let tick_w = if selected { p.layout_no_wrap(icon::CHECK.to_owned(), role::BODY.font(), pal::DIM).size().x + space::S8 } else { 0.0 };
    let avail = ui.available_width();
    if name_w + value_w + tick_w + space::S8 + 2.0 * space::S12 <= avail {
        return widgets::choice_row(ui, selected, name, value);
    }
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(avail, 50.0), egui::Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::RadioButton, ui.is_enabled(), selected, name));
    if ui.is_rect_visible(rect) {
        let p = ui.painter_at(rect);
        let fill = if selected { pal::ACCENT_BG } else if resp.hovered() { pal::CONTROL } else { pal::CARD_HI };
        p.rect_filled(rect, crate::theme::corner::CALLOUT, fill);
        if selected {
            p.rect_stroke(rect, crate::theme::corner::CALLOUT, egui::Stroke::new(2.0, pal::ACCENT), egui::StrokeKind::Inside);
        }
        let mut right = rect.right() - space::S12;
        if selected {
            let g = p.layout_no_wrap(icon::CHECK.to_owned(), role::BODY.font(), pal::DIM);
            right -= g.size().x;
            p.galley(egui::pos2(right, rect.center().y - g.size().y / 2.0), g, pal::DIM);
            right -= space::S8;
        }
        let width = (right - rect.left() - space::S12).max(20.0);
        let mut job = egui::text::LayoutJob::single_section(name.to_owned(), role::BODY.semibold().format());
        job.wrap = egui::text::TextWrapping::truncate_at_width(width);
        let top = p.layout_job(job);
        let mut job = egui::text::LayoutJob::single_section(value.0.to_owned(), egui::TextFormat { color: value.1, ..role::SECONDARY.tabular().format() });
        job.wrap = egui::text::TextWrapping::truncate_at_width(width);
        let under = p.layout_job(job);
        let y = rect.center().y - (top.size().y + 2.0 + under.size().y) / 2.0;
        let x = rect.left() + space::S12;
        let h = top.size().y;
        p.galley(egui::pos2(x, y), top, pal::TEXT);
        p.galley(egui::pos2(x, y + h + 2.0), under, value.1);
    }
    resp
}

/// The bulkheads' card: each alloy the hull takes as a row saying what it adds, then their engineering.
fn armour(ui: &mut Ui, gs: &GameState, st: &mut PlanUi, hull: &'static Hull, plan: &Plan, rolls: [u32; 5]) {
    let current = hull.bulkheads.iter().find(|b| b.symbol == plan.bulkheads).or_else(|| hull.bulkheads.first());
    if head(ui, current.map_or("Bulkheads", |b| b.name.as_str()), "Bulkheads: the hull's armour plating", Some("Close (Esc)")) {
        st.open = None;
        return;
    }
    let start = st.start.clone();
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = space::S4;
        for b in &hull.bulkheads {
            let on = current.is_some_and(|c| c.symbol == b.symbol);
            let make = || with_bulkheads(start.as_ref(), plan, &b.symbol);
            let gain = if on { ("fitted".to_string(), pal::DIM) } else { say(&st.gains.gain(&format!("{ARMOUR}|{}", b.symbol), "bh", make), "\u{2013}") };
            let value = format!("{} · {}", gain.0, short_credits(b.cost as i64));
            let r = name_first_row(ui, on, &b.name, (&value, gain.1)).on_hover_text(format!("+{:.0} % armour · {:.0} t · {}", b.hullboost * 100.0, b.mass, short_credits(b.cost as i64)));
            if r.hovered() && !on {
                st.hover = Some(make());
            }
            if r.clicked() && !on {
                st.commit(make());
            }
        }
    });
    if let Some(b) = current {
        let done = plan.bulkheads_done();
        let apply = |g: Option<Goal>| with_goal(plan, ARMOUR, g);
        if let Some(goal) = engineering(ui, gs, st, ARMOUR, "bh", &b.symbol, plan.bulkheads_goal.as_ref(), done.as_ref(), plan.bulkheads_experimental(), rolls, &apply) {
            st.commit(with_goal(plan, ARMOUR, goal));
        }
    }
    ui.add_space(space::S12);
    if widgets::link(ui, "Armour against each damage type").clicked() {
        st.sheet = Some(Panel::Defence);
    }
}

/// With no part picked: what changed against `marks`, each with its way back; the core modules all at once; the
/// materials the planned engineering takes.
#[allow(clippy::too_many_arguments)]
fn changes(ui: &mut Ui, gs: &GameState, st: &mut PlanUi, hull: &'static Hull, plan: &Plan, marks: &Plan, marks_label: &str, rolls: [u32; 5]) {
    let mut slots: Vec<&str> = hull.slots.iter().map(|s| s.name.as_str()).filter(|s| super::map::changed(plan, marks, s)).collect();
    if super::map::changed(plan, marks, ARMOUR) {
        slots.insert(0, ARMOUR);
    }
    if slots.is_empty() {
        head(ui, "Nothing changed yet", "Click any part of the ship.", None);
    } else {
        head(ui, "What you changed", &format!("Against {marks_label}"), None);
    }
    let start = st.start.clone();
    let mut back = None;
    let mut open = None;
    for (i, slot) in slots.iter().enumerate() {
        if i > 0 {
            widgets::hairline(ui);
        }
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                // Back to what the plan started from, whatever the changes are measured against; not a second module
                // of a kind the ship takes one of.
                if let Some(s) = start.as_ref().filter(|s| super::map::changed(plan, s, slot)) {
                    let refused = put_back_refused(s, plan, slot);
                    if widgets::icon_button(ui, icon::ARROW_COUNTER_CLOCKWISE, refused.as_deref().unwrap_or("Put it back as the plan started")).clicked() {
                        match refused {
                            Some(why) => widgets::toast_refused(ui.ctx(), why),
                            None => back = Some(slot.to_string()),
                        }
                    }
                }
                ui.with_layout(Layout::top_down(Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    let (name, plan_line, label, was) = if *slot == ARMOUR {
                        let name_of = |p: &Plan| hull.bulkheads.iter().find(|b| b.symbol == p.bulkheads).or_else(|| hull.bulkheads.first()).map_or_else(String::new, |b| b.name.clone());
                        let line = plan.bulkheads_goal.as_ref().map(|g| format!("Plan: G{} {}", g.grade, nexus_data::engineering::blueprint_name(&plan.bulkheads, &g.blueprint)));
                        (name_of(plan), line, "Bulkheads".to_string(), name_of(marks))
                    } else {
                        let now = plan.module_in(slot);
                        let line = now.and_then(|f| f.goal.as_ref().map(|g| {
                            let effect = g.experimental.as_deref().and_then(nexus_data::engineering::experimental).map(|e| format!(" · {}", e.name)).unwrap_or_default();
                            format!("Plan: G{} {}{effect}", g.grade, nexus_data::engineering::blueprint_name(&f.item, &g.blueprint))
                        }));
                        let name = now.map_or_else(|| "Empty".to_string(), |f| format!("{}{}", outfitting::display_name(&f.item), if f.on { "" } else { " · switched off" }));
                        (name, line, hull.slot(slot).map(slot_label).unwrap_or_default(), marks.module_in(slot).map_or_else(|| "empty".to_string(), |f| outfitting::display_name(&f.item)))
                    };
                    if ui.add(Label::new(NAME.text(name)).truncate().sense(egui::Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        open = Some(slot.to_string());
                    }
                    if let Some(l) = plan_line {
                        ui.add(Label::new(role::SECONDARY.with_color(pal::ACCENT_SOFT).text(l)).truncate());
                    }
                    ui.add(Label::new(role::SECONDARY.text(format!("{label} · was {was}"))).truncate());
                });
            });
        });
    }
    if let (Some(slot), Some(s)) = (back, start.as_ref()) {
        st.commit(put_back(s, plan, &slot));
    }
    if let Some(slot) = open {
        st.select(Some(slot));
    }
    // The details the strip's figures don't open, a click away.
    caption(ui, "More detail", |_| {});
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::splat(space::S8);
        if widgets::button(ui, &format!("{} Weapons", icon::CROSSHAIR)).on_hover_text("Firepower, the weapons capacitor, each weapon, and how long they take against a target").clicked() {
            st.sheet = Some(Panel::Weapons);
        }
        if widgets::button(ui, &format!("{} Side by side", icon::COLUMNS)).on_hover_text("The plan beside what Against names, figure by figure").clicked() {
            st.sheet = Some(Panel::Compare);
        }
    });
    caption(ui, "Fit every core module at once", |_| {});
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::splat(space::S8);
        for (text, rating, tip) in [
            ("Lightest (D)", Some('D'), "The D-rated module of each core slot's own size: the lightest the game sells. The fuel tank stays."),
            ("Best (A)", Some('A'), "The A-rated module of each core slot's own size. The fuel tank stays."),
            ("As it was", None, "Every core module back as the plan started"),
        ] {
            let make = || with_core(start.as_ref(), hull, plan, rating);
            let r = widgets::button(ui, text).on_hover_text(tip);
            if r.hovered() {
                let p = make();
                st.also = hull.slots.iter().filter(|s| s.kind == SlotKind::Core && super::map::changed(&p, plan, &s.name)).map(|s| s.name.clone()).collect();
                st.hover = Some(p);
            }
            if r.clicked() {
                st.commit(make());
            }
        }
    });
    if st.start.as_ref().is_some_and(|s| s != plan) {
        ui.add_space(space::S8);
        if widgets::button(ui, &format!("{} Put everything back", icon::ARROW_COUNTER_CLOCKWISE)).on_hover_text(format!("Back to {}", st.saved_as.as_ref().map_or_else(|| st.source.clone(), |n| format!("\u{201c}{n}\u{201d} as it was saved")))).clicked()
            && let Some(s) = st.start.clone()
        {
            st.commit(s);
        }
    }
    // The planned engineering's materials, in a line; the whole table is in the figures' detail.
    let need = fitting::goal_materials_with(plan, &rolls);
    if !need.is_empty() {
        caption(ui, "Materials for the engineering", |_| {});
        let have = |symbol: &str| gs.inventory.materials.count(symbol).max(0) as u32;
        let short: Vec<String> = need.iter().filter(|(s, n)| have(s) < *n).map(|(s, n)| nexus_data::engineering::Ingredient { symbol: s.clone(), count: *n }.name()).collect();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(5.0, 2.0);
            if short.is_empty() {
                ui.label(role::SECONDARY.with_color(pal::GOOD).text(format!("You have all {}.", need.len())));
            } else {
                ui.label(role::SECONDARY.with_color(pal::WARN).text(format!("Short of {} of {}:", short.len(), need.len())));
                ui.add(Label::new(role::SECONDARY.text(format!("{}{}", short.iter().take(3).cloned().collect::<Vec<_>>().join(", "), if short.len() > 3 { "…" } else { "" }))).wrap()).on_hover_text(short.join("\n"));
            }
        });
        ui.add_space(space::S4);
        if widgets::link(ui, "Every material").on_hover_text("The whole list, against what you hold").clicked() {
            st.sheet = Some(Panel::Overview);
        }
    }
    // What pointing does, until it's closed.
    let t = widgets::closable(ui, "fleet.plan-point");
    if t > 0.0 {
        ui.add_space(space::S12);
        let text = "Point at a rating, a blueprint or an effect before you pick it: the figures below show what it would do.";
        egui::Frame::new().fill(pal::FIELD).corner_radius(crate::theme::corner::CALLOUT).inner_margin(egui::Margin::symmetric(12, 10)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    let (mark, _) = ui.allocate_exact_size(Vec2::new(widgets::close_mark_width(ui), 18.0), egui::Sense::hover());
                    let p = ui.painter().clone();
                    if widgets::close_mark(ui, &p, mark, egui::Id::new("fleet.plan-point-close"), t, "Hide this text", "Hide this text. Settings › Display brings back what was closed.") {
                        crate::texts::set_closed(ui.ctx(), "fleet.plan-point", true);
                    }
                    ui.with_layout(Layout::top_down(Align::Min), |ui| {
                        ui.add(Label::new(role::SECONDARY.paragraph(text)).wrap());
                    });
                });
            });
        });
    }
    ui.add_space(space::S12);
    widgets::explain(
        ui,
        "fleet.plan-figures",
        "Where these figures come from",
        "Hull, module and engineering figures come from EDCD's coriolis-data (October 2026), summed the way the game sums them: an unengineered Kestrel Mk II comes to the unladen mass and jump range its journal reports.\n\nEngineering read from your ship keeps the game's own engineered values; engineering you plan here is worked out from each grade's range at the roll you pick.\n\nPrices are list prices, less the discount set in the Cost figure's detail: a station may sell for less, and the game may have changed a price since.\n\nThe map is drawn from the hull's slots: sizes are to scale, the places are not the real ship's.",
    );
}

/// What to buy for the plan, and the search for the stations that sell it.
fn buy(ui: &mut Ui, st: &mut PlanUi, hull: &'static Hull, plan: &Plan, rolls: [u32; 5]) -> Option<PlanOut> {
    let mut out = None;
    if head(ui, if st.owned() { "What's new" } else { "What to buy" }, "At list prices; Where to buy leaves out what you have already.", Some("Close (Esc)")) {
        st.side = Side::Changes;
        return None;
    }
    let reference = st.reference(hull);
    let anything = super::whats_new_rows(ui, hull, Some(&reference), st.owned(), plan, st.setup.discount);
    ui.add_space(space::S8);
    if anything && widgets::primary_button(ui, &format!("{} Find stations", icon::MAGNIFYING_GLASS)).on_hover_text("Search Where to buy for the nearest stations that sell it: what you don't have already, on a ship of yours of this type or in your storage").clicked() {
        out = Some(PlanOut::Buy { loadout: plan.to_loadout().to_string(), source: format!("planned ({})", st.saved_as.clone().unwrap_or_else(|| st.source.clone())) });
    }
    if fitting::goal_materials_with(plan, &rolls).is_empty() {
        return out;
    }
    ui.add_space(space::S8);
    ui.add(Label::new(role::SECONDARY.paragraph("Engineering isn't sold: its materials are under Every material.")).wrap());
    if widgets::link(ui, "Every material").clicked() {
        st.sheet = Some(Panel::Overview);
    }
    out
}

/// The name to save the build under.
fn save(ui: &mut Ui, gs: &GameState, st: &mut PlanUi, hull: &'static Hull, plan: &Plan) {
    if head(ui, "Save this build", "On this computer, with the engineering planned for it: it opens from the start screen, Against and the weapons' target.", Some("Close (Esc)")) {
        st.side = Side::Changes;
        st.save_name = None;
        return;
    }
    if st.save_name.is_none() {
        st.save_name = Some(st.saved_as.clone().unwrap_or_else(|| super::default_name(gs, st, hull)));
    }
    super::save_row(ui, st, plan);
    if st.save_name.is_none() {
        st.side = Side::Changes;
    }
}
