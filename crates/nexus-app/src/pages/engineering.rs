//! Engineering: the blueprint planner with its wishlist, shopping list and trader plan; materials against their caps,
//! and the ship locker's on-foot ones with what each is for; engineers and the way to each; Odyssey upgrades; synthesis.
//!
//! Built to docs/DESIGN.md: the plan's form in a filter card over what it scopes, panels holding hairline tables (a
//! name over what it is, figures right-aligned and tabular), figure rows over meters that stay neutral until 90 %, and
//! recipes as tags that wrap.

use crate::pages::where_to_get::{Goto, Sources, WhereToGet};
use crate::settings::WishItem;
use crate::theme::{Role, Weight, pal, role, space};
use crate::widgets::{self, Action, Figure, NameCell, Steps, card, empty};
use egui::{Align, Color32, Label, Layout, Pos2, Rect, RichText, Ui, Vec2};
use egui_extras::Column;
use egui_phosphor::regular as icon;
use nexus_data::engineering::{self as eng, Blueprint, Engineer, EngineerKind, Ingredient, OdysseyKind, Region, Step};
use nexus_data::materials::MaterialKind;
use nexus_data::trader::{ShoppingOptions, blueprint_merc_coins_by_grade, blueprint_shopping_by_grade, plan_shopping_with};
use nexus_model::GameState;
use nexus_model::inventory::MaterialCategory;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// The most modules one plan rolls a blueprint on: more than any ship has slots of a kind, for a plan that covers two
/// ships.
pub const MAX_MODULES: u32 = 99;

/// The Blueprint planner's settings, kept between runs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EngineeringPrefs {
    /// Rolls planned at each grade, G1 first: the top rank's counts until the commander changes them. Read them through
    /// [`EngineeringPrefs::rolls`]; Fleet › Plan a loadout uses the same counts.
    pub rolls: [u32; 5],
}

impl Default for EngineeringPrefs {
    fn default() -> Self {
        EngineeringPrefs { rolls: eng::GRADE_ROLLS }
    }
}

impl EngineeringPrefs {
    /// The rolls at each grade, G1 first, each from 1 to 5 (a grade never takes more; a hand-edited file may say
    /// anything).
    pub fn rolls(&self) -> [u32; 5] {
        self.rolls.map(|n| n.clamp(1, eng::MAX_ROLLS))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tab {
    #[default]
    Planner,
    Materials,
    Engineers,
    TechBroker,
    Odyssey,
    Synthesis,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum BrokerFilter {
    #[default]
    All,
    Human,
    Guardian,
}

pub struct EngineeringUi {
    pub tab: Tab,
    pub filter: String,
    /// Materials shows the ship locker's goods, assets and data in place of the ship's materials.
    pub on_foot: bool,
    pub module: String,
    pub blueprint: Option<String>,
    pub from: u8,
    pub to: u8,
    /// How many modules get the blueprint: four hull reinforcement packages take four times the rolls.
    pub modules: u32,
    pub experimental: Option<String>,
    pub cross_category: bool,
    /// Disclosures: what you already have, the other engineers; the shopping list's "already have" and options.
    pub show_have: bool,
    pub show_engineers: bool,
    pub show_list_have: bool,
    pub show_list_options: bool,
    /// The rolls at each grade, open to change (the pen).
    pub edit_rolls: bool,
    /// Engineers: the one whose whole way is open (journal EngineerID), and whether to scroll to it.
    pub engineer: Option<u32>,
    reveal: bool,
    /// Suits & weapons: the items open to their recipes (their symbols).
    open_items: Vec<&'static str>,
    /// "Where to get it" on the materials you're short of: the blueprint's, and the shopping list's.
    pub get_blueprint: WhereToGet,
    pub get_list: WhereToGet,
    /// Tech broker: broker filter, search text and "where to get it" panel for short ingredients.
    broker_filter: BrokerFilter,
    broker_search: String,
    get_broker: WhereToGet,
    /// Screenshot runs (`get`): open "where to get it" on the plan's first short material on the first frame.
    open_short: bool,
    /// Screenshot runs (`list`): two sample plans shown in place of an empty wishlist, so the shopping list shows, and
    /// for how many more frames to scroll to it. They live here, never in the settings, so nothing of them is saved.
    demo_list: Vec<WishItem>,
    reveal_list: u8,
}

impl EngineeringUi {
    /// `--tab` for screenshot runs: materials, onfoot (Materials › On foot), engineers (`engineers:selene` with that engineer's whole way open), suits
    /// (the first suit open),
    /// synthesis, merc (the planner on a Merc blueprint), rolls (the planner on four hull reinforcement packages, the
    /// rolls at each grade open), list (two sample plans in an empty wishlist, for its shopping list) or get (the planner
    /// on four hull reinforcement packages, with "where to get it" open on
    /// the first raw material it's short of, or else its first short one, scrolled into view).
    pub fn new(tab: Option<&str>) -> Self {
        if let Some(name) = tab.and_then(|t| t.strip_prefix("engineers:")) {
            let key = nexus_data::commodities::name_key(name);
            let engineer = eng::engineers().iter().find(|e| !key.is_empty() && nexus_data::commodities::name_key(&e.name).contains(&key)).map(|e| e.id);
            return EngineeringUi { tab: Tab::Engineers, engineer, reveal: true, ..Default::default() };
        }
        let tab = match tab {
            Some("materials") => Tab::Materials,
            Some("onfoot") => return EngineeringUi { tab: Tab::Materials, on_foot: true, ..Default::default() },
            Some("engineers") => Tab::Engineers,
            Some("tech-broker") | Some("techbroker") => Tab::TechBroker,
            Some("suits") => {
                // The first suit open to its recipes, so a screenshot shows them.
                let open_items = eng::odyssey_items().iter().find(|i| i.kind == OdysseyKind::Suit).map(|i| i.symbol).into_iter().collect();
                return EngineeringUi { tab: Tab::Odyssey, open_items, ..Default::default() };
            }
            Some("synthesis") => Tab::Synthesis,
            Some("merc") => {
                let blueprint = Some("cargoracks5c1_extended".into());
                return EngineeringUi { module: "Cargo Rack".into(), blueprint, ..Default::default() };
            }
            Some("rolls") => {
                let blueprint = Some("HullReinforcement_HeavyDuty".into());
                return EngineeringUi { module: "Hull Reinforcement Package".into(), blueprint, modules: 4, edit_rolls: true, ..Default::default() };
            }
            Some("list") => return EngineeringUi { blueprint: Some("FSD_LongRange".into()), demo_list: sample_plans(), reveal_list: 5, ..Default::default() },
            Some("get") => {
                // Four modules' worth: enough to be short of a raw material in most holds.
                let blueprint = Some("HullReinforcement_HeavyDuty".into());
                return EngineeringUi { module: "Hull Reinforcement Package".into(), blueprint, modules: 4, open_short: true, ..Default::default() };
            }
            _ => Tab::Planner,
        };
        EngineeringUi { tab, ..Default::default() }
    }
}

impl Default for EngineeringUi {
    fn default() -> Self {
        EngineeringUi {
            tab: Tab::Planner,
            filter: String::new(),
            on_foot: false,
            module: "FrameShiftDrive".into(),
            blueprint: None,
            from: 1,
            to: 5,
            modules: 1,
            experimental: None,
            cross_category: true,
            show_have: false,
            show_engineers: false,
            show_list_have: false,
            show_list_options: false,
            edit_rolls: false,
            engineer: None,
            reveal: false,
            open_items: Vec::new(),
            get_blueprint: WhereToGet::default(),
            get_list: WhereToGet::default(),
            broker_filter: BrokerFilter::All,
            broker_search: String::new(),
            get_broker: WhereToGet::default(),
            open_short: false,
            demo_list: Vec::new(),
            reveal_list: 0,
        }
    }
}

/// Everything the commander holds that engineering can consume: materials, micro-resources, cargo.
fn inventory_map(gs: &GameState) -> HashMap<String, i64> {
    let mut inv: HashMap<String, i64> = HashMap::new();
    let m = &gs.inventory.materials;
    for cat in [MaterialCategory::Raw, MaterialCategory::Manufactured, MaterialCategory::Encoded] {
        for (k, v) in m.map(cat) {
            *inv.entry(k.clone()).or_default() += *v;
        }
    }
    let l = &gs.inventory.ship_locker;
    for map in [&l.items, &l.components, &l.data, &l.consumables] {
        for (k, v) in map {
            *inv.entry(k.clone()).or_default() += v.count;
        }
    }
    for c in &gs.inventory.cargo.items {
        *inv.entry(c.symbol.clone()).or_default() += c.count;
    }
    inv
}

/// Returns true when settings changed (the wishlist, the rolls at each grade), so they get saved, and what a "where to
/// get it" panel asks the Market page to open.
/// The page's tabs, drawn in its header bar (`widgets::page_tabs`).
pub const TABS: [(Tab, &str); 6] = [
    (Tab::Planner, "Blueprint planner"),
    (Tab::Materials, "Materials"),
    (Tab::Engineers, "Engineers"),
    (Tab::TechBroker, "Tech broker"),
    (Tab::Odyssey, "Suits & weapons"),
    (Tab::Synthesis, "Synthesis"),
];

pub fn show(ui: &mut Ui, gs: &GameState, st: &mut EngineeringUi, wishlist: &mut Vec<WishItem>, prefs: &mut EngineeringPrefs, src: &Sources) -> (bool, Option<Goto>) {
    let mut changed = false;
    let mut goto = None;
    if let Some(t) = widgets::page_tabs(ui, st.tab, &TABS) {
        st.tab = t;
    }
    match st.tab {
        Tab::Planner => (changed, goto) = planner(ui, gs, st, wishlist, prefs, src),
        Tab::Materials => materials(ui, gs, st),
        Tab::Engineers => engineers(ui, gs, st),
        Tab::TechBroker => goto = tech_broker(ui, gs, st, src),
        Tab::Odyssey => odyssey(ui, gs, st),
        Tab::Synthesis => synthesis(ui, gs),
    }
    (changed, goto)
}

// ---------------------------------------------------------------------------------------------
// Layout

/// A table's heading row.
const HEAD_H: f32 = 30.0;
/// A table row of one line.
const LINE_ROW_H: f32 = 36.0;
/// A table row of two lines: a name over what it is.
const ROW_H: f32 = 50.0;
/// A name in a table: 14 pt Medium, as `widgets::NameCell` has it.
const NAME: Role = Role { weight: Weight::Medium, ..role::BODY };
/// The narrowest pane of the planner: below two of these side by side, the panes stack.
const PANE: f32 = 470.0;

/// Two panes side by side, each a stack of cards, when the page is wide enough for two [`PANE`]s; one under the other
/// when it isn't. `pane` draws pane 0, then pane 1.
fn panes(ui: &mut Ui, mut pane: impl FnMut(&mut Ui, usize)) {
    let avail = ui.available_width();
    if avail < 2.0 * PANE + widgets::GAP {
        pane(ui, 0);
        widgets::page_gap(ui);
        pane(ui, 1);
        return;
    }
    let width = (avail - widgets::GAP) / 2.0;
    let origin = ui.cursor().min;
    let mut bottom = origin.y;
    for i in 0..2 {
        let rect = Rect::from_min_size(Pos2::new(origin.x + i as f32 * (width + widgets::GAP), origin.y), Vec2::new(width, f32::INFINITY));
        let mut child = ui.new_child(egui::UiBuilder::new().id_salt(("engineering-pane", i)).max_rect(rect).layout(Layout::top_down(Align::Min)));
        pane(&mut child, i);
        bottom = bottom.max(child.min_rect().bottom());
    }
    ui.advance_cursor_after_rect(Rect::from_min_max(origin, Pos2::new(origin.x + avail, bottom)));
}

/// A cell's two lines: `first` (14 pt), and `second` under it in `DIM` (none when empty), each cut short when it doesn't
/// fit; centred in its row as a `NameCell` is.
fn two_lines(ui: &mut Ui, first: RichText, second: &str) {
    let height = role::BODY.line + if second.is_empty() { 0.0 } else { 1.0 + role::SECONDARY.line };
    centred(ui, height, |ui| {
        ui.spacing_mut().item_spacing.y = 1.0;
        ui.add(Label::new(first).truncate());
        if !second.is_empty() {
            ui.add(Label::new(role::SECONDARY.text(second)).truncate());
        }
    });
}

/// A block `height` tall, centred in a table cell (whose layout centres what has a known size; a plain `vertical` would
/// sit at the top of the row).
fn centred(ui: &mut Ui, height: f32, add: impl FnOnce(&mut Ui)) {
    ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), height), Layout::top_down(Align::Min), add);
}

/// A count in a table cell, right-aligned and tabular: a zero in `DIM`.
fn td_count(ui: &mut Ui, n: u64) {
    let text = group(n);
    widgets::td_num(ui, if n == 0 { role::BODY.with_color(pal::DIM).text(text) } else { role::BODY.text(text) });
}

fn group(n: u64) -> String {
    nexus_data::names::group_digits(i64::try_from(n).unwrap_or(i64::MAX))
}

// ---------------------------------------------------------------------------------------------
// Blueprint planner

/// Grade labels for segmented controls.
const GRADE_LABELS: [&str; 5] = ["G1", "G2", "G3", "G4", "G5"];

fn grade_options(grades: std::ops::RangeInclusive<u8>) -> Vec<(u8, &'static str)> {
    grades.filter_map(|g| GRADE_LABELS.get(usize::from(g).checked_sub(1)?).map(|l| (g, *l))).collect()
}

/// English name of a material, micro-resource or commodity symbol.
fn item_name(symbol: &str) -> String {
    Ingredient { symbol: symbol.to_string(), count: 0 }.name()
}

/// What a material, micro-resource or commodity is, under its name: "Raw · G3", "Goods", "Commodity".
fn item_kind(symbol: &str) -> String {
    if let Some(m) = nexus_data::materials::material(symbol) {
        format!("{} · G{}", m.kind.label(), m.grade)
    } else if let Some(r) = nexus_data::materials::micro_resource(symbol) {
        r.kind.label().to_string()
    } else if nexus_data::commodities::commodity(symbol).is_some() {
        "Commodity".to_string()
    } else {
        String::new()
    }
}

fn rolls_text(n: u32) -> String {
    if n == 1 { "1 roll".into() } else { format!("{n} rolls") }
}

/// The rolls a plan makes from grade `from` to `to` on one module.
fn rolls_in(rolls: &[u32; 5], from: u8, to: u8) -> u32 {
    (from.max(1)..=to.min(5)).map(|g| rolls[usize::from(g) - 1]).fold(0, u32::saturating_add)
}

/// What an experimental effect takes on `modules` modules (each gets its own).
fn experimental_cost(x: &eng::Experimental, modules: u32) -> impl Iterator<Item = (String, u32)> + '_ {
    x.cost.iter().map(move |i| (i.symbol.clone(), i.count.saturating_mul(modules)))
}

/// A plan as a wishlist item: its rolls at each grade, and on how many modules.
#[allow(clippy::too_many_arguments)]
fn wish_item(label: String, bp: &Blueprint, module: &str, from: u8, to: u8, rolls: [u32; 5], modules: u32, experimental: Option<String>) -> WishItem {
    WishItem {
        label,
        blueprint: bp.symbol.clone(),
        module: module.to_string(),
        from,
        to,
        rolls: rolls.iter().copied().max().unwrap_or(1),
        grade_rolls: rolls,
        modules,
        experimental,
    }
}

/// Adds `(symbol, count)` pairs to `into`, summing duplicates.
fn merge_into(into: &mut Vec<(String, u32)>, items: impl IntoIterator<Item = (String, u32)>) {
    for (s, n) in items {
        match into.iter_mut().find(|(k, _)| *k == s) {
            Some((_, c)) => *c = c.saturating_add(n),
            None => into.push((s, n)),
        }
    }
}

/// The planner: the plan's form over everything it scopes, then two panes: the blueprint (what it does, the rolls, what
/// it needs against what you hold, who can do it, the recipes) and your plan (upgrades from your ship, the wishlist and
/// its shopping list).
fn planner(ui: &mut Ui, gs: &GameState, st: &mut EngineeringUi, wishlist: &mut Vec<WishItem>, prefs: &mut EngineeringPrefs, src: &Sources) -> (bool, Option<Goto>) {
    let mut changed = false;
    let mut goto = None;
    let inv = inventory_map(gs);

    let bps = eng::blueprints_for_module(&st.module);
    let mut bp = st.blueprint.as_deref().and_then(|s| bps.iter().find(|b| b.is(s)).copied());
    if let Some(b) = bp {
        // MercGear blueprints start at G2, and a few blueprints stop below G5.
        st.to = st.to.clamp(b.min_grade(), b.max_grade());
        st.from = st.from.clamp(b.min_grade(), st.to);
    }
    let rolls = prefs.rolls();
    if plan_form(ui, st, &bps, &mut bp)
        && let Some(b) = bp
    {
        let label = format!("{} — {}", nexus_data::names::split_camel(&st.module), b.name);
        wishlist.push(wish_item(label, b, &st.module, st.from, st.to, rolls, st.modules, st.experimental.clone()));
        changed = true;
    }
    widgets::page_gap(ui);
    match bp {
        Some(b) => {
            let one = rolls_in(&rolls, st.from, st.to);
            let count = if st.modules > 1 { format!("{} in all", rolls_text(one.saturating_mul(st.modules))) } else { rolls_text(one) };
            widgets::results_note(ui, "engineering.plan", &plan_line(st, b), "", &count);
        }
        None => widgets::results_note(ui, "engineering.plan-start", "Pick a blueprint to see what it needs and who can do it.", "", ""),
    }
    widgets::page_gap(ui);
    panes(ui, |ui, i| {
        if i == 0 {
            match bp {
                Some(b) => {
                    let (c, g) = blueprint_pane(ui, gs, st, &inv, prefs, b, src);
                    changed |= c;
                    goto = goto.take().or(g);
                }
                None => {
                    card(ui, "", |ui| empty(ui, icon::WRENCH, "No blueprint picked", "Pick a module and a blueprint above: what it needs, who can do it and the recipe at each grade show here."));
                }
            }
        } else if wishlist.is_empty() && !st.demo_list.is_empty() {
            // A screenshot run's sample plans: shown, never saved, so what changes them isn't reported.
            let mut demo = std::mem::take(&mut st.demo_list);
            let (_, g) = plan_pane(ui, gs, st, &inv, &mut demo, prefs.rolls(), src);
            st.demo_list = demo;
            goto = goto.take().or(g);
        } else {
            let (c, g) = plan_pane(ui, gs, st, &inv, wishlist, prefs.rolls(), src);
            changed |= c;
            goto = goto.take().or(g);
        }
    });
    (changed, goto)
}

/// Two plans for the `list` screenshot run's wishlist: a frame shift drive's increased range, and heavy duty on four hull
/// reinforcement packages, at the top rank's rolls.
fn sample_plans() -> Vec<WishItem> {
    let plans = [("Frame Shift Drive", "FSD_LongRange", 1), ("Hull Reinforcement Package", "HullReinforcement_HeavyDuty", 4)];
    plans
        .into_iter()
        .filter_map(|(module, symbol, modules)| {
            let bp = eng::blueprint_for(module, symbol).or_else(|| eng::blueprint(symbol))?;
            Some(wish_item(format!("{module} — {}", bp.name), bp, module, bp.min_grade(), bp.max_grade(), eng::GRADE_ROLLS, modules, None))
        })
        .collect()
}

/// What the plan is, in a sentence under its form: the blueprint, the grades and on how many modules.
fn plan_line(st: &EngineeringUi, bp: &Blueprint) -> String {
    let grades = if st.from == st.to { format!("G{}", st.to) } else { format!("G{} to G{}", st.from, st.to) };
    let modules = if st.modules == 1 { "1 module".to_string() } else { format!("{} modules", st.modules) };
    let mut line = format!("{} on {}: {grades} on {modules}", bp.name, nexus_data::names::split_camel(&st.module));
    if let Some(x) = st.experimental.as_deref().and_then(eng::experimental) {
        line.push_str(&format!(", with {}", x.name));
    }
    line.push('.');
    line
}

/// The plan's form: the module and its blueprint, the grade to reach (and to start at), on how many modules, the
/// experimental effect, and Add to wishlist at the end. True when Add to wishlist was clicked.
fn plan_form(ui: &mut Ui, st: &mut EngineeringUi, bps: &[&'static Blueprint], bp: &mut Option<&'static Blueprint>) -> bool {
    let mut add = false;
    widgets::filter_card(ui, |f| {
        f.field("Module", "", |ui| {
            widgets::select(ui, "eng-module", &nexus_data::names::split_camel(&st.module), 230.0, |ui| {
                for m in eng::module_types() {
                    if ui.selectable_label(st.module == *m, nexus_data::names::split_camel(m)).clicked() && st.module != *m {
                        st.module = (*m).to_string();
                        st.blueprint = None;
                        st.experimental = None;
                        // Four hull reinforcement packages don't make four frame shift drives.
                        st.modules = 1;
                        *bp = None;
                    }
                }
            });
        });
        f.field("Blueprint", "Merc Coins blueprints are marked with a coin", |ui| {
            let shown = (*bp).map_or_else(|| "Pick a blueprint".to_string(), |b| blueprint_label(&b));
            widgets::select(ui, "eng-blueprint", &shown, 250.0, |ui| {
                for b in bps {
                    if ui.selectable_label(st.blueprint.as_deref() == Some(b.symbol.as_str()), blueprint_label(b)).clicked() {
                        st.blueprint = Some(b.symbol.clone());
                        (st.from, st.to) = (b.min_grade(), b.max_grade());
                        *bp = Some(*b);
                    }
                }
            });
        });
        let Some(b) = *bp else { return };
        let (lo, hi) = (b.min_grade(), b.max_grade());
        f.field("Upgrade to", "", |ui| {
            if widgets::segmented(ui, &mut st.to, &grade_options(lo..=hi)) {
                st.from = st.from.min(st.to);
            }
        });
        if lo < st.to {
            f.field("Start at", "For a module that already has some grades of this blueprint.", |ui| {
                widgets::segmented(ui, &mut st.from, &grade_options(lo..=st.to));
            });
        }
        f.field(
            &format!("Modules {}", icon::INFO),
            "How many modules get this blueprint, on one ship or several. Each is rolled on its own, so four hull reinforcement packages take four times the rolls and materials.",
            |ui| widgets::whole_field(ui, &mut st.modules, 1..=MAX_MODULES, Steps::By(1.0), ""),
        );
        let exps = eng::experimentals_for(&st.module);
        if !exps.is_empty() {
            f.field("Experimental effect", "", |ui| {
                let selected = st.experimental.as_deref().and_then(eng::experimental).map_or_else(|| "None".to_string(), |e| e.name.clone());
                widgets::select(ui, "eng-experimental", &selected, 220.0, |ui| {
                    ui.selectable_value(&mut st.experimental, None, "None");
                    for e in exps {
                        ui.selectable_value(&mut st.experimental, Some(e.symbol.clone()), &e.name);
                    }
                });
            });
        }
        f.action(|ui| add = widgets::action_tall(ui, &format!("{} Add to wishlist", icon::PLUS), Action::Primary).clicked());
    });
    add
}

/// A blueprint in a list: a Merc Coins one after a coin.
fn blueprint_label(b: &&'static Blueprint) -> String {
    if b.is_merc() { format!("{} {}", icon::COINS, b.name) } else { b.name.clone() }
}

/// The blueprint's pane: what it does at the grade planned and its rolls, what it needs against what you hold, who can
/// do it, and the recipe at each grade. Returns true when the rolls at each grade changed, and what a "where to get it"
/// panel asks the Market page to open.
fn blueprint_pane(ui: &mut Ui, gs: &GameState, st: &mut EngineeringUi, inv: &HashMap<String, i64>, prefs: &mut EngineeringPrefs, bp: &Blueprint, src: &Sources) -> (bool, Option<Goto>) {
    let mut changed = false;
    card(ui, "", |ui| {
        // What it is.
        ui.horizontal_wrapped(|ui| {
            ui.label(role::HEADING.text(&bp.name));
            if bp.is_merc() {
                widgets::badge(ui, &format!("{} Merc", icon::COINS), pal::TEXT);
            }
        });
        let what = match &bp.merc_module {
            Some(m) => format!("For the {m} you buy with Merc Coins. It comes at G1."),
            None if bp.is_merc() => "Each roll costs Merc Coins as well as materials.".to_string(),
            None => nexus_data::names::split_camel(&st.module),
        };
        ui.label(role::SECONDARY.text(what));
        if let Some(effects) = bp.effects.get(usize::from(st.to) - 1).filter(|e| !e.is_empty()) {
            widgets::block_gap(ui);
            ui.label(role::LABEL.text(format!("At G{}", st.to)));
            // What gets better in green, what gets worse in red: the sign says which way each goes.
            let tags: Vec<(String, Color32)> = effects.iter().map(|e| (format!("{} {}", e.property, e.value), if e.good { pal::GOOD } else { pal::BAD })).collect();
            widgets::badge_wrap(ui, tags.iter().map(|(t, c)| (t.as_str(), *c)));
        }
        widgets::divider(ui);
        changed = rolls_editor(ui, gs, st, prefs, bp);
    });
    widgets::page_gap(ui);

    // What it needs, against what you have.
    let rolls = prefs.rolls();
    let mut need = blueprint_shopping_by_grade(bp, st.from, st.to, &rolls, st.modules);
    if let Some(x) = st.experimental.as_deref().and_then(eng::experimental) {
        merge_into(&mut need, experimental_cost(x, st.modules));
    }
    let coins = blueprint_merc_coins_by_grade(bp, st.from, st.to, &rolls, st.modules);
    let reveal = std::mem::take(&mut st.open_short);
    if reveal {
        open_first_short(&mut st.get_blueprint, &need, inv);
    }
    let modules = if st.modules == 1 { String::new() } else { format!(" on {} modules", st.modules) };
    let note = format!("G{} to G{}{modules}, against what you hold", st.from, st.to);
    let get = Get { what: &mut st.get_blueprint, reveal };
    let goto = widgets::panel(ui, "What it needs", &note, |_| {}, |ui| needs(ui, gs, inv, &need, coins, &mut st.show_have, get, src, "eng-needs"));
    widgets::page_gap(ui);
    where_to_engineer(ui, gs, bp, st.to, &mut st.show_engineers);
    widgets::page_gap(ui);
    recipes(ui, bp);
    (changed, goto)
}

/// What a roll is, and why the counts differ by grade and rank.
const ROLLS_TIP: &str = "A roll is one craft at the engineer: it takes one set of the grade's materials. Since the game's August 2024 update (18.08) each roll fills a fixed share of its grade, set by the grade and your rank with the engineer, so luck no longer comes into it. At an engineer's top rank, G1 takes 1 roll and G5 takes 5. Below it, commanders report 5 rolls at the rank that opens a grade and one fewer for each rank above. The pen changes the counts, and Elite Nexus keeps yours for your next plans.";

/// The rolls planned at each of the plan's grades, on chips, and a pen that opens all five to change: the commander's
/// own counts, kept for later plans. Says when the journal's rank with the engineer for the plan needs more. Returns
/// true when the counts changed.
fn rolls_editor(ui: &mut Ui, gs: &GameState, st: &mut EngineeringUi, prefs: &mut EngineeringPrefs, bp: &Blueprint) -> bool {
    let before = prefs.rolls();
    let mut rolls = before;
    // The engineer the plan is likely rolled with: the unlocked one with the highest rank among those who offer it.
    let lead = bp
        .engineers_for_grade(st.to)
        .filter_map(|g| eng::engineer_by_name(&g.engineer))
        .filter(|e| unlocked(gs, e))
        .map(|e| (e, gs.cmdr.engineers.get(&e.id).and_then(|s| s.rank).map_or(1, |r| r.clamp(1, 5) as u8)))
        .max_by_key(|(_, r)| *r);
    let planned = st.from..=st.to;
    let short_at = |r: u8, rolls: &[u32; 5]| planned.clone().any(|g| eng::rolls_at_rank(g, r) > rolls[usize::from(g) - 1]);
    ui.horizontal(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let (glyph, tip) = if st.edit_rolls { (icon::CHECK, "Done") } else { (icon::PENCIL_SIMPLE, "Change the rolls at each grade") };
            if widgets::icon_button(ui, glyph, tip).clicked() {
                st.edit_rolls = !st.edit_rolls;
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.add(Label::new(role::CARD_TITLE.text(format!("Rolls at each grade {}", icon::INFO))).selectable(false)).on_hover_text(ROLLS_TIP);
            });
        });
    });
    ui.horizontal_wrapped(|ui| {
        for g in planned.clone() {
            let n = rolls[usize::from(g) - 1];
            if widgets::count_chip(ui, &format!("G{g}"), &n.to_string()).on_hover_text(format!("{} at G{g}: click to change", rolls_text(n))).clicked() {
                st.edit_rolls = !st.edit_rolls;
            }
        }
        let one = rolls_in(&rolls, st.from, st.to);
        let total = if st.modules > 1 { format!("{} a module, {} in all", rolls_text(one), one.saturating_mul(st.modules)) } else { rolls_text(one) };
        // Whole, on the next line when the chips leave no room.
        ui.add(Label::new(role::SECONDARY.text(total)).extend());
    });
    if st.edit_rolls {
        widgets::block_gap(ui);
        widgets::table(ui, "eng-rolls", |t| {
            t.vscroll(false)
                .column(Column::exact(64.0))
                .column(Column::exact(124.0))
                .column(widgets::flex_column(120.0))
                .header(HEAD_H, |mut h| {
                    h.col(|ui| widgets::th(ui, "Grade"));
                    h.col(|ui| widgets::th(ui, "Rolls"));
                    h.col(|ui| widgets::th(ui, "What commanders report"));
                })
                .body(|body| {
                    body.rows(40.0, 5, |mut row| {
                        let grade = row.index() as u8 + 1;
                        row.col(|ui| {
                            ui.label(role::BODY.text(format!("G{grade}")));
                        });
                        row.col(|ui| {
                            widgets::stepper(ui, &mut rolls[usize::from(grade) - 1], 1..=eng::MAX_ROLLS);
                        });
                        row.col(|ui| {
                            let detail = match grade {
                                5 => "5 rolls: only rank 5 opens it".to_string(),
                                _ => format!("{} at rank 5, up to 5 at rank {grade}", rolls_text(eng::rolls_at_rank(grade, 5))),
                            };
                            ui.add(Label::new(role::SECONDARY.text(detail)).truncate());
                        });
                    });
                });
        });
        ui.add_space(space::S8);
        ui.horizontal_wrapped(|ui| {
            if rolls != eng::GRADE_ROLLS && widgets::button(ui, "Top rank's counts").on_hover_text("1 roll at G1 up to 5 at G5, as at an engineer's rank 5").clicked() {
                rolls = eng::GRADE_ROLLS;
            }
            if let Some((e, r)) = lead.filter(|(_, r)| *r < 5) {
                let at = eng::grade_rolls_at_rank(r);
                if at != rolls && widgets::button(ui, &format!("For rank {r} with {}", e.name)).on_hover_text("Your rank with them, as your journal last reported it, and the rolls commanders report at that rank: until it climbs, grades take more").clicked() {
                    rolls = at;
                }
            }
        });
        widgets::footnote(ui, "Since the game's August 2024 update each roll fills a fixed share of its grade, set by your rank with the engineer rather than by luck (Frontier's update notes). The counts below the top rank are as commanders report them. Your counts are kept for your next plans.");
    } else if let Some((e, r)) = lead.filter(|(_, r)| *r < 5 && short_at(*r, &rolls)) {
        widgets::block_gap(ui);
        widgets::callout(ui, widgets::Tone::Info, &format!("Your rank with {} is {r} of 5:", e.name), &format!("until it climbs, these grades take more rolls than at the top rank, up to 5 each. The pen sets the counts for rank {r}."), "");
    } else if lead.is_none() && !gs.cmdr.engineers.is_empty() && short_at(1, &rolls) {
        widgets::block_gap(ui);
        widgets::callout(ui, widgets::Tone::Info, &format!("No engineer who does G{} works for you yet.", st.to), "With a new engineer each grade takes 5 rolls until your rank climbs: the pen changes the counts.", "");
    }
    if rolls == before {
        return false;
    }
    prefs.rolls = rolls;
    true
}

/// One row of a needs table: what (a symbol, for "where to get it"; none for Merc Coins), its name and what it is, what
/// you have (none: not known) and what's needed.
struct NeedRow {
    symbol: Option<String>,
    name: String,
    kind: String,
    have: Option<u64>,
    need: u64,
}

impl NeedRow {
    fn short(&self) -> u64 {
        self.have.map_or(0, |h| self.need.saturating_sub(h))
    }
}

/// What a plan needs against what you have: figures for what's in hand and what's short with a meter under them, a
/// line saying where that leaves you, and a table of what you're short of (each with "where to get it", its panel right
/// under its row), then one line that opens what you already have enough of. Returns what a "where to get it" panel
/// asks the Market page to open.
#[allow(clippy::too_many_arguments)]
fn needs(ui: &mut Ui, gs: &GameState, inv: &HashMap<String, i64>, need: &[(String, u32)], coins: u32, show_have: &mut bool, get: Get<'_>, src: &Sources, id: &str) -> Option<Goto> {
    let have = |s: &str| u64::try_from(*inv.get(&s.to_ascii_lowercase()).unwrap_or(&0)).unwrap_or(0);
    let (short, enough): (Vec<_>, Vec<_>) = need.iter().partition(|(s, n)| have(s) < u64::from(*n));
    let balance = merc_coin_balance(gs);
    let coins_short = balance.map_or(0, |b| u64::from(coins).saturating_sub(b));
    let row = |(s, n): &&(String, u32)| NeedRow { symbol: Some(s.clone()), name: item_name(s), kind: item_kind(s), have: Some(have(s)), need: u64::from(*n) };

    let total: u64 = need.iter().map(|(_, n)| u64::from(*n)).sum();
    let in_hand: u64 = need.iter().map(|(s, n)| have(s).min(u64::from(*n))).sum();
    let (held, short_n) = (format!("{} / {}", group(in_hand), group(total)), short.len().to_string());
    let coins_text = group(u64::from(coins));
    let mut figures = vec![Figure::new(&held, "Materials in hand").zero(in_hand == 0), Figure::new(&short_n, "Materials short").zero(short.is_empty())];
    if coins > 0 {
        figures.push(Figure::new(&coins_text, "Merc Coins it takes"));
    }
    widgets::figure_row(ui, &figures);
    if total > 0 {
        ui.add_space(space::S8);
        widgets::bar(ui, in_hand as f32 / total as f32, widgets::neutral(), 6.0, None);
    }
    ui.add_space(space::S8);
    let mut gaps = Vec::new();
    match short.len() {
        0 => {}
        1 => gaps.push("1 material".to_string()),
        n => gaps.push(format!("{n} materials")),
    }
    if coins_short > 0 {
        gaps.push(format!("{coins_short} Merc Coins"));
    }
    if !gaps.is_empty() {
        widgets::status_dot(ui, pal::WARN, &format!("Short of {}", gaps.join(" and ")));
    } else if coins > 0 && balance.is_none() {
        widgets::status_dot(ui, pal::BLUE, &format!("You have the materials; it also takes {coins} Merc Coins"));
    } else {
        widgets::status_dot(ui, pal::GOOD, "You have everything it needs");
    }

    let mut rows: Vec<NeedRow> = Vec::new();
    if coins > 0 {
        let kind = if balance.is_none() { "Your balance shows after you next log in." } else { "Your balance at your last login" };
        rows.push(NeedRow { symbol: None, name: "Merc Coins".into(), kind: kind.into(), have: balance, need: u64::from(coins) });
    }
    rows.extend(short.iter().map(row));
    let mut goto = None;
    if !rows.is_empty() {
        widgets::block_gap(ui);
        goto = need_tables(ui, gs, src, id, &rows, Some(get.what), get.reveal);
    }
    if !enough.is_empty() {
        ui.add_space(space::S8);
        let label = match (enough.len(), short.is_empty()) {
            (1, false) => "1 more you already have".to_string(),
            (n, false) => format!("{n} more you already have"),
            (n, true) => format!("All {n} materials in hand"),
        };
        if widgets::disclosure(ui, show_have, &label) {
            let rows: Vec<NeedRow> = enough.iter().map(row).collect();
            need_table(ui, &format!("{id}-have"), &rows, true, None);
        }
    }
    goto
}

/// A list's "where to get it" panels, and whether to scroll the open one into view (a screenshot run's first frame).
struct Get<'a> {
    what: &'a mut WhereToGet,
    reveal: bool,
}

/// A needs table, with "where to get it" open under its row: the table is cut in two there, the panel between the
/// halves, so it sits right under what it's for. `reveal` scrolls the panel into view.
fn need_tables(ui: &mut Ui, gs: &GameState, src: &Sources, id: &str, rows: &[NeedRow], mut get: Option<&mut WhereToGet>, reveal: bool) -> Option<Goto> {
    let open = get.as_deref().and_then(|g| rows.iter().position(|r| r.symbol.as_deref().is_some_and(|s| g.is_open(s))));
    let Some(i) = open else {
        need_table(ui, id, rows, true, get);
        return None;
    };
    need_table(ui, id, &rows[..=i], true, get.as_deref_mut());
    let mut goto = None;
    if let (Some(g), Some(symbol)) = (get.as_deref_mut(), rows[i].symbol.as_deref()) {
        ui.add_space(space::S4);
        let shown = ui.scope(|ui| g.panel(ui, gs, src, symbol));
        goto = shown.inner;
        if reveal {
            ui.scroll_to_rect(shown.response.rect, Some(Align::TOP));
        }
        ui.add_space(space::S4);
    }
    if i + 1 < rows.len() {
        need_table(ui, &format!("{id}-after"), &rows[i + 1..], false, get);
    }
    goto
}

/// The rows of a needs table: the name over what it is, what you have and what's needed, how many more, and the "where
/// to get it" button when there's a `get` (with `head`, the heading row first).
fn need_table(ui: &mut Ui, id: &str, rows: &[NeedRow], head: bool, mut get: Option<&mut WhereToGet>) {
    let button = get.is_some();
    widgets::table(ui, id, |t| {
        let t = t.vscroll(false).column(widgets::flex_column(130.0)).column(Column::exact(58.0)).column(Column::exact(58.0)).column(Column::exact(72.0));
        let t = if button { t.column(Column::exact(32.0)) } else { t };
        let draw = |body: widgets::Body<'_>| {
            body.rows(ROW_H, rows.len(), |mut row| {
                let Some(r) = rows.get(row.index()) else { return };
                row.col(|ui| two_lines(ui, NAME.text(&r.name), &r.kind));
                row.col(|ui| match r.have {
                    Some(h) => td_count(ui, h),
                    None => {
                        widgets::td_num(ui, role::BODY.with_color(pal::DIM).text("—"));
                    }
                });
                row.col(|ui| td_count(ui, r.need));
                row.col(|ui| {
                    match (r.have, r.short()) {
                        (None, _) => widgets::td_num(ui, role::BODY.with_color(pal::DIM).text("—")),
                        (Some(_), 0) => widgets::td_num(ui, role::BODY.with_color(pal::GOOD).text(icon::CHECK)).on_hover_text("Enough"),
                        (Some(_), n) => widgets::td_num(ui, role::BODY.with_color(pal::WARN).text(format!("{} more", group(n)))),
                    };
                });
                if button {
                    row.col(|ui| {
                        if let (Some(g), Some(s)) = (get.as_deref_mut(), r.symbol.as_deref()) {
                            g.button(ui, s);
                        }
                    });
                }
            });
        };
        if head {
            t.header(HEAD_H, |mut h| {
                h.col(|ui| widgets::th(ui, "Material"));
                h.col(|ui| widgets::right(ui, |ui| widgets::th(ui, "Have")));
                h.col(|ui| widgets::right(ui, |ui| widgets::th(ui, "Need")));
                h.col(|ui| widgets::right(ui, |ui| widgets::th(ui, "Short")));
                if button {
                    h.col(|_| {});
                }
            })
            .body(draw);
        } else {
            t.body(draw);
        }
    });
}

/// One roll's recipe at each grade, as a table: the grade (and its Merc Coins), and what a roll takes as tags.
fn recipes(ui: &mut Ui, bp: &Blueprint) {
    let merc = bp.is_merc();
    let note = if merc { "One roll at each grade, with its Merc Coins" } else { "One roll at each grade" };
    widgets::panel(ui, "Recipe for each grade", note, |_| {}, |ui| {
        let grades: Vec<(u8, Vec<String>)> = (1u8..)
            .zip(&bp.grades)
            .filter(|(_, g)| !g.is_empty())
            .map(|(grade, ings)| (grade, ings.iter().map(|i| if i.count == 1 { i.name() } else { format!("{} × {}", i.count, i.name()) }).collect()))
            .collect();
        let ctx = ui.ctx().clone();
        widgets::table(ui, "eng-recipes", |t| {
            let t = t.vscroll(false).column(Column::exact(44.0));
            let t = if merc { t.column(Column::exact(78.0)) } else { t };
            t.column(widgets::flex_column(140.0))
                .header(HEAD_H, |mut h| {
                    h.col(|ui| widgets::th(ui, "Grade"));
                    if merc {
                        h.col(|ui| widgets::right(ui, |ui| widgets::th(ui, "Merc Coins")));
                    }
                    h.col(|ui| widgets::th(ui, "A roll takes"));
                })
                .body(|body| {
                    let width = body.widths().last().copied().unwrap_or(200.0);
                    let heights: Vec<f32> = grades.iter().map(|(_, tags)| (widgets::badge_wrap_height(&ctx, tags.iter().map(String::as_str), width) + 2.0 * space::S8).max(LINE_ROW_H)).collect();
                    body.heterogeneous_rows(heights.into_iter(), |mut row| {
                        let Some((grade, tags)) = grades.get(row.index()) else { return };
                        row.col(|ui| {
                            ui.label(role::BODY.text(format!("G{grade}")));
                        });
                        if merc {
                            row.col(|ui| td_count(ui, u64::from(bp.merc_coins_for(*grade))));
                        }
                        row.col(|ui| widgets::badge_wrap(ui, tags.iter().map(|t| (t.as_str(), pal::TEXT))));
                    });
                });
        });
    });
}

/// The engineers who do the target grade, as a table (unlocked first, then the nearest): the first one, the others one
/// click deeper.
fn where_to_engineer(ui: &mut Ui, gs: &GameState, bp: &Blueprint, grade: u8, show_all: &mut bool) {
    let here = gs.location.star_pos;
    let dist = |e: &eng::Engineer| here.map(|p| nexus_model::location::distance(p, e.pos)).unwrap_or(0.0);
    let mut list: Vec<(&eng::Engineer, u8)> = bp.engineers_for_grade(grade).filter_map(|g| eng::engineer_by_name(&g.engineer).map(|e| (e, g.max_grade))).collect();
    list.sort_by(|a, b| unlocked(gs, b.0).cmp(&unlocked(gs, a.0)).then_with(|| dist(a.0).total_cmp(&dist(b.0))));
    widgets::panel(ui, &format!("Who can do G{grade}"), "Those who work for you first, then the nearest", |_| {}, |ui| {
        if list.is_empty() {
            ui.label(role::SECONDARY.text(format!("No engineer offers G{grade} of this blueprint.")));
            return;
        }
        let shown = if *show_all { list.len() } else { 1 };
        // Nothing before the journal has listed the commander's engineers.
        let listed = !gs.cmdr.engineers.is_empty();
        widgets::table(ui, "eng-who", |t| {
            t.vscroll(false)
                .column(widgets::flex_column(136.0))
                .column(Column::exact(70.0))
                .column(Column::exact(52.0))
                .column(Column::exact(140.0))
                .header(HEAD_H, |mut h| {
                    h.col(|ui| widgets::th(ui, "Engineer"));
                    h.col(|ui| widgets::right(ui, |ui| widgets::th(ui, "Distance")));
                    h.col(|ui| widgets::right(ui, |ui| widgets::th(ui, "Up to")));
                    h.col(|ui| {
                        // Set off from the figures before it.
                        ui.add_space(space::S12);
                        widgets::th(ui, "You");
                    });
                })
                .body(|body| {
                    body.rows(58.0, shown, |mut row| {
                        let Some((e, max)) = list.get(row.index()) else { return };
                        row.col(|ui| {
                            NameCell::new(icon::WRENCH, &e.name).system(&e.system).plain().show(ui);
                        });
                        row.col(|ui| match here {
                            Some(p) => {
                                widgets::td_num(ui, format!("{} ly", group(nexus_model::location::distance(p, e.pos).round() as u64)));
                            }
                            None => {
                                widgets::td_num(ui, role::BODY.with_color(pal::DIM).text("—"));
                            }
                        });
                        row.col(|ui| {
                            widgets::td_num(ui, format!("G{max}"));
                        });
                        row.col(|ui| {
                            ui.add_space(space::S12);
                            if listed {
                                let (text, tint) = standing(gs, e);
                                let r = widgets::status_dot(ui, tint, &text);
                                if let Some(s) = e.next_step(progress(gs, e)) {
                                    r.on_hover_text(format!("{}: {}", s.label(), e.step(s)));
                                }
                            } else {
                                ui.label(role::SECONDARY.text("—"));
                            }
                        });
                    });
                });
        });
        if list.len() > 1 {
            ui.add_space(space::S8);
            let label = if list.len() == 2 { "1 other engineer".to_string() } else { format!("{} other engineers", list.len() - 1) };
            widgets::disclosure(ui, show_all, &label);
        }
    });
}

/// Where the commander stands with an engineer: `Progress` from the journal's `EngineerProgress` ("Known", "Invited",
/// "Unlocked"…), `None` when the journal doesn't list them.
fn progress<'a>(gs: &'a GameState, e: &Engineer) -> Option<&'a str> {
    gs.cmdr.engineers.get(&e.id).map(|s| s.progress.as_str()).filter(|p| !p.is_empty())
}

fn unlocked(gs: &GameState, e: &eng::Engineer) -> bool {
    progress(gs, e) == Some("Unlocked")
}

/// The plan's pane: upgrades for the modules on your ship, the wishlist, and its shopping list. Returns true when the
/// wishlist changed, and what a "where to get it" panel asks the Market page to open.
fn plan_pane(ui: &mut Ui, gs: &GameState, st: &mut EngineeringUi, inv: &HashMap<String, i64>, wishlist: &mut Vec<WishItem>, rolls: [u32; 5], src: &Sources) -> (bool, Option<Goto>) {
    let mut changed = from_your_ship(ui, gs, wishlist, rolls);
    widgets::page_gap(ui);
    let count = match wishlist.len() {
        // The empty state says it.
        0 => String::new(),
        1 => "1 plan".to_string(),
        n => format!("{n} plans"),
    };
    widgets::panel(ui, "Wishlist", &count, |_| {}, |ui| changed |= wishlist_rows(ui, wishlist));
    let mut goto = None;
    if !wishlist.is_empty() {
        widgets::page_gap(ui);
        goto = shopping_list(ui, gs, st, inv, wishlist, src);
    }
    (changed, goto)
}

/// Upgrades for the engineered modules on the current ship, each one click from the wishlist. The same module with the
/// same blueprint at the same grade is one row (four hull reinforcement packages), added as one plan for all of them.
fn from_your_ship(ui: &mut Ui, gs: &GameState, wishlist: &mut Vec<WishItem>, rolls: [u32; 5]) -> bool {
    let Some(ship) = gs.fleet.current() else {
        widgets::panel(ui, "From your ship", "", |_| {}, |ui| {
            ui.label(role::SECONDARY.text("No ship loadout yet."));
        });
        return false;
    };
    // (name, module type, blueprint, grade it has, how many)
    let mut upgrades: Vec<(String, &'static str, &'static Blueprint, u32, u32)> = Vec::new();
    for m in &ship.modules {
        let Some(e) = m.engineering.as_ref() else { continue };
        let Some(bp) = eng::blueprint_for(&m.item, &e.blueprint).or_else(|| eng::blueprint(&e.blueprint)) else { continue };
        if e.level >= u32::from(bp.max_grade()) {
            continue;
        }
        let kind = eng::module_type(&m.item).unwrap_or("");
        let name = nexus_data::outfitting::display_name(&m.item);
        match upgrades.iter_mut().find(|u| u.1 == kind && std::ptr::eq(u.2, bp) && u.3 == e.level) {
            Some(u) => {
                u.4 += 1;
                // Sizes or classes differ: the module type names them all.
                if u.0 != name {
                    u.0 = kind.to_string();
                }
            }
            None => upgrades.push((name, kind, bp, e.level, 1)),
        }
    }
    let note = "Engineered modules on your ship below their blueprint's top grade";
    let mut changed = false;
    widgets::panel(ui, "From your ship", note, |_| {}, |ui| {
        if upgrades.is_empty() {
            ui.label(role::SECONDARY.text("Every engineered module on this ship is at its top grade."));
            return;
        }
        widgets::table(ui, "eng-ship", |t| {
            t.vscroll(false).column(widgets::flex_column(160.0)).column(Column::exact(64.0)).body(|body| {
                body.rows(ROW_H, upgrades.len(), |mut row| {
                    let Some((name, kind, bp, level, count)) = upgrades.get(row.index()) else { return };
                    let top = bp.max_grade();
                    let title = if *count > 1 { format!("{count} × {name}") } else { name.clone() };
                    row.col(|ui| two_lines(ui, NAME.text(&title), &format!("{} · G{level} to G{top}", bp.name)));
                    row.col(|ui| {
                        widgets::right(ui, |ui| {
                            if widgets::button(ui, "Add").on_hover_text("Add it to the wishlist, on every module counted").clicked() {
                                // The wishlist row says on how many modules.
                                let from = u8::try_from(level + 1).unwrap_or(top).min(top);
                                wishlist.push(wish_item(format!("{name} — {}", bp.name), bp, kind, from, top, rolls, *count, None));
                                changed = true;
                            }
                        });
                    });
                });
            });
        });
    });
    changed
}

/// The wishlist as a table: each plan with its grades and rolls, and a button that removes it. Returns true when an
/// item was removed.
fn wishlist_rows(ui: &mut Ui, wishlist: &mut Vec<WishItem>) -> bool {
    if wishlist.is_empty() {
        empty(ui, icon::LIST_BULLETS, "Nothing planned yet", "Add a blueprint, and everything your plan needs adds up here.");
        return false;
    }
    let mut remove = None;
    widgets::table(ui, "eng-wishlist", |t| {
        t.vscroll(false).column(widgets::flex_column(160.0)).column(Column::exact(32.0)).body(|body| {
            body.rows(ROW_H, wishlist.len(), |mut row| {
                let i = row.index();
                let Some(w) = wishlist.get(i) else { return };
                let grades = if w.from == w.to { format!("G{}", w.to) } else { format!("G{} to G{}", w.from, w.to) };
                let rolls = rolls_text(rolls_in(&w.rolls_by_grade(), w.from, w.to));
                let mut detail = match w.module_count() {
                    1 => format!("{grades}, {rolls}"),
                    n => format!("{grades} on {n} modules, {rolls} each"),
                };
                if let Some(x) = w.experimental.as_deref().and_then(eng::experimental) {
                    detail = format!("{detail} · {}", x.name);
                }
                row.col(|ui| two_lines(ui, NAME.text(&w.label), &detail));
                row.col(|ui| {
                    if widgets::icon_button(ui, icon::TRASH, "Remove").clicked() {
                        remove = Some(i);
                    }
                });
            });
        });
    });
    match remove {
        Some(i) => {
            wishlist.remove(i);
            true
        }
        None => false,
    }
}

/// Everything the wishlist needs against what you have, and the trades that cover the gaps. Returns what a "where to
/// get it" panel asks the Market page to open.
fn shopping_list(ui: &mut Ui, gs: &GameState, st: &mut EngineeringUi, inv: &HashMap<String, i64>, wishlist: &[WishItem], src: &Sources) -> Option<Goto> {
    let mut need: Vec<(String, u32)> = Vec::new();
    let mut coins = 0u32;
    for w in wishlist {
        let (rolls, modules) = (w.rolls_by_grade(), w.module_count());
        if let Some(bp) = eng::blueprint_for(&w.module, &w.blueprint).or_else(|| eng::blueprint(&w.blueprint)) {
            merge_into(&mut need, blueprint_shopping_by_grade(bp, w.from, w.to, &rolls, modules));
            coins = coins.saturating_add(blueprint_merc_coins_by_grade(bp, w.from, w.to, &rolls, modules));
        }
        if let Some(x) = w.experimental.as_deref().and_then(eng::experimental) {
            merge_into(&mut need, experimental_cost(x, modules));
        }
    }
    let mut goto = None;
    let reveal = st.reveal_list > 0;
    st.reveal_list = st.reveal_list.saturating_sub(1);
    let panel = ui.scope(|ui| widgets::panel(ui, "Shopping list", "Everything the wishlist needs, against what you hold", |_| {}, |ui| {
        if need.is_empty() {
            ui.label(role::SECONDARY.text("Nothing needed yet."));
            return;
        }
        goto = needs(ui, gs, inv, &need, coins, &mut st.show_list_have, Get { what: &mut st.get_list, reveal: false }, src, "eng-list");
        let plan = plan_shopping_with(&need, inv, &ShoppingOptions { cross_category: st.cross_category, ..Default::default() });
        if !plan.trades.is_empty() {
            widgets::divider(ui);
            ui.label(role::CARD_TITLE.text("Trade at a material trader"));
            ui.add_space(space::S4);
            widgets::table(ui, "eng-trades", |t| {
                t.vscroll(false)
                    .column(widgets::flex_column(110.0))
                    .column(Column::exact(20.0))
                    .column(widgets::flex_column(110.0))
                    .column(Column::exact(104.0))
                    .header(HEAD_H, |mut h| {
                        h.col(|ui| widgets::th(ui, "Give"));
                        h.col(|_| {});
                        h.col(|ui| widgets::th(ui, "Get"));
                        h.col(|ui| widgets::th(ui, "Trader"));
                    })
                    .body(|body| {
                        body.rows(LINE_ROW_H, plan.trades.len(), |mut row| {
                            let Some(t) = plan.trades.get(row.index()) else { return };
                            let trader = match t.trader {
                                MaterialKind::Raw => "Raw",
                                MaterialKind::Manufactured => "Manufactured",
                                MaterialKind::Encoded => "Encoded",
                            };
                            row.col(|ui| {
                                ui.add(Label::new(role::BODY.text(format!("{} × {}", t.give_qty, item_name(&t.give)))).truncate());
                            });
                            row.col(|ui| {
                                ui.label(role::BODY.with_color(pal::DIM).text(icon::ARROW_RIGHT));
                            });
                            row.col(|ui| {
                                ui.add(Label::new(role::BODY.text(format!("{} × {}", t.receive_qty, item_name(&t.receive)))).truncate());
                            });
                            row.col(|ui| {
                                ui.add(Label::new(role::SECONDARY.text(trader)).truncate());
                            });
                        });
                    });
            });
        }
        let unresolved = still_to_find(&plan.unresolved);
        if !unresolved.is_empty() {
            widgets::divider(ui);
            ui.label(role::CARD_TITLE.text("Still to find"));
            ui.add_space(space::S4);
            let over_cap = unresolved.iter().any(|u| u.over_cap > 0);
            widgets::table(ui, "eng-unresolved", |t| {
                let mut t = t.vscroll(false).column(widgets::flex_column(140.0)).column(Column::exact(90.0));
                if over_cap {
                    t = t.column(widgets::flex_column(160.0));
                }
                t.body(|body| {
                    body.rows(LINE_ROW_H, unresolved.len(), |mut row| {
                        let Some(u) = unresolved.get(row.index()) else { return };
                        row.col(|ui| {
                            ui.add(Label::new(role::BODY.text(item_name(&u.symbol))).truncate());
                        });
                        row.col(|ui| {
                            widgets::td_num(ui, role::BODY.with_color(pal::WARN).text(format!("{} more", u.qty)));
                        });
                        if over_cap {
                            row.col(|ui| {
                                if let Some(why) = cap_note(u) {
                                    ui.add_space(space::S12);
                                    ui.add(Label::new(role::SECONDARY.text(why.0)).truncate()).on_hover_text(why.1);
                                }
                            });
                        }
                    });
                });
            });
        }
        ui.add_space(space::S8);
        if widgets::disclosure(ui, &mut st.show_list_options, "Options") {
            widgets::toggle(ui, &mut st.cross_category, "Trade across categories (costs 6× more)");
        }
    }));
    if reveal {
        // The `list` screenshot run: its end, where the trades are.
        ui.scroll_to_rect(panel.response.rect, Some(Align::BOTTOM));
    }
    goto
}

/// A material the trades leave short, once however many reasons the plan gives for it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct StillToFind {
    symbol: String,
    /// Tonnes or units still to find, in all.
    qty: u32,
    /// Of `qty`, how many are more than its storage cap lets you hold at once.
    over_cap: u32,
}

/// The plan's shortfalls with one row a material: a need above the storage cap comes back as two (what trades couldn't
/// cover, and the part above the cap), which listed the material twice.
fn still_to_find(unresolved: &[nexus_data::trader::Unresolved]) -> Vec<StillToFind> {
    let mut out: Vec<StillToFind> = Vec::new();
    for u in unresolved {
        let i = match out.iter().position(|s| s.symbol == u.symbol) {
            Some(i) => i,
            None => {
                out.push(StillToFind { symbol: u.symbol.clone(), qty: 0, over_cap: 0 });
                out.len() - 1
            }
        };
        out[i].qty = out[i].qty.saturating_add(u.qty);
        if u.reason == nexus_data::trader::UnresolvedReason::ExceedsCap {
            out[i].over_cap = out[i].over_cap.saturating_add(u.qty);
        }
    }
    out
}

/// Why part of a material can't be had at once: what the row says, and its tooltip.
fn cap_note(u: &StillToFind) -> Option<(String, String)> {
    if u.over_cap == 0 {
        return None;
    }
    let cap = nexus_data::materials::material(&u.symbol).map_or(0, |m| m.cap());
    let line = if cap > 0 { format!("{} over the {cap} you can hold", u.over_cap) } else { format!("{} over what you can hold", u.over_cap) };
    Some((line, "The wishlist needs more of this than its storage cap lets you hold at once: engineer in batches, collecting more between them.".into()))
}

/// Opens "where to get it" on the first raw material of `need` you're short of, or else the first of anything (the
/// `get` screenshot run).
fn open_first_short(get: &mut WhereToGet, need: &[(String, u32)], inv: &HashMap<String, i64>) {
    let short = |s: &&(String, u32)| *inv.get(&s.0.to_ascii_lowercase()).unwrap_or(&0) < i64::from(s.1);
    let raw = |s: &&(String, u32)| nexus_data::materials::material(&s.0).is_some_and(|m| m.kind == MaterialKind::Raw);
    if let Some((symbol, _)) = need.iter().filter(short).find(raw).or_else(|| need.iter().find(short)) {
        get.open(symbol);
    }
}

/// Merc Coins at the last login: the journal's Statistics event is the only place the game writes them.
fn merc_coin_balance(gs: &GameState) -> Option<u64> {
    gs.cmdr.statistics.as_ref()?.bank_account.get("MercCoins_Current")?.as_u64()
}

// ---------------------------------------------------------------------------------------------
// Materials

/// What you hold of a material against its cap, from this share up: the meter turns yellow and says so.
const NEAR_CAP: f32 = 0.9;

/// Materials: a filter, what each kind comes to, then a table for each kind with every material by grade against its
/// cap.
fn materials(ui: &mut Ui, gs: &GameState, st: &mut EngineeringUi) {
    let hint = if st.on_foot { "Filter by name or use" } else { "Filter materials" };
    widgets::filter_card(ui, |f| {
        let tip = "Ship: raw, manufactured and encoded materials, for ship engineering and synthesis. On foot: the goods, assets and data in your ship locker, for suits and weapons.";
        f.field("Materials", tip, |ui| widgets::segmented(ui, &mut st.on_foot, &[(false, "Ship"), (true, "On foot")]));
        f.field("Filter", "", |ui| widgets::search_field(ui, &mut st.filter, hint, 280.0));
    });
    if st.on_foot {
        on_foot(ui, gs, st);
        return;
    }
    let filter = st.filter.to_ascii_lowercase();
    let m = &gs.inventory.materials;
    let kinds = [(MaterialCategory::Raw, MaterialKind::Raw), (MaterialCategory::Manufactured, MaterialKind::Manufactured), (MaterialCategory::Encoded, MaterialKind::Encoded)];
    // (name, grade, count) for every known material of each kind, including ones you have none of.
    let lists: Vec<Vec<(String, u8, i64)>> = kinds
        .iter()
        .map(|(cat, kind)| {
            let mut items: Vec<(String, u8, i64)> =
                nexus_data::materials::all().iter().filter(|mat| mat.kind == *kind).map(|mat| (mat.name.clone(), mat.grade, *m.map(*cat).get(&mat.symbol).unwrap_or(&0))).collect();
            if items.is_empty() {
                items = m.map(*cat).iter().map(|(k, v)| (m.display_name(k), 0, *v)).collect();
            }
            items.retain(|(n, _, _)| filter.is_empty() || n.to_ascii_lowercase().contains(&filter));
            items.sort_by(|a, b| a.1.cmp(&b.1).then(a.0.cmp(&b.0)));
            items
        })
        .collect();
    let shown: usize = lists.iter().map(Vec::len).sum();
    let near = |items: &[(String, u8, i64)]| items.iter().filter(|(_, g, n)| fill(*g, *n) >= NEAR_CAP).count();
    let what = if filter.is_empty() {
        "Every material of each kind by grade, against the most you can hold of it: 300 at G1 down to 100 at G5.".to_string()
    } else {
        format!("Materials whose name has \u{201c}{}\u{201d}, against the most you can hold of each.", st.filter.trim())
    };
    let count = if shown == 1 { "1 material".to_string() } else { format!("{shown} materials") };
    widgets::page_gap(ui);
    widgets::results_note(ui, "engineering.materials", &what, "", &count);
    widgets::page_gap(ui);
    widgets::cards(ui, 3, 340.0, |c| {
        for (i, ((cat, _), items)) in kinds.iter().zip(&lists).enumerate() {
            c.add(|ui| {
                let at_cap = near(items);
                let note = match at_cap {
                    0 => format!("{} held", group(u64::try_from(m.total(*cat)).unwrap_or(0))),
                    n => format!("{} held · {n} near or at the cap", group(u64::try_from(m.total(*cat)).unwrap_or(0))),
                };
                widgets::panel(ui, cat.label(), &note, |_| {}, |ui| {
                    if items.is_empty() {
                        ui.label(role::SECONDARY.text("None match the filter."));
                        return;
                    }
                    material_table(ui, i, items);
                });
            });
        }
    });
}

/// How full a material is against its grade's cap, 0 to 1 (0 for an unknown grade).
fn fill(grade: u8, n: i64) -> f32 {
    let cap = nexus_data::materials::cap(grade);
    if cap == 0 { 0.0 } else { (n as f32 / cap as f32).clamp(0.0, 1.0) }
}

/// A line of a materials table: a grade's heading, or a material (its index in the list).
enum MaterialLine {
    Grade(u8),
    Item(usize),
}

/// One kind's materials under a heading for each grade (its rarity and the most you can hold of it): each name (`DIM`
/// for none) and how many you hold, with a small meter that stays neutral until 90 % of the cap and then turns yellow,
/// with "Full" or "Near cap" before the figure.
fn material_table(ui: &mut Ui, i: usize, items: &[(String, u8, i64)]) {
    let mut lines = Vec::new();
    for (j, (_, grade, _)) in items.iter().enumerate() {
        if *grade > 0 && (j == 0 || items[j - 1].1 != *grade) {
            lines.push(MaterialLine::Grade(*grade));
        }
        lines.push(MaterialLine::Item(j));
    }
    let heights: Vec<f32> = lines.iter().map(|l| if matches!(l, MaterialLine::Grade(_)) { 36.0 } else { 32.0 }).collect();
    // The count column as wide as its widest figure ("Near cap · 250" and the meter, or "Up to 300"), not a fixed 150
    // that cut long names 80 to 100 pt before their count.
    let count_w = {
        let p = ui.painter();
        let figure = items
            .iter()
            .map(|(_, grade, n)| {
                let cap = nexus_data::materials::cap(*grade);
                let word = if *n > 0 && cap > 0 && i64::from(cap) <= *n { "Full · " } else if *n > 0 && fill(*grade, *n) >= NEAR_CAP { "Near cap · " } else { "" };
                p.layout_no_wrap(format!("{word}{n}"), role::SECONDARY.tabular().font(), pal::TEXT).size().x + if cap > 0 { 48.0 + space::S8 } else { 0.0 }
            })
            .fold(0.0_f32, f32::max);
        let heading = items.iter().map(|(_, g, _)| p.layout_no_wrap(format!("Up to {}", nexus_data::materials::cap(*g)), role::LABEL.tabular().font(), pal::TEXT).size().x).fold(0.0_f32, f32::max);
        (figure.max(heading) + space::S4).ceil()
    };
    widgets::table(ui, &format!("eng-materials-{i}"), |t| {
        t.vscroll(false).column(widgets::flex_column(120.0)).column(Column::exact(count_w)).body(|body| {
            body.heterogeneous_rows(heights.into_iter(), |mut row| {
                match lines.get(row.index()) {
                    Some(MaterialLine::Grade(g)) => {
                        row.col(|ui| {
                            ui.add(Label::new(role::LABEL.semibold().text(format!("G{g} · {}", nexus_data::materials::grade_name(*g)))).truncate());
                        });
                        row.col(|ui| {
                            widgets::right(ui, |ui| ui.label(role::LABEL.tabular().text(format!("Up to {}", nexus_data::materials::cap(*g)))));
                        });
                    }
                    Some(MaterialLine::Item(j)) => {
                        let Some((name, grade, n)) = items.get(*j) else { return };
                        let cap = nexus_data::materials::cap(*grade);
                        let share = fill(*grade, *n);
                        row.col(|ui| {
                            let look = if *n == 0 { role::BODY.with_color(pal::DIM) } else { role::BODY };
                            ui.add(Label::new(look.text(name)).truncate());
                        });
                        row.col(|ui| {
                            widgets::right(ui, |ui| {
                                ui.spacing_mut().item_spacing.x = space::S8;
                                let full = cap > 0 && i64::from(cap) <= *n;
                                let (ink, word) = if *n == 0 {
                                    (pal::DIM, "")
                                } else if full {
                                    (pal::WARN, "Full · ")
                                } else if share >= NEAR_CAP {
                                    (pal::WARN, "Near cap · ")
                                } else {
                                    (pal::TEXT, "")
                                };
                                // The bar at the right edge, so the bars line up; the figure before it.
                                if cap > 0 {
                                    widgets::ratio_bar(ui, share, if share >= NEAR_CAP { pal::WARN } else { widgets::neutral() }).on_hover_text(format!("{n} of the {cap} you can hold"));
                                }
                                ui.label(role::SECONDARY.tabular().with_color(ink).text(format!("{word}{n}")));
                            });
                        });
                    }
                    None => {}
                }
            });
        });
    });
}

/// What an on-foot material is needed for, in the recipes Elite Nexus knows: suit and weapon upgrades (the grades),
/// modifications (each name once, however many weapon families have a recipe for it) and engineers' referral or unlock
/// hand-ins; `lines` says each with the amount it takes, for the tooltip.
#[derive(Default)]
struct OnFootUses {
    suit_grades: std::collections::BTreeSet<u8>,
    weapon_grades: std::collections::BTreeSet<u8>,
    mods: Vec<String>,
    engineers: Vec<String>,
    lines: Vec<String>,
}

impl OnFootUses {
    /// "Suit upgrades G2–G4 · Weapon upgrades G5 · 3 modifications · Domino Green's referral".
    fn summary(&self) -> String {
        let grades = |g: &std::collections::BTreeSet<u8>| match (g.first(), g.last()) {
            (Some(a), Some(b)) if a != b => format!("G{a}\u{2013}G{b}"),
            (Some(a), _) => format!("G{a}"),
            _ => String::new(),
        };
        let mut parts = Vec::new();
        if !self.suit_grades.is_empty() {
            parts.push(format!("Suit upgrades {}", grades(&self.suit_grades)));
        }
        if !self.weapon_grades.is_empty() {
            parts.push(format!("Weapon upgrades {}", grades(&self.weapon_grades)));
        }
        match self.mods.as_slice() {
            [] => {}
            [one] => parts.push(one.clone()),
            more => parts.push(format!("{} modifications", more.len())),
        }
        parts.extend(self.engineers.iter().cloned());
        parts.join(" \u{b7} ")
    }
}

/// Every on-foot material the recipes Elite Nexus knows ask for, by lower-case symbol, with what for: made once, from
/// data that never changes while the app runs.
fn on_foot_uses() -> &'static HashMap<String, OnFootUses> {
    static USES: std::sync::OnceLock<HashMap<String, OnFootUses>> = std::sync::OnceLock::new();
    USES.get_or_init(build_on_foot_uses)
}

fn build_on_foot_uses() -> HashMap<String, OnFootUses> {
    fn entry<'a>(uses: &'a mut HashMap<String, OnFootUses>, symbol: &str) -> &'a mut OnFootUses {
        uses.entry(symbol.to_ascii_lowercase()).or_default()
    }
    let mut uses: HashMap<String, OnFootUses> = HashMap::new();
    for up in eng::odyssey_upgrades() {
        // Suits by name (one a family); weapons by their maker, whose every weapon takes the same.
        let what = match up.kind {
            OdysseyKind::Suit => eng::odyssey_items().iter().filter(|i| i.kind == OdysseyKind::Suit && i.family == up.family).map(|i| i.name).collect::<Vec<_>>().join(", "),
            OdysseyKind::Weapon => format!("{} weapons", up.family),
        };
        for i in &up.cost {
            let e = entry(&mut uses, &i.symbol);
            match up.kind {
                OdysseyKind::Suit => e.suit_grades.insert(up.grade),
                OdysseyKind::Weapon => e.weapon_grades.insert(up.grade),
            };
            e.lines.push(format!("{what} to grade {}: {}", up.grade, i.count));
        }
    }
    for m in eng::odyssey_mods() {
        let kind = if m.kind == OdysseyKind::Suit { "suit" } else { "weapon" };
        for i in &m.cost {
            let e = entry(&mut uses, &i.symbol);
            if !e.mods.contains(&m.name) {
                e.mods.push(m.name.clone());
            }
            let on = m.variant.as_deref().map(|v| format!(", {v}")).unwrap_or_default();
            e.lines.push(format!("{} ({kind} modification{on}): {}", m.name, i.count));
        }
    }
    for g in eng::engineers() {
        for (cost, what) in [(&g.referral_cost, "referral"), (&g.unlock_cost, "unlock")] {
            for i in cost.iter().filter(|i| nexus_data::materials::micro_resource(&i.symbol).is_some()) {
                let e = entry(&mut uses, &i.symbol);
                e.engineers.push(format!("{}'s {what}", g.name));
                let text = if what == "referral" { tidy(&g.referral) } else { tidy(&g.unlock) };
                e.lines.push(format!("{} ({what}): {}", g.name, if text.is_empty() { i.count.to_string() } else { text }));
            }
        }
    }
    uses
}

/// A line of the On foot view: a material, what you hold of it in the ship locker and in the backpack, and what it's
/// needed for.
struct OnFootRow {
    name: String,
    held: i64,
    carried: i64,
    uses: String,
    tip: String,
}

/// Materials › On foot: the goods, assets and data in the ship locker, each with what the recipes Elite Nexus knows
/// need it for. Every known one is listed, what you hold first; anything the locker holds that the data doesn't know
/// too.
fn on_foot(ui: &mut Ui, gs: &GameState, st: &mut EngineeringUi) {
    use nexus_data::materials::MicroResourceKind as Kind;
    let locker = &gs.inventory.ship_locker;
    let backpack = &gs.inventory.backpack;
    widgets::page_gap(ui);
    if locker.updated.is_zero() && locker.total() == 0 {
        card(ui, "", |ui| {
            empty(ui, icon::BACKPACK, "No ship locker yet", "The game writes what your ship locker holds when you log in to Odyssey and whenever it changes; its goods, assets and data show here then.")
        });
        return;
    }
    let filter = st.filter.trim().to_ascii_lowercase();
    let uses = on_foot_uses();
    let none = OnFootUses::default();
    let kinds = [(Kind::Item, &locker.items, &backpack.items), (Kind::Component, &locker.components, &backpack.components), (Kind::Data, &locker.data, &backpack.data)];
    let lists: Vec<Vec<OnFootRow>> = kinds
        .iter()
        .map(|(kind, held, carried)| {
            let row = |symbol: &str, name: String| {
                let u = uses.get(symbol).unwrap_or(&none);
                let count = |m: &std::collections::BTreeMap<String, nexus_model::inventory::LockerItem>| m.get(symbol).map_or(0, |i| i.count.max(0));
                let tip = if u.lines.is_empty() {
                    "No suit or weapon recipe or engineer Elite Nexus knows asks for it. Missions, bartenders and settlements' terminals may still want it.".to_string()
                } else {
                    format!("Needed for:\n{}", u.lines.join("\n"))
                };
                OnFootRow { name, held: count(held), carried: count(carried), uses: u.summary(), tip }
            };
            let mut items: Vec<OnFootRow> = nexus_data::materials::micro_resources().iter().filter(|r| r.kind == *kind).map(|r| row(&r.symbol, r.name.clone())).collect();
            // What the locker holds that the data has no name for, so nothing held goes missing.
            for (symbol, item) in held.iter() {
                if nexus_data::materials::micro_resource(symbol).is_none_or(|r| r.kind != *kind) {
                    items.push(row(symbol, item.name.clone()));
                }
            }
            items.retain(|r| filter.is_empty() || r.name.to_ascii_lowercase().contains(&filter) || r.uses.to_ascii_lowercase().contains(&filter) || r.tip.to_ascii_lowercase().contains(&filter));
            items.sort_by(|a, b| (a.held == 0).cmp(&(b.held == 0)).then_with(|| a.name.cmp(&b.name)));
            items
        })
        .collect();
    let shown: usize = lists.iter().map(Vec::len).sum();
    let what = if filter.is_empty() {
        "The goods, assets and data in your ship locker, what you hold first, each with what it's needed for in the suit and weapon upgrades, modifications and engineer referrals Elite Nexus knows. Missions and bartenders want them too, so one with no use here isn't worthless. Consumables (medkits, energy cells, grenades) aren't listed.".to_string()
    } else {
        format!("Goods, assets and data whose name or use has \u{201c}{}\u{201d}.", st.filter.trim())
    };
    let fact = format!(
        "Counts are your ship locker as the game last wrote it ({}). What your backpack holds shows after a count (\u{201c}+3 carried\u{201d}) and joins the locker when you take it aboard.",
        widgets::ago(locker.updated)
    );
    let count = if shown == 1 { "1 material".to_string() } else { format!("{shown} materials") };
    widgets::page_gap(ui);
    widgets::results_note(ui, "engineering.onfoot", &what, &fact, &count);
    widgets::page_gap(ui);
    widgets::cards(ui, 3, 340.0, |c| {
        for (i, ((kind, held, _), items)) in kinds.iter().zip(&lists).enumerate() {
            c.add(|ui| {
                let total: i64 = held.values().map(|v| v.count.max(0)).sum();
                let note = format!("{} held in the ship locker", group(u64::try_from(total).unwrap_or(0)));
                widgets::panel(ui, kind.label(), &note, |_| {}, |ui| {
                    if items.is_empty() {
                        ui.label(role::SECONDARY.text("None match the filter."));
                        return;
                    }
                    on_foot_table(ui, i, items);
                });
            });
        }
    });
}

/// One kind's on-foot materials: each name (`DIM` for none) over what it's needed for (its every recipe on hover), and
/// how many the ship locker holds at the right, with what the backpack holds before it.
fn on_foot_table(ui: &mut Ui, i: usize, items: &[OnFootRow]) {
    widgets::table(ui, &format!("eng-onfoot-{i}"), |t| {
        t.vscroll(false).column(widgets::flex_column(120.0)).column(Column::exact(110.0)).body(|body| {
            body.rows(ROW_H, items.len(), |mut row| {
                let j = row.index();
                let Some(r) = items.get(j) else { return };
                row.col(|ui| {
                    let look = if r.held == 0 { role::BODY.with_color(pal::DIM) } else { role::BODY };
                    let uses = if r.uses.is_empty() { "No recipe here uses it" } else { r.uses.as_str() };
                    two_lines(ui, look.text(&r.name), uses);
                    ui.interact(ui.min_rect(), ui.id().with(("onfoot-uses", i, j)), egui::Sense::hover()).on_hover_text(&r.tip);
                });
                row.col(|ui| {
                    widgets::right(ui, |ui| {
                        ui.spacing_mut().item_spacing.x = space::S8;
                        ui.label(role::BODY.tabular().with_color(if r.held == 0 { pal::DIM } else { pal::TEXT }).text(group(u64::try_from(r.held).unwrap_or(0))));
                        if r.carried > 0 {
                            ui.label(role::SECONDARY.tabular().text(format!("+{} carried", group(u64::try_from(r.carried).unwrap_or(0)))))
                                .on_hover_text(format!("{} in your backpack when the game last wrote it: they join the ship locker when you take them aboard.", r.carried));
                        }
                    });
                });
            });
        });
    });
}

// ---------------------------------------------------------------------------------------------
// Engineers

/// Sorting by standing: unlocked first, then invited, known, not heard of, barred.
fn standing_order(progress: Option<&str>) -> u8 {
    match progress {
        Some("Unlocked") => 0,
        Some("Invited" | "Acquainted") => 1,
        Some("Known") => 2,
        None => 3,
        Some(_) => 4,
    }
}

/// The commander's standing in a word and the colour of its dot: "Unlocked · G3" (the grades they offer the commander)
/// in green, "Invited" in the accent (your progress), "Known" in yellow, "Not known yet" in grey, "Barred" in red; a
/// dash before the journal has listed any engineer.
fn standing(gs: &GameState, e: &Engineer) -> (String, Color32) {
    match progress(gs, e) {
        Some("Unlocked") => match gs.cmdr.engineers.get(&e.id).and_then(|s| s.rank) {
            Some(r) if e.kind == EngineerKind::Ship => (format!("Unlocked · G{r}"), pal::GOOD),
            _ => ("Unlocked".into(), pal::GOOD),
        },
        Some("Barred") => ("Barred".into(), pal::BAD),
        Some(p) => (p.to_string(), if p == "Known" { pal::WARN } else { pal::ACCENT }),
        None if gs.cmdr.engineers.is_empty() => ("—".into(), pal::FAINT),
        None => ("Not known yet".into(), pal::FAINT),
    }
}

/// What an engineer works on, and where: "Ship modules · Colonia · system permit".
fn engineer_kind(e: &Engineer) -> String {
    let mut s = String::from(if e.kind == EngineerKind::OnFoot { "Suits & weapons" } else { "Ship modules" });
    if e.region == Region::Colonia {
        s.push_str(" · Colonia");
    }
    if e.permit {
        s.push_str(" · system permit");
    }
    s
}

/// What an engineer offers, best first: module types with the top grade, or on-foot modifications by name.
fn works_on(e: &Engineer) -> Vec<String> {
    if e.kind == EngineerKind::OnFoot {
        return e.mods.iter().map(|s| eng::odyssey_mod(s).map_or_else(|| s.clone(), |m| m.name.clone())).collect();
    }
    e.modules.iter().map(|m| format!("{} G{}", nexus_data::names::split_camel(&m.module), m.max_grade)).collect()
}

fn engineer_icon(e: &Engineer) -> &'static str {
    if e.kind == EngineerKind::OnFoot { icon::PERSON_SIMPLE } else { icon::WRENCH }
}

/// Engineers: where you stand with them in figures, then every engineer in a table with your standing and their next
/// step, from the journal. A click opens one in full, beside the table in a wide window and above it in a narrow one.
fn engineers(ui: &mut Ui, gs: &GameState, st: &mut EngineeringUi) {
    let dist = |e: &Engineer| gs.location.star_pos.map_or(0.0, |p| e.distance_to(p));
    let mut list: Vec<&'static Engineer> = eng::engineers().iter().collect();
    list.sort_by(|a, b| standing_order(progress(gs, a)).cmp(&standing_order(progress(gs, b))).then_with(|| dist(a).total_cmp(&dist(b))));
    card(ui, "", |ui| {
        if gs.cmdr.engineers.is_empty() {
            widgets::callout(ui, widgets::Tone::Info, "Your journal hasn't listed your engineers yet:", "the game writes them when you log in.", "");
        } else {
            let count = |o: u8| list.iter().filter(|e| standing_order(progress(gs, e)) == o).count();
            let n = [count(0), count(1), count(2), count(3)].map(|n| n.to_string());
            widgets::figure_row(ui, &[
                Figure::new(&n[0], "Unlocked").zero(n[0] == "0"),
                Figure::new(&n[1], "Invited").zero(n[1] == "0"),
                Figure::new(&n[2], "Known").zero(n[2] == "0"),
                Figure::new(&n[3], "Not known yet").zero(n[3] == "0"),
            ]);
        }
        widgets::block_gap(ui);
        widgets::footnote(ui, "From your journal. Click an engineer for the whole way to them, how to rank up and what they work on.");
    });
    widgets::page_gap(ui);
    let selected = st.engineer.and_then(eng::engineer_by_id);
    const DETAIL: f32 = 390.0;
    match selected {
        // Wide windows: the table with the engineer beside it, kept in view as the page scrolls past the table (never
        // below its end), when the table's columns still fit beside it; narrow: the engineer first, scrolled into view
        // when picked.
        Some(e) if ui.available_width() >= ENGINEERS_TABLE + widgets::GAP + DETAIL => {
            let origin = ui.cursor().min;
            let avail = ui.available_width();
            let tw = avail - DETAIL - widgets::GAP;
            let mut left = ui.new_child(egui::UiBuilder::new().id_salt("eng-list").max_rect(Rect::from_min_size(origin, Vec2::new(tw, f32::INFINITY))).layout(Layout::top_down(Align::Min)));
            engineers_panel(&mut left, gs, &list, st);
            let table = left.min_rect();
            let key = ui.id().with("engineer-height");
            let height: f32 = ui.data(|d| d.get_temp(key)).unwrap_or(0.0);
            let down = (ui.clip_rect().top() + 8.0 - origin.y).min(table.bottom() - origin.y - height).max(0.0);
            let at = Pos2::new(origin.x + tw + widgets::GAP, origin.y + down);
            let mut right = ui.new_child(egui::UiBuilder::new().id_salt("eng-detail").max_rect(Rect::from_min_size(at, Vec2::new(DETAIL, f32::INFINITY))).layout(Layout::top_down(Align::Min)));
            engineer_detail(&mut right, gs, e, st);
            let detail = right.min_rect();
            ui.data_mut(|d| d.insert_temp(key, detail.height()));
            st.reveal = false;
            ui.advance_cursor_after_rect(Rect::from_min_max(origin, Pos2::new(origin.x + avail, table.bottom().max(detail.bottom()))));
        }
        Some(e) => {
            let card = ui.scope(|ui| engineer_detail(ui, gs, e, st)).response.rect;
            if std::mem::take(&mut st.reveal) {
                ui.scroll_to_rect(card, Some(Align::TOP));
            }
            widgets::page_gap(ui);
            engineers_panel(ui, gs, &list, st);
        }
        None => engineers_panel(ui, gs, &list, st),
    }
}

/// The Engineers table's columns: engineer (over their system), how far (over their base), your standing, and the
/// least the next step takes.
const ENGINEER_COLUMNS: [f32; 4] = [236.0, 124.0, 150.0, 180.0];
/// The narrowest the Engineers panel fits: its columns, the spacing between them and the card's padding.
const ENGINEERS_TABLE: f32 = ENGINEER_COLUMNS[0] + ENGINEER_COLUMNS[1] + ENGINEER_COLUMNS[2] + ENGINEER_COLUMNS[3] + 3.0 * 8.0 + 2.0 * space::CARD_PAD;

/// The engineers in a panel.
fn engineers_panel(ui: &mut Ui, gs: &GameState, list: &[&'static Engineer], st: &mut EngineeringUi) {
    let note = format!("{} engineers: those who work for you first, then by how far each is", list.len());
    widgets::panel(ui, "Engineers", &note, |_| {}, |ui| engineers_table(ui, gs, list, st));
}

/// The engineers as a table: who and in which system (with its copy button), how far and their base, the commander's
/// standing (a dot for each step on the way to them) and the next step in plain words, or what an unlocked one works
/// on. A click picks one for the detail, a second click closes it.
fn engineers_table(ui: &mut Ui, gs: &GameState, list: &[&'static Engineer], st: &mut EngineeringUi) {
    let mut clicked = None;
    let [name_w, where_w, status_w, next_w] = ENGINEER_COLUMNS;
    widgets::table(ui, "engineers", |t| {
        t.vscroll(false)
            .sense(egui::Sense::click())
            .column(Column::exact(name_w).clip(true))
            .column(Column::exact(where_w).clip(true))
            .column(Column::exact(status_w).clip(true))
            .column(Column::remainder().at_least(next_w).clip(true))
            .header(HEAD_H, |mut h| {
                for t in ["Engineer", "Where", "You", "Next step"] {
                    h.col(|ui| widgets::th(ui, t));
                }
            })
            .body(|body| {
                body.rows(58.0, list.len(), |mut row| {
                    let e = list[row.index()];
                    row.set_selected(st.engineer == Some(e.id));
                    let p = progress(gs, e);
                    let next = e.next_step(p);
                    let mut name_clicked = false;
                    row.col(|ui| {
                        name_clicked = NameCell::new(engineer_icon(e), &e.name).system(&e.system).show(ui).clicked();
                    });
                    row.col(|ui| {
                        let far = gs.location.star_pos.map(|here| format!("{} ly", group(e.distance_to(here).round() as u64))).unwrap_or_else(|| "—".into());
                        two_lines(ui, role::BODY.tabular().text(far), &e.base);
                    });
                    row.col(|ui| {
                        centred(ui, role::SECONDARY.line + space::S4 + 12.0, |ui| {
                            ui.spacing_mut().item_spacing.y = space::S4;
                            let (text, tint) = standing(gs, e);
                            widgets::status_dot(ui, tint, &text);
                            if p != Some("Barred") && !gs.cmdr.engineers.is_empty() {
                                let done = next.map_or(Step::ALL.len(), |s| s as usize);
                                widgets::step_dots(ui, Step::ALL.len(), done, pal::ACCENT).on_hover_text(format!("{done} of {} steps", Step::ALL.len()));
                            }
                        });
                    });
                    row.col(|ui| match next {
                        _ if p == Some("Barred") => two_lines(ui, role::BODY.with_color(pal::BAD_TEXT).text("Your journal says they've barred you."), "Barred"),
                        Some(s) => two_lines(ui, role::BODY.text(e.step(s)), s.label()),
                        None => two_lines(ui, role::BODY.text(works_on(e).join(" · ")), "Works on"),
                    });
                    if row.response().clicked() || name_clicked {
                        clicked = Some(e.id);
                    }
                });
            });
    });
    if let Some(id) = clicked {
        st.engineer = if st.engineer == Some(id) { None } else { Some(id) };
        st.reveal = true;
    }
}

/// One engineer in full: where (with the system's copy button), the commander's standing and rank, the whole way to
/// them with the step they're on, how to rank up and who they lead to, and what they work on.
fn engineer_detail(ui: &mut Ui, gs: &GameState, e: &Engineer, st: &mut EngineeringUi) {
    let status = gs.cmdr.engineers.get(&e.id);
    let p = progress(gs, e);
    let next = e.next_step(p);
    card(ui, "", |ui| {
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                if widgets::icon_button(ui, icon::X, "Close").clicked() {
                    st.engineer = None;
                }
                ui.with_layout(Layout::left_to_right(Align::Min), |ui| {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.add(Label::new(role::HEADING.text(&e.name)).wrap());
                        ui.label(role::SECONDARY.text(engineer_kind(e)));
                    });
                });
            });
        });
        widgets::block_gap(ui);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = space::S4;
            widgets::system_name(ui, &e.system, NAME);
        });
        let body = if e.body.trim().is_empty() { String::new() } else { format!(", {}", e.body.trim()) };
        let far = gs.location.star_pos.map(|p| format!(" · {} ly from you", group(e.distance_to(p).round() as u64))).unwrap_or_default();
        ui.add(Label::new(role::SECONDARY.text(format!("{}{body}{far}", e.base))).wrap());
        widgets::block_gap(ui);
        if gs.cmdr.engineers.is_empty() {
            ui.label(role::SECONDARY.text("Your journal hasn't listed your engineers yet."));
        } else {
            let (text, tint) = standing(gs, e);
            widgets::status_dot(ui, tint, &text);
            match status.and_then(|s| s.rank) {
                Some(r) if e.kind == EngineerKind::Ship && r < 5 => {
                    ui.add_space(space::S8);
                    let pct = status.and_then(|s| s.rank_progress);
                    let value = match pct {
                        Some(pct) => format!("{pct} % to {}", r + 1),
                        None => format!("Grades 1 to {r}"),
                    };
                    widgets::meter(ui, &format!("Rank {r} of 5: grades 1 to {r}"), &value, pct.map_or(0.0, |p| p as f32 / 100.0), None);
                }
                Some(_) if e.kind == EngineerKind::Ship => {
                    ui.label(role::SECONDARY.text("Every grade they offer"));
                }
                _ => {}
            }
        }

        widgets::divider(ui);
        ui.label(role::CARD_TITLE.text("The way to them"));
        ui.add_space(space::S8);
        for (i, s) in Step::ALL.into_iter().enumerate() {
            if i > 0 {
                ui.add_space(space::S8);
                widgets::hairline(ui);
                ui.add_space(space::S8);
            }
            let (glyph, tint, state) = match next {
                _ if p == Some("Barred") => (icon::PROHIBIT, pal::BAD_TEXT, "Barred"),
                Some(n) if s == n => (icon::ARROW_CIRCLE_RIGHT, pal::ACCENT, "Next"),
                Some(n) if s > n => (icon::CIRCLE_DASHED, pal::DIM, "Later"),
                _ => (icon::CHECK_CIRCLE, pal::GOOD, "Done"),
            };
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = space::S12;
                ui.add(Label::new(role::HEADING.with_color(tint).text(glyph)).selectable(false)).on_hover_text(state);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.label(role::LABEL.text(s.label()));
                    ui.add(Label::new(role::BODY.text(e.step(s))).wrap());
                    // Hearing of them is the step: where the commander stands with the engineer who refers them.
                    if s == Step::Learn && next == Some(Step::Learn) && !gs.cmdr.engineers.is_empty() {
                        let you: Vec<String> = e.referred_by.iter().filter_map(|by| eng::engineer_by_name(by)).map(|r| referrer_standing(gs, r)).collect();
                        if !you.is_empty() {
                            ui.add(Label::new(role::SECONDARY.text(you.join(" "))).wrap());
                        }
                    }
                });
            });
        }
        if p == Some("Barred") {
            widgets::footnote(ui, "Your journal says this engineer has barred you.");
        } else if gs.cmdr.engineers.is_empty() {
            widgets::footnote(ui, "The steps you've done show once your journal lists your engineers (at your next login).");
        }

        if e.kind == EngineerKind::Ship {
            widgets::divider(ui);
            ui.label(role::CARD_TITLE.text("Higher grades"));
            ui.add(Label::new(role::SECONDARY.paragraph(tidy(&e.reputation))).wrap());
        }
        if !e.referral.trim().is_empty() {
            widgets::divider(ui);
            ui.label(role::CARD_TITLE.text("Leads to"));
            ui.add(Label::new(role::SECONDARY.paragraph(tidy(&e.referral))).wrap());
        }
        let offers = works_on(e);
        if !offers.is_empty() {
            widgets::divider(ui);
            ui.label(role::CARD_TITLE.text("Works on"));
            ui.add_space(space::S4);
            widgets::badge_wrap(ui, offers.iter().map(|o| (o.as_str(), pal::TEXT)));
        }
    });
}

/// Where the commander stands with an engineer who refers another, as a sentence: "You're at grade 1 with Tod 'The
/// Blaster' McQuinn."
fn referrer_standing(gs: &GameState, r: &Engineer) -> String {
    match (progress(gs, r), gs.cmdr.engineers.get(&r.id).and_then(|s| s.rank)) {
        (Some("Unlocked"), Some(rank)) if r.kind == EngineerKind::Ship => format!("You're at grade {rank} with {}.", r.name),
        (Some("Unlocked"), _) => format!("{} works for you.", r.name),
        (Some(p), _) => format!("{} isn't unlocked yet ({}).", r.name, p.to_lowercase()),
        (None, _) => format!("You haven't heard of {} yet.", r.name),
    }
}

/// Sentences as the data has them, a space after each full stop ("increase.Sell" in one engineer's text).
fn tidy(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 4);
    let mut chars = text.trim().chars().peekable();
    while let Some(c) = chars.next() {
        out.push(c);
        if c == '.' && chars.peek().is_some_and(|n| n.is_ascii_uppercase()) {
            out.push(' ');
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------
// Suits & weapons, synthesis

/// A recipe as a row of a recipes table: its name (and its whole name on hover, when that's longer), what it does or
/// costs, and what it takes.
struct Recipe<'a> {
    name: String,
    tip: String,
    detail: String,
    cost: &'a [Ingredient],
}

/// Suits and weapons: a panel for each, side by side where there's room, every item a line that opens its upgrades and
/// modifications, against what's in your ship locker.
fn odyssey(ui: &mut Ui, gs: &GameState, st: &mut EngineeringUi) {
    if eng::odyssey_items().is_empty() {
        card(ui, "", |ui| empty(ui, icon::BACKPACK, "No Odyssey data", ""));
        return;
    }
    let locker = &gs.inventory.ship_locker;
    let have = |s: &str| locker.count(s);
    let ready = |cost: &[Ingredient]| cost.iter().all(|i| have(&i.symbol) >= i64::from(i.count));
    widgets::cards(ui, 2, 560.0, |c| {
        for (kind, title, glyph) in [(OdysseyKind::Suit, "Suits", icon::PERSON_SIMPLE), (OdysseyKind::Weapon, "Weapons", icon::CROSSHAIR)] {
            c.add(|ui| {
                let items: Vec<_> = eng::odyssey_items().iter().filter(|i| i.kind == kind).collect();
                let note = format!("{} {}: upgrades to each grade and modifications, against the goods, assets and data in your ship locker", items.len(), title.to_lowercase());
                widgets::panel(ui, title, &note, |_| {}, |ui| {
                    for (j, item) in items.iter().enumerate() {
                        if j > 0 {
                            widgets::hairline(ui);
                        }
                        let mut rows: Vec<Recipe> = Vec::new();
                        for grade in 2..=5u8 {
                            if let Some(up) = eng::odyssey_upgrade(item.symbol, grade) {
                                rows.push(Recipe { name: format!("Grade {grade}"), tip: String::new(), detail: item.upgrade_credits(grade).map(credits).unwrap_or_default(), cost: &up.cost });
                            }
                        }
                        for m in eng::odyssey_mods_for(item.symbol) {
                            rows.push(Recipe { name: m.name.clone(), tip: String::new(), detail: if m.credits > 0 { credits(m.credits) } else { String::new() }, cost: &m.cost });
                        }
                        let n = rows.iter().filter(|r| ready(r.cost)).count();
                        let mut open = st.open_items.contains(&item.symbol);
                        if item_line(ui, &mut open, glyph, item.name, item.family, &format!("{n} of {} ready", rows.len())) {
                            if open {
                                st.open_items.push(item.symbol);
                            } else {
                                st.open_items.retain(|s| *s != item.symbol);
                            }
                        }
                        if open {
                            recipe_table(ui, &format!("odyssey-{}", item.symbol), &rows, &have);
                            ui.add_space(space::S8);
                        }
                    }
                });
            });
        }
    });
}

/// An item's line in the Suits & weapons panels: a caret, the item's icon on a tile, its name over what family it is,
/// and how many of its recipes you have everything for at the right. True when it was clicked (`open` flipped).
fn item_line(ui: &mut Ui, open: &mut bool, glyph: &str, name: &str, detail: &str, right: &str) -> bool {
    let caret = if *open { icon::CARET_DOWN } else { icon::CARET_RIGHT };
    let r = ui
        .horizontal(|ui| {
            ui.set_min_height(ROW_H);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(role::SECONDARY.tabular().text(right));
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = space::S8;
                    ui.add(Label::new(role::BODY.with_color(pal::DIM).text(caret)).selectable(false));
                    widgets::icon_tile(ui, glyph, 28.0, pal::TEXT);
                    ui.add_space(2.0);
                    two_lines(ui, NAME.text(name), detail);
                });
            });
        })
        .response;
    let click = ui.interact(r.rect, ui.id().with(("item-line", name)), egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    if click.clicked() {
        *open = !*open;
        return true;
    }
    false
}

/// Technology broker unlocks (Human & Guardian, including Pre-Engineered FSD (SCO) V1 classes 2–7), checked against
/// ship materials, ship locker and ship cargo hold. Clicking any ingredient opens its "where to get it" panel.
fn tech_broker(ui: &mut Ui, gs: &GameState, st: &mut EngineeringUi, src: &Sources) -> Option<Goto> {
    let inv = inventory_map(gs);
    let have = |s: &str| *inv.get(&s.to_ascii_lowercase()).unwrap_or(&0);
    widgets::filter_card(ui, |f| {
        f.field("Broker", "Human or Guardian technology broker", |ui| {
            widgets::segmented(ui, &mut st.broker_filter, &[(BrokerFilter::All, "All"), (BrokerFilter::Human, "Human"), (BrokerFilter::Guardian, "Guardian")]);
        });
        f.field("Find", "Filter by unlock name or ingredient (e.g. SCO, FSD, Titan)", |ui| {
            widgets::text_field(ui, &mut st.broker_search, "Search unlocks or ingredients…", 260.0);
        });
    });
    let q = st.broker_search.trim().to_ascii_lowercase();
    let unlocks: Vec<&eng::TechBrokerUnlock> = eng::tech_broker_unlocks()
        .iter()
        .filter(|u| match st.broker_filter {
            BrokerFilter::All => true,
            BrokerFilter::Human => u.broker.eq_ignore_ascii_case("human"),
            BrokerFilter::Guardian => u.broker.eq_ignore_ascii_case("guardian"),
        })
        .filter(|u| {
            q.is_empty()
                || u.name.to_ascii_lowercase().contains(&q)
                || u.broker.to_ascii_lowercase().contains(&q)
                || u.cost.iter().any(|i| i.name().to_ascii_lowercase().contains(&q) || i.symbol.to_ascii_lowercase().contains(&q))
        })
        .collect();
    let ready = unlocks.iter().filter(|u| u.cost.iter().all(|i| have(&i.symbol) >= i64::from(i.count))).count();
    widgets::page_gap(ui);
    widgets::results_note(
        ui,
        "engineering.tech-broker",
        "Human and Guardian technology broker unlocks (including pre-engineered FSD (SCO) V1 classes 2–7), checked against your materials and ship cargo hold. Click any ingredient to see where to get it.",
        "",
        &format!("{ready} of {} ready", unlocks.len()),
    );
    widgets::page_gap(ui);
    let mut goto = None;
    let open_sym: Option<String> = unlocks
        .iter()
        .flat_map(|u| u.cost.iter())
        .find(|i| st.get_broker.is_open(&i.symbol))
        .map(|i| i.symbol.clone());
    if let Some(sym) = open_sym {
        if let Some(g) = st.get_broker.panel(ui, gs, src, &sym) {
            goto = Some(g);
        }
        widgets::page_gap(ui);
    }
    if unlocks.is_empty() {
        widgets::card(ui, "", |ui| {
            empty(ui, icon::CPU, "No matching unlocks", "Clear the search or switch broker filter to see all technology broker unlocks.");
        });
        return goto;
    }
    widgets::panel(ui, "Technology broker unlocks", "Ready unlocks first within each filter, or search above.", |_| {}, |ui| {
        let mut sorted = unlocks;
        // Show pre-engineered FSD (SCO) V1 and ready items prominently, then alphabetical.
        sorted.sort_by(|a, b| {
            let a_ready = a.cost.iter().all(|i| have(&i.symbol) >= i64::from(i.count));
            let b_ready = b.cost.iter().all(|i| have(&i.symbol) >= i64::from(i.count));
            let a_sco = a.name.contains("SCO");
            let b_sco = b.name.contains("SCO");
            b_ready.cmp(&a_ready).then(b_sco.cmp(&a_sco)).then_with(|| a.name.cmp(&b.name))
        });
        for (idx, u) in sorted.iter().enumerate() {
            if idx > 0 {
                widgets::hairline(ui);
            }
            ui.add_space(space::S8);
            let short = u.cost.iter().filter(|i| have(&i.symbol) < i64::from(i.count)).count();
            let broker_col = if u.broker.eq_ignore_ascii_case("guardian") { pal::BLUE_TEXT } else { pal::CYAN };
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(space::S8, space::S4);
                ui.label(NAME.text(&u.name));
                widgets::badge(ui, &u.broker, broker_col);
                match short {
                    0 => { widgets::status_dot(ui, pal::GOOD, "Ready"); }
                    1 => { widgets::status_dot(ui, pal::WARN, "Short of 1 item"); }
                    n => { widgets::status_dot(ui, pal::WARN, &format!("Short of {n} items")); }
                }
            });
            ui.add_space(space::S4);
            let mut list: Vec<&Ingredient> = u.cost.iter().collect();
            list.sort_by_key(|i| have(&i.symbol) >= i64::from(i.count));
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                for i in list {
                    let h = have(&i.symbol).max(0);
                    let ok = h >= i64::from(i.count);
                    let col = if ok { pal::GOOD } else { pal::WARN };
                    let label = format!("{} {h}/{}", i.name(), i.count);
                    let active = st.get_broker.is_open(&i.symbol);
                    let resp = widgets::badge(ui, &label, col)
                        .interact(egui::Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(if active { "Hide where to get this" } else { "Click to see where to get this" });
                    if resp.clicked() {
                        if active {
                            st.get_broker = WhereToGet::default();
                        } else {
                            st.get_broker.open(&i.symbol);
                        }
                    }
                }
            });
            ui.add_space(space::S8);
        }
    });
    goto
}

/// Synthesis: a panel for each family, its recipes in a table against what you hold.
fn synthesis(ui: &mut Ui, gs: &GameState) {
    let inv = inventory_map(gs);
    let have = |s: &str| *inv.get(&s.to_ascii_lowercase()).unwrap_or(&0);
    let mut families: Vec<&str> = eng::synthesis_recipes().iter().map(|r| r.family.as_str()).collect();
    families.dedup();
    let ready = eng::synthesis_recipes().iter().filter(|r| r.cost.iter().all(|i| have(&i.symbol) >= i64::from(i.count))).count();
    let what = "Each family's recipes at the synthesis menu, against the materials you hold.";
    widgets::results_note(ui, "engineering.synthesis", what, "", &format!("{ready} of {} ready", eng::synthesis_recipes().len()));
    widgets::page_gap(ui);
    // Two columns where there's room: a family's three rows don't need the whole width.
    widgets::cards(ui, 2, 460.0, |c| {
        for fam in families {
            c.add(|ui| {
                widgets::panel(ui, fam, "", |_| {}, |ui| {
                    // Basic, Standard, Premium under the family's name; the game's whole name on hover.
                    let rows: Vec<Recipe> = eng::synthesis_recipes()
                        .iter()
                        .filter(|r| r.family == fam)
                        .map(|r| Recipe { name: r.grade_name().to_string(), tip: r.name.clone(), detail: r.effect.clone(), cost: &r.cost })
                        .collect();
                    recipe_table(ui, &format!("synthesis-{fam}"), &rows, &have);
                });
            });
        }
    });
}

fn credits(cr: u64) -> String {
    format!("{} Cr", group(cr))
}

/// A recipe's cell: its name, what it does or costs (when there's something to say), and whether you have it all.
fn recipe_cell_height(r: &Recipe<'_>) -> f32 {
    let lines = if r.detail.is_empty() { 1.0 } else { 2.0 };
    role::BODY.line + lines * (2.0 + role::SECONDARY.line)
}

/// Recipes as a table: each one's name over what it does or costs and whether you have everything it takes ("Ready",
/// or how many you're short of), and what it takes as tags that wrap: each ingredient with what you have of it, yellow
/// when you're short.
fn recipe_table(ui: &mut Ui, id: &str, rows: &[Recipe<'_>], have: &dyn Fn(&str) -> i64) {
    let tags: Vec<Vec<(String, Color32)>> = rows
        .iter()
        .map(|r| {
            let mut list: Vec<&Ingredient> = r.cost.iter().collect();
            // What you're short of first.
            list.sort_by_key(|i| have(&i.symbol) >= i64::from(i.count));
            list.iter()
                .map(|i| {
                    let h = have(&i.symbol).max(0);
                    let ok = h >= i64::from(i.count);
                    (format!("{} {h}/{}", i.name(), i.count), if ok { pal::TEXT } else { pal::WARN })
                })
                .collect()
        })
        .collect();
    let ctx = ui.ctx().clone();
    // As wide as the longest name ("Reduced Tool Battery Consumption" was cut at 200), leaving the tags their 150.
    let room = (ui.available_width() - 150.0 - ui.spacing().item_spacing.x).max(200.0);
    let name_w = rows.iter().map(|r| ui.painter().layout_no_wrap(r.name.clone(), NAME.font(), pal::TEXT).size().x).fold(0.0_f32, f32::max);
    let name_w = (name_w + space::S4).ceil().clamp(200.0, room.min(300.0));
    widgets::table(ui, id, |t| {
        t.vscroll(false)
            .column(Column::exact(name_w).clip(true))
            .column(widgets::flex_column(150.0))
            .header(HEAD_H, |mut h| {
                h.col(|ui| widgets::th(ui, "Recipe"));
                h.col(|ui| widgets::th(ui, "It takes (you have / it needs)"));
            })
            .body(|body| {
                let width = body.widths().last().copied().unwrap_or(200.0);
                let heights: Vec<f32> = tags
                    .iter()
                    .zip(rows)
                    .map(|(t, r)| widgets::badge_wrap_height(&ctx, t.iter().map(|(s, _)| s.as_str()), width).max(recipe_cell_height(r)) + 2.0 * space::S12)
                    .collect();
                body.heterogeneous_rows(heights.into_iter(), |mut row| {
                    let i = row.index();
                    let Some(r) = rows.get(i) else { return };
                    let short = r.cost.iter().filter(|i| have(&i.symbol) < i64::from(i.count)).count();
                    row.col(|ui| {
                        centred(ui, recipe_cell_height(r), |ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            let name = ui.add(Label::new(NAME.text(&r.name)).truncate());
                            if !r.tip.is_empty() {
                                name.on_hover_text(&r.tip);
                            }
                            if !r.detail.is_empty() {
                                ui.add(Label::new(role::SECONDARY.text(&r.detail)).truncate()).on_hover_text(&r.detail);
                            }
                            match short {
                                0 => widgets::status_dot(ui, pal::GOOD, "Ready"),
                                1 => widgets::status_dot(ui, pal::WARN, "Short of 1 material"),
                                n => widgets::status_dot(ui, pal::WARN, &format!("Short of {n} materials")),
                            };
                        });
                    });
                    if let Some(t) = tags.get(i) {
                        row.col(|ui| widgets::badge_wrap(ui, t.iter().map(|(s, c)| (s.as_str(), *c))));
                    }
                });
            });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use nexus_model::commander::EngineerStatus;

    /// A need above the storage cap is one row in Still to find, saying the cap is why part of it can't be had at once.
    #[test]
    fn a_need_above_the_cap_is_listed_once() {
        let need = vec![("dataminedwake".to_string(), 120u32)];
        let inv: HashMap<String, i64> = [("dataminedwake".to_string(), 90)].into_iter().collect();
        let plan = plan_shopping_with(&need, &inv, &ShoppingOptions::default());
        assert!(plan.unresolved.iter().filter(|u| u.symbol == "dataminedwake").count() >= 2, "{:?}", plan.unresolved);
        let rows = still_to_find(&plan.unresolved);
        assert_eq!(rows.len(), 1, "{rows:?}");
        assert_eq!(rows[0].over_cap, 20);
        assert_eq!(rows[0].qty, plan.unresolved.iter().map(|u| u.qty).sum::<u32>());
        assert_eq!(cap_note(&rows[0]).map(|n| n.0).as_deref(), Some("20 over the 100 you can hold"));
    }

    /// A wishlist saved before each grade had its own rolls keeps its plan; a new item keeps its rolls and module count.
    #[test]
    fn wishlist_items_old_and_new() {
        let old: WishItem = serde_json::from_str(r#"{"label":"FSD","blueprint":"FSD_LongRange","module":"Frame Shift Drive","from":1,"to":5,"rolls":3}"#).unwrap();
        assert_eq!((old.rolls_by_grade(), old.module_count()), ([3; 5], 1));
        let bp = eng::blueprint("HullReinforcement_HeavyDuty").unwrap();
        let new = wish_item("4 × HRP".into(), bp, "Hull Reinforcement Package", 2, 5, eng::GRADE_ROLLS, 4, None);
        assert_eq!((new.rolls, new.module_count(), rolls_in(&new.rolls_by_grade(), new.from, new.to)), (5, 4, 2 + 3 + 4 + 5));
        let back: WishItem = serde_json::from_str(&serde_json::to_string(&new).unwrap()).unwrap();
        assert_eq!(back, new);
    }

    /// A hand-edited wishlist can't overflow the sums or plan no rolls.
    #[test]
    fn odd_wishlist_items_stay_sane() {
        let odd: WishItem = serde_json::from_str(r#"{"blueprint":"FSD_LongRange","from":1,"to":5,"grade_rolls":[4294967295,0,3,0,0],"modules":4294967295}"#).unwrap();
        assert_eq!((odd.rolls_by_grade(), odd.module_count()), ([10, 1, 3, 1, 1], MAX_MODULES));
        let huge: WishItem = serde_json::from_str(r#"{"from":1,"to":5,"rolls":4294967295}"#).unwrap();
        assert_eq!(rolls_in(&huge.rolls_by_grade(), 1, 5), 50);
        assert_eq!(rolls_in(&[u32::MAX; 5], 1, 5), u32::MAX, "saturates");
    }

    #[test]
    fn rolls_stay_within_what_a_grade_takes() {
        assert_eq!(EngineeringPrefs::default().rolls(), eng::GRADE_ROLLS);
        let odd: EngineeringPrefs = serde_json::from_str(r#"{"rolls":[0,2,9,4,5]}"#).unwrap();
        assert_eq!(odd.rolls(), [1, 2, 5, 4, 5]);
        let missing: EngineeringPrefs = serde_json::from_str("{}").unwrap();
        assert_eq!(missing.rolls(), eng::GRADE_ROLLS);
        assert_eq!((rolls_in(&eng::GRADE_ROLLS, 1, 5), rolls_in(&eng::GRADE_ROLLS, 4, 5), rolls_in(&eng::GRADE_ROLLS, 6, 9)), (15, 9, 0));
    }

    /// Where the commander stands with an engineer, from the journal, in words.
    #[test]
    fn standing_from_the_journal() {
        let mut gs = GameState::default();
        let (selene, tod) = (eng::engineer_by_name("Selene Jean").unwrap(), eng::engineer_by_id(300260).unwrap());
        assert_eq!(standing(&gs, selene).0, "—", "nothing from the journal yet");
        let status = |progress: &str, rank: Option<u32>| EngineerStatus { id: 300260, name: tod.name.clone(), progress: progress.into(), rank, rank_progress: None };
        gs.cmdr.engineers.insert(300260, status("Unlocked", Some(3)));
        assert_eq!((standing(&gs, selene).0, standing(&gs, tod).0), ("Not known yet".to_string(), "Unlocked · G3".to_string()));
        assert_eq!(referrer_standing(&gs, tod), "You're at grade 3 with Tod 'The Blaster' McQuinn.", "Selene Jean's referral, from where the commander stands");
        assert_eq!(referrer_standing(&gs, selene), "You haven't heard of Selene Jean yet.");
        gs.cmdr.engineers.insert(300210, EngineerStatus { id: 300210, progress: "Invited".into(), ..Default::default() });
        assert_eq!((standing(&gs, selene).0.as_str(), Step::next(progress(&gs, selene))), ("Invited", Some(Step::Unlock)));
        let mut order: Vec<u8> = ["Known", "Unlocked", "Barred", "Invited"].map(|p| standing_order(Some(p))).to_vec();
        order.push(standing_order(None));
        assert_eq!(order, vec![2, 0, 4, 1, 3]);
    }

    #[test]
    fn engineer_texts_read_well() {
        assert_eq!(tidy("Craft modules for a major increase.Sell commodities to Vatermann LLC."), "Craft modules for a major increase. Sell commodities to Vatermann LLC.");
        assert_eq!(tidy(" Pay 1.5 M Cr. "), "Pay 1.5 M Cr.");
        let kit = eng::engineer_by_name("Kit Fowler").unwrap();
        assert!(!works_on(kit).is_empty() && works_on(kit).iter().all(|m| !m.contains('_')), "names, not codes: {:?}", works_on(kit));
        assert_eq!(engineer_kind(eng::engineer_by_name("Etienne Dorn").unwrap()), "Ship modules · Colonia");
        assert_eq!(engineer_kind(eng::engineer_by_name("Bill Turner").unwrap()), "Ship modules · system permit");
        assert_eq!(engineer_kind(kit), "Suits & weapons");
        assert_eq!(works_on(eng::engineer_by_name("Selene Jean").unwrap()), vec!["Armour G5", "Hull Reinforcement Package G5"]);
    }

    /// The material meter: full at the cap, near it from 90 %, and nothing for an unknown grade.
    #[test]
    fn materials_against_their_caps() {
        assert_eq!(fill(1, 300), 1.0);
        assert!(fill(5, 90) >= NEAR_CAP && fill(5, 89) < NEAR_CAP);
        assert_eq!(fill(0, 12), 0.0);
        assert_eq!(item_kind("polonium"), "Raw · G4");
    }

    /// Materials › On foot finds a use for a locker key only if every recipe names its materials as the locker does: by
    /// a lower-case symbol the micro-resource list knows.
    #[test]
    fn on_foot_uses_match_the_locker() {
        let uses = on_foot_uses();
        assert!(uses.len() > 40, "{} on-foot materials with a use", uses.len());
        for symbol in uses.keys() {
            assert!(nexus_data::materials::micro_resource(symbol).is_some_and(|r| r.symbol == *symbol), "{symbol} isn't a micro-resource symbol");
        }
        // Push: Domino Green's referral, and suit and weapon recipes.
        let push = uses.get("push").expect("push has a use");
        assert!(push.engineers.iter().any(|e| e == "Domino Green's referral"), "{:?}", push.engineers);
        assert!(!push.summary().is_empty() && !push.lines.is_empty());
        let mut grades = OnFootUses::default();
        grades.suit_grades.extend([2, 3, 4]);
        grades.mods.push("Night Vision".into());
        assert_eq!(grades.summary(), "Suit upgrades G2\u{2013}G4 \u{b7} Night Vision");
    }

    #[test]
    fn tech_broker_unlocks_include_sco_fsd_v1_and_check_cargo() {
        let sco: Vec<_> = eng::tech_broker_unlocks().iter().filter(|u| u.name.contains("FSD (SCO)")).collect();
        assert_eq!(sco.len(), 6, "Classes 2–7 Pre-Engineered FSD (SCO) V1 unlocks");
        let mut gs = GameState::default();
        gs.inventory.cargo.items.push(nexus_model::inventory::CargoEntry {
            symbol: "thargoidtitandrivecomponent".into(),
            name: "Titan Drive Component".into(),
            count: 2,
            stolen: 0,
            mission_id: None,
        });
        let inv = inventory_map(&gs);
        assert_eq!(inv.get("thargoidtitandrivecomponent").copied(), Some(2));
    }
}
