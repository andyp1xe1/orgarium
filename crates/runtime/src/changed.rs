use crate::recent::RecentSnapshot;
use notebook::{Index, Scope};
use std::collections::BTreeSet;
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

pub type IndexChanged = Changed<PathBuf, Arc<Index>>;
pub type NotebooksChanged = Changed<Scope, Arc<BTreeSet<Scope>>>;
pub type RecentChanged = Changed<PathBuf, Arc<RecentSnapshot>>;
