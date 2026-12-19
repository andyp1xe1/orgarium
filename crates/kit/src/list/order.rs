use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::hash::Hash;

#[derive(Clone, Debug)]
pub struct LiveOrder<K> {
    keys: Vec<K>,
    positions: HashMap<K, usize>,
}

impl<K> Default for LiveOrder<K> {
    fn default() -> Self {
        LiveOrder {
            keys: Vec::new(),
            positions: HashMap::new(),
        }
    }
}

impl<K: Eq + Hash + Clone> LiveOrder<K> {
    pub fn set(&mut self, keys: impl IntoIterator<Item = K>) {
        self.keys.clear();
        self.positions.clear();
        for key in keys {
            if !self.positions.contains_key(&key) {
                self.positions.insert(key.clone(), self.keys.len());
                self.keys.push(key);
            }
        }
    }

    pub fn reset(
        &mut self,
        keys: impl IntoIterator<Item = K>,
        cmp: impl FnMut(&K, &K) -> Ordering,
    ) {
        self.set(keys);
        self.resort(cmp);
    }

    pub fn resort(&mut self, cmp: impl FnMut(&K, &K) -> Ordering) {
        self.keys.sort_by(cmp);
        self.index();
    }

    pub fn contains(&self, key: &K) -> bool {
        self.positions.contains_key(key)
    }

    pub fn rekey_with(&mut self, mut map: impl FnMut(&K) -> Option<K>) -> bool {
        let mut changed = false;
        for key in &mut self.keys {
            if let Some(next) = map(key).filter(|next| next != key) {
                *key = next;
                changed = true;
            }
        }
        if changed {
            let mut seen = HashSet::new();
            self.keys.retain(|k| seen.insert(k.clone()));
            self.index();
        }
        changed
    }

    pub fn remove(&mut self, key: &K) -> bool {
        let Some(at) = self.positions.remove(key) else {
            return false;
        };
        self.keys.remove(at);
        self.index_from(at);
        true
    }

    pub fn insert_among(
        &mut self,
        key: K,
        same_group: impl Fn(&K, &K) -> bool,
        mut cmp: impl FnMut(&K, &K) -> Ordering,
    ) {
        if self.contains(&key) {
            return;
        }
        let at = self.place(&key, &same_group, &mut cmp);
        self.keys.insert(at, key);
        self.index_from(at);
    }

    pub fn apply(
        &mut self,
        removed: impl IntoIterator<Item = K>,
        added: impl IntoIterator<Item = K>,
        same_group: impl Fn(&K, &K) -> bool,
        mut cmp: impl FnMut(&K, &K) -> Ordering,
    ) {
        let gone: HashSet<K> = (removed.into_iter())
            .filter(|k| self.positions.contains_key(k))
            .collect();
        if !gone.is_empty() {
            self.keys.retain(|k| !gone.contains(k));
        }
        let mut changed = !gone.is_empty();
        let mut fresh = HashSet::new();
        for key in added {
            let kept = self.positions.contains_key(&key) && !gone.contains(&key);
            if kept || fresh.contains(&key) {
                continue;
            }
            let at = self.place(&key, &same_group, &mut cmp);
            fresh.insert(key.clone());
            self.keys.insert(at, key);
            changed = true;
        }
        if changed {
            self.index();
        }
    }

    pub fn keys(&self) -> &[K] {
        &self.keys
    }

    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    fn place(
        &self,
        key: &K,
        same_group: &impl Fn(&K, &K) -> bool,
        cmp: &mut impl FnMut(&K, &K) -> Ordering,
    ) -> usize {
        (self.keys.iter())
            .position(|k| same_group(k, key) && cmp(k, key) == Ordering::Greater)
            .unwrap_or(self.keys.len())
    }

    fn index(&mut self) {
        self.positions.clear();
        self.index_from(0);
    }

    fn index_from(&mut self, at: usize) {
        for (ix, key) in self.keys.iter().enumerate().skip(at) {
            self.positions.insert(key.clone(), ix);
        }
    }
}

#[cfg(test)]
#[path = "order_tests.rs"]
mod tests;
