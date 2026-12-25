use crate::charts;
use crate::theme::{pal, role, space, Role, Weight};
use crate::widgets::{self, Figure, Tone, badge, empty, footnote, short_credits, th};
use egui::{Align, Color32, Layout, Pos2, RichText, Sense, Stroke, Ui, Vec2};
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
    /// The search asked for last (species, radius), and the one the results shown belong to: they differ while a new
    /// search runs and the last results stay up.
    searched: Option<(&'static str, u32)>,
    results_for: Option<(&'static str, u32)>,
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
            results_for: None,
            known: KnownSpecies { radius: 50, systems: 25, min_value: 5_000_000, job: Slot::default() },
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
/// A table's heading row and its rows with a name over a second line.
const HEAD: f32 = 30.0;
const ROW: f32 = 44.0;
/// A name in a list or a table: 14 pt Medium.
const NAME: Role = Role { weight: Weight::Medium, ..role::BODY };
/// An amount in a list or a table: 14 pt SemiBold with tabular figures, in gold.
const VALUE: Role = role::BODY.semibold().tabular().with_color(pal::GOLD);
/// What a sample's payout says when the first-logged bonus is expected.
const BONUS_TIP: &str = "Includes the first-logged bonus (5× total)";

impl ExobioUi {
    /// Another commander is shown: a Clear list waiting for its second click was for the one before's list, and the
    /// planets found were found around them.
    pub fn forget_commander(&mut self) {
        self.confirm_clear = false;
        self.job = Slot::default();
        self.searched = None;
        self.results_for = None;
        self.known.job = Slot::default();
    }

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

/// The page's tabs, drawn in its header bar (`widgets::page_tabs`).
pub const TABS: [(Tab, &str); 2] = [(Tab::ThisSystem, "This system"), (Tab::Find, "Find planets")];

pub fn show(ui: &mut Ui, gs: &GameState, st: &mut ExobioUi, spansh: &nexus_spansh::Spansh, rt: &tokio::runtime::Handle, db: Option<&nexus_galaxy::GalaxyDb>) -> Option<ExoAction> {
    if let Some(t) = widgets::page_tabs(ui, st.tab, &TABS) {
        st.tab = t;
    }
    match st.tab {
        Tab::ThisSystem => {
            let clear = show_page(ui, gs, &mut st.confirm_clear);
            widgets::page_gap(ui);
            bio_bodies(ui, gs);
            clear.map(ExoAction::ClearUnsold)
        }
        Tab::Find => {
            if let Some(s) = widgets::choices(ui, st.strategy, &STRATEGIES, 320.0) {
                st.strategy = s;
            }
            widgets::page_gap(ui);
            match st.strategy {
                Strategy::Bonus => bonus_hunt(ui, gs, st, spansh, rt, db),
                Strategy::Known => known_species(ui, gs, st, spansh, rt),
            }
        }
    }
}

/// The two ways to pick planets, as cards that say what each is for.
const STRATEGIES: [widgets::Choice<'static, Strategy>; 2] = [
    widgets::Choice {
        value: Strategy::Bonus,
        icon: icon::SPARKLE,
        title: "Bonus hunt: no one's been",
        detail: "Planets where a valuable species should grow and nobody has a record of sampling it. Be the first to log it and it pays 5× (the first-logged bonus), but the species there is predicted, not certain.",
    },
    widgets::Choice {
        value: Strategy::Known,
        icon: icon::PLANT,
        title: "Sure value: species on record",
        detail: "Planets where commanders have already logged valuable species. You know what's there, so the payout is certain, but someone logged it before you: expect the base value, the bonus has most likely been claimed.",
    },
];

/// The bonus hunt: where a valuable species should grow and nobody sharing data has mapped or sampled (see untouched.rs
/// for what that can and cannot prove). What to search and how to filter what it found share one card.
fn bonus_hunt(ui: &mut Ui, gs: &GameState, st: &mut ExobioUi, spansh: &nexus_spansh::Spansh, rt: &tokio::runtime::Handle, db: Option<&nexus_galaxy::GalaxyDb>) -> Option<ExoAction> {
    if st.job.tick() {
        st.shown = ROWS;
        st.results_for = st.searched;
    }
    let targets = untouched::targets();
    let cur = targets.get(st.target).or(targets.first()).copied();
    let origin = gs.location.star_pos;
    let busy = st.job.busy();
    let counts = match &st.job.last {
        Some(Ok((list, _))) => {
            let no_record = list.iter().filter(|c| c.evidence == Evidence::NoTrace).count();
            Some((no_record, list.len() - no_record))
        }
        _ => None,
    };
    let mut search = false;
    widgets::filter_card(ui, |f| {
        f.field("Species", "Species worth 10 M Cr or more, the most valuable first, with what each pays the first to log it", |ui| {
            if let Some(cur) = cur {
                let picked = format!("{} · {} first logged", cur.name, short_credits(nexus_data::bio_predict::payout(cur.value, true)));
                widgets::select(ui, "untouched-species", &picked, 300.0, |ui| {
                    for (i, s) in targets.iter().enumerate() {
                        ui.selectable_value(&mut st.target, i, format!("{} · {} ({} first logged)", s.name, short_credits(s.value), short_credits(nexus_data::bio_predict::payout(s.value, true))));
                    }
                });
            }
        });
        f.field(
            "Within",
            "How far from you to look. The search reads the nearest planets first, up to 2,000 of them (or until 200 are worth trying), which keeps it quick: what it found says how far out it got.",
            |ui| {
                widgets::segmented(ui, &mut st.radius, &[(250, "250 ly"), (500, "500 ly"), (1000, "1,000 ly"), (2000, "2,000 ly")]);
            },
        );
        f.action(|ui| {
            if busy {
                widgets::busy_tall(ui, "Searching…");
            } else {
                search = ui
                    .add_enabled_ui(origin.is_some(), |ui| widgets::action_tall(ui, &format!("{} Search", icon::MAGNIFYING_GLASS), widgets::Action::Primary))
                    .inner
                    .on_disabled_hover_text("Where you are isn't known yet: the game says when you log in and after every jump.")
                    .clicked();
            }
        });
        // What it found, filtered at once, no new search: on a row of its own.
        if let Some((no_record, mapped)) = counts {
            f.ui.end_row();
            f.field("Show", "Which planets to list, by what's on record about them", |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = space::S8;
                    widgets::chip_toggle(ui, &mut st.filters.no_record, &format!("No record ({no_record})")).on_hover_text(Evidence::NoTrace.explain());
                    widgets::chip_toggle(ui, &mut st.filters.mapped, &format!("Mapped, no samples ({mapped})")).on_hover_text(Evidence::GenusConfirmed.explain());
                });
            });
            f.field("Chance", "How likely the species is there, at least: the genus's odds on such a planet, times the species' share of it", |ui| {
                let mut pct = (st.filters.min_chance * 100.0).round() as u32;
                if widgets::segmented(ui, &mut pct, &[(0, "Any"), (50, "50 %+"), (80, "80 %+")]) {
                    st.filters.min_chance = pct as f32 / 100.0;
                }
            });
            f.field("From the star", "How far the planet is from the arrival star, at most", |ui| {
                widgets::segmented(ui, &mut st.filters.max_ls, &[(0, "Any"), (25_000, "≤ 25,000 ls"), (5_000, "≤ 5,000 ls")]);
            });
            f.field("Gravity", "The planet's gravity, at most", |ui| {
                let mut g10 = (st.filters.max_g * 10.0).round() as u32;
                if widgets::segmented(ui, &mut g10, &[(0, "Any"), (10, "≤ 1 g"), (5, "≤ 0.5 g")]) {
                    st.filters.max_g = g10 as f32 / 10.0;
                }
            });
        }
    });
    if (search || std::mem::take(&mut st.autorun))
        && !busy
        && let (Some(origin), Some(species)) = (origin, cur)
    {
        // Collect plenty, so the filters have something to choose from.
        let q = untouched::Query { species, origin, radius_ly: f64::from(st.radius), limit: 200 };
        st.searched = Some((species.name, st.radius));
        let sp = spansh.clone();
        let db = db.cloned();
        st.job.run_async(ui.ctx(), rt, async move {
            let footfalled = move |name: &str| db.as_ref().and_then(|d| d.body_by_name(name).ok().flatten()).is_some_and(|b| b.was_footfalled.is_some_and(|s| s.value));
            untouched::find(&sp, &q, footfalled).await
        });
    }
    widgets::page_gap(ui);
    let busy = st.job.busy();
    let looking = st.searched.map(|(n, r)| format!("Looking for {n} within {} ly", group(r as usize))).unwrap_or_default();
    let mut action = None;
    match &st.job.last {
        None if busy => widgets::loading(ui, true, &looking, "", |_| {}),
        None => widgets::results_note(ui, "exobio.untouched-start", "Pick a species and a range, then Search. Every planet that suits it is checked against everything commanders have shared through EDDN.", "", ""),
        Some(Err(e)) => widgets::loading(ui, busy, &looking, "", |ui| widgets::banner(ui, Tone::Warn, "The search failed.", e)),
        Some(Ok((list, stats))) => {
            let (name, radius) = st.results_for.unwrap_or(("", st.radius));
            let genus = targets.iter().find(|s| s.name == name).map_or("the genus", |s| s.genus);
            widgets::loading(ui, busy, &looking, "The planets found last stay until the new ones come", |ui| {
                let found = Found { list, stats, name, genus, radius };
                bonus_results(ui, gs, &found, &st.filters, &mut st.shown, &mut action);
            });
        }
    }
    action
}

/// What a bonus hunt found, and for which search.
struct Found<'a> {
    list: &'a [Candidate],
    stats: &'a Stats,
    /// The species searched for, and its genus.
    name: &'a str,
    genus: &'a str,
    radius: u32,
}

/// What a bonus hunt found: what was searched, where the bonus may still be, and the planets to try that `filters`
/// keep, `rows` of them in view.
fn bonus_results(ui: &mut Ui, gs: &GameState, found: &Found, filters: &Filters, rows: &mut usize, action: &mut Option<ExoAction>) {
    let (list, s) = (found.list, found.stats);
    let shown: Vec<&Candidate> = list.iter().filter(|c| filters.keep(c)).collect();
    let matched = if s.matched >= 10_000 { "10,000+".to_string() } else { group(s.matched as usize) };
    widgets::results_line(
        ui,
        "exobio.untouched",
        &format!("Within {} ly, Spansh lists {matched} planets where {} can grow.", group(found.radius as usize), found.name),
        &count(shown.len(), "planet to try", "planets to try"),
    );
    widgets::page_gap(ui);
    funnel(ui, found);
    widgets::page_gap(ui);
    let n = shown.len().min(TOUR_PLANETS);
    let mut tour = false;
    widgets::panel(
        ui,
        "Planets to try",
        "Best first, weighing what the species pays, its chance and how far it is",
        |ui| {
            if n > 0 {
                tour = widgets::button(ui, &format!("{} Tour the best {n}", icon::PATH)).on_hover_text("A route through the best of these, nearest first, on the Navigation page").clicked();
            }
        },
        |ui| {
            if shown.is_empty() {
                let hint = if list.is_empty() {
                    "Every planet with these conditions in range has a record of someone mapping or sampling it. Try a larger range: the further from the bubble, the more untouched planets."
                } else {
                    "The filters hide every planet found. Loosen them above."
                };
                empty(ui, icon::PLANET, "No planets to show", hint);
                return;
            }
            candidates_table(ui, &shown[..shown.len().min(*rows)], action);
            if shown.len() > *rows {
                ui.add_space(space::S12);
                if widgets::button(ui, &format!("Show {} more", (shown.len() - *rows).min(ROWS))).clicked() {
                    *rows += ROWS;
                }
            }
        },
    );
    if tour {
        *action = Some(ExoAction::Follow(bonus_tour(gs, found.name, &shown[..n])));
    }
}

/// What the search found: the planets it checked as parts of a bar, then a line each for what's on record about them
/// (where the bonus may still be, and why it's probably gone from the rest), and where the records come from.
fn funnel(ui: &mut Ui, found: &Found) {
    let (s, name, genus) = (found.stats, found.name, found.genus);
    let no_record = found.list.iter().filter(|c| c.evidence == Evidence::NoTrace).count();
    let mapped = found.list.len() - no_record;
    let mut parts: Vec<(&str, usize, String)> = vec![
        ("No record", no_record, "have no record of anyone mapping or sampling them: your best chance at the bonus".into()),
        ("Mapped, no samples", mapped, format!("were mapped by someone ({genus} confirmed) but have no samples on record: the bonus may be gone")),
        ("Samples on record", s.sampled, "have samples on record: someone has probably claimed the bonus".into()),
        ("Mapped without it", s.mapped_without, format!("were mapped and {genus} isn't there")),
        (
            "Populated",
            s.populated,
            match &s.population_unchecked {
                None => "are in populated systems, where there's no bonus".into(),
                Some(e) => format!("are in populated systems, where there's no bonus. Not all were checked, as Spansh's systems search failed ({e}): planets in populated systems may be listed as if their systems were empty"),
            },
        ),
    ];
    if s.footfalled > 0 {
        parts.push(("Landed on", s.footfalled, "were landed on, according to your journal or EDDN".into()));
    }
    if s.ruled_out > 0 {
        parts.push(("Ruled out", s.ruled_out, format!("don't suit {name} after all")));
    }
    let checked = parts.iter().map(|p| p.1).sum::<usize>().max(1) as f64;
    // A bar takes six parts at most: the last ones share the sixth, and its colour.
    let mut bar: Vec<(String, usize)> = Vec::new();
    for (i, (short, n, _)) in parts.iter().enumerate() {
        match bar.last_mut() {
            Some(last) if i >= 6 => {
                last.0 = format!("{}, {}", last.0, short.to_lowercase());
                last.1 += n;
            }
            _ => bar.push((short.to_string(), *n)),
        }
    }
    let shares: Vec<charts::Share> = bar
        .into_iter()
        .map(|(name, n)| charts::Share { detail: format!("{} · {}", count(n, "planet", "planets"), charts::share_text(n as f64, checked)), name, value: n as f64 })
        .collect();
    // The card names what it counts itself: the results line above it may be closed.
    let checked_what = format!("The {} nearest planets, out to {:.0} ly, by what's on record about them", group(s.examined), s.reach_ly);
    widgets::panel(ui, "What the search found", &checked_what, |_| {}, |ui| {
        charts::share_bar(ui, "exobio-funnel", &shares, false);
        ui.add_space(space::S12);
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = space::S8;
            for (i, (_, n, text)) in parts.iter().enumerate() {
                funnel_row(ui, charts::series_color(i.min(5)), *n, text);
            }
        });
        widgets::block_gap(ui);
        footnote(
            ui,
            "This is only what commanders share through EDDN (EDMC, EDDiscovery…), collected by Spansh. Anyone who sampled without such a tool, or who already had the species in their codex for this region, left no record, so nothing here is guaranteed.",
        );
    });
}

/// How wide the funnel's counts are: room for "10,000".
const COUNT_W: f32 = 52.0;

/// A line of the funnel: its colour on the bar, how many planets, and what became of them.
fn funnel_row(ui: &mut Ui, color: Color32, n: usize, text: &str) {
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = space::S12;
        let line = role::SECONDARY.line;
        let (key, _) = ui.allocate_exact_size(Vec2::new(8.0, line), Sense::hover());
        ui.painter().circle_filled(key.center(), 4.0, color);
        ui.allocate_ui_with_layout(Vec2::new(COUNT_W, line), Layout::right_to_left(Align::Center), |ui| {
            ui.set_min_width(COUNT_W);
            ui.label(role::SECONDARY.semibold().tabular().with_color(pal::TEXT).text(group(n)));
        });
        ui.add(egui::Label::new(role::SECONDARY.paragraph(text)).wrap());
    });
}

/// Where the bonus hunt's planets show: the planet over its system (with its copy button) and what's on record about
/// it, how far it is from you and from its star, its gravity, the chance of the species and what it would pay, and how
/// fresh Spansh's data is.
fn candidates_table(ui: &mut Ui, list: &[&Candidate], action: &mut Option<ExoAction>) {
    widgets::table(ui, "untouched", |t| {
        t.vscroll(false)
            .column(widgets::flex_column(200.0))
            .column(Column::exact(72.0))
            .column(Column::exact(88.0))
            .column(Column::exact(64.0))
            .column(Column::exact(64.0))
            .column(Column::exact(104.0))
            .column(Column::exact(84.0))
            .column(Column::exact(36.0))
            .header(HEAD, |mut h| {
                h.col(|ui| th(ui, "Planet"));
                for t in ["Distance", "From star", "Gravity", "Chance", "If first logged", "Last data"] {
                    h.col(|ui| widgets::right(ui, |ui| th(ui, t)));
                }
                h.col(|_| {});
            })
            .body(|body| {
                body.rows(ROW, list.len(), |mut row| {
                    let c = list[row.index()];
                    let short = c.body.strip_prefix(&c.system).map(str::trim).filter(|s| !s.is_empty()).unwrap_or(&c.body);
                    let tag = if c.evidence == Evidence::NoTrace { pal::GOOD } else { pal::WARN };
                    row.col(|ui| {
                        let name = widgets::NameCell::new(icon::PLANET, short).tag(c.evidence.label(), tag).system(&c.system).show(ui).on_hover_text(format!(
                            "{} · {:.0} K · {} biological signal{}\n\n{}\n\nClick to copy the system's name.",
                            c.atmosphere,
                            c.temperature_k.unwrap_or(0.0),
                            c.bio_signals,
                            if c.bio_signals == 1 { "" } else { "s" },
                            c.evidence.explain()
                        ));
                        // The name is a link: it copies the system, as the button under it does.
                        if name.clicked() {
                            ui.ctx().copy_text(c.system.clone());
                            widgets::toast(ui.ctx(), format!("Copied {}", c.system));
                        }
                    });
                    row.col(|ui| {
                        widgets::td_num(ui, format!("{:.0} ly", c.distance_ly));
                    });
                    row.col(|ui| {
                        widgets::td_num(ui, c.distance_ls.map(|d| format!("{} ls", group(d.round() as usize))).unwrap_or_else(|| "?".into()));
                    });
                    row.col(|ui| {
                        widgets::td_num(ui, c.gravity_g.map(|g| format!("{g:.2} g")).unwrap_or_else(|| "?".into()));
                    });
                    row.col(|ui| {
                        widgets::td_num(ui, format!("{:.0}%", c.chance * 100.0));
                    });
                    row.col(|ui| {
                        widgets::right(ui, |ui| ui.label(VALUE.text(short_credits(c.value_first_logged))));
                    });
                    row.col(|ui| {
                        widgets::td_num(ui, role::SECONDARY.text(c.last_data.map(|t| widgets::ago(nexus_journal::Timestamp(t))).unwrap_or_else(|| "?".into())))
                            .on_hover_text("Newest data Spansh has about this planet");
                    });
                    row.col(|ui| {
                        if widgets::icon_button(ui, icon::PATH, "Plot a route there").clicked() {
                            *action = Some(ExoAction::PlotTo(c.system.clone()));
                        }
                    });
                });
            });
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
    let summary = format!("{} · {species} · up to {} if first logged", count(list.len(), "planet", "planets"), short_credits(total));
    tours::tour_through("Bonus hunt", summary, gs.location.star_pos, tours::jump_range(gs), stops)
}

/// Round values the Sure value search's − and + step through: light years, stops, and millions of credits.
const RADII: [f64; 6] = [25.0, 50.0, 100.0, 250.0, 500.0, 1000.0];
const STOPS: [f64; 8] = [10.0, 25.0, 50.0, 100.0, 250.0, 500.0, 1000.0, 2000.0];
const WORTH: [f64; 8] = [1.0, 2.0, 5.0, 10.0, 20.0, 50.0, 100.0, 200.0];

/// "Sure value": Spansh's exobiology planner, planets with species already on record.
fn known_species(ui: &mut Ui, gs: &GameState, st: &mut ExobioUi, spansh: &nexus_spansh::Spansh, rt: &tokio::runtime::Handle) -> Option<ExoAction> {
    let k = &mut st.known;
    k.job.tick();
    let busy = k.job.busy();
    let mut search = false;
    widgets::filter_card(ui, |f| {
        f.field("Within", "Spansh searches up to 1,000 ly around you.", |ui| {
            widgets::whole_field(ui, &mut k.radius, limits::RADIUS_LY, widgets::Steps::Through(&RADII), " ly");
        });
        f.field("Stops", "Spansh plans up to 2,000 systems.", |ui| {
            widgets::whole_field(ui, &mut k.systems, limits::SYSTEMS, widgets::Steps::Through(&STOPS), "");
        });
        f.field("Planets worth at least", "Up to 200 M Cr: Elite Nexus's own cap, not Spansh's, as hardly any planet's species are worth more.", |ui| {
            let mut m = k.min_value as f64 / 1e6;
            if widgets::number_field(ui, &mut m, 0.0..=200.0, widgets::Steps::Through(&WORTH), 1, " M Cr").changed() {
                k.min_value = (m * 1e6).round() as u64;
            }
        });
        f.action(|ui| search = widgets::search_action(ui, "Search", busy.then_some("Searching…")));
    });
    if (search || std::mem::take(&mut st.autorun)) && !busy {
        let req = nexus_spansh::ExobiologyRouteRequest::new(gs.location.system.clone(), tours::jump_range(gs)).radius(k.radius).max_results(k.systems).min_value(k.min_value);
        let sp = spansh.clone();
        k.job.run_async(ui.ctx(), rt, async move { tours::known_species(&sp, req).await });
    }
    widgets::page_gap(ui);
    let busy = k.job.busy();
    let looking = "Asking Spansh for a route";
    let mut action = None;
    match &k.job.last {
        None if busy => widgets::loading(ui, true, looking, "", |_| {}),
        None => {
            let from = if gs.location.system.is_empty() { "where you are".to_string() } else { gs.location.system.clone() };
            widgets::results_note(ui, "exobio.known-start", &format!("From {from}, Spansh plans a route through the planets where commanders logged species worth this much. Choose how far, how many stops and how much, then Search."), "", "");
        }
        Some(Err(e)) => widgets::loading(ui, busy, looking, "", |ui| widgets::banner(ui, Tone::Warn, "The search failed.", e)),
        Some(Ok(t)) if t.is_empty() => widgets::loading(ui, busy, looking, "", |ui| {
            widgets::card(ui, "", |ui| {
                empty(ui, icon::PLANT, &format!("No species on record within {} ly", group(t.radius as usize)), &format!("Spansh found no planets with logged species worth this much{}. Lower the value, or search from somewhere else.", if t.widened_from.is_some() { ", even with the search widened" } else { "" }));
            });
        }),
        Some(Ok(t)) => widgets::loading(ui, busy, looking, "The route found last stays until the new one comes", |ui| action = known_results(ui, t)),
    }
    action
}

/// The route Sure value found: what it holds, the systems in order with their planets and species, and where it comes
/// from.
fn known_results(ui: &mut Ui, t: &Tour) -> Option<ExoAction> {
    let stops: Vec<&nexus_spansh::ScanSystem> = t.route.systems.iter().filter(|s| !s.bodies.is_empty()).collect();
    widgets::results_note(
        ui,
        "exobio.known",
        &format!("Systems within {} ly with planets where commanders logged species, in the order to fly them.", group(t.radius as usize)),
        "",
        &count(stops.len(), "system", "systems"),
    );
    if let Some(asked) = t.widened_from {
        widgets::page_gap(ui);
        widgets::banner(ui, Tone::Info, &format!("Nothing within {asked} ly, so the search was widened to {} ly.", t.radius), "");
    }
    widgets::page_gap(ui);
    let (mut follow, mut open) = (false, false);
    widgets::panel(
        ui,
        "Species on record",
        "Certain, but someone logged them before you: expect the base value",
        |ui| {
            ui.horizontal(|ui| {
                follow = widgets::button(ui, &format!("{} Follow this route", icon::NAVIGATION_ARROW)).on_hover_text("Shows it on the Navigation page and copies the next system after every jump").clicked();
                ui.add_space(space::S8);
                open = widgets::link(ui, &format!("Open on Spansh {}", icon::ARROW_SQUARE_OUT)).on_hover_text(t.web_url.as_str()).clicked();
            });
        },
        |ui| {
            let systems = stops.len().to_string();
            let planets = t.route.body_count().to_string();
            let value = short_credits(t.route.total_value() as i64);
            let jumps = t.route.total_jumps().to_string();
            widgets::figure_row(
                ui,
                &[
                    Figure::new(&systems, "Systems"),
                    Figure::new(&planets, "Planets"),
                    Figure::new(&value, "At base value").tip("About what the species on record pay together, without the first-logged bonus"),
                    Figure::new(&jumps, "Jumps").tip("Spansh's estimate for your jump range"),
                ],
            );
            widgets::block_gap(ui);
            known_table(ui, &stops);
            widgets::block_gap(ui);
            footnote(ui, "Route data © Spansh (spansh.co.uk)");
        },
    );
    if open {
        ui.ctx().open_url(egui::OpenUrl::new_tab(&t.web_url));
    }
    follow.then(|| ExoAction::Follow(t.planned("Exobiology")))
}

/// Space between two planets of a system in the Sure value table.
const PLANET_GAP: f32 = 6.0;

/// The Sure value route's systems: the order, the system (with its copy button), what its species pay together, and each
/// planet with its distance from the star and its species, the row as tall as they need.
fn known_table(ui: &mut Ui, stops: &[&nexus_spansh::ScanSystem]) {
    let ctx = ui.ctx().clone();
    let lines: Vec<Vec<(String, String)>> = stops.iter().map(|s| planet_lines(s)).collect();
    widgets::table(ui, "known-species", |t| {
        t.vscroll(false)
            .column(Column::exact(32.0))
            .column(Column::exact(230.0).clip(true))
            .column(Column::exact(96.0))
            .column(widgets::flex_column(240.0))
            .header(HEAD, |mut h| {
                h.col(|ui| widgets::right(ui, |ui| th(ui, "#")));
                h.col(|ui| th(ui, "System"));
                h.col(|ui| widgets::right(ui, |ui| th(ui, "Base value")));
                h.col(|ui| {
                    ui.add_space(TAGS_LEAD);
                    th(ui, "Planets and species on record");
                });
            })
            .body(|body| {
                let width = body.widths().get(3).copied().unwrap_or(240.0) - TAGS_LEAD;
                let heights: Vec<f32> = lines.iter().map(|l| (planets_height(&ctx, l, width) + 2.0 * space::S12).max(ROW)).collect();
                body.heterogeneous_rows(heights.into_iter(), |mut row| {
                    let i = row.index();
                    let s = stops[i];
                    row.col(|ui| {
                        widgets::td_num(ui, role::SECONDARY.text((i + 1).to_string()));
                    });
                    row.col(|ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = space::S4;
                            ui.label(NAME.text(&s.name));
                            widgets::copy_icon(ui, &s.name);
                        });
                    });
                    row.col(|ui| {
                        widgets::right(ui, |ui| ui.label(VALUE.text(short_credits(s.value() as i64))));
                    });
                    row.col(|ui| {
                        ui.add_space(TAGS_LEAD);
                        planets_cell(ui, &lines[i], width);
                    });
                });
            });
    });
}

/// A Sure value system's planets: each as "B 3 · 1,097 ls", then its species with what each pays.
fn planet_lines(s: &nexus_spansh::ScanSystem) -> Vec<(String, String)> {
    s.bodies
        .iter()
        .map(|b| {
            let short = b.name.strip_prefix(&s.name).map(str::trim).filter(|n| !n.is_empty()).unwrap_or(&b.name);
            let species: Vec<String> = b.species().iter().map(|x| format!("{} {}", x.species, short_credits(x.value as i64))).collect();
            (format!("{short} · {} ls", group(b.distance_to_arrival.round() as usize)), species.join(" · "))
        })
        .collect()
}

/// The height [`planets_cell`] takes for `lines` in `width`.
fn planets_height(ctx: &egui::Context, lines: &[(String, String)], width: f32) -> f32 {
    let mut h = 0.0;
    for (i, (head, species)) in lines.iter().enumerate() {
        if i > 0 {
            h += PLANET_GAP;
        }
        h += ctx.fonts_mut(|f| f.layout(head.clone(), NAME.font(), pal::TEXT, f32::INFINITY).size().y);
        if !species.is_empty() {
            h += ctx.fonts_mut(|f| f.layout(species.clone(), role::SECONDARY.font(), pal::DIM, width).size().y);
        }
    }
    h
}

/// A Sure value system's planets, one under the other, as tall as [`planets_height`] says.
fn planets_cell(ui: &mut Ui, lines: &[(String, String)], width: f32) {
    let h = planets_height(ui.ctx(), lines, width);
    ui.allocate_ui_with_layout(Vec2::new(width, h), Layout::top_down(Align::Min), |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.spacing_mut().interact_size.y = 0.0;
        for (i, (head, species)) in lines.iter().enumerate() {
            if i > 0 {
                ui.add_space(PLANET_GAP);
            }
            ui.label(NAME.text(head));
            if !species.is_empty() {
                ui.add(egui::Label::new(role::SECONDARY.text(species)).wrap());
            }
        }
    });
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
    widgets::card_tinted(ui, "Sampling", pal::GOOD, |ui| {
        match &gs.exobio.current {
            Some(cur) => sampling(ui, cur, pos, radius, heading),
            None => {
                ui.label(role::BODY.with_color(pal::DIM).text("No sample in progress."));
                ui.add(egui::Label::new(role::SECONDARY.paragraph("Use the genetic sampler on a plant: progress, colony range and the sample radar appear here live.")).wrap());
            }
        }
        widgets::block_gap(ui);
        widgets::card_bottom(ui, |ui| {
            widgets::hairline(ui);
            let n = gs.exobio.analysed_total;
            widgets::kv_list(ui, [("Species analysed", quiet(n.to_string(), n == 0)), ("Exobiologist rank", RichText::new(gs.cmdr.rank_name(RankKind::Exobiologist)).color(pal::CYAN))]);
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
    widgets::card_tinted(ui, "Unsold Vista Genomics data", pal::GOLD, |ui| {
        if bio.unsold.is_empty() {
            *confirm = false;
            let title = if bio.cleared.is_some() { "Nothing unsold since you cleared this list." } else { "Nothing unsold." };
            ui.label(role::BODY.with_color(pal::DIM).text(title));
            ui.add(egui::Label::new(role::SECONDARY.paragraph("Each species you analyse waits here, with what it should pay, until you sell it at Vista Genomics.")).wrap());
            widgets::block_gap(ui);
            widgets::card_bottom(ui, |ui| {
                widgets::hairline(ui);
                let sold = if bio.sold_total > 0 { RichText::new(short_credits(bio.sold_total)).color(pal::GOLD) } else { quiet(short_credits(bio.sold_total), true) };
                widgets::kv_list(ui, [("Sold so far", sold)]);
            });
            return;
        }
        let total = bio.unsold_value();
        widgets::hero_colored(ui, &short_credits(total), pal::GOLD, &format!("{} estimated payout", widgets::credits(total)), None);
        widgets::block_gap(ui);
        let samples = bio.unsold.len().to_string();
        let sold = short_credits(bio.sold_total);
        let sold_exact = widgets::credits(bio.sold_total);
        widgets::figure_row(ui, &[Figure::new(&samples, "Samples"), Figure::new(&sold, "Sold so far").color(pal::GOLD).zero(bio.sold_total == 0).tip(&sold_exact)]);
        let doubtful: Vec<Timestamp> = bio.doubtful_sales().collect();
        if !doubtful.is_empty() {
            widgets::block_gap(ui);
            let (lead, detail) = unlisted_note(&doubtful);
            widgets::callout(ui, Tone::Warn, &lead, detail, "");
        }
        widgets::block_gap(ui);
        let value_w = payout_width(ui, &bio.unsold);
        // A long list scrolls inside the card, so the card beside it keeps its height and the biological signals below
        // stay in reach (GitHub discussion #21); only the samples in view are laid out (a list can hold a thousand).
        let newest_first: Vec<&BioRecord> = bio.unsold.iter().rev().collect();
        let key = |r: &&BioRecord| egui::Id::new((r.ts.0, &r.species_symbol, &r.species, r.system_address, r.body_id)).value();
        let line = |r: Role| ui.ctx().fonts_mut(|f| f.row_height(&r.font()));
        let guess = 2.0 * UNSOLD_PAD + line(NAME) + line(role::SECONDARY);
        widgets::capped_virtual_list(ui, "exobio-unsold", UNSOLD_LIST_HEIGHT, &newest_first, key, |_| guess, |ui, i, r| {
            if i > 0 {
                widgets::hairline(ui);
            }
            unsold_row(ui, r, value_w);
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

/// How wide the unsold list's payout column is: as wide as the widest payout, so the "×5" before them line up too.
/// Measured again only when the payouts change, not every frame (a list can hold a thousand).
fn payout_width(ui: &Ui, unsold: &[BioRecord]) -> f32 {
    let payouts: Vec<i64> = unsold.iter().map(BioRecord::expected_payout).collect();
    let store = egui::Id::new("exobio-payout-width");
    let these = egui::Id::new((&payouts, ui.ctx().pixels_per_point().to_bits()));
    if let Some((_, w)) = ui.data(|d| d.get_temp::<(egui::Id, f32)>(store)).filter(|(of, _)| *of == these) {
        return w;
    }
    let w = payouts.iter().map(|p| ui.painter().layout_no_wrap(short_credits(*p), VALUE.font(), pal::TEXT).size().x).fold(0.0, f32::max);
    ui.data_mut(|d| d.insert_temp(store, (these, w)));
    w
}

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
    // The surface compass: the overlay calls the way to where the next sample counts, and the way back to the ship
    // after the third.
    if range.is_some() && cur.stage < 3 {
        widgets::block_gap(ui);
        let resp = widgets::button(ui, "Guide to the next sample").on_hover_text("The overlay calls the way to where the next sample counts: far enough from every sample taken. After the third, it calls the way back to your ship.");
        if resp.clicked() {
            use nexus_model::compass::plan::{Place, Rule, Stop};
            let place = Place { name: format!("{}, next sample", cur.species), from: "Far enough from the samples taken".into(), added: nexus_journal::Timestamp::now().0, ..Place::default() };
            let stop = Stop { rule: Some(Rule::Samples { species: cur.species.clone() }), ..Stop::at(place) };
            crate::compass::request(ui.ctx(), crate::compass::GuideRequest { body: cur.body_name.clone(), system_address: Some(cur.system_address), stop });
        }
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
    for k in 1..=ring_count(range, max_d, r_px) {
        p.circle_stroke(c, (k as f64 * range * scale) as f32, Stroke::new(1.0, pal::BORDER.gamma_multiply(0.6)));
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

/// The most rings the radar draws: with a sample far away (taken off and flown round the planet) one a colony range
/// would be tens of thousands of circles a frame.
const MAX_RINGS: usize = 40;
/// Rings closer together than this on screen merge into a blur: none are drawn then.
const MIN_RING_GAP_PX: f64 = 3.0;

/// How many rings, one a colony range from you outwards, the radar draws when its edge is `max_d` metres away and
/// `r_px` points from its centre: the nearest ones, none when they'd be too close together to tell apart.
fn ring_count(range: f64, max_d: f64, r_px: f32) -> usize {
    if !(range > 0.0 && max_d.is_finite() && max_d > range) || range * r_px as f64 / max_d < MIN_RING_GAP_PX {
        return 0;
    }
    (((max_d / range).ceil() as usize).saturating_sub(1)).min(MAX_RINGS)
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
                        widgets::td_num(ui, role::BODY.semibold().tabular().with_color(pal::GOOD).text(b.bio_signals.to_string()));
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
            out.push((format!("{} {:.0}%", p.species, p.likelihood * 100.0), pal::CYAN, format!("{} Cr · colony {} m", nexus_data::names::group_digits(p.value), p.colony_range_m)));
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
                    Some(p) => out.push((format!("{}? {}{range}", p.species, short_credits(p.value)), pal::CYAN, String::new())),
                    None => out.push((format!("{g}{range}"), pal::CYAN, String::new())),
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
    format!("{} {}", group(n), if n == 1 { one } else { many })
}

/// `n` with its thousands grouped: "2,000".
fn group(n: usize) -> String {
    nexus_data::names::group_digits(i64::try_from(n).unwrap_or(i64::MAX))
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
    fn the_radar_draws_a_bounded_number_of_rings() {
        // A sample 250 m away at a 100 m range: the edge at 350 m, rings at 100, 200 and 300 m, as before.
        assert_eq!(ring_count(100.0, 250.0 + 100.0, 152.0), 3);
        assert_eq!(ring_count(100.0, 400.0, 152.0), 3);
        // A sample 500 km away (flown round the planet after taking off): no rings, not thousands.
        assert_eq!(ring_count(100.0, 500_000.0 + 100.0, 152.0), 0);
        // Many rings still far enough apart to see: the nearest MAX_RINGS.
        assert_eq!(ring_count(20.0, 1_000.0, 152.0), MAX_RINGS);
        // Nonsense in, no rings out (a zero range used to loop for ever).
        assert_eq!(ring_count(0.0, 400.0, 152.0), 0);
        assert_eq!(ring_count(100.0, f64::NAN, 152.0), 0);
        assert_eq!(ring_count(100.0, f64::INFINITY, 152.0), 0);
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
        assert!(card.shows("Nothing unsold since you cleared this list"), "{:?}", card.texts);

        // No unlisted sale: Clear list is there all the same, without the note.
        let card = Card::new(ExoBio { unsold: vec![record("Stratum Tectonicas", 100)], ..Default::default() });
        assert_eq!(card.buttons(), ["Clear list"]);
        assert!(!card.shows("The game logged"));
        assert!(Card::new(ExoBio::default()).shows("Nothing unsold"));
    }
}
