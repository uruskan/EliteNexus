//! Compact index of every journal event (EDDiscovery-style journal grid) — 24 bytes per event;
//! the JSON itself stays on disk and is read on demand.

use crate::time::Timestamp;
use rustc_hash::FxHashMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy)]
pub struct IndexEntry {
    pub ts: i64,
    pub file: u32,
    pub offset: u32,
    pub len: u32,
    pub name: u16,
}

#[derive(Debug, Default)]
pub struct JournalIndex {
    pub files: Vec<PathBuf>,
    pub entries: Vec<IndexEntry>,
    names: Vec<String>,
    name_ids: FxHashMap<String, u16>,
    counts: Vec<u32>,
    /// Whose each file is (by `files`' place): the key the model gives the commander its lines went to, set by whoever
    /// fills the index; None until known.
    owners: Vec<Option<String>>,
    /// Counts the changes of a file's owner: a list made from `entries_of` is out of date once it moves.
    pub owners_rev: u64,
}

impl JournalIndex {
    pub fn add_file(&mut self, path: PathBuf) -> u32 {
        if let Some(i) = self.files.iter().position(|p| *p == path) {
            return i as u32;
        }
        self.files.push(path);
        (self.files.len() - 1) as u32
    }

    /// Says whose `file` is (the commander its lines went to).
    pub fn set_owner(&mut self, file: u32, owner: Option<&str>) {
        let i = file as usize;
        if self.owners.len() <= i {
            self.owners.resize(i + 1, None);
        }
        if self.owners[i].as_deref() != owner {
            self.owners[i] = owner.map(str::to_string);
            self.owners_rev += 1;
        }
    }

    /// Whose `file` is, if known.
    pub fn owner(&self, file: u32) -> Option<&str> {
        self.owners.get(file as usize).and_then(|o| o.as_deref())
    }

    /// The entries (their places, oldest first) in the files of `owner`.
    pub fn entries_of(&self, owner: &str) -> Vec<usize> {
        self.entries.iter().enumerate().filter(|(_, e)| self.owner(e.file) == Some(owner)).map(|(i, _)| i).collect()
    }

    fn intern(&mut self, name: &str) -> u16 {
        if let Some(&id) = self.name_ids.get(name) {
            return id;
        }
        let id = self.names.len().min(u16::MAX as usize) as u16;
        self.names.push(name.to_string());
        self.counts.push(0);
        self.name_ids.insert(name.to_string(), id);
        id
    }

    pub fn push(&mut self, ts: Timestamp, file: u32, offset: u64, len: usize, name: &str) {
        let id = self.intern(name);
        if let Some(c) = self.counts.get_mut(id as usize) {
            *c += 1;
        }
        self.entries.push(IndexEntry { ts: ts.0, file, offset: offset as u32, len: len as u32, name: id });
    }

    pub fn name(&self, id: u16) -> &str {
        self.names.get(id as usize).map(String::as_str).unwrap_or("?")
    }

    /// Event names with counts, most frequent first.
    pub fn name_counts(&self) -> Vec<(u16, &str, u32)> {
        let mut v: Vec<(u16, &str, u32)> = self.names.iter().enumerate().map(|(i, n)| (i as u16, n.as_str(), self.counts[i])).collect();
        v.sort_by(|a, b| b.2.cmp(&a.2).then(a.1.cmp(b.1)));
        v
    }

    pub fn id_of(&self, name: &str) -> Option<u16> {
        self.name_ids.get(name).copied()
    }

    /// Reads the raw JSON line of an entry from disk.
    pub fn read_line(&self, e: &IndexEntry) -> Option<String> {
        let path = self.files.get(e.file as usize)?;
        let mut f = std::fs::File::open(path).ok()?;
        f.seek(SeekFrom::Start(u64::from(e.offset))).ok()?;
        let mut buf = vec![0u8; e.len as usize];
        f.read_exact(&mut buf).ok()?;
        Some(String::from_utf8_lossy(&buf).into_owned())
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries_go_with_their_files_owner() {
        let mut idx = JournalIndex::default();
        let a = idx.add_file("a.log".into());
        let b = idx.add_file("b.log".into());
        for (f, n) in [(a, "Fileheader"), (a, "LoadGame"), (b, "Fileheader"), (b, "FSDJump"), (a, "Shutdown")] {
            idx.push(Timestamp(1), f, 0, 1, n);
        }
        assert!(idx.entries_of("F1").is_empty(), "nobody's until told");
        idx.set_owner(a, Some("F1"));
        idx.set_owner(b, Some("F2"));
        assert_eq!(idx.entries_of("F1"), [0, 1, 4]);
        assert_eq!(idx.entries_of("F2"), [2, 3]);
        assert_eq!(idx.owner(7), None);
        // A new journal's Fileheader comes before its Commander line: read as the last commander's until then.
        let rev = idx.owners_rev;
        idx.set_owner(b, Some("F2"));
        assert_eq!(idx.owners_rev, rev, "no change, nothing to redo");
        idx.set_owner(b, Some("F1"));
        assert!(idx.owners_rev > rev);
        assert_eq!(idx.entries_of("F1"), [0, 1, 2, 3, 4]);
    }
}
