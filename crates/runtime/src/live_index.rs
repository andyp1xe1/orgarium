use crate::changed::IndexChanged;
use crate::marks::Marks;
use notebook::{Complete, Filter, Index, Listed, Note, Progress, Scope};
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Arrivals {
    pub files: Vec<PathBuf>,
    pub folders: Vec<PathBuf>,
    pub others: Vec<PathBuf>,
}

type Shared = Vec<Arc<Note>>;

#[derive(Clone, Debug, PartialEq)]
enum State {
    Listed(Option<SystemTime>),
    Read(Shared),
    Gone,
}

impl State {
    fn shown(&self) -> Option<&Self> {
        (*self != State::Gone).then_some(self)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FirstScan {
    Walking(Option<u64>),
    Reading(u64),
    Done,
}

#[derive(Clone, Debug)]
pub struct LiveIndex {
    scope: Scope,
    rules: Arc<Filter>,
    files: BTreeMap<PathBuf, (u64, State)>,
    folders: Marks,
    others: Marks,
    gen_seq: u64,
    scan_floor: u64,
    first: FirstScan,
    dirty: BTreeMap<PathBuf, Option<State>>,
    moved: Vec<(PathBuf, PathBuf)>,
}

impl LiveIndex {
    pub fn new(scope: Scope) -> Self {
        Self {
            rules: Arc::new(scope.filter()),
            scope,
            files: BTreeMap::new(),
            folders: Marks::default(),
            others: Marks::default(),
            gen_seq: 0,
            scan_floor: 0,
            first: FirstScan::Walking(None),
            dirty: BTreeMap::new(),
            moved: Vec::new(),
        }
    }

    pub fn root(&self) -> &Path {
        self.scope.root()
    }

    pub fn rules(&self) -> &Arc<Filter> {
        &self.rules
    }

    pub fn takes_note(&self, path: &Path) -> bool {
        self.rules.covers(path, false)
    }

    pub fn takes_other(&self, path: &Path) -> bool {
        !self.rules.covers(path, false) && self.rules.holds(path, false)
    }

    fn holds_folder(&self, dir: &Path) -> bool {
        let kept = || self.rules.holds(dir, true);
        matches!(self.scope, Scope::Folder(_))
            && dir != self.root()
            && self.scope.holds(dir)
            && kept()
    }

    pub fn set_rules(&mut self, rules: Arc<Filter>) -> bool {
        self.rules = rules;
        let g = self.next_gen();
        let left: Vec<PathBuf> = (self.files.iter())
            .filter(|(p, (_, s))| s.shown().is_some() && !self.rules.covers(p, false))
            .map(|(p, _)| p.clone())
            .collect();
        let mut changed = !left.is_empty();
        for path in left {
            self.write(path, g, State::Gone);
        }
        let rules = Arc::clone(&self.rules);
        changed |= self.folders.keep_only(|p| rules.holds(p, true), g);
        changed
            | self
                .others
                .keep_only(|p| !rules.covers(p, false) && rules.holds(p, false), g)
    }

    pub fn next_gen(&mut self) -> u64 {
        self.gen_seq += 1;
        self.gen_seq
    }

    fn floor(&self, path: &Path) -> u64 {
        let at = self.files.get(path).map_or(0, |(g, _)| *g);
        at.max(self.scan_floor)
    }

    fn shown_at(&self, path: &Path) -> Option<&State> {
        self.files.get(path).and_then(|(_, s)| s.shown())
    }

    fn mark_dirty(&mut self, path: &Path) {
        if !self.dirty.contains_key(path) {
            let before = self.shown_at(path).cloned();
            self.dirty.insert(path.to_path_buf(), before);
        }
    }

    fn write(&mut self, path: PathBuf, op_gen: u64, next: State) {
        self.mark_dirty(&path);
        self.files.insert(path, (op_gen, next));
    }

    fn unlist(&mut self, path: &Path) -> bool {
        self.mark_dirty(path);
        let gone = self.files.remove(path);
        gone.is_some_and(|(_, s)| s.shown().is_some())
    }

    fn set(&mut self, path: PathBuf, op_gen: u64, next: State) -> bool {
        let next = match next.shown().is_some() && !self.takes_note(&path) {
            true => State::Gone,
            false => next,
        };
        if let Some((at, state)) = self.files.get_mut(&path)
            && *state == next
        {
            *at = op_gen;
            return false;
        }
        let changed = self.shown_at(&path) != next.shown();
        self.write(path, op_gen, next);
        changed
    }

    pub fn upsert(&mut self, path: PathBuf, entries: Vec<Note>) -> bool {
        self.upsert_read(path, entries, None)
    }

    pub fn upsert_read(
        &mut self,
        path: PathBuf,
        mut entries: Vec<Note>,
        read_at: Option<SystemTime>,
    ) -> bool {
        let known = match self.files.get(&path).map(|(_, s)| s) {
            Some(State::Read(notes)) => notes.first().and_then(|n| n.modified),
            Some(State::Listed(at)) => *at,
            Some(State::Gone) | None => None,
        };
        let modified = read_at.max(known);
        entries.iter_mut().for_each(|n| n.modified = modified);
        let g = self.next_gen();
        self.apply_changes(g, vec![(path, entries)], Vec::new())
    }

    pub fn remove(&mut self, path: PathBuf) -> bool {
        let g = self.next_gen();
        self.apply_changes(g, Vec::new(), vec![path])
    }

    pub fn apply_changes(
        &mut self,
        op_gen: u64,
        parsed: Vec<(PathBuf, Vec<Note>)>,
        removed: Vec<PathBuf>,
    ) -> bool {
        let updates = (parsed.into_iter())
            .map(|(p, v)| (p, State::Read(v.into_iter().map(Arc::new).collect())))
            .chain(removed.into_iter().map(|p| (p, State::Gone)));
        let mut changed = false;
        for (path, next) in updates {
            if self.floor(&path) <= op_gen {
                changed |= self.set(path, op_gen, next);
            }
        }
        changed
    }

    pub fn begin_scan(&mut self, scan_gen: u64) {
        self.first = match self.first {
            FirstScan::Walking(_) => FirstScan::Walking(Some(scan_gen)),
            FirstScan::Reading(_) => FirstScan::Reading(scan_gen),
            FirstScan::Done => FirstScan::Done,
        };
    }

    pub fn awaits_scan(&self, scan_gen: u64) -> bool {
        self.first == FirstScan::Walking(Some(scan_gen))
    }

    pub fn progress(&self) -> Progress {
        let unread = || (self.files.values()).any(|(_, s)| matches!(s, State::Listed(_)));
        match self.first {
            FirstScan::Walking(_) => Progress::Walking,
            FirstScan::Reading(_) => Progress::Listed,
            FirstScan::Done if unread() => Progress::CatchingUp,
            FirstScan::Done => Progress::Read,
        }
    }

    pub fn list(&mut self, op_gen: u64, listed: &[Listed]) -> bool {
        let before = self.progress();
        let at = match self.first {
            FirstScan::Walking(g) => Some(g),
            FirstScan::Reading(g) => Some(Some(g)),
            FirstScan::Done => None,
        };
        if at.is_some_and(|g| g.is_none_or(|a| a <= op_gen)) {
            self.first = FirstScan::Reading(op_gen);
        }
        let mut changed = before != self.progress();
        for note in listed {
            changed |= self.list_one(op_gen, note.path.clone(), note.modified);
        }
        changed
    }

    pub fn arrived(&mut self, arrivals: &Arrivals) -> (bool, Vec<PathBuf>) {
        let mut changed = false;
        for dir in &arrivals.folders {
            changed |= self.add_folder(dir.clone());
        }
        let mut notes = Vec::new();
        for file in arrivals.files.iter().chain(&arrivals.others) {
            match self.takes_note(file) {
                true => notes.push(file.clone()),
                false => changed |= self.mark_other(file.clone(), true),
            }
        }
        changed |= self.list_arrived(&notes);
        (changed, notes)
    }

    pub fn list_arrived(&mut self, files: &[PathBuf]) -> bool {
        let g = self.next_gen();
        let mut changed = false;
        for path in files {
            changed |= self.list_one(g, path.clone(), None);
        }
        changed
    }

    fn list_one(&mut self, op_gen: u64, path: PathBuf, modified: Option<SystemTime>) -> bool {
        let read = matches!(self.files.get(&path), Some((_, State::Read(_))));
        self.floor(&path) <= op_gen && !read && self.set(path, op_gen, State::Listed(modified))
    }

    pub fn unread_first(&self, mut files: Vec<PathBuf>) -> Vec<PathBuf> {
        let unread = |p: &PathBuf| matches!(self.files.get(p), Some((_, State::Listed(_))));
        files.sort_by_key(|p| !unread(p));
        files
    }

    pub fn add_folder(&mut self, dir: PathBuf) -> bool {
        if !self.holds_folder(&dir) {
            return false;
        }
        let g = self.next_gen();
        let mut changed = false;
        let mut cur = dir.as_path();
        while self.holds_folder(cur) {
            changed |= self.folders.mark(cur.to_path_buf(), g, true);
            let Some(parent) = cur.parent() else { break };
            cur = parent;
        }
        changed
    }

    pub fn mark_other(&mut self, path: PathBuf, on: bool) -> bool {
        if !self.scope.holds(&path) || (on && !self.takes_other(&path)) {
            return false;
        }
        let g = self.next_gen();
        self.others.mark(path, g, on)
    }

    pub fn moved(&mut self, from: &Path, to: &Path) -> (bool, Arrivals, Vec<PathBuf>) {
        let g = self.next_gen();
        let mut out = Arrivals::default();
        let (moved_files, reread) = self.remap_files(from, to, g, &mut out);
        let dirs = self.folders.remap(from, to, g);
        let others = self.others.remap(from, to, g);
        let changed = moved_files || !dirs.is_empty() || !others.is_empty();
        for next in dirs {
            match self.scope.holds(&next) {
                true if self.holds_folder(&next) => {
                    _ = self.folders.mark(next, g, true);
                }
                true => {}
                false => out.folders.push(next),
            }
        }
        for next in others {
            match self.scope.holds(&next) {
                true if self.takes_other(&next) => _ = self.others.mark(next, g, true),
                true => {}
                false => out.others.push(next),
            }
        }
        if changed && from != to {
            self.moved.push((from.to_path_buf(), to.to_path_buf()));
        }
        (changed, out, reread)
    }

    fn remap_files(
        &mut self,
        from: &Path,
        to: &Path,
        g: u64,
        out: &mut Arrivals,
    ) -> (bool, Vec<PathBuf>) {
        let moved: Vec<(PathBuf, PathBuf, State)> = (self.files.iter())
            .filter_map(|(p, (_, state))| {
                let next = notebook::remap_path(p, from, to)?;
                let state = match state {
                    State::Read(notes) => State::Read(moved_notes(notes, p, &next)),
                    State::Listed(at) => State::Listed(*at),
                    State::Gone => return None,
                };
                Some((p.clone(), next, state))
            })
            .collect();
        let mut reread = Vec::new();
        for (old, next, state) in moved.iter().cloned() {
            self.write(old, g, State::Gone);
            match (self.scope.holds(&next), self.takes_note(&next)) {
                (true, false) => {}
                (true, true) => {
                    if matches!(state, State::Listed(_)) {
                        reread.push(next.clone());
                    }
                    self.write(next, g, state);
                }
                (false, _) => out.files.push(next),
            }
        }
        (!moved.is_empty(), reread)
    }

    pub fn remove_under(&mut self, path: &Path) -> bool {
        let g = self.next_gen();
        let there: Vec<PathBuf> = (self.files.iter())
            .filter(|(p, (_, state))| state.shown().is_some() && p.starts_with(path))
            .map(|(p, _)| p.clone())
            .collect();
        let mut changed = !there.is_empty();
        for p in there {
            self.write(p, g, State::Gone);
        }
        changed |= self.folders.remove_under(path, g);
        changed | self.others.remove_under(path, g)
    }

    pub fn set_folders(&mut self, op_gen: u64, folders: Vec<PathBuf>) -> bool {
        self.folders.set_seen(op_gen, self.scan_floor, folders)
    }

    pub fn set_others(&mut self, op_gen: u64, others: Vec<PathBuf>) -> bool {
        self.others.set_seen(op_gen, self.scan_floor, others)
    }

    pub fn finish_scan(&mut self, scan_gen: u64, seen: &HashSet<PathBuf>) -> bool {
        self.scan_floor = self.scan_floor.max(scan_gen);
        let pruned: Vec<PathBuf> = (self.files.iter())
            .filter(|(p, (g, state))| {
                *g <= scan_gen && !(matches!(state, State::Read(_)) && seen.contains(*p))
            })
            .map(|(p, _)| p.clone())
            .collect();
        let mut changed = false;
        for path in pruned {
            changed |= self.unlist(&path);
        }
        if let FirstScan::Reading(g) = self.first
            && g <= scan_gen
        {
            self.first = FirstScan::Done;
            changed = true;
        }
        changed
    }

    pub fn take_delta(&mut self) -> IndexChanged {
        let mut delta = IndexChanged {
            added: Vec::new(),
            removed: Vec::new(),
            updated: Vec::new(),
            moved: std::mem::take(&mut self.moved),
            snapshot: self.snapshot(),
        };
        for (path, before) in std::mem::take(&mut self.dirty) {
            match (before, self.shown_at(&path)) {
                (None, Some(_)) => delta.added.push(path),
                (Some(_), None) => delta.removed.push(path),
                (Some(b), Some(a)) if b != *a => delta.updated.push(path),
                _ => {}
            }
        }
        delta
    }

    pub fn snapshot(&self) -> Arc<Index> {
        let root = self.root().to_path_buf();
        let (mut notes, mut unread) = (Vec::new(), Vec::new());
        for (path, (_, state)) in &self.files {
            match state {
                State::Read(read) => notes.extend(read.iter().cloned()),
                State::Listed(modified) => unread.push(Listed {
                    path: path.clone(),
                    modified: *modified,
                }),
                State::Gone => {}
            }
        }
        let folders = self.folders.on().cloned().collect();
        let others = self.others.on().cloned().collect();
        let index = match self.progress() {
            Progress::Read => {
                let complete = Complete::from_shared(root, notes).with_folders(folders);
                Index::from(complete.with_others(others))
            }
            stage => Index::partial(root, stage, notes, unread, folders, others),
        };
        Arc::new(index.with_rules(Arc::clone(&self.rules)))
    }
}

fn moved_notes(notes: &[Arc<Note>], from: &Path, to: &Path) -> Shared {
    let moved = |n: &Arc<Note>| {
        let mut n = Note::clone(n);
        n.links = n.links.iter().map(|l| l.moved(from, to)).collect();
        n.path = to.to_path_buf();
        if !n.heading && !n.titled {
            n.title = notebook::stem(to);
        }
        Arc::new(n)
    };
    notes.iter().map(moved).collect()
}
