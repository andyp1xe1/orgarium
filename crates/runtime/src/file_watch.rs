use crate::io::{is_gone, unblock};
use futures_lite::future::{or, pending};
use gpui::{BackgroundExecutor, Task};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

const LOOK_EVERY: Duration = Duration::from_secs(2);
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

pub struct FileWatch {
    want: async_channel::Sender<BTreeSet<PathBuf>>,
    _task: Task<()>,
}

impl FileWatch {
    pub fn start(bg: &BackgroundExecutor) -> (Self, async_channel::Receiver<Vec<FileNews>>) {
        let (want, wanted) = async_channel::unbounded();
        let (send, news) = async_channel::unbounded();
        let _task = bg.spawn(run(wanted, send, bg.clone()));
        (Self { want, _task }, news)
    }

    pub fn want(&self, files: BTreeSet<PathBuf>) {
        _ = self.want.try_send(files);
    }
}

async fn run(
    wanted: async_channel::Receiver<BTreeSet<PathBuf>>,
    send: async_channel::Sender<Vec<FileNews>>,
    bg: BackgroundExecutor,
) {
    let mut files = Files::default();
    loop {
        let idle = files.wanted.is_empty();
        let look = async {
            if idle {
                pending::<()>().await;
            }
            bg.timer(LOOK_EVERY).await;
            Ok(None)
        };
        let want = async { wanted.recv().await.map(Some) };
        match or(want, look).await {
            Ok(Some(want)) => files.wanted = want,
            Ok(None) => {}
            Err(_) => return,
        }
        let missing;
        (files, missing) = unblock(&bg, move || {
            let missing = files.newly_missing();
            (files, missing)
        })
        .await;
        if missing {
            bg.timer(GONE_GRACE).await;
        }
        while let Ok(want) = wanted.try_recv() {
            files.wanted = want;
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
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Stamp {
    id: u64,
    created: Option<SystemTime>,
    modified: Option<SystemTime>,
    len: u64,
}

impl Stamp {
    fn of(path: &Path) -> Option<Self> {
        let meta = std::fs::metadata(path).ok()?;
        #[cfg(unix)]
        let id = std::os::unix::fs::MetadataExt::ino(&meta);
        #[cfg(not(unix))]
        let id = 0;
        Some(Self {
            id,
            created: meta.created().ok(),
            modified: meta.modified().ok(),
            len: meta.len(),
        })
    }

    fn same_folder(&self, other: &Self) -> bool {
        (self.id, self.created) == (other.id, other.created)
    }

    fn same_file(&self, other: &Self) -> bool {
        let sure = cfg!(unix) && self.created.is_some();
        let alike = (self.modified, self.len) == (other.modified, other.len);
        self.same_folder(other) && (sure || alike)
    }
}

#[derive(Default)]
struct Files {
    wanted: BTreeSet<PathBuf>,
    seen: BTreeMap<PathBuf, Option<Stamp>>,
    folders: BTreeMap<PathBuf, Stamp>,
}

impl Files {
    fn newly_missing(&self) -> bool {
        let there = |p: &&PathBuf| matches!(self.seen.get(*p), Some(Some(_)));
        self.wanted.iter().filter(there).any(|p| is_gone(p))
    }

    fn news(&mut self) -> Vec<FileNews> {
        self.seen.retain(|p, _| self.wanted.contains(p));
        let wanted = &self.wanted;
        (self.folders).retain(|dir, _| wanted.iter().any(|p| p.starts_with(dir)));
        let wanted: Vec<PathBuf> = self.wanted.iter().cloned().collect();
        wanted.into_iter().filter_map(|p| self.look(p)).collect()
    }

    fn look(&mut self, path: PathBuf) -> Option<FileNews> {
        let now = Stamp::of(&path);
        if now.is_none() && !is_gone(&path) {
            return None;
        }
        let before = self.seen.insert(path.clone(), now);
        if before == Some(now) {
            return None;
        }
        if now.is_some() {
            for dir in path.ancestors().skip(1) {
                let stamp = Stamp::of(dir);
                stamp.map(|stamp| self.folders.insert(dir.to_path_buf(), stamp));
            }
        }
        Some(match (before.flatten(), now) {
            (None, Some(now)) => FileNews::There {
                path,
                modified: now.modified,
            },
            (Some(_), Some(_)) => FileNews::Changed(path),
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
            notebook::is_note(&name) || at.extension() == path.extension()
        };
        let places = self.places(path.parent()?);
        let mut files = places.iter().flat_map(|dir| inside(dir)).filter(note);
        files.find(|at| at.is_file() && Stamp::of(at).is_some_and(|s| s.same_file(before)))
    }

    fn places(&self, dir: &Path) -> Vec<PathBuf> {
        if dir.is_dir() {
            return vec![dir.to_path_buf()];
        }
        let (Some(above), Some(before)) = (dir.parent(), self.folders.get(dir)) else {
            return Vec::new();
        };
        let beside = self.places(above).into_iter().flat_map(|at| inside(&at));
        let same = |at: &PathBuf| Stamp::of(at).is_some_and(|s| s.same_folder(before));
        beside.filter(|at| at.is_dir() && same(at)).collect()
    }
}

fn inside(dir: &Path) -> Vec<PathBuf> {
    let entries = std::fs::read_dir(dir).into_iter().flatten().flatten();
    entries.map(|entry| entry.path()).collect()
}

#[cfg(test)]
#[path = "file_watch_tests.rs"]
mod tests;
