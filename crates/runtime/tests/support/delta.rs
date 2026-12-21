use crate::IndexChanged;
use notebook::{Entry, Index, Listed, Note};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq)]
pub enum FileEntry {
    Read(Vec<Note>),
    Unread(Listed),
}

pub fn entries(index: &Index) -> BTreeMap<PathBuf, FileEntry> {
    let mut out = BTreeMap::new();
    for note in index.read_so_far() {
        let at = (out.entry(note.path.clone())).or_insert_with(|| FileEntry::Read(Vec::new()));
        if let FileEntry::Read(notes) = at {
            notes.push(Note::clone(note));
        }
    }
    for entry in index.listed() {
        if let Entry::Unread(l) = entry {
            out.insert(l.path.clone(), FileEntry::Unread(l.clone()));
        }
    }
    out
}

pub fn change_to(before: &Index, snapshot: Arc<Index>) -> IndexChanged {
    let (old, new) = (entries(before), entries(&snapshot));
    let mut change = IndexChanged {
        added: Vec::new(),
        removed: Vec::new(),
        updated: Vec::new(),
        moved: Vec::new(),
        snapshot,
    };
    for (path, entry) in &new {
        match old.get(path) {
            None => change.added.push(path.clone()),
            Some(was) if was != entry => change.updated.push(path.clone()),
            Some(_) => {}
        }
    }
    let gone = old.keys().filter(|p| !new.contains_key(*p));
    change.removed.extend(gone.cloned());
    change
}

fn sorted(name: &str, keys: &[PathBuf]) -> Result<(), String> {
    match keys.windows(2).find(|w| w[0] >= w[1]) {
        Some(w) => Err(format!("{name} not strictly sorted at {w:?}")),
        None => Ok(()),
    }
}

fn found(snapshot: &Index, path: &Path, entry: &FileEntry) -> bool {
    match (snapshot.entry(path), entry) {
        (Some(Entry::Read(n)), FileEntry::Read(notes)) => notes.first() == Some(n),
        (Some(Entry::Unread(l)), FileEntry::Unread(want)) => l == want,
        _ => false,
    }
}

pub fn check_delta(before: &Index, event: &IndexChanged) -> Result<(), String> {
    let (added, removed, updated) = (&event.added, &event.removed, &event.updated);
    sorted("added", added)?;
    sorted("removed", removed)?;
    sorted("updated", updated)?;
    if let Some((from, _)) = event.moved.iter().find(|(from, to)| from == to) {
        return Err(format!("moved contains a no-op {from:?}"));
    }
    let after = entries(&event.snapshot);
    let mut applied = entries(before);
    for path in removed {
        applied
            .remove(path)
            .ok_or(format!("removed {path:?} was not there"))?;
    }
    for path in updated {
        let next = after.get(path).ok_or(format!("updated {path:?} is gone"))?;
        let prev = applied.insert(path.clone(), next.clone());
        match prev {
            Some(prev) if prev != *next => {}
            Some(_) => return Err(format!("updated {path:?} did not change")),
            None => return Err(format!("updated {path:?} was not there (or also removed)")),
        }
    }
    for path in added {
        if removed.binary_search(path).is_ok() {
            return Err(format!("{path:?} both removed and added"));
        }
        let next = after
            .get(path)
            .ok_or(format!("added {path:?} is not there"))?;
        if applied.insert(path.clone(), next.clone()).is_some() {
            return Err(format!(
                "added {path:?} was already there (or also updated)"
            ));
        }
    }
    if applied != after {
        let stale: Vec<_> = (after.iter())
            .filter(|(p, e)| applied.get(*p) != Some(*e))
            .map(|(p, _)| p)
            .chain(applied.keys().filter(|p| !after.contains_key(*p)))
            .collect();
        return Err(format!("the delta misses changes at {stale:?}"));
    }
    if let Some(path) = removed.iter().find(|p| event.snapshot.entry(p).is_some()) {
        return Err(format!("Index::entry({path:?}) finds a removed note"));
    }
    match after.iter().find(|(p, e)| !found(&event.snapshot, p, e)) {
        Some((path, _)) => Err(format!(
            "Index::entry({path:?}) disagrees with the snapshot"
        )),
        None => Ok(()),
    }
}
