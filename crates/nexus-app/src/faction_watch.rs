//! The minor faction the commander follows (BGS & Powerplay › Faction), without its UI: tells the galaxy database which
//! factions to keep the history of, from the start of every run whether the page is opened or not, and loads the
//! faction's overview and the picker's search on worker threads (`jobs`). Nothing here goes online.

use crate::jobs::Job;
use nexus_galaxy::GalaxyDb;
use nexus_galaxy::faction::{FactionHit, FactionOverview, FactionQuery, tick_day};
use nexus_journal::Timestamp;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How often the overview is loaded again while the tab shows: the live feed keeps adding reports.
const REFRESH: Duration = Duration::from_secs(60);
/// How long the search text stands still before it's searched.
const DEBOUNCE: Duration = Duration::from_millis(250);
/// Tick days of history in an overview, today included.
const DAYS: usize = 30;
/// Factions the picker lists.
const HITS: usize = 20;

const NO_DATABASE: &str = "The galaxy database isn't open: Market › Database says why.";
const OPENING: &str = "The galaxy database is still opening: the faction shows once it's open.";
/// Why a load or search that ended without an answer (its thread panicked) has nothing.
const LOST: &str = "it stopped unexpectedly; crash.log in the data folder says why";

/// What an overview answers.
#[derive(Debug, Clone, PartialEq)]
struct Asked {
    faction: String,
    origin: Option<[f64; 3]>,
    today: i64,
}

/// What the database was told to follow: the faction, its rivals, the tick hour.
type Followed = (Option<String>, Vec<String>, u32);
/// A finished load: what it answers, and the overview or why there's none.
type Loaded = (Asked, Result<(Arc<FactionOverview>, Vec<String>), String>);
/// A finished search: its text, and the factions found or why there are none.
type Found = (String, Result<Vec<FactionHit>, String>);

pub struct FactionWatch {
    db: Option<GalaxyDb>,
    followed: Option<Followed>,
    load: Option<Job<Loaded>>,
    /// The last overview asked for, and when.
    asked: Option<(Asked, Instant)>,
    overview: Option<Arc<FactionOverview>>,
    /// The systems the faction is known to be in only by name (a factions dump), which the overview leaves out.
    without_figures: Vec<String>,
    error: Option<String>,
    search_job: Option<Job<Found>>,
    /// The search text last typed, and since when.
    typed: Option<(String, Instant)>,
    /// The text `hits` answer.
    searched: String,
    hits: Vec<FactionHit>,
    /// Why the last search found nothing for want of a database (or the database's error), not of a faction.
    search_error: Option<String>,
    /// A screenshot run's sample: shown as it is, nothing is asked of the database.
    sample: bool,
}

impl FactionWatch {
    /// The database once it's open ([`crate::market::MarketService::poll`]): told again what to follow, in case it
    /// changed while the database opened.
    pub fn set_db(&mut self, db: GalaxyDb) {
        if !self.sample
            && let Some(f) = &self.followed
        {
            db.follow_factions(f.0.iter().chain(&f.1).cloned().collect(), f.2);
        }
        self.db = Some(db);
    }

    /// The factions [`Self::follow`] was last given and the tick hour, as the database is told them.
    pub fn followed(&self) -> Option<(Vec<String>, u32)> {
        self.followed.as_ref().map(|f| (f.0.iter().chain(&f.1).cloned().collect(), f.2))
    }

    /// `db`: the app's galaxy database (`MarketService::db`), `None` while it opens or when it couldn't be opened.
    pub fn new(db: Option<GalaxyDb>) -> Self {
        FactionWatch {
            db,
            followed: None,
            load: None,
            asked: None,
            overview: None,
            without_figures: Vec::new(),
            error: None,
            search_job: None,
            typed: None,
            searched: String::new(),
            hits: Vec::new(),
            search_error: None,
            sample: false,
        }
    }

    /// Follows `faction` and its `rivals` (the database keeps their systems' history from now on). Cheap enough for
    /// every frame: acts only when something changed. Another faction drops the overview shown.
    pub fn follow(&mut self, faction: Option<&str>, rivals: &[String], tick_hour_utc: u32) {
        let faction = faction.map(str::trim).filter(|f| !f.is_empty()).map(str::to_string);
        let mut others: Vec<String> = Vec::new();
        // Rivals are followed with a faction, never without one: after Stop following, no new tick is kept of its
        // systems (a rival's would keep every faction of the systems it shares with it).
        let rivals = if faction.is_some() { rivals } else { &[] };
        for r in rivals.iter().map(|r| r.trim()).filter(|r| !r.is_empty()) {
            let same = |x: &str| x.eq_ignore_ascii_case(r);
            if !faction.as_deref().is_some_and(same) && !others.iter().any(|o| same(o)) {
                others.push(r.to_string());
            }
        }
        let next: Followed = (faction, others, tick_hour_utc.min(23));
        if self.followed.as_ref() == Some(&next) {
            return;
        }
        let another = self.followed.as_ref().is_none_or(|f| f.0 != next.0);
        if another && !self.sample {
            self.overview = None;
            self.without_figures.clear();
            self.error = None;
            self.asked = None;
            self.load = None;
        }
        if !self.sample
            && let Some(db) = &self.db
        {
            db.follow_factions(next.0.iter().chain(&next.1).cloned().collect(), next.2);
        }
        self.followed = Some(next);
    }

    /// Call every frame while the tab shows: loads the overview when none is loaded yet, every minute, when the origin
    /// (the ship's system) or the tick day changes; takes a finished load.
    pub fn poll(&mut self, ctx: &egui::Context, origin: Option<[f64; 3]>) {
        if self.sample {
            return;
        }
        let Some((Some(faction), _, tick_hour)) = self.followed.clone() else { return };
        // A load whose thread panicked answers with an error for what was asked, so it's tried again on time.
        let lost = || (self.asked.as_ref().map_or_else(|| Asked { faction: faction.clone(), origin, today: 0 }, |(a, _)| a.clone()), Err(LOST.to_string()));
        if let Some(job) = self.load.as_mut()
            && let Some((asked, result)) = job.poll_or(lost)
        {
            self.load = None;
            if asked.faction == faction {
                match result {
                    Ok((o, without_figures)) => {
                        self.overview = Some(o);
                        self.without_figures = without_figures;
                        self.error = None;
                    }
                    Err(e) => self.error = Some(format!("Couldn't load {faction}: {e}")),
                }
            }
        }
        let Some(db) = self.db.clone() else {
            let opening = crate::market::db_opening();
            self.error = Some(if opening { OPENING } else { NO_DATABASE }.to_string());
            if opening {
                ctx.request_repaint_after(Duration::from_millis(250));
            }
            return;
        };
        if self.error.as_deref() == Some(OPENING) {
            self.error = None;
        }
        let asked = Asked { faction, origin, today: tick_day(Timestamp::now().0, tick_hour) };
        let stale = self.asked.as_ref().is_none_or(|(a, at)| *a != asked || at.elapsed() >= REFRESH);
        if stale && self.load.is_none() {
            let q = FactionQuery { faction: asked.faction.clone(), origin, today: asked.today, days: DAYS };
            let answers = asked.clone();
            self.load = Some(Job::spawn(ctx, move || {
                let loaded = db.faction_overview(&q).and_then(|o| Ok((Arc::new(o), db.faction_without_figures(&q.faction)?)));
                (answers, loaded.map_err(|e| e.to_string()))
            }));
            self.asked = Some((asked, Instant::now()));
        }
        ctx.request_repaint_after(REFRESH);
    }

    /// The followed faction's overview, the last one loaded.
    pub fn overview(&self) -> Option<&Arc<FactionOverview>> {
        self.overview.as_ref()
    }

    /// The systems the followed faction is known to be in only by name, with no influence figure (Spansh's factions
    /// dump gives none and dates nothing), by name: the overview leaves them out rather than show 0 %.
    // For the Faction page, which is to say how many systems it leaves out (its own change).
    #[allow(dead_code)]
    pub fn without_figures(&self) -> &[String] {
        &self.without_figures
    }

    /// An overview is being loaded.
    pub fn loading(&self) -> bool {
        self.load.is_some()
    }

    /// Why the last load failed (or that the database isn't open), until one succeeds.
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Call every frame while the picker shows, with its text: searches once the text has stood still a moment, one
    /// search at a time, the latest text last. An empty text clears the list.
    pub fn search(&mut self, ctx: &egui::Context, text: &str) {
        // A search whose thread panicked answers for the text it was likely given, with why there's nothing.
        let lost = || (self.typed.as_ref().map(|(t, _)| t.clone()).unwrap_or_default(), Err(LOST.to_string()));
        if let Some(job) = self.search_job.as_mut()
            && let Some((searched, result)) = job.poll_or(lost)
        {
            self.search_job = None;
            self.search_error = result.as_ref().err().cloned();
            self.hits = result.unwrap_or_else(|e| {
                tracing::warn!(error = %e, "faction search failed");
                Vec::new()
            });
            self.searched = searched;
        }
        let text = text.trim();
        if text.is_empty() || self.sample {
            self.typed = None;
            self.searched.clear();
            self.hits.clear();
            self.search_error = None;
            return;
        }
        if self.typed.as_ref().is_none_or(|(t, _)| t != text) {
            self.typed = Some((text.to_string(), Instant::now()));
        }
        let Some((typed, since)) = &self.typed else { return };
        if *typed == self.searched || self.search_job.is_some() {
            return;
        }
        let wait = DEBOUNCE.saturating_sub(since.elapsed());
        if !wait.is_zero() {
            ctx.request_repaint_after(wait);
            return;
        }
        let typed = typed.clone();
        let Some(db) = self.db.clone() else {
            if crate::market::db_opening() {
                // Searched once it's open.
                ctx.request_repaint_after(Duration::from_millis(250));
                return;
            }
            // Nothing to search: answered, with nothing found for want of a database (`search_error`), not of a faction.
            self.searched = typed;
            self.hits.clear();
            self.search_error = Some(NO_DATABASE.to_string());
            return;
        };
        self.search_job = Some(Job::spawn(ctx, move || {
            let hits = db.faction_search(&typed, HITS).map_err(|e| e.to_string());
            (typed, hits)
        }));
    }

    /// The factions found for the last text searched (most systems first).
    pub fn hits(&self) -> &[FactionHit] {
        &self.hits
    }

    /// Why the last text searched found nothing when that isn't for want of a faction of that name: no galaxy database
    /// (or the database's own error). None when the search ran, or none has yet.
    // For the Faction page's picker, which is to say so instead of "No faction of that name" (its own change).
    #[allow(dead_code)]
    pub fn search_error(&self) -> Option<&str> {
        self.search_error.as_deref()
    }

    /// A search is waiting or running for the text typed: `hits` may still answer an earlier one.
    pub fn searching(&self) -> bool {
        self.search_job.is_some() || self.typed.as_ref().is_some_and(|(t, _)| *t != self.searched)
    }

    /// Screenshot runs: show `overview` and never ask the database anything.
    pub fn set_sample(&mut self, overview: Arc<FactionOverview>) {
        self.sample = true;
        self.overview = Some(overview);
        self.error = None;
        self.load = None;
        self.search_job = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Stop following stops the rivals too: nothing of the faction's systems is kept until it is followed again, when
    /// its rivals come back with it.
    #[test]
    fn rivals_go_with_the_faction() {
        let mut w = FactionWatch::new(None);
        let rivals = vec!["Rival One".to_string()];
        w.follow(Some("Mother Gaia"), &rivals, 0);
        assert_eq!(w.followed(), Some((vec!["Mother Gaia".to_string(), "Rival One".to_string()], 0)));
        w.follow(None, &rivals, 0);
        assert_eq!(w.followed(), Some((Vec::new(), 0)), "nothing followed");
        w.follow(Some("Mother Gaia"), &rivals, 0);
        assert_eq!(w.followed().map(|f| f.0.len()), Some(2));
    }

    /// No galaxy database: a search says so, never that there's no faction of that name.
    #[test]
    fn a_search_without_a_database_says_why() {
        let ctx = egui::Context::default();
        let mut w = FactionWatch::new(None);
        w.search(&ctx, "Gaia");
        std::thread::sleep(DEBOUNCE + Duration::from_millis(20));
        w.search(&ctx, "Gaia");
        if !crate::market::db_opening() {
            assert!(w.hits().is_empty() && !w.searching());
            assert_eq!(w.search_error(), Some(NO_DATABASE));
        }
        w.search(&ctx, "");
        assert_eq!(w.search_error(), None);
    }
}
