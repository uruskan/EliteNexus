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
use nexus_model::carrier::{correction_time, timing, upkeep, Carrier, CarrierKind, HoldCorrection, HoldLine, JumpTimer};
use nexus_model::location::distance;
use nexus_model::GameState;
use std::collections::BTreeMap;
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
const ROW_H: f32 = 31.0;
/// Two-line rows (e.g. a commodity with a "Black market", "Set by you" or "May be more" subtitle).
const TWO_LINE_ROW_H: f32 = 42.0;
/// Tallest inner scroll viewport for the Market orders and Cargo tables (about 14 rows), so a busy carrier's orders
/// never bury the panels below them (Forum #142).
const ORDERS_HOLD_H: f32 = 14.0 * ROW_H;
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

/// Returns true when the carrier picked or a correction to its hold changed (both are kept in the settings), and what
/// was asked of Navigation.
pub fn show(ui: &mut Ui, gs: &GameState, choice: &mut CarrierKind, holds: &mut BTreeMap<u64, HoldCorrection>) -> (bool, Option<CarrierAction>) {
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
    if ui.data_mut(|d| d.remove_temp::<bool>(egui::Id::new(SHOT_TOP))).is_some() {
        ui.scroll_to_cursor(Some(egui::Align::TOP));
    }
    let mut changed = carrier_tabs(ui, gs, choice, now);
    if live.len() > 1 {
        widgets::page_gap(ui);
    }
    let c = gs.carrier_of(kind);
    let mut fix = c.id.and_then(|id| holds.get(&id)).cloned().unwrap_or_default();
    let action = carrier_view(ui, gs, kind, c, &mut fix, now);
    if let Some(id) = c.id
        && holds.get(&id).cloned().unwrap_or_default() != fix
    {
        if fix.is_empty() {
            holds.remove(&id);
        } else {
            holds.insert(id, fix);
        }
        changed = true;
    }
    (changed, action)
}

fn carrier_view(ui: &mut Ui, gs: &GameState, kind: CarrierKind, c: &Carrier, fix: &mut HoldCorrection, now: Timestamp) -> Option<CarrierAction> {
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
    widgets::cards(ui, 2, 400.0, |col| {
        col.add(|ui| finance_card(ui, kind, c));
        col.add(|ui| space_panel(ui, c));
    });
    widgets::page_gap(ui);
    widgets::cards(ui, 2, 460.0, |col| {
        col.add(|ui| orders_panel(ui, kind, c));
        col.add(|ui| cargo_panel(ui, kind, c, fix, correction_time(gs.last_event, now)));
    });
    widgets::page_gap(ui);
    widgets::cards(ui, 2, 460.0, |col| {
        col.add(|ui| services_panel(ui, c));
        col.add(|ui| history_panel(ui, kind, c, now));
    });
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
                let mut tritium_figure = Figure::new(&tritium, "Tritium in the tank").color(pal::CYAN).zero(c.fuel <= 0);
                if !squadron {
                    tritium_figure = tritium_figure.tip(&tank);
                }
                widgets::figure_row(
                    ui,
                    &[
                        tritium_figure,
                        Figure::new(&cargo, "Cargo").color(pal::GOLD).zero(c.space.cargo <= 0),
                        Figure::new(&range, "Jump range now").color(pal::GOOD).zero(c.jump_range_curr <= 0.0).tip(&range_tip),
                    ],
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

/// How many weeks of upkeep the balance pays for, for the Finance card: the figure ("≈ 96 weeks", "≥ 80 weeks" with a
/// suspended service, "—" when it can't be worked out) and its tooltip, which says how the upkeep is known. None for a
/// squadron carrier, whose core cost isn't confirmed.
fn covered_for(kind: CarrierKind, c: &Carrier) -> Option<(String, String)> {
    if kind == CarrierKind::Squadron {
        return None;
    }
    let u = c.upkeep()?;
    let balance = c.finance.carrier_balance;
    if !u.unknown.is_empty() {
        let names: Vec<String> = u.unknown.iter().map(|r| split_camel(r)).collect();
        let tip = format!("Elite Nexus has no weekly rate for {}, so it can't work out the upkeep. Carrier management's finance screen shows it.", names.join(", "));
        return Some(("—".into(), tip));
    }
    let weeks = u.weeks(balance)?;
    let services: Vec<String> = c
        .crew
        .iter()
        .filter(|m| m.activated)
        .filter_map(|m| upkeep::active(&m.crew_role).filter(|v| *v > 0).map(|v| format!("{} {}", split_camel(&m.crew_role), widgets::short_credits(v))))
        .collect();
    let parts = if services.is_empty() { String::new() } else { format!(" + {}", services.join(", ")) };
    let years = if weeks >= 104.0 { format!(", about {:.0} years", weeks / 52.0) } else { String::new() };
    let mut tip = format!(
        "The balance, {}, pays the upkeep for {:.1} weeks{years}.\n\nThe journal doesn't record the upkeep: Elite Nexus estimates it from the services carrier management reported, at the weekly costs Frontier's own carrier data showed in 2025 and 2026 (shipyard and outfitting in one sample only): {} for the carrier{parts}, {} a week in all.\n\nAn estimate: the balance is as the game last reported it ({}), each jump adds {} to that week's bill, and a service switched on or off mid-week is billed for the hours it ran. The weekly bills paid since aren't in the journal either, so the figure stays as it is until the game reports the balance again.",
        widgets::credits(balance),
        weeks,
        widgets::short_credits(upkeep::CORE),
        widgets::credits(u.weekly),
        ago(c.finance_at),
        widgets::credits(upkeep::JUMP),
    );
    let sign = if u.suspended.is_empty() {
        "≈"
    } else {
        let names: Vec<String> = u.suspended.iter().map(|r| split_camel(r)).collect();
        tip.push_str(&format!(
            "\n\nSuspended: {}. A suspended service may cost less, but Frontier's data doesn't confirm it, so it's counted at its full rate: before jumps, the balance lasts at least this long.",
            names.join(", ")
        ));
        "≥"
    };
    if balance < 0 {
        tip = tip.replacen(&format!("pays the upkeep for {weeks:.1} weeks"), "is below zero: the carrier is in debt and the balance covers no upkeep", 1);
    }
    Some((covered_label(sign, weeks, balance), tip))
}

/// The Covered for figure: "In debt" below a zero balance, "< 1 week" under a week, else whole weeks after `sign`.
fn covered_label(sign: &str, weeks: f64, balance: i64) -> String {
    if balance < 0 {
        return "In debt".into();
    }
    if weeks < 1.0 {
        return "< 1 week".into();
    }
    let whole = weeks.floor() as i64;
    let unit = if whole == 1 { "week" } else { "weeks" };
    format!("{sign} {} {unit}", group_digits(whole))
}

/// The carrier's money: its balance, what's free to spend and what's held back, how long the balance covers the
/// upkeep, its tariffs, and what the journal doesn't say.
fn finance_card(ui: &mut Ui, kind: CarrierKind, c: &Carrier) {
    let f = &c.finance;
    widgets::card(ui, "Finance", |ui| {
        let balance = widgets::short_credits(f.carrier_balance);
        let available = widgets::short_credits(f.available_balance);
        let reserved = widgets::short_credits(f.reserve_balance);
        let (balance_tip, available_tip, reserved_tip) = (widgets::credits(f.carrier_balance), widgets::credits(f.available_balance), widgets::credits(f.reserve_balance));
        let covered = covered_for(kind, c);
        let mut figures = vec![
            Figure::new(&balance, "Balance").color(pal::GOLD).zero(f.carrier_balance == 0).tip(&balance_tip),
            Figure::new(&available, "Available").color(pal::GOOD).zero(f.available_balance == 0).tip(&available_tip),
            Figure::new(&reserved, "Reserved").zero(f.reserve_balance == 0).tip(&reserved_tip),
        ];
        if let Some((value, tip)) = &covered {
            let col = if f.carrier_balance < 0 { pal::BAD_TEXT } else { pal::CYAN };
            figures.push(Figure::new(value, "Covered for").color(col).tip(tip));
        }
        widgets::figure_row(ui, &figures);
        if let Some(p) = f.reserve_percent {
            widgets::block_gap(ui);
            widgets::kv_list(ui, [("Reserve", RichText::new(format!("{p:.0}\u{a0}% of the balance")))]);
        }
        let rates = tariffs(c);
        if !rates.is_empty() {
            widgets::block_gap(ui);
            ui.label(role::LABEL.text("Tariffs"));
            ui.add_space(space::S8);
            widgets::facts(ui, rates.iter().map(|(name, rate)| (*name, RichText::new(rate))));
        }
        widgets::block_gap(ui);
        let foot = if covered.is_some() {
            "The journal doesn't record the upkeep: Covered for estimates it from the services running (hover it). Carrier management's finance screen shows the bill itself."
        } else {
            "The journal doesn't record the carrier's upkeep: carrier management's finance screen shows it."
        };
        widgets::card_bottom(ui, |ui| widgets::footnote(ui, foot));
    });
}

/// The tariffs set on the carrier's services, as carrier management reported them: ("Refuel", "0 %").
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
    .filter_map(|(name, rate)| rate.map(|r| (name, format!("{r:.0}\u{a0}%"))))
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
        // Said once, by the panel's own line under it.
        0 => "From your journals".to_string(),
        1 => "1 order, as you set it".to_string(),
        n => format!("{n} orders, as you set them"),
    };
    widgets::panel(ui, "Market orders", &note, |_| {}, |ui| {
        if n == 0 {
            ui.label(role::SECONDARY.text(if squadron { "No orders you set." } else { "No orders recorded." }));
        } else {
            widgets::capped_list(ui, "carrier-orders-list", ORDERS_HOLD_H, |ui| {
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
                                let row_h = if o.black_market { TWO_LINE_ROW_H } else { ROW_H };
                                body.row(row_h, |mut row| {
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
                                    let (order, order_col, amount) = match (o.purchase, o.sale) {
                                        (Some(p), _) => ("Buying", pal::GOOD, Some(p)),
                                        (None, Some(s)) => ("Selling", pal::CYAN, Some(s)),
                                        (None, None) => ("", pal::TEXT, None),
                                    };
                                    row.col(|ui| {
                                        if !order.is_empty() {
                                            widgets::badge(ui, order, order_col);
                                        }
                                    });
                                    row.col(|ui| {
                                        widgets::td_num(ui, amount.map(|a| format!("{} t", group_digits(a))).unwrap_or_default());
                                    });
                                    row.col(|ui| {
                                        widgets::right(ui, |ui| ui.label(role::BODY.semibold().tabular().with_color(pal::GOLD).text(o.price.map(widgets::credits).unwrap_or_default())));
                                    });
                                    row.col(|ui| {
                                        widgets::right(ui, |ui| ui.label(role::SECONDARY.tabular().text(ago(o.updated))));
                                    });
                                });
                            }
                        });
                });
            });
        }
        widgets::block_gap(ui);
        widgets::card_bottom(ui, |ui| {
            if squadron {
                widgets::footnote(ui, "Only orders you set are in your journal; other members' aren't.");
            }
            if n > 0 {
                widgets::footnote(ui, "Orders as you set them. Non-black-market orders also update your local Market searches immediately (Market.json alone omits 0-stock buy orders). The journal doesn't record what other commanders buy or sell, so what's already filled doesn't show here.");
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

/// For a screenshot: `--tab carrier-top` shows the page from its top (a run keeps the last run's scroll),
/// `carrier-cargo` scrolls to the Cargo panel, `carrier-cargo-edit` opens its editor on the first commodity too.
pub fn open_tab(ctx: &egui::Context, name: Option<&str>) {
    let (id, edit) = match name {
        Some("carrier-top") => (SHOT_TOP, false),
        Some("carrier-cargo") => (SHOT_CARGO, false),
        Some("carrier-cargo-edit") => (SHOT_CARGO, true),
        _ => return,
    };
    ctx.data_mut(|d| d.insert_temp(egui::Id::new(id), edit));
}

const SHOT_TOP: &str = "carrier-shot-top";

const SHOT_CARGO: &str = "carrier-shot-cargo";

/// How the carrier's cargo list is kept, for its explanation.
const HOLD_SOURCES: &str = "Elite Nexus keeps this list from your journals: what you move between your ship and the carrier while docked on it, \
     and what you sell to or buy from the carrier's market. The game doesn't write the hold's contents anywhere.\n\n\
     So it can be off: the journal doesn't record what other commanders buy or sell through the carrier's market, nor \
     anything moved in a session whose journal isn't on this computer, nor what the hold held before the first journal \
     Elite Nexus read. Tritium moved from the hold into the carrier's tank stays in the list too: the journal records the \
     deposit, but not whether its tritium came from the hold or your ship. Carrier management's total is the check: the \
     line under the list compares it.\n\n\
     Correct a commodity when you know better (the carrier's market or its management screen shows it), or start from \
     empty after emptying the hold. Your corrections are kept in the settings, and the journal's later changes count on \
     top of them. When carrier management shows an empty hold, the list starts again from empty by itself.";

/// The Cargo panel's editor, between frames: the commodity and tonnes being set, and whether "start from empty" waits
/// for its confirmation.
#[derive(Debug, Clone, Default)]
struct HoldEdit {
    open: bool,
    commodity: String,
    tonnes: u32,
    confirm_empty: bool,
}

/// What the carrier holds as far as the journal tells, most first: each commodity's tonnes and when it last changed, a
/// check against carrier management's total, and a way to correct a commodity or start from empty.
/// `now`: the moment a correction made now stands for ([`correction_time`]).
fn cargo_panel(ui: &mut Ui, kind: CarrierKind, c: &Carrier, fix: &mut HoldCorrection, now: Timestamp) {
    let lines = c.hold(Some(fix));
    let total: i64 = lines.iter().map(|l| l.count).sum();
    let note = match lines.len() {
        // Said once, by the panel's own line under it.
        0 => "As your journals tell".to_string(),
        1 => format!("{} t of 1 commodity, as your journals tell", group_digits(total)),
        n => format!("{} t of {n} commodities, as your journals tell", group_digits(total)),
    };
    let id = ui.make_persistent_id(("carrier-hold", c.id));
    let mut ed: HoldEdit = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    let shot = ui.data_mut(|d| d.remove_temp::<bool>(egui::Id::new(SHOT_CARGO)));
    if let (Some(true), Some(l)) = (shot, lines.first()) {
        ed = HoldEdit { open: true, commodity: nexus_data::commodities::display_name(&l.symbol), tonnes: u32::try_from(l.count).unwrap_or(0), confirm_empty: false };
    }
    widgets::panel(ui, "Cargo", &note, |_| {}, |ui| {
        if shot.is_some() {
            ui.scroll_to_cursor(Some(egui::Align::TOP));
        }
        if lines.is_empty() {
            ui.add(Label::new(PARA.paragraph("No goods recorded. Move goods to the carrier while docked on it, or sell to its market, and they show here.")).wrap());
        } else {
            hold_table(ui, &lines, &mut ed);
        }
        widgets::block_gap(ui);
        hold_check(ui, kind, c, fix);
        widgets::block_gap(ui);
        if ed.open {
            hold_editor(ui, c, &mut ed, fix, now);
        } else if ed.confirm_empty {
            widgets::callout(ui, Tone::Warn, "Start from empty?", "Every commodity goes to 0 now; the journal's changes from here on count again.", "");
            ui.add_space(space::S8);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = space::S8;
                if widgets::destructive_button(ui, "Start from empty").clicked() {
                    fix.start_empty(now);
                    ed.confirm_empty = false;
                }
                if widgets::ghost_button(ui, "Cancel").clicked() {
                    ed.confirm_empty = false;
                }
            });
        } else {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(space::S8, space::S8);
                if widgets::button(ui, &format!("{} Add or correct", icon::PENCIL_SIMPLE)).on_hover_text("Set how many tonnes of a commodity the carrier holds now").clicked() {
                    ed = HoldEdit { open: true, ..Default::default() };
                }
                if !lines.is_empty() && widgets::ghost_button(ui, "Start from empty").on_hover_text("Every commodity to 0 now, after you've emptied the hold").clicked() {
                    ed.confirm_empty = true;
                }
            });
        }
        widgets::block_gap(ui);
        widgets::explain(ui, "carrier-hold-sources", "How this list is kept", HOLD_SOURCES);
    });
    ui.data_mut(|d| d.insert_temp(id, ed));
}

/// The hold's commodities as a table: the name (with how sure its figure is under it), the tonnes, when it last changed,
/// and a pencil that opens the editor on it.
fn hold_table(ui: &mut Ui, lines: &[HoldLine], ed: &mut HoldEdit) {
    widgets::capped_list(ui, "carrier-hold-list", ORDERS_HOLD_H, |ui| {
        widgets::table(ui, "carrier-hold", |t| {
            t.vscroll(false)
                .column(widgets::flex_column(150.0))
                .column(Column::exact(96.0))
                .column(Column::exact(96.0))
                .column(Column::exact(40.0))
                .header(ROW_H, |mut h| {
                    h.col(|ui| widgets::th(ui, "Commodity"));
                    h.col(|ui| widgets::right(ui, |ui| widgets::th(ui, "Tonnes")));
                    h.col(|ui| widgets::right(ui, |ui| widgets::th(ui, "Changed")));
                    h.col(|_| {});
                })
                .body(|mut body| {
                    for l in lines {
                        let row_h = if l.corrected || l.unknown_start { TWO_LINE_ROW_H } else { ROW_H };
                        body.row(row_h, |mut row| {
                            row.col(|ui| {
                                let sub = if l.corrected {
                                    Some(("Set by you", pal::DIM, "You set this figure; the journal's changes since count on top of it."))
                                } else if l.unknown_start {
                                    Some(("May be more", pal::WARN, "More went out than the journal saw come in, so the hold had some before your journals start (or others sold some to the carrier). The figure stopped at 0 there: correct it if you know better."))
                                } else {
                                    None
                                };
                                match sub {
                                    Some((text, colour, tip)) => {
                                        ui.vertical(|ui| {
                                            ui.spacing_mut().item_spacing.y = 2.0;
                                            ui.add(Label::new(role::BODY.text(&l.name)).truncate());
                                            ui.label(role::LABEL.with_color(colour).text(text)).on_hover_text(tip);
                                        });
                                    }
                                    None => {
                                        ui.add(Label::new(role::BODY.text(&l.name)).truncate());
                                    }
                                }
                            });
                            row.col(|ui| {
                                widgets::td_num(ui, role::BODY.semibold().tabular().with_color(pal::GOLD).text(format!("{} t", group_digits(l.count))));
                            });
                            row.col(|ui| {
                                widgets::right(ui, |ui| ui.label(role::SECONDARY.tabular().text(ago(l.changed))));
                            });
                            row.col(|ui| {
                                if widgets::icon_button(ui, icon::PENCIL_SIMPLE, "Correct this figure").clicked() {
                                    // The English name, which the commodity field's list holds whatever the game's language.
                                    let name = nexus_data::commodities::display_name(&l.symbol);
                                    *ed = HoldEdit { open: true, commodity: name, tonnes: u32::try_from(l.count).unwrap_or(0), confirm_empty: false };
                                }
                            });
                        });
                    }
                });
        });
    });
}

/// The list's total against carrier management's: matching, short (goods the journal never saw arrive) or over (goods
/// others may have bought, or tritium gone into the tank).
fn hold_check(ui: &mut Ui, kind: CarrierKind, c: &Carrier, fix: &HoldCorrection) {
    let check = c.hold_check(Some(fix));
    let at = c.space_at.unwrap_or_default();
    let counted = format!("Carrier management counted {} t {}", group_digits(c.space.cargo), ago(at));
    let expected = check.expected.unwrap_or(0);
    let since = if expected == c.space.cargo { String::new() } else { format!("; with the changes in your journals since, the hold has {} t", group_digits(expected)) };
    match check.gap() {
        None => {
            ui.add(Label::new(PARA.paragraph("Open carrier management to check the list against the hold's total.")).wrap());
        }
        Some(0) => {
            ui.add(Label::new(PARA.paragraph(format!("Matches carrier management's total: {} t, counted {}.", group_digits(expected), ago(at)))).wrap());
        }
        Some(gap) if gap > 0 => {
            let detail = format!(
                "{counted}{since}. The rest came before the journals Elite Nexus read, in a session whose journal isn't here, or from other commanders selling to the carrier: add it with Add or correct."
            );
            widgets::callout(ui, Tone::Info, &format!("{} t in the hold aren't in this list.", group_digits(gap)), &detail, "");
        }
        Some(gap) => {
            let others = if kind == CarrierKind::Squadron { "Other members, or other commanders," } else { "Other commanders" };
            let detail = format!(
                "{counted}{since}. {others} may have bought from the carrier's market, which your journal doesn't record, or tritium you moved to the hold went into its tank (the journal doesn't say where a deposit's tritium came from): correct the commodity that's lower now."
            );
            widgets::callout(ui, Tone::Warn, &format!("The list holds {} t more than the hold.", group_digits(-gap)), &detail, "");
        }
    }
    if kind == CarrierKind::Squadron {
        widgets::footnote(ui, "Only what you moved or traded is in your journal; other members' transfers aren't.");
    }
}

/// Sets a commodity's tonnes: a commodity field with the game's whole list, the tonnes, Save and Cancel.
fn hold_editor(ui: &mut Ui, c: &Carrier, ed: &mut HoldEdit, fix: &mut HoldCorrection, now: Timestamp) {
    let symbol = commodity_of(&ed.commodity);
    // Up to the carrier's capacity as carrier management reported it; before it did, a generous bound.
    let most = u32::try_from(c.space.total_capacity).ok().filter(|t| *t > 0).unwrap_or(100_000);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(space::S8, space::S8);
        widgets::combobox(ui, "carrier-hold-commodity", &mut ed.commodity, "Commodity", 220.0, |text| {
            let q = text.trim().to_ascii_lowercase();
            nexus_data::commodities::all()
                .iter()
                .filter(|c| q.is_empty() || c.name.to_ascii_lowercase().contains(&q))
                .take(40)
                .map(|c| widgets::Suggestion { text: c.name.clone(), detail: c.category.clone(), starred: c.rare })
                .collect()
        });
        widgets::whole_field(ui, &mut ed.tonnes, 0..=most, widgets::Steps::By(10.0), " t");
        let save = ui.add_enabled_ui(symbol.is_some(), |ui| widgets::primary_button(ui, "Save")).inner;
        if save.clicked()
            && let Some(s) = &symbol
        {
            fix.set(s, i64::from(ed.tonnes), now);
            *ed = HoldEdit::default();
        }
        if widgets::ghost_button(ui, "Cancel").clicked() {
            *ed = HoldEdit::default();
        }
    });
    if !ed.commodity.trim().is_empty() && symbol.is_none() {
        widgets::footnote(ui, "Pick a commodity from the list.");
    }
}

/// The journal symbol of a commodity the editor names, by its English name or its symbol.
fn commodity_of(name: &str) -> Option<String> {
    let n = name.trim();
    if n.is_empty() {
        return None;
    }
    nexus_data::commodities::all().iter().find(|c| c.name.eq_ignore_ascii_case(n) || c.symbol.eq_ignore_ascii_case(n)).map(|c| c.symbol.clone())
}

/// Where the carrier has been, newest first, as feed rows under each day's name.
fn history_panel(ui: &mut Ui, kind: CarrierKind, c: &Carrier, now: Timestamp) {
    let squadron = kind == CarrierKind::Squadron;
    let n = c.jumps.len();
    let note = match n {
        // Said once, by the panel's own line under it.
        0 => "From your journals".to_string(),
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

#[cfg(test)]
mod tests {
    use super::covered_label;

    #[test]
    fn covered_for_says_debt_and_under_a_week() {
        assert_eq!(covered_label("≈", 0.0, -5_000_000), "In debt");
        assert_eq!(covered_label("≈", 0.4, 2_000_000), "< 1 week");
        assert_eq!(covered_label("≈", 1.5, 9_000_000), "≈ 1 week");
        assert_eq!(covered_label("≥", 96.2, 900_000_000), "≥ 96 weeks");
    }
}