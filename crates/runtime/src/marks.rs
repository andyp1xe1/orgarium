use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default)]
pub(crate) struct Marks(BTreeMap<PathBuf, (u64, bool)>);

impl Marks {
    pub fn is_on(&self, path: &Path) -> bool {
        self.0.get(path).is_some_and(|(_, on)| *on)
    }

    pub fn mark(&mut self, path: PathBuf, g: u64, on: bool) -> bool {
        let changed = self.is_on(&path) != on;
        self.0.insert(path, (g, on));
        changed
    }

    pub fn set_seen(&mut self, op_gen: u64, floor: u64, seen: Vec<PathBuf>) -> bool {
        let seen: HashSet<PathBuf> = seen.into_iter().collect();
        let mut changed = false;
        for path in &seen {
            let at = self.0.get(path).map_or(floor, |(g, _)| (*g).max(floor));
            if at <= op_gen {
                changed |= self.mark(path.clone(), op_gen, true);
            }
        }
        self.0.retain(|p, (g, on)| {
            if *g > op_gen {
                return true;
            }
            if !seen.contains(p) {
                changed |= *on;
                return false;
            }
            *on
        });
        changed
    }

    pub fn remap(&mut self, from: &Path, to: &Path, g: u64) -> Vec<PathBuf> {
        let moved: Vec<(PathBuf, PathBuf)> = self
            .on()
            .filter_map(|p| Some((p.clone(), notebook::remap_path(p, from, to)?)))
            .collect();
        moved
            .into_iter()
            .map(|(old, next)| {
                self.0.insert(old, (g, false));
                next
            })
            .collect()
    }

    pub fn remove_under(&mut self, path: &Path, g: u64) -> bool {
        let gone: Vec<PathBuf> = self.on().filter(|p| p.starts_with(path)).cloned().collect();
        let changed = !gone.is_empty();
        for p in gone {
            self.0.insert(p, (g, false));
        }
        changed
    }

    pub fn keep_only(&mut self, keep: impl Fn(&Path) -> bool, g: u64) -> bool {
        let gone: Vec<PathBuf> = self.on().filter(|p| !keep(p)).cloned().collect();
        let changed = !gone.is_empty();
        for p in gone {
            self.0.insert(p, (g, false));
        }
        changed
    }

    pub fn on(&self) -> impl Iterator<Item = &PathBuf> {
        self.0.iter().filter(|(_, (_, on))| *on).map(|(p, _)| p)
    }
}
