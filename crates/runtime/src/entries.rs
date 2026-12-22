use notebook::{Kind, Note};
use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::ops::Bound;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

pub(crate) type Shared = Vec<Arc<Note>>;

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum State {
    Listed(Option<SystemTime>),
    Read(Shared),
    Other,
    Folder,
    Gone,
}

impl State {
    pub fn kind(&self) -> Option<Kind> {
        match self {
            State::Listed(_) | State::Read(_) => Some(Kind::Note),
            State::Other => Some(Kind::Other),
            State::Folder => Some(Kind::Folder),
            State::Gone => None,
        }
    }

    fn is_note(&self) -> bool {
        self.kind() == Some(Kind::Note)
    }

    fn is_file(&self) -> bool {
        matches!(self.kind(), Some(Kind::Note | Kind::Other))
    }

    fn tells_nothing_new(&self, next: &State) -> bool {
        let read = matches!((self, next), (State::Read(_), State::Listed(_)));
        *self != State::Gone && (read || self == next)
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Entries {
    root: PathBuf,
    map: BTreeMap<PathBuf, (u64, State)>,
    floor: u64,
    dirty: BTreeMap<PathBuf, Option<State>>,
}

impl Entries {
    pub fn new(root: PathBuf) -> Self {
        Self {
            root,
            map: BTreeMap::new(),
            floor: 0,
            dirty: BTreeMap::new(),
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = (&PathBuf, &State)> {
        self.map.iter().map(|(path, (_, state))| (path, state))
    }

    pub fn note(&self, path: &Path) -> Option<&State> {
        let (_, state) = self.map.get(path)?;
        state.is_note().then_some(state)
    }

    pub fn is_folder(&self, path: &Path) -> bool {
        path == self.root || matches!(self.map.get(path), Some((_, State::Folder)))
    }

    pub fn set(&mut self, path: PathBuf, g: u64, next: State) -> bool {
        if self.floor > g {
            return false;
        }
        let (mut held, mut replaced) = (false, Vec::new());
        let from = (Bound::Included(path.as_path()), Bound::Unbounded);
        let within = self.map.range_mut::<Path, _>(from);
        for (p, (at, state)) in within.take_while(|(p, _)| p.starts_with(&path)) {
            if *p == path {
                if *at > g {
                    return false;
                }
                if state.tells_nothing_new(&next) {
                    *at = g;
                    return false;
                }
                held = *state != State::Gone;
            } else if next == State::Folder {
                break;
            } else if *state != State::Gone {
                match *at > g {
                    true if next.is_file() => return false,
                    true => {}
                    false => replaced.push(p.clone()),
                }
            }
        }
        if next != State::Gone {
            match self.files_above(&path, g) {
                Some(files) => replaced.extend(files),
                None => return false,
            }
        }
        let changed = held || next != State::Gone || !replaced.is_empty();
        for path in replaced {
            self.write(path, g, State::Gone);
        }
        self.write(path, g, next);
        changed
    }

    pub fn list(&mut self, g: u64, listed: Vec<(PathBuf, State)>) {
        let all_newer = self.floor <= g && self.map.values().all(|(at, _)| *at > g);
        if !all_newer {
            for (path, state) in listed {
                self.set(path, g, state);
            }
            return;
        }
        let newer = std::mem::take(&mut self.map);
        let known = newer.iter().filter(|(_, (_, state))| state.is_note());
        for (path, (_, state)) in known {
            (self.dirty.entry(path.clone())).or_insert_with(|| Some(state.clone()));
        }
        let mut fresh: BTreeMap<_, _> = (listed.iter())
            .filter(|(_, state)| state.is_note())
            .map(|(path, _)| (path.clone(), None))
            .collect();
        fresh.append(&mut self.dirty);
        self.dirty = fresh;
        self.map = listed
            .into_iter()
            .map(|(p, state)| (p, (g, state)))
            .collect();
        for (path, (at, state)) in newer {
            self.set(path, at, state);
        }
    }

    fn files_above(&self, path: &Path, g: u64) -> Option<Vec<PathBuf>> {
        let mut files = Vec::new();
        for dir in path
            .ancestors()
            .skip(1)
            .take_while(|d| d.starts_with(&self.root))
        {
            match self.map.get(dir) {
                Some((at, State::Folder)) if *at <= g => break,
                None | Some((_, State::Folder)) => {}
                Some((at, _)) if *at > g => return None,
                Some((_, state)) if state.is_file() => files.push(dir.to_path_buf()),
                Some(_) => {}
            }
        }
        Some(files)
    }

    pub fn take(&mut self, path: &Path, g: u64) -> Vec<(PathBuf, State)> {
        let within = (Bound::Included(path), Bound::Unbounded);
        let taken = (self.map.range::<Path, _>(within))
            .take_while(|(p, _)| p.starts_with(path))
            .filter(|(_, (at, state))| *at <= g && *state != State::Gone)
            .map(|(p, (_, state))| (p.clone(), state.clone()))
            .collect();
        self.set(path.to_path_buf(), g, State::Gone);
        taken
    }

    pub fn drop_if(&mut self, g: u64, gone: impl Fn(&Path, u64, Kind) -> bool) {
        let gone: Vec<(PathBuf, u64)> = (self.map.iter())
            .filter(|(p, (at, state))| state.kind().is_some_and(|kind| gone(p, *at, kind)))
            .map(|(p, (at, _))| (p.clone(), *at))
            .collect();
        for (path, at) in gone {
            self.write(path, at.max(g), State::Gone);
        }
    }

    pub fn finish(&mut self, g: u64) -> bool {
        self.floor = self.floor.max(g);
        let unseen: Vec<PathBuf> = (self.map.iter())
            .filter(|(_, (at, state))| match state {
                State::Gone | State::Listed(_) => *at <= g,
                _ => *at < g,
            })
            .map(|(p, _)| p.clone())
            .collect();
        let mut changed = false;
        for path in unseen {
            changed |= self.map[&path].1 != State::Gone;
            self.write(path.clone(), g, State::Gone);
            self.map.remove(&path);
        }
        changed
    }

    fn write(&mut self, path: PathBuf, g: u64, next: State) {
        let noted = next.is_note();
        let mut keep = |path: &PathBuf, before| {
            self.dirty.entry(path.clone()).or_insert(before);
        };
        match self.map.entry(path) {
            Entry::Vacant(entry) => {
                if noted {
                    keep(entry.key(), None);
                }
                entry.insert((g, next));
            }
            Entry::Occupied(mut entry) => {
                let (_, before) = entry.insert((g, next));
                if noted || before.is_note() {
                    keep(entry.key(), Some(before).filter(State::is_note));
                }
            }
        }
    }

    pub fn take_dirty(&mut self) -> BTreeMap<PathBuf, Option<State>> {
        std::mem::take(&mut self.dirty)
    }
}
