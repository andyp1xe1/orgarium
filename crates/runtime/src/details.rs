use crate::changed::{Changed, DetailsChanged};
use crate::io::{is_gone, modified};
use notebook::{Note, Scope};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Detail {
    pub scope: Option<Scope>,
    pub note: Option<Arc<Note>>,
    pub modified: Option<SystemTime>,
    pub read: bool,
    pub gone: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Details(BTreeMap<PathBuf, Detail>);

impl Details {
    pub fn new(details: BTreeMap<PathBuf, Detail>) -> Self {
        Self(details)
    }

    pub fn get(&self, path: &Path) -> Option<&Detail> {
        self.0.get(path)
    }

    pub fn iter(&self) -> impl Iterator<Item = (&PathBuf, &Detail)> {
        self.0.iter()
    }

    pub fn changed_to(&self, next: Arc<Self>, moved: Vec<(PathBuf, PathBuf)>) -> DetailsChanged {
        let now = Arc::clone(&next);
        Changed::between(&self.0, &now.0, moved, next)
    }
}

pub enum NoteRead {
    Note(Arc<Note>),
    Unreadable(Option<SystemTime>),
    Missing,
}

pub fn read_one_note(path: &Path) -> NoteRead {
    let read = notebook::read_text(path).ok().and_then(|(text, modified)| {
        let notes = notebook::notes_read(&org_syntax::parse(&text), path, modified);
        notes.into_iter().next()
    });
    match read {
        Some(note) => NoteRead::Note(Arc::new(note)),
        None if is_gone(path) => NoteRead::Missing,
        None => NoteRead::Unreadable(modified(path)),
    }
}
