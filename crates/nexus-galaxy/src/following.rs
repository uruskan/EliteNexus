//! Following minor factions (BGS & Powerplay › Faction): what the writer keeps of the systems a followed faction is in
//! (`faction_history`, `conflict_history`), and the queries behind the page (types in [`crate::faction`]).
//!
//! Only systems holding a followed faction are kept, every faction of such a system at each tick day it was reported:
//! the last report of the day wins, an older one never overwrites it. Everything else (most of the ~1M faction rows a
//! full database holds) stores nothing: the history grows by about 200 rows a month for each system a followed faction
//! or rival is in (some 66,000 a month for a faction in 316 systems), and is pruned after 400 days.

use crate::conflicts::states_in_conflict;
use crate::error::Result;
use crate::faction::{FactionConflict, FactionHit, FactionOverview, FactionQuery, FactionStanding, FactionSystem, tick_day};
use crate::model::{ConflictKind, ConflictStatus, ConflictUpdate, FactionUpdate};
use crate::query::{json_strings, opt_pos};
use crate::util::{dist, now_unix};
use rusqlite::{Connection, OptionalExtension, params};
use std::collections::BTreeMap;

/// How many tick days of history are kept (pruned hourly with the price history).
pub(crate) const KEEP_DAYS: i64 = 400;

// ---------------------------------------------------------------------------------------------
// Writer side
// ---------------------------------------------------------------------------------------------

/// The factions the writer follows and the tick hour their days start at. Names compare without case (ASCII, as
/// SQLite's `LIKE` does).
#[derive(Debug, Default)]
pub(crate) struct Following {
    names: Vec<String>,
    tick_hour: u32,
}

impl Following {
    /// Replaces the followed names (and the tick hour); returns those not followed before, which get what's stored
    /// now ([`backfill`]).
    pub fn set(&mut self, names: &[String], tick_hour: u32) -> Vec<String> {
        let mut next: Vec<String> = Vec::new();
        for n in names.iter().map(|n| n.trim()).filter(|n| !n.is_empty()) {
            if !next.iter().any(|m| m.eq_ignore_ascii_case(n)) {
                next.push(n.to_string());
            }
        }
        let new = next.iter().filter(|n| !self.follows(n)).cloned().collect();
        self.names = next;
        self.tick_hour = tick_hour.min(23);
        new
    }

    fn follows(&self, name: &str) -> bool {
        let name = name.trim();
        self.names.iter().any(|n| n.eq_ignore_ascii_case(name))
    }

    /// The tick day of a moment.
    pub fn day(&self, unix: i64) -> i64 {
        tick_day(unix, self.tick_hour)
    }

    /// The oldest tick day kept.
    pub fn oldest_day(&self) -> i64 {
        self.day(now_unix()) - KEEP_DAYS
    }
}

/// Keeps one faction's influence (0..=1) at a tick day. The newest report of the day wins; one as new as the kept one
/// only marks it the commander's own (an EDDN copy of their own jump, the same report, must not unmark it).
pub(crate) fn keep_faction(conn: &Connection, system_id64: i64, faction: &str, day: i64, influence: f64, updated: i64, own: bool) -> Result<()> {
    conn.prepare_cached(
        "INSERT INTO faction_history (system_id64, faction, day, influence, updated, own) VALUES (?1, ?2, ?3, ?4, ?5, ?6) \
         ON CONFLICT (system_id64, faction, day) DO UPDATE SET influence = excluded.influence, updated = excluded.updated, own = excluded.own \
         WHERE excluded.updated > faction_history.updated OR (excluded.updated = faction_history.updated AND excluded.own > faction_history.own)",
    )?
    .execute(params![system_id64, faction, day, influence, updated, i64::from(own)])?;
    Ok(())
}

/// Keeps one conflict's days won at a tick day, as [`keep_faction`] does.
#[allow(clippy::too_many_arguments)]
pub(crate) fn keep_conflict(conn: &Connection, system_id64: i64, faction1: &str, faction2: &str, day: i64, won: (u32, u32), status: &str, updated: i64) -> Result<()> {
    conn.prepare_cached(
        "INSERT INTO conflict_history (system_id64, faction1, faction2, day, won1, won2, status, updated) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8) \
         ON CONFLICT (system_id64, faction1, faction2, day) DO UPDATE SET won1 = excluded.won1, won2 = excluded.won2, status = excluded.status, \
         updated = excluded.updated WHERE excluded.updated > conflict_history.updated",
    )?
    .execute(params![system_id64, faction1, faction2, day, won.0, won.1, status, updated])?;
    Ok(())
}

/// Keeps a report of a system that holds a followed faction: each of its factions with an influence, and its conflicts
/// when the report carries the game's list, at the report's tick day. Called for every report that lists a system's
/// factions, an older one than the stored too (its day may have none). A system without a followed faction, a report
/// without a time (a dump that doesn't date it) or older than [`KEEP_DAYS`] keeps nothing.
pub(crate) fn keep_report(conn: &Connection, following: &Following, system_id64: i64, ts: i64, own: bool, factions: &[FactionUpdate], conflicts: Option<&[ConflictUpdate]>) -> Result<()> {
    if ts <= 0 || following.names.is_empty() || !factions.iter().any(|f| following.follows(&f.name)) {
        return Ok(());
    }
    let day = following.day(ts);
    if day < following.oldest_day() {
        return Ok(());
    }
    for f in factions {
        let name = f.name.trim();
        if let Some(influence) = f.influence.filter(|_| !name.is_empty()) {
            keep_faction(conn, system_id64, name, day, influence, ts, own)?;
        }
    }
    for c in conflicts.into_iter().flatten() {
        let [a, b] = &c.sides;
        let (fa, fb) = (a.faction.trim(), b.faction.trim());
        if fa.is_empty() || fb.is_empty() || fa == fb {
            continue;
        }
        keep_conflict(conn, system_id64, fa, fb, day, (a.won_days, b.won_days), c.status.token(), ts)?;
    }
    Ok(())
}

/// Keeps what is stored now of the systems a newly followed faction is in: every faction of each, at the tick day of
/// its own report, so day one already has a point wherever a report is fresh (and an older day where it isn't). The
/// upserts keep the newest report of each day, so running it again (each start follows anew) changes nothing. Returns
/// how many systems it looked at.
pub(crate) fn backfill(conn: &Connection, following: &Following, faction: &str) -> Result<usize> {
    let Some(name) = stored_name(conn, faction)? else { return Ok(0) };
    let ids: Vec<i64> = conn
        .prepare_cached("SELECT system_id64 FROM system_factions WHERE faction = ?1")?
        .query_map([&name], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let oldest = following.oldest_day();
    let mut factions = conn.prepare_cached("SELECT faction, influence, updated, COALESCE(own, 0) FROM system_factions WHERE system_id64 = ?1")?;
    let mut conflicts = conn.prepare_cached("SELECT faction1, faction2, status, won1, won2, updated FROM system_conflicts WHERE system_id64 = ?1")?;
    for &id in &ids {
        let rows = factions.query_map([id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<f64>>(1)?, r.get::<_, i64>(2)?, r.get::<_, i64>(3)? != 0)))?;
        for row in rows {
            let (faction, influence, updated, own) = row?;
            let day = following.day(updated);
            if let Some(influence) = influence
                && updated > 0
                && day >= oldest
            {
                keep_faction(conn, id, &faction, day, influence, updated, own)?;
            }
        }
        let rows = conflicts.query_map([id], |r| {
            let won = |i: usize| -> rusqlite::Result<u32> { Ok(r.get::<_, i64>(i)?.clamp(0, 99) as u32) };
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, (won(3)?, won(4)?), r.get::<_, i64>(5)?))
        })?;
        for row in rows {
            let (f1, f2, status, won, updated) = row?;
            let day = following.day(updated);
            if updated > 0 && day >= oldest {
                keep_conflict(conn, id, &f1, &f2, day, won, &status, updated)?;
            }
        }
    }
    Ok(ids.len())
}

/// Removes history older than [`KEEP_DAYS`]; returns how many rows went.
pub(crate) fn prune(conn: &Connection, following: &Following) -> Result<usize> {
    let oldest = following.oldest_day();
    let n = conn.execute("DELETE FROM faction_history WHERE day < ?1", [oldest])?;
    Ok(n + conn.execute("DELETE FROM conflict_history WHERE day < ?1", [oldest])?)
}

// ---------------------------------------------------------------------------------------------
// Queries
// ---------------------------------------------------------------------------------------------

/// `text` for a `LIKE … ESCAPE '\'` pattern: its own `%`, `_` and `\` taken literally.
fn escape_like(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if matches!(c, '%' | '_' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// A faction's name as stored: as given when it is, else the spelling of the most systems that match it without
/// case. The exact lookup reads the `system_factions_faction` index; the other scans it whole (~100 ms on a million
/// rows), so it runs only for a name typed in another case.
fn stored_name(conn: &Connection, faction: &str) -> Result<Option<String>> {
    let faction = faction.trim();
    if faction.is_empty() {
        return Ok(None);
    }
    if conn.prepare_cached("SELECT 1 FROM system_factions WHERE faction = ?1")?.exists([faction])? {
        return Ok(Some(faction.to_string()));
    }
    Ok(conn
        .prepare_cached("SELECT faction FROM system_factions WHERE faction LIKE ?1 ESCAPE '\\' GROUP BY faction ORDER BY COUNT(*) DESC, faction LIMIT 1")?
        .query_row([escape_like(faction)], |r| r.get(0))
        .optional()?)
}

/// Factions whose name holds `text` (any case), in the most systems first. The names come from one pass over the
/// `system_factions_faction` index (it covers the query: no table rows are read), the controlled systems from each
/// hit's own rows joined to `systems` by key, so a short text that matches every faction costs no more than a long one.
pub(crate) fn search(conn: &Connection, text: &str, limit: usize) -> Result<Vec<FactionHit>> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(Vec::new());
    }
    let mut hits: Vec<FactionHit> = conn
        .prepare_cached(
            "SELECT faction, COUNT(*) FROM system_factions WHERE faction LIKE ?1 ESCAPE '\\' \
             GROUP BY faction ORDER BY COUNT(*) DESC, faction LIMIT ?2",
        )?
        .query_map(params![format!("%{}%", escape_like(text)), limit.clamp(1, 1000) as i64], |r| {
            Ok(FactionHit { name: r.get(0)?, systems: r.get::<_, i64>(1)?.max(0) as usize, leads: 0 })
        })?
        .collect::<rusqlite::Result<_>>()?;
    let mut leads = conn.prepare_cached(
        "SELECT COUNT(*) FROM system_factions AS f CROSS JOIN systems AS sy ON sy.id64 = f.system_id64 \
         WHERE f.faction = ?1 AND sy.controlling_faction = ?1",
    )?;
    for h in &mut hits {
        h.leads = leads.query_row([&h.name], |r| r.get::<_, i64>(0))?.max(0) as usize;
    }
    Ok(hits)
}

/// A system the overview is building, with what it needs besides [`FactionSystem`].
struct Building {
    sys: FactionSystem,
    /// `systems.conflicts_updated`: the last report carried the game's conflict list.
    listed: bool,
    /// The followed faction's influence here is known (not only its presence, as a factions dump gives it).
    figures: bool,
}

/// The systems a faction is known to be in only by name, with no influence figure (Spansh's factions dump lists every
/// faction of a system without one, and dates nothing), by name: the ones [`overview`] leaves out.
pub(crate) fn without_figures(conn: &Connection, faction: &str) -> Result<Vec<String>> {
    let Some(name) = stored_name(conn, faction)? else { return Ok(Vec::new()) };
    Ok(conn
        .prepare_cached(
            "SELECT sy.name FROM system_factions AS me CROSS JOIN systems AS sy ON sy.id64 = me.system_id64 \
             WHERE me.faction = ?1 AND me.influence IS NULL ORDER BY sy.name",
        )?
        .query_map([&name], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?)
}

/// One faction in every system it is in: see [`FactionOverview`].
pub(crate) fn overview(conn: &Connection, q: &FactionQuery) -> Result<FactionOverview> {
    let days = q.days.max(1);
    let mut out = FactionOverview { faction: q.faction.trim().to_string(), today: q.today, ..FactionOverview::default() };
    let Some(name) = stored_name(conn, &q.faction)? else { return Ok(out) };
    out.faction.clone_from(&name);

    // Its systems (by the faction index), each with every faction there.
    let mut stmt = conn.prepare_cached(
        "SELECT sy.id64, sy.name, sy.x, sy.y, sy.z, sy.population, sy.conflicts_updated, \
                f.faction, f.influence, f.active_states, f.pending_states, f.updated, COALESCE(f.own, 0) \
         FROM system_factions AS me CROSS JOIN systems AS sy ON sy.id64 = me.system_id64 \
         CROSS JOIN system_factions AS f ON f.system_id64 = me.system_id64 \
         WHERE me.faction = ?1",
    )?;
    let mut systems: BTreeMap<i64, Building> = BTreeMap::new();
    let mut rows = stmt.query([&name])?;
    while let Some(r) = rows.next()? {
        let id: i64 = r.get(0)?;
        let b = systems.entry(id).or_insert_with(|| Building { sys: FactionSystem { id64: id as u64, ..FactionSystem::default() }, listed: false, figures: false });
        if b.sys.name.is_empty() {
            b.sys.name = r.get(1)?;
            b.sys.pos = opt_pos(r.get(2)?, r.get(3)?, r.get(4)?);
            b.sys.population = r.get::<_, Option<i64>>(5)?.map(|p| p.max(0) as u64);
            b.listed = r.get::<_, Option<i64>>(6)?.is_some();
        }
        // A faction known here only by name (a factions dump's presence: no influence, no time) has no figure: it is
        // left out rather than shown at 0 %, and so is a system where the followed faction is known only so.
        let Some(influence) = r.get::<_, Option<f64>>(8)? else { continue };
        let faction: String = r.get(7)?;
        b.figures |= faction == name;
        let (updated, own): (i64, bool) = (r.get(11)?, r.get::<_, i64>(12)? != 0);
        // The system's latest report, and whether it was the commander's (rows of one report share its time).
        if updated > b.sys.updated_unix {
            (b.sys.updated_unix, b.sys.own_report) = (updated, own);
        } else if updated == b.sys.updated_unix {
            b.sys.own_report |= own;
        }
        b.sys.factions.push(FactionStanding {
            name: faction,
            influence: influence * 100.0,
            active_states: json_strings(r.get(9)?),
            pending_states: json_strings(r.get(10)?),
            history: vec![None; days],
        });
    }
    drop(rows);
    systems.retain(|_, b| b.figures);

    let first = q.today - days as i64 + 1;
    let mut history = conn.prepare_cached("SELECT day, influence FROM faction_history WHERE system_id64 = ?1 AND faction = ?2 AND day BETWEEN ?3 AND ?4")?;
    let mut listed = conn.prepare_cached(
        "SELECT faction1, faction2, kind, status, stake1, stake2, won1, won2 FROM system_conflicts \
         WHERE system_id64 = ?1 AND status IN ('active', 'pending')",
    )?;
    let mut won = conn.prepare_cached(
        "SELECT day, faction1 = ?2, won1, won2 FROM conflict_history \
         WHERE system_id64 = ?1 AND ((faction1 = ?2 AND faction2 = ?3) OR (faction1 = ?3 AND faction2 = ?2)) AND day BETWEEN ?4 AND ?5",
    )?;
    let at = |day: i64| usize::try_from(q.today - day).ok().filter(|i| *i < days);
    for (&id, b) in &mut systems {
        let sys = &mut b.sys;
        sys.factions.sort_by(|a, b| b.influence.total_cmp(&a.influence).then_with(|| a.name.cmp(&b.name)));
        for f in &mut sys.factions {
            let rows = history.query_map(params![id, f.name, first, q.today], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Option<f64>>(1)?)))?;
            for row in rows {
                let (day, influence) = row?;
                if let Some(i) = at(day) {
                    f.history[i] = influence.map(|v| v * 100.0);
                }
            }
        }
        sys.conflicts = if b.listed { listed_conflicts(&mut listed, id, &name)? } else { derived_conflicts(sys, &name) };
        // A report says what was true then. A conflict it shows that can't still be running is left out: a faction in
        // 300 systems has most of them last reported weeks ago, and every war seen then would read as a war now.
        let age_days = q.today - sys.updated_unix.div_euclid(86_400);
        sys.conflicts.retain(|c| may_still_run(c, age_days));
        for c in &mut sys.conflicts {
            c.won_history = vec![None; days];
            if c.opponent.is_empty() {
                continue;
            }
            let rows = won.query_map(params![id, name, c.opponent, first, q.today], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, bool>(1)?, r.get::<_, i64>(2)?.clamp(0, 99) as u32, r.get::<_, i64>(3)?.clamp(0, 99) as u32))
            })?;
            for row in rows {
                let (day, mine_first, w1, w2) = row?;
                if let Some(i) = at(day) {
                    c.won_history[i] = Some(if mine_first { (w1, w2) } else { (w2, w1) });
                }
            }
        }
        if let (Some(o), Some(p)) = (q.origin, sys.pos) {
            sys.distance_ly = dist(o, p);
        }
    }

    out.systems = systems.into_values().map(|b| b.sys).collect();
    // Nearest first; a system without a known position last.
    out.systems.sort_by(|a, b| a.pos.is_none().cmp(&b.pos.is_none()).then(a.distance_ly.total_cmp(&b.distance_ly)).then_with(|| a.name.cmp(&b.name)));
    out.history_since = conn.prepare_cached("SELECT MIN(day) FROM faction_history WHERE faction = ?1")?.query_row([&name], |r| r.get(0))?;
    Ok(out)
}

/// The followed faction's active and pending conflicts from the game's own list, its side first.
fn listed_conflicts(stmt: &mut rusqlite::CachedStatement<'_>, id: i64, me: &str) -> Result<Vec<FactionConflict>> {
    let rows = stmt.query_map([id], |r| {
        Ok((
            [r.get::<_, String>(0)?, r.get::<_, String>(1)?],
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
            [r.get::<_, Option<String>>(4)?, r.get::<_, Option<String>>(5)?],
            [r.get::<_, i64>(6)?.clamp(0, 99) as u32, r.get::<_, i64>(7)?.clamp(0, 99) as u32],
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let ([f1, f2], kind, status, [s1, s2], [w1, w2]) = row?;
        let Some(kind) = ConflictKind::parse(&kind) else { continue };
        let (opponent, my_stake, their_stake, won) = if f1.eq_ignore_ascii_case(me) {
            (f2, s1, s2, (w1, w2))
        } else if f2.eq_ignore_ascii_case(me) {
            (f1, s2, s1, (w2, w1))
        } else {
            continue;
        };
        out.push(FactionConflict { kind, status: ConflictStatus::parse(&status), opponent, won: Some(won), my_stake, their_stake, won_history: Vec::new() });
    }
    sort_conflicts(&mut out);
    Ok(out)
}

/// The followed faction's conflicts worked out from the faction states, for a system whose last report came without
/// the game's list (a dump, a sender that dropped it): each war, civil war or election it is in, active or pending,
/// against the other faction in the same state. Where several are (two wars in one system), the one closest to it in
/// influence: the game starts a conflict between factions whose influence has come level. None in that state leaves
/// the opponent empty. No stakes or days won: the states don't say.
fn derived_conflicts(sys: &FactionSystem, me: &str) -> Vec<FactionConflict> {
    let Some(mine) = sys.mine(me) else { return Vec::new() };
    let mut out = Vec::new();
    for (kind, status) in states_in_conflict(&mine.active_states, &mine.pending_states) {
        let opponent = sys
            .factions
            .iter()
            .filter(|f| !f.name.eq_ignore_ascii_case(me) && states_in_conflict(&f.active_states, &f.pending_states).contains(&(kind, status)))
            .min_by(|a, b| (a.influence - mine.influence).abs().total_cmp(&(b.influence - mine.influence).abs()))
            .map(|f| f.name.clone())
            .unwrap_or_default();
        out.push(FactionConflict { kind, status, opponent, won: None, my_stake: None, their_stake: None, won_history: Vec::new() });
    }
    sort_conflicts(&mut out);
    out
}

/// The longest a conflict is fought: the first side to win four of seven days takes it.
const CONFLICT_DAYS: i64 = 7;
/// The longest a conflict is pending before its first day (the game gives notice of a day or more; three covers it).
const PENDING_DAYS: i64 = 3;

/// Whether a conflict seen in a report `age_days` tick days old (a day either way: the report's own tick hour isn't
/// known here) can still be running. An active one ends at most seven days after it began, and the days already won
/// in the report had passed by then; a pending one has its notice and then its seven days.
fn may_still_run(c: &FactionConflict, age_days: i64) -> bool {
    let left = match c.status {
        ConflictStatus::Active => CONFLICT_DAYS - c.won.map_or(0, |(a, b)| i64::from(a + b)).min(CONFLICT_DAYS),
        _ => PENDING_DAYS + CONFLICT_DAYS,
    };
    age_days <= left + 1
}

/// Active before pending, wars before elections.
fn sort_conflicts(c: &mut [FactionConflict]) {
    c.sort_by(|a, b| a.status.cmp(&b.status).then(a.kind.cmp(&b.kind)).then_with(|| a.opponent.cmp(&b.opponent)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ConflictSideUpdate;

    const DAY: i64 = 86_400;

    fn following(names: &[&str]) -> Following {
        let mut f = Following::default();
        f.set(&names.iter().map(|n| n.to_string()).collect::<Vec<_>>(), 0);
        f
    }

    fn sys(conn: &Connection, id: i64, name: &str, pos: [f64; 3], controlling: &str, conflicts_updated: Option<i64>) {
        conn.execute(
            "INSERT INTO systems (id64, name, name_lower, x, y, z, population, controlling_faction, updated, conflicts_updated) \
             VALUES (?1, ?2, lower(?2), ?3, ?4, ?5, 1000000, ?6, 100, ?7)",
            params![id, name, pos[0], pos[1], pos[2], controlling, conflicts_updated],
        )
        .expect("system");
    }

    /// `states`: the active and pending states as stored (JSON lists, or "" for none).
    fn faction(conn: &Connection, system: i64, name: &str, influence: f64, states: [&str; 2], updated: i64, own: bool) {
        conn.execute(
            "INSERT INTO system_factions (system_id64, faction, influence, active_states, pending_states, updated, own) \
             VALUES (?1, ?2, ?3, nullif(?4, ''), nullif(?5, ''), ?6, ?7)",
            params![system, name, influence, states[0], states[1], updated, own],
        )
        .expect("faction");
    }

    fn kept(conn: &Connection, system: i64, faction: &str) -> Vec<(i64, f64, i64, bool)> {
        conn.prepare("SELECT day, influence, updated, own FROM faction_history WHERE system_id64 = ?1 AND faction = ?2 ORDER BY day")
            .expect("prepare")
            .query_map(params![system, faction], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get::<_, i64>(3)? != 0)))
            .expect("query")
            .collect::<rusqlite::Result<_>>()
            .expect("rows")
    }

    fn update(name: &str, influence: f64) -> FactionUpdate {
        FactionUpdate { name: name.into(), influence: Some(influence), ..FactionUpdate::default() }
    }

    #[test]
    fn the_newest_report_of_a_day_wins_and_an_echo_keeps_it_own() {
        let conn = crate::schema::memory();
        keep_faction(&conn, 1, "A", 10, 0.30, 1000, false).expect("keep");
        keep_faction(&conn, 1, "A", 10, 0.25, 900, true).expect("older");
        assert_eq!(kept(&conn, 1, "A"), vec![(10, 0.30, 1000, false)], "an older report of the day doesn't overwrite");
        keep_faction(&conn, 1, "A", 10, 0.31, 1100, true).expect("newer");
        assert_eq!(kept(&conn, 1, "A"), vec![(10, 0.31, 1100, true)]);
        keep_faction(&conn, 1, "A", 10, 0.31, 1100, false).expect("EDDN's copy");
        assert_eq!(kept(&conn, 1, "A"), vec![(10, 0.31, 1100, true)], "the same report from EDDN stays the commander's");
        keep_faction(&conn, 1, "A", 11, 0.33, 1200, false).expect("next day");
        assert_eq!(kept(&conn, 1, "A").len(), 2);

        keep_conflict(&conn, 1, "A", "B", 10, (2, 1), "active", 1000).expect("conflict");
        keep_conflict(&conn, 1, "A", "B", 10, (1, 1), "active", 900).expect("older");
        let won: (i64, i64) = conn.query_row("SELECT won1, won2 FROM conflict_history", [], |r| Ok((r.get(0)?, r.get(1)?))).expect("row");
        assert_eq!(won, (2, 1));
    }

    #[test]
    fn only_systems_with_a_followed_faction_are_kept() {
        let conn = crate::schema::memory();
        let now = now_unix();
        let f = following(&["mother gaia"]);
        let war = ConflictUpdate {
            kind: ConflictKind::War,
            status: ConflictStatus::Active,
            sides: [
                ConflictSideUpdate { faction: "Mother Gaia".into(), stake: None, won_days: 2 },
                ConflictSideUpdate { faction: "Federal Congress".into(), stake: Some("Abraham Lincoln".into()), won_days: 1 },
            ],
        };
        keep_report(&conn, &f, 1, now, true, &[update("Mother Gaia", 0.4), update("Federal Congress", 0.38)], Some(&[war])).expect("followed");
        keep_report(&conn, &f, 2, now, false, &[update("Somebody Else", 0.5)], None).expect("not followed");
        keep_report(&conn, &f, 3, 0, false, &[update("Mother Gaia", 0.5)], None).expect("undated");
        keep_report(&conn, &f, 4, now - (KEEP_DAYS + 2) * DAY, false, &[update("Mother Gaia", 0.5)], None).expect("too old");
        let systems: Vec<i64> = conn.prepare("SELECT DISTINCT system_id64 FROM faction_history").unwrap().query_map([], |r| r.get(0)).unwrap().collect::<rusqlite::Result<_>>().unwrap();
        assert_eq!(systems, vec![1], "the followed faction's system, every faction of it");
        assert_eq!(kept(&conn, 1, "Federal Congress"), vec![(f.day(now), 0.38, now, true)]);
        let n: i64 = conn.query_row("SELECT COUNT(*) FROM conflict_history WHERE system_id64 = 1", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 1);
        assert!(following(&[]).set(&["A".into(), " a ".into(), "B".into()], 13).len() == 2, "names are taken once, without case");
    }

    #[test]
    fn backfill_keeps_each_system_at_its_own_reports_day() {
        let conn = crate::schema::memory();
        let now = now_unix();
        let f = following(&["Gaia"]);
        sys(&conn, 1, "Fresh", [0.0; 3], "Gaia", None);
        faction(&conn, 1, "Gaia", 0.40, ["", ""], now, true);
        faction(&conn, 1, "Rival", 0.30, ["", ""], now, true);
        sys(&conn, 2, "Old", [5.0, 0.0, 0.0], "Other", Some(now - 5 * DAY));
        faction(&conn, 2, "Gaia", 0.20, ["", ""], now - 5 * DAY, false);
        faction(&conn, 2, "Other", 0.60, ["", ""], now - 5 * DAY, false);
        conn.execute("INSERT INTO system_conflicts VALUES (2, 'Other', 'Gaia', 'war', 'pending', NULL, NULL, 0, 0, ?1)", [now - 5 * DAY]).unwrap();
        // A dump's presence: no influence, no time.
        faction(&conn, 3, "Gaia", 0.0, ["", ""], 0, false);
        conn.execute("UPDATE system_factions SET influence = NULL WHERE system_id64 = 3", []).unwrap();
        // Someone else's system.
        faction(&conn, 4, "Nobody", 0.5, ["", ""], now, false);

        assert_eq!(backfill(&conn, &f, "gaia").expect("backfill"), 3, "found without case");
        assert_eq!(kept(&conn, 1, "Rival"), vec![(f.day(now), 0.30, now, true)]);
        assert_eq!(kept(&conn, 2, "Gaia"), vec![(f.day(now - 5 * DAY), 0.20, now - 5 * DAY, false)]);
        assert!(kept(&conn, 3, "Gaia").is_empty() && kept(&conn, 4, "Nobody").is_empty());
        let n: i64 = conn.query_row("SELECT COUNT(*) FROM conflict_history", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 1);
        let before: i64 = conn.query_row("SELECT COUNT(*) FROM faction_history", [], |r| r.get(0)).unwrap();
        backfill(&conn, &f, "Gaia").expect("again");
        let after: i64 = conn.query_row("SELECT COUNT(*) FROM faction_history", [], |r| r.get(0)).unwrap();
        assert_eq!(before, after, "running it again changes nothing");
        assert_eq!(backfill(&conn, &f, "Unknown").expect("none"), 0);
    }

    #[test]
    fn search_finds_names_by_any_part_most_systems_first() {
        let conn = crate::schema::memory();
        for (id, controlling) in [(1, "Mother Gaia"), (2, "Mother Gaia"), (3, "Gaia Unity"), (4, "100% Pure")] {
            sys(&conn, id, &format!("S{id}"), [0.0; 3], controlling, None);
        }
        for (id, name) in [(1, "Mother Gaia"), (2, "Mother Gaia"), (3, "Mother Gaia"), (3, "Gaia Unity"), (4, "Gaia Unity"), (4, "100% Pure"), (1, "100 Percent")] {
            faction(&conn, id, name, 0.3, ["", ""], 100, false);
        }
        let hits = search(&conn, "GAIA", 10).expect("search");
        assert_eq!(
            hits,
            vec![
                FactionHit { name: "Mother Gaia".into(), systems: 3, leads: 2 },
                FactionHit { name: "Gaia Unity".into(), systems: 2, leads: 1 },
            ]
        );
        assert_eq!(search(&conn, "0%", 10).expect("escaped").iter().map(|h| h.name.as_str()).collect::<Vec<_>>(), ["100% Pure"], "% is a character");
        assert_eq!(search(&conn, "gaia", 1).expect("limit").len(), 1);
        assert!(search(&conn, "  ", 10).expect("empty").is_empty());

        // One pass over the faction index, no table rows.
        let plan: Vec<String> = conn
            .prepare("EXPLAIN QUERY PLAN SELECT faction, COUNT(*) FROM system_factions WHERE faction LIKE ?1 ESCAPE '\\' GROUP BY faction ORDER BY COUNT(*) DESC, faction LIMIT ?2")
            .unwrap()
            .query_map(params!["%a%", 10], |r| r.get::<_, String>(3))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert!(plan.iter().any(|p| p.contains("COVERING INDEX system_factions_faction")), "{plan:?}");
    }

    #[test]
    fn overview_with_history_and_conflicts_from_its_side() {
        let conn = crate::schema::memory();
        let now = now_unix();
        let today = tick_day(now, 0);
        // Near: the game's list, the followed faction second in it.
        sys(&conn, 1, "Near", [3.0, 4.0, 0.0], "Federal Congress", Some(now));
        faction(&conn, 1, "Mother Gaia", 0.38, [r#"["War"]"#, ""], now, true);
        faction(&conn, 1, "Federal Congress", 0.40, [r#"["War"]"#, ""], now, true);
        faction(&conn, 1, "Bystander", 0.22, ["", ""], now, true);
        conn.execute_batch(
            "INSERT INTO system_conflicts VALUES (1, 'Federal Congress', 'Mother Gaia', 'war', 'active', 'Lincoln Hub', NULL, 3, 1, 100);
             INSERT INTO system_conflicts VALUES (1, 'Bystander', 'Federal Congress', 'election', 'pending', NULL, NULL, 0, 0, 100);
             INSERT INTO system_conflicts VALUES (1, 'Mother Gaia', 'Bystander', 'war', '', NULL, NULL, 4, 0, 100);",
        )
        .unwrap();
        // Far: only states (a dump), two wars; Gaia's opponent is the one closest to it in influence.
        sys(&conn, 2, "Far", [30.0, 40.0, 0.0], "Mother Gaia", None);
        faction(&conn, 2, "Mother Gaia", 0.35, [r#"["War"]"#, r#"["Election"]"#], now - 2 * DAY, false);
        faction(&conn, 2, "Close Rival", 0.33, [r#"["War"]"#, ""], now - 2 * DAY, false);
        faction(&conn, 2, "Distant Rival", 0.10, [r#"["War"]"#, ""], now - 2 * DAY, false);
        // Elsewhere: nothing of Gaia.
        sys(&conn, 3, "Elsewhere", [1.0, 0.0, 0.0], "X", None);
        faction(&conn, 3, "X", 1.0, ["", ""], now, false);
        // History: today and three days ago in Near, nothing in between.
        for (day, inf) in [(today, 0.38), (today - 3, 0.30), (today - 40, 0.10)] {
            keep_faction(&conn, 1, "Mother Gaia", day, inf, now - (today - day) * DAY, false).unwrap();
        }
        keep_conflict(&conn, 1, "Federal Congress", "Mother Gaia", today, (3, 1), "active", now).unwrap();
        keep_conflict(&conn, 1, "Federal Congress", "Mother Gaia", today - 1, (2, 1), "active", now - DAY).unwrap();

        let q = FactionQuery { faction: "mother gaia".into(), origin: Some([0.0; 3]), today, days: 30 };
        let o = overview(&conn, &q).expect("overview");
        assert_eq!(o.faction, "Mother Gaia", "the name as stored");
        assert_eq!(o.history_since, Some(today - 40));
        assert_eq!(o.systems.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["Near", "Far"], "nearest first, only its systems");
        let near = &o.systems[0];
        assert_eq!((near.distance_ly, near.updated_unix, near.own_report, near.population), (5.0, now, true, Some(1_000_000)));
        assert_eq!(near.factions.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["Federal Congress", "Mother Gaia", "Bystander"], "strongest first");
        let gaia = near.mine("Mother Gaia").expect("mine");
        assert!((gaia.influence - 38.0).abs() < 1e-9, "percent");
        assert_eq!(gaia.history.len(), 30);
        assert_eq!(gaia.history[..4].iter().map(|v| v.map(|x| x.round())).collect::<Vec<_>>(), [Some(38.0), None, None, Some(30.0)], "a gap is kept a gap");
        assert!(gaia.change(3).is_some_and(|c| (c - 8.0).abs() < 1e-9), "{:?}", gaia.change(3));
        assert!(near.factions[0].history.iter().all(Option::is_none), "nothing kept of the others");
        assert_eq!(near.conflicts.len(), 1, "its war only: not the others' election, nor a war that's over");
        let war = &near.conflicts[0];
        assert_eq!((war.kind, war.status, war.opponent.as_str()), (ConflictKind::War, ConflictStatus::Active, "Federal Congress"));
        assert_eq!((war.won, war.my_stake.as_deref(), war.their_stake.as_deref()), (Some((1, 3)), None, Some("Lincoln Hub")), "its side first");
        assert_eq!(war.won_history[..3], [Some((1, 3)), Some((1, 2)), None]);
        assert_eq!(near.active_conflict().map(|c| c.opponent.as_str()), Some("Federal Congress"));

        let far = &o.systems[1];
        assert_eq!((far.distance_ly, far.own_report), (50.0, false));
        let got = far.conflicts.iter().map(|c| (c.kind, c.status, c.opponent.as_str(), c.won)).collect::<Vec<_>>();
        assert_eq!(
            got,
            vec![(ConflictKind::War, ConflictStatus::Active, "Close Rival", None), (ConflictKind::Election, ConflictStatus::Pending, "", None)],
            "worked out from the states: the closest rival in the same state; nobody else pending an election"
        );
        assert!(!far.reported_today("Mother Gaia"));

        // Without an origin, distances stay 0; a faction nobody has reported, an empty overview.
        let o = overview(&conn, &FactionQuery { origin: None, ..q.clone() }).expect("no origin");
        assert!(o.systems.iter().all(|s| s.distance_ly == 0.0));
        let none = overview(&conn, &FactionQuery { faction: "Nobody".into(), ..q }).expect("unknown");
        assert!(none.systems.is_empty() && none.history_since.is_none());
    }

    /// A faction in hundreds of systems has most of them last reported weeks ago: a war seen then isn't a war now. A
    /// conflict stays only while it can still be running, by the report's age and the days it showed as fought.
    #[test]
    fn a_conflict_from_an_old_report_is_not_a_conflict_now() {
        let conn = crate::schema::memory();
        let now = now_unix();
        let today = tick_day(now, 0);
        let war = |id: i64, name: &str, age_days: i64, won: (i64, i64), status: &str| {
            let at = now - age_days * DAY;
            sys(&conn, id, name, [id as f64, 0.0, 0.0], "Mother Gaia", Some(at));
            faction(&conn, id, "Mother Gaia", 0.40, [r#"["War"]"#, ""], at, false);
            faction(&conn, id, "Rival", 0.38, [r#"["War"]"#, ""], at, false);
            conn.execute("INSERT INTO system_conflicts VALUES (?1, 'Mother Gaia', 'Rival', 'war', ?2, NULL, NULL, ?3, ?4, ?5)", params![id, status, won.0, won.1, at]).unwrap();
        };
        war(1, "Fresh", 0, (2, 1), "active");
        war(2, "Three days on, day three then", 3, (2, 1), "active");
        war(3, "Six days on, day five then", 6, (3, 2), "active");
        war(4, "Three weeks on", 21, (0, 0), "active");
        war(5, "Pending last week", 6, (0, 0), "pending");
        war(6, "Pending a month ago", 30, (0, 0), "pending");
        // A dump's states with no list of conflicts, months old.
        sys(&conn, 7, "Dump", [7.0, 0.0, 0.0], "Mother Gaia", None);
        faction(&conn, 7, "Mother Gaia", 0.40, [r#"["War"]"#, ""], now - 90 * DAY, false);
        faction(&conn, 7, "Rival", 0.38, [r#"["War"]"#, ""], now - 90 * DAY, false);

        let o = overview(&conn, &FactionQuery { faction: "Mother Gaia".into(), origin: None, today, days: 30 }).expect("overview");
        let with: Vec<&str> = o.systems.iter().filter(|s| !s.conflicts.is_empty()).map(|s| s.name.as_str()).collect();
        assert_eq!(with, ["Fresh", "Pending last week", "Three days on, day three then"], "only what can still be running (by name: no origin)");
        assert_eq!(o.systems.len(), 7, "the systems themselves all stay");
    }

    /// Spansh's factions dump lists a system's factions with no influence and no time. A faction known only so is never
    /// shown at 0 % (it would read as about to retreat, and "reported 20,000 days ago"): a system where the followed
    /// faction is known only by name is left out of the overview and listed apart, and other factions known only by
    /// name are left out of a system's list.
    #[test]
    fn factions_known_only_by_name_are_not_at_zero() {
        let conn = crate::schema::memory();
        let now = now_unix();
        let today = tick_day(now, 0);
        let presence = |system: i64, name: &str| {
            faction(&conn, system, name, 0.0, ["", ""], 0, false);
            conn.execute("UPDATE system_factions SET influence = NULL WHERE system_id64 = ?1 AND faction = ?2", params![system, name]).unwrap();
        };
        sys(&conn, 1, "Reported", [0.0; 3], "Mother Gaia", None);
        faction(&conn, 1, "Mother Gaia", 0.45, ["", ""], now, false);
        faction(&conn, 1, "Other", 0.55, ["", ""], now, false);
        // An older dump put back a faction that has since retreated.
        presence(1, "Retreated");
        sys(&conn, 2, "Dump Only", [1.0, 0.0, 0.0], "Someone", None);
        presence(2, "Mother Gaia");
        presence(2, "Someone");
        sys(&conn, 3, "Also Dump Only", [2.0, 0.0, 0.0], "Someone", None);
        presence(3, "Mother Gaia");

        let q = FactionQuery { faction: "Mother Gaia".into(), origin: Some([0.0; 3]), today, days: 30 };
        let o = overview(&conn, &q).expect("overview");
        assert_eq!(o.systems.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["Reported"]);
        let reported = &o.systems[0];
        assert_eq!(reported.factions.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["Other", "Mother Gaia"], "no Retreated at 0 %");
        assert_eq!(reported.updated_unix, now);
        assert_eq!(without_figures(&conn, "mother gaia").expect("without figures"), ["Also Dump Only", "Dump Only"]);
        assert!(without_figures(&conn, "Nobody").expect("unknown").is_empty());
    }
}
