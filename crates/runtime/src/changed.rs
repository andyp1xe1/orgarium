use crate::details::Details;
use crate::recent::RecentList;
use notebook::{Index, Scope};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Changed<K, S> {
    pub added: Vec<K>,
    pub removed: Vec<K>,
    pub updated: Vec<K>,
    pub moved: Vec<(K, K)>,
    pub snapshot: S,
}

impl<K, S> Changed<K, S> {
    /// No key changed; the snapshot may still differ (an index's progress, folders or other files).
    pub fn is_empty(&self) -> bool {
        self.added.is_empty()
            && self.removed.is_empty()
            && self.updated.is_empty()
            && self.moved.is_empty()
    }
}

impl<K: Clone + Ord, S> Changed<K, S> {
    /// `moved` keeps only the pairs that left and arrived.
    pub fn between<V: PartialEq>(
        before: &BTreeMap<&K, V>,
        now: &BTreeMap<&K, V>,
        mut moved: Vec<(K, K)>,
        snapshot: S,
    ) -> Self {
        let not_in = |keys: &BTreeMap<&K, V>, other: &BTreeMap<&K, V>| {
            let left = keys.keys().filter(|k| !other.contains_key(*k));
            left.map(|k| K::clone(k)).collect::<Vec<K>>()
        };
        let (added, removed) = (not_in(now, before), not_in(before, now));
        let other = now
            .iter()
            .filter(|(k, v)| before.get(*k).is_some_and(|b| b != *v));
        let updated = other.map(|(k, _)| K::clone(k)).collect();
        moved.retain(|(from, to)| removed.contains(from) && added.contains(to));
        Self {
            added,
            removed,
            updated,
            moved,
            snapshot,
        }
    }
}

pub type IndexChanged = Changed<PathBuf, Arc<Index>>;
pub type NotebooksChanged = Changed<Scope, Arc<BTreeSet<Scope>>>;
pub type RecentChanged = Changed<PathBuf, Arc<RecentList>>;
pub type DetailsChanged = Changed<PathBuf, Arc<Details>>;
