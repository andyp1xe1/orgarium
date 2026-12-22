use crate::changed::IndexChanged;
use crate::marks::Marks;
use notebook::{Complete, Filter, Index, Kind, Listed, Note, Progress, Scan, Scope};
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

impl Arrivals {
    fn add(&mut self, was: Kind, path: PathBuf) {
        match was {
            Kind::Note => self.files.push(path),
            Kind::Folder => self.folders.push(path),
            Kind::Other => self.others.push(path),
        }
    }
}

type Shared = Vec<Arc<Note>>;

#[derive(Clone, Debug, PartialEq)]
enum State {
    Listed(Option<SystemTime>),
    Read(Shared),
    Gone,
}

enum Found {
    Seen(Option<SystemTime>),
    Read(Shared),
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

    pub fn kind(&self, path: &Path, is_dir: bool) -> Option<Kind> {
        self.rules
            .kind(path, is_dir)
            .filter(|_| path != self.root())
    }

    fn set_rules(&mut self, rules: Arc<Filter>) {
        self.rules = rules;
        let rules = Arc::clone(&self.rules);
        let left: Vec<PathBuf> = (self.files.iter())
            .filter(|(p, (_, s))| s.shown().is_some() && rules.kind(p, false).is_none())
            .map(|(p, _)| p.clone())
            .collect();
        for path in left {
            self.unlist(&path);
        }
        self.folders.keep_only(|p| rules.kind(p, true).is_some());
        self.others.keep_only(|p| rules.kind(p, false).is_some());
    }

    fn put(&mut self, path: PathBuf, is_dir: bool, op_gen: u64, found: Found) -> bool {
        let floor = self.scan_floor;
        match (self.kind(&path, is_dir), found) {
            (None, _) => false,
            (Some(Kind::Folder), _) => self.folders.put(path, op_gen, floor),
            (Some(Kind::Other), _) => self.others.put(path, op_gen, floor),
            (Some(Kind::Note), Found::Read(notes)) => self.set(path, op_gen, State::Read(notes)),
            (Some(Kind::Note), Found::Seen(at)) => {
                let read = matches!(self.shown_at(&path), Some(State::Read(_)));
                !read && self.set(path, op_gen, State::Listed(at))
            }
        }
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
        if self.floor(&path) > op_gen {
            return false;
        }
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
        let mut changed = false;
        for (path, notes) in parsed {
            let read = Found::Read(notes.into_iter().map(Arc::new).collect());
            changed |= self.put(path, false, op_gen, read);
        }
        for path in removed {
            changed |= self.set(path, op_gen, State::Gone);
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

    pub fn apply_walk(&mut self, scan_gen: u64, scan: Scan) -> Vec<PathBuf> {
        self.set_rules(Arc::new(scan.filter));
        let at = match self.first {
            FirstScan::Walking(g) => Some(g),
            FirstScan::Reading(g) => Some(Some(g)),
            FirstScan::Done => None,
        };
        if at.is_some_and(|g| g.is_none_or(|a| a <= scan_gen)) {
            self.first = FirstScan::Reading(scan_gen);
        }
        let folders: HashSet<PathBuf> = scan.folders.into_iter().collect();
        let others: HashSet<PathBuf> = scan.others.into_iter().collect();
        for (paths, is_dir) in [(&folders, true), (&others, false)] {
            for path in paths {
                self.put(path.clone(), is_dir, scan_gen, Found::Seen(None));
            }
        }
        self.folders.keep_seen(scan_gen, &folders);
        self.others.keep_seen(scan_gen, &others);
        let mut files = Vec::new();
        for note in scan.notes {
            self.put(
                note.path.clone(),
                false,
                scan_gen,
                Found::Seen(note.modified),
            );
            files.push(note.path);
        }
        self.unread_first(files)
    }

    pub fn arrived(&mut self, arrivals: &Arrivals) -> (bool, Vec<PathBuf>) {
        let g = self.next_gen();
        let root = self.root().to_path_buf();
        let mut changed = false;
        for dir in &arrivals.folders {
            for dir in dir.ancestors().take_while(|d| *d != root) {
                changed |= self.put(dir.to_path_buf(), true, g, Found::Seen(None));
            }
        }
        let mut notes = Vec::new();
        for file in arrivals.files.iter().chain(&arrivals.others) {
            changed |= self.put(file.clone(), false, g, Found::Seen(None));
            if self.kind(file, false) == Some(Kind::Note) {
                notes.push(file.clone());
            }
        }
        (changed, notes)
    }

    fn unread_first(&self, mut files: Vec<PathBuf>) -> Vec<PathBuf> {
        let unread = |p: &PathBuf| matches!(self.files.get(p), Some((_, State::Listed(_))));
        files.sort_by_key(|p| !unread(p));
        files
    }

    pub fn moved(&mut self, from: &Path, to: &Path) -> (bool, Arrivals, Vec<PathBuf>) {
        let g = self.next_gen();
        let (mut out, mut reread) = (Arrivals::default(), Vec::new());
        let moving = self.take_moving(from, to, g);
        let changed = !moving.is_empty();
        for (was, next, found) in moving {
            let is_dir = was == Kind::Folder;
            if !self.scope.holds(&next) {
                out.add(was, next);
                continue;
            }
            if self.shown_at(&next).is_some() {
                self.write(next.clone(), g, State::Gone);
            }
            let unread = matches!(found, Found::Seen(_));
            if unread && self.kind(&next, is_dir) == Some(Kind::Note) {
                reread.push(next.clone());
            }
            self.put(next, is_dir, g, found);
        }
        if changed && from != to {
            self.moved.push((from.to_path_buf(), to.to_path_buf()));
        }
        (changed, out, reread)
    }

    fn take_moving(&mut self, from: &Path, to: &Path, g: u64) -> Vec<(Kind, PathBuf, Found)> {
        let mut moving = Vec::new();
        for (path, state) in self.take_files_under(from, g) {
            let Some(next) = notebook::remap_path(&path, from, to) else {
                continue;
            };
            let found = match state {
                State::Read(notes) => Found::Read(moved_notes(&notes, &path, &next)),
                State::Listed(at) => Found::Seen(at),
                State::Gone => continue,
            };
            moving.push((Kind::Note, next, found));
        }
        let folders = self.folders.take_under(from, g);
        let others = self.others.take_under(from, g);
        let marks = (folders.into_iter().map(|p| (Kind::Folder, p)))
            .chain(others.into_iter().map(|p| (Kind::Other, p)));
        moving.extend(marks.filter_map(|(was, path)| {
            let next = notebook::remap_path(&path, from, to)?;
            Some((was, next, Found::Seen(None)))
        }));
        moving
    }

    fn take_files_under(&mut self, path: &Path, g: u64) -> Vec<(PathBuf, State)> {
        let under = self.files.range(path.to_path_buf()..);
        let there: Vec<(PathBuf, State)> = under
            .take_while(|(p, _)| p.starts_with(path))
            .filter(|(_, (at, state))| *at <= g && state.shown().is_some())
            .map(|(p, (_, state))| (p.clone(), state.clone()))
            .collect();
        for (p, _) in &there {
            self.write(p.clone(), g, State::Gone);
        }
        there
    }

    pub fn remove_under(&mut self, path: &Path) -> bool {
        let g = self.next_gen();
        self.remove_under_at(path, g)
    }

    pub fn remove_under_at(&mut self, path: &Path, op_gen: u64) -> bool {
        let files = !self.take_files_under(path, op_gen).is_empty();
        let folders = !self.folders.take_under(path, op_gen).is_empty();
        let others = !self.others.take_under(path, op_gen).is_empty();
        files || folders || others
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
