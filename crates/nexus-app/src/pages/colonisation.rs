//! Colonisation: the construction depots in your journals (ColonisationConstructionDepot), what each still needs and
//! where to buy it, your system claims, and the depots you hid. Built from the redesign's cards, figure rows, hairline
//! tables and callouts (docs/DESIGN.md › Page anatomy).

use crate::finder::{self, Supplier};
use crate::jobs::Slot;
use crate::market::MarketService;
use crate::theme::{pal, role, space, Role};
use crate::widgets::{self, ago, Figure, NameCell, Tone};
use egui::{Label, Ui};
use egui_extras::Column;
use egui_phosphor::regular as icon;
use nexus_data::names::group_digits;
use nexus_journal::Timestamp;
use nexus_model::carrier::{HoldCorrection, HoldLine};
use nexus_model::colonisation::{Depot, DepotResource, Involvement};
use nexus_model::GameState;
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;
use std::collections::BTreeMap;

#[derive(Default)]
pub struct ColonisationUi {
    /// Supplier search results and the depot (market id) they are for.
    suppliers: Slot<Result<Vec<Supplier>, String>>,
    for_depot: u64,
}

/// The Colonisation page's choices, kept in settings.json.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ColonisationPrefs {
    /// Depots (market ids) hidden with their Hide button.
    pub hidden: Vec<u64>,
    /// Show the depots you only docked at.
    pub show_visited: bool,
    /// List the hidden depots, to bring one back.
    pub show_hidden: bool,
    /// Include restricted fleet carriers (friends, squadron, owner only) in Where to buy.
    pub restricted_carriers: bool,
}

/// A paragraph in a card: 13 pt `DIM` on lines of 19.
const PARA: Role = Role { line: 19.0, ..role::SECONDARY };
/// A table's heading row and its one-line rows.
const ROW_H: f32 = 30.0;
/// A row with a two-line name cell (`NameCell`).
const NAME_ROW_H: f32 = 44.0;

/// What the commander holds towards a depot's needs: their ship's cargo, and their own fleet carrier's hold as Fleet
/// carrier › Cargo keeps it (None without a carrier).
struct Stock<'a> {
    gs: &'a GameState,
    carrier: Option<Vec<HoldLine>>,
}

impl Stock<'_> {
    fn ship(&self, symbol: &str) -> i64 {
        self.gs.inventory.cargo.count(symbol)
    }

    fn carrier(&self, symbol: &str) -> i64 {
        self.carrier.as_ref().and_then(|h| h.iter().find(|l| l.symbol == symbol)).map_or(0, |l| l.count)
    }

    /// Tonnes of `r` neither the ship nor the carrier holds.
    fn to_get(&self, r: &DepotResource) -> i64 {
        (r.remaining() - self.ship(&r.symbol) - self.carrier(&r.symbol)).max(0)
    }
}

/// What the Colonisation page asks of the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColoAction {
    /// Open Fleet carrier scrolled to the Cargo panel so the commander can reconcile hold drift.
    OpenCarrierCargo,
}

/// Returns `(prefs_changed, action)`. `holds`: the corrections to the carriers' holds (Fleet carrier › Cargo), by
/// carrier id.
pub fn show(ui: &mut Ui, gs: &GameState, market: &MarketService, st: &mut ColonisationUi, prefs: &mut ColonisationPrefs, holds: &BTreeMap<u64, HoldCorrection>) -> (bool, Option<ColoAction>) {
    st.suppliers.tick();
    let col = &gs.colonisation;
    if col.depots.is_empty() && col.claims.is_empty() {
        widgets::empty(ui, icon::BUILDINGS, "No colonisation activity", "Dock at a construction site and its shopping list appears here automatically.");
        return (false, None);
    }
    let before = prefs.clone();
    let mut action = None;
    let now = Timestamp::now();
    // The commander's own carrier only: a squadron carrier's hold changes with every member, out of their journal.
    let carrier_fix = gs.carrier.id.and_then(|id| holds.get(&id));
    let carrier = Some(&gs.carrier).filter(|c| c.active(now)).map(|c| c.hold(carrier_fix));
    let hold_gap = Some(&gs.carrier).filter(|c| c.active(now)).and_then(|c| c.hold_check(carrier_fix).gap()).filter(|g| *g != 0);
    let stock = Stock { gs, carrier };
    let mut depots: Vec<(&Depot, Involvement)> = col.depots.values().map(|d| (d, col.involvement(d))).collect();
    // Up to date first, then out of date, then finished; the latest visit first in each.
    depots.sort_by_key(|(d, _)| (d.finished(), d.is_stale(now), Reverse(d.updated)));
    let (hidden, shown): (Vec<_>, Vec<_>) = depots.into_iter().partition(|(d, _)| prefs.hidden.contains(&d.market_id));
    let (yours, visited): (Vec<_>, Vec<_>) = shown.into_iter().partition(|(_, inv)| inv.is_yours());

    if let Some(gap) = hold_gap
        && !yours.is_empty()
    {
        let (lead, detail) = if gap > 0 {
            (
                format!("Carrier cargo list is short by {} t.", group_digits(gap)),
                "Carrier management shows more tonnes in the hold than your journals recorded (goods from before these journals, another PC, or bought via carrier market orders). Correct it on Fleet carrier › Cargo so 'On your carrier' and 'Still to get' stay accurate.",
            )
        } else {
            (
                format!("Carrier cargo list is over by {} t.", group_digits(-gap)),
                "Your journals show more tonnes than carrier management's total (other commanders may have bought from the carrier's market, or tritium moved to the hold went into the tank). Correct it on Fleet carrier › Cargo so 'On your carrier' and 'Still to get' stay accurate.",
            )
        };
        if widgets::callout(ui, Tone::Warn, &lead, detail, "Check carrier cargo") {
            action = Some(ColoAction::OpenCarrierCargo);
        }
        widgets::page_gap(ui);
    }

    heading(ui, "Your constructions", &constructions_note(&yours, now));
    if yours.is_empty() {
        widgets::card(ui, "", |ui| {
            ui.add(Label::new(PARA.paragraph("None in your journals. A construction counts as yours once you've claimed its system or delivered to it.")).wrap());
        });
        widgets::page_gap(ui);
    }
    for (d, inv) in &yours {
        if depot_card(ui, &stock, d, *inv, now, market, st, prefs) {
            prefs.hidden.push(d.market_id);
        }
        widgets::page_gap(ui);
    }

    if !visited.is_empty() {
        widgets::disclosure(ui, &mut prefs.show_visited, &format!("Depots you only docked at ({})", visited.len()));
        widgets::footnote(
            ui,
            "You docked at these, but your journals show no claim of their system and no delivery from you, so they're most likely other \
             commanders' projects. Deliver to one and it moves up to your constructions.",
        );
        if prefs.show_visited {
            ui.add_space(space::S12);
            for (d, inv) in &visited {
                if depot_card(ui, &stock, d, *inv, now, market, st, prefs) {
                    prefs.hidden.push(d.market_id);
                }
                widgets::page_gap(ui);
            }
        } else {
            widgets::page_gap(ui);
        }
    }

    if !col.claims.is_empty() || !hidden.is_empty() {
        widgets::cards(ui, 2, 420.0, |c| {
            if !col.claims.is_empty() {
                c.add(|ui| claims_panel(ui, gs));
            }
            if !hidden.is_empty() {
                c.add(|ui| hidden_panel(ui, &hidden, prefs));
            }
        });
        widgets::page_gap(ui);
    }

    (*prefs != before, action)
}

/// Where a depot card's figures come from, at the card's end.
const DEPOT_SOURCES: &str = "The game records a depot's progress only while you're docked there, so every figure is from your last visit. The journal \
     doesn't say whose project a depot is: Elite Nexus counts it as yours when your journals show you claimed its system or \
     delivered to it.";

/// What the ship and carrier figures are, with a carrier of your own: an explanation of its own, so one closed before
/// it existed still shows.
const CARRIER_SOURCES: &str = "In your ship is your cargo now. On your carrier is your fleet carrier's hold as Fleet carrier › \
     Cargo keeps it from your journals, which can be off (that list says how, and lets you correct it); neither counts as \
     delivered until you deliver it. Still to get is what's left to go once both are delivered.\n\n\
     The figures beside the progress count each good only up to what the depot still needs of it, so they can be lower \
     than the table's columns, which show all you hold. Every depot counts the carrier's whole stock, so two depots that \
     need the same goods both count the same tonnes.";

/// A heading over a group of cards: its title in `role::PANEL_TITLE` and a `DIM` line under it.
fn heading(ui: &mut Ui, title: &str, note: &str) {
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.label(role::PANEL_TITLE.text(title));
        if !note.is_empty() {
            ui.add(Label::new(role::SECONDARY.paragraph(note)).wrap());
        }
    });
    ui.add_space(space::S12);
}

/// "2 depots, 1 out of date, 1 finished": how many of yours, and in what state.
fn constructions_note(yours: &[(&Depot, Involvement)], now: Timestamp) -> String {
    if yours.is_empty() {
        return String::new();
    }
    let n = yours.len();
    let stale = yours.iter().filter(|(d, _)| !d.finished() && d.is_stale(now)).count();
    let done = yours.iter().filter(|(d, _)| d.finished()).count();
    let mut parts = vec![if n == 1 { "1 depot".to_string() } else { format!("{n} depots") }];
    if stale > 0 {
        parts.push(format!("{stale} out of date"));
    }
    if done > 0 {
        parts.push(format!("{done} finished"));
    }
    format!("{}, each as of your last visit", parts.join(", "))
}

fn depot_name(d: &Depot) -> String {
    d.station.clone().unwrap_or_else(|| if d.colonisation_ship { "Colonisation ship".into() } else { "Construction site".into() })
}

/// One depot's card; returns true when its Hide button was clicked. Its name and system, whose it is and how fresh, the
/// progress as figures and a meter, and the goods it still needs as a table; on a wide card the figures sit beside the
/// table. Where to buy the goods closes it.
#[allow(clippy::too_many_arguments)]
fn depot_card(ui: &mut Ui, stock: &Stock, d: &Depot, inv: Involvement, now: Timestamp, market: &MarketService, st: &mut ColonisationUi, prefs: &mut ColonisationPrefs) -> bool {
    let stale = d.is_stale(now);
    let mut hide = false;
    let kind = if d.colonisation_ship { "Colonisation ship · the system's first port" } else { "Construction site" };
    let right = |ui: &mut Ui| {
        hide = widgets::icon_button(ui, icon::EYE_SLASH, "Hide this depot (Hidden, at the bottom of the page, brings it back)").clicked();
        if d.complete {
            widgets::badge(ui, "Complete", pal::GOOD);
        } else if d.failed {
            widgets::badge(ui, "Failed", pal::BAD);
        } else if stale {
            widgets::badge(ui, "Out of date", pal::WARN);
        }
    };
    widgets::card_with(ui, kind, right, |ui| {
        let mut res: Vec<_> = d.resources.iter().filter(|r| r.remaining() > 0).collect();
        res.sort_by_key(|r| Reverse(r.remaining()));
        if res.is_empty() {
            summary(ui, stock, d, inv, now, stale);
        } else {
            widgets::beside(ui, |ui| summary(ui, stock, d, inv, now, stale), |ui| needs_table(ui, stock, d, &res));
        }
        // An expired colonisation ship needs nothing more; other out-of-date sites may still want the goods.
        if !d.finished() && !(stale && d.colonisation_ship) && !res.is_empty() {
            widgets::divider(ui);
            suppliers_section(ui, stock.gs, d, market, st, prefs);
        }
        widgets::block_gap(ui);
        widgets::explain(ui, "colonisation-depot-sources", "Where these figures come from", DEPOT_SOURCES);
        if stock.carrier.is_some() && !res.is_empty() {
            widgets::explain(ui, "colonisation-carrier-stock", "Your ship and your carrier", CARRIER_SOURCES);
        }
    });
    hide
}

/// A depot's name, system, whose it is, its progress and, when it's out of date, why that matters.
fn summary(ui: &mut Ui, stock: &Stock, d: &Depot, inv: Involvement, now: Timestamp, stale: bool) {
    ui.add(Label::new(role::HEADING.text(depot_name(d))).wrap());
    if !d.system.is_empty() {
        ui.add_space(space::S4 - ui.spacing().item_spacing.y + 2.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = space::S8;
            ui.label(role::PANEL_TITLE.with_color(pal::DIM).text(icon::MAP_PIN));
            widgets::system_name(ui, &d.system, role::PANEL_TITLE);
        });
    }
    let whose = match inv {
        Involvement::Claimed => "In a system you claimed".to_string(),
        Involvement::Contributed => format!("You delivered {} t", group_digits(d.delivered_tons())),
        Involvement::Visited => "You only docked here".to_string(),
    };
    ui.add(Label::new(PARA.paragraph(format!("{whose}. Updated {}.", ago(d.updated)))).wrap());
    widgets::block_gap(ui);
    let progress = format!("{:.1} %", d.progress * 100.0);
    let remaining = format!("{} t", group_digits(d.remaining_tons()));
    let required = format!("{} t", group_digits(d.required_tons()));
    widgets::figure_row(
        ui,
        &[
            Figure::new(&progress, "Progress").color(pal::GOOD).zero(d.progress <= 0.0),
            Figure::new(&remaining, "Still needed").color(pal::ACCENT).zero(d.remaining_tons() <= 0),
            Figure::new(&required, "In all").zero(d.required_tons() <= 0),
        ],
    );
    ui.add_space(space::S12);
    widgets::bar(ui, d.progress as f32, pal::GOOD, 6.0, None);
    // What the ship and the carrier hold towards it, apart: neither is delivered yet.
    if stock.carrier.is_some() && !d.finished() && d.remaining_tons() > 0 {
        let need = || d.resources.iter().filter(|r| r.remaining() > 0);
        let ship: i64 = need().map(|r| stock.ship(&r.symbol).min(r.remaining())).sum();
        let carrier: i64 = need().map(|r| stock.carrier(&r.symbol).min((r.remaining() - stock.ship(&r.symbol)).max(0))).sum();
        let to_get: i64 = need().map(|r| stock.to_get(r)).sum();
        widgets::block_gap(ui);
        let t = |n: i64, col: egui::Color32| {
            let s = format!("{} t", group_digits(n));
            if n > 0 { egui::RichText::new(s).color(col) } else { egui::RichText::new(s).color(pal::DIM) }
        };
        // Each good counted only up to what it still needs: so these can be lower than the table's columns.
        widgets::kv_list(ui, [("Your ship covers", t(ship, pal::CYAN)), ("Your carrier covers", t(carrier, pal::GOLD)), ("Still to get", t(to_get, pal::ACCENT))]);
    }
    if stale {
        widgets::block_gap(ui);
        let days = now.secs_since(d.updated) / 86_400;
        let why = if d.colonisation_ship {
            "A colonisation ship has four weeks to be finished, so this one has been finished or has expired by now."
        } else {
            "The game updates a depot only while you're docked there, so it may have moved on or been finished since."
        };
        widgets::callout(ui, Tone::Warn, &format!("Not updated for {days} days."), &format!("{why} Dock there to update it, or hide it."), "");
    }
}

/// What the depot still needs, most first: how far along each good is, the tonnes to go, what your ship carries, what
/// your carrier holds and what's still to get (with a carrier), and what the depot pays.
fn needs_table(ui: &mut Ui, stock: &Stock, d: &Depot, res: &[&DepotResource]) {
    let with_carrier = stock.carrier.is_some();
    // A figure in a cell: `DIM` and a dash at 0, semantic colour when > 0.
    let tonnes = |ui: &mut Ui, n: i64, strong: bool, col: egui::Color32| {
        let text = if n > 0 { format!("{} t", group_digits(n)) } else { "—".into() };
        let r = if strong { role::BODY.semibold() } else { role::BODY };
        widgets::td_num(ui, r.tabular().with_color(if n > 0 { col } else { pal::DIM }).text(text));
    };
    widgets::table(ui, &format!("depot-needs-{}", d.market_id), |t| {
        // Narrower figures with a carrier's two columns, so the names keep their room.
        // Without a carrier, the widths the table always had.
        let (delivered, to_go, paid) = if with_carrier { (112.0, 88.0, 88.0) } else { (124.0, 104.0, 92.0) };
        let mut t = t.vscroll(false).column(widgets::flex_column(130.0)).column(Column::exact(delivered)).column(Column::exact(to_go)).column(Column::exact(92.0));
        if with_carrier {
            t = t.column(Column::exact(108.0)).column(Column::exact(88.0));
        }
        t.column(Column::exact(paid))
            .header(ROW_H, |mut h| {
                h.col(|ui| widgets::th(ui, "Commodity"));
                h.col(|ui| widgets::right(ui, |ui| widgets::th(ui, "Delivered")));
                h.col(|ui| widgets::right(ui, |ui| widgets::th(ui, "To go")));
                h.col(|ui| {
                    widgets::right(ui, |ui| widgets::th(ui, if with_carrier { "In your ship" } else { "In your hold" }));
                });
                if with_carrier {
                    h.col(|ui| {
                        widgets::right(ui, |ui| ui.label(role::LABEL.semibold().text("On your carrier"))).on_hover_text("What your fleet carrier holds, as Fleet carrier › Cargo keeps it from your journals");
                    });
                    h.col(|ui| {
                        widgets::right(ui, |ui| ui.label(role::LABEL.semibold().text("Still to get"))).on_hover_text("To go, less what your ship and your carrier hold");
                    });
                }
                h.col(|ui| {
                    widgets::right(ui, |ui| ui.label(role::LABEL.semibold().text("Paid / t"))).on_hover_text("What the depot pays you per tonne delivered");
                });
            })
            .body(|mut body| {
                for r in res {
                    body.row(ROW_H, |mut row| {
                        row.col(|ui| {
                            ui.add(Label::new(role::BODY.text(&r.name)).truncate());
                        });
                        row.col(|ui| {
                            let frac = r.provided as f32 / r.required.max(1) as f32;
                            widgets::right(ui, |ui| {
                                ui.spacing_mut().item_spacing.x = space::S8;
                                widgets::ratio_bar(ui, frac, pal::GOOD);
                                let pct = format!("{:.0} %", frac * 100.0);
                                ui.label(role::SECONDARY.tabular().with_color(if r.provided > 0 { pal::GOOD } else { pal::DIM }).text(pct));
                            });
                        });
                        row.col(|ui| {
                            widgets::td_num(ui, role::BODY.semibold().tabular().with_color(pal::ACCENT).text(format!("{} t", group_digits(r.remaining()))));
                        });
                        row.col(|ui| tonnes(ui, stock.ship(&r.symbol), false, pal::CYAN));
                        if with_carrier {
                            row.col(|ui| tonnes(ui, stock.carrier(&r.symbol), false, pal::GOLD));
                            row.col(|ui| tonnes(ui, stock.to_get(r), true, pal::ACCENT));
                        }
                        row.col(|ui| {
                            widgets::td_num(ui, role::SECONDARY.tabular().with_color(pal::GOLD).text(widgets::credits(r.payment)));
                        });
                    });
                }
            });
    });
}

/// "Where do I buy this?": the nearest stations with stock for each commodity still needed, searched around the
/// construction site (from the local market database).
fn suppliers_section(ui: &mut Ui, gs: &GameState, d: &Depot, market: &MarketService, st: &mut ColonisationUi, prefs: &mut ColonisationPrefs) {
    let Some(db) = market.db.clone() else { return };
    let hold = gs.fleet.current().map(|s| i64::from(s.cargo_capacity)).filter(|c| *c > 0).unwrap_or(100);
    let pad = finder::ship_pad(gs);
    let busy = st.suppliers.busy() && st.for_depot == d.market_id;
    let mut run = false;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(space::S8, space::S8);
        if busy {
            widgets::busy_button(ui, "Searching");
        } else if widgets::button(ui, &format!("{} Where to buy", icon::MAGNIFYING_GLASS)).clicked() {
            run = true;
        }
        let toggled = widgets::chip_toggle(ui, &mut prefs.restricted_carriers, "Restricted carriers")
            .on_hover_text("Also include fleet carriers restricted to their owner, friends or squadron (such as a wingmate's construction carrier). Off: only open carriers and your own.")
            .changed();
        if toggled && st.for_depot == d.market_id && !busy {
            run = true;
        }
        let pad_size = match pad.unwrap_or('L').to_ascii_uppercase() {
            'S' => "small",
            'M' => "medium",
            _ => "large",
        };
        ui.add(Label::new(role::SECONDARY.text(format!("The nearest sellers with stock, for a {pad_size} pad and a {hold} t hold, from the local market database"))).wrap());
    });
    if run {
        let needs: Vec<finder::Line> = d.resources.iter().filter(|r| r.remaining() > 0).map(|r| (r.symbol.clone(), r.name.clone(), r.remaining())).collect();
        let (addr, here, own, restricted) = (d.system_address, gs.location.star_pos, finder::own_carriers(gs), prefs.restricted_carriers);
        st.for_depot = d.market_id;
        st.suppliers.run(ui.ctx(), move || {
            let origin = db.system_by_id(addr).ok().flatten().and_then(|s| s.pos).or(here).ok_or("The construction site's position is not known yet.")?;
            finder::suppliers(&db, origin, &needs, pad, hold, 7.0 * 24.0, restricted, own)
        });
    }
    if st.for_depot != d.market_id {
        return;
    }
    match &st.suppliers.last {
        Some(Err(e)) => {
            widgets::block_gap(ui);
            widgets::callout(ui, Tone::Danger, "The search failed.", e, "");
        }
        Some(Ok(list)) => {
            widgets::block_gap(ui);
            if list.iter().all(|s| s.hits.is_empty()) {
                widgets::callout(ui, Tone::Info, "The market database has no sellers yet.", "Turn on the live feed or run the Spansh import (Market › Database & feed).", "");
            } else {
                suppliers_table(ui, d, list);
            }
        }
        None => {}
    }
}

/// The nearest seller of each good: the station and its system (with a copy button), how far, its price and stock, and
/// how old that is. The other sellers found show on hover.
fn suppliers_table(ui: &mut Ui, d: &Depot, list: &[Supplier]) {
    let now = Timestamp::now();
    widgets::table(ui, &format!("depot-suppliers-{}", d.market_id), |t| {
        t.vscroll(false)
            .column(widgets::flex_column(110.0))
            .column(widgets::flex_column(150.0))
            .column(Column::exact(84.0))
            .column(Column::exact(96.0))
            .column(Column::exact(84.0))
            .column(Column::exact(104.0))
            .header(ROW_H, |mut h| {
                h.col(|ui| widgets::th(ui, "Commodity"));
                h.col(|ui| widgets::th(ui, "Nearest seller"));
                h.col(|ui| widgets::right(ui, |ui| widgets::th(ui, "Distance")));
                h.col(|ui| widgets::right(ui, |ui| widgets::th(ui, "Price")));
                h.col(|ui| widgets::right(ui, |ui| widgets::th(ui, "Stock")));
                h.col(|ui| widgets::th(ui, "Price data"));
            })
            .body(|mut body| {
                for s in list {
                    body.row(NAME_ROW_H, |mut row| {
                        row.col(|ui| {
                            ui.add(Label::new(role::BODY.text(&s.name)).truncate());
                        });
                        let Some(h) = s.hits.first() else {
                            row.col(|ui| {
                                ui.label(role::SECONDARY.text("No known seller with enough stock"));
                            });
                            for _ in 0..4 {
                                row.col(|_| {});
                            }
                            return;
                        };
                        row.col(|ui| {
                            let glyph = if h.is_carrier { icon::ANCHOR } else { icon::BUILDINGS };
                            let mut cell = NameCell::new(glyph, &h.station).system(&h.system).plain();
                            let mut tips = Vec::new();
                            if h.is_carrier {
                                let (word, col) = crate::pages::market::access_tag(h.carrier_access.as_deref());
                                cell = cell.mono().tag(word, col);
                                tips.push(crate::pages::market::access_tip(h.carrier_access.as_deref()));
                            }
                            let others: Vec<String> = s.hits.iter().skip(1).map(|o| format!("{} — {} ({:.1} ly)", o.station, o.system, o.distance_ly.unwrap_or(0.0))).collect();
                            if !others.is_empty() {
                                tips.push(format!("Also selling:\n{}", others.join("\n")));
                            }
                            let r = cell.show(ui);
                            if !tips.is_empty() {
                                r.on_hover_text(tips.join("\n\n"));
                            }
                        });
                        row.col(|ui| {
                            widgets::td_num(ui, h.distance_ly.map(|d| format!("{d:.1} ly")).unwrap_or_default());
                        });
                        row.col(|ui| {
                            widgets::td_num(ui, widgets::credits(h.price));
                        });
                        row.col(|ui| {
                            widgets::td_num(ui, format!("{} t", group_digits(h.quantity)));
                        });
                        row.col(|ui| {
                            widgets::freshness(ui, now.0 - h.updated_unix);
                        });
                    });
                }
            });
    });
}

/// The systems you claimed: each with its copy button, whether the beacon is deployed, and when.
fn claims_panel(ui: &mut Ui, gs: &GameState) {
    let claims = &gs.colonisation.claims;
    let note = if claims.len() == 1 { "1 claim in your journals".to_string() } else { format!("{} claims in your journals", claims.len()) };
    widgets::panel(ui, "Your claims", &note, |_| {}, |ui| {
        widgets::table(ui, "colonisation-claims", |t| {
            t.vscroll(false)
                .column(widgets::flex_column(150.0))
                .column(Column::exact(140.0))
                .column(Column::exact(104.0))
                .header(ROW_H, |mut h| {
                    h.col(|ui| widgets::th(ui, "System"));
                    h.col(|ui| widgets::th(ui, "State"));
                    h.col(|ui| widgets::right(ui, |ui| widgets::th(ui, "Claimed")));
                })
                .body(|mut body| {
                    for c in claims {
                        body.row(ROW_H, |mut row| {
                            row.col(|ui| {
                                system_cell(ui, &c.system);
                            });
                            row.col(|ui| {
                                let (dot, word) = if c.released {
                                    (pal::GRAY, "Released")
                                } else if c.beacon_deployed {
                                    (pal::GOOD, "Beacon deployed")
                                } else {
                                    (pal::GRAY, "Claimed")
                                };
                                widgets::status_dot(ui, dot, word);
                            });
                            row.col(|ui| {
                                widgets::td_num(ui, role::SECONDARY.tabular().text(c.ts.to_local_string("%d %b %Y")));
                            });
                        });
                    }
                });
        });
    });
}

/// A system in a table cell: its name, cut short with "…" if the column is too narrow, and an icon-only copy button
/// after it that always stays in view.
fn system_cell(ui: &mut Ui, system: &str) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = space::S4;
        let room = (ui.available_width() - 28.0).max(24.0);
        ui.scope(|ui| {
            ui.set_max_width(room);
            ui.add(Label::new(role::BODY.text(system)).truncate());
        });
        widgets::copy_icon(ui, system);
    });
}

/// The depots hidden with their Hide button, each with Show again; the list opens with its disclosure.
fn hidden_panel(ui: &mut Ui, hidden: &[(&Depot, Involvement)], prefs: &mut ColonisationPrefs) {
    let note = if hidden.len() == 1 { "1 depot you hid".to_string() } else { format!("{} depots you hid", hidden.len()) };
    widgets::panel(ui, "Hidden", &note, |_| {}, |ui| {
        let mut open = prefs.show_hidden;
        let label = if open { "Hide the list" } else { "Show the list" };
        widgets::disclosure(ui, &mut open, label);
        prefs.show_hidden = open;
        if !open {
            return;
        }
        ui.add_space(space::S8);
        let mut back = None;
        widgets::table(ui, "colonisation-hidden", |t| {
            t.vscroll(false)
                .column(widgets::flex_column(150.0))
                .column(Column::exact(96.0))
                .column(Column::exact(110.0))
                .body(|mut body| {
                    for (d, _) in hidden {
                        body.row(NAME_ROW_H, |mut row| {
                            row.col(|ui| {
                                let glyph = if d.colonisation_ship { icon::ROCKET_LAUNCH } else { icon::BUILDINGS };
                                let name = depot_name(d);
                                let cell = NameCell::new(glyph, &name);
                                if d.system.is_empty() { cell.show(ui) } else { cell.system(&d.system).show(ui) };
                            });
                            row.col(|ui| {
                                widgets::td_num(ui, role::SECONDARY.tabular().text(ago(d.updated)));
                            });
                            row.col(|ui| {
                                widgets::right(ui, |ui| {
                                    if widgets::button(ui, "Show again").clicked() {
                                        back = Some(d.market_id);
                                    }
                                });
                            });
                        });
                    }
                });
        });
        if let Some(id) = back {
            prefs.hidden.retain(|h| *h != id);
        }
    });
}
