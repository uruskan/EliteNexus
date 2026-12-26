//! Market: live EDDN-fed galaxy database — commodity pages, abnormal prices, trade routes, services,
//! hotspots. Commodity and station names are links: they open the commodity's page (where to buy,
//! where to sell, latest prices) or the station's market.

use crate::finder::{self, carriers_here, presence, Presence, SellPlan};
use crate::jobs::Slot;
use crate::market::{ImportJob, ImportSource, MarketService, SPANSH_STATIONS_URL};
use crate::runplan::{self, Order, PlanInput, RunPlan};
use crate::settings::PriceWatch;
use crate::theme::{corner, pal, role, space, Role, Weight};
use crate::widgets::{self, ListRow, Steps, Suggestion, TableSort, badge, cmp_opt, cmp_text, duration, empty, short_credits};
use egui::{Color32, RichText, Ui};
use egui_extras::Column;
use egui_phosphor::regular as icon;
use nexus_galaxy::{
    CommodityHit, CommodityInfo, CommodityQuery, CommodityQuote, CommoditySummary, Deal, DealQuery, GalaxyDb, HotspotHit, HotspotQuery, MaterialTrader, PricePoint,
    PriceIndex, PriceSince, Services, Sort, StationHit, StationInfo, StationMarket, StationQuery, Stood, TechBroker, TradeMode, TradeQuery, TradeRoute,
};
use nexus_model::GameState;
use rustc_hash::FxHashMap;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Tab {
    #[default]
    Commodity,
    /// Shopping trip: several goods, and the shortest trip that buys them all.
    Trip,
    Abnormal,
    Plan,
    Sell,
    Routes,
    Services,
    /// No longer a tab here: Mining hotspots is on the Mining page (`mining::Tab::Hotspots`). Kept so a settings file
    /// that saved it still reads; [`MarketPrefs`] opens it as Find commodity, and the app opens Mining's tab instead.
    Hotspots,
    Alerts,
    Docked,
    Database,
}

impl Tab {
    /// For `--tab` (screenshots): `commodity` (or `browse`: its search field's whole list open; `pick`: its first row
    /// picked, with the market's card), `trip`, `abnormal`, `sell`, `routes`, `services`, `alerts`, `station` (or
    /// `docked`; `station-5`, `station-sell`: see [`MarketUi::shot_station`]), `database`, `rares` (Find commodity's
    /// Every rare good). (`hotspots` is Mining's now.)
    pub fn from_name(name: &str) -> Option<Tab> {
        Some(match name.to_ascii_lowercase().as_str() {
            "station-5" | "station-sell" => Tab::Docked,
            "commodity" | "browse" | "pick" | "rares" => Tab::Commodity,
            "trip" => Tab::Trip,
            "abnormal" => Tab::Abnormal,
            "plan" => Tab::Plan,
            "sell" => Tab::Sell,
            "routes" => Tab::Routes,
            "services" => Tab::Services,
            "alerts" => Tab::Alerts,
            "docked" | "station" => Tab::Docked,
            "database" => Tab::Database,
            _ => return None,
        })
    }
}

/// Which list a commodity page shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Side {
    /// Markets selling it (you buy).
    #[default]
    Buy,
    /// Markets buying it (you sell).
    Sell,
    /// Every market trading it, newest price first.
    Latest,
}

/// The Market page's choices, kept in settings.json so the page opens as it was left.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MarketPrefs {
    pub tab: Tab,
    /// The commodity page shown last (its display name), and the ones before it, newest first.
    pub commodity: String,
    pub recent: Vec<String>,
    pub side: Side,
    pub sort: Sort,
    pub max_dist: f64,
    pub min_pad: Option<char>,
    /// The pad filter follows the current ship until the commander picks one.
    pub pad_auto: bool,
    pub max_age_h: f64,
    pub min_qty: i64,
    pub carriers: bool,
    /// Include fleet carriers restricted to owner, friends or squadron (shared with `carriers`).
    pub restricted_carriers: bool,
    pub planetary: bool,
    /// Find commodity: the Rare Goods page (every rare good taken as one) is open instead of `commodity`. It's
    /// `Some("")`; a file saved before Find commodity lost its Category field may hold a category's name, and opens
    /// on all of them too. (That file's `category` is ignored.)
    pub rare_goods: Option<String>,
    /// The Rare Goods page shows Every rare good (each at its home station) in place of `side`'s list.
    pub rare_homes: bool,
    /// Trade routes: area and longest hop.
    pub radius: f64,
    pub hop: f64,
    /// Trade routes, while docked: only the routes that start at that station.
    pub routes_here: bool,
    /// Trade routes: the cargo space each route fills, set by the commander (a trade ship they're not flying);
    /// `None` follows the hold of the ship they fly.
    pub route_cargo: Option<i64>,
    /// Shopping trip: the goods to buy, in the order added (at most [`finder::TRIP_GOODS`]).
    pub trip: Vec<TripGood>,
    /// Sell my cargo: buyers within.
    pub sell_radius: f64,
    pub hotspot_signal: String,
    pub hotspot_min: i64,
    /// Abnormal prices: stations paying far above (or selling far below) the galactic average.
    pub abn_mode: TradeMode,
    pub abn_ratio: f64,
    /// `None` = the whole galaxy.
    pub abn_radius: Option<f64>,
    pub abn_age_h: f64,
    pub abn_carriers: bool,
    pub abn_restricted_carriers: bool,
    /// Pinned market entries, oldest first, and whether their panel is open.
    pub pins: Vec<Pin>,
    pub pins_open: bool,
    /// Run planner: how far from an order to look for its seller or buyer, sellers by price (not
    /// detour), sell what is aboard first, fleet carriers as found sellers or buyers.
    pub plan_radius: f64,
    pub plan_cheapest: bool,
    pub plan_hold: bool,
    pub plan_carriers: bool,
    pub plan_restricted_carriers: bool,
    /// Station tab: the markets open side by side (market ids, oldest first, at most [`MAX_TILES`]).
    pub tiles: Vec<u64>,
    /// Station tab: the list of markets on the left is shown.
    pub tiles_list: bool,
    /// Station tab: the list shows this system's stations and carriers without a market in the database too.
    pub tiles_unknown: bool,
    /// Station tab: which goods the markets list.
    pub tiles_show: TileShow,
    /// Markets opened lately, newest first (the list's Recent section).
    pub recent_markets: Vec<RecentMarket>,
    /// The market the game wrote last (its id and time): a market opened in the game opens here once.
    pub seen_docked: (u64, i64),
    /// Services: fleet carriers and planetary ports among the stations listed.
    pub services_carriers: bool,
    pub services_restricted_carriers: bool,
    pub services_planetary: bool,
}

impl Default for MarketPrefs {
    fn default() -> Self {
        MarketPrefs {
            tab: Tab::Commodity,
            commodity: "Tritium".into(),
            recent: Vec::new(),
            side: Side::Buy,
            sort: Sort::BestPrice,
            max_dist: 100.0,
            min_pad: None,
            pad_auto: true,
            max_age_h: 72.0,
            min_qty: 1,
            carriers: true,
            restricted_carriers: false,
            planetary: true,
            rare_goods: None,
            rare_homes: false,
            radius: 40.0,
            hop: 25.0,
            routes_here: false,
            route_cargo: None,
            trip: Vec::new(),
            sell_radius: 60.0,
            hotspot_signal: "Low Temperature Diamonds".into(),
            hotspot_min: 2,
            abn_mode: TradeMode::SellToStation,
            abn_ratio: 2.0,
            abn_radius: None,
            abn_age_h: 72.0,
            abn_carriers: true,
            abn_restricted_carriers: false,
            pins: Vec::new(),
            pins_open: true,
            plan_radius: 100.0,
            plan_cheapest: false,
            plan_hold: true,
            plan_carriers: true,
            plan_restricted_carriers: false,
            tiles: Vec::new(),
            tiles_list: true,
            tiles_unknown: false,
            tiles_show: TileShow::All,
            recent_markets: Vec::new(),
            seen_docked: (0, 0),
            services_carriers: false,
            services_restricted_carriers: false,
            services_planetary: true,
        }
    }
}

impl MarketPrefs {
    /// Values a hand-edited settings file could put out of range, brought back into the controls' ranges.
    fn sanitized(mut self) -> Self {
        let clamp = |v: f64, lo: f64, hi: f64, def: f64| if v.is_finite() { v.clamp(lo, hi) } else { def };
        self.max_dist = clamp(self.max_dist, 1.0, MAX_SEARCH_LY, 100.0);
        self.max_age_h = clamp(self.max_age_h, 1.0, 720.0, 72.0);
        self.min_qty = self.min_qty.clamp(1, 100_000);
        self.radius = clamp(self.radius, 5.0, 1000.0, 40.0);
        self.hop = clamp(self.hop, 1.0, 500.0, 25.0);
        self.route_cargo = self.route_cargo.map(|t| t.clamp(1, MAX_CARGO));
        let mut seen = rustc_hash::FxHashSet::default();
        self.trip.retain(|g| !g.symbol.trim().is_empty() && seen.insert(g.symbol.to_ascii_lowercase()));
        self.trip.truncate(finder::TRIP_GOODS);
        for g in &mut self.trip {
            g.tonnes = g.tonnes.clamp(1, MAX_CARGO);
        }
        self.sell_radius = clamp(self.sell_radius, 5.0, MAX_SEARCH_LY, 60.0);
        self.hotspot_min = self.hotspot_min.clamp(1, 6);
        self.abn_ratio = clamp(self.abn_ratio, 1.5, 10.0, 2.0);
        self.abn_age_h = clamp(self.abn_age_h, 1.0, 720.0, 72.0);
        self.min_pad = self.min_pad.filter(|p| matches!(p, 'S' | 'M' | 'L'));
        self.plan_radius = clamp(self.plan_radius, 5.0, MAX_SEARCH_LY, 100.0);
        self.pins.truncate(MAX_PINS);
        self.recent.truncate(RECENT);
        let mut seen = rustc_hash::FxHashSet::default();
        self.tiles.retain(|t| *t != 0 && seen.insert(*t));
        self.tiles.truncate(MAX_TILES);
        self.recent_markets.truncate(RECENT_MARKETS);
        // One Rare Goods page now, with every rare good.
        if self.rare_goods.is_some() {
            self.rare_goods = Some(String::new());
        }
        // Mining hotspots moved to the Mining page (the app opens it there when it was the tab left open).
        if self.tab == Tab::Hotspots {
            self.tab = Tab::Commodity;
        }
        self
    }

    /// Puts a market at the top of the Station tab's Recent list.
    fn remember_market(&mut self, s: &StationInfo) {
        self.recent_markets.retain(|r| r.market_id != s.market_id);
        self.recent_markets.insert(0, RecentMarket { market_id: s.market_id, name: s.name.clone(), system: s.system.clone(), carrier: s.is_carrier });
        self.recent_markets.truncate(RECENT_MARKETS);
    }

    /// Makes `name` the page shown and the newest of the recent ones.
    fn remember(&mut self, name: &str) {
        self.commodity = name.to_string();
        self.recent.retain(|r| r != name);
        self.recent.insert(0, name.to_string());
        self.recent.truncate(RECENT);
    }
}

/// Recent commodities kept for the search suggestions.
const RECENT: usize = 8;

/// Pins kept at most (the run planner tries every stop order up to eight stations).
pub(crate) const MAX_PINS: usize = 24;

/// Markets open side by side on the Station tab, at most.
const MAX_TILES: usize = 8;
/// Markets the Station tab's Recent list keeps.
const RECENT_MARKETS: usize = 12;

/// Which goods the Station tab's markets list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum TileShow {
    #[default]
    All,
    /// What the station sells: where you buy.
    Sells,
    /// What the station buys: where you sell.
    Buys,
}

/// A market opened lately, for the Station tab's Recent list.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct RecentMarket {
    pub market_id: u64,
    pub name: String,
    pub system: String,
    pub carrier: bool,
}

/// A good on the Shopping trip's list.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TripGood {
    /// The commodity's symbol (`microcontrollers`) and display name (Micro Controllers).
    pub symbol: String,
    pub name: String,
    /// Tonnes needed: the trip stops only where at least this many are in stock, and what's aboard counts towards
    /// it. 1 takes any seller.
    pub tonnes: i64,
}

impl Default for TripGood {
    fn default() -> Self {
        TripGood { symbol: String::new(), name: String::new(), tonnes: 1 }
    }
}

/// A market entry the commander pinned: it stays on top of the Market page, priced from the latest
/// data, and the run planner fills it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pin {
    pub market_id: u64,
    pub station: String,
    pub system: String,
    pub carrier: bool,
    /// The commodity's symbol (`unknownartifact2`) and display name (Thargoid Probe).
    pub symbol: String,
    pub name: String,
    /// true: the station buys it (you sell there); false: the station sells it (you buy there).
    pub sell_here: bool,
    /// Price and quantity when pinned.
    pub price: i64,
    pub qty: i64,
    pub pinned_unix: i64,
    /// Part of the run the planner builds.
    pub in_plan: bool,
}

impl Default for Pin {
    fn default() -> Self {
        Pin {
            market_id: 0,
            station: String::new(),
            system: String::new(),
            carrier: false,
            symbol: String::new(),
            name: String::new(),
            sell_here: true,
            price: 0,
            qty: 0,
            pinned_unix: 0,
            in_plan: true,
        }
    }
}

impl Pin {
    fn same(&self, market_id: u64, symbol: &str, sell_here: bool) -> bool {
        self.market_id == market_id && self.symbol == symbol && self.sell_here == sell_here
    }
}

impl MarketPrefs {
    fn is_pinned(&self, market_id: u64, symbol: &str, sell_here: bool) -> bool {
        self.pins.iter().any(|p| p.same(market_id, symbol, sell_here))
    }

    /// Pins an entry, or unpins it when it already is.
    pub(crate) fn toggle_pin(&mut self, pin: Pin) {
        let before = self.pins.len();
        self.pins.retain(|p| !p.same(pin.market_id, &pin.symbol, pin.sell_here));
        if self.pins.len() == before && self.pins.len() < MAX_PINS {
            self.pins_open = true;
            self.pins.push(Pin { pinned_unix: nexus_journal::Timestamp::now().0, ..pin });
        }
    }

    /// No room for another pin ([`MAX_PINS`]): [`toggle_pin`](Self::toggle_pin) would only unpin.
    fn pins_full(&self) -> bool {
        self.pins.len() >= MAX_PINS
    }

    /// [`toggle_pin`](Self::toggle_pin) would refuse `pin`: it isn't pinned, and there's no room for another.
    pub(crate) fn no_room_for(&self, pin: &Pin) -> bool {
        self.pins_full() && !self.is_pinned(pin.market_id, &pin.symbol, pin.sell_here)
    }
}

/// What a pin that can't be added says, and does nothing.
fn pins_full_tip() -> String {
    format!("No room for another pin: {MAX_PINS} pins at most. Unpin one first.")
}

/// The pin toggle at the start of a row. `full`: no room for another pin ([`MarketPrefs::pins_full`]), so an unpinned
/// one says so and its click does nothing.
fn pin_button(ui: &mut Ui, pinned: bool, full: bool) -> bool {
    let full = full && !pinned;
    let full_tip: String;
    let tip = if pinned {
        "Pinned: click to unpin"
    } else if full {
        full_tip = pins_full_tip();
        full_tip.as_str()
    } else {
        "Pin it: it stays on top of the Market page with its latest price, and the run planner fills it"
    };
    pin_toggle(ui, pinned, tip) && !full
}

/// A pin toggle with a tooltip of its own (`Market.dc.html`'s row pin): a 28-pt ghost button with the pin in `DIM`,
/// filled in the accent once pinned (it's yours). Narrower in a narrower column (a dense market tile's), so its hover
/// fill stays in it.
fn pin_toggle(ui: &mut Ui, pinned: bool, tip: &str) -> bool {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width().clamp(16.0, 28.0), 28.0), egui::Sense::click());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        if resp.hovered() {
            p.rect_filled(rect, corner::CHIP, pal::CARD_HI);
        }
        let (font, ink) = if pinned {
            (crate::theme::icon_fill(role::BODY.size), pal::ACCENT)
        } else {
            (role::BODY.font(), if resp.hovered() { pal::TEXT } else { pal::DIM })
        };
        p.text(rect.center(), egui::Align2::CENTER_CENTER, icon::PUSH_PIN, font, ink);
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tip).clicked()
}

/// A row of the commodity page's lists: its market and its commodity (symbol). Rare goods taken as one
/// can list two rows for one market.
type PickKey = (u64, String);

/// What a click in one of the commodity page's lists asks for.
enum RowAction {
    Select(PickKey),
    Pin(Pin),
    /// A rare goods row's commodity name: its own page.
    Open(String),
    /// A station's name: its whole market.
    Station(u64),
}

type Res<T> = Result<Vec<T>, String>;
/// The database's carriers by callsign (those the game listed here), and every station and carrier it places in this
/// system.
type HereView = (FxHashMap<String, StationInfo>, Vec<StationInfo>);
/// Abnormal-price filters: mode, ratio ×100, radius, age, carriers, restricted carriers, pad; and the system the
/// distances are from, the hold the results are ranked for, and the commander's own carriers.
type AbnKey = (TradeMode, u64, Option<u64>, u64, bool, bool, Option<char>, u64, i64, [Option<u64>; 2]);
/// Services query cache key: service, system, pad, carriers, restricted carriers, planetary, limit, own carriers.
type ServicesKey = (usize, u64, Option<char>, bool, bool, bool, usize, [Option<u64>; 2]);
/// Sell my cargo cache key: cargo time, tonnes, system, radius, max age, carriers, restricted carriers, own carriers.
type SellKey = (i64, i64, u64, u64, u64, bool, bool, [Option<u64>; 2]);

/// What an abnormal-prices scan depends on ([`AbnKey`]).
fn abn_key(p: &MarketPrefs, system: u64, cargo: i64, own_carriers: [Option<u64>; 2]) -> AbnKey {
    (
        p.abn_mode,
        (p.abn_ratio * 100.0) as u64,
        p.abn_radius.map(|r| r as u64),
        p.abn_age_h as u64,
        p.abn_carriers,
        p.abn_restricted_carriers,
        p.min_pad,
        system,
        cargo,
        own_carriers,
    )
}

/// Everything on a commodity's page.
pub struct CommodityPage {
    summary: CommoditySummary,
    buy: Vec<CommodityHit>,
    sell: Vec<CommodityHit>,
    latest: Vec<CommodityQuote>,
    /// When a list came back empty: the nearest market that trades it if the distance, quantity,
    /// pad and station-type filters are ignored (the age limit still applies).
    buy_hint: Option<CommodityHit>,
    sell_hint: Option<CommodityHit>,
    /// How many markets each list was asked for: a list this long may have more behind it.
    limit: usize,
}

/// A market picked in a commodity page's list: everything it trades, this commodity's price history there, and how
/// long its prices have stood.
pub struct PickDetail {
    market: Option<StationMarket>,
    history: Vec<PricePoint>,
    since: Option<PriceSince>,
}

/// Somewhere a click on a commodity or station name leads.
enum Nav {
    Commodity { name: String, side: Option<Side> },
    Station(u64),
}

pub struct MarketUi {
    pub tab: Tab,
    pub prefs: MarketPrefs,
    /// Find commodity: what's typed in the search field.
    input: String,
    /// The list the page shows; starts at the saved one and may move to a list that has results.
    side: Side,
    /// Every known commodity, for the suggestions (loaded on first use).
    commodities: Vec<CommodityInfo>,
    page: Slot<Result<Option<CommodityPage>, String>>,
    /// Whether the shown page is the Rare Goods page, and the query it was loaded with: any change (filters,
    /// commodity, position) reloads it.
    page_key: Option<(bool, CommodityQuery)>,
    /// How many markets each of Find commodity's lists asks for (Show more adds [`PAGE_LIMIT`]; a new commodity starts
    /// again at it).
    page_limit: usize,
    /// A new commodity is loading: once it arrives, an empty list may give way to one with results.
    fresh: bool,
    /// Text that matched no commodity.
    not_found: Option<String>,
    pick: Option<PickKey>,
    /// The Rare Goods page's Every rare good: each at its home market, and when it was read (read again after
    /// [`HOMES_EVERY`], or when the page is opened again).
    homes: Slot<Result<Vec<nexus_galaxy::RareHome>, String>>,
    homes_at: Option<std::time::Instant>,
    detail: Slot<Result<PickDetail, String>>,
    detail_key: Option<(u64, String)>,
    /// Station tab: the open markets as the database has them, by market id; reloaded when the tiles change, a little
    /// after the game writes a market, and every few seconds while the tab shows.
    tiles_live: Slot<Result<FxHashMap<u64, Option<StationMarket>>, String>>,
    tiles_key: Option<Vec<u64>>,
    tiles_at: Option<std::time::Instant>,
    /// When to read the tiles again after the game wrote a market: the database stores it a moment later.
    tiles_again: Option<std::time::Instant>,
    /// A market just opened, or asked for again while open: its tile lights up for a moment.
    tile_flash: Option<(u64, std::time::Instant)>,
    /// Markets opened this run whose names the Recent list doesn't have yet.
    tiles_fresh: Vec<u64>,
    /// Station tab: the goods filter above the tiles.
    tile_filter: String,
    /// Station tab: the best prices, what the goods tables' columns need and each tile's goods in order, worked out once
    /// each time the markets are read again or the filters, the sort or the markets change (not every frame).
    tile_cache: Option<TileCache>,
    /// Station tab: a station or carrier being looked for, and what the database found.
    station_find: String,
    station_found: Slot<Res<StationInfo>>,
    station_found_for: String,
    /// The market of the station you're docked at (the Station tab keeps its tile when eight are open).
    docked_market: Option<u64>,
    routes: Slot<Res<TradeRoute>>,
    /// The station the shown routes start at (`None`: routes around you).
    routes_from: Option<String>,
    /// What the shown routes are, for the line under Trade routes' filters: written when they're searched, so it stays
    /// true while the filters change.
    routes_what: String,
    /// Mining hotspots: what the shown rings and buyers are (as `routes_what`), and the commodity they're for.
    hotspots_what: String,
    hotspots_for: String,
    /// Shopping trip: what's typed in its field, text that matched no commodity, the trip, what the plan asked for
    /// last (any change plans it again: the goods, what's aboard, the filters, where you are; `None`: plan again), and
    /// what the trip shown was planned for.
    trip_input: String,
    trip_unknown: Option<String>,
    /// Goods typed (a pasted list) that found the list full: kept in the field, and said.
    trip_full: Option<String>,
    trip: Slot<Result<finder::Trip, String>>,
    trip_key: Option<String>,
    trip_for: Option<String>,
    /// Search on the next frame: Trade routes (screenshot runs: `--tab routes`), or the Station tab's markets.
    pub autorun: bool,
    /// Mining hotspots, on the Mining page, searches on the next frame (opened from a "where to get it" panel;
    /// screenshot runs: `--tab hotspots`).
    pub hotspots_autorun: bool,
    /// Find commodity: the search field's whole list opens on the next frame (screenshot runs: `--tab browse`).
    pub browse: bool,
    /// Find commodity: the first row is picked once the page has loaded (screenshot runs: `--tab pick`).
    pub pick_first: bool,
    /// How many markets a screenshot run of the Station tab opens ([`MarketUi::shot_station`]).
    shot_markets: usize,
    service: usize,
    stations: Slot<Res<StationHit>>,
    /// What the Services list was searched for. It searches again when that changes.
    services_key: Option<ServicesKey>,
    /// How many of the nearest stations Services lists (Show more adds [`SERVICES_STEP`]).
    services_limit: usize,
    hotspots: Slot<Res<HotspotHit>>,
    hotspot_prices: Slot<Res<CommodityHit>>,
    /// Path typed into "import a downloaded dump".
    import_path: String,
    sell: Slot<Result<SellPlan, String>>,
    /// Re-plan Sell my cargo when the hold, position, filters or own carriers change.
    sell_key: SellKey,
    /// The rule being composed in "Price alerts", and the prices it's measured against (with what they were found for).
    new_watch: PriceWatch,
    /// The answer with the key it was asked for ([`alert_ref_key`]): shown only while that is still the rule's key.
    alert_ref: Slot<(String, Result<AlertRef, String>)>,
    alert_ref_key: Option<String>,
    abn: Slot<Res<Deal>>,
    /// The pins' markets as the database has them now, refreshed every half minute and on arrival.
    pins_live: Slot<Result<FxHashMap<u64, Option<StationMarket>>, String>>,
    pins_key: Option<(Vec<u64>, i64)>,
    pins_at: Option<std::time::Instant>,
    plan: Slot<Result<RunPlan, String>>,
    /// Station tab: the database's view of the carriers listed here (by callsign), and every station it places here.
    here: Slot<Result<HereView, String>>,
    here_key: Option<(u64, Vec<String>)>,
    /// What the shown answer was asked for, and when: it's asked again every minute (the import or the live feed may
    /// have added stations).
    here_for: Option<(u64, Vec<String>)>,
    here_at: Option<std::time::Instant>,
    plan_key: Option<String>,
    /// A run the commander chose to follow: the app moves it to the Navigation page.
    pub follow: Option<crate::pages::navigation::PlannedRoute>,
    /// The filters the shown results were found with (a change re-runs the scan).
    abn_key: Option<AbnKey>,
}

impl Default for MarketUi {
    fn default() -> Self {
        MarketUi::new(MarketPrefs::default())
    }
}

impl MarketUi {
    /// A screenshot run's Station tab as the forum report had it: `station-5` opens the five nearest orbital stations'
    /// markets with the list of markets hidden (three tiles across at 1920 with the one you're docked at),
    /// `station-sell` shows Sell here (only what each market buys); `rares` opens Find commodity's Rare Goods page on
    /// Every rare good.
    pub fn shot_station(&mut self, tab: &str) {
        match tab {
            "station-5" => self.shot_markets = 5,
            "station-sell" => self.prefs.tiles_show = TileShow::Buys,
            "rares" => {
                self.open_rare_goods();
                self.prefs.rare_homes = true;
            }
            _ => {}
        }
    }

    pub fn new(prefs: MarketPrefs) -> Self {
        let prefs = prefs.sanitized();
        MarketUi {
            tab: prefs.tab,
            input: if prefs.rare_goods.is_some() { RARE_GOODS.to_string() } else { prefs.commodity.clone() },
            side: prefs.side,
            prefs,
            commodities: Vec::new(),
            page: Slot::default(),
            page_key: None,
            page_limit: PAGE_LIMIT,
            fresh: true,
            not_found: None,
            pick: None,
            homes: Slot::default(),
            homes_at: None,
            detail: Slot::default(),
            detail_key: None,
            tiles_live: Slot::default(),
            tiles_key: None,
            tiles_at: None,
            tiles_again: None,
            tile_flash: None,
            tiles_fresh: Vec::new(),
            tile_filter: String::new(),
            tile_cache: None,
            station_find: String::new(),
            station_found: Slot::default(),
            station_found_for: String::new(),
            docked_market: None,
            routes: Slot::default(),
            routes_from: None,
            routes_what: String::new(),
            hotspots_what: String::new(),
            hotspots_for: String::new(),
            trip_input: String::new(),
            trip_unknown: None,
            trip_full: None,
            trip: Slot::default(),
            trip_key: None,
            trip_for: None,
            autorun: false,
            hotspots_autorun: false,
            browse: false,
            pick_first: false,
            shot_markets: 4,
            service: 0,
            stations: Slot::default(),
            services_key: None,
            services_limit: SERVICES_STEP,
            hotspots: Slot::default(),
            hotspot_prices: Slot::default(),
            import_path: String::new(),
            sell: Slot::default(),
            sell_key: (0, 0, 0, 0, 0, false, false, [None; 2]),
            new_watch: PriceWatch::default(),
            alert_ref: Slot::default(),
            alert_ref_key: None,
            abn: Slot::default(),
            abn_key: None,
            pins_live: Slot::default(),
            pins_key: None,
            pins_at: None,
            plan: Slot::default(),
            here: Slot::default(),
            here_key: None,
            here_for: None,
            here_at: None,
            plan_key: None,
            follow: None,
        }
    }

    /// Opens a commodity's page (any spelling: display name, symbol, journal name, or a partial
    /// name the suggestions understand). Returns false when nothing matches.
    fn open_commodity(&mut self, db: &GalaxyDb, text: &str) -> bool {
        if self.commodities.is_empty() {
            self.commodities = db.commodities();
        }
        let mut name = resolve_commodity(db, &self.commodities, text);
        if name.is_none() && db.commodity_symbol(text).is_some() {
            // Known to the database but newer than our list (first seen on the live feed).
            self.commodities = db.commodities();
            name = resolve_commodity(db, &self.commodities, text);
        }
        let Some(name) = name else {
            self.not_found = Some(text.trim().to_string());
            return false;
        };
        if name != self.prefs.commodity || self.prefs.rare_goods.is_some() {
            self.pick = None;
            self.fresh = true;
            self.page_limit = PAGE_LIMIT;
        }
        self.prefs.rare_goods = None;
        self.prefs.remember(&name);
        self.input = name;
        self.not_found = None;
        // Searching again reloads even when nothing changed (fresh prices from the feed).
        self.page_key = None;
        true
    }

    /// Opens the Rare Goods page: every rare good taken as one.
    fn open_rare_goods(&mut self) {
        if self.prefs.rare_goods.is_none() {
            self.pick = None;
            self.fresh = true;
            self.page_limit = PAGE_LIMIT;
        }
        self.prefs.rare_goods = Some(String::new());
        self.input = RARE_GOODS.to_string();
        self.not_found = None;
        self.page_key = None;
        // Every rare good is read again too.
        self.homes_at = None;
    }

    /// Opens what the search field holds: the Rare Goods page, or a commodity.
    fn open_item(&mut self, db: &GalaxyDb, text: &str) {
        if text.trim().eq_ignore_ascii_case(RARE_GOODS) {
            self.open_rare_goods();
        } else {
            self.open_commodity(db, text);
        }
    }

    fn go(&mut self, db: &GalaxyDb, nav: Nav) {
        match nav {
            Nav::Commodity { name, side } => {
                if self.open_commodity(db, &name) {
                    if let Some(s) = side {
                        self.side = s;
                        self.fresh = false;
                    }
                    self.set_tab(Tab::Commodity);
                }
            }
            Nav::Station(id) => {
                self.open_tile(id, false);
                self.set_tab(Tab::Docked);
            }
        }
    }

    /// Opens a market on the Station tab beside the ones open, last (`front`: first, for the market you dock at). One
    /// already open keeps its place and lights up. With eight open the oldest closes, never the one you're docked at.
    fn open_tile(&mut self, id: u64, front: bool) {
        if id == 0 {
            return;
        }
        let keep = self.docked_market;
        let tiles = &mut self.prefs.tiles;
        match tiles.iter().position(|t| *t == id) {
            Some(i) if front && i != 0 => {
                tiles.remove(i);
                tiles.insert(0, id);
            }
            Some(_) => {}
            None => {
                if tiles.len() >= MAX_TILES {
                    // The previous docked market leaves first when a new one comes in front.
                    let gone = if front { Some(0) } else { tiles.iter().position(|t| Some(*t) != keep) };
                    tiles.remove(gone.unwrap_or(0));
                }
                if front {
                    tiles.insert(0, id);
                } else {
                    tiles.push(id);
                }
                self.tiles_fresh.push(id);
            }
        }
        self.tile_flash = Some((id, std::time::Instant::now()));
    }

    fn set_tab(&mut self, t: Tab) {
        self.tab = t;
        self.prefs.tab = t;
    }

    /// Puts a good on the Shopping trip's list (any spelling the suggestions understand); one on it already stays
    /// once. Text that matches no commodity is kept to say so. False when there's no room for it (the list holds
    /// [`finder::TRIP_GOODS`] goods).
    fn add_trip_good(&mut self, db: &GalaxyDb, text: &str) -> bool {
        if self.commodities.is_empty() {
            self.commodities = db.commodities();
        }
        let name = resolve_commodity(db, &self.commodities, text);
        let Some(c) = name.and_then(|n| self.commodities.iter().find(|c| c.name == n)).filter(|c| listed(c)) else {
            self.trip_unknown = Some(text.trim().to_string());
            return true;
        };
        let (symbol, name) = (c.symbol.clone(), c.name.clone());
        let room = trip_push(&mut self.prefs.trip, symbol, name);
        self.trip_input.clear();
        self.trip_unknown = None;
        room
    }

    /// Opens what a "where to get it" panel (Engineering, Missions) asked for: the material traders of a kind, where
    /// to buy a commodity, or rings with hotspots for it (searched at once).
    pub fn open_source(&mut self, db: Option<&GalaxyDb>, to: crate::pages::where_to_get::Goto) {
        use crate::pages::where_to_get::Goto;
        match to {
            Goto::Trader(kind) => {
                let name = match kind {
                    nexus_data::materials::MaterialKind::Raw => "raw",
                    nexus_data::materials::MaterialKind::Manufactured => "manufactured",
                    nexus_data::materials::MaterialKind::Encoded => "encoded",
                };
                self.service = SERVICES.iter().position(|(_, k)| *k == name).unwrap_or(0);
                self.services_key = None;
                self.services_limit = SERVICES_STEP;
                self.set_tab(Tab::Services);
            }
            Goto::Commodity(name) => match db {
                Some(db) => self.go(db, Nav::Commodity { name, side: Some(Side::Buy) }),
                None => self.set_tab(Tab::Commodity),
            },
            // The app opens the Mining page on it.
            Goto::Hotspots(signal) => self.open_hotspots(&signal),
        }
    }

    /// Mining hotspots (on the Mining page) for this signal, searched at once.
    pub fn open_hotspots(&mut self, signal: &str) {
        self.prefs.hotspot_signal = signal.to_string();
        self.hotspots_autorun = true;
    }
}

/// Farthest a local-database search can reach, ly: the whole galaxy (it's about 100,000 ly
/// across, and the database itself has no limit).
const MAX_SEARCH_LY: f64 = 100_000.0;

/// How many markets each of a commodity page's lists holds at first, in its order, and how many Show more adds: a cap
/// that keeps the page quick to search and draw, never one on what can be listed.
const PAGE_LIMIT: usize = 100;

/// The count beside a list's name under Show: "100+" when the list reached `limit` (there may be more).
fn list_count(n: usize, limit: usize) -> String {
    if n >= limit { format!("{limit}+") } else { n.to_string() }
}

/// The Show choice's tooltip: what the counts are and what "+" means.
fn show_tip(limit: usize) -> String {
    format!(
        "How many markets each list found. A list holds the first {limit} in its order (the one Sort by sets; Latest prices: newest first), \
         a cap that keeps the page quick; \"{limit}+\" means there are more, and Show {PAGE_LIMIT} more under the list goes further."
    )
}

/// The fact under the filters when a list reached `limit`: which of them are listed.
fn cap_fact(n: usize, limit: usize, order: &str, sorted: bool) -> String {
    match (n >= limit, sorted) {
        (false, _) => String::new(),
        (true, true) => format!("The first {limit}, {order}, are listed."),
        (true, false) => format!("The first {limit} are listed."),
    }
}

const SERVICES: &[(&str, &str)] = &[
    ("Raw material trader", "raw"),
    ("Manufactured material trader", "manufactured"),
    ("Encoded material trader", "encoded"),
    ("Human technology broker", "human"),
    ("Guardian technology broker", "guardian"),
    ("Universal Cartographics", "cartographics"),
    ("Vista Genomics", "vista"),
    ("Shipyard", "shipyard"),
    ("Outfitting", "outfitting"),
    ("Black market", "blackmarket"),
];

const HOTSPOT_SIGNALS: &[&str] = &[
    "Low Temperature Diamonds",
    "Painite",
    "Void Opal",
    "Platinum",
    "Alexandrite",
    "Benitoite",
    "Grandidierite",
    "Monazite",
    "Musgravite",
    "Rhodplumsite",
    "Serendibite",
    "Tritium",
    "Bromellite",
];

/// The Mining hotspots tab's name for a commodity, when it has hotspots there.
pub(crate) fn hotspot_signal(name: &str) -> Option<&'static str> {
    HOTSPOT_SIGNALS.iter().copied().find(|s| s.eq_ignore_ascii_case(name.trim()))
}

/// Commodities matching what was typed, best first: the whole name, the start of the name, the
/// initials ("ltd" is Low Temperature Diamonds), the start of every typed word ("thar pro"), anywhere
/// in the name, the game's internal name (Thargoid Probe is `UnknownArtifact2`), then the category
/// ("salvage" lists all salvage).
pub fn rank_commodities<'a>(all: impl IntoIterator<Item = &'a CommodityInfo>, typed: &str, limit: usize) -> Vec<&'a CommodityInfo> {
    let q = typed.trim().to_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    let words_of = |s: &str| s.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_string).collect::<Vec<_>>();
    let q_words = words_of(&q);
    let q_key: String = q.chars().filter(|c| c.is_alphanumeric()).collect();
    let mut scored: Vec<(u8, &CommodityInfo)> = all
        .into_iter()
        .filter_map(|c| {
            let name = c.name.to_lowercase();
            let words = words_of(&name);
            let initials: String = words.iter().filter_map(|w| w.chars().next()).collect();
            let score = if name == q {
                0
            } else if name.starts_with(&q) || (q_key.len() >= 2 && initials == q_key) {
                1
            } else if !q_words.is_empty() && q_words.iter().all(|qw| words.iter().any(|w| w.starts_with(qw.as_str()))) {
                2
            } else if name.contains(&q) {
                3
            } else if q_key.len() >= 3 && c.symbol.contains(&q_key) {
                4
            } else if c.category.to_lowercase().contains(&q) {
                5
            } else {
                return None;
            };
            Some((score, c))
        })
        .collect();
    scored.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.is_rare.cmp(&b.1.is_rare)).then_with(|| a.1.name.cmp(&b.1.name)));
    scored.into_iter().take(limit).map(|(_, c)| c).collect()
}

/// The commodity a text means (its display name): an exact name, any symbol spelling, or the best suggestion.
fn resolve_commodity(db: &GalaxyDb, all: &[CommodityInfo], text: &str) -> Option<String> {
    let t = text.trim();
    if t.is_empty() {
        return None;
    }
    if let Some(c) = all.iter().find(|c| c.name.eq_ignore_ascii_case(t)) {
        return Some(c.name.clone());
    }
    if let Some(sym) = db.commodity_symbol(t) {
        return all.iter().find(|c| c.symbol == sym).map(|c| c.name.clone());
    }
    rank_commodities(all, t, 1).first().map(|c| c.name.clone())
}

/// A commodity as a suggestion: its category on the right, rare goods starred.
fn commodity_suggestion(c: &CommodityInfo) -> Suggestion {
    Suggestion { text: c.name.clone(), detail: if c.is_rare { format!("{} · rare", c.category) } else { c.category.clone() }, starred: c.is_rare }
}

/// The Rare Goods page's name: every rare good taken as one commodity.
const RARE_GOODS: &str = "Rare Goods";
/// Rare goods sold only during past events, which can't be bought any more: left out of the lists.
const RETIRED_RARES: [&str; 2] = ["classifiedexperimentalequipment", "galactictravelguide"];

/// A commodity Find commodity lists: traded on markets ("NonMarketable" isn't), and still sold.
fn listed(c: &CommodityInfo) -> bool {
    c.category != "NonMarketable" && !RETIRED_RARES.iter().any(|r| c.symbol.eq_ignore_ascii_case(r))
}

/// The list's entry for the Rare Goods page: every rare good as one.
fn rare_goods_item(count: usize) -> Suggestion {
    let goods = if count == 1 { "rare good" } else { "rare goods" };
    Suggestion { text: RARE_GOODS.into(), detail: format!("all {count} {goods}"), starred: true }
}

/// The search field's list. Typed: the Rare Goods page first when the words fit, then the best matches among every
/// commodity (a rare good among them behind its ★). Nothing typed, or the ▾: the Rare Goods page as one entry at the
/// top (rare goods aren't listed one by one there: typing finds them), the commodities opened lately, then every
/// commodity under its category's heading. Headings can't be picked.
fn commodity_rows(all: &[CommodityInfo], recent: &[String], typed: &str) -> Vec<ListRow> {
    let rares = all.iter().filter(|c| listed(c) && c.is_rare).count();
    let q = typed.trim().to_lowercase();
    if !q.is_empty() {
        let mut out: Vec<ListRow> = Vec::new();
        if rares > 0 && RARE_GOODS.to_lowercase().contains(&q) {
            out.push(ListRow::Item(rare_goods_item(rares)));
        }
        out.extend(rank_commodities(all.iter().filter(|c| listed(c)), typed, 40).into_iter().map(|c| ListRow::Item(commodity_suggestion(c))));
        return out;
    }
    let mut out = Vec::new();
    if rares > 0 {
        out.push(ListRow::Heading("Rare goods".into()));
        out.push(ListRow::Item(rare_goods_item(rares)));
    }
    // The ones opened lately, each with its category on the right.
    if !recent.is_empty() {
        out.push(ListRow::Heading("Recent".into()));
        for r in recent {
            out.push(ListRow::Item(match all.iter().find(|c| &c.name == r) {
                Some(c) => commodity_suggestion(c),
                None => Suggestion { text: r.clone(), detail: String::new(), starred: false },
            }));
        }
    }
    let mut goods: Vec<&CommodityInfo> = all.iter().filter(|c| listed(c) && !c.is_rare).collect();
    goods.sort_by(|a, b| a.category.cmp(&b.category).then_with(|| a.name.cmp(&b.name)));
    let mut heading = None;
    for c in goods {
        if heading != Some(c.category.as_str()) {
            heading = Some(c.category.as_str());
            out.push(ListRow::Heading(c.category.clone()));
        }
        // The heading says the category.
        out.push(ListRow::Item(Suggestion { text: c.name.clone(), detail: String::new(), starred: false }));
    }
    out
}

/// The Shopping trip's field: Find commodity's list without the Rare Goods page (a trip buys goods one by one; typing
/// finds a rare good by name) and without the goods on the list already (`have`, by name). A heading left with nothing
/// under it goes too.
fn trip_rows(all: &[CommodityInfo], recent: &[String], have: &[String], typed: &str) -> Vec<ListRow> {
    let mut out: Vec<ListRow> = Vec::new();
    for r in commodity_rows(all, recent, typed) {
        match &r {
            ListRow::Item(s) if s.text == RARE_GOODS || have.contains(&s.text) => continue,
            ListRow::Heading(_) if matches!(out.last(), Some(ListRow::Heading(_))) => {
                out.pop();
            }
            _ => {}
        }
        out.push(r);
    }
    if matches!(out.last(), Some(ListRow::Heading(_))) {
        out.pop();
    }
    out
}

/// Distances the − and + of a distance step through, ly.
const LY: &[f64] = &[
    5.0, 10.0, 15.0, 20.0, 25.0, 30.0, 40.0, 50.0, 75.0, 100.0, 150.0, 200.0, 250.0, 300.0, 400.0, 500.0, 750.0, 1_000.0, 1_500.0, 2_000.0, 2_500.0, 5_000.0, 10_000.0, 25_000.0,
    50_000.0, 100_000.0,
];
/// How old a price may be, hours.
const HOURS: &[f64] = &[1.0, 2.0, 3.0, 6.0, 12.0, 24.0, 48.0, 72.0, 96.0, 120.0, 168.0, 240.0, 336.0, 504.0, 720.0];
/// Least stock or demand, tonnes.
const TONNES: &[f64] = &[1.0, 10.0, 25.0, 50.0, 100.0, 250.0, 500.0, 1_000.0, 2_500.0, 5_000.0, 10_000.0, 25_000.0, 50_000.0, 100_000.0];
/// Cargo space Trade routes fills, at most, tonnes: more than any ship holds.
const MAX_CARGO: i64 = 5_000;
/// Holds the − and + of the cargo space step through, tonnes.
const HOLDS: &[f64] = &[8.0, 16.0, 32.0, 64.0, 100.0, 128.0, 192.0, 256.0, 320.0, 400.0, 500.0, 600.0, 700.0, 800.0, 1_000.0, 1_500.0, 2_000.0, 5_000.0];

/// What the landing-pad choice means, for its tooltip.
const PAD_TIP: &str = "The landing pad your ship needs. S fits every station, as Any does; M lists stations with medium or large pads, \
                       L only those with large ones. M and L leave out stations whose pads were never reported.";

/// The landing pad a search needs: Any, S, M or L. Returns true when changed.
fn pad_picker(ui: &mut Ui, pad: &mut Option<char>) -> bool {
    crate::widgets::segmented(ui, pad, &[(None, "Any"), (Some('S'), "S"), (Some('M'), "M"), (Some('L'), "L")])
}

/// The landing-pad filter of a search that follows the ship you fly until you pick a pad (Find commodity, Shopping
/// trip), in a [`widgets::filter_card`].
fn pad_filter(f: &mut widgets::Filters<'_>, p: &mut MarketPrefs) {
    pad_filter_unless(f, p, None);
}

/// [`pad_filter`], greyed out with `off` (why it doesn't apply) added to its tooltip when given.
fn pad_filter_unless(f: &mut widgets::Filters<'_>, p: &mut MarketPrefs, off: Option<&str>) {
    let (label, tip) = if p.pad_auto { ("Landing pad · your ship's", format!("{PAD_TIP}\n\nIt follows the ship you fly until you pick one. A ship newer than this version of Elite Nexus counts as needing a large pad, so no station listed is too small for it; pick its pad here if you know it.")) } else { ("Landing pad", PAD_TIP.to_string()) };
    f.field(label, &with_off(&tip, off), |ui| {
        ui.add_enabled_ui(off.is_none(), |ui| {
            if pad_picker(ui, &mut p.min_pad) {
                // Picked by hand: it no longer follows the ship.
                p.pad_auto = false;
            }
        });
    });
}

/// A filter's tooltip, with why it doesn't apply to what's shown after it.
fn with_off(tip: &str, off: Option<&str>) -> String {
    match off {
        Some(why) if tip.is_empty() => why.to_string(),
        Some(why) => format!("{tip}\n\n{why}"),
        None => tip.to_string(),
    }
}

/// Why Find commodity's filters are greyed out on the Rare Goods page's Every rare good.
const RARE_HOMES_OFF: &str = "Not for Every rare good: it lists each rare good at its home station, nearest first, whatever the filters say. They apply to the other three views.";

const RESTRICTED_TIP: &str = "Also include fleet carriers restricted to their owner, friends or squadron. Off: only open carriers (and your own, or carriers whose docking access was never reported).";

/// Fleet carriers chip, plus the optional Restricted chip beside it while Fleet carriers is on.
fn carrier_chips(ui: &mut Ui, carriers: &mut bool, restricted: &mut bool) {
    widgets::chip_toggle(ui, carriers, "Fleet carriers");
    if *carriers {
        widgets::chip_toggle(ui, restricted, "Restricted").on_hover_text(RESTRICTED_TIP);
    }
}

/// Find commodity's filters, all in view in its filter card: how far, which pad, how old a price may be, how much stock
/// or demand, which kinds of market, and the order. `off`: why none of them applies to what's shown (Every rare good):
/// they're greyed out, and their tooltips say so.
fn commodity_filters(f: &mut widgets::Filters<'_>, p: &mut MarketPrefs, off: Option<&str>) {
    let on = off.is_none();
    f.field("Within", &with_off("How far from you to look. The local database has no limit of its own: up to the whole galaxy, 100,000 ly.", off), |ui| {
        ui.add_enabled_ui(on, |ui| widgets::number_field(ui, &mut p.max_dist, 1.0..=MAX_SEARCH_LY, Steps::Through(LY), 0, " ly"));
    });
    pad_filter_unless(f, p, off);
    f.field("Prices no older than", &with_off("Leaves out prices reported longer ago than this, up to 30 days.", off), |ui| {
        ui.add_enabled_ui(on, |ui| widgets::number_field(ui, &mut p.max_age_h, 1.0..=720.0, Steps::Through(HOURS), 0, " h"));
    });
    f.field("Stock or demand at least", &with_off("Least stock where you buy, least demand where you sell. 1 lists every market.", off), |ui| {
        ui.add_enabled_ui(on, |ui| {
            let mut q = p.min_qty.clamp(1, 100_000) as u32;
            if widgets::whole_field(ui, &mut q, 1..=100_000, Steps::Through(TONNES), " t").changed() {
                p.min_qty = i64::from(q);
            }
        });
    });
    f.field("Include", &with_off("Fleet carriers' markets (their owners set the prices and who may dock, and they move) and ports on planets' surfaces.", off), |ui| {
        ui.add_enabled_ui(on, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = space::S8;
                carrier_chips(ui, &mut p.carriers, &mut p.restricted_carriers);
                widgets::chip_toggle(ui, &mut p.planetary, "Planetary");
            });
        });
    });
    f.field("Sort by", &with_off("", off), |ui| {
        ui.add_enabled_ui(on, |ui| widgets::segmented(ui, &mut p.sort, &[(Sort::BestPrice, "Best price"), (Sort::Nearest, "Nearest"), (Sort::Freshest, "Newest")]));
    });
}

/// Whether any of Find commodity's filters differs from the defaults: then Back to the default filters shows.
fn filters_changed(p: &MarketPrefs) -> bool {
    let d = MarketPrefs::default();
    p.max_dist != d.max_dist || !p.pad_auto || p.max_age_h != d.max_age_h || p.min_qty != d.min_qty || p.carriers != d.carriers || p.restricted_carriers != d.restricted_carriers || p.planetary != d.planetary || p.sort != d.sort
}

fn pad_rank(p: Option<char>) -> u8 {
    match p {
        Some('L') => 3,
        Some('M') => 2,
        Some('S') => 1,
        _ => 0,
    }
}

/// How old a price is ("5 min", "3 h", "2 d"), and the colour of its freshness dot (`widgets::freshness`: `GOOD` under an
/// hour, `GRAY` up to 12 hours, `WARN` older).
pub(crate) fn age(updated_unix: i64) -> (String, egui::Color32) {
    let s = (nexus_journal::Timestamp::now().0 - updated_unix).max(0);
    let col = if s < 3600 { pal::GOOD } else if s <= 43_200 { pal::GRAY } else { pal::WARN };
    (span(s), col)
}

/// How long ago a unix time was, in seconds (for `widgets::freshness`).
fn age_secs(updated_unix: i64) -> i64 {
    (nexus_journal::Timestamp::now().0 - updated_unix).max(0)
}

/// A stretch of time in its largest whole unit, the unit as the rest of the app writes it ("18 h ago",
/// `widgets::age_text`), a non-breaking space before it: "40 s", "5 min", "3 h", "2 d".
fn span(secs: i64) -> String {
    let s = secs.max(0);
    if s < 60 {
        format!("{s}\u{a0}s")
    } else if s < 3600 {
        format!("{}\u{a0}min", s / 60)
    } else if s < 86_400 {
        format!("{}\u{a0}h", s / 3600)
    } else {
        format!("{}\u{a0}d", s / 86_400)
    }
}

fn cr(v: i64) -> String {
    format!("{} Cr", nexus_data::names::group_digits(v))
}

/// A whole number with its thousands grouped: 19,457,200.
fn group(v: i64) -> String {
    nexus_data::names::group_digits(v)
}

/// Text that leads somewhere when clicked (`Market.dc.html`'s names in a row): a pointing hand and an underline on
/// hover, cut short with "…" when there isn't room.
fn nav_label(ui: &mut Ui, text: impl Into<RichText>, tip: &str) -> bool {
    let text: RichText = text.into();
    let r = ui.add(egui::Label::new(text).truncate().sense(egui::Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tip);
    if r.hovered() {
        let y = r.rect.bottom() - 1.5;
        ui.painter().hline(r.rect.x_range(), y, egui::Stroke::new(1.0, pal::TEXT));
    }
    r.clicked()
}

/// "−12%" against the galactic average, right-aligned: in `GOOD` when it's the good side for the trade (cheaper where
/// you buy, dearer where you sell), else in `DIM`. The average is in its tooltip.
fn vs_average(ui: &mut Ui, price: i64, average: Option<i64>, buying: bool) {
    let Some(avg) = average.filter(|a| *a > 0) else { return };
    let pct = (price - avg) as f64 * 100.0 / avg as f64;
    let good = if buying { pct <= -0.5 } else { pct >= 0.5 };
    let txt = if pct.abs() >= 1000.0 {
        format!("{:.0}×", price as f64 / avg as f64)
    } else {
        match pct.round() as i64 {
            n if n > 0 => format!("+{n}%"),
            n if n < 0 => format!("−{}%", -n),
            _ => "0%".to_string(),
        }
    };
    let look = NUM.with_color(if good { pal::GOOD } else if pct.abs() >= 15.0 { pal::WARN } else { pal::DIM });
    widgets::right(ui, |ui| ui.label(look.text(txt))).on_hover_text(format!("Galactic average {}", cr(avg)));
}

// ---------------------------------------------------------------------------------------------
// The page's anatomy (docs/DESIGN.md › Page anatomy and Table; Market.dc.html): the filters in a card, what the view
// shows under it, the results in a table card that ends with the live feed's line, and the notes last. A tab's body
// scrolls as a whole when the window is too short for it, so its table keeps room for a few rows.
// ---------------------------------------------------------------------------------------------

/// A table's heading row.
const HEAD_H: f32 = 30.0;
/// A table's row: room for a name over its system.
const ROW_H: f32 = 44.0;
/// Between a table's columns.
const COL_GAP: f32 = space::S12;
/// Rows a table keeps room for however short the window: the tab scrolls instead.
const MIN_ROWS: f32 = 4.0;
/// A commodity's name in a table: Medium, as `widgets::NameCell` writes a station's.
const NAME: Role = Role { weight: Weight::Medium, ..role::BODY };
/// The figure a row is about (what a station pays): SemiBold, tabular, in gold.
const FIGURE: Role = role::BODY.semibold().tabular().with_color(pal::GOLD);
/// Other numbers in a row.
const NUM: Role = role::BODY.tabular();
/// Numbers that qualify the row's figure: the galactic average, the demand.
const NUM_DIM: Role = NUM.with_color(pal::DIM);
/// The legend at a table card's foot.
const FOOT: Role = Role { size: 12.0, line: 16.0, ..role::SECONDARY };
/// What the dots of an Updated column mean, as `widgets::freshness` colours them.
const FRESHNESS: [(Color32, &str); 3] = [(pal::GOOD, "Under 1 h"), (pal::GRAY, "1 to 12 h"), (pal::WARN, "Older: check before you fly")];

/// Space above the legend at a table card's foot and below it, and between its lines when it wraps.
const FOOT_TOP: f32 = 12.0;
const FOOT_BOTTOM: f32 = 14.0;
const FOOT_GAP: f32 = 6.0;

/// `text`'s width on one line in `look`.
fn text_width(ui: &Ui, text: &str, look: Role) -> f32 {
    ui.painter().layout_no_wrap(text.to_owned(), look.font(), look.color).size().x
}

/// `text` on one line in `look`, cut short with "…" past `width`.
fn one_line(ui: &Ui, text: &str, look: Role, width: f32) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), look.font(), look.color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width);
    ui.painter().layout_job(job)
}

/// Each of the legend's entries: a dot, 6 before its words.
fn legend_widths(ui: &Ui) -> Vec<f32> {
    FRESHNESS.iter().map(|(_, t)| 7.0 + 6.0 + text_width(ui, t, FOOT)).collect()
}

/// The legend's entries on lines `width` wide, each entry whole, 14 apart.
fn legend_lines(ui: &Ui, width: f32) -> Vec<Vec<usize>> {
    let widths = legend_widths(ui);
    let mut lines: Vec<Vec<usize>> = Vec::new();
    let mut x = 0.0;
    for (i, w) in widths.iter().enumerate() {
        match lines.last_mut() {
            Some(line) if x + 14.0 + w <= width => {
                line.push(i);
                x += 14.0 + w;
            }
            _ => {
                lines.push(vec![i]);
                x = *w;
            }
        }
    }
    lines
}

/// The freshness legend's close state, one for every Market table and the Station tab (an explanation: Hide explanations
/// closes it, Show closed texts again brings it back). Every dot's tooltip says what its colour means, so nothing is
/// left in its place.
const FRESHNESS_KEY: &str = "market.freshness";
/// Room at the legend's right end for its close mark.
const FOOT_MARK: f32 = 24.0;

/// The height of a table card's foot `width` wide: the legend's lines, eased down to 0 while it closes and 0 closed.
fn foot_height(ui: &Ui, width: f32) -> f32 {
    (foot_full(ui, width) * crate::widgets::closable(ui, FRESHNESS_KEY)).round()
}

/// The legend's height open.
fn foot_full(ui: &Ui, width: f32) -> f32 {
    let n = legend_lines(ui, width - FOOT_MARK).len().max(1) as f32;
    FOOT_TOP + n * FOOT.line + (n - 1.0) * FOOT_GAP + FOOT_BOTTOM
}

/// Whether `tab` is the Station tab, whose markets fill the window instead of scrolling as a page, and whether its
/// legend bar shows under them (`bar_h` is 0 with the legend closed). Two answers: the tab is laid out as the Station
/// tab with or without its bar.
fn station_layout(tab: Tab, bar_h: f32) -> (bool, bool) {
    let station = tab == Tab::Docked;
    (station, station && bar_h > 0.0)
}

/// A table card's foot, for a table with an Updated column: a hairline, then what its dots mean, small, at the left, and
/// at the right the X that closes it for good. Closed it takes `least` (a table card's bottom padding, 0 for the
/// Station tab's bar) and draws nothing, and the table gets the room. (The live feed's state is the toolbar's and
/// Database & feed's, not every table's.)
fn legend_footer(ui: &mut Ui, least: f32) {
    let width = ui.available_width();
    let t = crate::widgets::closable(ui, FRESHNESS_KEY);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, foot_height(ui, width).max(least)), egui::Sense::hover());
    if t <= 0.0 {
        return;
    }
    let lines = legend_lines(ui, width - FOOT_MARK);
    // As far out as the rows' hairlines, half a column gap past the cells; faded and cut to its height while it goes.
    let mut p = ui.painter().with_clip_rect(rect.expand2(egui::vec2(COL_GAP / 2.0, 0.5)).intersect(ui.clip_rect()));
    p.multiply_opacity(t);
    p.hline(egui::Rangef::new(rect.left() - COL_GAP / 2.0, rect.right() + COL_GAP / 2.0), rect.top(), egui::Stroke::new(1.0, pal::CARD_HI));
    let mut y = rect.top() + FOOT_TOP + FOOT.line / 2.0;
    let first = y;
    for line in lines {
        let mut x = rect.left();
        for i in line {
            let (dot, words) = FRESHNESS[i];
            p.circle_filled(egui::pos2(x + 3.5, y), 3.5, dot);
            x += 7.0 + 6.0;
            let g = one_line(ui, words, FOOT, f32::INFINITY);
            let gw = g.size().x;
            p.galley(egui::pos2(x, y - g.size().y / 2.0), g, pal::DIM);
            x += gw + 14.0;
        }
        y += FOOT.line + FOOT_GAP;
    }
    let mark_w = crate::widgets::close_mark_width(ui);
    let glyph = egui::Rect::from_center_size(egui::pos2(rect.right() - mark_w / 2.0 - 4.0, first), egui::vec2(mark_w, FOOT.line));
    let tip = "Hide what the dots' colours mean, under every Market table. Each dot's tooltip still says it; Settings › Display › Show closed texts again brings this back.";
    if crate::widgets::close_mark(ui, &p, glyph, egui::Id::new("market-freshness-close"), t, "Hide the freshness legend", tip) {
        crate::texts::set_closed(ui.ctx(), FRESHNESS_KEY, true);
    }
}

/// A table card (`Market.dc.html`): the card around what `add` draws, 20 in at the sides and 6 at the top as the
/// canvas's rows sit (a `widgets::table` with its rows [`ROW_H`] apart and no gap between them, or an empty state),
/// ending with what an Updated column's dots mean (`legend`; see [`legend_footer`]) or, without one, 6 below the last
/// row. The card takes `room` at most, and `add` gets the height the table's rows may scroll in; with no `room` (a
/// window too short for a table that scrolls) the table shows all its rows and the page scrolls. Returns what `add`
/// returns.
fn table_card<R>(ui: &mut Ui, room: Option<f32>, legend: bool, add: impl FnOnce(&mut Ui, Option<f32>) -> R) -> R {
    let bottom = if legend { 0 } else { 6 };
    let card_dump = egui::Frame::new()
        .fill(pal::CARD)
        .corner_radius(corner::CARD)
        .inner_margin(egui::Margin { left: space::S20 as i8, right: space::S20 as i8, top: 6, bottom })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing = egui::vec2(COL_GAP, 0.0);
            let notes = ui.data_mut(|d| d.remove_temp::<(String, Vec<String>)>(egui::Id::new(PENDING_NOTES)));
            // The notes' height, as tall as the frame before drew them (open or closed).
            let notes_key = ui.id().with("table-card-notes");
            let notes_h = if notes.is_some() { ui.data(|d| d.get_temp::<f32>(notes_key)).unwrap_or(40.0) } else { 0.0 };
            // A closed legend leaves the card's usual 6 under the rows.
            let foot_h = if legend { foot_height(ui, ui.available_width()).max(6.0) } else { f32::from(bottom) } + notes_h;
            let rows = room.map(|room| (room - 6.0 - HEAD_H - foot_h).max(ROW_H));
            let r = add(ui, rows);
            if let Some((id, notes)) = notes {
                let top = ui.cursor().top();
                // Under the rows, set off by a hairline as the rows are, before the legend.
                ui.add_space(space::S12);
                notes_explain(ui, &id, &notes);
                ui.add_space(space::S12);
                let h = ui.cursor().top() - top;
                if ui.data(|d| d.get_temp::<f32>(notes_key)).is_none_or(|old| (old - h).abs() > 0.5) {
                    ui.data_mut(|d| d.insert_temp(notes_key, h));
                    ui.ctx().request_repaint();
                }
            }
            if legend {
                legend_footer(ui, 6.0);
            }
            r
        });
    crate::layout_dump::mark(ui, "card_raw", card_dump.response.rect);
    card_dump.inner
}
/// The width a [`rows_scroll`] table's columns share: a table that scrolls keeps the scroll bar's room beside them
/// (egui_extras adds it), so columns as wide as the card would push the card out past the cards above it.
fn columns_width(ui: &Ui, rows: Option<f32>) -> f32 {
    ui.available_width() - if rows.is_some() { ui.spacing().scroll.allocated_width() } else { 0.0 }
}

/// A table that scrolls its rows in `rows` (see [`table_card`]), or shows them all when that's `None`.
fn rows_scroll(t: crate::widgets::Table<'_>, rows: Option<f32>) -> crate::widgets::Table<'_> {
    t.vscroll(rows.is_some()).max_scroll_height(rows.unwrap_or(f32::INFINITY)).auto_shrink([false, true])
}

/// A table card's empty state, under the heading row (`Market.dc.html`): what's missing and how to change that.
fn table_empty(ui: &mut Ui, icon: &str, title: &str, hint: &str) {
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(space::S8, space::S8);
        empty(ui, icon, title, hint);
    });
}

/// A table card's title, for a tab with more than one (as `widgets::panel` titles a card): the 15-pt title with a line
/// under it saying what the table shows, as far below the card's top as a panel's.
fn panel_head(ui: &mut Ui, title: &str, line: &str) {
    // The table card's own 6 at the top, then 14: a panel's 20.
    ui.add_space(14.0);
    ui.label(role::PANEL_TITLE.text(title));
    if !line.is_empty() {
        ui.add_space(2.0);
        ui.add(egui::Label::new(role::SECONDARY.text(line)).wrap());
    }
    ui.add_space(space::S4);
}

/// A value where a filter card's control would be (what's in the hold, what the run fits): Body SemiBold, level with
/// the controls beside it.
fn value_label(ui: &mut Ui, text: &str) {
    let look = role::BODY.semibold();
    ui.add_sized(egui::vec2(text_width(ui, text, look) + 1.0, 32.0), egui::Label::new(look.text(text)));
}

/// A tab's cards (`add`) with its notes, which go into the first table card it draws (see [`table_card`]), at its end as
/// an explanation closed by default ([`notes_explain`]); a tab that shows a message instead gets them in a card of their
/// own under it. `add` gets the room left for its last card, down to the window's bottom (`height` from the body's
/// top, `top`); `None` when that's less than a table card with [`MIN_ROWS`] rows, and the page scrolls instead. Call it
/// where that card starts.
fn with_notes<R>(ui: &mut Ui, height: f32, top: f32, id: &str, notes: &[String], add: impl FnOnce(&mut Ui, Option<f32>) -> R) -> R {
    let pending = egui::Id::new(PENDING_NOTES);
    if !notes.is_empty() {
        ui.data_mut(|d| d.insert_temp(pending, (id.to_string(), notes.to_vec())));
    }
    let used = ui.cursor().top() - top;
    let room = height - used;
    let least = 6.0 + HEAD_H + ROW_H * MIN_ROWS + foot_height(ui, ui.available_width());
    let r = add(ui, (room >= least).then_some(room));
    // No table card took them (the tab shows a message): in a card of their own.
    if let Some((id, notes)) = ui.data_mut(|d| d.remove_temp::<(String, Vec<String>)>(pending)) {
        crate::widgets::card(ui, "", |ui| notes_explain(ui, &id, &notes));
    }
    r
}

/// Where [`with_notes`] leaves a tab's notes for its table card.
const PENDING_NOTES: &str = "market-pending-notes";

/// A tab's notes as an explanation, closed until clicked: its title says what they explain.
fn notes_explain(ui: &mut Ui, id: &str, notes: &[String]) {
    let title = match id {
        "commodity" => "Where these prices come from",
        "abnormal" => "How unusual prices are found",
        "plan" => "How the run is planned",
        "trip" => "How the trip is planned",
        "routes" => "How routes are found",
        "services" => "Where these stations come from",
        "hotspots" => "Where these hotspots come from",
        "sell" => "What the pay means",
        "alerts" => "How alerts fire",
        _ => "About these results",
    };
    crate::widgets::explain_with(ui, &format!("market-{id}"), title, |ui| {
        for n in notes {
            ui.add(egui::Label::new(role::SECONDARY.paragraph(n)).wrap());
        }
    });
}

/// Above the searches that need galactic averages (Find commodity's summary, Abnormal prices): while the price index
/// is being prepared, once after an update, why they are slow, for how long, and that they keep working.
fn price_index_banner(ui: &mut Ui, db: &GalaxyDb) {
    match db.price_index() {
        PriceIndex::Ready => {}
        PriceIndex::Preparing { since_unix } => {
            let mins = age_secs(since_unix) / 60;
            let so_far = match mins {
                0 => "started under a minute ago".to_string(),
                1 => "1 minute so far".to_string(),
                m => format!("{m} minutes so far"),
            };
            let detail = format!(
                "Once, after this update, Elite Nexus indexes the galactic averages in its database: a few minutes on a large database ({so_far}). \
                 Until then each average is looked up the slow way, so this search can take a minute or more. Searches keep working meanwhile; \
                 if you close Elite Nexus first, it starts again at the next start."
            );
            // Work in progress: it may be closed to a sign that stays while the index is prepared.
            widgets::progress_banner(ui, "market.price-index", "Preparing the price index.", &detail);
        }
        PriceIndex::Unavailable => widgets::banner(
            ui,
            widgets::Tone::Warn,
            "The price index couldn't be prepared",
            "Galactic averages are looked up the slow way, so this search can take a minute or more. Elite Nexus tries again at the next start; its log says what went wrong.",
        ),
    }
}

/// [`crate::widgets::results_count`] in seconds once a search takes one or more: "200 results in 24.2 s".
fn took_text(n: usize, took: Option<std::time::Duration>) -> String {
    took_words(n, "result", "results", took)
}

/// [`took_text`] counting something else: "1 stop", "3 stops in 412.0 ms".
fn took_words(n: usize, one: &str, many: &str, took: Option<std::time::Duration>) -> String {
    let count = if n == 1 { format!("1 {one}") } else { format!("{} {many}", group(n as i64)) };
    match took {
        Some(t) if t.as_secs_f64() >= 1.0 => format!("{count} in {:.1} s", t.as_secs_f64()),
        Some(t) => format!("{count} in {:.1} ms", t.as_secs_f64() * 1000.0),
        None => count,
    }
}

/// A station as a table's row names it, for its name cell ([`Place::show`]).
#[derive(Clone, Copy, Default)]
struct Place<'a> {
    name: &'a str,
    system: &'a str,
    carrier: bool,
    planetary: bool,
    /// An Odyssey settlement.
    settlement: bool,
    /// A carrier's docking access as last reported.
    access: Option<&'a str>,
    /// How far from you, ly, when no column says it (a trade route's ends).
    away: Option<f64>,
    /// From the system's arrival star, light seconds.
    dist_ls: Option<f64>,
    /// Its largest landing pad, when known and not in a column of its own.
    pad: Option<char>,
}

impl Place<'_> {
    fn icon(&self) -> &'static str {
        if self.carrier {
            icon::ANCHOR
        } else if self.settlement {
            icon::BUILDINGS
        } else if self.planetary {
            icon::PLANET
        } else {
            icon::HEXAGON
        }
    }

    /// What the name's tooltip says before "Click for …": what kind of market it is, who may dock, how far it is from
    /// the star.
    fn about(&self) -> String {
        let mut out = Vec::new();
        if self.carrier {
            out.push(format!("Fleet carrier: its owner sets these prices and who may dock. {}", access_tip(self.access)));
        } else if self.settlement {
            out.push("Settlement on a planet's surface.".to_string());
        } else if self.planetary {
            out.push("Port on a planet's surface.".to_string());
        }
        if let Some(pad) = self.pad {
            out.push(format!("Largest landing pad: {pad}."));
        }
        if let Some(d) = self.away {
            out.push(format!("{} from you.", ly(d)));
        }
        if let Some(ls) = self.dist_ls {
            out.push(format!("{} ls from the arrival star.", nexus_data::names::group_digits(ls.round() as i64)));
        }
        out.join("\n\n")
    }

    /// Its name cell (`widgets::NameCell`): the kind's icon, the name (a carrier's callsign in mono, with who may dock
    /// as its tag), and the system under it with a copy button. True when the name is clicked: its whole market.
    fn show(&self, ui: &mut Ui) -> bool {
        let mut cell = crate::widgets::NameCell::new(self.icon(), self.name).system(self.system);
        if self.carrier {
            let (word, col) = access_tag(self.access);
            cell = cell.mono().tag(word, col);
        }
        let about = self.about();
        let tip = if about.is_empty() { "Click for the station's whole market".to_string() } else { format!("{about}\n\nClick for its whole market.") };
        cell.show(ui).on_hover_text(tip).clicked()
    }
}

/// Who may dock at a carrier in words, as last reported, for a tooltip.
pub(crate) fn access_tip(access: Option<&str>) -> String {
    match access.map(str::trim).filter(|a| !a.is_empty()) {
        Some(a) => format!("Docking: {}, as last reported with its market. Its owner can change that at any time, so it may differ when you get there.", carrier_access(a)),
        None => "Who may dock was never reported for this carrier: older reports of its market don't include it.".to_string(),
    }
}

/// Whether a station type, in the journal's or Spansh's spelling, is an Odyssey settlement.
fn is_settlement(station_type: Option<&str>) -> bool {
    station_type.and_then(nexus_galaxy::StationKind::parse).is_some_and(|k| k.is_settlement())
}

/// How full a ratio's bar is (`Market.dc.html`): on a log scale, 10× halfway and 100× full.
fn ratio_frac(ratio: f64) -> f32 {
    (ratio.max(1.0).log10() / 2.0).clamp(0.04, 1.0) as f32
}

/// What the bars of a × column show, for its heading's tooltip.
const RATIO_TIP: &str = "Bars use a log scale: 10× is halfway, 100× is full";

/// The page's tabs, drawn in its header bar (`widgets::page_tabs`).
pub const TABS: [(Tab, &str); 10] = [
    (Tab::Commodity, "Find commodity"),
    (Tab::Trip, "Shopping trip"),
    (Tab::Abnormal, "Abnormal prices"),
    (Tab::Plan, "Run planner"),
    (Tab::Sell, "Sell my cargo"),
    (Tab::Routes, "Trade routes"),
    (Tab::Services, "Services"),
    (Tab::Alerts, "Price alerts"),
    (Tab::Docked, "Station"),
    (Tab::Database, "Database & feed"),
];

/// Returns true when the price-alert rules changed (settings to save).
pub fn show(ui: &mut Ui, gs: &GameState, svc: &mut MarketService, st: &mut MarketUi, rt: &tokio::runtime::Handle, watches: &mut Vec<PriceWatch>) -> bool {
    st.page.tick();
    st.homes.tick();
    st.detail.tick();
    if st.tiles_live.tick() {
        // New prices: the best prices, the goods tables' columns and their order are worked out again.
        st.tile_cache = None;
    }
    st.station_found.tick();
    st.routes.tick();
    st.stations.tick();
    st.sell.tick();
    st.abn.tick();
    st.pins_live.tick();
    st.alert_ref.tick();
    st.plan.tick();
    if st.trip.tick() {
        st.trip_for.clone_from(&st.trip_key);
    }
    // An answer is for the question asked last: no new one is asked while one runs.
    if st.here.tick() {
        st.here_for.clone_from(&st.here_key);
    }
    // The Station tab keeps the market you're docked at, and opens a market the moment you open it in the game.
    st.docked_market = gs.location.station.as_ref().filter(|s| gs.location.docked && s.market_id != 0).map(|s| s.market_id);
    if let Some(m) = gs.market.as_ref().filter(|m| m.market_id != 0)
        && st.prefs.seen_docked != (m.market_id, m.timestamp.0)
    {
        st.prefs.seen_docked = (m.market_id, m.timestamp.0);
        st.open_tile(m.market_id, true);
        // The database stores the game's copy a moment after the game writes it: read the tiles again then too.
        st.tiles_again = Some(std::time::Instant::now() + std::time::Duration::from_millis(1500));
    }

    if let Some(t) = crate::widgets::page_tabs(ui, st.tab, &TABS) {
        st.set_tab(t);
    }
    // The Station tab, whose markets fill the window, has what its freshness dots mean along the page's bottom, as a table
    // card's foot, and gets everything above it.
    let full = ui.available_rect_before_wrap();
    // The bar ends where the header bar and the markets do, the page's gutter short of its edge.
    let bar_h = foot_height(ui, full.width() - widgets::GUTTER - COL_GAP);
    // Closed, no bar at all: the markets take the whole height.
    let (station, bar) = station_layout(st.tab, bar_h);
    let bar_rect = egui::Rect::from_min_max(egui::pos2(full.left() + COL_GAP / 2.0, full.bottom() - bar_h), egui::pos2(full.right() - widgets::GUTTER - COL_GAP / 2.0, full.bottom()));
    // The page's gap above the bar, easing away with it.
    let bar_gap = widgets::GAP * widgets::closable(ui, FRESHNESS_KEY);
    let body_rect = if bar { egui::Rect::from_min_max(full.min, egui::pos2(full.right(), bar_rect.top() - bar_gap)) } else { full };
    ui.advance_cursor_after_rect(full);
    if bar {
        crate::layout_dump::mark(ui, "legend", bar_rect);
        let mut foot = ui.new_child(egui::UiBuilder::new().id_salt("market-feed-bar").max_rect(bar_rect).layout(egui::Layout::top_down(egui::Align::Min)));
        legend_footer(&mut foot, 0.0);
    }
    let mut body = ui.new_child(egui::UiBuilder::new().id_salt("market-body").max_rect(body_rect).layout(egui::Layout::top_down(egui::Align::Min)));
    // Nothing the tab draws runs over the bar.
    body.set_clip_rect(body_rect.intersect(body.clip_rect()));
    let ui = &mut body;
    let Some(db) = svc.db.clone() else {
        no_database(ui, svc);
        return false;
    };
    let ctx = ui.ctx().clone();
    let mut changed = false;
    // How many stations (and markets) the database knows, for what Services and Shopping trip say about its reach.
    let (known_stations, known_markets) = svc.db_stats().map_or((None, None), |s| (Some(s.stations), Some(s.stations_with_market)));
    refresh_pins(&ctx, gs, &db, st);
    let mut nav = None;
    let pins = !st.prefs.pins.is_empty() && !matches!(st.tab, Tab::Database | Tab::Alerts);
    if !station {
        // A tab's body: the pins on top, then its blocks 16 apart, scrolling as a whole when the window is too short for
        // it. Each tab gets the body's height, for the room its table card may take.
        let height = ui.available_height();
        widgets::page_scroll(ui, ("market-body", st.tab as usize), |ui| {
            ui.spacing_mut().item_spacing.y = widgets::GAP;
            let top = ui.min_rect().top();
            if pins {
                nav = pins_panel(ui, gs, st);
            }
            match st.tab {
                Tab::Commodity => nav = commodity_tab(ui, gs, &db, st, height, top).or(nav.take()),
                Tab::Trip => nav = trip_tab(ui, gs, &db, st, known_markets, height, top).or(nav.take()),
                Tab::Abnormal => nav = abnormal_tab(ui, gs, &db, st, height, top).or(nav.take()),
                Tab::Plan => nav = plan_tab(ui, gs, &db, st, height, top).or(nav.take()),
                Tab::Sell => nav = sell_tab(ui, gs, &db, st, height, top).or(nav.take()),
                Tab::Routes => nav = routes_tab(ui, gs, &db, st, height, top).or(nav.take()),
                Tab::Services => nav = services_tab(ui, gs, &db, st, known_stations, height, top).or(nav.take()),
                Tab::Alerts => {
                    changed |= alerts_tab(ui, gs, svc, &db, st, watches, height, top);
                }
                Tab::Database => database_tab(ui, svc, st, rt),
                // Drawn on the Mining page ([`show_hotspots`]); a saved one opens as Find commodity.
                Tab::Docked | Tab::Hotspots => {}
            }
        });
        if let Some(n) = nav {
            st.go(&db, n);
        }
        return changed;
    }
    if pins {
        nav = pins_panel(ui, gs, st);
    }
    nav = station_tab(ui, gs, &db, st).or(nav);
    if let Some(n) = nav {
        st.go(&db, n);
    }
    changed
}

/// Find commodity's Where to buy and Where to sell table, for its sort.
const HITS_TABLE: &str = "commodity-hits";
/// Find commodity's Latest prices table, for its sort.
const LATEST_TABLE: &str = "commodity-latest";
/// From this width of the tab, a picked market's card sits beside the table, `DETAIL_W` wide; narrower, it goes over
/// the table.
const SIDE_BY_SIDE: f32 = 1140.0;
const DETAIL_W: f32 = 380.0;

/// Find commodity (`Market.dc.html`'s anatomy): one search field with its category-grouped list, which list to show and
/// the filters in a card; what the view shows under it; the commodity's figures; then where to buy it, where to sell it
/// or the latest prices in a table card, with a picked market's card beside the table (over it in a narrow window).
/// `height`: the body's, and `top`: where it starts, for [`with_notes`].
#[allow(clippy::too_many_arguments)]
fn commodity_tab(ui: &mut Ui, gs: &GameState, db: &GalaxyDb, st: &mut MarketUi, height: f32, top: f32) -> Option<Nav> {
    // Smart default: the landing pad the current ship needs (until the commander picks one).
    if st.prefs.pad_auto {
        st.prefs.min_pad = finder::ship_pad(gs);
    }
    if st.commodities.is_empty() {
        st.commodities = db.commodities();
    }
    let origin = gs.location.star_pos;
    // How many each list holds, for the Show choice: "100+" where the page stopped (at the limit the shown page was
    // asked for, so the words stay true while Show more searches again).
    let counts = match &st.page.last {
        Some(Ok(Some(page))) => Some(([page.buy.len(), page.sell.len(), page.latest.len()], page.limit)),
        _ => None,
    };
    let show_tip = show_tip(counts.map_or(st.page_limit, |c| c.1));
    let browse = std::mem::take(&mut st.browse);
    let recent = st.prefs.recent.clone();
    let (mut look_up, mut reset) = (None::<String>, false);
    {
        let (all, input, side, p) = (&st.commodities, &mut st.input, &mut st.side, &mut st.prefs);
        widgets::filter_card(ui, |f| {
            f.field("Commodity", "", |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = space::S8;
                    // One field. Typed: the best matches among every commodity. Empty, or its ▾: every commodity under
                    // its category's heading, and the Rare Goods page as one entry.
                    if browse {
                        widgets::open_combobox(ui, "commodity-search");
                    }
                    let c = widgets::combobox_grouped(ui, "commodity-search", input, "Commodity: Tritium, LTD, Thargoid…", 320.0, |t| commodity_rows(all, &recent, t));
                    if let Some(picked) = c.picked {
                        look_up = Some(picked);
                    } else if c.submitted {
                        look_up = Some(input.clone());
                    }
                    if widgets::primary_button(ui, "Search").clicked() {
                        look_up = Some(input.clone());
                    }
                });
            });
            f.field("Show", &show_tip, |ui| {
                let count = |i: usize| counts.map_or_else(String::new, |(c, limit)| format!("  {}", list_count(c[i], limit)));
                let labels = [format!("Where to buy{}", count(0)), format!("Where to sell{}", count(1)), format!("Latest prices{}", count(2))];
                // The Rare Goods page has a fourth: every rare good at its home station (`None`).
                let rare = p.rare_goods.is_some();
                let mut view = if rare && p.rare_homes { None } else { Some(*side) };
                let mut options = vec![(Some(Side::Buy), labels[0].as_str()), (Some(Side::Sell), labels[1].as_str()), (Some(Side::Latest), labels[2].as_str())];
                if rare {
                    options.push((None, "Every rare good"));
                }
                let r = ui.scope(|ui| widgets::segmented(ui, &mut view, &options));
                if counts.is_some() {
                    r.response.on_hover_text(&show_tip);
                }
                if r.inner {
                    p.rare_homes = view.is_none();
                    if let Some(s) = view {
                        *side = s;
                        p.side = s;
                    }
                }
            });
            let homes = p.rare_goods.is_some() && p.rare_homes;
            commodity_filters(f, p, homes.then_some(RARE_HOMES_OFF));
            if filters_changed(p) {
                f.action(|ui| reset = widgets::icon_action(ui, icon::ARROW_COUNTER_CLOCKWISE, "Back to the default filters").clicked());
            }
        });
    }
    if reset {
        let d = MarketPrefs::default();
        let p = &mut st.prefs;
        (p.max_dist, p.min_pad, p.pad_auto, p.max_age_h, p.min_qty, p.carriers, p.restricted_carriers, p.planetary, p.sort) =
            (d.max_dist, finder::ship_pad(gs), true, d.max_age_h, d.min_qty, d.carriers, d.restricted_carriers, d.planetary, d.sort);
    }
    if let Some(t) = look_up
        && !t.trim().is_empty()
    {
        st.open_item(db, &t);
    }
    if let Some(t) = &st.not_found {
        widgets::banner(ui, widgets::Tone::Warn, &format!("No commodity called \"{t}\"."), "Pick one from the suggestions as you type.");
    }

    // (Re)load whenever the commodity, a filter or the position changes; one query at a time.
    let p = &st.prefs;
    if p.commodity.trim().is_empty() && p.rare_goods.is_none() {
        message_card(ui, icon::MAGNIFYING_GLASS, "Find the best price for anything", "Type a commodity: where to buy it, where to sell it, and the latest prices, nearest or best first.");
        return None;
    }
    price_index_banner(ui, db);
    let own = finder::own_carriers(gs);
    let q = CommodityQuery {
        commodity: p.commodity.clone(),
        mode: TradeMode::BuyFromStation,
        origin,
        max_distance_ly: origin.map(|_| p.max_dist),
        min_pad: p.min_pad,
        max_age_hours: Some(p.max_age_h),
        min_quantity: p.min_qty,
        include_carriers: p.carriers,
        include_restricted_carriers: p.restricted_carriers,
        own_carriers: own,
        include_planetary: p.planetary,
        limit: st.page_limit,
        sort: p.sort,
    };
    // The Rare Goods page's Every rare good: a list of its own, which neither the filters nor the search above change.
    if p.rare_goods.is_some() && p.rare_homes {
        return homes_view(ui, gs, db, st, height, top);
    }
    let key = (p.rare_goods.is_some(), q);
    if st.page_key.as_ref() != Some(&key) && !st.page.busy() {
        st.page_key = Some(key.clone());
        // The picked market's card is read again with the list: Search again brings fresh prices to both.
        st.detail_key = None;
        let db = db.clone();
        st.page.run(ui.ctx(), move || load_page(&db, key.0, &key.1).map_err(|e| e.to_string()));
    }
    let busy = st.page.busy();
    const SEARCHING: &str = "Searching the markets";
    let page = match &st.page.last {
        None => {
            widgets::loading(ui, true, SEARCHING, "", |_| {});
            return None;
        }
        Some(Err(e)) => {
            widgets::loading(ui, busy, SEARCHING, "", |ui| widgets::banner(ui, widgets::Tone::Danger, "The search failed", e));
            return None;
        }
        Some(Ok(None)) => {
            widgets::loading(ui, busy, SEARCHING, "", |ui| {
                message_card(ui, icon::QUESTION, "Unknown commodity", "The database has no commodity by that name. Pick one from the suggestions as you type.");
            });
            return None;
        }
        Some(Ok(Some(page))) => page,
    };
    // A new commodity whose saved list is empty opens on a list that has something in range, or else
    // on the side that exists somewhere (salvage is only ever bought: show where, and how far).
    if st.fresh && !busy {
        st.fresh = false;
        let s = &page.summary;
        let n = |x: Side| match x {
            Side::Buy => page.buy.len(),
            Side::Sell => page.sell.len(),
            Side::Latest => page.latest.len(),
        };
        let anywhere = |x: Side| match x {
            Side::Buy => s.sellers,
            Side::Sell => s.buyers,
            Side::Latest => s.sellers + s.buyers,
        };
        let sides = [Side::Buy, Side::Sell];
        if n(st.side) == 0
            && let Some(x) = sides.into_iter().find(|x| n(*x) > 0).or_else(|| sides.into_iter().find(|x| anywhere(st.side) == 0 && anywhere(*x) > 0))
        {
            st.side = x;
        }
    }
    // Screenshot runs (`--tab pick`): the first row picked, for the market's card.
    if st.pick_first && !busy {
        st.pick_first = false;
        let own = |c: Option<&nexus_galaxy::RowCommodity>| c.map_or_else(|| page.summary.symbol.clone(), |c| c.symbol.clone());
        st.pick = match st.side {
            Side::Buy => page.buy.first().map(|h| (h.market_id, own(h.commodity.as_ref()))),
            Side::Sell => page.sell.first().map(|h| (h.market_id, own(h.commodity.as_ref()))),
            Side::Latest => page.latest.first().map(|q| (q.market_id, own(q.commodity.as_ref()))),
        };
    }

    // What the view shows, in what order (until a heading sorts the table), and how many.
    let side = st.side;
    let p = &st.prefs;
    let name = &page.summary.name;
    let range = if origin.is_some() { format!(" within {} ly", group(p.max_dist.round() as i64)) } else { String::new() };
    let named = page.summary.symbol.is_empty();
    let sorted = match side {
        Side::Latest => drawn_sort(TableSort::load(ui, LATEST_TABLE), LATEST_COMMODITY, named),
        _ => drawn_sort(TableSort::load(ui, HITS_TABLE), HITS_COMMODITY, named),
    }
    .column
    .is_some();
    let order = match (side, p.sort) {
        (Side::Latest, _) | (_, Sort::Freshest) => "newest price first",
        (_, Sort::Nearest) => "nearest first",
        (Side::Buy, Sort::BestPrice) => "cheapest first",
        (Side::Sell, Sort::BestPrice) => "best price first",
    };
    let n = match side {
        Side::Buy => page.buy.len(),
        Side::Sell => page.sell.len(),
        Side::Latest => page.latest.len(),
    };
    let mut what = match side {
        Side::Buy => format!("Markets selling {name}{range}"),
        Side::Sell => format!("Markets buying {name}{range}"),
        Side::Latest => format!("Every market trading {name}{range}, buying and selling"),
    };
    if !sorted {
        what.push_str(&format!(", {order}"));
    }
    what.push('.');
    if n > 0 {
        what.push_str(" Click a row for that market's details and price history.");
    }
    // A cap is a fact about this result: it stays when the explanation is closed.
    let fact = cap_fact(n, page.limit, order, sorted);
    // A full list may have more behind it: Show more under it.
    let more_room = n >= page.limit;
    let count = if busy { String::new() } else { took_text(n, st.page.took) };
    widgets::results_note(ui, "market.find", &what, &fact, &count);
    let mut note = String::new();
    if p.carriers {
        note.push_str("Fleet carrier owners set their own prices and can change them at any time, and a carrier marked Docking unknown may not let you land.");
    }
    if origin.is_some() && !gs.location.system.is_empty() {
        if !note.is_empty() {
            note.push(' ');
        }
        note.push_str(&format!("Distances are from {}.", gs.location.system));
    }
    let notes: Vec<String> = (!note.is_empty()).then_some(note).into_iter().collect();

    // The picked row: its market's details and its commodity's price history there.
    if let Some(key) = st.pick.clone()
        && st.detail_key.as_ref() != Some(&key)
        && !st.detail.busy()
    {
        st.detail_key = Some(key.clone());
        let db = db.clone();
        st.detail.run(ui.ctx(), move || {
            let market = db.station_market(key.0).map_err(|e| e.to_string())?;
            let history = db.price_history(key.0, &key.1).map_err(|e| e.to_string())?;
            let since = db.price_since(key.0, &key.1).map_err(|e| e.to_string())?;
            Ok(PickDetail { market, history, since })
        });
    }
    let pick = st.pick.clone();
    let good = (page.summary.symbol.as_str(), page.summary.name.as_str());
    // The Rare Goods page (no symbol of its own): its rows name their rare goods.
    let rare_page = page.summary.symbol.is_empty();
    let beside = pick.is_some() && ui.available_width() >= SIDE_BY_SIDE;
    let (prefs, selected) = (&st.prefs, st.pick.as_ref());
    // The picked market's card, scrolled into view once it has loaded for a new pick (`align`: see [`reveal_pick`]).
    let detail = |ui: &mut Ui, align: Option<egui::Align>| -> PickAction {
        let Some((id, symbol)) = &pick else { return PickAction::None };
        let current = st.detail_key.as_ref().is_some_and(|k| k.0 == *id) && !st.detail.busy();
        match (&st.detail.last, current) {
            (Some(Ok(d)), true) => {
                let r = ui.scope(|ui| pick_card(ui, d, (symbol, &row_name(page, &st.commodities, symbol)), origin, prefs, side == Side::Sell));
                reveal_pick(ui, r.response.rect, &pick, align);
                r.inner
            }
            (Some(Err(e)), true) => {
                widgets::banner(ui, widgets::Tone::Danger, "This market couldn't be read", e);
                PickAction::None
            }
            _ => {
                let card_dump = widgets::card_frame().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    widgets::loading(ui, true, "Reading this market", "", |_| {});
                });
                crate::layout_dump::mark(ui, "card_raw", card_dump.response.rect);
                PickAction::None
            }
        }
    };
    let table = |ui: &mut Ui, rows: Option<f32>| -> (Option<RowAction>, Option<Relax>, bool) {
        let rows = rows.map(|r| (r - if more_room { MORE_H } else { 0.0 }).max(ROW_H));
        let (action, empty) = match side {
            Side::Buy | Side::Sell => {
                let (hits, mode) = if side == Side::Buy { (&page.buy, TradeMode::BuyFromStation) } else { (&page.sell, TradeMode::SellToStation) };
                (hits_table(ui, HITS_TABLE, hits, mode, page.summary.average, selected, Some((good, prefs, rare_page)), rows), hits.is_empty())
            }
            Side::Latest => (latest_table(ui, &page.latest, page.summary.average, selected, good, prefs, rare_page, rows), page.latest.is_empty()),
        };
        let relax = if empty { empty_side(ui, page, side, prefs, origin.is_some(), own) } else { None };
        let mut more = false;
        if more_room {
            ui.add_space(space::S12);
            more = widgets::button(ui, &format!("Show {PAGE_LIMIT} more"))
                .on_hover_text(format!("The next {PAGE_LIMIT} markets in this list's order. The first {} are listed now: the cap keeps the page quick.", page.limit))
                .clicked();
            ui.add_space(space::S12);
        }
        (action, relax, more)
    };
    let (mut row_action, mut relax, mut pick_action, mut more) = (None, None, PickAction::None, false);
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = space::S8;
        widgets::loading(ui, busy, SEARCHING, "", |ui| {
            ui.spacing_mut().item_spacing.y = widgets::GAP;
            commodity_card(ui, page, prefs, origin.is_some());
            if pick.is_some() && !beside {
                // Its top to the window's top: it fills the view the table was in.
                pick_action = detail(ui, Some(egui::Align::Min));
            }
            with_notes(ui, height, top, "commodity", &notes, |ui, room| {
                if beside {
                    // The table and the card side by side, each in a column as tall as it needs (the table scrolls in
                    // `room`, the card too when it's taller).
                    let at = ui.cursor().min;
                    let width = ui.available_width();
                    let table_w = width - DETAIL_W - widgets::GAP;
                    let column = |ui: &mut Ui, x: f32, w: f32, salt: &str| {
                        let rect = egui::Rect::from_min_size(egui::pos2(x, at.y), egui::vec2(w, f32::INFINITY));
                        ui.new_child(egui::UiBuilder::new().id_salt(salt).max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)))
                    };
                    let mut left = column(ui, at.x, table_w, "market-pick-table");
                    let mut right = column(ui, at.x + table_w + widgets::GAP, DETAIL_W, "market-pick-card");
                    (row_action, relax, more) = table_card(&mut left, room, true, |ui, rows| table(ui, rows));
                    egui::ScrollArea::vertical().id_salt("market-pick").max_height(room.unwrap_or(f32::INFINITY)).auto_shrink([false, true]).show(&mut right, |ui| {
                        // Only as far as its first lines need: it starts level with the table.
                        pick_action = detail(ui, None);
                    });
                    let bottom = left.min_rect().bottom().max(right.min_rect().bottom());
                    ui.advance_cursor_after_rect(egui::Rect::from_min_max(at, egui::pos2(at.x + width, bottom)));
                } else {
                    (row_action, relax, more) = table_card(ui, room, true, |ui, rows| table(ui, rows));
                }
            });
        });
    });
    if let Some(r) = relax {
        r.apply(&mut st.prefs);
    }
    if more {
        st.page_limit = page.limit + PAGE_LIMIT;
    }
    let mut nav = None;
    match row_action {
        Some(RowAction::Select(k)) => st.pick = if st.pick.as_ref() == Some(&k) { None } else { Some(k) },
        Some(RowAction::Pin(p)) => st.prefs.toggle_pin(p),
        Some(RowAction::Open(name)) => {
            st.open_commodity(db, &name);
        }
        Some(RowAction::Station(id)) => nav = Some(Nav::Station(id)),
        None => {}
    }
    match pick_action {
        PickAction::None => {}
        PickAction::Pin(p) => st.prefs.toggle_pin(p),
        PickAction::Close => st.pick = None,
        PickAction::Open(id) => nav = Some(Nav::Station(id)),
    }
    if st.pick.is_none() {
        // Picking the row again reads its market again.
        st.detail_key = None;
    }
    nav
}

/// The page in place of its lists without the market database: still opening (it shows itself once open), or why it
/// couldn't be opened.
fn no_database(ui: &mut Ui, svc: &MarketService) {
    if svc.db_error.is_none() && crate::market::db_opening() {
        empty(ui, icon::DATABASE, "Opening the market database", "The markets show here once it's open: a big database on a slow disk can take a minute after the PC starts.");
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
    } else {
        empty(ui, icon::DATABASE, "Market database unavailable", svc.db_error.as_deref().unwrap_or("It couldn't be opened."));
    }
}

/// A card holding only an empty state, where a table card goes: before there's a table to show.
fn message_card(ui: &mut Ui, icon: &str, title: &str, hint: &str) {
    table_card(ui, None, false, |ui, _| table_empty(ui, icon, title, hint));
}

/// Scrolls a picked market's card into view the first frame it's drawn for a new pick: over the table in a narrow
/// window, or at the table's top beside it, it's out of sight when the page was scrolled down to the row. `align`: where
/// its first lines go (`None`: only as far as they need).
fn reveal_pick(ui: &Ui, rect: egui::Rect, pick: &Option<PickKey>, align: Option<egui::Align>) {
    let id = egui::Id::new("market-pick-shown");
    if ui.data(|d| d.get_temp::<Option<PickKey>>(id)).as_ref() != Some(pick) {
        ui.data_mut(|d| d.insert_temp(id, pick.clone()));
        let head = egui::Rect::from_min_size(rect.min, egui::vec2(rect.width(), rect.height().min(120.0)));
        ui.scroll_to_rect(head, align);
    }
}

/// The name of a picked row's commodity: the page's, or (rare goods taken as one) the row's own.
fn row_name(page: &CommodityPage, all: &[CommodityInfo], symbol: &str) -> String {
    if page.summary.symbol == symbol {
        return page.summary.name.clone();
    }
    all.iter().find(|c| c.symbol == symbol).map_or_else(|| symbol.to_string(), |c| c.name.clone())
}

/// Loads a commodity's page, or (`rare`) the Rare Goods page, every rare good taken as one, on a worker thread.
/// `Ok(None)`: no such commodity.
fn load_page(db: &GalaxyDb, rare: bool, q: &CommodityQuery) -> nexus_galaxy::Result<Option<CommodityPage>> {
    // Some(None): every rare good (the database can also take one category's).
    let rares: Option<Option<&str>> = rare.then_some(None);
    let summary = match rares {
        Some(category) => db.rare_goods_summary(category, q.max_age_hours)?.map(|s| CommoditySummary { name: RARE_GOODS.to_string(), ..s }),
        None => db.commodity_summary(&q.commodity, q.max_age_hours)?,
    };
    let Some(summary) = summary else {
        return Ok(None);
    };
    let search = |q: &CommodityQuery| match rares {
        Some(category) => db.search_rare_goods(category, q),
        None => db.search_commodity(q),
    };
    let buy = search(&CommodityQuery { mode: TradeMode::BuyFromStation, ..q.clone() })?;
    let sell = search(&CommodityQuery { mode: TradeMode::SellToStation, ..q.clone() })?;
    let latest = match rares {
        Some(category) => db.latest_rare_prices(category, q)?,
        None => db.latest_prices(q)?,
    };
    let nearest = |mode, include_restricted| CommodityQuery {
        mode,
        max_distance_ly: None,
        min_pad: None,
        min_quantity: 1,
        include_carriers: true,
        include_restricted_carriers: include_restricted,
        include_planetary: true,
        sort: Sort::Nearest,
        limit: 1,
        ..q.clone()
    };
    let hint = |mode, found: bool, any: u32| -> nexus_galaxy::Result<Option<CommodityHit>> {
        if found || any == 0 {
            return Ok(None);
        }
        // Prefer an open market (or own carrier) when explaining an empty list; fall back to restricted carriers only when none exists.
        if let Some(h) = search(&nearest(mode, q.include_restricted_carriers))?.into_iter().next() {
            return Ok(Some(h));
        }
        if !q.include_restricted_carriers {
            return Ok(search(&nearest(mode, true))?.into_iter().next());
        }
        Ok(None)
    };
    let buy_hint = hint(TradeMode::BuyFromStation, !buy.is_empty(), summary.sellers)?;
    let sell_hint = hint(TradeMode::SellToStation, !sell.is_empty(), summary.buyers)?;
    Ok(Some(CommodityPage { summary, buy, sell, latest, buy_hint, sell_hint, limit: q.limit }))
}

/// The commodity's strip over its table: its name with its category and, for a rare good, a ★ Rare tag (both neutral);
/// its figures (the galactic average, the cheapest and the best sale in range, how many markets sell and buy it), and
/// what the whole database knows of it as the strip's note. One slim row, so the table keeps the height.
fn commodity_card(ui: &mut Ui, page: &CommodityPage, p: &MarketPrefs, have_origin: bool) {
    let s = &page.summary;
    let range = if have_origin { format!(" within {} ly", group(p.max_dist.round() as i64)) } else { String::new() };
    let avg_tip = if s.symbol.is_empty() {
        "Rare goods taken as one: the mean of their galactic averages, each good counted once. Each rare good's own price differs widely: each row compares with its own good's average."
    } else {
        "The average price the game reports for this commodity (the one most stations quote). Fleet carriers don't report one."
    };
    let cheapest = page.buy.iter().map(|h| h.price).min();
    let best = page.sell.iter().map(|h| h.price).max();
    let money = |v: Option<i64>| v.map_or_else(|| "—".to_string(), cr);
    let (average, cheap, sale) = (money(s.average), money(cheapest), money(best));
    let (cheap_label, sale_label) = (format!("Cheapest{range}"), format!("Best sale{range}"));
    let markets = format!("{} · {}", group(i64::from(s.sellers)), group(i64::from(s.buyers)));
    let markets_tip = format!(
        "Across the whole database, prices up to {:.0} h old: {} markets sell it ({} of them fleet carriers), {} buy it ({} carriers).",
        p.max_age_h, s.sellers, s.carrier_sellers, s.buyers, s.carrier_buyers
    );
    let figures = [
        widgets::Figure::new(&average, "Galactic average").zero(s.average.is_none()).tip(avg_tip),
        widgets::Figure::new(&cheap, &cheap_label).zero(cheapest.is_none()),
        widgets::Figure::new(&sale, &sale_label).zero(best.is_none()),
        // The whole database's count, beside two figures within range: the label says so.
        widgets::Figure::new(&markets, "Markets selling · buying anywhere").zero(s.sellers + s.buyers == 0).tip(&markets_tip),
    ];
    let mut facts = Vec::new();
    if let Some(v) = s.lowest_buy {
        facts.push(format!("cheapest anywhere {}", cr(v)));
    }
    if let Some(v) = s.highest_sell {
        facts.push(format!("best price anywhere {}", cr(v)));
    }
    if let Some(t) = s.newest_unix {
        facts.push(format!("newest price {} ago", age(t).0));
    }
    let note = if facts.is_empty() { String::new() } else { format!("Whole database: {}.", facts.join(" · ")) };
    let rare = if s.is_rare { "★ Rare" } else { "" };
    widgets::StatStrip::new(&s.name, &figures)
        .chip(&s.category, "")
        .chip(rare, "Rare goods are sold only at their home station, in small allocations, and are worth more the farther you carry them.")
        .note(&note)
        .show(ui);
}

/// Filters loosened so that a market outside them shows up.
#[derive(Default)]
struct Relax {
    dist: Option<f64>,
    qty: Option<i64>,
    pad: bool,
    carriers: bool,
    restricted_carriers: bool,
    planetary: bool,
}

impl Relax {
    fn for_hit(h: &CommodityHit, p: &MarketPrefs, have_origin: bool, own_carriers: [Option<u64>; 2]) -> Relax {
        let is_restricted = h.is_carrier
            && !own_carriers.contains(&Some(h.market_id))
            && h.carrier_access.as_deref().is_some_and(|a| !a.is_empty() && !a.eq_ignore_ascii_case("all"));
        Relax {
            dist: h.distance_ly.filter(|d| have_origin && *d > p.max_dist),
            qty: (h.quantity < p.min_qty).then_some(h.quantity),
            // S leaves nothing out (every station has one), as in the database's searches.
            pad: p.min_pad.is_some_and(|m| m != 'S') && pad_rank(h.max_pad) < pad_rank(p.min_pad),
            carriers: h.is_carrier && !p.carriers,
            restricted_carriers: is_restricted && !p.restricted_carriers,
            planetary: h.is_planetary && !p.planetary,
        }
    }

    fn reasons(&self, p: &MarketPrefs) -> Vec<String> {
        let mut r = Vec::new();
        if self.dist.is_some() {
            r.push(format!("farther than {:.0} ly", p.max_dist));
        }
        if self.qty.is_some() {
            r.push(format!("fewer than {} t", p.min_qty));
        }
        if self.pad {
            r.push(format!("no {} pad", p.min_pad.unwrap_or('L')));
        }
        if self.restricted_carriers {
            r.push("restricted fleet carrier (switched off)".into());
        } else if self.carriers {
            r.push("fleet carrier (switched off)".into());
        }
        if self.planetary {
            r.push("planetary (switched off)".into());
        }
        r
    }

    fn apply(&self, p: &mut MarketPrefs) {
        if let Some(d) = self.dist {
            p.max_dist = ((d / 10.0).ceil() * 10.0).clamp(p.max_dist, MAX_SEARCH_LY);
        }
        if let Some(q) = self.qty {
            p.min_qty = q.max(1);
        }
        if self.pad {
            p.min_pad = None;
            p.pad_auto = false;
        }
        p.carriers |= self.carriers;
        p.restricted_carriers |= self.restricted_carriers;
        p.planetary |= self.planetary;
    }
}

/// An empty list explained, in its table card under the heading row (`Market.dc.html`'s empty state): what the database
/// knows, the nearest market outside the filters, and a button that widens them. Returns the loosened filters when
/// clicked.
fn empty_side(ui: &mut Ui, page: &CommodityPage, side: Side, p: &MarketPrefs, have_origin: bool, own_carriers: [Option<u64>; 2]) -> Option<Relax> {
    let s = &page.summary;
    let (title, any, hint) = match side {
        Side::Buy => (format!("Nobody in range sells {}", s.name), s.sellers, page.buy_hint.as_ref()),
        Side::Sell => (format!("Nobody in range buys {}", s.name), s.buyers, page.sell_hint.as_ref()),
        Side::Latest => (format!("No market in range trades {}", s.name), s.sellers + s.buyers, page.buy_hint.as_ref().or(page.sell_hint.as_ref())),
    };
    // Whether the nearest market named is a buyer: on Latest prices, the seller when there's one, else the buyer.
    let buyer = side == Side::Sell || (side == Side::Latest && page.buy_hint.is_none());
    let verb = if buyer { "buys" } else { "sells" };
    let mut relax = None;
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(space::S8, space::S8);
        ui.add_space(space::S24);
        ui.vertical_centered(|ui| {
            ui.set_max_width(ui.available_width().min(560.0));
            ui.label(role::PANEL_TITLE.text(title));
            let mut lines: Vec<String> = Vec::new();
            if any == 0 {
                let did = match side {
                    Side::Buy => "sold",
                    Side::Sell => "bought",
                    Side::Latest => "traded",
                };
                lines.push(format!("No market in the database has {did} it in the last {:.0} h.", p.max_age_h));
                if side != Side::Sell && s.category.eq_ignore_ascii_case("Salvage") {
                    lines.push("Salvage isn't sold at markets: it's found in space, at signal sources and wreck sites, or earned from missions.".into());
                } else if side != Side::Sell && s.is_rare {
                    lines.push("Rare goods are sold only at their home station, in small allocations.".into());
                }
                lines.push("The database holds the markets commanders visit while the live feed runs, the ones you open yourself, and the Spansh import if you ran it (Database & feed).".into());
            }
            for l in &lines {
                ui.add(egui::Label::new(role::SECONDARY.paragraph(l)).wrap().halign(egui::Align::Center));
            }
            if let Some(h) = hint {
                let r = Relax::for_hit(h, p, have_origin, own_carriers);
                let qty = if h.quantity > 0 { format!(", {} {}", group(h.quantity), if buyer { "wanted" } else { "in stock" }) } else { String::new() };
                let dist = h.distance_ly.map(|d| format!(", {d:.0} ly away")).unwrap_or_default();
                let kind = if h.is_carrier {
                    match h.carrier_access.as_deref() {
                        Some(a) if !a.is_empty() && !a.eq_ignore_ascii_case("all") => format!(" (fleet carrier, {})", carrier_access(a)),
                        _ => " (fleet carrier)".to_string(),
                    }
                } else {
                    String::new()
                };
                let nearest = format!("The nearest market that {verb} it: {}{kind} in {}{dist}, {}{qty}, {} ago.", h.station, h.system, cr(h.price), age(h.updated_unix).0);
                ui.add(egui::Label::new(role::BODY.paragraph(nearest)).wrap().halign(egui::Align::Center));
                let why = r.reasons(p);
                if !why.is_empty() {
                    ui.label(role::SECONDARY.text(format!("Left out because: {}.", why.join(", "))));
                    if widgets::button(ui, "Widen the filters to include it").clicked() {
                        relax = Some(r);
                    }
                }
            }
        });
        ui.add_space(space::S24);
    });
    relax
}

/// The Commodity column of Find commodity's Where to buy / Where to sell table and of its Latest prices table: drawn
/// only on the Rare Goods page, whose rows name their rare good.
const HITS_COMMODITY: u8 = 6;
const LATEST_COMMODITY: u8 = 7;

/// A table's stored sort as it applies to the columns drawn: one by `named_col` while that column isn't drawn (`named`
/// false: a single commodity, after sorting the Rare Goods page by Commodity) is no sort, as no heading shows it or
/// can undo it.
fn drawn_sort(sort: TableSort, named_col: u8, named: bool) -> TableSort {
    if !named && sort.column == Some(named_col) { TableSort::default() } else { sort }
}

/// A commodity's (symbol, name) with the pins to compare against, and whether it's the Rare Goods page, whose rows
/// each name their rare good.
type PinCtx<'a> = ((&'a str, &'a str), &'a MarketPrefs, bool);

/// A row's rare good on the Rare Goods page, behind a ★. `own`: the row names its good, so a click opens that good's
/// own page.
fn commodity_cell(ui: &mut Ui, name: &str, own: bool) -> Option<RowAction> {
    let text = NAME.text(format!("★ {name}"));
    if own {
        nav_label(ui, text, "Its own page: where to buy it, where to sell it, latest prices").then(|| RowAction::Open(name.to_string()))
    } else {
        ui.add(egui::Label::new(text).truncate());
        None
    }
}

/// A commodity page's Where to buy or Where to sell table (`Market.dc.html`'s table): with `pins`, a pin toggle in
/// front, and on the Rare Goods page each row's rare good; then the price, against the galactic average, the stock or
/// demand, the station's name cell, how far (and how far from its star), its pad and how old the price is. A narrow
/// table leaves out the pad (the station's tooltip has it) and, on the Rare Goods page, the comparison with the average
/// (the price's tooltip has it). Its rows scroll in `rows` (all of them shown when `None`). Returns what a click asked
/// for.
#[allow(clippy::too_many_arguments)]
fn hits_table(ui: &mut Ui, id: &str, hits: &[CommodityHit], mode: TradeMode, average: Option<i64>, selected: Option<&PickKey>, pins: Option<PinCtx>, rows: Option<f32>) -> Option<RowAction> {
    let buying = mode == TradeMode::BuyFromStation;
    // Only the Rare Goods page names a commodity on every row: a commodity's own page is about that one.
    let many = pins.is_some_and(|p| p.2);
    let w = columns_width(ui, rows);
    let pad = w >= 900.0;
    let vs = !many || pad;
    // Narrower, the figures take narrower columns: "19,457,200" and "41 min ago" still fit.
    let (price_w, vs_w, qty_w, dist_w, upd_w) = if pad { (112.0, 84.0, 84.0, 84.0, 104.0) } else { (100.0, 72.0, 76.0, 76.0, 96.0) };
    // Price, stock or demand, station, distance, updated; then those that come and go.
    let mut fixed = price_w + qty_w + dist_w + upd_w;
    let mut cols = 5.0;
    for (on, width) in [(pins.is_some(), 32.0), (vs, vs_w), (pad, 44.0), (many, 0.0)] {
        if on {
            fixed += width;
            cols += 1.0;
        }
    }
    let flex = (w - fixed - COL_GAP * (cols - 1.0)).max(0.0);
    let name_w = if many { (flex * 0.36).max(120.0) } else { 0.0 };
    let station_w = (flex - name_w).max(140.0);
    let mut action = None;
    let mut sort = drawn_sort(TableSort::load(ui, id), HITS_COMMODITY, many);
    // Its own id for each set of columns.
    let layout = format!("{id}/{}{}{}", if pad { "pad" } else { "nopad" }, if vs { "/vs" } else { "" }, if many { "/named" } else { "" });
    widgets::table(ui, &layout, |mut t| {
        t = rows_scroll(t.sense(egui::Sense::click()), rows);
        if pins.is_some() {
            t = t.column(Column::exact(32.0));
        }
        if many {
            t = t.column(Column::exact(name_w));
        }
        t = t.column(Column::exact(price_w));
        if vs {
            t = t.column(Column::exact(vs_w));
        }
        t = t.column(Column::exact(qty_w)).column(Column::exact(station_w)).column(Column::exact(dist_w));
        if pad {
            t = t.column(Column::exact(44.0));
        }
        t = t.column(Column::exact(upd_w));
        // Sortable columns: 0 price, 1 quantity, 2 station, 3 distance, 4 pad, 5 age, 6 commodity. Cheapest
        // first where you buy, best price first where you sell.
        let t = t.header(HEAD_H, |mut h| {
            if pins.is_some() {
                h.col(|_| {});
            }
            if many {
                h.col(|ui| widgets::th_sort(ui, "Commodity", HITS_COMMODITY, &mut sort, id, false));
            }
            h.col(|ui| widgets::right(ui, |ui| widgets::th_sort(ui, if buying { "Buy for, Cr" } else { "Sell for, Cr" }, 0, &mut sort, id, !buying)));
            if vs {
                h.col(|ui| widgets::right(ui, |ui| widgets::th_sort(ui, "vs average", 0, &mut sort, id, !buying)));
            }
            h.col(|ui| widgets::right(ui, |ui| widgets::th_sort(ui, if buying { "Stock" } else { "Demand" }, 1, &mut sort, id, true)));
            h.col(|ui| widgets::th_sort(ui, "Station", 2, &mut sort, id, false));
            h.col(|ui| widgets::right(ui, |ui| widgets::th_sort(ui, "Distance", 3, &mut sort, id, false)));
            if pad {
                h.col(|ui| widgets::th_sort(ui, "Pad", 4, &mut sort, id, true));
            }
            h.col(|ui| widgets::th_sort(ui, "Updated", 5, &mut sort, id, true));
        });
        let order = sort.order(hits, |a, b, c| match c {
            0 => a.price.cmp(&b.price),
            1 => a.quantity.cmp(&b.quantity),
            2 => cmp_text(&a.station, &b.station),
            3 => cmp_opt(a.distance_ly, b.distance_ly),
            4 => pad_rank(a.max_pad).cmp(&pad_rank(b.max_pad)),
            6 => cmp_text(a.commodity.as_ref().map_or("", |c| c.name.as_str()), b.commodity.as_ref().map_or("", |c| c.name.as_str())),
            _ => a.updated_unix.cmp(&b.updated_unix),
        });
        t.body(|body| {
            body.rows(ROW_H, hits.len(), |mut row| {
                let h = &hits[order[row.index()]];
                // The page's commodity, or (rare goods taken as one) the row's own.
                let page_good = pins.map_or(("", ""), |p| p.0);
                let (symbol, name) = h.commodity.as_ref().map_or(page_good, |c| (c.symbol.as_str(), c.name.as_str()));
                row.set_selected(selected.is_some_and(|k| k.0 == h.market_id && k.1 == symbol));
                if let Some((_, prefs, _)) = pins {
                    row.col(|ui| {
                        if pin_button(ui, prefs.is_pinned(h.market_id, symbol, !buying), prefs.pins_full()) {
                            action = Some(RowAction::Pin(Pin {
                                market_id: h.market_id,
                                station: h.station.clone(),
                                system: h.system.clone(),
                                carrier: h.is_carrier,
                                symbol: symbol.to_string(),
                                name: name.to_string(),
                                sell_here: !buying,
                                price: h.price,
                                qty: h.quantity,
                                ..Default::default()
                            }));
                        }
                    });
                }
                if many {
                    row.col(|ui| {
                        if let Some(open) = commodity_cell(ui, name, h.commodity.is_some()) {
                            action = Some(open);
                        }
                    });
                }
                // A rare good against its own average (0 when no market reports one), never the one over all of them.
                let avg = h.commodity.as_ref().map_or(average, |c| Some(c.mean));
                row.col(|ui| {
                    let r = widgets::right(ui, |ui| ui.label(FIGURE.text(group(h.price))));
                    if !vs && let Some(a) = avg.filter(|a| *a > 0) {
                        r.on_hover_text(format!("Galactic average {}", cr(a)));
                    }
                });
                if vs {
                    row.col(|ui| vs_average(ui, h.price, avg, buying));
                }
                row.col(|ui| {
                    widgets::right(ui, |ui| ui.label(NUM_DIM.text(group(h.quantity))));
                });
                row.col(|ui| {
                    let place = Place {
                        name: &h.station,
                        system: &h.system,
                        carrier: h.is_carrier,
                        planetary: h.is_planetary,
                        settlement: is_settlement(h.station_type.as_deref()),
                        access: h.carrier_access.as_deref(),
                        pad: if pad { None } else { h.max_pad },
                        ..Default::default()
                    };
                    if place.show(ui) {
                        action = Some(RowAction::Station(h.market_id));
                    }
                });
                row.col(|ui| distance_cell(ui, h.distance_ly, h.dist_ls));
                if pad {
                    row.col(|ui| {
                        match h.max_pad {
                            Some(p) => ui.label(NUM.text(p.to_string())),
                            None => ui.label(NUM_DIM.text("?")).on_hover_text("Its landing pads were never reported"),
                        };
                    });
                }
                row.col(|ui| {
                    widgets::freshness(ui, age_secs(h.updated_unix));
                });
                if row.response().clicked() && action.is_none() {
                    action = Some(RowAction::Select((h.market_id, symbol.to_string())));
                }
            });
        });
    });
    action
}

/// Every market trading the commodity, newest price first, with both directions (`Market.dc.html`'s table): a pin, on
/// the Rare Goods page (`name_rows`) each row's rare good, the station's name cell, what it sells for and what it pays
/// (with the stock and the demand beside them where there's room; their tooltips have them too), how far and how old.
/// Its rows scroll in `rows` (all of them shown when `None`). Returns what a click asked for.
#[allow(clippy::too_many_arguments)]
fn latest_table(ui: &mut Ui, quotes: &[CommodityQuote], average: Option<i64>, selected: Option<&PickKey>, page_good: (&str, &str), prefs: &MarketPrefs, name_rows: bool, rows: Option<f32>) -> Option<RowAction> {
    const TABLE: &str = LATEST_TABLE;
    let w = columns_width(ui, rows);
    // Pin, station, both prices, distance, updated (and the commodity).
    let cols = if name_rows { 7.0 } else { 6.0 };
    let base = 32.0 + 104.0 + 104.0 + 84.0 + 104.0 + COL_GAP * (cols - 1.0);
    // Stock and demand get columns of their own once the station (and the commodity) keep their room beside them.
    let wide = w >= base + 2.0 * (80.0 + COL_GAP) + 220.0 + if name_rows { 132.0 } else { 0.0 };
    let fixed = base + if wide { 2.0 * (80.0 + COL_GAP) } else { 0.0 };
    let flex = (w - fixed).max(0.0);
    let name_w = if name_rows { (flex * 0.36).max(120.0) } else { 0.0 };
    let station_w = (flex - name_w).max(140.0);
    let mut action = None;
    let mut sort = drawn_sort(TableSort::load(ui, TABLE), LATEST_COMMODITY, name_rows);
    let layout = format!("{TABLE}/{}{}", if wide { "wide" } else { "narrow" }, if name_rows { "/named" } else { "" });
    widgets::table(ui, &layout, |t| {
        let mut t = rows_scroll(t.sense(egui::Sense::click()), rows).column(Column::exact(32.0));
        if name_rows {
            t = t.column(Column::exact(name_w));
        }
        t = t.column(Column::exact(station_w)).column(Column::exact(104.0));
        if wide {
            t = t.column(Column::exact(80.0));
        }
        t = t.column(Column::exact(104.0));
        if wide {
            t = t.column(Column::exact(80.0));
        }
        t = t.column(Column::exact(84.0)).column(Column::exact(104.0));
        // Sortable columns: 0 station, 1 buy price, 2 stock, 3 sell price, 4 demand, 5 distance, 6 age,
        // 7 commodity. A market that doesn't trade that way sorts after the ones that do.
        let t = t.header(HEAD_H, |mut h| {
            h.col(|_| {});
            if name_rows {
                h.col(|ui| widgets::th_sort(ui, "Commodity", LATEST_COMMODITY, &mut sort, TABLE, false));
            }
            h.col(|ui| widgets::th_sort(ui, "Station", 0, &mut sort, TABLE, false));
            h.col(|ui| widgets::right(ui, |ui| widgets::th_sort(ui, "Buy for, Cr", 1, &mut sort, TABLE, false)));
            if wide {
                h.col(|ui| widgets::right(ui, |ui| widgets::th_sort(ui, "Stock", 2, &mut sort, TABLE, true)));
            }
            h.col(|ui| widgets::right(ui, |ui| widgets::th_sort(ui, "Sell for, Cr", 3, &mut sort, TABLE, true)));
            if wide {
                h.col(|ui| widgets::right(ui, |ui| widgets::th_sort(ui, "Demand", 4, &mut sort, TABLE, true)));
            }
            h.col(|ui| widgets::right(ui, |ui| widgets::th_sort(ui, "Distance", 5, &mut sort, TABLE, false)));
            h.col(|ui| widgets::th_sort(ui, "Updated", 6, &mut sort, TABLE, true));
        });
        let desc = sort.descending;
        // A missing price: last whichever way the column is sorted.
        let price = move |v: i64| if v > 0 { Some(v as f64) } else if desc { Some(f64::NEG_INFINITY) } else { None };
        let order = sort.order(quotes, |a, b, c| match c {
            0 => cmp_text(&a.station, &b.station),
            1 => cmp_opt(price(a.buy), price(b.buy)),
            2 => a.stock.cmp(&b.stock),
            3 => cmp_opt(price(a.sell), price(b.sell)),
            4 => a.demand.cmp(&b.demand),
            5 => cmp_opt(a.distance_ly, b.distance_ly),
            7 => cmp_text(a.commodity.as_ref().map_or("", |c| c.name.as_str()), b.commodity.as_ref().map_or("", |c| c.name.as_str())),
            _ => a.updated_unix.cmp(&b.updated_unix),
        });
        t.body(|body| {
            body.rows(ROW_H, quotes.len(), |mut row| {
                let q = &quotes[order[row.index()]];
                // The page's commodity, or (rare goods taken as one) the row's own.
                let (symbol, name) = q.commodity.as_ref().map_or(page_good, |c| (c.symbol.as_str(), c.name.as_str()));
                row.set_selected(selected.is_some_and(|k| k.0 == q.market_id && k.1 == symbol));
                // A rare good against its own average, never the one over all of them; the page's commodity against
                // the one this market reports or (carriers report none) the page's.
                let avg = q.commodity.as_ref().map_or_else(|| Some(q.mean).filter(|m| *m > 0).or(average), |c| Some(c.mean));
                row.col(|ui| {
                    // Pins the side it trades (where it buys, when it does both).
                    let pinned = [true, false].into_iter().find(|s| prefs.is_pinned(q.market_id, symbol, *s));
                    let sell_here = pinned.unwrap_or(q.sell > 0 && q.demand > 0);
                    if pin_button(ui, pinned.is_some(), prefs.pins_full()) {
                        let (price, qty) = if sell_here { (q.sell, q.demand) } else { (q.buy, q.stock) };
                        action = Some(RowAction::Pin(Pin {
                            market_id: q.market_id,
                            station: q.station.clone(),
                            system: q.system.clone(),
                            carrier: q.is_carrier,
                            symbol: symbol.to_string(),
                            name: name.to_string(),
                            sell_here,
                            price,
                            qty,
                            ..Default::default()
                        }));
                    }
                });
                if name_rows {
                    row.col(|ui| {
                        if let Some(open) = commodity_cell(ui, name, q.commodity.is_some()) {
                            action = Some(open);
                        }
                    });
                }
                row.col(|ui| {
                    let place = Place {
                        name: &q.station,
                        system: &q.system,
                        carrier: q.is_carrier,
                        planetary: q.is_planetary,
                        settlement: is_settlement(q.station_type.as_deref()),
                        access: q.carrier_access.as_deref(),
                        pad: q.max_pad,
                        ..Default::default()
                    };
                    if place.show(ui) {
                        action = Some(RowAction::Station(q.market_id));
                    }
                });
                let price = |ui: &mut Ui, v: i64, qty: i64, what: &str| {
                    widgets::right(ui, |ui| {
                        if v > 0 && qty > 0 {
                            let mut tip = format!("{} {what}", group(qty));
                            if let Some(a) = avg.filter(|a| *a > 0) {
                                tip.push_str(&format!(" · galactic average {}", cr(a)));
                            }
                            ui.label(FIGURE.text(group(v))).on_hover_text(tip);
                        } else {
                            ui.label(NUM_DIM.text("—"));
                        }
                    });
                };
                row.col(|ui| price(ui, q.buy, q.stock, "in stock"));
                if wide {
                    row.col(|ui| {
                        if q.stock > 0 {
                            widgets::right(ui, |ui| ui.label(NUM_DIM.text(group(q.stock))));
                        }
                    });
                }
                row.col(|ui| price(ui, q.sell, q.demand, "wanted"));
                if wide {
                    row.col(|ui| {
                        if q.demand > 0 {
                            widgets::right(ui, |ui| ui.label(NUM_DIM.text(group(q.demand))));
                        }
                    });
                }
                row.col(|ui| distance_cell(ui, q.distance_ly, q.dist_ls));
                row.col(|ui| {
                    widgets::freshness(ui, age_secs(q.updated_unix));
                });
                if row.response().clicked() && action.is_none() {
                    action = Some(RowAction::Select((q.market_id, symbol.to_string())));
                }
            });
        });
    });
    action
}

/// The Rare Goods page's Every rare good table, for its sort.
const HOMES_TABLE: &str = "rare-homes";
/// How often Every rare good is read again while it shows.
const HOMES_EVERY: std::time::Duration = std::time::Duration::from_secs(60);

/// A rare good Find commodity lists (see [`listed`]): traded on markets, and still sold.
fn home_listed(h: &nexus_galaxy::RareHome) -> bool {
    h.category != "NonMarketable" && !RETIRED_RARES.iter().any(|r| h.symbol.eq_ignore_ascii_case(r))
}

/// How far a rare good's home station is from `origin`, ly (`None`: either unknown).
fn home_away(h: &nexus_galaxy::RareHome, origin: Option<[f64; 3]>) -> Option<f64> {
    let (o, p) = (origin?, h.station.as_ref()?.pos?);
    Some(((o[0] - p[0]).powi(2) + (o[1] - p[1]).powi(2) + (o[2] - p[2]).powi(2)).sqrt())
}

/// The order Every rare good shows `homes` in, `away` each one's distance ([`home_away`]): nearest first (stations of
/// unknown place after them, by name), or by name without a position; a heading sorts by 0 rare good, 1 station,
/// 2 distance, 3 price, 4 stock, 5 how old the report is. A good without a report (or without its column's figure)
/// comes last whichever way.
fn homes_order(homes: &[nexus_galaxy::RareHome], away: &[Option<f64>], sort: TableSort) -> Vec<usize> {
    let mut base: Vec<usize> = (0..homes.len()).collect();
    base.sort_by(|&a, &b| cmp_opt(away[a], away[b]).then_with(|| cmp_text(&homes[a].name, &homes[b].name)));
    if sort.column.is_none() {
        return base;
    }
    let desc = sort.descending;
    // Missing: last whichever way the column is sorted.
    let some = move |v: Option<f64>| v.or(if desc { Some(f64::NEG_INFINITY) } else { None });
    let price = |h: &nexus_galaxy::RareHome| some(h.row.as_ref().filter(|r| r.buy > 0).map(|r| r.buy as f64));
    let stock = |h: &nexus_galaxy::RareHome| some(h.row.as_ref().map(|r| r.stock as f64));
    let updated = |h: &nexus_galaxy::RareHome| some(h.row.as_ref().map(|r| r.updated_unix as f64));
    // A good without a station: last whichever way (the order is reversed for descending).
    let station = |x: &nexus_galaxy::RareHome, y: &nexus_galaxy::RareHome| match (&x.station, &y.station) {
        (Some(a), Some(b)) => cmp_text(&a.name, &b.name),
        (None, None) => std::cmp::Ordering::Equal,
        (None, Some(_)) => if desc { std::cmp::Ordering::Less } else { std::cmp::Ordering::Greater },
        (Some(_), None) => if desc { std::cmp::Ordering::Greater } else { std::cmp::Ordering::Less },
    };
    let rows: Vec<usize> = base;
    let ordered = sort.order(&rows, |&a, &b, c| {
        let (x, y) = (&homes[a], &homes[b]);
        match c {
            0 => cmp_text(&x.name, &y.name),
            1 => station(x, y),
            2 => cmp_opt(some(away[a]), some(away[b])),
            3 => cmp_opt(price(x), price(y)),
            4 => cmp_opt(stock(x), stock(y)),
            5 => cmp_opt(updated(x), updated(y)),
            _ => std::cmp::Ordering::Equal,
        }
    });
    ordered.into_iter().map(|k| rows[k]).collect()
}

/// The Rare Goods page's Every rare good, under Find commodity's filter card: what it is and how many, then the table
/// ([`homes_table`]). Read when opened and every [`HOMES_EVERY`] while it shows (the feed adds reports); it doesn't wait
/// for the page's own search, which the filters drive and this list ignores.
fn homes_view(ui: &mut Ui, gs: &GameState, db: &GalaxyDb, st: &mut MarketUi, height: f32, top: f32) -> Option<Nav> {
    if st.homes_at.is_none_or(|t| t.elapsed() > HOMES_EVERY) && !st.homes.busy() {
        st.homes_at = Some(std::time::Instant::now());
        let db = db.clone();
        st.homes.run(ui.ctx(), move || db.rare_homes().map(|h| h.into_iter().filter(home_listed).collect()).map_err(|e| e.to_string()));
    }
    ui.ctx().request_repaint_after(HOMES_EVERY);
    let origin = gs.location.star_pos;
    let busy = st.homes.busy();
    let homes = match &st.homes.last {
        Some(Ok(h)) => Some(h.as_slice()),
        _ => None,
    };
    let sorted = TableSort::load(ui, HOMES_TABLE).column.is_some();
    let order = if sorted { "" } else if origin.is_some() { ", nearest first" } else { ", by name" };
    let what = format!(
        "Every rare good at its home station{order}, with the last price and stock reported there however old (the filters above don't apply here). Rare goods are worth more the farther you carry them. The game doesn't say how many it allocates you: Stock is what the last report saw."
    );
    let count = homes.map_or_else(String::new, |h| {
        let reported = h.iter().filter(|x| x.row.is_some()).count();
        format!("{} rare goods · {} with a report", h.len(), reported)
    });
    widgets::results_note(ui, "market.rare-homes", &what, "", &count);
    let notes: Vec<String> = (origin.is_some() && !gs.location.system.is_empty()).then(|| format!("Distances are from {}.", gs.location.system)).into_iter().collect();
    let action = ui
        .scope(|ui| {
            ui.spacing_mut().item_spacing.y = widgets::GAP;
            with_notes(ui, height, top, "rare-homes", &notes, |ui, room| {
                table_card(ui, room, true, |ui, rows| match (homes, &st.homes.last) {
                    (Some(h), _) => homes_table(ui, h, origin, rows),
                    (None, Some(Err(e))) => {
                        widgets::banner(ui, widgets::Tone::Danger, "The rare goods couldn't be read", e);
                        None
                    }
                    _ => {
                        widgets::loading(ui, busy, "Reading every rare good", "", |_| {});
                        None
                    }
                })
            })
        })
        .inner;
    match action {
        Some(RowAction::Open(name)) => {
            st.open_commodity(db, &name);
            None
        }
        Some(RowAction::Station(id)) => Some(Nav::Station(id)),
        _ => None,
    }
}

/// Every rare good at its home station (the Rare Goods page's fourth view): the good (a click opens its own page),
/// the station's name cell (or why there is none; a click opens its whole market), how far, the last price and stock
/// reported there and how old that report is, or that there's none.
fn homes_table(ui: &mut Ui, homes: &[nexus_galaxy::RareHome], origin: Option<[f64; 3]>, rows: Option<f32>) -> Option<RowAction> {
    const TABLE: &str = HOMES_TABLE;
    let w = columns_width(ui, rows);
    // Distance, price, stock, reported: fixed; the good and the station share the rest. Narrow (a 1000-pt window),
    // Stock goes into the price's tooltip and the figures take narrower columns.
    let wide = w >= 760.0;
    let (price_w, reported_w) = if wide { (104.0, 120.0) } else { (88.0, 104.0) };
    let fixed = 84.0 + price_w + reported_w + if wide { 80.0 + COL_GAP * 5.0 } else { COL_GAP * 4.0 };
    let flex = (w - fixed).max(0.0);
    let good_w = (flex * 0.42).max(110.0);
    let station_w = (flex - good_w).max(120.0);
    let mut sort = TableSort::load(ui, TABLE);
    let mut action = None;
    widgets::table(ui, &format!("{TABLE}/{}", if wide { "wide" } else { "narrow" }), |t| {
        let mut t = rows_scroll(t, rows).column(Column::exact(good_w)).column(Column::exact(station_w)).column(Column::exact(84.0)).column(Column::exact(price_w));
        if wide {
            t = t.column(Column::exact(80.0));
        }
        let t = t.column(Column::exact(reported_w));
        let t = t.header(HEAD_H, |mut h| {
            h.col(|ui| widgets::th_sort(ui, "Rare good", 0, &mut sort, TABLE, false));
            h.col(|ui| widgets::th_sort(ui, "Home station", 1, &mut sort, TABLE, false));
            h.col(|ui| widgets::right(ui, |ui| widgets::th_sort(ui, "Distance", 2, &mut sort, TABLE, false)));
            h.col(|ui| widgets::right(ui, |ui| widgets::th_sort(ui, "Buy for, Cr", 3, &mut sort, TABLE, false)));
            if wide {
                h.col(|ui| widgets::right(ui, |ui| widgets::th_sort(ui, "Stock", 4, &mut sort, TABLE, true)));
            }
            h.col(|ui| widgets::th_sort(ui, "Reported", 5, &mut sort, TABLE, true));
        });
        let away: Vec<Option<f64>> = homes.iter().map(|h| home_away(h, origin)).collect();
        let order = homes_order(homes, &away, sort);
        t.body(|body| {
            body.rows(ROW_H, order.len(), |mut row| {
                let h = &homes[order[row.index()]];
                row.col(|ui| {
                    if let Some(open) = commodity_cell(ui, &h.name, true) {
                        action = Some(open);
                    }
                });
                row.col(|ui| match &h.station {
                    Some(s) => {
                        let place = Place {
                            name: &s.name,
                            system: &s.system,
                            carrier: s.is_carrier,
                            planetary: s.is_planetary,
                            settlement: s.is_odyssey_settlement,
                            dist_ls: s.dist_ls,
                            pad: s.max_pad,
                            ..Default::default()
                        };
                        if place.show(ui) {
                            action = Some(RowAction::Station(s.market_id));
                        }
                    }
                    None => {
                        let tip = match h.market_id {
                            Some(id) => format!("FDevIDs' list of rare goods names its home market ({id}), but this database has no station by that id yet: it arrives when a commander who shares data docks there, or with the Spansh import (Database & feed)."),
                            None => "FDevIDs' list of rare goods names no home market for it.".to_string(),
                        };
                        ui.label(role::SECONDARY.with_color(pal::DIM).text("Station not in the database")).on_hover_text(tip);
                    }
                });
                row.col(|ui| distance_cell(ui, home_away(h, origin), h.station.as_ref().and_then(|s| s.dist_ls)));
                let stock_tip = |r: &nexus_galaxy::MarketRow| {
                    if r.stock > 0 {
                        format!("{} in stock at the last report: the game doesn't say how many it allocates you", group(r.stock))
                    } else {
                        "Sold out at the last report".to_string()
                    }
                };
                row.col(|ui| {
                    widgets::right(ui, |ui| match &h.row {
                        Some(r) if r.buy > 0 => {
                            let avg = if r.mean > 0 { format!("Galactic average {}", cr(r.mean)) } else { "No galactic average reported".to_string() };
                            let tip = if wide { avg } else { format!("{}\n{avg}", stock_tip(r)) };
                            ui.label(FIGURE.text(group(r.buy))).on_hover_text(tip);
                        }
                        Some(_) => {
                            ui.label(NUM_DIM.text("—")).on_hover_text("Not on sale at the last report");
                        }
                        None => {}
                    });
                });
                if wide {
                    row.col(|ui| {
                        if let Some(r) = &h.row {
                            widgets::right(ui, |ui| ui.label(NUM_DIM.text(group(r.stock)))).on_hover_text(stock_tip(r));
                        }
                    });
                }
                row.col(|ui| match &h.row {
                    Some(r) => {
                        widgets::freshness(ui, age_secs(r.updated_unix));
                    }
                    None => {
                        let tip = if h.station.is_some() {
                            "No price for it at this station has reached the database: it arrives when a commander who shares data opens the market, or when you do."
                        } else {
                            "Nothing is known of its home station yet."
                        };
                        ui.label(role::SECONDARY.with_color(pal::DIM).text("No report")).on_hover_text(tip);
                    }
                });
            });
        });
    });
    action
}

enum PickAction {
    None,
    Close,
    Open(u64),
    Pin(Pin),
}

/// "all" / "squadronfriends" / ... as words (Spansh writes "Squadron Friends").
fn carrier_access(a: &str) -> &str {
    match access_key(a).as_str() {
        "all" => "everyone",
        "none" => "nobody but the owner",
        "friends" => "friends only",
        "squadron" => "squadron only",
        "squadronfriends" => "squadron and friends",
        _ => a,
    }
}

/// A docking access value in the journal's spelling: lower case, no spaces.
fn access_key(a: &str) -> String {
    a.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_ascii_lowercase()
}

/// A fleet carrier's docking access as a small badge, as a name cell's tag says it ([`access_tag`]). The tooltip has it
/// in words, and says it's as last reported.
pub(crate) fn access_badge(ui: &mut Ui, access: Option<&str>) -> egui::Response {
    let (text, col) = access_tag(access);
    badge(ui, text, col).on_hover_text(access_tip(access))
}

/// A carrier's docking access as its tag says it (`Market.dc.html`): Open in `GOOD`, Squadron (and friends) in `GOLD`,
/// Friends in `WARN`, Owner only in `BAD`, and Docking unknown, neutral, when it was never reported.
pub(crate) fn access_tag(access: Option<&str>) -> (&'static str, Color32) {
    match access.map(access_key).as_deref() {
        Some("all") => ("Open", pal::GOOD),
        Some("none") => ("Owner only", pal::BAD),
        Some("friends") => ("Friends", pal::WARN),
        Some("squadron") => ("Squadron", pal::GOLD),
        Some("squadronfriends") => ("Squadron, friends", pal::GOLD),
        Some(_) | None => ("Docking unknown", pal::TEXT),
    }
}

/// "4.6 ly" under 10 ly, "204 ly" and "17,272 ly" from there: how far, as a table's Distance column says it.
fn ly(d: f64) -> String {
    if d < 10.0 { format!("{d:.1} ly") } else { format!("{} ly", group(d.round() as i64)) }
}

/// A table's Distance cell: how far in light years, right-aligned, and how far the station is from its arrival star
/// under it (12 pt `DIM`) when that's known.
fn distance_cell(ui: &mut Ui, ly_away: Option<f64>, dist_ls: Option<f64>) {
    let Some(d) = ly_away else { return };
    let ls = dist_ls.map(|ls| format!("{} ls", group(ls.round() as i64)));
    stacked_right(ui, &ly(d), NUM, ls.as_deref(), "From the arrival star");
}

/// Two lines against a cell's right edge: `top` in `look` (`NUM`, or `FIGURE` for what the row is about), and `under`
/// it in 12 pt `DIM` with `tip` (empty for none). Returns the whole cell's response, for a tooltip of its own.
fn stacked_right(ui: &mut Ui, top: &str, look: Role, under: Option<&str>, tip: &str) -> egui::Response {
    let top = one_line(ui, top, look, f32::INFINITY);
    let under = under.map(|u| one_line(ui, u, FOOT.tabular(), f32::INFINITY));
    let h = top.size().y + under.as_ref().map_or(0.0, |g| g.size().y);
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), h), egui::Sense::hover());
    let p = ui.painter().clone();
    p.galley(egui::pos2(rect.right() - top.size().x, rect.top()), top, look.color);
    if let Some(g) = under {
        let at = egui::Rect::from_min_size(egui::pos2(rect.right() - g.size().x, rect.bottom() - g.size().y), g.size());
        p.galley(at.min, g, pal::DIM);
        if !tip.is_empty() {
            ui.interact(at, ui.next_auto_id().with("under"), egui::Sense::hover()).on_hover_text(tip);
        }
    }
    resp
}

/// The picked market's card, beside the commodity page's table or under it (`Market.dc.html`'s detail): the station
/// with its system and a copy button, what it is and how far, this commodity's prices there (with how long a carrier's
/// order has stood), its price history, and a way to pin it and to its whole market.
fn pick_card(ui: &mut Ui, d: &PickDetail, (symbol, name): (&str, &str), origin: Option<[f64; 3]>, prefs: &MarketPrefs, prefer_sell: bool) -> PickAction {
    let Some(m) = &d.market else {
        ui.label(role::SECONDARY.text("This market is no longer in the database."));
        return PickAction::Close;
    };
    let st = &m.station;
    let row = m.items.iter().find(|r| r.symbol == symbol);
    let mut action = PickAction::None;
    let card_dump = widgets::card_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());
        // The station over its system, the close button at the right.
        ui.horizontal_top(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                if widgets::icon_button(ui, icon::X, "Close").clicked() {
                    action = PickAction::Close;
                }
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.x = space::S12;
                    let place = Place { name: &st.name, system: &st.system, carrier: st.is_carrier, planetary: st.is_planetary, settlement: st.is_odyssey_settlement, ..Default::default() };
                    widgets::icon_tile(ui, place.icon(), 36.0, pal::TEXT);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing = egui::vec2(space::S8, 2.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.add(egui::Label::new(role::PANEL_TITLE.text(&st.name)).wrap());
                            if st.is_carrier {
                                access_badge(ui, st.carrier_docking_access.as_deref());
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 2.0;
                            ui.label(role::SECONDARY.text(&st.system));
                            widgets::copy_icon(ui, &st.system);
                        });
                    });
                });
            });
        });
        widgets::block_gap(ui);
        let mut facts: Vec<(&str, RichText)> = Vec::new();
        if let Some(t) = &st.station_type {
            facts.push(("Type", RichText::new(t)));
        }
        if let Some(p) = st.max_pad {
            facts.push(("Largest pad", RichText::new(p.to_string())));
        }
        if let Some(ls) = st.dist_ls {
            facts.push(("From the star", RichText::new(format!("{} ls", group(ls.round() as i64)))));
        }
        if let (Some(o), Some(pos)) = (origin, st.pos) {
            let d = ((o[0] - pos[0]).powi(2) + (o[1] - pos[1]).powi(2) + (o[2] - pos[2]).powi(2)).sqrt();
            facts.push(("From you", RichText::new(format!("{d:.1} ly"))));
        }
        if st.is_carrier {
            let who = st.carrier_docking_access.as_deref().map(carrier_access).unwrap_or("unknown");
            facts.push(("Docking", RichText::new(who.to_string())));
        }
        if !facts.is_empty() {
            widgets::facts(ui, facts);
        }
        widgets::divider(ui);
        match row {
            Some(r) => {
                ui.label(role::CARD_TITLE.text(name));
                ui.add_space(space::S4);
                let mut rows: Vec<(&str, RichText)> = Vec::new();
                if r.buy > 0 && r.stock > 0 {
                    rows.push(("Sells for", RichText::new(cr(r.buy))));
                    rows.push(("In stock", RichText::new(group(r.stock))));
                }
                if r.sell > 0 && r.demand > 0 {
                    rows.push(("Buys for", RichText::new(cr(r.sell))));
                    rows.push(("Wanted", RichText::new(group(r.demand))));
                }
                let (when, _) = age(r.updated_unix);
                rows.push(("Updated", RichText::new(format!("{when} ago"))));
                rows.push(("Goods on this market", RichText::new(group(m.items.len() as i64))));
                widgets::kv_list(ui, rows);
                // A carrier's order: how long it has stood at this price, as far as the price history tells.
                if st.is_carrier {
                    let stood = [(r.buy > 0 && r.stock > 0, d.since.and_then(|s| s.buy), true), (r.sell > 0 && r.demand > 0, d.since.and_then(|s| s.sell), false)];
                    for (on, s, selling) in stood {
                        if let Some(s) = s.filter(|_| on) {
                            ui.add_space(space::S4);
                            ui.add(egui::Label::new(role::SECONDARY.paragraph(stood_words(s, selling, r.updated_unix))).wrap());
                        }
                    }
                }
            }
            None => {
                ui.add(egui::Label::new(role::SECONDARY.paragraph(format!("Its latest market no longer lists {name}."))).wrap());
            }
        }
        widgets::divider(ui);
        history_plot(ui, st.market_id, &d.history, row.map(|r| r.updated_unix));
        widgets::block_gap(ui);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = space::S12;
            if let Some(r) = row {
                let (buys, sells) = (r.sell > 0 && r.demand > 0, r.buy > 0 && r.stock > 0);
                if buys || sells {
                    let sell_here = if buys && sells { prefer_sell } else { buys };
                    let pinned = prefs.is_pinned(st.market_id, symbol, sell_here);
                    let label = if pinned { format!("{} Pinned", icon::PUSH_PIN) } else { format!("{} Pin", icon::PUSH_PIN) };
                    let full = !pinned && prefs.pins_full();
                    let tip = if full { pins_full_tip() } else { "Keep it on top of the Market page with its latest price; the run planner fills it".to_string() };
                    if ui.add_enabled_ui(!full, |ui| widgets::button(ui, &label)).inner.on_hover_text(&tip).on_disabled_hover_text(&tip).clicked() {
                        let (price, qty) = if sell_here { (r.sell, r.demand) } else { (r.buy, r.stock) };
                        action = PickAction::Pin(Pin {
                            market_id: st.market_id,
                            station: st.name.clone(),
                            system: st.system.clone(),
                            carrier: st.is_carrier,
                            symbol: symbol.to_string(),
                            name: name.to_string(),
                            sell_here,
                            price,
                            qty,
                            ..Default::default()
                        });
                    }
                }
            }
            if widgets::link(ui, "Whole market").on_hover_text("Everything this station buys and sells").clicked() {
                action = PickAction::Open(st.market_id);
            }
        });
    });
    crate::layout_dump::mark(ui, "card_raw", card_dump.response.rect);
    action
}

/// How long a carrier's order has stood at its price, in words: what it sells for (`selling`) or what it pays, up to
/// its latest report (`last`), the newest anyone sent: nothing is known after it. The price history is all there is
/// to go by: neither the game nor the live feed says when an order was set up, only what a market listed each time
/// it was reported.
fn stood_words(s: Stood, selling: bool, last: i64) -> String {
    let when = |t: i64| nexus_journal::Timestamp(t).to_local_string("%d %b %H:%M");
    let reports = |from: i64| format!("in every report from {} to the latest, {} ({})", when(from), when(last), span(last - from));
    // The report before: what it had on this side (a buy order may have been a sale before, or the other way round).
    let had = |previous: i64| match previous {
        0 if selling => "had none for sale".to_string(),
        0 => "had no buy order for it".to_string(),
        p => format!("had {}", cr(p)),
    };
    let new = if selling { "For sale" } else { "Wanted" };
    match s {
        Stood::Since { since, before, previous } if since < last => {
            let head = if previous == 0 { format!("{new} at this price") } else { "Price unchanged".to_string() };
            format!("{head} {}. The report before, {}, {}.", reports(since), when(before), had(previous))
        }
        Stood::Since { before, previous, .. } => {
            let head = if previous == 0 { format!("{new} since the latest report") } else { "Price changed in the latest report".to_string() };
            format!("{head}, {}. The report before, {}, {}.", when(last), when(before), had(previous))
        }
        Stood::AtLeast { since } if since < last => format!(
            "Price unchanged {}. Elite Nexus can't see further back: it keeps 30 days of price changes, from the first report of this market it received.",
            reports(since)
        ),
        Stood::AtLeast { .. } => format!("Only the latest report, {}, is on record for this price: how long it stood before that isn't known.", when(last)),
        Stood::Unknown => "How long this price has stood isn't known: Elite Nexus follows this market's prices from its next report.".to_string(),
    }
}

/// The price changes a history holds: the points whose prices differ from the point before (the history keeps a
/// report just before each change as well as the one at it, so its points are about twice its changes).
fn price_changes(pts: &[PricePoint]) -> usize {
    pts.windows(2).filter(|w| (w[0].buy, w[0].sell) != (w[1].buy, w[1].sell)).count()
}

/// This commodity's recorded prices at one market, up to its latest report (`latest`, unix seconds), with the
/// changes in a table. Each price holds until the next point, so the lines step: the history keeps a report just
/// before each change and one at it, and nothing says when between them the price changed.
fn history_plot(ui: &mut Ui, market_id: u64, pts: &[PricePoint], latest: Option<i64>) {
    use crate::charts;
    use nexus_journal::time::LocalDays;
    use nexus_journal::Timestamp;
    let (buys, sells) = (pts.iter().filter(|p| p.buy > 0).count(), pts.iter().filter(|p| p.sell > 0).count());
    if buys < 2 && sells < 2 {
        ui.label(role::CARD_TITLE.text("Price history"));
        ui.add(egui::Label::new(role::SECONDARY.paragraph("No price changes recorded here yet. History builds up from the live feed and your own visits: each price change is kept for 30 days.")).wrap());
        return;
    }
    let mut table = false;
    ui.horizontal(|ui| {
        let n = price_changes(pts);
        ui.label(role::CARD_TITLE.text(format!("Price history · {n} change{}", if n == 1 { "" } else { "s" })));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| table = charts::table_view(ui, "market-price-history"));
    });
    let price = |v: i64| if v > 0 { cr(v) } else { "none".to_string() };
    if table {
        // Newest first.
        let row = |i: usize| {
            let p = &pts[pts.len() - 1 - i];
            vec![Timestamp(p.ts_unix).to_local_string("%d %b %H:%M"), price(p.buy), price(p.sell)]
        };
        charts::table(ui, ("market-price-history", market_id), &["Reported", "Sells for", "Buys for"], pts.len(), &row, 150.0);
        return;
    }
    // Along the commander's calendar days: whole numbers are local midnights.
    let mut calendar = LocalDays::default();
    let last = latest.unwrap_or_default().max(pts.last().map_or(0, |p| p.ts_unix));
    let end = calendar.at(Timestamp(last));
    // A price holds until the next point; a point without one (the market didn't trade it that way) breaks the line.
    let mut steps = |side: fn(&PricePoint) -> i64| -> Vec<[f64; 2]> {
        let mut out: Vec<[f64; 2]> = Vec::new();
        for p in pts {
            let (x, v) = (calendar.at(Timestamp(p.ts_unix)), side(p));
            if let Some(held) = out.last().map(|q| q[1]) {
                out.push([x, held]);
            }
            out.push([x, if v > 0 { v as f64 } else { f64::NAN }]);
        }
        if let Some(held) = out.last().map(|q| q[1]) {
            out.push([end, held]);
        }
        out
    };
    let (sold, bought) = (steps(|p| p.buy), steps(|p| p.sell));
    let ends = |pts: &[[f64; 2]]| pts.iter().rev().find(|q| q[1].is_finite()).map(|q| cr(q[1] as i64));
    let series = [
        charts::Series { name: "Sells for".into(), color: 0, last: ends(&sold), points: sold },
        charts::Series { name: "Buys for".into(), color: 1, last: ends(&bought), points: bought },
    ];
    // The crosshair snaps to the end of each day, and to the latest report on its day.
    let start = calendar.at(Timestamp(pts.first().map_or(last, |p| p.ts_unix)));
    let (first_day, last_day) = (start.floor() as i64, calendar.day(Timestamp(last)));
    let days: Vec<i64> = (first_day..=last_day.max(first_day)).collect();
    let snaps: Vec<f64> = days.iter().map(|d| if *d == last_day { end } else { (d + 1) as f64 }).collect();
    let label = |i: usize| LocalDays::label(days[i], "%d %b");
    let tip = |i: usize, v: &[Option<f64>]| {
        let title = if days[i] == last_day { format!("Latest report, {}", Timestamp(last).to_local_string("%d %b %H:%M")) } else { format!("{}, end of day", LocalDays::label(days[i], "%d %b")) };
        (title, series.iter().zip(v).map(|(s, v)| v.map_or(String::new(), |v| format!("{} {}", s.name, cr(v as i64)))).collect())
    };
    charts::legend(ui, &[(0, "Sells for"), (1, "Buys for")], charts::Mark::Line);
    ui.add_space(4.0);
    // Whole credits up the side: a trade turns on a few dozen, which "12 k" on every tick hid.
    let money = |v: f64| nexus_data::names::group_digits(v.round() as i64);
    let y = charts::Y { log: false, unit: 1.0, reach: None, label: &money };
    charts::line(ui, ("market-price-history", market_id), &charts::Line { series: &series, x: (start, end), snaps: &snaps, label: &label, tip: &tip, y, height: 150.0, pinned: None });
}

/// Most results an abnormal-prices scan lists: those worth the most for one hold.
const ABN_LIMIT: usize = 200;
/// The Abnormal prices table: its name for its sort, and the widths it lays out its columns for. From `ABN_WIDE` the
/// canvas's nine columns at the canvas's widths; from `ABN_NINE` nine at narrower ones; below that seven, the average
/// and the demand going into the multiple's tooltip.
const ABN_TABLE: &str = "abnormal";
const ABN_WIDE: f32 = 1122.0;
const ABN_NINE: f32 = 1052.0;

/// Abnormal prices (`Market.dc.html`): anything a station pays far above the galactic average, or sells far below it,
/// across the whole database (or within a radius). The scan re-runs whenever a filter changes. `height`: the body's,
/// for [`with_notes`].
fn abnormal_tab(ui: &mut Ui, gs: &GameState, db: &GalaxyDb, st: &mut MarketUi, height: f32, top: f32) -> Option<Nav> {
    let origin = gs.location.star_pos;
    let cargo = gs.fleet.current().map(|s| i64::from(s.cargo_capacity.max(1))).unwrap_or(100);
    let p = &mut st.prefs;
    let mut refresh = false;
    widgets::filter_card(ui, |f| {
        f.field("Stations and carriers", "", |ui| {
            widgets::segmented(ui, &mut p.abn_mode, &[(TradeMode::SellToStation, "Paying far above average"), (TradeMode::BuyFromStation, "Selling far below average")]);
        });
        f.field("At least", "How far from the galactic average: at 2×, a station pays twice the average, or sells for half of it.", |ui| {
            let ratios: &[(u32, &str)] = &[(150, "1.5×"), (200, "2×"), (300, "3×"), (500, "5×"), (1000, "10×")];
            let mut r = (p.abn_ratio * 100.0).round() as u32;
            if widgets::segmented(ui, &mut r, ratios) {
                p.abn_ratio = f64::from(r) / 100.0;
            }
        });
        f.field("Where", "", |ui| {
            let scopes: &[(u32, &str)] = &[(0, "Whole galaxy"), (100, "Within 100 ly"), (500, "Within 500 ly")];
            let mut scope = p.abn_radius.map_or(0, |d| d as u32);
            if widgets::segmented(ui, &mut scope, scopes) {
                p.abn_radius = (scope > 0).then_some(f64::from(scope));
            }
        });
        f.field("Prices no older than", "Leaves out prices reported longer ago than this, up to 30 days.", |ui| {
            widgets::number_field(ui, &mut p.abn_age_h, 1.0..=720.0, Steps::Through(HOURS), 0, " h");
        });
        f.field("Landing pad", PAD_TIP, |ui| {
            if pad_picker(ui, &mut p.min_pad) {
                p.pad_auto = false;
            }
        });
        f.field("Include", "Fleet carriers' orders: their owners set the prices, and they move.", |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = space::S8;
                carrier_chips(ui, &mut p.abn_carriers, &mut p.abn_restricted_carriers);
            });
        });
        f.action(|ui| refresh = widgets::icon_action(ui, icon::ARROW_CLOCKWISE, "Scan again with the latest prices").clicked());
    });
    if refresh {
        st.abn_key = None;
    }
    price_index_banner(ui, db);
    let p = &st.prefs;
    let own = finder::own_carriers(gs);
    let key = abn_key(p, gs.location.system_address, cargo, own);
    // A distance needs to know where you are; the whole galaxy doesn't.
    let placed = p.abn_radius.is_none() || origin.is_some();
    if st.abn_key != Some(key) && !st.abn.busy() && placed {
        st.abn_key = Some(key);
        let q = DealQuery {
            mode: p.abn_mode,
            origin,
            max_distance_ly: p.abn_radius,
            min_ratio: p.abn_ratio,
            min_pad: p.min_pad,
            include_carriers: p.abn_carriers,
            include_restricted_carriers: p.abn_restricted_carriers,
            own_carriers: own,
            max_age_hours: Some(p.abn_age_h),
            cargo_capacity: cargo,
            limit: ABN_LIMIT,
        };
        let db = db.clone();
        st.abn.run(ui.ctx(), move || db.price_deals(&q).map_err(|e| e.to_string()));
    }
    let sell = p.abn_mode == TradeMode::SellToStation;
    let busy = st.abn.busy();
    let found = matches!(st.abn.last, Some(Ok(_)));
    let deals: &[Deal] = match &st.abn.last {
        Some(Ok(d)) if placed => d,
        _ => &[],
    };
    let mut what = match p.abn_mode {
        TradeMode::SellToStation => "Stations and carriers buying a commodity for far more than its galactic average: sell there. Click a commodity for where to buy it, or a station for its whole market.".to_string(),
        TradeMode::BuyFromStation => "Stations and carriers selling a commodity for far less than its galactic average: buy there. Click a commodity for where to sell it, or a station for its whole market.".to_string(),
    };
    // The scan's own order, until a heading sorts the table: what the price is worth to one hold.
    let capped = deals.len() >= ABN_LIMIT;
    let gain = if sell { "earns over" } else { "saves on" };
    // A cap is a fact about this result: it stays when the explanation is closed.
    let mut fact = String::new();
    if TableSort::load(ui, ABN_TABLE).column.is_none() && !deals.is_empty() {
        what.push_str(&format!(" Best first, by what one hold of {cargo} t {gain} the average."));
        if capped {
            fact = format!("The best {ABN_LIMIT} are listed.");
        }
    } else if capped {
        fact = format!("The best {ABN_LIMIT} for one hold of {cargo} t are listed.");
    }
    let count = if found && placed && !busy { took_text(deals.len(), st.abn.took) } else { String::new() };
    let scanning = match p.abn_radius {
        Some(r) => format!("Scanning the markets within {r:.0} ly"),
        None => "Scanning every market".to_string(),
    };
    widgets::results_note(ui, "market.abnormal", &what, &fact, &count);
    if let Some(Err(e)) = &st.abn.last {
        widgets::banner(ui, widgets::Tone::Danger, "The scan failed", e);
    }
    let mut note = String::new();
    if p.abn_carriers {
        note.push_str("Fleet carrier owners set their own prices and can change them at any time, and a carrier marked Docking unknown may not let you land.");
    }
    if origin.is_some() && !gs.location.system.is_empty() {
        if !note.is_empty() {
            note.push(' ');
        }
        note.push_str(&format!("Distances are from {}.", gs.location.system));
    }
    let notes: Vec<String> = (!note.is_empty()).then_some(note).into_iter().collect();
    let (mut nav, mut pin) = (None, None);
    with_notes(ui, height, top, "abnormal", &notes, |ui, room| {
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = space::S8;
            let top = ui.cursor().top();
            widgets::loading(ui, busy, &scanning, "", |ui| {
                let room = room.map(|r| r - (ui.cursor().top() - top));
                let (n, x) = table_card(ui, room, true, |ui, rows| {
                    let out = abnormal_table(ui, deals, sell, rows, p);
                    if !placed {
                        table_empty(ui, icon::MAP_PIN, "Position unknown", "Elite Nexus doesn't know where you are yet, so it can't search within a distance. Jump or relog once, or choose Whole galaxy.");
                    } else if deals.is_empty() && found && !busy {
                        table_empty(ui, icon::MAGNIFYING_GLASS, "No prices match", &abnormal_hint(p));
                    }
                    out
                });
                (nav, pin) = (n, x);
            });
        });
    });
    if let Some(x) = pin {
        st.prefs.toggle_pin(x);
    }
    nav
}

/// What the Abnormal prices filters could let in when nothing matches (`Market.dc.html`'s empty state).
fn abnormal_hint(p: &MarketPrefs) -> String {
    let mut ways = Vec::new();
    if p.abn_radius.is_some() {
        ways.push("widen Where");
    }
    if p.abn_ratio > 1.5 {
        ways.push("lower the multiple");
    }
    if p.abn_age_h < 720.0 {
        ways.push("allow older prices");
    }
    if !p.abn_carriers {
        ways.push("include fleet carriers");
    } else if !p.abn_restricted_carriers {
        ways.push("include restricted fleet carriers");
    }
    if pad_rank(p.min_pad) > 1 {
        ways.push("choose a smaller landing pad");
    }
    let ways = match ways.as_slice() {
        [] => return "No price in the database is that far from its galactic average right now.".to_string(),
        [one] => (*one).to_string(),
        [rest @ .., last] => format!("{} or {last}", rest.join(", ")),
    };
    let mut c = ways.chars();
    c.next().map_or_else(String::new, |f| format!("{}{}.", f.to_uppercase(), c.as_str()))
}

/// The Abnormal prices table (`Market.dc.html`): the canvas's nine columns where they fit, else seven, the average and
/// the demand going into the multiple's tooltip. Its rows scroll in `rows` (all of them shown when `None`). Returns
/// where a click leads, and a pin to toggle.
fn abnormal_table(ui: &mut Ui, deals: &[Deal], sell: bool, rows: Option<f32>, prefs: &MarketPrefs) -> (Option<Nav>, Option<Pin>) {
    const TABLE: &str = ABN_TABLE;
    let mut sort = TableSort::load(ui, TABLE);
    let w = columns_width(ui, rows);
    let wide = w >= ABN_NINE;
    // Narrower than the canvas's fixed columns, they still hold "19,457,200", "100.0×" and "41 min ago".
    let (pay_w, avg_w, ratio_w, qty_w, dist_w, upd_w) = if w >= ABN_WIDE { (120.0, 104.0, 128.0, 80.0, 84.0, 108.0) } else { (104.0, 96.0, 110.0, 72.0, 76.0, 96.0) };
    let (fixed, cols) = if wide { (32.0 + pay_w + avg_w + ratio_w + qty_w + dist_w + upd_w, 9.0) } else { (32.0 + pay_w + ratio_w + dist_w + upd_w, 7.0) };
    let flex = (w - fixed - COL_GAP * (cols - 1.0)).max(0.0);
    // Commodity and station share the rest, 1.25 to 2 as the canvas; with seven columns a little more goes to the
    // station, whose callsign and docking tag must both fit.
    let name_w = (flex * if wide { 1.25 / 3.25 } else { 0.36 }).max(120.0);
    let station_w = (flex - name_w).max(150.0);
    let side = if sell { Side::Sell } else { Side::Buy };
    let order = sort.order(deals, |a, b, c| match c {
        0 => cmp_text(&a.commodity_name, &b.commodity_name),
        1 => a.price.cmp(&b.price),
        2 => a.average.cmp(&b.average),
        3 => a.ratio.total_cmp(&b.ratio),
        4 => a.quantity.cmp(&b.quantity),
        5 => cmp_text(&a.station, &b.station),
        6 => cmp_opt(a.distance_ly, b.distance_ly),
        _ => a.updated_unix.cmp(&b.updated_unix),
    });
    let (mut nav, mut pin) = (None, None);
    widgets::table(ui, if wide { "abnormal/nine" } else { "abnormal/seven" }, |t| {
        let mut t = rows_scroll(t.sense(egui::Sense::click()), rows).column(Column::exact(32.0)).column(Column::exact(name_w)).column(Column::exact(pay_w));
        if wide {
            t = t.column(Column::exact(avg_w));
        }
        t = t.column(Column::exact(ratio_w));
        if wide {
            t = t.column(Column::exact(qty_w));
        }
        t.column(Column::exact(station_w))
            .column(Column::exact(dist_w))
            .column(Column::exact(upd_w))
            .header(HEAD_H, |mut h| {
                h.col(|_| {});
                h.col(|ui| widgets::th_sort(ui, "Commodity", 0, &mut sort, TABLE, false));
                h.col(|ui| widgets::right(ui, |ui| widgets::th_sort(ui, if sell { "They pay, Cr" } else { "They sell for, Cr" }, 1, &mut sort, TABLE, sell)));
                if wide {
                    h.col(|ui| widgets::right(ui, |ui| widgets::th_sort(ui, "Average, Cr", 2, &mut sort, TABLE, true)));
                }
                let (_, x) = h.col(|ui| widgets::right(ui, |ui| widgets::th_sort(ui, "× average", 3, &mut sort, TABLE, true)));
                x.on_hover_text(RATIO_TIP);
                if wide {
                    h.col(|ui| widgets::right(ui, |ui| widgets::th_sort(ui, if sell { "Demand" } else { "Stock" }, 4, &mut sort, TABLE, true)));
                }
                h.col(|ui| widgets::th_sort(ui, "Station", 5, &mut sort, TABLE, false));
                h.col(|ui| widgets::right(ui, |ui| widgets::th_sort(ui, "Distance", 6, &mut sort, TABLE, false)));
                h.col(|ui| widgets::th_sort(ui, "Updated", 7, &mut sort, TABLE, true));
            })
            .body(|body| {
                body.rows(ROW_H, deals.len(), |mut row| {
                    let d = &deals[order[row.index()]];
                    row.col(|ui| {
                        if pin_button(ui, prefs.is_pinned(d.market_id, &d.commodity, sell), prefs.pins_full()) {
                            pin = Some(Pin {
                                market_id: d.market_id,
                                station: d.station.clone(),
                                system: d.system.clone(),
                                carrier: d.is_carrier,
                                symbol: d.commodity.clone(),
                                name: d.commodity_name.clone(),
                                sell_here: sell,
                                price: d.price,
                                qty: d.quantity,
                                ..Default::default()
                            });
                        }
                    });
                    row.col(|ui| {
                        let tip = if sell { "Where to buy it, where else to sell it, latest prices" } else { "Where to sell it, where else to buy it, latest prices" };
                        if nav_label(ui, NAME.text(&d.commodity_name), tip) {
                            nav = Some(Nav::Commodity { name: d.commodity.clone(), side: Some(side) });
                        }
                    });
                    row.col(|ui| {
                        widgets::right(ui, |ui| ui.label(FIGURE.text(group(d.price))));
                    });
                    if wide {
                        row.col(|ui| {
                            widgets::right(ui, |ui| ui.label(NUM_DIM.text(group(d.average))));
                        });
                    }
                    row.col(|ui| {
                        let tip = format!("Galactic average {} · {} {}\n\n{RATIO_TIP}", cr(d.average), group(d.quantity), if sell { "wanted" } else { "in stock" });
                        widgets::right(ui, |ui| {
                            ui.spacing_mut().item_spacing.x = 10.0;
                            widgets::ratio_bar(ui, ratio_frac(d.ratio), pal::data::SERIES[0]).on_hover_text(&tip);
                            ui.label(FIGURE.text(format!("{:.1}×", d.ratio))).on_hover_text(&tip);
                        });
                    });
                    if wide {
                        row.col(|ui| {
                            widgets::right(ui, |ui| ui.label(NUM_DIM.text(group(d.quantity))));
                        });
                    }
                    row.col(|ui| {
                        let place = Place { name: &d.station, system: &d.system, carrier: d.is_carrier, access: d.carrier_access.as_deref(), ..Default::default() };
                        if place.show(ui) {
                            nav = Some(Nav::Station(d.market_id));
                        }
                    });
                    row.col(|ui| {
                        if let Some(x) = d.distance_ly {
                            widgets::right(ui, |ui| ui.label(NUM.text(format!("{} ly", group(x.round() as i64)))));
                        }
                    });
                    row.col(|ui| {
                        widgets::freshness(ui, age_secs(d.updated_unix));
                    });
                });
            });
    });
    (nav, pin)
}

// ---------------------------------------------------------------------------------------------
// Pins: entries kept on top of the page, priced from the latest data, checked on arrival
// ---------------------------------------------------------------------------------------------

/// Reloads the pinned markets when the pins change, on arrival in a system, and every half minute.
fn refresh_pins(ctx: &egui::Context, gs: &GameState, db: &GalaxyDb, st: &mut MarketUi) {
    let mut ids: Vec<u64> = st.prefs.pins.iter().map(|p| p.market_id).collect();
    ids.sort_unstable();
    ids.dedup();
    if ids.is_empty() {
        return;
    }
    let key = (ids.clone(), gs.location.last_arrival.0);
    let stale = st.pins_at.is_none_or(|t| t.elapsed() > std::time::Duration::from_secs(30));
    if (st.pins_key.as_ref() != Some(&key) || stale) && !st.pins_live.busy() {
        st.pins_key = Some(key);
        st.pins_at = Some(std::time::Instant::now());
        let db = db.clone();
        st.pins_live.run(ctx, move || {
            let mut out = FxHashMap::default();
            for id in ids {
                out.insert(id, db.station_market(id).map_err(|e| e.to_string())?);
            }
            Ok(out)
        });
    }
}

/// A pinned entry as its market stands now.
struct PinNow {
    system: String,
    pos: Option<[f64; 3]>,
    price: i64,
    qty: i64,
    updated: i64,
}

/// A pin as the database has it now (`None` while loading), `Some(None)` when its market no longer
/// lists it on that side.
fn pin_now(p: &Pin, live: Option<&FxHashMap<u64, Option<StationMarket>>>) -> Option<Option<PinNow>> {
    let m = live?.get(&p.market_id)?.as_ref();
    Some(m.and_then(|m| {
        let r = m.items.iter().find(|r| r.symbol == p.symbol)?;
        let (price, qty) = if p.sell_here { (r.sell, r.demand) } else { (r.buy, r.stock) };
        (price > 0 && qty > 0).then(|| PinNow { system: m.station.system.clone(), pos: m.station.pos, price, qty, updated: r.updated_unix })
    }))
}

/// The pins card's rows: a name over its system fits, and three show before the list scrolls.
const PIN_ROW_H: f32 = 40.0;
const PIN_ROWS: f32 = 3.0;

/// The pinned entries in a card on top of the tabs: each commodity with its latest price where it's pinned, the station
/// (with who may dock at a carrier) and its system, how far, and, in their system, whether a pinned fleet carrier is
/// really there. The title folds it away. Returns where a click leads.
fn pins_panel(ui: &mut Ui, gs: &GameState, st: &mut MarketUi) -> Option<Nav> {
    let n = st.prefs.pins.len();
    let open = st.prefs.pins_open;
    let listed = carriers_here(gs);
    let live = match &st.pins_live.last {
        Some(Ok(m)) => Some(m),
        _ => None,
    };
    let here = gs.location.star_pos;
    let (mut nav, mut remove, mut flip, mut fold, mut plan) = (None, None, None, false, false);
    let card_dump = egui::Frame::new()
        .fill(pal::CARD)
        .corner_radius(corner::CARD)
        .inner_margin(egui::Margin { left: space::S20 as i8, right: space::S20 as i8, top: space::S12 as i8, bottom: if open { 6 } else { space::S12 as i8 } })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = space::S8;
                let caret = if open { icon::CARET_DOWN } else { icon::CARET_RIGHT };
                let title = ui
                    .add(egui::Label::new(role::PANEL_TITLE.text(format!("{caret}  Pinned"))).selectable(false).sense(egui::Sense::click()))
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(if open { "Fold the pins away" } else { "Show the pins" });
                fold = title.clicked();
                badge(ui, &n.to_string(), pal::TEXT);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if st.tab != Tab::Plan {
                        plan = widgets::link(ui, "Plan a run")
                            .on_hover_text("Find where to buy what the pinned buyers want (and buyers for pinned sellers), and the order to fly it in")
                            .clicked();
                    }
                });
            });
            if !open {
                return;
            }
            ui.add_space(space::S8);
            ui.spacing_mut().item_spacing = egui::vec2(COL_GAP, 0.0);
            widgets::hairline(ui);
            let w = columns_width(ui, Some(PIN_ROW_H * PIN_ROWS));
            // Fixed columns: in the run, the price, how far, where it stands, unpin. Commodity and station share the rest.
            let fixed = 28.0 + 150.0 + 72.0 + 150.0 + 30.0;
            let flex = (w - fixed - COL_GAP * 6.0).max(0.0);
            let name_w = (flex * 0.36).max(110.0);
            let station_w = (flex - name_w).max(150.0);
            widgets::table(ui, "pins", |t| {
                rows_scroll(t.sense(egui::Sense::click()), Some(PIN_ROW_H * PIN_ROWS))
                    .column(Column::exact(28.0))
                    .column(Column::exact(name_w))
                    .column(Column::exact(150.0))
                    .column(Column::exact(station_w))
                    .column(Column::exact(72.0))
                    .column(Column::exact(150.0))
                    .column(Column::exact(30.0))
                    .body(|body| {
                        body.rows(PIN_ROW_H, n, |mut row| {
                            let i = row.index();
                            let p = &st.prefs.pins[i];
                            let now = pin_now(p, live);
                            row.col(|ui| {
                                let mut on = p.in_plan;
                                if ui.checkbox(&mut on, "").on_hover_text("Part of the run planner's run").changed() {
                                    flip = Some(i);
                                }
                            });
                            row.col(|ui| {
                                if nav_label(ui, NAME.text(&p.name), "Its page: where to buy, where to sell, latest prices") {
                                    nav = Some(Nav::Commodity { name: p.symbol.clone(), side: Some(if p.sell_here { Side::Sell } else { Side::Buy }) });
                                }
                            });
                            row.col(|ui| {
                                widgets::right(ui, |ui| match &now {
                                    Some(Some(x)) => {
                                        let what = if p.sell_here { "wanted" } else { "in stock" };
                                        let mut tip = format!("{} {what}", group(x.qty));
                                        if x.price != p.price {
                                            tip += &format!(" · {} when pinned", cr(p.price));
                                        }
                                        ui.label(FIGURE.text(cr(x.price))).on_hover_text(&tip);
                                        ui.label(role::SECONDARY.text(if p.sell_here { "pays" } else { "sells for" })).on_hover_text(&tip);
                                    }
                                    Some(None) => {
                                        ui.label(role::BODY.semibold().with_color(pal::BAD_TEXT).text(if p.sell_here { "No longer buys" } else { "Sold out" }))
                                            .on_hover_text(format!("Its latest market has no {} {} it. It was {} when pinned.", if p.sell_here { "demand for" } else { "stock of" }, p.name, cr(p.price)));
                                    }
                                    None => {
                                        ui.label(NUM_DIM.text(cr(p.price))).on_hover_text("The price when pinned (loading the latest)");
                                        ui.label(role::SECONDARY.text(if p.sell_here { "pays" } else { "sells for" }));
                                    }
                                });
                            });
                            let system = match &now {
                                Some(Some(x)) => x.system.clone(),
                                _ => p.system.clone(),
                            };
                            row.col(|ui| {
                                // Who may dock, once the pin's market has loaded.
                                let market = live.and_then(|l| l.get(&p.market_id)).and_then(|m| m.as_ref());
                                let place = Place {
                                    name: &p.station,
                                    system: &system,
                                    carrier: p.carrier,
                                    planetary: market.is_some_and(|m| m.station.is_planetary),
                                    settlement: market.is_some_and(|m| m.station.is_odyssey_settlement),
                                    access: market.and_then(|m| m.station.carrier_docking_access.as_deref()),
                                    dist_ls: market.and_then(|m| m.station.dist_ls),
                                    pad: market.and_then(|m| m.station.max_pad),
                                    ..Default::default()
                                };
                                if place.show(ui) {
                                    nav = Some(Nav::Station(p.market_id));
                                }
                            });
                            row.col(|ui| {
                                let pos = match &now {
                                    Some(Some(x)) => x.pos,
                                    _ => None,
                                };
                                if let Some(d) = here.zip(pos).map(|(a, b)| ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()) {
                                    widgets::right(ui, |ui| ui.label(NUM.text(format!("{} ly", group(d.round() as i64)))));
                                }
                            });
                            row.col(|ui| {
                                let in_system = system.eq_ignore_ascii_case(&gs.location.system);
                                let seen = p.carrier && presence(&listed, &p.station) == Presence::Here;
                                if p.carrier && (in_system || seen) {
                                    match presence(&listed, &p.station) {
                                        Presence::Here => {
                                            let tip = if in_system { "The game listed this carrier in this system since you arrived." } else { "The game listed it here since you arrived: it has moved here since its market was last reported." };
                                            widgets::status_dot(ui, pal::GOOD, "Here").on_hover_text(tip);
                                        }
                                        Presence::NotHere(k) => {
                                            widgets::status_dot(ui, pal::BAD, "Not here").on_hover_text(format!(
                                                "The game listed {k} fleet carriers in {} since you arrived, and not this one: it has probably jumped away. The database still places it here.",
                                                gs.location.system
                                            ));
                                        }
                                        Presence::Unknown => {
                                            widgets::status_dot(ui, pal::GRAY, "Not listed yet").on_hover_text(
                                                "The game lists the carriers of a system as they show up in your navigation panel: on arrival, or when you drop out of supercruise. None has been listed since you arrived.",
                                            );
                                        }
                                    }
                                } else if in_system {
                                    widgets::status_dot(ui, pal::GOOD, "In this system");
                                } else if let Some(Some(x)) = &now {
                                    widgets::freshness_about(ui, age_secs(x.updated), "When its market was last reported");
                                }
                            });
                            row.col(|ui| {
                                if widgets::icon_button(ui, icon::X, "Unpin").clicked() {
                                    remove = Some(i);
                                }
                            });
                        });
                    });
            });
        });
    crate::layout_dump::mark(ui, "card_raw", card_dump.response.rect);
    if fold {
        st.prefs.pins_open = !st.prefs.pins_open;
    }
    if plan {
        st.set_tab(Tab::Plan);
    }
    if let Some(i) = flip {
        st.prefs.pins[i].in_plan = !st.prefs.pins[i].in_plan;
    }
    if let Some(i) = remove {
        st.prefs.pins.remove(i);
    }
    nav
}

// ---------------------------------------------------------------------------------------------
// Run planner
// ---------------------------------------------------------------------------------------------

/// A stop of a Shopping trip or a run, as [`stops_table`] shows it.
struct StopRow<'a> {
    place: Place<'a>,
    market_id: u64,
    /// What to do there, a line each: what (in `TEXT`), then at what price (in `DIM`).
    lines: Vec<(String, String)>,
    /// How far from the stop before (or from you), over what from ([`stop_leg`]).
    leg: (String, Option<String>),
    pad: Option<char>,
    updated_unix: i64,
}

/// A Shopping trip's or a run's stops, in order (`Market.dc.html`'s table): the stop's number on a tile, the station's
/// name cell, what to do there (`what` heads the column), how far from the stop before, the pad and how old the prices
/// are. A row grows with its lines. Its rows scroll in `rows` (all of them shown when `None`). Returns the market whose
/// station was clicked.
fn stops_table(ui: &mut Ui, id: &str, what: &str, stops: &[StopRow], rows: Option<f32>) -> Option<u64> {
    let w = columns_width(ui, rows);
    let (leg_w, pad_w, upd_w) = (112.0, 44.0, 104.0);
    let flex = (w - 28.0 - leg_w - pad_w - upd_w - COL_GAP * 5.0).max(0.0);
    let station_w = (flex * 0.42).max(160.0);
    let what_w = (flex - station_w).max(160.0);
    let heights: Vec<f32> = stops.iter().map(|s| ROW_H.max(s.lines.len() as f32 * role::BODY.line + 2.0 * space::S12)).collect();
    let mut open = None;
    widgets::table(ui, id, |t| {
        rows_scroll(t, rows)
            .column(Column::exact(28.0))
            .column(Column::exact(station_w))
            .column(Column::exact(what_w))
            .column(Column::exact(leg_w))
            .column(Column::exact(pad_w))
            .column(Column::exact(upd_w))
            .header(HEAD_H, |mut h| {
                h.col(|_| {});
                h.col(|ui| widgets::th(ui, "Station"));
                h.col(|ui| widgets::th(ui, what));
                h.col(|ui| widgets::right(ui, |ui| widgets::th(ui, "Distance")));
                h.col(|ui| widgets::th(ui, "Pad"));
                h.col(|ui| widgets::th(ui, "Updated"));
            })
            .body(|body| {
                body.heterogeneous_rows(heights.into_iter(), |mut row| {
                    let i = row.index();
                    let s = &stops[i];
                    row.col(|ui| {
                        widgets::icon_tile(ui, &(i + 1).to_string(), 28.0, pal::TEXT).on_hover_text(format!("Stop {}", i + 1));
                    });
                    row.col(|ui| {
                        if s.place.show(ui) {
                            open = Some(s.market_id);
                        }
                    });
                    row.col(|ui| stop_lines(ui, &s.lines));
                    row.col(|ui| {
                        stacked_right(ui, &s.leg.0, NUM, s.leg.1.as_deref(), "");
                    });
                    row.col(|ui| {
                        match s.pad {
                            Some(p) => ui.label(NUM.text(p.to_string())),
                            None => ui.label(NUM_DIM.text("?")).on_hover_text("Its landing pads were never reported"),
                        };
                    });
                    row.col(|ui| {
                        if s.updated_unix > 0 {
                            widgets::freshness(ui, age_secs(s.updated_unix));
                        }
                    });
                });
            });
    });
    open
}

/// What to do at a stop, a line each, as one block in the middle of its cell: what in `TEXT`, then at what price in
/// `DIM`, cut short with "…" past the cell (the whole lines in its tooltip).
fn stop_lines(ui: &mut Ui, lines: &[(String, String)]) {
    let w = ui.available_width();
    let line = role::BODY.line;
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, line * lines.len() as f32), egui::Sense::hover());
    let p = ui.painter().clone();
    let mut cut = false;
    for (k, (what, detail)) in lines.iter().enumerate() {
        let mut job = egui::text::LayoutJob::default();
        job.append(what, 0.0, role::BODY.format());
        if !detail.is_empty() {
            job.append(&format!(" {detail}"), 0.0, role::BODY.with_color(pal::DIM).format());
        }
        job.wrap = egui::text::TextWrapping::truncate_at_width(w);
        let g = p.layout_job(job);
        cut |= g.elided;
        p.galley(egui::pos2(rect.left(), rect.top() + k as f32 * line), g, pal::TEXT);
    }
    if cut {
        resp.on_hover_text(lines.iter().map(|(a, b)| format!("{a} {b}")).collect::<Vec<_>>().join("\n"));
    }
}

/// The run planner's stops, for their table's id.
const PLAN_TABLE: &str = "plan-stops";

/// Plans a run from the pins (`Market.dc.html`'s anatomy): how far to look, how to pick sellers and what to include in a
/// card, with what the run fits; what the run is under it; its figures, what was left out and Follow in a card; the
/// stops in a table card; what the planner picked itself at the end. Where to buy what the pinned buyers want, where to
/// sell what the pinned sellers offer, what fits the hold and the credits, and the order to fly it in. `height` and
/// `top`: the body's, for [`with_notes`].
fn plan_tab(ui: &mut Ui, gs: &GameState, db: &GalaxyDb, st: &mut MarketUi, height: f32, top: f32) -> Option<Nav> {
    if st.prefs.pins.is_empty() {
        message_card(
            ui,
            icon::PUSH_PIN,
            "Pin the orders you want to fill",
            "Pin entries with the pin in front of a row (Find commodity, Abnormal prices, a station's market): places that buy what you'll sell, and, if you like, places to buy from. The planner finds a seller for every pinned buyer and a buyer for every pinned seller, fits your hold and credits, and orders the stops.",
        );
        return None;
    }
    let Some(origin) = gs.location.star_pos else {
        message_card(ui, icon::MAP_PIN, "Position unknown", "Jump or relog once so Elite Nexus knows where you are.");
        return None;
    };
    let pad = finder::ship_pad(gs);
    let capacity = gs.fleet.current().map(|s| i64::from(s.cargo_capacity)).unwrap_or(0);
    let cargo_used: i64 = gs.inventory.cargo.items.iter().map(|c| c.count).sum();
    let p = &mut st.prefs;
    let mut again = false;
    widgets::filter_card(ui, |f| {
        f.field("Sellers and buyers within", "Around each pinned order: sellers near a pinned buyer, buyers near a pinned seller.", |ui| {
            widgets::number_field(ui, &mut p.plan_radius, 5.0..=MAX_SEARCH_LY, Steps::Through(LY), 0, " ly");
        });
        f.field("Pick sellers by", "", |ui| {
            widgets::segmented(ui, &mut p.plan_cheapest, &[(false, "Shortest detour"), (true, "Cheapest price")]);
        });
        f.field(
            "Include",
            "What's aboard first: cargo you already carry fills a pinned buyer before anything is bought for it. Fleet carriers: the planner may pick them as sellers or buyers (pinned carriers always count).",
            |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = space::S8;
                    widgets::chip_toggle(ui, &mut p.plan_hold, "What's aboard first");
                    carrier_chips(ui, &mut p.plan_carriers, &mut p.plan_restricted_carriers);
                });
            },
        );
        f.field("For your ship", "The run fits this hold and these credits, at stations with this pad, with prices up to Find commodity's age limit.", |ui| {
            // No ship known: the run takes any pad, and says so.
            let pad = pad.map_or_else(|| "Any pad".to_string(), |p| format!("{p} pad"));
            value_label(ui, &format!("{pad} · {} t, {} t free · {}", capacity, (capacity - cargo_used).max(0), short_credits(gs.cmdr.credits)));
        });
        f.action(|ui| again = widgets::icon_action(ui, icon::ARROWS_CLOCKWISE, "Plan again with the latest prices and stock").clicked());
    });
    let orders: Vec<Order> =
        p.pins.iter().filter(|x| x.in_plan).map(|x| Order { market_id: x.market_id, symbol: x.symbol.clone(), name: x.name.clone(), sell_here: x.sell_here }).collect();
    if orders.is_empty() {
        message_card(ui, icon::PUSH_PIN, "No pin in the run", "Tick the pins the run should fill (the box in front of each).");
        return None;
    }
    let input = PlanInput {
        orders,
        origin,
        cargo_capacity: capacity,
        cargo_used,
        credits: gs.cmdr.credits,
        hold: finder::sellable_hold(gs),
        use_hold: p.plan_hold,
        min_pad: pad,
        carriers: p.plan_carriers,
        restricted_carriers: p.plan_restricted_carriers,
        own_carriers: finder::own_carriers(gs),
        radius: p.plan_radius,
        cheapest: p.plan_cheapest,
        max_age_h: p.max_age_h,
    };
    // Re-plan when anything it depends on changes (a purchase changes the hold and the credits).
    let key = format!("{input:?}");
    if (again || st.plan_key.as_deref() != Some(key.as_str())) && !st.plan.busy() {
        st.plan_key = Some(key);
        let db = db.clone();
        st.plan.run(ui.ctx(), move || runplan::plan(&db, &input));
    }
    let busy = st.plan.busy();
    const PLANNING: &str = "Planning the run";
    let plan = match &st.plan.last {
        None => {
            widgets::loading(ui, true, PLANNING, "", |_| {});
            return None;
        }
        Some(Err(e)) => {
            widgets::loading(ui, busy, PLANNING, "", |ui| widgets::banner(ui, widgets::Tone::Danger, "The run couldn't be planned", e));
            return None;
        }
        Some(Ok(plan)) => plan,
    };
    let here = if gs.location.system.is_empty() { "where you are".to_string() } else { gs.location.system.clone() };
    let what = format!("A run from {here} that fills the pinned orders: everything is bought before it's sold, on the shortest straight-line trip.");
    let count = if busy { String::new() } else { took_words(plan.stops.len(), "stop", "stops", st.plan.took) };
    widgets::results_note(ui, "market.run", &what, "", &count);
    let stops: Vec<StopRow> = plan
        .stops
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let mut lines: Vec<(String, String)> = s.buys.iter().map(|(name, t, price)| (format!("Buy {} t {name}", group(*t)), format!("at {}", cr(*price)))).collect();
            lines.extend(s.sells.iter().map(|(name, t, price)| (format!("Sell {} t {name}", group(*t)), format!("at {} = {}", cr(*price), short_credits(t * price)))));
            StopRow {
                place: Place { name: &s.place.station, system: &s.place.system, carrier: s.place.is_carrier, access: s.place.carrier_access.as_deref(), ..Default::default() },
                market_id: s.place.market_id,
                lines,
                leg: stop_leg(i, s.leg_ly),
                pad: s.place.max_pad,
                updated_unix: s.place.updated_unix,
            }
        })
        .collect();
    let found: Vec<String> = plan
        .legs
        .iter()
        .filter(|l| l.found_from || l.found_to)
        .map(|l| if l.found_from { format!("{} from {}", l.name, l.from.as_ref().map(|f| f.0.station.as_str()).unwrap_or("")) } else { format!("{} to {}", l.name, l.to.0.station) })
        .collect();
    let notes: Vec<String> = (!found.is_empty())
        .then(|| format!("Picked by the planner (not pinned): {}. Prices and stock are the latest reports, and can change before you arrive.", found.join(", ")))
        .into_iter()
        .collect();
    let (mut follow, mut copy, mut open) = (false, None, None);
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = space::S8;
        widgets::loading(ui, busy, "Planning again", "The run below is the one before", |ui| {
            ui.spacing_mut().item_spacing.y = widgets::GAP;
            if !plan.stops.is_empty() || !plan.notes.is_empty() {
                let card_dump = widgets::card_frame().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = space::S12;
                    if !plan.stops.is_empty() {
                        let profit = plan.profit();
                        let (gain, cost, earn, dist) = (short_credits(profit), short_credits(plan.cost), short_credits(plan.revenue), format!("{:.0} ly", plan.distance_ly));
                        widgets::figure_row(
                            ui,
                            &[
                                widgets::Figure::new(&gain, "Profit").color(if profit >= 0 { pal::GOOD } else { pal::BAD_TEXT }),
                                widgets::Figure::new(&cost, "Spend"),
                                widgets::Figure::new(&earn, "Earn"),
                                widgets::Figure::new(&dist, "Straight-line distance").tip("Sum of the straight lines between the stops; the jumps you fly add a little."),
                            ],
                        );
                    }
                    for n in &plan.notes {
                        // "Gold: 1 of 501 t fit (hold space).": what it's about, then what happened.
                        let (lead, detail) = n.split_once(": ").map_or((n.clone(), ""), |(a, b)| (format!("{a}:"), b));
                        widgets::callout(ui, widgets::Tone::Warn, &lead, detail, "");
                    }
                    if let Some(first) = plan.stops.first() {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = space::S8;
                            follow = widgets::primary_button(ui, &format!("{} Follow this run", icon::PATH))
                                .on_hover_text("Shows the stops on the Navigation page; after each jump the next stop's system goes to the clipboard (if that's on there)")
                                .clicked();
                            if widgets::button(ui, &format!("{} Copy {}", icon::COPY, first.place.system)).clicked() {
                                copy = Some(first.place.system.clone());
                            }
                        });
                    }
                });
                crate::layout_dump::mark(ui, "card_raw", card_dump.response.rect);
            }
            with_notes(ui, height, top, "plan", &notes, |ui, room| {
                open = table_card(ui, room, true, |ui, rows| {
                    let open = stops_table(ui, PLAN_TABLE, "What to do", &stops, rows);
                    if stops.is_empty() {
                        table_empty(ui, icon::PATH, "Nothing to fly", "No pinned order can be filled with what the database knows. The notes above say why; a wider search distance may help.");
                    }
                    open
                });
            });
        });
    });
    if follow {
        st.follow = Some(run_route(plan, crate::tours::jump_range(gs)));
    }
    if let Some(system) = copy {
        ui.ctx().copy_text(system.clone());
        widgets::toast(ui.ctx(), format!("Copied {system}"));
    }
    open.map(Nav::Station)
}

/// The run as a Navigation route: one waypoint per system, with what to do there, and the jumps to it about, at
/// `range_ly` ([`finder::leg_jumps`]).
fn run_route(plan: &RunPlan, range_ly: f64) -> crate::pages::navigation::PlannedRoute {
    use crate::pages::navigation::{PlannedRoute, Waypoint};
    let mut points: Vec<Waypoint> = Vec::new();
    for s in &plan.stops {
        let mut acts: Vec<String> = s.buys.iter().map(|(n, t, _)| format!("buy {t} t {n}")).collect();
        acts.extend(s.sells.iter().map(|(n, t, _)| format!("sell {t} t {n}")));
        let note = format!("{}: {}", s.place.station, acts.join(", "));
        match points.last_mut() {
            Some(w) if w.system.eq_ignore_ascii_case(&s.place.system) => {
                w.note = format!("{}; {note}", w.note);
            }
            _ => points.push(Waypoint { system: s.place.system.clone(), pos: s.place.pos, star_class: None, jumps: finder::leg_jumps(s.leg_ly, range_ly), neutron: false, refuel: false, scoopable: None, value: None, note }),
        }
    }
    let summary = format!("{} stops, {} profit, about {:.0} ly", plan.stops.len(), short_credits(plan.profit()), plan.distance_ly);
    PlannedRoute::new("Trade run", summary, String::new(), points)
}

/// Puts a good on the Shopping trip's list unless it's on it already. False when there's no room for it: the list holds
/// [`finder::TRIP_GOODS`] goods.
fn trip_push(trip: &mut Vec<TripGood>, symbol: String, name: String) -> bool {
    if trip.iter().any(|g| g.symbol.eq_ignore_ascii_case(&symbol)) {
        return true;
    }
    if trip.len() >= finder::TRIP_GOODS {
        return false;
    }
    trip.push(TripGood { symbol, name, tonnes: 1 });
    true
}

/// What a Shopping trip good's tonnes mean, for its tooltip.
const TRIP_TONNES_TIP: &str = "How many tonnes you need, up to 5,000: the trip stops only where at least this many are in stock, and what's in \
                               your hold already counts towards it (not mission cargo or stolen goods). 1 takes any seller.";

/// Tonnes of a commodity in the hold that count towards a shopping trip: not mission cargo, not stolen goods.
fn trip_aboard(gs: &GameState, symbol: &str) -> i64 {
    gs.inventory.cargo.items.iter().filter(|c| c.mission_id.is_none() && c.symbol.eq_ignore_ascii_case(symbol)).map(|c| (c.count - c.stolen).max(0)).sum()
}

/// What's still to buy for each good on the list: the tonnes set, less what's aboard (goods that are all aboard drop
/// out). As the planner takes them: (symbol, name, tonnes).
fn trip_lines(goods: &[TripGood], aboard: impl Fn(&str) -> i64) -> Vec<finder::Line> {
    goods
        .iter()
        .filter_map(|g| {
            let left = g.tonnes - aboard(&g.symbol);
            (left > 0).then(|| (g.symbol.clone(), g.name.clone(), left))
        })
        .collect()
}

/// Shopping trip's stops, for their table's id.
const TRIP_TABLE: &str = "trip-stops";

/// Shopping trip (`Market.dc.html`'s anatomy): several goods (a mission's, a build's) with their tonnes, the field that
/// adds one and Find commodity's filters in a card; what the trip is under it; its figures, what's aboard or missing
/// and Follow in a card; the stops, from where you are, in a table card; what the plan can't know at the end. `height`
/// and `top`: the body's, for [`with_notes`].
#[allow(clippy::too_many_arguments)]
fn trip_tab(ui: &mut Ui, gs: &GameState, db: &GalaxyDb, st: &mut MarketUi, markets: Option<u64>, height: f32, top: f32) -> Option<Nav> {
    // The landing pad the current ship needs, until the commander picks one (as on Find commodity).
    if st.prefs.pad_auto {
        st.prefs.min_pad = finder::ship_pad(gs);
    }
    if st.commodities.is_empty() {
        st.commodities = db.commodities();
    }
    let aboard = |symbol: &str| trip_aboard(gs, symbol);
    // The goods, each with its tonnes, then the field that adds one; under them Find commodity's filters, shared with
    // it.
    let (mut add, mut remove, mut again) = (None, None, false);
    {
        let (p, input, all) = (&mut st.prefs, &mut st.trip_input, &st.commodities);
        let have: Vec<String> = p.trip.iter().map(|g| g.name.clone()).collect();
        let recent = p.recent.clone();
        widgets::filter_card(ui, |f| {
            for (i, g) in p.trip.iter_mut().enumerate() {
                let held = aboard(&g.symbol);
                let label = if held > 0 { format!("{} · {} t aboard", g.name, group(held)) } else { g.name.clone() };
                f.field(&label, TRIP_TONNES_TIP, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = space::S4;
                        let mut t = g.tonnes.clamp(1, MAX_CARGO) as u32;
                        if widgets::whole_field(ui, &mut t, 1..=MAX_CARGO as u32, Steps::Through(TONNES), " t").changed() {
                            g.tonnes = i64::from(t);
                        }
                        if widgets::icon_button(ui, icon::X, &format!("Take {} off the list", g.name)).clicked() {
                            remove = Some(i);
                        }
                    });
                });
            }
            let full = p.trip.len() >= finder::TRIP_GOODS;
            let tip = format!(
                "Type a commodity (or several, with commas between), or open the whole list with ▾. Up to {} goods: the plan weighs every set of them at each station, so more would make it slow.",
                finder::TRIP_GOODS
            );
            f.field("Add a good", &tip, |ui| {
                if full {
                    ui.label(role::SECONDARY.text(format!("{} goods at most, so planning stays quick: take one off to add another.", finder::TRIP_GOODS)));
                    return;
                }
                // The field and its ▾ side by side.
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = space::S8;
                    let c = widgets::combobox_grouped(ui, "trip-add", input, "A commodity: Cobalt…", 260.0, |t| trip_rows(all, &recent, &have, t));
                    if let Some(x) = c.picked {
                        add = Some(x);
                    } else if c.submitted {
                        add = Some(input.clone());
                    }
                });
            });
            f.ui.end_row();
            pad_filter(f, p);
            f.field("Prices no older than", "Leaves out sellers whose prices were reported longer ago than this, up to 30 days.", |ui| {
                widgets::number_field(ui, &mut p.max_age_h, 1.0..=720.0, Steps::Through(HOURS), 0, " h");
            });
            f.field("Include", "Fleet carriers' markets (their owners set the prices and who may dock, and they move) and ports on planets' surfaces.", |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = space::S8;
                    carrier_chips(ui, &mut p.carriers, &mut p.restricted_carriers);
                    widgets::chip_toggle(ui, &mut p.planetary, "Planetary");
                });
            });
            f.action(|ui| again = widgets::icon_action(ui, icon::ARROWS_CLOCKWISE, "Plan again with the latest prices and stock").clicked());
        });
    }
    if let Some(i) = remove {
        st.prefs.trip.remove(i);
    }
    // Several at once, with commas between ("Cobalt, Micro Controllers").
    if let Some(text) = add {
        let parts: Vec<&str> = text.split(',').map(str::trim).filter(|t| !t.is_empty()).collect();
        let (mut unknown, mut no_room) = (Vec::new(), Vec::new());
        for part in parts {
            if !st.add_trip_good(db, part) {
                no_room.push(part.to_string());
            }
            unknown.extend(st.trip_unknown.take());
        }
        // What matched nothing, or found no room, stays in the field, to put right.
        st.trip_input = unknown.iter().chain(&no_room).cloned().collect::<Vec<_>>().join(", ");
        st.trip_unknown = (!unknown.is_empty()).then(|| unknown.join("\", \""));
        st.trip_full = (!no_room.is_empty()).then(|| no_room.join(", "));
    }
    if st.trip_full.is_some() && st.prefs.trip.len() < finder::TRIP_GOODS {
        // Room again: what didn't fit is still in the field.
        st.trip_full = None;
    }
    if let Some(t) = &st.trip_full {
        widgets::banner(ui, widgets::Tone::Warn, &format!("No room for {t}."), &format!("A trip plans for {} goods at most: take one off the list to add another.", finder::TRIP_GOODS));
    }
    // Asked again: planned once the run under way (if any) is done.
    if again {
        st.trip_key = None;
    }
    if let Some(t) = &st.trip_unknown {
        widgets::banner(ui, widgets::Tone::Warn, &format!("No commodity called \"{t}\"."), "Pick one from the suggestions as you type.");
    }
    if st.prefs.trip.is_empty() {
        message_card(
            ui,
            icon::SHOPPING_CART,
            "Plan a trip for several goods",
            "Add the goods you need, a mission's or a build's, with the tonnes if you like. The trip goes to the nearest seller of one, then the nearest seller of the next from there, or a shorter order when there is one; a station that sells several of them is one stop.",
        );
        return None;
    }
    let Some(origin) = gs.location.star_pos else {
        message_card(ui, icon::MAP_PIN, "Position unknown", "Jump or relog once so Elite Nexus knows where you are.");
        return None;
    };
    let p = &st.prefs;
    let lines = trip_lines(&p.trip, aboard);
    if lines.is_empty() {
        message_card(ui, icon::CHECK_CIRCLE, "It's all aboard", "Your hold has every good on the list, in the tonnes set for it.");
        return None;
    }
    // Planned again when anything it depends on changes: the goods, what's aboard, the filters, where you are.
    let filters = finder::TripFilters { min_pad: p.min_pad, max_age_hours: Some(p.max_age_h), include_carriers: p.carriers, include_restricted_carriers: p.restricted_carriers, own_carriers: finder::own_carriers(gs), include_planetary: p.planetary };
    let key = format!("{:?}", (&lines, origin, filters));
    let all_aboard: Vec<(&str, i64)> = p.trip.iter().map(|g| (g.name.as_str(), aboard(&g.symbol))).filter(|(n, have)| *have > 0 && !lines.iter().any(|l| l.1 == *n)).collect();
    // A good set to an amount (more than 1 t); 1 t is any amount, whatever is still to buy.
    let amount = |symbol: &str| p.trip.iter().any(|g| g.tonnes > 1 && g.symbol.eq_ignore_ascii_case(symbol));
    let to_buy: i64 = lines.iter().filter(|l| amount(&l.0)).map(|l| l.2).sum();
    if st.trip_key.as_deref() != Some(key.as_str()) && !st.trip.busy() {
        st.trip_key = Some(key.clone());
        let db = db.clone();
        st.trip.run(ui.ctx(), move || finder::shopping_trip(&db, origin, &lines, &filters));
    }
    // The trip shown is for what's set now, or else for what was set before it changed.
    let fresh = st.trip_for.as_deref() == Some(key.as_str());
    let busy = st.trip.busy();
    const PLANNING: &str = "Planning the trip";
    let trip = match &st.trip.last {
        None => {
            widgets::loading(ui, true, PLANNING, "", |_| {});
            return None;
        }
        Some(Err(e)) => {
            widgets::loading(ui, busy, PLANNING, "", |ui| widgets::banner(ui, widgets::Tone::Danger, "The trip couldn't be planned", e));
            return None;
        }
        Some(Ok(trip)) => trip,
    };
    let here = if gs.location.system.is_empty() { "where you are".to_string() } else { gs.location.system.clone() };
    let what = format!("The shortest trip from {here} that buys every good on the list; a station that sells several of them is one stop.");
    let count = if fresh && !busy { took_words(trip.stops.len(), "stop", "stops", st.trip.took) } else { String::new() };
    widgets::results_note(ui, "market.trip", &what, "", &count);
    let spend: i64 = trip.stops.iter().flat_map(|s| &s.buys).filter(|b| amount(&b.symbol)).map(|b| b.tonnes * b.price).sum();
    // What the hold allows.
    let free = gs.fleet.current().map(|s| i64::from(s.cargo_capacity)).filter(|c| *c > 0).map(|c| (c - gs.inventory.cargo.items.iter().map(|c| c.count).sum::<i64>()).max(0));
    let stops: Vec<StopRow> = trip
        .stops
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let h = &s.hit;
            StopRow {
                place: Place {
                    name: &h.station,
                    system: &h.system,
                    carrier: h.is_carrier,
                    planetary: h.is_planetary,
                    settlement: is_settlement(h.station_type.as_deref()),
                    access: h.carrier_access.as_deref(),
                    dist_ls: h.dist_ls,
                    ..Default::default()
                },
                market_id: h.market_id,
                lines: s
                    .buys
                    .iter()
                    .map(|b| {
                        let what = if amount(&b.symbol) { format!("{} t {}", group(b.tonnes), b.name) } else { b.name.clone() };
                        (format!("Buy {what}"), format!("at {} · {} t in stock", cr(b.price), group(b.stock)))
                    })
                    .collect(),
                leg: stop_leg(i, Some(s.leg_ly)),
                pad: h.max_pad,
                updated_unix: h.updated_unix,
            }
        })
        .collect();
    let notes = [trip_coverage(markets, trip.exact)];
    let (mut follow, mut copy, mut open) = (false, None, None);
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = space::S8;
        widgets::loading(ui, !fresh || busy, "Planning again", "The trip below is the one before", |ui| {
            ui.spacing_mut().item_spacing.y = widgets::GAP;
            let short_hold = free.is_some_and(|f| to_buy > f);
            let short_credits_ = spend > gs.cmdr.credits.max(0);
            if !trip.stops.is_empty() || !all_aboard.is_empty() || !trip.missing.is_empty() || short_hold || short_credits_ {
                let card_dump = widgets::card_frame().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = space::S12;
                    if !trip.stops.is_empty() {
                        let (n, dist, cost) = (trip.stops.len().to_string(), format!("{:.0} ly", trip.total_ly), short_credits(spend));
                        let mut figures = vec![
                            widgets::Figure::new(&n, "Stops"),
                            widgets::Figure::new(&dist, "Straight-line distance").tip("From you through every stop, in straight lines; the jumps you fly add a little."),
                        ];
                        if spend > 0 {
                            figures.push(widgets::Figure::new(&cost, "Spend").tip("What's still to buy of the goods you set an amount for, at each stop's latest price. Goods left at 1 t, any amount, aren't counted."));
                        }
                        widgets::figure_row(ui, &figures);
                    }
                    if !all_aboard.is_empty() {
                        let goods: Vec<String> = all_aboard.iter().map(|(name, have)| format!("{name} ({} t)", group(*have))).collect();
                        widgets::callout(ui, widgets::Tone::Info, "Aboard already:", &format!("{}.", goods.join(", ")), "");
                    }
                    for m in &trip.missing {
                        widgets::callout(ui, widgets::Tone::Warn, &format!("{}:", m.name), &format!("{}.", m.why), "");
                    }
                    if let Some(free) = free.filter(|_| short_hold) {
                        widgets::callout(ui, widgets::Tone::Warn, "Still to buy of the amounts set:", &format!("{} t, more than the {} t free in your hold.", group(to_buy), group(free)), "");
                    }
                    if short_credits_ {
                        widgets::callout(ui, widgets::Tone::Warn, &format!("They cost about {},", short_credits(spend)), &format!("more than your {}.", short_credits(gs.cmdr.credits)), "");
                    }
                    if let Some(first) = trip.stops.first() {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = space::S8;
                            let tip = if fresh { "Shows the stops on the Navigation page; after each jump the next stop's system goes to the clipboard (if that's on there)" } else { "Wait for the trip planned for what's set now" };
                            let button = ui.add_enabled_ui(fresh, |ui| widgets::primary_button(ui, &format!("{} Follow this trip", icon::PATH))).inner;
                            follow = button.on_hover_text(tip).on_disabled_hover_text(tip).clicked();
                            if widgets::button(ui, &format!("{} Copy {}", icon::COPY, first.hit.system)).clicked() {
                                copy = Some(first.hit.system.clone());
                            }
                        });
                    }
                });
                crate::layout_dump::mark(ui, "card_raw", card_dump.response.rect);
            }
            with_notes(ui, height, top, "trip", &notes, |ui, room| {
                open = table_card(ui, room, true, |ui, rows| {
                    let open = stops_table(ui, TRIP_TABLE, "What to buy", &stops, rows);
                    if stops.is_empty() {
                        table_empty(ui, icon::PATH, "No trip to fly", "No good on the list has a seller the trip can use; the notes above say why.");
                    }
                    open
                });
            });
        });
    });
    if follow {
        st.follow = Some(finder::trip_route(trip, crate::tours::jump_range(gs)));
    }
    if let Some(system) = copy {
        ui.ctx().copy_text(system.clone());
        widgets::toast(ui.ctx(), format!("Copied {system}"));
    }
    open.map(Nav::Station)
}

/// How far a stop of a trip or a run is from the one before it (or from you, the first), for its Distance cell: the
/// distance over what it's from. `None`: not known.
fn stop_leg(i: usize, leg_ly: Option<f64>) -> (String, Option<String>) {
    match leg_ly {
        None => ("—".to_string(), None),
        Some(d) if d < 0.05 && i == 0 => ("In this system".to_string(), None),
        Some(d) if d < 0.05 => ("Same system".to_string(), Some(format!("as stop {i}"))),
        Some(d) => (ly(d), Some(if i == 0 { "from you".to_string() } else { format!("from stop {i}") })),
    }
}

/// What a shopping trip can and can't know, for the note under its stops. `exact`: no shorter trip among the sellers
/// weighed.
fn trip_coverage(markets: Option<u64>, exact: bool) -> String {
    let known = match markets {
        Some(n) => format!("the {} markets Elite Nexus knows", group(n as i64)),
        None => "the markets Elite Nexus knows".to_string(),
    };
    let shortest = if exact {
        "Among those, no trip is shorter."
    } else {
        "So many of them are near enough to matter that it weighed the nearest stations only (a limit that keeps planning quick), so a shorter trip may exist."
    };
    format!(
        "Planned from {known}: what the live feed, your journal and the Spansh import if you ran it (Database & feed) brought in, so a seller it \
         doesn't know can't be on the trip. It weighs each good's {} sellers nearest you, a limit that keeps planning quick, so a station farther out \
         that sells everything at once can be missed. {shortest} Stock and prices are each market's latest report and may have changed. Distances \
         are straight lines between systems: Navigation plots the jumps, and supercruise to each station comes on top.",
        finder::TRIP_SELLERS
    )
}

fn service_query(kind: &str, origin: [f64; 3], pad: Option<char>) -> StationQuery {
    let mut q = StationQuery { origin, min_pad: pad, limit: 25, ..Default::default() };
    match kind {
        "raw" => q.material_trader = Some(MaterialTrader::Raw),
        "manufactured" => q.material_trader = Some(MaterialTrader::Manufactured),
        "encoded" => q.material_trader = Some(MaterialTrader::Encoded),
        "human" => q.tech_broker = Some(TechBroker::Human),
        "guardian" => q.tech_broker = Some(TechBroker::Guardian),
        "cartographics" => q.services = Services::UNIVERSAL_CARTOGRAPHICS,
        "vista" => q.services = Services::VISTA_GENOMICS,
        "shipyard" => q.services = Services::SHIPYARD,
        "outfitting" => q.services = Services::OUTFITTING,
        "blackmarket" => q.services = Services::BLACK_MARKET,
        _ => {}
    }
    q
}

/// How many ends of a route aren't pinned yet (0 to 2): buying at its start, selling at its end.
fn route_unpinned(prefs: &MarketPrefs, r: &TradeRoute) -> usize {
    usize::from(!prefs.is_pinned(r.from.market_id, &r.commodity, false)) + usize::from(!prefs.is_pinned(r.to.market_id, &r.commodity, true))
}

/// No room to pin a route: its unpinned ends would take the pins past [`MAX_PINS`].
fn route_pins_full(prefs: &MarketPrefs, r: &TradeRoute) -> bool {
    let missing = route_unpinned(prefs, r);
    missing > 0 && prefs.pins.len() + missing > MAX_PINS
}

/// Pins a route for the run planner, as two pinned entries: where to buy (its start, with the stock there) and where to
/// sell (its end, with the demand). A route pinned already is unpinned; one end pinned on its own gets the other. Both
/// ends or neither: with no room for them under [`MAX_PINS`], nothing changes.
fn pin_route(prefs: &mut MarketPrefs, r: &TradeRoute) {
    if route_pins_full(prefs, r) {
        return;
    }
    let end = |s: &nexus_galaxy::TradeStation, sell_here: bool, price: i64, qty: i64| Pin {
        market_id: s.market_id,
        station: s.station.clone(),
        system: s.system.clone(),
        carrier: s.is_carrier,
        symbol: r.commodity.clone(),
        name: r.commodity_name.clone(),
        sell_here,
        price,
        qty,
        ..Default::default()
    };
    let both = route_unpinned(prefs, r) == 0;
    for pin in [end(&r.from, false, r.buy_price, r.supply), end(&r.to, true, r.sell_price, r.demand)] {
        if prefs.is_pinned(pin.market_id, &pin.symbol, pin.sell_here) == both {
            prefs.toggle_pin(pin);
        }
    }
}

/// Trade routes' table, for its sort.
const ROUTES_TABLE: &str = "trade-routes";

/// Trade routes (`Market.dc.html`'s anatomy): around you or from the station you're docked at, how far, the pad, how
/// old prices may be, which markets, the cargo space and the credits in a card that ends with Find routes; what the
/// routes are under it; the routes in a table card; what they can't know at the end. The search waits for Find routes:
/// every market in the area is loaded. `height` and `top`: the body's, for [`with_notes`].
fn routes_tab(ui: &mut Ui, gs: &GameState, db: &GalaxyDb, st: &mut MarketUi, height: f32, top: f32) -> Option<Nav> {
    // The landing pad the current ship needs, until the commander picks one (as on Find commodity).
    if st.prefs.pad_auto {
        st.prefs.min_pad = finder::ship_pad(gs);
    }
    // The hold of the ship you fly, unless you set another (a trade ship you're not in).
    let flown = gs.fleet.current();
    let ship_cargo = flown.filter(|s| s.cargo_capacity > 0).map(|s| s.cargo_capacity as i64);
    let ship_type = flown.map(|s| s.type_name.as_str()).filter(|n| !n.is_empty());
    let ship_name = ship_type.map_or_else(|| "your ship".to_string(), |n| format!("your {n}"));
    let cargo_tip = match (ship_cargo, flown) {
        (Some(c), _) => format!(
            "The cargo space each route fills. It follows the hold of {ship_name} ({c} t) until you set another: a trade ship you're not flying (set its landing pad too). Up to 5,000 t, more than any ship holds."
        ),
        (None, Some(_)) => format!(
            "The cargo space each route fills. {} has no cargo racks, so the routes fill 100 t until you set your trade ship's (and its landing pad). Up to 5,000 t, more than any ship holds.",
            ship_type.map_or_else(|| "Your ship".to_string(), |n| format!("Your {n}"))
        ),
        (None, None) => "The cargo space each route fills. Elite Nexus doesn't know your ship yet, so the routes fill 100 t until you set your trade ship's (and its landing pad). Up to 5,000 t, more than any ship holds.".to_string(),
    };
    // Docked, routes can start at this station: buy here, sell elsewhere.
    let docked = gs.location.station.as_ref().filter(|s| gs.location.docked && s.market_id != 0);
    let mut find = std::mem::take(&mut st.autorun);
    let mut switched = false;
    // One search at a time: a scan can't be stopped, so another click would only start a second one beside it.
    let finding = st.routes.busy();
    {
        let p = &mut st.prefs;
        widgets::filter_card(ui, |f| {
            if docked.is_some() {
                f.field("Routes", "Around you: routes that start and end anywhere in the area. From this station: what you can buy here that sells for more elsewhere.", |ui| {
                    switched = widgets::segmented(ui, &mut p.routes_here, &[(false, "Around you"), (true, "From this station")]);
                });
            }
            match docked.filter(|_| p.routes_here) {
                Some(s) => {
                    f.field(&format!("Buy at {}, sell within", s.name), "Up to 500 ly. Every market within reach is loaded, so far reaches take a few seconds.", |ui| {
                        widgets::number_field(ui, &mut p.hop, 1.0..=500.0, Steps::Through(LY), 0, " ly");
                    });
                }
                None => {
                    f.field("Routes within", "How far from you the routes may start and end, up to 1,000 ly. Every market in the area is loaded, so wide areas take a few seconds.", |ui| {
                        widgets::number_field(ui, &mut p.radius, 5.0..=1000.0, Steps::Through(LY), 0, " ly");
                    });
                    f.field("Longest hop", "The longest trip between buying and selling, up to 500 ly.", |ui| {
                        widgets::number_field(ui, &mut p.hop, 1.0..=500.0, Steps::Through(LY), 0, " ly");
                    });
                }
            }
            pad_filter(f, p);
            f.field("Prices no older than", "The same setting as Find commodity's: markets whose prices were reported longer ago are left out.", |ui| {
                widgets::number_field(ui, &mut p.max_age_h, 1.0..=720.0, Steps::Through(HOURS), 0, " h");
            });
            f.field("Include", "Fleet carriers' markets (their owners set the prices and who may dock, and they move) and ports on planets' surfaces.", |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = space::S8;
                    carrier_chips(ui, &mut p.carriers, &mut p.restricted_carriers);
                    widgets::chip_toggle(ui, &mut p.planetary, "Planetary");
                });
            });
            f.field("Cargo space", &cargo_tip, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = space::S4;
                    let mut t = p.route_cargo.or(ship_cargo).unwrap_or(100).clamp(1, MAX_CARGO) as u32;
                    if widgets::whole_field(ui, &mut t, 1..=MAX_CARGO as u32, Steps::Through(HOLDS), " t").changed() {
                        p.route_cargo = Some(i64::from(t));
                    }
                    if let (Some(_), Some(c)) = (p.route_cargo, ship_cargo)
                        && widgets::icon_button(ui, icon::ARROW_COUNTER_CLOCKWISE, &format!("Back to the hold of {ship_name} ({c} t)")).clicked()
                    {
                        p.route_cargo = None;
                    }
                });
            });
            f.field("Credits", "Each route buys what these credits pay for, up to the cargo space.", |ui| value_label(ui, &short_credits(gs.cmdr.credits)));
            f.action(|ui| find |= widgets::search_action(ui, "Find routes", finding.then_some("Finding…")));
        });
    }
    // The other kind's routes would read as this kind's.
    if switched {
        st.routes = Slot::default();
    }
    let from = docked.filter(|_| st.prefs.routes_here);
    let Some(origin) = gs.location.star_pos else {
        message_card(ui, icon::MAP_PIN, "Position unknown", "Jump or relog once so Elite Nexus knows where you are.");
        return None;
    };
    if find {
        let p = &st.prefs;
        let cargo = p.route_cargo.or(ship_cargo).unwrap_or(100).max(1);
        let q = TradeQuery {
            origin,
            // From a station, the hop is how far from here a route sells.
            radius_ly: if from.is_some() { p.hop } else { p.radius },
            max_hop_ly: p.hop,
            min_pad: p.min_pad,
            cargo_capacity: cargo,
            capital: Some(gs.cmdr.credits.max(0)),
            max_age_hours: Some(p.max_age_h),
            include_carriers: p.carriers,
            include_restricted_carriers: p.restricted_carriers,
            own_carriers: finder::own_carriers(gs),
            include_planetary: p.planetary,
            from_market: from.map(|s| s.market_id),
            ..Default::default()
        };
        let here = if gs.location.system.is_empty() { "where you are".to_string() } else { gs.location.system.clone() };
        st.routes_what = match from {
            Some(s) => format!("What you can buy at {} that sells for more within {} ly, for a {} t hold, the most a trip earns first.", s.name, group(p.hop.round() as i64), group(cargo)),
            None => format!(
                "Routes within {} ly of {here} with hops up to {} ly, for a {} t hold, the most a trip earns first.",
                group(p.radius.round() as i64),
                group(p.hop.round() as i64),
                group(cargo)
            ),
        };
        st.routes_from = from.map(|s| s.name.clone());
        let db = db.clone();
        st.routes.run(ui.ctx(), move || db.trade_routes(&q).map_err(|e| e.to_string()));
    }
    let busy = st.routes.busy();
    let mut notes = Vec::new();
    // The game writes a station's prices (Market.json) when its commodity market is opened.
    if from.is_some_and(|s| gs.market.as_ref().is_none_or(|m| m.market_id != s.market_id)) {
        notes.push("Open the commodity market in the game for this station's latest prices. Until then Elite Nexus uses what its database holds for it, if anything.".to_string());
    }
    const FINDING: &str = "Finding routes";
    let routes = match &st.routes.last {
        None if busy => {
            widgets::loading(ui, true, FINDING, "Every market in the area is loaded, so wide areas take a few seconds", |_| {});
            return None;
        }
        None => {
            let what = if from.is_some() { "how far to sell" } else { "the area" };
            message_card(
                ui,
                icon::ARROWS_LEFT_RIGHT,
                "Find trade routes",
                &format!("Set {what} and press Find routes. Every market in the area is loaded, so wide areas take a few seconds: this search waits for you."),
            );
            if !notes.is_empty() {
                widgets::page_gap(ui);
                widgets::card(ui, "", |ui| notes_explain(ui, "routes", &notes));
            }
            return None;
        }
        Some(Err(e)) => {
            widgets::loading(ui, busy, FINDING, "", |ui| widgets::banner(ui, widgets::Tone::Danger, "Routes couldn't be found", e));
            return None;
        }
        Some(Ok(routes)) => routes,
    };
    let count = if busy { String::new() } else { took_words(routes.len(), "route", "routes", st.routes.took) };
    widgets::results_note(ui, "market.routes", &st.routes_what, "", &count);
    if routes.is_empty() {
        let text = match &st.routes_from {
            Some(station) => format!("Nothing you can buy at {station} sells for more within reach, with the prices Elite Nexus knows. A longer reach or older prices may find some."),
            None => "No profitable route in range with the prices Elite Nexus knows. A wider area, a longer hop or older prices may find some.".to_string(),
        };
        widgets::loading(ui, busy, "Finding routes again", "", |ui| message_card(ui, icon::ARROWS_LEFT_RIGHT, "No routes found", &text));
        if !notes.is_empty() {
            widgets::page_gap(ui);
            widgets::card(ui, "", |ui| notes_explain(ui, "routes", &notes));
        }
        return None;
    }
    notes.push(format!(
        "Each route is the commodity that earns the most between two stations, one route for each pair, and at most {} are listed. A trip buys what your cargo space and credits allow, as far as the stock and the demand go. Prices and stock are each market's latest report and can change before you get there; a hop is the straight line between two systems.",
        TradeQuery::default().limit
    ));
    let here = st.routes_from.is_some();
    let (mut nav, mut pin) = (None, None);
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = space::S8;
        widgets::loading(ui, busy, "Finding routes again", "The routes below are from before", |ui| {
            ui.spacing_mut().item_spacing.y = widgets::GAP;
            with_notes(ui, height, top, "routes", &notes, |ui, room| {
                (nav, pin) = table_card(ui, room, true, |ui, rows| routes_table(ui, routes, here, &st.prefs, rows));
            });
        });
    });
    if let Some(r) = pin {
        pin_route(&mut st.prefs, &r);
    }
    nav
}

/// A trade route's end for its name cell, with who may dock and how far it is from you.
fn route_end(s: &nexus_galaxy::TradeStation) -> Place<'_> {
    Place {
        name: &s.station,
        system: &s.system,
        carrier: s.is_carrier,
        planetary: s.is_planetary,
        settlement: is_settlement(s.station_type.as_deref()),
        access: s.carrier_access.as_deref(),
        away: Some(s.distance_from_origin_ly),
        dist_ls: s.dist_ls,
        pad: s.max_pad,
    }
}

/// Trade routes' table (`Market.dc.html`'s table): a pin for the run planner, the commodity, what a trip earns over
/// what a tonne does, where to buy it and for how much (with the stock), where to sell it and for how much (with the
/// demand), the hop over how far the route starts from you, and how old the older end's prices are. Narrower, the age
/// goes into the tooltips first, then (around you) the prices. From one station (`here`) there's no Buy at. Its rows
/// scroll in `rows` (all of them shown when `None`). Returns where a click goes, and the route whose pin was clicked.
fn routes_table(ui: &mut Ui, routes: &[TradeRoute], here: bool, prefs: &MarketPrefs, rows: Option<f32>) -> (Option<Nav>, Option<TradeRoute>) {
    let w = columns_width(ui, rows);
    let prices = here || w >= 1080.0;
    let updated = w >= 1100.0;
    let (trip_w, price_w, hop_w, upd_w) = (120.0, 104.0, 104.0, 104.0);
    let stations = if here { 1.0 } else { 2.0 };
    // The pin, the commodity, the trip, the hop and the stations; then the columns that come and go.
    let mut fixed = 32.0 + trip_w + hop_w;
    let mut cols = 4.0 + stations;
    if prices {
        fixed += 2.0 * price_w;
        cols += 2.0;
    }
    if updated {
        fixed += upd_w;
        cols += 1.0;
    }
    let flex = (w - fixed - COL_GAP * (cols - 1.0)).max(0.0);
    let name_w = (flex * if here { 0.36 } else { 0.24 }).clamp(110.0, 220.0);
    let station_w = ((flex - name_w) / stations).max(140.0);
    let (mut nav, mut pin) = (None, None);
    let mut sort = TableSort::load(ui, ROUTES_TABLE);
    // The older end's report: how fresh a route is.
    let older = |r: &TradeRoute| r.from.market_updated_unix.min(r.to.market_updated_unix);
    let layout = format!("{ROUTES_TABLE}/{}{}{}", if here { "here" } else { "around" }, if prices { "/prices" } else { "" }, if updated { "/updated" } else { "" });
    widgets::table(ui, &layout, |mut t| {
        t = rows_scroll(t, rows).column(Column::exact(32.0)).column(Column::exact(name_w)).column(Column::exact(trip_w));
        if !here {
            t = t.column(Column::exact(station_w));
        }
        if prices {
            t = t.column(Column::exact(price_w));
        }
        t = t.column(Column::exact(station_w));
        if prices {
            t = t.column(Column::exact(price_w));
        }
        t = t.column(Column::exact(hop_w));
        if updated {
            t = t.column(Column::exact(upd_w));
        }
        // Sortable columns: 0 commodity, 2 trip profit, 3 and 4 the ends by how far from you they are (3 the buy price
        // from one station), 5 hop, 8 and 9 the buy and sell prices, 10 age; 1 profit a tonne, 6 stock and 7 demand
        // have no heading of their own since they sit under another column's figure.
        let t = t.header(HEAD_H, |mut h| {
            h.col(|_| {});
            h.col(|ui| widgets::th_sort(ui, "Commodity", 0, &mut sort, ROUTES_TABLE, false));
            h.col(|ui| widgets::right(ui, |ui| widgets::th_sort(ui, "Trip profit, Cr", 2, &mut sort, ROUTES_TABLE, true)));
            if !here {
                h.col(|ui| widgets::th_sort(ui, "Buy at", 3, &mut sort, ROUTES_TABLE, false));
            }
            if prices {
                h.col(|ui| widgets::right(ui, |ui| widgets::th_sort(ui, if here { "Buy here, Cr" } else { "Buy for, Cr" }, 8, &mut sort, ROUTES_TABLE, false)));
            }
            h.col(|ui| widgets::th_sort(ui, "Sell at", 4, &mut sort, ROUTES_TABLE, false));
            if prices {
                h.col(|ui| widgets::right(ui, |ui| widgets::th_sort(ui, "Sell for, Cr", 9, &mut sort, ROUTES_TABLE, true)));
            }
            h.col(|ui| widgets::right(ui, |ui| widgets::th_sort(ui, "Hop", 5, &mut sort, ROUTES_TABLE, false)));
            if updated {
                h.col(|ui| widgets::th_sort(ui, "Updated", 10, &mut sort, ROUTES_TABLE, true));
            }
        });
        let order = sort.order(routes, |a, b, c| match c {
            0 => cmp_text(&a.commodity_name, &b.commodity_name),
            1 => a.profit_per_ton.cmp(&b.profit_per_ton),
            2 => a.total_profit.cmp(&b.total_profit),
            3 if here => a.buy_price.cmp(&b.buy_price),
            3 => a.from.distance_from_origin_ly.total_cmp(&b.from.distance_from_origin_ly),
            4 => a.to.distance_from_origin_ly.total_cmp(&b.to.distance_from_origin_ly),
            6 => a.supply.cmp(&b.supply),
            7 => a.demand.cmp(&b.demand),
            8 => a.buy_price.cmp(&b.buy_price),
            9 => a.sell_price.cmp(&b.sell_price),
            10 => older(a).cmp(&older(b)),
            _ => a.hop_ly.total_cmp(&b.hop_ly),
        });
        t.body(|body| {
            body.rows(ROW_H, routes.len(), |mut row| {
                let r = &routes[order[row.index()]];
                let (bought, sold) = (widgets::age_text(age_secs(r.from.market_updated_unix)), widgets::age_text(age_secs(r.to.market_updated_unix)));
                row.col(|ui| {
                    let pinned = route_unpinned(prefs, r) == 0;
                    let full = route_pins_full(prefs, r);
                    let full_tip: String;
                    let tip = if pinned {
                        "Pinned: buying at its start and selling at its end are in the Run planner. Click to unpin both."
                    } else if full {
                        full_tip = format!("No room to pin this route: {MAX_PINS} pins at most, and a route takes one for each end. Unpin some first.");
                        full_tip.as_str()
                    } else {
                        "Pin this route for the Run planner: buying at its start and selling at its end, priced from the latest data"
                    };
                    if pin_toggle(ui, pinned, tip) && !full {
                        pin = Some(r.clone());
                    }
                });
                row.col(|ui| {
                    if nav_label(ui, NAME.text(&r.commodity_name), "Where to buy and sell it, latest prices") {
                        nav = Some(Nav::Commodity { name: r.commodity.clone(), side: None });
                    }
                });
                row.col(|ui| {
                    // A trip takes what the hold, the credits, the stock and the demand all allow.
                    let mut tip = format!("{} t a trip, {} a tonne.", group(r.units), cr(r.profit_per_ton));
                    if !prices {
                        tip += &format!(
                            "\n\nBuy for {} ({} t in stock, reported {bought}), sell for {} ({} t wanted, reported {sold}).",
                            cr(r.buy_price),
                            group(r.supply),
                            cr(r.sell_price),
                            group(r.demand)
                        );
                    }
                    stacked_right(ui, &group(r.total_profit), FIGURE, Some(&format!("{}/t", group(r.profit_per_ton))), "").on_hover_text(tip);
                });
                if !here {
                    row.col(|ui| {
                        if route_end(&r.from).show(ui) {
                            nav = Some(Nav::Station(r.from.market_id));
                        }
                    });
                }
                // A price over the stock or the demand; its age in the tooltip when there's no Updated column.
                let price = |ui: &mut Ui, price: i64, under: String, age: &str| {
                    let cell = stacked_right(ui, &group(price), NUM, Some(&under), "");
                    if !updated {
                        cell.on_hover_text(format!("Reported {age}."));
                    }
                };
                if prices {
                    row.col(|ui| price(ui, r.buy_price, format!("{} t in stock", group(r.supply)), &bought));
                }
                row.col(|ui| {
                    if route_end(&r.to).show(ui) {
                        nav = Some(Nav::Station(r.to.market_id));
                    }
                });
                if prices {
                    row.col(|ui| price(ui, r.sell_price, format!("{} t wanted", group(r.demand)), &sold));
                }
                row.col(|ui| {
                    // From one station every route starts here.
                    let away = (!here).then(|| format!("{} from you", ly(r.from.distance_from_origin_ly)));
                    stacked_right(ui, &ly(r.hop_ly), NUM, away.as_deref(), "How far from you the route starts, when you searched");
                });
                if updated {
                    row.col(|ui| {
                        widgets::freshness_about(ui, age_secs(older(r)), &format!("Prices reported {bought} where you buy, {sold} where you sell; the dot is the older"));
                    });
                }
            });
        });
    });
    (nav, pin)
}

/// A service's name after "a" or "an": "an Interstellar Factors", "a Shipyard", "a Universal Cartographics" (a vowel
/// read as "you" takes "a").
fn with_article(name: &str) -> String {
    let lower = name.to_lowercase();
    let an = lower.chars().next().is_some_and(|c| "aeiou".contains(c)) && !lower.starts_with("uni") && !lower.starts_with("use");
    format!("{} {name}", if an { "an" } else { "a" })
}

/// How many stations Services lists at first, and how many more each Show more adds.
const SERVICES_STEP: usize = 25;
/// Services' table, for its sort.
const SERVICES_TABLE: &str = "services";
/// Room under Services' table for Show more: the button, 12 above and below it.
const MORE_H: f32 = space::S12 * 2.0 + 32.0;

/// What Services' search covers, said plainly, for its note: the nearest stations with the service among every station
/// the database knows, with no distance limit (a station far away shows once the nearer ones are listed), and where the
/// database's stations come from.
fn services_reach(service: &str, known: Option<u64>, limit: usize) -> String {
    let count = known.map(|n| format!(" ({} now)", nexus_data::names::group_digits(n as i64))).unwrap_or_default();
    let mut text = format!(
        "The {limit} nearest stations with {}, out of every station Elite Nexus knows{count}: those commanders report over the live feed, the ones you visit, and the Spansh import if you ran it. There's no distance limit: one 3,000 ly away is listed once the nearer ones are, so press Show more to reach further.",
        with_article(service)
    );
    // The galaxy has some 90,000 stations and carriers: far fewer means the import hasn't been run.
    if known.is_none_or(|n| n < 30_000) {
        text.push_str(" To search the whole galaxy, import every station from Spansh in Database & feed.");
    }
    text
}

/// Services (`Market.dc.html`'s anatomy): which service, the pad and which stations in a card; what the list is under
/// it; the nearest stations with the service in a table card, with Show more at its end; what the search covers at the
/// end. It searches by itself: when the tab opens, when a service or a filter is picked, and after every jump. `known`:
/// how many stations the database knows. `height` and `top`: the body's, for [`with_notes`].
#[allow(clippy::too_many_arguments)]
fn services_tab(ui: &mut Ui, gs: &GameState, db: &GalaxyDb, st: &mut MarketUi, known: Option<u64>, height: f32, top: f32) -> Option<Nav> {
    // The landing pad the current ship needs, until the commander picks one (as on Find commodity).
    if st.prefs.pad_auto {
        st.prefs.min_pad = finder::ship_pad(gs);
    }
    let mut picked = None;
    {
        let (p, service) = (&mut st.prefs, st.service);
        widgets::filter_card(ui, |f| {
            f.field("Service", "", |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(space::S8, space::S8);
                    for (i, (label, _)) in SERVICES.iter().enumerate() {
                        if widgets::pill(ui, service == i, label).clicked() && service != i {
                            picked = Some(i);
                        }
                    }
                });
            });
            f.ui.end_row();
            pad_filter(f, p);
            f.field(
                "Include",
                "Fleet carriers move, and their owners switch services on and off, so they're left out unless you include them. Planetary: ports and settlements on planets' surfaces.",
                |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = space::S8;
                        carrier_chips(ui, &mut p.services_carriers, &mut p.services_restricted_carriers);
                        widgets::chip_toggle(ui, &mut p.services_planetary, "Planetary");
                    });
                },
            );
        });
    }
    if let Some(i) = picked {
        st.service = i;
        st.services_limit = SERVICES_STEP;
    }
    let Some(origin) = gs.location.star_pos else {
        message_card(ui, icon::MAP_PIN, "Position unknown", "Jump or relog once so Elite Nexus knows where you are.");
        return None;
    };
    // Searches by itself: when the tab opens, when a service or filter is picked, and after every jump.
    let p = &st.prefs;
    let own = finder::own_carriers(gs);
    let key = (st.service, gs.location.system_address, p.min_pad, p.services_carriers, p.services_restricted_carriers, p.services_planetary, st.services_limit, own);
    if st.services_key != Some(key) && !st.stations.busy() {
        st.services_key = Some(key);
        let q = StationQuery {
            include_carriers: p.services_carriers,
            include_restricted_carriers: p.services_restricted_carriers,
            own_carriers: own,
            include_planetary: p.services_planetary,
            limit: st.services_limit,
            ..service_query(SERVICES[st.service].1, origin, p.min_pad)
        };
        let db = db.clone();
        st.stations.run(ui.ctx(), move || db.stations_near(&q).map_err(|e| e.to_string()));
    }
    let (name, limit, busy) = (SERVICES[st.service].0, st.services_limit, st.stations.busy());
    const SEARCHING: &str = "Searching the stations";
    let list = match &st.stations.last {
        None => {
            widgets::loading(ui, true, SEARCHING, "", |_| {});
            return None;
        }
        Some(Err(e)) => {
            widgets::loading(ui, busy, SEARCHING, "", |ui| widgets::banner(ui, widgets::Tone::Danger, "The search failed", e));
            return None;
        }
        Some(Ok(list)) => list,
    };
    if list.is_empty() {
        let p = &st.prefs;
        let pad = p.min_pad.filter(|c| *c != 'S').map(|c| format!(" with an {c} pad")).unwrap_or_default();
        let mut out = Vec::new();
        if !p.services_carriers {
            out.push("fleet carriers");
        } else if !p.services_restricted_carriers {
            out.push("restricted fleet carriers");
        }
        if !p.services_planetary {
            out.push("planetary ports");
        }
        let left_out = if out.is_empty() { String::new() } else { format!(" ({} left out)", out.join(" and ")) };
        let hint = format!(
            "No station Elite Nexus knows has {}{pad}, at any distance{left_out}. It learns stations from the live feed, your journal and the Spansh import (Database & feed).",
            with_article(name)
        );
        widgets::loading(ui, busy, "Searching again", "", |ui| message_card(ui, icon::MAGNIFYING_GLASS, "None found", &hint));
        return None;
    }
    let (near, far) = (list.first().map_or(0.0, |h| h.distance_ly), list.last().map_or(0.0, |h| h.distance_ly));
    let what = if list.len() < limit {
        format!("Every station with {} that Elite Nexus knows, {} to {} from you.", with_article(name), ly(near), ly(far))
    } else {
        format!("The {} nearest stations with {}, {} to {} from you.", list.len(), with_article(name), ly(near), ly(far))
    };
    let count = if busy { String::new() } else { took_words(list.len(), "station", "stations", st.stations.took) };
    widgets::results_line(ui, "market.services", &what, &count);
    let notes = [services_reach(name, known, limit)];
    // A full page may have more behind it.
    let more_room = list.len() >= limit;
    let (mut nav, mut more) = (None, false);
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = space::S8;
        widgets::loading(ui, busy, "Searching again", "The stations below are from before", |ui| {
            ui.spacing_mut().item_spacing.y = widgets::GAP;
            with_notes(ui, height, top, "services", &notes, |ui, room| {
                (nav, more) = table_card(ui, room, false, |ui, rows| {
                    let rows = rows.map(|r| (r - if more_room { MORE_H } else { 0.0 }).max(ROW_H));
                    let nav = services_table(ui, list, rows);
                    let mut more = false;
                    if more_room {
                        ui.add_space(space::S12);
                        more = widgets::button(ui, &format!("Show {SERVICES_STEP} more")).on_hover_text("The next nearest stations with this service, however far").clicked();
                        ui.add_space(space::S12);
                    }
                    (nav, more)
                });
            });
        });
    });
    if more {
        st.services_limit += SERVICES_STEP;
    }
    nav
}

/// Services' stations (`Market.dc.html`'s table): the station's name cell, how far (and how far from its star), its pad
/// and its economy. Its rows scroll in `rows` (all of them shown when `None`). Returns the station whose name was
/// clicked: its whole market.
fn services_table(ui: &mut Ui, list: &[StationHit], rows: Option<f32>) -> Option<Nav> {
    let w = columns_width(ui, rows);
    let (dist_w, pad_w) = (112.0, 44.0);
    let flex = (w - dist_w - pad_w - COL_GAP * 3.0).max(0.0);
    let economy_w = (flex * 0.32).clamp(140.0, 280.0);
    let station_w = (flex - economy_w).max(160.0);
    let mut nav = None;
    let mut sort = TableSort::load(ui, SERVICES_TABLE);
    widgets::table(ui, SERVICES_TABLE, |t| {
        // Sortable columns: 0 station, 2 distance, 4 pad, 5 economy; 1 the system and 3 the distance from the star have
        // no heading of their own since they sit under another column's.
        let t = rows_scroll(t, rows)
            .column(Column::exact(station_w))
            .column(Column::exact(dist_w))
            .column(Column::exact(pad_w))
            .column(Column::exact(economy_w))
            .header(HEAD_H, |mut h| {
                h.col(|ui| widgets::th_sort(ui, "Station", 0, &mut sort, SERVICES_TABLE, false));
                h.col(|ui| widgets::right(ui, |ui| widgets::th_sort(ui, "Distance", 2, &mut sort, SERVICES_TABLE, false)));
                h.col(|ui| widgets::th_sort(ui, "Pad", 4, &mut sort, SERVICES_TABLE, true));
                h.col(|ui| widgets::th_sort(ui, "Economy", 5, &mut sort, SERVICES_TABLE, false));
            });
        let order = sort.order(list, |a, b, c| match c {
            0 => cmp_text(&a.station.name, &b.station.name),
            1 => cmp_text(&a.station.system, &b.station.system),
            2 => a.distance_ly.total_cmp(&b.distance_ly),
            3 => cmp_opt(a.station.dist_ls, b.station.dist_ls),
            4 => pad_rank(a.station.max_pad).cmp(&pad_rank(b.station.max_pad)),
            _ => cmp_text(a.station.economy.as_deref().unwrap_or_default(), b.station.economy.as_deref().unwrap_or_default()),
        });
        t.body(|body| {
            body.rows(ROW_H, list.len(), |mut row| {
                let h = &list[order[row.index()]];
                let s = &h.station;
                row.col(|ui| {
                    let place = Place {
                        name: &s.name,
                        system: &s.system,
                        carrier: s.is_carrier,
                        planetary: s.is_planetary,
                        settlement: s.is_odyssey_settlement,
                        access: s.carrier_docking_access.as_deref(),
                        ..Default::default()
                    };
                    if place.show(ui) {
                        nav = Some(Nav::Station(s.market_id));
                    }
                });
                row.col(|ui| distance_cell(ui, Some(h.distance_ly), s.dist_ls));
                row.col(|ui| {
                    match s.max_pad {
                        Some(p) => ui.label(NUM.text(p.to_string())),
                        None => ui.label(NUM_DIM.text("?")).on_hover_text("Its landing pads were never reported"),
                    };
                });
                row.col(|ui| {
                    ui.add(egui::Label::new(role::BODY.text(s.economy.as_deref().unwrap_or_default())).truncate());
                });
            });
        });
    });
    nav
}

/// Mining hotspots' rings, for their table's sort.
const RINGS_TABLE: &str = "hotspot-rings";
/// Rings Mining hotspots shows before its table scrolls, so the buyers under it stay in reach.
const RINGS_SHOWN: f32 = 6.0;

/// Mining › Ring hotspots, drawn on the Mining page: the view was a tab of this page, and its searches, prefs, pins and
/// links are still the Market page's (the Mining page only hosts it). It scrolls itself, as the Market page's tabs do,
/// with the pins on top. Returns true when a click opened something on the Market page (a buyer's station, a
/// commodity's buyers, a pin, Plan a run), which the app then shows.
pub fn show_hotspots(ui: &mut Ui, gs: &GameState, svc: &MarketService, st: &mut MarketUi) -> bool {
    st.hotspots.tick();
    st.hotspot_prices.tick();
    st.pins_live.tick();
    let Some(db) = svc.db.clone() else {
        no_database(ui, svc);
        return false;
    };
    refresh_pins(&ui.ctx().clone(), gs, &db, st);
    let tab = st.tab;
    let mut nav = None;
    let height = ui.available_height();
    widgets::page_scroll(ui, "mining-hotspots", |ui| {
        ui.spacing_mut().item_spacing.y = widgets::GAP;
        let top = ui.min_rect().top();
        if !st.prefs.pins.is_empty() {
            nav = pins_panel(ui, gs, st);
        }
        nav = hotspots_tab(ui, gs, &db, st, height, top).or(nav.take());
    });
    let opened = nav.is_some();
    if let Some(n) = nav {
        st.go(&db, n);
    }
    opened || st.tab != tab
}

/// Rings a hotspot search lists at most, nearest first (said in its results line when reached).
const HOTSPOT_RINGS: usize = 50;

/// Mining hotspots (`Market.dc.html`'s anatomy): which commodity, how many hotspots one ring needs and how far, in a card
/// that ends with Find hotspots; what the results are under it; the rings with hotspots of it, nearest first, and where
/// it sells best within twice that distance, each in a table card; where hotspots come from at the end. The search
/// waits for Find hotspots (opened from a "where to get it" panel, it runs at once). `height` and `top`: the body's,
/// for [`with_notes`].
fn hotspots_tab(ui: &mut Ui, gs: &GameState, db: &GalaxyDb, st: &mut MarketUi, height: f32, top: f32) -> Option<Nav> {
    if st.prefs.pad_auto {
        st.prefs.min_pad = finder::ship_pad(gs);
    }
    let mut find = std::mem::take(&mut st.hotspots_autorun);
    // One search at a time: a scan can't be stopped, so another click would only start a second one beside it.
    let finding = st.hotspots.busy() || st.hotspot_prices.busy();
    {
        let p = &mut st.prefs;
        widgets::filter_card(ui, |f| {
            f.field("Hotspots of", "", |ui| {
                let shown = p.hotspot_signal.clone();
                widgets::select(ui, "hsig", &shown, 220.0, |ui| {
                    for s in HOTSPOT_SIGNALS {
                        ui.selectable_value(&mut p.hotspot_signal, (*s).to_string(), *s);
                    }
                });
            });
            f.field("In one ring, at least", "Hotspots of this commodity in the same ring: overlapping hotspots yield more.", |ui| {
                let mut n = p.hotspot_min.clamp(1, 6) as u32;
                if widgets::whole_field(ui, &mut n, 1..=6, Steps::By(1.0), "").changed() {
                    p.hotspot_min = i64::from(n);
                }
            });
            f.field("Within", "Every ring Elite Nexus knows, up to the whole galaxy.", |ui| {
                widgets::number_field(ui, &mut p.max_dist, 1.0..=MAX_SEARCH_LY, Steps::Through(LY), 0, " ly");
            });
            pad_filter(f, p);
            f.field("Include", "Buyers listed under the rings: fleet carriers (their owners set the prices and who may dock, and they move) and ports on planets' surfaces.", |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = space::S8;
                    carrier_chips(ui, &mut p.carriers, &mut p.restricted_carriers);
                    widgets::chip_toggle(ui, &mut p.planetary, "Planetary");
                });
            });
            f.action(|ui| find |= widgets::search_action(ui, "Find hotspots", finding.then_some("Finding…")));
        });
    }
    let Some(origin) = gs.location.star_pos else {
        message_card(ui, icon::MAP_PIN, "Position unknown", "Jump or relog once so Elite Nexus knows where you are.");
        return None;
    };
    if find {
        let p = &st.prefs;
        let q = HotspotQuery { origin, signal: p.hotspot_signal.clone(), max_distance_ly: Some(p.max_dist), min_count: p.hotspot_min, limit: HOTSPOT_RINGS };
        let db2 = db.clone();
        st.hotspots.run(ui.ctx(), move || db2.hotspots_near(&q).map_err(|e| e.to_string()));
        let pq = CommodityQuery {
            commodity: p.hotspot_signal.clone(),
            mode: TradeMode::SellToStation,
            origin: Some(origin),
            max_distance_ly: Some(p.max_dist * 2.0),
            min_pad: p.min_pad,
            max_age_hours: Some(72.0),
            include_carriers: p.carriers,
            include_restricted_carriers: p.restricted_carriers,
            own_carriers: finder::own_carriers(gs),
            include_planetary: p.planetary,
            limit: 10,
            ..Default::default()
        };
        let db3 = db.clone();
        st.hotspot_prices.run(ui.ctx(), move || db3.search_commodity(&pq).map_err(|e| e.to_string()));
        let here = if gs.location.system.is_empty() { "where you are".to_string() } else { gs.location.system.clone() };
        st.hotspots_what = format!(
            "Rings within {} ly of {here} with {} or more hotspots of {} in one ring, nearest first; then where it sells best within {} ly.",
            group(p.max_dist.round() as i64),
            p.hotspot_min,
            p.hotspot_signal,
            group((p.max_dist * 2.0).round() as i64)
        );
        st.hotspots_for = p.hotspot_signal.clone();
    }
    let busy = st.hotspots.busy() || st.hotspot_prices.busy();
    let notes = ["Hotspots come from Elite Nexus's own database on this PC, not Spansh: the ring scans (DSS) commanders share over the live feed, your own, and a Spansh dump if you imported one. A ring nobody has mapped, or whose scan never reached Elite Nexus, isn't listed.".to_string()];
    const FINDING: &str = "Finding hotspots";
    let rings = match &st.hotspots.last {
        None if busy => {
            widgets::loading(ui, true, FINDING, "", |_| {});
            return None;
        }
        None => {
            // What it finds and from where, so it doesn't read as Where to mine (Rhino), the page's other finder.
            message_card(
                ui,
                icon::DIAMOND,
                "Find mining hotspots",
                "Pick a commodity and press Find hotspots: the rings with hotspots of it, for mining from your ship, nearest first, and where it sells best within twice that distance, with prices up to 72 h old. It searches Elite Nexus's own database; for planets to mine with the Rhino, use Where to mine (Rhino).",
            );
            if !notes.is_empty() {
                widgets::page_gap(ui);
                widgets::card(ui, "", |ui| notes_explain(ui, "hotspots", &notes));
            }
            return None;
        }
        Some(Err(e)) => {
            widgets::loading(ui, busy, FINDING, "", |ui| widgets::banner(ui, widgets::Tone::Danger, "The search failed", e));
            return None;
        }
        Some(Ok(list)) => list,
    };
    let count = if busy { String::new() } else { took_words(rings.len(), "ring", "rings", st.hotspots.took) };
    // A cap is a fact about this result: it stays when the explanation is closed.
    let fact = if rings.len() >= HOTSPOT_RINGS { format!("The nearest {HOTSPOT_RINGS} are listed: the cap keeps the search quick.") } else { String::new() };
    widgets::results_note(ui, "market.hotspots", &st.hotspots_what, &fact, &count);
    let signal = st.hotspots_for.as_str();
    let mut nav = None;
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = space::S8;
        widgets::loading(ui, busy, "Finding hotspots again", "The results below are from before", |ui| {
            ui.spacing_mut().item_spacing.y = widgets::GAP;
            with_notes(ui, height, top, "hotspots", &notes, |ui, _| {
                table_card(ui, None, false, |ui, _| {
                    panel_head(ui, "Rings", &format!("The rings with hotspots of {signal}, nearest first: several hotspots in one ring overlap, and yield more."));
                    if rings.is_empty() {
                        table_empty(
                            ui,
                            icon::DIAMOND,
                            "No known hotspots in range yet",
                            "Widen Within, or ask for fewer hotspots in one ring. A ring's hotspots are known once a commander maps it with the surface scanner.",
                        );
                    } else {
                        rings_table(ui, rings, (rings.len() as f32 > RINGS_SHOWN).then_some(ROW_H * RINGS_SHOWN));
                    }
                });
                nav = table_card(ui, None, true, |ui, _| {
                    panel_head(ui, "Best places to sell nearby", &format!("Where {signal} sells best within twice that distance, with prices up to 72 h old."));
                    match &st.hotspot_prices.last {
                        Some(Ok(hits)) if !hits.is_empty() => match hits_table(ui, "hotspot-sell", hits, TradeMode::SellToStation, None, None, None, None) {
                            Some(RowAction::Station(id)) => Some(Nav::Station(id)),
                            // A row: every buyer and the latest prices.
                            Some(_) => Some(Nav::Commodity { name: signal.to_string(), side: Some(Side::Sell) }),
                            None => None,
                        },
                        Some(Ok(_)) => {
                            table_empty(ui, icon::STOREFRONT, "No buyer in range with recent prices", "Find commodity lists every buyer, with older prices too.");
                            None
                        }
                        Some(Err(e)) => {
                            table_empty(ui, icon::WARNING, "The prices couldn't be read", e);
                            None
                        }
                        None => None,
                    }
                });
            });
        });
    });
    nav
}

/// Mining hotspots' rings (`Market.dc.html`'s table): the ring with its system (a click copies the system), how many
/// hotspots of the commodity it has, its type and how far. Its rows scroll in `rows` (all of them shown when `None`).
fn rings_table(ui: &mut Ui, rings: &[HotspotHit], rows: Option<f32>) {
    let w = columns_width(ui, rows);
    let (count_w, dist_w) = (96.0, 104.0);
    let flex = (w - count_w - dist_w - COL_GAP * 3.0).max(0.0);
    let type_w = (flex * 0.3).clamp(120.0, 220.0);
    let ring_w = (flex - type_w).max(180.0);
    let mut sort = TableSort::load(ui, RINGS_TABLE);
    widgets::table(ui, RINGS_TABLE, |t| {
        // Sortable columns: 0 ring, 1 hotspots, 2 type, 3 distance.
        let t = rows_scroll(t, rows)
            .column(Column::exact(ring_w))
            .column(Column::exact(count_w))
            .column(Column::exact(type_w))
            .column(Column::exact(dist_w))
            .header(HEAD_H, |mut h| {
                h.col(|ui| widgets::th_sort(ui, "Ring", 0, &mut sort, RINGS_TABLE, false));
                h.col(|ui| widgets::right(ui, |ui| widgets::th_sort(ui, "Hotspots", 1, &mut sort, RINGS_TABLE, true)));
                h.col(|ui| widgets::th_sort(ui, "Type", 2, &mut sort, RINGS_TABLE, false));
                h.col(|ui| widgets::right(ui, |ui| widgets::th_sort(ui, "Distance", 3, &mut sort, RINGS_TABLE, false)));
            });
        let order = sort.order(rings, |a, b, c| match c {
            0 => cmp_text(&a.body_name, &b.body_name),
            1 => a.count.cmp(&b.count),
            2 => cmp_text(a.ring_type.as_deref().unwrap_or_default(), b.ring_type.as_deref().unwrap_or_default()),
            _ => a.distance_ly.total_cmp(&b.distance_ly),
        });
        t.body(|body| {
            body.rows(ROW_H, rings.len(), |mut row| {
                let h = &rings[order[row.index()]];
                row.col(|ui| {
                    let tip = format!("Click to copy its system, {}", h.system);
                    if widgets::NameCell::new(icon::PLANET, &h.body_name).system(&h.system).show(ui).on_hover_text(tip).clicked() {
                        ui.ctx().copy_text(h.system.clone());
                        widgets::toast(ui.ctx(), format!("Copied {}", h.system));
                    }
                });
                row.col(|ui| {
                    widgets::right(ui, |ui| ui.label(FIGURE.text(h.count.to_string())));
                });
                row.col(|ui| {
                    ui.add(egui::Label::new(role::BODY.text(h.ring_type.as_deref().unwrap_or_default())).truncate());
                });
                row.col(|ui| distance_cell(ui, Some(h.distance_ly), None));
            });
        });
    });
}

// ---------------------------------------------------------------------------------------------
// Station: markets side by side
// ---------------------------------------------------------------------------------------------

/// Width of the Station tab's list of markets.
const LIST_W: f32 = 300.0;
/// A market tile's width with room for long commodity names, the narrowest it gets, and the lowest before the tiles
/// scroll.
const TILE_GOOD_W: f32 = 400.0;
const TILE_MIN_W: f32 = 300.0;
/// Rows of tiles lower than this take another, narrower column ([`tile_columns`]); how low a tile may get is
/// [`tile_floor`]'s.
const TILE_LOW_H: f32 = 220.0;

/// How many columns `n` market tiles take in `w` × `h`: side by side as long as each keeps a comfortable width (markets
/// are long lists, so tall narrow tiles beat short wide ones), then more and narrower while the rows would get too
/// low, never below [`TILE_MIN_W`].
fn tile_columns(n: usize, w: f32, h: f32, gap: f32) -> usize {
    let width = |cols: usize| (w - gap * (cols as f32 - 1.0)) / cols as f32;
    let height = |cols: usize| {
        let rows = n.div_ceil(cols) as f32;
        (h - gap * (rows - 1.0)) / rows
    };
    let n = n.max(1);
    let mut cols = (1..=n).rev().find(|c| width(*c) >= TILE_GOOD_W).unwrap_or(1);
    while cols < n && height(cols) < TILE_LOW_H && width(cols + 1) >= TILE_MIN_W {
        cols += 1;
    }
    // Balanced: the fewest columns that keep as many rows, so four are 2 × 2 rather than 3 + 1, five 3 + 2.
    n.div_ceil(n.div_ceil(cols))
}

/// Goods rows a tile in rows of tiles always shows: lower than that, the tiles keep their height and their area scrolls.
const TILE_ROWS: f32 = 5.0;
/// Goods rows a single row of tiles keeps at least: it takes the height there is and its tables scroll in it, so this is
/// only for a window too low for even that.
const TILE_LEAST_ROWS: f32 = 2.0;
/// A tile's own room around its table: the card's margins (12 above, 8 below), its two-line head (a 24-pt name line,
/// 2, the 26-pt facts line) and the 4 and the spacing under it.
const TILE_CHROME_H: f32 = 12.0 + HEAD_LINE_H + 2.0 + 26.0 + 4.0 + 8.0 + 8.0;
/// A tile's name line.
const HEAD_LINE_H: f32 = 24.0;
/// Between a dense goods table's rows (the hairline sits in it): the roomy rows have the theme's 8.
const DENSE_GAP: f32 = 6.0;
/// Below this width a tile's names may take two lines (see [`tile_cols`]: a tile about 340 wide does when its best
/// prices sit on wide capsules); only for sizing a tile before its table is laid out, so it errs on the tall side.
const TILE_TWO_LINE_W: f32 = 380.0;
/// What the labelled filter card and the sentence under it take above the tiles, with the gaps: the roomy layout's.
const ROOMY_CHROME_H: f32 = 152.0;
/// The sentence under the Station tab's filters, as `widgets::results_note` keeps it closed or open.
const STATION_NOTE_KEY: &str = "market.station";

/// A goods table's heading and row heights: standard (compact like 0.8.x so 20+ rows show without scrolling), or dense
/// when multiple tiles share short space; a two-line name takes a taller row.
fn tile_row_h(dense: bool, two_line: bool) -> (f32, f32) {
    match (dense, two_line) {
        (false, false) => (28.0, 26.0),
        (false, true) => (28.0, 38.0),
        (true, false) => (26.0, 23.0),
        (true, true) => (26.0, 36.0),
    }
}

/// The lowest a tile gets: its head, the table's heading and [`TILE_ROWS`] rows (two-line ones when its names wrap),
/// `gap` apart (the theme's spacing; dense rows have [`DENSE_GAP`]).
fn tile_floor(dense: bool, two_line: bool, gap: f32) -> f32 {
    tile_with_rows(dense, two_line, gap, TILE_ROWS)
}

/// A tile's height with its head, the table's heading and `rows` goods rows.
fn tile_with_rows(dense: bool, two_line: bool, gap: f32, rows: f32) -> f32 {
    let (head, row) = tile_row_h(dense, two_line);
    let gap = if dense { DENSE_GAP } else { gap };
    TILE_CHROME_H + head + gap + rows * (row + gap)
}

/// A tile's height when `rows` rows of tiles share `h`, `gap` apart. Two rows or more keep `floor` each (a tile with
/// [`TILE_ROWS`] goods) and their area scrolls; one row takes the height there is, its tables scrolling inside the tiles,
/// as scrolling the page would only show a tile's lower half. `least` is that row's own floor, for a window too low.
fn tile_height(h: f32, rows: usize, gap: f32, floor: f32, least: f32) -> f32 {
    let share = (h - gap * (rows.max(1) as f32 - 1.0)) / rows.max(1) as f32;
    share.max(if rows <= 1 { least } else { floor })
}

/// Whether the Station tab is short of room for `n` markets in `w` × `h` (the tab's content, under its tabs): when the
/// roomy layout (the labelled filter card, the sentence under it, roomy rows) would leave a row of tiles too low for
/// [`TILE_ROWS`] goods. Then the filter card becomes one slim row and the rows dense. Decided from the room alone, never
/// from what the compact layout makes of it, so a window dragged to some size doesn't flip between the two.
fn station_compact(n: usize, w: f32, h: f32, gap: f32, row_gap: f32) -> bool {
    if n == 0 {
        return false;
    }
    let area = h - ROOMY_CHROME_H;
    let cols = tile_columns(n, w, area, gap);
    let rows = n.div_ceil(cols) as f32;
    let tile_w = (w - gap * (cols as f32 - 1.0)) / cols as f32;
    (area - gap * (rows - 1.0)) / rows < tile_floor(false, tile_w < TILE_TWO_LINE_W, row_gap)
}

/// The least room a commodity's name keeps, and below which names take two lines.
const NAME_MIN: f32 = 110.0;
/// The pin's column.
const PIN_W: f32 = 22.0;
/// A dense tile's metrics when its names would otherwise lose a column: the pin's column and the gap between columns.
const TIGHT_PIN_W: f32 = 18.0;
const TIGHT_GAP: f32 = 4.0;
/// The room a name keeps beside Stock, Demand or Avg when not every name fits whole: longer names end in an ellipsis
/// (the whole name in their tooltip). Below it the column gives way.
const NAME_CUT_MIN: f32 = 120.0;
/// A price column's narrowest, whatever it holds.
const PRICE_MIN_W: f32 = 48.0;
/// A table heading's look, as `widgets::th_sort` writes it: for sizing a column to its heading.
const TH_LOOK: Role = role::LABEL.semibold();

/// Which of a goods table's columns show in `w`, and how wide the name's is.
#[derive(Debug, Clone, Copy, PartialEq)]
struct TileCols {
    name_w: f32,
    /// The prices: a side shows when some row has a price on it ([`TileWidths::has_buy`]).
    buy: bool,
    sell: bool,
    /// Stock beside Buy, Demand beside Sell, how far from the galactic average.
    stock: bool,
    demand: bool,
    avg: bool,
    /// The name's column is too narrow for most names on one line: they wrap.
    two_line: bool,
    /// The price columns: as wide as their figures, narrower only where a single column of tiles is too narrow for a
    /// name's longest word otherwise (a word is never split).
    buy_w: f32,
    sell_w: f32,
    /// Best prices' capsules carry the tick ([`capsule`]).
    tick: bool,
    /// Names longer than the column end in an ellipsis: a column kept beside them ([`NAME_CUT_MIN`]).
    cut: bool,
    /// The pin's column and the gap between columns.
    pin_w: f32,
    gap: f32,
}

/// The widths a goods table's columns need: each as wide as its widest figure or its heading ([`goods_widths`]).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct TileWidths {
    /// The prices with their best on a capsule with the tick, and on one without ([`capsule`]).
    buy: f32,
    sell: f32,
    buy_plain: f32,
    sell_plain: f32,
    stock: f32,
    demand: f32,
    avg: f32,
    /// The longest name.
    name: f32,
    /// The longest single word of a name: the narrowest a name's column gets.
    word: f32,
    /// Between columns.
    gap: f32,
    /// What the goods hold: some row has a price to buy at (Buy and Stock), to sell at (Sell and Demand), a galactic
    /// average on a side shown (Avg). A column with nothing in it isn't drawn.
    has_buy: bool,
    has_sell: bool,
    has_avg: bool,
}

/// The optional columns a goods table tries (Stock, Demand, Avg), most wanted first: Avg goes first (a seller needs
/// the demand more than how the price compares with the average), then Stock, then Demand, so Avg never shows without
/// every quantity the goods have. A set the goods leave nothing of is skipped.
const EXTRAS: [(bool, bool, bool); 3] = [(true, true, true), (true, true, false), (false, true, false)];

/// A goods table's columns in `w` (`dense`: the compact state's tiles). The prices always, each side only where some
/// row trades on it. Then as many of Stock, Demand and Avg as fit, in [`EXTRAS`]' order: each set while every name
/// fits whole beside it (with the best prices' ticks, else on capsules without them, else (dense) with a narrower pin
/// column and gaps: [`TIGHT_PIN_W`], [`TIGHT_GAP`]), or failing that while the name keeps [`NAME_CUT_MIN`], longer
/// names ending in an ellipsis. Names are cut before a column goes. What gives way stays in the prices' and names'
/// tooltips. With none of them, names take two lines when the name is left less than [`NAME_MIN`] (only in a single
/// column of tiles: [`fit_columns`] takes a column fewer first); even then the name keeps its longest word whole, the
/// prices giving way.
fn tile_cols(w: f32, c: TileWidths, dense: bool) -> TileCols {
    let roomy = (PIN_W, c.gap);
    let tight = if dense { (TIGHT_PIN_W, TIGHT_GAP.min(c.gap)) } else { roomy };
    let whole = c.name.max(NAME_MIN);
    let mut tried: Vec<(bool, bool, bool)> = Vec::new();
    for (stock, demand, avg) in EXTRAS {
        let set = (stock && c.has_buy, demand && c.has_sell, avg && c.has_avg);
        if set == (false, false, false) || tried.contains(&set) {
            continue;
        }
        tried.push(set);
        for (tick, metrics) in [(true, roomy), (false, roomy), (false, tight)] {
            let t = cols_for(w, c, set, tick, metrics);
            if t.name_w >= whole {
                return t;
            }
        }
        let t = cols_for(w, c, set, false, tight);
        if t.name_w >= NAME_CUT_MIN {
            return TileCols { cut: true, ..t };
        }
    }
    // The prices alone: as before, so a tile whose names would break still takes a column fewer ([`fit_columns`]).
    cols_for(w, c, (false, false, false), true, roomy)
}

/// [`tile_cols`] for one set of optional columns (Stock, Demand, Avg), the capsules with or without the tick, and
/// metrics (the pin's column, the gap): the name takes what's left.
fn cols_for(w: f32, c: TileWidths, (stock, demand, avg): (bool, bool, bool), tick: bool, (pin_w, gap): (f32, f32)) -> TileCols {
    let (buy, sell) = if tick { (c.buy, c.sell) } else { (c.buy_plain, c.sell_plain) };
    let (buy, sell) = (if c.has_buy { buy } else { 0.0 }, if c.has_sell { sell } else { 0.0 });
    // Each column shown with the gap before it; the name after the pin's.
    let shown = [(c.has_buy, buy), (stock, c.stock), (c.has_sell, sell), (demand, c.demand), (avg, c.avg)];
    let used: f32 = shown.iter().filter(|s| s.0).map(|s| s.1 + gap).sum();
    let name_w = w - pin_w - gap - used;
    // Short of a name's longest word: the prices give up what it lacks, half each (all of it when there's one).
    let short = (c.word - name_w).max(0.0);
    let share = if c.has_buy && c.has_sell { short / 2.0 } else { short };
    TileCols {
        name_w: name_w.max(c.word),
        buy: c.has_buy,
        sell: c.has_sell,
        stock,
        demand,
        avg,
        two_line: name_w < NAME_MIN,
        buy_w: if c.has_buy { buy - share } else { 0.0 },
        sell_w: if c.has_sell { sell - share } else { 0.0 },
        tick,
        cut: false,
        pin_w,
        gap,
    }
}

/// The tiles' padding beside their goods table: the card's margins (16 and 8).
const TILE_PAD_W: f32 = 16.0 + 8.0;

/// How many columns `n` tiles take in a `w`-wide area, from [`tile_columns`]' `cols`: one fewer while the shared column
/// widths would leave a tile's names less than [`NAME_MIN`] (names on two lines), down to one; balanced again after.
/// Wide tiles in fewer columns that scroll beat narrow ones whose names break. `beside` is what a goods table loses to
/// its tile's padding and scroll bar. Decided from the room and the widths, never from the result.
fn fit_columns(n: usize, cols: usize, w: f32, gap: f32, beside: f32, widths: TileWidths, dense: bool) -> usize {
    let mut cols = cols.max(1);
    while cols > 1 && tile_cols((w - gap * (cols as f32 - 1.0)) / cols as f32 - beside, widths, dense).two_line {
        cols -= 1;
    }
    n.max(1).div_ceil(n.max(1).div_ceil(cols))
}
/// How often the open markets are read again from the database while the Station tab shows.
const TILES_EVERY: std::time::Duration = std::time::Duration::from_secs(10);
/// How long a market just opened stays lit.
const FLASH: f32 = 1.6;

/// The Station tab: on the left a list of markets to open (a search, the station you're docked at, this system's
/// stations and carriers, the ones opened lately); on the right up to eight markets side by side, tiled to the window.
fn station_tab(ui: &mut Ui, gs: &GameState, db: &GalaxyDb, st: &mut MarketUi) -> Option<Nav> {
    refresh_tiles(ui.ctx(), db, st);
    let full = ui.available_rect_before_wrap();
    let gap = crate::widgets::GAP;
    let list = st.prefs.tiles_list;
    let list_w = LIST_W.min(full.width() * 0.45);
    if list {
        let rect = egui::Rect::from_min_size(full.min, egui::vec2(list_w, full.height()));
        let mut c = ui.new_child(egui::UiBuilder::new().id_salt("station-list").max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
        market_list(&mut c, gs, db, st);
    }
    let tiles = if list { egui::Rect::from_min_max(egui::pos2(full.left() + list_w + gap, full.top()), full.max) } else { full };
    let mut c = ui.new_child(egui::UiBuilder::new().id_salt("station-tiles").max_rect(tiles).layout(egui::Layout::top_down(egui::Align::Min)));
    let nav = market_tiles(&mut c, gs, st);
    ui.advance_cursor_after_rect(full);
    nav
}

/// Reads the open markets again when they change and every few seconds (sooner after the game writes a market: see
/// [`show`]).
fn refresh_tiles(ctx: &egui::Context, db: &GalaxyDb, st: &mut MarketUi) {
    if st.prefs.tiles.is_empty() {
        return;
    }
    let ids = st.prefs.tiles.clone();
    let now = std::time::Instant::now();
    let stale = st.tiles_at.is_none_or(|t| t.elapsed() > TILES_EVERY);
    let again = st.tiles_again.is_some_and(|t| t <= now);
    if let Some(t) = st.tiles_again.filter(|t| *t > now) {
        ctx.request_repaint_after(t - now);
    }
    if (st.tiles_key.as_ref() != Some(&ids) || stale || again) && !st.tiles_live.busy() {
        if again {
            st.tiles_again = None;
        }
        st.tiles_key = Some(ids.clone());
        st.tiles_at = Some(now);
        let db = db.clone();
        st.tiles_live.run(ctx, move || {
            let mut out = FxHashMap::default();
            for id in ids {
                out.insert(id, db.station_market(id).map_err(|e| e.to_string())?);
            }
            Ok(out)
        });
    }
    ctx.request_repaint_after(TILES_EVERY);
}

/// A heading in the Station tab's list (`role::LABEL`), with room for a button on its right.
fn list_heading(ui: &mut Ui, text: &str, right: impl FnOnce(&mut Ui)) {
    ui.add_space(space::S12);
    ui.horizontal(|ui| {
        ui.set_min_height(28.0);
        ui.add(egui::Label::new(role::LABEL.text(text)).truncate());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), right);
    });
    ui.add_space(space::S4);
}

/// The line under a name in the Station tab's list: its words, and a freshness dot before them when they say how old
/// its market is (`widgets::freshness`'s colours). `tail` ends the line and is never cut short: in a narrow list the
/// words before it give up their room ("Planetary Outpost · 112 g… · 12 h ago"), so a long station kind can't hide how
/// old the prices are.
struct ListLine {
    text: String,
    tail: String,
    dot: Option<Color32>,
}

impl ListLine {
    fn whole(&self) -> String {
        format!("{}{}", self.text, self.tail)
    }
}

/// A row of the Station tab's list (the name cell's anatomy): its kind on a 28-pt icon tile, its name in Medium (a
/// carrier's with who may dock as a tag, when `access` is given: `Some(None)` for never reported), the line under it,
/// and a tick when its market is open (a plus while hovered). `open_able`: it has a market to open; otherwise its name is
/// `DIM` and it doesn't react.
fn list_row(ui: &mut Ui, name: &str, kind: &str, access: Option<Option<&str>>, line: &ListLine, open: bool, open_able: bool) -> egui::Response {
    const H: f32 = 44.0;
    const TILE: f32 = 28.0;
    let sense = if open_able { egui::Sense::click() } else { egui::Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), H), sense);
    let resp = if open_able { resp.on_hover_cursor(egui::CursorIcon::PointingHand) } else { resp };
    if !ui.is_rect_visible(rect) {
        return resp;
    }
    let p = ui.painter().clone();
    if open {
        p.rect_filled(rect, corner::CONTROL, pal::CARD_HI);
    } else if open_able && resp.hovered() {
        p.rect_filled(rect, corner::CONTROL, pal::FIELD);
    }
    let mark = if open {
        Some((icon::CHECK_CIRCLE, pal::ACCENT))
    } else if open_able && resp.hovered() {
        Some((icon::PLUS_CIRCLE, pal::DIM))
    } else {
        None
    };
    if let Some((glyph, col)) = mark {
        p.text(egui::pos2(rect.right() - 16.0, rect.center().y), egui::Align2::CENTER_CENTER, glyph, egui::FontId::proportional(17.0), col);
    }
    let tile = egui::Rect::from_min_size(egui::pos2(rect.left() + space::S8, rect.center().y - TILE / 2.0), egui::vec2(TILE, TILE));
    let mut t = ui.new_child(egui::UiBuilder::new().max_rect(tile));
    widgets::icon_tile(&mut t, kind, TILE, if open_able { pal::TEXT } else { pal::DIM });
    let left = tile.right() + space::S12;
    let room = (rect.right() - 34.0 - left).max(40.0);
    // The tag first, so the name gives up room before it does.
    let tag_w = access.map_or(0.0, |a| widgets::badge_size(ui, access_tag(a).0).x + space::S8);
    let ink = if open_able { pal::TEXT } else { pal::DIM };
    let title = one_line(ui, name, NAME.with_color(ink), room - tag_w);
    let dot_w = if line.dot.is_some() { 7.0 + 6.0 } else { 0.0 };
    let tail = one_line(ui, &line.tail, FOOT, room - dot_w);
    let sub = one_line(ui, &line.text, FOOT, (room - dot_w - tail.size().x).max(0.0));
    let cut = title.elided || sub.elided || tail.elided;
    let top = rect.center().y - (title.size().y + 2.0 + sub.size().y.max(tail.size().y)) / 2.0;
    let (title_w, title_h) = (title.size().x, title.size().y);
    p.galley(egui::pos2(left, top), title, ink);
    let under = top + title_h + 2.0;
    if let Some(dot) = line.dot {
        p.circle_filled(egui::pos2(left + 3.5, under + sub.size().y.max(tail.size().y) / 2.0), 3.5, dot);
    }
    let sub_w = sub.size().x;
    p.galley(egui::pos2(left + dot_w, under), sub, pal::DIM);
    p.galley(egui::pos2(left + dot_w + sub_w, under), tail, pal::DIM);
    // Cut short: the whole name and line on hover.
    let resp = if cut { resp.on_hover_text(format!("{name}\n{}", line.whole())) } else { resp };
    if let Some(a) = access {
        let size = widgets::badge_size(ui, access_tag(a).0);
        let at = egui::Rect::from_min_size(egui::pos2(left + title_w + space::S8, top + (title_h - size.y) / 2.0), size);
        let mut b = ui.new_child(egui::UiBuilder::new().max_rect(at.expand(1.0)).layout(egui::Layout::left_to_right(egui::Align::Center)));
        access_badge(&mut b, a);
    }
    resp
}

/// What a market says under its name in the list after `lead` (its kind, a note): how many goods it trades and how old
/// its prices are, with the freshness dot.
fn market_line(lead: &str, s: &StationInfo) -> ListLine {
    if s.market_updated_unix <= 0 {
        return ListLine { text: format!("{lead}no market in the database"), tail: String::new(), dot: None };
    }
    ListLine { text: format!("{lead}{} goods", s.commodity_count), tail: format!(" · {}", widgets::age_text(age_secs(s.market_updated_unix))), dot: Some(age(s.market_updated_unix).1) }
}

/// A plain line under a name in the list.
fn plain(text: &str) -> ListLine {
    ListLine { text: text.to_string(), tail: String::new(), dot: None }
}

/// A station's icon in the list, from its kind.
fn list_icon(carrier: bool, station_type: Option<&str>) -> &'static str {
    let kind = station_type.and_then(nexus_galaxy::StationKind::parse);
    Place { carrier: carrier || kind.is_some_and(|k| k.is_carrier()), settlement: kind.is_some_and(|k| k.is_settlement()), planetary: kind.is_some_and(|k| k.is_planetary()), ..Default::default() }.icon()
}

/// The Station tab's list, in a card: a search for any station or carrier, the station you're docked at, this system's
/// stations and carriers (only those with a market in the database unless asked), and the markets opened lately. A click
/// opens one.
fn market_list(ui: &mut Ui, gs: &GameState, db: &GalaxyDb, st: &mut MarketUi) {
    let mut open: Vec<u64> = Vec::new();
    let mut open_here: Option<Vec<u64>> = None;
    let card_dump = widgets::card_frame().inner_margin(egui::Margin { left: space::S12 as i8, right: space::S12 as i8, top: space::S16 as i8, bottom: space::S12 as i8 }).show(ui, |ui| {
        ui.set_min_size(ui.available_size());
        ui.label(role::PANEL_TITLE.text("Markets"));
        ui.add_space(space::S8);
        if let Some(id) = station_search(ui, db, st) {
            open.push(id);
        }
        egui::ScrollArea::vertical().id_salt("station-list-scroll").auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            let tiles = &st.prefs.tiles;
            // The station you're docked at (one row, the line under its name saying so: no heading of its own, so the
            // list starts a line higher), or else the last market the game showed you.
            let docked = gs.location.station.as_ref().filter(|s| gs.location.docked && s.market_id != 0);
            match (docked, &gs.market) {
                (Some(s), _) => {
                    let carrier = nexus_galaxy::StationKind::parse(&s.station_type).is_some_and(|k| k.is_carrier());
                    let access = carrier.then(|| {
                        gs.market
                            .as_ref()
                            .filter(|m| m.market_id == s.market_id)
                            .and_then(|m| m.carrier_docking_access.as_deref())
                            .filter(|a| !a.trim().is_empty())
                            .or_else(|| {
                                [&gs.carrier, &gs.squadron_carrier]
                                    .into_iter()
                                    .find(|c| c.id == Some(s.market_id))
                                    .map(|c| c.docking_access.as_str())
                                    .filter(|a| !a.trim().is_empty())
                            })
                    });
                    let line = plain(&format!("Docked here · {}", gs.location.system));
                    if list_row(ui, &s.name, list_icon(carrier, Some(&s.station_type)), access, &line, tiles.contains(&s.market_id), true).clicked() {
                        open.push(s.market_id);
                    }
                }
                (None, Some(m)) if m.market_id != 0 => {
                    list_heading(ui, "Last market you opened", |_| {});
                    // Its time is the tail, never cut by a long system name.
                    let when = ListLine { text: m.star_system.clone(), tail: format!(" · {}", m.timestamp.to_local_string("%d %b %H:%M")), dot: None };
                    if list_row(ui, &m.station_name, icon::HEXAGON, None, &when, tiles.contains(&m.market_id), true).clicked() {
                        open.push(m.market_id);
                    }
                }
                _ => {}
            }
            here_list(ui, gs, db, st, docked.map(|s| s.market_id), &mut open, &mut open_here);
            if !st.prefs.recent_markets.is_empty() {
                list_heading(ui, "Opened lately", |_| {});
                for r in &st.prefs.recent_markets {
                    let kind = if r.carrier { icon::ANCHOR } else { icon::HEXAGON };
                    if list_row(ui, &r.name, kind, None, &plain(&r.system), st.prefs.tiles.contains(&r.market_id), true).clicked() {
                        open.push(r.market_id);
                    }
                }
            }
            ui.add_space(space::S12);
            widgets::footnote(ui, "A station's name anywhere on the Market page opens its market here too.");
        });
    });
    crate::layout_dump::mark(ui, "card_raw", card_dump.response.rect);
    if let Some(ids) = open_here {
        // In place of the markets open now: the one you're docked at, then this system's.
        let mut tiles: Vec<u64> = st.docked_market.into_iter().collect();
        for id in ids {
            if tiles.len() >= MAX_TILES {
                break;
            }
            if !tiles.contains(&id) {
                tiles.push(id);
            }
        }
        st.tiles_fresh.extend(tiles.iter().filter(|t| !st.prefs.tiles.contains(t)));
        st.prefs.tiles = tiles;
    }
    for id in open {
        st.open_tile(id, false);
    }
}

/// The search at the top of the Station tab's list: any station or carrier the database knows, by the start of its name
/// (a carrier goes by its ID, such as J7F-10F). Returns the market picked.
fn station_search(ui: &mut Ui, db: &GalaxyDb, st: &mut MarketUi) -> Option<u64> {
    let typed = st.station_find.trim().to_string();
    if typed.chars().count() >= 2 && typed != st.station_found_for && !st.station_found.busy() {
        st.station_found_for.clone_from(&typed);
        let db = db.clone();
        st.station_found.run(ui.ctx(), move || db.find_stations(&typed, 12).map_err(|e| e.to_string()));
    }
    let found: &[StationInfo] = match &st.station_found.last {
        Some(Ok(v)) => v,
        _ => &[],
    };
    let width = ui.available_width();
    // Names repeat across systems: each suggestion carries its system, so the one picked is the one opened.
    let label = |s: &StationInfo| format!("{} ({})", s.name, s.system);
    let c = widgets::autocomplete(ui, "station-find", &mut st.station_find, "Open a station or carrier ID…", width, |t| {
        let q = t.trim().to_lowercase();
        if q.chars().count() < 2 {
            return Vec::new();
        }
        found
            .iter()
            .filter(|s| s.name.to_lowercase().starts_with(&q))
            .map(|s| {
                let what = if s.market_updated_unix > 0 { format!("{} goods", s.commodity_count) } else { "no market".to_string() };
                Suggestion { text: label(s), detail: what, starred: false }
            })
            .collect()
    });
    if let Some(Err(e)) = &st.station_found.last
        && st.station_find.trim().chars().count() >= 2
    {
        widgets::banner(ui, widgets::Tone::Danger, "The search failed", e);
    }
    let picked = c.picked.and_then(|p| found.iter().find(|s| label(s) == p).map(|s| s.market_id));
    if picked.is_some() {
        st.station_find.clear();
    }
    picked
}

/// The list's section for this system: its stations, then the carriers the game listed since you arrived, then those the
/// database still places here. Only markets the database has are listed until asked for the rest. "Open all" (and a
/// screenshot run's first frame) asks for this system's markets side by side, through `open_here`.
fn here_list(ui: &mut Ui, gs: &GameState, db: &GalaxyDb, st: &mut MarketUi, docked: Option<u64>, open: &mut Vec<u64>, open_here: &mut Option<Vec<u64>>) {
    let listed = carriers_here(gs);
    let key = (gs.location.system_address, listed.iter().map(|(_, c)| c.clone()).collect::<Vec<_>>());
    let stale = st.here_at.is_none_or(|t| t.elapsed() > std::time::Duration::from_secs(60));
    if (st.here_key.as_ref() != Some(&key) || stale) && !st.here.busy() {
        st.here_key = Some(key.clone());
        st.here_at = Some(std::time::Instant::now());
        let db = db.clone();
        let job = key.clone();
        st.here.run(ui.ctx(), move || {
            let mut known = FxHashMap::default();
            for c in &job.1 {
                if let Some(s) = db.find_stations(c, 4).map_err(|e| e.to_string())?.into_iter().find(|s| s.is_carrier && s.name.eq_ignore_ascii_case(c)) {
                    known.insert(c.clone(), s);
                }
            }
            let recorded = db.stations_in_system(job.0).map_err(|e| e.to_string())?;
            Ok((known, recorded))
        });
    }
    let system = if gs.location.system.is_empty() { "this system".to_string() } else { gs.location.system.clone() };
    // Only this system's answer (right after a jump the last one is still the previous system's); while the same question
    // is asked again, the answer before stays.
    let view = match &st.here.last {
        Some(Ok(v)) if st.here_for.as_ref() == Some(&key) => Some(v),
        Some(Err(e)) if st.here_for.as_ref() == Some(&key) => {
            // Said, not a spinner that never stops: it's asked again in a minute.
            list_heading(ui, &format!("In {system}"), |_| {});
            widgets::banner(ui, widgets::Tone::Danger, "This system's markets couldn't be read", e);
            return;
        }
        _ => None,
    };
    let Some((known, recorded)) = view else {
        list_heading(ui, &format!("In {system}"), |ui| {
            ui.spinner();
        });
        return;
    };
    let has_market = |s: &StationInfo| s.market_updated_unix > 0;
    let mut stations: Vec<&StationInfo> = recorded.iter().filter(|s| !s.is_carrier && Some(s.market_id) != docked).collect();
    stations.sort_by(|a, b| has_market(b).cmp(&has_market(a)).then_with(|| cmp_text(&a.name, &b.name)));
    // A carrier you're docked at is the list's first row already.
    let gone: Vec<&StationInfo> = recorded.iter().filter(|s| s.is_carrier && Some(s.market_id) != docked && !listed.iter().any(|(_, c)| c.eq_ignore_ascii_case(&s.name))).collect();
    // The game names a carrier you dock at by its ID, as it lists it.
    let docked_name = gs.location.station.as_ref().filter(|_| docked.is_some()).map(|s| s.name.as_str());
    let mut carriers: Vec<(&str, Option<&StationInfo>)> = listed
        .iter()
        .filter(|(_, cs)| !docked_name.is_some_and(|n| n.eq_ignore_ascii_case(cs)))
        .map(|(name, cs)| (name.as_str(), known.get(cs)))
        .filter(|(_, s)| docked.is_none() || s.map(|s| s.market_id) != docked)
        .collect();
    carriers.sort_by(|a, b| a.1.is_some_and(has_market).cmp(&b.1.is_some_and(has_market)).reverse().then_with(|| cmp_text(a.0, b.0)));
    // The markets that can be opened here, in list order.
    let openable: Vec<u64> = stations
        .iter()
        .copied()
        .chain(carriers.iter().filter_map(|c| c.1))
        .chain(gone.iter().copied())
        .filter(|s| has_market(s))
        .map(|s| s.market_id)
        .collect();
    let unknown = stations.iter().filter(|s| !has_market(s)).count() + carriers.iter().filter(|c| !c.1.is_some_and(has_market)).count();
    if std::mem::take(&mut st.autorun) {
        // A screenshot run of the Station tab: four markets side by side, this system's first, then the nearest
        // stations'; or (`station-5`) the five nearest orbital stations, whose markets report galactic averages.
        let n = st.shot_markets;
        let orbital = n == 5;
        let mut ids: Vec<u64> = if orbital { Vec::new() } else { openable.iter().copied().take(n).collect() };
        if let Some(origin) = gs.location.star_pos.filter(|_| ids.len() < n) {
            let q = StationQuery { origin, services: Services::MARKET, limit: if orbital { 60 } else { 12 }, ..Default::default() };
            for h in db.stations_near(&q).unwrap_or_default() {
                let fits = !orbital || !(h.station.is_planetary || h.station.is_carrier || h.station.is_odyssey_settlement);
                if ids.len() < n && fits && h.station.commodity_count > 5 && !ids.contains(&h.station.market_id) {
                    ids.push(h.station.market_id);
                }
            }
        }
        *open_here = Some(ids);
        // As the forum report had them: three across, without the list.
        if orbital {
            st.prefs.tiles_list = false;
        }
    }
    let all = st.prefs.tiles_unknown;
    list_heading(ui, &format!("In {system}"), |ui| {
        if openable.len() >= 2 && widgets::button(ui, "Open all").on_hover_text("This system's markets side by side, up to eight, in place of the ones open now (the one you're docked at stays)").clicked() {
            *open_here = Some(openable.clone());
        }
    });
    let tiles = &st.prefs.tiles;
    for s in &stations {
        if !all && !has_market(s) {
            continue;
        }
        let kind = s.station_type.as_deref().map(|t| format!("{t} · ")).unwrap_or_default();
        if list_row(ui, &s.name, list_icon(false, s.station_type.as_deref()), None, &market_line(&kind, s), tiles.contains(&s.market_id), has_market(s)).clicked() {
            open.push(s.market_id);
        }
    }
    for (name, s) in &carriers {
        match s {
            Some(s) if all || has_market(s) => {
                if list_row(ui, name, icon::ANCHOR, Some(s.carrier_docking_access.as_deref()), &market_line("", s), tiles.contains(&s.market_id), has_market(s)).clicked() {
                    open.push(s.market_id);
                }
            }
            None if all => {
                list_row(ui, name, icon::ANCHOR, None, &plain("market not in the database"), false, false);
            }
            _ => {}
        }
    }
    for s in gone.iter().filter(|s| has_market(s)) {
        // Missing from a list the game has made: probably gone. With no list yet, nothing is known.
        let lead = if listed.is_empty() { "not listed yet this visit · " } else { "not seen since you arrived · " };
        let r = list_row(ui, &s.name, icon::ANCHOR, Some(s.carrier_docking_access.as_deref()), &market_line(lead, s), tiles.contains(&s.market_id), true);
        let r = r.on_hover_text(if listed.is_empty() {
            "The database places this carrier here; the game hasn't listed any carrier yet this visit."
        } else {
            "The database places this carrier here, but the game hasn't listed it since you arrived: it has probably jumped away. Its market is the last one reported."
        });
        if r.clicked() {
            open.push(s.market_id);
        }
    }
    if unknown > 0 {
        ui.add_space(space::S8);
        let mut shown = all;
        let what = if all { "Without a known market".to_string() } else { format!("{unknown} more without a known market") };
        let r = ui.scope(|ui| widgets::disclosure(ui, &mut shown, &what));
        r.response.on_hover_text("Elite Nexus knows a market once a commander who shares data, or you, opened it (or the Spansh import had it). Without one there's nothing to open yet.");
        if r.inner {
            st.prefs.tiles_unknown = shown;
        }
    }
    if stations.is_empty() && carriers.is_empty() && gone.is_empty() {
        ui.add_space(space::S8);
        widgets::footnote(ui, "The database knows no station here.");
    }
    if listed.is_empty() {
        ui.add_space(space::S8);
        widgets::footnote(ui, "The game lists a system's carriers as they show up in your navigation panel: on arrival, or when you drop out of supercruise. None has been listed yet this visit.");
    }
}

/// The best price among the open markets for each good: the lowest to buy at and the highest to sell at, with how many
/// open markets trade it that way (a best among one is no best).
#[derive(Clone, Copy, Default)]
struct Best {
    buy: i64,
    buys: u8,
    sell: i64,
    sells: u8,
}

fn best_prices(live: Option<&FxHashMap<u64, Option<StationMarket>>>, tiles: &[u64]) -> FxHashMap<String, Best> {
    let mut out: FxHashMap<String, Best> = FxHashMap::default();
    let Some(live) = live else { return out };
    for id in tiles {
        let Some(Some(m)) = live.get(id) else { continue };
        for i in &m.items {
            let b = out.entry(i.symbol.clone()).or_default();
            if i.buy > 0 && i.stock > 0 {
                b.buy = if b.buys == 0 { i.buy } else { b.buy.min(i.buy) };
                b.buys = b.buys.saturating_add(1);
            }
            if i.sell > 0 && i.demand > 0 {
                b.sell = b.sell.max(i.sell);
                b.sells = b.sells.saturating_add(1);
            }
        }
    }
    out
}

/// What every market tile needs to know besides its own market.
struct TileCtx<'a> {
    origin: Option<[f64; 3]>,
    prefs: &'a MarketPrefs,
    /// The best prices, the columns' widths and each tile's goods in order.
    cache: &'a TileCache,
    docked: Option<u64>,
    /// The market just opened and how lit it still is (1 to 0).
    flash: Option<(u64, f32)>,
    /// The compact state ([`station_compact`]): dense goods rows.
    dense: bool,
    /// Own personal/squadron carrier docking access from the journal, used when the market DB doesn't carry it yet.
    own_carrier_access: [Option<(u64, &'a str)>; 2],
}

impl<'a> TileCtx<'a> {
    fn carrier_access(&self, market_id: u64, db_access: Option<&'a str>) -> Option<&'a str> {
        db_access.or_else(|| {
            self.own_carrier_access
                .iter()
                .flatten()
                .find(|(id, a)| *id == market_id && !a.is_empty())
                .map(|(_, a)| *a)
        })
    }
}

/// What [`TileCache`] was worked out for: the markets open, which side they show, the goods filter (lower case),
/// whether they had loaded, and the sort.
#[derive(Debug, Clone, PartialEq)]
struct TileCacheKey {
    tiles: Vec<u64>,
    show: TileShow,
    filter: String,
    loaded: bool,
    sort: TableSort,
}

/// One tile's goods as it lists them: indexes into its market's items, in the order shown, and the columns they fill
/// ([`tile_sides`]).
#[derive(Debug, Clone, PartialEq)]
struct TileGoods {
    order: Vec<usize>,
    sides: (bool, bool, bool),
}

/// The Station tab's tiles worked out once for a [`TileCacheKey`] (and dropped when the markets are read again), so a
/// frame only draws: the best prices among the open markets, what the goods tables' columns need over every one of
/// them (tiles of one width show the same columns), and each market's goods filtered and sorted.
struct TileCache {
    key: TileCacheKey,
    best: FxHashMap<String, Best>,
    widths: TileWidths,
    goods: FxHashMap<u64, TileGoods>,
}

impl TileCache {
    fn new(ui: &Ui, live: Option<&FxHashMap<u64, Option<StationMarket>>>, key: TileCacheKey) -> TileCache {
        let best = best_prices(live, &key.tiles);
        let mut widths = TileWidths::default();
        let mut goods = FxHashMap::default();
        for (id, m) in live.into_iter().flat_map(|l| key.tiles.iter().filter_map(|id| Some((*id, l.get(id)?.as_ref()?)))) {
            let g = tile_goods(m, key.show, &key.filter, key.sort);
            if !g.order.is_empty() {
                let rows: Vec<&nexus_galaxy::MarketRow> = g.order.iter().map(|&k| &m.items[k]).collect();
                widths = widths.max(goods_widths(ui, &rows, &best, key.show));
            }
            goods.insert(id, g);
        }
        TileCache { key, best, widths, goods }
    }
}

const GOODS_TIP: &str = "Shows only the goods whose name or category holds this, in every market";
const SHOW_TIP: &str = "All the goods each market trades, only what it sells (where you buy), or only what it buys (where you sell).";
const TILE_SHOW: &[(TileShow, &str)] = &[(TileShow::All, "All goods"), (TileShow::Sells, "Buy here"), (TileShow::Buys, "Sell here")];

/// The list button and Close all, at the end of the filters.
fn tile_actions(ui: &mut Ui, p: &mut MarketPrefs, n: usize, close_all: &mut bool) {
    let tip = if p.tiles_list { "Hide the list of markets, for more room" } else { "Show the list of markets" };
    if widgets::icon_action(ui, icon::SIDEBAR_SIMPLE, tip).clicked() {
        p.tiles_list = !p.tiles_list;
    }
    if n > 0 && widgets::button(ui, "Close all").clicked() {
        *close_all = true;
    }
}

/// The Station tab's filters when room is short ([`station_compact`]): the same controls in one slim card without
/// their labels (they say it in their tooltips), how many markets are open at the right end, and what the tab shows in
/// the tooltip of an info icon beside that, in place of the sentence under the roomy card. Too narrow for one row, the
/// goods filter takes a row of its own above the rest; narrower still, Show takes the next.
fn tile_filters_slim(ui: &mut Ui, p: &mut MarketPrefs, filter: &mut String, close_all: &mut bool, what: &str, count: &str) {
    let n = p.tiles.len();
    let key = ui.id().with("station-slim-widths");
    let card_dump = widgets::card_frame().inner_margin(egui::Margin::symmetric(space::S16 as i8, space::S8 as i8)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        let width = ui.available_width();
        // Show's and the actions' widths as they were last frame. They're measured the same way in every layout, so the
        // choice between layouts can't flip from one frame to the next.
        let (show_w, acts_w): (f32, f32) = ui.data(|d| d.get_temp(key)).unwrap_or((0.0, 0.0));
        let count_w = text_width(ui, icon::INFO, role::SECONDARY) + space::S8 + text_width(ui, count, role::SECONDARY.tabular()) + 1.0;
        // The controls but the field, with the count and the gaps.
        let rest = show_w + space::S12 + acts_w + count_w + space::S24 + space::S12;
        let one_row = width - rest >= SLIM_FIELD_MIN;
        // Under the field: Show, the actions and the count on one row while they fit, else Show on a row of its own, so
        // nothing pushes the card (and the markets under it) past the page's edge.
        let two_rows = !one_row && width >= show_w + space::S12 + acts_w + space::S12 + count_w;
        let field_w = if one_row { (width - rest).min(200.0) } else { width };
        if !one_row {
            widgets::text_field(ui, filter, "Filter goods", field_w).on_hover_text(GOODS_TIP);
        }
        let mut measured = (show_w, acts_w);
        if !one_row && !two_rows {
            measured.0 = ui.horizontal(|ui| slim_show(ui, &mut p.tiles_show)).inner;
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = space::S8;
            if one_row {
                widgets::text_field(ui, filter, "Filter goods", field_w).on_hover_text(GOODS_TIP);
                ui.add_space(space::S12 - space::S8);
            }
            if one_row || two_rows {
                measured.0 = slim_show(ui, &mut p.tiles_show);
                ui.add_space(space::S12 - space::S8);
            }
            measured.1 = ui.scope(|ui| tile_actions(ui, p, n, close_all)).response.rect.width();
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| count_with_info(ui, what, count));
        });
        if (measured.0 - show_w).abs() > 0.5 || (measured.1 - acts_w).abs() > 0.5 {
            ui.data_mut(|d| d.insert_temp(key, measured));
            ui.ctx().request_repaint();
        }
    });
    crate::layout_dump::mark(ui, "card_raw", card_dump.response.rect);
}

/// A count with what the view shows behind an info icon just left of it (`DIM`, the sentence in its tooltip): a
/// results line's closed form as `widgets::note_icon` draws it. The slim row has no sentence to bring back, so this one
/// only explains: it takes no click.
fn count_with_info(ui: &mut Ui, what: &str, count: &str) {
    // Left to right at its own size, whichever way the row around it runs.
    let w = text_width(ui, icon::INFO, role::SECONDARY) + space::S8 + text_width(ui, count, role::SECONDARY.tabular()) + 1.0;
    ui.allocate_ui_with_layout(egui::vec2(w, ui.spacing().interact_size.y), egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = space::S8;
        ui.add(egui::Label::new(role::SECONDARY.with_color(pal::DIM).text(icon::INFO)).selectable(false)).on_hover_text(what);
        ui.label(role::SECONDARY.tabular().text(count));
    });
}

/// The slim row's Show, and how wide it is.
fn slim_show(ui: &mut Ui, show: &mut TileShow) -> f32 {
    ui.scope(|ui| widgets::segmented(ui, show, TILE_SHOW)).response.on_hover_text(SHOW_TIP).rect.width()
}

/// The goods filter's narrowest in the slim row before it takes a row of its own.
const SLIM_FIELD_MIN: f32 = 140.0;

enum TileAction {
    Close,
    Nav(Nav),
    Pin(Pin),
}

/// The open markets side by side under a filter card (the goods filter, which of them, the list and Close all) and a line
/// saying what they show. The tiles fill the room: as many columns as fit at [`TILE_MIN_W`], rows sharing the height,
/// and a last row's tiles sharing its width.
fn market_tiles(ui: &mut Ui, gs: &GameState, st: &mut MarketUi) -> Option<Nav> {
    // The Recent list learns the names of the markets opened, once they have loaded.
    if let Some(Ok(live)) = &st.tiles_live.last {
        for id in std::mem::take(&mut st.tiles_fresh) {
            match live.get(&id) {
                Some(Some(m)) => st.prefs.remember_market(&m.station),
                Some(None) => {}
                // Not loaded yet; one closed before it loaded is forgotten.
                None if st.prefs.tiles.contains(&id) => st.tiles_fresh.push(id),
                None => {}
            }
        }
    }
    let n = st.prefs.tiles.len();
    let room = ui.available_rect_before_wrap();
    let row_gap = ui.spacing().item_spacing.y;
    // Decided as if no text were closed: closing the legend under the markets (or the sentence under the card) only
    // gives the markets more rows, and never turns dense rows back into roomy ones, which would show fewer.
    let legend_gone = (foot_full(ui, room.width()) + widgets::GAP) * (1.0 - widgets::closable(ui, FRESHNESS_KEY));
    let compact = station_compact(n, room.width(), room.height() - legend_gone, widgets::GAP, row_gap);
    let what = if n >= 2 {
        "The markets side by side, read again every ten seconds: where two or more trade a good, the cheapest to buy and the best price to sell are marked. A column heading sorts them all."
    } else {
        "The market, read again every ten seconds. Open more beside it to compare their prices: the cheapest and the best are marked."
    };
    let count = format!("{n} of {MAX_TILES} open");
    let mut close_all = false;
    // What sits above the markets ends where they do (they keep the page's gutter for their scroll bar), with the
    // header bar.
    let above_w = (room.width() - widgets::GUTTER).max(0.0);
    // Keep the slim filter bar whenever at least one market is open, so the goods table gets the full vertical room
    // (20+ commodities without scrolling at 1600×1000).
    let slim_filters = compact || n > 0;
    ui.scope(|ui| {
        ui.set_max_width(above_w);
        let (p, filter) = (&mut st.prefs, &mut st.tile_filter);
        if slim_filters {
            tile_filters_slim(ui, p, filter, &mut close_all, what, &count);
        } else {
            widgets::filter_card(ui, |f| {
                f.field("Goods", GOODS_TIP, |ui| {
                    widgets::text_field(ui, filter, "Filter goods", 200.0);
                });
                f.field("Show", SHOW_TIP, |ui| {
                    widgets::segmented(ui, &mut p.tiles_show, TILE_SHOW);
                });
                f.action(|ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = space::S8;
                        tile_actions(ui, p, n, &mut close_all);
                    });
                });
            });
        }
    });
    if close_all {
        st.prefs.tiles.clear();
    }
    if n == 0 {
        ui.scope(|ui| {
            ui.set_max_width(above_w);
            message_card(
                ui,
                icon::STOREFRONT,
                "No market open",
                "Pick one in the list, search for a station or carrier, or click a station's name anywhere on the Market page. Up to eight open side by side, and a market you open in the game opens here by itself.",
            );
        });
        return None;
    }
    let live = match &st.tiles_live.last {
        Some(Ok(l)) => Some(l),
        _ => None,
    };
    // (Scopes only around what is there: an empty one would still add a gap.)
    if !slim_filters {
        widgets::page_gap(ui);
        ui.scope(|ui| {
            ui.set_max_width(above_w);
            widgets::results_note(ui, STATION_NOTE_KEY, what, "", &count);
        });
    }
    widgets::page_gap(ui);
    if let Some(Err(e)) = &st.tiles_live.last {
        ui.scope(|ui| {
            ui.set_max_width(above_w);
            widgets::banner(ui, widgets::Tone::Danger, "The markets couldn't be read", e);
        });
    }
    let tiles = st.prefs.tiles.clone();
    let filter = st.tile_filter.trim().to_lowercase();
    let flash = st.tile_flash.and_then(|(id, t)| {
        let left = 1.0 - t.elapsed().as_secs_f32() / FLASH;
        (left > 0.0).then_some((id, left))
    });
    if flash.is_some() {
        ui.ctx().request_repaint();
    }
    let mut sort = TableSort::load(ui, "db-market");
    let key = TileCacheKey { tiles: tiles.clone(), show: st.prefs.tiles_show, filter, loaded: live.is_some(), sort };
    if st.tile_cache.as_ref().is_none_or(|c| c.key != key) {
        st.tile_cache = Some(TileCache::new(ui, live, key));
    }
    let cache = st.tile_cache.as_ref()?;
    let own_carrier_access = [
        gs.carrier.id.map(|id| (id, gs.carrier.docking_access.as_str())),
        gs.squadron_carrier.id.map(|id| (id, gs.squadron_carrier.docking_access.as_str())),
    ];
    let cx = TileCtx { origin: gs.location.star_pos, prefs: &st.prefs, cache, docked: st.docked_market, flash, dense: compact, own_carrier_access };
    let widths = cache.widths;
    let area = ui.available_rect_before_wrap();
    let gap = widgets::GAP;
    // The tiles' width inside the scroll area's gutter; a goods table loses the tile's padding and its scroll bar.
    let inner_w = area.width() - widgets::GUTTER;
    let beside = TILE_PAD_W + ui.spacing().scroll.allocated_width();
    let cols = fit_columns(n, tile_columns(n, area.width(), area.height(), gap), inner_w, gap, beside, widths, compact);
    let rows = n.div_ceil(cols);
    // The narrowest tile sets the floor (its names may take two lines): in rows of tiles every tile shows its five rows,
    // and one row takes the height there is.
    let narrowest = (inner_w - gap * (cols as f32 - 1.0)) / cols as f32;
    let two_line = tile_cols(narrowest - beside, widths, compact).two_line;
    let least = tile_with_rows(compact, two_line, row_gap, TILE_LEAST_ROWS);
    let tile_h = tile_height(area.height(), rows, gap, tile_floor(compact, two_line, row_gap), least);
    let content_h = tile_h * rows as f32 + gap * (rows as f32 - 1.0);
    let mut acted: Option<(u64, TileAction)> = None;
    // Too many rows of tiles for the height: the tiles keep a usable height and the area scrolls.
    widgets::page_scroll(ui, "station-tiles-scroll", |ui| {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), content_h), egui::Sense::hover());
        for (i, id) in tiles.iter().enumerate() {
            let (r, c) = (i / cols, i % cols);
            let in_row = (n - r * cols).min(cols);
            let w = (rect.width() - gap * (in_row as f32 - 1.0)) / in_row as f32;
            let at = egui::pos2(rect.left() + c as f32 * (w + gap), rect.top() + r as f32 * (tile_h + gap));
            let tile = egui::Rect::from_min_size(at, egui::vec2(w, tile_h));
            let mut child = ui.new_child(egui::UiBuilder::new().id_salt(("market-tile", i)).max_rect(tile).layout(egui::Layout::top_down(egui::Align::Min)));
            // Nothing a tile holds spills onto its neighbours.
            child.set_clip_rect(tile.expand(2.0).intersect(ui.clip_rect()));
            if let Some(a) = market_tile(&mut child, *id, live.and_then(|l| l.get(id)), &cx, &mut sort) {
                acted = Some((*id, a));
            }
        }
    });
    match acted {
        Some((id, TileAction::Close)) => {
            st.prefs.tiles.retain(|t| *t != id);
            None
        }
        Some((_, TileAction::Pin(p))) => {
            st.prefs.toggle_pin(p);
            None
        }
        Some((_, TileAction::Nav(n))) => Some(n),
        None => None,
    }
}

/// One open market as a card: its name and kind, where it is and how fresh, and its goods in a table that scrolls inside
/// the card. A market just opened is outlined in the accent for a moment.
fn market_tile(ui: &mut Ui, id: u64, m: Option<&Option<StationMarket>>, cx: &TileCtx, sort: &mut TableSort) -> Option<TileAction> {
    let lit = cx.flash.filter(|(f, _)| *f == id).map(|(_, left)| left);
    let stroke = lit.map_or(egui::Stroke::NONE, |left| egui::Stroke::new(1.5, pal::ACCENT.gamma_multiply(left)));
    let mut action = None;
    let card_dump = egui::Frame::new()
        .fill(pal::CARD)
        .stroke(stroke)
        .corner_radius(corner::CARD)
        .inner_margin(egui::Margin { left: space::S16 as i8, right: space::S8 as i8, top: space::S12 as i8, bottom: space::S8 as i8 })
        .show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            match m {
                Some(Some(m)) => {
                    tile_header(ui, m, cx, &mut action);
                    ui.add_space(space::S4);
                    tile_table(ui, m, cx, sort, &mut action);
                }
                Some(None) => {
                    tile_close_only(ui, &mut action);
                    tile_note(ui, "Not in the database", "No market with this id is stored: it may have been a fleet carrier that has since been decommissioned.");
                }
                None => {
                    tile_close_only(ui, &mut action);
                    ui.add_space(40.0);
                    ui.vertical_centered(|ui| ui.spinner());
                }
            }
        });
    crate::layout_dump::mark(ui, "card_raw", card_dump.response.rect);
    action
}

/// Why a tile shows no goods, as an empty state a little above the middle of what's left of the tile. The icon shows
/// only where it leaves room for the whole note: a low tile keeps the words.
fn tile_note(ui: &mut Ui, title: &str, hint: &str) {
    let gap = space::S8;
    // Measured as drawn: the title wraps at the tile's width, the hint at 360 points.
    let wrap = ui.available_width().min(360.0);
    let icon_h = 44.0 + gap;
    let text_h = ui.painter().layout(title.to_owned(), role::PANEL_TITLE.font(), pal::TEXT, ui.available_width()).size().y
        + gap
        + ui.painter().layout(hint.to_owned(), role::SECONDARY.font(), pal::DIM, wrap).size().y;
    let room = ui.available_height();
    let with_icon = room >= icon_h + text_h + 24.0;
    let need = text_h + if with_icon { icon_h } else { 0.0 };
    ui.add_space(((room - need) * 0.4).max(4.0));
    ui.vertical_centered(|ui| {
        ui.spacing_mut().item_spacing.y = gap;
        if with_icon {
            widgets::icon_tile(ui, icon::STOREFRONT, 44.0, pal::DIM);
        }
        ui.label(role::PANEL_TITLE.text(title));
        ui.scope(|ui| {
            ui.set_max_width(wrap);
            ui.add(egui::Label::new(role::SECONDARY.paragraph(hint)).wrap().halign(egui::Align::Center));
        });
    });
}

/// A tile's close button on its own (while it loads, or when there's nothing to show).
fn tile_close_only(ui: &mut Ui, action: &mut Option<TileAction>) {
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
        if widgets::icon_button(ui, icon::X, "Close this market").clicked() {
            *action = Some(TileAction::Close);
        }
    });
}

/// A tile's head (a name cell's anatomy, larger): its kind on a 36-pt icon tile, the station's name (a carrier's with
/// who may dock), Docked when you are, the close button; under it its system with a copy button, how far, its pad, its
/// distance from the star and how fresh its prices are.
fn tile_header(ui: &mut Ui, m: &StationMarket, cx: &TileCtx, action: &mut Option<TileAction>) {
    let s = &m.station;
    let away = match (cx.origin, s.pos) {
        (Some(o), Some(p)) => Some(((o[0] - p[0]).powi(2) + (o[1] - p[1]).powi(2) + (o[2] - p[2]).powi(2)).sqrt()),
        _ => None,
    };
    let docked = cx.docked == Some(s.market_id);
    let access = cx.carrier_access(s.market_id, s.carrier_docking_access.as_deref());
    let place = Place {
        name: &s.name,
        system: &s.system,
        carrier: s.is_carrier,
        planetary: s.is_planetary,
        settlement: s.is_odyssey_settlement,
        access,
        // The name's tooltip says every fact, as the line under it may leave some out.
        away,
        dist_ls: s.dist_ls,
        pad: s.max_pad,
    };
    ui.horizontal_top(|ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
            if widgets::icon_button(ui, icon::X, "Close this market").clicked() {
                *action = Some(TileAction::Close);
            }
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Min), |ui| {
                ui.spacing_mut().item_spacing.x = space::S12;
                widgets::icon_tile(ui, place.icon(), 36.0, if docked { pal::ACCENT } else { pal::TEXT });
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(space::S8, 2.0);
                    let avail = ui.available_width();
                    // The name and its tags on one line: the name is cut short for them, and in a tile too narrow for
                    // both Docked gives way (the icon tile in the accent and the name's tooltip still say it).
                    let tag_w = if s.is_carrier { widgets::badge_size(ui, access_tag(access).0).x + space::S8 } else { 0.0 };
                    let docked_w = widgets::badge_size(ui, "Docked").x + space::S8;
                    let show_docked = docked && avail - tag_w - docked_w >= HEAD_NAME_MIN;
                    let room = (avail - tag_w - if show_docked { docked_w } else { 0.0 }).max(40.0);
                    // One line as high as the name and its tags, not a control's 28.
                    ui.spacing_mut().interact_size.y = HEAD_LINE_H;
                    ui.horizontal(|ui| {
                        let mut about = place.about();
                        if docked {
                            about = format!("You're docked here.\n\n{about}");
                        }
                        ui.add(egui::Label::new(one_line(ui, &s.name, role::PANEL_TITLE, room)).selectable(false)).on_hover_text(about.trim_end());
                        if s.is_carrier {
                            access_badge(ui, access);
                        }
                        if show_docked {
                            widgets::badge(ui, "Docked", pal::ACCENT).on_hover_text("You're docked here");
                        }
                    });
                    tile_facts(ui, m, away, avail);
                });
            });
        });
    });
}

/// The least a tile's name keeps beside its tags before Docked gives way.
const HEAD_NAME_MIN: f32 = 100.0;
/// Between the pieces of a tile's facts line, as `widgets::facts_line` spaces them.
const FACT_GAP: f32 = 6.0;

/// A tile's facts line, always one line `avail` wide: its system with a copy button, how far, its pad, its distance
/// from the star, how fresh, and how many goods are prohibited. Short of room it shortens rather than wrap, in this
/// order: the prohibited count as its icon and number, then without the distance from the star, the pad, how far, and
/// last the system's name cut short. The name's tooltip still says each of them, the prohibited badge which goods.
fn tile_facts(ui: &mut Ui, m: &StationMarket, away: Option<f64>, avail: f32) {
    let s = &m.station;
    let age = (s.market_updated_unix > 0).then(|| age_secs(s.market_updated_unix));
    let facts: Vec<String> = [away.map(ly), s.max_pad.map(|p| format!("{p} pad")), s.dist_ls.map(|ls| format!("{} ls", group(ls.round() as i64)))].into_iter().flatten().collect();
    let banned = m.prohibited.len();
    let banned_long = format!("{} {banned} prohibited", icon::PROHIBIT);
    let banned_short = format!("{} {banned}", icon::PROHIBIT);
    let badge_w = |t: &str| widgets::badge_size(ui, t).x;
    // A freshness tag is a badge with a dot (6) and 6 before its words.
    let age_w = age.map_or(0.0, |a| badge_w(&widgets::age_text(a)) + 12.0 + FACT_GAP);
    let system_w = text_width(ui, &s.system, role::SECONDARY).ceil() + 2.0 + 26.0;
    let fact_w: Vec<f32> = facts.iter().map(|f| badge_w(f) + FACT_GAP).collect();
    let (long_w, short_w) = if banned > 0 { (badge_w(&banned_long) + FACT_GAP, badge_w(&banned_short) + FACT_GAP) } else { (0.0, 0.0) };
    // Which facts are left out (from the last: the distance from the star first), and whether the count is short.
    let fits = |kept: usize, short: bool| system_w + fact_w[..kept].iter().sum::<f32>() + age_w + if short { short_w } else { long_w } <= avail - 1.0;
    let (kept, short) = std::iter::once((facts.len(), false)).chain((0..=facts.len()).rev().map(|k| (k, true))).find(|(k, sh)| fits(*k, *sh)).unwrap_or((0, true));
    let rest = fact_w[..kept].iter().sum::<f32>() + age_w + if short { short_w } else { long_w };
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(FACT_GAP, FACT_GAP);
        ui.spacing_mut().interact_size.y = 0.0;
        // The system and its copy button as one piece, from the right, so a name too long is cut and its button stays.
        let size = egui::vec2(system_w.min((avail - rest).max(60.0)), 26.0);
        ui.allocate_ui_with_layout(size, egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            widgets::copy_icon(ui, &s.system);
            ui.add(egui::Label::new(role::SECONDARY.text(&s.system)).truncate());
        });
        for f in &facts[..kept] {
            badge(ui, f, pal::TEXT);
        }
        if let Some(a) = age {
            widgets::freshness_tag(ui, a).on_hover_text("When this market was last reported");
        }
        if banned > 0 {
            badge(ui, if short { &banned_short } else { &banned_long }, pal::TEXT).on_hover_text(format!("Prohibited here: {}", m.prohibited.join(", ")));
        }
    });
}

/// A best price's capsule: its text and padding. With the tick where the tiles have room for it; without, a tighter
/// capsule (the fill and the colour still mark it) so a narrow tile keeps Avg.
fn capsule(v: i64, tick: bool) -> (String, egui::Vec2) {
    if tick {
        (format!("{} {}", icon::CHECK, group(v)), egui::vec2(7.0, 2.0))
    } else {
        (group(v), egui::vec2(4.0, 2.0))
    }
}

/// A price in a market tile, right-aligned with tabular figures: `base_color` (`pal::CYAN` for Buy, `pal::GOOD` for
/// Sell), or on a `GOOD` capsule ([`capsule`]) when it's the best among the open markets.
fn tile_price(ui: &mut Ui, v: i64, best: bool, tick: bool, base_color: Color32) -> egui::Response {
    if !best {
        return widgets::right(ui, |ui| ui.label(NUM.with_color(base_color).text(group(v))));
    }
    widgets::right(ui, |ui| {
        let (text, pad) = capsule(v, tick);
        let g = ui.painter().layout_no_wrap(text, NUM.semibold().font(), pal::GOOD);
        let (rect, r) = ui.allocate_exact_size(g.size() + pad * 2.0, egui::Sense::hover());
        if ui.is_rect_visible(rect) {
            ui.painter().rect_filled(rect, corner::CHIP, pal::GOOD.gamma_multiply(0.16));
            ui.painter().galley(rect.min + pad, g, pal::GOOD);
        }
        r
    })
}

/// A tile's goods: what it sells (Buy) and buys (Sell), with stock, demand and how far from the galactic average when
/// it's wide enough. Sorted as every tile is (a heading sorts them all), filtered by the card above the tiles.
/// Whether a market sells a good (it's in stock) and buys it (it's wanted).
fn trades(i: &nexus_galaxy::MarketRow) -> (bool, bool) {
    ((i.buy > 0 && i.stock > 0), (i.sell > 0 && i.demand > 0))
}

/// A market's goods as its tile lists them: those it trades on the side `show` picks whose name or category holds
/// `filter` (lower case), in `sort`'s order ([`tile_order`]), as indexes into its items; with the columns they fill.
fn tile_goods(m: &StationMarket, show: TileShow, filter: &str, sort: TableSort) -> TileGoods {
    pick_goods(&m.items, show, filter, sort)
}

/// [`tile_goods`] for a market's `items`.
fn pick_goods(items: &[nexus_galaxy::MarketRow], show: TileShow, filter: &str, sort: TableSort) -> TileGoods {
    let picked: Vec<usize> = (0..items.len())
        .filter(|&k| {
            let i = &items[k];
            let (sells, buys) = trades(i);
            let side = match show {
                TileShow::All => sells || buys,
                TileShow::Sells => sells,
                TileShow::Buys => buys,
            };
            side && (filter.is_empty() || i.name.to_lowercase().contains(filter) || i.category.to_lowercase().contains(filter))
        })
        .collect();
    let rows: Vec<&nexus_galaxy::MarketRow> = picked.iter().map(|&k| &items[k]).collect();
    let sides = tile_sides(&rows, show);
    let order = tile_order(&rows, sort, sides).into_iter().map(|p| picked[p]).collect();
    TileGoods { order, sides }
}

/// Which of a tile's columns its goods fill (`rows`, shown as `show` picks): Buy and Stock where some row sells,
/// Sell and Demand where some row buys (neither on the side Buy here or Sell here leaves out), and Avg where a row on
/// a side shown has a galactic average.
fn tile_sides(rows: &[&nexus_galaxy::MarketRow], show: TileShow) -> (bool, bool, bool) {
    let buy = show != TileShow::Buys && rows.iter().any(|i| trades(i).0);
    let sell = show != TileShow::Sells && rows.iter().any(|i| trades(i).1);
    let avg = rows.iter().any(|i| {
        let (sells, buys) = trades(i);
        i.mean > 0 && ((buy && sells) || (sell && buys))
    });
    (buy, sell, avg)
}

/// What the goods tables' columns need for `rows`: each price as wide as its widest figure (on its capsule with the
/// tick when it's the best), Stock and Demand as their widest, never narrower than their headings with a sort arrow,
/// and the longest name; and which columns the goods fill at all ([`tile_sides`]).
fn goods_widths(ui: &Ui, rows: &[&nexus_galaxy::MarketRow], best: &FxHashMap<String, Best>, show: TileShow) -> TileWidths {
    let (has_buy, has_sell, has_avg) = tile_sides(rows, show);
    let heading_w = |t: &str| text_width(ui, &format!("{t} {}", icon::CARET_DOWN), TH_LOOK).ceil();
    let figure_w = |v: i64| text_width(ui, &group(v), NUM).ceil();
    let capsule_w = |v: i64, tick: bool| {
        let (text, pad) = capsule(v, tick);
        text_width(ui, &text, NUM.semibold()).ceil() + pad.x * 2.0
    };
    let widest = |side: fn(&nexus_galaxy::MarketRow) -> Option<i64>, top: fn(&Best) -> (u8, i64), tick: bool| {
        rows.iter()
            .filter_map(|i| {
                let v = side(i)?;
                let (n, t) = best.get(&i.symbol).map_or((0, 0), top);
                Some(if n >= 2 && t == v { capsule_w(v, tick) } else { figure_w(v) })
            })
            .fold(0.0_f32, f32::max)
    };
    let buy_w = |tick: bool| widest(|i| trades(i).0.then_some(i.buy), |b| (b.buys, b.buy), tick).max(heading_w("Buy")).max(PRICE_MIN_W);
    let sell_w = |tick: bool| widest(|i| trades(i).1.then_some(i.sell), |b| (b.sells, b.sell), tick).max(heading_w("Sell")).max(PRICE_MIN_W);
    let qty_w = |side: fn(&nexus_galaxy::MarketRow) -> Option<i64>, head: &str| rows.iter().filter_map(|i| side(i)).map(figure_w).fold(heading_w(head), f32::max);
    TileWidths {
        buy: buy_w(true),
        sell: sell_w(true),
        buy_plain: buy_w(false),
        sell_plain: sell_w(false),
        stock: qty_w(|i| trades(i).0.then_some(i.stock), "Stock"),
        demand: qty_w(|i| trades(i).1.then_some(i.demand), "Demand"),
        avg: text_width(ui, "+999%", NUM).ceil().max(heading_w("Avg")),
        name: rows.iter().map(|i| text_width(ui, &i.name, NAME).ceil()).fold(0.0, f32::max),
        // A hyphen may end a line too, but a whole word, hyphens and all, is the safe width.
        word: rows.iter().flat_map(|i| i.name.split_whitespace()).map(|w| text_width(ui, w, NAME).ceil() + 1.0).fold(0.0, f32::max),
        gap: ui.spacing().item_spacing.x,
        has_buy,
        has_sell,
        has_avg,
    }
}

impl TileWidths {
    /// The wider of each.
    fn max(self, o: TileWidths) -> TileWidths {
        TileWidths {
            buy: self.buy.max(o.buy),
            sell: self.sell.max(o.sell),
            buy_plain: self.buy_plain.max(o.buy_plain),
            sell_plain: self.sell_plain.max(o.sell_plain),
            stock: self.stock.max(o.stock),
            demand: self.demand.max(o.demand),
            avg: self.avg.max(o.avg),
            name: self.name.max(o.name),
            word: self.word.max(o.word),
            gap: self.gap.max(o.gap),
            has_buy: self.has_buy || o.has_buy,
            has_sell: self.has_sell || o.has_sell,
            has_avg: self.has_avg || o.has_avg,
        }
    }
}

/// The order a tile shows `rows` in, sorted as every tile is (a heading sorts them all): 0 commodity, 2 buy price,
/// 3 stock, 4 sell price, 5 demand, 6 against the average. A column the tile's goods leave out (`sides`, as
/// [`tile_sides`] gives them: Buy here has no Sell) sorts nothing there, and Avg judges a side drawn. A price the
/// station doesn't trade at comes last whichever way the column is sorted.
fn tile_order(rows: &[&nexus_galaxy::MarketRow], sort: TableSort, (has_buy, has_sell, has_avg): (bool, bool, bool)) -> Vec<usize> {
    let desc = sort.descending;
    let price = move |v: i64, qty: i64| if v > 0 && qty > 0 { Some(v as f64) } else if desc { Some(f64::NEG_INFINITY) } else { None };
    // How far its price is from the galactic average, on the side drawn (good for you = high).
    let deal = |i: &&nexus_galaxy::MarketRow| {
        let (sells, buys) = trades(i);
        if i.mean <= 0 {
            None
        } else if has_buy && sells {
            Some((i.mean - i.buy) as f64 / i.mean as f64)
        } else if has_sell && buys {
            Some((i.sell - i.mean) as f64 / i.mean as f64)
        } else {
            None
        }
    };
    let none_last = move |v: Option<f64>| v.or(if desc { Some(f64::NEG_INFINITY) } else { None });
    sort.order(rows, |a, b, c| match c {
        0 => cmp_text(&a.name, &b.name),
        2 if has_buy => cmp_opt(price(a.buy, a.stock), price(b.buy, b.stock)),
        3 if has_buy => a.stock.cmp(&b.stock),
        4 if has_sell => cmp_opt(price(a.sell, a.demand), price(b.sell, b.demand)),
        5 if has_sell => a.demand.cmp(&b.demand),
        6 if has_avg => cmp_opt(none_last(deal(a)), none_last(deal(b))),
        // Another tab's column (the category), or one this tile doesn't have: the database's order, by category then
        // name.
        _ => std::cmp::Ordering::Equal,
    })
}

fn tile_table(ui: &mut Ui, m: &StationMarket, cx: &TileCtx, sort: &mut TableSort, action: &mut Option<TileAction>) {
    let s = &m.station;
    // Its goods as worked out once for these markets, filters and sort ([`TileCache`]); worked out here only when the
    // cache hasn't got this market.
    let key = &cx.cache.key;
    let fresh;
    let goods = match cx.cache.goods.get(&s.market_id) {
        Some(g) => g,
        None => {
            fresh = tile_goods(m, key.show, &key.filter, *sort);
            &fresh
        }
    };
    if goods.order.is_empty() {
        let any = m.items.iter().any(|i| {
            let (a, b) = trades(i);
            a || b
        });
        let (title, hint) = if any {
            ("Nothing to show", "None of its goods matches the filters above.")
        } else if !m.items.is_empty() {
            ("Nothing for sale or wanted", "Its latest report lists goods, but none in stock and none wanted: a fleet carrier often has no orders set.")
        } else {
            ("No prices yet", "The database has no prices for this market. They arrive when a commander who shares data opens it, or when you do.")
        };
        tile_note(ui, title, hint);
        return;
    }
    // The columns' widths are every open market's ([`goods_widths`]), so tiles of one width show the same columns, as
    // wide, and their tables line up; the name takes the rest. Which columns this tile's goods fill is its own: a side
    // none of them trades on isn't drawn.
    // The table's own scroll bar keeps its room beside the columns.
    let w = ui.available_width() - ui.spacing().scroll.allocated_width();
    // Always use tight row spacing inside market tiles so 20+ commodities fit cleanly without scrolling.
    ui.spacing_mut().item_spacing.y = DENSE_GAP;
    let (has_buy, has_sell, has_avg) = goods.sides;
    let widths = TileWidths { gap: ui.spacing().item_spacing.x, has_buy, has_sell, has_avg, ..cx.cache.widths };
    let c = tile_cols(w, widths, cx.dense);
    ui.spacing_mut().item_spacing.x = c.gap;
    let (buy_w, sell_w, stock_w, demand_w, avg_w) = (c.buy_w, c.sell_w, widths.stock, widths.demand, widths.avg);
    let (head_h, row_h) = tile_row_h(cx.dense, c.two_line);
    let shown = [c.buy, c.stock, c.sell, c.demand, c.avg, c.two_line].map(|b| char::from(b'0' + u8::from(b))).iter().collect::<String>();
    // Keyed by market and the columns shown: where it was scrolled stays with it when the tiles move.
    widgets::table(ui, &format!("market-tile/{}/{shown}", m.station.market_id), |t| {
        // A low tile's table scrolls in what's left of it (egui_extras would take at least 200 points).
        let mut t = t.vscroll(true).auto_shrink([false, false]).min_scrolled_height(0.0).column(Column::exact(c.pin_w)).column(Column::exact(c.name_w));
        for (on, w) in [(c.buy, buy_w), (c.stock, stock_w), (c.sell, sell_w), (c.demand, demand_w), (c.avg, avg_w)] {
            if on {
                t = t.column(Column::exact(w));
            }
        }
        // Sortable columns, as every tile has them: 0 commodity, 2 buy price, 3 stock, 4 sell price, 5 demand, 6 against
        // the average.
        let t = t.header(head_h, |mut h| {
            h.col(|_| {});
            h.col(|ui| widgets::th_sort(ui, "Commodity", 0, sort, "db-market", false));
            for (on, head, col, desc_first) in [(c.buy, "Buy", 2, false), (c.stock, "Stock", 3, true), (c.sell, "Sell", 4, true), (c.demand, "Demand", 5, true), (c.avg, "Avg", 6, true)] {
                if on {
                    h.col(|ui| widgets::right(ui, |ui| widgets::th_sort(ui, head, col, sort, "db-market", desc_first)));
                }
            }
        });
        // A heading clicked this frame (here or in a tile before this one): the new order now, the cache from the next
        // frame on.
        let resorted = (*sort != key.sort).then(|| tile_goods(m, key.show, &key.filter, *sort).order);
        let order = resorted.as_ref().unwrap_or(&goods.order);
        t.body(|body| {
            body.rows(row_h, order.len(), |mut row| {
                let i = &m.items[order[row.index()]];
                // Only the sides drawn: Buy here and Sell here leave the other out.
                let (sells, buys) = trades(i);
                let (sells, buys) = (sells && c.buy, buys && c.sell);
                let best = cx.cache.best.get(&i.symbol).copied().unwrap_or_default();
                row.col(|ui| {
                    // Pins the side it trades (where it buys, when it does both).
                    if pin_button(ui, cx.prefs.is_pinned(s.market_id, &i.symbol, buys), cx.prefs.pins_full()) {
                        let (price, qty) = if buys { (i.sell, i.demand) } else { (i.buy, i.stock) };
                        *action = Some(TileAction::Pin(Pin {
                            market_id: s.market_id,
                            station: s.name.clone(),
                            system: s.system.clone(),
                            carrier: s.is_carrier,
                            symbol: i.symbol.clone(),
                            name: i.name.clone(),
                            sell_here: buys,
                            price,
                            qty,
                            ..Default::default()
                        }));
                    }
                });
                row.col(|ui| {
                    let mut tip = format!("{} ({}): where to buy and sell it, latest prices", i.name, i.category);
                    // Stock and demand, when their columns don't show.
                    let qty = [(sells && !c.stock).then(|| format!("{} in stock", group(i.stock))), (buys && !c.demand).then(|| format!("{} wanted", group(i.demand)))];
                    let qty: Vec<String> = qty.into_iter().flatten().collect();
                    if !qty.is_empty() {
                        tip = format!("{tip}\n{}", qty.join(" · "));
                    }
                    let clicked = if c.two_line {
                        let r = ui.add(egui::Label::new(NAME.text(&i.name)).wrap().sense(egui::Sense::click()));
                        let r = r.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tip);
                        if r.hovered() {
                            ui.painter().hline(r.rect.x_range(), r.rect.bottom() - 1.0, egui::Stroke::new(1.0, pal::TEXT));
                        }
                        r.clicked()
                    } else {
                        nav_label(ui, NAME.text(&i.name), &tip)
                    };
                    if clicked {
                        *action = Some(TileAction::Nav(Nav::Commodity { name: i.symbol.clone(), side: None }));
                    }
                });
                let avg = if i.mean > 0 { format!(" · galactic average {}", cr(i.mean)) } else { String::new() };
                if c.buy {
                    row.col(|ui| {
                        if sells {
                            let top = best.buys >= 2 && best.buy == i.buy;
                            let more = if top { "\nThe cheapest of the open markets" } else { "" };
                            tile_price(ui, i.buy, top, c.tick, pal::CYAN).on_hover_text(format!("{} Cr · {} in stock{avg}{more}", group(i.buy), group(i.stock)));
                        }
                    });
                }
                if c.stock {
                    row.col(|ui| {
                        if sells {
                            widgets::right(ui, |ui| ui.label(NUM_DIM.text(group(i.stock))));
                        }
                    });
                }
                if c.sell {
                    row.col(|ui| {
                        if buys {
                            let top = best.sells >= 2 && best.sell == i.sell;
                            let more = if top { "\nThe best price of the open markets" } else { "" };
                            tile_price(ui, i.sell, top, c.tick, pal::GOOD).on_hover_text(format!("{} Cr · {} wanted{avg}{more}", group(i.sell), group(i.demand)));
                        }
                    });
                }
                if c.demand {
                    row.col(|ui| {
                        if buys {
                            widgets::right(ui, |ui| ui.label(NUM_DIM.text(group(i.demand))));
                        }
                    });
                }
                if c.avg {
                    row.col(|ui| {
                        // Against the side the station trades: what it sells is judged as a purchase.
                        if sells {
                            vs_average(ui, i.buy, Some(i.mean), true);
                        } else if buys {
                            vs_average(ui, i.sell, Some(i.mean), false);
                        }
                    });
                }
            });
        });
    });
}

fn mb(bytes: u64) -> String {
    if bytes >= 1 << 30 { format!("{:.2} GB", bytes as f64 / (1u64 << 30) as f64) } else { format!("{:.1} MB", bytes as f64 / (1u64 << 20) as f64) }
}

/// Database & feed (the redesign's anatomy): what the local database holds and the Spansh import on the left, the live
/// feed on the right, each a card; where the data comes from at the end. The page's own record of the feed, so it has
/// no feed line at its foot.
fn database_tab(ui: &mut Ui, svc: &mut MarketService, st: &mut MarketUi, rt: &tokio::runtime::Handle) {
    let digits = |n: u64| group(n as i64);
    let stats = svc.db_stats().cloned();
    // No counts here (the card under it has them): a sentence that grew with them rewrapped as the feed ran.
    widgets::results_note(ui, "market.database", "Elite Nexus's own galaxy database: every Market tab searches it, and the live feed keeps it current.", "", "");
    widgets::cards(ui, 2, 420.0, |c| {
        c.add(|ui| {
            widgets::panel(ui, "Local galaxy database", "What it holds now, from the live feed, your journal and the Spansh import.", |_| {}, |ui| match &stats {
                Some(s) => {
                    widgets::figure_row(
                        ui,
                        &[
                            widgets::Figure::new(&digits(s.stations), "Stations").zero(s.stations == 0),
                            widgets::Figure::new(&digits(s.stations_with_market), "Markets").zero(s.stations_with_market == 0),
                            widgets::Figure::new(&digits(s.market_rows), "Prices").zero(s.market_rows == 0),
                        ],
                    );
                    widgets::divider(ui);
                    let newest = s.newest_market_update.map_or_else(|| RichText::new("None yet").color(pal::DIM), |t| RichText::new(widgets::age_text(age_secs(t))));
                    widgets::kv_list(
                        ui,
                        [
                            ("Systems", RichText::new(digits(s.systems))),
                            ("Ring hotspots", RichText::new(digits(s.ring_signals))),
                            ("Faction entries", RichText::new(digits(s.faction_rows))),
                            ("Price history points", s.price_history_rows.map_or_else(|| RichText::new("Counting…").color(pal::DIM), |n| RichText::new(digits(n)))),
                            ("Size on disk", RichText::new(mb(s.db_bytes))),
                            ("Newest market report", newest),
                        ],
                    );
                    // A whole sentence: it wraps in a narrow card rather than ending in "…" (as card_footer's note does).
                    let stored = format!("{} market reports stored this session, {} older than what was already known.", digits(s.market_snapshots), digits(s.stale_markets));
                    widgets::card_bottom(ui, |ui| ui.add(egui::Label::new(role::SECONDARY.paragraph(stored)).wrap()));
                    widgets::block_gap(ui);
                    sources_explain(ui);
                }
                None => {
                    match svc.db_stats_error() {
                        Some(why) => empty(ui, icon::DATABASE, "No statistics", &format!("Counting them {why}. It's tried again every {} seconds.", crate::market::STATS_EVERY.as_secs())),
                        None => empty(ui, icon::DATABASE, "No statistics yet", "They're counted a moment after the database opens."),
                    }
                    sources_explain(ui);
                }
            });
            widgets::page_gap(ui);
            import_card(ui, svc, st, rt);
        });
        c.add(|ui| feed_card(ui, svc));
    });
}

/// Where the database's data comes from, closed until clicked, in the Local galaxy database card.
fn sources_explain(ui: &mut Ui) {
    widgets::explain(
        ui,
        "market-db-sources",
        "Where the data comes from",
        "The live feed (EDDN via RogueBeacon relay): every commander running EDMC, EDDiscovery, EDDI or Elite Nexus publishes station data the moment they dock. Elite Nexus receives a verified, filtered copy from its RogueBeacon relay rather than opening a per-client ZeroMQ firehose to EDDN, and catches up on missed updates automatically.\n\nYour own journal: every station you dock at and every market you open.\n\nThe Spansh import: a daily dump of every station, the baseline for the rest.",
    );
}

/// The height of Database & feed's list of the newest messages: six rows.
const LATEST_H: f32 = 6.0 * 52.0;

/// Database & feed's live feed: whether it's connected, its rate and counts, what kinds of message it brings (ranked
/// bars), and its newest messages as a feed.
fn feed_card(ui: &mut Ui, svc: &mut MarketService) {
    let digits = |n: u64| group(n as i64);
    let Some(f) = svc.feed_snapshot() else {
        widgets::panel(ui, "Live feed (EDDN)", "Prices from all over the galaxy, seconds after commanders dock.", |_| {}, |ui| {
            empty(ui, icon::BROADCAST, "The live feed is off", "Turn on \"Receive the live market feed\" in Accounts & sync for prices from all over the galaxy.");
        });
        return;
    };
    let state = svc.feed_state().map(|s| s.0);
    let quiet = matches!(state, Some(nexus_eddn::FeedState::Quiet { .. }));
    let catching_up = matches!(state, Some(nexus_eddn::FeedState::CatchingUp));
    let (dot, word) = if quiet {
        (pal::WARN, "Quiet")
    } else if catching_up {
        (pal::BLUE, "Catching up")
    } else if f.connected {
        (pal::GOOD, "Connected")
    } else {
        (pal::WARN, "Connecting")
    };
    widgets::panel(ui, "Live feed (EDDN)", "What commanders all over the galaxy report as they dock, since Elite Nexus started.", |ui| {
        // From the right (the title row lays its control out that way): the word, then its dot before it.
        ui.label(role::SECONDARY.text(word));
        let (r, _) = ui.allocate_exact_size(egui::vec2(7.0, role::SECONDARY.line), egui::Sense::hover());
        ui.painter().circle_filled(r.center(), 3.5, dot);
    }, |ui| {
        widgets::figure_row(
            ui,
            &[
                widgets::Figure::new(&digits(f.messages_per_minute), "Messages a minute").zero(f.messages_per_minute == 0),
                widgets::Figure::new(&digits(f.total_messages), "Received").zero(f.total_messages == 0),
                widgets::Figure::new(&digits(f.stored), "Stored").zero(f.stored == 0),
            ],
        );
        widgets::block_gap(ui);
        let mut rows = vec![("Duplicates", RichText::new(digits(f.duplicates))), ("Test messages skipped", RichText::new(digits(f.test_dropped)))];
        if let Some(node) = &f.server_id {
            rows.insert(0, ("Relay", RichText::new(format!("RogueBeacon ({node}) · Ed25519 verified"))));
        }
        if f.cursor_seq > 0 {
            rows.push(("Log cursor", RichText::new(format!("#{}", digits(f.cursor_seq)))));
        }
        if f.decode_errors > 0 {
            rows.push(("Undecodable", RichText::new(digits(f.decode_errors))));
        }
        if f.dropped_backlog > 0 {
            rows.push(("Dropped (backlog)", RichText::new(digits(f.dropped_backlog))));
        }
        widgets::kv_list(ui, rows);
        if quiet {
            // The watchdog's reconnections are expected in a silence: what it means, not "the connection failed".
            widgets::block_gap(ui);
            widgets::callout(
                ui,
                widgets::Tone::Warn,
                "Nothing has arrived for two minutes or more.",
                "Connected, but the whole stream is silent. That usually means the game's servers are down (the weekly maintenance, say) or EDDN itself has stopped; Elite Nexus can't tell which, it only sees the silence.",
                "",
            );
        } else if let Some(e) = &f.last_error {
            widgets::block_gap(ui);
            widgets::callout(ui, widgets::Tone::Danger, "The last connection failed.", e, "");
        }
        if !f.per_schema.is_empty() {
            widgets::divider(ui);
            ui.label(role::CARD_TITLE.text("By kind of message"));
            ui.add_space(space::S8);
            let total = f.per_schema.iter().map(|(_, n)| *n).sum::<u64>().max(1);
            let bars: Vec<crate::charts::Bar> = f
                .per_schema
                .iter()
                .take(8)
                .map(|(schema, n)| crate::charts::Bar {
                    name: schema.clone(),
                    value: *n as f64,
                    text: digits(*n),
                    detail: format!("{} {schema} messages · {:.0} % of them", digits(*n), *n as f64 * 100.0 / total as f64),
                })
                .collect();
            crate::charts::bars(ui, "eddn-schemas", &bars);
        }
        if !f.recent_headlines.is_empty() {
            widgets::divider(ui);
            ui.label(role::CARD_TITLE.text("Latest messages"));
            ui.add_space(space::S8);
            // In a list of a fixed height that scrolls inside the card: the messages wrap to different heights as they
            // arrive every second, which made the card, and the page under it, jump up and down while the feed ran.
            widgets::capped_list(ui, "eddn-latest", LATEST_H, |ui| {
                ui.set_min_height(LATEST_H);
                for h in f.recent_headlines.iter().take(10) {
                    let t = nexus_journal::Timestamp(h.unix_ms / 1000);
                    let (time, tip) = (t.to_local_string("%H:%M"), t.to_local_string("%d %b %Y %H:%M:%S"));
                    widgets::FeedRow::new(&time, icon::BROADCAST, &h.text).time_tip(&tip).meta(&h.schema).show(ui);
                }
            });
        }
    });
}

/// Database & feed's Spansh import: what it is, Download and import, a dump already downloaded, and the import's
/// progress while it runs or how it ended.
fn import_card(ui: &mut Ui, svc: &mut MarketService, st: &mut MarketUi, rt: &tokio::runtime::Handle) {
    widgets::panel(ui, "Import every station (Spansh)", "The live feed only sees the markets commanders visit while Elite Nexus runs: this fills in the rest.", |_| {}, |ui| {
        // What the download is, before its button: closed, a line; open, the whole of it.
        widgets::explain(
            ui,
            "market-import-what",
            "What it downloads, and how long it takes",
            "Spansh's daily dump of every station (services, landing pads and the last known market of each), about 4.5 GB, is streamed straight into the database: nothing else is saved, but the database grows by several GB: databases with the import and the live feed's price history have reached 6 to 7 GB, so leave room on the disk it's on. It takes from a few minutes to half an hour, depending on your connection. The live feed keeps running meanwhile, and newer prices from it are never overwritten.",
        );
        widgets::block_gap(ui);
        let running = svc.import().is_some_and(|j| j.running());
        ui.add_enabled_ui(!running, |ui| {
            if widgets::primary_button(ui, &format!("{} Download and import all stations", icon::DOWNLOAD_SIMPLE)).clicked() {
                let ctx = ui.ctx().clone();
                svc.start_import(ImportSource::Url(SPANSH_STATIONS_URL.into()), &ctx, rt);
            }
            widgets::block_gap(ui);
            widgets::labelled(ui, "Or import a dump you downloaded", |ui| {
                // The path, then its button (the order Tab and a screen reader follow); the path takes the width the button
                // leaves, as wide as the button was on the frame before.
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = space::S8;
                    let button_w = egui::Id::new("market-import-file-width");
                    let w = ui.data(|d| d.get_temp::<f32>(button_w)).unwrap_or(110.0);
                    let field = widgets::text_field(ui, &mut st.import_path, r"D:\galaxy_stations.json.gz", (ui.available_width() - w - space::S8).max(120.0));
                    let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    let import = widgets::action_tall(ui, "Import file", widgets::Action::Secondary);
                    ui.data_mut(|d| d.insert_temp(button_w, import.rect.width()));
                    if (import.clicked() || enter) && !st.import_path.trim().is_empty() {
                        let ctx = ui.ctx().clone();
                        let path = std::path::PathBuf::from(st.import_path.trim().trim_matches('"'));
                        svc.start_import(ImportSource::File(path), &ctx, rt);
                    }
                });
            });
        });
        if let Some(job) = svc.import() {
            widgets::divider(ui);
            import_progress(ui, job);
        }
    });
}

/// A Spansh import's progress (a meter with how far and how long is left, then what it has imported so far) and how it
/// ended.
fn import_progress(ui: &mut Ui, job: &ImportJob) {
    let digits = |n: u64| group(n as i64);
    let s = job.status.lock();
    let p = &s.progress;
    let frac = s.total_bytes.map(|t| (p.bytes_read as f64 / t.max(1) as f64).clamp(0.0, 1.0) as f32);
    let elapsed = s.started.map(|t| t.elapsed().as_secs_f64()).unwrap_or(0.0);
    let eta = frac.filter(|f| *f > 0.01 && s.finished.is_none()).map(|f| elapsed * (1.0 - f as f64) / f as f64);
    let text = match (frac, eta) {
        (Some(f), Some(e)) => format!("{:.1} % · {} of {} · about {} left", f * 100.0, mb(p.bytes_read), mb(s.total_bytes.unwrap_or(0)), duration(e as i64)),
        (Some(f), None) => format!("{:.1} % · {}", f * 100.0, mb(p.bytes_read)),
        _ => mb(p.bytes_read),
    };
    let source = s.source.clone();
    let counts = [
        (digits(p.systems), "Systems"),
        (digits(p.stations), "Stations"),
        (digits(p.markets), "Markets"),
        (digits(p.market_rows), "Prices"),
    ];
    let finished = s.finished.clone();
    drop(s);
    widgets::meter(ui, &source, &text, frac.unwrap_or(0.0), None);
    widgets::block_gap(ui);
    widgets::figure_row(ui, &counts.iter().map(|(v, l)| widgets::Figure::new(v, l)).collect::<Vec<_>>());
    widgets::block_gap(ui);
    match &finished {
        None => {
            if widgets::button(ui, &format!("{} Cancel", icon::X_CIRCLE)).on_hover_text("What was imported so far is kept").clicked() {
                job.cancel();
            }
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(500));
        }
        Some(Ok(sum)) => {
            let what = if sum.cancelled { "Cancelled" } else if sum.stream_error.is_some() { "Stopped early" } else { "Done" };
            let dot = if sum.cancelled || sum.stream_error.is_some() { pal::WARN } else { pal::GOOD };
            widgets::status_dot(ui, dot, &format!("{what} after {}", duration(sum.progress.elapsed.as_secs() as i64)));
            if sum.stale_markets > 0 {
                ui.label(role::SECONDARY.text(format!("{} markets kept from newer live data.", digits(sum.stale_markets))));
            }
            if let Some(e) = &sum.stream_error {
                widgets::callout(ui, widgets::Tone::Warn, "The download was interrupted.", &format!("{e}. Everything before it was imported: run it again to finish."), "");
            }
        }
        Some(Err(e)) => {
            widgets::callout(ui, widgets::Tone::Danger, "The import failed.", e, "");
        }
    }
}

/// Sell my cargo's tables, for their sort.
const SELL_STOPS: &str = "sell-stops";
const SELL_ITEMS: &str = "sell-items";

/// Sell my cargo (`Market.dc.html`'s anatomy): what's in the hold, how far to look, how old prices may be and the pad in
/// a card; what the view shows under it; the stations that pay the most for what they buy of the hold, then each
/// commodity's best buyer, each in a table card; what the pay means at the end. Planned again whenever the hold or the
/// system changes. `height` and `top`: the body's, for [`with_notes`].
fn sell_tab(ui: &mut Ui, gs: &GameState, db: &GalaxyDb, st: &mut MarketUi, height: f32, top: f32) -> Option<Nav> {
    let hold = finder::sellable_hold(gs);
    if hold.is_empty() {
        message_card(ui, icon::PACKAGE, "Nothing to sell", "No sellable cargo in your hold (mission cargo, stolen goods and limpets are left out).");
        return None;
    }
    let Some(origin) = gs.location.star_pos else {
        message_card(ui, icon::MAP_PIN, "Position unknown", "Jump or relog once so Elite Nexus knows where you are.");
        return None;
    };
    let tons: i64 = hold.iter().map(|l| l.2).sum();
    let goods = hold.len();
    let pad = finder::ship_pad(gs);
    let mut again = false;
    let p = &mut st.prefs;
    widgets::filter_card(ui, |f| {
        f.field("In your hold", "Mission cargo, stolen goods and limpets are left out: they can't be sold at a market.", |ui| {
            value_label(ui, &format!("{} t · {goods} {}", group(tons), if goods == 1 { "commodity" } else { "commodities" }));
        });
        f.field("Buyers within", "Every market Elite Nexus knows within this distance, up to the whole galaxy.", |ui| {
            widgets::number_field(ui, &mut p.sell_radius, 5.0..=MAX_SEARCH_LY, Steps::Through(LY), 0, " ly");
        });
        f.field("Prices no older than", "The same setting as Find commodity's: prices reported longer ago are left out.", |ui| {
            widgets::number_field(ui, &mut p.max_age_h, 1.0..=720.0, Steps::Through(HOURS), 0, " h");
        });
        f.field("Landing pad", "The pad the ship you fly needs: buyers without one are left out.", |ui| {
            value_label(ui, &pad.map_or_else(|| "Any".to_string(), |p| format!("{p} · your ship's")));
        });
        f.field("Include", "Fleet carriers' markets (their owners set the prices and who may dock, and they move).", |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = space::S8;
                carrier_chips(ui, &mut p.carriers, &mut p.restricted_carriers);
            });
        });
        f.action(|ui| again = widgets::icon_action(ui, icon::ARROWS_CLOCKWISE, "Plan again with the latest prices").clicked());
    });
    let own = finder::own_carriers(gs);
    let key = (gs.inventory.cargo.updated.0, tons, gs.location.system_address, st.prefs.sell_radius.to_bits(), st.prefs.max_age_h.to_bits(), st.prefs.carriers, st.prefs.restricted_carriers, own);
    // Asked to plan again while it plans: once it's done (the key it remembers no longer matches).
    if again {
        st.sell_key.0 = i64::MIN;
    }
    if key != st.sell_key && !st.sell.busy() {
        st.sell_key = key;
        let (db, radius, age_h) = (db.clone(), st.prefs.sell_radius, st.prefs.max_age_h);
        let filters = finder::SellFilters { include_carriers: st.prefs.carriers, include_restricted_carriers: st.prefs.restricted_carriers, own_carriers: own };
        st.sell.run(ui.ctx(), move || finder::sell_plan(&db, origin, &hold, pad, radius, age_h, filters));
    }
    let busy = st.sell.busy();
    const FINDING: &str = "Finding buyers";
    let plan = match &st.sell.last {
        None => {
            widgets::loading(ui, true, FINDING, "", |_| {});
            return None;
        }
        Some(Err(e)) => {
            widgets::loading(ui, busy, FINDING, "", |ui| widgets::banner(ui, widgets::Tone::Danger, "Buyers couldn't be found", e));
            return None;
        }
        Some(Ok(plan)) => plan,
    };
    let what = format!(
        "Where to sell your hold within {} ly: the best single stops, then each commodity's best buyer.",
        group(st.prefs.sell_radius.round() as i64)
    );
    let fact = match (plan.total_stops > plan.stops.len(), plan.capped) {
        (true, true) => format!(
            "The best {} of {} stations are listed, from each commodity's {} best-paying buyers: the caps keep planning quick.",
            plan.stops.len(),
            plan.total_stops,
            finder::SELL_BUYERS,
        ),
        (true, false) => format!("The best {} of {} stations are listed.", plan.stops.len(), plan.total_stops),
        (false, true) => format!("Weighs each commodity's {} best-paying buyers, a cap that keeps planning quick.", finder::SELL_BUYERS),
        (false, false) => String::new(),
    };
    let count = if busy { String::new() } else { took_words(plan.stops.len(), "station", "stations", st.sell.took) };
    widgets::results_note(ui, "market.sell", &what, &fact, &count);
    if plan.stops.is_empty() {
        let extra = if !st.prefs.carriers {
            "include fleet carriers, "
        } else if !st.prefs.restricted_carriers {
            "include restricted carriers, "
        } else {
            ""
        };
        widgets::loading(ui, busy, "Planning again", "", |ui| {
            message_card(ui, icon::STOREFRONT, "No known buyer in range", &format!("Widen Buyers within, {extra}or fill the database: Database & feed imports every station from Spansh."));
        });
        return None;
    }
    let here = if gs.location.system.is_empty() { "where you are".to_string() } else { gs.location.system.clone() };
    let notes = [format!(
        "What a station pays is for the part of your hold it buys, as far as its demand goes, at its latest reported prices, which can change before you get there. Distances are from {here}."
    )];
    let mut nav = None;
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = space::S8;
        widgets::loading(ui, busy, "Planning again", "The lists below are from before", |ui| {
            ui.spacing_mut().item_spacing.y = widgets::GAP;
            with_notes(ui, height, top, "sell", &notes, |ui, _| {
                let stop = table_card(ui, None, true, |ui, rows| {
                    panel_head(ui, "Best single stop", "The stations that pay the most for what they buy of your hold, as far as their demand goes.");
                    sell_stops_table(ui, plan, goods, rows)
                });
                let item = table_card(ui, None, false, |ui, _| {
                    panel_head(ui, "Best buyer per commodity", "Where each commodity in your hold sells for the most; the price's tooltip has the next best.");
                    sell_items_table(ui, plan)
                });
                nav = stop.or(item);
            });
        });
    });
    nav
}

/// Sell my cargo's best single stops (`Market.dc.html`'s table): the station's name cell, how far (and how far from its
/// star), what it pays for what it buys of the hold, how much of the hold that is, and how old its prices are. `goods`:
/// how many commodities the hold has. Its rows scroll in `rows` (all of them shown when `None`). Returns the station
/// whose name was clicked.
fn sell_stops_table(ui: &mut Ui, plan: &finder::SellPlan, goods: usize, rows: Option<f32>) -> Option<Nav> {
    let w = columns_width(ui, rows);
    let (dist_w, pays_w, buys_w, upd_w) = (112.0, 120.0, 140.0, 104.0);
    let station_w = (w - dist_w - pays_w - buys_w - upd_w - COL_GAP * 4.0).max(160.0);
    let mut nav = None;
    let mut sort = TableSort::load(ui, SELL_STOPS);
    // How many tonnes of the hold it takes.
    let tonnes = |s: &finder::SellStop| s.lines.iter().map(|l| l.1).sum::<i64>();
    let kinds = |n: usize| if n == 1 { "commodity" } else { "commodities" };
    widgets::table(ui, SELL_STOPS, |t| {
        // Sortable columns: 0 station, 1 system (no heading of its own since the station's cell names it), 2 distance,
        // 3 what it pays, 4 the tonnes it takes, 5 age.
        let t = rows_scroll(t, rows)
            .column(Column::exact(station_w))
            .column(Column::exact(dist_w))
            .column(Column::exact(pays_w))
            .column(Column::exact(buys_w))
            .column(Column::exact(upd_w))
            .header(HEAD_H, |mut h| {
                h.col(|ui| widgets::th_sort(ui, "Station", 0, &mut sort, SELL_STOPS, false));
                h.col(|ui| widgets::right(ui, |ui| widgets::th_sort(ui, "Distance", 2, &mut sort, SELL_STOPS, false)));
                h.col(|ui| widgets::right(ui, |ui| widgets::th_sort(ui, "Pays, Cr", 3, &mut sort, SELL_STOPS, true)));
                h.col(|ui| widgets::right(ui, |ui| widgets::th_sort(ui, "Buys", 4, &mut sort, SELL_STOPS, true)));
                h.col(|ui| widgets::th_sort(ui, "Updated", 5, &mut sort, SELL_STOPS, true));
            });
        let order = sort.order(&plan.stops, |a, b, c| match c {
            0 => cmp_text(&a.hit.station, &b.hit.station),
            1 => cmp_text(&a.hit.system, &b.hit.system),
            2 => cmp_opt(a.hit.distance_ly, b.hit.distance_ly),
            3 => a.total.cmp(&b.total),
            4 => tonnes(a).cmp(&tonnes(b)),
            _ => a.hit.updated_unix.cmp(&b.hit.updated_unix),
        });
        t.body(|body| {
            body.rows(ROW_H, plan.stops.len(), |mut row| {
                let s = &plan.stops[order[row.index()]];
                let h = &s.hit;
                // What it buys, a line each: "Gold: 3 t × 51,245 Cr".
                let detail = s.lines.iter().map(|(n, t, p)| format!("{n}: {} t × {}", group(*t), cr(*p))).collect::<Vec<_>>().join("\n");
                row.col(|ui| {
                    let place = Place {
                        name: &h.station,
                        system: &h.system,
                        carrier: h.is_carrier,
                        planetary: h.is_planetary,
                        settlement: is_settlement(h.station_type.as_deref()),
                        access: h.carrier_access.as_deref(),
                        pad: h.max_pad,
                        ..Default::default()
                    };
                    if place.show(ui) {
                        nav = Some(Nav::Station(h.market_id));
                    }
                });
                row.col(|ui| distance_cell(ui, h.distance_ly, h.dist_ls));
                row.col(|ui| {
                    widgets::right(ui, |ui| ui.label(FIGURE.text(group(s.total)))).on_hover_text(detail.as_str());
                });
                row.col(|ui| {
                    let of = format!("{} of {goods} {}", s.lines.len(), kinds(goods));
                    stacked_right(ui, &format!("{} t", group(tonnes(s))), NUM, Some(&of), "").on_hover_text(detail.as_str());
                });
                row.col(|ui| {
                    widgets::freshness(ui, age_secs(h.updated_unix));
                });
            });
        });
    });
    nav
}

/// Sell my cargo's best buyer of each commodity in the hold (`Market.dc.html`'s table): the commodity (its page a click
/// away), how many tonnes, the best price (the next best in its tooltip), the station's name cell, how far and its
/// demand. Returns where a click goes.
fn sell_items_table(ui: &mut Ui, plan: &finder::SellPlan) -> Option<Nav> {
    let w = ui.available_width();
    let (t_w, price_w, dist_w, demand_w) = (72.0, 120.0, 112.0, 96.0);
    let flex = (w - t_w - price_w - dist_w - demand_w - COL_GAP * 5.0).max(0.0);
    let name_w = (flex * 0.4).max(140.0);
    let station_w = (flex - name_w).max(160.0);
    let mut nav = None;
    let mut sort = TableSort::load(ui, SELL_ITEMS);
    widgets::table(ui, SELL_ITEMS, |t| {
        // Sortable columns: 0 commodity, 1 tonnes, 2 price, 3 station, 4 system (no heading of its own since the
        // station's cell names it), 5 distance, 6 demand.
        let t = rows_scroll(t, None)
            .column(Column::exact(name_w))
            .column(Column::exact(t_w))
            .column(Column::exact(price_w))
            .column(Column::exact(station_w))
            .column(Column::exact(dist_w))
            .column(Column::exact(demand_w))
            .header(HEAD_H, |mut h| {
                h.col(|ui| widgets::th_sort(ui, "Commodity", 0, &mut sort, SELL_ITEMS, false));
                h.col(|ui| widgets::right(ui, |ui| widgets::th_sort(ui, "Tonnes", 1, &mut sort, SELL_ITEMS, true)));
                h.col(|ui| widgets::right(ui, |ui| widgets::th_sort(ui, "Best price, Cr", 2, &mut sort, SELL_ITEMS, true)));
                h.col(|ui| widgets::th_sort(ui, "Station", 3, &mut sort, SELL_ITEMS, false));
                h.col(|ui| widgets::right(ui, |ui| widgets::th_sort(ui, "Distance", 5, &mut sort, SELL_ITEMS, false)));
                h.col(|ui| widgets::right(ui, |ui| widgets::th_sort(ui, "Demand", 6, &mut sort, SELL_ITEMS, true)));
            });
        // A commodity nobody in range buys sorts last whichever way.
        let desc = sort.descending;
        let missing = move |v: Option<f64>| v.or(if desc { Some(f64::NEG_INFINITY) } else { None });
        let order = sort.order(&plan.per_item, |a, b, c| {
            let (x, y) = (a.2.first(), b.2.first());
            match c {
                0 => cmp_text(&a.0, &b.0),
                1 => a.1.cmp(&b.1),
                2 => cmp_opt(missing(x.map(|h| h.price as f64)), missing(y.map(|h| h.price as f64))),
                3 => cmp_text(x.map_or("", |h| h.station.as_str()), y.map_or("", |h| h.station.as_str())),
                4 => cmp_text(x.map_or("", |h| h.system.as_str()), y.map_or("", |h| h.system.as_str())),
                5 => cmp_opt(x.and_then(|h| h.distance_ly), y.and_then(|h| h.distance_ly)),
                _ => cmp_opt(missing(x.map(|h| h.quantity as f64)), missing(y.map(|h| h.quantity as f64))),
            }
        });
        t.body(|body| {
            body.rows(ROW_H, plan.per_item.len(), |mut row| {
                let (name, count, hits, whole) = &plan.per_item[order[row.index()]];
                row.col(|ui| {
                    if nav_label(ui, NAME.text(name), "Every buyer and the latest prices") {
                        nav = Some(Nav::Commodity { name: name.clone(), side: Some(Side::Sell) });
                    }
                });
                row.col(|ui| {
                    widgets::right(ui, |ui| ui.label(NUM.text(group(*count))));
                });
                let Some(h) = hits.first() else {
                    row.col(|ui| {
                        widgets::right(ui, |ui| ui.label(NUM_DIM.text("—")));
                    });
                    row.col(|ui| {
                        ui.label(role::SECONDARY.text("No buyer in range"));
                    });
                    row.col(|_| {});
                    row.col(|_| {});
                    return;
                };
                row.col(|ui| {
                    let r = widgets::right(ui, |ui| ui.label(FIGURE.text(group(h.price))));
                    let others: Vec<String> = hits.iter().skip(1).map(|o| format!("{} at {}, {}", cr(o.price), o.station, o.system)).collect();
                    if !others.is_empty() {
                        r.on_hover_text(format!("Next best:\n{}", others.join("\n")));
                    }
                });
                row.col(|ui| {
                    let place = Place {
                        name: &h.station,
                        system: &h.system,
                        carrier: h.is_carrier,
                        planetary: h.is_planetary,
                        settlement: is_settlement(h.station_type.as_deref()),
                        access: h.carrier_access.as_deref(),
                        pad: h.max_pad,
                        ..Default::default()
                    };
                    if place.show(ui) {
                        nav = Some(Nav::Station(h.market_id));
                    }
                });
                row.col(|ui| distance_cell(ui, h.distance_ly, h.dist_ls));
                row.col(|ui| {
                    // A buyer that wants less than the hold carries: the figure in WARN with its sign, and why.
                    if demand_short(h.quantity, *count) {
                        let text = format!("{} {}", icon::WARNING, group(h.quantity));
                        widgets::right(ui, |ui| ui.label(NUM.with_color(pal::WARN).text(text))).on_hover_text(demand_short_says(h.quantity, *count, whole.as_ref()));
                    } else {
                        widgets::right(ui, |ui| ui.label(NUM_DIM.text(group(h.quantity))));
                    }
                });
            });
        });
    });
    nav
}

/// Whether a buyer's demand falls short of the tonnes carried. Only a demand the market reported can: the database lists
/// a buyer only when its demand is above 0, so 0 or less means none was given, and that is no warning.
fn demand_short(demand: i64, carried: i64) -> bool {
    demand > 0 && demand < carried
}

/// A short Demand cell's tooltip: what the buyer wants of the hold, that selling past it pays less, and the best buyer
/// that takes the whole lot, if any in range does.
fn demand_short_says(demand: i64, carried: i64, whole: Option<&CommodityHit>) -> String {
    let next = match whole {
        Some(h) => format!("The best buyer in range that takes all {} t: {} in {}, at {} a tonne.", group(carried), h.station, h.system, cr(h.price)),
        None => format!("No buyer in range wants all {} t.", group(carried)),
    };
    format!("This buyer wants {} t of your {} t. The price it pays falls once its demand is met, so selling the rest there pays less.\n\n{next}", group(demand), group(carried))
}

fn describe_watch(w: &PriceWatch) -> String {
    let digits = nexus_data::names::group_digits;
    let mut s = format!("{}: a station {} {} Cr", w.commodity, if w.sell { "pays at least" } else { "sells it for at most" }, digits(w.price));
    s += &if w.max_ly > 0.0 { format!(" within {:.0} ly", w.max_ly) } else { " anywhere".to_string() };
    if let Some(p) = w.min_pad {
        s += &format!(", {p} pad");
    }
    s += &format!(", {} {} t+", if w.sell { "demand" } else { "stock" }, digits(w.min_qty.max(1)));
    if w.carriers {
        s += if w.restricted_carriers { ", carriers (restricted too)" } else { ", carriers too" };
    }
    s
}

/// Distances an alert's "within" steps through, ly (0, anywhere, is the chip beside it).
const ALERT_LY: &[f64] = &[10.0, 25.0, 50.0, 75.0, 100.0, 150.0, 250.0, 500.0, 1_000.0, 2_500.0, 5_000.0, 10_000.0, 20_000.0];

/// How far − and + move a price: its second digit, so the steps stay round at any price (1,000 Cr around 48,000 Cr,
/// 100,000 Cr around 1.5 M Cr), never less than 1 Cr.
fn price_step(price: i64) -> f64 {
    let v = price.max(1) as f64;
    10f64.powf(v.log10().floor() - 1.0).max(1.0)
}

/// What a new price alert can be measured against: the commodity's galactic average, and the best price in its range
/// right now (the highest a station pays, or the lowest one sells for).
pub struct AlertRef {
    average: Option<i64>,
    best: Option<CommodityHit>,
}

/// Asks for the prices the new alert can be measured against when what it asks for changed: the galactic average and
/// the best price in its range now, with its filters (prices up to 72 h old).
fn alert_reference(gs: &GameState, db: &GalaxyDb, ctx: &egui::Context, st: &mut MarketUi) {
    let w = &st.new_watch;
    let key = alert_ref_key(w, gs);
    if st.alert_ref_key.as_deref() == Some(key.as_str()) || st.alert_ref.busy() {
        return;
    }
    st.alert_ref_key = Some(key.clone());
    let (db, origin) = (db.clone(), gs.location.star_pos);
    let q = CommodityQuery {
        commodity: w.commodity.trim().to_string(),
        mode: if w.sell { TradeMode::SellToStation } else { TradeMode::BuyFromStation },
        origin,
        max_distance_ly: (w.max_ly > 0.0).then_some(w.max_ly),
        min_pad: w.min_pad,
        max_age_hours: Some(72.0),
        min_quantity: w.min_qty.max(1),
        include_carriers: w.carriers,
        include_restricted_carriers: w.restricted_carriers,
        own_carriers: finder::own_carriers(gs),
        include_planetary: true,
        limit: 1,
        sort: Sort::BestPrice,
    };
    st.alert_ref.run(ctx, move || {
        let found = (|| {
            let average = db.commodity_summary(&q.commodity, q.max_age_hours).map_err(|e| e.to_string())?.and_then(|s| s.average);
            let best = db.search_commodity(&q).map_err(|e| e.to_string())?.into_iter().next();
            Ok(AlertRef { average, best })
        })();
        (key, found)
    });
}

/// What the new alert's reference prices depend on: its commodity, side, range, pad, carriers, quantity and the system.
fn alert_ref_key(w: &PriceWatch, gs: &GameState) -> String {
    format!("{:?}", (w.commodity.trim().to_lowercase(), w.sell, w.max_ly.round() as i64, w.min_pad, w.carriers, w.restricted_carriers, w.min_qty, gs.location.system_address, finder::own_carriers(gs)))
}

/// The reference prices to show: only an answer asked for `key`, the rule as it stands. While a changed rule's prices
/// load, the last answer belongs to another commodity or side, and a click on it would set a wrong price.
fn alert_ref_current<'a>(last: Option<&'a (String, Result<AlertRef, String>)>, key: &str) -> Option<&'a AlertRef> {
    last.filter(|(k, _)| k == key).and_then(|(_, r)| r.as_ref().ok())
}

/// The new alert's "Measure it against" field: its galactic average and the best price in its range now, each a
/// button that makes it the alert's price (returned when clicked).
fn alert_reference_buttons(ui: &mut Ui, w: &PriceWatch, r: &AlertRef) -> Option<i64> {
    let mut set = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = space::S8;
        if let Some(a) = r.average
            && widgets::button(ui, &format!("Average {}", cr(a))).on_hover_text("The galactic average the game reports for it. Click to make it the alert's price.").clicked()
        {
            set = Some(a);
        }
        let range = if w.max_ly > 0.0 { format!(" within {:.0} ly", w.max_ly) } else { String::new() };
        match &r.best {
            Some(h) => {
                let what = if w.sell { "Best paid" } else { "Cheapest" };
                let tip = format!(
                    "{what}{range} now: at {} in {}, reported {} ago, with the filters of this alert (prices up to 72 h old). Click to make it the alert's price: the alert then fires when a station {} that.",
                    h.station,
                    h.system,
                    age(h.updated_unix).0,
                    if w.sell { "pays at least" } else { "sells for at most" }
                );
                if widgets::button(ui, &format!("{what} now {}", cr(h.price))).on_hover_text(tip).clicked() {
                    set = Some(h.price);
                }
            }
            None => {
                let side = if w.sell { "buys" } else { "sells" };
                ui.add_sized(egui::vec2(0.0, 32.0), egui::Label::new(role::SECONDARY.text(format!("No market{range} {side} it with these filters now."))))
                    .on_hover_text("Prices up to 72 h old, with the alert's landing pad, quantity and fleet carriers.");
            }
        }
    });
    set
}

/// Price alerts' table, for its sort.
const ALERTS_TABLE: &str = "price-alerts";

/// Price alerts (the redesign's anatomy): the new alert's fields in a card ending with Add alert, and what to measure
/// its price against; what the alerts do under it; the alerts in a table card with the feed's line at its foot (each
/// switched on or off, or deleted); what the alerts can't see at the end. `height` and `top`: the body's, for
/// [`with_notes`]. Returns whether the rules changed (settings to save) and whether the feed's line was clicked.
#[allow(clippy::too_many_arguments)]
fn alerts_tab(ui: &mut Ui, gs: &GameState, svc: &MarketService, db: &GalaxyDb, st: &mut MarketUi, watches: &mut Vec<PriceWatch>, height: f32, top: f32) -> bool {
    let mut changed = false;
    if st.commodities.is_empty() {
        st.commodities = db.commodities();
    }
    let known = !st.new_watch.commodity.trim().is_empty() && svc.resolves(st.new_watch.commodity.trim());
    if known {
        alert_reference(gs, db, ui.ctx(), st);
    }
    let mut add = false;
    let mut set = None;
    {
        let (w, all, recent, reference) = (&mut st.new_watch, &st.commodities, &st.prefs.recent, &st.alert_ref.last);
        widgets::filter_card(ui, |f| {
            f.field("Commodity", "Pick it from the list: a rule fires only for a commodity Elite Nexus knows.", |ui| {
                // The field and its ▾ side by side.
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = space::S8;
                    widgets::combobox_grouped(ui, "alert-commodity", &mut w.commodity, "A commodity: Tritium…", 240.0, |t| trip_rows(all, recent, &[], t));
                });
            });
            f.field("Alert when a station", "", |ui| {
                widgets::segmented(ui, &mut w.sell, &[(true, "pays at least"), (false, "sells for at most")]);
            });
            f.field("Price", "Type a price, or step it with − and + by an amount that fits it: 1,000 Cr around 48,000 Cr, 100,000 Cr around 1.5 M Cr.", |ui| {
                let mut price = w.price as f64;
                if widgets::number_field(ui, &mut price, 1.0..=100_000_000.0, Steps::By(price_step(w.price)), 0, " Cr").changed() {
                    w.price = price.round() as i64;
                }
            });
            f.field("Within", "From where you are when the market report arrives, or anywhere.", |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = space::S8;
                    let mut anywhere = w.max_ly <= 0.0;
                    if widgets::chip_toggle(ui, &mut anywhere, "Anywhere").changed() {
                        w.max_ly = if anywhere { 0.0 } else { 50.0 };
                    }
                    if !anywhere {
                        widgets::number_field(ui, &mut w.max_ly, 1.0..=20_000.0, Steps::Through(ALERT_LY), 0, " ly");
                    }
                });
            });
            f.field("Landing pad", PAD_TIP, |ui| {
                pad_picker(ui, &mut w.min_pad);
            });
            f.field(if w.sell { "Demand at least" } else { "Stock at least" }, "", |ui| {
                let mut q = w.min_qty.clamp(1, 1_000_000) as u32;
                if widgets::whole_field(ui, &mut q, 1..=1_000_000, Steps::Through(TONNES), " t").changed() {
                    w.min_qty = i64::from(q);
                }
            });
            f.field("Include", "Fleet carriers' orders: their owners set the prices, and they move.", |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = space::S8;
                    carrier_chips(ui, &mut w.carriers, &mut w.restricted_carriers);
                });
            });
            if let Some(r) = alert_ref_current(reference.as_ref(), &alert_ref_key(w, gs)).filter(|_| known) {
                f.field("Measure it against", "Click one to make it the alert's price.", |ui| set = alert_reference_buttons(ui, w, r));
            }
            f.action(|ui| {
                add = ui.add_enabled_ui(known, |ui| widgets::action_tall(ui, &format!("{} Add alert", icon::BELL_RINGING), widgets::Action::Primary)).inner.clicked();
            });
        });
    }
    if let Some(p) = set {
        st.new_watch.price = p;
    }
    if add {
        let mut rule = st.new_watch.clone();
        rule.commodity = rule.commodity.trim().to_string();
        rule.enabled = true;
        watches.push(rule);
        changed = true;
    }
    if !known && !st.new_watch.commodity.trim().is_empty() {
        widgets::banner(ui, widgets::Tone::Warn, "Unknown commodity", "Pick one from the list under the Commodity field: an alert fires only for a commodity Elite Nexus knows.");
    }
    if svc.feed_state().is_none() {
        widgets::banner(
            ui,
            widgets::Tone::Warn,
            "The live feed is off",
            "Only markets you open yourself are checked. Turn on \"Receive the live market feed\" in Accounts & sync for alerts from all over the galaxy.",
        );
    }
    let on = watches.iter().filter(|w| w.enabled).count();
    let count = if watches.is_empty() { String::new() } else { format!("{} · {on} on", took_words(watches.len(), "alert", "alerts", None)) };
    widgets::results_note(
        ui,
        "market.alerts",
        "Every market update from the live feed, and every market you open, is checked against your alerts the moment it arrives, usually seconds after a commander docks.",
        "",
        &count,
    );
    let notes = ["An alert fires at most once per station an hour, as a toast and, with voice on, spoken. Distances are from where you are when the report arrives.".to_string()];
    with_notes(ui, height, top, "alerts", &notes, |ui, room| {
        table_card(ui, room, false, |ui, rows| {
            if watches.is_empty() {
                ui.add_space(space::S12);
                table_empty(ui, icon::BELL_RINGING, "No alerts yet", "Example: Tritium, a station pays at least 60,000\u{a0}Cr, within 50\u{a0}ly. Set one up in the card above.");
                ui.add_space(space::S12);
            } else {
                changed |= alerts_table(ui, svc, watches, rows);
            }
        });
    });
    changed
}

/// The price alerts in a table: the commodity and which way it fires, the price, how far, the pad, the stock or demand
/// it needs, whether carriers count, and a switch and a delete button. Its rows scroll in `rows` (all shown when
/// `None`). Returns whether the rules changed.
fn alerts_table(ui: &mut Ui, svc: &MarketService, watches: &mut Vec<PriceWatch>, rows: Option<f32>) -> bool {
    let w = columns_width(ui, rows);
    let (price_w, within_w, pad_w, qty_w, on_w, del_w) = (140.0, 104.0, 52.0, 120.0, 64.0, 36.0);
    let alert_w = (w - price_w - within_w - pad_w - qty_w - on_w - del_w - COL_GAP * 6.0).max(200.0);
    let mut sort = TableSort::load(ui, ALERTS_TABLE);
    let (mut remove, mut changed) = (None, false);
    let order = sort.order(watches.as_slice(), |a, b, c| match c {
        0 => cmp_text(&a.commodity, &b.commodity),
        1 => a.price.cmp(&b.price),
        2 => a.max_ly.total_cmp(&b.max_ly),
        _ => a.min_qty.cmp(&b.min_qty),
    });
    widgets::table(ui, ALERTS_TABLE, |t| {
        let t = rows_scroll(t, rows)
            .column(Column::exact(alert_w))
            .column(Column::exact(price_w))
            .column(Column::exact(within_w))
            .column(Column::exact(pad_w))
            .column(Column::exact(qty_w))
            .column(Column::exact(on_w))
            .column(Column::exact(del_w))
            .header(HEAD_H, |mut h| {
                h.col(|ui| widgets::th_sort(ui, "Alert", 0, &mut sort, ALERTS_TABLE, false));
                h.col(|ui| widgets::right(ui, |ui| widgets::th_sort(ui, "Price", 1, &mut sort, ALERTS_TABLE, true)));
                h.col(|ui| widgets::right(ui, |ui| widgets::th_sort(ui, "Within", 2, &mut sort, ALERTS_TABLE, false)));
                h.col(|ui| widgets::th(ui, "Pad"));
                h.col(|ui| widgets::right(ui, |ui| widgets::th_sort(ui, "At least", 3, &mut sort, ALERTS_TABLE, true)));
                h.col(|ui| widgets::th(ui, "On"));
                h.col(|_| {});
            });
        t.body(|body| {
            body.rows(ROW_H, watches.len(), |mut row| {
                let i = order[row.index()];
                let w = &mut watches[i];
                let resolves = svc.resolves(&w.commodity);
                row.col(|ui| {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        let ink = if w.enabled { pal::TEXT } else { pal::DIM };
                        ui.add(egui::Label::new(NAME.with_color(ink).text(&w.commodity)).truncate()).on_hover_text(describe_watch(w));
                        let suffix = match (w.carriers, w.restricted_carriers) {
                            (true, true) => ", carriers (restricted too)",
                            (true, false) => ", carriers too",
                            (false, _) => "",
                        };
                        let under = match (resolves, w.sell) {
                            (false, _) => "Unknown commodity: this rule can't fire".to_string(),
                            (true, true) => format!("A station pays at least{suffix}"),
                            (true, false) => format!("A station sells for at most{suffix}"),
                        };
                        let look = if resolves { FOOT } else { FOOT.with_color(pal::WARN) };
                        ui.add(egui::Label::new(look.text(under)).truncate());
                    });
                });
                row.col(|ui| {
                    widgets::right(ui, |ui| ui.label(FIGURE.text(cr(w.price))));
                });
                row.col(|ui| {
                    let within = if w.max_ly > 0.0 { ly(w.max_ly) } else { "Anywhere".to_string() };
                    widgets::right(ui, |ui| ui.label(if w.max_ly > 0.0 { NUM.text(within) } else { NUM_DIM.text(within) }));
                });
                row.col(|ui| {
                    match w.min_pad {
                        Some(p) => ui.label(NUM.text(p.to_string())),
                        None => ui.label(NUM_DIM.text("Any")),
                    };
                });
                row.col(|ui| {
                    let q = format!("{} t", group(w.min_qty.max(1)));
                    stacked_right(ui, &q, NUM, Some(if w.sell { "demand" } else { "stock" }), "");
                });
                row.col(|ui| {
                    changed |= widgets::switch(ui, &mut w.enabled).on_hover_text(if w.enabled { "On: click to pause it" } else { "Paused: click to switch it on" }).changed();
                });
                row.col(|ui| {
                    if widgets::icon_button(ui, icon::TRASH, "Delete this alert").clicked() {
                        remove = Some(i);
                    }
                });
            });
        });
    });
    if let Some(i) = remove {
        watches.remove(i);
        changed = true;
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    /// On Every rare good the filters are greyed out, and each tooltip says why; elsewhere they're as they were.
    #[test]
    fn a_filter_that_does_not_apply_says_why() {
        assert_eq!(with_off("Least stock.", None), "Least stock.");
        assert_eq!(with_off("Least stock.", Some(RARE_HOMES_OFF)), format!("Least stock.\n\n{RARE_HOMES_OFF}"));
        assert_eq!(with_off("", Some(RARE_HOMES_OFF)), RARE_HOMES_OFF, "Sort by has no tooltip of its own");
    }

    /// Find commodity's counts and the line under the filters name the limit the list was searched with, so they stay
    /// true after Show more (the maintainer couldn't tell what "100+" meant).
    #[test]
    fn find_commodity_names_the_limit_it_searched_with() {
        assert_eq!(list_count(42, 100), "42");
        assert_eq!(list_count(100, 100), "100+");
        assert_eq!(list_count(150, 200), "150", "after Show more, a list that ended early is whole");
        assert_eq!(list_count(200, 200), "200+");
        assert_eq!(cap_fact(100, 100, "nearest first", false), "The first 100 are listed.");
        assert_eq!(cap_fact(200, 200, "nearest first", true), "The first 200, nearest first, are listed.");
        assert_eq!(cap_fact(150, 200, "nearest first", false), "");
        let tip = show_tip(200);
        assert!(tip.contains("first 200") && tip.contains("\"200+\"") && tip.contains("Show 100 more") && tip.contains("quick"), "{tip}");
    }

    /// Price alerts' "Measure it against" shows only prices found for the rule as it stands: while Painite's load, the
    /// answer found for Tritium (or for the other side) isn't offered, so a click can't set another good's price.
    #[test]
    fn alert_reference_is_shown_only_for_its_own_rule() {
        let gs = GameState::default();
        let mut w = PriceWatch { commodity: "Tritium".into(), sell: true, ..Default::default() };
        let tritium = alert_ref_key(&w, &gs);
        let last = (tritium.clone(), Ok(AlertRef { average: Some(48_000), best: None }));
        assert_eq!(alert_ref_current(Some(&last), &tritium).and_then(|r| r.average), Some(48_000));
        w.commodity = "Painite".into();
        assert!(alert_ref_current(Some(&last), &alert_ref_key(&w, &gs)).is_none(), "another commodity's prices");
        w.commodity = "Tritium".into();
        w.sell = false;
        assert!(alert_ref_current(Some(&last), &alert_ref_key(&w, &gs)).is_none(), "the other side's prices");
        let failed: (String, Result<AlertRef, String>) = (tritium.clone(), Err("locked".into()));
        assert!(alert_ref_current(Some(&failed), &tritium).is_none());
    }

    /// A station's line in the Station tab's list keeps how old its prices are, however long its name and kind
    /// (nhok0169, issue 4: "Planetary Outpost · 112 goods · reported…" lost the age).
    #[test]
    fn a_long_station_line_keeps_its_age() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let line = ListLine { text: "Planetary Outpost · 112 goods".into(), tail: " · 12 h ago".into(), dot: Some(pal::DIM) };
        let mut texts: Vec<(String, bool)> = Vec::new();
        let mut whole_cut = false;
        for _ in 0..2 {
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(LIST_W, 200.0))), ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| {
                ui.set_width(LIST_W - 24.0);
                list_row(ui, "Gallun's Inheritance of the Long Name", icon::HEXAGON, None, &line, false, true);
                // As one line, as it was drawn before, the row's room cuts it at the end: the age.
                let room = LIST_W - 24.0 - space::S8 - 28.0 - space::S12 - 34.0 - 13.0;
                whole_cut = one_line(ui, &line.whole(), FOOT, room).elided;
            });
            out.textures_delta.clear();
            texts = out.shapes.iter().filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some((t.galley.text().to_string(), t.galley.elided)),
                _ => None,
            }).collect();
        }
        assert!(whole_cut, "the line is long enough to be cut");
        assert!(texts.iter().any(|(t, cut)| t == " · 12 h ago" && !cut), "{texts:?}");
        assert!(texts.iter().any(|(t, cut)| t.starts_with("Planetary") && *cut), "the kind gives up its room: {texts:?}");
    }

    fn info(name: &str, symbol: &str, category: &str, rare: bool) -> CommodityInfo {
        CommodityInfo { symbol: symbol.into(), name: name.into(), category: category.into(), is_rare: rare }
    }

    fn sample() -> Vec<CommodityInfo> {
        vec![
            info("Gold", "gold", "Metals", false),
            info("Low Temperature Diamonds", "lowtemperaturediamond", "Minerals", false),
            info("Thargoid Probe", "unknownartifact2", "Salvage", false),
            info("Thargoid Sensor", "unknownartifact", "Salvage", false),
            info("Tritium", "tritium", "Chemicals", false),
            info("Void Opal", "opal", "Minerals", false),
            info("Goliath Spider Silk", "goliathspidersilk", "Textiles", true),
            info("Painite", "painite", "Minerals", false),
        ]
    }

    /// One frame 900 wide with the texts as `prefs` say: a table card with a legend (or without, `legend`) around a
    /// 30-pt block, and the Station bar's height. Returns the card's height, the rows' room it handed the table, and the
    /// bar's height.
    fn legend_frame(ctx: &egui::Context, legend: bool) -> (f32, f32, f32) {
        let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 700.0))), ..Default::default() };
        let (mut card, mut rows, mut bar) = (0.0, 0.0, 0.0);
        let mut out = ctx.run_ui(input, |ui| {
            let top = ui.cursor().top();
            rows = table_card(ui, Some(400.0), legend, |ui, rows| {
                ui.allocate_exact_size(egui::vec2(10.0, 30.0), egui::Sense::hover());
                rows.unwrap_or(0.0)
            });
            card = ui.min_rect().bottom() - top;
            bar = foot_height(ui, 900.0 - COL_GAP);
        });
        out.textures_delta.clear();
        (card, rows, bar)
    }

    fn texts_ctx(prefs: crate::texts::TextPrefs) -> egui::Context {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        crate::texts::install(&ctx, prefs);
        ctx
    }

    /// The freshness legend closed (by its X or by Hide explanations) takes no height at either place it's drawn: a table
    /// card ends as one without a legend and hands its rows the room, and the Station tab's bar is gone.
    #[test]
    fn a_closed_freshness_legend_gives_its_room_back() {
        let open = texts_ctx(Default::default());
        let (open_card, open_rows, open_bar) = legend_frame(&open, true);
        assert!(open_bar > 30.0, "open, the bar has the legend's lines: {open_bar}");
        let mut closed = crate::texts::TextPrefs::default();
        closed.set_closed(FRESHNESS_KEY, true);
        for prefs in [closed, crate::texts::TextPrefs { hide_explanations: true, ..Default::default() }] {
            let ctx = texts_ctx(prefs);
            let (card, rows, bar) = legend_frame(&ctx, true);
            let bare = legend_frame(&texts_ctx(Default::default()), false);
            assert_eq!(bar, 0.0, "no bar");
            assert!((card - bare.0).abs() < 0.5, "a card with its legend closed ends as one without: {card} vs {}", bare.0);
            assert!((rows - bare.1).abs() < 0.5 && rows > open_rows, "the rows get the room: {rows} vs {open_rows}");
            assert!(card < open_card);
        }
    }

    /// The Station tab stays the Station tab with its legend closed: only the bar goes. (Taking "no bar" for "another
    /// tab" drew nothing at all.)
    #[test]
    fn the_station_tab_draws_without_its_legend_bar() {
        assert_eq!(station_layout(Tab::Docked, 42.0), (true, true));
        assert_eq!(station_layout(Tab::Docked, 0.0), (true, false));
        assert_eq!(station_layout(Tab::Commodity, 42.0), (false, false));
    }

    /// With the legend closed, each dot says what its colour means.
    #[test]
    fn a_freshness_dot_says_what_its_colour_means() {
        assert_eq!(crate::widgets::freshness_says(28 * 3600), "28 h ago. Yellow: older than 12 h, check before you fly.");
        assert!(crate::widgets::freshness_says(5 * 60).contains("Green: under 1 h old"));
        assert!(crate::widgets::freshness_says(3 * 3600).contains("Grey: 1 to 12 h old"));
    }

    fn names(all: &[CommodityInfo], typed: &str) -> Vec<String> {
        rank_commodities(all, typed, 10).into_iter().map(|c| c.name.clone()).collect()
    }

    /// The search field's list. Nothing typed: the Rare Goods page as one entry (rare goods aren't listed one by one
    /// there), the recent ones, then every commodity under its category's heading; nothing untradeable or retired.
    /// Typed: the Rare Goods page first when the words fit, then the best matches among every commodity, rare goods too.
    #[test]
    fn one_list_by_category_with_rare_goods_as_one() {
        let all = vec![
            info("Silver", "silver", "Metals", false),
            info("Gold", "gold", "Metals", false),
            info("Sothis Crystalline Gold", "sothiscrystallinegold", "Metals", true),
            info("Rusani Old Smokey", "rusanioldsmokey", "Legal Drugs", true),
            info("Tobacco", "tobacco", "Legal Drugs", false),
            info("Bauxite", "bauxite", "Minerals", false),
            info("Unknown", "unknown", "NonMarketable", false),
            info("Galactic Travel Guide", "galactictravelguide", "Salvage", true),
        ];
        // A heading as "# name", an entry as its text.
        let lines = |rows: &[ListRow]| {
            rows.iter()
                .map(|r| match r {
                    ListRow::Heading(h) => format!("# {h}"),
                    ListRow::Item(s) => s.text.clone(),
                })
                .collect::<Vec<_>>()
        };
        let entry = |rows: &[ListRow], text: &str| match rows.iter().find(|r| matches!(r, ListRow::Item(s) if s.text == text)) {
            Some(ListRow::Item(s)) => (s.detail.clone(), s.starred),
            _ => panic!("no entry {text}"),
        };

        let browse = commodity_rows(&all, &[], "");
        // Rare Goods on top, where it's seen (NetworX on the Frontier Forums didn't find it at the end).
        assert_eq!(lines(&browse), vec!["# Rare goods", "Rare Goods", "# Legal Drugs", "Tobacco", "# Metals", "Gold", "Silver", "# Minerals", "Bauxite"], "no Salvage: its only good is retired");
        assert_eq!(entry(&browse, "Gold"), (String::new(), false), "the heading says the category");
        assert_eq!(entry(&browse, "Rare Goods"), ("all 2 rare goods".to_string(), true));

        let recent = commodity_rows(&all, &["Gold".into(), "Rusani Old Smokey".into()], "");
        assert_eq!(lines(&recent)[..6], ["# Rare goods", "Rare Goods", "# Recent", "Gold", "Rusani Old Smokey", "# Legal Drugs"].map(String::from), "the recent ones after it");
        assert_eq!(entry(&recent, "Rusani Old Smokey"), ("Legal Drugs · rare".to_string(), true), "a rare good opened lately, with its category");
        assert_eq!(lines(&recent).iter().filter(|l| *l == "Gold").count(), 2, "and again under its category");

        // Typed: every commodity, rare goods one by one; no headings.
        assert_eq!(lines(&commodity_rows(&all, &[], "gol")), vec!["Gold", "Sothis Crystalline Gold"]);
        assert_eq!(lines(&commodity_rows(&all, &[], "toba")), vec!["Tobacco"]);
        assert_eq!(lines(&commodity_rows(&all, &["Gold".into()], "smokey")), vec!["Rusani Old Smokey"], "recent ones aren't added to matches");
        let rare = commodity_rows(&all, &[], "rare");
        assert_eq!(lines(&rare), vec!["Rare Goods"]);
        assert_eq!(entry(&rare, "Rare Goods").0, "all 2 rare goods");
        assert!(commodity_rows(&all, &[], "unknown").is_empty(), "nothing untradeable");
        assert!(commodity_rows(&all, &[], "travel").is_empty(), "nothing retired");
    }

    /// Every rare good: nearest first, a station of unknown place and an unknown station after them by name; a heading
    /// puts the goods without a report last either way; retired goods aren't listed.
    #[test]
    fn every_rare_good_nearest_first() {
        let home = |name: &str, category: &str, buy: Option<i64>| nexus_galaxy::RareHome {
            symbol: name.to_lowercase().replace(' ', ""),
            name: name.into(),
            category: category.into(),
            market_id: Some(1),
            station: None,
            row: buy.map(|b| nexus_galaxy::MarketRow { symbol: String::new(), name: String::new(), category: String::new(), buy: b, sell: 0, mean: 0, stock: 3, stock_bracket: None, demand: 0, demand_bracket: None, updated_unix: 0 }),
        };
        let homes = vec![home("Azure Milk", "Foods", Some(6_000)), home("Lavian Brandy", "Legal Drugs", None), home("Bast Snake Gin", "Legal Drugs", Some(5_000)), home("Eden Apples", "Foods", Some(0))];
        // Brandy 40 ly away, Milk 10; Gin and Apples of unknown place, by name.
        let away = [Some(10.0), Some(40.0), None, None];
        assert_eq!(homes_order(&homes, &away, TableSort::default()), vec![0, 1, 2, 3]);
        let by = |column: u8, descending: bool| TableSort { column: Some(column), descending };
        // The price, cheapest first: no report (Brandy) and not on sale (Apples) last, either way.
        assert_eq!(homes_order(&homes, &away, by(3, false)), vec![2, 0, 1, 3]);
        assert_eq!(homes_order(&homes, &away, by(3, true)), vec![0, 2, 1, 3]);
        assert_eq!(homes_order(&homes, &away, by(0, false)), vec![0, 2, 3, 1]);
        // By home station: a good whose station the database doesn't know comes last either way.
        let at = |name: &str| nexus_galaxy::StationInfo {
            market_id: 1,
            name: name.into(),
            station_type: None,
            system: String::new(),
            system_id64: None,
            pos: None,
            dist_ls: None,
            max_pad: None,
            is_carrier: false,
            is_planetary: false,
            is_odyssey_settlement: false,
            services: Services::NONE,
            material_trader: None,
            tech_broker: None,
            economy: None,
            second_economy: None,
            faction: None,
            faction_state: None,
            government: None,
            allegiance: None,
            carrier_docking_access: None,
            updated_unix: 0,
            market_updated_unix: 0,
            commodity_count: 0,
        };
        let mut placed = homes.clone();
        placed[0].station = Some(at("Zeta Port"));
        placed[2].station = Some(at("Alpha Port"));
        assert_eq!(homes_order(&placed, &away, by(1, false)), vec![2, 0, 1, 3]);
        assert_eq!(homes_order(&placed, &away, by(1, true)), vec![0, 2, 1, 3]);
        // Retired goods aren't listed, as in the search field's count.
        assert!(home_listed(&homes[0]));
        assert!(!home_listed(&home("Galactic Travel Guide", "Salvage", None)));
    }

    /// The Shopping trip's field lists what Find commodity's does, less the Rare Goods page and the goods on the list
    /// already; a heading left with nothing under it goes too.
    #[test]
    fn the_trip_field_leaves_out_rare_goods_as_one_and_goods_listed() {
        let all = vec![
            info("Silver", "silver", "Metals", false),
            info("Gold", "gold", "Metals", false),
            info("Rusani Old Smokey", "rusanioldsmokey", "Legal Drugs", true),
            info("Tobacco", "tobacco", "Legal Drugs", false),
        ];
        let lines = |rows: &[ListRow]| {
            rows.iter()
                .map(|r| match r {
                    ListRow::Heading(h) => format!("# {h}"),
                    ListRow::Item(s) => s.text.clone(),
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(lines(&trip_rows(&all, &[], &[], "")), ["# Legal Drugs", "Tobacco", "# Metals", "Gold", "Silver"]);
        let listed = ["Tobacco".to_string(), "Gold".to_string()];
        assert_eq!(lines(&trip_rows(&all, &["Tobacco".into()], &listed, "")), ["# Metals", "Silver"], "no empty Recent or Legal Drugs heading");
        assert_eq!(lines(&trip_rows(&all, &[], &[], "smokey")), ["Rusani Old Smokey"], "a rare good by its name");
        assert!(trip_rows(&all, &[], &[], "rare").is_empty(), "no Rare Goods page");
    }

    /// The Shopping trip's goods load from settings saved before it (none), and a hand-edited list comes back into
    /// shape: no blank or repeated goods, at most eight, tonnes in range (1, any amount, when the file has none).
    #[test]
    fn trip_goods_load_and_heal() {
        let old: MarketPrefs = serde_json::from_str(r#"{"radius": 40}"#).unwrap();
        assert!(old.sanitized().trip.is_empty());
        let edited: MarketPrefs = serde_json::from_str(
            r#"{"trip": [{"symbol": "cobalt", "name": "Cobalt", "tonnes": 20}, {"symbol": "", "name": "Nothing"}, {"symbol": "Cobalt", "name": "Cobalt", "tonnes": 5},
                {"symbol": "gold", "name": "Gold", "tonnes": -3}, {"symbol": "silver", "name": "Silver", "tonnes": 99999}, {"symbol": "bauxite", "name": "Bauxite"}]}"#,
        )
        .unwrap();
        let trip = edited.sanitized().trip;
        assert_eq!(trip.iter().map(|g| (g.symbol.as_str(), g.tonnes)).collect::<Vec<_>>(), [("cobalt", 20), ("gold", 1), ("silver", MAX_CARGO), ("bauxite", 1)]);
        let goods: Vec<String> = (0..12).map(|i| format!(r#"{{"symbol": "g{i}", "name": "G{i}"}}"#)).collect();
        let many: MarketPrefs = serde_json::from_str(&format!(r#"{{"trip": [{}]}}"#, goods.join(","))).unwrap();
        assert_eq!(many.sanitized().trip.len(), finder::TRIP_GOODS);
    }

    /// What's aboard counts towards a good's tonnes (not mission cargo or stolen goods); a good that's all aboard drops
    /// out of the trip.
    #[test]
    fn what_is_aboard_counts_towards_the_trip() {
        let mut gs = GameState::default();
        let entry = |symbol: &str, count: i64, stolen: i64, mission_id: Option<u64>| nexus_model::inventory::CargoEntry { symbol: symbol.into(), name: String::new(), count, stolen, mission_id };
        gs.inventory.cargo.items = vec![entry("cobalt", 5, 0, None), entry("Cobalt", 4, 4, None), entry("cobalt", 30, 0, Some(77)), entry("gold", 2, 0, None)];
        assert_eq!(trip_aboard(&gs, "cobalt"), 5, "stolen and mission cargo don't count");
        let good = |symbol: &str, name: &str, tonnes: i64| TripGood { symbol: symbol.into(), name: name.into(), tonnes };
        let goods = [good("cobalt", "Cobalt", 20), good("gold", "Gold", 1), good("silver", "Silver", 10)];
        let lines = trip_lines(&goods, |s| trip_aboard(&gs, s));
        assert_eq!(lines, [("cobalt".to_string(), "Cobalt".to_string(), 15), ("silver".to_string(), "Silver".to_string(), 10)], "Gold is aboard");
    }

    /// A carrier's docking access as its tag says it, in the journal's spelling or Spansh's.
    #[test]
    fn docking_access_badges() {
        let word = |a: Option<&str>| access_tag(a).0;
        assert_eq!(word(Some("all")), "Open");
        assert_eq!(word(Some("All")), "Open");
        assert_eq!(word(Some("none")), "Owner only");
        assert_eq!(word(Some("friends")), "Friends");
        assert_eq!(word(Some("squadron")), "Squadron");
        assert_eq!(word(Some("squadronfriends")), "Squadron, friends");
        assert_eq!(word(Some("Squadron Friends")), "Squadron, friends");
        assert_eq!(word(None), "Docking unknown", "never reported");
        assert_eq!(word(Some("something new")), "Docking unknown");
        assert_eq!(access_tag(Some("squadron")).1, pal::GOLD, "the squadron's colour");
        assert_eq!(carrier_access("Squadron Friends"), "squadron and friends");
        assert_eq!(carrier_access("none"), "nobody but the owner");
    }

    /// How long an order stood, in words: up to the latest report, never to now, and per side (a buy order the report
    /// before didn't have may have been a sale then).
    #[test]
    fn how_long_an_order_stood_in_words() {
        const D: i64 = 86_400;
        let last = 100 * D;
        let since = |s, selling| stood_words(s, selling, last);
        let changed = since(Stood::Since { since: 88 * D, before: 82 * D, previous: 50_000 }, false);
        assert!(changed.starts_with("Price unchanged in every report from ") && changed.contains("to the latest") && changed.contains("(12\u{a0}d)"), "{changed}");
        assert!(changed.ends_with(&format!("had {}.", cr(50_000))), "{changed}");
        let wanted = since(Stood::Since { since: 95 * D, before: 90 * D, previous: 0 }, false);
        assert!(wanted.starts_with("Wanted at this price") && wanted.ends_with("had no buy order for it."), "{wanted}");
        let for_sale = since(Stood::Since { since: last, before: 90 * D, previous: 0 }, true);
        assert!(for_sale.starts_with("For sale since the latest report") && for_sale.ends_with("had none for sale."), "{for_sale}");
        let kept = since(Stood::AtLeast { since: 75 * D }, false);
        assert!(kept.contains("(25\u{a0}d)") && kept.contains("can't see further back"), "{kept}");
        // One report on record (or one older than the history kept): nothing about how long.
        for one in [Stood::AtLeast { since: last }, Stood::AtLeast { since: last + 5 * D }] {
            assert!(since(one, false).starts_with("Only the latest report"), "{one:?}");
        }
    }

    #[test]
    fn suggestions_rank_names_initials_and_words() {
        let all = sample();
        assert_eq!(names(&all, "gold"), vec!["Gold"]);
        assert_eq!(names(&all, "go")[..2], ["Gold".to_string(), "Goliath Spider Silk".to_string()], "common goods before rare ones");
        assert_eq!(names(&all, "ltd"), vec!["Low Temperature Diamonds"], "initials");
        assert_eq!(names(&all, "LTD"), vec!["Low Temperature Diamonds"]);
        assert_eq!(names(&all, "thar pro"), vec!["Thargoid Probe"], "the start of every word");
        assert_eq!(names(&all, "probe"), vec!["Thargoid Probe"]);
        assert_eq!(names(&all, "opal"), vec!["Void Opal"]);
        assert_eq!(names(&all, "unknownartifact2"), vec!["Thargoid Probe"], "the internal name");
        assert_eq!(names(&all, "thargoid")[..2], ["Thargoid Probe".to_string(), "Thargoid Sensor".to_string()]);
        assert_eq!(names(&all, "salvage"), vec!["Thargoid Probe", "Thargoid Sensor"], "by category");
        assert!(names(&all, "zzz").is_empty());
        assert!(names(&all, "  ").is_empty());
    }

    /// Mining hotspots moved to the Mining page: a settings file that left it open still reads, keeps the hotspot
    /// choices, and the Market page opens on Find commodity. `--tab hotspots` is no Market tab now.
    #[test]
    fn a_saved_hotspots_tab_still_reads() {
        let saved: MarketPrefs = serde_json::from_str(r#"{"tab": "Hotspots", "hotspot_signal": "Painite", "hotspot_min": 3}"#).unwrap();
        assert_eq!(saved.tab, Tab::Hotspots, "the app looks at it to open the Mining page instead");
        let ui = MarketUi::new(saved);
        assert_eq!(ui.tab, Tab::Commodity);
        assert_eq!(ui.prefs.tab, Tab::Commodity);
        assert_eq!((ui.prefs.hotspot_signal.as_str(), ui.prefs.hotspot_min), ("Painite", 3));
        assert_eq!(Tab::from_name("hotspots"), None);
        assert!(TABS.iter().all(|(t, _)| *t != Tab::Hotspots));
    }

    #[test]
    fn prefs_round_trip_and_heal() {
        let mut p = MarketPrefs { commodity: "Gold".into(), side: Side::Sell, sort: Sort::Nearest, max_dist: 250.0, min_qty: 7, tab: Tab::Abnormal, ..Default::default() };
        p.remember("Painite");
        p.remember("Gold");
        let json = serde_json::to_string(&p).unwrap();
        let back: MarketPrefs = serde_json::from_str(&json).unwrap();
        assert_eq!(back, p);
        assert_eq!(back.recent, vec!["Gold", "Painite"], "newest first, no duplicates");
        // Missing fields take their defaults; out-of-range values come back into range.
        let old: MarketPrefs = serde_json::from_str(r#"{"max_dist": -5, "min_qty": 0, "min_pad": "X"}"#).unwrap();
        let healed = old.sanitized();
        assert_eq!((healed.max_dist, healed.min_qty, healed.min_pad), (1.0, 1, None));
        assert_eq!(healed.commodity, "Tritium");
    }

    /// Prefs saved while Find commodity had a Category field still load: the category is let go, and one category's
    /// rare goods open as the Rare Goods page, with all of them.
    #[test]
    fn prefs_with_a_category_still_load() {
        let old: MarketPrefs = serde_json::from_str(r#"{"commodity": "Gold", "category": "Legal Drugs", "rare_goods": "Legal Drugs", "max_dist": 250}"#).unwrap();
        let p = old.sanitized();
        assert_eq!((p.rare_goods.as_deref(), p.commodity.as_str(), p.max_dist), (Some(""), "Gold", 250.0), "the rest kept");
        assert_eq!(MarketUi::new(p).input, RARE_GOODS, "it opens on the Rare Goods page");
        let old: MarketPrefs = serde_json::from_str(r#"{"commodity": "Gold", "category": "Metals", "rare_goods": null}"#).unwrap();
        let p = old.sanitized();
        assert_eq!(p.rare_goods, None);
        assert_eq!(MarketUi::new(p).input, "Gold");
    }

    /// A route pins as two entries for the run planner: buying at its start (with the stock there) and selling at its
    /// end (with the demand). Pinned already, both unpin; with one end pinned on its own, the route pins the other. With
    /// no room for both under the pin limit, neither pins.
    #[test]
    fn a_route_pins_both_ends() {
        let end = |id: u64, name: &str| nexus_galaxy::TradeStation {
            market_id: id,
            station: name.into(),
            system: "Sys".into(),
            system_id64: None,
            pos: [0.0; 3],
            distance_from_origin_ly: 1.0,
            station_type: None,
            dist_ls: None,
            max_pad: Some('L'),
            is_carrier: false,
            is_planetary: false,
            carrier_access: None,
            market_updated_unix: 0,
        };
        let r = TradeRoute {
            from: end(1, "Buy Here"),
            to: end(2, "Sell There"),
            commodity: "gold".into(),
            commodity_name: "Gold".into(),
            buy_price: 9_000,
            sell_price: 11_000,
            profit_per_ton: 2_000,
            supply: 500,
            demand: 300,
            units: 300,
            total_profit: 600_000,
            hop_ly: 5.0,
        };
        let mut p = MarketPrefs::default();
        pin_route(&mut p, &r);
        assert_eq!(route_unpinned(&p, &r), 0);
        let buy = p.pins.iter().find(|x| !x.sell_here).expect("a buy");
        assert_eq!((buy.market_id, buy.price, buy.qty, buy.symbol.as_str()), (1, 9_000, 500, "gold"), "bought at the start, with its stock");
        let sell = p.pins.iter().find(|x| x.sell_here).expect("a sale");
        assert_eq!((sell.market_id, sell.price, sell.qty), (2, 11_000, 300), "sold at the end, with its demand");
        pin_route(&mut p, &r);
        assert!(p.pins.is_empty(), "pinned already: both unpin");
        p.toggle_pin(Pin { market_id: 2, symbol: "gold".into(), name: "Gold".into(), sell_here: true, ..Default::default() });
        pin_route(&mut p, &r);
        assert_eq!(route_unpinned(&p, &r), 0, "the other end pinned too");
        assert_eq!(p.pins.len(), 2);

        // One pin short of the limit: a route needs two, so neither end pins.
        let mut p = MarketPrefs::default();
        for id in 0..MAX_PINS as u64 - 1 {
            p.toggle_pin(Pin { market_id: 100 + id, symbol: "silver".into(), ..Default::default() });
        }
        assert!(route_pins_full(&p, &r));
        pin_route(&mut p, &r);
        assert_eq!((p.pins.len(), route_unpinned(&p, &r)), (MAX_PINS - 1, 2), "both ends or neither");
        // With its sale pinned already, the one free pin takes its purchase.
        p.pins.pop();
        p.toggle_pin(Pin { market_id: 2, symbol: "gold".into(), sell_here: true, ..Default::default() });
        assert!(!route_pins_full(&p, &r));
        pin_route(&mut p, &r);
        assert_eq!((p.pins.len(), route_unpinned(&p, &r)), (MAX_PINS, 0));
    }

    /// Abnormal prices scans again after a jump (its distances and radius are from where you are) and after a ship swap
    /// (its order is for one hold).
    #[test]
    fn abnormal_prices_scan_again_after_a_jump_or_a_ship_swap() {
        let p = MarketPrefs::default();
        let here = abn_key(&p, 1, 100, [None; 2]);
        assert_eq!(here, abn_key(&p, 1, 100, [None; 2]));
        assert_ne!(here, abn_key(&p, 2, 100, [None; 2]), "a jump");
        assert_ne!(here, abn_key(&p, 1, 720, [None; 2]), "another hold");
    }

    /// A pasted list past the trip's 8 goods: those that found no room are reported, not dropped without a word.
    #[test]
    fn a_full_trip_says_there_is_no_room() {
        let mut trip = Vec::new();
        for i in 0..finder::TRIP_GOODS {
            assert!(trip_push(&mut trip, format!("good{i}"), format!("Good {i}")));
        }
        assert!(trip_push(&mut trip, "GOOD0".into(), "Good 0".into()), "on the list already");
        assert!(!trip_push(&mut trip, "gold".into(), "Gold".into()));
        assert_eq!(trip.len(), finder::TRIP_GOODS);
    }

    /// Sorting the Rare Goods page by Commodity, then opening a single commodity (no Commodity column): no sort, so the
    /// line under the filters states the order again; the Rare Goods page keeps it.
    #[test]
    fn a_sort_by_a_column_not_drawn_is_no_sort() {
        let by = TableSort { column: Some(HITS_COMMODITY), descending: false };
        assert_eq!(drawn_sort(by, HITS_COMMODITY, false), TableSort::default());
        assert_eq!(drawn_sort(by, HITS_COMMODITY, true), by);
        let price = TableSort { column: Some(0), descending: true };
        assert_eq!(drawn_sort(price, HITS_COMMODITY, false), price);
    }

    /// The price history's title counts changes, not the reports kept around them.
    #[test]
    fn price_history_counts_its_changes() {
        let p = |ts: i64, buy: i64, sell: i64| PricePoint { ts_unix: ts, buy, sell };
        // 100 → 120 → 90, each change with the report just before it.
        let pts = [p(1, 100, 0), p(2, 100, 0), p(3, 120, 0), p(4, 120, 0), p(5, 90, 0)];
        assert_eq!(price_changes(&pts), 2);
        assert_eq!(price_changes(&pts[..1]), 0);
    }

    /// Services' sentences take the article the name is said with.
    #[test]
    fn a_service_takes_the_article_it_is_said_with() {
        assert_eq!(with_article("Universal Cartographics"), "a Universal Cartographics");
        assert_eq!(with_article("Interstellar Factors"), "an Interstellar Factors");
        assert_eq!(with_article("Outfitting"), "an Outfitting");
        assert_eq!(with_article("Shipyard"), "a Shipyard");
    }

    /// A trade run's first stop is a stop, not the route's start: Navigation reads a first waypoint of 0 jumps as where
    /// the route starts (numbered 0, left out of the stops and the jumps). Two stops in one system share a waypoint.
    #[test]
    fn a_trade_run_follows_with_every_stop_a_destination() {
        let place = |id: u64, system: &str| runplan::Place { market_id: id, station: format!("{system} Port {id}"), system: system.into(), pos: None, is_carrier: false, carrier_access: None, max_pad: Some('L'), updated_unix: 0 };
        let stop = |id: u64, system: &str, leg: Option<f64>| runplan::Stop { place: place(id, system), buys: vec![("Gold".into(), 10, 9_000)], sells: Vec::new(), leg_ly: leg };
        let plan = RunPlan { stops: vec![stop(1, "One", Some(30.0)), stop(2, "Two", None), stop(3, "Two", Some(0.0)), stop(4, "Three", Some(45.0))], ..Default::default() };
        let route = run_route(&plan, 20.0);
        assert_eq!(route.waypoints.iter().map(|w| w.system.as_str()).collect::<Vec<_>>(), ["One", "Two", "Three"]);
        // 30 ly at 20 a jump: two; no position: one at least; 45 ly: three.
        assert_eq!(route.waypoints.iter().map(|w| w.jumps).collect::<Vec<_>>(), [2, 1, 3]);
    }

    /// At 24 pins a row's pin says there's no room (a click did nothing, and nothing said why): full only for a pin
    /// that would be added, and unpinning still works.
    #[test]
    fn a_full_pin_list_says_so() {
        let mut p = MarketPrefs::default();
        for id in 0..MAX_PINS as u64 {
            assert!(!p.pins_full());
            p.toggle_pin(Pin { market_id: 100 + id, symbol: "silver".into(), ..Default::default() });
        }
        assert!(p.pins_full());
        assert!(pins_full_tip().contains("24 pins at most"), "{}", pins_full_tip());
        p.toggle_pin(Pin { market_id: 100, symbol: "silver".into(), ..Default::default() });
        assert!(!p.pins_full(), "unpinning makes room");
    }

    /// Community goals' pin says "no room" only when its click changed nothing: it inferred that from the count staying
    /// the same, and the check is now the one toggling makes.
    #[test]
    fn no_room_only_for_a_pin_that_would_be_added() {
        let mut p = MarketPrefs::default();
        let pin = |id: u64| Pin { market_id: id, symbol: "gold".into(), sell_here: false, ..Default::default() };
        for id in 0..MAX_PINS as u64 - 1 {
            p.toggle_pin(pin(id));
        }
        assert!(!p.no_room_for(&pin(500)), "room for the last one");
        p.toggle_pin(pin(500));
        assert_eq!(p.pins.len(), MAX_PINS, "pinned, and now full");
        assert!(p.no_room_for(&pin(600)), "another one has no room");
        assert!(!p.no_room_for(&pin(500)), "unpinning one that's pinned works when full");
        assert!(p.no_room_for(&Pin { sell_here: true, ..pin(500) }), "the other side of the same market is another pin");
        p.toggle_pin(pin(600));
        assert_eq!(p.pins.len(), MAX_PINS, "refused: nothing changed");
    }

    /// Trade routes' cargo space follows the ship's hold until the commander sets one; older settings have none.
    #[test]
    fn route_cargo_follows_the_ship_until_set() {
        let old: MarketPrefs = serde_json::from_str(r#"{"radius": 40}"#).unwrap();
        assert_eq!(old.sanitized().route_cargo, None);
        let set: MarketPrefs = serde_json::from_str(r#"{"route_cargo": 720}"#).unwrap();
        assert_eq!(set.sanitized().route_cargo, Some(720));
        let edited: MarketPrefs = serde_json::from_str(r#"{"route_cargo": 99999}"#).unwrap();
        assert_eq!(edited.sanitized().route_cargo, Some(MAX_CARGO), "a hand-edited file comes back into range");
    }

    #[test]
    fn widening_includes_the_nearest_market() {
        let p = MarketPrefs { max_dist: 60.0, min_qty: 100, min_pad: Some('L'), pad_auto: true, carriers: false, ..Default::default() };
        let hit = CommodityHit {
            system: "Luyten's Star".into(),
            system_id64: None,
            pos: None,
            distance_ly: Some(812.4),
            station: "B4Z-LQY".into(),
            market_id: 1,
            station_type: None,
            dist_ls: None,
            max_pad: Some('L'),
            price: 44_100_700,
            quantity: 45,
            updated_unix: 0,
            is_carrier: true,
            is_planetary: false,
            carrier_access: None,
            commodity: None,
        };
        let r = Relax::for_hit(&hit, &p, true, [None; 2]);
        assert_eq!(r.reasons(&p), vec!["farther than 60 ly", "fewer than 100 t", "fleet carrier (switched off)"]);
        let mut wider = p.clone();
        r.apply(&mut wider);
        assert_eq!((wider.max_dist, wider.min_qty, wider.carriers, wider.restricted_carriers, wider.min_pad), (820.0, 45, true, false, Some('L')));

        let restricted_hit = CommodityHit { carrier_access: Some("squadron".into()), ..hit.clone() };
        let r_res = Relax::for_hit(&restricted_hit, &p, true, [None; 2]);
        assert_eq!(r_res.reasons(&p), vec!["farther than 60 ly", "fewer than 100 t", "restricted fleet carrier (switched off)"]);
        let mut wider_res = p.clone();
        r_res.apply(&mut wider_res);
        assert_eq!((wider_res.carriers, wider_res.restricted_carriers), (true, true));
        // Commander's own restricted carrier does not require turning on Restricted.
        let r_own = Relax::for_hit(&restricted_hit, &p, true, [Some(1), None]);
        assert!(!r_own.restricted_carriers);
    }

    #[test]
    fn market_tiles_stay_readable() {
        // Side by side while each keeps a comfortable width: two or three markets in a 970 point area are two columns.
        assert_eq!(tile_columns(1, 970.0, 800.0, 12.0), 1);
        assert_eq!(tile_columns(2, 970.0, 800.0, 12.0), 2);
        assert_eq!(tile_columns(3, 970.0, 800.0, 12.0), 2);
        // Eight would be four rows too low to read: three narrower columns instead. Wider, three comfortable ones.
        assert_eq!(tile_columns(8, 970.0, 800.0, 12.0), 3);
        assert_eq!(tile_columns(8, 1284.0, 800.0, 12.0), 3);
        // Too narrow for two: one column, and the tiles scroll.
        assert_eq!(tile_columns(4, 600.0, 800.0, 12.0), 1);
        // Balanced: four that would fit three across are two by two, five three and two.
        assert_eq!(tile_columns(4, 1290.0, 698.0, 16.0), 2);
        assert_eq!(tile_columns(5, 1290.0, 698.0, 16.0), 3);
        // A tile never gets lower than its head, its heading and five rows; dense rows let it be lower, two-line names
        // make it taller.
        let roomy = tile_floor(false, false, 8.0);
        assert_eq!(roomy, TILE_CHROME_H + 28.0 + 8.0 + 5.0 * (26.0 + 8.0));
        assert_eq!(tile_floor(true, false, 8.0), TILE_CHROME_H + 26.0 + DENSE_GAP + 5.0 * (23.0 + DENSE_GAP));
        assert!(tile_floor(true, false, 8.0) < roomy);
        assert!(tile_floor(false, true, 8.0) > roomy);
    }

    /// Sell my cargo warns when the best buyer wants less than the hold carries, and only then: a demand that is equal or
    /// above is fine, and none reported (0) is no warning.
    #[test]
    fn a_buyer_wanting_less_than_the_hold_is_flagged() {
        assert!(demand_short(80, 100), "below");
        assert!(!demand_short(100, 100), "equal");
        assert!(!demand_short(5_000, 100), "above");
        assert!(!demand_short(0, 100) && !demand_short(-1, 100), "unknown");
        let says = demand_short_says(80, 100, None);
        assert!(says.starts_with("This buyer wants 80 t of your 100 t.") && says.ends_with("No buyer in range wants all 100 t."), "{says}");
        let beta = CommodityHit {
            system: "Beta".into(),
            system_id64: None,
            pos: None,
            distance_ly: Some(10.0),
            station: "Beta Hub".into(),
            market_id: 2,
            station_type: None,
            dist_ls: None,
            max_pad: Some('L'),
            price: 55_000,
            quantity: 1_000,
            updated_unix: 0,
            is_carrier: false,
            is_planetary: false,
            carrier_access: None,
            commodity: None,
        };
        let says = demand_short_says(80, 100, Some(&beta));
        assert!(says.contains("takes all 100 t: Beta Hub in Beta, at 55,000"), "{says}");
    }

    /// One row of tiles takes the height there is, down to a head and two goods rows, its tables scrolling inside; rows of
    /// tiles keep five goods rows each and their area scrolls. (One market in a 1000 × 760 window under the Roomy header
    /// had 264 points and kept the floor's 338, running under the legend.)
    #[test]
    fn one_row_of_tiles_fits_the_room() {
        let floor = tile_floor(false, false, 8.0);
        let least = tile_with_rows(false, false, 8.0, TILE_LEAST_ROWS);
        assert_eq!(least, TILE_CHROME_H + 28.0 + 8.0 + 2.0 * (26.0 + 8.0));
        assert!(least < floor);
        // One row: the room, whatever it is above the least.
        assert_eq!(tile_height(264.0, 1, 16.0, floor, least), 264.0);
        assert_eq!(tile_height(700.0, 1, 16.0, floor, least), 700.0);
        assert_eq!(tile_height(100.0, 1, 16.0, floor, least), least);
        assert_eq!(tile_height(264.0, 0, 16.0, floor, least), 264.0);
        // Rows of tiles: each a share of the room, never below the floor.
        assert_eq!(tile_height(1016.0, 2, 16.0, floor, least), 500.0);
        assert_eq!(tile_height(500.0, 2, 16.0, floor, least), floor);
        assert_eq!(tile_height(500.0, 3, 16.0, floor, least), floor);
    }

    #[test]
    fn station_goes_compact_only_when_room_is_short() {
        // Four markets: in a large window (1920 × 1080) the standard layout keeps five rows a tile; in shorter
        // windows it wouldn't, and the tab turns dense. The heights are the tab's content under its tabs.
        assert!(!station_compact(4, 1290.0, 850.0, 16.0, 8.0));
        assert!(station_compact(4, 1166.0 - 316.0, 690.0, 16.0, 8.0));
        assert!(station_compact(4, 1286.0 - 316.0, 740.0, 16.0, 8.0));
        // One or two markets side by side have the whole height: never short.
        assert!(!station_compact(1, 850.0, 690.0, 16.0, 8.0));
        assert!(!station_compact(2, 850.0, 690.0, 16.0, 8.0));
        assert!(!station_compact(0, 850.0, 300.0, 16.0, 8.0));
        // Decided from the room alone: the same room gives the same answer, and more height never makes it compact.
        let mut was = true;
        for h in (500..1200).step_by(10) {
            let now = station_compact(4, 1000.0, h as f32, 16.0, 8.0);
            assert!(was || !now, "compact again at {h}");
            was = now;
        }
    }

    /// Every column filled: both sides traded, averages known.
    const ALL_SIDES: TileWidths = TileWidths {
        buy: 60.0,
        sell: 60.0,
        buy_plain: 60.0,
        sell_plain: 60.0,
        stock: 50.0,
        demand: 50.0,
        avg: 46.0,
        name: 100.0,
        word: 80.0,
        gap: 8.0,
        has_buy: true,
        has_sell: true,
        has_avg: true,
    };

    #[test]
    fn goods_columns_give_names_the_room() {
        let widths = ALL_SIDES;
        // A narrow tile keeps the prices, at their own width; the name takes the rest, on two lines when that's little.
        let narrow = tile_cols(250.0, widths, false);
        assert!(!narrow.avg && !narrow.stock && !narrow.demand && narrow.two_line);
        assert_eq!(narrow.name_w, 250.0 - PIN_W - 120.0 - 8.0 * 3.0);
        // Wider, Stock and Demand come before Avg.
        let mid = tile_cols(400.0, widths, false);
        assert!(mid.stock && mid.demand && !mid.avg && !mid.two_line && !mid.cut);
        assert!(mid.name_w >= NAME_MIN);
        let wide = tile_cols(560.0, widths, false);
        assert!(wide.stock && wide.demand && wide.avg && !wide.cut);
        // Wide prices (a market with figures in the hundreds of thousands) and long names: the names are cut before a
        // column goes.
        let dear = tile_cols(560.0, TileWidths { buy: 90.0, sell: 90.0, buy_plain: 90.0, sell_plain: 90.0, stock: 70.0, demand: 70.0, name: 160.0, ..widths }, false);
        assert!(dear.stock && dear.demand && dear.avg && dear.cut && dear.name_w >= NAME_CUT_MIN && dear.name_w < 160.0);
        // Too narrow even for a name's longest word (only in a single column): the prices give way, never the word.
        let tight = tile_cols(200.0, TileWidths { buy: 84.0, sell: 84.0, word: 90.0, ..widths }, false);
        assert!(tight.two_line && tight.name_w >= 90.0);
        assert_eq!(PIN_W + tight.name_w + tight.buy_w + tight.sell_w + 8.0 * 3.0, 200.0);
    }

    /// NetworX on the Frontier Forums (0.9.0-beta.4): Demand was hidden most of the time, behind an empty Buy and an
    /// empty Avg. A column only shows where the goods fill it.
    #[test]
    fn goods_columns_follow_their_goods() {
        let both = ALL_SIDES;
        // Where it only buys (Sell here, or a carrier buying mining goods): no Buy, no Stock, and Demand fits where with
        // both sides it doesn't.
        let sell_only = TileWidths { has_buy: false, ..both };
        let c = tile_cols(300.0, sell_only, false);
        assert!(!c.buy && !c.stock && c.sell && c.demand && !c.avg && !c.two_line);
        assert_eq!(c.buy_w, 0.0);
        assert_eq!(PIN_W + c.name_w + c.sell_w + both.demand + 8.0 * 3.0, 300.0);
        let c = tile_cols(300.0, both, false);
        assert!(c.buy && c.sell && !c.stock && !c.demand && !c.avg);
        // No galactic average on any row: no Avg, however wide; its room goes to the name.
        let c = tile_cols(560.0, TileWidths { has_avg: false, ..both }, false);
        assert!(c.stock && c.demand && !c.avg);
        assert_eq!(c.name_w, 560.0 - PIN_W - 60.0 - 50.0 - 60.0 - 50.0 - 8.0 * 5.0);
        // Where it only sells: Stock, never Demand.
        let c = tile_cols(560.0, TileWidths { has_sell: false, ..both }, false);
        assert!(c.buy && c.stock && !c.sell && !c.demand && c.avg);
        // Nothing loaded yet: no column but the name's.
        let c = tile_cols(300.0, TileWidths::default(), false);
        assert!(!c.buy && !c.sell && !c.two_line);
    }

    #[test]
    fn quantities_keep_their_columns_beside_cut_names() {
        // The four markets at 1480 × 920 with the list open (dense): a 376-pt table, names up to 215 pt wide.
        let w = TileWidths { buy: 73.0, sell: 91.0, buy_plain: 49.0, sell_plain: 67.0, stock: 72.0, demand: 90.0, avg: 51.0, name: 215.0, word: 117.0, ..ALL_SIDES };
        // Demand stays beside names cut to what's left (on tick-less capsules and the tight metrics); Stock and Avg give
        // way, their figures in the tooltips.
        let c = tile_cols(376.0, w, true);
        assert!(c.demand && !c.stock && !c.avg && c.cut && !c.tick && !c.two_line);
        assert!(c.name_w >= NAME_CUT_MIN);
        assert_eq!((c.pin_w, c.gap), (TIGHT_PIN_W, TIGHT_GAP));
        assert_eq!(c.pin_w + c.name_w + c.buy_w + c.sell_w + w.demand + c.gap * 4.0, 376.0);
        // Wider, every column, the names still cut; wider still, whole names, ticks and the roomy metrics.
        let c = tile_cols(560.0, w, true);
        assert!(c.stock && c.demand && c.avg && c.cut);
        let c = tile_cols(700.0, w, true);
        assert!(c.stock && c.demand && c.avg && !c.cut && c.tick && c.name_w >= 215.0);
        assert_eq!((c.pin_w, c.gap), (PIN_W, 8.0));
        // Shorter names fit whole beside Demand: nothing is cut.
        let c = tile_cols(376.0, TileWidths { name: 120.0, ..w }, true);
        assert!(c.demand && !c.cut && c.name_w >= 120.0);
        // Too narrow for Demand beside a cut name: Avg doesn't take its place (as it did in 0.9.0-beta.4), the prices
        // stand alone.
        let c = tile_cols(345.0, w, true);
        assert!(!c.demand && !c.stock && !c.avg && !c.two_line);
        // Wide enough for Demand and Avg but not Stock too: Demand alone, as Avg comes only with every quantity.
        let c = tile_cols(425.0, w, true);
        assert!(c.demand && !c.stock && !c.avg);
        // Narrower, the prices alone, with the roomy metrics, as before.
        let c = tile_cols(300.0, w, true);
        assert!(!c.stock && !c.demand && !c.avg && c.tick && c.two_line && (c.pin_w, c.gap) == (PIN_W, 8.0));
        // Cut names never take two lines, so they never cost a column of tiles; eight markets in three columns at
        // 1700 × 1000 (tiles about 300 wide) still go to two, rather than three columns of names on two lines.
        assert_eq!(fit_columns(4, 2, 846.0, 16.0, 35.0, w, true), 2);
        assert_eq!(fit_columns(8, 3, 1040.0, 16.0, 35.0, w, true), 2);
    }

    #[test]
    fn tiles_sort_by_the_columns_they_draw() {
        let row = |name: &str, buy: i64, stock: i64, sell: i64, demand: i64, mean: i64| nexus_galaxy::MarketRow {
            symbol: name.to_lowercase(),
            name: name.into(),
            category: "Metals".into(),
            buy,
            sell,
            mean,
            stock,
            stock_bracket: None,
            demand,
            demand_bracket: None,
            updated_unix: 0,
        };
        // Gold sold cheap and bought dear; Silver only bought, at its average; Tin only sold.
        let (gold, silver, tin) = (row("Gold", 900, 50, 1_200, 10, 1_000), row("Silver", 0, 0, 500, 300, 500), row("Tin", 100, 9, 0, 0, 200));
        let rows = vec![&gold, &silver, &tin];
        let by = |column: u8, descending: bool| TableSort { column: Some(column), descending };
        // Sell here (no buy side): Buy and Stock sort nothing; Avg judges what it pays.
        let sell_here = (false, true, true);
        assert_eq!(tile_order(&rows, by(2, false), sell_here), vec![0, 1, 2]);
        assert_eq!(tile_order(&rows, by(6, true), sell_here), vec![0, 1, 2], "Gold +20%, Silver 0%, Tin not judged");
        // Both sides: Gold is judged as a purchase (10 % under), Tin too (50 % under).
        assert_eq!(tile_order(&rows, by(6, true), (true, true, true)), vec![2, 0, 1]);
        // A price it doesn't trade at is last either way.
        assert_eq!(tile_order(&rows, by(2, false), (true, true, true)), vec![2, 0, 1]);
        assert_eq!(tile_order(&rows, by(2, true), (true, true, true)), vec![0, 2, 1]);
        assert_eq!(tile_order(&rows, by(5, true), (true, true, true)), vec![1, 0, 2]);
        // The rows as the database has them when nothing is sorted.
        assert_eq!(tile_order(&rows, TableSort::default(), (true, true, true)), vec![0, 1, 2]);

        // A tile's goods as the cache keeps them: indexes into the market's items, filtered, in the order shown, with
        // the columns they fill.
        let items = vec![gold.clone(), silver.clone(), tin.clone(), row("Lead", 0, 0, 0, 0, 0)];
        let all = pick_goods(&items, TileShow::All, "", by(4, true));
        assert_eq!(all, TileGoods { order: vec![0, 1, 2], sides: (true, true, true) }, "Lead isn't traded; Tin pays nothing, last");
        let sell = pick_goods(&items, TileShow::Buys, "", by(2, false));
        assert_eq!(sell, TileGoods { order: vec![0, 1], sides: (false, true, true) }, "Sell here: no Buy to sort by");
        assert_eq!(pick_goods(&items, TileShow::Sells, "ti", TableSort::default()).order, vec![2], "the filter, lower case");
        assert_eq!(pick_goods(&items, TileShow::All, "metal", TableSort::default()).order.len(), 3, "by category too");
    }

    #[test]
    fn station_takes_fewer_columns_before_names_break() {
        // Four markets at 1280 × 800 with the list open: two columns of 310-pt tiles would leave the names under
        // NAME_MIN with wide best-price capsules, so one column of wide tiles that scrolls instead.
        let wide_prices = TileWidths { buy: 84.0, sell: 92.0, buy_plain: 76.0, sell_plain: 84.0, stock: 70.0, demand: 70.0, avg: 46.0, name: 150.0, word: 80.0, ..ALL_SIDES };
        let cols = tile_columns(4, 640.0, 470.0, 16.0);
        assert_eq!(cols, 2);
        assert_eq!(fit_columns(4, cols, 628.0, 16.0, 36.0, wide_prices, false), 1);
        // With narrow prices the same tiles keep names on one line: two columns stay.
        let cheap = TileWidths { buy: 48.0, sell: 50.0, ..wide_prices };
        assert_eq!(fit_columns(4, cols, 628.0, 16.0, 36.0, cheap, false), 2);
        // Four at 1480 × 920 keep two columns; eight in three columns at 1700 × 1000 go to two, balanced as four rows.
        assert_eq!(fit_columns(4, 2, 850.0, 16.0, 36.0, wide_prices, false), 2);
        assert_eq!(fit_columns(8, 3, 1020.0, 16.0, 36.0, wide_prices, false), 2);
        // Never fewer than one, and nothing loaded yet (no widths) changes nothing.
        assert_eq!(fit_columns(3, 1, 200.0, 16.0, 36.0, wide_prices, false), 1);
        assert_eq!(fit_columns(4, 2, 628.0, 16.0, 36.0, TileWidths::default(), false), 2);
    }

    #[test]
    fn markets_open_side_by_side_up_to_eight() {
        let mut st = MarketUi::default();
        for id in 1..=8 {
            st.open_tile(id, false);
        }
        assert_eq!(st.prefs.tiles, (1..=8).collect::<Vec<_>>());
        st.open_tile(3, false);
        assert_eq!(st.prefs.tiles.len(), 8, "one already open keeps its place");
        st.open_tile(9, false);
        assert_eq!(st.prefs.tiles, vec![2, 3, 4, 5, 6, 7, 8, 9], "the oldest closes");
        // The market you're docked at stays when another opens.
        st.docked_market = Some(2);
        st.open_tile(10, false);
        assert_eq!(st.prefs.tiles, vec![2, 4, 5, 6, 7, 8, 9, 10]);
        // A market opened in the game comes first, in place of the one that was first.
        st.open_tile(11, true);
        assert_eq!(st.prefs.tiles, vec![11, 4, 5, 6, 7, 8, 9, 10]);
        st.open_tile(0, false);
        assert_eq!(st.prefs.tiles.len(), 8, "no market id, nothing to open");
    }
}
