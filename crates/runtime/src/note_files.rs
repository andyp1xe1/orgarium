use crate::details::Detail;
use crate::io::{is_gone, modified, unblock};
use gpui::BackgroundExecutor;
use notebook::Scope;
use std::collections::{BTreeMap, BTreeSet};
use std::fs::Metadata;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

pub const GONE_GRACE: Duration = Duration::from_millis(500);

#[derive(Clone, Debug, Default)]
pub struct NoteFiles {
    files: BTreeMap<PathBuf, File>,
    folders: BTreeMap<PathBuf, Stamp>,
}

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

#[derive(Debug, Default)]
pub struct Looked {
    pub files: NoteFiles,
    pub moved: BTreeMap<PathBuf, PathBuf>,
}

impl NoteFiles {
    pub fn get(&self, path: &Path) -> Option<&Detail> {
        self.files.get(path).map(|f| &f.detail)
    }

    pub fn read_again(&mut self, path: &Path) {
        if let Some(file) = self.files.get_mut(path) {
            file.detail.read = false;
        }
    }

    pub fn follow(&mut self, to: impl Fn(&Path) -> Option<PathBuf>) {
        for (from, mut file) in std::mem::take(&mut self.files) {
            if let Some(to) = to(&from) {
                file.detail.read &= to == from || file.detail.gone;
                self.files.insert(to, file);
            }
        }
    }

    pub async fn look(self, ask: Ask, bg: &BackgroundExecutor) -> Looked {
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

    fn look_once(&self, ask: &Ask) -> (Looked, BTreeSet<PathBuf>) {
        let (mut looked, mut missing) = (Looked::default(), BTreeSet::new());
        let before = |path: &Path| self.files.get(path).and_then(|f| f.stamp);
        let mut there = BTreeMap::new();
        for path in &ask.wanted {
            let (was, now) = (before(path), Stamp::file(path));
            let taken = || {
                let mut others = ask.wanted.iter().filter(|p| *p != path);
                now.is_some_and(|now| {
                    others.any(|p| before(p).is_some_and(|other| other.same_file(&now)))
                })
            };
            let left = was.filter(|was| match &now {
                Some(now) => !was.same_file(now) && taken(),
                None => true,
            });
            if now.is_none() && was.is_some() {
                missing.insert(path.clone());
            }
            match left.and_then(|was| self.renamed(path, &was)) {
                Some(to) => {
                    there.insert(to.clone(), Stamp::file(&to));
                    looked.moved.insert(path.clone(), to);
                }
                None => _ = there.entry(path.clone()).or_insert(now),
            }
        }
        for (path, stamp) in there {
            for dir in path.ancestors().skip(1) {
                if stamp.is_some() && !looked.files.folders.contains_key(dir) {
                    let folder = Stamp::folder(dir);
                    folder.map(|s| looked.files.folders.insert(dir.to_path_buf(), s));
                }
            }
            let detail = self.detail(&path, stamp, ask);
            looked.files.files.insert(path, File { detail, stamp });
        }
        (looked, missing)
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
        let known = (self.files.get(path)).filter(|f| f.stamp.is_some() && f.stamp == stamp);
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

    fn renamed(&self, path: &Path, before: &Stamp) -> Option<PathBuf> {
        let note = |at: &PathBuf| {
            let name = at.file_name().unwrap_or_default().to_string_lossy();
            let kept = name.starts_with('.') || name.ends_with('~');
            !kept && (notebook::is_note(&name) || at.extension() == path.extension())
        };
        let places = self.places(path.parent()?);
        let files = places.iter().flat_map(|dir| inside(dir)).filter(note);
        let same = |at: &PathBuf| Stamp::file(at).is_some_and(|s| s.same_file(before));
        let mut same: Vec<PathBuf> = files.filter(same).collect();
        match same
            .iter()
            .position(|at| at.file_name() == path.file_name())
        {
            Some(at) => Some(same.swap_remove(at)),
            None if same.len() == 1 => same.pop(),
            None => None,
        }
    }

    fn places(&self, dir: &Path) -> Vec<PathBuf> {
        if dir.is_dir() {
            return vec![dir.to_path_buf()];
        }
        let (Some(above), Some(before)) = (dir.parent(), self.folders.get(dir)) else {
            return Vec::new();
        };
        let beside = self.places(above).into_iter().flat_map(|at| inside(&at));
        let same = |at: &PathBuf| Stamp::folder(at).is_some_and(|s| s.same_folder(before));
        beside.filter(same).collect()
    }
}

fn inside(dir: &Path) -> Vec<PathBuf> {
    let entries = std::fs::read_dir(dir).into_iter().flatten().flatten();
    let real = entries.filter(|e| e.file_type().is_ok_and(|t| !t.is_symlink()));
    real.map(|entry| entry.path()).collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Stamp {
    id: Option<(u64, u64)>,
    created: Option<SystemTime>,
    modified: Option<SystemTime>,
    len: u64,
}

impl Stamp {
    fn of(meta: &Metadata) -> Self {
        #[cfg(unix)]
        let id = {
            use std::os::unix::fs::MetadataExt;
            Some((meta.dev(), meta.ino()))
        };
        #[cfg(not(unix))]
        let id = None;
        Self {
            id,
            created: meta.created().ok(),
            modified: meta.modified().ok(),
            len: meta.len(),
        }
    }

    fn file(path: &Path) -> Option<Self> {
        let meta = std::fs::metadata(path).ok()?;
        meta.is_file().then(|| Self::of(&meta))
    }

    fn folder(path: &Path) -> Option<Self> {
        let meta = std::fs::metadata(path).ok()?;
        meta.is_dir().then(|| Self::of(&meta))
    }

    fn same_folder(&self, other: &Self) -> bool {
        let known = self.id.is_some() || self.created.is_some();
        known && (self.id, self.created) == (other.id, other.created)
    }

    fn same_file(&self, other: &Self) -> bool {
        let sure = self.id.is_some() && self.created.is_some();
        let alike = (self.modified, self.len) == (other.modified, other.len);
        self.same_folder(other) && (sure || alike)
    }
}

#[cfg(test)]
#[path = "note_files_tests.rs"]
mod tests;
