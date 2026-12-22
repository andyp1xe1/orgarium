use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default)]
pub(crate) struct Marks(BTreeMap<PathBuf, (u64, bool)>);

impl Marks {
    pub fn is_on(&self, path: &Path) -> bool {
        self.0.get(path).is_some_and(|(_, on)| *on)
    }

    fn mark(&mut self, path: PathBuf, g: u64, on: bool) -> bool {
        let changed = self.is_on(&path) != on;
        self.0.insert(path, (g, on));
        changed
    }

    pub fn is_on_by(&self, path: &Path, g: u64) -> bool {
        self.0.get(path).is_some_and(|(at, on)| *on && *at <= g)
    }

    pub fn put(&mut self, path: PathBuf, g: u64) -> bool {
        self.0.get(&path).is_none_or(|(at, _)| *at <= g) && self.mark(path, g, true)
    }

    pub fn keep_seen(&mut self, op_gen: u64, seen: &HashSet<PathBuf>) {
        self.0
            .retain(|p, (g, on)| *g > op_gen || (*on && seen.contains(p)));
    }

    pub fn take_under(&mut self, path: &Path, g: u64) -> Vec<PathBuf> {
        let under = self.0.range(path.to_path_buf()..);
        let under = under.take_while(|(p, _)| p.starts_with(path));
        let gone: Vec<PathBuf> = under
            .filter(|(_, (at, on))| *on && *at <= g)
            .map(|(p, _)| p.clone())
            .collect();
        for p in &gone {
            self.0.insert(p.clone(), (g, false));
        }
        gone
    }

    pub fn keep_only(&mut self, keep: impl Fn(&Path) -> bool) {
        self.0.retain(|p, (_, on)| !*on || keep(p));
    }

    pub fn on(&self) -> impl Iterator<Item = &PathBuf> {
        self.0.iter().filter(|(_, (_, on))| *on).map(|(p, _)| p)
    }
}
