use crate::io::{is_gone, modified, unblock};
use crate::watch::WATCH_DEBOUNCE;
use gpui::{BackgroundExecutor, Task};
use notify::event::{ModifyKind, RenameMode};
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

const GONE_GRACE: Duration = Duration::from_millis(500);
const LOOK_EVERY: Duration = Duration::from_secs(2);

/// An open watch keeps Windows from renaming any folder above it.
const LOOKS: bool = cfg!(windows);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileNews {
    There {
        path: PathBuf,
        modified: Option<SystemTime>,
    },
    Gone(PathBuf),
    Moved {
        from: PathBuf,
        to: PathBuf,
    },
}

enum Told {
    Want(BTreeSet<PathBuf>),
    Heard(notify::Result<Event>),
    Look,
}

pub struct FileWatch {
    tell: async_channel::Sender<Told>,
    _task: Task<()>,
}

impl FileWatch {
    pub fn start(bg: &BackgroundExecutor) -> (Self, async_channel::Receiver<Vec<FileNews>>) {
        let (tell, told) = async_channel::unbounded();
        let (send, news) = async_channel::unbounded();
        let files = Files::new(tell.clone());
        let _task = bg.spawn(run(files, told, send, bg.clone()));
        (Self { tell, _task }, news)
    }

    pub fn want(&self, files: BTreeSet<PathBuf>) {
        _ = self.tell.try_send(Told::Want(files));
    }
}

async fn run(
    mut files: Files,
    told: async_channel::Receiver<Told>,
    send: async_channel::Sender<Vec<FileNews>>,
    bg: BackgroundExecutor,
) {
    loop {
        let look = async {
            match LOOKS {
                true => bg.timer(LOOK_EVERY).await,
                false => std::future::pending().await,
            }
            Ok(Told::Look)
        };
        let Ok(first) = futures_lite::future::or(told.recv(), look).await else {
            return;
        };
        files.hear(first);
        if !files.due() {
            continue;
        }
        bg.timer(WATCH_DEBOUNCE).await;
        files.hear_all(&told);
        let missing;
        (files, missing) = unblock(&bg, move || {
            files.follow_folders();
            let missing = files.newly_missing();
            (files, missing)
        })
        .await;
        if missing {
            bg.timer(GONE_GRACE).await;
            files.hear_all(&told);
        }
        let news;
        (files, news) = unblock(&bg, move || {
            files.follow_folders();
            let news = files.news();
            (files, news)
        })
        .await;
        if !news.is_empty() && send.send(news).await.is_err() {
            return;
        }
    }
}

struct Files {
    tell: async_channel::Sender<Told>,
    watcher: Option<RecommendedWatcher>,
    folders: BTreeSet<PathBuf>,
    wanted: BTreeSet<PathBuf>,
    changed: bool,
    touched: BTreeSet<PathBuf>,
    lost: BTreeSet<PathBuf>,
    left: Option<(Option<usize>, PathBuf)>,
    renames: Vec<(PathBuf, PathBuf)>,
    stamps: BTreeMap<PathBuf, Stamp>,
    told: BTreeMap<PathBuf, FileNews>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Stamp {
    created: SystemTime,
    modified: SystemTime,
    len: u64,
}

impl Stamp {
    fn of(path: &Path) -> Option<Self> {
        let meta = std::fs::metadata(path).ok()?;
        Some(Self {
            created: meta.created().ok()?,
            modified: meta.modified().ok()?,
            len: meta.len(),
        })
    }
}

impl Files {
    fn new(tell: async_channel::Sender<Told>) -> Self {
        Self {
            tell,
            watcher: None,
            folders: BTreeSet::new(),
            wanted: BTreeSet::new(),
            changed: false,
            touched: BTreeSet::new(),
            lost: BTreeSet::new(),
            left: None,
            renames: Vec::new(),
            stamps: BTreeMap::new(),
            told: BTreeMap::new(),
        }
    }

    fn due(&self) -> bool {
        self.changed || !self.touched.is_empty()
    }

    fn hear_all(&mut self, told: &async_channel::Receiver<Told>) {
        while let Ok(more) = told.try_recv() {
            self.hear(more);
        }
    }

    fn hear(&mut self, told: Told) {
        let event = match told {
            Told::Want(files) => {
                self.touched.extend(files.difference(&self.wanted).cloned());
                self.wanted = files;
                self.changed = true;
                return;
            }
            Told::Look => {
                self.touched.extend(self.wanted.iter().cloned());
                return;
            }
            Told::Heard(Ok(event)) if !event.need_rescan() => event,
            Told::Heard(_) => {
                self.touched.extend(self.wanted.iter().cloned());
                self.lost.extend(self.folders.iter().cloned());
                return;
            }
        };
        if let (EventKind::Modify(ModifyKind::Name(mode)), Some(path)) =
            (event.kind, event.paths.first())
        {
            match mode {
                RenameMode::From => self.left = Some((event.tracker(), path.clone())),
                RenameMode::To => {
                    let paired = self.left.take_if(|(t, _)| *t == event.tracker());
                    self.renames
                        .extend(paired.map(|(_, from)| (from, path.clone())));
                }
                _ => {}
            }
        }
        let moved = matches!(
            event.kind,
            EventKind::Remove(_) | EventKind::Modify(ModifyKind::Name(_))
        );
        for path in event.paths {
            let under = self.wanted.iter().filter(|f| f.starts_with(&path));
            self.touched.extend(under.cloned());
            if moved && self.folders.contains(&path) {
                self.lost.insert(path);
            }
        }
    }

    fn newly_missing(&self) -> bool {
        let gone = |p: &PathBuf| matches!(self.told.get(p), Some(FileNews::Gone(_)));
        let mut touched = self.touched.iter().filter(|p| self.wanted.contains(*p));
        touched.any(|p| !gone(p) && is_gone(p))
    }

    fn follow_folders(&mut self) {
        if LOOKS {
            return;
        }
        let Some(mut watcher) = self.watcher.take().or_else(|| self.watcher()) else {
            return;
        };
        for folder in std::mem::take(&mut self.lost) {
            _ = watcher.unwatch(&folder);
            self.folders.remove(&folder);
        }
        loop {
            let nearest = |file: &PathBuf| {
                let mut above = file.ancestors().skip(1);
                above.find(|dir| dir.is_dir()).map(Path::to_path_buf)
            };
            let mut folders: BTreeSet<PathBuf> = self.wanted.iter().filter_map(nearest).collect();
            let above = folders.iter().filter_map(|f| f.parent());
            let above: Vec<_> = above.map(Path::to_path_buf).collect();
            folders.extend(above);
            for old in self.folders.difference(&folders) {
                _ = watcher.unwatch(old);
            }
            let new: Vec<_> = folders.difference(&self.folders).cloned().collect();
            for folder in &new {
                _ = watcher.watch(folder, RecursiveMode::NonRecursive);
                let under = self.wanted.iter().filter(|f| f.starts_with(folder));
                self.touched.extend(under.cloned());
            }
            self.folders = folders;
            if new.is_empty() {
                break;
            }
        }
        self.watcher = Some(watcher);
    }

    fn watcher(&self) -> Option<RecommendedWatcher> {
        let tell = self.tell.clone();
        notify::recommended_watcher(move |res: notify::Result<Event>| {
            if !matches!(&res, Ok(e) if matches!(e.kind, EventKind::Access(_))) {
                _ = tell.try_send(Told::Heard(res));
            }
        })
        .ok()
    }

    fn news(&mut self) -> Vec<FileNews> {
        self.changed = false;
        let renames = std::mem::take(&mut self.renames);
        self.stamps.retain(|p, _| self.wanted.contains(p));
        self.told.retain(|p, _| self.wanted.contains(p));
        let mut news = Vec::new();
        for path in std::mem::take(&mut self.touched) {
            if !self.wanted.contains(&path) {
                continue;
            }
            let now = if is_gone(&path) {
                let stamp = self.stamps.get(&path);
                let to = renamed(&path, &renames).or_else(|| same_file(&path, stamp?));
                match to {
                    Some(to) => FileNews::Moved {
                        from: path.clone(),
                        to,
                    },
                    None => FileNews::Gone(path.clone()),
                }
            } else {
                let stamp = Stamp::of(&path);
                stamp.map(|stamp| self.stamps.insert(path.clone(), stamp));
                FileNews::There {
                    path: path.clone(),
                    modified: modified(&path),
                }
            };
            if self.told.get(&path) != Some(&now) {
                self.told.insert(path, now.clone());
                news.push(now);
            }
        }
        news
    }
}

fn same_file(path: &Path, stamp: &Stamp) -> Option<PathBuf> {
    let beside = std::fs::read_dir(path.parent()?).ok()?;
    let mut beside = beside.flatten().map(|entry| entry.path());
    beside.find(|at| at.extension() == path.extension() && Stamp::of(at) == Some(*stamp))
}

fn renamed(path: &Path, renames: &[(PathBuf, PathBuf)]) -> Option<PathBuf> {
    let mut at = path.to_path_buf();
    for (from, to) in renames {
        at = notebook::remap_path(&at, from, to).unwrap_or(at);
    }
    let name = at.file_name()?.to_string_lossy();
    let note = notebook::is_note(&name) || at.extension() == path.extension();
    (at != path && note && at.is_file()).then_some(at)
}

#[cfg(test)]
#[path = "file_watch_tests.rs"]
mod tests;
