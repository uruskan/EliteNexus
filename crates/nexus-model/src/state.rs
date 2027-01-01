//! `GameState` (one commander) and `Model` (all commanders found in the journals).

mod jump;

use crate::alerts::{Alert, AlertKind, Alerts, Priority, Topic};
use crate::bgs::{Bgs, BgsKind, Here};
use crate::carrier::{Carrier, CarrierKind};
use crate::colonisation::Colonisation;
use crate::community_goals::{At, CommunityGoals};
use crate::commander::{is_legacy_session, profile_key, Commander, PowerplayStatus, Squadron, SquadronFaction};
use crate::exobio::{ExoBio, ScanOutcome};
use crate::exploration::{is_high_value, notable_kinds, BodyKind, Exploration, Interest};
use crate::fleet::{Fleet, Ship, ShipLocation, ShipPlace};
use crate::history::{DeathRecord, Deed, DockRecord, History, JumpRecord, LedgerCategory};
use crate::inventory::{Inventory, MaterialCategory};
use crate::location::{ArrivalKind, Location, Ride};
use crate::mining::{Mining, SiteKey};
use crate::missions::{MissionOutcome, Missions};
use crate::session::Session;
use nexus_data::names::{compact_credits, group_digits, station_name};
use nexus_journal::companion::{
    flags, Companion, FCMaterialsFile, MarketFile, ModulesInfoFile, OutfittingFile, RouteHop, ShipyardFile, Status,
};
use nexus_journal::events::{self as ev, Event};
use nexus_journal::{CommanderIds, EventCtx, Timestamp};
use std::borrow::Cow;
use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;

/// How the app knows the game has ended without a `Shutdown` (`GameState::game_gone`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GameGone {
    /// Its process isn't running on this computer, where the app can tell for sure: as certain as a `Shutdown`.
    Process,
    /// Nothing has been written since before Elite Nexus started, for a long while: most likely a crash, though a game
    /// left idle looks the same.
    Quiet,
}

/// One line in the activity feed.
#[derive(Debug, Clone)]
pub struct FeedItem {
    pub ts: Timestamp,
    pub event: String,
    /// The whole line, as the logbook shows and searches it.
    pub text: String,
    /// The system the line is about, when it's about one (an arrival, a dock, a carrier's jump): a page can set it apart,
    /// with a copy button. It's in `text` too, from `system_at`.
    pub system: Option<String>,
    /// Where the system's name starts in `text`, in bytes; 0 when the line names none.
    pub system_at: usize,
}

impl FeedItem {
    /// The line around the system it's about: the words before the name and after it, without the spaces and
    /// punctuation that joined them ("Jumped 5.12 ly to", "Orrere", "pop 17.1 k"). None when it names no system.
    pub fn around_system(&self) -> Option<(&str, &str, &str)> {
        let system = self.system.as_deref().filter(|s| !s.is_empty())?;
        let end = self.system_at.checked_add(system.len())?;
        if self.text.get(self.system_at..end) != Some(system) {
            return None;
        }
        let joint = |c: char| c.is_whitespace() || matches!(c, '—' | '–' | ',' | ':');
        Some((self.text[..self.system_at].trim_end_matches(joint), system, self.text[end..].trim_start_matches(joint)))
    }
}

const FEED_LEN: usize = 300;

/// Everything Elite Nexus knows about one commander.
#[derive(Debug, Clone, Default)]
pub struct GameState {
    pub cmdr: Commander,
    pub location: Location,
    pub status: Option<Arc<Status>>,
    /// Status.json updates applied so far: a new value means a new Status.json.
    pub status_writes: u64,
    /// When the last Status.json was read, unix milliseconds: set by the app as it reads it (the file's own timestamp is
    /// in whole seconds, too coarse for the surface compass's speeds).
    pub status_read_ms: Option<i64>,
    /// Where the ship touched down and the settlements approached, by body (the surface compass's places).
    pub visited: crate::compass::plan::Visited,
    pub fleet: Fleet,
    pub inventory: Inventory,
    pub missions: Missions,
    pub exploration: Exploration,
    /// The bodies a scan alert has been raised for (by system address and body id): what was notable about each, its
    /// kind's topic and whether it was high value, so another scan of it says nothing new.
    pub announced: std::collections::HashMap<(u64, u32), (Option<Topic>, bool)>,
    pub exobio: ExoBio,
    pub mining: Mining,
    /// The commander's own fleet carrier.
    pub carrier: Carrier,
    /// Their squadron's carrier, tracked apart from their own.
    pub squadron_carrier: Carrier,
    pub colonisation: Colonisation,
    /// Community goals signed up to, and the vouchers held.
    pub community_goals: CommunityGoals,
    pub history: History,
    pub bgs: Bgs,
    pub session: Session,
    pub nav_route: Vec<RouteHop>,
    pub market: Option<Arc<MarketFile>>,
    pub outfitting: Option<Arc<OutfittingFile>>,
    pub shipyard: Option<Arc<ShipyardFile>>,
    pub modules_info: Option<Arc<ModulesInfoFile>>,
    pub fc_materials: Option<Arc<FCMaterialsFile>>,
    pub feed: VecDeque<FeedItem>,
    pub last_event: Timestamp,
    pub events_applied: u64,
    /// The game wrote `Shutdown` after the last session start.
    pub game_closed: bool,
    /// The game has ended without a `Shutdown` (a crash, or ended from the Task Manager), as the app found it, and how.
    /// Set by the app, which alone can look.
    pub game_gone: Option<GameGone>,
    /// The main menu's music is playing (the `Music` event), until the next `LoadGame`.
    pub at_main_menu: bool,
    pub legal_state: Option<String>,
    prev_flags: u32,
    jump_voice: jump::JumpVoice,
    pending_star_class: Option<(String, String)>,
    /// The last payment of fines or bounties: when, and whether it was a 4.5 `CrimeBountyPayoff` (else `PayFines` or
    /// `PayBounties`), so a payment the game writes both ways is taken once.
    crime_payment: Option<(Timestamp, bool)>,
}

/// How close (seconds) a `CrimeBountyPayoff` and a `PayFines`/`PayBounties` must be to count as one payment.
const CRIME_PAYMENT_PAIR_SECS: i64 = 5;

impl GameState {
    pub fn apply_header(&mut self, h: &ev::Fileheader) {
        if !h.gameversion.is_empty() {
            self.cmdr.game_version = h.gameversion.clone();
        }
        if !h.build.is_empty() {
            self.cmdr.game_build = h.build.clone();
        }
        if let Some(o) = h.odyssey {
            self.cmdr.odyssey = o;
            self.exploration.set_odyssey(o);
        }
    }

    fn here_station(&self) -> (String, Option<String>, u64) {
        (
            self.location.system.clone(),
            self.location.station.as_ref().map(|s| s.name.clone()),
            self.location.station.as_ref().map(|s| s.market_id).unwrap_or_default(),
        )
    }

    fn money(&mut self, ts: Timestamp, cat: LedgerCategory, amount: i64, note: impl Into<String>) {
        if amount == 0 {
            return;
        }
        self.history.ledger(ts, cat, amount, note);
        self.cmdr.credits += amount;
        if cat != LedgerCategory::Transfer {
            self.session.record_money(amount);
        }
    }

    /// The game is running: it hasn't closed (`Shutdown`), nor ended without one (`game_gone`).
    /// When the commander last played: the end of their last session's time in the game. Not `last_event`, which also
    /// takes the first lines of the next journal, whoever's it is.
    pub fn last_played(&self) -> Timestamp {
        self.history.play.last().map(|s| s.end).filter(|t| !t.is_zero()).unwrap_or(self.cmdr.last_login)
    }

    pub fn game_running(&self) -> bool {
        !self.game_closed && self.game_gone.is_none()
    }

    /// The game has surely stopped: it wrote `Shutdown`, or its process is gone from this computer. A game only quiet for
    /// a long while (`GameGone::Quiet`) may still be running, so whatever must wait for the game to close (the cockpit
    /// lights' calibration) waits for this.
    pub fn game_stopped(&self) -> bool {
        self.game_closed || self.game_gone == Some(GameGone::Process)
    }

    /// The faction the commander's squadron supports, as last seen on an arrival ([`SquadronFaction`]).
    pub fn squadron_faction(&self) -> Option<&SquadronFaction> {
        self.cmdr.squadron_faction.as_ref()
    }

    /// An arrival marks the squadron's faction among the system's factions when it's there.
    fn note_squadron_faction(&mut self, a: &ev::SystemArrival, ts: Timestamp) {
        if let Some(f) = a.factions.iter().find(|f| f.squadron_faction == Some(true) && !f.name.trim().is_empty()) {
            self.cmdr.squadron_faction = Some(SquadronFaction { name: f.name.trim().to_string(), system: a.star_system.clone(), seen: ts });
        }
    }

    pub fn carrier_of(&self, kind: CarrierKind) -> &Carrier {
        match kind {
            CarrierKind::Personal => &self.carrier,
            CarrierKind::Squadron => &self.squadron_carrier,
        }
    }

    /// The plotted route still ahead. The system it was plotted from is dropped when the route arrives, and arrivals
    /// take the systems up to the one reached off it; read again mid-route (after a restart), the route still holds
    /// the systems behind, so everything after the current one is ahead.
    pub fn route_remaining(&self) -> &[RouteHop] {
        let start = self.nav_route.iter().position(|h| h.system_address == self.location.system_address).map_or(0, |i| i + 1);
        &self.nav_route[start..]
    }

    /// In hyperspace: the system being jumped to and its star class (`StartJump`).
    pub fn jumping_to(&self) -> Option<(&str, &str)> {
        self.pending_star_class.as_ref().filter(|_| self.location.hyperspace).map(|(s, c)| (s.as_str(), c.as_str()))
    }

    /// The carriers the commander has at `now`, their own first: known and not decommissioned.
    pub fn carriers(&self, now: Timestamp) -> Vec<(CarrierKind, &Carrier)> {
        [CarrierKind::Personal, CarrierKind::Squadron].into_iter().map(|k| (k, self.carrier_of(k))).filter(|(_, c)| c.active(now)).collect()
    }

    /// The carrier a journal event is about (see [`CarrierKind::of`]).
    fn carrier_for(&mut self, carrier_type: Option<&str>, id: u64) -> Option<&mut Carrier> {
        match CarrierKind::of(carrier_type, id, self.squadron_carrier.id)? {
            CarrierKind::Personal => Some(&mut self.carrier),
            CarrierKind::Squadron => Some(&mut self.squadron_carrier),
        }
    }

    /// The commander's carrier (their own or their squadron's) whose market is `market_id` (a carrier's id is its market's).
    fn own_carrier_at(&mut self, market_id: u64) -> Option<&mut Carrier> {
        [&mut self.carrier, &mut self.squadron_carrier].into_iter().find(|c| market_id != 0 && c.id == Some(market_id))
    }

    fn feed(&mut self, ts: Timestamp, event: &str, text: String) {
        self.push_feed(FeedItem { ts, event: event.to_string(), text, system: None, system_at: 0 });
    }

    /// A feed line about a system: `before`, the system's name, then `after`.
    fn feed_in(&mut self, ts: Timestamp, event: &str, before: &str, system: &str, after: &str) {
        let text = format!("{before}{system}{after}");
        let system = (!system.is_empty()).then(|| system.to_string());
        self.push_feed(FeedItem { ts, event: event.to_string(), text, system_at: if system.is_some() { before.len() } else { 0 }, system });
    }

    /// The station docked at and its system, for community-goal hand-ins.
    fn docked_names(&self) -> Option<(String, String)> {
        self.location.station.as_ref().filter(|_| self.location.docked).map(|s| (s.name.clone(), if s.system.is_empty() { self.location.system.clone() } else { s.system.clone() }))
    }

    /// Bounties and bonds aboard reach twice the ship's rebuy while a community goal runs: said once, until they're
    /// handed in or lost.
    fn vouchers_at_risk(&mut self, ts: Timestamp, alerts: &mut Alerts) {
        // Nothing is said while history is read, so nothing is marked said: the live session still warns.
        if !alerts.enabled {
            return;
        }
        let cg = &mut self.community_goals;
        let rebuy = self.fleet.current().map_or(0, |s| s.rebuy);
        let held = cg.vouchers.total();
        if cg.vouchers_announced || rebuy <= 0 || held < 2 * rebuy || cg.running(ts).is_empty() {
            return;
        }
        cg.vouchers_announced = true;
        let hand_in = cg.running(ts).into_iter().find(|g| g.asks.as_ref().is_some_and(|(a, _)| matches!(a, crate::community_goals::Asks::Bounties | crate::community_goals::Asks::CombatBonds))).map(|g| g.station.clone()).filter(|s| !s.is_empty());
        let (held_words, rebuy_words) = (compact_credits(held), compact_credits(rebuy));
        alerts.push_with(|| {
            Alert::new(ts, AlertKind::Combat, Priority::High, format!("{held_words} Cr aboard"))
                .about(Topic::CgVouchers)
                .detail(format!("More than twice your rebuy of {rebuy_words} Cr{}", hand_in.as_ref().map(|s| format!(" · hand in at {s}")).unwrap_or_default()))
                .speak(format!("You are carrying {} in bounties and bonds, more than twice your rebuy.", spoken_credits(held)))
        });
    }

    /// Arriving within a jump of a community goal's reward the journals show no payment of: said once a session per
    /// goal. The game pays some rewards by itself and writes no line, so the words never say it is there for certain.
    fn reward_near(&mut self, pos: [f64; 3], ts: Timestamp, alerts: &mut Alerts) {
        // While history is read: nothing is said, so nothing is marked announced (and no search of every system visited
        // on every jump of the history).
        if !alerts.enabled {
            return;
        }
        let range = self.fleet.current().map_or(0.0, |s| s.max_jump_range).max(1.0);
        let visited = &self.history.visited;
        let where_is = |name: &str| visited.values().find(|v| v.name.eq_ignore_ascii_case(name)).and_then(|v| v.pos);
        let Some((id, ly)) = self.community_goals.reward_near(pos, range, ts, where_is) else { return };
        let Some(g) = self.community_goals.goals.get(&id) else { return };
        let amount = g.last().and_then(|r| r.bonus).unwrap_or(0);
        let station = if g.station.is_empty() { g.system.clone() } else { g.station.clone() };
        let at = if ly < 0.01 { "in this system".to_string() } else { "one jump from here".to_string() };
        let title = if amount > 0 { format!("{} Cr: no reward line", compact_credits(amount)) } else { "No reward line".to_string() };
        let detail = format!("{station}, {at}: {}", g.title);
        let speech = if amount > 0 {
            format!("Your journals show no payment of your community goal reward, {}. Unless the game has paid it, it is at {station}, {at}.", spoken_credits(amount))
        } else {
            format!("Your journals show no payment of your community goal reward. Unless the game has paid it, it is at {station}, {at}.")
        };
        alerts.push_with(|| Alert::new(ts, AlertKind::Missions, Priority::Normal, title).about(Topic::CgReward).detail(detail).speak(speech));
    }

    fn push_feed(&mut self, item: FeedItem) {
        if self.feed.len() >= FEED_LEN {
            self.feed.pop_front();
        }
        self.feed.push_back(item);
    }

    /// Applies one journal event.
    pub fn apply(&mut self, ctx: &EventCtx<'_>, event: &Event, alerts: &mut Alerts) {
        let ts = ctx.ts;
        self.last_event = ts;
        self.events_applied += 1;
        if ctx.live && let Some((topic, words)) = flight_call(event) {
            alerts.push_with(|| Alert::new(ts, AlertKind::Navigation, Priority::Normal, words).about(topic).speak(words));
        }
        // A session's time runs to each of its lines (not to a new game's first lines: the last session may have ended in
        // a crash, which writes nothing).
        if !matches!(event, Event::LoadGame(_) | Event::Fileheader(_)) {
            self.history.played(ts);
        }
        if matches!(event, Event::LoadGame(_) | Event::Shutdown(_) | Event::Location(_)
            | Event::CarrierJump(_) | Event::Died(_) | Event::SupercruiseEntry(_) | Event::Docked(_)
            | Event::ApproachBody(_) | Event::Touchdown(_)) {
            self.jump_voice = Default::default();
            self.pending_star_class = None;
        }
        match event {
            Event::Fileheader(h) => {
                // A journal's first part: the game has just started, so any session before it is over.
                // Nobody crews another commander's ship from the main menu either: a game that ended without a
                // Shutdown while crewing would otherwise hold uploads back until the next LoadGame.
                if h.part <= 1 {
                    self.history.logout();
                    self.mining.end_session();
                    self.location.multicrew = false;
                    self.location.crewing = false;
                }
                self.apply_header(h)
            }
            Event::Commander(c) | Event::NewCommander(c) => {
                self.cmdr.name = c.name.clone();
                if !c.fid.is_empty() {
                    self.cmdr.fid = c.fid.clone();
                }
            }
            Event::LoadGame(l) => {
                self.cmdr.on_load_game(l, ts);
                self.exploration.set_odyssey(l.odyssey.unwrap_or(false));
                self.fleet.on_load_game(l);
                self.session = Session::start(ts, l.credits);
                self.mining.end_session();
                self.history.credit_sample(ts, l.credits);
                self.history.login(ts);
                self.community_goals.on_login_at(ts);
                // Logged in as: a suit means on foot, a taxi (adder_taxi, vulture_taxi…, which dropships are too) a ride,
                // anything else aboard that ship; never crewing for another commander. (The Location that follows says
                // OnFoot only when it's true, and older journals say nothing of taxis or crews, so the last session's
                // state mustn't linger.)
                if let Some(ship) = l.ship.as_deref() {
                    let lower = ship.to_ascii_lowercase();
                    self.location.on_foot = lower.contains("suit");
                    self.location.in_taxi = lower.ends_with("_taxi");
                }
                self.location.ride = None;
                self.location.multicrew = false;
                self.location.crewing = false;
                // The last session's target isn't written again at login.
                self.location.fsd_target = None;
                self.game_closed = false;
                self.at_main_menu = false;
                let mode = l.game_mode.as_deref().map(|m| format!(" ({m})")).unwrap_or_default();
                self.feed(ts, "LoadGame", format!("Logged in{mode}, {} Cr", group_digits(l.credits)));
            }
            Event::Shutdown(_) => {
                self.session.end = Some(ts);
                self.game_closed = true;
                self.history.logout();
                self.mining.end_session();
                self.feed(ts, "Shutdown", "Game closed".into());
            }
            Event::Music(m) => {
                self.at_main_menu = m.music_track == "MainMenu";
                if self.at_main_menu {
                    self.history.logout();
                    self.mining.end_session();
                }
            }
            Event::Rank(r) => self.cmdr.ranks.apply(r),
            Event::Progress(p) => self.cmdr.on_progress(p),
            Event::Promotion(p) => {
                self.cmdr.on_promotion(p);
                for k in nexus_data::ranks::RankKind::ALL {
                    if let Some(v) = crate::commander::rank_value(p, k) {
                        let text = format!("{} rank: {}", k.label(), k.name_of(v));
                        self.feed(ts, "Promotion", text.clone());
                        alerts.push_with(|| {
                            Alert::new(ts, AlertKind::Commander, Priority::Normal, "Promotion!").about(Topic::Promotion)
                                .detail(text.clone())
                                .speak(format!("Congratulations commander. {text}"))
                        });
                    }
                }
            }
            Event::Reputation(r) => self.cmdr.on_reputation(r),
            Event::EngineerProgress(e) => self.cmdr.on_engineer_progress(e),
            Event::Powerplay(p) => {
                let session = self.cmdr.powerplay.as_ref().map(|x| x.session_merits).unwrap_or(0);
                self.cmdr.powerplay = Some(PowerplayStatus {
                    power: p.power.clone(),
                    rank: p.rank,
                    merits: p.merits,
                    time_pledged_secs: p.time_pledged,
                    session_merits: session,
                });
            }
            Event::PowerplayJoin(p) => {
                self.cmdr.powerplay =
                    Some(PowerplayStatus { power: p.power.clone().unwrap_or_default(), ..Default::default() });
            }
            Event::PowerplayLeave(_) => self.cmdr.powerplay = None,
            Event::PowerplayDefect(p) => {
                self.cmdr.powerplay =
                    Some(PowerplayStatus { power: p.to_power.clone().unwrap_or_default(), ..Default::default() });
            }
            Event::PowerplayRank(p) => {
                if let (Some(pp), Some(r)) = (self.cmdr.powerplay.as_mut(), p.rank) {
                    pp.rank = r;
                }
            }
            Event::PowerplayMerits(m) => {
                let here = Here { system: &self.location.system, system_address: self.location.system_address, station_faction: None };
                self.bgs.on_merits(m, ts, &here);
                let pp = self.cmdr.powerplay.get_or_insert_with(Default::default);
                pp.power = m.power.clone();
                pp.merits = m.total_merits;
                pp.session_merits += m.merits_gained;
            }
            Event::SquadronStartup(s) => {
                self.cmdr.squadron = Some(Squadron {
                    name: s.squadron_name.clone(),
                    id: s.squadron_id,
                    rank: Some(s.current_rank),
                    rank_name: squadron_rank_name(s.current_rank_name.as_deref(), s.current_rank_name_localised.as_deref()),
                });
            }
            Event::JoinedSquadron(s) | Event::SquadronCreated(s) => {
                self.cmdr.squadron = Some(Squadron { name: s.squadron_name.clone(), id: s.squadron_id, ..Default::default() });
                self.cmdr.squadron_applications.clear();
                // A new squadron's faction isn't known until it's seen.
                self.cmdr.squadron_faction = None;
            }
            Event::LeftSquadron(_) | Event::KickedFromSquadron(_) | Event::DisbandedSquadron(_) => {
                self.cmdr.squadron = None;
                self.cmdr.squadron_faction = None;
                // Its carrier isn't the commander's any more.
                self.squadron_carrier = Carrier::default();
            }
            Event::AppliedToSquadron(s) => {
                if !self.cmdr.squadron_applications.contains(&s.squadron_name) {
                    self.cmdr.squadron_applications.push(s.squadron_name.clone());
                }
            }
            Event::SquadronPromotion(s) | Event::SquadronDemotion(s) => {
                if let Some(sq) = self.cmdr.squadron.as_mut() {
                    sq.rank = s.new_rank;
                    // The old rank's name doesn't belong to the new one: none rather than that.
                    sq.rank_name = squadron_rank_name(s.new_rank_name.as_deref(), s.new_rank_name_localised.as_deref());
                }
            }

            // ---------------------------------------------------------------- travel
            Event::Location(a) => {
                self.location.on_arrival(a, ts, ArrivalKind::Location);
                self.note_squadron_faction(a, ts);
                self.ship_follows(a, false);
                self.history.visit(a.system_address, &a.star_system, a.star_pos, ts);
                self.exobio.on_system(a.system_address);
                self.mining.at_body(a.system_address, a.body_id);
                self.exploration.enter_system(a.system_address, &a.star_system, a.star_pos, ts);
                let situation = format!(" — {}", self.location.situation());
                self.feed_in(ts, "Location", "In ", &a.star_system, &situation);
            }
            Event::FSDJump(a) => {
                self.location.on_arrival(a, ts, ArrivalKind::Jump);
                self.note_squadron_faction(a, ts);
                self.ship_follows(a, false);
                let dist = a.jump_dist.unwrap_or(0.0);
                self.history.jump(JumpRecord {
                    ts,
                    system: a.star_system.clone(),
                    address: a.system_address,
                    pos: a.star_pos,
                    dist,
                    fuel_used: a.fuel_used.unwrap_or(0.0),
                    carrier: false,
                });
                self.session.jumps += 1;
                self.session.distance_ly += dist;
                self.session.systems_visited += 1;
                // A taxi's or another commander's jump writes that ship's fuel (on_arrival took the event's flags).
                if let Some(f) = a.fuel_level.filter(|_| !self.location.riding()) {
                    self.fleet.fuel_main = f;
                }
                self.exobio.on_system(a.system_address);
                self.exploration.enter_system(a.system_address, &a.star_system, a.star_pos, ts);
                self.mining.end_session();
                self.mining.leave_body();
                // Arriving on the route leaves everything up to here behind, the system it was plotted from too.
                if let Some(i) = self.nav_route.iter().position(|h| h.system_address == a.system_address) {
                    self.nav_route.drain(..=i);
                }
                let pop = if a.population > 0 { format!(", pop {}", compact_credits(a.population as i64)) } else { String::new() };
                self.feed_in(ts, "FSDJump", &format!("Jumped {dist:.2} ly to "), &a.star_system, &pop);
                let star = self.pending_star_class.as_ref().filter(|(s, _)| *s == a.star_system).map(|(_, c)| nexus_data::exploration::star_description(c));
                alerts.push_with(|| {
                    Alert::new(ts, AlertKind::Navigation, Priority::Low, format!("Arrived in {}", a.star_system)).about(Topic::Arrived)
                        .detail(format!("{}{}", star.unwrap_or_default(), if a.population > 0 { format!(" · population {}", compact_credits(a.population as i64)) } else { " · uninhabited".into() }))
                });
                self.finish_jump(ts, alerts);
                if let Some(p) = a.star_pos {
                    self.reward_near(p, ts, alerts);
                }
            }
            Event::CarrierJump(a) => {
                self.location.on_arrival(a, ts, ArrivalKind::CarrierJump);
                self.note_squadron_faction(a, ts);
                self.ship_follows(a, true);
                self.history.jump(JumpRecord {
                    ts,
                    system: a.star_system.clone(),
                    address: a.system_address,
                    pos: a.star_pos,
                    dist: 0.0,
                    fuel_used: 0.0,
                    carrier: true,
                });
                self.exobio.on_system(a.system_address);
                self.exploration.enter_system(a.system_address, &a.star_system, a.star_pos, ts);
                self.carrier.on_carrier_jump(a, ts);
                self.squadron_carrier.on_carrier_jump(a, ts);
                self.mining.leave_body();
                self.feed_in(ts, "CarrierJump", "Carrier jumped to ", &a.star_system, "");
            }
            Event::StartJump(s) => {
                if s.jump_type == "Hyperspace" {
                    self.location.last_start_jump = ts;
                    self.start_hyperspace(ts, s, alerts);
                } else {
                    self.jump_voice = Default::default();
                    self.pending_star_class = None;
                }
            }
            Event::FSDTarget(t) => {
                let changed = self.location.fsd_target.as_ref().is_none_or(|old| old.name != t.name);
                if ctx.live && changed && t.remaining_jumps_in_route.unwrap_or(0) <= 1 {
                    self.course_set(ts, &t.name, alerts);
                }
                self.location.fsd_target = Some(crate::location::FsdTarget {
                    name: t.name.clone(),
                    system_address: t.system_address,
                    star_class: t.star_class.clone(),
                    remaining_jumps: t.remaining_jumps_in_route,
                    set_at: ts,
                });
                self.warn_while_charging(ts, alerts);
            }
            Event::SupercruiseEntry(_) => {
                self.location.on_supercruise_entry();
                self.mining.leave_body();
            }
            Event::SupercruiseExit(s) => self.location.on_supercruise_exit(s),
            Event::Docked(d) => {
                self.location.on_docked(d);
                let station = station_name(&d.station_name, d.station_name_localised.as_deref());
                self.history.docks.push(DockRecord {
                    ts,
                    station: station.clone(),
                    station_type: d.station_type.clone(),
                    system: d.star_system.clone(),
                    market_id: d.market_id,
                });
                self.mining.end_session();
                self.feed_in(ts, "Docked", &format!("Docked at {station} in "), &d.star_system, "");
            }
            Event::Undocked(u) => {
                self.location.on_undocked();
                let station = station_name(&u.station_name, u.station_name_localised.as_deref());
                // The event doesn't say the system: it's the one you're in.
                let system = self.location.system.clone();
                if system.is_empty() {
                    self.feed(ts, "Undocked", format!("Undocked from {station}"));
                } else {
                    self.feed_in(ts, "Undocked", &format!("Undocked from {station} in "), &system, "");
                }
            }
            Event::DockingDenied(d) => {
                let reason = crate::location::denied_reason(d.reason.as_deref().unwrap_or_default());
                let station = station_name(&d.station_name, d.station_name_localised.as_deref());
                self.location.docking = None;
                self.feed(ts, "DockingDenied", format!("Docking denied at {station}: {reason}"));
                alerts.push_with(|| Alert::new(ts, AlertKind::Navigation, Priority::Normal, "Docking denied").about(Topic::Docking).speak(format!("Docking denied. {reason}.")).detail(format!("{station}: {reason}")));
            }
            Event::DockingGranted(d) => {
                let station = station_name(&d.station_name, d.station_name_localised.as_deref());
                self.location.docking = Some(crate::location::DockingGrant { station: station.clone(), market_id: d.market_id, pad: d.landing_pad, at: ts });
                let detail = match d.landing_pad {
                    Some(pad) => format!("Pad {pad} · {station}"),
                    None => station,
                };
                self.feed(ts, "DockingGranted", format!("Docking granted: {detail}"));
                alerts.push_with(|| Alert::new(ts, AlertKind::Navigation, Priority::Normal, "Docking granted").about(Topic::Docking)
                    .speak(d.landing_pad.map_or_else(|| "Docking granted.".to_owned(), |pad| format!("Docking granted. Pad {pad}.")))
                    .detail(detail));
            }
            Event::DockingCancelled(_) | Event::DockingTimeout(_) => self.location.docking = None,
            Event::ApproachBody(b) => {
                // Near a body, not in hyperspace: a jump that wrote StartJump but no arrival is over.
                self.location.hyperspace = false;
                self.location.body = Some(b.body.clone());
                self.location.body_id = Some(b.body_id);
                self.location.body_type = Some("Planet".into());
                self.mining.at_body(b.system_address, Some(b.body_id));
            }
            Event::LeaveBody(_) => {
                self.location.lat_lon = None;
                self.mining.leave_body();
            }
            Event::Touchdown(t) => {
                self.location.hyperspace = false;
                self.location.landed = true;
                self.location.body = Some(t.body.clone());
                self.location.body_id = Some(t.body_id);
                if let (Some(lat), Some(lon)) = (t.latitude, t.longitude) {
                    self.location.lat_lon = Some((lat, lon));
                    if t.on_planet != Some(false) && t.taxi != Some(true) && t.multicrew != Some(true) {
                        self.visited.landed(ts, t.system_address, &t.body, lat, lon);
                    }
                }
                self.mining.on_landing(t, true);
                // Back at a mining location the Rhino worked before (not when the ship lands itself, recalled).
                if t.player_controlled != Some(false) && let Some(site) = self.mining.returning() {
                    alerts.push_with(|| {
                        let n = site.key.location.unwrap_or_default();
                        let mined: Vec<String> = site.by_tonnes().iter().take(2).map(|(c, tonnes)| format!("{tonnes} t {c}")).collect();
                        let mined = mined.join(", ");
                        Alert::new(ts, AlertKind::Mining, Priority::Low, format!("Back at mining location {n}")).about(Topic::MiningSite)
                            .detail(format!("You refined {mined} here ({})", site.last.to_local_string("%d %b")))
                            .speak(format!("Mining location {n}. You refined {mined} here before."))
                    });
                }
            }
            Event::Liftoff(t) => {
                self.location.landed = false;
                self.mining.on_landing(t, false);
            }
            Event::ApproachSettlement(s) => {
                self.location.settlement = Some(s.name_localised.clone().unwrap_or_else(|| s.name.clone()));
                self.location.settlement_pos = s.latitude.zip(s.longitude);
                if let Some((lat, lon)) = self.location.settlement_pos {
                    self.visited.settlement(ts, s.system_address, &s.body_name, s.name_localised.as_deref().unwrap_or(&s.name), lat, lon);
                }
            }
            Event::Embark(e) => {
                self.location.on_foot = false;
                self.location.in_srv = e.srv;
                self.location.in_taxi = e.taxi;
                self.location.multicrew = e.multicrew;
                if !e.taxi {
                    self.location.ride = None;
                }
                // Back aboard their own ship (not an SRV, a taxi or another commander's ship): it's where they are.
                if !e.srv && !e.taxi && !e.multicrew {
                    self.fleet.left_at = None;
                }
            }
            Event::Disembark(d) => {
                self.location.on_foot = true;
                self.location.in_srv = false;
                self.location.in_taxi = false;
                self.location.ride = None;
                // Out of their own ship: it stays here while they walk, or ride and crew elsewhere.
                if !d.srv && !d.taxi && !d.multicrew {
                    self.fleet.left_at = Some(ShipLocation {
                        system: Some(d.star_system.clone()).filter(|s| !s.is_empty()),
                        station: d.station_name.as_deref().filter(|_| d.on_station).map(|n| station_name(n, d.station_name_localised.as_deref())),
                        market_id: d.market_id.filter(|_| d.on_station),
                        body: d.body.clone().filter(|_| !d.on_station),
                        updated: ts,
                        ..Default::default()
                    });
                }
                if d.on_planet && !d.on_station
                    && let Some(body_id) = d.body_id {
                        self.exploration.on_footfall(d.system_address, body_id);
                    }
            }
            Event::JoinACrew(c) => {
                // Crewing another commander's ship (a captain named as themselves isn't: Elite Nexus's uploads read it
                // the same way). Only this, not the events' Multicrew field, stops their own ship counting.
                let crewing = !c.captain.eq_ignore_ascii_case(&self.cmdr.name);
                self.location.crewing = crewing;
                // Their own ship stays where they were when they joined.
                if crewing && self.fleet.left_at.is_none() && self.fleet.current_ship_id.is_some() {
                    let loc = &self.location;
                    let station = loc.station.as_ref().filter(|_| loc.docked);
                    self.fleet.left_at = Some(ShipLocation {
                        system: Some(loc.system.clone()).filter(|s| !s.is_empty()),
                        station: station.map(|s| s.name.clone()),
                        market_id: station.map(|s| s.market_id),
                        body: loc.body.clone().filter(|_| station.is_none()),
                        updated: ts,
                        ..Default::default()
                    });
                }
                self.location.multicrew = true;
            }
            // Back to their own ship: the next arrival (Location) says where it is.
            Event::QuitACrew(_) => {
                self.location.multicrew = false;
                self.location.crewing = false;
            }
            Event::LaunchSRV(v) => {
                self.location.in_srv = true;
                self.location.srv_type = v.srv_type.clone();
                // Dropped from a hovering ship, the Rhino has no landing to name its mining location.
                if crate::context::Vehicle::from_srv_type(v.srv_type.as_deref()) == crate::context::Vehicle::Rhino
                    && let Some(body_id) = self.location.body_id
                {
                    self.mining.on_launch(ts, self.location.system_address, body_id);
                }
            }
            Event::DockSRV(_) | Event::SRVDestroyed(_) => {
                self.location.in_srv = false;
                self.location.srv_type = None;
                self.mining.on_srv_gone();
            }
            Event::LaunchFighter(f) if f.player_controlled.unwrap_or(false) => self.location.in_fighter = true,
            Event::DockFighter(_) | Event::FighterDestroyed(_) => self.location.in_fighter = false,
            // The route cleared in the galaxy map: its next hop is no longer the FSD's target.
            Event::NavRouteClear(_) => {
                self.jump_voice.course = None;
                self.nav_route.clear();
                self.location.fsd_target = None;
            }
            Event::FuelScoop(f) if !self.location.riding() => self.fleet.fuel_main = f.total,
            Event::RefuelAll(r) | Event::RefuelPartial(r) => {
                self.money(ts, LedgerCategory::Fuel, -r.cost, format!("{:.1} t fuel", r.amount));
            }
            Event::ReservoirReplenished(r) if !self.location.riding() => {
                self.fleet.fuel_main = r.fuel_main;
                self.fleet.fuel_reservoir = r.fuel_reservoir;
            }
            Event::Died(d) => {
                let killers: Vec<String> = if d.killers.is_empty() {
                    d.killer_name_localised.clone().or_else(|| d.killer_name.clone()).into_iter().collect()
                } else {
                    d.killers.iter().map(|k| k.name.clone()).collect()
                };
                let lost = self.exploration.unsold_value() + self.exobio.unsold_value();
                self.history.deaths.push(DeathRecord { ts, system: self.location.system.clone(), killers: killers.clone() });
                self.exploration.on_death();
                self.exobio.on_death();
                if self.location.ride_words().is_none() {
                    self.community_goals.on_death();
                    self.mining.end_session();
                    self.mining.leave_body();
                }
                // Killed aboard a taxi or another commander's ship, their own ship and its hold are where they left them,
                // and it wasn't their ship that was destroyed.
                let ride = self.location.ride_words();
                if ride.is_none() {
                    self.inventory.cargo.items.clear();
                }
                let what = ride.map_or_else(|| "Ship destroyed".to_string(), |r| format!("Died aboard {r}"));
                self.feed(ts, "Died", format!("{what}{}", if killers.is_empty() { String::new() } else { format!(" by {}", killers.join(", ")) }));
                alerts.push_with(|| {
                    Alert::new(ts, AlertKind::Combat, Priority::Critical, what.clone()).about(Topic::Destroyed)
                        .detail(format!("Unsold data lost: about {} Cr", compact_credits(lost)))
                });
            }
            Event::Resurrect(r) => self.money(ts, LedgerCategory::Rebuy, -r.cost, r.option.clone()),
            Event::Interdicted(i) => {
                let who = i.interdictor.clone().unwrap_or_else(|| "unknown".into());
                self.feed(ts, "Interdicted", format!("Interdicted by {who}"));
                alerts.push_with(|| {
                    Alert::new(ts, AlertKind::Combat, Priority::High, "Interdiction").about(Topic::Interdicted)
                        .detail(format!("By {who}{}", if i.is_player { " (player)" } else { "" }))
                });
            }
            // The hull of a taxi, a dropship or another commander's ship isn't theirs.
            Event::HullDamage(h) if !self.location.riding() => {
                self.fleet.on_hull_damage(h);
                if h.health < 0.25 && h.player_pilot.unwrap_or(true) {
                    alerts.push_with(|| {
                        Alert::new(ts, AlertKind::Combat, Priority::Critical, "Hull critical").about(Topic::HullCritical)
                            .detail(format!("Hull at {:.0}%", h.health * 100.0))
                            .speak("Warning. Hull integrity critical.")
                    });
                }
            }
            Event::BookTaxi(t) | Event::BookDropship(t) => {
                // The journal calls both rides "Taxi": only the booking says which it is.
                self.location.ride = Some(if matches!(event, Event::BookDropship(_)) { Ride::Dropship } else { Ride::Taxi });
                self.money(ts, LedgerCategory::Taxi, -t.cost, "Transport")
            }
            Event::CancelTaxi(_) | Event::CancelDropship(_) => self.location.ride = None,

            // ---------------------------------------------------------------- ships
            // Crewing, a loadout would be the host's ship (taxis and suits the fleet skips itself).
            Event::Loadout(l) if !self.location.crewing => self.fleet.on_loadout(l, ctx.line, ts),
            Event::ShipyardBuy(b) => {
                // Named before the ship sold in part exchange leaves the fleet.
                self.name_ships();
                self.history.purchase(ts, b.ship_price);
                if let Some(id) = b.sell_ship_id {
                    self.history.ship_sold(id, b.sell_old_ship.as_deref().unwrap_or_default(), ts, b.sell_price);
                }
                let here = self.here_station();
                self.fleet.on_shipyard_buy(b, (&here.0, here.1.as_deref(), here.2), ts);
                let name = b.ship_type_localised.clone().unwrap_or_else(|| nexus_data::ships::ship_name(&b.ship_type));
                self.money(ts, LedgerCategory::Ships, -b.ship_price, format!("Bought {name}"));
                if let Some(p) = b.sell_price {
                    self.money(ts, LedgerCategory::Ships, p, "Sold old ship");
                }
            }
            Event::ShipyardNew(n) => {
                self.fleet.on_shipyard_new(n);
                self.history.new_ship(n.new_ship_id, &n.ship_type);
            }
            Event::ShipyardSell(s) => {
                self.name_ships();
                self.history.ship_sold(s.sell_ship_id, &s.ship_type, ts, Some(s.ship_price));
                self.fleet.on_shipyard_sell(s);
                self.money(ts, LedgerCategory::Ships, s.ship_price, format!("Sold {}", nexus_data::ships::ship_name(&s.ship_type)));
            }
            Event::ShipyardSwap(s) => {
                self.name_ships();
                if let Some(id) = s.sell_ship_id {
                    self.history.ship_sold(id, s.sell_old_ship.as_deref().unwrap_or_default(), ts, None);
                }
                let here = self.here_station();
                self.fleet.on_shipyard_swap(s, (&here.0, here.1.as_deref(), here.2), ts);
            }
            Event::ShipyardTransfer(t) => {
                let here = self.here_station();
                self.fleet.on_shipyard_transfer(t, (&here.0, here.1.as_deref(), here.2), ts);
                self.money(ts, LedgerCategory::Ships, -t.transfer_price, "Ship transfer");
            }
            Event::ShipyardRedeem(_) => {}
            Event::ShipRedeemed(r) => {
                let here = self.here_station();
                self.fleet.on_ship_redeemed(r, (&here.0, here.1.as_deref(), here.2), ts);
            }
            Event::StoredShips(s) => self.fleet.on_stored_ships(s, ts),
            Event::SetUserShipName(n) => self.fleet.on_set_name(n),
            Event::StoredModules(m) => self.fleet.on_stored_modules(m, ts),
            Event::ModuleBuy(m) => {
                self.money(ts, LedgerCategory::Outfitting, -m.buy_price.unwrap_or(0), "Module bought");
                self.money(ts, LedgerCategory::Outfitting, m.sell_price.unwrap_or(0), "Module sold");
            }
            Event::ModuleBuyAndStore(m) => {
                self.money(ts, LedgerCategory::Outfitting, -m.buy_price.unwrap_or(0), "Module bought");
            }
            Event::ModuleSell(m) | Event::ModuleSellRemote(m) => {
                self.money(ts, LedgerCategory::Outfitting, m.sell_price.unwrap_or(0), "Module sold");
            }
            Event::ModuleStore(m) | Event::ModuleRetrieve(m) | Event::ModuleSwap(m) => {
                self.money(ts, LedgerCategory::Outfitting, -m.cost.unwrap_or(0), "Module storage");
            }
            Event::Repair(r) | Event::RepairAll(r) => {
                if matches!(event, Event::RepairAll(_)) {
                    self.fleet.on_repair_all();
                }
                self.money(ts, LedgerCategory::Repairs, -r.cost.unwrap_or(0), "Repairs");
            }
            Event::BuyAmmo(c) | Event::RestockVehicle(c) => {
                self.money(ts, LedgerCategory::Ammo, -c.cost.unwrap_or(0), "Ammo/restock");
            }
            Event::BuyDrones(c) => self.money(ts, LedgerCategory::Ammo, -c.total_cost.unwrap_or(0), "Limpets"),
            Event::SellDrones(c) => self.money(ts, LedgerCategory::Ammo, c.total_sale.unwrap_or(0), "Limpets sold"),
            Event::PayFines(c) | Event::PayBounties(c) => {
                // Game 4.5 writes `CrimeBountyPayoff` for a payment; if it writes `PayFines`/`PayBounties` beside it
                // too (not known yet), the payment is taken once.
                if !self.crime_payment.is_some_and(|(t, payoff)| payoff && ts.0 - t.0 <= CRIME_PAYMENT_PAIR_SECS) {
                    self.money(ts, LedgerCategory::Fines, -c.amount.unwrap_or(0), "Fines/bounties paid");
                    self.crime_payment = Some((ts, false));
                }
            }
            Event::CrimeBountyPayoff(p) => {
                let paid = p.total();
                if !self.crime_payment.is_some_and(|(t, payoff)| !payoff && ts.0 - t.0 <= CRIME_PAYMENT_PAIR_SECS) {
                    self.money(ts, LedgerCategory::Fines, -paid, "Bounties/fines paid off");
                    self.crime_payment = Some((ts, true));
                }
                if paid > 0 {
                    self.feed(ts, "CrimeBountyPayoff", format!("Paid off {} Cr of bounties and fines", group_digits(paid)));
                }
            }
            Event::CrimeConfirm(c) => {
                // A debt confirmed, not paid: no money moves, and the crime was counted for the BGS when committed.
                let owed = c.total();
                let who: Vec<&str> = c.jurisdictions.iter().filter(|j| !j.name.is_empty()).map(|j| j.name.as_str()).collect();
                if owed > 0 {
                    self.feed(ts, "CrimeConfirm", format!("Crime confirmed: {} Cr owed to {}", group_digits(owed), who.join(", ")));
                }
            }

            // ---------------------------------------------------------------- exploration
            Event::Scan(s) => {
                if let Some(s) = self.filed_scan(s, ctx.line) {
                    self.on_scan(&s, ts, alerts);
                }
            }
            Event::FSSDiscoveryScan(f) => {
                self.exploration.on_fss_discovery(f, ts);
                self.feed(ts, "FSSDiscoveryScan", format!("Honk: {} bodies, {} non-body signals", f.body_count, f.non_body_count));
                alerts.push_with(|| {
                    Alert::new(ts, AlertKind::Exploration, Priority::Low, format!("{} bodies detected", f.body_count)).about(Topic::BodiesFound)
                        .detail(format!("{} non-body signals", f.non_body_count))
                        .speak(format!("Discovery scan: {} bodies.", f.body_count))
                });
            }
            Event::FSSAllBodiesFound(f) => {
                let filed = self.exploration.on_all_bodies_found(f, ts);
                let value = filed.and_then(|a| self.exploration.systems.get(&a)).map(|s| s.value()).unwrap_or(0);
                self.feed(ts, "FSSAllBodiesFound", format!("{}: all {} bodies found", f.system_name, f.count));
                alerts.push_with(|| {
                    Alert::new(ts, AlertKind::Exploration, Priority::Low, "System scan complete").about(Topic::SystemScanned)
                        .detail(format!("{} bodies, ~{} Cr", f.count, compact_credits(value)))
                });
            }
            Event::FSSBodySignals(b) => self.on_body_signals(b, false, ts, alerts),
            Event::SAASignalsFound(b) => self.on_body_signals(b, true, ts, alerts),
            Event::SAAScanComplete(s) => {
                let filed = self.exploration.on_saa_complete(s, ts);
                self.session.bodies_mapped += 1;
                // Not rings: probing one finds its hotspots, which isn't mapping a body.
                if let Some(b) = filed.and_then(|a| self.exploration.systems.get(&a)).and_then(|sys| sys.bodies.get(&s.body_id))
                    && b.kind != BodyKind::Ring
                    && b.kind != BodyKind::BeltCluster
                {
                    self.history.deed(ts, Deed::Map { first: b.was_mapped == Some(false), efficient: s.probes_used <= s.efficiency_target });
                }
                let efficient = s.probes_used <= s.efficiency_target;
                self.feed(ts, "SAAScanComplete", format!("Mapped {} with {} probes{}", s.body_name, s.probes_used, if efficient { " (efficient)" } else { "" }));
            }
            Event::FSSSignalDiscovered(f) => {
                let name = self.location.system.clone();
                self.exploration.on_fss_signal(f, &name, ts);
            }
            Event::NavBeaconScan(n) => {
                let name = self.location.system.clone();
                self.exploration.on_nav_beacon(n, &name, ts);
            }
            Event::CodexEntry(c) => {
                self.exploration.on_codex(c, ts);
                if c.is_new_entry.unwrap_or(false) {
                    let name = c.name_localised.clone().unwrap_or_else(|| c.name.clone());
                    self.feed(ts, "CodexEntry", format!("New codex entry: {name}"));
                    alerts.push_with(|| {
                        Alert::new(ts, AlertKind::Exploration, Priority::Normal, "New codex entry").about(Topic::CodexEntry)
                            .detail(format!("{name} ({})", c.region_localised.clone().unwrap_or_default()))
                    });
                }
            }
            Event::ScanOrganic(o) => self.on_scan_organic(o, ts, alerts),
            Event::SellOrganicData(s) => {
                let total = self.exobio.on_sell(s, ts);
                {
                    let here = Here { system: &self.location.system, system_address: self.location.system_address, station_faction: self.location.station.as_ref().and_then(|s| s.faction.as_deref()) };
                    self.bgs.on_data_sale(BgsKind::Exobiology, total, ts, &here);
                }
                self.money(ts, LedgerCategory::Exobiology, total, format!("{} samples", s.bio_data.len()));
                let text = if s.bio_data.is_empty() {
                    "Sold exobiology data: the game logged the sale without its samples or their value".to_string()
                } else {
                    format!("Sold exobiology data: {} Cr", group_digits(total))
                };
                self.feed(ts, "SellOrganicData", text);
            }
            Event::MultiSellExplorationData(s) => {
                let names: Vec<String> = s.discovered.iter().map(|d| d.system_name.clone()).collect();
                self.exploration.on_sell(&names, s.total_earnings, ts);
                let at = self.docked_names();
                self.community_goals.on_exploration_sale(s.total_earnings, ts, at.as_ref().map(|(st, sy)| At { station: st, system: sy }).as_ref());
                {
                    let here = Here { system: &self.location.system, system_address: self.location.system_address, station_faction: self.location.station.as_ref().and_then(|s| s.faction.as_deref()) };
                    self.bgs.on_data_sale(BgsKind::Exploration, s.total_earnings, ts, &here);
                }
                self.money(ts, LedgerCategory::Exploration, s.total_earnings, format!("{} systems", names.len()));
                self.feed(ts, "MultiSellExplorationData", format!("Sold cartographic data: {} Cr", group_digits(s.total_earnings)));
            }
            // A sale in the older form (journals from older versions of the game): counted as MultiSellExplorationData is.
            Event::SellExplorationData(s) => {
                self.exploration.on_sell(&s.systems, s.total_earnings, ts);
                let at = self.docked_names();
                self.community_goals.on_exploration_sale(s.total_earnings, ts, at.as_ref().map(|(st, sy)| At { station: st, system: sy }).as_ref());
                {
                    let here = Here { system: &self.location.system, system_address: self.location.system_address, station_faction: self.location.station.as_ref().and_then(|s| s.faction.as_deref()) };
                    self.bgs.on_data_sale(BgsKind::Exploration, s.total_earnings, ts, &here);
                }
                self.money(ts, LedgerCategory::Exploration, s.total_earnings, format!("{} systems", s.systems.len()));
                self.feed(ts, "SellExplorationData", format!("Sold cartographic data: {} Cr", group_digits(s.total_earnings)));
            }

            // ---------------------------------------------------------------- trade & cargo
            Event::MarketBuy(b) => {
                if let Some(c) = self.own_carrier_at(b.market_id) {
                    c.on_market_trade(&b.kind, b.kind_localised.as_deref(), -b.count, ts);
                }
                self.inventory.cargo.adjust(&b.kind, b.kind_localised.as_deref(), b.count, None);
                let station = self.docked_names().map(|(st, _)| st).unwrap_or_default();
                self.community_goals.on_buy(b, ts, &station);
                let name = b.kind_localised.clone().unwrap_or_else(|| b.kind.clone());
                self.money(ts, LedgerCategory::Trade, -b.total_cost, format!("Bought {} {}", b.count, name));
            }
            Event::MarketSell(s) => {
                if let Some(c) = self.own_carrier_at(s.market_id) {
                    c.on_market_trade(&s.kind, s.kind_localised.as_deref(), s.count, ts);
                }
                self.inventory.cargo.adjust(&s.kind, s.kind_localised.as_deref(), -s.count, None);
                if let Some((st, sy)) = self.docked_names() {
                    self.community_goals.on_sell(s, ts, &At { station: &st, system: &sy });
                }
                {
                    let here = Here { system: &self.location.system, system_address: self.location.system_address, station_faction: self.location.station.as_ref().and_then(|s| s.faction.as_deref()) };
                    self.bgs.on_market_sell(s, ts, &here);
                }
                let name = s.kind_localised.clone().unwrap_or_else(|| s.kind.clone());
                let cat = if s.avg_price_paid == 0 { LedgerCategory::Mining } else { LedgerCategory::Trade };
                let profit = s.total_sale - s.avg_price_paid * s.count;
                self.history.deed(ts, Deed::Sale { tonnes: s.count, cost: s.avg_price_paid * s.count, profit, mined: s.avg_price_paid == 0 });
                self.money(ts, cat, s.total_sale, format!("Sold {} {} (profit {})", s.count, name, group_digits(profit)));
                self.feed(ts, "MarketSell", format!("Sold {} {} for {} Cr", s.count, name, group_digits(s.total_sale)));
            }
            Event::Cargo(c) => {
                if let Some(inv) = &c.inventory {
                    if c.vessel == "SRV" {
                        self.inventory.srv_cargo.snapshot(inv, ts);
                    } else if !self.location.riding() {
                        // Aboard a taxi, a dropship or another commander's ship, "Ship" is that ship's hold.
                        self.inventory.cargo.snapshot(inv, ts);
                    }
                }
            }
            Event::CollectCargo(c) => self.inventory.cargo.adjust(&c.kind, c.kind_localised.as_deref(), 1, c.mission_id),
            Event::EjectCargo(c) => {
                self.inventory.cargo.adjust(&c.kind, c.kind_localised.as_deref(), -c.count.unwrap_or(1), c.mission_id)
            }
            Event::CargoDepot(d) => self.missions.on_cargo_depot(d),
            Event::CargoTransfer(t) => {
                // The event names no carrier: it's the one you're docked on.
                let at = self.location.station.as_ref().filter(|_| self.location.docked).map(|s| s.market_id);
                if let Some(c) = at.and_then(|id| self.own_carrier_at(id)) {
                    c.on_cargo_transfer(t, ts);
                }
            }

            // ---------------------------------------------------------------- mining
            Event::ProspectedAsteroid(p) => {
                let (sys, body) = (self.location.system.clone(), self.location.body.clone());
                self.mining.on_prospected(p, ts, &sys, body.as_deref());
                if let Some(m) = p.motherlode_material_localised.as_ref().or(p.motherlode_material.as_ref()) {
                    let m = m.clone();
                    alerts.push_with(|| {
                        Alert::new(ts, AlertKind::Mining, Priority::High, "Motherlode!").about(Topic::Motherlode)
                            .detail(format!("{m} core ({})", p.content_localised.clone().unwrap_or_default()))
                            .speak(format!("Motherlode detected. {m}."))
                    });
                } else if let Some(best) = p.materials.iter().max_by(|a, b| a.proportion.total_cmp(&b.proportion))
                    && best.proportion >= 25.0 {
                        let name = best.name_localised.clone().unwrap_or_else(|| best.name.clone());
                        let prop = best.proportion;
                        alerts.push_with(|| {
                            Alert::new(ts, AlertKind::Mining, Priority::Normal, "Rich asteroid").about(Topic::RichAsteroid)
                                .detail(format!("{name} {prop:.0}%"))
                                .speak(format!("{name}, {prop:.0} percent"))
                        });
                    }
            }
            Event::MiningRefined(r) => {
                let (sys, body) = (self.location.system.clone(), self.location.body.clone());
                self.mining.on_refined(r, ts, &sys, body.as_deref());
                // The Rhino's refinery: the tonne goes to the mining location this landing named. Where it came out is
                // only known live (Status.json); a replayed journal has no positions.
                if self.location.in_srv && let Some(body_id) = self.location.body_id {
                    let fix = if ctx.live { self.surface_fix() } else { None };
                    let place = crate::mining::Place { system: &sys, system_address: self.location.system_address, body: body.as_deref().unwrap_or_default(), body_id };
                    self.mining.on_surface_refined(r, ts, place, fix);
                }
                self.inventory.cargo.adjust(&r.kind, r.kind_localised.as_deref(), 1, None);
            }
            Event::AsteroidCracked(_) => {
                let (sys, body) = (self.location.system.clone(), self.location.body.clone());
                self.mining.on_cracked(ts, &sys, body.as_deref());
            }
            Event::LaunchDrone(d) => {
                let (sys, body) = (self.location.system.clone(), self.location.body.clone());
                self.mining.on_drone(d, ts, &sys, body.as_deref());
            }

            // ---------------------------------------------------------------- materials & engineering
            Event::Materials(m) => self.inventory.materials.snapshot(m, ts),
            Event::MaterialCollected(m) => {
                let cat = MaterialCategory::from_journal(&m.category);
                self.inventory.materials.adjust(&m.name, cat, m.count, m.name_localised.as_deref());
            }
            Event::MaterialDiscarded(m) => {
                let cat = MaterialCategory::from_journal(&m.category);
                self.inventory.materials.adjust(&m.name, cat, -m.count, m.name_localised.as_deref());
            }
            Event::MaterialTrade(t) => {
                let paid = MaterialCategory::from_journal(&t.paid.category);
                let recv = MaterialCategory::from_journal(&t.received.category);
                self.inventory.materials.adjust(&t.paid.material, paid, -t.paid.quantity, t.paid.material_localised.as_deref());
                self.inventory.materials.adjust(
                    &t.received.material,
                    recv,
                    t.received.quantity,
                    t.received.material_localised.as_deref(),
                );
            }
            Event::EngineerCraft(c) => {
                for i in &c.ingredients {
                    if self.inventory.materials.category_of(&i.name).is_some() {
                        self.inventory.materials.adjust(&i.name, None, -i.count, None);
                    } else {
                        self.inventory.cargo.adjust(&i.name, i.name_localised.as_deref(), -i.count, None);
                    }
                }
                let what = c.module.clone().or_else(|| c.slot.clone()).unwrap_or_default();
                self.feed(ts, "EngineerCraft", format!("Engineered {} → {} G{}", what, c.blueprint_name, c.level));
            }
            Event::EngineerContribution(c) => {
                if let Some(m) = &c.material {
                    self.inventory.materials.adjust(m, None, -c.quantity, None);
                }
                if let Some(cm) = &c.commodity {
                    self.inventory.cargo.adjust(cm, None, -c.quantity, None);
                }
            }
            Event::Synthesis(s) => {
                for m in &s.materials {
                    self.inventory.materials.adjust(&m.name, None, -m.count, None);
                }
            }
            Event::TechnologyBroker(t) => {
                for m in &t.materials {
                    let cat = m.category.as_deref().and_then(MaterialCategory::from_journal);
                    self.inventory.materials.adjust(&m.name, cat, -m.count, m.name_localised.as_deref());
                }
                for c in &t.commodities {
                    self.inventory.cargo.adjust(&c.name, c.name_localised.as_deref(), -c.count, None);
                }
            }
            Event::ScientificResearch(s) => self.inventory.materials.adjust(&s.name, None, -s.count, None),

            // ---------------------------------------------------------------- odyssey
            Event::ShipLocker(s) => {
                if s.has_content() {
                    self.inventory.ship_locker.snapshot(s, ts);
                }
            }
            Event::Backpack(b) => {
                if b.has_content() {
                    self.inventory.backpack.snapshot(b, ts);
                }
            }
            Event::BackpackChange(c) => {
                for a in &c.added {
                    self.inventory.backpack.adjust(a, 1);
                }
                for r in &c.removed {
                    self.inventory.backpack.adjust(r, -1);
                }
            }
            Event::BuyMicroResources(m) => {
                self.money(ts, LedgerCategory::Materials, -m.price.unwrap_or(0), "Micro-resources bought")
            }
            Event::SellMicroResources(m) => {
                self.money(ts, LedgerCategory::Materials, m.price.unwrap_or(0), "Micro-resources sold")
            }
            Event::SuitLoadout(s) | Event::SwitchSuitLoadout(s) => self.inventory.on_suit_loadout(s, true),
            Event::CreateSuitLoadout(s) => self.inventory.on_suit_loadout(s, false),
            Event::DeleteSuitLoadout(d) => self.inventory.on_delete_suit_loadout(d),
            Event::RenameSuitLoadout(r) => self.inventory.on_rename_suit_loadout(r),
            Event::LoadoutEquipModule(m) => self.inventory.on_loadout_module(m, true),
            Event::LoadoutRemoveModule(m) => self.inventory.on_loadout_module(m, false),
            Event::UpgradeSuit(u) | Event::UpgradeWeapon(u) => {
                self.money(ts, LedgerCategory::Outfitting, -u.cost, format!("Upgraded {} to G{}", u.name_localised.clone().unwrap_or_else(|| u.name.clone()), u.class));
            }
            Event::BuySuit(g) | Event::BuyWeapon(g) => {
                self.money(ts, LedgerCategory::Outfitting, -g.price, format!("Bought {}", g.name_localised.clone().unwrap_or_else(|| g.name.clone())));
            }
            Event::SellSuit(g) | Event::SellWeapon(g) => {
                self.money(ts, LedgerCategory::Outfitting, g.price, format!("Sold {}", g.name_localised.clone().unwrap_or_else(|| g.name.clone())));
            }

            // ---------------------------------------------------------------- missions & combat
            Event::Missions(m) => self.missions.on_snapshot(m, ts),
            Event::MissionAccepted(a) => {
                let (sys, station) = (self.location.system.clone(), self.location.station.as_ref().map(|s| s.name.clone()));
                self.missions.on_accepted(a, ts, &sys, station.as_deref());
                self.feed(ts, "MissionAccepted", format!("Accepted: {}", a.localised_name.clone().unwrap_or_else(|| a.name.clone())));
            }
            Event::MissionCompleted(c) => {
                {
                    let (cur_addr, cur_name, visited) = (self.location.system_address, &self.location.system, &self.history.visited);
                    self.bgs.on_mission_completed(c, ts, |addr| {
                        if addr == cur_addr { cur_name.clone() } else { visited.get(&addr).map(|v| v.name.clone()).unwrap_or_default() }
                    });
                }
                let reward = self.missions.on_completed(c, ts).unwrap_or(0);
                for r in &c.materials_reward {
                    if r.count <= 0 {
                        continue;
                    }
                    let sym = nexus_journal::companion::commodity_symbol(&r.name);
                    if sym.is_empty() {
                        continue;
                    }
                    let cat = MaterialCategory::from_journal(&r.category)
                        .or_else(|| r.category.is_empty().then(|| self.inventory.materials.category_of(&sym)).flatten());
                    if let Some(cat) = cat {
                        self.inventory.materials.adjust(&sym, Some(cat), r.count, r.name_localised.as_deref());
                    }
                }
                for r in &c.commodity_reward {
                    if r.count > 0 {
                        self.inventory.cargo.adjust(&r.name, r.name_localised.as_deref(), r.count, None);
                    }
                }
                self.session.missions_completed += 1;
                let title = c.localised_name.clone().unwrap_or_else(|| c.name.clone());
                self.money(ts, LedgerCategory::Missions, reward, title.clone());
                if let Some(d) = c.donated {
                    self.money(ts, LedgerCategory::Missions, -d, "Donation");
                }
                self.feed(ts, "MissionCompleted", format!("Completed: {} (+{} Cr)", title, group_digits(reward)));
            }
            Event::MissionFailed(m) | Event::MissionAbandoned(m) => {
                if let Some(f) = self.missions.active.get(&m.mission_id).map(|x| x.faction.clone()) {
                    let here = Here { system: &self.location.system, system_address: self.location.system_address, station_faction: None };
                    self.bgs.on_mission_failed(&f, ts, &here);
                }
                let outcome = if matches!(event, Event::MissionFailed(_)) { MissionOutcome::Failed } else { MissionOutcome::Abandoned };
                self.missions.on_ended(m, outcome, ts);
            }
            Event::MissionRedirected(r) => {
                if let Some(m) = self.missions.on_redirected(r) {
                    let text = format!("{} — return to {}", m.title, m.destination_station.clone().unwrap_or_else(|| m.faction.clone()));
                    self.feed(ts, "MissionRedirected", text.clone());
                    alerts.push_with(|| {
                        Alert::new(ts, AlertKind::Missions, Priority::Normal, "Mission objective complete").about(Topic::ObjectiveDone).detail(text)
                    });
                }
            }
            Event::Bounty(b) => {
                self.session.kills += 1;
                self.history.deed(ts, Deed::Kill { reward: b.total_reward.or(b.reward).unwrap_or(0), bond: false });
                self.community_goals.on_bounty(b, ts);
                self.vouchers_at_risk(ts, alerts);
                let done = self.missions.on_bounty(b);
                for id in done {
                    if let Some(m) = self.missions.active.get(&id) {
                        let text = format!("{} for {}", m.title, m.faction);
                        alerts.push_with(|| {
                            Alert::new(ts, AlertKind::Missions, Priority::High, "Massacre mission complete").about(Topic::MassacreDone)
                                .detail(text.clone())
                                .speak("Massacre mission complete.")
                        });
                    }
                }
            }
            Event::FactionKillBond(k) | Event::CapShipBond(k) => {
                self.session.kills += 1;
                self.history.deed(ts, Deed::Kill { reward: k.reward, bond: true });
                self.community_goals.on_bond(k, ts);
                self.vouchers_at_risk(ts, alerts);
            }
            Event::RedeemVoucher(r) => {
                {
                    let here = Here { system: &self.location.system, system_address: self.location.system_address, station_faction: None };
                    self.bgs.on_redeem_voucher(r, ts, &here);
                }
                let at = self.docked_names();
                self.community_goals.on_redeem(r, ts, at.as_ref().map(|(st, sy)| At { station: st, system: sy }).as_ref());
                let cat = match r.kind.to_ascii_lowercase().as_str() {
                    "bounty" => LedgerCategory::Bounties,
                    "combatbond" => LedgerCategory::CombatBonds,
                    "codex" | "scannable" => LedgerCategory::Exploration,
                    _ => LedgerCategory::Other,
                };
                self.money(ts, cat, r.amount, format!("{} voucher", r.kind));
            }

            // ---------------------------------------------------------------- carrier
            Event::CarrierStats(s) => {
                if let Some(c) = self.carrier_for(s.carrier_type.as_deref(), s.carrier_id) {
                    c.on_stats(s, ts);
                }
            }
            Event::CarrierDockingPermission(p) => {
                if let Some(c) = self.carrier_for(p.carrier_type.as_deref(), p.carrier_id) {
                    c.on_docking_permission(p);
                }
            }
            Event::CarrierBuy(b) => {
                let squadron = b.carrier_type.as_deref() == Some("SquadronCarrier");
                if let Some(c) = self.carrier_for(b.carrier_type.as_deref(), b.carrier_id) {
                    c.on_buy(b, ts);
                }
                self.money(ts, LedgerCategory::Carrier, -b.price, if squadron { "Squadron carrier purchased" } else { "Fleet carrier purchased" });
            }
            Event::CarrierJumpRequest(r) => {
                let squadron = CarrierKind::of(r.carrier_type.as_deref(), r.carrier_id, self.squadron_carrier.id) == Some(CarrierKind::Squadron);
                if let Some(c) = self.carrier_for(r.carrier_type.as_deref(), r.carrier_id) {
                    c.on_jump_request(r, ts);
                }
                let what = if squadron { "Squadron carrier" } else { "Carrier" };
                let when = r.departure_time.as_deref().and_then(Timestamp::parse).map(|t| t.to_local_string("%H:%M")).unwrap_or_default();
                self.feed_in(ts, "CarrierJumpRequest", &format!("{what} jump to "), &r.system_name, &format!(" at {when}"));
                alerts.push_with(|| {
                    Alert::new(ts, AlertKind::Carrier, Priority::Normal, format!("{what} jump scheduled")).about(Topic::CarrierJump)
                        .detail(format!("{} — departs {}", r.system_name, when))
                });
            }
            Event::CarrierJumpCancelled(c) => {
                if let Some(k) = self.carrier_for(c.carrier_type.as_deref(), c.carrier_id) {
                    k.on_jump_cancelled(c);
                }
            }
            Event::CarrierLocation(l) => {
                if let Some(c) = self.carrier_for(l.carrier_type.as_deref(), l.carrier_id) {
                    c.on_location(l, ts);
                }
            }
            Event::CarrierFinance(f) => {
                if let Some(c) = self.carrier_for(f.carrier_type.as_deref(), f.carrier_id) {
                    c.on_finance(f, ts);
                }
            }
            Event::CarrierBankTransfer(t) => {
                let squadron = CarrierKind::of(t.carrier_type.as_deref(), t.carrier_id, self.squadron_carrier.id) == Some(CarrierKind::Squadron);
                if let Some(c) = self.carrier_for(t.carrier_type.as_deref(), t.carrier_id) {
                    c.on_bank_transfer(t, ts);
                }
                // Credits on the commander's own carrier stay theirs; a squadron carrier's are the squadron's.
                let amount = t.withdraw.unwrap_or(0) - t.deposit.unwrap_or(0);
                let (cat, note) = match (squadron, amount < 0) {
                    (false, true) => (LedgerCategory::Transfer, "Deposited to carrier"),
                    (false, false) => (LedgerCategory::Transfer, "Withdrew from carrier"),
                    (true, true) => (LedgerCategory::Carrier, "Deposited to the squadron carrier"),
                    (true, false) => (LedgerCategory::Carrier, "Withdrew from the squadron carrier"),
                };
                self.money(ts, cat, amount, note);
            }
            Event::CarrierDepositFuel(d) => {
                if let Some(c) = self.carrier_for(d.carrier_type.as_deref(), d.carrier_id) {
                    c.on_deposit_fuel(d);
                }
            }
            Event::CarrierTradeOrder(o) => {
                if let Some(c) = self.carrier_for(o.carrier_type.as_deref(), o.carrier_id) {
                    c.on_trade_order(o, ts);
                }
            }
            Event::CarrierNameChange(n) => {
                if let Some(c) = self.carrier_for(n.carrier_type.as_deref(), n.carrier_id) {
                    c.on_name_change(n);
                }
            }
            Event::CarrierCrewServices(s) => {
                if let Some(c) = self.carrier_for(s.carrier_type.as_deref(), s.carrier_id) {
                    c.on_crew_services(s);
                }
            }
            Event::CarrierDecommission(d) => {
                let name = self.carrier_for(d.carrier_type.as_deref(), d.carrier_id).map(|c| {
                    c.on_decommission(d, ts);
                    if c.name.is_empty() { c.callsign.clone() } else { c.name.clone() }
                });
                if let Some(name) = name {
                    let when = Timestamp(d.scrap_time).to_local_string("%d %b %H:%M");
                    self.feed(ts, "CarrierDecommission", format!("Decommissioning {name}: scrapped {when}, refund {} Cr", group_digits(d.scrap_refund)));
                }
            }
            Event::CarrierCancelDecommission(d) => {
                if let Some(c) = self.carrier_for(d.carrier_type.as_deref(), d.carrier_id) {
                    c.on_cancel_decommission(d);
                }
                self.feed(ts, "CarrierCancelDecommission", "Carrier decommission cancelled".into());
            }

            // ---------------------------------------------------------------- colonisation
            Event::ColonisationConstructionDepot(d) => {
                // Only the station you're docked at says where a depot is: a snapshot is never pinned on wherever
                // you happen to be.
                let docked_at = self.location.station.as_ref().filter(|_| self.location.docked);
                self.colonisation.on_depot(d, ts, docked_at);
            }
            Event::ColonisationContribution(c) => {
                self.colonisation.on_contribution(c);
                let tons: i64 = c.contributions.iter().map(|x| x.amount).sum();
                self.feed(ts, "ColonisationContribution", format!("Delivered {tons} t to construction"));
            }
            Event::ColonisationSystemClaim(c) => self.colonisation.on_claim(c, ts),
            Event::ColonisationSystemClaimRelease(c) => self.colonisation.on_claim_release(c),
            Event::ColonisationBeaconDeployed(c) => self.colonisation.on_beacon(c, ts),

            // ---------------------------------------------------------------- community goals
            Event::CommunityGoal(c) => self.community_goals.on_reading(c, ts),
            Event::CommunityGoalJoin(e) => {
                let at = self.docked_names();
                self.community_goals.on_join(e, ts, at.as_ref().map(|(st, sy)| At { station: st, system: sy }));
                self.feed_in(ts, "CommunityGoalJoin", &format!("Signed up to {} in ", e.name), &e.system, "");
            }
            Event::CommunityGoalDiscard(e) => self.community_goals.on_discard(e, ts),
            Event::CommunityGoalReward(e) => {
                self.community_goals.on_reward(e, ts);
                let reward = e.reward.unwrap_or(0);
                self.money(ts, LedgerCategory::Missions, reward, format!("Community goal: {}", e.name));
                self.feed(ts, "CommunityGoalReward", format!("Community goal reward: {} Cr, {}", group_digits(reward), e.name));
            }

            Event::CommitCrime(c) => {
                let here = Here { system: &self.location.system, system_address: self.location.system_address, station_faction: None };
                self.bgs.on_crime(c, ts, &here);
            }
            Event::Statistics(s) => {
                let mut next = (**s).clone();
                // Figures the game stopped writing in 4.5 keep their last value rather than falling to zero.
                if let Some(prev) = &self.cmdr.statistics {
                    crate::career::carry_removed(prev, &mut next);
                }
                self.cmdr.statistics = Some(Arc::new(next));
                self.cmdr.statistics_at = ts;
            }
            Event::ReceiveText(_) | Event::Friends(_) => {}
            _ => {}
        }
        self.carrier.settle_pending(ts);
        self.squadron_carrier.settle_pending(ts);
        // Which ship what follows belongs to, and what the ships are called now.
        self.history.set_aboard(ts, self.aboard(), self.credited_ship());
        if matches!(event, Event::LoadGame(_) | Event::Loadout(_) | Event::ShipyardNew(_) | Event::ShipyardSwap(_) | Event::SetUserShipName(_) | Event::StoredShips(_) | Event::ShipRedeemed(_)) {
            self.name_ships();
        }
    }

    /// The commander's own ship they're in: None on foot, in a taxi or a dropship, or crewing another commander's ship.
    /// In its SRV or its fighter, the ship that carries them.
    pub fn aboard(&self) -> Option<u64> {
        let l = &self.location;
        if l.on_foot || l.riding() { None } else { self.fleet.current_ship_id }
    }

    /// The commander's own ship what they do counts for: the one they're in, or the one they stepped out of while
    /// they're on foot beside it (on its planet, or at the station it's docked at). None in a taxi or a dropship,
    /// crewing another commander's ship, or on foot somewhere else.
    pub fn credited_ship(&self) -> Option<u64> {
        if let Some(id) = self.aboard() {
            return Some(id);
        }
        let s = self.fleet.current()?;
        (self.ship_place(s) == ShipPlace::WithYou).then_some(s.id)
    }

    /// Writes down what each ship in the fleet is and is called, so a ship sold later keeps its name in the history.
    fn name_ships(&mut self) {
        for s in self.fleet.ships.values() {
            self.history.name_ship(s.id, &s.ship_type, &s.type_name, &s.name, &s.ident);
        }
    }

    /// The scan as Exploration can file it: under a system's address and the body's id. A scan that names no system
    /// (journals from before the game wrote it into each scan) belongs to the system the commander is in. None when it
    /// can't be filed: a scan without a body id (older journals still), or made where the journal gives the system no
    /// address either. Filed under address 0 and body 0, such scans piled up as one nameless system whose data
    /// stayed unsold for good.
    fn filed_scan<'a>(&self, s: &'a ev::Scan, line: &str) -> Option<Cow<'a, ev::Scan>> {
        if s.system_address != 0 {
            return Some(Cow::Borrowed(s));
        }
        if self.location.system_address == 0 || !line.contains("\"BodyID\"") {
            return None;
        }
        let mut here = s.clone();
        here.system_address = self.location.system_address;
        here.star_system = self.location.system.clone();
        Some(Cow::Owned(here))
    }

    fn on_scan(&mut self, s: &ev::Scan, ts: Timestamp, alerts: &mut Alerts) {
        // A nav beacon's data is someone else's scan.
        let new = s.scan_type != "NavBeaconDetail"
            && !self.exploration.systems.get(&s.system_address).and_then(|sys| sys.bodies.get(&s.body_id)).is_some_and(|b| b.has_scan && b.scan_type != "NavBeaconDetail");
        let (addr, id) = self.exploration.on_scan(s, ts);
        self.session.bodies_scanned += 1;
        let Some(sys) = self.exploration.systems.get(&addr) else { return };
        let Some(body) = sys.bodies.get(&id) else { return };
        if new && matches!(body.kind, BodyKind::Star | BodyKind::Planet) {
            self.history.deed(ts, Deed::Scan { first: body.first_discovery() });
        }
        // Notable by its kind, and worth at least Settings › Exploration › High-value body when mapped (the setting
        // says so; the alert used to count from a fixed 1 M Cr whatever it was set to).
        let kinds: Vec<Interest> = if body.has_scan { notable_kinds(body).collect() } else { Vec::new() };
        let kind = if kinds.contains(&Interest::GasGiantLife) {
            Some(Topic::LifeGiant)
        } else {
            (!kinds.is_empty()).then_some(Topic::NotableWorld)
        };
        let high = body.has_scan && is_high_value(body, alerts.high_value);
        // One body, one announcement: the game writes a body's scan again (a nav beacon's, the detailed scan after the
        // discovery scan's, a scan after mapping), and only what is newly notable is said again: its kind once known,
        // or its value once it reaches the setting. Kept in replays too, so a body heard about before isn't again.
        let was = self.announced.get(&(addr, id)).copied().unwrap_or_default();
        let news = (kind.is_some() && was.0.is_none()) || (high && !was.1);
        if kind.is_some() || high {
            self.announced.insert((addr, id), (kind.or(was.0), high || was.1));
        }
        if !alerts.enabled || !news {
            return;
        }
        let mut labels: Vec<&str> = kinds.iter().map(|t| t.label()).collect();
        if high {
            labels.push(Interest::HighValue.label());
        }
        {
            let short = body.short_name(&sys.name).to_string();
            let label = labels.join(", ");
            let value = body.value.mapped;
            let mut a = Alert::new(ts, AlertKind::Exploration, Priority::High, format!("{short}: {label}")).about(kind.unwrap_or(Topic::HighValue));
            if high {
                a = a.also(Topic::HighValue);
            }
            alerts.push(
                a
                    .detail(format!(
                        "Mapped value ~{} Cr{}",
                        compact_credits(value),
                        if body.first_discovery() { " · first discovery" } else { "" }
                    ))
                    .speak(format!("{label}. Worth about {} when mapped.", spoken_credits(value))),
            );
        }
    }

    fn on_body_signals(&mut self, b: &ev::BodySignals, dss: bool, ts: Timestamp, alerts: &mut Alerts) {
        // Filed as scans are (`filed_scan`): a line naming no system is the system the commander is in.
        let here;
        let b = if b.system_address == 0 && self.location.system_address != 0 {
            here = ev::BodySignals { system_address: self.location.system_address, ..b.clone() };
            &here
        } else {
            b
        };
        let bio = b.signals.iter().find(|s| s.kind.to_ascii_lowercase().contains("biological")).map(|s| s.count).unwrap_or(0);
        // The game writes a body's signals again whenever the commander comes near it (an approach, a login or stepping
        // out of a lift at a station in its orbit). A line that says nothing new is no news: said once, not at every visit.
        let known = self.exploration.systems.get(&b.system_address).and_then(|s| s.bodies.get(&b.body_id)).is_some_and(|body| {
            body.bio_signals == bio && if dss { !body.genus_symbols.is_empty() && b.genuses.iter().all(|g| body.genus_symbols.contains(&g.genus)) } else { true }
        });
        self.exploration.on_body_signals(b, dss, ts);
        if bio == 0 || known {
            return;
        }
        let short = b.body_name.strip_prefix(&self.location.system).map(str::trim).unwrap_or(&b.body_name).to_string();
        // What the prediction engine expects there (computed by exploration.on_body_signals).
        let populated = self.location.system_address == b.system_address && self.location.info.population > 0;
        let (likely, expected) = self
            .exploration
            .systems
            .get(&b.system_address)
            .and_then(|s| s.bodies.get(&b.body_id))
            .map(|body| {
                let bonus = nexus_data::bio_predict::first_logged_bonus_likely(body.was_footfalled, populated, None);
                let names: Vec<String> = body.likely_species().iter().take(3).map(|p| p.species.clone()).collect();
                (names, body.predicted_value(bonus))
            })
            .unwrap_or_default();
        if dss && !b.genuses.is_empty() {
            let genera: Vec<String> =
                b.genuses.iter().map(|g| g.genus_localised.clone().unwrap_or_else(|| g.genus.clone())).collect();
            self.feed(ts, "SAASignalsFound", format!("{short}: {}", genera.join(", ")));
            alerts.push_with(|| {
                Alert::new(ts, AlertKind::Exobiology, if expected >= 20_000_000 { Priority::High } else { Priority::Normal }, format!("{short}: {bio} biological")).about(Topic::BioGenera)
                    .detail(format!("{}{}", genera.join(", "), if expected > 0 { format!(" · ≈{} Cr", compact_credits(expected)) } else { String::new() }))
                    .speak(if expected > 0 { format!("{} genera mapped. Worth about {}.", genera.len(), spoken_credits(expected)) } else { format!("{} genera mapped.", genera.len()) })
            });
        } else {
            self.feed(ts, "FSSBodySignals", format!("{short}: {bio} biological signals"));
            alerts.push_with(|| {
                Alert::new(ts, AlertKind::Exobiology, if expected >= 20_000_000 { Priority::High } else { Priority::Normal }, format!("{short}: {bio} biological signals")).about(Topic::BioSignals)
                    .detail(if likely.is_empty() { String::new() } else { format!("Likely {} · ≈{} Cr", likely.join(", "), compact_credits(expected)) })
                    .speak(if expected > 0 { format!("{bio} biological signals on {}. Likely worth {}.", spoken_body(&short), spoken_credits(expected)) } else { format!("{bio} biological signals on {}", spoken_body(&short)) })
            });
        }
    }

    fn on_scan_organic(&mut self, o: &ev::ScanOrganic, ts: Timestamp, alerts: &mut Alerts) {
        let pos = self.status.as_ref().and_then(|s| s.lat_lon());
        let populated = self.location.system_address == o.system_address && self.location.info.population > 0;
        let (system, body_name, unfootfalled) = {
            let sys = self.exploration.systems.get(&o.system_address);
            let body = sys.and_then(|s| s.bodies.get(&o.body));
            (
                sys.map(|s| s.name.clone()).unwrap_or_else(|| self.location.system.clone()),
                body.map(|b| b.name.clone()).or_else(|| self.location.body.clone()).unwrap_or_default(),
                body.and_then(|b| b.was_footfalled),
            )
        };
        // First-logged bonus (5x): unpopulated system, nobody on the body at our first scan, and the latest
        // ScanOrganic.WasLogged not true. WasLogged false alone is no proof (checked against Vista Genomics sales).
        let bonus = nexus_data::bio_predict::first_logged_bonus_likely(unfootfalled, populated, o.was_logged);
        let outcome = self.exobio.on_scan_organic(o, ts, pos, &system, &body_name, bonus);
        let species = o.species_localised.clone().unwrap_or_else(|| o.species.clone());
        // mark on the body
        if let Some(body) = self.exploration.systems.get_mut(&o.system_address).and_then(|s| s.bodies.get_mut(&o.body)) {
            let genus = o.genus_localised.clone().unwrap_or_default();
            let entry = match body.organics.iter().position(|x| x.species_symbol == o.species) {
                Some(i) => &mut body.organics[i],
                None => {
                    body.organics.push(crate::exploration::OrganicSpecies {
                        genus,
                        genus_symbol: o.genus.clone(),
                        species: species.clone(),
                        variant: o.variant_localised.clone(),
                        species_symbol: o.species.clone(),
                        samples: 0,
                        analysed: false,
                        was_logged: o.was_logged,
                    });
                    body.organics.last_mut().expect("just pushed")
                }
            };
            if let Some(w) = o.was_logged {
                entry.was_logged = Some(w);
            }
            entry.samples = match o.scan_type.as_str() {
                "Log" => 1,
                "Sample" => 2,
                _ => 3,
            };
            entry.analysed = entry.samples >= 3;
        }
        match outcome {
            ScanOutcome::Started => {
                let range = self.exobio.current.as_ref().and_then(|c| c.colony_range_m);
                self.feed(ts, "ScanOrganic", format!("Sample 1/3: {species}"));
                alerts.push_with(|| {
                    let mut a = Alert::new(ts, AlertKind::Exobiology, Priority::Normal, format!("{species}: sample 1 of 3")).about(Topic::FirstSample);
                    if let Some(r) = range {
                        a = a.detail(format!("Move at least {r} m before the next sample")).speak(format!("Sample one logged. Move {r} metres."));
                    }
                    a
                });
            }
            ScanOutcome::Progress(n) => {
                self.feed(ts, "ScanOrganic", format!("Sample {n}/3: {species}"));
                alerts.push_with(|| Alert::new(ts, AlertKind::Exobiology, Priority::Low, format!("{species}: sample {n} of 3")).about(Topic::LaterSample));
            }
            ScanOutcome::Completed(rec) => {
                self.session.organics_analysed += 1;
                self.history.deed(ts, Deed::Organic { value: rec.expected_payout(), first: rec.bonus_expected });
                let payout = rec.expected_payout();
                self.feed(ts, "ScanOrganic", format!("Analysed {species}: ~{} Cr", compact_credits(payout)));
                alerts.push_with(|| {
                    Alert::new(ts, AlertKind::Exobiology, Priority::High, format!("Analysis complete: {species}")).about(Topic::Analysed)
                        .detail(format!(
                            "{} Cr{}",
                            group_digits(rec.value),
                            if rec.bonus_expected { format!(" (+ first-logged bonus → {})", compact_credits(payout)) } else { String::new() }
                        ))
                        .speak(format!("Analysis complete. {species}. {}", spoken_credits(payout)))
                });
            }
        }
    }

    /// Applies a companion file update.
    pub fn apply_companion(&mut self, c: &Companion, live: bool, alerts: &mut Alerts) {
        match c {
            Companion::Status(st) => {
                self.on_status(st, live, alerts);
                self.status = Some(st.clone());
                self.status_writes += 1;
            }
            Companion::Market(m, _) => self.market = Some(m.clone()),
            Companion::Outfitting(o, _) => self.outfitting = Some(o.clone()),
            Companion::Shipyard(s, _) => self.shipyard = Some(s.clone()),
            Companion::NavRoute(r, _) => {
                if r.route.is_empty() || r.event == "NavRouteClear" {
                    self.nav_route.clear();
                } else {
                    self.nav_route = r.route.clone();
                    // The route starts with the system it was plotted from: while still there, that's already behind.
                    if self.nav_route.first().is_some_and(|h| h.system_address == self.location.system_address) {
                        self.nav_route.remove(0);
                    }
                    if live {
                        if let Some(last) = r.route.last() {
                            self.course_set(r.timestamp, &last.star_system, alerts);
                        }
                        self.warn_while_charging(r.timestamp, alerts);
                    }
                }
            }
            Companion::ModulesInfo(m, _) => self.modules_info = Some(m.clone()),
            Companion::Cargo(cf, _) => {
                if let Some(inv) = &cf.cargo.inventory {
                    if cf.cargo.vessel == "SRV" {
                        self.inventory.srv_cargo.snapshot(inv, cf.timestamp);
                    } else if !self.location.riding() {
                        self.inventory.cargo.snapshot(inv, cf.timestamp);
                    }
                }
            }
            Companion::ShipLocker(f, _) => {
                if f.inventory.has_content() {
                    self.inventory.ship_locker.snapshot(&f.inventory, f.timestamp);
                }
            }
            Companion::Backpack(f, _) => {
                if f.inventory.has_content() {
                    self.inventory.backpack.snapshot(&f.inventory, f.timestamp);
                }
            }
            Companion::FCMaterials(f, _) => self.fc_materials = Some(f.clone()),
        }
    }

    fn on_status(&mut self, st: &Status, live: bool, alerts: &mut Alerts) {
        if !st.is_in_game() {
            return;
        }
        let prev_dest_addr = self.location.destination.as_ref().map(|d| d.system);
        self.location.on_status(st);
        // Single-hop FSD targets write no NavRouteClear when deselected or replaced by an in-system station/body:
        // Status.json › Destination reflects the live cockpit target instead.
        if self.nav_route.is_empty()
            && !self.location.hyperspace
            && !st.has(flags::FSD_JUMP | flags::FSD_CHARGING)
            && let Some(t) = self.location.fsd_target.as_ref()
        {
            let cleared = match st.destination.as_ref() {
                Some(d) if d.system != 0 => d.system != t.system_address || (d.system == self.location.system_address && d.body != 0),
                None => prev_dest_addr == Some(t.system_address) && t.system_address != 0,
                _ => false,
            };
            if cleared {
                self.location.fsd_target = None;
            }
        }
        // A planetary mining location targeted on the body you're at: a Rhino dropped from a hovering ship takes it.
        if let Some(d) = st.destination.as_ref() {
            let here = d.system == self.location.system_address && Some(d.body) == self.location.body_id;
            let mines = self.exploration.systems.get(&d.system).and_then(|s| s.bodies.get(&d.body)).is_some_and(|b| b.mining_locations > 0);
            let n = crate::mining::targeted_location(&d.name, mines).filter(|_| here);
            self.mining.on_target(n.map(|n| SiteKey { system_address: d.system, body_id: d.body, location: Some(n) }));
        }
        // Aboard a taxi, a dropship or another commander's ship the tank is that ship's: their own keeps what it had.
        let riding = self.location.riding();
        if let Some(f) = st.fuel.filter(|_| !riding) {
            self.fleet.fuel_main = f.main;
            self.fleet.fuel_reservoir = f.reservoir;
        }
        if let Some(b) = st.balance {
            self.cmdr.credits = b;
            self.history.credit_sample(st.timestamp, b);
        }
        if st.legal_state.is_some() {
            self.legal_state = st.legal_state.clone();
        }
        let prev = self.prev_flags;
        let rising = |flag: u32| st.flags & flag != 0 && prev & flag == 0;
        // The first status after start-up has no "previous" state, so don't fire edge alerts.
        if live {
            self.jump_status(st, prev != 0 && rising(flags::LOW_FUEL), alerts);
        }
        if live && prev != 0 {
            let ts = st.timestamp;
            if rising(flags::BEING_INTERDICTED) {
                alerts.push(Alert::new(ts, AlertKind::Combat, Priority::High, "Being interdicted").about(Topic::BeingInterdicted).speak("Interdiction attempt."));
            }
            if rising(flags::OVER_HEATING) {
                alerts.push(Alert::new(ts, AlertKind::Combat, Priority::Normal, "Overheating").about(Topic::Overheating));
            }
        }
        self.prev_flags = st.flags;
    }

    /// An arrival says where the commander is. Aboard their own ship (no taxi, no other commander's ship, not on
    /// foot), that's where the ship is too. A carrier the ship was left on takes it along when it jumps.
    fn ship_follows(&mut self, a: &ev::SystemArrival, carrier_jump: bool) {
        if carrier_jump
            && let Some(l) = self.fleet.left_at.as_mut()
            && l.market_id.is_some()
            && l.market_id == a.market_id
        {
            l.system = Some(a.star_system.clone());
        }
        if a.taxi != Some(true) && !self.location.crewing && a.on_foot != Some(true) {
            self.fleet.left_at = None;
        }
    }

    // ---------------------------------------------------------------- convenience queries

    /// Where `s`, one of the commander's ships, is as far as the journal tells. The ship they fly is where they are,
    /// unless they stepped out of it and are elsewhere now (an Apex taxi or a dropship, another commander's ship).
    pub fn ship_place(&self, s: &Ship) -> ShipPlace {
        // Docked on a carrier the commander or their squadron owns, which may have jumped since.
        let on_carrier = |mut l: ShipLocation| {
            if let Some(c) = [&self.carrier, &self.squadron_carrier].into_iter().find(|c| c.id.is_some() && c.id == l.market_id)
                && let Some(system) = &c.system
            {
                l.system = Some(system.clone());
            }
            l
        };
        let loc = &self.location;
        if self.fleet.current_ship_id == Some(s.id) {
            let away = loc.riding();
            // The same station: by its market id where both have one (a name can be written two ways), else by name.
            let same_station = |l: &ShipLocation| match (loc.station.as_ref(), l.market_id) {
                (Some(st), Some(id)) if st.market_id != 0 => st.market_id == id,
                (st, _) => st.map(|st| &st.name) == l.station.as_ref(),
            };
            return match &self.fleet.left_at {
                // On foot beside it, at the station or on the body where they stepped out.
                Some(l) if !away && l.system.as_deref() == Some(loc.system.as_str()) && (l.station.is_none() || same_station(l)) => {
                    ShipPlace::WithYou
                }
                Some(l) => ShipPlace::Left(on_carrier(l.clone())),
                None if away => ShipPlace::Away,
                None => ShipPlace::WithYou,
            };
        }
        if s.location.system.is_none() && s.location.station.is_none() {
            return ShipPlace::Unknown;
        }
        ShipPlace::Stored(on_carrier(s.location.clone()))
    }

    pub fn current_body_radius(&self) -> Option<f64> {
        self.status.as_ref().and_then(|s| s.planet_radius)
    }

    /// Where the commander is on the body right now (Status.json), with its radius; None away from a body, or when
    /// Status.json is about another body than the journal's.
    fn surface_fix(&self) -> Option<crate::mining::Fix> {
        let st = self.status.as_ref()?;
        let (lat, lon) = st.lat_lon()?;
        let radius_m = st.planet_radius.filter(|r| *r > 0.0)?;
        if let (Some(a), Some(b)) = (&st.body_name, &self.location.body) && a != b {
            return None;
        }
        Some(crate::mining::Fix { lat, lon, radius_m })
    }

    /// Distance from the current position to `pos` (ly), if we know where we are.
    pub fn distance_to(&self, pos: [f64; 3]) -> Option<f64> {
        self.location.star_pos.map(|p| crate::location::distance(p, pos))
    }

    pub fn materials_by_category(&self) -> BTreeMap<MaterialCategory, i64> {
        [MaterialCategory::Raw, MaterialCategory::Manufactured, MaterialCategory::Encoded]
            .into_iter()
            .map(|c| (c, self.inventory.materials.total(c)))
            .collect()
    }
}

/// A squadron rank's name: the localised one, else the squadron's own (a default rank's is only the game's
/// placeholder, `$Squadron_DefaultRankName_Rank4;`).
fn squadron_rank_name(name: Option<&str>, localised: Option<&str>) -> Option<String> {
    [localised, name].into_iter().flatten().map(str::trim).find(|n| !n.is_empty() && !n.starts_with('$')).map(str::to_string)
}

fn spoken_credits(v: i64) -> String {
    let a = v as f64;
    if a >= 1e9 {
        format!("{:.1} billion credits", a / 1e9)
    } else if a >= 1e6 {
        format!("{:.1} million credits", a / 1e6)
    } else if a >= 1e3 {
        format!("{:.0} thousand credits", a / 1e3)
    } else {
        format!("{v} credits")
    }
}

fn spoken_body(short: &str) -> String {
    // "A 4 b" -> "A 4 b" read letter by letter is fine for TTS; keep as is.
    short.to_string()
}

/// The mode a `GameModeChange` line names ("MainGame", "Operation", ...), or "" when it names none that reads: then it is
/// no mode known to be the main game. The key is matched in any case (4.4.1.0 fixed a field name in this event).
fn game_mode_named(line: &str) -> String {
    let v: serde_json::Value = serde_json::from_str(line).unwrap_or_default();
    v.as_object()
        .and_then(|o| o.iter().find(|(k, _)| k.eq_ignore_ascii_case("GameMode")))
        .and_then(|(_, m)| m.as_str())
        .map(|m| m.trim().to_string())
        .unwrap_or_default()
}

/// All commanders seen in the journals, plus which one is active. A commander who plays Legacy since its split from the
/// live galaxy has a second profile for it, under their key with [`crate::commander::LEGACY_KEY_SUFFIX`]: its own
/// credits, ships, lists and statistics, which the live profile never sees, nor it the live one's.
#[derive(Debug, Clone, Default)]
pub struct Model {
    pub commanders: BTreeMap<String, GameState>,
    pub active: Option<String>,
    pending_header: Option<ev::Fileheader>,
    /// The journal file being read is a Legacy session's, as its `Fileheader` said ([`is_legacy_session`]): its
    /// commander's lines go to their Legacy profile. Kept per file: a later part of the file goes on with it.
    legacy_file: bool,
    /// The game mode the last `GameModeChange` of the game session named ("MainGame", "Operation", ...; empty when it
    /// named none Elite Nexus could read), None when there was none since the game started. Kept for the journal, not
    /// per commander: a new game's `Fileheader` comes before its commander is known, and ends the mode, as `Shutdown`
    /// does. The uploads stop outside the main game, from the history too (an app started inside an Operation).
    pub game_mode: Option<String>,
    commander_ids: CommanderIds,
    pub events_applied: u64,
    pub last_event: Timestamp,
    /// How many game sessions (`LoadGame`) the journals have started, whoever's: a new one tells the app's commander
    /// switcher to go back to the commander in the game.
    pub sessions: u64,
    /// Rhino drops recorded on earlier runs ([`Mining::drops`]), set before the journal is read: every commander's
    /// state starts with them.
    pub mining_drops: BTreeMap<Timestamp, SiteKey>,
    /// How far each commander cleared their unsold exobiology list (by the key [`Model::commanders`] uses: the FID, or
    /// the name in journals that give none; a Legacy profile's has its own), set before the journal is read: each
    /// commander's state starts with theirs ([`ExoBio::cleared`]).
    pub exobio_cleared: BTreeMap<String, Timestamp>,
    /// The community goals each commander said they have the reward of (by the same key), set before the journal is
    /// read: each commander's state starts with theirs ([`CommunityGoals::with_received`]).
    pub cg_received: BTreeMap<String, std::collections::BTreeSet<u64>>,
}

impl Model {
    /// Gives each commander the community goals they said they have the reward of, before the journal is read.
    pub fn with_cg_received(self, received: BTreeMap<String, std::collections::BTreeSet<u64>>) -> Model {
        Model { cg_received: received, ..self }
    }

    /// `cmdr` has the reward of goal `id` (Community goals › I have it): it is done at once, and kept for a commander's
    /// state made later.
    pub fn cg_mark_received(&mut self, cmdr: &str, id: u64) {
        let ids = self.cg_received.entry(cmdr.to_string()).or_default();
        ids.insert(id);
        let ids = ids.clone();
        if let Some(gs) = self.commanders.get_mut(cmdr) {
            gs.community_goals.set_received(ids);
        }
    }

    /// A model that gives every commander the Rhino drops recorded on earlier runs.
    pub fn with_mining_drops(drops: BTreeMap<Timestamp, SiteKey>) -> Model {
        Model { mining_drops: drops, ..Default::default() }
    }

    /// Gives each commander how far they cleared their unsold exobiology list, before the journal is read.
    pub fn with_exobio_cleared(self, cleared: BTreeMap<String, Timestamp>) -> Model {
        Model { exobio_cleared: cleared, ..self }
    }

    /// Supplies identities from all journals before replay, so name-only history goes into the
    /// same state as later FID-bearing events. The lookup never changes an event's actual FID.
    pub fn with_commander_ids(self, commander_ids: CommanderIds) -> Model {
        Model { commander_ids, ..self }
    }

    /// Clears `cmdr`'s unsold exobiology list up to `upto` (Exobiology › Clear list; [`ExoBio::clear`]) and keeps how
    /// far for a commander's state made later.
    pub fn clear_exobio_unsold(&mut self, cmdr: &str, upto: Timestamp) {
        if let Some(gs) = self.commanders.get_mut(cmdr) {
            gs.exobio.clear(upto);
        }
        let kept = self.exobio_cleared.entry(cmdr.to_string()).or_insert(upto);
        *kept = (*kept).max(upto);
    }

    pub fn active(&self) -> Option<&GameState> {
        self.active.as_ref().and_then(|k| self.commanders.get(k))
    }

    pub fn active_mut(&mut self) -> Option<&mut GameState> {
        self.active.as_ref().and_then(|k| self.commanders.get_mut(k))
    }

    /// The commanders worth listing and counting (the commander switcher, the found band, the uploads' owners), by
    /// key: those with a name who have played (a login, or time in the game), and the one the journal follows whatever
    /// they did. A name the journals only mention (a `NewCommander` or `Commander` line never followed by a game) isn't
    /// one; nor, once any of them has a FID, is a name from journals that give none ([`nexus_journal::fid_first`], the
    /// rule uploads use): a veteran's name from before December 2018 that never came back with a FID. The states
    /// themselves stay in [`Model::commanders`].
    pub fn listed(&self) -> Vec<(&String, &GameState)> {
        let active = self.active.as_ref();
        let named: Vec<(&String, &GameState)> = self
            .commanders
            .iter()
            .filter(|(k, g)| !g.cmdr.name.trim().is_empty() && (active == Some(*k) || !g.last_played().is_zero()))
            .collect();
        let mut out: Vec<(&String, &GameState)> = nexus_journal::fid_first(&named, |(_, g)| &g.cmdr.fid).into_iter().copied().collect();
        // The one the journal follows is always there, a FID or not.
        if let Some(&followed) = named.iter().find(|(k, _)| active == Some(*k))
            && !out.iter().any(|(k, _)| Some(*k) == active)
        {
            out.push(followed);
        }
        out
    }

    /// `key` is one of [`Model::listed`]'s.
    pub fn is_listed(&self, key: &str) -> bool {
        self.listed().iter().any(|(k, _)| *k == key)
    }

    fn switch_to(&mut self, fid: &str, name: &str, live: bool) {
        // Explicit identities always win. Use the historical lookup only for replay: a live
        // event without a FID must not acquire an identity from older journals for uploads.
        let base = if !fid.is_empty() {
            fid
        } else if !live {
            self.commander_ids.unique_fid(name).unwrap_or(name)
        } else {
            name
        };
        if base.is_empty() {
            return;
        }
        // A Legacy session's commander plays a galaxy of their own: their Legacy profile.
        let legacy = self.legacy_file;
        let key = profile_key(base, legacy);
        let drops = &self.mining_drops;
        let cleared = self.exobio_cleared.get(&key).copied();
        let received = &self.cg_received;
        let gs = self.commanders.entry(key.clone()).or_insert_with(|| GameState {
            cmdr: Commander { legacy, ..Default::default() },
            mining: Mining { drops: drops.clone(), ..Default::default() },
            exobio: ExoBio { cleared, ..Default::default() },
            community_goals: CommunityGoals::with_received(received.get(&key).cloned().unwrap_or_default()),
            ..Default::default()
        });
        if let Some(h) = self.pending_header.take() {
            gs.apply_header(&h);
        }
        // Another commander takes the journal: the one before stopped playing with their last line, Shutdown or not, so
        // their session doesn't run on while another commander's pages are shown.
        if let Some(prev) = self.active.as_ref().filter(|p| **p != key).and_then(|p| self.commanders.get_mut(p))
            && prev.session.active()
        {
            prev.session.end = Some(prev.last_played());
            prev.mining.end_session();
        }
        self.active = Some(key);
    }

    pub fn apply(&mut self, ctx: &EventCtx<'_>, event: &Event, alerts: &mut Alerts) {
        self.events_applied += 1;
        self.last_event = ctx.ts;
        match event {
            Event::Fileheader(h) => {
                self.legacy_file = is_legacy_session(h, ctx.ts);
                self.pending_header = Some((**h).clone());
                if h.part <= 1 {
                    self.game_mode = None;
                }
            }
            Event::Commander(c) | Event::NewCommander(c) => self.switch_to(&c.fid, &c.name, ctx.live),
            Event::LoadGame(l) => {
                self.switch_to(&l.fid, &l.commander, ctx.live);
                self.sessions += 1;
            }
            Event::Shutdown(_) => self.game_mode = None,
            // Not a typed event: nothing else reads it.
            _ if ctx.name == "GameModeChange" => self.game_mode = Some(game_mode_named(ctx.line)),
            _ => {}
        }
        let legacy_file = self.legacy_file;
        if let Some(gs) = self.active_mut() {
            // A file of the other galaxy than the profile still followed, before it names its commander: its lines are
            // nobody's yet, so a Legacy session's never reach the live profile (its version, its main menu), nor the
            // other way. Its first part's header still ends that profile's time in the game: a new game has started.
            if gs.cmdr.legacy != legacy_file {
                if let Event::Fileheader(h) = event
                    && h.part <= 1
                {
                    gs.history.logout();
                    gs.mining.end_session();
                }
                return;
            }
            gs.apply(ctx, event, alerts);
        }
    }

    pub fn apply_companion(&mut self, c: &Companion, live: bool, alerts: &mut Alerts) {
        let legacy_file = self.legacy_file;
        // The game of the other galaxy than the profile still followed, before its journal names the commander: its
        // Status.json (its balance), Cargo.json and the rest are nobody's yet, as its journal lines are.
        if let Some(gs) = self.active_mut().filter(|gs| gs.cmdr.legacy == legacy_file) {
            gs.apply_companion(c, live, alerts);
        }
    }
}

fn flight_call(event: &Event) -> Option<(Topic, &'static str)> {
    match event {
        Event::DockingRequested(_) => Some((Topic::DockingStatus, "Docking requested.")),
        Event::DockingCancelled(_) => Some((Topic::DockingStatus, "Docking cancelled.")),
        Event::DockingTimeout(_) => Some((Topic::DockingStatus, "Docking permission expired.")),
        Event::Docked(_) => Some((Topic::DockingStatus, "Docking complete.")),
        Event::Undocked(_) => Some((Topic::DockingStatus, "Undocked.")),
        Event::SupercruiseEntry(_) => Some((Topic::CruiseStatus, "Entering supercruise.")),
        Event::SupercruiseExit(_) => Some((Topic::CruiseStatus, "Leaving supercruise.")),
        Event::Touchdown(t) | Event::Liftoff(t) if t.on_station != Some(true)
            && t.on_planet != Some(false) && t.taxi != Some(true)
            && t.multicrew != Some(true) && t.player_controlled != Some(false) => {
            Some((Topic::LandingStatus, if matches!(event, Event::Touchdown(_)) { "Touchdown." } else { "Liftoff." }))
        }
        _ => None,
    }
}

#[cfg(test)]
mod flight_tests {
    use super::*;
    #[test]
    fn flight_announcements_exclude_recall_and_station_landings() {
        let mut t = nexus_journal::events::Landing::default();
        assert_eq!(flight_call(&Event::Touchdown(t.clone().into())), Some((Topic::LandingStatus, "Touchdown.")));
        t.player_controlled = Some(false);
        assert!(flight_call(&Event::Touchdown(t.clone().into())).is_none());
        t.player_controlled = Some(true);
        t.on_station = Some(true);
        assert!(flight_call(&Event::Liftoff(t.into())).is_none());
        assert_eq!(flight_call(&Event::DockingTimeout(Default::default())), Some((Topic::DockingStatus, "Docking permission expired.")));
    }
}
