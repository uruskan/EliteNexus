//! The Dashboard: who you are, your ship, where you are, this session, the system you're in, what you hold and what
//! just happened, laid out as the redesign canvas has it (docs/DESIGN.md › Page anatomy; Main.dc.html).

use crate::charts;
use crate::pages::carrier::{carrier_name, decommission_line, jump_timer_line, PERSONAL_TANK_T};
use crate::theme::{corner, pal, role, space, Role, Weight};
use crate::widgets::{self, signed_credits, Figure, FeedRow, Tone};
use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{Align, Color32, Layout, Pos2, Rect, RichText, Sense, Ui, Vec2};
use egui_phosphor::regular as icon;
use nexus_data::names::{compact_credits, group_digits};
use nexus_data::ranks::RankKind;
use nexus_galaxy::StationKind;
use nexus_journal::time::LocalDays;
use nexus_journal::Timestamp;
use nexus_model::carrier::{Carrier, CarrierKind};
use nexus_model::commander::Commander;
use nexus_model::exploration::SystemScan;
use nexus_model::inventory::MaterialCategory;
use nexus_model::location::{Location, StationInfo};
use nexus_model::session::Session;
use nexus_model::{FeedItem, GameState};

/// Where a link on the Dashboard goes; the app opens it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Goto {
    /// Engineering › Engineers.
    Engineers,
    /// Fleet › Ships.
    Fleet,
    /// Exploration › Find valuable bodies.
    FindBodies,
    /// Logbook › Activity.
    Logbook,
    /// Navigation › Exact route to Frost Dock (Njambalba).
    FrostDock,
}

/// A row's figure: 13 pt Medium with tabular figures.
const VALUE: Role = Role { weight: Weight::Medium, color: pal::TEXT, ..role::SECONDARY }.tabular();
/// A rank's name: 13 pt Medium.
const STRONG: Role = Role { weight: Weight::Medium, color: pal::TEXT, ..role::SECONDARY };
/// How many lines of the activity feed the Dashboard shows; Open the logbook has them all.
const FEED_ROWS: usize = 12;
/// The ranks the Commander card lists, as the game's Status panel does (CQC left out).
const RANKS: [RankKind; 7] = [RankKind::Combat, RankKind::Trade, RankKind::Explore, RankKind::Soldier, RankKind::Exobiologist, RankKind::Empire, RankKind::Federation];

/// `hidden_depots`: construction depots hidden on the Colonisation page. Returns where a link asked to go.
pub fn show(ui: &mut Ui, gs: &GameState, hidden_depots: &[u64], high_value: i64, christmas: bool) -> Option<Goto> {
    let mut goto = None;
    let now = Timestamp::now();
    if christmas {
        if let Some(crate::christmas::HeroAction::PlotFrostDock) = crate::christmas::dashboard_hero_banner(ui, gs) {
            goto = Some(Goto::FrostDock);
        }
        widgets::page_gap(ui);
    }
    widgets::cards(ui, 3, 320.0, |c| {
        c.add(|ui| commander(ui, gs, &mut goto));
        c.add(|ui| ship(ui, gs, &mut goto));
        c.add(|ui| location(ui, gs, now));
        c.add(|ui| session(ui, gs, now));
        c.add(|ui| system(ui, gs, high_value, &mut goto));
        c.add(|ui| holdings(ui, gs, hidden_depots, now, &mut goto));
    });
    widgets::page_gap(ui);
    if activity(ui, gs, now) {
        goto = Some(Goto::Logbook);
    }
    goto
}

// ---------------------------------------------------------------------------------------------
// The cards

fn commander(ui: &mut Ui, gs: &GameState, goto: &mut Option<Goto>) {
    let c = &gs.cmdr;
    let mode = game_mode(&c.game_mode, c.group.as_deref());
    let legal = gs.legal_state.as_deref().filter(|l| !l.is_empty() && *l != "Clean").map(words);
    widgets::card_with(
        ui,
        "Commander",
        |ui| {
            if let Some((text, dot)) = &mode {
                widgets::badge_dot(ui, text, *dot);
            }
            if let Some(l) = &legal {
                widgets::badge(ui, l, pal::BAD).on_hover_text("Your legal state, as the game last reported it");
            }
        },
        |ui| {
            let label = crate::cmdr_switch::label(gs);
            ui.add(egui::Label::new(role::HEADING.text(format!("CMDR {label}"))).wrap());
            // 14 from the name to the figure, as the canvas has it.
            ui.add_space(14.0 - ui.spacing().item_spacing.y);
            let s = &gs.session;
            let delta = c.credits - s.start_credits;
            let amount = signed_credits(delta);
            let change = (!s.start.is_zero() && delta != 0).then_some(widgets::Change { amount: &amount, good: delta > 0, period: "this session" });
            widgets::hero_colored(ui, &widgets::short_credits(c.credits), pal::GOLD, &widgets::credits(c.credits), change);
            widgets::divider(ui);
            ranks(ui, c);
            let mut more: Vec<(&str, RichText)> = Vec::new();
            if let Some(sq) = &c.squadron {
                more.push(("Squadron", RichText::new(&sq.name)));
            } else if !c.squadron_applications.is_empty() {
                more.push(("Squadron", RichText::new(format!("Applied to {}", c.squadron_applications.join(", ")))));
            }
            if let Some(pp) = &c.powerplay {
                more.push(("Power", RichText::new(format!("{} · rank {} · {} merits", pp.power, pp.rank, group_digits(pp.merits))).color(pal::PURPLE)));
            }
            if !more.is_empty() {
                widgets::divider(ui);
                widgets::facts(ui, more);
            }
            widgets::block_gap(ui);
            let n = c.unlocked_engineers().count();
            let unlocked = if n == 1 { "1 engineer unlocked".to_string() } else { format!("{n} engineers unlocked") };
            if widgets::card_footer(ui, &format!("{} {unlocked}", icon::WRENCH), "Engineering") {
                *goto = Some(Goto::Engineers);
            }
        },
    );
}

fn ship(ui: &mut Ui, gs: &GameState, goto: &mut Option<Goto>) {
    let Some(s) = gs.fleet.current() else {
        widgets::card(ui, "Ship", |ui| {
            ui.add(egui::Label::new(role::SECONDARY.paragraph("No ship seen yet: it shows once the game writes your loadout, which it does at every login.")).wrap());
        });
        return;
    };
    widgets::card_with(
        ui,
        "Ship",
        |ui| {
            if !s.ident.trim().is_empty() {
                widgets::badge_mono(ui, s.ident.trim());
            }
        },
        |ui| {
            let named = !s.name.trim().is_empty();
            let mut sub: Vec<String> = Vec::new();
            if named {
                sub.push(s.type_name.clone());
            }
            if let Some(pad) = nexus_data::ships::known_pad_size(&s.ship_type) {
                sub.push(format!("{} pad", pad_name(pad)));
            }
            sub.push(match s.engineered_modules() {
                0 => "no engineered modules".to_string(),
                1 => "1 engineered module".to_string(),
                n => format!("{n} engineered modules"),
            });
            ui.scope(|ui| {
                ui.spacing_mut().item_spacing.y = space::S4;
                ui.add(egui::Label::new(role::HEADING.text(if named { s.name.trim() } else { &s.type_name })).wrap());
                ui.add(egui::Label::new(role::SECONDARY.paragraph(capitalised(&sub.join(" · ")))).wrap());
            });
            // Riding a taxi, a dropship or another commander's ship: say so, and that what follows is their own ship.
            if let Some(ride) = gs.location.ride_words() {
                widgets::block_gap(ui);
                let left = match gs.ship_place(s) {
                    nexus_model::fleet::ShipPlace::Left(l) => l.text().map(|t| format!(", left at {t}")).unwrap_or_default(),
                    _ => String::new(),
                };
                let detail = format!("This is your own ship{left}: its fuel, hull and cargo as you left them, not the ride's.");
                widgets::callout(ui, widgets::Tone::Info, &format!("You're aboard {ride}."), &detail, "");
            }
            widgets::block_gap(ui);
            let jump = format!("{:.1} ly", s.max_jump_range);
            let value = widgets::short_credits(s.total_value());
            let rebuy = widgets::short_credits(s.rebuy);
            widgets::figure_row(
                ui,
                &[
                    Figure::new(&jump, "Max jump").zero(s.max_jump_range <= 0.0).tip("With no cargo and the fuel for one jump, as the game gave it at the last loadout"),
                    Figure::new(&value, "Value").zero(s.total_value() == 0).tip("The hull and its modules"),
                    Figure::new(&rebuy, "Rebuy").zero(s.rebuy == 0),
                ],
            );
            widgets::divider(ui);
            let fuel = gs.fleet.fuel_main;
            let fuel_frac = if s.fuel_main_capacity > 0.0 { (fuel / s.fuel_main_capacity) as f32 } else { 0.0 };
            let hull = s.hull_health as f32;
            let cargo = gs.inventory.cargo.total();
            ui.scope(|ui| {
                ui.spacing_mut().item_spacing.y = 14.0;
                // Before the game writes the ship's loadout its tank and racks aren't known: not empty.
                let unknown = || VALUE.with_color(pal::DIM).text("Not known yet");
                if s.fuel_main_capacity > 0.0 {
                    widgets::meter(ui, "Fuel", &low(fuel_frac, format!("{fuel:.1} / {:.0} t", s.fuel_main_capacity)), fuel_frac, (fuel_frac < 0.25).then_some(pal::BAD));
                } else {
                    widgets::kv_line(ui, "Fuel", unknown());
                }
                widgets::meter(ui, "Hull", &low(hull, format!("{:.0}%", s.hull_health * 100.0)), hull, (hull < 0.25).then_some(pal::BAD));
                if s.cargo_capacity > 0 {
                    widgets::meter(ui, "Cargo", &format!("{cargo} / {} t", s.cargo_capacity), cargo as f32 / s.cargo_capacity as f32, None);
                } else if s.loadout_ts.is_zero() {
                    widgets::kv_line(ui, "Cargo", unknown());
                } else {
                    widgets::kv_line(ui, "Cargo", role::SECONDARY.text("No cargo racks"));
                }
            });
            widgets::block_gap(ui);
            let seen = if s.loadout_ts.is_zero() { "No loadout seen yet".to_string() } else { format!("Loadout seen {}", s.loadout_ts.to_local_string("%-d %b %Y")) };
            if widgets::card_footer(ui, &seen, "Fleet") {
                *goto = Some(Goto::Fleet);
            }
        },
    );
}

fn location(ui: &mut Ui, gs: &GameState, now: Timestamp) {
    let l = &gs.location;
    widgets::card_with(
        ui,
        "Location",
        |ui| {
            if let Some((glyph, word)) = state_chip(l) {
                widgets::badge(ui, &format!("{glyph} {word}"), pal::ACCENT);
            }
        },
        |ui| {
            if l.system.is_empty() {
                ui.label(role::HEADING.text("Not known yet"));
                ui.add(egui::Label::new(role::SECONDARY.paragraph("It shows once the game writes where you are: start the game, or check the journal folder in Settings.")).wrap());
                return;
            }
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = space::S4;
                // The name gives way to its copy button in a narrow card.
                let room = (ui.available_width() - 26.0 - space::S4).max(40.0);
                ui.scope(|ui| {
                    ui.set_max_width(room);
                    ui.add(egui::Label::new(role::HEADING.text(&l.system)).truncate());
                });
                widgets::copy_icon(ui, &l.system);
            });
            ui.add(egui::Label::new(whereabouts(gs, now)).wrap());
            widgets::divider(ui);
            let facts = system_facts(l);
            widgets::facts(ui, facts.iter().map(|(k, v)| (*k, RichText::new(v))));
            let route = gs.route_remaining();
            if l.fsd_target.is_some() || !route.is_empty() {
                widgets::block_gap(ui);
            }
            if let Some(t) = &l.fsd_target {
                let left = t.remaining_jumps.map(|j| if j == 1 { " · 1 jump left".to_string() } else { format!(" · {j} jumps left") }).unwrap_or_default();
                let class = if t.star_class.is_empty() { String::new() } else { format!(" ({})", t.star_class) };
                ui.add(egui::Label::new(role::SECONDARY.text(format!("{} Target: {}{class}{left}", icon::CROSSHAIR, t.name))).wrap());
            }
            if let Some(dest) = route.last() {
                let jumps = if route.len() == 1 { "1 jump".to_string() } else { format!("{} jumps", route.len()) };
                ui.add(egui::Label::new(role::SECONDARY.text(format!("{} Route: {jumps} to {}", icon::PATH, dest.star_system))).wrap());
            }
            if let Some(st) = l.station.as_ref().filter(|_| l.docked) {
                widgets::block_gap(ui);
                widgets::card_bottom(ui, |ui| station_chips(ui, st));
            }
        },
    );
}

fn session(ui: &mut Ui, gs: &GameState, now: Timestamp) {
    let s = &gs.session;
    let span = session_span(s, now);
    widgets::card_with(
        ui,
        "This session",
        |ui| {
            if !span.is_empty() {
                ui.label(role::LABEL.text(&span));
            }
        },
        |ui| {
            let secs = if s.active() { s.duration_secs(now) } else { s.duration_secs(s.end.unwrap_or(gs.last_event)) };
            let time = widgets::duration(secs);
            let jumps = s.jumps.to_string();
            let travelled = format!("{:.0} ly", s.distance_ly);
            widgets::figure_row(
                ui,
                &[Figure::new(&time, "Time").zero(secs <= 0), Figure::new(&jumps, "Jumps").zero(s.jumps == 0), Figure::new(&travelled, "Travelled").zero(s.distance_ly < 0.5)],
            );
            widgets::block_gap(ui);
            widgets::hairline(ui);
            let delta = gs.cmdr.credits - s.start_credits;
            widgets::kv_list(
                ui,
                [
                    ("Bodies scanned / mapped", quiet(format!("{} / {}", s.bodies_scanned, s.bodies_mapped), s.bodies_scanned == 0 && s.bodies_mapped == 0)),
                    ("Organics analysed", quiet(s.organics_analysed.to_string(), s.organics_analysed == 0)),
                    ("Missions completed", quiet(s.missions_completed.to_string(), s.missions_completed == 0)),
                    ("Income", if s.income > 0 { RichText::new(widgets::short_credits(s.income)).color(pal::GOOD) } else { quiet(widgets::short_credits(0), true) }),
                    // Spending is kept as a negative amount.
                    ("Spent", quiet(widgets::short_credits(s.expenses.saturating_abs()), s.expenses == 0)),
                    ("Balance change", signed(delta)),
                ],
            );
        },
    );
}

fn system(ui: &mut Ui, gs: &GameState, high_value: i64, goto: &mut Option<Goto>) {
    let l = &gs.location;
    let scan = gs.exploration.current_system();
    let name = scan.map(|s| s.name.as_str()).filter(|n| !n.is_empty()).unwrap_or(&l.system);
    widgets::card_with(
        ui,
        "Current system",
        |ui| {
            if !name.is_empty() {
                ui.label(role::LABEL.text(name));
            }
        },
        |ui| {
            match scan {
                Some(sys) => scanned(ui, sys, high_value),
                None => {
                    ui.add(egui::Label::new(role::SECONDARY.paragraph("No scan data for this system yet: it fills in as you scan.")).wrap());
                }
            }
            if l.info.population > 0 && !l.system.is_empty() {
                widgets::block_gap(ui);
                let detail = "Every body here was discovered long ago, so scanning pays very little. Explorers earn in unpopulated space.";
                if widgets::callout(ui, Tone::Info, &format!("{} is populated.", l.system), detail, "Find valuable bodies") {
                    *goto = Some(Goto::FindBodies);
                }
            }
            widgets::block_gap(ui);
            widgets::card_bottom(ui, |ui| {
                widgets::hairline(ui);
                let carto = gs.exploration.unsold_value();
                let exo = gs.exobio.unsold_value();
                widgets::kv_list(
                    ui,
                    [("Unsold cartographic data", quiet(widgets::short_credits(carto), carto == 0)), ("Unsold exobiology", quiet(widgets::short_credits(exo), exo == 0))],
                );
            });
        },
    );
}

/// The Current system card's figures, signals and best bodies, for a system with scans.
fn scanned(ui: &mut Ui, sys: &SystemScan, high_value: i64) {
    let count = sys.scanned_bodies();
    let total = sys.fss_body_count.unwrap_or(0) as usize;
    let bodies = if total > 0 { format!("{count} / {total}") } else { count.to_string() };
    let now = widgets::short_credits(sys.value());
    let mapped = widgets::short_credits(sys.potential_value());
    widgets::figure_row(
        ui,
        &[
            Figure::new(&bodies, "Bodies scanned").zero(count == 0).tip("Scanned, of the bodies the discovery scanner found"),
            Figure::new(&now, "Value now").zero(sys.value() == 0).tip("What your data from here sells for, as you hold it now"),
            Figure::new(&mapped, "If mapped").zero(sys.potential_value() == 0).tip("With every planet worth mapping mapped"),
        ],
    );
    let bio = sys.bio_signal_total();
    if bio > 0 {
        ui.label(role::SECONDARY.text(format!("{} {bio} biological signals", icon::PLANT)));
    }
    let mut best: Vec<_> = sys.bodies.values().filter(|b| b.has_scan).collect();
    best.sort_by_key(|b| std::cmp::Reverse(b.value.mapped));
    let worth: Vec<_> = best
        .into_iter()
        .take(4)
        .map(|b| (b, nexus_model::exploration::interesting(b, sys, high_value)))
        .filter(|(b, tags)| !tags.is_empty() || b.value.mapped >= 300_000)
        .collect();
    if worth.is_empty() {
        return;
    }
    widgets::block_gap(ui);
    ui.label(role::LABEL.text("Worth the most, mapped"));
    for (b, tags) in worth {
        widgets::kv_line(ui, b.short_name(&sys.name), VALUE.text(widgets::short_credits(b.value.mapped)));
        if !tags.is_empty() {
            widgets::badge_wrap(ui, tags.iter().take(2).map(|t| (t.label(), pal::TEXT)));
        }
    }
}

fn holdings(ui: &mut Ui, gs: &GameState, hidden_depots: &[u64], now: Timestamp, goto: &mut Option<Goto>) {
    let mut fleet = false;
    widgets::card_with(
        ui,
        "Holdings",
        |ui| fleet = widgets::link(ui, "Fleet").clicked(),
        |ui| {
            let ships = gs.fleet.ships.len();
            let locker = gs.inventory.ship_locker.total();
            let missions = gs.missions.active.len();
            widgets::kv_list(
                ui,
                [
                    ("Ships owned", RichText::new(format!("{ships} · {}", widgets::short_credits(gs.fleet.total_value())))),
                    ("Ship locker", quiet(if locker == 1 { "1 item".to_string() } else { format!("{} items", group_digits(locker)) }, locker == 0)),
                    ("Active missions", quiet(missions.to_string(), missions == 0)),
                ],
            );
            widgets::block_gap(ui);
            materials(ui, gs);
            let depots: Vec<_> = gs.colonisation.active_depots(now).filter(|d| !hidden_depots.contains(&d.market_id)).collect();
            for d in depots.iter().take(2) {
                widgets::block_gap(ui);
                let name = d.station.clone().unwrap_or_else(|| d.system.clone());
                widgets::meter(ui, &format!("{} {name}", icon::BUILDINGS), &format!("{:.0}% built", d.progress * 100.0), d.progress as f32, None);
            }
            if depots.len() > 2 {
                ui.add_space(space::S4);
                ui.label(role::SECONDARY.text(format!("And {} more on the Colonisation page.", depots.len() - 2)));
            }
            // The commander's own carrier and their squadron's; a scrapped one isn't a holding any more.
            let carriers = gs.carriers(now);
            if !carriers.is_empty() {
                widgets::block_gap(ui);
                widgets::card_bottom(ui, |ui| {
                    widgets::hairline(ui);
                    ui.add_space(space::S16);
                    for (i, (kind, c)) in carriers.iter().enumerate() {
                        if i > 0 {
                            ui.add_space(space::S16);
                        }
                        carrier(ui, *kind, c, now);
                    }
                });
            }
        },
    );
    if fleet {
        *goto = Some(Goto::Fleet);
    }
}

/// Materials as a share bar of the three kinds, with their counts under it.
fn materials(ui: &mut Ui, gs: &GameState) {
    let m = &gs.inventory.materials;
    let parts = [("Raw", m.total(MaterialCategory::Raw)), ("Manufactured", m.total(MaterialCategory::Manufactured)), ("Encoded", m.total(MaterialCategory::Encoded))];
    let total: i64 = parts.iter().map(|p| p.1).sum();
    widgets::kv_line(ui, "Materials", if total > 0 { VALUE.text(group_digits(total)) } else { VALUE.with_color(pal::DIM).text("0") });
    if total <= 0 {
        return;
    }
    let shares: Vec<charts::Share> = parts
        .iter()
        .map(|(n, v)| charts::Share { name: (*n).into(), value: *v as f64, detail: format!("{} · {}", group_digits(*v), charts::share_text(*v as f64, total as f64)) })
        .collect();
    charts::share_bar(ui, "dashboard-materials", &shares, false);
    let names: Vec<String> = parts.iter().map(|(n, v)| format!("{} {}", group_digits(*v), n.to_lowercase())).collect();
    charts::legend(ui, &names.iter().enumerate().map(|(i, n)| (i, n.as_str())).collect::<Vec<_>>(), charts::Mark::Square);
}

/// A carrier in Holdings: its name, callsign and system beside its icon, its balance at the right, then its tritium
/// and anything under way (a jump, a decommission).
fn carrier(ui: &mut Ui, kind: CarrierKind, c: &Carrier, now: Timestamp) {
    let squadron = kind == CarrierKind::Squadron;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = space::S12;
        widgets::icon_tile(ui, if squadron { icon::USERS_THREE } else { icon::ANCHOR }, 36.0, pal::ACCENT);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.with_layout(Layout::top_down(Align::Max), |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.label(role::BODY.semibold().tabular().text(widgets::short_credits(c.finance.carrier_balance)));
                ui.label(role::LABEL.text("Balance"));
            });
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.add(egui::Label::new(role::BODY.semibold().text(carrier_name(kind, c))).truncate());
                let mut job = LayoutJob::default();
                let label = role::LABEL.format();
                if squadron {
                    job.append("Squadron carrier · ", 0.0, label.clone());
                }
                job.append(&c.callsign, 0.0, role::MONO.with_color(pal::DIM).format());
                if let Some(sys) = c.system.as_deref().filter(|s| !s.is_empty()) {
                    job.append(&format!(" · {sys}"), 0.0, label);
                }
                ui.add(egui::Label::new(job).truncate());
            });
        });
    });
    ui.add_space(space::S4);
    if squadron {
        // A squadron carrier's tank isn't a personal one's 1,000 t.
        widgets::kv_line(ui, "Tritium in the tank", VALUE.text(format!("{} t", group_digits(c.fuel))));
    } else {
        widgets::meter(ui, "Tritium in the tank", &format!("{} / {} t", group_digits(c.fuel), group_digits(PERSONAL_TANK_T as i64)), c.fuel as f32 / PERSONAL_TANK_T, None);
    }
    if let Some(line) = decommission_line(c) {
        ui.add(egui::Label::new(role::SECONDARY.with_color(pal::BAD_TEXT).text(line)).wrap());
    }
    if let Some((line, colour)) = jump_timer_line(c, now) {
        let ink = if colour == pal::BAD { pal::BAD_TEXT } else { colour };
        ui.add(egui::Label::new(role::SECONDARY.with_color(ink).text(line)).wrap());
        ui.ctx().request_repaint_after(std::time::Duration::from_secs(1));
    }
}

/// The last lines of the activity feed, newest first, under a day's name where they're from another day. True when
/// Open the logbook is clicked.
fn activity(ui: &mut Ui, gs: &GameState, now: Timestamp) -> bool {
    let mut open = false;
    widgets::card_with(
        ui,
        "Activity",
        |ui| open = widgets::link(ui, "Open the logbook").clicked(),
        |ui| {
            if gs.feed.is_empty() {
                ui.label(role::SECONDARY.text("Nothing yet. Events appear here as you play."));
                return;
            }
            let mut days = LocalDays::default();
            let today = days.day(now);
            let mut last = None;
            // Each row is 52 high with its hairline on top: no space between them.
            ui.spacing_mut().item_spacing.y = 0.0;
            for f in gs.feed.iter().rev().take(FEED_ROWS) {
                let day = days.day(f.ts);
                if last != Some(day) && day != today {
                    ui.add_space(space::S12);
                    ui.label(role::LABEL.text(if day == today - 1 { "Yesterday".to_string() } else { LocalDays::label(day, "%A %-d %B") }));
                    ui.add_space(space::S8);
                }
                last = Some(day);
                feed_row(ui, f);
            }
        },
    );
    open
}

fn feed_row(ui: &mut Ui, f: &FeedItem) {
    let time = f.ts.to_local_string("%H:%M");
    let tip = f.ts.to_local_string("%A %-d %B %Y, %H:%M:%S");
    let (glyph, ink) = event_icon(&f.event);
    let row = match f.around_system() {
        Some((before, system, after)) => FeedRow::new(&time, glyph, before).system(system).meta(after),
        None => FeedRow::new(&time, glyph, &f.text),
    };
    row.time_tip(&tip).ink(ink).show(ui);
}

// ---------------------------------------------------------------------------------------------
// Parts of the cards

/// A ship meter's amount, with the word that says it's low under a quarter.
fn low(frac: f32, amount: String) -> String {
    if frac < 0.25 { format!("Low · {amount}") } else { amount }
}

/// The ranks' grid, as the canvas has it: the ladder 92 wide, the rank, its bar (56) and how far along (40, room for
/// "100%"), 10 apart.
const LADDER: f32 = 92.0;
const RANK_BAR: f32 = 56.0;
const PCT: f32 = 40.0;
const COL_GAP: f32 = 10.0;

/// The ranks, one a line as the canvas's grid has them. In a card too narrow for the longest of these rank names
/// beside the bars, the bars give way: the percentages say the same.
fn ranks(ui: &mut Ui, c: &Commander) {
    // Measured as rank_row paints them.
    let widest = RANKS.iter().map(|&k| ui.painter().layout_job(LayoutJob::single_section(c.rank_name(k).to_owned(), STRONG.format())).size().x).fold(0.0, f32::max);
    let with_bar = ui.available_width() - LADDER - RANK_BAR - PCT - 3.0 * COL_GAP >= widest;
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 9.0;
        for k in RANKS {
            let rank = c.ranks.get(k);
            let (frac, pct, tip) = if rank >= k.max() {
                (1.0, "Top".to_string(), format!("{}: the top rank", k.name_of(rank)))
            } else {
                let next = k.name_of(rank + 1);
                match c.rank_progress(k) {
                    Some(p) if p >= 100 => (1.0, "100%".to_string(), format!("Ready for promotion to {next}")),
                    Some(p) => (p as f32 / 100.0, format!("{p}%"), format!("{p}% of the way to {next}")),
                    None => (0.0, "—".to_string(), "Promoted since the game last reported your progress: it does again when you next log in.".to_string()),
                }
            };
            rank_row(ui, k.label(), c.rank_name(k), frac, &pct, &tip, with_bar);
        }
    });
}

/// One rank: the ladder, the rank, its bar when `with_bar`, and how far along at the right.
fn rank_row(ui: &mut Ui, ladder: &str, rank: &str, frac: f32, pct: &str, tip: &str, with_bar: bool) {
    let width = ui.available_width();
    let bar = if with_bar { RANK_BAR } else { 0.0 };
    let name_w = (width - LADDER - bar - PCT - if with_bar { 3.0 } else { 2.0 } * COL_GAP).max(24.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, role::SECONDARY.line), Sense::hover());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let y = rect.center().y;
        let text = |s: &str, r: Role, w: f32| {
            let mut job = LayoutJob::single_section(s.to_owned(), r.format());
            job.wrap = TextWrapping::truncate_at_width(w);
            p.layout_job(job)
        };
        let g = text(ladder, role::SECONDARY, LADDER);
        p.galley(Pos2::new(rect.left(), y - g.size().y / 2.0), g, pal::DIM);
        let g = text(rank, STRONG, name_w);
        p.galley(Pos2::new(rect.left() + LADDER + COL_GAP, y - g.size().y / 2.0), g, pal::TEXT);
        if with_bar {
            let track = Rect::from_min_size(Pos2::new(rect.left() + LADDER + COL_GAP + name_w + COL_GAP, y - 2.0), Vec2::new(bar, 4.0));
            p.rect_filled(track, corner::ROUND, pal::CARD_HI);
            if frac > 0.0 {
                let mut fill = track;
                fill.set_width((bar * frac.min(1.0)).max(4.0));
                p.rect_filled(fill, corner::ROUND, pal::ACCENT);
            }
        }
        let g = text(pct, role::SECONDARY.tabular(), f32::INFINITY);
        p.galley(Pos2::new(rect.right() - g.size().x, y - g.size().y / 2.0), g, pal::DIM);
    }
    resp.on_hover_text(tip);
}

/// The chip on the Location card: how you're there, when it's more than flying in normal space.
fn state_chip(l: &Location) -> Option<(&'static str, &'static str)> {
    if l.hyperspace {
        Some((icon::NAVIGATION_ARROW, "Hyperspace"))
    } else if l.docked && l.station.is_some() {
        Some((icon::ANCHOR, "Docked"))
    } else if l.landed {
        Some((icon::ARROW_LINE_DOWN, "Landed"))
    } else if l.supercruise {
        Some((icon::ROCKET, "Supercruise"))
    } else {
        None
    }
}

/// The line under the page's title: where you are, your carrier by its name ("Docked at TCG BARBAROS in Orrere").
pub fn header_line(gs: &GameState) -> String {
    let l = &gs.location;
    if l.hyperspace {
        return match gs.jumping_to() {
            Some((to, _)) => format!("In hyperspace to {to}"),
            None => "In hyperspace".to_string(),
        };
    }
    let what = match l.station.as_ref().filter(|_| l.docked) {
        Some(st) => match docked_carrier(gs, st, Timestamp::now()) {
            Some((kind, c)) => format!("Docked at {}", carrier_name(kind, c)),
            None => format!("Docked at {}", st.name),
        },
        None if !l.landed && !l.supercruise && l.body.as_deref().is_none_or(str::is_empty) => return if l.system.is_empty() { l.situation() } else { format!("In {}", l.system) },
        None => l.situation(),
    };
    // A body's name starts with its system's, so "Near Orrere 2 g" needs no "in Orrere".
    if l.system.is_empty() || what.contains(l.system.as_str()) { what } else { format!("{what} in {}", l.system) }
}

/// Your own carrier or your squadron's, when it's the station you're docked at.
fn docked_carrier<'a>(gs: &'a GameState, st: &StationInfo, now: Timestamp) -> Option<(CarrierKind, &'a Carrier)> {
    gs.carriers(now).into_iter().find(|(_, c)| c.id == Some(st.market_id) || (!c.callsign.is_empty() && c.callsign == st.name))
}

/// Where you are in the system, in words: at which station (your carrier by name), near which body, or how you're
/// travelling.
fn whereabouts(gs: &GameState, now: Timestamp) -> LayoutJob {
    let l = &gs.location;
    // No line heights: a taller line puts its room under the text, which would lift the smaller mono callsign.
    let plain = role::SECONDARY.format();
    let strong = STRONG.format();
    let mono = role::MONO.with_color(pal::DIM).format();
    let mut job = LayoutJob::default();
    let mut put = |s: &str, f: &TextFormat| job.append(s, 0.0, f.clone());
    let near = l.body.as_deref().filter(|b| !b.is_empty());
    if l.hyperspace {
        put("In hyperspace", &plain);
        if let Some((to, _)) = gs.jumping_to() {
            put(", jumping to ", &plain);
            put(to, &strong);
        }
    } else if let Some(st) = l.station.as_ref().filter(|_| l.docked) {
        match docked_carrier(gs, st, now) {
            Some((kind, c)) => {
                put(if kind == CarrierKind::Squadron { "At your squadron's carrier " } else { "At your carrier " }, &plain);
                let name = carrier_name(kind, c);
                put(&name, &strong);
                if !c.callsign.is_empty() && c.callsign != name {
                    put(" ", &plain);
                    put(&c.callsign, &mono);
                }
            }
            None => {
                put("At ", &plain);
                put(&st.name, &strong);
            }
        }
        if let Some(b) = near.filter(|b| *b != st.name && *b != st.journal_name) {
            put(", near ", &plain);
            put(b, &plain);
        }
    } else if l.landed {
        put("Landed on ", &plain);
        put(near.unwrap_or("a body"), &strong);
    } else if l.supercruise {
        put("In supercruise", &plain);
        if let Some(b) = near {
            put(", near ", &plain);
            put(b, &plain);
        }
    } else {
        match near {
            Some(b) => {
                put("Near ", &plain);
                put(b, &strong);
            }
            None => put("In normal space", &plain),
        }
    }
    job
}

/// The system's facts in the canvas's order; an unpopulated system has fewer.
fn system_facts(l: &Location) -> Vec<(&'static str, String)> {
    let i = &l.info;
    let mut f = Vec::new();
    let populated = i.population > 0;
    if populated {
        f.push(("Population", compact_credits(i.population as i64)));
        for (k, v) in [("Allegiance", &i.allegiance), ("Government", &i.government), ("Security", &i.security)] {
            if !v.is_empty() {
                f.push((k, v.clone()));
            }
        }
        let economy = if i.second_economy.is_empty() || i.second_economy == "None" { i.economy.clone() } else { format!("{}, {}", i.economy, i.second_economy) };
        if !economy.is_empty() {
            f.push(("Economy", economy));
        }
    } else {
        f.push(("Population", "Unpopulated".to_string()));
    }
    if let Some(pos) = l.star_pos {
        f.push(("From Sol", format!("{:.1} ly", nexus_model::location::distance(pos, [0.0, 0.0, 0.0]))));
    }
    if let Some(faction) = i.controlling_faction.as_ref().filter(|_| populated) {
        f.push(("Controlled by", faction.clone()));
    }
    if let Some(p) = &i.controlling_power {
        f.push(("Power", match i.powerplay_state.as_deref().filter(|s| !s.is_empty()) {
            Some(s) => format!("{p} · {s}"),
            None => p.clone(),
        }));
    }
    f
}

/// The station you're docked at, as chips: what it is, its services and its pads.
fn station_chips(ui: &mut Ui, st: &StationInfo) {
    const SERVICES: [(&str, &str); 6] = [("commodities", "Market"), ("shipyard", "Shipyard"), ("outfitting", "Outfitting"), ("engineer", "Engineer"), ("vistagenomics", "Vista Genomics"), ("exploration", "Cartographics")];
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::splat(6.0);
        match StationKind::parse(&st.station_type) {
            Some(StationKind::Other) | None if !st.station_type.is_empty() => {
                widgets::badge(ui, &words(&st.station_type), pal::TEXT);
            }
            Some(kind) => {
                widgets::badge(ui, &capitalised(&kind.display().to_lowercase()), pal::TEXT);
            }
            None => {}
        }
        for (service, label) in SERVICES {
            if st.has_service(service) {
                widgets::badge(ui, label, pal::TEXT);
            }
        }
        if let Some(p) = &st.pads {
            widgets::badge(ui, &format!("Pads L{} · M{} · S{}", p.large, p.medium, p.small), pal::TEXT);
        }
    });
}

/// "Since 11:53" while the session runs, "11:53 to 14:31" once it has ended; with the weekday when it isn't today.
fn session_span(s: &Session, now: Timestamp) -> String {
    if s.start.is_zero() {
        return String::new();
    }
    let mut days = LocalDays::default();
    let today = days.day(now);
    let mut at = |t: Timestamp| if days.day(t) == today { t.to_local_string("%H:%M") } else { t.to_local_string("%a %H:%M") };
    match s.end.filter(|_| !s.active()) {
        Some(end) => {
            let from = at(s.start);
            format!("{from} to {}", at(end))
        }
        None => format!("Since {}", at(s.start)),
    }
}

/// An event's icon in the feed, and its colour: `TEXT`, or one that means something. Logbook › Activity uses it too,
/// so a line looks the same on both pages.
pub(super) fn event_icon(event: &str) -> (&'static str, Color32) {
    let glyph = match event {
        "LoadGame" | "Shutdown" => icon::POWER,
        "Promotion" => icon::MEDAL,
        "Location" => icon::MAP_PIN,
        "FSDJump" => icon::NAVIGATION_ARROW,
        "CarrierJump" | "CarrierJumpRequest" => icon::ANCHOR,
        "Docked" => icon::ANCHOR,
        "Undocked" => icon::ARROW_UP_RIGHT,
        "DockingGranted" => icon::CHECK_CIRCLE,
        "DockingDenied" => icon::PROHIBIT,
        "Died" => icon::SKULL,
        "Interdicted" => icon::WARNING,
        "FSSDiscoveryScan" => icon::BROADCAST,
        "FSSAllBodiesFound" => icon::CHECK_CIRCLE,
        "SAAScanComplete" => icon::GLOBE_HEMISPHERE_WEST,
        "CodexEntry" => icon::BOOK_OPEN,
        "SellOrganicData" | "SAASignalsFound" | "FSSBodySignals" => icon::PLANT,
        "ScanOrganic" => icon::DNA,
        "MultiSellExplorationData" | "SellExplorationData" => icon::MAP_TRIFOLD,
        "MarketSell" => icon::COINS,
        "EngineerCraft" => icon::WRENCH,
        "MissionAccepted" => icon::SCROLL,
        "MissionCompleted" => icon::CHECK,
        "MissionRedirected" => icon::ARROW_BEND_UP_RIGHT,
        "CarrierDecommission" => icon::TRASH,
        "CarrierCancelDecommission" => icon::ARROWS_CLOCKWISE,
        "ColonisationContribution" => icon::BUILDINGS,
        _ => icon::PULSE,
    };
    let ink = match event {
        "Died" | "CarrierDecommission" => pal::BAD_TEXT,
        "Interdicted" | "DockingDenied" => pal::WARN,
        _ => pal::TEXT,
    };
    (glyph, ink)
}

/// The game mode as its chip says it, and the chip's dot: `GOOD` in Open play, where others can meet you; `GRAY` in
/// Solo and private groups.
fn game_mode(mode: &str, group: Option<&str>) -> Option<(String, Color32)> {
    match mode {
        "" => None,
        "Open" => Some(("Open play".to_string(), pal::GOOD)),
        "Solo" => Some(("Solo".to_string(), pal::GRAY)),
        "Group" => Some((group.filter(|g| !g.is_empty()).map_or_else(|| "Private group".to_string(), |g| format!("Private group {g}")), pal::GRAY)),
        other => Some((other.to_string(), pal::GRAY)),
    }
}

fn pad_name(pad: char) -> &'static str {
    match pad {
        'S' => "small",
        'M' => "medium",
        _ => "large",
    }
}

/// A journal word in plain words: "IllegalCargo" reads "Illegal cargo".
fn words(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 4);
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && ch.is_uppercase() {
            out.push(' ');
            out.extend(ch.to_lowercase());
        } else {
            out.push(ch);
        }
    }
    out
}

/// `s` with its first letter a capital.
fn capitalised(s: &str) -> String {
    let mut chars = s.chars();
    chars.next().map_or_else(String::new, |c| c.to_uppercase().chain(chars).collect())
}

/// A change in credits as a row's value: a gain in `GOOD`, a loss in `BAD_TEXT`, none in `DIM`.
fn signed(v: i64) -> RichText {
    let color = match v.signum() {
        1 => pal::GOOD,
        -1 => pal::BAD_TEXT,
        _ => pal::DIM,
    };
    RichText::new(signed_credits(v)).color(color)
}

/// A row's value, in `DIM` when it's a zero or nothing yet.
fn quiet(text: String, zero: bool) -> RichText {
    let t = RichText::new(text);
    if zero { t.color(pal::DIM) } else { t }
}

#[cfg(test)]
mod tests {
    use super::{capitalised, signed_credits, words};

    #[test]
    fn journal_words_read_as_words() {
        assert_eq!(words("IllegalCargo"), "Illegal cargo");
        assert_eq!(words("Wanted"), "Wanted");
        assert_eq!(words("PassengerWanted"), "Passenger wanted");
        assert_eq!(capitalised("orbis starport"), "Orbis starport");
        assert_eq!(capitalised(""), "");
    }

    #[test]
    fn credit_changes_carry_their_sign() {
        assert_eq!(signed_credits(-115), "\u{2212}115 Cr");
        assert_eq!(signed_credits(-5_564), "\u{2212}5,564 Cr");
        assert_eq!(signed_credits(64_300_000), "+64.3 M Cr");
        assert_eq!(signed_credits(-786_000), "\u{2212}786 k Cr");
        assert_eq!(signed_credits(0), "0 Cr");
    }
}
