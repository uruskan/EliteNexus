//! Where to get a material or a commodity: the nearest material trader of its kind, the nearest markets that sell it,
//! rings with hotspots for it, and, for a raw material, the planets near you richest in it. A button on a row opens a
//! panel for it (Engineering's needs and shopping list, Missions' goods): a well with one table of places, each row
//! saying where it comes from and how fresh it is, then links to the full lists (the Market page's, and Mining › Ring
//! hotspots). Each answer says what it
//! can't know.

use crate::jobs::Slot;
use crate::theme::{corner, pal, role, space};
use crate::widgets;
use egui::{Align, Color32, Frame, Layout, Margin, RichText, Ui, Vec2};
use egui_extras::Column;
use egui_phosphor::regular as icon;
use nexus_data::materials::{Material, MaterialKind};
use nexus_galaxy::{CommodityHit, CommodityQuery, GalaxyDb, HotspotHit, HotspotQuery, MaterialTrader, Sort, StationHit, StationQuery, TradeMode};
use nexus_model::GameState;
use nexus_spansh::{Coords, Reference, SearchRequest, SortDir, Spansh, filter, sort};
use serde_json::json;

/// How far around you Spansh is asked for planets rich in a raw material, ly.
const PLANETS_LY: f64 = 100.0;
/// Market prices older than this aren't offered, hours (the Market page's own default).
const MARKET_AGE_H: f64 = 72.0;
/// How many places of each kind the panel lists: the nearest traders, markets and rings, and the richest planets.
const TRADERS: usize = 2;
const MARKETS: usize = 3;
const RINGS: usize = 3;
const PLANETS: u32 = 3;
/// A row of the places table: a name over its system, with the system's copy button.
const ROW_H: f32 = 58.0;

/// What a panel asks the Market page to open.
#[derive(Debug, Clone, PartialEq)]
pub enum Goto {
    /// Services, on material traders of this kind.
    Trader(MaterialKind),
    /// Find commodity, on where to buy this commodity (its name).
    Commodity(String),
    /// Mining › Ring hotspots, for this signal (a name its picker lists).
    Hotspots(String),
}

/// What the panels search with.
pub struct Sources<'a> {
    pub db: Option<&'a GalaxyDb>,
    pub spansh: &'a Spansh,
    pub rt: &'a tokio::runtime::Handle,
}

/// What's wanted, as Elite Nexus knows it.
enum Wanted {
    Material(&'static Material),
    Commodity(&'static nexus_data::commodities::Commodity),
    /// An on-foot resource, or something unknown: no source to offer.
    Other(String),
}

impl Wanted {
    fn of(symbol: &str) -> Wanted {
        if let Some(m) = nexus_data::materials::material(symbol) {
            Wanted::Material(m)
        } else if let Some(c) = nexus_data::commodities::commodity(symbol) {
            Wanted::Commodity(c)
        } else if let Some(r) = nexus_data::materials::micro_resource(symbol) {
            Wanted::Other(r.name.clone())
        } else {
            Wanted::Other(nexus_data::commodities::prettify(symbol))
        }
    }

    fn name(&self) -> &str {
        match self {
            Wanted::Material(m) => &m.name,
            Wanted::Commodity(c) => &c.name,
            Wanted::Other(n) => n,
        }
    }
}

/// What the market database knows near you.
#[derive(Default)]
struct Local {
    traders: Vec<StationHit>,
    markets: Vec<CommodityHit>,
    hotspots: Vec<HotspotHit>,
}

/// A planet Spansh knows, with the share of the material it's made of.
struct Rich {
    body: String,
    system: String,
    distance_ly: f64,
    share: f64,
    gravity_g: Option<f64>,
}

/// Landable planets near you richest in a raw material, and how many Spansh found in all.
struct Planets {
    list: Vec<Rich>,
    matched: u64,
}

/// One list's "where to get it" panels: which one is open, and its answers.
#[derive(Default)]
pub struct WhereToGet {
    /// The symbol whose panel is open.
    open: Option<String>,
    /// What the answers were found for: the symbol, the system you were in (a jump looks again) and whether the market
    /// database was open (it opens in the background at start: once it is, it's asked too).
    key: Option<(String, u64, bool)>,
    local: Slot<Result<Local, String>>,
    planets: Slot<Result<Planets, String>>,
}

impl WhereToGet {
    /// The button at the end of a row: opens its panel, or closes it.
    pub fn button(&mut self, ui: &mut Ui, symbol: &str) {
        let open = self.open.as_deref() == Some(symbol);
        let (glyph, tip) = if open { (icon::X, "Close") } else { (icon::MAP_PIN, "Where to get it") };
        if crate::widgets::icon_button(ui, glyph, tip).clicked() {
            self.open = if open { None } else { Some(symbol.to_string()) };
        }
    }

    /// Whether `symbol`'s panel is open.
    pub fn is_open(&self, symbol: &str) -> bool {
        self.open.as_deref() == Some(symbol)
    }

    /// Opens `symbol`'s panel, as its row's button would.
    pub fn open(&mut self, symbol: &str) {
        self.open = Some(symbol.to_string());
    }

    /// `symbol`'s panel, when it's open: put it right under its row, or under the list it belongs to. It draws its own
    /// well, so it sits as well in a card as in a grouped list's row. Returns what it asks the Market page to open.
    pub fn panel(&mut self, ui: &mut Ui, gs: &GameState, src: &Sources, symbol: &str) -> Option<Goto> {
        if !self.is_open(symbol) {
            return None;
        }
        self.local.tick();
        self.planets.tick();
        let wanted = Wanted::of(symbol);
        let mut goto = None;
        well(ui, |ui| {
            if head(ui, &wanted) {
                self.open = None;
            }
            let Some(origin) = gs.location.star_pos else {
                quiet(ui, "Elite Nexus doesn't know where you are yet: jump or relog once.");
                return;
            };
            if let Wanted::Other(name) = &wanted {
                quiet(ui, &format!("Elite Nexus has no record of where {name} comes from."));
                return;
            }
            // Stations with a pad your ship fits.
            let pad = crate::finder::ship_pad(gs);
            let key = (symbol.to_string(), gs.location.system_address, src.db.is_some());
            if self.key.as_ref() != Some(&key) {
                self.key = Some(key);
                self.search(ui.ctx(), src, &wanted, origin, pad);
            }
            let local = match &self.local.last {
                Some(Ok(l)) => Some(l),
                _ => None,
            };
            let found = Found {
                traders: local.map(|l| l.traders.len()),
                planets: match &self.planets.last {
                    Some(Ok(p)) => Some(p.list.len()),
                    _ => None,
                },
                markets: local.map(|l| l.markets.len()),
                rings: local.map(|l| l.hotspots.len()),
            };
            let scope = scope(&wanted, pad, found);
            if !scope.is_empty() {
                ui.add(egui::Label::new(role::SECONDARY.paragraph(scope)).wrap());
            }
            goto = self.places(ui, &wanted, pad);
        });
        goto
    }

    /// Starts the searches for what's wanted, around `origin`, at stations with a pad at least `pad` big: the market
    /// database's and Spansh's.
    fn search(&mut self, ctx: &egui::Context, src: &Sources, wanted: &Wanted, origin: [f64; 3], pad: Option<char>) {
        self.local = Slot::default();
        self.planets = Slot::default();
        if let Some(db) = src.db {
            let db = db.clone();
            let trader = match wanted {
                Wanted::Material(m) if m.tradeable => Some(match m.kind {
                    MaterialKind::Raw => MaterialTrader::Raw,
                    MaterialKind::Manufactured => MaterialTrader::Manufactured,
                    MaterialKind::Encoded => MaterialTrader::Encoded,
                }),
                _ => None,
            };
            let goods = match wanted {
                Wanted::Commodity(c) => Some(c.symbol.clone()),
                _ => None,
            };
            if trader.is_some() || goods.is_some() {
                self.local.run(ctx, move || {
                    let mut found = Local::default();
                    if let Some(t) = trader {
                        let q = StationQuery { origin, material_trader: Some(t), min_pad: pad, limit: TRADERS, ..Default::default() };
                        found.traders = db.stations_near(&q).map_err(|e| e.to_string())?;
                    }
                    if let Some(symbol) = goods {
                        let q = CommodityQuery {
                            commodity: symbol.clone(),
                            mode: TradeMode::BuyFromStation,
                            origin: Some(origin),
                            min_pad: pad,
                            max_age_hours: Some(MARKET_AGE_H),
                            sort: Sort::Nearest,
                            limit: MARKETS,
                            ..Default::default()
                        };
                        found.markets = db.search_commodity(&q).map_err(|e| e.to_string())?;
                        let h = HotspotQuery { origin, signal: symbol, limit: RINGS, ..Default::default() };
                        found.hotspots = db.hotspots_near(&h).map_err(|e| e.to_string())?;
                    }
                    Ok(found)
                });
            }
        }
        if let Wanted::Material(m) = wanted
            && m.kind == MaterialKind::Raw
        {
            let spansh = src.spansh.clone();
            let req = rich_planets(&m.name, origin);
            let name = m.name.clone();
            self.planets.run_async(ctx, src.rt, async move {
                let res = spansh.search_bodies(&req).await.map_err(|e| e.to_string())?;
                let list = res
                    .results
                    .into_iter()
                    .map(|b| Rich {
                        share: b.materials.iter().find(|s| s.name.eq_ignore_ascii_case(&name)).map_or(0.0, |s| s.share),
                        distance_ly: b.distance.unwrap_or(0.0),
                        gravity_g: b.gravity,
                        system: b.system_name,
                        body: b.name,
                    })
                    .collect();
                Ok(Planets { list, matched: res.count })
            });
        }
    }

    /// The places found, in one table, then what a search found none of or couldn't ask, the links to the Market page's
    /// full lists, and where it all comes from.
    fn places(&self, ui: &mut Ui, wanted: &Wanted, pad: Option<char>) -> Option<Goto> {
        let mut goto = None;
        let mut rows: Vec<Place> = Vec::new();
        let mut notes: Vec<String> = Vec::new();
        let local = match &self.local.last {
            Some(Ok(l)) => Some(l),
            Some(Err(e)) => {
                notes.push(e.clone());
                None
            }
            None => None,
        };
        // Nothing found and nothing looking: there's no database to ask.
        let no_db = self.local.last.is_none() && !self.local.busy();
        match wanted {
            Wanted::Material(m) => {
                if !m.tradeable {
                    notes.push(format!("No material trader takes {} materials.", m.category));
                } else if let Some(l) = local {
                    rows.extend(l.traders.iter().map(|t| trader_row(t, m.kind)));
                    if l.traders.is_empty() {
                        notes.push(no_trader(&m.kind.label().to_lowercase(), pad));
                    }
                } else if no_db {
                    notes.push(no_database().into());
                }
                if m.kind == MaterialKind::Raw {
                    match &self.planets.last {
                        Some(Ok(p)) => {
                            rows.extend(p.list.iter().map(|b| planet_row(b, &m.name)));
                            if p.list.is_empty() {
                                notes.push(format!("Spansh knows no landable planet with {} within {PLANETS_LY:.0} ly.", m.name));
                            } else if p.matched > p.list.len() as u64 {
                                notes.push(format!("{} of the {} landable planets within {PLANETS_LY:.0} ly that Spansh knows have it.", p.list.len(), group(p.matched)));
                            }
                        }
                        Some(Err(e)) => notes.push(format!("Spansh didn't answer: {e}")),
                        None => {}
                    }
                }
            }
            Wanted::Commodity(c) => {
                if let Some(l) = local {
                    rows.extend(l.markets.iter().map(market_row));
                    if l.markets.is_empty() {
                        notes.push(no_market(&c.name, pad));
                    }
                    rows.extend(l.hotspots.iter().map(ring_row));
                } else if no_db {
                    notes.push(no_database().into());
                }
            }
            Wanted::Other(_) => {}
        }
        let busy = self.local.busy() || self.planets.busy();
        let note = if self.planets.busy() { "Spansh can take a few seconds" } else { "" };
        widgets::loading(ui, busy, "Looking…", note, |ui| {
            if !rows.is_empty() {
                table(ui, &rows);
            }
            for n in &notes {
                quiet(ui, n);
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = space::S16;
            match wanted {
                Wanted::Material(m) if m.tradeable => {
                    if widgets::link(ui, &format!("All {} traders", m.kind.label().to_lowercase())).on_hover_text("The Market page's list of them").clicked() {
                        goto = Some(Goto::Trader(m.kind));
                    }
                }
                Wanted::Commodity(c) => {
                    if widgets::link(ui, "Where to buy it").on_hover_text("Every market that sells it, on the Market page").clicked() {
                        goto = Some(Goto::Commodity(c.name.clone()));
                    }
                    let rings = local.is_some_and(|l| !l.hotspots.is_empty());
                    if let Some(s) = crate::pages::market::hotspot_signal(&c.name).filter(|_| rings)
                        && widgets::link(ui, "Ring hotspots").on_hover_text("Every ring with hotspots for it, on the Mining page").clicked()
                    {
                        goto = Some(Goto::Hotspots(s.to_string()));
                    }
                }
                _ => {}
            }
        });
        match wanted {
            Wanted::Material(m) => {
                if m.tradeable {
                    widgets::footnote(
                        ui,
                        &format!(
                            "{} The nearest Elite Nexus's market database knows (from the live feed, your journal and the Spansh import): a trader it hasn't heard of isn't here.",
                            trade_words(m)
                        ),
                    );
                }
                if m.kind == MaterialKind::Raw {
                    widgets::footnote(
                        ui,
                        "From Spansh, among the planets commanders scanned and shared. The share is the planet's own mix, as its scan shows it: what you find on the ground varies from spot to spot.",
                    );
                }
                widgets::footnote(ui, &format!("{} Elite Nexus has no list of where each material drops.", other_sources(m)));
            }
            Wanted::Commodity(_) => widgets::footnote(
                ui,
                &format!(
                    "The nearest Elite Nexus's market database knows: markets as someone last reported them, and rings someone scanned. A market or ring nobody reported isn't here. A fleet carrier ({}) says who may dock, as last reported.",
                    icon::ANCHOR
                ),
            ),
            Wanted::Other(_) => {}
        }
        goto
    }
}

/// The panel's well: `FIELD`, as a note inside a card is, with spacing of its own (a grouped list's row has none).
fn well<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    Frame::new()
        .fill(pal::FIELD)
        .corner_radius(corner::CALLOUT)
        .inner_margin(Margin::same(space::S16 as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                ui.spacing_mut().item_spacing = Vec2::new(space::S8, space::S12);
                add(ui)
            })
            .inner
        })
        .inner
}

/// The well's first lines: what's wanted and what it is, and a button that closes the panel. True when it's clicked.
fn head(ui: &mut Ui, wanted: &Wanted) -> bool {
    let what = match wanted {
        Wanted::Material(m) => {
            let family = match m.raw_category() {
                Some(c) => format!("Category {c}"),
                None => format!("{} family", m.category),
            };
            vec![format!("{} material", m.kind.label()), format!("Grade {}", m.grade), family]
        }
        Wanted::Commodity(c) if !c.category.is_empty() => vec!["Commodity".into(), c.category.clone()],
        Wanted::Commodity(_) => vec!["Commodity".into()],
        Wanted::Other(_) => Vec::new(),
    };
    ui.horizontal(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
            let close = widgets::icon_button(ui, icon::X, "Close").clicked();
            ui.with_layout(Layout::left_to_right(Align::Min), |ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.add(egui::Label::new(role::BODY.semibold().text(format!("Where to get {}", wanted.name()))).wrap());
                    if !what.is_empty() {
                        widgets::facts_line(ui, None, &what, None, |_| {});
                    }
                });
            });
            close
        })
        .inner
    })
    .inner
}

/// What the panel looks for, and how far, in a sentence: the limits it searches within (stations with a pad your ship
/// fits, when it's known).
/// `found`: how many of each the searches gave, once they've answered, so the sentence counts what the table shows
/// (it said "the 2 nearest traders" over one).
fn scope(wanted: &Wanted, pad: Option<char>, found: Found) -> String {
    let with = if pad.is_some() { " with a pad your ship fits" } else { "" };
    // "the 2 nearest …s", "the nearest …" for one; the limit until the search answers, or when it found none.
    let nearest = |n: Option<usize>, max: usize, what: &str| match n.filter(|n| *n > 0).unwrap_or(max).min(max) {
        1 => format!("the nearest {what}"),
        k => format!("the {k} nearest {what}s"),
    };
    let planets = match found.planets.filter(|n| *n > 0).unwrap_or(PLANETS as usize).min(PLANETS as usize) {
        1 => format!("the landable planet within {PLANETS_LY:.0} ly richest in it"),
        k => format!("the {k} landable planets within {PLANETS_LY:.0} ly richest in it"),
    };
    let sentence = match wanted {
        Wanted::Material(m) if m.tradeable && m.kind == MaterialKind::Raw => format!("{}{with}, and {planets}.", nearest(found.traders, TRADERS, "raw material trader")),
        Wanted::Material(m) if m.tradeable => format!("{}{with}.", nearest(found.traders, TRADERS, &format!("{} material trader", m.kind.label().to_lowercase()))),
        Wanted::Material(m) if m.kind == MaterialKind::Raw => format!("{planets}."),
        Wanted::Commodity(_) => format!(
            "{} that sold it in the last {MARKET_AGE_H:.0} hours{with}, and {} with hotspots for it.",
            nearest(found.markets, MARKETS, "market"),
            nearest(found.rings, RINGS, "ring")
        ),
        _ => String::new(),
    };
    let mut c = sentence.chars();
    c.next().map_or_else(String::new, |f| f.to_uppercase().chain(c).collect())
}

/// How many places of each kind the searches found; None until one has answered.
#[derive(Debug, Clone, Copy, Default)]
struct Found {
    traders: Option<usize>,
    planets: Option<usize>,
    markets: Option<usize>,
    rings: Option<usize>,
}

fn pad_name(p: char) -> &'static str {
    match p {
        'L' => "Large",
        'M' => "Medium",
        _ => "Small",
    }
}

/// No trader of a kind was found; `pad` is your ship's, when it's known.
fn no_trader(kind: &str, pad: Option<char>) -> String {
    match pad {
        None => format!("No {kind} material trader is in Elite Nexus's market database."),
        Some(_) => format!("No {kind} material trader Elite Nexus knows of has a pad your ship fits."),
    }
}

/// No market was found that sold a commodity; `pad` is your ship's, when it's known.
fn no_market(name: &str, pad: Option<char>) -> String {
    let with = if pad.is_some() { " (with a pad your ship fits)" } else { "" };
    format!("No market Elite Nexus knows sold {name} in the last {MARKET_AGE_H:.0} hours{with}.")
}

/// One row of the places table.
struct Place {
    icon: &'static str,
    name: String,
    system: String,
    /// A fleet carrier's docking access: the tag's word, its colour, and what it means.
    tag: Option<(&'static str, Color32, String)>,
    /// What's there, and a detail under it.
    what: String,
    detail: String,
    distance: Option<f64>,
    /// Where the row comes from, and when that last heard of it (unix seconds).
    from: &'static str,
    seen: Option<i64>,
}

fn trader_row(t: &StationHit, kind: MaterialKind) -> Place {
    let s = &t.station;
    let mut detail = Vec::new();
    if let Some(p) = s.max_pad {
        detail.push(format!("{} pad", pad_name(p)));
    }
    if let Some(ls) = s.dist_ls {
        detail.push(format!("{} ls", nexus_data::names::group_digits(ls.round() as i64)));
    }
    Place {
        icon: icon::ARROWS_LEFT_RIGHT,
        name: s.name.clone(),
        system: s.system.clone(),
        tag: None,
        what: format!("{} material trader", kind.label()),
        detail: detail.join(" · "),
        distance: Some(t.distance_ly),
        from: "Market database",
        seen: (s.updated_unix > 0).then_some(s.updated_unix),
    }
}

fn market_row(h: &CommodityHit) -> Place {
    let glyph = if h.is_carrier {
        icon::ANCHOR
    } else if h.is_planetary {
        icon::PLANET
    } else {
        icon::STOREFRONT
    };
    Place {
        icon: glyph,
        name: h.station.clone(),
        system: h.system.clone(),
        tag: h.is_carrier.then(|| access_tag(h.carrier_access.as_deref())),
        what: format!("{} Cr", nexus_data::names::group_digits(h.price)),
        detail: format!("{} t in stock", nexus_data::names::group_digits(h.quantity)),
        distance: h.distance_ly,
        from: "Market database",
        seen: Some(h.updated_unix),
    }
}

fn ring_row(h: &HotspotHit) -> Place {
    Place {
        icon: icon::DIAMONDS_FOUR,
        name: h.body_name.clone(),
        system: h.system.clone(),
        tag: None,
        what: if h.count == 1 { "1 hotspot".to_string() } else { format!("{} hotspots", h.count) },
        detail: "Ring".into(),
        distance: Some(h.distance_ly),
        from: "Market database",
        seen: (h.updated_unix > 0).then_some(h.updated_unix),
    }
}

fn planet_row(b: &Rich, material: &str) -> Place {
    Place {
        icon: icon::PLANET,
        name: b.body.clone(),
        system: b.system.clone(),
        tag: None,
        what: format!("{:.1} % {material}", b.share),
        detail: b.gravity_g.map(|g| format!("{g:.2} g")).unwrap_or_default(),
        distance: Some(b.distance_ly),
        from: "Spansh",
        seen: None,
    }
}

/// A fleet carrier's docking access as its tag: the word, its colour, and on hover what it means, as last reported.
fn access_tag(access: Option<&str>) -> (&'static str, Color32, String) {
    let key = access.map(|a| a.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_ascii_lowercase());
    let (word, colour, who) = match key.as_deref() {
        Some("all") => ("Open", pal::GOOD, "everyone"),
        Some("none") => ("Owner only", pal::BAD, "nobody but the owner"),
        Some("friends") => ("Friends", pal::WARN, "friends only"),
        Some("squadron") => ("Squadron", pal::WARN, "squadron only"),
        Some("squadronfriends") => ("Squadron, friends", pal::WARN, "squadron and friends"),
        _ => ("Docking unknown", pal::TEXT, ""),
    };
    let tip = match access {
        Some(a) => format!(
            "Docking: {}, as last reported with its market. Its owner can change that at any time, so it may differ when you get there.",
            if who.is_empty() { a } else { who }
        ),
        None => "Who may dock was never reported for this carrier: older reports of its market don't include it.".to_string(),
    };
    (word, colour, tip)
}

/// The places as a table: the place over its system, what's there, how far, and where the row comes from.
fn table(ui: &mut Ui, rows: &[Place]) {
    let now = nexus_journal::Timestamp::now().0;
    // Two panels can be open at once (a blueprint's and the shopping list's): each table an id of its own.
    let id = format!("where-to-get-{}", ui.id().value());
    if ui.available_width() < WIDE_TABLE {
        narrow_table(ui, &format!("{id}-narrow"), rows, now);
        return;
    }
    widgets::table(ui, &id, |t| {
        t.vscroll(false)
            .column(widgets::flex_column(150.0))
            .column(widgets::flex_column(110.0))
            .column(Column::exact(64.0))
            .column(Column::exact(130.0))
            .header(30.0, |mut h| {
                h.col(|ui| widgets::th(ui, "Place"));
                h.col(|ui| widgets::th(ui, "What's there"));
                h.col(|ui| widgets::right(ui, |ui| widgets::th(ui, "Distance")));
                h.col(|ui| {
                    ui.add_space(space::S12);
                    widgets::th(ui, "From");
                });
            })
            .body(|body| {
                body.rows(ROW_H, rows.len(), |mut row| {
                    let Some(p) = rows.get(row.index()) else { return };
                    row.col(|ui| place_cell(ui, p));
                    row.col(|ui| two_lines(ui, role::BODY.tabular().text(&p.what), &p.detail));
                    row.col(|ui| {
                        match p.distance {
                            Some(d) => widgets::td_num(ui, format!("{} ly", nexus_data::names::group_digits(d.round() as i64))),
                            None => widgets::td_num(ui, role::BODY.with_color(pal::DIM).text("—")),
                        };
                    });
                    row.col(|ui| {
                        // Set off from the distances before it.
                        ui.add_space(space::S12);
                        ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), role::BODY.line + 2.0 + role::SECONDARY.line), Layout::top_down(Align::Min), |ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.add(egui::Label::new(role::BODY.text(p.from)).truncate());
                            match p.seen {
                                Some(t) => {
                                    widgets::freshness_about(ui, now - t, "When Elite Nexus's database last heard of it");
                                }
                                None => {
                                    ui.add(egui::Label::new(role::SECONDARY.text("Shared scans")).truncate());
                                }
                            }
                        });
                    });
                });
            });
    });
}

/// The narrowest the places table fits with its From column: below it, [`narrow_table`].
const WIDE_TABLE: f32 = 500.0;

/// The places table in a narrow panel (beside another card, or in a 1,000-pt window): the place, what's there, and the
/// distance over how fresh it is; the notes under the table say where each kind of row comes from.
fn narrow_table(ui: &mut Ui, id: &str, rows: &[Place], now: i64) {
    widgets::table(ui, id, |t| {
        t.vscroll(false)
            .column(widgets::flex_column(130.0))
            .column(widgets::flex_column(90.0))
            .column(Column::exact(84.0))
            .header(30.0, |mut h| {
                h.col(|ui| widgets::th(ui, "Place"));
                h.col(|ui| widgets::th(ui, "What's there"));
                h.col(|ui| widgets::right(ui, |ui| widgets::th(ui, "Distance")));
            })
            .body(|body| {
                body.rows(ROW_H, rows.len(), |mut row| {
                    let Some(p) = rows.get(row.index()) else { return };
                    row.col(|ui| place_cell(ui, p));
                    row.col(|ui| two_lines(ui, role::BODY.tabular().text(&p.what), &p.detail));
                    row.col(|ui| {
                        ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), role::BODY.line + 2.0 + role::SECONDARY.line), Layout::top_down(Align::Max), |ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            match p.distance {
                                Some(d) => ui.label(role::BODY.tabular().text(format!("{} ly", nexus_data::names::group_digits(d.round() as i64)))),
                                None => ui.label(role::BODY.with_color(pal::DIM).text("—")),
                            };
                            match p.seen {
                                Some(t) => widgets::freshness_about(ui, now - t, &format!("{}: when Elite Nexus's database last heard of it", p.from)),
                                None => ui.label(role::SECONDARY.text(p.from)).on_hover_text("Shared scans"),
                            };
                        });
                    });
                });
            });
    });
}

/// A place's cell, as `widgets::NameCell` draws one: its kind as an icon on a tile, its name (a carrier's docking tag
/// after it, its meaning on hover over the name) over its system with a copy button. Not a link: there's nowhere to open
/// it.
fn place_cell(ui: &mut Ui, p: &Place) {
    let mut cell = widgets::NameCell::new(p.icon, &p.name).system(&p.system);
    if let Some((t, c, _)) = &p.tag {
        cell = cell.tag(t, *c);
    }
    let name = cell.show(ui);
    if let Some((_, _, tip)) = &p.tag {
        name.on_hover_text(tip.as_str());
    }
}
/// Why nothing came from the market database: it's still opening, or it couldn't be opened.
fn no_database() -> &'static str {
    if crate::market::db_opening() { "The market database is still opening: look again in a moment." } else { "The market database isn't open." }
}

/// A cell's two lines: the value, and a detail under it in `DIM`; centred in its row, as the place's cell is (a plain
/// `vertical` would sit at the top).
fn two_lines(ui: &mut Ui, first: RichText, second: &str) {
    let height = role::BODY.line + if second.is_empty() { 0.0 } else { 2.0 + role::SECONDARY.line };
    ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), height), Layout::top_down(Align::Min), |ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.add(egui::Label::new(first).truncate());
        if !second.is_empty() {
            ui.add(egui::Label::new(role::SECONDARY.text(second)).truncate());
        }
    });
}

/// Spansh: landable planets within [`PLANETS_LY`] of `origin` that have the material, richest first.
fn rich_planets(material: &str, origin: [f64; 3]) -> SearchRequest {
    SearchRequest::new()
        .near(Reference::Coords(Coords::new(origin[0], origin[1], origin[2])))
        .within(PLANETS_LY)
        .filter("is_landable", filter::eq(true))
        .filter("materials", json!([{ "name": material, "value": [0, 100], "comparison": "<=>" }]))
        .sort(sort::named("materials", material, SortDir::Desc))
        .size(PLANETS)
}

/// What a trader takes for this material: any other of its kind, those of its own category (or family) at the usual
/// rate and the rest at six times the cost, as the shopping list's "Trade across categories" counts it.
fn trade_words(m: &Material) -> String {
    let (own, others) = match m.raw_category() {
        Some(c) => (format!("category {c}"), "the other categories"),
        None => (format!("the {} family", m.category), "the other families"),
    };
    format!("There, any other {} material trades for it: from {own} at the usual rate, from {others} at six times the cost.", m.kind.label().to_lowercase())
}

/// Where materials of its kind come from, in general.
fn other_sources(m: &Material) -> &'static str {
    match m.kind {
        MaterialKind::Raw => "Raw materials are also mined: on planet surfaces with the SRV, and from asteroids.",
        MaterialKind::Manufactured => "Manufactured materials are also salvaged: from signal sources, settlements and the ships you destroy.",
        MaterialKind::Encoded => "Encoded materials are also scanned: from ships, data points, signal sources and settlements.",
    }
}

/// A line saying what a search found none of, or why it couldn't look.
fn quiet(ui: &mut Ui, text: &str) {
    ui.add(egui::Label::new(role::SECONDARY.paragraph(text)).wrap());
}

fn group(n: u64) -> String {
    nexus_data::names::group_digits(i64::try_from(n).unwrap_or(i64::MAX))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A row's symbol finds what it is: a material, a commodity, or something without a known source.
    #[test]
    fn what_is_wanted() {
        assert!(matches!(Wanted::of("polonium"), Wanted::Material(m) if m.kind == MaterialKind::Raw && m.tradeable));
        assert!(matches!(Wanted::of("Gold"), Wanted::Commodity(c) if c.symbol == "gold"));
        assert!(matches!(Wanted::of("$gold_name;"), Wanted::Commodity(_)));
        assert!(matches!(Wanted::of("opticallens"), Wanted::Other(_)), "an on-foot resource");
        assert!(matches!(Wanted::of("guardian_sentinel_wreckagecomponents"), Wanted::Material(m) if !m.tradeable));
    }

    /// The Spansh request for planets rich in a raw material: landable, with it, richest first, near you.
    #[test]
    fn rich_planets_request() {
        let j = rich_planets("Polonium", [1.0, 2.0, 3.0]).to_json();
        assert_eq!(j["filters"]["is_landable"], json!({"value": true}));
        assert_eq!(j["filters"]["materials"], json!([{"name": "Polonium", "value": [0, 100], "comparison": "<=>"}]));
        assert_eq!(j["sort"], json!([{"materials": [{"name": "Polonium", "direction": "desc"}]}]));
        assert_eq!(j["filters"]["distance"], json!({"min": "0", "max": "100"}));
        assert_eq!(j["size"], json!(3));
    }

    #[test]
    fn trades_and_sources_in_words() {
        let po = nexus_data::materials::material("polonium").expect("polonium");
        assert_eq!(trade_words(po), "There, any other raw material trades for it: from category 6 at the usual rate, from the other categories at six times the cost.");
        let m = nexus_data::materials::material("chemicalprocessors").expect("chemical processors");
        assert!(trade_words(m).contains("any other manufactured material") && trade_words(m).contains("from the Chemical family at the usual rate, from the other families"), "{}", trade_words(m));
        assert!(other_sources(m).starts_with("Manufactured"));
    }

    /// The pad looked for, in words: your ship's, another, or any; and the limits the panel searches within.
    #[test]
    fn pads_and_limits_in_words() {
        assert_eq!(no_trader("raw", Some('M')), "No raw material trader Elite Nexus knows of has a pad your ship fits.");
        assert_eq!(no_trader("encoded", None), "No encoded material trader is in Elite Nexus's market database.");
        assert_eq!(no_market("Gold", Some('L')), "No market Elite Nexus knows sold Gold in the last 72 hours (with a pad your ship fits).");
        assert_eq!(no_market("Gold", None), "No market Elite Nexus knows sold Gold in the last 72 hours.");
        let po = Wanted::of("polonium");
        assert_eq!(scope(&po, Some('M'), Found::default()), "The 2 nearest raw material traders with a pad your ship fits, and the 3 landable planets within 100 ly richest in it.");
        assert_eq!(scope(&Wanted::of("guardian_sentinel_wreckagecomponents"), None, Found::default()), "");
        assert!(scope(&Wanted::of("gold"), None, Found::default()).starts_with("The 3 nearest markets that sold it in the last 72 hours, and"));
        // It counts what the table shows: one trader found isn't "the 2 nearest".
        let one = Found { traders: Some(1), planets: Some(3), ..Found::default() };
        assert_eq!(scope(&po, None, one), "The nearest raw material trader, and the 3 landable planets within 100 ly richest in it.");
        let gold = Found { markets: Some(2), rings: Some(1), ..Found::default() };
        assert_eq!(scope(&Wanted::of("gold"), None, gold), "The 2 nearest markets that sold it in the last 72 hours, and the nearest ring with hotspots for it.");
    }

    /// A carrier's docking access as its tag: open, owner only, or unknown when never reported.
    #[test]
    fn carrier_tags() {
        assert_eq!(access_tag(Some("all")).0, "Open");
        assert_eq!(access_tag(Some("Squadron Friends")).0, "Squadron, friends");
        assert_eq!(access_tag(Some("none")).1, pal::BAD);
        let (word, colour, tip) = access_tag(None);
        assert_eq!((word, colour), ("Docking unknown", pal::TEXT));
        assert!(tip.contains("never reported"));
    }
}
