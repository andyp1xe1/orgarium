use crate::changed::IndexChanged;
use crate::entries::{Entries, Shared, State};
use notebook::{Complete, Filter, Index, Kind, Listed, Note, Progress, Scan, Scope};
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FirstScan {
    Walking,
    Reading,
    Done,
}

#[derive(Clone, Debug)]
pub struct LiveIndex {
    scope: Scope,
    rules: Arc<Filter>,
    entries: Entries,
    gen_seq: u64,
    scan: u64,
    first: FirstScan,
    moved: Vec<(PathBuf, PathBuf)>,
}

impl LiveIndex {
    pub fn new(scope: Scope) -> Self {
        Self {
            rules: Arc::new(scope.filter()),
            entries: Entries::new(scope.root().to_path_buf()),
            scope,
            gen_seq: 0,
            scan: 0,
            first: FirstScan::Walking,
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
        self.rules.kind(path, is_dir)
    }

    pub fn is_folder(&self, path: &Path) -> bool {
        self.entries.is_folder(path)
    }

    fn put(&mut self, path: PathBuf, is_dir: bool, op_gen: u64, note: State) -> bool {
        let state = match self.kind(&path, is_dir) {
            Kind::Note => note,
            Kind::Other => State::Other,
            Kind::Folder => State::Folder,
            Kind::Left | Kind::Outside => return false,
        };
        self.entries.set(path, op_gen, state)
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

    pub fn apply_changes(
        &mut self,
        op_gen: u64,
        parsed: Vec<(PathBuf, Vec<Note>)>,
        removed: Vec<PathBuf>,
    ) -> bool {
        let mut changed = false;
        for (path, notes) in parsed {
            let read = State::Read(notes.into_iter().map(Arc::new).collect());
            changed |= self.put(path, false, op_gen, read);
        }
        for path in removed {
            changed |= self.entries.set(path, op_gen, State::Gone);
        }
        changed
    }

    pub fn begin_scan(&mut self, scan_gen: u64) {
        self.scan = scan_gen;
    }

    pub fn awaits_scan(&self, scan_gen: u64) -> bool {
        self.first == FirstScan::Walking && self.scan == scan_gen
    }

    pub fn progress(&self) -> Progress {
        let unread = || (self.entries.iter()).any(|(_, s)| matches!(s, State::Listed(_)));
        match self.first {
            FirstScan::Walking => Progress::Walking,
            FirstScan::Reading => Progress::Listed,
            FirstScan::Done if unread() => Progress::CatchingUp,
            FirstScan::Done => Progress::Read,
        }
    }

    pub fn apply_walk(&mut self, scan_gen: u64, scan: Scan) -> Vec<PathBuf> {
        if scan_gen < self.scan {
            return Vec::new();
        }
        (self.scan, self.rules) = (scan_gen, Arc::new(scan.filter));
        if self.first == FirstScan::Walking {
            self.first = FirstScan::Reading;
        }
        let left = |path: &Path, kind| !self.rules.holds(path, kind == Kind::Folder);
        (self.entries).drop_if(scan_gen, |path, at, kind| at > scan_gen && left(path, kind));
        let files = scan.notes.iter().map(|n| n.path.clone()).collect();
        let folders = scan.folders.into_iter().map(|p| (p, State::Folder));
        let others = scan.others.into_iter().map(|p| (p, State::Other));
        let notes = scan.notes.into_iter();
        let notes = notes.map(|n| (n.path, State::Listed(n.modified)));
        (self.entries).list(scan_gen, folders.chain(others).chain(notes).collect());
        self.entries.drop_if(scan_gen, |path, at, kind| {
            at < scan_gen && (kind != Kind::Note || left(path, kind))
        });
        self.unread_first(files)
    }

    pub fn arrived(&mut self, arrivals: &Arrivals) -> (bool, Vec<PathBuf>) {
        let g = self.next_gen();
        let root = self.root().to_path_buf();
        let mut changed = false;
        for dir in &arrivals.folders {
            for dir in dir.ancestors().take_while(|d| *d != root) {
                changed |= self.put(dir.to_path_buf(), true, g, State::Listed(None));
            }
        }
        let mut notes = Vec::new();
        for file in arrivals.files.iter().chain(&arrivals.others) {
            changed |= self.put(file.clone(), false, g, State::Listed(None));
            if self.kind(file, false) == Kind::Note {
                notes.push(file.clone());
            }
        }
        (changed, notes)
    }

    fn unread_first(&self, files: Vec<PathBuf>) -> Vec<PathBuf> {
        let unread = |p: &PathBuf| matches!(self.entries.note(p), Some(State::Listed(_)));
        let (mut first, rest): (Vec<_>, Vec<_>) = files.into_iter().partition(unread);
        first.extend(rest);
        first
    }

    pub fn moved(&mut self, from: &Path, to: &Path) -> (bool, Arrivals, Vec<PathBuf>) {
        let g = self.next_gen();
        let (mut out, mut reread) = (Arrivals::default(), Vec::new());
        let moving = self.entries.take(from, g);
        if moving.is_empty() {
            return (false, out, reread);
        }
        self.entries.set(to.to_path_buf(), g, State::Gone);
        for (path, state) in moving {
            let (Some(next), Some(was)) = (notebook::remap_path(&path, from, to), state.kind())
            else {
                continue;
            };
            let is_dir = was == Kind::Folder;
            let note = match state {
                State::Read(notes) => State::Read(moved_notes(&notes, &path, &next)),
                State::Listed(at) => State::Listed(at),
                _ => State::Listed(None),
            };
            match self.kind(&next, is_dir) {
                Kind::Outside => {
                    out.add(was, next);
                    continue;
                }
                Kind::Note if matches!(note, State::Listed(_)) => reread.push(next.clone()),
                _ => {}
            }
            self.put(next, is_dir, g, note);
        }
        if from != to {
            self.moved.push((from.to_path_buf(), to.to_path_buf()));
        }
        (true, out, reread)
    }

    pub fn remove_under(&mut self, path: &Path) -> bool {
        let g = self.next_gen();
        self.entries.set(path.to_path_buf(), g, State::Gone)
    }

    pub fn finish_scan(&mut self, scan_gen: u64) -> bool {
        let pruned = self.entries.finish(scan_gen);
        let first = self.first == FirstScan::Reading && scan_gen >= self.scan;
        if first {
            self.first = FirstScan::Done;
        }
        pruned || first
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
        for (path, state) in self.entries.iter() {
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
