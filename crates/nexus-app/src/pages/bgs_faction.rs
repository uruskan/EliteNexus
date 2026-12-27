//! BGS & Powerplay › Faction: one minor faction across every system it is in, read as a briefing. The top card says
//! in a sentence what changed and draws every system on one field; under it, each thing that needs the commander gets
//! a card of its own (a faction pushing in several systems at once is one card, not a row per system), beside where
//! the ship is, where to go first and how much of this is known at all. The table of every system closes the page.
//! Map, beside Briefing in the top card, shows the same systems where they are in space instead (`bgs_map.rs`), with
//! the same card for the selected system and the same table.
//!
//! What it shows comes from the galaxy database: the commander's own journal and, if they listen to it, EDDN. A system
//! nobody reported on a tick has no figure for that tick, and the page says "unknown", never "unchanged".

use crate::faction_watch::FactionWatch;
use crate::pages::bgs::{BgsPrefs, FactionView, Span};
use crate::pages::bgs_brief::{Brief, CLOSE, EXPANSION, LOW, MOVE, Push, RETREAT, Row, count, kind_word};
use crate::pages::bgs_field::{self as field, RIVAL, ago, signed};
use crate::pages::bgs_map as map;
use crate::pages::bgs_sample::{self as sample, Kind};
use crate::theme::{pal, role, space};
use crate::widgets;
use egui::{Align, Color32, Label, Layout, Pos2, Rect, Sense, Ui, Vec2};
use egui_extras::Column;
use egui_phosphor::regular as icon;
use nexus_galaxy::faction::{FactionConflict, tick_day};
use nexus_galaxy::{ConflictKind, ConflictStatus};
use nexus_journal::Timestamp;
use nexus_model::GameState;
use std::sync::Arc;

/// What the tab asks the app to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Plot a route to this system (Navigation).
    PlotTo(String),
}

/// Which systems the table lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Filter {
    #[default]
    All,
    Conflicts,
    Close,
    Moved,
    Unreported,
}

/// What the tab keeps while the app runs.
#[derive(Clone, Default)]
struct View {
    selected: Option<u64>,
    search: String,
    filter: Filter,
    /// The picker is open over a followed faction (Change).
    picking: bool,
    query: String,
    shot: Option<Shot>,
    /// The map's view (Map).
    map: map::MapState,
}

/// A screenshot run's sample: its own clock and ship, and a faction never saved.
#[derive(Clone)]
struct Shot {
    kind: Option<Kind>,
    load: bool,
    now: i64,
    here: &'static str,
    faction: Option<&'static str>,
    ticks: usize,
    span: Span,
    squadron: Option<&'static str>,
    /// Scrolled to this part of the page: 1 = the cards under the first, 2 = the table of every system.
    scroll: u8,
    /// As the map, and the rivals tracked for it.
    map: bool,
    rivals: &'static [&'static str],
}

impl View {
    /// A screenshot run's `scroll`: brings the cursor to the top of the view.
    fn scroll_here(&self, ui: &Ui, part: u8) {
        if self.shot.as_ref().is_some_and(|s| s.scroll == part) {
            ui.scroll_to_cursor(Some(Align::TOP));
        }
    }
}

impl View {
    fn id() -> egui::Id {
        egui::Id::new("bgs-faction-view")
    }
    fn load(ctx: &egui::Context) -> View {
        ctx.data(|d| d.get_temp::<View>(Self::id())).unwrap_or_default()
    }
    fn store(self, ctx: &egui::Context) {
        ctx.data_mut(|d| d.insert_temp(Self::id(), self));
    }
}

/// `--tab faction` (a screenshot run): the tab with a sample faction in 316 systems, as one tick after the last
/// visit (`faction-more`: scrolled to the cards under the first; `faction-table`: to the table of every system). `faction-since`: three ticks after it; `faction-7d`: over seven ticks; `faction-war`: with a system at war
/// selected; `faction-day1`: the day the faction was followed, nothing kept yet; `faction-small`: a faction in three
/// systems; `faction-first`: nothing followed, the squadron's faction offered. `faction-map`: the tab as its map,
/// two rivals tracked; `faction-map-war`: the map closed in on a system at war; `faction-map-day1`: the map on the
/// day the faction was followed; `faction-map-small`: the map of the faction in three systems. `faction-crowd`: a
/// faction in 178 systems a day or two after it was followed, history kept but no change known over one tick, eight
/// conflicts close together (`faction-crowd-7d`: over seven ticks, where some changes are known; `faction-map-crowd`:
/// its map). `faction-strip`: the 316 systems with one whose change isn't known selected, in the strip under the plot.
/// Returns whether `name` is one of them.
pub fn open_tab(ctx: &egui::Context, name: &str) -> bool {
    let big = Shot { kind: Some(Kind::Big), load: true, now: sample::NOW, here: "Novana", faction: Some("CHIMERA"), ticks: 1, span: Span::Look, squadron: None, scroll: 0, map: false, rivals: &[] };
    let mut view = View::default();
    let shot = match name {
        "faction" => big,
        "faction-since" => Shot { ticks: 3, ..big },
        "faction-more" => Shot { scroll: 1, ..big },
        "faction-table" => Shot { scroll: 2, ..big },
        "faction-7d" => Shot { span: Span::Seven, ..big },
        "faction-war" => {
            view.selected = sample::sample(Kind::Big).0.systems.iter().find(|s| s.name == "Shivis").map(|s| s.id64);
            big
        }
        "faction-strip" => {
            // A system whose change isn't known, selected: its dot is in the strip under the plot.
            view.selected = sample::sample(Kind::Big).0.systems.iter().find(|s| s.mine("CHIMERA").is_some_and(|f| f.change(1).is_none())).map(|s| s.id64);
            big
        }
        "faction-day1" => Shot { kind: Some(Kind::DayOne), ..big },
        "faction-small" => Shot { kind: Some(Kind::Small), here: "Aldera", faction: Some("Kestrel Concord"), ..big },
        "faction-first" => Shot { kind: None, load: false, faction: None, squadron: Some("CHIMERA"), ..big },
        "faction-map" => Shot { map: true, rivals: &["Caballeros de Sion", "CROSS Corp"], ..big },
        "faction-map-war" => {
            view.selected = sample::sample(Kind::Big).0.systems.iter().find(|s| s.name == "Shivis").map(|s| s.id64);
            view.map.pending = Some(map::Cmd::Focus);
            Shot { map: true, ..big }
        }
        "faction-map-day1" => Shot { kind: Some(Kind::DayOne), map: true, ..big },
        "faction-map-small" => Shot { kind: Some(Kind::Small), here: "Aldera", faction: Some("Kestrel Concord"), map: true, ..big },
        "faction-crowd" => Shot { kind: Some(Kind::Crowd), span: Span::One, ..big },
        "faction-crowd-7d" => Shot { kind: Some(Kind::Crowd), span: Span::Seven, ..big },
        "faction-map-crowd" => Shot { kind: Some(Kind::Crowd), span: Span::One, map: true, ..big },
        _ => return false,
    };
    view.shot = Some(shot);
    view.store(ctx);
    true
}

/// The squadron's faction, as the journal last named it.
fn squadron_faction(gs: &GameState) -> Option<String> {
    gs.squadron_faction().map(|f| f.name.clone())
}

/// What every card needs to know about this frame.
struct Cx<'a> {
    now: i64,
    /// The rows of the system the ship is in and of the one selected.
    here: Option<usize>,
    selected: Option<usize>,
    here_name: &'a str,
    since_look: bool,
    /// The tab shows its map: the cards beside it speak of the map, not of the field.
    map: bool,
    /// Where the ship is, is known: distances mean something.
    placed: bool,
    /// Systems the faction is known to be in only by name (an imported factions dump, no influence figures): not drawn.
    nameless: usize,
    /// Where the ship is, for the map.
    you: Option<[f64; 3]>,
    /// A one-click Spansh import is running for this faction.
    importing_spansh: bool,
}

pub fn show(
    ui: &mut Ui,
    gs: &GameState,
    st: &mut BgsPrefs,
    watch: &mut FactionWatch,
    spansh: &nexus_spansh::Spansh,
    rt: &tokio::runtime::Handle,
) -> Option<Action> {
    let ctx = ui.ctx().clone();
    let mut view = View::load(&ctx);
    let live = view.shot.is_none();
    // A screenshot run works on a copy of the choices: its sample faction is never saved.
    let mut scratch;
    let st: &mut BgsPrefs = match &mut view.shot {
        Some(shot) => {
            if let Some(kind) = shot.kind.filter(|_| shot.load) {
                watch.set_sample(Arc::new(sample::sample(kind).0));
                shot.load = false;
            }
            scratch = BgsPrefs { faction: shot.faction.map(str::to_string), span: shot.span, rivals: shot.rivals.iter().map(|r| (*r).to_string()).collect(), tick_hour_utc: 13, view: if shot.map { FactionView::Map } else { FactionView::Briefing }, map_rivals: true, ..st.clone() };
            &mut scratch
        }
        None => st,
    };
    let now = view.shot.as_ref().map_or_else(|| Timestamp::now().0, |s| s.now);
    let squadron = view.shot.as_ref().map_or_else(|| squadron_faction(gs), |s| s.squadron.map(str::to_string));

    let Some(mut faction) = st.faction.clone().filter(|_| !view.picking) else {
        picker(ui, st, &mut view, watch, squadron.as_deref(), now, (spansh, rt));
        view.store(&ctx);
        return None;
    };
    if live {
        watch.poll(&ctx, gs.location.star_pos);
        if let Some(done) = watch.take_spansh_done() {
            if done.imported == 0 {
                widgets::toast_refused(&ctx, format!("Spansh has no systems for {}", done.asked));
            } else {
                if done.faction != faction && done.faction.eq_ignore_ascii_case(&faction) {
                    faction.clone_from(&done.faction);
                    st.faction = Some(done.faction.clone());
                    watch.follow(st.faction.as_deref(), &st.rivals, st.tick_hour_utc);
                }
                let msg = if done.total > done.imported as u64 {
                    format!(
                        "Imported {} of {} systems from Spansh",
                        nexus_data::names::group_digits(done.imported as i64),
                        nexus_data::names::group_digits(done.total as i64)
                    )
                } else {
                    format!("Imported {} from Spansh", count(done.imported, "system"))
                };
                widgets::toast(&ctx, msg);
            }
        }
        if let Some(err) = watch.spansh_error() {
            widgets::banner(ui, widgets::Tone::Warn, "Couldn\u{2019}t import from Spansh", err);
            widgets::page_gap(ui);
        }
    }
    let Some(o) = watch.overview().cloned().filter(|o| o.faction.eq_ignore_ascii_case(&faction)) else {
        match watch.error() {
            // Opening isn't a failure: the database is on its way (about a minute on a cold disk).
            Some(e) if crate::market::db_opening() => widgets::empty(ui, icon::SCALES, &format!("Finding {faction}\u{2026}"), e),
            Some(e) => widgets::banner(ui, widgets::Tone::Danger, "The galaxy database couldn\u{2019}t be read", e),
            None if live && watch.importing_spansh() => widgets::empty(ui, icon::SCALES, &format!("Importing {faction} from Spansh\u{2026}"), "Fetching every system Spansh currently lists it in."),
            None if watch.loading() => widgets::empty(ui, icon::SCALES, &format!("Finding {faction}\u{2026}"), "Reading every system it is in from the galaxy database on this PC."),
            None => widgets::empty(ui, icon::SCALES, &format!("Waiting for {faction}"), "The galaxy database on this PC hasn\u{2019}t answered yet."),
        }
        widgets::page_gap(ui);
        if widgets::button(ui, "Follow another faction").clicked() {
            view.picking = true;
        }
        view.store(&ctx);
        return None;
    };

    // "Since you looked": this visit and the one before, and how many ticks lie between then and now.
    if live {
        visit(&ctx, st, now);
    }
    let looked = match &view.shot {
        Some(shot) => Some(shot.ticks),
        None => (st.looked > 0).then(|| (o.today - tick_day(st.looked, st.tick_hour_utc)).max(0) as usize),
    };
    let (ticks, since_look) = match st.span {
        Span::Look => match looked {
            Some(n) if n >= 1 => (n.min(26), true),
            _ => (1, false),
        },
        Span::One => (1, false),
        Span::Three => (3, false),
        Span::Seven => (7, false),
    };
    let b = Brief::new(&o, ticks, &st.rivals);
    if b.rows.is_empty() {
        let nameless = watch.without_figures().len();
        if nameless > 0 {
            let hint = format!("{} Import its current standings from Spansh in one click, or let them fill from your journal as you fly and from EDDN (Accounts & sync).", nameless_words(nameless));
            widgets::empty(ui, icon::SCALES, &format!("{faction} has no influence figures on this PC yet"), &hint);
        } else {
            widgets::empty(ui, icon::SCALES, &format!("{faction} isn\u{2019}t in any system this PC knows"), "Import every system Spansh currently lists it in, or let the galaxy database fill from your own journal as you fly and from EDDN (Accounts & sync).");
        }
        widgets::page_gap(ui);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = space::S8;
            if live && watch.importing_spansh() {
                widgets::busy_button(ui, "Importing from Spansh\u{2026}");
            } else if widgets::primary_button(ui, "Import from Spansh")
                .on_hover_text("Fetch every system Spansh currently lists this faction in; live EDDN and your journal keep them updated from there")
                .clicked()
                && live
            {
                watch.import_from_spansh(&ctx, &faction, spansh, rt);
            }
            if widgets::button(ui, "Follow another faction").clicked() {
                view.picking = true;
            }
        });
        view.store(&ctx);
        return None;
    }
    let here_name = view.shot.as_ref().map_or(gs.location.system.as_str(), |s| s.here).to_string();
    let here = b.rows.iter().position(|r| r.sys.name.eq_ignore_ascii_case(&here_name));
    let you = if view.shot.is_some() { here.and_then(|h| b.rows[h].sys.pos) } else { gs.location.star_pos };
    let cx = Cx {
        now,
        here,
        selected: view.selected.and_then(|id| b.rows.iter().position(|r| r.sys.id64 == id)),
        here_name: &here_name,
        since_look,
        map: st.view == FactionView::Map,
        placed: view.shot.is_some() || gs.location.star_pos.is_some(),
        nameless: watch.without_figures().len(),
        you,
        importing_spansh: live && watch.importing_spansh(),
    };
    let mut action = None;
    let mut import_spansh = false;
    if cx.map {
        map_page(ui, &b, st, &mut view, &cx, &mut action, &mut import_spansh);
        if import_spansh && live {
            watch.import_from_spansh(&ctx, &faction, spansh, rt);
        }
        view.store(&ctx);
        return action;
    }

    view.scroll_here(ui, 0);
    hero(ui, &b, st, &mut view, &cx, &mut import_spansh);
    if import_spansh && live {
        watch.import_from_spansh(&ctx, &faction, spansh, rt);
    }
    widgets::page_gap(ui);
    widgets::cards_weighted(ui, &[1.8, 1.0], &[520.0, 300.0], |c| {
        c.add(|ui| stories(ui, &b, st, &mut view, cx.now, &mut action));
        c.add(|ui| {
            system_card(ui, &b, st, &mut view, &cx, &mut action);
            if !b.go_first.is_empty() {
                widgets::page_gap(ui);
                go_first(ui, &b, &mut view, &cx, &mut action);
            }
        });
    });
    widgets::page_gap(ui);
    next_tick_card(ui, &b, &mut view);
    widgets::page_gap(ui);
    coverage(ui, &b, st, &cx);
    widgets::page_gap(ui);
    view.scroll_here(ui, 2);
    all_systems(ui, &b, &mut view, &cx);
    view.store(&ctx);
    action
}

/// Keeps the two moments "Since you looked" compares between. A visit is new when the tab wasn't shown for half an
/// hour (or the app has just started) and the last one began more than half an hour ago.
fn visit(ctx: &egui::Context, st: &mut BgsPrefs, now: i64) {
    const APART: i64 = 30 * 60;
    let key = egui::Id::new("bgs-faction-shown");
    let shown = ctx.data(|d| d.get_temp::<i64>(key));
    if shown.is_none_or(|t| now - t > APART) && now - st.looking > APART {
        st.looked = st.looking;
        st.looking = now;
    }
    ctx.data_mut(|d| d.insert_temp(key, now));
}

// ---------------------------------------------------------------------------------------------
// The top card

fn hero(ui: &mut Ui, b: &Brief, st: &mut BgsPrefs, view: &mut View, cx: &Cx, import_spansh: &mut bool) {
    widgets::card(ui, "", |ui| {
        let avail = ui.available_width();
        let wide = avail >= 880.0;
        let left_w = if wide { (avail * 0.40).clamp(380.0, 560.0) } else { avail };
        let origin = ui.cursor().min;
        let mut left = ui.new_child(egui::UiBuilder::new().id_salt("bgs-hero-words").max_rect(Rect::from_min_size(origin, Vec2::new(left_w, f32::INFINITY))).layout(Layout::top_down(Align::Min)));
        hero_words(&mut left, b, st, view, cx, import_spansh);
        let used = left.min_rect();
        let chart = if wide {
            // As tall as the words beside it, and in a very wide window taller: a chart 1,600 wide and 380 high is a
            // strip its dots line up in. A third of its width, up to half of what the window shows of the page.
            let tall = chart_height(avail - left_w - space::S32, ui.clip_rect().height());
            let r = Rect::from_min_max(Pos2::new(origin.x + left_w + space::S32, origin.y), Pos2::new(origin.x + avail, used.bottom().max(origin.y + tall)));
            ui.advance_cursor_after_rect(Rect::from_min_max(origin, r.max));
            r
        } else {
            ui.advance_cursor_after_rect(used);
            ui.add_space(space::S20);
            // Under the words in a narrow card: room for the plot and, on mixed days, the strip under it.
            ui.allocate_space(Vec2::new(avail, 400.0)).1
        };
        // Named whenever a name fits: where to go first and the conflicts (after the selected system and where you
        // are). Named where there is room: where the pushing faction rose, and the biggest moves.
        let mut named: Vec<usize> = b.go_first.iter().map(|s| s.row).collect();
        named.extend(b.conflicts.iter().copied());
        let pushing = b.pushes.first().map(|p| (p.faction, p.at.iter().map(|a| a.row).collect::<Vec<usize>>()));
        let mut more: Vec<usize> = pushing.as_ref().map(|(_, rows)| rows.iter().take(5).copied().collect()).unwrap_or_default();
        more.extend(b.rose.iter().take(2).copied());
        more.extend(b.fell.iter().take(2).copied());
        let marks = field::Marks { here: cx.here, selected: cx.selected, pushing, named, more, now: cx.now };
        if let Some(i) = field::field(ui, chart, b, &marks).clicked {
            let id = b.rows[i].sys.id64;
            view.selected = if view.selected == Some(id) { None } else { Some(id) };
        }
    });
}

/// The briefing chart's least height beside the words, from its width and the height the window shows of the page:
/// 380 pt, and for a chart wider than about 1,050 pt a third of its width, up to half the visible page.
fn chart_height(width: f32, page: f32) -> f32 {
    (width * 0.36).clamp(380.0, (page * 0.5).max(380.0))
}

fn hero_words(ui: &mut Ui, b: &Brief, st: &mut BgsPrefs, view: &mut View, cx: &Cx, import_spansh: &mut bool) {
    title_row(ui, b, st, view);
    ui.add_space(space::S12);
    ui.add(Label::new(role::HEADING.paragraph(b.headline(cx.since_look))).wrap());
    let still = b.still();
    if !still.is_empty() {
        ui.add_space(space::S8);
        ui.add(Label::new(role::SECONDARY.paragraph(still)).wrap());
    }
    ui.add_space(space::S24);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = space::S32;
        let wars = b.conflicts.iter().filter(|i| b.rows[**i].at_war()).count();
        let thin = b.close.iter().filter(|i| b.rows[**i].lead > 0.0).count();
        figure(ui, &b.rows.len().to_string(), "Systems", pal::TEXT, "");
        figure(ui, &b.led.to_string(), "You lead", pal::TEXT, "Systems where its influence is the highest");
        // The same count as the Conflicts card lists: running and declared, as each system's last report has them.
        let conflicts = b.conflicts.len();
        figure(ui, &conflicts.to_string(), if conflicts == 1 { "Conflict" } else { "Conflicts" }, if wars > 0 { pal::BAD_TEXT } else if conflicts > 0 { pal::WARN } else { pal::DIM }, &conflicts_tip(b, wars));
        figure(ui, &thin.to_string(), "Thin leads", if thin > 0 { pal::WARN } else { pal::DIM }, "Leads within five points of the strongest other faction");
    });
    ui.add_space(space::S24);
    if b.has_history {
        widgets::segmented(ui, &mut st.span, &[(Span::Look, "Since you looked"), (Span::One, "Last tick"), (Span::Three, "3 ticks"), (Span::Seven, "7 ticks")]);
    } else {
        ui.add(Label::new(role::SECONDARY.paragraph("Changes appear after the next tick: history is kept from the day you follow a faction.")).wrap());
    }
    ui.add_space(space::S16);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = space::S8;
        if widgets::primary_button(ui, "Copy as orders").on_hover_text("The briefing as plain text: where to go first and why, to paste where your squadron reads").clicked() {
            ui.ctx().copy_text(b.orders());
            widgets::toast(ui.ctx(), "Copied the orders");
        }
        spansh_import_button(ui, cx.importing_spansh, import_spansh);
        let mut drop = None;
        for r in &st.rivals {
            if widgets::chip(ui, &format!("{r}  {}", icon::X)).on_hover_text("A rival you track: its rise shows even in one system. Click to stop tracking it.").clicked() {
                drop = Some(r.clone());
            }
        }
        if let Some(r) = drop {
            st.rivals.retain(|x| *x != r);
        }
    });
    ui.add_space(space::S12);
    let source = if b.has_history {
        format!("From your journal, EDDN and Spansh, as far as this PC has heard. Kept: {}.", b.kept_words())
    } else {
        "From your journal, EDDN and Spansh, as far as this PC has heard. No system has two tick days kept yet.".to_string()
    };
    widgets::footnote(ui, &source);
}

fn spansh_import_button(ui: &mut Ui, importing: bool, clicked: &mut bool) {
    if importing {
        widgets::busy_button(ui, "Importing from Spansh\u{2026}");
    } else if widgets::button(ui, "Import from Spansh")
        .on_hover_text("Fetch every system Spansh currently lists this faction in, without overwriting newer reports already on this PC")
        .clicked()
    {
        *clicked = true;
    }
}

/// What the Conflicts figure counts: how many run and how many are only declared, and that each is as old as its
/// system's last report.
fn conflicts_tip(b: &Brief, wars: usize) -> String {
    let declared = b.conflicts.len() - wars;
    let old = b.conflicts.iter().filter(|i| !b.rows[**i].reported).count();
    let mut s = match (wars, declared) {
        (0, 0) => "No war, civil war or election is running or declared in any system\u{2019}s last report.".to_string(),
        (w, 0) => format!("Wars, civil wars and elections: {w} running, as each system\u{2019}s last report has it."),
        (0, d) => format!("Wars, civil wars and elections: {d} declared and not begun, as each system\u{2019}s last report has it."),
        (w, d) => format!("Wars, civil wars and elections: {w} running and {d} declared, as each system\u{2019}s last report has it."),
    };
    if old > 0 {
        s += &format!(" {old} of them {} from a report older than the last tick: the Conflicts card says how old.", if old == 1 { "is" } else { "are" });
    }
    s
}

/// One of the top card's figures: the number, and what it counts under it.
fn figure(ui: &mut Ui, value: &str, caption: &str, ink: Color32, tip: &str) {
    let r = ui
        .vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(role::PAGE_TITLE.tabular().with_color(ink).text(value));
            ui.label(role::LABEL.text(caption));
        })
        .response;
    if !tip.is_empty() {
        r.on_hover_text(tip);
    }
}

// ---------------------------------------------------------------------------------------------
// The left column: what needs you

fn stories(ui: &mut Ui, b: &Brief, st: &mut BgsPrefs, view: &mut View, now: i64, action: &mut Option<Action>) {
    let mut any = false;
    let gap = |ui: &mut Ui, any: &mut bool| {
        if *any {
            widgets::page_gap(ui);
        }
        *any = true;
    };
    for p in b.pushes.iter().take(3) {
        gap(ui, &mut any);
        push_card(ui, b, p, st, view);
    }
    if !b.conflicts.is_empty() {
        gap(ui, &mut any);
        conflicts_card(ui, b, view, now, action);
    }
    view.scroll_here(ui, 1);
    if !b.has_history {
        gap(ui, &mut any);
        widgets::panel(ui, "Changes start with the next tick", "", |_| {}, |ui| {
            ui.add(Label::new(role::BODY.paragraph(format!("From today Elite Nexus keeps one figure per tick for every system {} is in: from your own journal as you fly, and from EDDN if you listen to it (Accounts & sync).", b.faction))).wrap());
            ui.add_space(space::S8);
            ui.add(Label::new(role::SECONDARY.paragraph("Until a system has a report on two different ticks its change is unknown, and this page says so instead of showing 0. What stands above is today\u{2019}s standing, which needs no history.")).wrap());
        });
    } else if !b.fell.is_empty() || !b.rose.is_empty() {
        gap(ui, &mut any);
        movers_card(ui, b, view);
    }
    if !any {
        widgets::panel(ui, "Nothing needs you right now", "", |_| {}, |ui| {
            ui.add(Label::new(role::BODY.paragraph(format!("Over {} nothing moved {MOVE:.0} points or more where both ends were reported, no faction rose in several of your systems at once, and no conflict is running or declared.", b.span().to_lowercase()))).wrap());
            ui.add_space(space::S8);
            ui.add(Label::new(role::SECONDARY.paragraph("That covers only the systems with a report: the card above the table says how many those are.")).wrap());
        });
    }
}

/// A system's name as wide as it needs (cut when the cell is narrower) with its copy icon right after it. A click
/// on the name selects the system.
fn name_cell(ui: &mut Ui, r: &Row, view: &mut View, strong: bool) {
    let look = if strong { role::BODY.semibold() } else { role::BODY };
    let text_w = ui.painter().layout_no_wrap(r.sys.name.clone(), look.font(), pal::TEXT).size().x;
    let room = (ui.available_width() - 30.0).max(40.0);
    ui.spacing_mut().item_spacing.x = space::S4;
    let h = ui.available_height().clamp(20.0, 24.0);
    let resp = ui
        .allocate_ui_with_layout(Vec2::new(text_w.min(room) + 1.0, h), Layout::left_to_right(Align::Center), |ui| ui.add(Label::new(look.text(&r.sys.name)).truncate().sense(Sense::click())))
        .inner
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if resp.clicked() {
        view.selected = Some(r.sys.id64);
    }
    widgets::copy_icon(ui, &r.sys.name);
}

/// A figure in percent, tabular.
fn pct(v: f64) -> String {
    format!("{v:.1}%")
}

/// A change in its colour for the followed faction: a rise is good, a fall is bad, under half a point is neither.
fn change_ink(c: f64) -> Color32 {
    if c >= 0.5 {
        pal::GOOD
    } else if c <= -0.5 {
        pal::BAD_TEXT
    } else {
        pal::DIM
    }
}

fn push_card(ui: &mut Ui, b: &Brief, p: &Push, st: &mut BgsPrefs, view: &mut View) {
    let tracked = st.rivals.iter().any(|r| r.eq_ignore_ascii_case(p.faction));
    let title = if p.at.len() == 1 { format!("{} rose against you", p.faction) } else { format!("{} is pushing on you", p.faction) };
    let note = format!("It rose {MOVE:.0} points or more in {} of the {} you share, over {}.", p.at.len(), count(p.shared, "system"), b.span().to_lowercase());
    let mut toggle = false;
    widgets::panel(
        ui,
        &title,
        &note,
        |ui| {
            let (text, tip) = if tracked { ("Tracked", "You track this faction: its rise shows even in a single system. Click to stop.") } else { ("Track as a rival", "Show this faction\u{2019}s rise even when it is in a single system") };
            toggle = widgets::button(ui, text).on_hover_text(tip).clicked();
        },
        |ui| {
            let wide = ui.available_width() >= 600.0;
            // One scale for every row, from just under the lowest figure to just over the highest.
            let (lo, hi) = p.at.iter().fold((f64::MAX, f64::MIN), |(lo, hi), a| (lo.min(a.influence - a.gain).min(b.rows[a.row].mine), hi.max(a.influence).max(b.rows[a.row].mine)));
            let most = (((lo - 4.0) / 5.0).floor() * 5.0, ((hi + 4.0) / 5.0).ceil() * 5.0);
            widgets::table(ui, &format!("bgs-push-{}", p.faction), |t| {
                let mut t = t.vscroll(false).column(widgets::flex_column(170.0));
                if wide {
                    t = t.column(Column::exact(190.0));
                }
                t.column(Column::exact(104.0))
                    .column(Column::exact(104.0))
                    .column(Column::exact(70.0))
                    .header(28.0, |mut h| {
                        h.col(|ui| widgets::th(ui, "System"));
                        if wide {
                            h.col(field::track_key);
                        }
                        h.col(|ui| widgets::right(ui, |ui| widgets::th(ui, "Them")));
                        h.col(|ui| widgets::right(ui, |ui| widgets::th(ui, "You")));
                        h.col(|ui| widgets::right(ui, |ui| widgets::th(ui, "Your lead")));
                    })
                    .body(|mut body| {
                        for a in p.at.iter().take(10) {
                            let r = &b.rows[a.row];
                            body.row(40.0, |mut row| {
                                row.set_selected(view.selected == Some(r.sys.id64));
                                row.col(|ui| name_cell(ui, r, view, false));
                                if wide {
                                    row.col(|ui| {
                                        let w = ui.available_width();
                                        field::track(ui, Vec2::new(w, 24.0), most, Some(a.influence - a.gain), a.influence, r.mine).on_hover_text(format!("{} went from {} to {}; you stand at {}", p.faction, pct(a.influence - a.gain), pct(a.influence), pct(r.mine)));
                                    });
                                }
                                row.col(|ui| {
                                    widgets::right(ui, |ui| {
                                        ui.spacing_mut().item_spacing.x = space::S8;
                                        ui.label(role::SECONDARY.tabular().with_color(pal::BLUE_TEXT).text(signed(a.gain)));
                                        ui.label(role::BODY.tabular().text(pct(a.influence)));
                                    });
                                });
                                row.col(|ui| {
                                    widgets::right(ui, |ui| {
                                        ui.spacing_mut().item_spacing.x = space::S8;
                                        match r.change {
                                            Some(c) => ui.label(role::SECONDARY.tabular().with_color(change_ink(c)).text(signed(c))),
                                            None => ui.label(role::SECONDARY.text("?")).on_hover_text("No report at both ends of the period"),
                                        };
                                        ui.label(role::BODY.tabular().text(pct(r.mine)));
                                    });
                                });
                                row.col(|ui| lead_cell(ui, r));
                            });
                        }
                    });
            });
            if p.at.len() > 10 {
                ui.add_space(space::S8);
                widgets::footnote(ui, &format!("And {} more: the table of all systems lists them.", p.at.len() - 10));
            }
        },
    );
    if toggle {
        if tracked {
            st.rivals.retain(|r| !r.eq_ignore_ascii_case(p.faction));
        } else {
            st.rivals.push(p.faction.to_string());
        }
    }
}

/// The lead over the strongest other, right-aligned: red when behind, yellow when within the close band.
fn lead_cell(ui: &mut Ui, r: &Row) {
    let ink = if r.lead < 0.0 {
        pal::BAD_TEXT
    } else if r.lead < CLOSE {
        pal::WARN
    } else {
        pal::TEXT
    };
    widgets::td_num(ui, role::BODY.semibold().with_color(ink).text(signed(r.lead))).on_hover_text(if r.lead < 0.0 { format!("{:.1} points behind {}", r.lead.abs(), r.other) } else { format!("{:.1} points ahead of {}", r.lead, r.other) });
}

/// The days of a conflict in the order they went, as far as each tick's score was kept: true = won.
fn day_order(c: &FactionConflict) -> Vec<bool> {
    let mut seq = Vec::new();
    let mut prev = (0u32, 0u32);
    for e in c.won_history.iter().rev().flatten().chain(c.won.iter()) {
        seq.extend(std::iter::repeat_n(true, e.0.saturating_sub(prev.0) as usize));
        seq.extend(std::iter::repeat_n(false, e.1.saturating_sub(prev.1) as usize));
        prev = (prev.0.max(e.0), prev.1.max(e.1));
    }
    seq
}

fn conflicts_card(ui: &mut Ui, b: &Brief, view: &mut View, now: i64, action: &mut Option<Action>) {
    widgets::panel(ui, if b.conflicts.len() == 1 { "Conflict" } else { "Conflicts" }, "First to four days of seven. In a war only fighting counts; an election is won with missions, trade and data.", |_| {}, |ui| {
        for (n, &i) in b.conflicts.iter().enumerate() {
            if n > 0 {
                widgets::divider(ui);
            } else {
                ui.add_space(space::S4);
            }
            let r = &b.rows[i];
            let Some(c) = r.conflict else { continue };
            conflict(ui, r, c, view, now, action);
        }
    });
}

/// How old a conflict's report is, in the words its card shows: "reported 3 h ago", "reported 3 days ago".
fn reported_words(r: &Row, now: i64) -> String {
    format!("reported {}{}", ago(now - r.sys.updated_unix), if r.sys.own_report { " by your journal" } else { "" })
}

fn conflict(ui: &mut Ui, r: &Row, c: &FactionConflict, view: &mut View, now: i64, action: &mut Option<Action>) {
    let active = c.status == ConflictStatus::Active;
    let word = kind_word(c);
    ui.horizontal(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
            if let Some((mine, theirs)) = c.won.filter(|_| active) {
                ui.with_layout(Layout::top_down(Align::Max), |ui| {
                    ui.spacing_mut().item_spacing.y = space::S8;
                    ui.label(role::FIGURE.tabular().text(format!("{mine} \u{2013} {theirs}")));
                    field::days(ui, (mine, theirs), &day_order(c)).on_hover_text("A filled dot is a day you won, a ring a day you lost, in the order they went where this PC kept each tick; the small dots are days still to come.");
                    ui.label(role::LABEL.text("You \u{2013} them"));
                });
                ui.add_space(space::S16);
            }
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = space::S8;
                    let (text, ink) = match (active, c.kind) {
                        (false, _) => (format!("{word} declared"), pal::WARN),
                        (true, ConflictKind::Election) => (word.to_string(), pal::BLUE_TEXT),
                        (true, _) => (word.to_string(), pal::BAD_TEXT),
                    };
                    widgets::badge(ui, &text, ink);
                    widgets::system_name(ui, &r.sys.name, role::PANEL_TITLE);
                    if r.sys.distance_ly > 0.0 {
                        ui.label(role::SECONDARY.tabular().text(format!("{:.1} ly", r.sys.distance_ly)));
                    }
                    // How old this is: a conflict is what the system's last report said, and a faction in many
                    // systems has reports days old.
                    ui.label(role::SECONDARY.with_color(if r.reported { pal::DIM } else { pal::WARN }).text(format!("\u{00b7} {}", reported_words(r, now)))).on_hover_text(if r.reported { "Reported since the last tick" } else { "Not reported since the last tick: this is the conflict as that report had it. It may have moved on, or ended." });
                });
                ui.add_space(space::S8);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = space::S4;
                    ui.label(role::SECONDARY.text("Against"));
                    ui.label(role::BODY.semibold().text(&c.opponent));
                    ui.label(role::SECONDARY.tabular().text(format!("\u{00b7} both at {}", pct(r.mine))));
                });
                let line = match (active, c.won) {
                    (false, _) => "It starts with a coming tick. Until then influence still moves as usual.".to_string(),
                    (true, Some((a, t))) if a > t => format!("You lead. {} to win it.", days_more(4u32.saturating_sub(a))),
                    (true, Some((a, t))) if a < t => format!("You trail. They need {}.", days_more(4u32.saturating_sub(t))),
                    (true, Some(_)) => "Level. The next day won breaks it.".to_string(),
                    (true, None) => "Running. The days won aren\u{2019}t in the report this PC has: someone has to visit.".to_string(),
                };
                ui.add_space(space::S4);
                ui.add(Label::new(role::BODY.paragraph(line)).wrap());
                if !r.reported && active {
                    ui.add_space(space::S4);
                    ui.add(Label::new(role::SECONDARY.with_color(pal::WARN).paragraph("That is the score in the last report. A tick has passed since, so a day may have been decided that this PC hasn\u{2019}t heard of.")).wrap());
                }
                let stakes = match (c.my_stake.as_deref().filter(|s| !s.is_empty()), c.their_stake.as_deref().filter(|s| !s.is_empty())) {
                    (Some(m), Some(t)) => format!("At stake: you lose {m}, they lose {t}."),
                    (Some(m), None) => format!("At stake: you lose {m}."),
                    (None, Some(t)) => format!("At stake: they lose {t}."),
                    (None, None) => String::new(),
                };
                if !stakes.is_empty() {
                    ui.add_space(space::S4);
                    ui.add(Label::new(role::SECONDARY.paragraph(stakes)).wrap());
                }
                ui.add_space(space::S12);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = space::S8;
                    if widgets::button(ui, "Plot route").clicked() {
                        *action = Some(Action::PlotTo(r.sys.name.clone()));
                    }
                    if widgets::ghost_button(ui, "Who else is there").clicked() {
                        view.selected = Some(r.sys.id64);
                    }
                });
            });
        });
    });
}

fn days_more(n: u32) -> String {
    match n {
        0 => "No more days".into(),
        1 => "One more day".into(),
        2 => "Two more days".into(),
        n => format!("{n} more days"),
    }
}

fn movers_card(ui: &mut Ui, b: &Brief, view: &mut View) {
    let note = format!("Moves of {MOVE:.0} points or more over {}, with the trend of the ticks kept.", b.span().to_lowercase());
    widgets::panel(ui, "Rose and fell", &note, |_| {}, |ui| {
        let two = ui.available_width() >= 560.0 && !b.fell.is_empty() && !b.rose.is_empty();
        let list = |ui: &mut Ui, title: &str, rows: &[usize], view: &mut View| {
            ui.label(role::CARD_TITLE.text(title));
            ui.add_space(space::S4);
            for (n, &i) in rows.iter().take(6).enumerate() {
                if n > 0 {
                    widgets::hairline(ui);
                }
                mover(ui, b, i, view);
            }
            if rows.len() > 6 {
                ui.add_space(space::S4);
                ui.label(role::SECONDARY.text(format!("And {} more in the table below.", rows.len() - 6)));
            }
        };
        if two {
            let w = (ui.available_width() - space::S32) / 2.0;
            let origin = ui.cursor().min;
            let mut bottom = origin.y;
            for (n, (title, rows)) in [("Fell, with nobody rising to match", &b.fell), ("Rose", &b.rose)].into_iter().enumerate() {
                let rect = Rect::from_min_size(Pos2::new(origin.x + n as f32 * (w + space::S32), origin.y), Vec2::new(w, f32::INFINITY));
                let mut col = ui.new_child(egui::UiBuilder::new().id_salt(("bgs-movers", n)).max_rect(rect).layout(Layout::top_down(Align::Min)));
                list(&mut col, title, rows, view);
                bottom = bottom.max(col.min_rect().bottom());
            }
            ui.advance_cursor_after_rect(Rect::from_min_max(origin, Pos2::new(origin.x + 2.0 * w + space::S32, bottom)));
        } else {
            if !b.fell.is_empty() {
                list(ui, "Fell, with nobody rising to match", &b.fell, view);
            }
            if !b.fell.is_empty() && !b.rose.is_empty() {
                ui.add_space(space::S16);
            }
            if !b.rose.is_empty() {
                list(ui, "Rose", &b.rose, view);
            }
        }
    });
}

/// One system that moved: its name, the trend, where it stands and by how much it moved.
fn mover(ui: &mut Ui, b: &Brief, i: usize, view: &mut View) {
    let r = &b.rows[i];
    let history: &[Option<f64>] = r.sys.mine(b.faction).map_or(&[], |f| f.history.as_slice());
    ui.horizontal(|ui| {
        ui.set_height(36.0);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = space::S8;
            let c = r.change.unwrap_or(0.0);
            ui.allocate_ui_with_layout(Vec2::new(44.0, 20.0), Layout::right_to_left(Align::Center), |ui| ui.label(role::BODY.semibold().tabular().with_color(change_ink(c)).text(signed(c))));
            ui.allocate_ui_with_layout(Vec2::new(52.0, 20.0), Layout::right_to_left(Align::Center), |ui| ui.label(role::BODY.tabular().text(pct(r.mine))));
            let shown = history.len().min(14);
            field::spark(ui, Vec2::new(72.0, 24.0), &history[..shown], pal::DIM).on_hover_text(format!("Its influence over the last {shown} ticks, oldest at the left; a gap is a tick nobody reported"));
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| name_cell(ui, r, view, false));
        });
    });
}

fn next_tick_card(ui: &mut Ui, b: &Brief, view: &mut View) {
    /// One rule: what it is about, the rule in a sentence, whether it is only a rule of thumb, and the systems it
    /// touches with a figure each.
    struct Rule {
        title: String,
        text: String,
        thumb: bool,
        rows: Vec<(usize, String)>,
    }
    const SHOWN: usize = 4;
    let more = |all: usize| if all > SHOWN { format!(" The {SHOWN} nearest the line are listed.") } else { String::new() };
    let mut rules: Vec<Rule> = Vec::new();
    let wars: Vec<usize> = b.conflicts.iter().copied().filter(|i| b.rows[*i].at_war()).collect();
    if !wars.is_empty() {
        rules.push(Rule {
            title: format!("A day is decided in {}", count(wars.len(), "conflict")),
            text: "The side that did more since the last tick takes the day. Influence is frozen for both sides until it ends.".into(),
            thumb: false,
            rows: wars.iter().take(SHOWN).map(|&i| (i, b.rows[i].conflict.and_then(|c| c.won).map_or(String::new(), |(a, t)| format!("{a}\u{2013}{t} now")))).collect(),
        });
    }
    let close: Vec<usize> = b.close.iter().copied().filter(|i| b.rows[*i].lead > 0.0).collect();
    if !close.is_empty() {
        rules.push(Rule {
            title: format!("{} within five points", if close.len() == 1 { "One lead is".to_string() } else { format!("{} leads are", close.len()) }),
            text: format!("A conflict starts when two factions meet in influence and either has something to lose.{}", more(close.len())),
            thumb: false,
            rows: close.iter().take(SHOWN).map(|&i| (i, format!("{} ahead", signed(b.rows[i].lead)))).collect(),
        });
    }
    if !b.low.is_empty() {
        rules.push(Rule {
            title: format!("{} at {LOW:.0}% or under", count(b.low.len(), "system")),
            text: format!("Under about {RETREAT}% a faction can be forced to retreat from a system that isn\u{2019}t its home.{}", more(b.low.len())),
            thumb: true,
            rows: b.low.iter().take(SHOWN).map(|&i| (i, pct(b.rows[i].mine))).collect(),
        });
    }
    if !b.high.is_empty() {
        rules.push(Rule {
            title: format!("{} at {EXPANSION:.0}% or over", count(b.high.len(), "system")),
            text: format!("From about {EXPANSION:.0}% a faction may expand into a system nearby.{}", more(b.high.len())),
            thumb: true,
            rows: b.high.iter().take(SHOWN).map(|&i| (i, pct(b.rows[i].mine))).collect(),
        });
    }
    widgets::panel(ui, "What the next tick can change", "Rules, not a forecast: nobody can know the next tick\u{2019}s figures.", |_| {}, |ui| {
        if rules.is_empty() {
            ui.label(role::SECONDARY.text("No conflict is running, no lead is within five points, and nothing stands near the retreat or the expansion line."));
            return;
        }
        ui.add_space(space::S4);
        let draw = |ui: &mut Ui, rule: &Rule, view: &mut View| {
            ui.add(Label::new(role::BODY.semibold().text(&rule.title)).wrap());
            ui.add_space(space::S4);
            let text = if rule.thumb { format!("{} A rule of thumb players go by, not a figure the game publishes.", rule.text) } else { rule.text.clone() };
            ui.add(Label::new(role::SECONDARY.paragraph(text)).wrap());
            ui.add_space(space::S8);
            for (n, (i, value)) in rule.rows.iter().enumerate() {
                if n > 0 {
                    widgets::hairline(ui);
                }
                ui.horizontal(|ui| {
                    ui.set_height(34.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(role::BODY.tabular().text(value));
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| name_cell(ui, &b.rows[*i], view, false));
                    });
                });
            }
        };
        // Side by side while each rule keeps a readable width; otherwise one under another.
        const GUTTER: f32 = space::S32;
        let avail = ui.available_width();
        let cols = (((avail + GUTTER) / (250.0 + GUTTER)).floor() as usize).clamp(1, rules.len());
        let w = (avail - GUTTER * (cols - 1) as f32) / cols as f32;
        for (r, line) in rules.chunks(cols).enumerate() {
            if r > 0 {
                widgets::divider(ui);
            }
            let origin = ui.cursor().min;
            let mut bottom = origin.y;
            for (n, rule) in line.iter().enumerate() {
                let rect = Rect::from_min_size(Pos2::new(origin.x + n as f32 * (w + GUTTER), origin.y), Vec2::new(w, f32::INFINITY));
                let mut col = ui.new_child(egui::UiBuilder::new().id_salt(("bgs-rule", r, n)).max_rect(rect).layout(Layout::top_down(Align::Min)));
                draw(&mut col, rule, view);
                bottom = bottom.max(col.min_rect().bottom());
            }
            for n in 1..line.len() {
                ui.painter().vline(origin.x + n as f32 * (w + GUTTER) - GUTTER / 2.0, origin.y..=bottom, egui::Stroke::new(1.0, pal::CARD_HI));
            }
            ui.advance_cursor_after_rect(Rect::from_min_max(origin, Pos2::new(origin.x + avail, bottom)));
        }
    });
}
// ---------------------------------------------------------------------------------------------
// The right column

/// The system the ship is in, or the one selected: every minor faction there.
fn system_card(ui: &mut Ui, b: &Brief, st: &mut BgsPrefs, view: &mut View, cx: &Cx, action: &mut Option<Action>) {
    let Some(i) = cx.selected.or(cx.here) else {
        widgets::card(ui, "Where you are", |ui| {
            if cx.here_name.is_empty() {
                ui.add(Label::new(role::BODY.paragraph("The game hasn\u{2019}t said where you are yet.")).wrap());
            } else {
                ui.label(role::HEADING.text(cx.here_name));
                ui.add_space(space::S4);
                ui.add(Label::new(role::SECONDARY.paragraph(format!("{} isn\u{2019}t in this system, as far as this PC knows. Click a {} or a row of the table to see a system here.", b.faction, if cx.map { "system on the map" } else { "dot on the field" }))).wrap());
            }
            if let Some(near) = b.rows.first() {
                ui.add_space(space::S12);
                ui.label(role::LABEL.text(if cx.placed { "Its nearest system" } else { "One of its systems" }));
                widgets::system_name(ui, &near.sys.name, role::PANEL_TITLE);
                ui.label(role::SECONDARY.tabular().text(distance_text(distance(near, cx))));
                ui.add_space(space::S8);
                if widgets::button(ui, "Plot route").clicked() {
                    *action = Some(Action::PlotTo(near.sys.name.clone()));
                }
            }
        });
        return;
    };
    let r = &b.rows[i];
    let picked = cx.selected.is_some();
    let mut close = false;
    widgets::card_with(
        ui,
        if picked { "Selected system" } else { "Where you are" },
        |ui| {
            if picked {
                close = widgets::icon_button(ui, icon::X, if cx.here.is_some() { "Back to where you are" } else { "Close" }).clicked();
            }
        },
        |ui| {
            widgets::system_name(ui, &r.sys.name, role::HEADING);
            ui.add_space(2.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = space::S8;
                if let Some(c) = r.conflict {
                    let active = c.status == ConflictStatus::Active;
                    widgets::badge(ui, &if active { kind_word(c).to_string() } else { format!("{} declared", kind_word(c)) }, if active { pal::BAD_TEXT } else { pal::WARN });
                }
                if cx.here == Some(i) && picked {
                    widgets::badge(ui, "You are here", pal::ACCENT);
                } else if r.sys.distance_ly > 0.0 {
                    ui.label(role::SECONDARY.tabular().text(format!("{:.1} ly", r.sys.distance_ly)));
                }
                let age = cx.now - r.sys.updated_unix;
                let who = if r.sys.own_report { "by your journal" } else { "by another commander" };
                ui.label(role::SECONDARY.with_color(if r.reported { pal::DIM } else { pal::WARN }).text(format!("Reported {} {who}", ago(age)))).on_hover_text(if r.reported { "Reported since the last tick" } else { "Not reported since the last tick: these are its last known figures" });
            });
            ui.add_space(space::S16);
            let mut toggle: Option<String> = None;
            for f in &r.sys.factions {
                let mine = f.name.eq_ignore_ascii_case(b.faction);
                let rival = st.rivals.iter().any(|x| x.eq_ignore_ascii_case(&f.name));
                let pushing = b.pushes.iter().any(|p| p.faction == f.name);
                let change = f.change(b.ticks);
                // The track button shows for a tracked rival, and for the row under the pointer.
                let hot = ui.rect_contains_pointer(Rect::from_min_size(ui.cursor().min, Vec2::new(ui.available_width(), 38.0)));
                ui.horizontal(|ui| {
                    ui.set_height(24.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = space::S8;
                        ui.allocate_ui_with_layout(Vec2::new(48.0, 20.0), Layout::right_to_left(Align::Center), |ui| ui.label(role::BODY.semibold().tabular().text(pct(f.influence))));
                        ui.allocate_ui_with_layout(Vec2::new(38.0, 20.0), Layout::right_to_left(Align::Center), |ui| match change {
                            Some(c) => ui.label(role::SECONDARY.tabular().with_color(if mine { change_ink(c) } else if c >= MOVE { pal::BLUE_TEXT } else { pal::DIM }).text(signed(c))),
                            None => ui.label(role::SECONDARY.text("")),
                        });
                        if !mine && (rival || hot) {
                            let (glyph, tip) = if rival { (icon::EYE, "A rival you track. Click to stop.") } else { (icon::PLUS_CIRCLE, "Track as a rival: its rise then shows even in one system") };
                            if widgets::icon_button(ui, glyph, tip).clicked() {
                                toggle = Some(f.name.clone());
                            }
                        }
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            ui.add(Label::new(if mine { role::BODY.semibold().with_color(pal::ACCENT).text(&f.name) } else { role::BODY.text(&f.name) }).truncate());
                        });
                    });
                });
                field::influence_bar(ui, f.influence, if mine { pal::ACCENT } else if pushing { RIVAL } else { pal::CONTROL });
                let states: Vec<&str> = f.active_states.iter().map(String::as_str).chain(f.pending_states.iter().map(String::as_str)).collect();
                if !states.is_empty() {
                    ui.add_space(2.0);
                    ui.label(role::LABEL.text(states.join(" \u{00b7} ")));
                }
                ui.add_space(space::S4);
            }
            if let Some(name) = toggle {
                if st.rivals.iter().any(|x| x.eq_ignore_ascii_case(&name)) {
                    st.rivals.retain(|x| !x.eq_ignore_ascii_case(&name));
                } else {
                    st.rivals.push(name);
                }
            }
            if cx.here != Some(i) {
                ui.add_space(space::S4);
                if widgets::button(ui, "Plot route").clicked() {
                    *action = Some(Action::PlotTo(r.sys.name.clone()));
                }
            }
        },
    );
    if close {
        view.selected = None;
    }
}

fn go_first(ui: &mut Ui, b: &Brief, view: &mut View, cx: &Cx, action: &mut Option<Action>) {
    widgets::card(ui, "Go first", |ui| {
        for (n, stop) in b.go_first.iter().enumerate() {
            let r = &b.rows[stop.row];
            if n > 0 {
                ui.add_space(space::S12);
                widgets::hairline(ui);
                ui.add_space(space::S12);
            }
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = space::S12;
                field::number(ui, n + 1);
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if cx.here == Some(stop.row) {
                                ui.label(role::SECONDARY.text("Here"));
                            } else if r.sys.distance_ly > 0.0 {
                                ui.label(role::SECONDARY.tabular().text(format!("{:.1} ly", r.sys.distance_ly)));
                            }
                            ui.with_layout(Layout::left_to_right(Align::Center), |ui| name_cell(ui, r, view, true));
                        });
                    });
                    ui.add(Label::new(role::SECONDARY.paragraph(&stop.why)).wrap());
                    if cx.here != Some(stop.row) {
                        ui.add_space(space::S4);
                        if widgets::link(ui, "Plot route").clicked() {
                            *action = Some(Action::PlotTo(r.sys.name.clone()));
                        }
                    }
                });
            });
        }
    });
}

/// The systems known only by name, from an imported factions dump that gives no influence figures.
fn nameless_words(n: usize) -> String {
    let systems = if n == 1 { "1 system is".to_string() } else { format!("{} systems are", nexus_data::names::group_digits(n as i64)) };
    format!("{systems} known only by name, from an imported factions dump with no influence figures.")
}

/// How much of the page is known: the systems reported since the tick, earlier this week and longer ago, the tick
/// hour, and where the figures come from. One band across the page, above the table it qualifies.
fn coverage(ui: &mut Ui, b: &Brief, st: &mut BgsPrefs, cx: &Cx) {
    let n = b.rows.len();
    let own = b.rows.iter().filter(|r| r.reported && r.sys.own_report).count();
    let week = b.rows.iter().filter(|r| !r.reported && cx.now - r.sys.updated_unix <= 7 * 86_400).count();
    let older = n - b.reported - week;
    let parts = [(pal::data::HEAT[4], "Since the tick", b.reported), (pal::data::HEAT[2], "Earlier this week", week), (pal::CONTROL, "Older than a week", older)];
    let figure = |ui: &mut Ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = space::S8;
            ui.label(role::HEADING.tabular().text(format!("{} of {n}", b.reported)));
            ui.label(role::SECONDARY.text("reported since the tick"));
        });
        ui.add_space(space::S4);
        ui.add(Label::new(role::SECONDARY.paragraph(format!("{own} of them by your own journal, the rest by other commanders."))).wrap());
    };
    let bar = |ui: &mut Ui| {
        ui.add_space(space::S8);
        field::share(ui, &parts.map(|(c, _, v)| (v as f64, c)), 8.0);
        ui.add_space(space::S8);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = space::S8;
            for (c, text, v) in parts {
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                ui.painter().rect_filled(rect, crate::theme::corner::CHIP, c);
                ui.label(role::SECONDARY.text(text));
                ui.label(role::BODY.semibold().tabular().text(v.to_string()));
                ui.add_space(space::S12);
            }
        });
        ui.add_space(space::S4);
        ui.add(Label::new(role::SECONDARY.paragraph("A system without a report shows its last known figures, and its change counts as unknown.")).wrap());
        if cx.nameless > 0 {
            ui.add_space(space::S4);
            ui.add(Label::new(role::SECONDARY.paragraph(format!("{} They aren\u{2019}t counted or shown here.", nameless_words(cx.nameless)))).wrap());
        }
    };
    let tick = |ui: &mut Ui, st: &mut BgsPrefs| {
        ui.label(role::LABEL.text("Tick at"));
        ui.add_space(space::S4);
        widgets::whole_field(ui, &mut st.tick_hour_utc, 0..=23, widgets::Steps::By(1.0), ":00 UTC").on_hover_text("The hour (UTC) your group sees the BGS tick. A tick day runs from this hour to the same hour the next day.");
    };
    widgets::card(ui, "How much of this is known", |ui| {
        let avail = ui.available_width();
        if avail >= 860.0 {
            const GUTTER: f32 = space::S32;
            let (a, c) = (300.0, 190.0);
            let widths = [a, avail - a - c - 2.0 * GUTTER, c];
            let origin = ui.cursor().min;
            let (mut x, mut bottom) = (origin.x, origin.y);
            for (n, w) in widths.into_iter().enumerate() {
                let mut col = ui.new_child(egui::UiBuilder::new().id_salt(("bgs-coverage", n)).max_rect(Rect::from_min_size(Pos2::new(x, origin.y), Vec2::new(w, f32::INFINITY))).layout(Layout::top_down(Align::Min)));
                match n {
                    0 => figure(&mut col),
                    1 => bar(&mut col),
                    _ => tick(&mut col, st),
                }
                bottom = bottom.max(col.min_rect().bottom());
                x += w + GUTTER;
            }
            ui.advance_cursor_after_rect(Rect::from_min_max(origin, Pos2::new(origin.x + avail, bottom)));
        } else {
            figure(ui);
            bar(ui);
            ui.add_space(space::S12);
            tick(ui, st);
        }
        ui.add_space(space::S12);
        let kept = b.kept_words();
        widgets::explain(
            ui,
            "bgs.faction.source",
            "Where these figures come from",
            &format!(
                "Every figure here is a report of the game\u{2019}s own numbers: from your journal when you arrive in a system, from other commanders through EDDN while Elite Nexus runs and listens to it (Accounts & sync), and on request from Spansh (**Import from Spansh**). Nothing is uploaded for this page.\n\n**Import from Spansh** fetches every system Spansh currently lists the faction in, with each faction\u{2019}s influence and states at Spansh\u{2019}s last report; newer or same-time reports already on this PC are kept. Spansh doesn\u{2019}t store war day scores or assets at stake, so conflicts from Spansh show who is fighting until a jump from your journal or EDDN adds the score.\n\nFrom the day you follow a faction, Elite Nexus keeps the last report of each tick day for every system the faction is in ({kept}). A tick nobody reported has no figure. A change is only shown where both ends of the period were reported.\n\nThe game doesn\u{2019}t say when its tick ran: the hour is yours to set, and a report that arrives just before the real tick is counted for the day it arrived in."
            ),
        );
    });
}
// ---------------------------------------------------------------------------------------------
// Every system

/// How far a system is from the ship: None when its place or the ship's isn't known (the database then says 0).
fn distance(r: &Row, cx: &Cx) -> Option<f64> {
    (cx.placed && r.sys.pos.is_some()).then_some(r.sys.distance_ly)
}

/// "12.3 ly", or a dash for a distance not known: never a made-up "0.0 ly".
fn distance_text(d: Option<f64>) -> String {
    d.map_or_else(|| "\u{2014}".to_string(), |d| format!("{d:.1} ly"))
}

fn all_systems(ui: &mut Ui, b: &Brief, view: &mut View, cx: &Cx) {
    const TABLE: &str = "bgs-faction-all";
    let mut sort = widgets::TableSort::load(ui, TABLE);
    let needle = view.search.trim().to_lowercase();
    let passes = |r: &Row| match view.filter {
        Filter::All => true,
        Filter::Conflicts => r.conflict.is_some(),
        Filter::Close => r.lead.abs() < CLOSE,
        Filter::Moved => r.change.is_some_and(|c| c.abs() >= MOVE) || r.other_change.is_some_and(|c| c >= MOVE),
        Filter::Unreported => !r.reported,
    };
    let rows: Vec<&Row> = b.rows.iter().filter(|r| passes(r) && (needle.is_empty() || r.sys.name.to_lowercase().contains(&needle) || r.sys.factions.iter().any(|f| f.name.to_lowercase().contains(&needle)))).collect();
    let order = sort.order(&rows, |a, b, col| match col {
        0 => widgets::cmp_text(&a.sys.name, &b.sys.name),
        1 => distance(a, cx).unwrap_or(f64::INFINITY).total_cmp(&distance(b, cx).unwrap_or(f64::INFINITY)),
        2 => a.mine.total_cmp(&b.mine),
        3 => widgets::cmp_opt(a.change, b.change),
        4 => a.lead.total_cmp(&b.lead),
        5 => widgets::cmp_text(a.other, b.other),
        6 => a.other_influence.total_cmp(&b.other_influence),
        _ => b.sys.updated_unix.cmp(&a.sys.updated_unix),
    });
    let title = if rows.len() == b.rows.len() { format!("All {}", count(b.rows.len(), "system")) } else { format!("{} of {}", rows.len(), count(b.rows.len(), "system")) };
    let mut search = std::mem::take(&mut view.search);
    let mut filter = view.filter;
    widgets::panel(
        ui,
        &title,
        "",
        |ui| {
            widgets::search_field(ui, &mut search, "System or faction", 220.0);
        },
        |ui| {
            let wide = ui.available_width() >= 900.0;
            ui.horizontal_wrapped(|ui| {
                widgets::segmented(ui, &mut filter, &[(Filter::All, "All"), (Filter::Conflicts, "Conflicts"), (Filter::Close, "Within 5"), (Filter::Moved, "Moved 3+"), (Filter::Unreported, "No report since the tick")]);
            });
            ui.add_space(space::S12);
            if rows.is_empty() {
                ui.add_space(space::S8);
                ui.label(role::SECONDARY.text("No system matches."));
                return;
            }
            let height = (order.len() as f32 * (38.0 + ui.spacing().item_spacing.y)).min(560.0);
            widgets::table(ui, TABLE, |t| {
                // Inside the page's own scroll area a table has no height to fill: it gets its rows' height, up to a screenful.
                let mut t = t.sense(Sense::click()).vscroll(true).min_scrolled_height(height).max_scroll_height(height).auto_shrink([false, false]).column(widgets::flex_column(190.0));
                if wide {
                    t = t.column(Column::exact(72.0));
                }
                t = t.column(Column::exact(70.0)).column(Column::exact(70.0)).column(Column::exact(70.0));
                if wide {
                    t = t.column(Column::exact(88.0)).column(widgets::flex_column(170.0)).column(Column::exact(70.0));
                }
                t.column(Column::exact(96.0))
                    .header(28.0, |mut h| {
                        h.col(|ui| widgets::th_sort(ui, "System", 0, &mut sort, TABLE, false));
                        if wide {
                            h.col(|ui| widgets::right(ui, |ui| widgets::th_sort(ui, "Distance", 1, &mut sort, TABLE, false)));
                        }
                        h.col(|ui| widgets::right(ui, |ui| widgets::th_sort(ui, "You", 2, &mut sort, TABLE, true)));
                        h.col(|ui| widgets::right(ui, |ui| widgets::th_sort(ui, "Change", 3, &mut sort, TABLE, false)));
                        h.col(|ui| widgets::right(ui, |ui| widgets::th_sort(ui, "Lead", 4, &mut sort, TABLE, false)));
                        if wide {
                            h.col(|ui| {
                                ui.add_space(space::S8);
                                widgets::th(ui, "Trend");
                            });
                            h.col(|ui| widgets::th_sort(ui, "Strongest other", 5, &mut sort, TABLE, false));
                            h.col(|ui| widgets::right(ui, |ui| widgets::th_sort(ui, "Them", 6, &mut sort, TABLE, true)));
                        }
                        h.col(|ui| widgets::right(ui, |ui| widgets::th_sort(ui, "Reported", 7, &mut sort, TABLE, false)));
                    })
                    .body(|body| {
                        body.rows(38.0, order.len(), |mut row| {
                            let r = rows[order[row.index()]];
                            row.set_selected(view.selected == Some(r.sys.id64));
                            row.col(|ui| {
                                ui.spacing_mut().item_spacing.x = space::S8;
                                if let Some(c) = r.conflict {
                                    widgets::badge(ui, kind_word(c), if c.status == ConflictStatus::Active { pal::BAD_TEXT } else { pal::WARN });
                                }
                                let text_w = ui.painter().layout_no_wrap(r.sys.name.clone(), role::BODY.font(), pal::TEXT).size().x;
                                let room = (ui.available_width() - 30.0).max(40.0);
                                ui.allocate_ui_with_layout(Vec2::new(text_w.min(room) + 1.0, 22.0), Layout::left_to_right(Align::Center), |ui| ui.add(Label::new(role::BODY.text(&r.sys.name)).truncate()));
                                widgets::copy_icon(ui, &r.sys.name);
                            });
                            if wide {
                                row.col(|ui| {
                                    widgets::td_num(ui, role::BODY.with_color(pal::DIM).text(if cx.here.is_some_and(|h| std::ptr::eq(&b.rows[h], r)) { "Here".to_string() } else { distance_text(distance(r, cx)) }));
                                });
                            }
                            row.col(|ui| {
                                widgets::td_num(ui, role::BODY.text(pct(r.mine)));
                            });
                            row.col(|ui| {
                                match r.change {
                                    Some(c) => widgets::td_num(ui, role::BODY.with_color(change_ink(c)).text(signed(c))),
                                    None => widgets::td_num(ui, role::BODY.with_color(pal::DIM).text("?")).on_hover_text("No report at both ends of the period: unknown, not unchanged"),
                                };
                            });
                            row.col(|ui| lead_cell(ui, r));
                            if wide {
                                row.col(|ui| {
                                    let history: &[Option<f64>] = r.sys.mine(b.faction).map_or(&[], |f| f.history.as_slice());
                                    ui.add_space(space::S8);
                                    field::spark(ui, Vec2::new(72.0, 22.0), &history[..history.len().min(14)], pal::DIM);
                                });
                                row.col(|ui| {
                                    ui.add(Label::new(role::BODY.with_color(pal::DIM).text(r.other)).truncate());
                                });
                                row.col(|ui| {
                                    widgets::td_num(ui, role::BODY.with_color(pal::DIM).text(pct(r.other_influence)));
                                });
                            }
                            row.col(|ui| {
                                widgets::td_num(ui, role::BODY.with_color(if r.reported { pal::TEXT } else { pal::DIM }).text(ago(cx.now - r.sys.updated_unix))).on_hover_text(if r.reported { "Since the last tick" } else { "Before the last tick: its last known figures" });
                            });
                            if row.response().clicked() {
                                view.selected = if view.selected == Some(r.sys.id64) { None } else { Some(r.sys.id64) };
                            }
                        });
                    });
            });
        },
    );
    view.search = search;
    view.filter = filter;
}

// ---------------------------------------------------------------------------------------------
// The map

/// The top card's title row, in both views: the faction's name, Briefing or Map, and Change. The switch sits beside
/// the name while the row holds the name whole, and on a line of its own under it when it wouldn't (a long name in a
/// narrow card), so the switch never costs the name its letters.
fn title_row(ui: &mut Ui, b: &Brief, st: &mut BgsPrefs, view: &mut View) {
    /// The switch and Change with the gaps around them, as wide as they draw.
    const BESIDE: f32 = 236.0;
    let name = ui.painter().layout_no_wrap(b.faction.to_string(), role::PAGE_TITLE.font(), pal::TEXT).size().x;
    let beside = name + BESIDE <= ui.available_width();
    ui.horizontal(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if widgets::ghost_button(ui, "Change").on_hover_text("Follow another faction, or stop following this one").clicked() {
                view.picking = true;
                view.query.clear();
            }
            if beside {
                view_switch(ui, st);
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.add(Label::new(role::PAGE_TITLE.text(b.faction)).truncate());
            });
        });
    });
    if !beside {
        ui.add_space(space::S8);
        view_switch(ui, st);
    }
}

/// Briefing or Map, in a card's title row.
fn view_switch(ui: &mut Ui, st: &mut BgsPrefs) {
    widgets::segmented(ui, &mut st.view, &[(FactionView::Briefing, "Briefing"), (FactionView::Map, "Map")]);
}

/// The tab as its map: the territory beside the selected system (the briefing's own card), where to go first and the
/// systems the map can't place; under them how much is known, and the table, which is the map's table view.
fn map_page(ui: &mut Ui, b: &Brief, st: &mut BgsPrefs, view: &mut View, cx: &Cx, action: &mut Option<Action>, import_spansh: &mut bool) {
    let off = map::unplaced(b);
    view.scroll_here(ui, 0);
    widgets::cards_weighted(ui, &[2.3, 1.0], &[560.0, 300.0], |c| {
        c.add(|ui| map_card(ui, b, st, view, cx, import_spansh));
        c.add(|ui| {
            system_card(ui, b, st, view, cx, action);
            if !off.is_empty() {
                widgets::page_gap(ui);
                off_map(ui, b, &off, view);
            }
        });
    });
    widgets::page_gap(ui);
    if b.go_first.is_empty() {
        coverage(ui, b, st, cx);
    } else {
        widgets::cards_weighted(ui, &[1.0, 1.5], &[360.0, 520.0], |c| {
            c.add(|ui| go_first(ui, b, view, cx, action));
            c.add(|ui| coverage(ui, b, st, cx));
        });
    }
    widgets::page_gap(ui);
    view.scroll_here(ui, 2);
    all_systems(ui, b, view, cx);
}

fn map_card(ui: &mut Ui, b: &Brief, st: &mut BgsPrefs, view: &mut View, cx: &Cx, import_spansh: &mut bool) {
    widgets::card(ui, "", |ui| {
        let top = ui.cursor().min.y;
        title_row(ui, b, st, view);
        ui.add_space(space::S4);
        let thin = b.close.iter().filter(|i| b.rows[**i].lead > 0.0).count();
        ui.add(Label::new(role::SECONDARY.paragraph(format!("{}, you lead {} \u{00b7} {} \u{00b7} {}", count(b.rows.len(), "system"), b.led, count(b.conflicts.len(), "conflict"), count(thin, "thin lead")))).wrap());
        ui.add_space(space::S12);

        // The rivals drawn: the first two tracked that are in any of these systems, or else the faction pushing hardest.
        let present = |name: &str| b.rows.iter().any(|r| r.sys.factions.iter().any(|f| f.name.eq_ignore_ascii_case(name)));
        let mut rivals: Vec<String> = st.rivals.iter().filter(|r| present(r)).take(map::RIVAL_INKS.len()).cloned().collect();
        let tracked = !rivals.is_empty();
        if !tracked {
            rivals.extend(b.pushes.first().map(|p| p.faction.to_string()));
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = space::S8;
            if b.has_history {
                widgets::segmented(ui, &mut st.span, &[(Span::Look, "Since you looked"), (Span::One, "Last tick"), (Span::Three, "3 ticks"), (Span::Seven, "7 ticks")]);
            } else {
                ui.label(role::SECONDARY.text("Changes appear after the next tick: until then a disc shows today\u{2019}s standing."));
            }
            if !rivals.is_empty() {
                widgets::toggle(ui, &mut st.map_rivals, "Rivals").on_hover_text(if tracked {
                    "A dot on every system a rival you track is in: the first two you track, so their colours stay apart. Track a faction with the button beside it in a system\u{2019}s card."
                } else {
                    "A dot on every system the faction pushing hardest on you is in. Track a faction as a rival (the button beside it in a system\u{2019}s card) to draw that one instead."
                });
            }
            spansh_import_button(ui, cx.importing_spansh, import_spansh);
        });
        ui.add_space(space::S12);

        let shown: Vec<&str> = if st.map_rivals { rivals.iter().map(String::as_str).collect() } else { Vec::new() };
        let stops: Vec<usize> = b.go_first.iter().map(|s| s.row).collect();
        let mut named: Vec<usize> = b.pushes.first().map(|p| p.at.iter().take(5).map(|a| a.row).collect()).unwrap_or_default();
        named.extend(b.fell.iter().take(3).copied());
        named.extend(b.rose.iter().take(3).copied());
        let input = map::MapIn { b, here: cx.here, you: cx.you, selected: cx.selected, rivals: &shown, stops: &stops, named: &named, now: cx.now };
        map::legend(ui, &input);
        ui.add_space(space::S8);

        // The map takes what the window leaves under the header and this card's own rows, so all of it is in view at once.
        // (the rows above it, the note under it and the card's own padding come off the page's visible height).
        let height = (ui.clip_rect().height() - (ui.cursor().min.y - top) - 2.0 * space::S20 - space::S8 - 24.0 - space::S16).clamp(340.0, 900.0);
        let (origin, width) = (ui.cursor().min, ui.available_width());
        if let Some(i) = map::map(ui, Vec2::new(width, height), &input, &mut view.map) {
            let id = b.rows[i].sys.id64;
            view.selected = if view.selected == Some(id) { None } else { Some(id) };
        }
        // Its buttons, over its top right corner.
        const BUTTON: f32 = 36.0;
        let bar = Rect::from_min_size(Pos2::new(origin.x + width - space::S8 - 3.0 * BUTTON, origin.y + space::S8), Vec2::new(3.0 * BUTTON, BUTTON));
        ui.painter().rect_filled(bar, crate::theme::corner::CONTROL, pal::CARD);
        let mut over = ui.new_child(egui::UiBuilder::new().id_salt("bgs-map-buttons").max_rect(bar).layout(Layout::left_to_right(Align::Center)));
        over.spacing_mut().item_spacing.x = 0.0;
        for (glyph, tip, cmd) in [(icon::MINUS, "Zoom out", map::Cmd::Out), (icon::PLUS, "Zoom in", map::Cmd::In), (icon::CORNERS_OUT, "Back to the whole territory", map::Cmd::Whole)] {
            if widgets::icon_button(&mut over, glyph, tip).clicked() {
                view.map.pending = Some(cmd);
                ui.ctx().request_repaint();
            }
        }
        ui.add_space(space::S8);
        widgets::footnote(ui, "Drag to move, scroll to zoom, click a system for its factions. The map is flat: the distances in the cards and the table are the real ones.");
    });
}

/// The systems the map can't draw: known by name, not by place.
fn off_map(ui: &mut Ui, b: &Brief, rows: &[usize], view: &mut View) {
    const MOST: usize = 10;
    widgets::card(ui, &format!("Not on the map ({})", rows.len()), |ui| {
        ui.add(Label::new(role::SECONDARY.paragraph("This PC knows these systems by name but not where they are, so the map can\u{2019}t place them. Their figures are in the table.")).wrap());
        ui.add_space(space::S8);
        for &i in rows.iter().take(MOST) {
            let strong = view.selected == Some(b.rows[i].sys.id64);
            ui.horizontal(|ui| name_cell(ui, &b.rows[i], view, strong));
        }
        if rows.len() > MOST {
            ui.add_space(space::S4);
            ui.label(role::SECONDARY.text(format!("And {} more, in the table.", rows.len() - MOST)));
        }
    });
}

// ---------------------------------------------------------------------------------------------
// Choosing a faction

fn picker(
    ui: &mut Ui,
    st: &mut BgsPrefs,
    view: &mut View,
    watch: &mut FactionWatch,
    squadron: Option<&str>,
    now: i64,
    (spansh, rt): (&nexus_spansh::Spansh, &tokio::runtime::Handle),
) {
    let live = view.shot.is_none();
    let mut follow: Option<(String, bool)> = None;
    let width = ui.available_width().min(680.0);
    let margin = ((ui.available_width() - width) / 2.0).max(0.0);
    ui.add_space(space::S24);
    ui.horizontal_top(|ui| {
        ui.add_space(margin);
        ui.vertical(|ui| {
            ui.set_width(width);
            widgets::card(ui, "", |ui| {
                ui.label(role::PAGE_TITLE.text(if st.faction.is_some() { "Follow another faction" } else { "Follow your faction" }));
                ui.add_space(space::S8);
                ui.add(Label::new(role::BODY.paragraph("Pick the minor faction you work for. Elite Nexus then reads every system it is in as a briefing: who is gaining on it, its wars and elections, what the next tick can change, and where to go first.")).wrap());
                if let Some(name) = squadron.filter(|n| st.faction.as_deref().is_none_or(|f| !f.eq_ignore_ascii_case(n))) {
                    ui.add_space(space::S20);
                    ui.label(role::LABEL.text("Your squadron\u{2019}s faction, from your journal"));
                    ui.add_space(space::S4);
                    ui.horizontal(|ui| {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if widgets::primary_button(ui, "Follow").clicked() {
                                follow = Some((name.to_string(), false));
                            }
                            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                                ui.add(Label::new(role::HEADING.text(name)).truncate());
                            });
                        });
                    });
                }
                ui.add_space(space::S20);
                ui.label(role::LABEL.text(if squadron.is_some() { "Or find one by name" } else { "Find it by name" }));
                ui.add_space(space::S4);
                let w = ui.available_width();
                widgets::search_field(ui, &mut view.query, "Faction name", w);
                let text = view.query.trim().to_string();
                if live {
                    watch.poll_spansh_search(&text);
                }
                if text.chars().count() >= 2 {
                    watch.search(ui.ctx(), &text);
                    ui.add_space(space::S8);
                    let hits: Vec<nexus_galaxy::faction::FactionHit> = watch.hits().to_vec();
                    if hits.is_empty() {
                        let said = match watch.search_error() {
                            _ if watch.searching() => "Searching\u{2026}".to_string(),
                            Some(e) => e.to_string(),
                            None => "No faction of that name in the galaxy database on this PC.".to_string(),
                        };
                        ui.add(Label::new(role::SECONDARY.text(said)).wrap());
                    }
                    for (n, hit) in hits.iter().take(8).enumerate() {
                        if n > 0 {
                            widgets::hairline(ui);
                        }
                        ui.horizontal(|ui| {
                            ui.set_height(44.0);
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if widgets::button(ui, "Follow").clicked() {
                                    follow = Some((hit.name.clone(), false));
                                }
                                ui.label(role::SECONDARY.tabular().text(format!("{}, leads {}", count(hit.systems, "system"), hit.leads)));
                                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                                    ui.add(Label::new(role::BODY.semibold().text(&hit.name)).truncate());
                                });
                            });
                        });
                    }
                    if live {
                        ui.add_space(space::S12);
                        if watch.searching_spansh() {
                            widgets::busy_button(ui, "Searching Spansh\u{2026}");
                        } else if widgets::button(ui, "Find on Spansh")
                            .on_hover_text("Look up minor factions on Spansh and import the chosen faction\u{2019}s systems when you follow it")
                            .clicked()
                        {
                            watch.search_spansh(ui.ctx(), &text, spansh, rt);
                        }
                        if let Some(err) = watch.spansh_search_error() {
                            ui.add_space(space::S8);
                            ui.add(Label::new(role::SECONDARY.with_color(pal::WARN).text(format!("Couldn\u{2019}t ask Spansh: {err}"))).wrap());
                        } else if watch.spansh_searched_for(&text) {
                            let remote: Vec<String> = watch
                                .spansh_hits()
                                .iter()
                                .filter(|name| !hits.iter().take(8).any(|h| h.name.eq_ignore_ascii_case(name)))
                                .cloned()
                                .collect();
                            if remote.is_empty() {
                                ui.add_space(space::S8);
                                let msg = if watch.spansh_hits().is_empty() {
                                    "Spansh has no minor faction matching that name."
                                } else {
                                    "Every Spansh match is already listed above."
                                };
                                ui.add(Label::new(role::SECONDARY.text(msg)).wrap());
                            } else {
                                ui.add_space(space::S8);
                                for (n, name) in remote.iter().enumerate() {
                                    if n > 0 {
                                        widgets::hairline(ui);
                                    }
                                    ui.horizontal(|ui| {
                                        ui.set_height(44.0);
                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            if widgets::button(ui, "Follow").on_hover_text("Follow this faction and import its current systems from Spansh").clicked() {
                                                follow = Some((name.clone(), true));
                                            }
                                            ui.label(role::SECONDARY.text("on Spansh"));
                                            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                                                ui.add(Label::new(role::BODY.semibold().text(name)).truncate());
                                            });
                                        });
                                    });
                                }
                            }
                        }
                    }
                }
                ui.add_space(space::S20);
                widgets::footnote(ui, "History starts the day you follow: one figure per system per tick, from your own journal, from EDDN if you listen to it, and on request from Spansh. Nothing is uploaded, and following costs nothing while the page is closed.");
                if st.faction.is_some() {
                    ui.add_space(space::S16);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = space::S8;
                        if widgets::button(ui, "Cancel").clicked() {
                            view.picking = false;
                        }
                        if widgets::ghost_button(ui, "Stop following").on_hover_text("Its history stays in the database, but no new ticks are kept until you follow it again").clicked() {
                            st.faction = None;
                            view.picking = false;
                            view.selected = None;
                        }
                    });
                }
            });
        });
    });
    if let Some((name, from_spansh)) = follow {
        if st.faction.as_deref().is_none_or(|f| !f.eq_ignore_ascii_case(&name)) {
            st.rivals.retain(|r| !r.eq_ignore_ascii_case(&name));
            st.looked = 0;
            st.looking = now;
        }
        st.faction = Some(name.clone());
        watch.follow(st.faction.as_deref(), &st.rivals, st.tick_hour_utc);
        if from_spansh && live {
            watch.import_from_spansh(ui.ctx(), &name, spansh, rt);
        }
        view.picking = false;
        view.selected = None;
        view.query.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn systems_known_only_by_name_are_counted() {
        assert_eq!(nameless_words(1), "1 system is known only by name, from an imported factions dump with no influence figures.");
        assert!(nameless_words(1_200).starts_with("1,200 systems are known only by name"));
    }

    #[test]
    fn the_days_of_a_conflict_keep_their_order() {
        // Kept newest first: 2-1 today, 1-1 yesterday, 1-0 the day before.
        let c = FactionConflict { won: Some((2, 1)), won_history: vec![Some((2, 1)), Some((1, 1)), Some((1, 0))], ..Default::default() };
        assert_eq!(day_order(&c), vec![true, false, true]);
        // Nothing kept: the wins, then the losses, as many as the score says.
        let c = FactionConflict { won: Some((1, 2)), ..Default::default() };
        assert_eq!(day_order(&c), vec![true, false, false]);
        // A tick nobody reported between two that were.
        let c = FactionConflict { won: Some((3, 1)), won_history: vec![Some((3, 1)), None, Some((1, 1))], ..Default::default() };
        assert_eq!(day_order(&c).len(), 4);
    }

    /// A distance not known reads as a dash, and sorts after every known one.
    #[test]
    fn unknown_distances_are_a_dash_not_zero() {
        let (o, _) = sample::sample(Kind::Big);
        let b = Brief::new(&o, 1, &[]);
        let r = &b.rows[0];
        let cx = |placed| Cx { now: 0, here: None, selected: None, here_name: "", since_look: false, map: false, placed, nameless: 0, you: None, importing_spansh: false };
        assert_eq!(distance(r, &cx(false)), None);
        assert_eq!(distance_text(None), "\u{2014}");
        assert_eq!(distance(r, &cx(true)).is_some(), r.sys.pos.is_some());
        assert_eq!(distance_text(Some(12.34)), "12.3 ly");
    }

    #[test]
    fn a_visit_moves_the_mark_only_after_a_break() {
        let ctx = egui::Context::default();
        let mut st = BgsPrefs::default();
        visit(&ctx, &mut st, 100_000);
        assert_eq!((st.looked, st.looking), (0, 100_000), "the first visit has nothing to compare with");
        visit(&ctx, &mut st, 100_060);
        assert_eq!((st.looked, st.looking), (0, 100_000), "the same visit");
        visit(&ctx, &mut st, 190_000);
        assert_eq!((st.looked, st.looking), (100_000, 190_000), "a day later: compared with the visit before");
    }

    #[test]
    fn a_wide_window_gives_the_chart_height() {
        // 1600x1000: the chart is about 750 wide and stays 380 high. A tester's 2500x1360: about 1,600 wide, and
        // taller than a third of that would be a strip; never more than half of what the window shows.
        assert_eq!(chart_height(750.0, 900.0), 380.0);
        assert!((chart_height(1600.0, 1280.0) - 576.0).abs() < 0.5);
        assert_eq!(chart_height(1600.0, 900.0), 450.0);
        assert_eq!(chart_height(2400.0, 600.0), 380.0, "a low window never takes it under 380");
    }

    /// The Conflicts figure counts what the Conflicts card lists, running and declared, and says how many are old.
    #[test]
    fn the_conflicts_figure_agrees_with_its_card() {
        let (o, _) = sample::sample(Kind::Crowd);
        let b = Brief::new(&o, 1, &[]);
        let wars = b.conflicts.iter().filter(|i| b.rows[**i].at_war()).count();
        assert_eq!((b.conflicts.len(), wars), (8, 7));
        let tip = conflicts_tip(&b, wars);
        assert!(tip.contains("7 running and 1 declared"), "{tip}");
        assert!(tip.contains("3 of them are from a report older than the last tick"), "{tip}");
        let taka = b.rows.iter().find(|r| r.sys.name == "Taka").expect("Taka");
        assert_eq!(reported_words(taka, sample::NOW), "reported 3 days ago");
        let novana = b.rows.iter().find(|r| r.sys.name == "Novana").expect("Novana");
        assert_eq!(reported_words(novana, sample::NOW), "reported 12 min ago by your journal");
    }

    #[test]
    fn every_screenshot_tab_has_a_sample() {
        let ctx = egui::Context::default();
        for name in ["faction", "faction-more", "faction-table", "faction-since", "faction-7d", "faction-war", "faction-day1", "faction-small", "faction-first", "faction-map", "faction-map-war", "faction-map-day1", "faction-map-small", "faction-crowd", "faction-crowd-7d", "faction-map-crowd", "faction-strip"] {
            assert!(open_tab(&ctx, name), "{name}");
        }
        assert!(!open_tab(&ctx, "merits-table"));
    }
}
