//! Mining: the live session and earlier ones. For Rhino surface mining, the planetary mining locations worked (with
//! the number to pick in the game's navigation panel to go back) and a radar of the deposits around you; on its own
//! tab, where to mine next with the Rhino (where_to_mine.rs); and on a third, rings with hotspots for ship mining
//! (Ring hotspots, drawn by market.rs, whose database and state it uses).
//!
//! Laid out as the redesign's pages are (docs/DESIGN.md): the live session as a card with its summary beside what came
//! out, the radar in a panel with its legend and the deposits in a hairline table, the sites and earlier sessions as
//! panels with tables, tags that wrap and copy buttons on every system.

use crate::pages::galaxy_map::MapAction;
use crate::pages::market;
use crate::pages::navigation::PlannedRoute;
use crate::pages::where_to_mine::{self, WhereUi};
use crate::theme::{Role, Weight, pal, role, space};
use crate::widgets::{self, Figure, duration, footnote, th};
use egui::{Align, Align2, Color32, Layout, Pos2, Rect, RichText, Sense, Stroke, Ui, Vec2};
use egui_extras::Column;
use egui_phosphor::regular as icon;
use nexus_journal::Timestamp;
use nexus_model::context::Vehicle;
use nexus_model::location::{surface_bearing, surface_distance};
use nexus_model::mining::{MiningSession, SPOT_RADIUS_M, SiteKey, Spot, SurfaceSite, add_point};
use nexus_model::GameState;
use serde::{Deserialize, Serialize};

/// What the Mining page keeps between runs (settings.json).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MiningPrefs {
    /// Deposits the Rhino refined at. The journal records no positions, so they're taken live and kept here.
    pub deposits: Vec<Deposit>,
    /// The commander's notes on mining locations.
    pub notes: Vec<SiteNote>,
    /// Surface mining sites: only those that gave this commodity ("" = all).
    pub commodity: String,
    /// Rhinos dropped from a hovering ship, with the mining location targeted then. The journal names no location
    /// for those runs, so they're taken live, kept here and given back each time the journal is read.
    pub drops: Vec<HoverDrop>,
}

/// A Rhino dropped from a hovering ship: its launch's journal time and the planetary mining location targeted then.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HoverDrop {
    pub at: Timestamp,
    pub system_address: u64,
    pub body_id: u32,
    pub location: u32,
}

/// The drops to give the model before it reads the journal ([`crate::core::Core::start`]).
pub fn drops(prefs: &MiningPrefs) -> crate::core::Drops {
    prefs.drops.iter().map(|d| (d.at, key(d.system_address, d.body_id, Some(d.location)))).collect()
}

/// A deposit: where the Rhino refined on a body, and what came out there.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Deposit {
    pub system_address: u64,
    pub body_id: u32,
    /// The mining location's number (None: the game named none).
    pub location: Option<u32>,
    pub lat: f64,
    pub lon: f64,
    pub commodities: Vec<String>,
    pub found: Timestamp,
    /// Its number on the body, in the order the deposits there were found (1, 2, 3…), shown beside it on the radar.
    /// 0: not numbered yet (kept before deposits had numbers).
    pub number: u32,
    /// The commander's note: how many rigs fit, say.
    pub note: String,
    /// Where the Rhino refined at it, at least [`nexus_model::mining::POINT_GAP_M`] apart: the ground its outline is
    /// drawn round. Empty for deposits kept before outlines.
    pub points: Vec<(f64, f64)>,
}

impl Deposit {
    fn key(&self) -> SiteKey {
        key(self.system_address, self.body_id, self.location)
    }
}

fn key(system_address: u64, body_id: u32, location: Option<u32>) -> SiteKey {
    SiteKey { system_address, body_id, location }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SiteNote {
    pub system_address: u64,
    pub body_id: u32,
    pub location: Option<u32>,
    pub text: String,
}

impl SiteNote {
    fn key(&self) -> SiteKey {
        key(self.system_address, self.body_id, self.location)
    }
}

impl MiningPrefs {
    fn note(&self, k: SiteKey) -> &str {
        self.notes.iter().find(|n| n.key() == k).map_or("", |n| n.text.as_str())
    }

    /// An empty note is no note.
    fn set_note(&mut self, k: SiteKey, text: String) {
        let keep = !text.trim().is_empty();
        match self.notes.iter().position(|n| n.key() == k) {
            Some(i) if keep => self.notes[i].text = text,
            Some(i) => {
                self.notes.remove(i);
            }
            None if keep => self.notes.push(SiteNote { system_address: k.system_address, body_id: k.body_id, location: k.location, text }),
            None => {}
        }
    }
}

/// Copies the deposits and hover drops recorded this run (live only) into `prefs` and numbers new deposits; true when
/// anything changed. A deposit is matched by its place on the body, so it keeps its number and note on later runs,
/// and one first kept under "location not named" takes the location's number when a later landing names it.
pub fn remember(gs: &GameState, prefs: &mut MiningPrefs) -> bool {
    let mut changed = false;
    for (&at, k) in &gs.mining.drops {
        if let Some(location) = k.location
            && !prefs.drops.iter().any(|d| d.at == at)
        {
            prefs.drops.push(HoverDrop { at, system_address: k.system_address, body_id: k.body_id, location });
            changed = true;
        }
    }
    for site in gs.mining.sites.values() {
        for spot in &site.spots {
            let k = site.key;
            match prefs.deposits.iter().position(|d| d.system_address == k.system_address && d.body_id == k.body_id && same_place(d, spot, site.radius_m)) {
                Some(i) => {
                    let d = &mut prefs.deposits[i];
                    if d.location.is_none() && k.location.is_some() {
                        d.location = k.location;
                        changed = true;
                    }
                    for c in spot.refined.keys() {
                        if !d.commodities.contains(c) {
                            d.commodities.push(c.clone());
                            changed = true;
                        }
                    }
                    if let Some(r) = site.radius_m {
                        for p in &spot.points {
                            changed |= add_point(&mut d.points, *p, r);
                        }
                    }
                }
                None => {
                    prefs.deposits.push(Deposit {
                        system_address: site.key.system_address,
                        body_id: site.key.body_id,
                        location: site.key.location,
                        lat: spot.lat,
                        lon: spot.lon,
                        commodities: spot.refined.keys().cloned().collect(),
                        found: spot.found,
                        points: spot.points.clone(),
                        ..Default::default()
                    });
                    changed = true;
                }
            }
        }
    }
    number_deposits(&mut prefs.deposits) || changed
}

/// Numbers the deposits that have no number yet, on each body in the order they were found, after the highest
/// number there: new ones, and those kept before deposits were numbered. True when any got one.
fn number_deposits(deposits: &mut [Deposit]) -> bool {
    let mut new: Vec<usize> = (0..deposits.len()).filter(|&i| deposits[i].number == 0).collect();
    new.sort_by_key(|&i| (deposits[i].found, i));
    for &i in &new {
        let body = (deposits[i].system_address, deposits[i].body_id);
        let top = deposits.iter().filter(|d| (d.system_address, d.body_id) == body).map(|d| d.number).max().unwrap_or(0);
        deposits[i].number = top + 1;
    }
    !new.is_empty()
}

fn same_place(d: &Deposit, spot: &Spot, radius_m: Option<f64>) -> bool {
    match radius_m {
        Some(r) => surface_distance((d.lat, d.lon), (spot.lat, spot.lon), r) <= SPOT_RADIUS_M,
        None => (d.lat - spot.lat).abs() < 1e-9 && (d.lon - spot.lon).abs() < 1e-9,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tab {
    #[default]
    Sites,
    Where,
    /// Ring hotspots: the Market page's Mining hotspots view, hosted here ([`market::show_hotspots`]).
    Hotspots,
}

/// State of the Mining page while the app runs.
#[derive(Default)]
pub struct MiningUi {
    pub tab: Tab,
    pub find: WhereUi,
}

impl MiningUi {
    /// `where` (or `where-route`, `where:Monazite`, `where-idle`) opens Where to mine; `autorun` starts its search on the
    /// first frame (screenshots), except `where-idle`'s. `hotspots` opens Ring hotspots (the app starts its search),
    /// `hotspots-idle` before its search.
    pub fn new(tab: Option<&str>, autorun: bool) -> Self {
        let find = WhereUi::new(tab, autorun);
        let tab = match tab {
            Some("hotspots" | "hotspots-idle") => Tab::Hotspots,
            Some(t) if matches!(t, "where" | "where-route" | "where-idle") || t.starts_with("where:") => Tab::Where,
            _ => Tab::Sites,
        };
        MiningUi { tab, find }
    }
}

/// The page's tabs, drawn in its header bar (`widgets::page_tabs`). Two finders, named by what they find: bodies for
/// the Rhino (Spansh) and rings for the ship (Elite Nexus's own database).
pub const TABS: [(Tab, &str); 3] = [(Tab::Sites, "Sessions and sites"), (Tab::Where, "Where to mine (Rhino)"), (Tab::Hotspots, "Ring hotspots")];

/// What [`show`] asks the app to do.
#[derive(Default)]
pub struct MiningOut {
    /// `prefs` changed (to be saved).
    pub changed: bool,
    /// A system to plot a route to.
    pub plot: Option<MapAction>,
    /// A route to follow.
    pub follow: Option<PlannedRoute>,
    /// Ring hotspots opened something on the Market page: show it.
    pub to_market: bool,
}

/// `route_end` is where the active route ends, Where to mine's destination when none is typed. `market` and
/// `market_ui`: Ring hotspots' database and state, which are the Market page's. The page scrolls itself.
#[allow(clippy::too_many_arguments)]
pub fn show(
    ui: &mut Ui,
    gs: &GameState,
    prefs: &mut MiningPrefs,
    st: &mut MiningUi,
    spansh: &nexus_spansh::Spansh,
    rt: &tokio::runtime::Handle,
    route_end: Option<&str>,
    market: (&crate::market::MarketService, &mut market::MarketUi),
) -> MiningOut {
    if let Some(t) = widgets::page_tabs(ui, st.tab, &TABS) {
        st.tab = t;
    }
    let mut out = MiningOut::default();
    match st.tab {
        Tab::Sites => widgets::page_scroll(ui, "mining-page", |ui| {
            (out.changed, out.plot) = sessions_and_sites(ui, gs, prefs);
        }),
        Tab::Where => widgets::page_scroll(ui, "mining-page", |ui| match where_to_mine::show(ui, gs, &mut st.find, spansh, rt, route_end) {
            Some(where_to_mine::Action::PlotTo(s)) => out.plot = Some(MapAction::PlotTo(s)),
            Some(where_to_mine::Action::Follow(r)) => out.follow = Some(r),
            None => {}
        }),
        // It scrolls itself, the pins on top, as it did on the Market page.
        Tab::Hotspots => out.to_market = market::show_hotspots(ui, gs, market.0, market.1),
    }
    out
}

/// A table's heading row; a row with a two-line name cell ([`widgets::NameCell`]) needs 58, one of single lines 44.
const HEAD: f32 = 44.0;
const ROW: f32 = 58.0;
const ROW_LINE: f32 = 44.0;
/// A name in a table: 14 pt Medium.
const NAME: Role = Role { weight: Weight::Medium, ..role::BODY };
/// A figure in a table: 14 pt SemiBold, tabular.
const VALUE: Role = role::BODY.semibold().tabular();
/// A plain number in a table.
const NUM: Role = role::BODY.tabular();
/// What a column's second line says: 13 pt `DIM`, tabular.
const UNDER: Role = role::SECONDARY.tabular();
/// Room before a column of tags that follows a column of figures.
const TAGS_LEAD: f32 = space::S16;

/// The live session, the surface radar, the sites the Rhino worked and earlier sessions.
fn sessions_and_sites(ui: &mut Ui, gs: &GameState, prefs: &mut MiningPrefs) -> (bool, Option<MapAction>) {
    let mut changed = false;
    let mut action = None;
    match &gs.mining.session {
        Some(s) => live_session(ui, gs, s),
        None => widgets::card(ui, "", |ui| {
            widgets::empty(
                ui,
                icon::DIAMONDS_FOUR,
                "Not mining right now",
                "Fire a prospector limpet, or refine with the Rhino on a planet, and a live session starts: tonnes/hour, prospect quality, motherlodes.",
            );
        }),
    }
    if let Some(v) = radar_view(gs, prefs) {
        widgets::page_gap(ui);
        widgets::panel(ui, "Surface radar", "Up is the way you're facing; turn until your heading shows the bearing.", |_| {}, |ui| changed |= surface_radar(ui, &v, prefs));
    } else if in_rhino(gs) {
        // Before the first deposit: how to place the rigs.
        widgets::page_gap(ui);
        widgets::panel(ui, "Placing rigs", "", |_| {}, |ui| rig_guide(ui, false));
    }
    if !gs.mining.sites.is_empty() {
        widgets::page_gap(ui);
        changed |= sites(ui, gs, prefs, &mut action);
    }
    if !gs.mining.history.is_empty() {
        widgets::page_gap(ui);
        previous_sessions(ui, gs);
    }
    (changed, action)
}

/// The live session: where it is and what it made at the left, what came out of it beside (under, in a narrow window).
fn live_session(ui: &mut Ui, gs: &GameState, s: &MiningSession) {
    widgets::card(ui, "", |ui| widgets::beside(ui, |ui| session_summary(ui, gs, s), |ui| materials(ui, s)));
}

/// A session's summary: where (the body, its system with a copy button, the mining locations the Rhino worked as tags),
/// the tonnes refined as the view's figure, then the rate, how long, and what the prospectors found.
fn session_summary(ui: &mut Ui, gs: &GameState, s: &MiningSession) {
    ui.label(role::CARD_TITLE.text("Live session"));
    // The body, its system under it with a copy button; the system alone when the session named no body.
    let place = session_place(s);
    if !place.is_empty() {
        if place == s.system {
            widgets::system_name(ui, &s.system, role::HEADING);
        } else {
            ui.label(role::HEADING.text(place));
            if !s.system.is_empty() {
                widgets::system_name(ui, &s.system, role::SECONDARY);
            }
        }
    }
    // Rhino runs: where exactly, as the game's navigation panel names it.
    let worked: Vec<&SurfaceSite> = s.sites.iter().filter_map(|k| gs.mining.sites.get(k)).collect();
    if !worked.is_empty() {
        let titles: Vec<String> = worked.iter().map(|x| site_title(x)).collect();
        ui.add_space(space::S4);
        widgets::badge_wrap_tips(ui, worked.iter().zip(&titles).map(|(x, t)| (t.as_str(), pal::TEXT, if x.key.location.is_none() { NOT_NAMED } else { "" })));
    }
    widgets::block_gap(ui);
    widgets::hero(ui, &format!("{} t", s.total_refined()), "refined", None);
    widgets::block_gap(ui);
    let per_hour = s.rate_per_hour().map_or_else(|| "—".to_string(), |r| format!("{r:.1} t"));
    let took = duration(s.duration_secs());
    let prospected = s.prospected.to_string();
    let (h, m, l) = s.content_counts();
    let quality = format!("{h} / {m} / {l}");
    let none = s.prospected == 0;
    widgets::figure_row(
        ui,
        &[
            Figure::new(&per_hour, "Per hour").zero(s.total_refined() == 0 || s.rate_per_hour().is_none()).tip("Shown once the session has run 5 minutes: before that, a few tonnes would read as thousands an hour"),
            Figure::new(&took, "Duration"),
            Figure::new(&prospected, "Prospected").zero(none),
            Figure::new(&quality, "High / med / low").zero(none).tip("Asteroids the prospector limpets found of high, medium and low material content"),
        ],
    );
    if !s.motherlodes.is_empty() {
        let cores: Vec<String> = s.motherlodes.iter().map(|(m, n)| format!("{n}× {m} core")).collect();
        widgets::block_gap(ui);
        widgets::badge_wrap(ui, cores.iter().map(|c| (c.as_str(), pal::TEXT)));
    }
}

/// What a session refined, by commodity (most first), and the richest prospect of each material: one row per material,
/// those only prospected after (the six richest).
fn material_rows(s: &MiningSession) -> Vec<(String, Option<u32>, Option<f64>)> {
    let mut rows: Vec<(String, Option<u32>, Option<f64>)> = s.refined.iter().map(|(n, t)| (n.clone(), Some(*t), s.best_proportion.get(n).copied())).collect();
    rows.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let mut best: Vec<(&String, &f64)> = s.best_proportion.iter().filter(|(n, _)| !s.refined.contains_key(*n)).collect();
    best.sort_by(|a, b| b.1.total_cmp(a.1));
    rows.extend(best.into_iter().take(6).map(|(n, p)| (n.clone(), None, Some(*p))));
    rows
}

/// The live session's materials as a hairline table: refined tonnes and the best prospect of each.
fn materials(ui: &mut Ui, s: &MiningSession) {
    ui.label(role::CARD_TITLE.text("What came out"));
    let rows = material_rows(s);
    if rows.is_empty() {
        ui.label(role::SECONDARY.text("Nothing refined or prospected yet."));
        return;
    }
    let prospects = !s.best_proportion.is_empty();
    widgets::table(ui, "mining-live-materials", |t| {
        let t = t.vscroll(false).column(widgets::flex_column(160.0)).column(Column::exact(110.0));
        let t = if prospects { t.column(Column::exact(130.0)) } else { t };
        t.header(HEAD, |mut h| {
            h.col(|ui| th(ui, "Material"));
            h.col(|ui| widgets::right(ui, |ui| th(ui, "Refined")));
            if prospects {
                h.col(|ui| widgets::right(ui, |ui| th(ui, "Best prospect")));
            }
        })
        .body(|body| {
            body.rows(ROW_LINE, rows.len(), |mut row| {
                let (name, tonnes, best) = &rows[row.index()];
                row.col(|ui| {
                    ui.add(egui::Label::new(NAME.text(name)).truncate());
                });
                row.col(|ui| {
                    match tonnes {
                        Some(t) => num(ui, VALUE.text(format!("{t} t"))),
                        None => num(ui, NUM.with_color(pal::DIM).text("0 t")),
                    };
                });
                if prospects {
                    row.col(|ui| {
                        match best {
                            Some(p) => num(ui, NUM.text(format!("{p:.1}%"))),
                            None => num(ui, NUM.with_color(pal::DIM).text("–")),
                        };
                    });
                }
            });
        });
    });
}

/// Earlier sessions, newest first (the last ten): where, how long, what they made and found.
fn previous_sessions(ui: &mut Ui, gs: &GameState) {
    let list: Vec<&MiningSession> = gs.mining.history.iter().rev().take(10).collect();
    widgets::panel(ui, "Previous sessions", "The last ten, newest first.", |_| {}, |ui| history_table(ui, gs, &list));
}

/// A session's tags: the mining locations the Rhino worked (with why one isn't named), what it refined, the motherlodes
/// and the best prospect of each material (the six richest).
fn session_tags(gs: &GameState, s: &MiningSession) -> Vec<(String, Color32, &'static str)> {
    let mut tags: Vec<(String, Color32, &'static str)> = Vec::new();
    for site in s.sites.iter().filter_map(|k| gs.mining.sites.get(k)) {
        tags.push((site_title(site), pal::TEXT, if site.key.location.is_none() { NOT_NAMED } else { "" }));
    }
    let mut refined: Vec<(&String, &u32)> = s.refined.iter().collect();
    refined.sort_by(|a, b| b.1.cmp(a.1));
    tags.extend(refined.into_iter().map(|(n, t)| (format!("{n} {t} t"), pal::TEXT, "")));
    tags.extend(s.motherlodes.iter().map(|(m, n)| (format!("{n}× {m} core"), pal::TEXT, "")));
    let mut best: Vec<(&String, &f64)> = s.best_proportion.iter().collect();
    best.sort_by(|a, b| b.1.total_cmp(a.1));
    tags.extend(best.into_iter().take(6).map(|(m, p)| (format!("Best {m}: {p:.1}%"), pal::DIM, "")));
    tags
}

fn history_table(ui: &mut Ui, gs: &GameState, list: &[&MiningSession]) {
    let ctx = ui.ctx().clone();
    let tags: Vec<Vec<(String, Color32, &str)>> = list.iter().map(|s| session_tags(gs, s)).collect();
    widgets::table(ui, "mining-history", |t| {
        t.vscroll(false)
            .column(Column::exact(230.0).clip(true))
            .column(Column::exact(100.0))
            .column(Column::exact(110.0))
            .column(Column::exact(100.0))
            .column(widgets::flex_column(220.0))
            .header(HEAD, |mut h| {
                h.col(|ui| th(ui, "Where"));
                h.col(|ui| widgets::right(ui, |ui| th(ui, "Duration")));
                h.col(|ui| widgets::right(ui, |ui| th(ui, "Refined")));
                h.col(|ui| widgets::right(ui, |ui| th(ui, "Prospected")));
                h.col(|ui| {
                    ui.add_space(TAGS_LEAD);
                    th(ui, "What came out");
                });
            })
            .body(|body| {
                let width = body.widths().get(4).copied().unwrap_or(220.0) - TAGS_LEAD;
                let heights: Vec<f32> = tags.iter().map(|t| (widgets::badge_wrap_height(&ctx, t.iter().map(|(t, ..)| t.as_str()), width) + 2.0 * space::S12).max(ROW)).collect();
                body.heterogeneous_rows(heights.into_iter(), |mut row| {
                    let i = row.index();
                    let s = list[i];
                    row.col(|ui| {
                        let place = session_place(s);
                        if place.is_empty() {
                            widgets::NameCell::new(icon::DIAMONDS_FOUR, "Place not recorded").plain().show(ui);
                        } else if place == s.system {
                            // A system alone: its own copy button, beside its tile as a name cell would have it.
                            ui.spacing_mut().item_spacing.x = 10.0;
                            widgets::icon_tile(ui, icon::DIAMONDS_FOUR, 28.0, pal::TEXT);
                            widgets::system_name(ui, place, NAME);
                        } else if s.system.is_empty() {
                            widgets::NameCell::new(icon::DIAMONDS_FOUR, place).plain().show(ui);
                        } else {
                            widgets::NameCell::new(icon::DIAMONDS_FOUR, place).plain().system(&s.system).show(ui);
                        }
                    });
                    row.col(|ui| {
                        num(ui, NUM.text(duration(s.duration_secs())));
                    });
                    row.col(|ui| {
                        let total = s.total_refined();
                        let top = if total == 0 { NUM.with_color(pal::DIM) } else { VALUE };
                        stacked(ui, top.text(format!("{total} t")), Some(UNDER.text(s.rate_per_hour().map_or_else(|| "— per hour".to_string(), |r| format!("{r:.1} t per hour")))), true);
                    });
                    row.col(|ui| {
                        let (h, m, l) = s.content_counts();
                        let top = if s.prospected == 0 { NUM.with_color(pal::DIM) } else { NUM };
                        let under = (s.prospected > 0).then(|| UNDER.text(format!("{h} / {m} / {l}")));
                        stacked(ui, top.text(s.prospected.to_string()), under, true).on_hover_text("Asteroids prospected, and of those how many were of high, medium and low material content");
                    });
                    row.col(|ui| {
                        ui.add_space(TAGS_LEAD);
                        widgets::badge_wrap_tips(ui, tags[i].iter().map(|(t, c, tip)| (t.as_str(), *c, *tip)));
                    });
                });
            });
    });
}

/// A figure against its cell's right edge, in its own role (`widgets::td_num` would set the body's).
fn num(ui: &mut Ui, text: RichText) -> egui::Response {
    widgets::right(ui, |ui| ui.label(text))
}

/// Where a session was: its body, else its system; empty when a limpet started it before the journal named a place.
fn session_place(s: &MiningSession) -> &str {
    s.body.as_deref().filter(|b| !b.is_empty()).unwrap_or(&s.system)
}

/// Two lines in a table cell, the second smaller in `DIM`; against the cell's right edge when `right` (a column of
/// figures). Centred in the row like a single line.
fn stacked(ui: &mut Ui, top: RichText, under: Option<RichText>, right: bool) -> egui::Response {
    let h = 20.0 + if under.is_some() { 18.0 } else { 0.0 };
    let align = if right { Align::Max } else { Align::Min };
    ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), h), Layout::top_down(align), |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.spacing_mut().interact_size.y = 0.0;
        ui.add(egui::Label::new(top).truncate());
        if let Some(u) = under {
            ui.add(egui::Label::new(u).truncate());
        }
    })
    .response
}

const NOT_NAMED: &str = "The game names a mining location only when your ship touches down or lifts off within 50 km of one. This time it named none: the Rhino was dropped while the ship hovered with no mining location targeted (or before Elite Nexus was running), or the ship set down further from every location. Target the location, or touch down by it, before you deploy the Rhino and its number is recorded; if you know it, your note can keep it.";

/// "Body 1 · Mining location 4": the body, then the number to pick in the navigation panel.
fn site_title(site: &SurfaceSite) -> String {
    let short = site.short_body();
    let body = if short == site.body { short.to_string() } else { format!("Body {short}") };
    match site.key.location {
        Some(n) => format!("{body} · Mining location {n}"),
        None => format!("{body} · location not named"),
    }
}

/// The planetary mining locations the Rhino worked, newest first, in a panel; with more than one commodity among them,
/// a filter card above it to show only the locations that gave one. True when `prefs` changed.
fn sites(ui: &mut Ui, gs: &GameState, prefs: &mut MiningPrefs, action: &mut Option<MapAction>) -> bool {
    let mut changed = false;
    let mut list: Vec<&SurfaceSite> = gs.mining.sites.values().collect();
    list.sort_by_key(|s| std::cmp::Reverse(s.last));
    let mut commodities: Vec<&str> = list.iter().flat_map(|s| s.refined.keys().map(String::as_str)).collect();
    commodities.sort_unstable();
    commodities.dedup();
    let filter = Some(prefs.commodity.as_str()).filter(|c| commodities.contains(c)).map(str::to_string);
    if commodities.len() > 1 {
        widgets::filter_card(ui, |f| {
            f.field("Gave", "Only the locations that gave this commodity", |ui| {
                widgets::select(ui, "mining-sites-commodity", filter.as_deref().unwrap_or("All"), 220.0, |ui| {
                    if ui.selectable_label(filter.is_none(), "All").clicked() {
                        prefs.commodity.clear();
                        changed = true;
                    }
                    for c in &commodities {
                        if ui.selectable_label(filter.as_deref() == Some(*c), *c).clicked() {
                            prefs.commodity = (*c).to_string();
                            changed = true;
                        }
                    }
                });
            });
        });
        ui.add_space(space::S12);
    }
    let shown: Vec<&SurfaceSite> = list.iter().copied().filter(|s| filter.as_ref().is_none_or(|c| s.refined.contains_key(c))).collect();
    let what = match &filter {
        Some(c) => format!("The planetary mining locations the Rhino refined {c} at, newest first."),
        None => "Every planetary mining location the Rhino refined at, newest first.".to_string(),
    };
    let count = if shown.len() == 1 { "1 location".to_string() } else { format!("{} locations", shown.len()) };
    if commodities.len() > 1 {
        widgets::results_note(ui, "mining.sites", &what, "", &count);
        ui.add_space(space::S12);
    }
    let note = if commodities.len() > 1 { "What the refinery made at each, by-products included, and a note of your own.".to_string() } else { what };
    widgets::panel(ui, "Surface mining sites", &note, |_| {}, |ui| {
        changed |= sites_table(ui, gs, &shown, prefs, action);
        widgets::block_gap(ui);
        footnote(
            ui,
            "To go back: jump to the system, target the body, then pick the Planetary Mining Location with that number in the navigation panel. \
             The number is the location the game named nearest to where your ship landed or lifted off; for a Rhino dropped from a hovering ship, \
             the one you had targeted (taken while Elite Nexus was running). Tonnes are what the Rhino's refinery made there, by-products included.",
        );
    });
    changed
}

/// The sites as a table: the location with its system (copy), what came out as tags with the commander's note under
/// them, how many of the body's locations were worked, the last visit, and a route there. True when a note changed.
fn sites_table(ui: &mut Ui, gs: &GameState, list: &[&SurfaceSite], prefs: &mut MiningPrefs, action: &mut Option<MapAction>) -> bool {
    const NOTE_GAP: f32 = space::S8;
    let mut changed = false;
    let ctx = ui.ctx().clone();
    let tags: Vec<Vec<String>> = list.iter().map(|s| s.by_tonnes().iter().map(|(c, t)| format!("{c} {t} t")).collect()).collect();
    widgets::table(ui, "mining-sites", |t| {
        t.vscroll(false)
            .column(Column::exact(250.0).clip(true))
            .column(widgets::flex_column(240.0))
            .column(Column::exact(128.0))
            .column(Column::exact(100.0))
            .column(Column::exact(32.0))
            .header(HEAD, |mut h| {
                h.col(|ui| th(ui, "Location"));
                h.col(|ui| th(ui, "What came out, and your note"));
                h.col(|ui| widgets::right(ui, |ui| th(ui, "Worked on the body")));
                h.col(|ui| widgets::right(ui, |ui| th(ui, "Last visit")));
                h.col(|_| {});
            })
            .body(|body| {
                let width = body.widths().get(1).copied().unwrap_or(240.0);
                let heights: Vec<f32> =
                    tags.iter().map(|t| (widgets::badge_wrap_height(&ctx, t.iter().map(String::as_str), width) + NOTE_GAP + widgets::FIELD_H + 2.0 * space::S12).max(ROW)).collect();
                body.heterogeneous_rows(heights.into_iter(), |mut row| {
                    let i = row.index();
                    let site = list[i];
                    row.col(|ui| {
                        let title = site_title(site);
                        let r = widgets::NameCell::new(icon::MAP_PIN, &title).plain().system(&site.system).show(ui);
                        if site.key.location.is_none() {
                            r.on_hover_text(NOT_NAMED);
                        }
                    });
                    row.col(|ui| {
                        let h = widgets::badge_wrap_height(ui.ctx(), tags[i].iter().map(String::as_str), width) + NOTE_GAP + widgets::FIELD_H;
                        ui.allocate_ui_with_layout(Vec2::new(width, h), Layout::top_down(Align::Min), |ui| {
                            ui.spacing_mut().item_spacing.y = NOTE_GAP;
                            widgets::badge_wrap(ui, tags[i].iter().map(|t| (t.as_str(), pal::TEXT)));
                            let mut text = prefs.note(site.key).to_string();
                            // Its own id, so a note keeps its place and focus whichever row it's in.
                            let id = egui::Id::new(("mining-note", site.key));
                            let edited = ui.scope_builder(egui::UiBuilder::new().id(id), |ui| widgets::text_field(ui, &mut text, "Note: rigs that fit, density, worked out…", width.min(460.0)).changed()).inner;
                            if edited {
                                prefs.set_note(site.key, text);
                                changed = true;
                            }
                        });
                    });
                    row.col(|ui| {
                        if let Some((total, worked)) = worked_of(gs, site) {
                            num(ui, NUM.text(format!("{worked} of {total}"))).on_hover_text(format!(
                                "{}. From your FSS or DSS scan of the body. \"At least\" when the game didn't name a location you worked here: it may be one of those it named.",
                                locations_line(gs, site).unwrap_or_default()
                            ));
                        }
                    });
                    row.col(|ui| {
                        let visits = if site.visits == 1 { "1 visit".to_string() } else { format!("{} visits", site.visits) };
                        stacked(ui, NUM.text(widgets::ago(site.last)), Some(UNDER.text(visits)), true);
                    });
                    row.col(|ui| {
                        if widgets::icon_button(ui, icon::PATH, "Plot a route there").clicked() {
                            *action = Some(MapAction::PlotTo(site.system.clone()));
                        }
                    });
                });
            });
    });
    changed
}

/// How many mining locations the commander's own scans found on a site's body, and how many of them they've worked
/// ("2", "at least 1"). A location the game didn't name may be one of the named ones, so with one the count is "at
/// least". None without a count.
fn worked_of(gs: &GameState, site: &SurfaceSite) -> Option<(u32, String)> {
    let total = gs.exploration.systems.get(&site.key.system_address)?.bodies.get(&site.key.body_id)?.mining_locations;
    if total == 0 {
        return None;
    }
    let on_body = gs.mining.sites.keys().filter(|k| k.system_address == site.key.system_address && k.body_id == site.key.body_id);
    let (named, unnamed) = on_body.fold((0, false), |(n, u), k| if k.location.is_some() { (n + 1, u) } else { (n, true) });
    let worked = if unnamed { format!("at least {}", named.max(1)) } else { named.to_string() };
    Some((total, worked))
}

/// "13 mining locations on this body; you've worked 2", from the commander's own scans of it.
fn locations_line(gs: &GameState, site: &SurfaceSite) -> Option<String> {
    let (total, worked) = worked_of(gs, site)?;
    Some(format!("{total} mining location{} on this body; you've worked {worked}", if total == 1 { "" } else { "s" }))
}

// ---------------------------------------------------------------------------------------------
// Surface radar

/// What the radar shows on the body you're at: the deposits the Rhino refined at, your ship, and where it set down
/// on the last visit to each location.
pub struct RadarView {
    pub(crate) heading: f64,
    pub(crate) marks: Vec<Mark>,
    /// The body's full name and its system's address, for the surface compass's Guide.
    pub(crate) body: String,
    pub(crate) system_address: u64,
}

pub(crate) struct Mark {
    pub(crate) kind: MarkKind,
    /// Beside the mark on the radar.
    pub(crate) tag: String,
    /// In the list under it.
    pub(crate) label: String,
    pub(crate) dist_m: f64,
    pub(crate) bearing: f64,
    /// The mining location's number (deposits and landings), when the game named one.
    pub(crate) location: Option<u32>,
    /// A deposit's own number on the body.
    pub(crate) number: Option<u32>,
    /// Which of the saved deposits it is ([`MiningPrefs::deposits`]), for its note.
    pub(crate) deposit: Option<usize>,
    /// A deposit's outline: the ground the Rhino refined on there.
    pub(crate) outline: Option<Outline>,
    /// Where it is: latitude and longitude.
    pub(crate) pos: (f64, f64),
}

/// The ground the Rhino worked at a deposit: a circle round the places it refined there, and those places, in metres
/// east and north of you.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Outline {
    pub(crate) east: f64,
    pub(crate) north: f64,
    pub(crate) radius: f64,
    pub(crate) places: Vec<(f64, f64)>,
}

/// Metres east and north of you of a point `dist` metres away on a compass `bearing`.
fn east_north(dist: f64, bearing: f64) -> (f64, f64) {
    let b = bearing.to_radians();
    (dist * b.sin(), dist * b.cos())
}

/// The circle round the places the Rhino refined at a deposit, seen from `me` on a body of `radius_m`; None until two
/// of them stand a few metres apart.
fn outline(me: (f64, f64), places: impl Iterator<Item = (f64, f64)>, radius_m: f64) -> Option<Outline> {
    let places: Vec<(f64, f64)> = places.map(|p| east_north(surface_distance(me, p, radius_m), surface_bearing(me, p))).collect();
    let (lo, hi) = places.iter().fold(((f64::MAX, f64::MAX), (f64::MIN, f64::MIN)), |(lo, hi), &(e, n)| ((lo.0.min(e), lo.1.min(n)), (hi.0.max(e), hi.1.max(n))));
    let (east, north) = ((lo.0 + hi.0) / 2.0, (lo.1 + hi.1) / 2.0);
    let radius = places.iter().map(|(e, n)| (e - east).hypot(n - north)).fold(0.0, f64::max);
    (radius >= 2.0).then_some(Outline { east, north, radius, places })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MarkKind {
    Deposit,
    Ship,
    Landing,
}

/// None away from a body, or on a body with nothing to show.
pub fn radar_view(gs: &GameState, prefs: &MiningPrefs) -> Option<RadarView> {
    let st = gs.status.as_ref()?;
    let me = st.lat_lon()?;
    let radius_m = st.planet_radius.filter(|r| *r > 0.0)?;
    let loc = &gs.location;
    let body_id = loc.body_id?;
    if let (Some(a), Some(b)) = (&st.body_name, &loc.body) && a != b {
        return None;
    }
    let on_body = |k: SiteKey| k.system_address == loc.system_address && k.body_id == body_id;
    let at_location = |n: Option<u32>| n.map(|n| format!(" (mining location {n})")).unwrap_or_default();
    let mark = |kind: MarkKind, pos: (f64, f64), tag: String, label: String, location: Option<u32>| Mark {
        kind,
        tag,
        label,
        dist_m: surface_distance(me, pos, radius_m),
        bearing: surface_bearing(me, pos),
        location,
        number: None,
        deposit: None,
        outline: None,
        pos,
    };
    let mut marks = Vec::new();
    for (i, d) in prefs.deposits.iter().enumerate().filter(|(_, d)| on_body(d.key())) {
        let tag = d.commodities.first().cloned().unwrap_or_default();
        let label = format!("{} deposit{}", d.commodities.join(", "), at_location(d.location));
        let outline = outline(me, std::iter::once((d.lat, d.lon)).chain(d.points.iter().copied()), radius_m);
        marks.push(Mark { number: Some(d.number).filter(|n| *n > 0), deposit: Some(i), outline, ..mark(MarkKind::Deposit, (d.lat, d.lon), tag, label, d.location) });
    }
    let ship = gs.mining.here.as_ref().filter(|h| on_body(h.key)).and_then(|h| h.ship);
    if let Some(p) = ship {
        marks.push(mark(MarkKind::Ship, p, "Ship".into(), "Your ship".into(), None));
    }
    for site in gs.mining.sites.values().filter(|s| on_body(s.key)) {
        if let Some(&p) = site.landings.last() && Some(p) != ship {
            marks.push(mark(MarkKind::Landing, p, "Landed".into(), format!("Where your ship landed last time{}", at_location(site.key.location)), site.key.location));
        }
    }
    let body = st.body_name.clone().or_else(|| loc.body.clone()).unwrap_or_default();
    (!marks.is_empty()).then(|| RadarView { heading: st.heading.unwrap_or(0.0), marks, body, system_address: loc.system_address })
}

/// How far the surface radar reaches and where a mark sits on it, for the Mining page and the overlay's dial alike.
/// It's scaled for what's near you, so one deposit far away doesn't squeeze the rest into the middle: the reach takes
/// in every mark up to three times as far as the nearest one (a deposit, your ship or where it landed), and anything
/// within a kilometre, and is at least 250 m. Marks further out wait at the edge, in their direction.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct RadarScale {
    /// The distance the rim stands for, metres.
    pub(crate) reach_m: f64,
    /// Marks further than this wait at the edge: the farthest mark near you (more on the smallest radar), metres.
    edge_m: f64,
}

impl RadarScale {
    /// Marks up to this many times as far as the nearest one are near.
    const SPREAD: f64 = 3.0;
    /// So are marks within this many metres, however close the nearest one is.
    const NEAR_M: f64 = 1_000.0;
    /// The shortest reach, metres.
    const MIN_M: f64 = 250.0;
    /// Room between the farthest mark near you and the rim.
    const MARGIN: f64 = 1.15;
    /// Where a mark beyond the reach sits, as a share of the radius: as far out as a mark near you can be, so the
    /// overlay's dial keeps room for the number beside it. The Mining page draws those on the rim itself.
    const EDGE: f64 = 1.0 / Self::MARGIN;

    pub(crate) fn of(v: &RadarView) -> RadarScale {
        RadarScale::fit(&v.marks.iter().map(|m| m.dist_m).collect::<Vec<_>>())
    }

    /// Scaled around the nearest of marks `dists` metres away, taking in every one near it.
    fn fit(dists: &[f64]) -> RadarScale {
        let near = dists.iter().copied().reduce(f64::min).map_or(0.0, |d| d * Self::SPREAD).max(Self::NEAR_M);
        let far = dists.iter().copied().filter(|d| *d <= near).fold(0.0, f64::max);
        RadarScale { reach_m: (far * Self::MARGIN).max(Self::MIN_M), edge_m: far.max(Self::MIN_M / Self::MARGIN) }
    }

    /// How far out from the centre a mark `dist_m` metres away sits, as a share of the radius; one beyond the marks
    /// near you at the edge ([`Self::EDGE`]).
    pub(crate) fn at(&self, dist_m: f64) -> f64 {
        (dist_m / self.reach_m).min(Self::EDGE)
    }

    /// Further than the marks near you: at the edge, and on the Mining page on the rim with its distance beside it.
    pub(crate) fn beyond(&self, dist_m: f64) -> bool {
        dist_m > self.edge_m
    }
}

/// The marks' colours on the radar and the minimap (docs/DESIGN.md › Colour): you in the accent (orange is for you), a
/// deposit and the ground the Rhino refined on in the map's first data colour, your ship neutral (as the Galaxy map's
/// ships), where it landed a `DIM` ring.
const DEPOSIT: Color32 = pal::data::SERIES[0];
const SHIP_FILL: Color32 = pal::CONTROL;

/// The radar with its legend, the minimap and how to place rigs, side by side as the width allows; then the marks
/// nearest first with their distances, bearings and the note on each deposit (Mining page). True when a note changed.
pub fn surface_radar(ui: &mut Ui, v: &RadarView, prefs: &mut MiningPrefs) -> bool {
    const RADAR: f32 = 320.0;
    const MAP: f32 = 260.0;
    const GUIDE: f32 = 300.0;
    let gap = space::S32;
    let scale = RadarScale::of(v);
    let radar_block = |ui: &mut Ui| {
        ui.set_width(RADAR.min(ui.available_width()));
        radar(ui, v, RADAR);
        ui.add_space(space::S12 - ui.spacing().item_spacing.y);
        legend(ui, v, scale);
    };
    let map_block = |ui: &mut Ui| {
        ui.set_width(MAP.min(ui.available_width()));
        minimap(ui, v, scale, MAP);
        ui.add_space(space::S12 - ui.spacing().item_spacing.y);
        ui.add(egui::Label::new(role::SECONDARY.paragraph("North up · a ring is the ground the Rhino refined on")).wrap());
    };
    let avail = ui.available_width();
    if avail >= RADAR + MAP + GUIDE + 2.0 * gap {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            ui.vertical(radar_block);
            ui.vertical(map_block);
            // The rest of the width, so the rigs' figures stand on one line.
            ui.vertical(|ui| {
                ui.set_width(ui.available_width().max(GUIDE));
                rig_guide(ui, true);
            });
        });
    } else if avail >= RADAR + MAP + gap {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            ui.vertical(radar_block);
            ui.vertical(map_block);
        });
        widgets::divider(ui);
        rig_guide(ui, true);
    } else {
        ui.vertical(radar_block);
        widgets::block_gap(ui);
        ui.vertical(map_block);
        widgets::divider(ui);
        rig_guide(ui, true);
    }
    widgets::divider(ui);
    let changed = radar_list(ui, v, 8, prefs);
    widgets::block_gap(ui);
    footnote(
        ui,
        "The radar is scaled to what's near you: anything further out waits on the rim, in its direction, with its distance. Deposits are where \
         the Rhino refined while Elite Nexus was running (the journal records no positions), numbered on each body in the order they were found; \
         numbers and notes are kept between runs. Rigs aren't in the journal either: a deposit's ring is the ground the Rhino refined on there, so \
         your rigs most likely stood within it, and the deposit may reach further.",
    );
    changed
}

/// What the radar's marks are, those it shows: each its swatch and its words, 12 pt `DIM`, wrapping.
fn legend(ui: &mut Ui, v: &RadarView, scale: RadarScale) {
    let has = |k: MarkKind| v.marks.iter().any(|m| m.kind == k);
    let rings = v.marks.iter().any(|m| !scale.beyond(m.dist_m) && m.outline.is_some());
    let mut items: Vec<(Swatch, &str)> = vec![(Swatch::You, "You, the way you face")];
    if has(MarkKind::Deposit) {
        items.push((Swatch::Deposit, "Deposit and its number"));
    }
    if rings {
        items.push((Swatch::Ring, "Ground the Rhino refined on"));
    }
    if has(MarkKind::Ship) {
        items.push((Swatch::Ship, "Your ship"));
    }
    if has(MarkKind::Landing) {
        items.push((Swatch::Landing, "Where your ship landed"));
    }
    const SWATCH: f32 = 14.0;
    const ACROSS: f32 = space::S16;
    const DOWN: f32 = 6.0;
    let look = role::LABEL.with_color(pal::DIM);
    let line = look.line;
    let avail = ui.available_width();
    let laid: Vec<_> = items
        .iter()
        .map(|(s, text)| {
            let g = ui.painter().layout_no_wrap((*text).to_owned(), look.font(), look.color);
            let w = SWATCH + 6.0 + g.size().x;
            (*s, g, w)
        })
        .collect();
    let mut at = Vec::with_capacity(laid.len());
    let (mut x, mut y) = (0.0_f32, 0.0_f32);
    for (_, _, w) in &laid {
        if x > 0.0 && x + w > avail {
            x = 0.0;
            y += line + DOWN;
        }
        at.push(Vec2::new(x, y));
        x += w + ACROSS;
    }
    let (rect, _) = ui.allocate_exact_size(Vec2::new(avail, y + line), Sense::hover());
    let p = ui.painter();
    for ((s, g, _), off) in laid.into_iter().zip(at) {
        let top = rect.min + off;
        let c = Pos2::new(top.x + SWATCH / 2.0, top.y + line / 2.0);
        swatch(p, c, s);
        p.galley(Pos2::new(top.x + SWATCH + 6.0, c.y - g.size().y / 2.0), g, look.color);
    }
}

/// A legend's mark.
#[derive(Clone, Copy)]
enum Swatch {
    You,
    Deposit,
    Ring,
    Ship,
    Landing,
}

/// A mark as the radar draws it, small, centred on `c`.
fn swatch(p: &egui::Painter, c: Pos2, s: Swatch) {
    match s {
        Swatch::You => {
            p.add(egui::Shape::convex_polygon(vec![c + Vec2::new(0.0, -6.0), c + Vec2::new(4.5, 5.0), c + Vec2::new(-4.5, 5.0)], pal::ACCENT, Stroke::NONE));
        }
        Swatch::Deposit => diamond(p, c, 5.0, DEPOSIT),
        Swatch::Ring => {
            p.circle_filled(c, 6.0, DEPOSIT.gamma_multiply(0.12));
            p.circle_stroke(c, 6.0, Stroke::new(1.0, DEPOSIT.gamma_multiply(0.6)));
        }
        Swatch::Ship => ship(p, c, 5.0, 1.0),
        Swatch::Landing => {
            p.circle_stroke(c, 4.5, Stroke::new(1.5, pal::QUIET_MARK));
        }
    }
}

/// A deposit's mark: a diamond `r` from its middle to each point.
fn diamond(p: &egui::Painter, c: Pos2, r: f32, fill: Color32) {
    let w = r * 0.85;
    p.add(egui::Shape::convex_polygon(vec![c + Vec2::new(0.0, -r), c + Vec2::new(w, 0.0), c + Vec2::new(0.0, r), c + Vec2::new(-w, 0.0)], fill, Stroke::NONE));
}

/// Your ship's mark: a neutral disc with a `TEXT` rim, faded by `fade` when it waits on the rim.
fn ship(p: &egui::Painter, c: Pos2, r: f32, fade: f32) {
    p.circle_filled(c, r, SHIP_FILL.gamma_multiply(fade));
    p.circle_stroke(c, r, Stroke::new(1.2, pal::TEXT.gamma_multiply(fade)));
}

/// Driving the Rhino.
fn in_rhino(gs: &GameState) -> bool {
    gs.location.in_srv && Vehicle::from_srv_type(gs.location.srv_type.as_deref()) == Vehicle::Rhino
}

/// How far apart rigs go at the least: what commanders report (docs/research/surface-mining.md), as Frontier hasn't
/// published it.
const RIG_SPACING_M: f64 = 75.0;
/// Rigs that work at once, at most, as commanders report it.
const MAX_RIGS: u32 = 6;

/// The narrowest round deposit that takes `rigs` rigs at least `spacing` metres apart: the best packing of that many
/// points in a disc (for six, one in the middle and five on a ring `spacing` out).
fn patch_width(rigs: u32, spacing: f64) -> f64 {
    match rigs {
        0 | 1 => 0.0,
        2 => spacing,
        3 => 2.0 * spacing / 3f64.sqrt(),
        4 => spacing * 2f64.sqrt(),
        5 => spacing / 36f64.to_radians().sin(),
        _ => 2.0 * spacing,
    }
}

/// How far apart to place rigs, and how many fit a deposit of a given width (a figure each), saying what that rests on.
/// `heading`: its own title, inside the radar's panel.
fn rig_guide(ui: &mut Ui, heading: bool) {
    if heading {
        ui.label(role::CARD_TITLE.text("Placing rigs"));
    }
    let spacing = distance_text(RIG_SPACING_M);
    ui.add(egui::Label::new(role::BODY.paragraph(format!("Rigs need about {spacing} between them, and commanders report up to {MAX_RIGS} working at once. A round deposit takes:"))).wrap());
    ui.add_space(space::S12 - ui.spacing().item_spacing.y);
    let rigs: Vec<String> = (2..=MAX_RIGS).map(|n| format!("{n} rigs")).collect();
    let across: Vec<String> = (2..=MAX_RIGS).map(|n| format!("{} across", distance_text(patch_width(n, RIG_SPACING_M).round()))).collect();
    let figures: Vec<Figure> = rigs.iter().zip(&across).map(|(r, a)| Figure::new(r, a)).collect();
    widgets::figure_row(ui, &figures);
    widgets::block_gap(ui);
    footnote(
        ui,
        &format!("For six, one in the middle and five on a ring {spacing} out, evenly spaced. Deposits aren't round, so take the widths as a guide; a deposit's note keeps what really fitted."),
    );
    footnote(
        ui,
        &format!(
            "Frontier hasn't published the spacing: about {spacing} is what commanders reported in September 2026 (their estimates ran from 75 to 100 m), \
             and they report that the game refuses a rig closer than that. Deposits run from a few metres to 300 m across (the game's codex, as commanders quote it), \
             and a rig extracts up to 12 chunks."
        ),
    );
}

/// The narrowest the minimap gets, metres: room for a deposit of the largest size (300 m across) beside you.
const MAP_MIN_M: f64 = 300.0;

/// A north-up map of the ground round you, framed to fit it: the deposits near you (each with its outline, the places
/// the Rhino refined there and its number), your ship, where it landed, and you. Marks the radar keeps on its rim are
/// left off. At most `max_side` wide.
fn minimap(ui: &mut Ui, v: &RadarView, scale: RadarScale, max_side: f32) {
    let near: Vec<(&Mark, (f64, f64))> = v.marks.iter().filter(|m| !scale.beyond(m.dist_m)).map(|m| (m, east_north(m.dist_m, m.bearing))).collect();
    // The frame: you, the marks and their outlines, with room round them.
    let (mut lo, mut hi) = ((0.0f64, 0.0f64), (0.0f64, 0.0f64));
    let mut take = |e: f64, n: f64, r: f64| {
        (lo.0, lo.1, hi.0, hi.1) = (lo.0.min(e - r), lo.1.min(n - r), hi.0.max(e + r), hi.1.max(n + r));
    };
    for (m, (e, n)) in &near {
        take(*e, *n, 0.0);
        if let Some(o) = &m.outline {
            take(o.east, o.north, o.radius);
        }
    }
    let mid = ((lo.0 + hi.0) / 2.0, (lo.1 + hi.1) / 2.0);
    let half = ((hi.0 - lo.0).max(hi.1 - lo.1) / 2.0 * 1.15).max(MAP_MIN_M / 2.0);
    let side = ui.available_width().min(max_side);
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(side), Sense::hover());
    let p = ui.painter_at(rect);
    p.rect_filled(rect, crate::theme::corner::CALLOUT, pal::FIELD);
    p.rect_stroke(rect, crate::theme::corner::CALLOUT, Stroke::new(1.0, pal::CARD_HI), egui::StrokeKind::Inside);
    let k = (side / 2.0 - 14.0) / half as f32;
    let at = |e: f64, n: f64| rect.center() + Vec2::new((e - mid.0) as f32, (mid.1 - n) as f32) * k;
    for o in near.iter().filter_map(|(m, _)| m.outline.as_ref()) {
        let c = at(o.east, o.north);
        let r = (o.radius as f32 * k).max(5.0);
        p.circle_filled(c, r, DEPOSIT.gamma_multiply(0.12));
        p.circle_stroke(c, r, Stroke::new(1.0, DEPOSIT.gamma_multiply(0.6)));
        for &(e, n) in &o.places {
            p.circle_filled(at(e, n), 2.2, DEPOSIT.gamma_multiply(0.8));
        }
    }
    let mut labels = Vec::new();
    let mut spots = Vec::with_capacity(near.len());
    for (m, (e, n)) in &near {
        let sp = at(*e, *n);
        spots.push(Rect::from_center_size(sp, MAP_MARK_SIZE));
        match m.kind {
            MarkKind::Deposit => {
                diamond(&p, sp, 6.0, DEPOSIT);
                if let Some(num) = m.number {
                    labels.push((sp, p.layout_no_wrap(num.to_string(), role::LABEL.semibold().font(), pal::TEXT)));
                }
            }
            MarkKind::Ship => ship(&p, sp, 5.0, 1.0),
            MarkKind::Landing => {
                p.circle_stroke(sp, 4.5, Stroke::new(1.5, pal::QUIET_MARK));
            }
        }
    }
    // You: an arrow the way you're facing.
    let me = at(0.0, 0.0);
    let (s, c) = (v.heading.to_radians().sin() as f32, v.heading.to_radians().cos() as f32);
    let turn = |x: f32, y: f32| me + Vec2::new(x * c - y * s, x * s + y * c);
    p.add(egui::Shape::convex_polygon(vec![turn(0.0, -9.0), turn(6.0, 7.0), turn(-6.0, 7.0)], pal::ACCENT, Stroke::NONE));
    let north = p.text(rect.right_top() + Vec2::new(-10.0, 8.0), Align2::RIGHT_TOP, "N ↑", role::LABEL.font(), pal::DIM);
    // A scale bar: the rig spacing when the map is zoomed in that far, else a round distance.
    let (len, text) = map_bar(f64::from(side) * 0.3 / f64::from(k));
    let a = rect.left_bottom() + Vec2::new(12.0, -12.0);
    let b = a + Vec2::new(len as f32 * k, 0.0);
    let stroke = Stroke::new(1.5, pal::QUIET_MARK);
    p.line_segment([a, b], stroke);
    p.line_segment([a, a - Vec2::new(0.0, 5.0)], stroke);
    p.line_segment([b, b - Vec2::new(0.0, 5.0)], stroke);
    let bar = p.text(a - Vec2::new(0.0, 8.0), Align2::LEFT_BOTTOM, text, role::LABEL.tabular().font(), pal::DIM);
    let mut taken = vec![Rect::from_center_size(me, Vec2::new(18.0, 18.0)), north, bar];
    taken.extend(spots);
    for (sp, galley) in labels {
        let pos = place_label(sp, galley.size(), rect.shrink(4.0), 7.0, &mut taken);
        p.galley(pos, galley, pal::TEXT);
    }
}

/// The scale bar's length and label, at most `most` metres long: the rig spacing when the map is zoomed in that far,
/// else the longest round distance that fits.
fn map_bar(most: f64) -> (f64, String) {
    if (RIG_SPACING_M..RIG_SPACING_M * 2.0).contains(&most) {
        return (RIG_SPACING_M, format!("{} · rig spacing", distance_text(RIG_SPACING_M)));
    }
    const STEPS: [f64; 14] = [10.0, 25.0, 50.0, 100.0, 250.0, 500.0, 1_000.0, 2_500.0, 5_000.0, 10_000.0, 25_000.0, 50_000.0, 100_000.0, 250_000.0];
    let len = STEPS.into_iter().rev().find(|s| *s <= most).unwrap_or(STEPS[0]);
    (len, distance_text(len))
}

/// Top-down radar centred on you, "up" = the way you're facing (like the exobiology radar), at most `max_side` wide.
fn radar(ui: &mut Ui, v: &RadarView, max_side: f32) {
    let side = ui.available_width().min(max_side);
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(side), Sense::hover());
    let p = ui.painter_at(rect);
    let c = rect.center();
    let r_px = side / 2.0 - 8.0;
    p.circle_filled(c, r_px, pal::FIELD);
    p.circle_stroke(c, r_px, Stroke::new(1.0, pal::CARD_HI));
    let scale = RadarScale::of(v);
    let step = ring_step(scale.reach_m);
    let mut ring = step;
    while ring < scale.reach_m {
        p.circle_stroke(c, r_px * (ring / scale.reach_m) as f32, Stroke::new(1.0, pal::CARD_HI));
        ring += step;
    }
    // Screen position a share `r` of the radius out on a compass `bearing`, turned so the heading points up.
    let at = |r: f64, bearing: f64| -> Pos2 {
        let a = (bearing - v.heading).to_radians();
        c + Vec2::new(a.sin() as f32, -a.cos() as f32) * (r as f32 * r_px)
    };
    let north = p.text(at(0.92, 0.0), Align2::CENTER_CENTER, "N", role::LABEL.semibold().font(), pal::DIM);
    let header = p.text(
        rect.left_top() + Vec2::new(6.0, 4.0),
        Align2::LEFT_TOP,
        format!("{} · rings every {}", distance_text(scale.reach_m), distance_text(step)),
        role::LABEL.tabular().font(),
        pal::DIM,
    );
    // Each deposit's outline under the marks, turned with them.
    let k = r_px / scale.reach_m as f32;
    let (hs, hc) = (v.heading.to_radians().sin() as f32, v.heading.to_radians().cos() as f32);
    for o in v.marks.iter().filter(|m| !scale.beyond(m.dist_m)).filter_map(|m| m.outline.as_ref()) {
        let (e, n) = (o.east as f32, o.north as f32);
        let r = o.radius as f32 * k;
        if r >= 3.0 {
            let mid = c + Vec2::new(e * hc - n * hs, -(n * hc + e * hs)) * k;
            p.circle_filled(mid, r, DEPOSIT.gamma_multiply(0.12));
            p.circle_stroke(mid, r, Stroke::new(1.0, DEPOSIT.gamma_multiply(0.6)));
        }
    }
    // Labels go on after every mark, nearest first, so none hides a mark or another label, and each stays inside.
    let mut marks: Vec<&Mark> = v.marks.iter().collect();
    marks.sort_by(|a, b| a.dist_m.total_cmp(&b.dist_m));
    let mut labels = Vec::with_capacity(marks.len());
    for m in marks {
        // Marks further out than those near you go on the rim.
        let beyond = scale.beyond(m.dist_m);
        let sp = at(if beyond { 1.0 } else { scale.at(m.dist_m) }, m.bearing);
        let fade = if beyond { 0.6 } else { 1.0 };
        match m.kind {
            MarkKind::Deposit => diamond(&p, sp, 7.0, DEPOSIT.gamma_multiply(fade)),
            MarkKind::Ship => ship(&p, sp, 6.0, fade),
            MarkKind::Landing => {
                p.circle_stroke(sp, 5.0, Stroke::new(1.5, pal::QUIET_MARK));
            }
        }
        labels.push((sp, mark_label(&p, m, beyond)));
    }
    let me = [c + Vec2::new(0.0, -9.0), c + Vec2::new(6.0, 7.0), c + Vec2::new(-6.0, 7.0)];
    p.add(egui::Shape::convex_polygon(me.to_vec(), pal::ACCENT, Stroke::NONE));
    let inside = rect.shrink(2.0);
    // A label keeps off your arrow, the N, the scale and every mark, not just the labels placed before it.
    let mut taken = vec![Rect::from_center_size(c, Vec2::new(14.0, 18.0)), north, header];
    taken.extend(labels.iter().map(|(sp, _)| Rect::from_center_size(*sp, MARK_SIZE)));
    for (sp, galley) in labels {
        let pos = place_label(sp, galley.size(), inside, 9.0, &mut taken);
        p.galley(pos, galley, pal::TEXT);
    }
}

/// The room a mark takes on the radar, which labels keep off: less than twice the gap between a mark and its label, so
/// a label never counts as covering its own mark.
const MARK_SIZE: Vec2 = Vec2::new(14.0, 16.0);
/// The same on the minimap, whose marks are smaller and sit closer to their labels.
const MAP_MARK_SIZE: Vec2 = Vec2::new(12.0, 14.0);

/// A mark's label on the radar: a deposit's number, what the mark is, and the distance of one waiting on the rim.
fn mark_label(p: &egui::Painter, m: &Mark, beyond: bool) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::default();
    if let Some(n) = m.number {
        job.append(&format!("{n} "), 0.0, role::LABEL.semibold().with_color(pal::TEXT).format());
    }
    job.append(&m.tag, 0.0, role::LABEL.with_color(pal::TEXT).format());
    if beyond {
        job.append(&format!(" · {}", distance_text(m.dist_m)), 0.0, role::LABEL.tabular().with_color(pal::DIM).format());
    }
    p.layout_job(job)
}

/// Where the top left of a label of `size` goes beside a mark at `at`: to its right, or to its left where the right has
/// no room, moved inside `bounds` where it would still cross them.
fn label_pos(at: Pos2, size: Vec2, bounds: Rect, gap: f32) -> Pos2 {
    let x = if at.x + gap + size.x <= bounds.right() { at.x + gap } else { at.x - gap - size.x };
    let y = at.y - size.y / 2.0;
    Pos2::new(x.clamp(bounds.left(), (bounds.right() - size.x).max(bounds.left())), y.clamp(bounds.top(), (bounds.bottom() - size.y).max(bounds.top())))
}

/// [`label_pos`], moved a line down or up (the nearest that's free) when it would cover a label already placed or
/// another rect in `taken`; the place chosen joins `taken`.
fn place_label(at: Pos2, size: Vec2, bounds: Rect, gap: f32, taken: &mut Vec<Rect>) -> Pos2 {
    let line = size.y + 2.0;
    let free = |p: &Pos2| !taken.iter().any(|r| r.intersects(Rect::from_min_size(*p, size)));
    let pos = [0.0, 1.0, -1.0, 2.0, -2.0, 3.0, -3.0]
        .into_iter()
        .map(|k| label_pos(at + Vec2::new(0.0, k * line), size, bounds, gap))
        .find(free)
        .unwrap_or_else(|| label_pos(at, size, bounds, gap));
    taken.push(Rect::from_min_size(pos, size));
    pos
}

/// Nearest first, at most `rows`, as a hairline table: a deposit's number, what each mark is, how far, and the compass
/// bearing to drive or fly; a deposit also the commander's note on it. True when a note changed.
/// The radar list's Guide column.
const GUIDE_W: f32 = 76.0;

fn radar_list(ui: &mut Ui, v: &RadarView, rows: usize, prefs: &mut MiningPrefs) -> bool {
    let mut changed = false;
    let mut marks: Vec<&Mark> = v.marks.iter().collect();
    marks.sort_by(|a, b| a.dist_m.total_cmp(&b.dist_m));
    marks.truncate(rows);
    let any_deposit = marks.iter().any(|m| m.deposit.is_some());
    widgets::table(ui, "mining-radar-marks", |t| {
        let t = t.vscroll(false).column(Column::exact(36.0)).column(widgets::flex_column(220.0)).column(Column::exact(96.0)).column(Column::exact(84.0));
        let t = if any_deposit { t.column(Column::exact(280.0 + TAGS_LEAD)) } else { t };
        // The surface compass guides to a mark: the overlay calls the way there.
        let t = t.column(Column::exact(GUIDE_W));
        t.header(HEAD, |mut h| {
            h.col(|ui| widgets::right(ui, |ui| th(ui, "#")));
            h.col(|ui| th(ui, "Mark"));
            h.col(|ui| widgets::right(ui, |ui| th(ui, "Distance")));
            h.col(|ui| widgets::right(ui, |ui| th(ui, "Bearing")));
            if any_deposit {
                h.col(|ui| {
                    ui.add_space(TAGS_LEAD);
                    th(ui, "Note");
                });
            }
            h.col(|_| {});
        })
        .body(|body| {
            body.rows(ROW_LINE + 8.0, marks.len(), |mut row| {
                let m = marks[row.index()];
                let (glyph, ink) = match m.kind {
                    MarkKind::Deposit => (icon::DIAMOND, DEPOSIT),
                    MarkKind::Ship => (icon::ROCKET, pal::TEXT),
                    MarkKind::Landing => (icon::MAP_PIN, pal::DIM),
                };
                row.col(|ui| {
                    if let Some(n) = m.number {
                        num(ui, VALUE.text(n.to_string()));
                    }
                });
                row.col(|ui| {
                    ui.spacing_mut().item_spacing.x = space::S8 + 2.0;
                    widgets::icon_tile(ui, glyph, 28.0, ink);
                    ui.add(egui::Label::new(NAME.text(&m.label)).truncate());
                });
                row.col(|ui| {
                    num(ui, NUM.text(distance_text(m.dist_m)));
                });
                row.col(|ui| {
                    let bearing = (m.bearing.round() as i64).rem_euclid(360);
                    num(ui, NUM.text(format!("{bearing:03}°")));
                });
                if any_deposit {
                    row.col(|ui| {
                        if let Some(i) = m.deposit
                            && let Some(d) = prefs.deposits.get_mut(i)
                        {
                            // Its own id: the rows reorder, nearest first, as you move.
                            ui.add_space(TAGS_LEAD);
                            let w = ui.available_width();
                            let id = egui::Id::new(("deposit-note", i));
                            changed |= ui.scope_builder(egui::UiBuilder::new().id(id), |ui| widgets::text_field(ui, &mut d.note, "Note: rigs that fit, density…", w).changed()).inner;
                        }
                    });
                }
                row.col(|ui| {
                    let name = match m.kind {
                        MarkKind::Deposit => m.number.map_or_else(|| format!("{} deposit", m.tag), |n| format!("{} deposit {n}", m.tag)),
                        MarkKind::Ship => "Your ship".to_string(),
                        MarkKind::Landing => "Where your ship landed".to_string(),
                    };
                    let place = nexus_model::compass::plan::Place { name, lat: m.pos.0, lon: m.pos.1, from: m.label.clone(), added: nexus_journal::Timestamp::now().0 };
                    widgets::right(ui, |ui| {
                        ui.push_id(("guide", &m.label, m.number), |ui| {
                            if m.kind == MarkKind::Ship {
                                // A ship stop, as the compass adds after the third sample: the trip says Ship, and the two are one stop.
                                let resp = widgets::button(ui, "Guide").on_hover_text("The overlay calls the way back to your ship (Navigation › Surface keeps it with the body)");
                                if resp.clicked() {
                                    let stop = nexus_model::compass::plan::Stop { ship: true, ..nexus_model::compass::plan::Stop::at(place) };
                                    crate::compass::request(ui.ctx(), crate::compass::GuideRequest { body: v.body.clone(), system_address: Some(v.system_address), stop });
                                }
                            } else {
                                crate::compass::guide_button(ui, &v.body, Some(v.system_address), place);
                            }
                        });
                    });
                });
            });
        });
    });
    changed
}

/// A round ring spacing that puts at most four rings inside `max_d` metres.
fn ring_step(max_d: f64) -> f64 {
    const STEPS: [f64; 12] = [50.0, 100.0, 250.0, 500.0, 1_000.0, 2_500.0, 5_000.0, 10_000.0, 25_000.0, 50_000.0, 100_000.0, 250_000.0];
    STEPS.into_iter().find(|s| max_d / s <= 4.0).unwrap_or(500_000.0)
}

pub(crate) fn distance_text(m: f64) -> String {
    if m < 1_000.0 {
        format!("{m:.0} m")
    } else if m < 10_000.0 {
        format!("{:.1} km", m / 1_000.0)
    } else {
        format!("{:.0} km", m / 1_000.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A deposit at `lat` on Alpha 1 (a 1,000 km body), mining location 4.
    fn site_with_spot(gs: &mut GameState, lat: f64, commodity: &str) {
        let key = SiteKey { system_address: 100, body_id: 1, location: Some(4) };
        let site = gs.mining.sites.entry(key).or_insert_with(|| SurfaceSite::new(key, "Alpha", "Alpha 1"));
        site.radius_m = Some(1_000_000.0);
        site.spots.push(Spot { lat, lon: 20.0, refined: [(commodity.to_string(), 1)].into(), found: Timestamp(1), points: vec![(lat, 20.0)] });
    }

    #[test]
    fn deposits_are_saved_once() {
        let mut gs = GameState::default();
        let mut prefs = MiningPrefs::default();
        site_with_spot(&mut gs, 10.0, "Iridium");
        assert!(remember(&gs, &mut prefs));
        assert!(!remember(&gs, &mut prefs), "nothing new the second time");
        assert_eq!(prefs.deposits.len(), 1);
        // The same deposit on a later run (a few metres off) adds what came out there; one 2 km away is another.
        gs.mining.sites.values_mut().for_each(|s| s.spots.clear());
        site_with_spot(&mut gs, 10.0003, "Platinum");
        site_with_spot(&mut gs, 10.12, "Iridium");
        assert!(remember(&gs, &mut prefs));
        assert_eq!(prefs.deposits.len(), 2);
        assert_eq!(prefs.deposits[0].commodities, ["Iridium", "Platinum"]);
    }

    /// Where the Rhino refined at a deposit is kept between runs, a place once, and the deposit's outline is drawn round
    /// those places.
    #[test]
    fn a_deposit_keeps_where_the_rhino_refined_and_its_outline_rounds_them() {
        let mut gs = GameState::default();
        let mut prefs = MiningPrefs::default();
        site_with_spot(&mut gs, 10.0, "Iridium");
        remember(&gs, &mut prefs);
        assert_eq!(prefs.deposits[0].points, [(10.0, 20.0)]);
        // A later run: a rig 75 m north (0.0043° on a 1,000 km body) and the first place again.
        gs.mining.sites.values_mut().for_each(|s| s.spots.clear());
        site_with_spot(&mut gs, 10.0, "Iridium");
        gs.mining.sites.values_mut().for_each(|s| s.spots[0].points.push((10.0043, 20.0)));
        assert!(remember(&gs, &mut prefs));
        assert!(!remember(&gs, &mut prefs), "each place once");
        let d = &prefs.deposits[0];
        assert_eq!(d.points, [(10.0, 20.0), (10.0043, 20.0)]);
        // Seen from 100 m south of the first place: a circle 75 m across, its middle 137.5 m north.
        let o = outline((9.9943, 20.0), std::iter::once((d.lat, d.lon)).chain(d.points.iter().copied()), 1_000_000.0).expect("outline");
        assert_eq!((o.north.round(), o.radius.round()), (137.0, 38.0), "{o:?}");
        assert!(o.east.abs() < 0.01 && o.places.len() == 3, "{o:?}");
        assert!(outline((9.99, 20.0), [(10.0, 20.0), (10.0, 20.0)].into_iter(), 1_000_000.0).is_none(), "one place: no outline");
    }

    #[test]
    fn rigs_that_fit_a_deposit() {
        let widths: Vec<f64> = (2..=MAX_RIGS).map(|n| patch_width(n, RIG_SPACING_M).round()).collect();
        assert_eq!(widths, [75.0, 87.0, 106.0, 128.0, 150.0]);
        assert_eq!(patch_width(1, RIG_SPACING_M), 0.0);
        // The minimap's scale bar shows the rig spacing when zoomed in far enough, else a round distance.
        assert_eq!(map_bar(100.0), (75.0, "75 m · rig spacing".to_string()));
        assert_eq!(map_bar(160.0), (100.0, "100 m".to_string()));
        assert_eq!(map_bar(4_000.0), (2_500.0, "2.5 km".to_string()));
        assert_eq!(map_bar(3.0).0, 10.0);
    }

    #[test]
    fn a_deposit_takes_the_number_a_later_landing_names() {
        let mut gs = GameState::default();
        let mut prefs = MiningPrefs::default();
        let unnamed = SiteKey { system_address: 100, body_id: 1, location: None };
        let site = gs.mining.sites.entry(unnamed).or_insert_with(|| SurfaceSite::new(unnamed, "Alpha", "Alpha 1"));
        site.radius_m = Some(1_000_000.0);
        site.spots.push(Spot { lat: 10.0, lon: 20.0, refined: [("Iridium".to_string(), 1)].into(), found: Timestamp(1), ..Default::default() });
        remember(&gs, &mut prefs);
        gs.mining.sites.clear();
        site_with_spot(&mut gs, 10.0001, "Iridium");
        assert!(remember(&gs, &mut prefs));
        assert_eq!((prefs.deposits.len(), prefs.deposits[0].location), (1, Some(4)), "one deposit, now with its number");
    }

    /// Chequers2's idea (discussion 5): two Iridium deposits on one body, told apart by their numbers and notes.
    #[test]
    fn deposits_are_numbered_on_each_body_and_keep_their_numbers() {
        let mut gs = GameState::default();
        let mut prefs = MiningPrefs::default();
        let numbers = |p: &MiningPrefs| p.deposits.iter().map(|d| d.number).collect::<Vec<_>>();
        site_with_spot(&mut gs, 10.0, "Iridium");
        site_with_spot(&mut gs, 10.12, "Iridium");
        remember(&gs, &mut prefs);
        assert_eq!(numbers(&prefs), [1, 2]);
        prefs.deposits[1].note = "1 rig".into();
        // A later run: the second deposit again (a few metres off) and a new one.
        gs.mining.sites.values_mut().for_each(|s| s.spots.clear());
        site_with_spot(&mut gs, 10.1202, "Iridium");
        site_with_spot(&mut gs, 10.3, "Ruby");
        assert!(remember(&gs, &mut prefs));
        assert_eq!(numbers(&prefs), [1, 2, 3]);
        assert_eq!(prefs.deposits[1].note, "1 rig");
        // Another body starts from 1.
        let other = SiteKey { system_address: 100, body_id: 2, location: None };
        let site = gs.mining.sites.entry(other).or_insert_with(|| SurfaceSite::new(other, "Alpha", "Alpha 2"));
        site.radius_m = Some(1_000_000.0);
        site.spots.push(Spot { lat: 0.0, lon: 0.0, refined: [("Iridium".to_string(), 1)].into(), found: Timestamp(5), ..Default::default() });
        remember(&gs, &mut prefs);
        assert_eq!(numbers(&prefs), [1, 2, 3, 1]);
    }

    /// Deposits kept by 0.7.3-beta.1 have no number: they get one, oldest first, and later ones follow.
    #[test]
    fn deposits_kept_before_numbers_get_them_in_the_order_found() {
        let deposit = |found: i64| Deposit { system_address: 100, body_id: 1, found: Timestamp(found), ..Default::default() };
        let mut deposits = vec![deposit(30), deposit(10), deposit(20)];
        assert!(number_deposits(&mut deposits));
        assert_eq!(deposits.iter().map(|d| d.number).collect::<Vec<_>>(), [3, 1, 2]);
        assert!(!number_deposits(&mut deposits), "nothing new to number");
        deposits.push(deposit(5));
        number_deposits(&mut deposits);
        assert_eq!(deposits[3].number, 4, "after the highest, though found earlier");
    }

    /// A Rhino dropped from a hover gets its location only live: it's kept once and given back to the next start.
    #[test]
    fn hover_drops_are_kept_and_given_back() {
        let mut gs = GameState::default();
        let mut prefs = MiningPrefs::default();
        let k = SiteKey { system_address: 100, body_id: 1, location: Some(6) };
        gs.mining.drops.insert(Timestamp(50), k);
        assert!(remember(&gs, &mut prefs));
        assert!(!remember(&gs, &mut prefs), "kept once");
        assert_eq!(prefs.drops, [HoverDrop { at: Timestamp(50), system_address: 100, body_id: 1, location: 6 }]);
        assert_eq!(drops(&prefs), [(Timestamp(50), k)].into());
    }

    /// Chequers2's A 1 (discussion 5): worked, but the game named no location, so "you've worked 0" was wrong.
    #[test]
    fn worked_counts_a_location_the_game_did_not_name() {
        let mut gs = GameState::default();
        gs.exploration.system_mut(100, "Alpha", Timestamp(1)).body_mut(1, "Alpha 1").mining_locations = 17;
        let unnamed = SiteKey { system_address: 100, body_id: 1, location: None };
        gs.mining.sites.insert(unnamed, SurfaceSite::new(unnamed, "Alpha", "Alpha 1"));
        let line = |gs: &GameState, k: SiteKey| locations_line(gs, &gs.mining.sites[&k]).unwrap();
        assert_eq!(line(&gs, unnamed), "17 mining locations on this body; you've worked at least 1");
        let named = SiteKey { location: Some(9), ..unnamed };
        gs.mining.sites.insert(named, SurfaceSite::new(named, "Alpha", "Alpha 1"));
        assert_eq!(line(&gs, named), "17 mining locations on this body; you've worked at least 1", "the unnamed one may be location 9");
        gs.mining.sites.remove(&unnamed);
        assert_eq!(line(&gs, named), "17 mining locations on this body; you've worked 1");
    }

    #[test]
    fn notes() {
        let mut prefs = MiningPrefs::default();
        let k = SiteKey { system_address: 100, body_id: 1, location: Some(4) };
        prefs.set_note(k, "6 rigs fit".into());
        assert_eq!(prefs.note(k), "6 rigs fit");
        prefs.set_note(k, "6 rigs fit, high".into());
        assert_eq!(prefs.notes.len(), 1);
        prefs.set_note(k, "  ".into());
        assert!(prefs.notes.is_empty(), "an emptied note is gone");
    }

    /// The radar is scaled for what's near you; a deposit far away waits at the edge instead of squeezing the rest
    /// together.
    #[test]
    fn the_radar_is_scaled_for_what_is_near_you() {
        let reach = |dists: &[f64]| RadarScale::fit(dists).reach_m.round();
        // At a deposit, two more a few hundred metres off, the ship 2 km away and another location's deposit 25 km away.
        let s = RadarScale::fit(&[50.0, 300.0, 350.0, 25_000.0, 2_000.0]);
        assert_eq!(s.reach_m.round(), 402.0, "350 m and a little room");
        assert!(s.beyond(2_000.0) && s.beyond(25_000.0) && !s.beyond(350.0));
        // At the edge, as far out as the farthest mark near you (the overlay keeps room for its number); you in the middle.
        assert_eq!((s.at(25_000.0), s.at(0.0)), (RadarScale::EDGE, 0.0));
        assert!((s.at(350.0) - RadarScale::EDGE).abs() < 1e-9);
        // Chequers2's two Iridium deposits (discussion 5), 1.8 and 4.4 km away: both near enough to show in place.
        assert_eq!(reach(&[1_800.0, 4_400.0]), 5_060.0);
        // A chain of deposits each about three times further: what's within a kilometre stays, the rest waits.
        assert_eq!(reach(&[100.0, 250.0, 700.0, 2_000.0, 6_000.0]), 805.0);
        // Flying in: the cluster 30 km off is in view, a deposit on the far side of the body isn't.
        assert_eq!(reach(&[30_000.0, 30_200.0, 30_500.0, 300_000.0]), 35_075.0);
        // No deposit yet: the ship and its last landing.
        assert_eq!(reach(&[20.0, 600.0]), 690.0);
        // In the Rhino at a new location, the body's only deposits 25 km off at another one: the ship (80 m) and the
        // landing (300 m) set the scale instead of collapsing onto your arrow.
        let rhino = RadarScale::fit(&[25_000.0, 25_200.0, 80.0, 300.0]);
        assert_eq!(rhino.reach_m.round(), 345.0);
        assert!(rhino.beyond(25_000.0) && !rhino.beyond(300.0));
        // A mark past the farthest one near you but inside the rim waits at the edge too, not squeezed in at it.
        let s = RadarScale::fit(&[100.0, 1_000.0, 1_100.0]);
        assert_eq!(s.reach_m.round(), 1_150.0);
        assert!(s.beyond(1_100.0) && !s.beyond(1_000.0));
        // Never under 250 m.
        assert_eq!(reach(&[10.0]), 250.0);
        assert_eq!(reach(&[]), 250.0);
    }

    /// A label beside a mark near the right or the bottom edge turns or moves to stay inside the radar.
    #[test]
    fn labels_stay_inside_the_radar() {
        let bounds = Rect::from_min_size(Pos2::ZERO, Vec2::splat(300.0));
        let size = Vec2::new(80.0, 16.0);
        assert_eq!(label_pos(Pos2::new(100.0, 100.0), size, bounds, 9.0), Pos2::new(109.0, 92.0), "to the right");
        assert_eq!(label_pos(Pos2::new(280.0, 100.0), size, bounds, 9.0), Pos2::new(191.0, 92.0), "to the left at the right edge");
        assert_eq!(label_pos(Pos2::new(100.0, 298.0), size, bounds, 9.0), Pos2::new(109.0, 284.0), "up from the bottom edge");
        assert_eq!(label_pos(Pos2::new(40.0, 2.0), Vec2::new(400.0, 16.0), bounds, 9.0), Pos2::new(0.0, 0.0), "wider than the radar: from its left edge");
        // Two deposits at the same place far away: the second label goes a line down; one by you goes past your arrow.
        let mut taken = vec![Rect::from_center_size(Pos2::new(150.0, 150.0), Vec2::new(14.0, 18.0))];
        assert_eq!(place_label(Pos2::new(250.0, 100.0), size, bounds, 9.0, &mut taken), Pos2::new(161.0, 92.0));
        assert_eq!(place_label(Pos2::new(250.0, 100.0), size, bounds, 9.0, &mut taken), Pos2::new(161.0, 110.0));
        assert_eq!(place_label(Pos2::new(140.0, 150.0), size, bounds, 9.0, &mut taken), Pos2::new(149.0, 160.0));
    }

    #[test]
    fn rings_and_distances() {
        assert_eq!(ring_step(300.0), 100.0);
        assert_eq!(ring_step(3_500.0), 1_000.0);
        assert_eq!(distance_text(850.4), "850 m");
        assert_eq!(distance_text(1_234.0), "1.2 km");
        assert_eq!(distance_text(48_200.0), "48 km");
    }
}
