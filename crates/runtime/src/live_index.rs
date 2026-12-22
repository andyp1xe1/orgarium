use crate::changed::IndexChanged;
use crate::entries::{Entries, Shared, State};
use notebook::{Complete, Filter, Index, Kind, Listed, Note, Progress, Scan, Scope};
use std::collections::HashSet;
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
            Kind::Left | Kind::Outside => {}
        }
    }
}

enum Found {
    Seen(Option<SystemTime>),
    Read(Shared),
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
    entries: Entries,
    gen_seq: u64,
    walked: u64,
    first: FirstScan,
    moved: Vec<(PathBuf, PathBuf)>,
}

impl LiveIndex {
    pub fn new(scope: Scope) -> Self {
        Self {
            rules: Arc::new(scope.filter()),
            scope,
            entries: Entries::default(),
            gen_seq: 0,
            walked: 0,
            first: FirstScan::Walking(None),
            moved: Vec::new(),
        }
    }

    pub fn root(&self) -> &Path {
        self.scope.root()
    }

    pub fn rules(&self) -> &Arc<Filter> {
        &self.rules
    }

    pub fn kind(&self, path: &Path, is_dir: bool) -> Kind {
        match path == self.root() {
            true => Kind::Left,
            false => self.rules.kind(path, is_dir),
        }
    }

    pub fn held(&self, path: &Path) -> Option<Kind> {
        let root = matches!(self.scope, Scope::Folder(_)) && path == self.root();
        let entry = self.entries.held(path);
        if root { Some(Kind::Folder) } else { entry }
    }

    fn put(&mut self, path: PathBuf, is_dir: bool, op_gen: u64, found: Found) -> bool {
        let kind = self.kind(&path, is_dir);
        if matches!(kind, Kind::Left | Kind::Outside) {
            return false;
        }
        let root = self.root().to_path_buf();
        let above = path.ancestors().skip(1).take_while(|d| *d != root);
        let files: Vec<(u64, PathBuf)> = above
            .filter_map(|d| Some((d, self.entries.get(d)?)))
            .filter(|(_, (_, state))| **state != State::Folder)
            .map(|(d, (at, _))| (at, d.to_path_buf()))
            .collect();
        if files.iter().any(|(at, _)| *at > op_gen) {
            return false;
        }
        let mut changed = false;
        for (_, file) in files {
            changed |= self.entries.set(file, op_gen, State::Gone);
        }
        changed | self.file(kind, path, op_gen, found)
    }

    fn file(&mut self, kind: Kind, path: PathBuf, op_gen: u64, found: Found) -> bool {
        let next = match (kind, found) {
            (Kind::Left | Kind::Outside, _) => return false,
            (Kind::Folder, _) => State::Folder,
            (Kind::Other, _) => State::Other,
            (Kind::Note, Found::Read(notes)) => State::Read(notes),
            (Kind::Note, Found::Seen(_)) if self.entries.is_read(&path) => return false,
            (Kind::Note, Found::Seen(at)) => State::Listed(at),
        };
        match kind {
            Kind::Folder => self.entries.set(path, op_gen, next),
            _ => self.entries.set_file(path, op_gen, next),
        }
    }

    pub fn next_gen(&mut self) -> u64 {
        self.gen_seq += 1;
        self.gen_seq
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
        let known = match self.entries.note(&path) {
            Some(State::Read(notes)) => notes.first().and_then(|n| n.modified),
            Some(State::Listed(at)) => *at,
            _ => None,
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
            changed |= self.entries.set(path, op_gen, State::Gone);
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
        let unread = || (self.entries.iter()).any(|(_, _, s)| matches!(s, State::Listed(_)));
        match self.first {
            FirstScan::Walking(_) => Progress::Walking,
            FirstScan::Reading(_) => Progress::Listed,
            FirstScan::Done if unread() => Progress::CatchingUp,
            FirstScan::Done => Progress::Read,
        }
    }

    pub fn apply_walk(&mut self, scan_gen: u64, scan: Scan) -> Vec<PathBuf> {
        if scan_gen < self.walked {
            return Vec::new();
        }
        let Scan {
            mut notes,
            mut folders,
            mut others,
            filter,
        } = scan;
        (self.walked, self.rules) = (scan_gen, Arc::new(filter));
        let at = match self.first {
            FirstScan::Walking(g) => Some(g),
            FirstScan::Reading(g) => Some(Some(g)),
            FirstScan::Done => None,
        };
        if at.is_some_and(|g| g.is_none_or(|a| a <= scan_gen)) {
            self.first = FirstScan::Reading(scan_gen);
        }
        let newer: HashSet<PathBuf> = (self.entries.iter())
            .filter(|(_, at, state)| *at > scan_gen && **state != State::Folder)
            .map(|(p, _, _)| p.clone())
            .collect();
        let stale = |p: &Path| !newer.is_empty() && p.ancestors().any(|d| newer.contains(d));
        notes.sort_unstable();
        folders.sort_unstable();
        others.sort_unstable();
        self.drop_unlisted(scan_gen, |p, kind| match kind {
            Kind::Note => notes.binary_search_by(|n| n.path.as_path().cmp(p)).is_ok(),
            Kind::Folder => folders.binary_search_by(|f| f.as_path().cmp(p)).is_ok(),
            _ => others.binary_search_by(|o| o.as_path().cmp(p)).is_ok(),
        });
        let marks = (folders.into_iter().map(|p| (Kind::Folder, p)))
            .chain(others.into_iter().map(|p| (Kind::Other, p)));
        for (kind, path) in marks.filter(|(_, p)| !stale(p)) {
            self.file(kind, path, scan_gen, Found::Seen(None));
        }
        let files = notes.iter().map(|n| n.path.clone()).collect();
        for note in notes.into_iter().filter(|n| !stale(&n.path)) {
            self.file(Kind::Note, note.path, scan_gen, Found::Seen(note.modified));
        }
        self.unread_first(files)
    }

    fn drop_unlisted(&mut self, scan_gen: u64, listed: impl Fn(&Path, Kind) -> bool) {
        let rules = Arc::clone(&self.rules);
        let unlisted = |path: &Path, at: u64, kind: Kind| {
            let waits = kind == Kind::Note || at > scan_gen;
            !listed(path, kind) && !(waits && rules.holds(path, kind == Kind::Folder))
        };
        self.entries.drop_at(scan_gen, unlisted);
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
            if self.kind(file, false) == Kind::Note {
                notes.push(file.clone());
            }
        }
        (changed, notes)
    }

    fn unread_first(&self, mut files: Vec<PathBuf>) -> Vec<PathBuf> {
        let unread = |p: &PathBuf| matches!(self.entries.note(p), Some(State::Listed(_)));
        files.sort_by_key(|p| !unread(p));
        files
    }

    pub fn moved(&mut self, from: &Path, to: &Path) -> (bool, Arrivals, Vec<PathBuf>) {
        let g = self.next_gen();
        let (mut out, mut reread) = (Arrivals::default(), Vec::new());
        let moving = self.entries.vanish(from, g);
        let changed = !moving.is_empty();
        if changed {
            self.entries.take_under(to, g);
        }
        for (path, state) in moving {
            let (Some(next), Some(was)) = (notebook::remap_path(&path, from, to), state.kind())
            else {
                continue;
            };
            let is_dir = was == Kind::Folder;
            let kind = self.kind(&next, is_dir);
            if kind == Kind::Outside {
                out.add(was, next);
                continue;
            }
            let found = match state {
                State::Read(notes) => Found::Read(moved_notes(&notes, &path, &next)),
                State::Listed(at) => Found::Seen(at),
                _ => Found::Seen(None),
            };
            if kind == Kind::Note && matches!(found, Found::Seen(_)) {
                reread.push(next.clone());
            }
            self.put(next, is_dir, g, found);
        }
        if changed && from != to {
            self.moved.push((from.to_path_buf(), to.to_path_buf()));
        }
        (changed, out, reread)
    }

    pub fn remove_under(&mut self, path: &Path) -> bool {
        let g = self.next_gen();
        self.remove_under_at(path, g)
    }

    pub fn remove_under_at(&mut self, path: &Path, op_gen: u64) -> bool {
        !self.entries.vanish(path, op_gen).is_empty()
    }

    pub fn finish_scan(&mut self, scan_gen: u64, seen: &HashSet<PathBuf>) -> bool {
        let mut changed = self.entries.finish(scan_gen, |p, state| match state {
            State::Read(_) => seen.contains(p),
            State::Folder | State::Other => true,
            State::Listed(_) | State::Gone => false,
        });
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
        for (path, before) in self.entries.take_dirty() {
            match (before, self.entries.note(&path)) {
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
        let (mut folders, mut others) = (Vec::new(), Vec::new());
        for (path, _, state) in self.entries.iter() {
            match state {
                State::Read(read) => notes.extend(read.iter().cloned()),
                State::Listed(modified) => unread.push(Listed {
                    path: path.clone(),
                    modified: *modified,
                }),
                State::Folder => folders.push(path.clone()),
                State::Other => others.push(path.clone()),
                State::Gone => {}
            }
        }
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
