//! Whose EDSM account or Inara key is it? One install holds one EDSM account and one Inara key, but the journals can
//! hold several commanders: a commander's events must never go to an account that belongs to another one.
//!
//! The answer, from the surest down:
//!
//! 1. A name the service gives for the key (the EDSM commander name in the settings; the in-game name Inara answers
//!    for the key) that is the name of exactly one commander in the journals: that commander.
//! 2. The commander the user chose on Accounts & sync.
//! 3. Inara only, until this run's key check answers: the commander Inara named on an earlier run.
//! 4. With one commander in the journals: that one (so a player whose EDSM name differs from the in-game name keeps
//!    working without doing anything).
//! 5. Otherwise nobody: nothing is sent for that service until the user chooses, and the page asks.
//!
//! Identity goes by the Frontier ID where both sides have one (it survives a rename; `Model::commanders` keys
//! commanders by it), by the name otherwise (journals and bindings written before there were FIDs). Services only
//! know names, so a name finds the commander and the FID is what is kept.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

/// A commander the journals hold (the app tells the uplink with [`crate::Uplink::set_commanders`]).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct KnownCommander {
    pub name: String,
    /// Frontier ID (`F123456`); empty in journals too old to give one. Never shown on the page.
    pub fid: String,
    /// What tells two commanders of one name apart on the page ("last played 30 Nov 2026, in a Krait Phantom"); empty
    /// when the app has nothing to say.
    pub note: String,
}

impl KnownCommander {
    pub fn new(name: &str, fid: &str) -> Self {
        KnownCommander { name: name.trim().to_string(), fid: fid.trim().to_string(), note: String::new() }
    }

    pub fn with_note(self, note: impl Into<String>) -> Self {
        KnownCommander { note: note.into(), ..self }
    }

    /// Is this the commander called `name` with Frontier ID `fid`? By the FID when both have one, else by name.
    pub fn is(&self, name: &str, fid: &str) -> bool {
        if !self.fid.is_empty() && !fid.trim().is_empty() { self.fid == fid.trim() } else { same_name(&self.name, name) }
    }
}

/// The commanders a key can be for. Journals from before December 2018 name the commander without a Frontier ID; a name
/// from them that never comes back with one (renamed in game since, or reset under a new name) stays FID-less beside the
/// FID'd commander it may well be. So once any commander has a FID, the FID-less names are left out: they never count
/// towards "two commanders" and are never picked as the owner. Every commander playing since then has a FID, and only
/// a live player's events are ever sent. Journals that hold no FID at all keep their names.
pub(crate) fn candidates(known: &[KnownCommander]) -> Vec<&KnownCommander> {
    let fidded: Vec<&KnownCommander> = known.iter().filter(|k| !k.fid.is_empty()).collect();
    if fidded.is_empty() { known.iter().collect() } else { fidded }
}

/// Commander names compare as the game does: trimmed, case ignored.
pub(crate) fn same_name(a: &str, b: &str) -> bool {
    let a = a.trim();
    !a.is_empty() && a.eq_ignore_ascii_case(b.trim())
}

/// Adds `c` to `list` unless it is there already: the same commander as [`KnownCommander::is`] tells it (by the FID when
/// both have one, so two commanders of one name on two accounts count as two; by the name when one has no FID, so old
/// journals' FID-less entry counts once). Fills in a missing FID, and takes `c`'s name for a FID already known: the
/// newest (a commander renamed in game). True when the list changed.
pub(crate) fn merge(list: &mut Vec<KnownCommander>, c: KnownCommander) -> bool {
    if c.name.is_empty() && c.fid.is_empty() {
        return false;
    }
    let found = list.iter_mut().find(|k| if !k.fid.is_empty() && !c.fid.is_empty() { k.fid == c.fid } else { same_name(&k.name, &c.name) });
    match found {
        Some(k) => {
            let mut changed = false;
            if k.fid.is_empty() && !c.fid.is_empty() {
                k.fid = c.fid.clone();
                changed = true;
            }
            // Only a line with the FID speaks for a rename; a FID-less one matched by its name.
            if !c.fid.is_empty() && !c.name.is_empty() && k.name != c.name {
                k.name = c.name;
                changed = true;
            }
            if !c.note.is_empty() && k.note != c.note {
                k.note = c.note;
                changed = true;
            }
            changed
        }
        None => {
            list.push(c);
            true
        }
    }
}

/// A service with an account: what [`crate::Uplink::choose_commander`] is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum KeyService {
    Edsm,
    Inara,
}

/// How Elite Nexus knows whose account a key is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OwnerHow {
    /// The EDSM commander name, or the in-game name Inara gives for the key, is this commander's.
    Name,
    /// Inara named this commander on an earlier run; this run's check hasn't answered yet.
    Remembered,
    /// The user chose this commander on Accounts & sync.
    Chosen,
    /// The journals hold this one commander.
    Only,
}

/// A stored owner: how it was decided (None: an entry written by a version before 0.9, which bound the first
/// commander seen).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Record {
    fid: String,
    how: Option<OwnerHow>,
}

/// Which commander each EDSM/Inara credential set uploads for, persisted in `bindings.json`; keys are credential
/// fingerprints (`edsm:…`, `inara:…`), never the secrets.
///
/// `map` (key → commander name) is the format every version reads; `owners` (key → FID and how it was decided) was
/// added beside it, so an older version still reads the file and a file an older version wrote still loads here (its
/// entries are "first commander seen", trusted only while the journals hold that one commander).
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Bindings {
    map: BTreeMap<String, String>,
    owners: BTreeMap<String, Record>,
}

/// What the service itself says about the key.
#[derive(Debug, Clone, Copy)]
pub(crate) enum ServiceName<'a> {
    /// Not asked yet this run (Inara, before the key check answers).
    Unasked,
    /// The account's in-game commander name (EDSM: the name in the settings), or None when the service gave none.
    Gave(Option<&'a str>),
}

/// Whose key it is.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Resolution {
    Owner(KnownCommander, OwnerHow),
    /// Nobody yet. `previous`: whom the key uploaded for before (an older version's guess, or the only commander of
    /// the time), offered as a hint, never taken as the answer.
    Unknown { previous: Option<String> },
}

impl Bindings {
    pub fn load(dir: Option<&Path>) -> Self {
        dir.and_then(|d| std::fs::read_to_string(d.join("bindings.json")).ok())
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    fn save(&self, dir: Option<&Path>) {
        if let Some(d) = dir
            && let Ok(t) = serde_json::to_string_pretty(self)
            && let Err(e) = std::fs::write(d.join("bindings.json"), t)
        {
            tracing::warn!(%e, "uplink: cannot save commander bindings");
        }
    }

    /// The stored owner of `key`: the commander and how it was decided (None: an older version's first-seen entry).
    fn stored(&self, key: &str) -> Option<(KnownCommander, Option<OwnerHow>)> {
        let name = self.map.get(key)?;
        let rec = self.owners.get(key).cloned().unwrap_or_default();
        Some((KnownCommander::new(name, &rec.fid), rec.how))
    }

    /// Whose key `key` is. `known`: the journals' commanders, None while the app hasn't said yet (nothing is decided
    /// then); `service`: the name the service gives.
    pub fn resolve(&self, key: &str, known: Option<&[KnownCommander]>, service: ServiceName<'_>) -> Resolution {
        let stored = self.stored(key);
        let previous = || stored.as_ref().map(|(c, _)| c.name.clone());
        let Some(known) = known else { return Resolution::Unknown { previous: previous() } };
        let known = candidates(known);
        let known = known.as_slice();
        if let ServiceName::Gave(Some(name)) = service {
            let mut named = known.iter().filter(|k| same_name(&k.name, name));
            if let (Some(k), None) = (named.next(), named.next()) {
                return Resolution::Owner((*k).clone(), OwnerHow::Name);
            }
        }
        // A stored owner counts only while it is one of the journals' commanders.
        let still = stored.as_ref().and_then(|(c, how)| known.iter().copied().find(|k| k.is(&c.name, &c.fid)).map(|k| (k, *how)));
        match still {
            Some((k, Some(OwnerHow::Chosen))) => return Resolution::Owner(k.clone(), OwnerHow::Chosen),
            Some((k, Some(OwnerHow::Name | OwnerHow::Remembered))) if matches!(service, ServiceName::Unasked) => {
                return Resolution::Owner(k.clone(), OwnerHow::Remembered);
            }
            _ => {}
        }
        // One commander: theirs, unless the key is stored as someone else's (a commander these journals don't hold).
        if let [only] = known
            && stored.as_ref().is_none_or(|(c, _)| only.is(&c.name, &c.fid))
        {
            return Resolution::Owner((*only).clone(), OwnerHow::Only);
        }
        Resolution::Unknown { previous: previous() }
    }

    /// Keeps `owner` for `key` (a no-op when it is stored already).
    pub fn store(&mut self, key: &str, owner: &KnownCommander, how: OwnerHow, dir: Option<&Path>) {
        let how = if how == OwnerHow::Remembered { OwnerHow::Name } else { how };
        let same = self.map.get(key).is_some_and(|n| n == &owner.name)
            && self.owners.get(key).is_some_and(|r| r.fid == owner.fid && r.how == Some(how));
        if same {
            return;
        }
        self.map.insert(key.to_string(), owner.name.clone());
        self.owners.insert(key.to_string(), Record { fid: owner.fid.clone(), how: Some(how) });
        self.save(dir);
    }

    /// Forgets whose `key` is (Accounts & sync › Reset).
    pub fn forget(&mut self, key: &str, dir: Option<&Path>) {
        let had = self.map.remove(key).is_some();
        if self.owners.remove(key).is_some() || had {
            self.save(dir);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn k(name: &str, fid: &str) -> KnownCommander {
        KnownCommander::new(name, fid)
    }

    fn owner(r: &Resolution) -> Option<(&str, OwnerHow)> {
        match r {
            Resolution::Owner(k, how) => Some((k.name.as_str(), *how)),
            Resolution::Unknown { .. } => None,
        }
    }

    #[test]
    fn one_commander_counts_once() {
        let mut list = Vec::new();
        assert!(merge(&mut list, k("Jameson", "")));
        assert!(merge(&mut list, k("Jameson", "F1")), "the FID is filled in");
        assert!(!merge(&mut list, k("Jameson", "F1")));
        assert!(!merge(&mut list, k("jameson", "")), "a FID-less line of the same name: the same commander");
        assert!(merge(&mut list, k("Renamed", "F1")), "same FID: the same commander, under its newest name");
        assert_eq!(list, vec![k("Renamed", "F1")]);
        assert!(merge(&mut list, k("Alt Account", "F2")));
        assert_eq!(list.len(), 2);
    }

    /// Two commanders of one name on two accounts are two: the "one commander" rule never gives either the key.
    #[test]
    fn same_name_different_fids_are_two() {
        let mut list = Vec::new();
        merge(&mut list, k("Jameson", "F1"));
        assert!(merge(&mut list, k("Jameson", "F9")));
        assert_eq!(list.len(), 2);
        let b = Bindings::default();
        assert_eq!(owner(&b.resolve("edsm:1", Some(&list), ServiceName::Gave(Some("jameson_on_edsm")))), None);
        // Nor does the name pick one of them: it fits both.
        assert_eq!(owner(&b.resolve("edsm:1", Some(&list), ServiceName::Gave(Some("Jameson")))), None);
    }

    /// A veteran's journals from before FIDs keep the name they played under then (renamed since, or reset under a new
    /// name) without a FID, beside the FID'd commander of today. That old name is never a second commander and never the
    /// owner, whatever the EDSM name is.
    #[test]
    fn an_old_fidless_name_beside_a_fidded_commander_counts_for_nothing() {
        let veteran = [k("Old Name", ""), k("New Name", "F1")];
        assert_eq!(candidates(&veteran), vec![&veteran[1]], "one commander");
        let b = Bindings::default();
        let gave = |n: &'static str| ServiceName::Gave(Some(n));
        assert_eq!(owner(&b.resolve("edsm:1", Some(&veteran), gave("Old Name"))), Some(("New Name", OwnerHow::Only)), "the old name's EDSM account: the one commander's");
        assert_eq!(owner(&b.resolve("edsm:1", Some(&veteran), gave("New Name"))), Some(("New Name", OwnerHow::Name)));
        assert_eq!(owner(&b.resolve("edsm:1", Some(&veteran), gave("someone_on_edsm"))), Some(("New Name", OwnerHow::Only)));
        assert_eq!(owner(&b.resolve("inara:2", Some(&veteran), ServiceName::Gave(Some("Old Name")))), Some(("New Name", OwnerHow::Only)));
        // Two real commanders, one of whom also has old FID-less journals: both played since FIDs, so both have one
        // (the journals' FID'd lines fill it in) and they are two.
        let mut two = Vec::new();
        for c in [k("Alt Account", ""), k("Jameson", "F1"), k("Alt Account", "F2")] {
            merge(&mut two, c);
        }
        assert_eq!(candidates(&two).len(), 2);
        assert_eq!(owner(&b.resolve("edsm:1", Some(&two), gave("someone_on_edsm"))), None, "two: the user chooses");
        assert_eq!(owner(&b.resolve("edsm:1", Some(&two), gave("Alt Account"))), Some(("Alt Account", OwnerHow::Name)));
        // An alt that never played since FIDs is left out like any old name: the FID'd commander is the only one. Its
        // events can't be uploaded anyway (only live play is), so nothing of the alt's can go to the main's account.
        let never_since = [k("Alt Account", ""), k("Jameson", "F1")];
        assert_eq!(owner(&b.resolve("edsm:1", Some(&never_since), gave("Alt Account"))), Some(("Jameson", OwnerHow::Only)));
        // Journals with no FID at all (every commander from before FIDs) keep their names.
        let old = [k("Jameson", ""), k("Alt Account", "")];
        assert_eq!(candidates(&old).len(), 2);
        assert_eq!(owner(&b.resolve("edsm:1", Some(&old), gave("Jameson"))), Some(("Jameson", OwnerHow::Name)));
    }

    #[test]
    fn identity_goes_by_fid_then_name() {
        assert!(k("Jameson", "F1").is("Renamed", "F1"));
        assert!(!k("Jameson", "F1").is("Jameson", "F2"));
        assert!(k("Jameson", "").is("JAMESON ", "F1"));
        assert!(k("Jameson", "F1").is("jameson", ""));
    }

    #[test]
    fn rules() {
        let one = [k("Jameson", "F1")];
        let two = [k("Jameson", "F1"), k("Alt Account", "F2")];
        let b = Bindings::default();
        // Nothing is decided before the app says which commanders there are.
        assert_eq!(owner(&b.resolve("edsm:1", None, ServiceName::Gave(Some("Jameson")))), None);
        // A name match wins.
        assert_eq!(owner(&b.resolve("edsm:1", Some(&two), ServiceName::Gave(Some("JAMESON")))), Some(("Jameson", OwnerHow::Name)));
        // One commander: theirs, whatever the EDSM name.
        assert_eq!(owner(&b.resolve("edsm:1", Some(&one), ServiceName::Gave(Some("jameson_on_edsm")))), Some(("Jameson", OwnerHow::Only)));
        // Two and no name match: nobody until the user chooses.
        assert_eq!(owner(&b.resolve("edsm:1", Some(&two), ServiceName::Gave(Some("jameson_on_edsm")))), None);
        assert_eq!(owner(&b.resolve("inara:2", Some(&two), ServiceName::Unasked)), None);
        assert_eq!(owner(&b.resolve("inara:2", Some(&two), ServiceName::Gave(None))), None, "an Inara account without an in-game name");
    }

    #[test]
    fn stored_owners() {
        let two = [k("Jameson", "F1"), k("Alt Account", "F2")];
        let mut b = Bindings::default();
        b.store("edsm:1", &two[1], OwnerHow::Chosen, None);
        assert_eq!(owner(&b.resolve("edsm:1", Some(&two), ServiceName::Gave(Some("jameson_on_edsm")))), Some(("Alt Account", OwnerHow::Chosen)));
        assert_eq!(owner(&b.resolve("edsm:1", Some(&two), ServiceName::Gave(Some("Jameson")))), Some(("Jameson", OwnerHow::Name)), "the name beats a choice");
        // Inara's earlier answer stands until this run's check answers.
        b.store("inara:2", &two[0], OwnerHow::Name, None);
        assert_eq!(owner(&b.resolve("inara:2", Some(&two), ServiceName::Unasked)), Some(("Jameson", OwnerHow::Remembered)));
        assert_eq!(owner(&b.resolve("inara:2", Some(&two), ServiceName::Gave(Some("Somebody Else")))), None);
        // The only commander of the time is a hint once there are two, never the answer.
        b.store("inara:3", &two[0], OwnerHow::Only, None);
        assert_eq!(b.resolve("inara:3", Some(&two), ServiceName::Gave(None)), Resolution::Unknown { previous: Some("Jameson".into()) });
        assert_eq!(owner(&b.resolve("inara:3", Some(&two[..1]), ServiceName::Gave(None))), Some(("Jameson", OwnerHow::Only)));
        // Renamed in game: the FID still finds the commander.
        let renamed = [k("New Name", "F2"), k("Jameson", "F1")];
        assert_eq!(owner(&b.resolve("edsm:1", Some(&renamed), ServiceName::Gave(Some("x")))), Some(("New Name", OwnerHow::Chosen)));
        // Reset.
        b.forget("edsm:1", None);
        assert_eq!(owner(&b.resolve("edsm:1", Some(&two), ServiceName::Gave(Some("x")))), None);
    }

    /// A file an older version wrote: its entries are "first commander seen", trusted only with that one commander.
    #[test]
    fn old_bindings_file() {
        let b: Bindings = serde_json::from_str(r#"{ "map": { "edsm:1": "Jameson", "inara:2": "Alt Account" } }"#).expect("old file");
        let one = [k("Jameson", "F1")];
        let two = [k("Jameson", "F1"), k("Alt Account", "F2")];
        assert_eq!(owner(&b.resolve("edsm:1", Some(&one), ServiceName::Gave(Some("x")))), Some(("Jameson", OwnerHow::Only)));
        assert_eq!(b.resolve("edsm:1", Some(&two), ServiceName::Gave(Some("x"))), Resolution::Unknown { previous: Some("Jameson".into()) });
        assert_eq!(owner(&b.resolve("inara:2", Some(&two), ServiceName::Gave(Some("Jameson")))), Some(("Jameson", OwnerHow::Name)), "Inara's answer repairs it");
        // Bound to a commander these journals don't hold: not handed to the one they do.
        assert_eq!(owner(&b.resolve("inara:2", Some(&one), ServiceName::Gave(None))), None);
        // What this version writes, an older version still reads.
        let mut b = b;
        b.store("edsm:1", &two[1], OwnerHow::Chosen, None);
        let text = serde_json::to_string(&b).unwrap();
        #[derive(Deserialize)]
        struct Old {
            map: BTreeMap<String, String>,
        }
        let old: Old = serde_json::from_str(&text).expect("an older version reads it");
        assert_eq!(old.map.get("edsm:1").map(String::as_str), Some("Alt Account"));
    }
}
