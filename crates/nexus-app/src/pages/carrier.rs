//! Fleet carrier: your own carrier and your squadron's, as the journal reports them (CarrierStats, CarrierLocation,
//! CarrierJumpRequest, CarrierTradeOrder): where it is and its jump, its money and its space, the services it runs, the
//! market orders you set on it and where it has been. Built from the redesign's cards, tables and feed rows
//! (docs/DESIGN.md › Page anatomy; `Main.dc.html`'s cards).

use crate::charts;
use crate::theme::{pal, role, space, Role};
use crate::widgets::{self, ago, duration, Figure, FeedRow, Tone, GAP};
use egui::{Color32, Label, RichText, Ui};
use egui_extras::Column;
use egui_phosphor::regular as icon;
use nexus_data::names::{group_digits, split_camel};
use nexus_journal::time::LocalDays;
use nexus_journal::Timestamp;
use nexus_model::carrier::{timing, Carrier, CarrierKind, JumpTimer};
use nexus_model::location::distance;
use nexus_model::GameState;
use std::time::Duration;

/// Where the timings come from, for the timer's tooltip.
const TIMING_SOURCES: &str = "The departure time comes from the game's journal (CarrierJumpRequest) and already includes any wait for busy servers.\n\nThe 5-minute cooldown after a jump is from Frontier's patch notes when carriers launched (update 1.43, June 2020). The journal doesn't record it, and no later change was found.\n\nThe pre-flight lockdown (3 min 20 s before departure) and the cancel cutoff (10 minutes before) come from the community wiki, not Frontier, so take them as a guide.";

/// Why a squadron carrier's jumps can be missing: the journal only has the commander's own requests.
const SQUADRON_JUMPS: &str = "The journal records only the jumps you schedule, not other squadron members': the carrier's place updates when the game next reports it (CarrierLocation), or when you're aboard as it jumps.";

/// A personal carrier holds up to 1,000 t of tritium in its tank.
pub const PERSONAL_TANK_T: f32 = 1000.0;

/// A paragraph in a card: 13 pt `DIM` on lines of 19.
const PARA: Role = Role { line: 19.0, ..role::SECONDARY };
/// A table's heading row and its one-line rows.
const ROW_H: f32 = 44.0;
/// How many of the carrier's jumps the history lists, newest first.
const HISTORY: usize = 30;
/// The history's rows in view before it scrolls inside its card: eight feed rows and two day headings.
const HISTORY_H: f32 = 8.0 * 52.0 + 2.0 * 36.0;

/// The carrier to show, of those the commander has now: the one picked, else the first.
pub fn pick(gs: &GameState, choice: CarrierKind, now: Timestamp) -> Option<CarrierKind> {
    let live = gs.carriers(now);
    live.iter().find(|(k, _)| *k == choice).or(live.first()).map(|(k, _)| *k)
}

/// The carrier's name, else its callsign, else what it is.
pub fn carrier_name(kind: CarrierKind, c: &Carrier) -> String {
    [&c.name, &c.callsign].into_iter().find(|s| !s.is_empty()).cloned().unwrap_or_else(|| kind.label().to_string())
}

/// Picks one of the carriers when the commander has both (a squadron carrier and their own).
/// Returns true when the choice changed.
pub fn carrier_switch(ui: &mut Ui, gs: &GameState, choice: &mut CarrierKind, now: Timestamp) -> bool {
    let live = gs.carriers(now);
    if live.len() < 2 {
        return false;
    }
    let labels: Vec<(CarrierKind, String)> = live.iter().map(|(k, c)| (*k, format!("{} {}", kind_icon(*k), carrier_name(*k, c)))).collect();
    let options: Vec<(CarrierKind, &str)> = labels.iter().map(|(k, l)| (*k, l.as_str())).collect();
    let mut shown = pick(gs, *choice, now).unwrap_or_default();
    let changed = crate::widgets::segmented(ui, &mut shown, &options);
    if changed {
        *choice = shown;
    }
    changed
}

/// The Fleet carrier page's section tabs, one per carrier, when the commander has both. True when the choice changed.
fn carrier_tabs(ui: &mut Ui, gs: &GameState, choice: &mut CarrierKind, now: Timestamp) -> bool {
    let live = gs.carriers(now);
    if live.len() < 2 {
        return false;
    }
    let labels: Vec<(CarrierKind, String)> = live.iter().map(|(k, c)| (*k, format!("{} {}", kind_icon(*k), carrier_name(*k, c)))).collect();
    let options: Vec<(CarrierKind, &str)> = labels.iter().map(|(k, l)| (*k, l.as_str())).collect();
    let shown = pick(gs, *choice, now).unwrap_or_default();
    match widgets::tabs(ui, shown, &options) {
        Some(k) if k != shown => {
            *choice = k;
            true
        }
        _ => false,
    }
}

fn kind_icon(kind: CarrierKind) -> &'static str {
    if kind == CarrierKind::Squadron { icon::USERS_THREE } else { icon::ANCHOR }
}

/// What the jump card says while no jump is scheduled: its heading, and what shows there and where it comes from.
pub fn jump_idle(kind: CarrierKind) -> (&'static str, &'static str) {
    if kind == CarrierKind::Squadron {
        ("No jump you scheduled", SQUADRON_JUMPS)
    } else {
        ("No jump scheduled", "Schedule a jump in the carrier management screen: the countdown, and the cooldown after the jump, show here.")
    }
}

/// The jump countdown or cooldown, for a card: its phase as a chip, the time left as the view's big figure with when it
/// departs (or can jump again) under it, where to with a copy button, and how far along it is. Repaints every second
/// while a timer runs.
pub fn jump_timer(ui: &mut Ui, kind: CarrierKind, c: &Carrier) {
    let now = Timestamp::now();
    let squadron = kind == CarrierKind::Squadron;
    let Some(t) = c.jump_timer(now) else {
        let (heading, text) = jump_idle(kind);
        widgets::badge_dot(ui, "Ready", pal::GOOD);
        ui.add_space(space::S12 - ui.spacing().item_spacing.y);
        ui.add(Label::new(role::HEADING.text(heading)).wrap());
        para(ui, text);
        return;
    };
    ui.ctx().request_repaint_after(Duration::from_secs(1));
    let left = t.left(now);
    match &t {
        JumpTimer::Countdown { to, body, departs } => {
            let lockdown = left.is_some_and(|l| l <= timing::LOCKDOWN_SECS);
            if lockdown {
                widgets::badge(ui, "Lockdown", pal::BAD);
            } else {
                widgets::badge_dot(ui, "Jump countdown", pal::WARN);
            }
            ui.add_space(space::S12 - ui.spacing().item_spacing.y);
            let big = left.map(duration).unwrap_or_else(|| "Scheduled".into());
            let detail = match (departs, left) {
                (Some(d), Some(l)) if l > timing::CANCEL_CUTOFF_SECS => {
                    format!("Departs {} · can be cancelled until about {}", local(*d), local(Timestamp(d.0 - timing::CANCEL_CUTOFF_SECS)))
                }
                (Some(d), Some(l)) if l > timing::LOCKDOWN_SECS => {
                    format!("Departs {} · too late to cancel · lockdown from about {}", local(*d), local(Timestamp(d.0 - timing::LOCKDOWN_SECS)))
                }
                (Some(d), _) => format!("Departs {} · pre-flight lockdown: pads closed, services stopped", local(*d)),
                (None, _) => "The journal didn't give a departure time.".into(),
            };
            widgets::hero(ui, &big, &detail, None).on_hover_text(TIMING_SOURCES);
            widgets::block_gap(ui);
            destination(ui, "To", to, body.as_deref());
            if squadron {
                para(ui, "You scheduled this jump: it's in your journal.");
            }
            if let (Some(d), Some(p)) = (departs, &c.pending_jump) {
                widgets::block_gap(ui);
                let total = (d.0 - p.requested.0).max(1) as f32;
                widgets::bar(ui, (now.0 - p.requested.0) as f32 / total, if lockdown { pal::BAD } else { widgets::neutral() }, 6.0, None);
            }
        }
        JumpTimer::Cooldown { at, body, ready, estimated } => {
            widgets::badge_dot(ui, "Cooldown", pal::CYAN);
            ui.add_space(space::S12 - ui.spacing().item_spacing.y);
            let big = left.map(duration).unwrap_or_default();
            let big = if *estimated { format!("≈ {big}") } else { big };
            widgets::hero(ui, &big, &format!("Can jump again from about {}", local(*ready)), None).on_hover_text(TIMING_SOURCES);
            widgets::block_gap(ui);
            destination(ui, "At", at, body.as_deref());
            if *estimated {
                para(ui, "Counted from the departure: the journal records the arrival only when you're aboard, so the cooldown ends a little later, by however long the jump took.");
            }
            widgets::block_gap(ui);
            widgets::bar(ui, 1.0 - left.unwrap_or(0) as f32 / timing::COOLDOWN_SECS as f32, widgets::neutral(), 6.0, None);
        }
    }
}

/// One line for compact places (the Dashboard): the timer's phase and time left.
pub fn jump_timer_line(c: &Carrier, now: Timestamp) -> Option<(String, Color32)> {
    let t = c.jump_timer(now)?;
    let left = t.left(now);
    Some(match &t {
        JumpTimer::Countdown { to, .. } => match left {
            Some(l) if l <= timing::LOCKDOWN_SECS => (format!("{} Jumping to {to} in {} (lockdown)", icon::ARROW_FAT_RIGHT, duration(l)), pal::BAD),
            Some(l) => (format!("{} Jumping to {to} in {}", icon::ARROW_FAT_RIGHT, duration(l)), pal::WARN),
            None => (format!("{} Jump to {to} scheduled", icon::ARROW_FAT_RIGHT), pal::WARN),
        },
        JumpTimer::Cooldown { at, estimated, .. } => {
            let approx = if *estimated { "≈ " } else { "" };
            (format!("{} Cooldown in {at}: can jump again in {approx}{}", icon::TIMER, duration(left.unwrap_or(0))), pal::CYAN)
        }
    })
}

/// A decommission under way, for compact places: when the carrier is scrapped.
pub fn decommission_line(c: &Carrier) -> Option<String> {
    match c.decommission {
        Some(d) => Some(format!("{} Decommissioning: scrapped {} unless cancelled", icon::WARNING, date(d.scrap_time))),
        None => c.pending_decommission.then(|| format!("{} Decommission pending", icon::WARNING)),
    }
}

/// Where a jump goes (or where the carrier waits out its cooldown): `label` in `DIM`, the system in SemiBold with its
/// copy button, and the body after it.
fn destination(ui: &mut Ui, label: &str, system: &str, body: Option<&str>) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = space::S8;
        ui.label(role::BODY.with_color(pal::DIM).text(label));
        widgets::system_name(ui, system, role::BODY.semibold());
        if let Some(b) = body.filter(|b| !b.is_empty() && !b.eq_ignore_ascii_case(system)) {
            ui.add(Label::new(role::SECONDARY.text(b)).truncate());
        }
    });
}

fn para(ui: &mut Ui, text: &str) {
    ui.add(Label::new(PARA.paragraph(text)).wrap());
}

fn local(t: Timestamp) -> String {
    t.to_local_string("%H:%M:%S")
}

fn date(t: Timestamp) -> String {
    t.to_local_string("%d %b %Y %H:%M")
}

/// The commander's own carrier was scrapped: say so, and what it paid back. `alone`: no other carrier to show.
fn scrapped(ui: &mut Ui, c: &Carrier, alone: bool) {
    let name = carrier_name(CarrierKind::Personal, c);
    let callsign = if c.callsign.is_empty() || c.callsign == name { String::new() } else { format!(" ({})", c.callsign) };
    let (when, refund) = c.decommission.map(|d| (date(d.scrap_time), widgets::short_credits(d.refund))).unwrap_or_default();
    let text = format!("Your fleet carrier {name}{callsign} was decommissioned on {when}, with a refund of {refund}.");
    if alone {
        widgets::empty(
            ui,
            icon::ANCHOR,
            "Fleet carrier decommissioned",
            &format!("{text} If your squadron has a carrier, it shows here once the game writes its data: open its carrier management screen."),
        );
    } else {
        // News: closable for good, for this carrier (another one's decommissioning would be news again).
        widgets::info_banner(ui, &format!("carrier.decommissioned.{}", c.callsign), "Fleet carrier decommissioned.", &text, GAP);
    }
}

/// What the Fleet carrier page asks of the Navigation page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CarrierAction {
    /// A route for the ship to this system.
    RouteShipTo(String),
    /// Navigation's fleet carrier planner, to plan the carrier's jumps (its form is at the top).
    Plan,
    /// Navigation's fleet carrier planner scrolled down to the nearest Fleet Carrier Administration.
    Administration,
}

/// Returns true when the carrier picked changed (it's kept in the settings), and what was asked of Navigation.
pub fn show(ui: &mut Ui, gs: &GameState, choice: &mut CarrierKind) -> (bool, Option<CarrierAction>) {
    let now = Timestamp::now();
    let live = gs.carriers(now);
    let gone = gs.carrier.owned() && gs.carrier.decommissioned(now);
    if gone {
        scrapped(ui, &gs.carrier, live.is_empty());
    }
    let Some(kind) = pick(gs, *choice, now) else {
        if !gone {
            widgets::empty(
                ui,
                icon::ANCHOR,
                "No fleet carrier",
                "Carrier data appears when the game writes CarrierStats: open the carrier management screen. That goes for your squadron's carrier too.",
            );
        }
        return (false, None);
    };
    let changed = carrier_tabs(ui, gs, choice, now);
    if live.len() > 1 {
        widgets::page_gap(ui);
    }
    let action = carrier_view(ui, gs, kind, gs.carrier_of(kind), now);
    (changed, action)
}

fn carrier_view(ui: &mut Ui, gs: &GameState, kind: CarrierKind, c: &Carrier, now: Timestamp) -> Option<CarrierAction> {
    let stats = !c.stats_updated.is_zero();
    let mut action = None;
    widgets::cards(ui, 2, 400.0, |col| {
        col.add(|ui| carrier_card(ui, gs, kind, c, &mut action));
        col.add(|ui| {
            widgets::card(ui, "Jump", |ui| {
                jump_timer(ui, kind, c);
                widgets::block_gap(ui);
                if widgets::card_footer(ui, "Spansh plans the route, on Navigation.", "Plan jumps") {
                    action = Some(CarrierAction::Plan);
                }
            });
        });
    });
    widgets::page_gap(ui);
    if !stats {
        widgets::empty(
            ui,
            icon::GAUGE,
            "No carrier management data yet",
            "Tritium, finances, capacity and services come from CarrierStats, which the game writes when you open the carrier management screen.",
        );
        return action;
    }
    // Finance's figure row holds three figures and has room for a fourth (how long the balance covers the upkeep); a
    // panel of the carrier's cargo can pair with the jump history below, as a row of two.
    widgets::cards(ui, 2, 400.0, |col| {
        col.add(|ui| finance_card(ui, c));
        col.add(|ui| space_panel(ui, c));
    });
    widgets::page_gap(ui);
    widgets::cards(ui, 2, 460.0, |col| {
        col.add(|ui| orders_panel(ui, kind, c));
        col.add(|ui| services_panel(ui, c));
    });
    widgets::page_gap(ui);
    history_panel(ui, kind, c, now);
    action
}

/// The carrier itself: its name and callsign, where it is (with a copy button) against where you are, its settings as
/// chips, what it carries, and the way to it.
fn carrier_card(ui: &mut Ui, gs: &GameState, kind: CarrierKind, c: &Carrier, action: &mut Option<CarrierAction>) {
    let squadron = kind == CarrierKind::Squadron;
    let name = carrier_name(kind, c);
    widgets::card_with(
        ui,
        kind.label(),
        |ui| {
            if !c.callsign.is_empty() && c.callsign != name {
                widgets::badge_mono(ui, &c.callsign);
            }
        },
        |ui| {
            // Before carrier management names it, the name is what it is, which the card's title already says.
            let named = name != kind.label();
            if named {
                ui.add(Label::new(role::HEADING.text(&name)).wrap());
            }
            match &c.system {
                Some(sys) => {
                    if named {
                        ui.add_space(space::S4 - ui.spacing().item_spacing.y + 2.0);
                    }
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = space::S8;
                        ui.label(role::PANEL_TITLE.with_color(pal::DIM).text(icon::MAP_PIN));
                        widgets::system_name(ui, sys, role::PANEL_TITLE);
                    });
                    para(ui, &whereabouts(gs, kind, c, sys));
                }
                None => para(ui, "Where it is isn't in your journal yet: the game reports it when you log in, and after the carrier jumps."),
            }
            // Its settings, as chips: neutral unless the colour means something.
            let squadron_name = gs.cmdr.squadron.as_ref().filter(|_| squadron).map(|sq| format!("{} {}", icon::USERS_THREE, sq.name));
            let docking = (!c.docking_access.is_empty()).then(|| format!("Docking: {}", docking_words(&c.docking_access)));
            let decommissioning = c.pending_decommission || c.decommission.is_some();
            if squadron_name.is_some() || docking.is_some() || c.allow_notorious || decommissioning {
                widgets::block_gap(ui);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
                    if let Some(s) = &squadron_name {
                        widgets::badge(ui, s, pal::TEXT);
                    }
                    if let Some(d) = &docking {
                        widgets::badge(ui, d, pal::TEXT).on_hover_text("Who may dock, as set in carrier management");
                    }
                    if c.allow_notorious {
                        widgets::badge(ui, "Notorious allowed", pal::WARN).on_hover_text("Commanders with a notorious reputation may dock");
                    }
                    if decommissioning {
                        widgets::badge(ui, "Decommissioning", pal::BAD);
                    }
                });
            }
            match c.decommission {
                Some(d) => {
                    widgets::block_gap(ui);
                    let detail = format!("It's scrapped on {} unless the decommission is cancelled first; the refund is {}.", date(d.scrap_time), widgets::short_credits(d.refund));
                    widgets::callout(ui, Tone::Danger, "Decommissioning.", &detail, "");
                }
                None if c.pending_decommission => {
                    widgets::block_gap(ui);
                    widgets::callout(ui, Tone::Warn, "Decommission pending.", "Carrier management reported a decommission, but the journal didn't record when it completes.", "");
                }
                None => {}
            }
            // What the carrier planner plans with.
            if !c.stats_updated.is_zero() {
                widgets::block_gap(ui);
                let tritium = format!("{} t", group_digits(c.fuel));
                let cargo = format!("{} t", group_digits(c.space.cargo));
                let range = format!("{:.0} ly", c.jump_range_curr);
                let tank = format!("Of the {} t its tank holds", group_digits(PERSONAL_TANK_T as i64));
                let range_tip = format!("With the cargo and tritium it holds now, as carrier management showed it; {:.0} ly at most", c.jump_range_max);
                let mut tritium_figure = Figure::new(&tritium, "Tritium in the tank").zero(c.fuel <= 0);
                if !squadron {
                    tritium_figure = tritium_figure.tip(&tank);
                }
                widgets::figure_row(
                    ui,
                    &[tritium_figure, Figure::new(&cargo, "Cargo").zero(c.space.cargo <= 0), Figure::new(&range, "Jump range now").zero(c.jump_range_curr <= 0.0).tip(&range_tip)],
                );
            }
            // Getting back to it, or to where carriers are administered.
            widgets::block_gap(ui);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(space::S8, space::S8);
                if let Some(sys) = &c.system {
                    let here = c.system_address.map_or(sys.eq_ignore_ascii_case(&gs.location.system), |a| a == gs.location.system_address);
                    if !here
                        && widgets::primary_button(ui, &format!("{} Route my ship here", icon::NAVIGATION_ARROW))
                            .on_hover_text(format!("Navigation plots a route from {} to {sys} for your ship: every jump with the exact plotter, or with Neutron while your ship's loadout isn't known.", gs.location.system))
                            .clicked()
                    {
                        *action = Some(CarrierAction::RouteShipTo(sys.clone()));
                    }
                }
                if widgets::button(ui, &format!("{} Nearest carrier administration", icon::BUILDINGS))
                    .on_hover_text("Navigation › Fleet carrier lists the stations with Fleet Carrier Administration nearest the carrier or you, with a route there.")
                    .clicked()
                {
                    *action = Some(CarrierAction::Administration);
                }
            });
            widgets::block_gap(ui);
            let seen = if c.stats_updated.is_zero() {
                String::new()
            } else if squadron {
                format!("From carrier management, {}. Changes other members make show the next time you open it.", ago(c.stats_updated))
            } else {
                format!("From carrier management, {}.", ago(c.stats_updated))
            };
            widgets::card_bottom(ui, |ui| ui.add(Label::new(role::SECONDARY.paragraph(&seen)).wrap()));
        },
    );
}

/// Where the carrier is against where you are, and how sure that is: "8.2 ly from you (you're in Tamsin's Drift). Last
/// known position, 3h ago."
fn whereabouts(gs: &GameState, kind: CarrierKind, c: &Carrier, sys: &str) -> String {
    let here = c.system_address.map_or(sys.eq_ignore_ascii_case(&gs.location.system), |a| a == gs.location.system_address);
    let away = c.system_address.and_then(|a| system_pos(gs, a)).zip(gs.location.star_pos).map(|(a, b)| distance(a, b));
    let known = if c.located.is_zero() { String::new() } else { format!(" Last known position, {}.", ago(c.located)) };
    let others = if kind == CarrierKind::Squadron { " Other members may have moved it since: its place updates when the game next reports it." } else { "" };
    let you = &gs.location.system;
    let line = match (here, away) {
        (true, _) => format!("You're in {sys} too.{known}{others}"),
        (false, Some(d)) if !you.is_empty() => format!("{} ly from you (you're in {you}).{known}{others}", widgets::grouped(d, 1)),
        (false, _) if !you.is_empty() => format!("You're in {you}.{known}{others}"),
        (false, _) => format!("{known}{others}"),
    };
    line.trim().to_string()
}

/// A system's position, from your travels or your scans.
fn system_pos(gs: &GameState, address: u64) -> Option<[f64; 3]> {
    gs.history.visited.get(&address).and_then(|v| v.pos).or_else(|| gs.exploration.systems.get(&address).and_then(|s| s.star_pos))
}

/// Who may dock, as carrier management words it.
fn docking_words(access: &str) -> String {
    match access {
        "all" => "everyone".into(),
        "none" => "no one".into(),
        "friends" => "friends".into(),
        "squadron" => "squadron".into(),
        "squadronfriends" => "squadron and friends".into(),
        other => split_camel(other),
    }
}

/// The carrier's money: its balance, what's free to spend and what's held back, its tariffs, and what the journal
/// doesn't say.
fn finance_card(ui: &mut Ui, c: &Carrier) {
    let f = &c.finance;
    widgets::card(ui, "Finance", |ui| {
        let balance = widgets::short_credits(f.carrier_balance);
        let available = widgets::short_credits(f.available_balance);
        let reserved = widgets::short_credits(f.reserve_balance);
        let (balance_tip, available_tip, reserved_tip) = (widgets::credits(f.carrier_balance), widgets::credits(f.available_balance), widgets::credits(f.reserve_balance));
        widgets::figure_row(
            ui,
            &[
                Figure::new(&balance, "Balance").zero(f.carrier_balance == 0).tip(&balance_tip),
                Figure::new(&available, "Available").zero(f.available_balance == 0).tip(&available_tip),
                Figure::new(&reserved, "Reserved").zero(f.reserve_balance == 0).tip(&reserved_tip),
            ],
        );
        if let Some(p) = f.reserve_percent {
            widgets::block_gap(ui);
            widgets::kv_list(ui, [("Reserve", RichText::new(format!("{p:.0}% of the balance")))]);
        }
        let rates = tariffs(c);
        if !rates.is_empty() {
            widgets::block_gap(ui);
            ui.label(role::LABEL.text("Tariffs"));
            ui.add_space(space::S8);
            widgets::facts(ui, rates.iter().map(|(name, rate)| (*name, RichText::new(rate))));
        }
        widgets::block_gap(ui);
        widgets::card_bottom(ui, |ui| widgets::footnote(ui, "The journal doesn't record the carrier's upkeep: carrier management's finance screen shows it."));
    });
}

/// The tariffs set on the carrier's services, as carrier management reported them: ("Refuel", "0%").
fn tariffs(c: &Carrier) -> Vec<(&'static str, String)> {
    let f = &c.finance;
    [
        ("Refuel", f.tax_rate_refuel),
        ("Repair", f.tax_rate_repair),
        ("Rearm", f.tax_rate_rearm),
        ("Outfitting", f.tax_rate_outfitting),
        ("Shipyard", f.tax_rate_shipyard),
        ("Pioneer supplies", f.tax_rate_pioneersupplies),
    ]
    .into_iter()
    .filter_map(|(name, rate)| rate.map(|r| (name, format!("{r:.0}%"))))
    .collect()
}

/// What the carrier's space holds, as parts of its capacity.
fn space_panel(ui: &mut Ui, c: &Carrier) {
    let s = &c.space;
    let total = s.total_capacity.max(1) as f64;
    let note = format!("{} t in all", group_digits(s.total_capacity));
    widgets::panel(ui, "Space", &note, |_| {}, |ui| {
        let rows: Vec<charts::ShareRow> = [
            ("Cargo", s.cargo),
            ("Reserved for orders", s.cargo_space_reserved),
            ("Crew", s.crew),
            ("Ship packs", s.ship_packs),
            ("Module packs", s.module_packs),
            ("Free", s.free_space),
        ]
        .into_iter()
        .filter(|(_, v)| *v > 0)
        .map(|(name, v)| {
            let share = charts::share_text(v as f64, total);
            charts::ShareRow { name: name.into(), value: v as f64, amount: format!("{} t", group_digits(v)), detail: format!("{} t · {share}", group_digits(v)), share }
        })
        .collect();
        if rows.is_empty() {
            ui.label(role::SECONDARY.text("Carrier management reported no space in use."));
        } else {
            charts::share_list(ui, "carrier-space", &rows);
        }
    });
}

/// The market orders the commander set on the carrier, as a table.
fn orders_panel(ui: &mut Ui, kind: CarrierKind, c: &Carrier) {
    let squadron = kind == CarrierKind::Squadron;
    let n = c.trade_orders.len();
    let note = match n {
        0 => "None in your journal".to_string(),
        1 => "1 order, as you set it".to_string(),
        n => format!("{n} orders, as you set them"),
    };
    widgets::panel(ui, "Market orders", &note, |_| {}, |ui| {
        if n == 0 {
            ui.label(role::SECONDARY.text(if squadron { "No orders you set." } else { "No orders recorded." }));
        } else {
            widgets::table(ui, "carrier-orders", |t| {
                t.vscroll(false)
                    .column(widgets::flex_column(130.0))
                    .column(Column::exact(88.0))
                    .column(Column::exact(84.0))
                    .column(Column::exact(104.0))
                    .column(Column::exact(80.0))
                    .header(ROW_H, |mut h| {
                        h.col(|ui| widgets::th(ui, "Commodity"));
                        h.col(|ui| widgets::th(ui, "Order"));
                        h.col(|ui| widgets::right(ui, |ui| widgets::th(ui, "Amount")));
                        h.col(|ui| widgets::right(ui, |ui| widgets::th(ui, "Price")));
                        h.col(|ui| widgets::right(ui, |ui| widgets::th(ui, "Set")));
                    })
                    .body(|mut body| {
                        for o in c.trade_orders.values() {
                            body.row(ROW_H, |mut row| {
                                row.col(|ui| {
                                    // The black market under the name, so the name keeps the column's width.
                                    if o.black_market {
                                        ui.vertical(|ui| {
                                            ui.spacing_mut().item_spacing.y = 2.0;
                                            ui.add(Label::new(role::BODY.text(&o.commodity)).truncate());
                                            ui.label(role::LABEL.text("Black market"));
                                        });
                                    } else {
                                        ui.add(Label::new(role::BODY.text(&o.commodity)).truncate());
                                    }
                                });
                                let (order, amount) = match (o.purchase, o.sale) {
                                    (Some(p), _) => ("Buying", Some(p)),
                                    (None, Some(s)) => ("Selling", Some(s)),
                                    (None, None) => ("", None),
                                };
                                row.col(|ui| {
                                    if !order.is_empty() {
                                        widgets::badge(ui, order, pal::TEXT);
                                    }
                                });
                                row.col(|ui| {
                                    widgets::td_num(ui, amount.map(|a| format!("{} t", group_digits(a))).unwrap_or_default());
                                });
                                row.col(|ui| {
                                    widgets::right(ui, |ui| ui.label(role::BODY.semibold().tabular().text(o.price.map(widgets::credits).unwrap_or_default())));
                                });
                                row.col(|ui| {
                                    widgets::right(ui, |ui| ui.label(role::SECONDARY.tabular().text(ago(o.updated))));
                                });
                            });
                        }
                    });
            });
        }
        widgets::block_gap(ui);
        widgets::card_bottom(ui, |ui| {
            if squadron {
                widgets::footnote(ui, "Only orders you set are in your journal; other members' aren't.");
            }
            if n > 0 {
                widgets::footnote(ui, "Orders as you set them. The journal doesn't record what other commanders buy or sell, so what's already filled doesn't show here.");
            }
        });
    });
}

/// The services the carrier runs, their state and their crew, as a table.
fn services_panel(ui: &mut Ui, c: &Carrier) {
    let running = c.crew.iter().filter(|m| m.activated && m.enabled != Some(false)).count();
    let note = if c.crew.is_empty() { "None in carrier management's data".to_string() } else { format!("{running} of {} running", c.crew.len()) };
    widgets::panel(ui, "Services", &note, |_| {}, |ui| {
        if c.crew.is_empty() {
            ui.label(role::SECONDARY.text("No services recorded."));
            return;
        }
        widgets::table(ui, "carrier-services", |t| {
            t.vscroll(false)
                .column(widgets::flex_column(140.0))
                .column(Column::exact(120.0))
                .column(Column::exact(140.0).clip(true))
                .header(ROW_H, |mut h| {
                    h.col(|ui| widgets::th(ui, "Service"));
                    h.col(|ui| widgets::th(ui, "State"));
                    h.col(|ui| widgets::th(ui, "Crew"));
                })
                .body(|mut body| {
                    for m in &c.crew {
                        body.row(ROW_H, |mut row| {
                            row.col(|ui| {
                                ui.add(Label::new(role::BODY.text(split_camel(&m.crew_role))).truncate());
                            });
                            row.col(|ui| {
                                let (word, dot) = if !m.activated {
                                    ("Inactive", pal::GRAY)
                                } else if m.enabled == Some(false) {
                                    ("Suspended", pal::WARN)
                                } else {
                                    ("Active", pal::GOOD)
                                };
                                widgets::status_dot(ui, dot, word);
                            });
                            row.col(|ui| {
                                ui.add(Label::new(role::SECONDARY.text(m.crew_name.clone().unwrap_or_default())).truncate());
                            });
                        });
                    }
                });
        });
    });
}

/// Where the carrier has been, newest first, as feed rows under each day's name.
fn history_panel(ui: &mut Ui, kind: CarrierKind, c: &Carrier, now: Timestamp) {
    let squadron = kind == CarrierKind::Squadron;
    let n = c.jumps.len();
    let note = match n {
        0 => "None in your journal yet".to_string(),
        1 => "1 jump in your journal".to_string(),
        n if n > HISTORY => format!("{} jumps in your journal; the last {HISTORY} here, newest first", group_digits(n as i64)),
        n => format!("{n} jumps in your journal, newest first"),
    };
    widgets::panel(ui, "Jump history", &note, |_| {}, |ui| {
        if n == 0 {
            ui.label(role::SECONDARY.text("No jumps recorded yet."));
        } else {
            widgets::capped_list(ui, "carrier-jumps", HISTORY_H, |ui| {
                let mut days = LocalDays::default();
                let today = days.day(now);
                let mut last = None;
                // Each row is 52 high with its hairline on top: no space between them.
                ui.spacing_mut().item_spacing.y = 0.0;
                for j in c.jumps.iter().rev().take(HISTORY) {
                    let day = days.day(j.ts);
                    if last != Some(day) {
                        if last.is_some() {
                            ui.add_space(space::S12);
                        }
                        let label = match today - day {
                            0 => "Today".to_string(),
                            1 => "Yesterday".to_string(),
                            _ => LocalDays::label(day, "%A %-d %B"),
                        };
                        ui.label(role::LABEL.text(label));
                        ui.add_space(space::S8);
                    }
                    last = Some(day);
                    let time = j.ts.to_local_string("%H:%M");
                    let tip = j.ts.to_local_string("%A %-d %B %Y, %H:%M");
                    let body = j.body.as_deref().filter(|b| !b.eq_ignore_ascii_case(&j.system)).unwrap_or("");
                    FeedRow::new(&time, kind_icon(kind), "Jumped to").system(&j.system).meta(body).time_tip(&tip).show(ui);
                }
            });
        }
        if squadron {
            widgets::block_gap(ui);
            widgets::footnote(ui, "Jumps seen in your journal: ones you scheduled or rode along, and moves the game reported.");
        }
    });
}
