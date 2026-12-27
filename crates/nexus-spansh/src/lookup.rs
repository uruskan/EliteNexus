//! Single-record lookups, autocomplete, nearest system, global search, system dumps and the
//! search field catalogue.

use serde::Deserialize;
use serde::de::DeserializeOwned;

use crate::dump;
use crate::records::{
    BodyRecord, FieldValues, SearchableField, SearchableFields, SmartSearchResponse, StationRecord,
    SystemNames, SystemPoint, SystemRecord,
};
use crate::search::{MAX_PAGE_SIZE, SearchKind, SearchRequest, SortDir, filter};
use crate::util::Coords;
use crate::{Error, Result, Spansh};

/// Every system Spansh currently lists `faction` in, up to the caller's page cap (`500` systems per page).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FactionSystems {
    /// Canonical faction spelling on Spansh (`"CHIMERA"` when asked for `"Chimera"`).
    pub faction: String,
    /// Total matching systems Spansh reports (`>= systems.len()`).
    pub total: u64,
    pub systems: Vec<SystemRecord>,
}

/// `{"record": {…}}` (`/api/system|body|station/{id}`) or `{"system": {…}}` (`/api/dump`,
/// `/api/nearest`).
#[derive(Deserialize)]
#[serde(default, bound(deserialize = "T: DeserializeOwned"))]
struct Envelope<T> {
    record: Option<T>,
    system: Option<T>,
}

impl<T> Default for Envelope<T> {
    fn default() -> Self {
        Self {
            record: None,
            system: None,
        }
    }
}

impl<T> Envelope<T> {
    fn into_inner(self) -> Option<T> {
        self.record.or(self.system)
    }
}

impl Spansh {
    /// GET an enveloped record; a missing record is a decode error.
    async fn get_record<T: DeserializeOwned>(&self, path: &str, what: &str) -> Result<T> {
        let env: Envelope<T> = self.get_json(path, &[], what).await?;
        env.into_inner().ok_or_else(|| Error::Decode {
            url: self.url(path),
            detail: "response carries no record".to_owned(),
        })
    }

    /// System-name autocomplete (prefix match) with id64 and coordinates:
    /// `GET /api/systems/field_values/system_names?q=`. Debounce calls (≥ 200 ms) in the UI.
    pub async fn autocomplete(&self, prefix: &str) -> Result<Vec<SystemPoint>> {
        let prefix = prefix.trim();
        if prefix.is_empty() {
            return Ok(Vec::new());
        }
        let names: SystemNames = self
            .get_json(
                "systems/field_values/system_names",
                &[("q", prefix.to_owned())],
                "system names",
            )
            .await?;
        let mut out = names.min_max;
        // Names without coordinates (if Spansh ever sends only `values`).
        for name in names.values {
            if !out.iter().any(|p| p.name.eq_ignore_ascii_case(&name)) {
                out.push(SystemPoint {
                    name,
                    ..SystemPoint::default()
                });
            }
        }
        Ok(out)
    }

    /// `GET /api/system/{id64}`. Unknown systems give [`Error::NotFound`].
    pub async fn system(&self, id64: u64) -> Result<SystemRecord> {
        self.get_record(&format!("system/{id64}"), &format!("system {id64}"))
            .await
    }

    /// Look a system up by exact name (case-insensitive): a systems search on `name`, falling
    /// back to autocomplete + [`Spansh::system`]. `Ok(None)` when Spansh does not know it.
    pub async fn system_by_name(&self, name: &str) -> Result<Option<SystemRecord>> {
        let name = name.trim();
        if name.is_empty() {
            return Ok(None);
        }
        let req = SearchRequest::new()
            .filter("name", filter::eq(name))
            .size(10);
        match self.search_systems(&req).await {
            Ok(hits) => {
                if let Some(found) = hits
                    .results
                    .into_iter()
                    .find(|s| s.name.eq_ignore_ascii_case(name))
                {
                    return Ok(Some(found));
                }
            }
            // Network trouble: don't hammer; anything else (rejected body): try autocomplete.
            Err(e) if e.is_transient() || matches!(e, Error::Cancelled) => return Err(e),
            Err(e) => {
                tracing::debug!(error = %e, "systems search by name failed; trying autocomplete")
            }
        }
        let suggestion = self
            .autocomplete(name)
            .await?
            .into_iter()
            .find(|p| p.name.eq_ignore_ascii_case(name));
        match suggestion.and_then(|p| p.id64) {
            Some(id64) => match self.system(id64).await {
                Ok(record) => Ok(Some(record)),
                Err(Error::NotFound { .. }) => Ok(None),
                Err(e) => Err(e),
            },
            None => Ok(None),
        }
    }

    /// `GET /api/body/{id64}`.
    pub async fn body(&self, id64: u64) -> Result<BodyRecord> {
        self.get_record(&format!("body/{id64}"), &format!("body {id64}"))
            .await
    }

    /// `GET /api/station/{market_id}` (stations, carriers, settlements).
    pub async fn station(&self, market_id: u64) -> Result<StationRecord> {
        self.get_record(
            &format!("station/{market_id}"),
            &format!("station {market_id}"),
        )
        .await
    }

    /// Full system dump: `GET /api/dump/{id64}` — every body (rings, signals, landmarks) and
    /// station (market, outfitting, shipyard). Large (Sol ≈ 2 MB); cache it.
    pub async fn dump(&self, id64: u64) -> Result<dump::System> {
        self.get_record::<dump::System>(&format!("dump/{id64}"), &format!("system {id64}"))
            .await
    }

    /// Nearest known system to a position: `GET /api/nearest?x=&y=&z=`.
    pub async fn nearest(&self, pos: Coords) -> Result<SystemPoint> {
        let query = [
            ("x", pos.x.to_string()),
            ("y", pos.y.to_string()),
            ("z", pos.z.to_string()),
        ];
        let env: Envelope<SystemPoint> = self.get_json("nearest", &query, "nearest system").await?;
        env.into_inner().ok_or_else(|| Error::NotFound {
            what: format!("system near {}, {}, {}", pos.x, pos.y, pos.z),
        })
    }

    /// Global search over systems, bodies and stations: `GET /api/search?q=` (10 hits).
    pub async fn smart_search(&self, query: &str) -> Result<SmartSearchResponse> {
        let query = query.trim();
        if query.is_empty() {
            return Ok(SmartSearchResponse::default());
        }
        self.get_json("search", &[("q", query.to_owned())], "search")
            .await
    }

    /// Field catalogue of a search kind: `GET /api/{kind}/searchable_fields`.
    pub async fn searchable_fields(&self, kind: SearchKind) -> Result<Vec<SearchableField>> {
        let fields: SearchableFields = self
            .get_json(
                &format!("{kind}/searchable_fields"),
                &[],
                &format!("{kind} searchable fields"),
            )
            .await?;
        Ok(fields.fields)
    }

    /// Values of a group field (e.g. `primary_economy` or `minor_faction_presences/name`), optionally filtered:
    /// `GET /api/{kind}/field_values/{field}?q=`.
    pub async fn field_values(
        &self,
        kind: SearchKind,
        field: &str,
        query: Option<&str>,
    ) -> Result<FieldValues> {
        let valid_path = !field.is_empty()
            && field
                .split('/')
                .all(|seg| !seg.is_empty() && seg.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'));
        if !valid_path {
            return Err(Error::InvalidRequest(format!(
                "invalid field name {field:?}"
            )));
        }
        let q: Vec<(&str, String)> = query.map(|q| vec![("q", q.to_owned())]).unwrap_or_default();
        self.get_json(
            &format!("{kind}/field_values/{field}"),
            &q,
            &format!("{kind} field {field}"),
        )
        .await
    }

    /// Minor-faction autocomplete (`GET /api/systems/field_values/minor_faction_presences/name?q=`): exact
    /// case-insensitive match first, then prefix matches, then substring matches in Spansh's own order.
    pub async fn autocomplete_factions(&self, query: &str, limit: usize) -> Result<Vec<String>> {
        let query = query.trim();
        if query.is_empty() || limit == 0 {
            return Ok(Vec::new());
        }
        let raw = self
            .field_values(SearchKind::Systems, "minor_faction_presences/name", Some(query))
            .await?
            .names();
        let ql = query.to_lowercase();
        let mut exact = Vec::new();
        let mut prefix = Vec::new();
        let mut rest = Vec::new();
        let mut seen: Vec<String> = Vec::new();
        for name in raw {
            let trimmed = name.trim();
            if trimmed.is_empty() || seen.iter().any(|s| s.eq_ignore_ascii_case(trimmed)) {
                continue;
            }
            seen.push(trimmed.to_owned());
            let nl = trimmed.to_lowercase();
            if nl == ql {
                exact.push(trimmed.to_owned());
            } else if nl.starts_with(&ql) {
                prefix.push(trimmed.to_owned());
            } else {
                rest.push(trimmed.to_owned());
            }
        }
        let mut out = exact;
        out.extend(prefix);
        out.extend(rest);
        out.truncate(limit);
        Ok(out)
    }

    /// Every system Spansh currently lists `faction` in (`POST /api/systems/search`), resolving letter-case through
    /// [`Self::autocomplete_factions`] when Spansh's exact keyword filter returns nothing for the typed case.
    pub async fn faction_systems(&self, faction: &str, max_pages: u32) -> Result<FactionSystems> {
        let asked = faction.trim();
        if asked.is_empty() || max_pages == 0 {
            return Ok(FactionSystems::default());
        }
        let req_for = |name: &str, page: u32| {
            SearchRequest::new()
                .filter("minor_faction_presences", serde_json::json!([filter::combined_names([name])]))
                .sort_by("name", SortDir::Asc)
                .size(MAX_PAGE_SIZE)
                .page(page)
        };
        let mut canonical = asked.to_owned();
        let mut first = self.search_systems(&req_for(&canonical, 0)).await?;
        if first.count == 0
            && let Some(exact) = self
                .autocomplete_factions(asked, 8)
                .await?
                .into_iter()
                .find(|n| n.eq_ignore_ascii_case(asked))
            && exact != canonical
        {
            canonical = exact;
            first = self.search_systems(&req_for(&canonical, 0)).await?;
        }
        let total = first.count;
        let pages = (total.min(u64::from(u32::MAX)) as u32)
            .div_ceil(MAX_PAGE_SIZE)
            .min(max_pages);
        let mut systems = first.results;
        for page in 1..pages {
            let next = self.search_systems(&req_for(&canonical, page)).await?;
            if next.results.is_empty() {
                break;
            }
            systems.extend(next.results);
        }
        Ok(FactionSystems { faction: canonical, total, systems })
    }
}
