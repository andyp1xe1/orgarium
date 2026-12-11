use crate::marks::Marks;
use notebook::{Index, Note};
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Arrivals {
    pub files: Vec<PathBuf>,
    pub folders: Vec<PathBuf>,
    pub others: Vec<PathBuf>,
}

#[derive(Clone, Debug)]
pub struct LiveIndex {
    root: PathBuf,
    files: BTreeMap<PathBuf, (u64, Option<Vec<Note>>)>,
    folders: Marks,
    others: Marks,
    gen_seq: u64,
    scan_floor: u64,
    ready: bool,
}

impl LiveIndex {
    pub fn new(root: PathBuf) -> Self {
        Self {
            root,
            files: BTreeMap::new(),
            folders: Marks::default(),
            others: Marks::default(),
            gen_seq: 0,
            scan_floor: 0,
            ready: false,
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn next_gen(&mut self) -> u64 {
        self.gen_seq += 1;
        self.gen_seq
    }

    pub fn upsert(&mut self, path: PathBuf, mut entries: Vec<Note>) -> bool {
        let read = self.files.get(&path).and_then(|(_, v)| v.as_ref()?.first());
        let modified = read.and_then(|n| n.modified);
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
        let updates = parsed
            .into_iter()
            .map(|(p, v)| (p, Some(v)))
            .chain(removed.into_iter().map(|p| (p, None)));
        for (path, next) in updates {
            let floor = self
                .files
                .get(&path)
                .map_or(self.scan_floor, |(g, _)| (*g).max(self.scan_floor));
            if floor > op_gen {
                continue;
            }
            changed |= self.files.get(&path).and_then(|(_, v)| v.as_ref()) != next.as_ref();
            self.files.insert(path, (op_gen, next));
        }
        changed
    }

    pub fn add_folder(&mut self, dir: PathBuf) -> bool {
        if !dir.starts_with(&self.root) || dir == self.root {
            return false;
        }
        let g = self.next_gen();
        let mut changed = false;
        let mut cur = dir.as_path();
        while cur != self.root && cur.starts_with(&self.root) {
            changed |= self.folders.mark(cur.to_path_buf(), g, true);
            let Some(parent) = cur.parent() else { break };
            cur = parent;
        }
        changed
    }

    pub fn mark_other(&mut self, path: PathBuf, on: bool) -> bool {
        if !path.starts_with(&self.root) {
            return false;
        }
        let g = self.next_gen();
        self.others.mark(path, g, on)
    }

    pub fn moved(&mut self, from: &Path, to: &Path) -> (bool, Arrivals) {
        let g = self.next_gen();
        let mut out = Arrivals::default();
        let moved_files = self.remap_files(from, to, g, &mut out);
        let dirs = self.folders.remap(from, to, g);
        let others = self.others.remap(from, to, g);
        let changed = moved_files || !dirs.is_empty() || !others.is_empty();
        for next in dirs {
            match next.starts_with(&self.root) {
                true if next != self.root => _ = self.folders.mark(next, g, true),
                true => {}
                false => out.folders.push(next),
            }
        }
        for next in others {
            match next.starts_with(&self.root) {
                true => _ = self.others.mark(next, g, true),
                false => out.others.push(next),
            }
        }
        (changed, out)
    }

    fn remap_files(&mut self, from: &Path, to: &Path, g: u64, out: &mut Arrivals) -> bool {
        let moved: Vec<(PathBuf, PathBuf, Vec<Note>)> = self
            .files
            .iter()
            .filter_map(|(p, (_, v))| {
                let next = notebook::remap_path(p, from, to)?;
                let mut notes = v.clone()?;
                for n in &mut notes {
                    n.links = n.links.iter().map(|l| l.moved(p, &next)).collect();
                    n.path = next.clone();
                    if !n.heading && !n.titled {
                        n.title = notebook::stem(&next);
                    }
                }
                Some((p.clone(), next, notes))
            })
            .collect();
        let changed = !moved.is_empty();
        for (old, next, notes) in moved {
            self.files.insert(old, (g, None));
            match next.starts_with(&self.root) {
                true => _ = self.files.insert(next, (g, Some(notes))),
                false => out.files.push(next),
            }
        }
        changed
    }

    pub fn remove_under(&mut self, path: &Path) -> bool {
        let g = self.next_gen();
        let files: Vec<PathBuf> = self
            .files
            .iter()
            .filter(|(p, (_, v))| v.is_some() && p.starts_with(path))
            .map(|(p, _)| p.clone())
            .collect();
        let mut changed = !files.is_empty();
        for p in files {
            self.files.insert(p, (g, None));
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
        let mut changed = false;
        self.scan_floor = self.scan_floor.max(scan_gen);
        self.files.retain(|p, (g, v)| {
            if *g > scan_gen {
                return true;
            }
            if !seen.contains(p) {
                changed |= v.is_some();
                return false;
            }
            v.is_some()
        });
        if !self.ready {
            self.ready = true;
            changed = true;
        }
        changed
    }

    pub fn snapshot(&self) -> Arc<Index> {
        let notes = self
            .files
            .values()
            .filter_map(|(_, v)| v.as_ref())
            .flatten()
            .cloned()
            .collect();
        let folders = self.folders.on().cloned().collect();
        let others = self.others.on().cloned().collect();
        let index = Index::from_notes(self.root.clone(), notes, self.ready);
        Arc::new(index.with_folders(folders).with_others(others))
    }
}
