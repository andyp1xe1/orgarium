use crate::details::Detail;
use crate::io::{is_gone, modified, unblock};
use gpui::BackgroundExecutor;
use notebook::Scope;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

pub const GONE_GRACE: Duration = Duration::from_millis(500);

#[derive(Clone, Debug, Default)]
pub struct NoteFiles(BTreeMap<PathBuf, File>);

#[derive(Clone, Debug)]
struct File {
    detail: Detail,
    stamp: Option<Stamp>,
}

#[derive(Clone, Debug)]
pub struct Ask {
    pub wanted: BTreeSet<PathBuf>,
    pub covered: BTreeSet<PathBuf>,
    pub roots: Vec<PathBuf>,
}

impl NoteFiles {
    pub fn get(&self, path: &Path) -> Option<&Detail> {
        self.0.get(path).map(|f| &f.detail)
    }

    pub fn read_again(&mut self, path: &Path) {
        if let Some(file) = self.0.get_mut(path) {
            file.detail.read = false;
        }
    }

    pub fn follow(&mut self, to: impl Fn(&Path) -> Option<PathBuf>) {
        for (from, mut file) in std::mem::take(&mut self.0) {
            if let Some(to) = to(&from) {
                file.detail.read &= to == from || file.detail.gone;
                self.0.insert(to, file);
            }
        }
    }

    pub fn forget(&mut self, path: &Path) {
        self.0.remove(path);
    }

    pub async fn look(self, ask: Ask, bg: &BackgroundExecutor) -> Self {
        let (files, ask) = (Arc::new(self), Arc::new(ask));
        let mut waited = BTreeSet::new();
        loop {
            let (f, a) = (Arc::clone(&files), Arc::clone(&ask));
            let (looked, missing) = unblock(bg, move || f.look_once(&a)).await;
            if missing.is_subset(&waited) {
                return looked;
            }
            waited = missing;
            bg.timer(GONE_GRACE).await;
        }
    }

    fn look_once(&self, ask: &Ask) -> (Self, BTreeSet<PathBuf>) {
        let (mut files, mut missing) = (BTreeMap::new(), BTreeSet::new());
        for path in &ask.wanted {
            let stamp = Stamp::of(path);
            if stamp.is_none() && self.0.get(path).is_some_and(|f| f.stamp.is_some()) {
                missing.insert(path.clone());
            }
            let detail = self.detail(path, stamp, ask);
            files.insert(path.clone(), File { detail, stamp });
        }
        (Self(files), missing)
    }

    fn detail(&self, path: &Path, stamp: Option<Stamp>, ask: &Ask) -> Detail {
        let scope = Some(Scope::for_note(path, &ask.roots));
        if stamp.is_none() && (is_gone(path) || path.is_dir()) {
            return Detail {
                scope,
                read: true,
                gone: true,
                ..Default::default()
            };
        }
        let known = (self.0.get(path)).filter(|f| f.stamp.is_some() && f.stamp == stamp);
        let covered = ask.covered.contains(path);
        if let Some(known) = known.filter(|f| f.detail.read || covered) {
            return Detail {
                scope,
                ..known.detail.clone()
            };
        }
        if covered {
            return Detail {
                scope,
                ..Default::default()
            };
        }
        let text = stamp.and_then(|_| notebook::read_text(path).ok());
        let note = text.and_then(|(text, modified)| {
            let notes = notebook::notes_read(&org_syntax::parse(&text), path, modified);
            notes.into_iter().next().map(Arc::new)
        });
        Detail {
            scope,
            modified: note.as_ref().map_or_else(|| modified(path), |n| n.modified),
            note,
            read: true,
            gone: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Stamp {
    created: Option<SystemTime>,
    modified: Option<SystemTime>,
    len: u64,
}

impl Stamp {
    fn of(path: &Path) -> Option<Self> {
        let meta = std::fs::metadata(path).ok()?;
        meta.is_file().then(|| Self {
            created: meta.created().ok(),
            modified: meta.modified().ok(),
            len: meta.len(),
        })
    }
}

#[cfg(test)]
#[path = "note_files_tests.rs"]
mod tests;
