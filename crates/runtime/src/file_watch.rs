use crate::io::{is_gone, unblock};
use gpui::{BackgroundExecutor, Task};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::Metadata;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

const GONE_GRACE: Duration = Duration::from_millis(500);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileNews {
    There {
        path: PathBuf,
        modified: Option<SystemTime>,
    },
    Changed(PathBuf),
    Gone(PathBuf),
    Moved {
        from: PathBuf,
        to: PathBuf,
    },
}

enum Ask {
    Want(BTreeSet<PathBuf>),
    Look,
}

pub struct FileWatch {
    ask: async_channel::Sender<Ask>,
    _task: Task<()>,
}

impl FileWatch {
    pub fn start(bg: &BackgroundExecutor) -> (Self, async_channel::Receiver<Vec<FileNews>>) {
        let (ask, asked) = async_channel::unbounded();
        let (send, news) = async_channel::unbounded();
        let _task = bg.spawn(run(asked, send, bg.clone()));
        (Self { ask, _task }, news)
    }

    pub fn want(&self, files: BTreeSet<PathBuf>) {
        _ = self.ask.try_send(Ask::Want(files));
    }

    pub fn look(&self) {
        _ = self.ask.try_send(Ask::Look);
    }
}

async fn run(
    asked: async_channel::Receiver<Ask>,
    send: async_channel::Sender<Vec<FileNews>>,
    bg: BackgroundExecutor,
) {
    let mut files = Files::default();
    while let Ok(first) = asked.recv().await {
        files.hear(first);
        loop {
            while let Ok(more) = asked.try_recv() {
                files.hear(more);
            }
            let news;
            (files, news) = unblock(&bg, move || {
                let news = files.news();
                (files, news)
            })
            .await;
            if !news.is_empty() && send.send(news).await.is_err() {
                return;
            }
            if files.missing.is_empty() {
                break;
            }
            bg.timer(GONE_GRACE).await;
        }
    }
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

type Seen = BTreeMap<PathBuf, Option<Stamp>>;

#[derive(Default)]
struct Files {
    wanted: BTreeSet<PathBuf>,
    seen: Seen,
    folders: BTreeMap<PathBuf, Stamp>,
    missing: BTreeSet<PathBuf>,
}

impl Files {
    fn hear(&mut self, ask: Ask) {
        if let Ask::Want(files) = ask {
            self.seen.retain(|p, _| files.contains(p));
            self.wanted = files;
        }
    }

    fn news(&mut self) -> Vec<FileNews> {
        self.missing.retain(|p| self.wanted.contains(p));
        let wanted = &self.wanted;
        (self.folders).retain(|dir, _| wanted.iter().any(|p| p.starts_with(dir)));
        let wanted: Vec<PathBuf> = self.wanted.iter().cloned().collect();
        let before = self.seen.clone();
        let news = wanted.into_iter();
        news.filter_map(|p| self.look(p, &before)).collect()
    }

    fn look(&mut self, path: PathBuf, all: &Seen) -> Option<FileNews> {
        let now = Stamp::file(&path);
        if now.is_none() && !is_gone(&path) && !path.is_dir() {
            return None;
        }
        let before = self.seen.get(&path).copied();
        let waited = self.missing.remove(&path);
        if before == Some(now) {
            return None;
        }
        if now.is_none() && before.flatten().is_some() && !waited {
            self.missing.insert(path);
            return None;
        }
        self.seen.insert(path.clone(), now);
        if now.is_some() {
            for dir in path.ancestors().skip(1) {
                let stamp = Stamp::folder(dir);
                stamp.map(|stamp| self.folders.insert(dir.to_path_buf(), stamp));
            }
        }
        Some(match (before.flatten(), now) {
            (None, Some(now)) => FileNews::There {
                path,
                modified: now.modified,
            },
            (Some(before), Some(now)) => {
                let mut others = all.iter().filter(|(p, _)| **p != path);
                let taken = others.any(|(_, s)| s.is_some_and(|s| s.same_file(&now)));
                match taken.then(|| self.renamed(&path, &before)).flatten() {
                    Some(to) => FileNews::Moved { from: path, to },
                    None => FileNews::Changed(path),
                }
            }
            (None, None) => FileNews::Gone(path),
            (Some(before), None) => match self.renamed(&path, &before) {
                Some(to) => FileNews::Moved { from: path, to },
                None => FileNews::Gone(path),
            },
        })
    }

    fn renamed(&self, path: &Path, before: &Stamp) -> Option<PathBuf> {
        let note = |at: &PathBuf| {
            let name = at.file_name().unwrap_or_default().to_string_lossy();
            let kept = name.starts_with('.') || name.ends_with('~');
            !kept && (notebook::is_note(&name) || at.extension() == path.extension())
        };
        let places = self.places(path.parent()?);
        let mut files = places.iter().flat_map(|dir| inside(dir)).filter(note);
        files.find(|at| Stamp::file(at).is_some_and(|s| s.same_file(before)))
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

#[cfg(test)]
#[path = "file_watch_tests.rs"]
mod tests;
