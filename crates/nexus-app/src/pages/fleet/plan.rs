//! Fleet › Plan a loadout: the ship as a map of its slots (`map`), the part picked in a card beside it (`card`), and
//! under them a strip of what the build comes to (jump range, speed, shields, armour, power, cost), which shows what a
//! choice would do while it's pointed at. Each figure opens its detail in the map's place (`panels`). Builds can be
//! saved, compared and shared, and what's new taken to Where to buy. Figures: `nexus_data::fitting`.

use crate::theme::{corner, pal, role, space, Role, Weight};
use crate::widgets::{self, card, card_with, footnote, short_credits, Instrument, Tone};
use compare::{Choice, CompareWith, Pick};
use egui::{Align, Color32, CornerRadius, Label, Layout, Margin, Rect, Response, RichText, Sense, Ui, Vec2};
use egui_phosphor::regular as icon;
use nexus_data::fitting::{self, Figures, Fitted, Goal, Hull, Live, ModuleData, Plan, Setup, SlotDef};
use nexus_data::outfitting::{self, SlotKind};
use nexus_model::fleet::Ship;
use nexus_model::GameState;
use panels::{Panel, PowerEdit, Reported};
use saved::{Builds, SavedBuild};
use std::borrow::Cow;
use std::sync::Arc;

mod card;
mod compare;
mod hulls;
mod map;
mod panels;
mod saved;

/// What the card beside the map shows when no part is picked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Side {
    /// What changed, or the part picked.
    #[default]
    Changes,
    /// What to buy, and the search for it.
    Buy,
    /// The name to save under.
    Save,
}

/// How many steps Undo keeps.
const HISTORY: usize = 200;

impl PlanUi {
    /// Another commander is shown: a plan made from the one before's ship starts over, as does the start with what it
    /// said about their ships; the saved builds, the panel's settings and a plan of a new hull or a pasted build stay.
    pub fn forget_ship(&mut self) {
        if self.plan.is_none() || self.ship.is_some() || self.base.is_some() || self.game.is_some() {
            let old = std::mem::take(self);
            *self = PlanUi { builds: old.builds, setup: old.setup, panel: old.panel, ..PlanUi::default() };
            return;
        }
        // The plan stays, but what it's measured against or tried against can't be the one before's ship.
        let theirs = |c: &Option<CompareWith>| c.as_ref().is_some_and(|c| matches!(c.pick, Some(Pick::Ship(_) | Pick::AsItIs)));
        if theirs(&self.compare) {
            self.compare = None;
        }
        if theirs(&self.target_with) {
            self.target_with = None;
        }
        (self.with_cache, self.against_sums) = (None, None);
    }
}

/// The planner's state.
#[derive(Default)]
pub struct PlanUi {
    plan: Option<Plan>,
    /// What the plan started from: Undo changes goes back to it, and a module picked back comes back as it was there.
    start: Option<Plan>,
    /// The commander's ship the plan is for, as it is: the figures and what's new go against it. None: against the
    /// hull as a shipyard sells it.
    base: Option<Plan>,
    /// That ship's id, kept with a saved build.
    ship: Option<u64>,
    /// "your Kestrel Mk II", "a new Anaconda", "a pasted build".
    source: String,
    /// What the game reported for the commander's ship, to show beside the sums.
    game: Option<Reported>,
    /// The part whose card is open: a slot, or "Armour" for the bulkheads.
    open: Option<String>,
    /// What's typed to search the modules that fit it; the list of every kind is open; as one list of every module.
    filter: String,
    type_open: bool,
    flat: bool,
    /// The plans before each change, oldest first, and the ones undone, for Undo and Redo.
    past: Vec<Plan>,
    future: Vec<Plan>,
    /// What the card beside the map shows; the figure whose detail is open in the map's place, and its tile.
    side: Side,
    sheet: Option<Panel>,
    tile: Option<usize>,
    /// The plan a choice under the pointer would make, and the parts it would change besides the one picked: set while
    /// the card is drawn, shown by the strip and the map.
    hover: Option<Plan>,
    also: Vec<String>,
    /// The same from the frame before, for the map, which is drawn first.
    also_shown: Vec<String>,
    /// What each choice on show gains.
    gains: card::Gains,
    /// A screenshot run's pointer: a choice held as if pointed at (`--tab plan-preview`, `plan-same`).
    held: Option<(Plan, Vec<String>)>,
    hull_text: String,
    paste: String,
    error: Option<String>,
    /// The right side's panel, the pips, what's carried and the discount; the ship the weapons are tried against, and
    /// what's typed to pick it.
    panel: Panel,
    setup: Setup,
    target: String,
    target_with: Option<CompareWith>,
    /// Saved builds; the name the plan was saved or opened under; the Save field while it's open.
    builds: Builds,
    saved_as: Option<String>,
    save_name: Option<String>,
    /// A saved build being renamed (its place in the list, the name typed), and one waiting for Delete's second click.
    renaming: Option<(usize, String)>,
    deleting: Option<usize>,
    /// Why a rename didn't happen.
    rename_problem: Option<String>,
    /// The name a build was just saved under, so what shows it elsewhere is read again.
    just_saved: Option<String>,
    /// The Save field takes the keys when it opens.
    focus_save: bool,
    /// What the Compare panel puts the plan beside (None: the ship as it is, or the hull as a shipyard sells it), and
    /// what's typed to pick another.
    compare: Option<CompareWith>,
    compare_text: String,
    /// While a number field is dragged or typed in, the change it makes, named: a change of the same name since that
    /// drag or typing began replaces the last step instead of adding one.
    live: Option<String>,
    merge: Option<String>,
    /// Worked out once and kept while what they come from stays the same, so a frame redraws without redoing the
    /// sums: the plan as shown, its figures; what it's measured against and its figures; what the reference is; the
    /// choice under the pointer and its figures; the map's layout for a hull and a size.
    shown: Option<Arc<Plan>>,
    sums: Option<(Arc<Plan>, Setup, Arc<Figures>)>,
    with_cache: Option<(Option<CompareWith>, Arc<CompareWith>)>,
    against_sums: Option<(Plan, Setup, Option<Arc<Figures>>)>,
    reference_cache: Option<Arc<Plan>>,
    preview_sums: Option<(Plan, Setup, Option<Arc<Figures>>)>,
    layout: Option<(String, Vec2, map::Layout)>,
    /// How tall the card's content came to last frame, for the narrow layout, where it takes its content's height.
    card_h: f32,
}

/// What a click in the planner asks the Fleet page to do.
pub enum PlanOut {
    /// Find stations that sell what's new in this build (a journal Loadout).
    Buy { loadout: String, source: String },
    /// Find stations that sell one module.
    BuyOne(String),
}

impl PlanUi {
    /// Starts from one of the commander's ships: changes to it, with what's on it now to compare with. A ship without
    /// a recorded build says why on the start screen; a plan already open stays (the Ships tab offers Plan changes
    /// only for a ship that can be planned: [`can_plan`]).
    pub fn start_from_ship(&mut self, s: &Ship) {
        match plan_of(s) {
            Ok(plan) => {
                self.begin(plan.clone(), Some(plan), Some(s), None);
            }
            Err(e) => self.error = Some(e),
        }
    }

    /// Plans `plan`, which Undo changes goes back to, against `base` (the commander's ship `ship` as it is) or else
    /// the hull as a shipyard sells it; `saved_as`: the saved build it is.
    fn begin(&mut self, plan: Plan, base: Option<Plan>, ship: Option<&Ship>, saved_as: Option<String>) {
        let hull = fitting::hull(&plan.hull).map_or_else(|| nexus_data::ships::ship_name(&plan.hull), |h| h.name.clone());
        self.set_start(plan.clone());
        (self.with_cache, self.reference_cache, self.layout, self.live, self.merge) = (None, None, None, None, None);
        self.plan = Some(plan);
        self.base = base.filter(|_| ship.is_some());
        let ship = ship.filter(|_| self.base.is_some());
        self.ship = ship.map(|s| s.id);
        self.game = ship.map(|s| Reported { mass: s.unladen_mass, range: s.max_jump_range, value: s.hull_value + s.modules_value, rebuy: s.rebuy });
        self.source = match ship {
            Some(s) => format!("your {}", s.display_name()),
            None => format!("a new {hull}"),
        };
        self.saved_as = saved_as;
        (self.save_name, self.renaming, self.deleting, self.rename_problem) = (None, None, None, None);
        self.compare = None;
        self.error = None;
        self.select(None);
        (self.past, self.future) = (Vec::new(), Vec::new());
        (self.side, self.sheet, self.tile, self.hover, self.held) = (Side::Changes, None, None, None, None);
    }

    /// Opens a part's card (None: closes it).
    fn select(&mut self, slot: Option<String>) {
        self.open = slot;
        self.side = Side::Changes;
        self.save_name = None;
        self.filter.clear();
        (self.type_open, self.flat) = (false, false);
    }

    /// What the plan starts from: a module picked back comes back as it was there, so the gains worked out against the
    /// old start go.
    fn set_start(&mut self, plan: Plan) {
        self.start = Some(plan);
        self.gains = card::Gains::default();
    }

    /// Makes `p` the plan, keeping the one before it for Undo. A change from a number field being dragged or typed in
    /// (`live`, set by the field) replaces the step it made earlier in that drag or typing: one drag is one step.
    fn commit(&mut self, p: Plan) {
        let live = self.live.take();
        if self.plan.as_ref() == Some(&p) {
            return;
        }
        if live.is_some() && live == self.merge && self.plan.is_some() {
            self.plan = Some(p);
        } else if let Some(old) = self.plan.replace(p) {
            self.past.push(old);
            if self.past.len() > HISTORY {
                self.past.remove(0);
            }
        }
        self.merge = live;
        self.future.clear();
        self.hover = None;
    }

    /// For a number field's response: a new drag or typing starts a new step; while it lasts, its changes (named by
    /// `key`) are one.
    fn field_step(&mut self, r: &Response, key: String) {
        if r.drag_started() || r.gained_focus() {
            self.merge = None;
        }
        if r.changed() && (r.dragged() || r.has_focus()) {
            self.live = Some(key);
        }
    }

    /// The plan as it's drawn this frame, shared without copying it while it stays the same.
    fn snapshot(&mut self) -> Option<Arc<Plan>> {
        let now = self.plan.as_ref()?;
        if self.shown.as_deref() != Some(now) {
            self.shown = Some(Arc::new(now.clone()));
        }
        self.shown.clone()
    }

    /// The plan's figures at the pips set, worked out again only when either changed.
    fn sums(&mut self, plan: &Arc<Plan>) -> Arc<Figures> {
        if let Some((p, s, f)) = &self.sums
            && Arc::ptr_eq(p, plan)
            && *s == self.setup
        {
            return f.clone();
        }
        let f = Arc::new(fitting::figures_with(plan, &self.setup).unwrap_or_default());
        self.sums = Some((plan.clone(), self.setup, f.clone()));
        f
    }

    fn undo(&mut self) {
        self.merge = None;
        if let Some(p) = self.past.pop()
            && let Some(now) = self.plan.replace(p)
        {
            self.future.push(now);
        }
    }

    fn redo(&mut self) {
        self.merge = None;
        if let Some(p) = self.future.pop()
            && let Some(now) = self.plan.replace(p)
        {
            self.past.push(now);
        }
    }

    /// Opens a saved build: against the ship it was planned from while that ship's build is recorded, else against
    /// the hull as a shipyard sells it.
    fn open_saved(&mut self, gs: &GameState, b: &SavedBuild) {
        let Some(plan) = b.to_plan() else {
            self.error = Some(format!("The saved build \u{201c}{}\u{201d} can't be read.", b.name));
            return;
        };
        if fitting::hull(&plan.hull).is_none() {
            self.error = Some(format!("This version of Elite Nexus has no figures for the {} yet.", b.hull()));
            return;
        }
        let ship = b.ship.and_then(|id| gs.fleet.ships.get(&id)).filter(|s| s.ship_type.eq_ignore_ascii_case(&plan.hull));
        let base = ship.and_then(|s| plan_of(s).ok());
        self.begin(plan, base, ship, Some(b.name.clone()));
    }

    /// For a screenshot run: the frame shift drive's card open, with Increased FSD Range to grade 5 and Mass Manager
    /// planned for it, so the engineering and its materials show.
    pub fn demo_fsd(&mut self) {
        let Some(mut plan) = self.plan.clone() else { return };
        if let Some(f) = plan.fitted.iter_mut().find(|f| f.slot == "FrameShiftDrive") {
            f.goal = Some(Goal { experimental: Some("special_fsd_heavy".into()), ..Goal::new("FSD_LongRange", 5) });
            self.commit(plan);
            self.select(Some("FrameShiftDrive".into()));
        }
    }

    /// For a screenshot run, a state of the map no click of the run's can make: `armour` (the bulkheads' card), `weapon`
    /// (the first hardpoint's), `pick` (the first empty optional slot's list of what fits; the last optional slot's
    /// where none is empty; `pick:<words>` with those words in its search, so a kind far down the list shows),
    /// `buy` (what to buy), `save` (the name to save under), `doubled` (a second shield generator, as a build saved with
    /// two holds it, its card open), `preview` (the frame shift drive's
    /// card with its best rating held as if pointed at, so the strip shows what it would do), `same` (heavy duty
    /// planned for the first hull reinforcement package, "Same on the others" held), `core` (Lightest (D) held).
    pub fn demo(&mut self, what: &str) {
        let Some(plan) = self.plan.clone() else { return };
        let Some(hull) = fitting::hull(&plan.hull) else { return };
        match what {
            "armour" => self.select(Some(map::ARMOUR.into())),
            "weapon" => self.select(hull.slots.iter().find(|s| s.kind == SlotKind::Hardpoint).map(|s| s.name.clone())),
            w if w == "pick" || w.starts_with("pick:") => {
                let optional = |s: &&SlotDef| s.kind == SlotKind::Optional;
                // The first empty optional slot; where none is, the last one emptied.
                let empty = hull.slots.iter().filter(optional).find(|s| plan.module_in(&s.name).is_none());
                let slot = empty.or_else(|| hull.slots.iter().rfind(optional));
                if let (None, Some(s)) = (empty, slot) {
                    self.commit(card::with_module(self.start.as_ref(), &plan, &s.name, None));
                }
                self.select(slot.map(|s| s.name.clone()));
                if let Some(words) = w.strip_prefix("pick:") {
                    self.filter = words.to_string();
                }
            }
            "buy" => {
                // Something to buy: the lightest core modules.
                self.commit(card::with_core(self.start.as_ref(), hull, &plan, Some('D')));
                self.side = Side::Buy;
            }
            "save" => self.side = Side::Save,
            "doubled" => {
                // A second shield generator in the first empty optional slot one fits, as a build saved or pasted with
                // two holds it: no pick can fit one.
                let sg = |m: &&ModuleData| matches!(m.grp.as_str(), "sg" | "bsg" | "psg");
                let mut free = hull.slots.iter().filter(|s| s.kind == SlotKind::Optional && plan.module_in(&s.name).is_none());
                if let Some((s, m)) = free.find_map(|s| hull.fits(s).into_iter().find(sg).map(|m| (s, m))) {
                    let mut p = plan.clone();
                    p.set(&s.name, Some(&m.symbol));
                    self.commit(p);
                    self.select(Some(s.name.clone()));
                }
            }
            "preview" => {
                self.select(Some("FrameShiftDrive".into()));
                // The pointer on a blueprint: the longer range, before it's picked.
                let mut p = plan.clone();
                if let Some(f) = p.fitted.iter_mut().find(|f| f.slot == "FrameShiftDrive") {
                    f.goal = Some(Goal::new("FSD_LongRange", 5));
                    self.held = Some((p, Vec::new()));
                }
            }
            "same" => {
                let packs: Vec<String> = plan.fitted.iter().filter(|f| fitting::module(&f.item).is_some_and(|m| m.grp == "hr")).map(|f| f.slot.clone()).collect();
                let Some(first) = packs.first().cloned() else { return };
                let goal = Goal { experimental: Some("special_hullreinforcement_chunky".into()), ..Goal::new("HullReinforcement_HeavyDuty", 5) };
                let mut p = plan.clone();
                if let Some(f) = p.fitted.iter_mut().find(|f| f.slot == first) {
                    f.goal = Some(goal.clone());
                }
                let mut all = p.clone();
                all.fitted.iter_mut().filter(|f| packs.contains(&f.slot)).for_each(|f| f.goal = Some(goal.clone()));
                self.commit(p);
                self.select(Some(first.clone()));
                self.held = Some((all, packs.into_iter().filter(|s| *s != first).collect()));
            }
            "core" => {
                let p = card::with_core(self.start.as_ref(), hull, &plan, Some('D'));
                let also = hull.slots.iter().filter(|s| s.kind == SlotKind::Core && map::changed(&p, &plan, &s.name)).map(|s| s.name.clone()).collect();
                self.held = Some((p, also));
            }
            _ => {}
        }
    }

    /// For a screenshot run: one of the figures' details open in the map's place. `compare` puts the plan beside the
    /// hull as a shipyard sells it; `weapons` tries them against an Anaconda as sold.
    pub fn show_panel(&mut self, name: &str) {
        self.panel = match name {
            "defence" => Panel::Defence,
            "weapons" => Panel::Weapons,
            "power" => Panel::Power,
            "travel" => Panel::Travel,
            "compare" => Panel::Compare,
            _ => Panel::Overview,
        };
        self.sheet = Some(self.panel);
        self.tile = match self.panel {
            Panel::Travel => Some(0),
            Panel::Defence => Some(2),
            Panel::Power => Some(4),
            Panel::Overview => Some(5),
            _ => None,
        };
        if self.panel == Panel::Compare
            && let Some(h) = self.plan.as_ref().and_then(|p| fitting::hull(&p.hull))
        {
            self.compare = Some(new_hull(h, false));
        }
        // Weapons against a ship to show what that takes: an Anaconda as a shipyard sells it.
        if self.panel == Panel::Weapons
            && let Some(h) = fitting::hull("anaconda")
        {
            self.target_with = Some(new_hull(h, true));
        }
    }

    /// Starts from a new hull by its journal symbol or any part of its name (a screenshot run's new Python).
    pub fn start_new(&mut self, symbol: &str) {
        let key = nexus_data::commodities::name_key(symbol);
        if let Some(h) = fitting::hull(symbol).or_else(|| fitting::hulls().iter().find(|h| nexus_data::commodities::name_key(&h.name) == key)).or_else(|| fitting::hulls().iter().find(|h| nexus_data::commodities::name_key(&h.name).contains(&key))) {
            self.start_stock(h);
        }
    }

    fn start_stock(&mut self, hull: &Hull) {
        self.begin(Plan::stock(hull), None, None, None);
    }

    fn start_pasted(&mut self, text: &str) -> Result<(), String> {
        let build = crate::shopping::parse_build(text)?;
        let value: serde_json::Value = serde_json::from_str(&build.loadout).map_err(|_| "That build can't be read.".to_string())?;
        let plan = Plan::from_loadout(&value).ok_or("That build can't be read.")?;
        if fitting::hull(&plan.hull).is_none() {
            return Err(format!("This version of Elite Nexus has no figures for the {} yet.", nexus_data::ships::ship_name(&plan.hull)));
        }
        self.begin(plan, None, None, None);
        self.source = "a pasted build".into();
        self.paste.clear();
        Ok(())
    }

    /// The plan is for one of the commander's ships, so it goes against that ship as it is.
    fn owned(&self) -> bool {
        self.base.is_some()
    }

    /// What the figures and what's new go against: the commander's ship as it is, else the hull as a shipyard sells
    /// it.
    fn reference(&mut self, hull: &Hull) -> Arc<Plan> {
        if let Some(r) = &self.reference_cache {
            return r.clone();
        }
        let r = Arc::new(self.base.clone().unwrap_or_else(|| Plan::stock(hull)));
        self.reference_cache = Some(r.clone());
        r
    }

    /// What every figure's change is against ("Against", and Compare's other side): the one picked, else the
    /// reference.
    fn compare_with(&mut self, hull: &Hull) -> Arc<CompareWith> {
        if let Some((key, w)) = &self.with_cache
            && *key == self.compare
        {
            return w.clone();
        }
        let w = Arc::new(match (&self.compare, &self.base) {
            (Some(c), _) => c.clone(),
            (None, Some(b)) => CompareWith { label: format!("{} as it is", capitalise(&self.source)), short: "As it is".into(), plan: b.clone(), pick: Some(Pick::AsItIs) },
            (None, None) => new_hull(hull, false),
        });
        self.with_cache = Some((self.compare.clone(), w.clone()));
        w
    }
}

/// `plan`'s figures at `setup`, kept in `cache` and worked out again only when either changed.
fn cached_sums(cache: &mut Option<(Plan, Setup, Option<Arc<Figures>>)>, plan: &Plan, setup: &Setup) -> Option<Arc<Figures>> {
    if let Some((p, s, f)) = cache.as_ref()
        && p == plan
        && s == setup
    {
        return f.clone();
    }
    let f = fitting::figures_with(plan, setup).map(Arc::new);
    *cache = Some((plan.clone(), *setup, f.clone()));
    f
}

/// A hull as a shipyard sells it, to compare with ("A new Python") or to try the weapons against ("Python, as a
/// shipyard sells it").
fn new_hull(h: &Hull, target: bool) -> CompareWith {
    let (label, short) = if target { (format!("{}, as a shipyard sells it", h.name), h.name.clone()) } else { (format!("A new {}", h.name), "New hull".to_string()) };
    CompareWith { label, short, plan: Plan::stock(h), pick: Some(Pick::NewHull(h.symbol.clone())) }
}

fn capitalise(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// A table row's hover in a card: `CARD_HI` at half over the card, one step lighter, as `widgets::table` has it.
fn hover_fill() -> Color32 {
    pal::CARD_HI.gamma_multiply(0.5)
}

/// A block that takes a click: `add` in a frame with `margin`, on `fill` (none: the surface it's on), one step lighter
/// while hovered, with corners of `round`. The slots, their engineering and the module lists are made of these.
fn pick_block(ui: &mut Ui, fill: Option<Color32>, round: CornerRadius, margin: Margin, add: impl FnOnce(&mut Ui)) -> Response {
    // The background goes under the content once the hover is known.
    let under = ui.painter().add(egui::Shape::Noop);
    let r = egui::Frame::new()
        .inner_margin(margin)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui);
        })
        .response
        .interact(Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if let Some(c) = fill.or_else(|| r.hovered().then(hover_fill)) {
        ui.painter().set(under, egui::Shape::rect_filled(r.rect, round, c));
    }
    r
}

/// "A new Python" → "a new Python", "Your Kestrel…" → "your Kestrel…"; a saved build's name stays as it is.
fn lower_first(s: &str) -> String {
    for lead in ["A new ", "Your "] {
        if let Some(rest) = s.strip_prefix(lead) {
            return format!("{}{rest}", lead.to_lowercase());
        }
    }
    s.to_string()
}

/// A ship's recorded build as a plan.
/// Whether the planner can start from this ship, and why not.
pub fn can_plan(s: &Ship) -> Result<(), String> {
    plan_of(s).map(|_| ())
}

fn plan_of(s: &Ship) -> Result<Plan, String> {
    let json = s.loadout_json.as_deref().ok_or_else(|| format!("No recorded build for your {} yet: the game writes a ship's modules to its journal only while you fly it. Fly it once and it can be planned.", s.display_name()))?;
    let value: serde_json::Value = serde_json::from_str(json).map_err(|_| "This ship's recorded build can't be read.".to_string())?;
    let plan = Plan::from_loadout(&value).ok_or("This ship's recorded build can't be read.")?;
    if fitting::hull(&plan.hull).is_none() {
        return Err(format!("This version of Elite Nexus has no figures for the {} yet.", s.type_name));
    }
    Ok(plan)
}

/// Under this width the card goes under the map and the two scroll together; the strip stays at the window's bottom.
const STACK_BELOW: f32 = 760.0;
/// The detail each figure of the strip opens.
const TILE_PANELS: [Panel; 6] = [Panel::Travel, Panel::Travel, Panel::Defence, Panel::Defence, Panel::Power, Panel::Overview];

pub fn show(ui: &mut Ui, gs: &GameState, st: &mut PlanUi, rolls: [u32; 5]) -> Option<PlanOut> {
    let Some(plan) = st.snapshot() else {
        widgets::page_scroll(ui, "plan-start", |ui| start(ui, gs, st));
        return None;
    };
    let Some(hull) = fitting::hull(&plan.hull) else {
        st.plan = None;
        return None;
    };
    st.builds.ensure_loaded();
    keys(ui, st);
    // A build saved over: what the plan is measured against and the weapons' target show of it is read again.
    if let Some(name) = st.just_saved.take() {
        let again = |c: &Option<CompareWith>| c.as_ref().and_then(|c| c.pick.clone()).filter(|p| matches!(p, Pick::Saved(n) if n.eq_ignore_ascii_case(&name)));
        if let Some(p) = again(&st.compare) {
            st.compare = resolve(gs, st, &p, None, false);
        }
        if let Some(p) = again(&st.target_with) {
            st.target_with = resolve(gs, st, &p, None, true);
        }
    }
    let figures = st.sums(&plan);
    // What every figure's change and each dot on the map is against: the one picked, else the ship as it is, else the
    // hull as a shipyard sells it. Another hull's build can't mark the map's parts: those go against the plan's start.
    let with = st.compare_with(hull);
    let against = cached_sums(&mut st.against_sums, &with.plan, &st.setup);
    let (marks, marks_label): (Cow<Plan>, String) = if with.plan.hull.eq_ignore_ascii_case(&plan.hull) {
        (Cow::Borrowed(&with.plan), lower_first(&with.label))
    } else {
        (Cow::Owned(st.start.clone().unwrap_or_else(|| (*plan).clone())), "the plan as it started".to_string())
    };

    let full = ui.available_rect_before_wrap();
    let gap = widgets::GAP;
    let page = Rect::from_min_max(full.min, egui::pos2(full.right() - widgets::GUTTER, full.bottom()));
    let width = page.width();
    let mut top = ui.new_child(egui::UiBuilder::new().max_rect(page).layout(Layout::top_down(Align::Min)));
    let mut out = top_row(&mut top, gs, st, hull, &plan, &with);
    let strip_h = widgets::instruments_height(width, 6);
    let strip = Rect::from_min_max(egui::pos2(page.left(), page.bottom() - strip_h), page.max);
    let mid = Rect::from_min_max(egui::pos2(page.left(), top.min_rect().bottom() + gap), egui::pos2(page.right(), strip.top() - gap));
    // A screenshot run's pointer holds its choice.
    let also = st.held.as_ref().map_or_else(|| std::mem::take(&mut st.also_shown), |(_, also)| also.clone());
    let stacked = width < STACK_BELOW;
    let mut from_card = None;
    let left = |ui: &mut Ui, st: &mut PlanUi, room: Rect, out: &mut Option<PlanOut>| {
        // The map, or the detail of a figure in its place: a block of the page either way.
        if let Some(panel) = st.sheet {
            st.panel = panel;
            let from_sheet = sheet(ui, gs, st, hull, &plan, &figures, &with, against.as_deref(), rolls);
            *out = out.take().or(from_sheet);
            return;
        }
        // A scroll bar takes its width from the map. The layout is worked out again only for another size.
        let room = Rect::from_min_size(room.min, Vec2::new(ui.available_width().min(room.width()), room.height()));
        if !matches!(&st.layout, Some((h, size, _)) if *h == hull.symbol && *size == room.size()) {
            let lay = map::layout(hull, room.size());
            let height = room.height().max(lay.needed);
            let lay = if height > room.height() { map::layout(hull, Vec2::new(room.width(), height)) } else { lay };
            st.layout = Some((hull.symbol.clone(), room.size(), lay));
        }
        let Some((_, _, lay)) = &st.layout else { return };
        let height = room.height().max(lay.needed);
        let (rect, _) = ui.allocate_exact_size(Vec2::new(room.width(), height), Sense::hover());
        let input = map::MapIn { hull, plan: &plan, marks: Some(&marks), selected: st.open.as_deref().filter(|_| st.side == Side::Changes), also: &also };
        let clicked = map::show(ui, rect, lay, &input);
        map_note(ui, rect, lay);
        if let Some(slot) = clicked {
            let same = st.open.as_deref() == Some(slot.as_str()) && st.side == Side::Changes;
            st.select(if same { None } else { Some(slot) });
        }
    };
    if stacked {
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(mid).layout(Layout::top_down(Align::Min)));
        egui::ScrollArea::vertical().id_salt("plan-stacked").auto_shrink([false, false]).show(&mut child, |ui| {
            ui.set_width(mid.width());
            let top = ui.cursor().min;
            let room = Rect::from_min_size(top, Vec2::new(mid.width(), map::layout(hull, Vec2::new(mid.width(), 360.0)).needed.max(360.0)));
            let map = st.sheet.is_none();
            left(ui, st, room, &mut out);
            if map {
                crate::layout_dump::frame(ui, "card", Rect::from_min_max(top, egui::pos2(top.x + mid.width(), ui.cursor().top() - ui.spacing().item_spacing.y)), room);
            }
            widgets::page_gap(ui);
            // The card takes its content's height here, so the page is the one scroll and the wheel moves it anywhere.
            let (rect, _) = ui.allocate_exact_size(Vec2::new(mid.width(), st.card_h.max(160.0)), Sense::hover());
            let was = st.card_h;
            from_card = card::show(ui, rect, gs, st, hull, &plan, &figures, &marks, &marks_label, rolls);
            if (st.card_h - was).abs() > 0.5 {
                ui.ctx().request_repaint();
            }
        });
    } else {
        let side_w = (width * 0.3).clamp(300.0, 380.0);
        let room = Rect::from_min_max(mid.min, egui::pos2(mid.right() - side_w - gap, mid.bottom()));
        // The map is one block of the page; a figure's detail brings its own cards.
        if st.sheet.is_none() {
            crate::layout_dump::frame(ui, "card", room, room);
        }
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(room).layout(Layout::top_down(Align::Min)));
        child.set_clip_rect(room.expand2(Vec2::new(6.0, 4.0)).intersect(ui.clip_rect()));
        // A big hull's map is taller than the room in a small window: its bar shows that it scrolls (the theme's
        // floating bars hide until hovered), beside the map rather than over its slots, as `widgets::capped_list`'s.
        let scroll = &mut child.spacing_mut().scroll;
        scroll.dormant_handle_opacity = 0.5;
        scroll.floating_allocated_width = scroll.bar_width + space::S4;
        egui::ScrollArea::vertical().id_salt(("plan-left", st.sheet.is_some())).auto_shrink([false, false]).show(&mut child, |ui| {
            left(ui, st, room, &mut out);
        });
        let side = Rect::from_min_max(egui::pos2(mid.right() - side_w, mid.top()), mid.max);
        from_card = card::show(ui, side, gs, st, hull, &plan, &figures, &marks, &marks_label, rolls);
    }
    out = out.take().or(from_card);
    // What the choice under the pointer would do, in the strip; the parts it would change, ringed on the map next frame.
    let (hover, hover_also) = match &st.held {
        Some((p, also)) => (Some(p.clone()), also.clone()),
        None => (st.hover.take(), std::mem::take(&mut st.also)),
    };
    // The map rings what a choice would change a frame later: one more frame when that changes, none while the pointer
    // rests. The choice's figures are worked out once for it.
    if hover_also != also {
        ui.ctx().request_repaint();
    }
    st.also_shown = hover_also;
    let preview = hover.as_ref().and_then(|p| cached_sums(&mut st.preview_sums, p, &st.setup));
    // Pinned: what scrolls over it ends above it (tools\dev\spacing-check.ps1).
    crate::layout_dump::mark(ui, "pinned", strip);
    let mut strip_ui = ui.new_child(egui::UiBuilder::new().max_rect(strip).layout(Layout::top_down(Align::Min)));
    let no_engines = no_thrusters(hover.as_ref().unwrap_or(&*plan));
    let items = instruments(hull, &figures, against.as_deref(), preview.as_deref(), &against_words(&with), st.sheet.and(st.tile), width / 6.0 < 130.0, no_engines);
    if let Some(i) = widgets::instruments(&mut strip_ui, "plan", &items) {
        let panel = TILE_PANELS[i.min(5)];
        if st.tile == Some(i) && st.sheet.is_some() {
            (st.sheet, st.tile) = (None, None);
        } else {
            (st.sheet, st.tile) = (Some(panel), Some(i));
        }
    }
    ui.advance_cursor_after_rect(Rect::from_min_max(full.min, page.max));
    // A click or Ctrl+Z changed the plan after it was drawn from: draw the new one now, not at the next tick.
    if st.plan.as_ref() != Some(&*plan) {
        ui.ctx().request_repaint();
    }
    out
}

/// Ctrl+Z and Ctrl+Y (or Ctrl+Shift+Z) step back and forth through the plan's changes, Escape closes what's open: a
/// figure's detail, then what to buy or the name to save under, then the part's card. Not while a field has the keys.
fn keys(ui: &Ui, st: &mut PlanUi) {
    if ui.memory(|m| m.focused().is_some()) {
        return;
    }
    let (undo, redo, escape) = ui.input(|i| {
        let z = i.key_pressed(egui::Key::Z);
        (i.modifiers.command && !i.modifiers.shift && z, i.modifiers.command && (i.key_pressed(egui::Key::Y) || i.modifiers.shift && z), i.key_pressed(egui::Key::Escape))
    });
    if undo {
        st.undo();
    }
    if redo {
        st.redo();
    }
    if escape {
        if st.sheet.is_some() {
            (st.sheet, st.tile) = (None, None);
        } else if st.side != Side::Changes {
            st.side = Side::Changes;
            st.save_name = None;
        } else if st.open.is_some() {
            st.select(None);
        }
    }
}

/// "against your ship", "against as sold", "against Explorer": what a figure's change in the strip is measured from.
fn against_words(with: &CompareWith) -> String {
    match &with.pick {
        Some(Pick::AsItIs) => "against your ship".into(),
        Some(Pick::NewHull(_)) => "against as sold".into(),
        _ => format!("against {}", with.short),
    }
}

/// A change as the strip writes it ("+31.1"), and whether it's for the better; none when the figure didn't move.
fn moved(now: f64, was: f64, decimals: usize, more_is_better: bool) -> Option<(String, bool)> {
    let d = now - was;
    if !d.is_finite() || d.abs() < 0.5 * 10f64.powi(-(decimals as i32)) {
        return None;
    }
    Some((format!("{}{}", if d > 0.0 { "+" } else { "\u{2212}" }, widgets::grouped(d.abs(), decimals)), (d > 0.0) == more_is_better))
}

/// A change of cost in credits ("+40 k Cr", "−1.2 M Cr"), and whether it's for the better (cheaper); none when it
/// didn't move by a credit.
fn credits_change(now: f64, was: f64) -> Option<(String, bool)> {
    let d = (now - was).round();
    if !d.is_finite() || d == 0.0 {
        return None;
    }
    Some((widgets::signed_credits(d as i64), d < 0.0))
}

/// Why the thrusters have no speed to show: none fitted, or ones newer than this version's data; None when they do.
fn no_thrusters(plan: &Plan) -> Option<&'static str> {
    match plan.module_in("MainEngines") {
        None => Some("no thrusters fitted"),
        Some(m) if fitting::module(&m.item).is_none() => Some("thrusters newer than this version's data"),
        Some(_) => None,
    }
}

/// The strip's six figures: the plan's (`f`), each with its change against `against`; or, while a choice is pointed
/// at, what it would make them (`preview`), each with what it would change. `no_thrusters`: why the plan shown has no
/// speed to show ([`no_thrusters`]).
/// `tight`: tiles too narrow for "Power, deployed" and what the plant makes; the meter still shows the share.
#[allow(clippy::too_many_arguments)]
fn instruments(hull: &Hull, f: &Figures, against: Option<&Figures>, preview: Option<&Figures>, against_note: &str, open: Option<usize>, tight: bool, no_thrusters: Option<&str>) -> Vec<Instrument> {
    let v = preview.unwrap_or(f);
    let (note, same) = if preview.is_some() { ("if you pick it".to_string(), "no change".to_string()) } else { (against_note.to_string(), "no change".to_string()) };
    // The change of one figure: the preview's against the plan, or the plan's against what it's measured from.
    let change = |get: &dyn Fn(&Figures) -> f64, decimals: usize, more: bool| match preview {
        Some(p) => moved(get(p), get(f), decimals, more),
        None => against.and_then(|b| moved(get(f), get(b), decimals, more)),
    };
    let tile = |i: usize, label: &str, value: f64, decimals: usize, unit: &str, change: Option<(String, bool)>, more: String| Instrument {
        label: label.into(),
        value,
        decimals,
        unit: unit.into(),
        preview: preview.is_some() && change.is_some(),
        change,
        change_note: note.clone(),
        same: same.clone(),
        more,
        selected: open == Some(i),
        tip: "Click for its detail".into(),
        ..Instrument::default()
    };
    let shield = |x: &Figures| x.shield.map_or(0.0, |s| s.strength);
    let pct = |x: f64| format!("{:.0}\u{a0}%", x * 100.0);
    let mut range = tile(0, "Jump range", v.max_range, 2, "ly", change(&|x| x.max_range, 2, true), format!("full tank {:.1} · laden {:.1}", v.full_tank_range, v.laden_range));
    if v.max_range <= 0.0 {
        range.text = Some("None".into());
        range.unit.clear();
        range.more = "no frame shift drive with figures".into();
    }
    let mut speed = tile(1, "Speed", v.speed, 0, "m/s", change(&|x| x.speed, 0, true), if v.boost > 0.0 { format!("boost {:.0} m/s", v.boost) } else { "can't boost".into() });
    if v.speed <= 0.0 {
        speed.unit.clear();
        // As the Overview says it: no thrusters, or thrusters without figures, aren't a ship too heavy to move.
        match no_thrusters {
            Some(why) => {
                speed.text = Some("No figures".into());
                speed.more = why.into();
            }
            None => {
                speed.text = Some("Too heavy".into());
                speed.more = "more than these thrusters move".into();
            }
        }
    }
    let mut shields = tile(2, "Shields", shield(v), 0, "MJ", change(&shield, 0, true), v.shield.map_or_else(|| "no shield generator, or it's off".to_string(), |s| format!("kin {:.0} · therm {:.0} · expl {}", s.res.kinetic * 100.0, s.res.thermal * 100.0, pct(s.res.explosive))));
    if v.shield.is_none() {
        shields.text = Some("None".into());
        shields.unit.clear();
    }
    let armour = tile(3, "Armour", v.armour, 0, "", change(&|x| x.armour, 0, true), format!("hull {} · hardness {:.0}", widgets::grouped(hull.base_armour, 0), v.hardness));
    let plant = v.power_generated.max(0.01);
    let share = v.power_deployed / plant;
    let over = v.power_deployed > v.power_generated + 1e-9;
    // A coloured meter carries its word (docs/DESIGN.md): in the label, which a compact strip keeps (it drops the last
    // line), and in the last line.
    let close = !over && share > 0.9;
    let label = match (over, close, tight) {
        (true, ..) => "Power · over",
        (_, true, _) => "Power · near limit",
        (.., true) => "Power",
        _ => "Power, deployed",
    };
    let more = if over { "more than the plant makes".to_string() } else if close { format!("{:.0} % · near the plant's limit", share * 100.0) } else { format!("{:.0} % · retracted {:.1}", share * 100.0, v.power_retracted) };
    let mut power = tile(4, label, v.power_deployed, 1, &if tight { "MW".to_string() } else { format!("/ {:.1} MW", v.power_generated) }, change(&|x| x.power_deployed, 1, false), more);
    power.meter = Some((share.min(1.0) as f32, if over { pal::BAD } else if share > 0.9 { pal::WARN } else { widgets::neutral() }));
    // In the unit the cost reads best in.
    let total = v.total_cost();
    let (scale, unit, decimals) = if total >= 1e9 { (1e9, "B Cr", 2) } else if total >= 1e6 { (1e6, "M Cr", 1) } else { (1e3, "k Cr", 0) };
    // Its change in credits: a 40,000 Cr swap on a ship of millions isn't "no change".
    let cost_change = match preview {
        Some(p) => credits_change(p.total_cost(), f.total_cost()),
        None => against.and_then(|b| credits_change(f.total_cost(), b.total_cost())),
    };
    let cost = tile(5, "Cost", total / scale, decimals, unit, cost_change, format!("mass {} t · rebuy {}", widgets::grouped(v.unladen_mass, 1), short_credits(v.rebuy() as i64)));
    vec![range, speed, shields, armour, power, cost]
}

/// The map's note: it is drawn from the hull's slots, not the ship's shape. In the empty corner over the nose's left
/// edge, closable; closed, or where a hardpoint sits in that corner, an info icon keeps it in its tooltip.
fn map_note(ui: &mut Ui, rect: Rect, lay: &map::Layout) {
    const KEY: &str = "fleet.plan-map";
    const TEXT: &str = "Drawn from the hull's slots: sizes are to scale, the places are not the real ship's. Hull shapes aren't in the data.";
    let t = widgets::closable(ui, KEY);
    let width = if lay.narrow { 150.0 } else { 220.0 };
    let job = |w: f32| {
        let mut job = egui::text::LayoutJob::single_section(TEXT.to_owned(), egui::TextFormat { line_height: Some(16.0), ..Role { weight: Weight::Regular, ..role::LABEL }.format() });
        job.wrap.max_width = w;
        job
    };
    let galley = ui.painter().layout_job(job(width - 34.0));
    let note = Rect::from_min_size(rect.min, Vec2::new(width, galley.size().y + 12.0));
    let at = rect.min.to_vec2();
    let free = !lay.places.iter().any(|p| p.rect.translate(at).intersects(note.expand(4.0)));
    let icon_at = Rect::from_min_size(rect.min, Vec2::new(18.0, 20.0));
    if t <= 0.0 || !free {
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(icon_at));
        if free {
            widgets::note_icon(&mut child, KEY, TEXT);
        } else {
            child.add(Label::new(role::BODY.with_color(pal::DIM).text(icon::INFO)).sense(Sense::hover())).on_hover_text(TEXT);
        }
        return;
    }
    let mut p = ui.painter().clone();
    p.multiply_opacity(t);
    p.rect_filled(note, corner::CALLOUT, pal::FIELD);
    p.galley(note.min + Vec2::new(10.0, 6.0), galley, pal::DIM);
    let mark = Rect::from_min_size(egui::pos2(note.right() - 20.0, note.top() + 5.0), Vec2::new(widgets::close_mark_width(ui), 18.0));
    if widgets::close_mark(ui, &p, mark, egui::Id::new("fleet.plan-map-close"), t, "Hide this text", "Hide this text: an info icon keeps it in its tooltip, and a click on it brings it back.") {
        crate::texts::set_closed(ui.ctx(), KEY, true);
    }
}

/// A figure's detail, in the map's place: the panels' tabs (every panel is one click from any other), the pips and
/// what's carried where they count, then the panel. Returns what a click asks the Fleet page for.
#[allow(clippy::too_many_arguments)]
fn sheet(ui: &mut Ui, gs: &GameState, st: &mut PlanUi, hull: &Hull, plan: &Plan, figures: &Figures, with: &CompareWith, against: Option<&Figures>, rolls: [u32; 5]) -> Option<PlanOut> {
    let mut out = None;
    let mut panel = st.panel;
    // The tabs on their own row, with the way back to the ship at its right end.
    let row = ui.available_rect_before_wrap();
    let close_w = 132.0;
    let tabs = ui.scope_builder(egui::UiBuilder::new().max_rect(Rect::from_min_max(row.min, egui::pos2(row.right() - close_w - space::S8, row.bottom()))).layout(Layout::top_down(Align::Min)), |ui| panels::tabs(ui, &mut panel)).response.rect;
    let mut close = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(egui::pos2(row.right() - close_w, tabs.top()), egui::pos2(row.right(), tabs.bottom()))).layout(Layout::right_to_left(Align::Center)));
    if widgets::button(&mut close, &format!("{} The ship", icon::ARROW_LEFT)).on_hover_text("Back to the map of the ship (Esc)").clicked() {
        (st.sheet, st.tile) = (None, None);
        return None;
    }
    if panel != st.panel {
        st.panel = panel;
        st.sheet = Some(panel);
        st.tile = TILE_PANELS.iter().position(|p| *p == panel);
    }
    widgets::page_gap(ui);
    let (owned, source, game) = (st.owned(), st.source.clone(), st.game);
    let reference = st.reference(hull);
    let targets = if panel == Panel::Weapons { target_options(gs, st) } else { Vec::new() };
    let options = if panel == Panel::Compare { compare_options(gs, st, hull) } else { Vec::new() };
    let chosen = st.target_with.as_ref().and_then(|t| fitting::figures(&t.plan).map(|f| (t.label.clone(), f)));
    let (mut setup, mut target, mut compare_text) = (st.setup, std::mem::take(&mut st.target), std::mem::take(&mut st.compare_text));
    let (mut power_edit, mut compare_pick, mut target_pick) = (None, None, None);
    if panel.uses_setup() {
        panels::setup_bar(ui, &mut setup, figures, panel);
        widgets::page_gap(ui);
    }
    match panel {
        Panel::Overview => {
            // The game's own figures beside the sums, while the plan is still the ship as it is.
            let as_now = owned && st.base.as_ref() == Some(plan);
            let compared = format!("Compared with {}", lower_first(&with.label));
            panels::overview(ui, hull, plan, figures, against, &compared, game.filter(|_| as_now));
            widgets::page_gap(ui);
            out = whats_new(ui, hull, Some(&reference), owned, &source, plan, setup.discount);
            materials_card(ui, gs, plan, rolls);
        }
        Panel::Defence => panels::defence(ui, figures),
        Panel::Weapons => target_pick = panels::weapons(ui, figures, &mut target, chosen.as_ref().map(|(l, f)| (l.as_str(), f)), &targets),
        Panel::Power => power_edit = panels::power(ui, plan, figures),
        Panel::Travel => panels::travel(ui, figures),
        Panel::Compare => compare_pick = compare_panel(ui, hull, figures, with, &options, &setup, &mut compare_text),
    }
    (st.setup, st.target, st.compare_text) = (setup, target, compare_text);
    if let Some((pick, label)) = compare_pick {
        st.compare = resolve(gs, st, &pick, Some(&label), false);
    }
    if let Some((pick, label)) = target_pick {
        st.target_with = resolve(gs, st, &pick, Some(&label), true);
    }
    if let Some(e) = power_edit {
        let mut p = plan.clone();
        match e {
            PowerEdit::Priority(slot, g) => p.fitted.iter_mut().filter(|f| f.slot == slot).for_each(|f| f.priority = g),
            PowerEdit::On(slot, on) => p.fitted.iter_mut().filter(|f| f.slot == slot).for_each(|f| f.on = on),
            PowerEdit::HatchPriority(g) => p.hatch_priority = g,
            PowerEdit::Hatch(on) => p.hatch = on,
        }
        st.commit(p);
    }
    out
}

/// No plan yet: pick a hull, one of your ships or a saved build, or paste a build; or pick a hull from the table of
/// them all.
fn start(ui: &mut Ui, gs: &GameState, st: &mut PlanUi) {
    st.builds.ensure_loaded();
    start_card(ui, gs, st);
    if st.plan.is_some() {
        return;
    }
    if !st.builds.list.is_empty() || st.builds.problem.is_some() || st.builds.notice.is_some() {
        widgets::page_gap(ui);
        saved_card(ui, gs, st);
        if st.plan.is_some() {
            return;
        }
    }
    widgets::page_gap(ui);
    widgets::panel(ui, "Every hull", "Sort them by price, speed, shields, armour, mass or slots; click a ship to start a plan from it as a shipyard sells it.", |_| {}, |ui| {
        if let Some(h) = hulls::table(ui) {
            st.start_stock(h);
        }
    });
}

/// The saved builds: open, rename or delete each.
fn saved_card(ui: &mut Ui, gs: &GameState, st: &mut PlanUi) {
    let count = match st.builds.list.len() {
        1 => "1 build".to_string(),
        n => format!("{n} builds"),
    };
    widgets::panel(ui, "Your saved builds", &format!("{count}: open one to plan from it, rename it or delete it"), |_| {}, |ui| {
        if let Some(p) = &st.builds.problem {
            widgets::callout(ui, Tone::Danger, p, "", "");
        }
        if let Some(n) = &st.builds.notice {
            widgets::callout(ui, Tone::Warn, n, "", "");
        }
        let (mut open, mut rename, mut delete, mut cancel) = (None, None, None, false);
        let list = &st.builds.list;
        let field = |i: usize| egui::Id::new(("plan-rename", i));
        widgets::table(ui, "plan-saved", |t| {
            t.vscroll(false)
                .column(widgets::flex_column(160.0))
                .column(egui_extras::Column::exact(150.0))
                .column(egui_extras::Column::exact(110.0))
                .column(egui_extras::Column::exact(180.0))
                .header(panels::HEAD_H, |mut h| {
                    for t in ["Build", "Ship", "Saved", ""] {
                        h.col(|ui| widgets::th(ui, t));
                    }
                })
                .body(|body| {
                    body.rows(panels::LINE_ROW_H + space::S8, list.len(), |mut row| {
                        let i = row.index();
                        let Some(b) = list.get(i) else { return };
                        // The name, or while it's renamed the field to type it in: Enter keeps it, Escape doesn't.
                        row.col(|ui| match &mut st.renaming {
                            Some((at, text)) if *at == i => {
                                let edit = ui.add(egui::TextEdit::singleline(text).id(field(i)).desired_width(ui.available_width() - 8.0));
                                if edit.lost_focus() {
                                    if ui.input(|k| k.key_pressed(egui::Key::Enter)) {
                                        rename = Some((i, text.clone()));
                                    } else if ui.input(|k| k.key_pressed(egui::Key::Escape)) {
                                        cancel = true;
                                    }
                                }
                            }
                            _ => {
                                ui.add(Label::new(NAME.text(&b.name)).truncate());
                            }
                        });
                        row.col(|ui| {
                            let mine = b.ship.and_then(|id| gs.fleet.ships.get(&id)).map(|s| format!(", planned from your {}", s.display_name())).unwrap_or_default();
                            ui.add(Label::new(b.hull()).truncate()).on_hover_text(format!("{}{mine}", b.hull()));
                        });
                        row.col(|ui| {
                            ui.label(role::SECONDARY.tabular().text(nexus_journal::Timestamp(b.saved).to_local_string("%d %b %Y")));
                        });
                        row.col(|ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                // Delete asks again; rename has its own buttons.
                                if st.deleting == Some(i) {
                                    if widgets::button(ui, &format!("{} Delete", icon::TRASH)).on_hover_text("Delete this saved build for good").clicked() {
                                        delete = Some(i);
                                    }
                                    if widgets::button(ui, "Keep").clicked() {
                                        st.deleting = None;
                                    }
                                    return;
                                }
                                if let Some((at, text)) = &st.renaming
                                    && *at == i
                                {
                                    if widgets::button(ui, "Rename").clicked() {
                                        rename = Some((i, text.clone()));
                                    }
                                    if widgets::button(ui, "Cancel").clicked() {
                                        cancel = true;
                                    }
                                    return;
                                }
                                if widgets::button(ui, "Open").on_hover_text("Plan from this build").clicked() {
                                    open = Some(i);
                                }
                                if widgets::icon_button(ui, icon::PENCIL_SIMPLE, "Rename").clicked() {
                                    st.renaming = Some((i, b.name.clone()));
                                    st.deleting = None;
                                    ui.memory_mut(|m| m.request_focus(field(i)));
                                }
                                if widgets::icon_button(ui, icon::TRASH, "Delete").clicked() {
                                    st.deleting = Some(i);
                                    st.renaming = None;
                                }
                            });
                        });
                    });
                });
        });
        if cancel {
            st.renaming = None;
        }
        if let Some(p) = &st.rename_problem {
            ui.add(Label::new(role::SECONDARY.with_color(pal::WARN).paragraph(format!("{} {p}", icon::WARNING_CIRCLE))).wrap());
        }
        footnote(ui, "Saved on this computer, in Elite Nexus's data folder (builds.json), with the engineering planned for each.");
        if let Some((i, name)) = rename {
            // A name taken already keeps the field open, saying so.
            match st.builds.rename(i, &name) {
                Ok(()) => {
                    st.renaming = None;
                    st.rename_problem = None;
                }
                Err(e) => st.rename_problem = Some(e),
            }
        }
        if cancel || st.renaming.is_none() {
            st.rename_problem = None;
        }
        // A failed delete keeps the build, and the card says why (builds.problem).
        if let Some(i) = delete
            && st.builds.delete(i).is_ok()
        {
            st.deleting = None;
        }
        if let Some(b) = open.and_then(|i| st.builds.list.get(i).cloned()) {
            st.open_saved(gs, &b);
        }
    });
}

/// Where to start: a new hull, one of your ships, or a pasted build.
fn start_card(ui: &mut Ui, gs: &GameState, st: &mut PlanUi) {
    card(ui, "Plan a loadout", |ui| {
        ui.add(Label::new(role::BODY.with_color(pal::DIM).paragraph("Plan a ship's modules and see what they come to as you change them: jump range, speed, shields, armour, power, mass and cost. Then find the stations that sell what you'd buy.")).wrap());
        widgets::block_gap(ui);
        // Three ways to start, each under its label (docs/DESIGN.md › Fields: the label above, help under it).
        let done = widgets::labelled(ui, "Start from a new hull", |ui| {
            // In a row, so the field's ▾ (the whole list) sits beside it.
            ui.horizontal(|ui| {
                widgets::combobox(ui, "plan-hull", &mut st.hull_text, "Type a ship: Python, Mandalay, Type-9…", 360.0, |typed| {
                    let k = nexus_data::commodities::name_key(typed);
                    fitting::hulls()
                        .iter()
                        .filter(|h| k.is_empty() || nexus_data::commodities::name_key(&h.name).contains(&k))
                        .map(|h| widgets::Suggestion { text: h.name.clone(), detail: format!("{} pad · {}", h.pad, short_credits(hulls::shipyard_price(h) as i64)), starred: false })
                        .collect()
                })
            })
            .inner
        });
        if let Some(name) = done.picked
            && let Some(h) = fitting::hulls().iter().find(|h| h.name == name)
        {
            st.start_stock(h);
            return;
        }
        let mut mine: Vec<&Ship> = gs.fleet.ships.values().filter(|s| s.loadout_json.is_some()).collect();
        mine.sort_by(|a, b| (Some(b.id) == gs.fleet.current_ship_id).cmp(&(Some(a.id) == gs.fleet.current_ship_id)).then(b.total_value().cmp(&a.total_value())));
        if !mine.is_empty() {
            widgets::block_gap(ui);
            let mut pick = None;
            widgets::labelled(ui, "Or plan changes to one of your ships", |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::splat(space::S8);
                    for s in &mine {
                        if widgets::pill(ui, false, &super::ship_label(s)).clicked() {
                            pick = Some(*s);
                        }
                    }
                });
            });
            if let Some(s) = pick {
                st.start_from_ship(s);
            }
            let without = gs.fleet.ships.len() - mine.len();
            if without > 0 {
                footnote(ui, &format!("{without} more of your ships have no recorded build: the game writes a ship's modules to its journal only while you fly it. Fly one once and it appears here."));
            }
        }
        widgets::block_gap(ui);
        widgets::labelled(ui, "Or paste a build", |ui| {
            let edit = ui.add(egui::TextEdit::multiline(&mut st.paste).hint_text("A SLEF export from EDSY or Coriolis, a link from either that opens a build, or a build copied on the Ships tab").desired_rows(2).desired_width(f32::INFINITY));
            if edit.changed() && !st.paste.trim().is_empty() {
                let text = st.paste.clone();
                if let Err(e) = st.start_pasted(&text) {
                    st.error = Some(e);
                }
            }
            if let Some(e) = &st.error {
                ui.add(Label::new(role::SECONDARY.with_color(pal::BAD_TEXT).paragraph(format!("{} {e}", icon::WARNING_CIRCLE))).wrap());
            }
        });
    });
}

/// How many modules of the plan aren't in `reference`.
fn new_count(reference: Option<&Plan>, plan: &Plan) -> usize {
    let mut left: Vec<&str> = reference.map(|b| b.fitted.iter().map(|f| f.item.as_str()).collect()).unwrap_or_default();
    let mut new = 0;
    for f in &plan.fitted {
        match left.iter().position(|i| *i == f.item) {
            Some(i) => {
                left.remove(i);
            }
            None => new += 1,
        }
    }
    new + usize::from(reference.is_some_and(|r| r.bulkheads != plan.bulkheads))
}

/// The row over the map: the hull's name and what the plan is a change to; then Undo and Redo, what the figures are
/// measured against, Share, Save, Where to buy (the view's one primary action) and the way to another ship. In a
/// narrower window the words go first (into the name's tooltip), then the buttons' labels shorten, then they take a row
/// of their own.
fn top_row(ui: &mut Ui, gs: &GameState, st: &mut PlanUi, hull: &Hull, plan: &Plan, with: &CompareWith) -> Option<PlanOut> {
    let mut out = None;
    let compact = widgets::compact(ui.ctx());
    let title_role = if compact { role::PAGE_TITLE_COMPACT } else { role::PAGE_TITLE };
    let what = match (&st.saved_as, st.owned()) {
        (Some(name), _) => format!("\u{201c}{name}\u{201d}"),
        (None, true) => capitalise(&format!("changes to {}", st.source.trim_start_matches("your "))),
        (None, false) => capitalise(&st.source),
    };
    // Each part a fact of its own, as Fleet › Ships' line under a ship's name has them ("Small pad"), not a sentence.
    let pad = match hull.pad {
        'S' => "Small pad",
        'M' => "Medium pad",
        _ => "Large pad",
    };
    let sub = format!("{} · {pad}", hull.manufacturer);
    let new = new_count(Some(&st.reference(hull)), plan);
    // Something to buy: what the plan adds, or a new hull, which is bought whole.
    let to_buy = new > 0 || !st.owned();
    let short = against_words(with);
    let short = short.trim_start_matches("against ");
    // Shortened, the hull as a shipyard sells it reads "stock".
    let shorter = if matches!(with.pick, Some(Pick::NewHull(_))) { "stock" } else { short };
    let buying = st.side == Side::Buy;
    // The buttons' words at each step, and how wide they come to.
    let words = |level: u8| -> [String; 4] {
        match level {
            0 => [format!("Against: {short} {}", icon::CARET_DOWN), format!("Share {}", icon::CARET_DOWN), "Save".into(), if new > 0 { format!("Where to buy · {new} new") } else { "Where to buy".into() }],
            1 => [format!("vs {shorter} {}", icon::CARET_DOWN), format!("Share {}", icon::CARET_DOWN), "Save".into(), "Where to buy".into()],
            _ => [format!("{} {}", icon::SCALES, icon::CARET_DOWN), icon::SHARE_NETWORK.to_string(), icon::FLOPPY_DISK.to_string(), format!("{} Buy", icon::STOREFRONT)],
        }
    };
    let text_w = |ui: &Ui, text: &str, r: Role| ui.painter().layout_no_wrap(text.to_owned(), r.font(), pal::TEXT).size().x;
    let gap = space::S8;
    let buttons_w = |ui: &Ui, level: u8| {
        let w = words(level);
        // Undo, Redo and the way out are 30 each; a secondary button pads 14 a side, the primary 18.
        3.0 * 30.0 + w[..3].iter().map(|t| text_w(ui, t, role::BODY) + 30.0).sum::<f32>() + (text_w(ui, &w[3], role::BODY.semibold()) + 38.0).max(64.0) + 6.0 * gap
    };
    let avail = ui.available_width();
    let title_w = text_w(ui, &hull.name, title_role);
    let chip_w = widgets::badge_size(ui, &what).x;
    let sub_w = text_w(ui, &sub, role::SECONDARY);
    // (the buttons' step, the chip shows, the line shows, the buttons take their own row)
    let (level, chip, line, two_rows) = if title_w + 12.0 + chip_w + 12.0 + sub_w + 24.0 + buttons_w(ui, 0) <= avail {
        (0, true, true, false)
    } else if title_w + 12.0 + chip_w + 24.0 + buttons_w(ui, 0) <= avail {
        (0, true, false, false)
    } else if title_w + 12.0 + chip_w + 24.0 + buttons_w(ui, 1) <= avail {
        (1, true, false, false)
    } else if title_w + 20.0 + buttons_w(ui, 1) <= avail {
        (1, false, false, false)
    } else if title_w + 20.0 + buttons_w(ui, 2) <= avail {
        (2, false, false, false)
    } else {
        (if buttons_w(ui, 1) <= avail { 1 } else { 2 }, title_w + 12.0 + chip_w <= avail, false, true)
    };
    let labels = words(level);
    let tip = format!("{} · {what} · {sub}", hull.name);
    let mut reset = false;
    let owned = st.owned();
    let top = ui.cursor().top();
    let lead = |ui: &mut Ui| {
        ui.spacing_mut().item_spacing.x = 12.0;
        ui.add(Label::new(title_role.text(&hull.name)).truncate()).on_hover_text(&tip);
        if chip {
            widgets::badge(ui, &what, pal::GRAY).on_hover_text(if owned { "Every change is planned against this ship of yours" } else { "What this plan started from" });
        }
        if line {
            ui.add(Label::new(role::SECONDARY.text(&sub)).truncate());
        }
    };
    let mut buttons = |ui: &mut Ui, st: &mut PlanUi| {
        ui.spacing_mut().item_spacing.x = gap;
        if widgets::icon_button(ui, icon::HOUSE, "Another ship: pick another hull, ship or saved build").clicked() {
            reset = true;
        }
        let buy_tip = if to_buy {
            "Find the nearest stations that sell what you'd buy for this build: what you don't have already, on a ship of yours of this type or in your storage. Coming back, the card lists what you'd buy."
        } else {
            "Nothing to buy yet: the card says so. Change a part and this finds the stations that sell it."
        };
        // One primary action a view: while the name to save under is asked, its Save is it.
        let buy = if buying || st.save_name.is_some() { widgets::button(ui, &labels[3]) } else { widgets::primary_button(ui, &labels[3]) };
        if buy.on_hover_text(buy_tip).clicked() {
            // With something to buy the search starts at once, as one click always did; the card lists what it is.
            if to_buy {
                out = Some(PlanOut::Buy { loadout: plan.to_loadout().to_string(), source: format!("planned ({})", st.saved_as.clone().unwrap_or_else(|| st.source.clone())) });
                st.side = Side::Buy;
            } else {
                st.side = if buying { Side::Changes } else { Side::Buy };
            }
            st.save_name = None;
            st.open = None;
        }
        let saved = st.saved_as.is_some() && st.start.as_ref() == Some(plan);
        let save = widgets::button(ui, &if saved && level < 2 { format!("Saved {}", icon::CHECK) } else { labels[2].clone() });
        if save.on_hover_text("Keep this build on this computer, with the engineering planned for it, to open, compare or share later").clicked() {
            st.open = None;
            st.save_name = None;
            st.focus_save = true;
            st.side = if st.side == Side::Save { Side::Changes } else { Side::Save };
        }
        // Shared with the engineering planned here, which EDSY and Coriolis show; Where to buy needs only the modules.
        share_menu(ui, &labels[1], plan);
        against_menu(ui, gs, st, &labels[0], with, hull);
        ui.add_enabled_ui(!st.future.is_empty(), |ui| {
            if widgets::icon_button(ui, icon::ARROW_CLOCKWISE, "Redo (Ctrl+Y)").clicked() {
                st.redo();
            }
        });
        ui.add_enabled_ui(!st.past.is_empty(), |ui| {
            let tip = match st.past.len() {
                0 => "Undo (Ctrl+Z): nothing changed yet".to_string(),
                1 => "Undo the last change (Ctrl+Z)".to_string(),
                n => format!("Undo the last change (Ctrl+Z): {n} steps back to the start"),
            };
            if widgets::icon_button(ui, icon::ARROW_COUNTER_CLOCKWISE, &tip).clicked() {
                st.undo();
            }
        });
    };
    let row_h = 36.0;
    if two_rows {
        ui.allocate_ui_with_layout(Vec2::new(avail, row_h), Layout::left_to_right(Align::Center), lead);
        ui.allocate_ui_with_layout(Vec2::new(avail, 30.0), Layout::right_to_left(Align::Center), |ui| buttons(ui, st));
    } else {
        ui.allocate_ui_with_layout(Vec2::new(avail, row_h), Layout::right_to_left(Align::Center), |ui| {
            buttons(ui, st);
            ui.with_layout(Layout::left_to_right(Align::Center), lead);
        });
    }
    crate::layout_dump::mark(ui, "line", Rect::from_min_max(egui::pos2(ui.max_rect().left(), top), egui::pos2(ui.max_rect().right(), ui.min_rect().bottom())));
    if reset {
        // The saved builds stay read.
        let builds = std::mem::take(&mut st.builds);
        *st = PlanUi { builds, ..PlanUi::default() };
        out = None;
    }
    out
}

/// "Against": what every figure's change and each dot on the map is measured from. The ship as it is, the hull as a
/// shipyard sells it, a saved build or another of the commander's ships; and the way to the two side by side.
fn against_menu(ui: &mut Ui, gs: &GameState, st: &mut PlanUi, label: &str, with: &CompareWith, hull: &Hull) {
    let button = widgets::button(ui, label).on_hover_text(format!("Every figure's change, and each dot on the map, is against {}. Pick another: the hull as a shipyard sells it, a saved build or another of your ships.", lower_first(&with.label)));
    let mut picked = None;
    let mut side_by_side = false;
    egui::Popup::menu(&button).frame(widgets::popover_frame(ui.style())).gap(6.0).show(|ui| {
        ui.set_min_width(300.0);
        ui.set_max_width(360.0);
        ui.label(role::LABEL.text("Measure the plan against"));
        // Listed only while the menu is open.
        let options = compare_options(gs, st, hull);
        egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
            for c in &options {
                let on = with.pick.as_ref() == Some(&c.pick);
                let text = if on { format!("{}  {}", icon::CHECK, c.label) } else { format!("     {}", c.label) };
                let look = if on { role::BODY.semibold() } else { role::BODY };
                if ui.add(egui::Button::new(look.text(text)).frame(false).min_size(Vec2::new(0.0, 30.0))).on_hover_text(&c.detail).clicked() {
                    picked = Some((c.pick.clone(), c.label.clone()));
                }
            }
        });
        widgets::hairline(ui);
        if ui.add(egui::Button::new(role::BODY.text(format!("{}  Side by side, figure by figure", icon::COLUMNS))).frame(false).min_size(Vec2::new(0.0, 30.0))).clicked() {
            side_by_side = true;
        }
    });
    if let Some((pick, label)) = picked {
        st.compare = resolve(gs, st, &pick, Some(&label), false);
    }
    if side_by_side {
        (st.sheet, st.tile, st.panel) = (Some(Panel::Compare), None, Panel::Compare);
    }
}

/// The saved builds and the commander's ships (other than the one the plan is for, when `others_only`) that this
/// version has figures for, as choices.
fn build_choices(gs: &GameState, st: &PlanUi, others_only: bool) -> Vec<Choice> {
    let mut v = Vec::new();
    let known = |symbol: &str| fitting::hull(symbol).is_some();
    for b in st.builds.list.iter().filter(|b| !others_only || st.saved_as.as_deref() != Some(b.name.as_str())) {
        if known(b.loadout.get("Ship").and_then(serde_json::Value::as_str).unwrap_or_default()) {
            v.push(Choice { label: format!("{} (saved)", b.name), detail: format!("Saved build · {}", b.hull()), pick: Pick::Saved(b.name.clone()) });
        }
    }
    let mut mine: Vec<&Ship> = gs.fleet.ships.values().filter(|s| s.loadout_json.is_some() && known(&s.ship_type) && !(others_only && Some(s.id) == st.ship)).collect();
    mine.sort_by_key(|s| s.display_name().to_lowercase());
    for s in mine {
        let ident = s.ident.trim();
        v.push(Choice { label: format!("Your {}", s.display_name()), detail: if ident.is_empty() { "Your ship, as the game last reported it".into() } else { format!("Your ship {ident}, as the game last reported it") }, pick: Pick::Ship(s.id) });
    }
    v
}

/// What Compare can put the plan beside: the ship as it is, the hull as a shipyard sells it, the other saved builds,
/// and the commander's other ships with a recorded build.
fn compare_options(gs: &GameState, st: &PlanUi, hull: &Hull) -> Vec<Choice> {
    let mut v = Vec::new();
    if st.base.is_some() {
        v.push(Choice { label: format!("{} as it is", capitalise(&st.source)), detail: "Your ship, as the game last reported it".into(), pick: Pick::AsItIs });
    }
    v.push(Choice { label: format!("A new {}", hull.name), detail: "As a shipyard sells it".into(), pick: Pick::NewHull(hull.symbol.clone()) });
    v.extend(build_choices(gs, st, true));
    compare::unique(v)
}

/// What the weapons can be tried against: the saved builds and the commander's ships with a recorded build, then
/// every hull as a shipyard sells it.
fn target_options(gs: &GameState, st: &PlanUi) -> Vec<Choice> {
    let mut v = build_choices(gs, st, false);
    v.extend(fitting::hulls().iter().map(|h| Choice { label: h.name.clone(), detail: format!("Hardness {:.0}", h.hardness), pick: Pick::NewHull(h.symbol.clone()) }));
    compare::unique(v)
}

/// The build `pick` names, to compare with or (`target`) to try the weapons against; `label`: the name it was picked
/// by, if it was.
fn resolve(gs: &GameState, st: &PlanUi, pick: &Pick, label: Option<&str>, target: bool) -> Option<CompareWith> {
    let (plan, label, short) = match pick {
        Pick::AsItIs => (st.base.clone()?, format!("{} as it is", capitalise(&st.source)), "As it is".to_string()),
        Pick::NewHull(symbol) => return fitting::hull(symbol).map(|h| new_hull(h, target)),
        Pick::Saved(name) => {
            let b = st.builds.find(name)?;
            let label = if target { format!("{}, saved ({})", b.name, b.hull()) } else { format!("{} (saved)", b.name) };
            (b.to_plan()?, label, b.name.clone())
        }
        Pick::Ship(id) => {
            let s = gs.fleet.ships.get(id)?;
            let name = s.name.trim();
            (plan_of(s).ok()?, label.map_or_else(|| format!("Your {}", s.display_name()), str::to_string), if name.is_empty() { s.type_name.clone() } else { name.to_string() })
        }
    };
    Some(CompareWith { label, short, plan, pick: Some(pick.clone()) })
}

/// The choice `label` picks out of `choices`.
fn picked<'a>(choices: &'a [Choice], label: &str) -> Option<&'a Choice> {
    choices.iter().find(|c| c.label == label)
}

/// The Compare panel: what to put the plan beside, then both side by side. Returns another build picked.
#[allow(clippy::too_many_arguments)]
fn compare_panel(ui: &mut Ui, hull: &Hull, figures: &Figures, with: &CompareWith, others: &[Choice], setup: &Setup, text: &mut String) -> Option<(Pick, String)> {
    let mut picked_now = None;
    // What to compare with scopes the table under it: a card above it, the control under its label.
    widgets::filter_card(ui, |f| {
        f.field("Compare with", "Your ship as it is, the hull as a shipyard sells it, a saved build or another of your ships", |ui| {
            // What the field takes besides `width` (its ▾ and the gap before it), so the card keeps the column's edge.
            let width = (ui.available_width() - 48.0).clamp(200.0, 420.0);
            let done = ui
                .horizontal(|ui| {
                    widgets::combobox_grouped(ui, "plan-compare-with", text, &with.label, width, |typed| compare::rows(others, typed))
                })
                .inner;
            if let Some(c) = done.picked.and_then(|name| picked(others, &name)) {
                text.clear();
                picked_now = Some((c.pick.clone(), c.label.clone()));
            }
        });
    });
    widgets::page_gap(ui);
    widgets::results_note(ui, "fleet.plan-compare", "Put the plan beside your ship as it is, the hull as a shipyard sells it, a saved build or another of your ships.", "", "");
    widgets::page_gap(ui);
    let theirs_hull = fitting::hull(&with.plan.hull);
    match fitting::figures_with(&with.plan, setup) {
        Some(theirs) => {
            // Another hull's build says which.
            let label = match theirs_hull {
                Some(h) if !h.symbol.eq_ignore_ascii_case(&hull.symbol) && !with.label.contains(&h.name) => format!("{} ({})", with.label, h.name),
                _ => with.label.clone(),
            };
            widgets::panel(ui, "Side by side", &format!("This plan beside {}", lower_first(&label)), |_| {}, |ui| {
                compare::table(ui, figures, &label, &with.short, &theirs);
                footnote(ui, "Green where this plan does better, red where it does worse. Both at the same pips, cargo, fuel and discount.");
            });
        }
        None => {
            card(ui, "Side by side", |ui| {
                ui.label(role::BODY.with_color(pal::DIM).text("This version of Elite Nexus has no figures for that hull."));
            });
        }
    }
    picked_now
}

/// A name to save a new build under: the hull's, numbered past the ones taken ("Python", "Python 2").
fn default_name(gs: &GameState, st: &PlanUi, hull: &Hull) -> String {
    let stem = st.ship.and_then(|id| gs.fleet.ships.get(&id)).map(|s| s.name.trim().to_string()).filter(|n| !n.is_empty()).unwrap_or_else(|| hull.name.clone());
    (1..).map(|n| if n == 1 { stem.clone() } else { format!("{stem} {n}") }).find(|n| st.builds.find(n).is_none()).unwrap_or(stem)
}

/// The field to name the build in and its Save button.
fn save_row(ui: &mut Ui, st: &mut PlanUi, plan: &Plan) {
    st.builds.ensure_loaded();
    let Some(name) = st.save_name.as_mut() else { return };
    let (mut save, mut cancel) = (false, false);
    let focus = std::mem::take(&mut st.focus_save);
    ui.add_space(space::S8);
    widgets::labelled(ui, "Save as", |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(space::S8);
            let edit = ui.add(egui::TextEdit::singleline(name).hint_text("A name for this build").desired_width((ui.available_width() - 12.0).min(300.0)));
            // The buttons under the field: the card is too narrow for them beside it.
            ui.end_row();
            if focus {
                edit.request_focus();
            }
            save = edit.lost_focus() && ui.input(|k| k.key_pressed(egui::Key::Enter));
            let ok = !name.trim().is_empty();
            if ui.add_enabled_ui(ok, |ui| widgets::primary_button(ui, &format!("{} Save", icon::FLOPPY_DISK))).inner.clicked() {
                save = true;
            }
            cancel = widgets::button(ui, "Cancel").clicked();
        });
    });
    if cancel {
        st.save_name = None;
        return;
    }
    let Some(name) = st.save_name.clone() else { return };
    let taken = st.builds.find(&name).is_some();
    if taken {
        ui.add(Label::new(role::SECONDARY.with_color(pal::WARN).paragraph(format!("{} Saving replaces your saved build \u{201c}{}\u{201d}.", icon::INFO, name.trim()))).wrap());
    }
    let mut failed = None;
    if save && !name.trim().is_empty() {
        match st.builds.save(SavedBuild::from_plan(&name, plan, st.ship)) {
            Ok(()) => {
                let name = name.trim().to_string();
                // Compare and the weapons' target show it again as saved now, if they showed the build of that name.
                st.just_saved = Some(name.clone());
                widgets::toast(ui.ctx(), format!("Saved as \u{201c}{name}\u{201d}"));
                st.saved_as = Some(name);
                // Put everything back goes back to it as saved.
                st.start = Some(plan.clone());
                st.save_name = None;
            }
            Err(e) => failed = Some(e),
        }
    }
    if let Some(p) = failed.or_else(|| st.builds.problem.clone().filter(|_| st.save_name.is_some())) {
        ui.add(Label::new(role::SECONDARY.with_color(pal::BAD_TEXT).paragraph(format!("{} {p}", icon::WARNING_CIRCLE))).wrap());
    }
}

/// Share: open the build in EDSY or Coriolis, or copy it in the game's format or as SLEF, with the engineering on its
/// modules and the engineering planned here, written as the game writes engineering.
fn share_menu(ui: &mut Ui, label: &str, plan: &Plan) {
    let button = widgets::button(ui, label).on_hover_text("Share: open this build in EDSY or Coriolis, or copy it");
    egui::Popup::menu(&button).frame(widgets::popover_frame(ui.style())).gap(6.0).show(|ui| {
        ui.set_min_width(250.0);
        // Written only while the menu is open, with the engineering planned here, which EDSY and Coriolis show.
        let loadout = &plan.to_loadout_planned().to_string();
        let item = |ui: &mut Ui, glyph: &str, text: &str, tip: &str| ui.add(egui::Button::new(role::BODY.text(format!("{glyph}  {text}"))).frame(false).min_size(Vec2::new(0.0, 30.0))).on_hover_text(tip);
        if item(ui, icon::ARROW_SQUARE_OUT, "Open in EDSY", "Opens edsy.org in your browser with this build").clicked()
            && let Some(url) = crate::export::edsy_url(loadout)
        {
            ui.ctx().open_url(egui::OpenUrl::new_tab(url));
        }
        if item(ui, icon::ARROW_SQUARE_OUT, "Open in Coriolis", "Opens coriolis.io in your browser with this build").clicked()
            && let Some(url) = crate::export::coriolis_url(loadout)
        {
            ui.ctx().open_url(egui::OpenUrl::new_tab(url));
        }
        if item(ui, icon::COPY, "Copy build", "The game's own Loadout format, which EDSY, Coriolis and Where to buy read").clicked() {
            ui.ctx().copy_text(loadout.to_string());
            widgets::toast(ui.ctx(), "Copied the build");
        }
        if item(ui, icon::COPY, "Copy SLEF", "The format EDSY and Coriolis export builds in, with Elite Nexus as the app it came from").clicked()
            && let Some(text) = crate::export::slef(loadout)
        {
            ui.ctx().copy_text(text);
            widgets::toast(ui.ctx(), "Copied the build as SLEF");
        }
        ui.add_space(space::S4);
        ui.add(Label::new(role::SECONDARY.paragraph("With the engineering on its modules, and the engineering planned here at the rolls you set, as the game writes engineering.")).wrap());
    });
}

/// A name in a card's row or a module list: 14 pt Medium, as `widgets::NameCell` has it.
const NAME: Role = Role { weight: Weight::Medium, ..role::BODY };
/// "Optional 3 · size 6" for an optional slot, the game's name otherwise.
fn slot_label(s: &SlotDef) -> String {
    match s.kind {
        SlotKind::Optional | SlotKind::Military if s.name.to_ascii_lowercase().starts_with("slot") => format!("Optional · size {}", s.size),
        SlotKind::Military => format!("Military · size {}", s.size),
        SlotKind::Optional => format!("{} · size {}", outfitting::slot_display(&s.name), s.size),
        SlotKind::Core => format!("{} · size {}", outfitting::slot_display(&s.name), s.size),
        _ => outfitting::slot_display(&s.name),
    }
}

/// The module's main figure, then its mass and power: "optimal mass 1,800 t · 12.8 t a jump · 40 t · 0.75 MW", as fitted
/// (engineering included).
fn figure_line(live: &Live) -> String {
    let m = live.m;
    let g = |k: &str| live.get(k);
    let main = match m.grp.as_str() {
        "fsd" => format!("optimal mass {}\u{a0}t, {:.1}\u{a0}t of fuel a jump", widgets::grouped(g("optmass"), 0), g("maxfuel")),
        "pp" => format!("{:.1}\u{a0}MW", g("pgen")),
        "t" | "sg" | "bsg" | "psg" => format!("optimal mass {}\u{a0}t", widgets::grouped(g("optmass"), 0)),
        "pd" => format!("weapons {:.0}\u{a0}MJ, {:.1}\u{a0}MW", g("wepcap"), g("weprate")),
        "ft" => format!("{:.0}\u{a0}t of fuel", g("fuel")),
        "sb" => format!("+{:.1}\u{a0}% shields", g("shieldboost") * 100.0),
        "hr" | "ghrp" | "mahr" => format!("+{:.0} armour", g("hullreinforcement")),
        "gfsb" => format!("+{:.2}\u{a0}ly a jump", g("jumpboost")),
        "gsrp" => format!("+{:.0}\u{a0}MJ shields", g("shieldaddition")),
        _ if m.figures.contains_key("cargo") => format!("{:.0}\u{a0}t of cargo", g("cargo")),
        _ if m.figures.contains_key("fuel") => format!("{:.0}\u{a0}t of fuel", g("fuel")),
        _ if m.figures.contains_key("passengers") => format!("{:.0} passengers", g("passengers")),
        // A weapon: damage a second over time, as the Weapons panel counts it.
        _ if m.figures.contains_key("damage") => fitting::weapon(live).map(|w| format!("{:.1} damage a second", w.sustained_dps)).unwrap_or_default(),
        _ => String::new(),
    };
    // Mass and power only where there are any (a power plant draws none, a fuel tank weighs nothing).
    let (mass, power) = (g("mass"), g("power"));
    let parts = [main, if mass > 0.0 { format!("{mass:.1}\u{a0}t") } else { String::new() }, if power > 0.0 { format!("{power:.2}\u{a0}MW") } else { String::new() }];
    parts.into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" · ")
}

/// How a figure shows: its name, what to multiply it by (resistances and boosts in percent), decimals and unit. None
/// for figures not worth typing (a curve's ends move with its middle).
fn figure_spec(key: &str) -> Option<(&'static str, f64, usize, &'static str)> {
    Some(match key {
        "optmass" => ("Optimal mass", 1.0, 1, " t"),
        "maxfuel" => ("Fuel a jump", 1.0, 2, " t"),
        "mass" => ("Mass", 1.0, 2, " t"),
        "integrity" => ("Integrity", 1.0, 1, ""),
        "power" => ("Power draw", 1.0, 2, " MW"),
        "boot" => ("Boot time", 1.0, 1, " s"),
        "optmul" => ("Optimal multiplier", 100.0, 1, " %"),
        "pgen" => ("Power", 1.0, 2, " MW"),
        "eff" => ("Heat efficiency", 1.0, 3, ""),
        "engcap" => ("Engines capacity", 1.0, 1, " MJ"),
        "engrate" => ("Engines recharge", 1.0, 2, " MW"),
        "wepcap" => ("Weapons capacity", 1.0, 1, " MJ"),
        "weprate" => ("Weapons recharge", 1.0, 2, " MW"),
        "syscap" => ("Systems capacity", 1.0, 1, " MJ"),
        "sysrate" => ("Systems recharge", 1.0, 2, " MW"),
        "kinres" => ("Kinetic resistance", 100.0, 1, " %"),
        "thermres" => ("Thermal resistance", 100.0, 1, " %"),
        "explres" => ("Explosive resistance", 100.0, 1, " %"),
        "causres" => ("Caustic resistance", 100.0, 1, " %"),
        "shieldboost" => ("Shield boost", 100.0, 1, " %"),
        "shieldaddition" => ("Shields added", 1.0, 1, " MJ"),
        "hullboost" => ("Hull boost", 100.0, 1, " %"),
        "hullreinforcement" => ("Hull reinforcement", 1.0, 0, ""),
        "regen" => ("Regeneration", 1.0, 2, " MJ/s"),
        "brokenregen" => ("Broken regeneration", 1.0, 2, " MJ/s"),
        "distdraw" => ("Distributor draw", 1.0, 3, " MJ"),
        "damage" => ("Damage", 1.0, 2, ""),
        "rof" => ("Rate of fire", 1.0, 3, "/s"),
        "thermload" => ("Thermal load", 1.0, 2, ""),
        "clip" => ("Clip", 1.0, 0, ""),
        "ammo" => ("Reserve", 1.0, 0, ""),
        "reload" => ("Reload", 1.0, 2, " s"),
        "range" => ("Range", 1.0, 0, " m"),
        "falloff" => ("Falloff from", 1.0, 0, " m"),
        "piercing" => ("Armour piercing", 1.0, 0, ""),
        "shotspeed" => ("Shot speed", 1.0, 0, " m/s"),
        "jitter" => ("Jitter", 1.0, 2, "°"),
        "burst" => ("Burst", 1.0, 0, ""),
        "burstrof" => ("Burst rate of fire", 1.0, 2, "/s"),
        "fuel" => ("Fuel", 1.0, 1, " t"),
        "cargo" => ("Cargo", 1.0, 0, " t"),
        "shieldreinforcement" => ("Shield cell charge", 1.0, 1, " MJ"),
        "duration" => ("Duration", 1.0, 1, " s"),
        "spinup" => ("Spin-up", 1.0, 1, " s"),
        _ => return None,
    })
}

/// The figures a goal changes, as rolled, each with a field to type the module's real value (as the game shows it once
/// rolled): it replaces what the roll works out. Returns the goal with a value typed or taken back.
fn exact_figures(ui: &mut Ui, st: &mut PlanUi, slot: &str, item: &str, g: &Goal) -> Option<Goal> {
    // A range in metres is a weapon's; sensors and limpet controllers keep theirs in other units, not offered here.
    let weapon = fitting::module(item).is_some_and(|m| m.figures.contains_key("damage"));
    let figures: Vec<_> = fitting::goal_figures(item, g).into_iter().filter(|(k, ..)| weapon || k != "range").filter_map(|(k, v, base)| figure_spec(&k).map(|s| (k, v, base, s))).collect();
    if figures.is_empty() {
        return None;
    }
    ui.add_space(space::S4);
    ui.label(role::SECONDARY.text("Its figures")).on_hover_text("As rolled. Type a module's real values, as the game shows them, to plan from it: a value typed replaces what the roll works out, until the blueprint, grade, roll or effect changes.");
    // Any value can be typed, so each field is as wide as the widest it takes.
    const RANGE: std::ops::RangeInclusive<f64> = -1e9..=1e9;
    // `widgets::icon_button`'s square, beside a value typed.
    const TAKE_BACK: f32 = 30.0;
    const GAP: f32 = 12.0;
    let typed = |k: &str| g.exact.iter().any(|(x, _)| x == k);
    let name_role = |typed: bool| if typed { role::SECONDARY.with_color(pal::TEXT).semibold() } else { role::SECONDARY };
    let from_text = |base: f64, scale: f64, decimals: usize, unit: &str| format!("from {:.*}{unit}", decimals, base * scale);
    // A form's fields in columns (a name, its field, what the roll gives), not a table of data, as wide as they take:
    // in a column too narrow for the three side by side what the roll gives goes under its field, and narrower still
    // the name goes over it too, so nothing runs past the column.
    let text_w = |ui: &Ui, text: String, r: Role| ui.painter().layout_no_wrap(text, r.font(), pal::TEXT).size().x;
    let (mut name_w, mut field_w, mut from_w) = (0f32, 0f32, 0f32);
    for (k, _, base, (name, scale, decimals, unit)) in &figures {
        name_w = name_w.max(text_w(ui, name.to_string(), name_role(typed(k))));
        field_w = field_w.max(widgets::number_field_width(ui, &RANGE, *decimals, unit));
        let back = if typed(k) { ui.spacing().item_spacing.x + TAKE_BACK } else { 0.0 };
        from_w = from_w.max(text_w(ui, from_text(*base, *scale, *decimals, unit), role::SECONDARY.tabular()) + back);
    }
    let avail = ui.available_width();
    let (beside, field_beside) = (name_w + GAP + field_w + GAP + from_w <= avail, name_w + GAP + field_w <= avail);
    let mut out = None;
    let name_cell = |ui: &mut Ui, k: &str, name: &str| {
        // A value typed reads first: its name in `TEXT`, with the button that takes it back beside it.
        ui.label(name_role(typed(k)).text(name));
    };
    // A drag, or typing, in one field is one step back.
    let field_cell = |ui: &mut Ui, st: &mut PlanUi, out: &mut Option<Goal>, k: &String, v: f64, scale: f64, decimals: usize, unit: &str| {
        let mut shown = v * scale;
        let r = widgets::number_field(ui, &mut shown, RANGE, widgets::Steps::By(10f64.powi(-(decimals as i32))), decimals, unit);
        st.field_step(&r, format!("{slot}|exact|{k}"));
        if r.changed() && shown.is_finite() {
            let mut exact: Vec<(String, f64)> = g.exact.iter().filter(|(x, _)| x != k).cloned().collect();
            exact.push((k.clone(), shown / scale));
            *out = Some(Goal { exact, ..g.clone() });
        }
    };
    let from_cell = |ui: &mut Ui, out: &mut Option<Goal>, k: &String, base: f64, scale: f64, decimals: usize, unit: &str| {
        ui.horizontal(|ui| {
            ui.label(role::SECONDARY.tabular().text(from_text(base, scale, decimals, unit)));
            if typed(k) && widgets::icon_button(ui, icon::ARROW_COUNTER_CLOCKWISE, "Back to the roll's value").clicked() {
                *out = Some(Goal { exact: g.exact.iter().filter(|(x, _)| x != k).cloned().collect(), ..g.clone() });
            }
        });
    };
    if field_beside {
        egui::Grid::new(("plan-goal-figures", item)).num_columns(if beside { 3 } else { 2 }).spacing([GAP, 4.0]).show(ui, |ui| {
            for (k, v, base, (name, scale, decimals, unit)) in &figures {
                name_cell(ui, k, name);
                field_cell(ui, st, &mut out, k, *v, *scale, *decimals, unit);
                if !beside {
                    // What the roll gives on a line of its own under the field, a little apart from the next figure.
                    ui.end_row();
                    ui.label("");
                    ui.vertical(|ui| {
                        from_cell(ui, &mut out, k, *base, *scale, *decimals, unit);
                        ui.add_space(space::S4);
                    });
                } else {
                    from_cell(ui, &mut out, k, *base, *scale, *decimals, unit);
                }
                ui.end_row();
            }
        });
    } else {
        for (k, v, base, (name, scale, decimals, unit)) in &figures {
            ui.add_space(space::S4);
            name_cell(ui, k, name);
            field_cell(ui, st, &mut out, k, *v, *scale, *decimals, unit);
            from_cell(ui, &mut out, k, *base, *scale, *decimals, unit);
        }
    }
    out
}

/// The engineers who offer `grade` of a blueprint: the ones you can craft it with first, ticked (unlocked, at that grade
/// with you), then those unlocked at a lower grade, then the rest; where each is and how far you are on hover.
fn engineers_line(ui: &mut Ui, gs: &GameState, bp: &nexus_data::engineering::Blueprint, grade: u8) {
    // By the journal's id, as the Engineering page has them: a name spelled another way still finds its engineer.
    let status = |name: &str| nexus_data::engineering::engineer_by_name(name).and_then(|e| gs.cmdr.engineers.get(&e.id));
    let unlocked = |name: &str| status(name).filter(|s| s.progress.eq_ignore_ascii_case("Unlocked"));
    // 0: can craft the grade now; 1: unlocked, at a lower grade; 2: not unlocked.
    let standing = |name: &str| match unlocked(name) {
        Some(s) if s.rank.is_none_or(|r| r >= u32::from(grade)) => 0,
        Some(_) => 1,
        None => 2,
    };
    let mut who: Vec<_> = bp.engineers_for_grade(grade).collect();
    who.sort_by_key(|e| standing(&e.engineer));
    ui.add_space(space::S4);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(6.0, 4.0);
        ui.label(role::SECONDARY.text(format!("G{grade} from")));
        if who.is_empty() {
            ui.label(RichText::new("no engineer this version knows of").color(pal::WARN));
            return;
        }
        for (i, e) in who.iter().enumerate() {
            let place = nexus_data::engineering::engineer_by_name(&e.engineer).map(|x| format!(", in {}", x.system)).unwrap_or_default();
            let how = match (status(&e.engineer), standing(&e.engineer)) {
                (Some(s), 0) => format!(": unlocked{}", s.rank.map(|r| format!(", grade {r} with you")).unwrap_or_default()),
                (Some(s), 1) => format!(": unlocked, grade {} with you so far", s.rank.unwrap_or(0)),
                (Some(s), _) => format!(": {}", s.progress.to_lowercase()),
                (None, _) => ": not met yet".to_string(),
            };
            let (mark, col, below) = match standing(&e.engineer) {
                0 => (format!("{} ", icon::CHECK), pal::GOOD, String::new()),
                1 => (String::new(), pal::WARN, format!(" (G{} for you)", status(&e.engineer).and_then(|s| s.rank).unwrap_or(0))),
                _ => (String::new(), pal::TEXT, String::new()),
            };
            let text = format!("{mark}{}{below}{}", e.engineer, if i + 1 < who.len() { "," } else { "" });
            // An engineer goes to the next line whole rather than split there.
            ui.add(Label::new(RichText::new(text).color(col)).extend()).on_hover_text(format!("{}{place}{how}", e.engineer));
        }
    });
}

/// What kind of module it is, for the list's headings: FDevIDs' name without size or mount ("Pulse Laser").
fn kind_name(m: &ModuleData) -> String {
    outfitting::module(&m.symbol).map(|x| x.name.clone()).or_else(|| m.name.clone()).unwrap_or_else(|| m.grp.clone())
}

/// How the planned roll counts read in a note ("1 to 5 rolls by grade", "3 rolls a grade", or "2/2/3/4/5 rolls by grade").
pub(super) fn rolls_words(rolls: &[u32; 5]) -> String {
    if *rolls == nexus_data::engineering::GRADE_ROLLS {
        "1 to 5 rolls by grade".to_string()
    } else if rolls.iter().all(|&n| n == rolls[0]) {
        if rolls[0] == 1 { "1 roll a grade".to_string() } else { format!("{} rolls a grade", rolls[0]) }
    } else {
        format!("{} rolls by grade", rolls.map(|n| n.to_string()).join("/"))
    }
}

/// The materials the plan's engineering goals take, against what the commander holds.
fn materials_card(ui: &mut Ui, gs: &GameState, plan: &Plan, rolls: [u32; 5]) {
    let mut need = fitting::goal_materials_with(plan, &rolls);
    if need.is_empty() {
        return;
    }
    let have = |symbol: &str| gs.inventory.materials.count(symbol).max(0) as u32;
    // What they're short of first, then by name.
    need.sort_by_key(|(s, n)| (have(s) >= *n, nexus_data::engineering::Ingredient { symbol: s.clone(), count: 0 }.name()));
    widgets::page_gap(ui);
    let short = need.iter().filter(|(s, n)| have(s) < *n).count();
    let summary = if short == 0 { format!("You have all {} materials", need.len()) } else { format!("Short of {short} of {} materials", need.len()) };
    widgets::panel(ui, "Materials for the engineering", "", |_| {}, |ui| {
        // The state in its colour with the words that say it: all there, or how many short.
        ui.label(role::BODY.semibold().with_color(if short == 0 { pal::GOOD } else { pal::WARN }).text(summary));
        widgets::table(ui, "plan-materials", |t| {
            t.vscroll(false)
                .column(widgets::flex_column(140.0))
                .column(egui_extras::Column::exact(96.0))
                .column(egui_extras::Column::exact(96.0))
                .header(panels::HEAD_H, |mut h| {
                    h.col(|ui| widgets::th(ui, "Material"));
                    h.col(|ui| widgets::right(ui, |ui| widgets::th(ui, "You have")));
                    h.col(|ui| widgets::right(ui, |ui| widgets::th(ui, "Short")));
                })
                .body(|body| {
                    body.rows(panels::LINE_ROW_H, need.len(), |mut row| {
                        let Some((symbol, n)) = need.get(row.index()) else { return };
                        let h = have(symbol);
                        row.col(|ui| {
                            ui.add(Label::new(nexus_data::engineering::Ingredient { symbol: symbol.clone(), count: *n }.name()).truncate());
                        });
                        row.col(|ui| {
                            widgets::td_num(ui, RichText::new(format!("{h} / {n}")).color(if h >= *n { pal::GOOD } else { pal::TEXT }));
                        });
                        row.col(|ui| {
                            if h < *n {
                                widgets::td_num(ui, RichText::new(format!("{} short", n - h)).color(pal::WARN));
                            }
                        });
                    });
                });
        });
        footnote(
            ui,
            &format!("Each planned blueprint from the grade above the one the module has of it, {} as the Engineering page plans, and each new experimental effect. The figures include planned engineering at the roll set, and Share takes it to EDSY and Coriolis. Materials as your journal last listed them.", rolls_words(&rolls)),
        );
    });
}

/// What to buy for the plan: against the commander's ship (`owned`), what's new on it; else the hull at a shipyard's
/// price, with its standard modules, and what's new against those. Each at its list price less `discount` (0 to 1).
#[allow(clippy::too_many_arguments)]
fn whats_new(ui: &mut Ui, hull: &Hull, reference: Option<&Plan>, owned: bool, source: &str, plan: &Plan, discount: f64) -> Option<PlanOut> {
    let mut out = None;
    let title = if owned { "What's new" } else { "What to buy" };
    // Nothing to buy, nothing to search for.
    let anything = new_count(reference, plan) > 0 || !owned;
    card_with(
        ui,
        title,
        |ui| {
            if anything && widgets::button(ui, &format!("{} Find stations", icon::MAGNIFYING_GLASS)).on_hover_text("Search Where to buy for stations that sell it").clicked() {
                out = Some(PlanOut::Buy { loadout: plan.to_loadout().to_string(), source: format!("planned ({source})") });
            }
        },
        |ui| {
            whats_new_rows(ui, hull, reference, owned, plan, discount);
        },
    );
    out
}

/// The rows of what to buy (see [`whats_new`]), with their sum. True when there's anything to buy.
fn whats_new_rows(ui: &mut Ui, hull: &Hull, reference: Option<&Plan>, owned: bool, plan: &Plan, discount: f64) -> bool {
    let keep = 1.0 - discount.clamp(0.0, 1.0);
    // What the reference has and the plan doesn't comes out; what the plan has and the reference doesn't is new.
    let mut left: Vec<&str> = reference.map(|b| b.fitted.iter().map(|f| f.item.as_str()).collect()).unwrap_or_default();
    let mut new: Vec<&Fitted> = Vec::new();
    for f in &plan.fitted {
        match left.iter().position(|i| *i == f.item) {
            Some(i) => {
                left.remove(i);
            }
            None => new.push(f),
        }
    }
    // Bulkheads count too: the plan's, when they aren't the reference's.
    let bulkheads_of = |p: &Plan| hull.bulkheads.iter().find(|b| b.symbol == p.bulkheads).or_else(|| hull.bulkheads.first());
    let (now_bh, was_bh) = (bulkheads_of(plan), reference.and_then(bulkheads_of));
    let new_bh = now_bh.filter(|b| was_bh.is_some_and(|w| w.symbol != b.symbol));
    // A new hull is bought whole, at a shipyard's price with its standard modules.
    let hull_price = (!owned).then(|| hulls::shipyard_price(hull) * keep);
    let anything = !new.is_empty() || new_bh.is_some() || hull_price.is_some();
    ui.scope(|ui| {
        if !anything && left.is_empty() {
            ui.add(Label::new(role::BODY.with_color(pal::DIM).paragraph("No other modules yet: tap a part of the ship and pick one.")).wrap());
            return;
        }
        // Rows as tall as their text, hairlines between them (docs/DESIGN.md › Key and value rows): what you'd buy
        // with its price at the right, then what comes out, dimmed.
        let mut rows = 0;
        let mut line = |ui: &mut Ui, glyph: &str, name: String, price: Option<f64>| {
            if rows > 0 {
                widgets::hairline(ui);
            }
            rows += 1;
            ui.scope(|ui| {
                ui.spacing_mut().interact_size.y = 0.0;
                ui.add_space(space::S8);
                ui.horizontal(|ui| {
                    let ink = if price.is_some() { pal::TEXT } else { pal::DIM };
                    ui.label(role::BODY.with_color(ink).text(glyph));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if let Some(p) = price {
                            ui.label(role::BODY.tabular().text(short_credits(p as i64)));
                        }
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            ui.add(Label::new(role::BODY.with_color(ink).text(name)).truncate());
                        });
                    });
                });
                ui.add_space(space::S8);
            });
        };
        ui.spacing_mut().item_spacing.y = 0.0;
        let mut total = 0.0;
        if let Some(price) = hull_price {
            total += price;
            line(ui, icon::PLUS, format!("{} with its standard modules", hull.name), Some(price));
        }
        if let Some(b) = new_bh {
            total += b.cost * keep;
            line(ui, icon::PLUS, format!("{} bulkheads", b.name), Some(b.cost * keep));
        }
        for f in &new {
            let price = fitting::module(&f.item).map_or(0.0, |m| m.cost) * keep;
            total += price;
            line(ui, icon::PLUS, outfitting::display_name(&f.item), Some(price));
        }
        if let (Some(_), Some(w)) = (new_bh, was_bh) {
            line(ui, icon::MINUS, format!("{} bulkheads come out", w.name), None);
        }
        for item in &left {
            line(ui, icon::MINUS, format!("{} comes out", outfitting::display_name(item)), None);
        }
        ui.spacing_mut().item_spacing.y = space::S8;
        if anything {
            widgets::divider(ui);
            let at = if discount > 0.0 { format!("{:.0}\u{a0}% off list prices", discount * 100.0) } else { "list prices".into() };
            widgets::kv_line(ui, &format!("In all, at {at}"), role::BODY.semibold().tabular().text(short_credits(total as i64)));
            widgets::block_gap(ui);
        }
        footnote(
            ui,
            if owned {
                "Find stations takes the build to Where to buy, which leaves out what's fitted on your ship of this type or in your storage."
            } else {
                "Find stations takes the build to Where to buy, which leaves out what a new hull comes with and what you have already: in your storage, or on a ship of yours of this type."
            },
        );
    });
    anything
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A yellow or red power meter says why in its label, which a compact strip keeps.
    #[test]
    fn a_coloured_power_meter_has_a_word() {
        let hull = fitting::hull("anaconda").expect("the Anaconda's data");
        let at = |deployed: f64, tight: bool| {
            let f = Figures { power_generated: 20.0, power_deployed: deployed, ..Default::default() };
            let tiles = instruments(hull, &f, None, None, "", None, tight, None);
            (tiles[4].label.clone(), tiles[4].more.clone())
        };
        assert_eq!(at(10.0, false).0, "Power, deployed");
        assert_eq!(at(10.0, true).0, "Power");
        assert_eq!(at(19.0, true).0, "Power · near limit");
        assert!(at(19.0, false).1.contains("near the plant's limit"));
        assert_eq!(at(21.0, false), ("Power · over".to_string(), "more than the plant makes".to_string()));
    }

    /// Undo and Redo step through the changes one at a time, a change that changes nothing isn't a step, a new change
    /// drops what Redo held, and "As it was" brings the core modules back.
    #[test]
    fn undo_and_redo_step_through_the_changes() {
        let hull = fitting::hulls().iter().find(|h| h.name == "Python").expect("the Python");
        let stock = Plan::stock(hull);
        let mut st = PlanUi { plan: Some(stock.clone()), start: Some(stock.clone()), ..PlanUi::default() };
        let light = card::with_core(Some(&stock), hull, &stock, Some('D'));
        assert_ne!(light, stock);
        st.commit(light.clone());
        st.commit(light.clone());
        assert_eq!(st.past.len(), 1);
        let best = card::with_core(Some(&stock), hull, &light, Some('A'));
        assert_ne!(best, light);
        st.commit(best.clone());
        st.undo();
        assert_eq!(st.plan.as_ref(), Some(&light));
        st.undo();
        assert_eq!(st.plan.as_ref(), Some(&stock));
        st.undo();
        assert_eq!(st.plan.as_ref(), Some(&stock));
        st.redo();
        assert_eq!(st.plan.as_ref(), Some(&light));
        st.commit(best.clone());
        assert!(st.future.is_empty());
        assert_eq!(card::with_core(Some(&stock), hull, &best, None), stock);
    }

    fn python() -> (&'static Hull, Plan) {
        let hull = fitting::hulls().iter().find(|h| h.name == "Python").expect("the Python");
        (hull, Plan::stock(hull))
    }

    /// The Python with its frame shift drive planned to G5 Increased Range at a roll of `roll`.
    fn rolled(plan: &Plan, roll: f64) -> Plan {
        let mut p = plan.clone();
        let f = p.fitted.iter_mut().find(|f| f.slot == "FrameShiftDrive").expect("a frame shift drive");
        f.goal = Some(Goal { roll, ..Goal::new("FSD_LongRange", 5) });
        p
    }

    /// A plan of a new hull stays through a commander switch, but not what it was measured against from the one
    /// before's ships.
    #[test]
    fn forget_ship_drops_the_other_commanders_ship_picks() {
        let (hull, stock) = python();
        let theirs = |pick: Pick| Some(CompareWith { label: "Your Wayfarer (Python)".into(), short: "Wayfarer".into(), plan: stock.clone(), pick: Some(pick) });
        let mut st = PlanUi { plan: Some(stock.clone()), compare: theirs(Pick::Ship(1)), target_with: theirs(Pick::AsItIs), ..PlanUi::default() };
        st.forget_ship();
        assert!(st.plan.is_some(), "the new hull's plan stays");
        assert!(st.compare.is_none() && st.target_with.is_none());
        let mut st = PlanUi { plan: Some(stock.clone()), compare: Some(new_hull(hull, false)), ..PlanUi::default() };
        st.forget_ship();
        assert!(st.compare.is_some(), "a hull as sold is no commander's");
    }

    /// A cost change reads in credits, however big the ship: 40,000 Cr on millions isn't "no change".
    #[test]
    fn small_cost_changes_show() {
        assert_eq!(credits_change(52_040_000.0, 52_000_000.0).map(|c| c.1), Some(false));
        assert!(credits_change(52_040_000.0, 52_000_000.0).is_some_and(|c| c.0.starts_with('+') && c.0.contains("Cr")));
        assert_eq!(credits_change(52_000_000.0, 52_040_000.0).map(|c| c.1), Some(true));
        assert_eq!(credits_change(1_000.0, 1_000.2), None);
    }

    /// The strip's Speed says why there's none when the thrusters are missing, rather than "Too heavy".
    #[test]
    fn no_thrusters_is_not_too_heavy() {
        let (_, stock) = python();
        assert_eq!(no_thrusters(&stock), None);
        let mut bare = stock.clone();
        bare.fitted.retain(|f| f.slot != "MainEngines");
        assert_eq!(no_thrusters(&bare), Some("no thrusters fitted"));
    }

    /// Undo keeps the last `HISTORY` steps; older ones go.
    #[test]
    fn history_keeps_its_cap() {
        let (_, stock) = python();
        let mut st = PlanUi { plan: Some(stock.clone()), ..PlanUi::default() };
        for i in 0..HISTORY + 10 {
            st.commit(rolled(&stock, i as f64 / 1000.0));
        }
        assert_eq!(st.past.len(), HISTORY);
        assert_eq!(st.past.first(), Some(&rolled(&stock, 9.0 / 1000.0)));
    }

    /// A number field dragged from 0 to 100 % is one step; the next drag, or a click on − or +, is another.
    #[test]
    fn one_drag_is_one_step() {
        let (_, stock) = python();
        let mut st = PlanUi { plan: Some(stock.clone()), ..PlanUi::default() };
        for pct in 0..=100 {
            st.live = Some("FrameShiftDrive|roll".into());
            st.commit(rolled(&stock, f64::from(pct) / 100.0));
        }
        assert_eq!(st.past, vec![stock.clone()]);
        assert_eq!(st.plan, Some(rolled(&stock, 1.0)));
        // A click on − isn't live: a step of its own.
        st.commit(rolled(&stock, 0.75));
        assert_eq!(st.past.len(), 2);
        // A new drag starts afresh (the field clears what was being merged as it starts).
        st.merge = None;
        st.live = Some("FrameShiftDrive|roll".into());
        st.commit(rolled(&stock, 0.5));
        st.live = Some("FrameShiftDrive|roll".into());
        st.commit(rolled(&stock, 0.4));
        assert_eq!(st.past.len(), 3);
        st.undo();
        assert_eq!(st.plan, Some(rolled(&stock, 0.75)));
    }

    /// Starting another plan forgets the last one's steps.
    #[test]
    fn begin_clears_the_history() {
        let (_, stock) = python();
        let mut st = PlanUi { plan: Some(stock.clone()), ..PlanUi::default() };
        st.commit(rolled(&stock, 1.0));
        st.commit(rolled(&stock, 0.5));
        st.undo();
        st.begin(stock.clone(), None, None, None);
        assert!(st.past.is_empty() && st.future.is_empty());
        assert_eq!(st.plan, Some(stock));
    }

    /// What a choice shows while it's pointed at is what the click makes it.
    #[test]
    fn a_preview_is_what_the_click_makes() {
        let (hull, stock) = python();
        let mut st = PlanUi { plan: Some(stock.clone()), start: Some(stock.clone()), ..PlanUi::default() };
        let pointed = card::with_core(st.start.as_ref(), hull, &stock, Some('A'));
        let mut cache = None;
        let preview = cached_sums(&mut cache, &pointed, &st.setup).expect("figures");
        st.commit(card::with_core(st.start.as_ref(), hull, &stock, Some('A')));
        let shown = st.snapshot().expect("a plan");
        assert_eq!(*st.sums(&shown), *preview);
        assert!(preview.max_range > fitting::figures(&stock).expect("figures").max_range);
    }

    /// Another rating of the same drive keeps the engineering planned for it; a module the blueprint isn't offered
    /// for comes plain; an experimental effect the new module doesn't take goes; typed values go.
    #[test]
    fn a_module_swapped_in_keeps_only_engineering_it_takes() {
        let (hull, stock) = python();
        let fsd = hull.slot("FrameShiftDrive").expect("its slot");
        let now = stock.module_in("FrameShiftDrive").and_then(|f| fitting::module(&f.item)).expect("a drive");
        let best = hull.fits(fsd).into_iter().find(|m| m.class == fsd.size && m.rating == 'A' && kind_name(m) == kind_name(now)).expect("an A-rated one");
        let mut plan = rolled(&stock, 1.0);
        if let Some(g) = plan.fitted.iter_mut().find(|f| f.slot == "FrameShiftDrive").and_then(|f| f.goal.as_mut()) {
            g.experimental = Some("special_fsd_heavy".into());
            g.exact = vec![("optmass".into(), 1.0)];
        }
        let swapped = card::with_module(None, &plan, "FrameShiftDrive", Some(&best.symbol));
        let goal = swapped.module_in("FrameShiftDrive").and_then(|f| f.goal.clone()).expect("the goal carried over");
        assert!(goal.blueprint.eq_ignore_ascii_case("FSD_LongRange"));
        assert_eq!(goal.experimental.as_deref(), Some("special_fsd_heavy"));
        assert!(goal.exact.is_empty());

        // A shield generator's blueprint, and an effect a drive doesn't take, don't go onto what doesn't take them.
        let sg_slot = stock.fitted.iter().find(|f| fitting::module(&f.item).is_some_and(|m| m.grp == "sg")).map(|f| f.slot.clone()).expect("a shield generator");
        let sg = stock.module_in(&sg_slot).map(|f| f.item.clone()).expect("its module");
        let bp = nexus_data::engineering::blueprints_for_module(&sg).into_iter().find(|b| b.merc_module.is_none()).expect("a blueprint");
        let effect = nexus_data::engineering::experimentals_for(&sg).first().map(|e| e.symbol.clone()).expect("an effect");
        let mut shields = stock.clone();
        if let Some(f) = shields.fitted.iter_mut().find(|f| f.slot == sg_slot) {
            f.goal = Some(Goal { experimental: Some(effect.clone()), ..Goal::new(&bp.symbol, bp.max_grade()) });
        }
        let slot = hull.slot(&sg_slot).expect("its slot");
        let rack = hull.fits(slot).into_iter().find(|m| m.grp == "cr").expect("a cargo rack fits");
        let racked = card::with_module(None, &shields, &sg_slot, Some(&rack.symbol));
        assert_eq!(racked.module_in(&sg_slot).and_then(|f| f.goal.clone()), None);
        let mut odd = plan.clone();
        if let Some(g) = odd.fitted.iter_mut().find(|f| f.slot == "FrameShiftDrive").and_then(|f| f.goal.as_mut()) {
            g.experimental = Some(effect);
        }
        let swapped = card::with_module(None, &odd, "FrameShiftDrive", Some(&best.symbol));
        assert_eq!(swapped.module_in("FrameShiftDrive").and_then(|f| f.goal.as_ref()).and_then(|g| g.experimental.clone()), None);
    }

    /// "Put it back" goes back to what the plan started from, not to what Against names.
    #[test]
    fn put_back_goes_to_the_start() {
        let (hull, stock) = python();
        let light = card::with_core(Some(&stock), hull, &stock, Some('D'));
        let best = card::with_core(Some(&stock), hull, &stock, Some('A'));
        let plant = hull.slots.iter().find(|s| s.kind == SlotKind::Core && map::changed(&light, &stock, &s.name)).expect("a core module changed");
        // Against the A-rated build; put back gives the stock module, not the A-rated one.
        assert!(map::changed(&best, &stock, &plant.name));
        let back = card::put_back(&stock, &light, &plant.name);
        assert_eq!(back.module_in(&plant.name), stock.module_in(&plant.name));
        assert_ne!(back.module_in(&plant.name), best.module_in(&plant.name));
    }

    /// A ship takes one shield generator: no other slot offers one (shield cell banks and Guardian shield
    /// reinforcements still), neither a pick nor Put it back adds a second, and a build saved with two opens with both,
    /// the shields from the first.
    #[test]
    fn one_shield_generator_a_ship() {
        let (hull, stock) = python();
        let is_sg = |m: &ModuleData| matches!(m.grp.as_str(), "sg" | "bsg" | "psg");
        let sg_slot = stock.fitted.iter().find(|f| fitting::module(&f.item).is_some_and(is_sg)).map(|f| f.slot.clone()).expect("a shield generator");
        let other = hull.slots.iter().find(|s| s.kind == SlotKind::Optional && !s.name.eq_ignore_ascii_case(&sg_slot) && hull.fits(s).iter().any(|m| is_sg(m))).expect("another slot a shield generator fits");
        let offered = card::fits(hull, &stock, other);
        assert!(!offered.iter().any(|m| is_sg(m)), "a second shield generator offered");
        for grp in ["scb", "gsrp"] {
            assert!(hull.fits(other).iter().any(|m| m.grp == grp) && offered.iter().any(|m| m.grp == grp), "{grp}");
        }
        let own = hull.slot(&sg_slot).expect("its slot");
        assert!(card::fits(hull, &stock, own).iter().any(|m| is_sg(m) && m.grp == "bsg"), "its own slot takes another sort");

        let second = hull.fits(other).into_iter().find(|m| m.grp == "bsg").expect("a bi-weave fits there");
        assert_eq!(card::with_module(None, &stock, &other.name, Some(&second.symbol)), stock);
        // Moved to the other slot: putting the old one back is refused, not a second one.
        let mut moved = stock.clone();
        moved.set(&sg_slot, None);
        moved.set(&other.name, Some(&second.symbol));
        assert!(card::put_back_refused(&stock, &moved, &sg_slot).is_some());
        assert!(card::put_back_refused(&stock, &moved, &other.name).is_none());

        // As a build saved or pasted with two holds them.
        let mut two = stock.clone();
        two.set(&other.name, Some(&second.symbol));
        let saved = SavedBuild::from_plan("two", &two, None).to_plan().expect("it opens");
        let count = |p: &Plan| p.fitted.iter().filter(|f| fitting::module(&f.item).is_some_and(is_sg)).count();
        assert_eq!((count(&two), count(&saved)), (2, 2));
        let pairs = card::doubled(&saved);
        assert_eq!(pairs.len(), 1);
        let (first, extra) = (pairs[0].0.slot.clone(), pairs[0].1.slot.clone());
        let mut only_first = saved.clone();
        only_first.set(&extra, None);
        let (both, one) = (fitting::figures(&saved).expect("figures"), fitting::figures(&only_first).expect("figures"));
        assert_eq!(both.shield.map(|s| s.generator), one.shield.map(|s| s.generator), "the shields are {first}'s");
        assert!(both.unladen_mass > one.unladen_mass);
        // Each of the two keeps its whole card: its own kind listed, a change within it taken, Put it back too.
        for slot in [own, other] {
            assert!(card::fits(hull, &saved, slot).iter().any(|m| is_sg(m)), "{}", slot.name);
        }
        let plain = hull.fits(other).into_iter().find(|m| m.grp == "sg").expect("a plain one fits there");
        let changed = card::with_module(None, &saved, &other.name, Some(&plain.symbol));
        assert_eq!(changed.module_in(&other.name).map(|f| f.item.as_str()), Some(plain.symbol.as_str()));
        assert!(card::put_back_refused(&saved, &changed, &other.name).is_none());
    }
}