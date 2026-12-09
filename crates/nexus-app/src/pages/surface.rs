//! Navigation › Surface: the places the surface compass guides to on a body, in order. The plan of the body you're on
//! or heading for, a field that takes pasted coordinates, the other places Elite Nexus knows there (Rhino deposits,
//! landings, settlements), and the plan as text to share. The compass itself is `crate::compass`'s; this page only
//! edits its plans.

use crate::compass::{body_here, short_body, CompassRun};
use crate::pages::mining::Deposit;
use crate::settings::Settings;
use crate::theme::{pal, role, space};
use crate::widgets;
use egui::{Align, Label, Layout, Ui, Vec2};
use egui_phosphor::regular as icon;
use nexus_journal::Timestamp;
use nexus_model::compass::parse::{parse_lines, Parsed};
use nexus_model::compass::plan::{body_key, Place, Plan, Rule, Stop};
use nexus_model::compass::{distance_words, Fix, Motion, Numbers, STEP_SHIP_DEG, STEP_SRV_DEG, THERE_AIR_M, THERE_GROUND_M};
use nexus_model::{GameState, Topic};
use std::cell::RefCell;

/// The body whose plan `--tab surface` shows, with three sample stops (screenshot runs only, never saved).
const SAMPLE_BODY: &str = "Col 285 Sector KM-V d2-71 4 a";

#[derive(Debug, Default)]
pub struct SurfaceUi {
    /// What's typed or pasted into Add a stop.
    paste: String,
    /// A body picked from Plans on other bodies, shown instead of the one you're at.
    picked: Option<String>,
}

impl SurfaceUi {
    /// `--tab surface`: the sample body's plan ([`seed`]), with a line in the field.
    pub fn new(tab: Option<&str>) -> Self {
        let mut st = SurfaceUi::default();
        if tab == Some("surface") {
            st.picked = Some(SAMPLE_BODY.to_string());
            st.paste = "12°25'52\" S, 44°07'35\" E".to_string();
        }
        st
    }
}

/// What a click asked for, done once the page is drawn.
enum Action {
    GoTo(usize),
    Shift(usize, bool),
    Remove(usize),
    Restart,
    Stop,
    Guide,
    Add(String, Place),
    Pick(Option<String>),
}

/// Draws the page; true when a setting changed (Say the calls aloud). Mining's kept deposits come from `settings`.
pub fn show(ui: &mut Ui, gs: &GameState, run: &mut CompassRun, st: &mut SurfaceUi, settings: &mut Settings) -> bool {
    let mut speak = settings.topic_on(Topic::CompassCall);
    let voice_off = !settings.tts_enabled;
    // The calls are Normal priority: Speak from priority set higher silences them.
    let too_low = settings.tts_min_priority > 1;
    let deposits = &settings.mining.deposits;
    let here = body_here(gs);
    let body = st.picked.clone().or_else(|| here.clone()).or_else(|| latest_plan(run));
    let on_it = here.as_deref().zip(body.as_deref()).is_some_and(|(h, b)| body_key(h) == body_key(b));
    // Distances from you only on the body you're on, from Status.json's position.
    let fix = gs.status.as_deref().filter(|_| on_it).and_then(|s| Fix::of(s, 0.0));
    let dist = |lat: f64, lon: f64| fix.map(|f| Numbers::of(&f, &Motion::default(), (lat, lon)).dist_m);
    let plan = body.as_deref().and_then(|b| run.plans.get(b)).cloned();
    let short = body.as_deref().map(|b| short_body(b, &gs.location.system));
    let actions = RefCell::new(Vec::new());
    let push = |a: Action| actions.borrow_mut().push(a);
    let view = run.view.clone();
    let picked = st.picked.is_some();

    widgets::page_scroll(ui, "surface", |ui| {
        widgets::split(
            ui,
            0.6,
            420.0,
            |ui| {
                let title = short.as_deref().map_or_else(|| "Your plan".to_string(), |s| format!("Your plan on {s}"));
                widgets::card_with(ui, &title, |ui| {
                    let r = widgets::toggle(ui, &mut speak, "Say the calls aloud");
                    if voice_off {
                        r.on_hover_text("Voice is off: switch it on in Settings › Voice. This is its Surface compass calls row.");
                    } else if too_low {
                        r.on_hover_text("Settings › Voice › Speak from priority is above Normal, the calls' priority: lower it to hear them.");
                    } else {
                        r.on_hover_text("Each new call, spoken (Settings › Voice › Surface compass calls)");
                    }
                }, |ui| {
                    match (&body, &plan) {
                        (None, _) => widgets::empty(ui, icon::MAP_PIN, "No body yet", "Approach a body in orbital cruise or land on one, and its plan shows here. Guide buttons on Mining and Exobiology add places too."),
                        (Some(_), None) => widgets::empty(ui, icon::MAP_PIN, "No places on this body yet", "Paste coordinates below, mark where you are, or use a Guide button on Mining or Exobiology."),
                        (Some(_), Some(p)) if p.stops.is_empty() => widgets::empty(ui, icon::MAP_PIN, "No places on this body yet", "Paste coordinates below, mark where you are, or use a Guide button on Mining or Exobiology."),
                        (Some(_), Some(p)) => stops(ui, gs, p, view.as_ref(), &dist, &push),
                    }
                    if let Some(b) = &body {
                        ui.add_space(space::S12);
                        ui.horizontal_wrapped(|ui| {
                            let has = plan.as_ref().is_some_and(|p| p.current().is_some());
                            let guiding = plan.as_ref().is_some_and(|p| p.guiding);
                            if has && guiding {
                                if widgets::ghost_button(ui, "Stop guiding").on_hover_text("The overlay stops calling; the places stay").clicked() {
                                    push(Action::Stop);
                                }
                            } else if has && widgets::primary_button(ui, "Guide").on_hover_text("The overlay calls the way to the first place not reached").clicked() {
                                push(Action::Guide);
                            }
                            if plan.as_ref().is_some_and(|p| p.stops.iter().any(|s| s.reached.is_some())) && widgets::ghost_button(ui, "Start again").on_hover_text("Every place counts as not reached again").clicked() {
                                push(Action::Restart);
                            }
                            let mark = ui.add_enabled_ui(fix.is_some(), |ui| widgets::button(ui, "Mark where you are")).inner;
                            let mark = if fix.is_some() { mark.on_hover_text("Adds your position now as a place") } else { mark.on_disabled_hover_text("The game writes your position from orbital cruise down, on this body") };
                            if mark.clicked()
                                && let Some(f) = fix
                            {
                                let now = Timestamp::now();
                                let (lat, lon) = f.pos();
                                push(Action::Add(b.clone(), Place { name: format!("Marked {}", now.to_local_string("%H:%M")), lat, lon, from: format!("Marked where you were, {}", now.to_local_string("%-d %b")), added: now.0 }));
                            }
                        });
                    }
                    ui.add_space(space::S16);
                    widgets::divider(ui);
                    add_stop(ui, gs, st, body.as_deref(), fix.map(|f| f.radius), &dist, &push);
                });
            },
            |ui| {
                if let Some(b) = &body {
                    let title = short.as_deref().map_or_else(|| "Other places".to_string(), |s| format!("Other places on {s}"));
                    widgets::card(ui, &title, |ui| others(ui, gs, b, on_it, deposits, plan.as_ref(), &dist, &push));
                    ui.add_space(widgets::GAP);
                }
                if let Some(p) = plan.as_ref().filter(|p| p.stops.iter().any(|s| s.rule.is_none())) {
                    widgets::card(ui, "Share the plan as text", |ui| {
                        note(ui, "surface.share", "One line per place; pasted into Add a stop it becomes the same plan. Rules (the next sample) aren't places, so they aren't in it.");
                        let text = p.share();
                        // One place a line, never broken inside one (a wrapped line read as two places): it scrolls
                        // sideways instead.
                        widgets::mono_well(ui, |ui| {
                            // Its bar shows that the lines go on (the theme's bars hide until hovered).
                            let scroll = &mut ui.spacing_mut().scroll;
                            scroll.dormant_handle_opacity = 0.5;
                            scroll.floating_allocated_width = scroll.bar_width + space::S4;
                            egui::ScrollArea::horizontal().id_salt("surface-share").show(ui, |ui| ui.add(Label::new(role::MONO.text(&text)).extend())).inner
                        });
                        ui.add_space(space::S8);
                        widgets::copy_button(ui, &text);
                    });
                    ui.add_space(widgets::GAP);
                }
                let mut rest: Vec<&Plan> = run.plans.bodies.values().filter(|p| !p.stops.is_empty() && body.as_deref().is_none_or(|b| body_key(b) != body_key(&p.body))).collect();
                rest.sort_by_key(|p| std::cmp::Reverse(p.stops.iter().map(|s| s.place.added).max().unwrap_or(0)));
                if !rest.is_empty() || (picked && here.is_some()) {
                    widgets::card(ui, "Plans on other bodies", |ui| {
                        for p in rest.iter().take(12) {
                            ui.horizontal(|ui| {
                                ui.label(role::BODY.text(&p.body));
                                ui.label(role::SECONDARY.text(widgets_count(p.stops.len(), "place")));
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if widgets::ghost_button(ui, "Open").clicked() {
                                        push(Action::Pick(Some(p.body.clone())));
                                    }
                                });
                            });
                        }
                        if rest.len() > 12 {
                            ui.label(role::SECONDARY.text(format!("The 12 with a place added most recently; {} more kept.", rest.len() - 12)));
                        }
                        if picked && here.is_some() && widgets::ghost_button(ui, "Back to the body you're at").clicked() {
                            push(Action::Pick(None));
                        }
                    });
                }
            },
        );
    });

    for a in actions.into_inner() {
        apply(run, st, gs, body.as_deref(), on_it, a);
    }
    if speak != settings.topic_on(Topic::CompassCall) {
        settings.set_topic(Topic::CompassCall, speak);
        return true;
    }
    false
}

fn widgets_count(n: usize, what: &str) -> String {
    if n == 1 { format!("1 {what}") } else { format!("{n} {what}s") }
}

/// The plan with the place added last, for a page opened away from any body.
fn latest_plan(run: &CompassRun) -> Option<String> {
    run.plans.bodies.values().filter(|p| !p.stops.is_empty()).max_by_key(|p| p.stops.iter().map(|s| s.place.added).max().unwrap_or(0)).map(|p| p.body.clone())
}

fn apply(run: &mut CompassRun, st: &mut SurfaceUi, gs: &GameState, body: Option<&str>, on_it: bool, a: Action) {
    let sa = on_it.then_some(gs.location.system_address).filter(|a| *a != 0);
    match a {
        Action::Pick(b) => {
            st.picked = b;
            return;
        }
        Action::Add(b, place) => {
            run.plans.entry(&b, if Some(body_key(&b)) == body.map(body_key) { sa } else { None }).add(Stop::at(place));
        }
        a => {
            let Some(b) = body else { return };
            let p = run.plans.entry(b, sa);
            match a {
                Action::GoTo(i) => p.go_to(i),
                Action::Shift(i, up) => p.shift(i, up),
                Action::Remove(i) if i < p.stops.len() => {
                    p.stops.remove(i);
                }
                Action::Restart => p.restart(),
                Action::Stop => p.guiding = false,
                Action::Guide => p.guiding = true,
                _ => {}
            }
        }
    }
    run.changed();
}

/// The plan's places in order, each with its state and the controls to move, guide to or remove it.
fn stops(ui: &mut Ui, gs: &GameState, plan: &Plan, view: Option<&crate::compass::CompassView>, dist: &dyn Fn(f64, f64) -> Option<f64>, push: &dyn Fn(Action)) {
    let current = plan.current();
    let n = plan.stops.len();
    for (i, s) in plan.stops.iter().enumerate() {
        if i > 0 {
            ui.add_space(space::S8);
            widgets::hairline(ui);
            ui.add_space(space::S8);
        }
        let now = current == Some(i) && plan.guiding;
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = space::S4;
                if widgets::icon_button(ui, icon::X, "Remove this place").clicked() {
                    push(Action::Remove(i));
                }
                let down = ui.add_enabled_ui(i + 1 < n, |ui| widgets::icon_button(ui, icon::ARROW_DOWN, "Move down")).inner;
                if down.clicked() {
                    push(Action::Shift(i, false));
                }
                let up = ui.add_enabled_ui(i > 0, |ui| widgets::icon_button(ui, icon::ARROW_UP, "Move up")).inner;
                if up.clicked() {
                    push(Action::Shift(i, true));
                }
                if !now && s.reached.is_none() && widgets::icon_button(ui, icon::NAVIGATION_ARROW, "Guide to this place now").clicked() {
                    push(Action::GoTo(i));
                }
                ui.add_space(space::S8);
                // Its state: when it was reached, what the compass says now, or how far it is.
                if let Some(t) = s.reached {
                    ui.label(role::SECONDARY.text(format!("reached {}", when(t))));
                } else if now {
                    let fig = view.filter(|v| v.target == s.place.name).and_then(|v| v.call.figure.clone());
                    widgets::badge(ui, &fig.map_or_else(|| "Now".to_string(), |f| format!("Now · {f}")), pal::ACCENT);
                } else if s.rule.is_none()
                    && let Some(d) = dist(s.place.lat, s.place.lon)
                {
                    ui.label(role::BODY.text(distance_words(d)));
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    let (glyph, ink) = match (s.reached.is_some(), s.ship, &s.rule) {
                        (true, ..) => (icon::CHECK, pal::GOOD),
                        (false, true, _) => (icon::ROCKET, if now { pal::ACCENT } else { pal::TEXT }),
                        (false, false, Some(_)) => (icon::LEAF, if now { pal::ACCENT } else { pal::TEXT }),
                        _ => (icon::MAP_PIN, if now { pal::ACCENT } else { pal::TEXT }),
                    };
                    widgets::icon_tile(ui, glyph, 28.0, ink);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.add(Label::new(role::BODY.semibold().text(&s.place.name)).truncate());
                        ui.add(Label::new(role::SECONDARY.paragraph(detail(gs, s))).wrap());
                    });
                });
            });
        });
    }
}

/// The line under a place's name: where it came from and its coordinates, or what its rule asks.
fn detail(gs: &GameState, s: &Stop) -> String {
    match &s.rule {
        Some(Rule::Samples { species }) => {
            let cur = gs.exobio.current.as_ref().filter(|c| c.species.eq_ignore_ascii_case(species));
            match cur.and_then(|c| c.colony_range_m.map(|r| (r, c.points.len()))) {
                Some((r, 1)) => format!("A rule, not a point: {r} m from sample 1 · added by itself"),
                Some((r, k)) if k > 1 => format!("A rule, not a point: {r} m from samples 1 to {k} · added by itself"),
                _ => "A rule, not a point: far enough from your earlier samples · added by itself".to_string(),
            }
        }
        None if s.ship => s.place.from.clone(),
        None if s.place.from.is_empty() => format!("{:.4}, {:.4}", s.place.lat, s.place.lon),
        None => format!("{} · {:.4}, {:.4}", s.place.from, s.place.lat, s.place.lon),
    }
}

/// "21:09" today, "30 Nov 21:09" before.
fn when(t: i64) -> String {
    let ts = Timestamp(t);
    if ts.to_local_string("%Y-%m-%d") == Timestamp::now().to_local_string("%Y-%m-%d") { format!("today {}", ts.to_local_string("%H:%M")) } else { ts.to_local_string("%-d %b %H:%M") }
}

/// Add a stop: a field taking pasted coordinates, what it understood, and the formats it takes.
#[allow(clippy::too_many_arguments)]
fn add_stop(ui: &mut Ui, gs: &GameState, st: &mut SurfaceUi, body: Option<&str>, radius: Option<f64>, dist: &dyn Fn(f64, f64) -> Option<f64>, push: &dyn Fn(Action)) {
    ui.label(role::CARD_TITLE.text("Add a stop"));
    ui.add_space(space::S8);
    let parsed: Vec<Result<Parsed, String>> = if st.paste.trim().is_empty() { Vec::new() } else { parse_lines(&st.paste) };
    let good: Vec<&Parsed> = parsed.iter().filter_map(|p| p.as_ref().ok()).collect();
    let mut add = false;
    ui.horizontal(|ui| {
        let w = (ui.available_width() - 150.0).max(160.0);
        let r = widgets::text_field(ui, &mut st.paste, "Coordinates, or a line somebody shared", w);
        add |= r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let ok = !good.is_empty() && good.iter().all(|p| p.body.is_some() || body.is_some());
        add |= ui.add_enabled_ui(ok, |ui| widgets::primary_button(ui, "Add to the plan")).inner.clicked();
        add &= ok;
    });
    ui.add_space(space::S8);
    // What the field holds now, before it's added.
    for p in parsed.iter().take(4) {
        ui.horizontal_wrapped(|ui| match p {
            Ok(p) => {
                widgets::badge(ui, "Understood", pal::GOOD);
                ui.label(role::BODY.text(format!("Latitude {:.4} · Longitude {:.4}", p.lat, p.lon)));
                let target = p.body.as_deref().or(body);
                let on = match (target, body) {
                    (Some(t), Some(b)) if body_key(t) == body_key(b) => {
                        let d = dist(p.lat, p.lon).map(|d| format!(" · {} from you", distance_words(d))).unwrap_or_default();
                        format!("on {}{d}", short_body(t, &gs.location.system))
                    }
                    (Some(t), _) => format!("on {t}: its own plan"),
                    (None, _) => "no body named: paste a line with the body's name in front".to_string(),
                };
                ui.label(role::SECONDARY.text(on));
            }
            Err(e) => {
                widgets::badge(ui, "Not understood", pal::WARN);
                ui.label(role::SECONDARY.text(e));
            }
        });
    }
    if parsed.len() > 4 {
        ui.label(role::SECONDARY.text(format!("and {} more lines", parsed.len() - 4)));
    }
    if add {
        let now = Timestamp::now();
        for (k, p) in good.iter().enumerate() {
            let Some(b) = p.body.clone().or_else(|| body.map(str::to_string)) else { continue };
            let name = p.name.clone().unwrap_or_else(|| if good.len() > 1 { format!("Pasted place {}", k + 1) } else { "Pasted place".to_string() });
            push(Action::Add(b, Place { name, lat: p.lat, lon: p.lon, from: format!("Pasted, {}", now.to_local_string("%-d %b")), added: now.0 }));
        }
        st.paste.clear();
    }
    ui.add_space(space::S8);
    note(
        ui,
        "surface.formats",
        "Takes any of: -12.4310, 44.1265 · 12.4310° S 44.1265° E · 12°25'52\"S 44°07'35\"E · lat -12.431 lon 44.1265 · a line somebody shared, with the body's name in front (Share the plan as text writes them). Several lines add several places. A latitude over 90 or a longitude over 180 is refused, never guessed.",
    );
    ui.add_space(space::S8);
    note(ui, "surface.reached", &reached_note(radius));
}

/// What counts as reached, and why: the steps the game's position moves in, on this body when its radius is known.
fn reached_note(radius: Option<f64>) -> String {
    let steps = match radius.filter(|r| r.is_finite() && *r > 0.0) {
        Some(r) => format!(
            "on this body the game's position moves in steps of about {} in the SRV and about {} while flying",
            distance_words(STEP_SRV_DEG.to_radians() * r),
            distance_words(STEP_SHIP_DEG.to_radians() * r)
        ),
        None => "the game's position moves in steps, larger the bigger the body and much larger while flying".to_string(),
    };
    format!(
        "A place counts as reached within {} on the ground; from the air the overlay says to land once you're within {}: {steps}, and the plan won't promise more.",
        distance_words(THERE_GROUND_M),
        distance_words(THERE_AIR_M)
    )
}

/// The other places Elite Nexus knows on the body: the Rhino's deposits (on the body you're on), your landings and the
/// settlements you approached, each with Add.
#[allow(clippy::too_many_arguments)]
fn others(ui: &mut Ui, gs: &GameState, body: &str, on_it: bool, deposits: &[Deposit], plan: Option<&Plan>, dist: &dyn Fn(f64, f64) -> Option<f64>, push: &dyn Fn(Action)) {
    let mut rows: Vec<(String, String, f64, f64)> = Vec::new();
    if on_it && let Some(id) = gs.location.body_id {
        for d in deposits.iter().filter(|d| d.system_address == gs.location.system_address && d.body_id == id) {
            let loc = d.location.map(|l| format!(" · location {l}")).unwrap_or_default();
            rows.push((format!("Deposit {}", d.number), format!("The Rhino refined here, {}{loc}", d.found.to_local_string("%-d %b")), d.lat, d.lon));
        }
    }
    if let Some(v) = gs.visited.of(body) {
        for (ts, lat, lon) in v.landings.iter().rev() {
            rows.push((format!("Landing, {}", ts.to_local_string("%-d %b %H:%M")), "Touchdown".to_string(), *lat, *lon));
        }
        for (name, lat, lon, ts) in &v.settlements {
            rows.push((name.clone(), format!("Settlement: the game wrote its position on approach, {}", ts.to_local_string("%-d %b")), *lat, *lon));
        }
    }
    // Places already in the plan aren't offered again.
    rows.retain(|r| plan.is_none_or(|p| !p.stops.iter().any(|s| s.rule.is_none() && (s.place.lat - r.2).abs() < 1e-6 && (s.place.lon - r.3).abs() < 1e-6)));
    if rows.is_empty() {
        ui.label(role::SECONDARY.paragraph("None yet. Deposits the Rhino refines at, where you touch down and settlements you approach are kept here, by body."));
    }
    for (k, (name, detail, lat, lon)) in rows.iter().enumerate() {
        if k > 0 {
            ui.add_space(space::S8);
            widgets::hairline(ui);
            ui.add_space(space::S8);
        }
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::button(ui, &format!("{} Add", icon::PLUS)).on_hover_text("Adds it at the end of the plan").clicked() {
                    let now = Timestamp::now();
                    push(Action::Add(body.to_string(), Place { name: name.clone(), lat: *lat, lon: *lon, from: detail.clone(), added: now.0 }));
                }
                if let Some(d) = dist(*lat, *lon) {
                    ui.add_space(space::S8);
                    ui.label(role::BODY.text(distance_words(d)));
                }
                ui.with_layout(Layout::top_down(Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.add(Label::new(role::BODY.semibold().text(name)).truncate());
                    ui.add(Label::new(role::SECONDARY.paragraph(detail)).wrap());
                });
            });
        });
    }
    ui.add_space(space::S12);
    note(ui, "surface.kept", "Kept with the body: the plan and these places are here when you come back. Landings and settlements come from your journals, past visits too.");
}

/// A closable explanation on a `FIELD` well; Settings › Display brings it back.
fn note(ui: &mut Ui, key: &str, text: &str) {
    let t = widgets::closable(ui, key);
    if t <= 0.0 {
        return;
    }
    egui::Frame::new().fill(pal::FIELD).corner_radius(crate::theme::corner::CALLOUT).inner_margin(egui::Margin::symmetric(12, 10)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
            let (mark, _) = ui.allocate_exact_size(Vec2::new(widgets::close_mark_width(ui), 18.0), egui::Sense::hover());
            let p = ui.painter().clone();
            if widgets::close_mark(ui, &p, mark, egui::Id::new((key, "close")), t, "Hide this text", "Hide this text. Settings › Display brings back what was closed.") {
                crate::texts::set_closed(ui.ctx(), key, true);
            }
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                ui.add(Label::new(role::SECONDARY.paragraph(text)).wrap());
            });
        });
    });
}

/// `--tab surface`: the design's sample plan, a place reached, the next sample as a rule, and the ship (test runs never
/// save it).
pub fn seed(run: &mut CompassRun, tab: Option<&str>) {
    if tab != Some("surface") {
        return;
    }
    let now = Timestamp::now().0;
    let plan = run.plans.entry(SAMPLE_BODY, None);
    plan.stops = vec![
        Stop { reached: Some(now - 1_800), ..Stop::at(Place { name: "Crater rim".into(), lat: -12.4310, lon: 44.1265, from: "Pasted, 30 Nov".into(), added: now - 7_200 }) },
        Stop { rule: Some(Rule::Samples { species: "Bacterium Aurasus".into() }), ..Stop::at(Place { name: "Bacterium Aurasus, third sample".into(), added: now - 600, ..Place::default() }) },
        Stop { ship: true, ..Stop::at(Place { name: "Your ship".into(), lat: -12.4689, lon: 44.1023, from: "Where it touched down, 21:02 · added by itself as the last stop".into(), added: now - 300 }) },
    ];
    plan.guiding = true;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The reached note's steps come from the body: a small moon's are short, and no radius gives no figure.
    #[test]
    fn the_reached_note_works_out_the_steps_from_the_body() {
        let small = reached_note(Some(500_000.0));
        let big = reached_note(Some(5_000_000.0));
        assert_ne!(small, big);
        assert!(small.contains(&distance_words(STEP_SRV_DEG.to_radians() * 500_000.0)), "{small}");
        let none = reached_note(None);
        assert!(none.contains("larger the bigger the body"), "{none}");
        assert_eq!(reached_note(Some(f64::NAN)), none);
    }

    #[test]
    fn edits_reach_the_plan_of_the_body_they_name() {
        let mut run = CompassRun::default();
        let mut st = SurfaceUi::default();
        let gs = GameState::default();
        let p = |n: &str, lat: f64| Place { name: n.into(), lat, lon: 1.0, ..Place::default() };
        let mut act = |a| apply(&mut run, &mut st, &gs, Some("Alpha 1"), false, a);
        act(Action::Add("Alpha 1".into(), p("A", 1.0)));
        act(Action::Add("Alpha 1".into(), p("B", 2.0)));
        act(Action::Shift(1, true));
        act(Action::Guide);
        act(Action::Remove(0));
        act(Action::Add("Beta 2".into(), p("C", 3.0)));
        let names = |b: &str| run.plans.get(b).map(|p| p.stops.iter().map(|s| s.place.name.clone()).collect::<Vec<_>>());
        assert_eq!(names("Alpha 1"), Some(vec!["A".to_string()]));
        assert_eq!(names("Beta 2"), Some(vec!["C".to_string()]), "a line naming another body goes to that body's plan");
        assert!(run.plans.get("Alpha 1").is_some_and(|p| p.guiding));
    }
}