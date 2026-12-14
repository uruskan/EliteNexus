use crate::jobs::Slot;
use crate::shopping::{self, Build, Need, Offer, Outcome, Search};
use crate::theme::{corner, pal, role, space, Role, Weight};
use crate::widgets::{self, badge, card, empty, footnote, short_credits, Figure, Tone};
use egui::{Align, Label, Layout, Response, RichText, Sense, TextEdit, Ui, Vec2};
use egui_extras::Column;
use egui_phosphor::regular as icon;
use nexus_journal::Timestamp;
use nexus_model::fleet::{Ship, ShipLocation, ShipModule, ShipPlace};
use nexus_model::GameState;
use nexus_spansh::{Coords, Reference, Spansh};

mod plan;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tab {
    #[default]
    Ships,
    /// Plan a loadout: a hull's modules and what they come to.
    Plan,
    /// Where to buy one ship or module, or a build.
    Buy,
}

#[derive(Default)]
pub struct FleetUi {
    pub selected: Option<u64>,
    pub tab: Tab,
    buy: BuyUi,
    plan: plan::PlanUi,
    /// Plan a loadout starts from the current ship (once, in a screenshot run), with engineering planned for its frame
    /// shift drive (`plan_demo`), with one of its figures' details open (`plan_panel`), or in a state no click of the
    /// run's can make (`plan_state`: a card open, a choice held as if pointed at).
    plan_autostart: bool,
    plan_demo: bool,
    plan_panel: Option<String>,
    plan_state: Option<String>,
}

impl FleetUi {
    /// Another commander is shown: the ship picked, a plan made from the one before's ship and a shopping list worked out
    /// against their fleet go; the settings and saved builds stay.
    pub fn forget_commander(&mut self) {
        self.selected = None;
        self.plan.forget_ship();
        let old = std::mem::take(&mut self.buy);
        self.buy = BuyUi { mode: old.mode, near: old.near, carriers: old.carriers, max_age: old.max_age, item_text: old.item_text, item: old.item, item_error: old.item_error, ..BuyUi::default() };
    }

    /// `--tab buy` opens Where to buy; in a screenshot run it starts from the current ship's build
    /// and searches on the first frame. `--tab buy-one` searches for one module (a 6A frame shift
    /// drive) on the first frame. `--tab buy-build` opens A whole build, with nothing loaded.
    /// `--tab plan` opens Plan a loadout with the current ship, as its map; `--tab plan-fsd` with its frame shift
    /// drive's card open and engineering planned for it; `--tab plan-new` at its start (a hull, a ship, a saved build
    /// or a pasted build to start from, and every hull); `--tab plan-hull` with a new Python, `plan-hull:<name>` with
    /// any hull by a part of its name (`plan-hull:panther`), `plan-hull:<name>,<state>` with a state of `PlanUi::demo`
    /// too (`plan-hull:python,pick:shield`); `--tab plan-overview`, `plan-defence`, `plan-weapons`,
    /// `plan-power`, `plan-travel`, `plan-compare` with the current ship and that detail open in the map's place
    /// (Compare: beside the hull as a shipyard sells it; Weapons: against an Anaconda as sold); `--tab plan-armour`,
    /// `plan-weapon`, `plan-pick`, `plan-buy`, `plan-save`, `plan-preview`, `plan-same`, `plan-core`: the states of
    /// `PlanUi::demo`.
    pub fn new(tab: Option<&str>, shot: bool) -> Self {
        let mut st = FleetUi::default();
        match tab.map(str::to_ascii_lowercase).as_deref() {
            Some("plan") => {
                st.tab = Tab::Plan;
                st.plan_autostart = true;
            }
            Some("plan-fsd") => {
                st.tab = Tab::Plan;
                st.plan_autostart = true;
                st.plan_demo = true;
            }
            Some("plan-new") => st.tab = Tab::Plan,
            Some(p @ ("plan-overview" | "plan-defence" | "plan-weapons" | "plan-power" | "plan-travel" | "plan-compare")) => {
                st.tab = Tab::Plan;
                st.plan_autostart = true;
                st.plan_panel = Some(p.trim_start_matches("plan-").to_string());
            }
            Some(p @ ("plan-armour" | "plan-weapon" | "plan-pick" | "plan-buy" | "plan-save" | "plan-preview" | "plan-same" | "plan-core")) => {
                st.tab = Tab::Plan;
                st.plan_autostart = true;
                st.plan_state = Some(p.trim_start_matches("plan-").to_string());
            }
            Some(p) if p == "plan-hull" || p.starts_with("plan-hull:") => {
                st.tab = Tab::Plan;
                // `plan-hull:<name>,<state>`: that hull with one of `PlanUi::demo`'s states (`plan-hull:python,pick:shield`).
                let (hull, state) = p.split_once(',').map_or((p, None), |(h, s)| (h, Some(s)));
                st.plan.start_new(hull.strip_prefix("plan-hull:").unwrap_or("python"));
                if let Some(s) = state {
                    st.plan.demo(s);
                }
            }
            Some("buy") => {
                st.tab = Tab::Buy;
                st.buy.mode = Mode::Build;
                st.buy.autorun = shot;
            }
            Some("buy-build") => {
                st.tab = Tab::Buy;
                st.buy.mode = Mode::Build;
            }
            Some("buy-one") => {
                st.tab = Tab::Buy;
                st.buy.mode = Mode::One;
                st.buy.item_text = "6A Frame Shift Drive".into();
                st.buy.item = shopping::find_item(&st.buy.item_text).ok();
                st.buy.autorun = shot;
            }
            _ => {}
        }
        st
    }
}

/// What a click on the Fleet page asks the app to do.
pub enum FleetAction {
    /// Open Navigation with this system as the destination.
    PlotTo(String),
}

/// What Where to buy looks for: one ship or module, or a whole build.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Mode {
    #[default]
    One,
    Build,
}

/// A search's answer with what it searched for and from where, so results always go with their own query.
type Found = (Search, String, Result<Outcome, String>);

/// Where to buy: one ship or module, or a build and its shopping list; the searches and what they found.
struct BuyUi {
    mode: Mode,
    /// One ship or module: what's typed, and what was picked.
    item_text: String,
    item: Option<shopping::Item>,
    item_error: Option<String>,
    one_job: Slot<Found>,
    /// A setting changed while a search ran: search again once it's done.
    one_pending: bool,
    paste: String,
    error: Option<String>,
    build: Option<Build>,
    /// Where the build came from: "pasted", or the ship's name.
    source: String,
    needs: Vec<Need>,
    /// Search near this system; empty: where the commander is.
    near: String,
    carriers: bool,
    max_age: Option<u32>,
    job: Slot<Found>,
    pending: bool,
    autorun: bool,
    /// Search for the build just loaded on the next frame (the planner's Find stations).
    search: bool,
}

impl Default for BuyUi {
    fn default() -> Self {
        BuyUi {
            mode: Mode::One,
            item_text: String::new(),
            item: None,
            item_error: None,
            one_job: Slot::default(),
            one_pending: false,
            paste: String::new(),
            error: None,
            build: None,
            source: String::new(),
            needs: Vec::new(),
            near: String::new(),
            carriers: true,
            max_age: None,
            job: Slot::default(),
            pending: false,
            autorun: false,
            search: false,
        }
    }
}

impl BuyUi {
    fn load(&mut self, build: Build, source: String, gs: &GameState) {
        self.needs = shopping::needs(&build, &gs.fleet);
        self.build = Some(build);
        self.source = source;
        self.error = None;
        self.paste.clear();
        self.job = Slot::default();
        self.pending = false;
        self.mode = Mode::Build;
    }

    /// Looks for one ship or module from now on (a pick here, or a click elsewhere such as the planner's).
    fn pick(&mut self, item: shopping::Item) {
        self.item_text = item.name();
        self.item = Some(item);
        self.item_error = None;
        self.mode = Mode::One;
        self.one_job = Slot::default();
        self.one_pending = false;
    }

    /// What's typed names nothing: say so, and drop the last pick and its results rather than show them beside it.
    fn unpick(&mut self, error: String) {
        self.item = None;
        self.item_error = Some(error);
        self.one_job = Slot::default();
        self.one_pending = false;
    }

    fn load_ship(&mut self, s: &Ship, gs: &GameState) {
        match s.loadout_json.as_deref().map(shopping::parse_build) {
            Some(Ok(b)) => self.load(b, s.display_name(), gs),
            Some(Err(e)) => {
                self.error = Some(e);
                self.mode = Mode::Build;
            }
            None => {
                self.error = Some("No loadout recorded for this ship yet: fly it once and Elite Nexus captures the build.".into());
                self.mode = Mode::Build;
            }
        }
    }
}

/// Starts a search for `q` from `from` in `slot`.
fn start_search(ui: &Ui, slot: &mut Slot<Found>, spansh: &Spansh, rt: &tokio::runtime::Handle, q: Search, from: String) {
    let sp = spansh.clone();
    slot.run_async(ui.ctx(), rt, async move {
        let out = shopping::find(&sp, &q).await;
        (q, from, out)
    });
}

/// The page's tabs, drawn in its header bar (`widgets::page_tabs`).
pub const TABS: [(Tab, &str); 3] = [(Tab::Ships, "Ships"), (Tab::Plan, "Plan a loadout"), (Tab::Buy, "Where to buy")];

pub fn show(ui: &mut Ui, gs: &GameState, st: &mut FleetUi, rolls: [u32; 5], spansh: &Spansh, rt: &tokio::runtime::Handle) -> Option<FleetAction> {
    st.buy.job.tick();
    st.buy.one_job.tick();
    if let Some(t) = widgets::page_tabs(ui, st.tab, &TABS) {
        st.tab = t;
    }
    if std::mem::take(&mut st.plan_autostart)
        && let Some(s) = gs.fleet.current()
    {
        st.plan.start_from_ship(s);
        if st.plan_demo {
            st.plan.demo_fsd();
        }
        if let Some(p) = st.plan_panel.take() {
            st.plan.show_panel(&p);
        }
        if let Some(s) = st.plan_state.take() {
            st.plan.demo(&s);
        }
    }
    match st.tab {
        Tab::Ships => {
            // Plan changes: the planner, starting from the ship as it is.
            if let Some(id) = ships_tab(ui, gs, st)
                && let Some(s) = gs.fleet.ships.get(&id)
            {
                st.plan.start_from_ship(s);
                st.tab = Tab::Plan;
            }
            None
        }
        Tab::Plan => {
            match plan::show(ui, gs, &mut st.plan, rolls) {
                // Where to buy what the plan adds: a refit of their ship of that type, so what's fitted isn't bought.
                // Either way Where to buy opens, with the search or with why there's none.
                Some(plan::PlanOut::Buy { loadout, source }) => {
                    match shopping::parse_build(&loadout) {
                        Ok(b) => {
                            st.buy.load(b, source, gs);
                            st.buy.search = true;
                        }
                        Err(e) => {
                            st.buy.mode = Mode::Build;
                            st.buy.error = Some(e);
                        }
                    }
                    st.tab = Tab::Buy;
                }
                Some(plan::PlanOut::BuyOne(symbol)) => {
                    match shopping::find_item(&symbol) {
                        Ok(item) => {
                            st.buy.pick(item);
                            st.buy.autorun = true;
                        }
                        Err(e) => {
                            st.buy.mode = Mode::One;
                            st.buy.item_text = nexus_data::outfitting::display_name(&symbol);
                            st.buy.unpick(e);
                        }
                    }
                    st.tab = Tab::Buy;
                }
                None => {}
            }
            None
        }
        Tab::Buy => buy_tab(ui, gs, &mut st.buy, spansh, rt),
    }
}

/// Below this width the ship list goes above the selected ship instead of beside it, which then keeps about 560 pt.
const SHIPS_SIDE_BY_SIDE: f32 = 1020.0;
/// The ship list beside the selected ship (a name, its ident and Active side by side), and how many ships it shows
/// above it in a narrow window: the rest scroll.
const SHIP_LIST_W: f32 = 440.0;
const SHIP_ROWS_NARROW: f32 = 3.0;
/// A ship's row in the list (three lines beside its tile), and its tile.
const SHIP_ROW_H: f32 = 80.0;
const SHIP_TILE: f32 = 36.0;
/// The figures at the right of a ship's row.
const SHIP_FIGURES_W: f32 = 88.0;
/// A module's row: its name over its slot.
const MODULE_ROW_H: f32 = 58.0;
/// A name in a list or a table: 14 pt Medium, as `widgets::NameCell` has it.
const NAME: Role = Role { weight: Weight::Medium, ..role::BODY };

/// The ships and the selected one's loadout. Returns a ship whose "Plan changes" was clicked.
fn ships_tab(ui: &mut Ui, gs: &GameState, st: &mut FleetUi) -> Option<u64> {
    if gs.fleet.ships.is_empty() {
        card(ui, "", |ui| empty(ui, icon::ROCKET, "No ships yet", "Your ships appear once the game records them: the one you fly when you start the game, the others when you open a shipyard."));
        return None;
    }
    let selected = st.selected.or(gs.fleet.current_ship_id);
    let mut ships: Vec<&Ship> = gs.fleet.ships.values().collect();
    ships.sort_by(|a, b| (Some(b.id) == gs.fleet.current_ship_id).cmp(&(Some(a.id) == gs.fleet.current_ship_id)).then(b.total_value().cmp(&a.total_value())));
    let mut plan = None;
    let detail = |ui: &mut Ui, plan: &mut Option<u64>| {
        if let Some(s) = selected.and_then(|id| gs.fleet.ships.get(&id))
            && ship_detail(ui, gs, s)
        {
            *plan = Some(s.id);
        }
    };
    if ui.available_width() < SHIPS_SIDE_BY_SIDE {
        // The list, a few ships high, above the selected one; the tab scrolls as a whole.
        widgets::page_scroll(ui, "ships", |ui| {
            ship_list(ui, gs, &ships, selected, &mut st.selected, None);
            widgets::page_gap(ui);
            detail(ui, &mut plan);
        });
        return plan;
    }
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.set_width(SHIP_LIST_W);
            let height = ui.available_height();
            ship_list(ui, gs, &ships, selected, &mut st.selected, Some(height));
        });
        ui.add_space(widgets::GAP - ui.spacing().item_spacing.x);
        ui.vertical(|ui| {
            widgets::page_scroll(ui, "ship-detail", |ui| detail(ui, &mut plan));
        });
    });
    plan
}

/// Every ship, the one you fly first, as rows to pick from (docs/DESIGN.md › Table): its tile (the accent's for the one
/// you fly), its name with its ident and state, what it is and where, and its value over its jump range. The card is
/// at most `height` tall (None: [`SHIP_ROWS_NARROW`] ships high), its rows scrolling inside it with the scroll bar
/// showing, as `widgets::capped_list` shows it.
fn ship_list(ui: &mut Ui, gs: &GameState, ships: &[&Ship], selected: Option<u64>, pick: &mut Option<u64>, height: Option<f32>) {
    let count = if ships.len() == 1 { "1 ship".to_string() } else { format!("{} ships", ships.len()) };
    let note = format!("{count} · {} with their modules", short_credits(gs.fleet.total_value()));
    let top = ui.cursor().top();
    widgets::panel(ui, "Your ships", &note, |_| {}, |ui| {
        let gap = ui.spacing().item_spacing.y;
        let rows = match height {
            // What's left of `height` under the title, less the card's padding under the rows.
            Some(h) => (h - (ui.cursor().top() - top) - space::CARD_PAD).max(SHIP_ROW_H),
            // Whole rows, so none is cut in half.
            None => SHIP_ROWS_NARROW * (SHIP_ROW_H + gap) - gap,
        };
        // The theme's floating bars hide until hovered; this one shows that there are more ships.
        let scroll = &mut ui.spacing_mut().scroll;
        scroll.dormant_handle_opacity = 0.5;
        scroll.floating_allocated_width = scroll.bar_width + space::S4;
        widgets::table(ui, "fleet-ships", |t| {
            t.sense(Sense::click())
                .vscroll(true)
                .max_scroll_height(rows)
                .column(widgets::flex_column(160.0))
                .column(Column::exact(SHIP_FIGURES_W))
                .body(|mut body| {
                    for s in ships {
                        body.row(SHIP_ROW_H, |mut row| {
                            row.set_selected(selected == Some(s.id));
                            row.col(|ui| ship_cell(ui, gs, s));
                            row.col(|ui| ship_figures(ui, s));
                            if row.response().on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                *pick = Some(s.id);
                            }
                        });
                    }
                });
        });
    });
}

/// A ship's cell in the list: its tile, then its name with its ident and state chips, what it is, and where it is.
/// Its labels take no clicks, so a click anywhere on the row picks the ship.
fn ship_cell(ui: &mut Ui, gs: &GameState, s: &Ship) {
    let current = Some(s.id) == gs.fleet.current_ship_id;
    widgets::icon_tile(ui, icon::ROCKET, SHIP_TILE, if current { pal::ACCENT } else { pal::TEXT });
    ui.add_space(space::S12 - ui.spacing().item_spacing.x);
    let named = !s.name.trim().is_empty();
    let ident = s.ident.trim();
    let chip = widgets::badge_size(ui, "A").y;
    let block = chip + line_h(ui, role::SECONDARY) * 2.0 + 2.0 * 2.0;
    ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), block), Layout::top_down(Align::Min), |ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = space::S8;
            ui.spacing_mut().interact_size.y = 0.0;
            // The chips keep their room; a long name ends in "…" (hover it for the whole name).
            let chips: f32 = [(!ident.is_empty()).then_some(ident), current.then_some("Active"), s.hot.then_some("Hot")].into_iter().flatten().map(|t| widgets::badge_size(ui, t).x + space::S8).sum();
            ui.scope(|ui| {
                ui.set_max_width((ui.available_width() - chips).max(40.0));
                ui.add(Label::new(NAME.text(if named { s.name.trim() } else { &s.type_name })).selectable(false).truncate());
            });
            if !ident.is_empty() {
                widgets::badge_mono(ui, ident);
            }
            if current {
                badge(ui, "Active", pal::ACCENT);
            }
            if s.hot {
                badge(ui, "Hot", pal::BAD);
            }
        });
        ui.add(Label::new(role::SECONDARY.text(kind_line(s, false))).selectable(false).truncate());
        ui.add(Label::new(role::SECONDARY.text(ship_where(gs, s).0)).selectable(false).truncate());
    });
}

/// A ship's value over its jump range, at the right of its row.
fn ship_figures(ui: &mut Ui, s: &Ship) {
    let value = s.total_value();
    let price = if value > 0 { short_credits(value) } else { "—".into() };
    let jump = format!("{:.1} ly", s.max_jump_range);
    let mut lines = vec![(if value > 0 { role::BODY.semibold().tabular() } else { role::BODY.with_color(pal::DIM) }, price.as_str())];
    if s.max_jump_range > 0.0 {
        lines.push((role::SECONDARY.tabular(), jump.as_str()));
    }
    right_lines(ui, &lines);
}

/// What a ship is: its type when it has a name of its own, the pad it needs and its engineering ("Python · Medium pad ·
/// 3 engineered modules"; `long`: "modules" said).
fn kind_line(s: &Ship, long: bool) -> String {
    kind_parts(s, long).join(" · ")
}

/// [`kind_line`]'s parts, each a tag of a facts line (`widgets::facts_line`).
fn kind_parts(s: &Ship, long: bool) -> Vec<String> {
    let mut parts = Vec::new();
    if !s.name.trim().is_empty() {
        parts.push(s.type_name.clone());
    }
    // A hull newer than this build's ship list has no pad to show, rather than a wrong one.
    if let Some(pad) = nexus_data::ships::known_pad_size(&s.ship_type) {
        parts.push(format!("{} pad", pad_name(pad)));
    }
    let modules = if long { " modules" } else { "" };
    match s.engineered_modules() {
        0 => {}
        1 => parts.push(format!("1 engineered{}", if long { " module" } else { "" })),
        n => parts.push(format!("{n} engineered{modules}")),
    }
    parts
}

/// Where a ship is, as a line after its icon, and its system to copy when there's one.
fn ship_where(gs: &GameState, s: &Ship) -> (String, Option<String>) {
    let system = |l: &ShipLocation| l.system.clone().filter(|s| !s.trim().is_empty());
    match gs.ship_place(s) {
        ShipPlace::WithYou => (format!("{} {}", icon::MAP_PIN, gs.location.situation()), Some(gs.location.system.clone()).filter(|s| !s.trim().is_empty())),
        ShipPlace::Left(l) => (format!("{} Left at {}", icon::MAP_PIN, l.text().unwrap_or_else(|| "a place your journal doesn't name".into())), system(&l)),
        ShipPlace::Away => (format!("{} Not with you: your journal doesn't say where you left it", icon::MAP_PIN), None),
        ShipPlace::Stored(l) if l.in_transit_at(Timestamp::now()) => (format!("{} In transit → {}", icon::TRUCK, l.text().unwrap_or_default()), system(&l)),
        ShipPlace::Stored(l) => (format!("{} {}", icon::MAP_PIN, l.text().unwrap_or_else(|| "Location unknown".into())), system(&l)),
        ShipPlace::Unknown => (format!("{} Location unknown", icon::MAP_PIN), None),
    }
}

fn slot_group(slot: &str) -> (u8, &'static str) {
    let s = slot.to_ascii_lowercase();
    if s.contains("hardpoint") {
        if s.starts_with("tiny") { (1, "Utility") } else { (0, "Hardpoints") }
    } else if matches!(
        s.as_str(),
        "armour" | "powerplant" | "mainengines" | "frameshiftdrive" | "lifesupport" | "powerdistributor" | "radar" | "fueltank"
    ) {
        (2, "Core internals")
    } else if s.starts_with("slot") || s.contains("military") {
        (3, "Optional internals")
    } else {
        (4, "Other")
    }
}

/// A credit figure for a fact, or a `DIM` dash when there's none (a ship whose loadout the game never wrote).
fn credits_fact(v: i64) -> RichText {
    if v > 0 { RichText::new(short_credits(v)) } else { RichText::new("—").color(pal::DIM) }
}

/// The selected ship as the Dashboard's Ship card has it (Main.dc.html): its name, what it is and where (with its system
/// to copy), its figures and facts, and what to do with its build; then its modules. Returns true when "Plan changes"
/// was clicked.
fn ship_detail(ui: &mut Ui, gs: &GameState, s: &Ship) -> bool {
    let mut plan = false;
    let current = Some(s.id) == gs.fleet.current_ship_id;
    let named = !s.name.trim().is_empty();
    widgets::card_with(
        ui,
        "Ship",
        // Right to left: the first is the rightmost.
        |ui| {
            if s.hot {
                badge(ui, "Hot", pal::BAD);
            }
            if current {
                badge(ui, "Active", pal::ACCENT).on_hover_text("The ship you fly");
            }
            if !s.ident.trim().is_empty() {
                widgets::badge_mono(ui, s.ident.trim());
            }
        },
        |ui| {
            ui.scope(|ui| {
                ui.spacing_mut().item_spacing.y = space::S4;
                ui.add(Label::new(role::HEADING.text(if named { s.name.trim() } else { &s.type_name })).wrap());
                let kind = kind_parts(s, true);
                if !kind.is_empty() {
                    widgets::facts_line(ui, None, &kind, None, |_| {});
                }
                let (place, system) = ship_where(gs, s);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = space::S4;
                    ui.spacing_mut().interact_size.y = 0.0;
                    ui.add(Label::new(role::SECONDARY.text(place)).truncate());
                    if let Some(system) = &system {
                        widgets::copy_icon(ui, system);
                    }
                });
            });
            widgets::block_gap(ui);
            let jump = format!("{:.2} ly", s.max_jump_range);
            let value = short_credits(s.total_value());
            let rebuy = short_credits(s.rebuy);
            let cargo = format!("{} t", s.cargo_capacity);
            widgets::figure_row(
                ui,
                &[
                    Figure::new(&jump, "Max jump").zero(s.max_jump_range <= 0.0).tip("With no cargo and the fuel for one jump, as the game gave it at the last loadout"),
                    Figure::new(&value, "Value").zero(s.total_value() == 0).tip("The hull and its modules"),
                    Figure::new(&rebuy, "Rebuy").zero(s.rebuy == 0),
                    Figure::new(&cargo, "Cargo").zero(s.cargo_capacity == 0).tip("What its cargo racks hold"),
                ],
            );
            widgets::divider(ui);
            let seen = if s.loadout_ts.is_zero() { RichText::new("never").color(pal::DIM) } else { RichText::new(s.loadout_ts.to_local_string("%d %b %Y")) };
            widgets::facts(
                ui,
                [
                    ("Hull value", credits_fact(s.hull_value)),
                    ("Modules", credits_fact(s.modules_value)),
                    ("Unladen mass", RichText::new(format!("{:.1} t", s.unladen_mass))),
                    ("Fuel tank", RichText::new(format!("{:.0} t", s.fuel_main_capacity))),
                    ("Hull", RichText::new(format!("{:.0}%", s.hull_health * 100.0))),
                    ("Loadout seen", seen),
                ],
            );
            if let Some(json) = &s.loadout_json {
                widgets::block_gap(ui);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::splat(space::S8);
                    // A ship this version has no figures for can't be planned: the button says why, and an open plan stays.
                    let plannable = plan::can_plan(s);
                    let resp = ui.add_enabled_ui(plannable.is_ok(), |ui| widgets::primary_button(ui, "Plan changes")).inner;
                    let resp = match &plannable {
                        Ok(()) => resp.on_hover_text("Plan changes to this ship's modules and see what they come to (jump range, speed, shields, armour, power, cost), then find where to buy what's new"),
                        Err(why) => resp.on_disabled_hover_text(why),
                    };
                    if resp.clicked() {
                        plan = true;
                    }
                    if widgets::button(ui, &format!("{} Copy build", icon::COPY)).on_hover_text("Copy the build as the game records it, to paste into EDSY, Coriolis or Where to buy").clicked() {
                        ui.ctx().copy_text(json.clone());
                        widgets::toast(ui.ctx(), "Copied the build");
                    }
                    if widgets::button(ui, &format!("{} EDSY", icon::ARROW_SQUARE_OUT)).on_hover_text("Open this exact build in edsy.org").clicked()
                        && let Some(url) = crate::export::edsy_url(json)
                    {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                    }
                    if widgets::button(ui, &format!("{} Coriolis", icon::ARROW_SQUARE_OUT)).on_hover_text("Open this exact build in coriolis.io").clicked()
                        && let Some(url) = crate::export::coriolis_url(json)
                    {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                    }
                });
            }
        },
    );
    widgets::page_gap(ui);
    if s.modules.is_empty() {
        card(ui, "Modules", |ui| {
            ui.add(Label::new(role::SECONDARY.paragraph("No loadout recorded for this ship yet — fly it once and Elite Nexus captures the full build.")).wrap());
        });
        return plan;
    }
    let mut modules: Vec<&ShipModule> = s.modules.iter().filter(|m| !m.item.contains("_cockpit") && !m.slot.eq_ignore_ascii_case("VesselVoice") && !m.slot.contains("Paint") && !m.slot.contains("Decal") && !m.slot.contains("Name") && !m.slot.contains("Bobble") && !m.slot.contains("Livery")).collect();
    modules.sort_by(|a, b| slot_group(&a.slot).0.cmp(&slot_group(&b.slot).0).then(a.slot.cmp(&b.slot)));
    let engineered = modules.iter().filter(|m| m.engineering.is_some()).count();
    let note = match engineered {
        0 => format!("{} modules, none engineered", modules.len()),
        n => format!("{} modules, {n} engineered: point at a blueprint for what it changes", modules.len()),
    };
    widgets::panel(ui, "Modules", &note, |_| {}, |ui| module_table(ui, &modules));
    plan
}

/// The ship's modules (docs/DESIGN.md › Table): each name over its slot, its engineering as chips that wrap (the
/// blueprint by the game's name with its grade, then the experimental effect), and its value.
fn module_table(ui: &mut Ui, modules: &[&ShipModule]) {
    let names: Vec<String> = modules.iter().map(|m| nexus_data::outfitting::display_name(&m.item)).collect();
    let slots: Vec<String> = modules.iter().map(|m| nexus_data::outfitting::slot_display(&m.slot)).collect();
    // The game's names for blueprints ("G5 Increased FSD Range", not `FSD_LongRange`), as the Engineering page has them.
    let tags: Vec<Vec<(String, egui::Color32)>> = modules
        .iter()
        .map(|m| match &m.engineering {
            Some(e) => {
                let mut t = vec![(format!("G{} {}", e.level, nexus_data::engineering::blueprint_name(&m.item, &e.blueprint)), pal::TEXT)];
                t.extend(e.experimental.clone().map(|x| (x, pal::DIM)));
                t
            }
            None => Vec::new(),
        })
        .collect();
    let ctx = ui.ctx().clone();
    widgets::table(ui, "fleet-modules", |t| {
        t.vscroll(false)
            .column(widgets::flex_column(180.0))
            .column(widgets::flex_column(180.0))
            .column(Column::exact(96.0))
            .header(44.0, |mut h| {
                h.col(|ui| widgets::th(ui, "Module"));
                h.col(|ui| widgets::th(ui, "Engineering"));
                h.col(|ui| widgets::right(ui, |ui| widgets::th(ui, "Value")));
            })
            .body(|body| {
                // A row grows with its chips when they wrap onto a second line.
                let width = body.widths().get(1).copied().unwrap_or(180.0);
                let heights: Vec<f32> = tags.iter().map(|t| (widgets::badge_wrap_height(&ctx, t.iter().map(|(s, _)| s.as_str()), width) + 2.0 * space::S12).max(MODULE_ROW_H)).collect();
                body.heterogeneous_rows(heights.into_iter(), |mut row| {
                    let i = row.index();
                    let m = modules[i];
                    row.col(|ui| module_cell(ui, &names[i], &slots[i], m.on));
                    let (_, cell) = row.col(|ui| {
                        if !tags[i].is_empty() {
                            widgets::badge_wrap(ui, tags[i].iter().map(|(t, c)| (t.as_str(), *c)));
                        }
                    });
                    if let Some(e) = &m.engineering {
                        cell.on_hover_ui(|ui| {
                            for md in &e.modifiers {
                                if let Some(p) = md.improvement_pct() {
                                    let ink = if p >= 0.0 { pal::GOOD } else { pal::BAD_TEXT };
                                    ui.label(role::BODY.with_color(ink).text(format!("{}: {:+.1}%", md.label, p)));
                                }
                            }
                        });
                    }
                    row.col(|ui| {
                        match m.value {
                            Some(v) => widgets::td_num(ui, short_credits(v)),
                            None => widgets::right(ui, |ui| ui.label(role::BODY.with_color(pal::DIM).text("—"))),
                        };
                    });
                });
            });
    });
}

/// A module's name over its slot, the block centred in its row; a module switched off says so, its name `DIM`. A name
/// that doesn't fit ends in "…": hover it for the whole name.
fn module_cell(ui: &mut Ui, name: &str, slot: &str, on: bool) {
    let height = line_h(ui, role::BODY) + 2.0 + line_h(ui, role::SECONDARY);
    ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), height), Layout::top_down(Align::Min), |ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        let look = if on { NAME } else { NAME.with_color(pal::DIM) };
        ui.add(Label::new(look.text(name)).truncate());
        let slot = if on { slot.to_string() } else { format!("{slot} · switched off") };
        ui.add(Label::new(role::SECONDARY.text(slot)).truncate());
    });
}

// ---------------------------------------------------------------------------------------------
// Where to buy

/// A filter card's controls are this tall (as widgets' buttons and chips are): a value shown among them sits level.
const CONTROL_H: f32 = 30.0;
/// A table row with a name over its system, and one with a line under them.
const ROW_H: f32 = 58.0;
const ROW_H3: f32 = 78.0;
/// Where `widgets::NameCell` starts its name: after its 28-pt tile and 10 of space. A line under the name starts there too.
const NAME_INDENT: f32 = 38.0;
/// The name cell's tile, which its two lines are centred on.
const NAME_TILE: f32 = 28.0;
/// Under a checkbox's text, past its box (the theme's `icon_width` and `icon_spacing`).
const CHECK_INDENT: f32 = 24.0;
/// A left-aligned column after a right-aligned one starts this far in, clear of its figures.
const DATA_INSET: f32 = 12.0;
/// The item field, the system field and the paste card: about as wide as what goes in them.
const ITEM_W: f32 = 320.0;
const NEAR_W: f32 = 190.0;
const PASTE_W: f32 = 760.0;
/// The paste card keeps to `PASTE_W` only in a page at least this wide: 240 pt or more left beside it reads as meant.
const PASTE_CAP_FROM: f32 = 1000.0;
/// A ship to start from, as a pill names it (`widgets::pill`): 13 pt Medium.
const PILL: Role = Role { weight: Weight::Medium, color: pal::TEXT, ..role::SECONDARY };

/// Where Where to buy's stations come from, under what it found.
const ONE_SOURCE: &str = "Stations, prices and data dates come from Spansh, which players' tools keep up to date through EDDN; a station's list is only as new as the last visit by someone who shares data. Fleet carriers move, and their owners change what they stock. Each station is checked for the exact module, a weapon's mount and a hull's own bulkheads included. To buy a whole build at once, switch to A whole build. Station data © Spansh (spansh.co.uk).";
const BUILD_SOURCE: &str = "Stations, prices and data dates come from Spansh, which players' tools keep up to date through EDDN; a station's list is only as new as the last visit by someone who shares data. Outfitting rarely changes, but fleet carriers move and their owners change what they stock. Each station is checked for the exact module, a weapon's mount and the hull's own bulkheads included. Station data © Spansh (spansh.co.uk).";

fn buy_tab(ui: &mut Ui, gs: &GameState, st: &mut BuyUi, spansh: &Spansh, rt: &tokio::runtime::Handle) -> Option<FleetAction> {
    let mut search_now = std::mem::take(&mut st.search) && st.build.is_some();
    let mut one_now = false;
    if std::mem::take(&mut st.autorun) {
        match st.mode {
            // A screenshot run: the current ship's build, every row ticked as for a second ship like it (the ship's own
            // modules are all fitted, so none would be), searched on the first frame.
            Mode::Build => {
                if let Some(s) = gs.fleet.current() {
                    st.load_ship(s, gs);
                    st.needs.iter_mut().for_each(|n| n.buy = true);
                    search_now = st.build.is_some();
                }
            }
            Mode::One => one_now = st.item.is_some(),
        }
    }
    let mut action = None;
    widgets::page_scroll(ui, "buy", |ui| {
        // What to look for, each way saying what it does.
        let modes = [
            widgets::Choice { value: Mode::One, icon: icon::MAGNIFYING_GLASS, title: "A ship or module", detail: "The nearest stations that sell one ship or module: type it and pick it from the list." },
            widgets::Choice {
                value: Mode::Build,
                icon: icon::LIST_CHECKS,
                title: "A whole build",
                detail: "A build you paste or one of your ships, as a shopping list: the stations that sell all of it, or the stops that cover it between them.",
            },
        ];
        if let Some(m) = widgets::choices(ui, st.mode, &modes, 280.0) {
            st.mode = m;
        }
        widgets::page_gap(ui);
        action = match st.mode {
            Mode::One => one_view(ui, gs, st, spansh, rt, one_now),
            Mode::Build => build_view(ui, gs, st, spansh, rt, search_now),
        };
    });
    action
}

/// One ship or module: type it and pick it, and the nearest stations that sell it.
fn one_view(ui: &mut Ui, gs: &GameState, st: &mut BuyUi, spansh: &Spansh, rt: &tokio::runtime::Handle, search_now: bool) -> Option<FleetAction> {
    // A hull is bought where it lands (its own pad); a module, where the ship you fly lands.
    let flying = gs.fleet.current();
    let flying_type = flying.map(|s| s.ship_type.clone()).unwrap_or_default();
    let busy = st.one_job.busy();
    let mut run = search_now;
    let mut clicked = false;
    widgets::filter_card(ui, |f| {
        f.field("Ship or module", "Type what you want to buy and pick it from the list", |ui| {
            let width = ITEM_W.min(ui.available_width());
            let done = widgets::autocomplete(ui, "buy-one", &mut st.item_text, "Anaconda, 6A FSD, gimballed multi-cannon…", width, |typed| {
                shopping::suggest(typed, 80).into_iter().map(|i| widgets::Suggestion { text: i.name(), detail: i.kind(), starred: false }).collect()
            });
            if let Some(name) = done.picked.or_else(|| done.submitted.then(|| st.item_text.clone())) {
                match pick_by_name(&name) {
                    Ok(item) => {
                        st.pick(item);
                        run = true;
                    }
                    Err(e) => st.unpick(e),
                }
            }
        });
        let hull = st.item.map_or_else(|| flying_type.clone(), |i| i.pad_hull(&flying_type));
        let who = match st.item {
            Some(shopping::Item::Hull(s)) => format!("{} {}", a_or_an(&s.name), s.name),
            _ => flying.map_or_else(|| "Your ship".into(), |s| format!("Your {}", s.type_name)),
        };
        st.one_pending |= search_fields(f, gs, &mut st.near, &mut st.carriers, &mut st.max_age, &hull, &who);
        let ready = st.item.is_some() || !st.item_text.trim().is_empty();
        clicked = f.action(|ui| find_button(ui, busy, ready, "Type a ship or module first"));
    });
    // A click searches for what the field says: typed over the last pick, it's looked up first.
    if clicked && st.item.is_none_or(|i| i.name() != st.item_text.trim()) {
        match pick_by_name(&st.item_text) {
            Ok(item) => st.pick(item),
            Err(e) => st.unpick(e),
        }
    }
    if let Some(item) = st.item
        && !st.one_job.busy()
        && (clicked || run || (st.one_pending && st.one_job.last.is_some()))
    {
        let (near, from) = near_ref(gs, &st.near);
        start_search(ui, &mut st.one_job, spansh, rt, Search::new(&[item.need()], &item.pad_hull(&flying_type), near, st.carriers, st.max_age), from);
        st.one_pending = false;
    }
    widgets::page_gap(ui);
    if let Some(e) = &st.item_error {
        error_line(ui, e);
        widgets::page_gap(ui);
    }
    let idle = match st.item {
        Some(item) => {
            widgets::results_line(ui, "fleet.buy-one", &format!("{} · {}", item.name(), item.kind()), &found_count(&st.one_job));
            if let Some(u) = item.need().unlock {
                widgets::page_gap(ui);
                widgets::banner(ui, Tone::Warn, &format!("{}:", u.label()), u.explain());
            }
            widgets::page_gap(ui);
            ("No search yet", "Find stations asks Spansh for the nearest stations that sell it.")
        }
        None => ("Pick a ship or module first", "Type what you want to buy and pick it from the list: Elite Nexus finds the nearest stations that sell it, starports, outposts, settlements and fleet carriers."),
    };
    results(ui, &st.one_job, "buy-one", idle, ONE_SOURCE)
}

/// A whole build: the search's settings over its shopping list and what the search found, side by side.
fn build_view(ui: &mut Ui, gs: &GameState, st: &mut BuyUi, spansh: &Spansh, rt: &tokio::runtime::Handle, search_now: bool) -> Option<FleetAction> {
    let Some(ship) = st.build.as_ref().map(|b| b.ship.clone()) else {
        paste_card(ui, gs, st);
        return None;
    };
    let name = nexus_data::ships::ship_name(&ship);
    let who = format!("{} {name}", a_or_an(&name));
    let busy = st.job.busy();
    let wanted = st.needs.iter().filter(|n| n.buy).count();
    let mut clicked = false;
    widgets::filter_card(ui, |f| {
        // A changed setting searches again once there are results to change, after the search running now if one is.
        st.pending |= search_fields(f, gs, &mut st.near, &mut st.carriers, &mut st.max_age, &ship, &who);
        clicked = f.action(|ui| find_button(ui, busy, wanted > 0, "Nothing ticked to buy"));
    });
    if (clicked || search_now || (st.pending && st.job.last.is_some())) && !busy && wanted > 0 {
        let (near, from) = near_ref(gs, &st.near);
        start_search(ui, &mut st.job, spansh, rt, Search::new(&st.needs, &ship, near, st.carriers, st.max_age), from);
        st.pending = false;
    }
    widgets::page_gap(ui);
    let (what, idle) = if wanted == 0 {
        ("Nothing ticked to buy: tick what you need on the shopping list.", ("Nothing ticked to buy", "Tick what you need on the shopping list, then Find stations."))
    } else {
        (
            "Stations that sell everything ticked on the shopping list, nearest first; where none does, the stops that cover it between them.",
            ("No search yet", "Find stations asks Spansh for the nearest stations that sell everything ticked: starports, outposts, settlements and fleet carriers."),
        )
    };
    // Nothing ticked says what to do now, so it stays; the view's description may be closed.
    if wanted == 0 {
        widgets::results_line_open(ui, what, &found_count(&st.job));
    } else {
        widgets::results_note(ui, "fleet.buy-build", what, "", &found_count(&st.job));
    }
    widgets::page_gap(ui);
    let mut action = None;
    let avail = ui.available_width();
    if avail >= 880.0 {
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width((avail * 0.42).clamp(380.0, 560.0));
                list_card(ui, st);
            });
            ui.add_space(widgets::GAP - ui.spacing().item_spacing.x);
            ui.vertical(|ui| action = results(ui, &st.job, "buy-build", idle, BUILD_SOURCE));
        });
    } else {
        // Stacked, what the search found comes first and the list to edit under it.
        action = results(ui, &st.job, "buy-build", idle, BUILD_SOURCE);
        widgets::page_gap(ui);
        list_card(ui, st);
    }
    action
}

/// The build's shopping list: the hull and each module once, ticked to buy, and why what isn't ticked needn't be.
fn list_card(ui: &mut Ui, st: &mut BuyUi) {
    let Some((title, loadout)) = st.build.as_ref().map(|b| {
        let hull = nexus_data::ships::ship_name(&b.ship);
        (b.name.as_ref().map_or_else(|| hull.clone(), |n| format!("{n} · {hull}")), b.loadout.clone())
    }) else {
        return;
    };
    let to_buy = st.needs.iter().filter(|n| n.buy).count();
    let note = format!("{to_buy} of {} to buy · from {}", st.needs.len(), st.source);
    let mut change = false;
    widgets::panel(
        ui,
        &title,
        &note,
        |ui| change = widgets::button(ui, "Change").on_hover_text("Paste another build or pick another ship").clicked(),
        |ui| {
            // A build they have all of (one of their own ships): say so, rather than leave an empty list to puzzle over.
            if to_buy == 0 && st.needs.iter().all(|n| n.had) {
                widgets::callout(
                    ui,
                    Tone::Info,
                    "You have all of it already:",
                    "the hull, and every module fitted on it or in your storage. Tick what you'd buy again, for a second ship like it, or plan changes to it on the Plan a loadout tab.",
                    "",
                );
            }
            let mut last = None;
            for n in &mut st.needs {
                if last == Some(n.group) {
                    ui.add_space(2.0);
                    widgets::hairline(ui);
                    ui.add_space(10.0);
                } else {
                    widgets::section(ui, n.group.label());
                    last = Some(n.group);
                }
                need_row(ui, n);
            }
            widgets::block_gap(ui);
            footnote(ui, "Untick what you don't need to buy. Stations sell modules plain: engineer them afterwards.");
            widgets::block_gap(ui);
            ui.horizontal_wrapped(|ui| {
                if widgets::button(ui, &format!("{} EDSY", icon::ARROW_SQUARE_OUT)).on_hover_text("Open this build in edsy.org: power, shields, jump range").clicked()
                    && let Some(url) = crate::export::edsy_url(&loadout)
                {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                }
                if widgets::button(ui, &format!("{} Coriolis", icon::ARROW_SQUARE_OUT)).on_hover_text("Open this build in coriolis.io: power, shields, jump range").clicked()
                    && let Some(url) = crate::export::coriolis_url(&loadout)
                {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                }
            });
        },
    );
    if change {
        // Another build: the search settings and the one-item search stay.
        let old = std::mem::take(st);
        *st = BuyUi { mode: Mode::Build, near: old.near, carriers: old.carriers, max_age: old.max_age, item_text: old.item_text, item: old.item, item_error: old.item_error, one_job: old.one_job, one_pending: old.one_pending, ..BuyUi::default() };
    }
}

/// One row of the shopping list: ticked to buy (its name and how many), then what it carries (an unlock, engineering)
/// and why it may not need buying.
fn need_row(ui: &mut Ui, n: &mut Need) {
    let name = if n.count > 1 { format!("{} ×{}", n.name, n.count) } else { n.name.clone() };
    let look = if n.buy { role::BODY } else { role::BODY.with_color(pal::DIM) };
    ui.checkbox(&mut n.buy, look.text(name));
    if n.unlock.is_none() && n.note.is_none() && n.engineering.is_empty() {
        return;
    }
    // Under the name, past the box: wrapped lines start there too.
    ui.add_space(space::S4 - ui.spacing().item_spacing.y);
    egui::Frame::new().inner_margin(egui::Margin { left: CHECK_INDENT as i8, ..Default::default() }).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(space::S8, space::S4);
            // Lines as tall as their text and chips, not a control's height.
            ui.spacing_mut().interact_size.y = 0.0;
            if let Some(u) = n.unlock {
                badge(ui, u.label(), pal::WARN).on_hover_text(u.explain());
            }
            if !n.engineering.is_empty() {
                let mut e = n.engineering.clone();
                e.dedup();
                badge(ui, &e.join(" · "), pal::TEXT).on_hover_text("Engineered in the build: stations sell the plain module, and engineers do the rest");
            }
            if let Some(note) = &n.note {
                ui.label(role::SECONDARY.text(note));
            }
        });
    });
}

/// Where a build comes from, before there's one: pasted, or one of the commander's ships.
fn paste_card(ui: &mut Ui, gs: &GameState, st: &mut BuyUi) {
    ui.scope(|ui| {
        // A form reads best about a line's length wide, where that leaves a clear space beside it; in a narrower
        // window the card takes the whole width rather than stop just short of the cards above it.
        if ui.available_width() >= PASTE_CAP_FROM {
            ui.set_max_width(PASTE_W);
        }
        card(ui, "Build", |ui| paste_box(ui, gs, st));
    });
}

fn paste_box(ui: &mut Ui, gs: &GameState, st: &mut BuyUi) {
    ui.add(Label::new(role::BODY.paragraph("Paste a build or pick one of your ships, and this finds the nearest stations that sell all of it: starports, outposts, settlements and fleet carriers.")).wrap());
    widgets::block_gap(ui);
    let edit = widgets::labelled(ui, "Paste a build", |ui| ui.add(TextEdit::multiline(&mut st.paste).hint_text("Paste the build here").desired_rows(4).desired_width(f32::INFINITY)));
    // A pasted build reads at once, and a paste it can't read says why.
    if edit.changed() {
        match shopping::parse_build(&st.paste) {
            Ok(b) => {
                st.load(b, "pasted".into(), gs);
                return;
            }
            Err(e) => st.error = (!st.paste.trim().is_empty()).then_some(e),
        }
    }
    ui.add(
        Label::new(role::SECONDARY.paragraph(
            "A ship build exported from EDSY (OPS › Export… › SLEF) or Coriolis (name the build, then Export › SLEF), a link from EDSY or Coriolis that opens a build, or one of your ships' builds copied on the Ships tab.",
        ))
        .wrap(),
    );
    if let Some(e) = &st.error {
        error_line(ui, e);
    }
    ui.add_space(space::S4);
    let ready = !st.paste.trim().is_empty();
    if ui.add_enabled_ui(ready, |ui| widgets::primary_button(ui, "Read build")).inner.clicked() {
        match shopping::parse_build(&st.paste) {
            Ok(b) => st.load(b, "pasted".into(), gs),
            Err(e) => st.error = Some(e),
        }
    }
    // Every ship, in the Ships tab's order; one whose modules the journal never recorded can't be picked, and says why.
    let mut mine: Vec<&Ship> = gs.fleet.ships.values().collect();
    mine.sort_by(|a, b| (Some(b.id) == gs.fleet.current_ship_id).cmp(&(Some(a.id) == gs.fleet.current_ship_id)).then(b.total_value().cmp(&a.total_value())));
    if mine.is_empty() {
        return;
    }
    widgets::divider(ui);
    let mut pick = None;
    widgets::labelled(ui, "Or start from one of your ships", |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(space::S8);
            for s in &mine {
                let known = s.loadout_json.is_some();
                let r = ship_pill(ui, known, &ship_label(s));
                if r.clicked() {
                    pick = Some(*s);
                }
                if !known {
                    r.on_disabled_hover_text(format!("No recorded build yet. {WHEN_BUILDS_ARE_RECORDED}"));
                }
            }
        });
    });
    let unknown = mine.iter().filter(|s| s.loadout_json.is_none()).count();
    if unknown > 0 {
        ui.add_space(space::S4);
        let which = match unknown {
            n if n == mine.len() => "None of your ships has a recorded build yet".to_string(),
            1 => "One of your ships has no recorded build yet, so it can't be picked".to_string(),
            n => format!("{n} of your {} ships have no recorded build yet, so they can't be picked", mine.len()),
        };
        footnote(ui, &format!("{which}. {WHEN_BUILDS_ARE_RECORDED}"));
    }
    if let Some(s) = pick {
        st.load_ship(s, gs);
    }
}

/// A ship to start from, as a pill: greyed when it has no build. (Not `add_enabled_ui` around `widgets::pill`: its child
/// Ui gets only the rest of the row, and the name then wraps a letter a line.)
fn ship_pill(ui: &mut Ui, enabled: bool, name: &str) -> Response {
    ui.add_enabled(enabled, egui::Button::new(PILL.text(name)).fill(pal::CARD_HI).corner_radius(corner::CONTROL).min_size(Vec2::new(0.0, CONTROL_H)))
}

/// A ship as a pill names it: "Wayfarer · Krait Phantom", or the type alone when it has no name of its own (or is
/// named after its type).
fn ship_label(s: &Ship) -> String {
    let name = s.name.trim();
    if name.is_empty() || name.eq_ignore_ascii_case(&s.type_name) { s.type_name.clone() } else { format!("{name} · {}", s.type_name) }
}

/// Why a ship has no build to start from.
const WHEN_BUILDS_ARE_RECORDED: &str = "The game writes a ship's modules to its journal only while you fly it (when you board it, log in in it or change its outfitting), and the journals Elite Nexus has read have none for ships you haven't flown since they begin. Fly a ship once and its build appears.";

/// The view's search, last in its filter card: Find stations, greyed (saying why) until there's something to look for,
/// and what it's doing while it searches. True when clicked.
fn find_button(ui: &mut Ui, busy: bool, ready: bool, why: &str) -> bool {
    if busy {
        widgets::busy_tall(ui, "Searching…");
        return false;
    }
    ui.add_enabled_ui(ready, |ui| widgets::action_tall(ui, "Find stations", widgets::Action::Primary)).inner.on_disabled_hover_text(why).clicked()
}

/// What a picked or typed name is: the suggestion of that name (each is offered once), else a lookup by name.
fn pick_by_name(name: &str) -> Result<shopping::Item, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("Type a ship or module first.".into());
    }
    shopping::suggest(name, 200).into_iter().find(|i| i.name().eq_ignore_ascii_case(name)).map_or_else(|| shopping::find_item(name), Ok)
}

/// Where to search from and which stations count, as fields of the view's filter card: near which system, the landing
/// pad `hull` needs (`who` lands there: "An Anaconda", "Your Kestrel Mk II"), fleet carriers, and how old a station's
/// list may be. Returns true when a setting changed (the system: once Enter is pressed).
fn search_fields(f: &mut widgets::Filters, gs: &GameState, near: &mut String, carriers: &mut bool, max_age: &mut Option<u32>, hull: &str, who: &str) -> bool {
    let mut changed = false;
    f.field("Near", "The system to search from; left empty, where you are. Press Enter to search from a system typed here.", |ui| {
        let r = ui.add(TextEdit::singleline(near).hint_text(gs.location.system.as_str()).desired_width(NEAR_W).margin(egui::Margin::symmetric(10, 6)));
        changed |= r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
    });
    f.field("Landing pad", "", |ui| {
        // A hull newer than this build's ship list is searched with any pad (Search::new), and says so.
        let (text, color, tip) = match nexus_data::ships::known_pad_size(hull) {
            Some(pad) => (pad_name(pad), pal::TEXT, format!("{who} lands on {} pads: stations without one are left out.", pad_word(pad))),
            None if hull.is_empty() => ("Any", pal::TEXT, "Elite Nexus doesn't know which ship you fly yet, so stations with any pad are listed: check a station's pads before you fly there.".to_string()),
            None => (
                "Unknown",
                pal::WARN,
                format!("This version of Elite Nexus doesn't know which landing pad the {} needs (a ship newer than it), so stations with any pad are listed: check a station's pads before you fly there.", nexus_data::ships::ship_name(hull)),
            ),
        };
        // Level with the controls beside it.
        let width = widgets::badge_size(ui, text).x;
        ui.allocate_ui_with_layout(Vec2::new(width, CONTROL_H), Layout::left_to_right(Align::Center), |ui| badge(ui, text, color)).inner.on_hover_text(tip);
    });
    f.field("Include", "", |ui| {
        changed |= widgets::chip_toggle(ui, carriers, "Fleet carriers").on_hover_text("Carriers sell what their owner stocks, and they move. Those that let only the owner's friends or squadron dock are left out.").changed();
    });
    f.field("Outfitting data no older than", "", |ui| {
        changed |= widgets::segmented(ui, max_age, &[(None, "Any age"), (Some(30), "30 days"), (Some(7), "7 days")]);
    });
    changed
}

/// Where a search starts: the system typed, else where the commander is (their coordinates when known), and its name.
fn near_ref(gs: &GameState, typed: &str) -> (Reference, String) {
    let typed = typed.trim();
    match (typed.is_empty(), gs.location.star_pos) {
        (true, Some([x, y, z])) => (Reference::Coords(Coords::new(x, y, z)), gs.location.system.clone()),
        (true, None) => (Reference::System(gs.location.system.clone()), gs.location.system.clone()),
        (false, _) => (Reference::System(typed.to_string()), typed.to_string()),
    }
}

fn a_or_an(word: &str) -> &'static str {
    if word.starts_with(['A', 'E', 'I', 'O', 'U']) { "An" } else { "A" }
}

fn pad_word(pad: char) -> &'static str {
    match pad {
        'L' => "large",
        'M' => "medium or large",
        _ => "any",
    }
}

fn pad_name(pad: char) -> &'static str {
    match pad {
        'L' => "Large",
        'M' => "Medium",
        _ => "Small",
    }
}

/// What's wrong with what was typed or pasted, under its field: `BAD_TEXT` after its icon.
fn error_line(ui: &mut Ui, text: &str) {
    ui.add(Label::new(role::SECONDARY.with_color(pal::BAD_TEXT).paragraph(format!("{} {text}", icon::WARNING_CIRCLE))).wrap());
}

/// What a search found, dimmed under a progress bar while the next one runs; before any search, what to do first
/// (`idle`: a title and a line).
/// `source`: where the stations come from, at the end of the card that shows them ([`source_note`]).
fn results(ui: &mut Ui, slot: &Slot<Found>, id: &str, idle: (&str, &str), source: &str) -> Option<FleetAction> {
    let busy = slot.busy();
    if slot.last.is_none() && !busy {
        card(ui, "", |ui| {
            empty(ui, icon::STOREFRONT, idle.0, idle.1);
            source_note(ui, source);
        });
        return None;
    }
    widgets::loading(ui, busy, "Searching Spansh…", "The nearest stations first, a page at a time", |ui| found(ui, slot, id, source))
}

/// Where Where to buy's stations come from, closed until clicked, at the end of a results card.
fn source_note(ui: &mut Ui, source: &str) {
    widgets::block_gap(ui);
    widgets::explain(ui, "fleet-buy-sources", "Where these stations come from", source);
}

/// A search's answer, or its error.
fn found(ui: &mut Ui, slot: &Slot<Found>, id: &str, source: &str) -> Option<FleetAction> {
    match &slot.last {
        Some((_, _, Err(e))) => {
            widgets::banner(ui, Tone::Danger, e, "");
            None
        }
        Some((q, from, Ok(out))) => outcome(ui, out, q, from, id, source),
        None => None,
    }
}

/// How many stations the last search lists and how long it took ("20 stations in 3.1 s"); empty before one.
fn found_count(slot: &Slot<Found>) -> String {
    let Some((_, _, Ok(out))) = &slot.last else { return String::new() };
    let n = if !out.one_stop.is_empty() {
        out.one_stop.len()
    } else if out.first.is_none() {
        0
    } else if out.second.is_some() {
        2
    } else {
        1 + out.elsewhere.iter().filter(|(_, seller)| seller.is_some()).count()
    };
    let count = if n == 1 { "1 station".to_string() } else { format!("{n} stations") };
    match slot.took {
        Some(t) => format!("{count} in {:.1} s", t.as_secs_f64()),
        None => count,
    }
}

/// The search's answer: the stations that sell everything, or the stops that cover it between them, in a panel whose
/// line says what Spansh matched and what was left out.
fn outcome(ui: &mut Ui, out: &Outcome, q: &Search, from: &str, id: &str, source: &str) -> Option<FleetAction> {
    let n = q.wanted.len();
    let all: Vec<usize> = (0..n).collect();
    let stats = stats_text(out, q);
    if !out.one_stop.is_empty() {
        let what = if n == 1 { format!("Nearest to {from} that sell {}", q.wanted[0].name) } else { format!("Nearest to {from} that sell all {n}") };
        let rows: Vec<Stop> = out.one_stop.iter().map(|o| Stop { offer: o, items: all.clone(), distance: format!("{:.1} ly", o.distance_ly) }).collect();
        return widgets::panel(ui, &what, &stats, |_| {}, |ui| {
            let action = offers_table(ui, &format!("{id}-one-stop"), &rows, q);
            arx_note(ui, &rows, q);
            source_note(ui, source);
            action
        });
    }
    let Some(first) = &out.first else {
        let what = if n == 1 { q.wanted[0].name.clone() } else { format!("any of these {n} items") };
        card(ui, "", |ui| {
            empty(ui, icon::STOREFRONT, "No station found", &format!("Spansh knows no station near {from} that sells {what}{}. Try without the data-age limit, with fleet carriers, or from another system.", pad_clause(q)));
            source_note(ui, source);
        });
        return None;
    };
    let have: Vec<usize> = all.iter().copied().filter(|&i| first.sells(i)).collect();
    let rest: Vec<usize> = all.iter().copied().filter(|&i| !first.sells(i)).collect();
    let mut rows = vec![Stop { offer: first, items: have.clone(), distance: format!("{:.1} ly", first.distance_ly) }];
    widgets::panel(ui, &format!("No station near {from} sells all {n}"), &stats, |_| {}, |ui| {
        if let Some(second) = &out.second {
            rows.push(Stop { offer: second, items: rest.clone(), distance: format!("+{:.1} ly", second.distance_ly) });
            widgets::callout(ui, Tone::Info, "Two stops:", &format!("{} sells {} of the {n}, and {}, {:.1} ly further, the rest.", first.station, have.len(), second.station, second.distance_ly), "");
            ui.add_space(space::S8);
            let action = offers_table(ui, &format!("{id}-stops"), &rows, q);
            arx_note(ui, &rows, q);
            source_note(ui, source);
            return action;
        }
        // No second stop has all the rest: the nearest seller of each piece.
        let mut nowhere = Vec::new();
        for (i, seller) in &out.elsewhere {
            match seller {
                Some(o) => rows.push(Stop { offer: o, items: vec![*i], distance: format!("{:.1} ly", o.distance_ly) }),
                None => nowhere.extend(q.wanted.get(*i).map(|w| w.name.as_str())),
            }
        }
        widgets::callout(ui, Tone::Info, &format!("{} sells {} of the {n}.", first.station, have.len()), "No one station near it sells the rest, so the rows under it are the nearest seller of each other piece.", "");
        ui.add_space(space::S8);
        let action = offers_table(ui, &format!("{id}-stops"), &rows, q);
        arx_note(ui, &rows, q);
        if !nowhere.is_empty() {
            ui.add_space(space::S8);
            widgets::callout(ui, Tone::Warn, &format!("No station Spansh knows near {from} sells:"), &format!("{}.", nowhere.join(", ")), "");
        }
        if out.not_looked_up > 0 {
            ui.add_space(space::S8);
            footnote(ui, &format!("{} more weren't looked up one by one (at most {} are).", out.not_looked_up, shopping::SINGLES));
        }
        source_note(ui, source);
        action
    })
}

/// When none of the listed stations has a credit price for the hull: new hulls are sold for ARX
/// first (early access), and FDevIDs isn't a reliable guide to when that ends.
fn arx_note(ui: &mut Ui, rows: &[Stop], q: &Search) {
    let Some(hull) = q.wanted.iter().position(|w| w.hull) else { return };
    let sellers: Vec<_> = rows.iter().filter_map(|r| r.offer.sells.iter().find(|(i, _)| *i == hull)).collect();
    if !sellers.is_empty() && sellers.iter().all(|(_, price)| price.is_none()) {
        ui.add_space(space::S8);
        widgets::callout(ui, Tone::Warn, &format!("Spansh lists no credit price for the {} at these stations:", q.wanted[hull].name), "it may still be sold for ARX only (early access), so the totals leave it out.", "");
    }
}

fn pad_clause(q: &Search) -> String {
    match q.pad {
        'L' => " with a large pad".into(),
        'M' => " with a medium or large pad".into(),
        _ => String::new(),
    }
}

/// One station in a results table: what to buy there, and its distance as shown.
struct Stop<'a> {
    offer: &'a Offer,
    items: Vec<usize>,
    distance: String,
}

/// The stations found: each name over its system (with a copy button), how far, how fresh its list is, what the row
/// costs there, and buttons to plot a route or open it on Spansh. Inside the tab's own scroll area, so the table doesn't
/// scroll by itself.
fn offers_table(ui: &mut Ui, id: &str, rows: &[Stop], q: &Search) -> Option<FleetAction> {
    let mut action = None;
    // What every station sells without a price (free bulkheads, say) is said once under the table, not on every row.
    let everywhere = rows.first().map(unpriced).filter(|u| !u.is_empty() && rows.iter().all(|r| unpriced(r) == *u));
    widgets::table(ui, id, |t| {
        t.vscroll(false)
            .column(widgets::flex_column(180.0))
            .column(Column::exact(84.0))
            .column(Column::exact(100.0))
            .column(Column::exact(100.0))
            .column(Column::exact(68.0))
            .header(44.0, |mut h| {
                h.col(|ui| widgets::th(ui, "Station"));
                h.col(|ui| widgets::right(ui, |ui| widgets::th(ui, "Distance")));
                h.col(|ui| {
                    ui.add_space(DATA_INSET);
                    widgets::th(ui, "Data");
                });
                h.col(|ui| widgets::right(ui, |ui| widgets::th(ui, "Price")));
                h.col(|_| {});
            })
            .body(|mut body| {
                for r in rows {
                    let split = r.items.len() < q.wanted.len();
                    body.row(if split { ROW_H3 } else { ROW_H }, |mut row| {
                        row.col(|ui| station_cell(ui, r, q));
                        row.col(|ui| distance_cell(ui, r));
                        row.col(|ui| {
                            // Clear of the distances, which end at the column's right edge.
                            ui.add_space(DATA_INSET);
                            let (age, dot) = data_age(r.offer.updated);
                            widgets::status_dot(ui, dot, &age).on_hover_text("When Spansh last had this station's outfitting list (the shipyard too, for a hull)");
                        });
                        row.col(|ui| price_cell(ui, r, q, everywhere.is_none()));
                        row.col(|ui| {
                            if widgets::icon_button(ui, icon::NAVIGATION_ARROW, "Plot a route there on the Navigation page").clicked() {
                                action = Some(FleetAction::PlotTo(r.offer.system.clone()));
                            }
                            if r.offer.market_id > 0 && widgets::icon_button(ui, icon::ARROW_SQUARE_OUT, "Open on Spansh: everything this station sells").clicked() {
                                ui.ctx().open_url(egui::OpenUrl::new_tab(nexus_spansh::station_url(r.offer.market_id)));
                            }
                        });
                    });
                }
            });
    });
    // A hull without a price is the ARX note's (`arx_note`).
    let names: Vec<&str> = everywhere.iter().flatten().filter_map(|&i| q.wanted.get(i)).filter(|w| !w.hull).map(|w| w.name.as_str()).collect();
    if !names.is_empty() {
        ui.add_space(space::S8);
        let them = if names.len() == 1 { "it" } else { "them" };
        footnote(ui, &format!("Spansh has no price for {} at these stations, so the totals leave {them} out.", list_or_count(&names)));
    }
    action
}

/// The items a row's total leaves out: those its station sells with no price on Spansh.
fn unpriced(r: &Stop) -> Vec<usize> {
    r.items.iter().copied().filter(|i| r.offer.sells.iter().any(|(j, p)| j == i && p.is_none())).collect()
}

/// What was left out of the stations Spansh matched, and why.
fn stats_text(out: &Outcome, q: &Search) -> String {
    let s = &out.stats;
    let mut parts = Vec::new();
    if s.not_exact > 0 {
        parts.push(format!("{} sold a different mount or another hull's bulkheads", s.not_exact));
    }
    if s.closed > 0 {
        parts.push(format!("{} carriers let only friends or their squadron dock", s.closed));
    }
    if s.no_pad > 0 {
        parts.push(format!("{} have no {} pad", s.no_pad, pad_word(q.pad)));
    }
    let matched = if s.matched >= 10_000 { "over 10,000".to_string() } else { nexus_data::names::group_digits(s.matched as i64) };
    let mut line = format!("Spansh matched {matched} stations by module name; the nearest {} were checked one by one", s.read);
    if !parts.is_empty() {
        line.push_str(&format!(": {}", parts.join(", ")));
    }
    line.push('.');
    line
}

/// The station's name over its system (with a copy button for the system), its kind as its icon, the state Spansh last
/// saw it in, and for a stop that sells only part of the list, what to buy there. A click on the name opens it on
/// Spansh.
fn station_cell(ui: &mut Ui, r: &Stop, q: &Search) {
    let o = r.offer;
    let (glyph, tip) = if o.carrier {
        (icon::ANCHOR, "Fleet carrier: its owner stocks it, and it moves")
    } else if o.planetary {
        (icon::PLANET, "Planetary port or settlement")
    } else {
        (icon::STOREFRONT, "")
    };
    let kind = o.station_type.as_deref().unwrap_or("Station");
    let mut about = if tip.is_empty() { kind.to_string() } else { format!("{kind}. {tip}") };
    if o.state.is_some() {
        about.push_str("\n\nSpansh last saw the station in this state: its services may be down");
    }
    if o.market_id > 0 {
        about.push_str("\n\nClick to open it on Spansh: everything this station sells");
    }
    let name = |ui: &mut Ui| {
        let mut cell = widgets::NameCell::new(glyph, &o.station).system(&o.system);
        if o.carrier {
            cell = cell.mono();
        }
        if let Some(state) = &o.state {
            cell = cell.tag(state, pal::WARN);
        }
        let resp = cell.show(ui).on_hover_text(about.as_str());
        if o.market_id > 0 && resp.clicked() {
            ui.ctx().open_url(egui::OpenUrl::new_tab(nexus_spansh::station_url(o.market_id)));
        }
    };
    if r.items.len() >= q.wanted.len() {
        name(ui);
        return;
    }
    // A stop for part of the list: what to buy there, under the name, the three lines centred in the row together.
    let names: Vec<&str> = r.items.iter().filter_map(|&i| q.wanted.get(i)).map(|w| w.name.as_str()).collect();
    let block = (line_h(ui, role::BODY) + line_h(ui, role::LABEL)).max(NAME_TILE) + space::S4 + line_h(ui, role::SECONDARY);
    ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), block), Layout::top_down(Align::Min), |ui| {
        ui.spacing_mut().item_spacing.y = space::S4;
        name(ui);
        egui::Frame::new().inner_margin(egui::Margin { left: NAME_INDENT as i8, ..Default::default() }).show(ui, |ui| {
            ui.add(Label::new(role::SECONDARY.with_color(pal::TEXT).text(format!("Buy {} here", list_or_count(&names)))).truncate()).on_hover_text(names.join("\n"));
        });
    });
}

/// How far the station is ("8.0 ly", "+4.2 ly" from the stop before), over how far it is from the system's arrival star.
fn distance_cell(ui: &mut Ui, r: &Stop) {
    let ls = r.offer.arrival_ls.map(|ls| format!("{} ls", nexus_data::names::group_digits(ls.round() as i64)));
    let mut lines = vec![(role::BODY.tabular(), r.distance.as_str())];
    if let Some(ls) = &ls {
        lines.push((role::SECONDARY.tabular(), ls.as_str()));
    }
    right_lines(ui, &lines);
}

/// What the row's items cost there, with how many have no price on Spansh (the total leaves them out) under it when
/// `count_unpriced` (not when every row lacks the same ones: the table says so once).
fn price_cell(ui: &mut Ui, r: &Stop, q: &Search, count_unpriced: bool) {
    let (total, unpriced) = r.offer.cost(&r.items, &q.wanted);
    let cell = if total > 0 {
        let price = short_credits(total as i64);
        let missing = format!("{unpriced} unpriced");
        let mut lines = vec![(role::BODY.semibold().tabular(), price.as_str())];
        if unpriced > 0 && count_unpriced {
            lines.push((role::SECONDARY.tabular(), missing.as_str()));
        }
        right_lines(ui, &lines)
    } else {
        right_lines(ui, &[(role::BODY.with_color(pal::DIM), "—")])
    };
    if unpriced > 0 {
        let hull = r.items.iter().any(|&i| q.wanted.get(i).is_some_and(|w| w.hull) && r.offer.sells.iter().any(|(j, p)| *j == i && p.is_none()));
        let why = if hull { " A hull without a credit price may be sold for ARX only (early access)." } else { "" };
        cell.on_hover_text(format!("{unpriced} of these have no price on Spansh, so the total leaves them out.{why}"));
    }
}

/// Lines against a table cell's right edge, the block centred in the row: a figure over what qualifies it ("8.0 ly"
/// over "1,512 ls"). The response is the block's, for a tooltip.
fn right_lines(ui: &mut Ui, lines: &[(Role, &str)]) -> Response {
    const GAP: f32 = 1.0;
    let height = lines.iter().map(|(look, _)| line_h(ui, *look)).sum::<f32>() + GAP * lines.len().saturating_sub(1) as f32;
    ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), height), Layout::top_down(Align::Max), |ui| {
        ui.spacing_mut().item_spacing.y = GAP;
        for (look, text) in lines {
            ui.add(Label::new(look.text(*text)).selectable(false));
        }
    })
    .response
}

/// A line's height in `look`, as a label lays it out.
fn line_h(ui: &Ui, look: Role) -> f32 {
    ui.ctx().fonts_mut(|f| f.row_height(&look.font()))
}

/// "the Anaconda and 4A Gimballed Multi-cannon", "these 22".
fn list_or_count(names: &[&str]) -> String {
    match names {
        [] => "nothing".into(),
        [a] => (*a).to_string(),
        [a, b] => format!("{a} and {b}"),
        [a, b, c] => format!("{a}, {b} and {c}"),
        _ => format!("these {}", names.len()),
    }
}

/// "today", "3 d ago", "5 wk ago", "7 mo ago", and the colour of its dot: green within a week, grey within a month,
/// yellow past it.
fn data_age(updated: Option<i64>) -> (String, egui::Color32) {
    let Some(t) = updated else { return ("unknown".into(), pal::FAINT) };
    let days = (nexus_journal::Timestamp::now().0 - t).max(0) / 86_400;
    let text = match days {
        0 => "today".to_string(),
        1..=13 => format!("{days} d ago"),
        14..=59 => format!("{} wk ago", days / 7),
        60..=729 => format!("{} mo ago", days / 30),
        _ => format!("{} y ago", days / 365),
    };
    let dot = if days <= 7 { pal::GOOD } else if days <= 30 { pal::GRAY } else { pal::WARN };
    (text, dot)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_words() {
        assert_eq!(list_or_count(&["Anaconda", "4A Gimballed Multi-cannon"]), "Anaconda and 4A Gimballed Multi-cannon");
        assert_eq!(list_or_count(&["a", "b", "c", "d"]), "these 4");
        assert_eq!(a_or_an("Anaconda"), "An");
        assert_eq!(a_or_an("Python"), "A");
        assert_eq!(data_age(None).0, "unknown");
        assert_eq!(data_age(Some(nexus_journal::Timestamp::now().0 - 3 * 86_400)).0, "3 d ago");
        assert_eq!(data_age(Some(nexus_journal::Timestamp::now().0 - 200 * 86_400)).0, "6 mo ago");
    }
}
