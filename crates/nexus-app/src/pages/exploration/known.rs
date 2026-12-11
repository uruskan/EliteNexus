//! Exploration › Current system: the planets and moons others have shared in the system you're in that you haven't
//! scanned yet, with their likely species and footfall (Settings › Exploration › Bodies known before you scan). The
//! lookup is `system_bodies::survey`, the assistant's `system_bodies` tool's own, asked once per system.

use super::{count, lines_cell, lines_height, two_lines, HEAD, ROW, TAGS_LEAD, VALUE};
use crate::jobs::Job;
use crate::system_bodies::{self, Footfall, KnownPlanet, NoDump, PlanetCtx, Survey};
use crate::theme::{role, space};
use crate::widgets::{self, empty, footnote, short_credits, th, Tone};
use egui::Ui;
use egui_extras::Column;
use egui_phosphor::regular as icon;
use nexus_galaxy::{GalaxyDb, Source};
use nexus_model::exploration::SystemScan;
use nexus_model::GameState;
use nexus_spansh::Spansh;
use tokio::runtime::Handle;

/// What is known in the system you're in, asked once per system off the window's thread: the lookup waits on Spansh
/// and EDGalaxyData.
#[derive(Default)]
pub(super) struct KnownBodies {
    /// The system and what was found there.
    known: Option<(u64, Survey)>,
    asking: Option<(u64, Job<Survey>)>,
}

impl KnownBodies {
    /// Takes the answer when it comes, and asks about the system you're in the first time it's shown there. `ask`
    /// false (the setting off, or a populated system): nothing is asked and what was found is forgotten.
    pub(super) fn follow(&mut self, ctx: &egui::Context, gs: &GameState, ask: bool, spansh: &Spansh, rt: &Handle, db: Option<&GalaxyDb>) {
        if !ask {
            *self = KnownBodies::default();
            return;
        }
        if let Some((asked, job)) = self.asking.as_mut()
            && let Some(answer) = job.poll_or(|| Survey { spansh: Some(NoDump::Failed("the lookup stopped".into())), ..Survey::default() })
        {
            self.known = Some((*asked, answer));
            self.asking = None;
        }
        let address = gs.location.system_address;
        let asked = |a: Option<u64>| a == Some(address);
        if address == 0 || asked(self.known.as_ref().map(|k| k.0)) || asked(self.asking.as_ref().map(|k| k.0)) {
            return;
        }
        let (spansh, rt, db) = (spansh.clone(), rt.clone(), db.cloned());
        let own = gs.exploration.systems.get(&address).cloned();
        let name = gs.location.system.clone();
        let (pos, region, populated) = (gs.location.star_pos, gs.exploration.region_of(&name), gs.location.info.population > 0);
        let job = Job::spawn(ctx, move || {
            let ctx = PlanetCtx { system: &name, pos, region: region.as_deref(), populated, own: own.as_ref() };
            system_bodies::survey(&spansh, &rt, db.as_ref(), address, &ctx)
        });
        self.asking = Some((address, job));
    }

    /// What was found in the system at `address`; None while it's asked, or when it wasn't.
    fn of(&self, address: u64) -> Option<&Survey> {
        self.known.as_ref().filter(|(a, _)| *a == address).map(|(_, s)| s)
    }

    fn asking(&self, address: u64) -> bool {
        self.asking.as_ref().is_some_and(|(a, _)| *a == address)
    }
}

/// The planets and moons known in `sys` that you haven't scanned yet, the most valuable biology first.
fn not_scanned<'a>(survey: &'a Survey, sys: &SystemScan) -> Vec<&'a KnownPlanet> {
    survey.planets.iter().filter(|p| !sys.bodies.get(&p.id).is_some_and(|b| b.has_scan)).collect()
}

/// The panel, under the system's cards: asking, then what others shared of the bodies you haven't scanned. Nothing
/// when nothing was asked about `sys`, or once you've scanned every body it listed.
pub(super) fn panel(ui: &mut Ui, sys: &SystemScan, k: &KnownBodies) {
    let survey = k.of(sys.address);
    if survey.is_none() && !k.asking(sys.address) {
        return;
    }
    let left = survey.map(|s| not_scanned(s, sys)).unwrap_or_default();
    if survey.is_some_and(|s| !s.planets.is_empty()) && left.is_empty() {
        return;
    }
    let note = if left.is_empty() {
        "What Spansh and EDDN already know of the planets here, before your scans.".to_string()
    } else {
        format!("{} you haven't scanned yet, as others shared them: biology first, the most valuable first.", count(left.len(), "planet or moon", "planets and moons"))
    };
    widgets::page_gap(ui);
    widgets::panel(ui, "Known before you scan", &note, |_| {}, |ui| {
        let Some(s) = survey else {
            widgets::loading(ui, true, "Asking Spansh and the EDDN archive…", "", |_| {});
            return;
        };
        if left.is_empty() {
            match &s.spansh {
                Some(NoDump::Unknown(_)) => empty(ui, icon::SPARKLE, "Nobody has shared this system's planets", "Spansh doesn't know the system and no scan of its planets came over EDDN: you may be the first to scan them."),
                Some(NoDump::Failed(e)) => empty(ui, icon::CLOUD_SLASH, "Spansh didn't answer", &format!("{e}. It's asked again the next time you enter the system.")),
                None => empty(ui, icon::PLANET, "Nothing notable known here", "No landable planet, biology, or Earth-like, water, ammonia or terraformable world is known in this system yet."),
            }
            return;
        }
        if let Some(NoDump::Failed(e)) = &s.spansh {
            widgets::banner(ui, Tone::Warn, "Spansh didn't answer: only the galaxy database's bodies are listed.", &format!("{e}. It's asked again the next time you enter the system."));
            widgets::block_gap(ui);
        }
        table(ui, sys, &left);
        widgets::block_gap(ui);
        let mut sources = "From the galaxy database (your journal and EDDN) and Spansh (spansh.co.uk). Species are predicted from each body's physics: chances, not finds. Footfall comes from the game's flag in scans shared since September 2025, which not every program keeps, so it's often not known; \"probably nobody\" means Spansh has nothing on the body since before Odyssey (May 2021).".to_string();
        if s.looked_up > 0 {
            sources.push_str(&format!(" The footfall of {} was looked up in archived EDDN scans (EDGalaxyData).", count(s.looked_up, "biology body", "biology bodies")));
        }
        footnote(ui, &sources);
    });
}

/// The bodies: the name over what it is, its distance, what its species are likely to pay, its footfall, and its
/// likely species (or signals) one per line, the row as tall as they need.
fn table(ui: &mut Ui, sys: &SystemScan, planets: &[&KnownPlanet]) {
    let ctx = ui.ctx().clone();
    let lines: Vec<Vec<(String, String)>> = planets.iter().map(|p| species_lines(p)).collect();
    let now = nexus_journal::Timestamp::now().0;
    widgets::table(ui, "exploration-known", |t| {
        t.vscroll(false)
            .column(Column::exact(200.0).clip(true))
            .column(Column::exact(80.0))
            .column(Column::exact(92.0))
            .column(Column::exact(190.0).clip(true))
            .column(widgets::flex_column(220.0))
            .header(HEAD, |mut h| {
                h.col(|ui| th(ui, "Body"));
                h.col(|ui| widgets::right(ui, |ui| th(ui, "Distance")));
                h.col(|ui| widgets::right(ui, |ui| th(ui, "Biology")));
                h.col(|ui| {
                    ui.add_space(TAGS_LEAD);
                    th(ui, "Footfall");
                });
                h.col(|ui| th(ui, "Likely species"));
            })
            .body(|body| {
                let width = body.widths().get(4).copied().unwrap_or(220.0);
                let heights: Vec<f32> = lines.iter().map(|l| (lines_height(&ctx, l, width) + 2.0 * space::S12).max(ROW)).collect();
                body.heterogeneous_rows(heights.into_iter(), |mut row| {
                    let i = row.index();
                    let p = planets[i];
                    row.col(|ui| {
                        let short = p.name.strip_prefix(&sys.name).map(str::trim).filter(|n| !n.is_empty()).unwrap_or(&p.name);
                        two_lines(ui, short, &kind(p));
                    });
                    row.col(|ui| {
                        let ls = p.distance_ls.map_or("—".to_string(), |d| format!("{} ls", super::group(d.max(0.0).round() as usize)));
                        widgets::td_num(ui, ls);
                    });
                    row.col(|ui| {
                        let r = if p.expected_cr > 0 { widgets::td_num(ui, VALUE.text(short_credits(p.expected_cr))) } else { widgets::td_num(ui, role::SECONDARY.text("—")) };
                        if p.expected_cr > 0 {
                            r.on_hover_text(value_tip(p));
                        }
                    });
                    row.col(|ui| {
                        ui.add_space(TAGS_LEAD);
                        let (status, under) = footfall_text(p, now);
                        two_lines(ui, &status, &under);
                    });
                    row.col(|ui| lines_cell(ui, &lines[i], width));
                });
            });
    });
}

/// "HMC · landable · terraformable", in the Bodies table's words.
fn kind(p: &KnownPlanet) -> String {
    let mut parts: Vec<&str> = vec![p.class.as_deref().map_or("Planet", nexus_data::exploration::short_planet_class)];
    if p.landable == Some(true) {
        parts.push("landable");
    }
    if p.terraformable {
        parts.push("terraformable");
    }
    parts.join(" · ")
}

/// Each likely species with its chance and what it pays; signals without a prediction say so.
fn species_lines(p: &KnownPlanet) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = p
        .species
        .iter()
        .map(|x| (x.species.clone(), format!("{:.0}% · {}", x.likelihood * 100.0, short_credits(nexus_data::bio_predict::payout(x.value, p.bonus)))))
        .collect();
    if p.bio > 0 && out.is_empty() {
        out.push((count(p.bio as usize, "biological signal", "biological signals"), "too little known to predict the species".into()));
    }
    if p.geo > 0 {
        out.push((count(p.geo as usize, "geological signal", "geological signals"), String::new()));
    }
    if out.is_empty() {
        out.push(("No signals known".into(), String::new()));
    }
    out
}

fn value_tip(p: &KnownPlanet) -> String {
    let base = "What its likely species pay together, each weighted by its chance";
    if p.bonus {
        format!("{base}, with the first-logged bonus (5×): nobody is known to have set foot on it")
    } else {
        format!("{base}, without the first-logged bonus (5×), which only a body nobody has set foot on can pay")
    }
}

/// The footfall as a status over where it comes from and how old it is.
fn footfall_text(p: &KnownPlanet, now: i64) -> (String, String) {
    if p.landable == Some(false) {
        return ("Not landable".into(), String::new());
    }
    let age = |at: i64| if at > 0 { format!(" · {}", widgets::age_text(now - at)) } else { String::new() };
    match p.footfall {
        Footfall::Populated => ("Not possible".into(), "populated system".into()),
        Footfall::Known { seen, source } => {
            let status = if seen.value { "Someone has landed" } else { "Nobody had landed" };
            (status.into(), format!("{}{}", source_label(source), age(seen.at_unix)))
        }
        Footfall::Landed => ("You have walked here".into(), "your journal".into()),
        Footfall::Yours { .. } => ("Your first footfall".into(), "your journal".into()),
        Footfall::PreOdyssey { last } => ("Probably nobody".into(), format!("Spansh{}", age(last))),
        Footfall::Unknown => ("Not known".into(), "in no shared scan".into()),
    }
}

fn source_label(source: Source) -> &'static str {
    match source {
        Source::Journal => "your journal",
        Source::Eddn => "EDDN",
        Source::EddnArchive => "EDDN archive",
        Source::Spansh => "Spansh",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nexus_galaxy::Seen;
    use nexus_journal::Timestamp;

    fn planet(id: u32, bio: u32, footfall: Footfall) -> KnownPlanet {
        KnownPlanet {
            id,
            name: format!("Test {id}"),
            class: Some("Rocky body".into()),
            distance_ls: Some(100.0),
            landable: Some(true),
            terraformable: false,
            bio,
            geo: 0,
            species: Vec::new(),
            expected_cr: 0,
            bonus: false,
            footfall,
        }
    }

    /// Bodies you've scanned leave the list; it's asked only with the setting on, and forgotten when it's switched off.
    #[test]
    fn lists_what_you_havent_scanned_and_only_when_asked() {
        let mut gs = GameState::default();
        gs.exploration.system_mut(7, "Test", Timestamp(1)).body_mut(1, "Test 1").has_scan = true;
        let sys = &gs.exploration.systems[&7];
        let survey = Survey { planets: vec![planet(1, 1, Footfall::Unknown), planet(2, 0, Footfall::Unknown)], ..Survey::default() };
        assert_eq!(not_scanned(&survey, sys).iter().map(|p| p.id).collect::<Vec<_>>(), vec![2]);

        let ctx = egui::Context::default();
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime");
        let spansh = Spansh::new();
        gs.location.system_address = 7;
        let mut k = KnownBodies { known: Some((7, survey)), asking: None };
        assert!(k.of(7).is_some());
        k.follow(&ctx, &gs, false, &spansh, rt.handle(), None);
        assert!(k.of(7).is_none() && !k.asking(7), "switched off: nothing asked, nothing kept");
    }

    /// Where the footfall comes from and how old it is; nothing about it on a body you can't land on.
    #[test]
    fn footfall_says_its_source_and_age() {
        let now = 1_765_000_000;
        let seen = Footfall::Known { seen: Seen { value: false, at_unix: now - 3 * 86_400 }, source: Source::Eddn };
        assert_eq!(footfall_text(&planet(1, 1, seen), now), ("Nobody had landed".into(), "EDDN · 3 d ago".into()));
        assert_eq!(footfall_text(&planet(1, 1, Footfall::Unknown), now).0, "Not known");
        assert_eq!(footfall_text(&planet(1, 1, Footfall::PreOdyssey { last: now - 1_000 * 86_400 }), now), ("Probably nobody".into(), "Spansh · 1000 d ago".into()));
        let rock = KnownPlanet { landable: Some(false), ..planet(1, 0, Footfall::Unknown) };
        assert_eq!(footfall_text(&rock, now).0, "Not landable");
        assert_eq!(species_lines(&planet(1, 2, Footfall::Unknown))[0].0, "2 biological signals");
    }
}
