//! The commander switcher: which commander the pages show, when the journals hold more than one.
//!
//! The model keeps one `GameState` per commander and follows the one the watched journal names (`Model::active`). That
//! stays as it is: live events, uploads, alerts, voice, the overlay and Ask follow the commander in the game. The
//! switcher only picks whose data the pages *show* ([`Switcher::shown`]). A pick isn't kept across starts, and it ends
//! by itself when a game session starts (a `LoadGame`, [`Model::sessions`]): the pages go back to the commander in the
//! game. While two copies of the game write journals at once, nothing ends a pick by itself, so the pages never flip
//! between them; without a pick they follow the journal the watcher follows.
//!
//! A commander who plays Legacy since its split from the live galaxy (November 2022) has a second profile for it
//! (`GameState::cmdr.legacy`): it's listed as "Name · Legacy", and counts as play, not as another commander.

use crate::theme::{corner, pal, role, size, Role, Weight};
use crate::widgets;
use egui::text::LayoutJob;
use egui::{Align2, Galley, Rect, Sense, Stroke, Ui, Vec2};
use std::sync::Arc;
use egui_phosphor::regular as icon;
use nexus_journal::Timestamp;
use nexus_model::{GameState, Model};

/// One commander in the switcher's list.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    /// The key `Model::commanders` uses: the FID, or the name in journals that give none (a Legacy profile's with its
    /// suffix).
    pub key: String,
    pub name: String,
    /// The commander's play in the Legacy galaxy, a profile of its own.
    pub legacy: bool,
    /// The ship they flew last, as the Fleet page names it.
    pub ship: String,
    /// Their last journal line.
    pub last_played: Timestamp,
    /// In the game now: the commander the journal follows, while the game runs.
    pub playing: bool,
}

/// How a profile is named after "CMDR": the commander's name, with " · Legacy" for their Legacy profile.
pub fn label(gs: &GameState) -> String {
    named(&gs.cmdr.name, gs.cmdr.legacy)
}

fn named(name: &str, legacy: bool) -> String {
    if legacy { format!("{name} · Legacy") } else { name.to_string() }
}

#[derive(Default)]
pub struct Switcher {
    /// The commander picked in the list, as `Model::commanders` keys them; None: the one in the game.
    picked: Option<String>,
    /// `Model::sessions` when the pick was made (or last seen while two games ran): a later `LoadGame` ends the pick.
    sessions: u64,
    /// A second copy of the game is writing its own journal (`CoreStatus::other_game`).
    two_games: bool,
    /// The list is open.
    pub open: bool,
    /// The commander shown at the last [`Switcher::tick`], to tell the app when it changes.
    last_shown: Option<String>,
    /// Screenshot runs (`--tab cmdr-other`): show the first commander who isn't in the game, once the journals are read.
    shot_other: bool,
}

impl Switcher {
    /// `tab`: a screenshot run's `--tab`, whose comma-separated pieces may hold `cmdr-open` (the list open) and
    /// `cmdr-other` (the pages showing a commander who isn't in the game).
    pub fn new(tab: Option<&str>) -> Switcher {
        let has = |p: &str| tab.is_some_and(|t| t.split(',').any(|x| x == p));
        Switcher { open: has("cmdr-open"), shot_other: has("cmdr-other"), ..Default::default() }
    }

    /// Once a frame, before anything reads [`Switcher::shown`]. Ends a pick when a game session has started since (not
    /// while two games run), and returns true when the commander shown is another than at the last call (the app then
    /// lets go of what its pages kept for the one before).
    pub fn tick(&mut self, m: &Model, two_games: bool) -> bool {
        self.two_games = two_games;
        // A frame after the first commander is shown, as a click would: the pages let go of what they kept then.
        if self.shot_other
            && self.last_shown.is_some()
            && let Some(active) = &m.active
            && let Some((k, _)) = m.listed().into_iter().find(|(k, _)| *k != active)
        {
            self.picked = Some(k.clone());
            self.sessions = m.sessions;
            self.shot_other = false;
        }
        if two_games {
            // Two games: the journal followed may change hands, and the pages stay on the pick until the next one.
            self.sessions = m.sessions;
        } else if self.picked.is_some() && (m.sessions != self.sessions || self.picked == m.active) {
            self.picked = None;
        }
        // Only a commander the list holds can be shown (`Model::listed`): one gone from it goes back to the one in the game.
        if self.picked.as_ref().is_some_and(|k| !m.is_listed(k)) {
            self.picked = None;
        }
        let now = self.key(m).cloned();
        // The first commander found is no change: nothing was shown before.
        let changed = self.last_shown.is_some() && now != self.last_shown;
        if now.is_some() {
            self.last_shown = now;
        }
        changed
    }

    /// Shows `key`'s pages. The commander in the game ends a pick, unless two games run (then it holds, so the pages
    /// don't follow the watcher from one game's journal to the other's).
    pub fn pick(&mut self, m: &Model, key: String) {
        if m.active.as_ref() == Some(&key) && !self.two_games {
            self.picked = None;
        } else {
            self.picked = Some(key);
            self.sessions = m.sessions;
        }
    }

    /// Back to the commander in the game.
    pub fn back(&mut self) {
        self.picked = None;
    }

    /// The key of the commander the pages show: the one picked while the list holds them, else the one in the game.
    pub fn key<'a>(&'a self, m: &'a Model) -> Option<&'a String> {
        self.picked.as_ref().filter(|k| m.is_listed(k)).or(m.active.as_ref())
    }

    /// The commander the pages show.
    pub fn shown<'a>(&self, m: &'a Model) -> Option<&'a GameState> {
        self.key(m).and_then(|k| m.commanders.get(k))
    }

    /// The pages show a commander other than the one in the game (or who played last).
    pub fn other(&self, m: &Model) -> bool {
        self.key(m).is_some_and(|k| Some(k) != m.active.as_ref())
    }
}

/// The commander in the game, whoever's pages are shown (`shown` when the journals name nobody else): what follows the
/// game reads them, as HUD & cockpit does to know whether the game runs.
pub fn in_game<'a>(m: &'a Model, shown: &'a GameState) -> &'a GameState {
    m.active().unwrap_or(shown)
}

/// Every commander the list holds ([`Model::listed`]: who has played, the one in the game whatever they did): the one
/// the journal follows first, then whoever played last. `live`: the game is running, so the one the journal follows is
/// in it.
pub fn entries(m: &Model, live: bool) -> Vec<Entry> {
    let active = m.active.as_ref();
    let mut list: Vec<Entry> = m
        .listed()
        .into_iter()
        .map(|(k, g)| Entry {
            key: k.clone(),
            name: g.cmdr.name.clone(),
            legacy: g.cmdr.legacy,
            ship: g.fleet.current().map(|s| s.display_name()).unwrap_or_default(),
            last_played: g.last_played(),
            playing: live && active == Some(k),
        })
        .collect();
    list.sort_by(|a, b| (Some(&b.key) == active).cmp(&(Some(&a.key) == active)).then(b.last_played.0.cmp(&a.last_played.0)));
    list
}

/// How many commanders the switcher lists ([`Model::listed`]; a Legacy profile is one more): two or more show it.
pub fn count(m: &Model) -> usize {
    m.listed().len()
}

/// What the journals hold, as the found band and the sidebar's foot say it: "Your journals hold 3 commanders". Legacy
/// profiles are play, not commanders: a commander with one is counted once.
pub fn holds(m: &Model) -> String {
    let listed = m.listed();
    let people = listed.iter().map(|(k, _)| k.strip_suffix(nexus_model::commander::LEGACY_KEY_SUFFIX).unwrap_or(k)).collect::<std::collections::BTreeSet<_>>().len();
    match (listed.iter().any(|(_, g)| g.cmdr.legacy), people) {
        (false, 1) => "Your journals hold 1 commander".into(),
        (false, n) => format!("Your journals hold {n} commanders"),
        (true, 0 | 1) => "Your journals hold Legacy play too".into(),
        (true, n) => format!("Your journals hold {n} commanders, and Legacy play"),
    }
}

/// The journals hold Legacy play (a profile the found band explains).
fn has_legacy(m: &Model) -> bool {
    m.listed().iter().any(|(_, g)| g.cmdr.legacy)
}

/// "AB" for "Alpha Bravo".
pub fn initials(name: &str) -> String {
    name.split_whitespace().filter_map(|w| w.chars().next()).take(2).collect::<String>().to_uppercase()
}

/// "Played 3 Dec", with the year when it isn't this one's.
fn played(ts: Timestamp) -> String {
    if ts.is_zero() {
        return "Not played yet".into();
    }
    let year = ts.to_local_string("%Y") != Timestamp::now().to_local_string("%Y");
    format!("Played {}", ts.to_local_string(if year { "%-d %b %Y" } else { "%-d %b" }))
}

const SMALL: Role = Role { weight: Weight::Regular, ..role::LABEL };
/// The list's width: a little wider than the sidebar over its foot, so a ship's name fits, and as wide from the rail.
const WIDE_W: f32 = 280.0;
const RAIL_W: f32 = 280.0;

pub enum Choice {
    Pick(String),
    Dashboard,
}

/// The list, beside the foot (`foot`: its response) while it's open: above it in the full sidebar, at its right on the
/// rail. A click elsewhere or Escape closes it.
pub fn popup(foot: &egui::Response, open: &mut bool, wide: bool, list: &[Entry], shown: Option<&String>) -> Option<Choice> {
    let ctx = foot.ctx.clone();
    let frame = widgets::popover_frame(&ctx.style_of(egui::Theme::Dark));
    let width = if wide { WIDE_W } else { RAIL_W };
    let mut choice = None;
    egui::Popup::from_response(foot)
        .id(egui::Id::new("cmdr-switcher"))
        .open_bool(open)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .align(if wide { egui::RectAlign::TOP_START } else { egui::RectAlign::RIGHT_END })
        .gap(8.0)
        .width(width)
        .frame(frame)
        .show(|ui| {
            ui.set_width(width - 32.0);
            ui.label(role::PANEL_TITLE.text("Commanders"));
            ui.add(egui::Label::new(role::SECONDARY.paragraph("Whose pages to show")).wrap());
            ui.add_space(6.0);
            ui.spacing_mut().item_spacing.y = 2.0;
            for e in list {
                if row(ui, e, shown == Some(&e.key)) {
                    choice = Some(Choice::Pick(e.key.clone()));
                }
            }
            ui.add_space(4.0);
            let r = ui.available_rect_before_wrap();
            ui.painter().hline(r.x_range(), r.top(), Stroke::new(1.0, pal::SEPARATOR));
            ui.add_space(6.0);
            if widgets::link(ui, "Open the Dashboard").clicked() {
                choice = Some(Choice::Dashboard);
            }
        });
    if choice.is_some() {
        *open = false;
    }
    choice
}

/// One commander: initials, name, in the game or when they last played, and their ship; a check on the one shown.
fn row(ui: &mut Ui, e: &Entry, shown: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 48.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, shown, format!("CMDR {}", named(&e.name, e.legacy))));
    let p = ui.painter();
    if shown {
        p.rect_filled(rect, corner::CONTROL, pal::CARD_HI);
    } else if resp.hovered() || resp.has_focus() {
        p.rect_filled(rect, corner::CONTROL, pal::CARD.lerp_to_gamma(pal::CARD_HI, 0.5));
    }
    let avatar = egui::pos2(rect.left() + 8.0 + 16.0, rect.center().y);
    p.circle_filled(avatar, 16.0, if shown { pal::CARD } else { pal::CARD_HI });
    p.text(avatar, Align2::CENTER_CENTER, initials(&e.name), role::LABEL.semibold().font(), pal::TEXT);
    let x = avatar.x + 16.0 + 10.0;
    let width = (rect.right() - if shown { 32.0 } else { 8.0 } - x).max(0.0);
    let one_line = |text: String, look: Role, width: f32| {
        let mut job = LayoutJob::single_section(text, look.format());
        job.wrap = egui::text::TextWrapping::truncate_at_width(width);
        p.layout_job(job)
    };
    let name = NameLine::new(p, &e.name, e.legacy, role::SECONDARY.semibold().with_color(pal::TEXT), width);
    let (dot, state) = if e.playing { (pal::GOOD, "In game".to_string()) } else { (pal::GRAY, played(e.last_played)) };
    let status = one_line(if e.ship.is_empty() { state } else { format!("{state} · {}", e.ship) }, SMALL, width - 12.0);
    let top = rect.center().y - (name.height() + status.size().y) / 2.0;
    let below = top + name.height();
    p.circle_filled(egui::pos2(x + 3.0, below + status.size().y / 2.0), 3.0, dot);
    name.paint(p, egui::pos2(x, top));
    p.galley(egui::pos2(x + 12.0, below), status, pal::DIM);
    if shown {
        p.text(egui::pos2(rect.right() - 16.0, rect.center().y), Align2::CENTER_CENTER, icon::CHECK, egui::FontId::proportional(size::BODY + 2.0), pal::ACCENT);
    }
    resp.on_hover_text(row_tip(e)).clicked()
}

/// "CMDR Name" on one line, cut with "…" to its width, and on a Legacy profile " · Legacy" after it, kept whole however
/// long the name: the list's rows and the sidebar's foot.
pub struct NameLine {
    name: Arc<Galley>,
    legacy: Option<Arc<Galley>>,
}

impl NameLine {
    pub fn new(p: &egui::Painter, name: &str, legacy: bool, look: Role, width: f32) -> NameLine {
        let legacy = legacy.then(|| p.layout_job(LayoutJob::single_section(" · Legacy".into(), look.format())));
        let mut job = LayoutJob::single_section(format!("CMDR {name}"), look.format());
        job.wrap = egui::text::TextWrapping::truncate_at_width((width - legacy.as_ref().map_or(0.0, |g| g.size().x)).max(0.0));
        NameLine { name: p.layout_job(job), legacy }
    }

    pub fn height(&self) -> f32 {
        self.name.size().y
    }

    pub fn paint(self, p: &egui::Painter, at: egui::Pos2) {
        let after = at + Vec2::new(self.name.size().x, 0.0);
        p.galley(at, self.name, pal::TEXT);
        if let Some(g) = self.legacy {
            p.galley(after, g, pal::TEXT);
        }
    }
}

/// A row's tooltip: in the game now, when they last played, or not yet (never the clock's zero, 1 January 1970).
fn row_tip(e: &Entry) -> String {
    if e.playing {
        "In the game now".into()
    } else if e.last_played.is_zero() {
        "Not played yet".into()
    } else {
        format!("Last played {}", e.last_played.to_local_string("%A %-d %B %Y, %H:%M"))
    }
}

/// What the foot adds with two or more commanders: an up-and-down caret at its right in the full sidebar, the number of
/// commanders on the avatar's corner on the rail, and a ring in `ACCENT` round the avatar while the pages show a
/// commander who isn't in the game.
pub fn foot_marks(ui: &Ui, row: Rect, avatar: egui::Pos2, wide: bool, count: usize, other: bool) {
    let p = ui.painter();
    if other {
        p.circle_stroke(avatar, 17.5, Stroke::new(2.0, pal::ACCENT));
    }
    if wide {
        p.text(egui::pos2(row.right() - 14.0, avatar.y), Align2::CENTER_CENTER, icon::CARET_UP_DOWN, egui::FontId::proportional(16.0), pal::DIM);
    } else {
        let badge = avatar + Vec2::new(14.0, -13.0);
        p.circle_filled(badge, 10.0, pal::SIDEBAR);
        p.circle_filled(badge, 8.5, pal::CARD_HI);
        p.text(badge, Align2::CENTER_CENTER, count.to_string(), role::LABEL.semibold().font(), pal::TEXT);
    }
}

/// Above the page while it shows a commander who isn't the one in the game: whose data this is, who the game's things
/// follow, and the way back. It stays while that holds (a state, not news). Returns true on Back.
pub fn banner(ui: &mut Ui, shown: &str, playing: &str, live: bool) -> bool {
    let title = format!("These pages show CMDR {shown}.");
    let detail = if live {
        format!("CMDR {playing} is in the game: alerts, voice, the overlay, Ask and uploads stay with them.")
    } else {
        format!("CMDR {playing} played last: alerts, voice, the overlay, Ask and uploads follow the commander in the game.")
    };
    let mut back = false;
    widgets::banner_with(ui, widgets::Tone::Info, &title, &detail, |ui| {
        back = widgets::button(ui, &format!("Back to CMDR {playing}")).clicked();
    });
    back
}

/// The first time the journals hold two commanders or more: where to switch, once, closed for good. Legacy play has its
/// own band (closed on its own), which says why it's apart and that it isn't uploaded.
pub fn found_banner(ui: &mut Ui, m: &Model) {
    let switch = "Click the commander at the foot of the sidebar to see another one's pages. Alerts, voice, the overlay, Ask and uploads stay with the commander in the game.";
    if has_legacy(m) {
        let detail = format!("Legacy (Horizons 3.8) has been a galaxy of its own since November 2022, so play there has pages of its own, marked Legacy after the commander's name, with its own credits, ships, lists and statistics. None of it is uploaded to EDSM, Inara or EDAstro. {switch}");
        widgets::info_banner(ui, "cmdr.found.legacy", &format!("{}.", holds(m)), &detail, crate::theme::space::S12);
    } else {
        widgets::info_banner(ui, "cmdr.found", &format!("{}.", holds(m)), switch, crate::theme::space::S12);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nexus_journal::{raw::parse_event_lenient, EventCtx};
    use nexus_model::Alerts;

    /// Applies journal lines (without their timestamp and braces) to the model, live or as history.
    fn feed(m: &mut Model, live: bool, lines: &[&str]) {
        let mut alerts = Alerts::disabled();
        for (i, l) in lines.iter().enumerate() {
            let ts = Timestamp(m.last_event.0.max(1_765_000_000) + 1 + i as i64);
            let line = format!("{{ \"timestamp\":\"{}\", {l} }}", ts.to_iso());
            let name = serde_json::from_str::<serde_json::Value>(&line).ok().and_then(|v| v["event"].as_str().map(String::from)).unwrap_or_default();
            let ev = parse_event_lenient(&name, &line).expect("a journal line");
            m.apply(&EventCtx { ts, name: &name, line: &line, live }, &ev, &mut alerts);
        }
    }

    fn session(m: &mut Model, live: bool, fid: &str, name: &str, ship: &str, system: &str) {
        let load = format!(r#""event":"LoadGame", "FID":"{fid}", "Commander":"{name}", "Horizons":true, "Odyssey":true, "Ship":"{ship}", "ShipID":1, "ShipName":"", "ShipIdent":"", "FuelLevel":8.0, "FuelCapacity":8.0, "GameMode":"Solo", "Credits":1000, "Loan":0"#);
        let at = format!(r#""event":"Location", "Docked":false, "StarSystem":"{system}", "SystemAddress":{}, "StarPos":[1.0,2.0,3.0], "Population":0"#, system.len());
        feed(m, live, &[r#""event":"Fileheader", "part":1, "gameversion":"4.2.3.0", "build":"r1""#, &format!(r#""event":"Commander", "FID":"{fid}", "Name":"{name}""#), &load, &at]);
    }

    /// Orion played first, then Vega: Vega is the one in the game, or who played last.
    fn two() -> Model {
        let mut m = Model::default();
        session(&mut m, false, "F1", "Orion Vale", "Krait_MkII", "Alpha");
        feed(&mut m, false, &[r#""event":"Shutdown""#]);
        session(&mut m, false, "F2", "Vega Thorne", "Type9", "Beta");
        m
    }

    fn name<'a>(s: &Switcher, m: &'a Model) -> &'a str {
        s.shown(m).map(|g| g.cmdr.name.as_str()).unwrap_or_default()
    }

    #[test]
    fn a_start_shows_the_commander_who_played_last() {
        let m = two();
        let mut s = Switcher::default();
        assert!(!s.tick(&m, false), "the first commander found is no change");
        assert_eq!(name(&s, &m), "Vega Thorne");
        assert!(!s.other(&m));
        let list = entries(&m, true);
        assert_eq!(list.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["Vega Thorne", "Orion Vale"]);
        assert!(list[0].playing && !list[1].playing);
        assert_eq!(list[1].ship, "Krait Mk II");
    }

    #[test]
    fn switch_and_switch_back() {
        let m = two();
        let mut s = Switcher::default();
        s.tick(&m, false);
        s.pick(&m, "F1".into());
        assert!(s.tick(&m, false), "the pages change commander");
        assert_eq!(name(&s, &m), "Orion Vale");
        assert!(s.other(&m));
        assert!(!s.tick(&m, false), "and stay");
        s.pick(&m, "F2".into());
        assert!(s.tick(&m, false));
        assert!(!s.other(&m), "picking the one in the game is going back");
        s.pick(&m, "F1".into());
        s.tick(&m, false);
        s.back();
        s.tick(&m, false);
        assert_eq!(name(&s, &m), "Vega Thorne");
    }

    #[test]
    fn a_new_session_goes_back_to_the_commander_in_the_game() {
        let mut m = two();
        let mut s = Switcher::default();
        s.tick(&m, false);
        s.pick(&m, "F1".into());
        s.tick(&m, false);
        // Lines of the commander in the game don't end the look.
        feed(&mut m, true, &[r#""event":"FSDJump", "StarSystem":"Gamma", "SystemAddress":7, "StarPos":[4.0,5.0,6.0], "Population":0, "JumpDist":5.0, "FuelUsed":0.4, "FuelLevel":7.5"#]);
        s.tick(&m, false);
        assert_eq!(name(&s, &m), "Orion Vale");
        // The game is restarted as the other commander: the pages follow the game.
        session(&mut m, true, "F1", "Orion Vale", "Krait_MkII", "Alpha");
        s.tick(&m, false);
        assert_eq!(name(&s, &m), "Orion Vale");
        assert!(!s.other(&m), "Orion is in the game now");
        // Looking at Vega while Orion plays, then Vega's own new session arrives.
        s.pick(&m, "F2".into());
        s.tick(&m, false);
        assert!(s.other(&m));
        session(&mut m, true, "F2", "Vega Thorne", "Type9", "Beta");
        assert!(s.tick(&m, false) || !s.other(&m));
        assert_eq!(name(&s, &m), "Vega Thorne");
        assert!(!s.other(&m));
    }

    #[test]
    fn two_games_never_flip_the_pages() {
        let mut m = two();
        let mut s = Switcher::default();
        s.tick(&m, true);
        // Without a pick, the pages follow the journal the watcher follows.
        session(&mut m, true, "F1", "Orion Vale", "Krait_MkII", "Alpha");
        s.tick(&m, true);
        assert_eq!(name(&s, &m), "Orion Vale");
        // A pick holds, even of the commander the journal follows, whatever the watcher reads next.
        s.pick(&m, "F1".into());
        session(&mut m, true, "F2", "Vega Thorne", "Type9", "Beta");
        s.tick(&m, true);
        assert_eq!(name(&s, &m), "Orion Vale");
        session(&mut m, true, "F1", "Orion Vale", "Krait_MkII", "Alpha");
        session(&mut m, true, "F2", "Vega Thorne", "Type9", "Beta");
        s.tick(&m, true);
        assert_eq!(name(&s, &m), "Orion Vale");
        // The second game closes: sessions seen while two ran don't end the pick; the next one does.
        s.tick(&m, false);
        assert_eq!(name(&s, &m), "Orion Vale");
        session(&mut m, true, "F2", "Vega Thorne", "Type9", "Beta");
        s.tick(&m, false);
        assert_eq!(name(&s, &m), "Vega Thorne");
    }

    #[test]
    fn a_screenshots_pick_comes_a_frame_later_as_a_click_would() {
        let m = two();
        let mut s = Switcher::new(Some("journal,cmdr-other"));
        assert!(!s.tick(&m, false));
        assert_eq!(name(&s, &m), "Vega Thorne");
        assert!(s.tick(&m, false), "the pages change commander, and let go of what they kept");
        assert_eq!(name(&s, &m), "Orion Vale");
    }

    /// A Legacy (3.8 client) session of `fid`, after the split.
    fn legacy_session(m: &mut Model, fid: &str, name: &str) {
        let load = format!(r#""event":"LoadGame", "FID":"{fid}", "Commander":"{name}", "Horizons":true, "Ship":"SideWinder", "ShipID":1, "ShipName":"", "ShipIdent":"", "FuelLevel":2.0, "FuelCapacity":2.0, "GameMode":"Solo", "Credits":70, "Loan":0"#);
        feed(m, false, &[r#""event":"Fileheader", "part":1, "Odyssey":false, "gameversion":"3.8.0.407", "build":"r269000/r0 ""#, &format!(r#""event":"Commander", "FID":"{fid}", "Name":"{name}""#), &load]);
    }

    /// A commander who plays Legacy too: listed twice, the Legacy profile named so, and counted as one commander.
    #[test]
    fn legacy_play_is_listed_apart_and_counted_once() {
        let mut m = two();
        assert_eq!(holds(&m), "Your journals hold 2 commanders", "no Legacy, as ever");
        let mut solo = Model::default();
        session(&mut solo, false, "F1", "Orion Vale", "Krait_MkII", "Alpha");
        legacy_session(&mut solo, "F1", "Orion Vale");
        assert_eq!(count(&solo), 2, "the list shows");
        assert_eq!(holds(&solo), "Your journals hold Legacy play too");
        let list = entries(&solo, true);
        assert_eq!(list.iter().map(|e| (e.key.as_str(), e.legacy, e.playing)).collect::<Vec<_>>(), [("F1#legacy", true, true), ("F1", false, false)]);
        assert_eq!(solo.active().map(label).as_deref(), Some("Orion Vale · Legacy"));
        assert_eq!(label(&solo.commanders["F1"]), "Orion Vale");
        legacy_session(&mut m, "F1", "Orion Vale");
        assert_eq!(holds(&m), "Your journals hold 2 commanders, and Legacy play");
        assert_eq!(count(&m), 3);
    }

    /// A tester's report: one commander, yet the list held a second "Not played yet", last played on 1 January 1970. A
    /// name the journals only mention (a `NewCommander` or `Commander` line, no game loaded under it) isn't listed or
    /// counted, with a FID or without; nor, beside a commander with a FID, is a FID-less name from before December 2018
    /// that did play (the rule uploads use). Two who played are still two.
    #[test]
    fn only_commanders_who_played_are_listed() {
        let lists = |m: &Model| (count(m), entries(m, false).iter().map(|e| e.key.clone()).collect::<Vec<_>>(), holds(m));
        let one = || (1, vec!["F1".to_string()], "Your journals hold 1 commander".to_string());
        // Named in a line without a FID, then the commander plays.
        let mut m = Model::default();
        feed(&mut m, false, &[r#""event":"Commander", "Name":"AsmodeusBlack""#]);
        session(&mut m, false, "F1", "AsmoBlack", "Krait_MkII", "Alpha");
        assert_eq!(m.commanders.len(), 2, "the model keeps the state");
        assert_eq!(lists(&m), one());
        // A new commander with a FID of their own, never loaded.
        let mut m = Model::default();
        feed(&mut m, false, &[r#""event":"NewCommander", "FID":"F9", "Name":"AsmodeusBlack", "Package":"ImperialBundle""#]);
        session(&mut m, false, "F1", "AsmoBlack", "Krait_MkII", "Alpha");
        assert_eq!(lists(&m), one());
        // A veteran's name from before Frontier IDs, played then, beside the commander with a FID.
        let mut m = Model::default();
        feed(&mut m, false, &[r#""event":"LoadGame", "Commander":"Old Name", "Ship":"SideWinder", "ShipID":1, "GameMode":"Solo", "Credits":1000, "Loan":0"#]);
        session(&mut m, false, "F1", "AsmoBlack", "Krait_MkII", "Alpha");
        assert!(!m.commanders["Old Name"].last_played().is_zero(), "Old Name played");
        assert_eq!(lists(&m), one());
        // Journals with no FID at all keep their names.
        let mut m = Model::default();
        for name in ["Old Name", "Other Name"] {
            feed(&mut m, false, &[&format!(r#""event":"LoadGame", "Commander":"{name}", "Ship":"SideWinder", "ShipID":1, "GameMode":"Solo", "Credits":1000, "Loan":0"#)]);
        }
        assert_eq!(count(&m), 2);
        // Two who played.
        assert_eq!(count(&two()), 2);
        assert_eq!(entries(&two(), false).len(), 2);
    }

    /// The commander in the game is listed before their first login too, and their row says so plainly.
    #[test]
    fn the_one_in_the_game_is_listed_before_playing() {
        let mut m = Model::default();
        session(&mut m, false, "F1", "AsmoBlack", "Krait_MkII", "Alpha");
        feed(&mut m, false, &[r#""event":"Shutdown""#, r#""event":"NewCommander", "FID":"F9", "Name":"Fresh Start", "Package":"ImperialBundle""#]);
        let list = entries(&m, false);
        assert_eq!(list.iter().map(|e| e.key.as_str()).collect::<Vec<_>>(), ["F9", "F1"]);
        assert!(list[0].last_played.is_zero());
        assert_eq!(row_tip(&list[0]), "Not played yet", "never the clock's zero");
        assert!(row_tip(&list[1]).starts_with("Last played "), "{}", row_tip(&list[1]));
        assert_eq!(row_tip(&Entry { playing: true, ..list[0].clone() }), "In the game now");
    }

    /// A commander gone from the list can't be the one shown: a pick of them (a click, or a screenshot's) shows the
    /// commander in the game.
    #[test]
    fn a_commander_not_listed_is_never_shown() {
        let mut m = Model::default();
        feed(&mut m, false, &[r#""event":"NewCommander", "FID":"F9", "Name":"AsmodeusBlack", "Package":"ImperialBundle""#]);
        session(&mut m, false, "F1", "AsmoBlack", "Krait_MkII", "Alpha");
        let mut s = Switcher::new(Some("cmdr-other"));
        s.tick(&m, false);
        s.tick(&m, false);
        assert_eq!(s.key(&m).map(String::as_str), Some("F1"), "nobody else to show");
        s.pick(&m, "F9".into());
        s.tick(&m, false);
        assert_eq!(s.key(&m).map(String::as_str), Some("F1"));
        assert!(!s.other(&m));
    }

    #[test]
    fn one_commander_has_no_list_and_no_look() {
        let mut m = Model::default();
        session(&mut m, false, "F1", "Orion Vale", "Krait_MkII", "Alpha");
        let mut s = Switcher::new(Some("cmdr-other"));
        s.tick(&m, false);
        assert_eq!(entries(&m, true).len(), 1);
        assert!(!s.other(&m), "nobody else to show");
        assert_eq!(name(&s, &m), "Orion Vale");
    }

    #[test]
    fn whether_the_game_runs_comes_from_the_game() {
        // Orion closed the game; Vega is playing now, and Orion's pages are shown.
        let m = two();
        let mut s = Switcher::default();
        s.tick(&m, false);
        s.pick(&m, "F1".into());
        s.tick(&m, false);
        let shown = s.shown(&m).expect("Orion");
        assert!(shown.game_stopped(), "Orion's own journal ends with a Shutdown");
        let playing = in_game(&m, shown);
        assert_eq!(playing.cmdr.name, "Vega Thorne");
        assert!(!playing.game_stopped(), "HUD & cockpit see the game running");
    }

    #[test]
    fn community_goals_show_the_shown_one_and_alert_for_the_game() {
        use crate::pages::community_goals::{ending_alerts, sample_model, CgPrefs, CgUi};
        // A commander whose goal ends within the hour with cargo aboard; then another commander plays.
        let now = Timestamp::now();
        let (mut m, _) = sample_model("last", now);
        let goaler = m.active.clone().expect("the sample's commander");
        let said = |gs: &GameState| ending_alerts(gs, &CgPrefs::default(), now, &mut Default::default()).len();
        assert_eq!(said(m.active().unwrap()), 1, "the sample's goal is ending");
        session(&mut m, false, "F2", "Vega Thorne", "Type9", "Beta");
        let mut s = Switcher::default();
        s.tick(&m, false);
        s.pick(&m, goaler.clone());
        s.tick(&m, false);
        // The page reads the shown commander: their goal is there.
        let shown = s.shown(&m).expect("the goaler");
        assert!(!shown.community_goals.goals.is_empty(), "the page shows the shown commander's goals");
        // The alerts (and so voice and the overlay's alert) read the commander in the game, who has none.
        assert_eq!(said(in_game(&m, shown)), 0);
        assert!(CgUi::default().ending(&m, &CgPrefs::default()).is_empty(), "no alert for the commander only looked at");
    }

    #[test]
    fn each_commander_keeps_their_own_route() {
        use crate::pages::navigation::{NavUi, PlannedRoute};
        let route = |what: &str| PlannedRoute::new("Neutron", what.into(), String::new(), Vec::new());
        let mut nav = NavUi::default();
        nav.switch_commander(Some("F2"));
        nav.planned = Some(route("Vega's"));
        // Orion's pages: Navigation shows no route, and the game's things still follow Vega's.
        nav.switch_commander(Some("F1"));
        assert!(nav.planned.is_none());
        assert_eq!(nav.route_of(Some("F2")).map(|r| r.summary.as_str()), Some("Vega's"));
        // A route planned while Orion is shown is Orion's; the assistant's answer for the one in the game is Vega's.
        nav.planned = Some(route("Orion's"));
        nav.give_route(Some("F2"), route("Vega's, from Ask"));
        assert_eq!(nav.route_of(Some("F1")).map(|r| r.summary.as_str()), Some("Orion's"));
        assert_eq!(nav.route_of_mut(Some("F2")).map(|r| r.summary.as_str()), Some("Vega's, from Ask"));
        // Back to Vega: each has their own.
        nav.switch_commander(Some("F2"));
        assert_eq!(nav.planned.as_ref().map(|r| r.summary.as_str()), Some("Vega's, from Ask"));
        assert_eq!(nav.route_of(Some("F1")).map(|r| r.summary.as_str()), Some("Orion's"));
    }

    #[test]
    fn one_commanders_route_stays_put() {
        use crate::pages::navigation::{NavUi, PlannedRoute};
        let mut nav = NavUi::default();
        // Planned before the journals were read, then the one commander is found.
        nav.planned = Some(PlannedRoute::new("Neutron", "mine".into(), String::new(), Vec::new()));
        nav.switch_commander(None);
        nav.switch_commander(Some("F1"));
        assert_eq!(nav.route_of(Some("F1")).map(|r| r.summary.as_str()), Some("mine"));
        assert!(nav.planned.is_some());
    }

    #[test]
    fn a_commander_left_for_another_has_ended_their_session() {
        let mut m = Model::default();
        session(&mut m, false, "F1", "Orion Vale", "Krait_MkII", "Alpha");
        // No Shutdown: the game was closed some other way, and Vega played next.
        session(&mut m, false, "F2", "Vega Thorne", "Type9", "Beta");
        let orion = &m.commanders["F1"];
        assert!(!orion.session.active(), "Orion's session doesn't count up forever");
        // Ended with Orion's own last line, not with the first lines of Vega's journal.
        assert_eq!(orion.session.end, Some(orion.last_played()));
        assert!(orion.last_played() < m.commanders["F2"].cmdr.last_login);
        assert!(m.commanders["F2"].session.active());
    }
}
