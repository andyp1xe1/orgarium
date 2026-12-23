use crate::changed::{Changed, DetailsChanged};
use crate::io::{is_gone, modified};
use notebook::{Note, Scope};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NoteMeta {
    pub title: Option<String>,
    pub tags: Vec<String>,
    pub modified: Option<SystemTime>,
}

impl From<&Note> for NoteMeta {
    fn from(note: &Note) -> Self {
        Self {
            title: Some(note.title.clone()),
            tags: note.tags.clone(),
            modified: note.modified,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Detail {
    pub scope: Option<Scope>,
    pub note: NoteMeta,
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
        Changed::between(&self.iter().collect(), &now.iter().collect(), moved, next)
    }
}

pub fn read_note_meta(path: &Path) -> Option<NoteMeta> {
    let Ok((text, modified)) = notebook::read_text(path) else {
        return (!is_gone(path)).then(|| NoteMeta {
            modified: modified(path),
            ..Default::default()
        });
    };
    let notes = notebook::notes_read(&org_syntax::parse(&text), path, modified);
    notes.first().map(NoteMeta::from)
}
