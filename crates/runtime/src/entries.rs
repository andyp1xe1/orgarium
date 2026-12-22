use notebook::{Kind, Note};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

pub(crate) type Shared = Vec<Arc<Note>>;

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum State {
    Listed(Option<SystemTime>),
    Read(Shared),
    Folder,
    Other,
    Gone,
}

impl State {
    pub fn kind(&self) -> Option<Kind> {
        match self {
            State::Listed(_) | State::Read(_) => Some(Kind::Note),
            State::Folder => Some(Kind::Folder),
            State::Other => Some(Kind::Other),
            State::Gone => None,
        }
    }

    pub fn note(&self) -> Option<&Self> {
        (self.kind() == Some(Kind::Note)).then_some(self)
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Entries {
    map: BTreeMap<PathBuf, (u64, State)>,
    floor: u64,
    dirty: BTreeMap<PathBuf, Option<State>>,
}

impl Entries {
    pub fn iter(&self) -> impl Iterator<Item = (&PathBuf, u64, &State)> {
        self.map.iter().map(|(p, (at, state))| (p, *at, state))
    }

    pub fn get(&self, path: &Path) -> Option<(u64, &State)> {
        self.map.get(path).map(|(at, state)| (*at, state))
    }

    pub fn held(&self, path: &Path) -> Option<Kind> {
        self.get(path).and_then(|(_, state)| state.kind())
    }

    pub fn is_read(&self, path: &Path) -> bool {
        matches!(self.get(path), Some((_, State::Read(_))))
    }

    pub fn note(&self, path: &Path) -> Option<&State> {
        self.get(path).and_then(|(_, state)| state.note())
    }

    fn write(&mut self, path: PathBuf, g: u64, next: State) {
        let noted = next.note().is_some() || self.note(&path).is_some();
        if noted && !self.dirty.contains_key(&path) {
            let before = self.note(&path).cloned();
            self.dirty.insert(path.clone(), before);
        }
        self.map.insert(path, (g, next));
    }

    pub fn set(&mut self, path: PathBuf, g: u64, next: State) -> bool {
        if self.floor > g {
            return false;
        }
        let was = match self.map.get_mut(&path) {
            Some((at, _)) if *at > g => return false,
            Some((at, state)) if *state == next => {
                *at = g;
                return false;
            }
            Some((_, state)) => state.kind(),
            None => None,
        };
        let changed = was.is_some() || next != State::Gone;
        self.write(path, g, next);
        changed
    }

    pub fn set_file(&mut self, path: PathBuf, g: u64, next: State) -> bool {
        let is_file = match self.get(&path) {
            _ if self.floor > g => return false,
            Some((at, _)) if at > g => return false,
            Some((_, state)) => matches!(state.kind(), Some(Kind::Note | Kind::Other)),
            None => false,
        };
        let mut under = Vec::new();
        if !is_file {
            under.extend(self.under(&path).map(|(p, at, _)| (p.clone(), at)));
        }
        if under.iter().any(|(_, at)| *at > g) {
            return false;
        }
        let cleared = !under.is_empty();
        for (p, _) in under {
            self.write(p, g, State::Gone);
        }
        self.set(path, g, next) | cleared
    }

    fn under<'a>(&'a self, path: &'a Path) -> impl Iterator<Item = (&'a PathBuf, u64, &'a State)> {
        let under = self.map.range(path.to_path_buf()..);
        (under.take_while(move |(p, _)| p.starts_with(path)))
            .filter(|(_, (_, state))| *state != State::Gone)
            .map(|(p, (at, state))| (p, *at, state))
    }

    pub fn take_under(&mut self, path: &Path, g: u64) -> Vec<(PathBuf, State)> {
        let there: Vec<(PathBuf, State)> = (self.under(path))
            .filter(|(_, at, _)| *at <= g)
            .map(|(p, _, state)| (p.clone(), state.clone()))
            .collect();
        for (p, _) in &there {
            self.write(p.clone(), g, State::Gone);
        }
        there
    }

    pub fn vanish(&mut self, path: &Path, g: u64) -> Vec<(PathBuf, State)> {
        let there = self.take_under(path, g);
        self.set(path.to_path_buf(), g, State::Gone);
        there
    }

    pub fn drop_at(&mut self, g: u64, gone: impl Fn(&Path, u64, Kind) -> bool) {
        let gone: Vec<(PathBuf, u64)> = (self.iter())
            .filter(|(p, at, state)| state.kind().is_some_and(|kind| gone(p, *at, kind)))
            .map(|(p, at, _)| (p.clone(), at))
            .collect();
        for (path, at) in gone {
            self.write(path, at.max(g), State::Gone);
        }
    }

    pub fn finish(&mut self, g: u64, kept: impl Fn(&Path, &State) -> bool) -> bool {
        self.floor = self.floor.max(g);
        let pruned: Vec<PathBuf> = (self.iter())
            .filter(|(p, at, state)| *at <= g && !kept(p, state))
            .map(|(p, _, _)| p.clone())
            .collect();
        let mut changed = false;
        for path in pruned {
            changed |= self.held(&path).is_some();
            self.write(path.clone(), g, State::Gone);
            self.map.remove(&path);
        }
        changed
    }

    pub fn take_dirty(&mut self) -> BTreeMap<PathBuf, Option<State>> {
        std::mem::take(&mut self.dirty)
    }
}
