use crate::theme::{display, pal, role, size, space, Role, Weight};
use crate::widgets::{self, Figure, Tone, GAP, badge, card_tinted, empty, footnote, short_credits, th};
use egui::{Align, Color32, Grid, Layout, Pos2, RichText, Sense, Stroke, Ui, Vec2};
use egui_extras::Column;
use egui_phosphor::regular as icon;
use nexus_data::ranks::RankKind;
use nexus_journal::Timestamp;
use nexus_model::exobio::{BioRecord, ExoBio, SampleInProgress};
use nexus_model::exploration::{Body, SystemScan};
use nexus_model::GameState;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

use crate::jobs::Slot;
use crate::pages::navigation::PlannedRoute;
use crate::tours::{self, Tour, limits};
use crate::untouched::{self, Candidate, Evidence, Stats};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tab {
    #[default]
    ThisSystem,
    Find,
}

/// Two ways to pick planets, with opposite trade-offs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Strategy {
    /// Nobody has a record of sampling there: ×5 if first, but the species is predicted.
    #[default]
    Bonus,
    /// Species already logged there (Spansh): certain, but base value only.
    Known,
}

/// What the bonus hunt shows (applied to every candidate found, no new search).
#[derive(Debug, Clone, Copy, PartialEq)]
struct Filters {
    no_record: bool,
    mapped: bool,
    /// Least chance of the species, 0–1.
    min_chance: f32,
    /// Furthest from the arrival star, ls (0 = any).
    max_ls: u32,
    /// Strongest gravity, g (0 = any).
    max_g: f32,
}

impl Default for Filters {
    fn default() -> Self {
        Filters { no_record: true, mapped: false, min_chance: 0.0, max_ls: 0, max_g: 0.0 }
    }
}

impl Filters {
    fn keep(&self, c: &Candidate) -> bool {
        let evidence = match c.evidence {
            Evidence::NoTrace => self.no_record,
            Evidence::GenusConfirmed => self.mapped,
        };
        evidence
            && c.chance >= self.min_chance
            && (self.max_ls == 0 || c.distance_ls.is_none_or(|d| d <= f64::from(self.max_ls)))
            && (self.max_g <= 0.0 || c.gravity_g.is_none_or(|g| g <= f64::from(self.max_g)))
    }
}

/// "Sure value": Spansh's exobiology planner.
struct KnownSpecies {
    radius: u32,
    systems: u32,
    min_value: u64,
    show_options: bool,
    job: Slot<Result<Tour, String>>,
}

/// State of the Exobiology page.
pub struct ExobioUi {
    pub tab: Tab,
    strategy: Strategy,
    target: usize,
    radius: u32,
    filters: Filters,
    /// Rows of the bonus hunt shown.
    shown: usize,
    job: Slot<Result<(Vec<Candidate>, Stats), String>>,
    /// The search the results belong to (species, radius).
    searched: Option<(&'static str, u32)>,
    known: KnownSpecies,
    /// Start a search on the first frame (screenshot runs: `--tab untouched` / `--tab known`).
    autorun: bool,
    /// Clear list was clicked on the unsold list: it asks before clearing.
    confirm_clear: bool,
}

/// What the Exobiology page keeps in settings.json.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ExobioPrefs {
    /// How far each commander cleared their unsold Vista Genomics list (by FID, or by name where the journals give
    /// none): the newest sample listed then, or the newest sale the game logged without its samples. The list is
    /// rebuilt from the journals at every start, and the model starts with this, so those samples stay off it; the
    /// journals aren't touched.
    pub cleared: BTreeMap<String, Timestamp>,
}

impl ExobioPrefs {
    /// Keeps that `cmdr` cleared the list up to `upto`; never an earlier time than a Clear before.
    pub fn clear(&mut self, cmdr: &str, upto: Timestamp) {
        let kept = self.cleared.entry(cmdr.to_string()).or_insert(upto);
        *kept = (*kept).max(upto);
    }
}

impl Default for ExobioUi {
    fn default() -> Self {
        let target = untouched::targets().iter().position(|s| s.name == "Stratum Tectonicas").unwrap_or(0);
        ExobioUi {
            tab: Tab::ThisSystem,
            strategy: Strategy::Bonus,
            target,
            radius: 500,
            filters: Filters::default(),
            shown: ROWS,
            job: Slot::default(),
            searched: None,
            known: KnownSpecies { radius: 50, systems: 25, min_value: 5_000_000, show_options: false, job: Slot::default() },
            autorun: false,
            confirm_clear: false,
        }
    }
}

/// Rows of results shown at a time.
const ROWS: usize = 25;
/// The unsold Vista Genomics list's tallest: about four samples, more scroll inside it, so the card stays about as tall
/// as the Sampling card beside it and the biological signals below stay in reach (GitHub discussion #21).
const UNSOLD_LIST_HEIGHT: f32 = 200.0;
/// Planets on a bonus-hunt tour.
const TOUR_PLANETS: usize = 15;
/// A table's heading row and its rows with a name over a second line (docs/DESIGN.md › Table).
const HEAD: f32 = 44.0;
const ROW: f32 = 58.0;
/// A name in a list or a table: 14 pt Medium.
const NAME: Role = Role { weight: Weight::Medium, ..role::BODY };
/// An amount in a list or a table: 14 pt SemiBold with tabular figures.
const VALUE: Role = role::BODY.semibold().tabular();
/// What a sample's payout says when the first-logged bonus is expected.
const BONUS_TIP: &str = "Includes the first-logged bonus (5× total)";

impl ExobioUi {
    /// Opens on `tab` ("untouched" or "known": Find planets with that strategy; "clear-unsold": This system, with the
    /// unsold list's Clear list asking to confirm); `autorun` starts its search on the first frame (screenshot runs).
    pub fn new(tab: Option<&str>, autorun: bool) -> Self {
        let mut ui = ExobioUi::default();
        match tab {
            Some("untouched") => (ui.tab, ui.strategy, ui.autorun) = (Tab::Find, Strategy::Bonus, autorun),
            Some("known") => (ui.tab, ui.strategy, ui.autorun) = (Tab::Find, Strategy::Known, autorun),
            Some("clear-unsold") => ui.confirm_clear = true,
            _ => {}
        }
        ui
    }
}

/// What the page asks the app to do.
pub enum ExoAction {
    /// Open Navigation with this system as the destination.
    PlotTo(String),
    /// Make this the active route on Navigation.
    Follow(PlannedRoute),
    /// Clear the active commander's unsold list up to this time ([`ExoBio::clear_point`]), in the model and in the
    /// settings.
    ClearUnsold(Timestamp),
}

pub fn show(ui: &mut Ui, gs: &GameState, st: &mut ExobioUi, spansh: &nexus_spansh::Spansh, rt: &tokio::runtime::Handle, db: Option<&nexus_galaxy::GalaxyDb>) -> Option<ExoAction> {
    if let Some(t) = widgets::tabs(ui, st.tab, &[(Tab::ThisSystem, "This system"), (Tab::Find, "Find planets")]) {
        st.tab = t;
    }
    ui.add_space(GAP);
    match st.tab {
        Tab::ThisSystem => {
            let clear = show_page(ui, gs, &mut st.confirm_clear);
            ui.add_space(GAP);
            bio_bodies(ui, gs);
            clear.map(ExoAction::ClearUnsold)
        }
        Tab::Find => {
            widgets::segmented(ui, &mut st.strategy, &[(Strategy::Bonus, "Bonus hunt: no one's been"), (Strategy::Known, "Sure value: species on record")]);
            ui.add_space(4.0);
            footnote(
                ui,
                match st.strategy {
                    Strategy::Bonus => "Planets where a valuable species should grow and nobody has a record of sampling it. Be the first to log it and it pays 5× (the first-logged bonus), but the species there is predicted, not certain.",
                    Strategy::Known => "Planets where commanders have already logged valuable species. You know what's there, so the payout is certain, but someone logged it before you: expect the base value, the bonus has most likely been claimed.",
                },
            );
            ui.add_space(GAP);
            match st.strategy {
                Strategy::Bonus => bonus_hunt(ui, gs, st, spansh, rt, db),
                Strategy::Known => known_species(ui, gs, st, spansh, rt),
            }
        }
    }
}

/// The bonus hunt: where a valuable species should grow and nobody sharing data has mapped or
/// sampled (see untouched.rs for what that can and cannot prove).
fn bonus_hunt(ui: &mut Ui, gs: &GameState, st: &mut ExobioUi, spansh: &nexus_spansh::Spansh, rt: &tokio::runtime::Handle, db: Option<&nexus_galaxy::GalaxyDb>) -> Option<ExoAction> {
    if st.job.tick() {
        st.shown = ROWS;
    }
    let targets = untouched::targets();
    let mut action = None;
    card_tinted(ui, icon::SPARKLE, "Bonus hunt", pal::ACCENT, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(10.0, 10.0);
            let cur = targets.get(st.target).or(targets.first()).copied();
            if let Some(cur) = cur {
                egui::ComboBox::from_id_salt("untouched-species")
                    .width(300.0)
                    .selected_text(format!("{} · {} first logged", cur.name, short_credits(nexus_data::bio_predict::payout(cur.value, true))))
                    .show_ui(ui, |ui| {
                        for (i, s) in targets.iter().enumerate() {
                            ui.selectable_value(&mut st.target, i, format!("{} · {} ({} first logged)", s.name, short_credits(s.value), short_credits(nexus_data::bio_predict::payout(s.value, true))));
                        }
                    });
            }
            ui.label(RichText::new("within").color(pal::DIM));
            widgets::segmented(ui, &mut st.radius, &[(250, "250 ly"), (500, "500 ly"), (1000, "1,000 ly"), (2000, "2,000 ly")]);
            let origin = gs.location.star_pos;
            let busy = st.job.busy();
            let label = if busy { format!("{} Searching…", icon::HOURGLASS) } else { format!("{} Search", icon::MAGNIFYING_GLASS) };
            let clicked = ui.add_enabled_ui(!busy && origin.is_some(), |ui| widgets::primary_button(ui, &label)).inner.clicked();
            if (clicked || std::mem::take(&mut st.autorun))
                && !busy
                && let (Some(origin), Some(species)) = (origin, cur)
            {
                // Collect plenty, so the filters below have something to choose from.
                let q = untouched::Query { species, origin, radius_ly: f64::from(st.radius), limit: 200 };
                st.searched = Some((species.name, st.radius));
                let sp = spansh.clone();
                let db = db.cloned();
                st.job.run_async(ui.ctx(), rt, async move {
                    let footfalled = move |name: &str| db.as_ref().and_then(|d| d.body_by_name(name).ok().flatten()).is_some_and(|b| b.was_footfalled.is_some_and(|s| s.value));
                    untouched::find(&sp, &q, footfalled).await
                });
            }
            if busy {
                ui.spinner();
            }
        });
        ui.add_space(6.0);
        match &st.job.last {
            None if !st.job.busy() => {
                footnote(ui, "Pick a species and a range, then Search. Every planet that suits it is checked against everything commanders have shared through EDDN.");
            }
            None => {}
            Some(Err(e)) => {
                ui.add(egui::Label::new(RichText::new(format!("{} {e}", icon::WARNING_CIRCLE)).color(pal::BAD)).wrap());
            }
            Some(Ok((list, stats))) => {
                let (name, radius) = st.searched.unwrap_or(("", st.radius));
                let genus = untouched::targets().into_iter().find(|s| s.name == name).map_or("the genus", |s| s.genus);
                funnel(ui, list, stats, name, genus, radius);
                ui.add_space(8.0);
                bonus_filters(ui, &mut st.filters, list);
                ui.add_space(8.0);
                let shown: Vec<&Candidate> = list.iter().filter(|c| st.filters.keep(c)).collect();
                if shown.is_empty() {
                    let hint = if list.is_empty() {
                        "Every planet with these conditions in range has a record of someone mapping or sampling it. Try a larger range: the further from the bubble, the more untouched planets."
                    } else {
                        "The filters hide every planet found. Loosen them above."
                    };
                    empty(ui, icon::PLANET, "No planets to show", hint);
                    return;
                }
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(format!("{} planet{} to try", shown.len(), if shown.len() == 1 { "" } else { "s" })).font(display(size::HEADLINE)).color(pal::TEXT));
                    let n = shown.len().min(TOUR_PLANETS);
                    if widgets::primary_button(ui, &format!("{} Tour the best {n}", icon::PATH))
                        .on_hover_text("A route through the best of these, nearest first, on the Navigation page")
                        .clicked()
                    {
                        action = Some(ExoAction::Follow(bonus_tour(gs, name, &shown[..n])));
                    }
                });
                ui.add_space(6.0);
                candidates_table(ui, &shown[..shown.len().min(st.shown)], &mut action);
                if shown.len() > st.shown {
                    ui.add_space(6.0);
                    if widgets::button(ui, &format!("Show {} more", (shown.len() - st.shown).min(ROWS))).clicked() {
                        st.shown += ROWS;
                    }
                }
            }
        }
    });
    action
}

/// What the search found, in words: where the bonus is probably gone, and why.
fn funnel(ui: &mut Ui, list: &[Candidate], s: &Stats, name: &str, genus: &str, radius: u32) {
    let no_record = list.iter().filter(|c| c.evidence == Evidence::NoTrace).count();
    let mapped = list.len() - no_record;
    let matched = if s.matched >= 10_000 { "10,000+".to_string() } else { nexus_data::names::group_digits(s.matched as i64) };
    ui.add(
        egui::Label::new(
            RichText::new(format!(
                "Within {radius} ly, Spansh lists {matched} planets where {name} can grow. Of the {} nearest (out to {:.0} ly):",
                nexus_data::names::group_digits(s.examined as i64),
                s.reach_ly
            ))
            .color(pal::TEXT),
        )
        .wrap(),
    );
    ui.add_space(4.0);
    let line = |ui: &mut Ui, mark: &str, color: Color32, n: usize, text: String| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(mark).color(color));
            ui.add_sized([48.0, 18.0], egui::Label::new(RichText::new(nexus_data::names::group_digits(n as i64)).font(display(size::CALLOUT)).color(color)));
            ui.add(egui::Label::new(RichText::new(text).color(pal::DIM)).wrap());
        });
    };
    line(ui, icon::CHECK_CIRCLE, pal::GOOD, no_record, "have no record of anyone mapping or sampling them: your best chance at the bonus".into());
    line(ui, icon::QUESTION, pal::CYAN, mapped, format!("were mapped by someone ({genus} confirmed) but have no samples on record: the bonus may be gone"));
    line(ui, icon::X_CIRCLE, pal::FAINT, s.sampled, "have samples on record: someone has probably claimed the bonus".into());
    line(ui, icon::X_CIRCLE, pal::FAINT, s.mapped_without, format!("were mapped and {genus} isn't there"));
    line(ui, icon::X_CIRCLE, pal::FAINT, s.populated, "are in populated systems, where there's no bonus".into());
    if s.footfalled > 0 {
        line(ui, icon::X_CIRCLE, pal::FAINT, s.footfalled, "were landed on, according to your journal or EDDN".into());
    }
    if s.ruled_out > 0 {
        line(ui, icon::X_CIRCLE, pal::FAINT, s.ruled_out, format!("don't suit {name} after all"));
    }
    ui.add_space(4.0);
    footnote(
        ui,
        "This is only what commanders share through EDDN (EDMC, EDDiscovery…), collected by Spansh. Anyone who sampled without such a tool, or who already had the species in their codex for this region, left no record, so nothing here is guaranteed.",
    );
}

/// Which candidates to show, applied instantly.
fn bonus_filters(ui: &mut Ui, f: &mut Filters, list: &[Candidate]) {
    let no_record = list.iter().filter(|c| c.evidence == Evidence::NoTrace).count();
    let mapped = list.len() - no_record;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(10.0, 8.0);
        ui.label(RichText::new("Show").color(pal::DIM));
        widgets::toggle(ui, &mut f.no_record, &format!("No record ({no_record})")).on_hover_text(Evidence::NoTrace.explain());
        widgets::toggle(ui, &mut f.mapped, &format!("Mapped, no samples ({mapped})")).on_hover_text(Evidence::GenusConfirmed.explain());
    });
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(10.0, 8.0);
        ui.label(RichText::new("Chance").color(pal::DIM));
        let mut pct = (f.min_chance * 100.0).round() as u32;
        if widgets::segmented(ui, &mut pct, &[(0, "Any"), (50, "50 %+"), (80, "80 %+")]) {
            f.min_chance = pct as f32 / 100.0;
        }
        ui.label(RichText::new("From the star").color(pal::DIM));
        widgets::segmented(ui, &mut f.max_ls, &[(0, "Any"), (25_000, "≤ 25,000 ls"), (5_000, "≤ 5,000 ls")]);
        ui.label(RichText::new("Gravity").color(pal::DIM));
        let mut g10 = (f.max_g * 10.0).round() as u32;
        if widgets::segmented(ui, &mut g10, &[(0, "Any"), (10, "≤ 1 g"), (5, "≤ 0.5 g")]) {
            f.max_g = g10 as f32 / 10.0;
        }
    });
}

fn candidates_table(ui: &mut Ui, list: &[&Candidate], action: &mut Option<ExoAction>) {
    Grid::new("untouched").max_col_width(ui.available_width()).num_columns(9).striped(true).spacing([14.0, 10.0]).show(ui, |ui| {
        for t in ["Planet", "Distance", "From star", "Gravity", "Evidence", "Chance", "If first logged", "Last data", ""] {
            th(ui, t);
        }
        ui.end_row();
        for c in list {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let short = c.body.strip_prefix(&c.system).map(str::trim).filter(|s| !s.is_empty()).unwrap_or(&c.body);
                ui.label(RichText::new(short).font(display(size::CALLOUT)).color(pal::TEXT));
                ui.label(RichText::new(&c.system).size(size::CAPTION).color(pal::DIM));
            })
            .response
            .on_hover_text(format!(
                "{} · {:.0} K · {} biological signal{}",
                c.atmosphere,
                c.temperature_k.unwrap_or(0.0),
                c.bio_signals,
                if c.bio_signals == 1 { "" } else { "s" },
            ));
            ui.label(RichText::new(format!("{:.0} ly", c.distance_ly)).color(pal::TEXT));
            ui.label(RichText::new(c.distance_ls.map(|d| format!("{} ls", nexus_data::names::group_digits(d.round() as i64))).unwrap_or_else(|| "?".into())).color(pal::DIM));
            ui.label(RichText::new(c.gravity_g.map(|g| format!("{g:.2} g")).unwrap_or_else(|| "?".into())).color(pal::DIM));
            let col = if c.evidence == Evidence::NoTrace { pal::GOOD } else { pal::CYAN };
            badge(ui, c.evidence.label(), col).on_hover_text(c.evidence.explain());
            ui.label(RichText::new(format!("{:.0}%", c.chance * 100.0)).color(pal::TEXT));
            ui.label(RichText::new(short_credits(c.value_first_logged)).font(display(size::CALLOUT)).color(pal::GOLD));
            ui.label(RichText::new(c.last_data.map(|t| widgets::ago(nexus_journal::Timestamp(t))).unwrap_or_else(|| "?".into())).color(pal::DIM))
                .on_hover_text("Newest data Spansh has about this planet");
            ui.horizontal(|ui| {
                if widgets::icon_button(ui, icon::COPY, "Copy the system name").clicked() {
                    ui.ctx().copy_text(c.system.clone());
                }
                if widgets::icon_button(ui, icon::PATH, "Plot a route there").clicked() {
                    *action = Some(ExoAction::PlotTo(c.system.clone()));
                }
            });
            ui.end_row();
        }
    });
}

/// A tour through the best candidates, nearest first.
fn bonus_tour(gs: &GameState, species: &str, list: &[&Candidate]) -> PlannedRoute {
    let total: i64 = list.iter().map(|c| c.value_first_logged).sum();
    let stops = list
        .iter()
        .map(|c| tours::Stop {
            system: c.system.clone(),
            pos: c.system_pos,
            note: format!(
                "{} · {:.0}% · {}",
                c.body.strip_prefix(&c.system).map(str::trim).filter(|s| !s.is_empty()).unwrap_or(&c.body),
                c.chance * 100.0,
                c.evidence.label()
            ),
            value: c.value_first_logged.max(0) as u64,
        })
        .collect();
    let summary = format!("{} planets · {species} · up to {} if first logged", list.len(), short_credits(total));
    tours::tour_through("Bonus hunt", summary, gs.location.star_pos, tours::jump_range(gs), stops)
}

/// "Sure value": Spansh's exobiology planner, planets with species already on record.
fn known_species(ui: &mut Ui, gs: &GameState, st: &mut ExobioUi, spansh: &nexus_spansh::Spansh, rt: &tokio::runtime::Handle) -> Option<ExoAction> {
    let k = &mut st.known;
    k.job.tick();
    let mut action = None;
    card_tinted(ui, icon::PLANT, "Sure value", pal::GOOD, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(10.0, 10.0);
            ui.label(RichText::new("Within").color(pal::DIM));
            widgets::segmented(ui, &mut k.radius, &[(25, "25 ly"), (50, "50 ly"), (100, "100 ly"), (250, "250 ly"), (500, "500 ly"), (1000, "1,000 ly")]);
            ui.label(RichText::new("Stops").color(pal::DIM));
            widgets::segmented(ui, &mut k.systems, &[(10, "10"), (25, "25"), (50, "50"), (100, "100")]);
            ui.label(RichText::new("Planets worth").color(pal::DIM));
            widgets::segmented(ui, &mut k.min_value, &[(1_000_000, "1 M+"), (5_000_000, "5 M+"), (10_000_000, "10 M+"), (20_000_000, "20 M+")]);
            let busy = k.job.busy();
            let label = if busy { format!("{} Searching…", icon::HOURGLASS) } else { format!("{} Search", icon::MAGNIFYING_GLASS) };
            let clicked = ui.add_enabled_ui(!busy, |ui| widgets::primary_button(ui, &label)).inner.clicked();
            if (clicked || std::mem::take(&mut st.autorun)) && !busy {
                let req = nexus_spansh::ExobiologyRouteRequest::new(gs.location.system.clone(), tours::jump_range(gs)).radius(k.radius).max_results(k.systems).min_value(k.min_value);
                let sp = spansh.clone();
                k.job.run_async(ui.ctx(), rt, async move { tours::known_species(&sp, req).await });
            }
            if busy {
                ui.spinner();
            }
        });
        ui.add_space(4.0);
        if widgets::disclosure(ui, &mut k.show_options, "Options") {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(10.0, 8.0);
                ui.label("Within");
                ui.add(egui::DragValue::new(&mut k.radius).range(limits::RADIUS_LY).suffix(" ly")).on_hover_text("Spansh searches up to 1,000 ly around you.");
                ui.label("Stops");
                ui.add(egui::DragValue::new(&mut k.systems).range(limits::SYSTEMS)).on_hover_text("Spansh plans up to 2,000 systems.");
                ui.label("Planets worth at least");
                let mut m = k.min_value as f64 / 1e6;
                if ui.add(egui::DragValue::new(&mut m).range(0.0..=200.0).speed(0.1).suffix(" M Cr")).changed() {
                    k.min_value = (m * 1e6).round() as u64;
                }
            });
        }
        ui.add_space(6.0);
        match &k.job.last {
            None => {}
            Some(Err(e)) => {
                ui.add(egui::Label::new(RichText::new(format!("{} {e}", icon::WARNING_CIRCLE)).color(pal::BAD)).wrap());
            }
            Some(Ok(t)) if t.is_empty() => {
                empty(ui, icon::PLANT, &format!("No species on record within {} ly", t.radius), "Spansh found no planets with logged species worth this much, even with the search widened. Lower the value, or search from somewhere else.");
            }
            Some(Ok(t)) => {
                let stops: Vec<_> = t.route.systems.iter().filter(|s| !s.bodies.is_empty()).collect();
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(format!("{} systems · {} planets · ~{} at base value", stops.len(), t.route.body_count(), short_credits(t.route.total_value() as i64)))
                            .font(display(size::HEADLINE))
                            .color(pal::GOLD),
                    );
                    if widgets::primary_button(ui, &format!("{} Follow this route", icon::NAVIGATION_ARROW)).on_hover_text("Shows it on the Navigation page and copies the next system after every jump").clicked() {
                        action = Some(ExoAction::Follow(t.planned("Exobiology")));
                    }
                    ui.hyperlink_to(format!("{} Open on Spansh", icon::ARROW_SQUARE_OUT), &t.web_url);
                });
                if let Some(asked) = t.widened_from {
                    ui.add(egui::Label::new(RichText::new(format!("{} Nothing within {asked} ly, so the search was widened to {} ly.", icon::INFO, t.radius)).color(pal::WARN)).wrap());
                }
                ui.add_space(6.0);
                // The wrapping column goes last: a grid gives the last column the width that's left.
                Grid::new("known-species").max_col_width(ui.available_width()).num_columns(4).striped(true).spacing([14.0, 8.0]).show(ui, |ui| {
                    for h in ["#", "System", "Base value", "Planets and species on record"] {
                        th(ui, h);
                    }
                    ui.end_row();
                    for (i, s) in stops.iter().enumerate() {
                        ui.label(RichText::new((i + 1).to_string()).color(pal::FAINT));
                        if ui.link(RichText::new(&s.name).color(pal::TEXT)).on_hover_text("Click to copy").clicked() {
                            ui.ctx().copy_text(s.name.clone());
                        }
                        ui.label(RichText::new(short_credits(s.value() as i64)).color(pal::GOLD));
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            for b in &s.bodies {
                                let short = b.name.strip_prefix(&s.name).map(str::trim).filter(|n| !n.is_empty()).unwrap_or(&b.name);
                                let species: Vec<String> = b.species().iter().map(|x| format!("{} {}", x.species, short_credits(x.value as i64))).collect();
                                ui.label(RichText::new(format!("{short} · {:.0} ls", b.distance_to_arrival)).color(pal::TEXT));
                                ui.add(egui::Label::new(RichText::new(species.join(" · ")).size(size::FOOTNOTE).color(pal::DIM)).wrap());
                            }
                        });
                        ui.end_row();
                    }
                });
            }
        }
        ui.add_space(2.0);
        ui.label(RichText::new("Route data © Spansh (spansh.co.uk)").size(size::CAPTION).color(pal::FAINT));
    });
    action
}

// ---------------------------------------------------------------------------------------------
// This system

/// The Sampling and Unsold cards side by side. Returns the time to clear the unsold list up to, once Clear list is
/// confirmed.
fn show_page(ui: &mut Ui, gs: &GameState, confirm_clear: &mut bool) -> Option<Timestamp> {
    let mut clear = None;
    widgets::cards(ui, 2, 340.0, |c| {
        c.add(|ui| sampling_card(ui, gs));
        c.add(|ui| clear = unsold(ui, &gs.exobio, confirm_clear));
    });
    clear
}

/// The organism being sampled, live, with your exobiology totals at the card's bottom.
fn sampling_card(ui: &mut Ui, gs: &GameState) {
    let status = gs.status.as_ref();
    let (pos, radius, heading) = (status.and_then(|s| s.lat_lon()), status.and_then(|s| s.planet_radius), status.and_then(|s| s.heading));
    widgets::card(ui, "Sampling", |ui| {
        match &gs.exobio.current {
            Some(cur) => sampling(ui, cur, pos, radius, heading),
            None => empty(
                ui,
                icon::PLANT,
                "No sample in progress",
                "Use the genetic sampler on a plant: progress, the distance to the next valid sample and the colony range appear here live.",
            ),
        }
        widgets::block_gap(ui);
        widgets::card_bottom(ui, |ui| {
            widgets::hairline(ui);
            let n = gs.exobio.analysed_total;
            widgets::kv_list(ui, [("Species analysed", quiet(n.to_string(), n == 0)), ("Exobiologist rank", RichText::new(gs.cmdr.rank_name(RankKind::Exobiologist)))]);
        });
    });
}

/// What Clear list does, and doesn't (its tooltip, and the text under its question).
const CLEAR_TIP: &str = "This changes only this list in Elite Nexus, nothing in the game or its journals, and it stays cleared when Elite Nexus starts again. Clear it when Vista Genomics has nothing left to sell. \"Sold so far\" can't include sales the game didn't list.";

/// What the unsold list says when the game logged sales without their samples (`sales`, oldest first, at least one),
/// after the oldest sample listed was analysed: what happened, then what it means and what to do.
fn unlisted_note(sales: &[Timestamp]) -> (String, &'static str) {
    let date = |t: &Timestamp| t.to_local_string("%-d %b %Y");
    let (first, last) = (sales.first().map(date).unwrap_or_default(), sales.last().map(date).unwrap_or_default());
    let when = if first == last { format!("on {first}") } else { format!("between {first} and {last}") };
    let logged = match sales.len() {
        1 => format!("a sale {when} without listing its samples"),
        n => format!("{n} sales {when} without listing their samples"),
    };
    (format!("The game logged {logged}."), "Elite Nexus can't tell which of these were sold, or for how much. If Vista Genomics has nothing left to sell, use Clear list.")
}

/// The question Clear list asks before it clears `n` samples.
fn clear_question(n: usize) -> String {
    match n {
        1 => "Clear this sample from the list?".to_string(),
        n => format!("Clear these {n} samples from the list?"),
    }
}

/// The unsold Vista Genomics list, with Clear list for samples sold in a sale the game logged without them. Returns the
/// time to clear the list up to, once the commander confirms.
fn unsold(ui: &mut Ui, bio: &ExoBio, confirm: &mut bool) -> Option<Timestamp> {
    let mut clear = None;
    widgets::card(ui, "Unsold Vista Genomics data", |ui| {
        if bio.unsold.is_empty() {
            *confirm = false;
            let title = if bio.cleared.is_some() { "Nothing unsold since you cleared this list." } else { "Everything sold." };
            empty(ui, icon::FLASK, title, "Each species you analyse waits here, with what it should pay, until you sell it at Vista Genomics.");
            widgets::block_gap(ui);
            widgets::card_bottom(ui, |ui| {
                widgets::hairline(ui);
                widgets::kv_list(ui, [("Sold so far", quiet(short_credits(bio.sold_total), bio.sold_total == 0))]);
            });
            return;
        }
        let total = bio.unsold_value();
        widgets::hero(ui, &short_credits(total), &format!("{} estimated payout", widgets::credits(total)), None);
        widgets::block_gap(ui);
        let samples = bio.unsold.len().to_string();
        let sold = short_credits(bio.sold_total);
        let sold_exact = widgets::credits(bio.sold_total);
        widgets::figure_row(ui, &[Figure::new(&samples, "Samples"), Figure::new(&sold, "Sold so far").zero(bio.sold_total == 0).tip(&sold_exact)]);
        let doubtful: Vec<Timestamp> = bio.doubtful_sales().collect();
        if !doubtful.is_empty() {
            widgets::block_gap(ui);
            let (lead, detail) = unlisted_note(&doubtful);
            widgets::callout(ui, Tone::Warn, &lead, detail, "");
        }
        widgets::block_gap(ui);
        // The payouts in a column as wide as the widest, so the "×5" before them line up too.
        let value_w = bio.unsold.iter().map(|r| ui.painter().layout_no_wrap(short_credits(r.expected_payout()), VALUE.font(), pal::TEXT).size().x).fold(0.0, f32::max);
        // A long list scrolls inside the card, so the card beside it keeps its height and the biological signals below
        // stay in reach (GitHub discussion #21).
        widgets::capped_list(ui, "exobio-unsold", UNSOLD_LIST_HEIGHT, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for (i, r) in bio.unsold.iter().rev().enumerate() {
                if i > 0 {
                    widgets::hairline(ui);
                }
                unsold_row(ui, r, value_w);
            }
        });
        widgets::block_gap(ui);
        widgets::card_bottom(ui, |ui| {
            widgets::hairline(ui);
            ui.add_space(space::S12);
            if *confirm {
                ui.label(role::BODY.semibold().text(clear_question(bio.unsold.len())));
                footnote(ui, CLEAR_TIP);
                ui.add_space(space::S8);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = space::S8;
                    if widgets::destructive_button(ui, "Clear").clicked() {
                        clear = bio.clear_point();
                        *confirm = false;
                    }
                    if widgets::ghost_button(ui, "Cancel").clicked() {
                        *confirm = false;
                    }
                });
                ui.add_space(space::S12);
            }
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if !*confirm && widgets::button(ui, "Clear list").on_hover_text(CLEAR_TIP).clicked() {
                        *confirm = true;
                    }
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        ui.vertical(|ui| {
                            ui.add(egui::Label::new(role::SECONDARY.paragraph("Organic data is lost if you die. Sell it at Vista Genomics.")).wrap());
                        });
                    });
                });
            });
        });
    });
    clear
}

/// Space above and below a sample on the unsold list.
const UNSOLD_PAD: f32 = 8.0;

/// A sample on the unsold list: its species over the body it came from, and what it should pay at the right (in a
/// column `value_w` wide), after "×5" when the first-logged bonus is expected.
fn unsold_row(ui: &mut Ui, r: &BioRecord, value_w: f32) {
    ui.add_space(UNSOLD_PAD);
    ui.horizontal(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = space::S8;
            let h = ui.ctx().fonts_mut(|f| f.row_height(&VALUE.font()));
            let value = ui
                .allocate_ui_with_layout(Vec2::new(value_w, h), Layout::right_to_left(Align::Center), |ui| {
                    ui.set_min_width(value_w);
                    ui.label(VALUE.text(short_credits(r.expected_payout())))
                })
                .inner;
            if r.bonus_expected {
                value.on_hover_text(BONUS_TIP);
                badge(ui, "×5", pal::ACCENT).on_hover_text(BONUS_TIP);
            } else {
                value.on_hover_text("Base value");
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| two_lines(ui, &r.species, &r.body_name));
        });
    });
    ui.add_space(UNSOLD_PAD);
}

/// The organism being sampled: its species and where, the samples taken, its colony range and value, how far you are
/// from the samples already taken, and the radar.
fn sampling(ui: &mut Ui, cur: &SampleInProgress, pos: Option<(f64, f64)>, radius: Option<f64>, heading: Option<f64>) {
    ui.add(egui::Label::new(role::HEADING.text(&cur.species)).wrap());
    let under = match variant_name(cur) {
        Some(v) => format!("{v} · {}", cur.body_name),
        None => cur.body_name.clone(),
    };
    ui.add(egui::Label::new(role::SECONDARY.paragraph(under)).wrap());
    widgets::block_gap(ui);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = space::S12;
        widgets::step_dots(ui, 3, usize::from(cur.stage), pal::ACCENT).on_hover_text("Three samples complete the analysis");
        ui.label(role::BODY.semibold().text(format!("Sample {} of 3", cur.stage)));
    });
    let range = cur.colony_range_m.map(f64::from);
    let range_text = range.map(|r| format!("{r:.0} m"));
    let value_text = cur.value.map(short_credits);
    let mut figures = Vec::new();
    if let Some(t) = &range_text {
        figures.push(Figure::new(t, "Colony range").tip("Samples must be at least this far apart"));
    }
    if let Some(t) = &value_text {
        figures.push(Figure::new(t, "Base value").tip("What Vista Genomics pays for it; the first to log a species on a body is paid 5× that"));
    }
    if !figures.is_empty() {
        widgets::block_gap(ui);
        widgets::figure_row(ui, &figures);
    }
    let (Some(p), Some(rad)) = (pos, radius) else {
        widgets::block_gap(ui);
        footnote(ui, "Position appears once you're on the surface.");
        return;
    };
    if cur.points.is_empty() {
        widgets::block_gap(ui);
        footnote(ui, "Sample positions are only recorded while Elite Nexus is running.");
        return;
    }
    let nearest = cur.nearest_sample_m(p, rad).unwrap_or(0.0);
    widgets::block_gap(ui);
    match range {
        Some(r) if nearest < r => {
            widgets::meter(ui, "Nearest sample", &format!("Too close · {nearest:.0} / {r:.0} m"), (nearest / r) as f32, Some(pal::BAD));
            ui.add(egui::Label::new(role::SECONDARY.paragraph(format!("Move another {:.0} m away from the nearest sample", r - nearest))).wrap());
        }
        Some(_) => widgets::meter(ui, "Nearest sample", &format!("{nearest:.0} m · OK to sample"), 1.0, None),
        None => widgets::kv_line(ui, "Nearest sample", role::SECONDARY.semibold().with_color(pal::TEXT).text(format!("{nearest:.0} m"))),
    }
    widgets::block_gap(ui);
    radar(ui, cur, p, rad, heading.unwrap_or(0.0), range.unwrap_or(100.0));
}

/// The variant's own name ("Turquoise"): the game writes it after the species' ("Fungoida Stabitis - Turquoise").
fn variant_name(cur: &SampleInProgress) -> Option<&str> {
    let v = cur.variant.as_deref()?.trim();
    let own = v.strip_prefix(cur.species.as_str()).map_or(v, |rest| rest.trim_start_matches(|c: char| c == '-' || c == '–' || c.is_whitespace()));
    (!own.is_empty()).then_some(own)
}

/// Top-down radar centred on the commander, "up" = current heading.
fn radar(ui: &mut Ui, cur: &SampleInProgress, me: (f64, f64), radius_m: f64, heading_deg: f64, range: f64) {
    let size = ui.available_width().min(320.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let p = ui.painter_at(rect);
    let c = rect.center();
    let r_px = size / 2.0 - 8.0;
    p.circle_filled(c, r_px, pal::FIELD);
    p.circle_stroke(c, r_px, Stroke::new(1.0, pal::SEPARATOR));
    // Offsets of previous samples in metres (local tangent plane: x east, y north).
    let pts: Vec<(f64, f64)> = cur
        .points
        .iter()
        .map(|s| {
            let dlat = (s.lat - me.0).to_radians();
            let dlon = (s.lon - me.1).to_radians();
            let x = dlon * radius_m * me.0.to_radians().cos();
            let y = dlat * radius_m;
            (x, y)
        })
        .collect();
    let max_d = pts.iter().map(|(x, y)| (x * x + y * y).sqrt() + range).fold(range * 1.5, f64::max);
    let scale = r_px as f64 / max_d;
    // rings every colony range
    let mut ring = range;
    while ring < max_d {
        p.circle_stroke(c, (ring * scale) as f32, Stroke::new(1.0, pal::BORDER.gamma_multiply(0.6)));
        ring += range;
    }
    let h = heading_deg.to_radians();
    let to_screen = |(x, y): (f64, f64)| -> Pos2 {
        // rotate world so that heading points up
        let rx = x * h.cos() - y * h.sin();
        let ry = x * h.sin() + y * h.cos();
        Pos2::new(c.x + (rx * scale) as f32, c.y - (ry * scale) as f32)
    };
    for (i, pt) in pts.iter().enumerate() {
        let sp = to_screen(*pt);
        let d = (pt.0 * pt.0 + pt.1 * pt.1).sqrt();
        let inside = d < range;
        let col = if inside { pal::BAD } else { pal::GOOD };
        p.circle_filled(sp, (range * scale) as f32, col.gamma_multiply(0.12));
        p.circle_stroke(sp, (range * scale) as f32, Stroke::new(1.0, col.gamma_multiply(0.7)));
        p.circle_filled(sp, 5.0, col);
        p.text(sp + Vec2::new(8.0, -8.0), egui::Align2::LEFT_BOTTOM, format!("#{}", i + 1), role::LABEL.font(), pal::TEXT);
    }
    // You, in the accent.
    let tri = [c + Vec2::new(0.0, -9.0), c + Vec2::new(6.0, 7.0), c + Vec2::new(-6.0, 7.0)];
    p.add(egui::Shape::convex_polygon(tri.to_vec(), pal::ACCENT, Stroke::NONE));
    p.text(rect.left_top() + Vec2::new(6.0, 4.0), egui::Align2::LEFT_TOP, format!("{:.0} m", max_d), role::LABEL.font(), pal::DIM);
}

/// The bodies in this system with life: what you analysed, what you're sampling and what's likely there.
fn bio_bodies(ui: &mut Ui, gs: &GameState) {
    let Some(sys) = gs.exploration.current_system() else {
        widgets::panel(ui, "Biological signals", "", |_| {}, |ui| empty(ui, icon::PLANT, "No system data.", "It fills in once you arrive in a system and scan it."));
        return;
    };
    let mut bodies: Vec<&Body> = sys.bodies.values().filter(|b| b.bio_signals > 0 || !b.organics.is_empty()).collect();
    bodies.sort_by(|a, b| a.distance_ls.total_cmp(&b.distance_ls));
    let signals: u32 = bodies.iter().map(|b| b.bio_signals).sum();
    let note = match bodies.len() {
        0 => format!("In {}", sys.name),
        n => format!("{} in {} with {} in all", count(n, "body", "bodies"), sys.name, count(signals as usize, "signal", "signals")),
    };
    widgets::panel(ui, "Biological signals", &note, |_| {}, |ui| {
        if bodies.is_empty() {
            empty(ui, icon::PLANT, "No biological signals detected", "FSS-scan the system; bodies with life appear here, DSS-map them to reveal the genera.");
            return;
        }
        bio_table(ui, sys, &bodies);
        ui.add_space(space::S12);
        footnote(
            ui,
            &format!(
                "{} marks a species you analysed, 2/3 the samples of one you're taking. For a genus you haven't sampled: its most likely species, what that pays and how far apart its samples must be; before a DSS map, the species likely there. Those are predictions from the body's conditions, not certain.",
                icon::CHECK
            ),
        );
    });
}

/// Room before a column of tags that follows a column of numbers, whose figures sit against its right edge.
const TAGS_LEAD: f32 = space::S16;

/// The bodies with life, one a row: what they're like, and their genera and species as tags that wrap (GitHub
/// discussion #21), the row as tall as its tags need.
fn bio_table(ui: &mut Ui, sys: &SystemScan, bodies: &[&Body]) {
    let tags: Vec<Vec<(String, Color32, String)>> = bodies.iter().map(|b| genus_tags(b)).collect();
    let ctx = ui.ctx().clone();
    widgets::table(ui, "exobio-bodies", |t| {
        t.vscroll(false)
            .column(Column::exact(150.0).clip(true))
            .column(Column::exact(150.0).clip(true))
            .column(Column::exact(64.0))
            .column(Column::exact(64.0))
            .column(Column::exact(60.0))
            .column(widgets::flex_column(220.0))
            .header(HEAD, |mut h| {
                h.col(|ui| th(ui, "Body"));
                h.col(|ui| th(ui, "Atmosphere"));
                h.col(|ui| widgets::right(ui, |ui| th(ui, "Gravity")));
                h.col(|ui| widgets::right(ui, |ui| th(ui, "Temp")));
                h.col(|ui| widgets::right(ui, |ui| th(ui, "Signals")));
                h.col(|ui| {
                    ui.add_space(TAGS_LEAD);
                    th(ui, "Genera and species");
                });
            })
            .body(|body| {
                let width = body.widths().get(5).copied().unwrap_or(220.0) - TAGS_LEAD;
                let heights: Vec<f32> = tags.iter().map(|t| (widgets::badge_wrap_height(&ctx, t.iter().map(|(s, _, _)| s.as_str()), width) + 2.0 * space::S12).max(ROW)).collect();
                body.heterogeneous_rows(heights.into_iter(), |mut row| {
                    let i = row.index();
                    let b = bodies[i];
                    row.col(|ui| two_lines(ui, b.short_name(&sys.name), b.planet_class.as_deref().unwrap_or("")));
                    row.col(|ui| {
                        ui.label(role::SECONDARY.text(atmosphere(b)));
                    });
                    row.col(|ui| {
                        if let Some(g) = b.gravity_g() {
                            widgets::td_num(ui, format!("{g:.2} g"));
                        }
                    });
                    row.col(|ui| {
                        if let Some(t) = b.temperature_k {
                            widgets::td_num(ui, format!("{t:.0} K"));
                        }
                    });
                    row.col(|ui| {
                        widgets::td_num(ui, b.bio_signals.to_string());
                    });
                    row.col(|ui| {
                        ui.add_space(TAGS_LEAD);
                        widgets::badge_wrap_tips(ui, tags[i].iter().map(|(s, c, tip)| (s.as_str(), *c, tip.as_str())));
                    });
                });
            });
    });
}

/// A body's genera and species as badges (text, colour, tooltip): what you analysed (`GOOD`), what you're sampling (the
/// accent: progress), and for each genus not sampled yet its most likely species; before a DSS map, the species likely
/// there (`DIM`).
fn genus_tags(b: &Body) -> Vec<(String, Color32, String)> {
    let mut out = Vec::new();
    if b.genuses.is_empty() && b.organics.is_empty() {
        let likely = b.likely_species();
        if likely.is_empty() {
            out.push(("Map with the DSS to reveal the genera".to_string(), pal::DIM, String::new()));
        }
        for p in likely.iter().take(4) {
            out.push((format!("{} {:.0}%", p.species, p.likelihood * 100.0), pal::DIM, format!("{} Cr · colony {} m", nexus_data::names::group_digits(p.value), p.colony_range_m)));
        }
    }
    let sampled = |o: &nexus_model::exploration::OrganicSpecies| {
        if o.analysed { (format!("{} {}", icon::CHECK, o.species), pal::GOOD, String::new()) } else { (format!("{} {}/3", o.species, o.samples), pal::ACCENT, String::new()) }
    };
    for (i, g) in b.genuses.iter().enumerate() {
        match b.organics.iter().find(|o| o.genus.eq_ignore_ascii_case(g)) {
            Some(o) => out.push(sampled(o)),
            None => {
                // Not sampled yet: the most likely species of this genus. Predictions name genera as the exobiology data
                // does (English); `g` is in the game's language.
                let known = b.dss_genus(i);
                let key = known.map_or(g.as_str(), |x| x.name);
                let guess = b.predictions.iter().find(|p| p.genus.eq_ignore_ascii_case(key));
                let range = known.map(|x| x.colony_range_m).or_else(|| nexus_data::exobio::colony_range_m(g)).map(|r| format!(" · {r} m")).unwrap_or_default();
                match guess {
                    Some(p) => out.push((format!("{}? {}{range}", p.species, short_credits(p.value)), pal::TEXT, String::new())),
                    None => out.push((format!("{g}{range}"), pal::TEXT, String::new())),
                }
            }
        }
    }
    // Sampled where no DSS map named the genus (sampled without mapping first, or named in another language).
    for o in b.organics.iter().filter(|o| !b.genuses.iter().any(|g| o.genus.eq_ignore_ascii_case(g))) {
        out.push(sampled(o));
    }
    out
}

/// A cell or a list row on two lines: a name in Medium over what it is in `DIM`, each cut short if it must be, the two
/// centred on the row.
fn two_lines(ui: &mut Ui, name: &str, under: &str) {
    let line = |r: Role| ui.ctx().fonts_mut(|f| f.row_height(&r.font()));
    let h = line(NAME) + if under.is_empty() { 0.0 } else { line(role::SECONDARY) };
    ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), h), Layout::top_down(Align::Min), |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.add(egui::Label::new(NAME.text(name)).truncate());
        if !under.is_empty() {
            ui.add(egui::Label::new(role::SECONDARY.text(under)).truncate());
        }
    });
}

/// A body's atmosphere in a few words ("Thin carbon dioxide"), or a dash for none.
fn atmosphere(b: &Body) -> String {
    match b.atmosphere.as_deref().map(str::trim).filter(|a| !a.is_empty()) {
        None => "—".into(),
        Some(a) => capitalised(a.strip_suffix(" atmosphere").unwrap_or(a)),
    }
}

/// `s` with its first letter a capital.
fn capitalised(s: &str) -> String {
    let mut chars = s.chars();
    chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

/// "1 body", "5 bodies".
fn count(n: usize, one: &str, many: &str) -> String {
    format!("{} {}", nexus_data::names::group_digits(n as i64), if n == 1 { one } else { many })
}

/// A row's value, in `DIM` when it's a zero or nothing yet.
fn quiet(text: String, zero: bool) -> RichText {
    let t = RichText::new(text);
    if zero { t.color(pal::DIM) } else { t }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(species: &str, ts: i64) -> BioRecord {
        BioRecord {
            ts: Timestamp(ts),
            genus: "Stratum".into(),
            species: species.into(),
            species_symbol: String::new(),
            variant: None,
            system_address: 100,
            system: "Alpha".into(),
            body_id: 2,
            body_name: "Alpha 2".into(),
            value: 19_010_800,
            bonus_expected: false,
        }
    }

    #[test]
    fn says_what_the_game_left_out() {
        let day = |t: Timestamp| t.to_local_string("%-d %b %Y");
        // Noon UTC on 12 and 14 November 2026.
        let (a, b) = (Timestamp(1_794_484_800), Timestamp(1_794_657_600));
        assert_eq!(
            unlisted_note(&[a]),
            (
                format!("The game logged a sale on {} without listing its samples.", day(a)),
                "Elite Nexus can't tell which of these were sold, or for how much. If Vista Genomics has nothing left to sell, use Clear list."
            )
        );
        assert!(unlisted_note(&[a, Timestamp(a.0 + 6), Timestamp(a.0 + 12)]).0.starts_with(&format!("The game logged 3 sales on {} without listing their samples", day(a))));
        assert!(unlisted_note(&[a, b]).0.starts_with(&format!("The game logged 2 sales between {} and {} without", day(a), day(b))));
        assert_eq!(clear_question(1), "Clear this sample from the list?");
        assert_eq!(clear_question(74), "Clear these 74 samples from the list?");
    }

    #[test]
    fn a_variant_reads_without_its_species() {
        let mut cur = SampleInProgress {
            genus: "Fungoida".into(),
            species: "Fungoida Stabitis".into(),
            species_symbol: String::new(),
            variant: Some("Fungoida Stabitis - Turquoise".into()),
            system_address: 1,
            body_id: 2,
            body_name: "Esker Vale A 3 a".into(),
            points: Vec::new(),
            stage: 2,
            started: Timestamp(0),
            colony_range_m: Some(300),
            value: Some(2_680_300),
        };
        assert_eq!(variant_name(&cur), Some("Turquoise"));
        cur.variant = Some("Turquoise".into());
        assert_eq!(variant_name(&cur), Some("Turquoise"));
        cur.variant = Some("Fungoida Stabitis".into());
        assert_eq!(variant_name(&cur), None);
        cur.variant = None;
        assert_eq!(variant_name(&cur), None);
    }

    /// The unsold card drawn headless, with its buttons and text found the way a screen reader finds them.
    struct Card {
        ctx: egui::Context,
        bio: ExoBio,
        confirm: bool,
        /// What a confirmed Clear returned.
        cleared: Option<Timestamp>,
        /// The buttons of the last drawing: label and centre.
        buttons: Vec<(String, egui::Pos2)>,
        /// Every text of the last drawing.
        texts: Vec<String>,
    }

    impl Card {
        fn new(bio: ExoBio) -> Card {
            let ctx = egui::Context::default();
            crate::theme::install(&ctx);
            ctx.enable_accesskit();
            let mut card = Card { ctx, bio, confirm: false, cleared: None, buttons: Vec::new(), texts: Vec::new() };
            card.draw(Vec::new());
            card
        }

        fn draw(&mut self, events: Vec<egui::Event>) {
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(700.0, 900.0))), events, ..Default::default() };
            let Card { ctx, bio, confirm, cleared, .. } = self;
            let mut out = ctx.run_ui(input, |ui| {
                if let Some(t) = unsold(ui, bio, confirm) {
                    *cleared = Some(t);
                }
            });
            out.textures_delta.clear();
            let nodes = out.platform_output.accesskit_update.map(|u| u.nodes).unwrap_or_default();
            self.buttons = nodes
                .iter()
                .filter(|(_, n)| n.role() == egui::accesskit::Role::Button)
                .filter_map(|(_, n)| Some((n.label()?.to_string(), n.bounds()?)))
                .map(|(label, b)| (label, egui::pos2(((b.x0 + b.x1) / 2.0) as f32, ((b.y0 + b.y1) / 2.0) as f32)))
                .collect();
            self.texts = nodes.iter().filter_map(|(_, n)| n.label().or_else(|| n.value()).map(str::to_string)).collect();
        }

        fn buttons(&self) -> Vec<&str> {
            let mut labels: Vec<&str> = self.buttons.iter().map(|(l, _)| l.as_str()).collect();
            labels.sort_unstable();
            labels
        }

        fn shows(&self, text: &str) -> bool {
            self.texts.iter().any(|t| t.contains(text))
        }

        fn click(&mut self, label: &str) {
            let pos = self.buttons.iter().find(|(l, _)| l == label).unwrap_or_else(|| panic!("no {label} button in {:?}", self.buttons)).1;
            let button = |pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::default() };
            self.draw(vec![egui::Event::PointerMoved(pos), button(true)]);
            self.draw(vec![button(false)]);
            self.draw(Vec::new());
        }
    }

    /// Clear list asks first; Cancel leaves the list alone; Clear gives the newest of the samples and the unlisted
    /// sales, and the list cleared there is empty and says so.
    #[test]
    fn the_unsold_card_clicked_through() {
        let bio = ExoBio { unsold: vec![record("Stratum Tectonicas", 100), record("Bacterium Cerbrus", 200)], unlisted_sales: vec![Timestamp(300)], ..Default::default() };
        let mut card = Card::new(bio);
        assert!(card.shows("The game logged a sale on"), "{:?}", card.texts);
        assert_eq!(card.buttons(), ["Clear list"]);
        card.click("Clear list");
        assert!(card.shows("Clear these 2 samples from the list?"), "{:?}", card.texts);
        assert!(card.shows("nothing in the game or its journals"));
        assert_eq!(card.buttons(), ["Cancel", "Clear"]);
        card.click("Cancel");
        assert_eq!((card.buttons(), card.cleared), (vec!["Clear list"], None));
        card.click("Clear list");
        card.click("Clear");
        assert_eq!(card.cleared, Some(Timestamp(300)));
        // The app clears the model's list there.
        card.bio.clear(Timestamp(300));
        card.draw(Vec::new());
        assert!(card.buttons().is_empty());
        assert!(card.shows("Nothing unsold since you cleared this list."), "{:?}", card.texts);

        // No unlisted sale: Clear list is there all the same, without the note.
        let card = Card::new(ExoBio { unsold: vec![record("Stratum Tectonicas", 100)], ..Default::default() });
        assert_eq!(card.buttons(), ["Clear list"]);
        assert!(!card.shows("The game logged"));
        assert!(Card::new(ExoBio::default()).shows("Everything sold."));
    }
}
