use super::note_details::{self, NoteDetails, note_details};
use super::registry::store;
use gpui::{App, AppContext, Context, Entity, EventEmitter, Global, Subscription, Task};
use notebook::PathChange;
use runtime::{
    CanonicalPath, DetailsChanged, RecentChanged, RecentList, RecentNotes, RecentWriter, StoreEvent,
};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

struct Held(Entity<Recent>);
impl Global for Held {}

pub(super) struct Recent {
    notes: RecentNotes,
    /// None when the list did not read, so a broken file is never written over.
    writer: Option<RecentWriter>,
    list: Arc<RecentList>,
    renamed: HashMap<PathBuf, PathBuf>,
    _events: [Subscription; 2],
}

impl EventEmitter<RecentChanged> for Recent {}

impl Recent {
    fn new(details: &Entity<NoteDetails>, cx: &mut Context<Self>) -> Self {
        Self {
            notes: RecentNotes::default(),
            writer: None,
            list: Arc::default(),
            renamed: HashMap::new(),
            _events: [
                cx.subscribe(details, |r, _, e: &DetailsChanged, cx| {
                    r.on_renamed(&e.moved, cx)
                }),
                cx.subscribe(&store(cx), |r, _, e: &StoreEvent, _| {
                    if let StoreEvent::Saved { path, .. } = e {
                        r.renamed.remove(path.as_path());
                    }
                }),
            ],
        }
    }

    pub(super) fn list(&self) -> Arc<RecentList> {
        Arc::clone(&self.list)
    }

    fn edit(&mut self, edit: impl FnOnce(&mut RecentNotes), cx: &mut Context<Self>) {
        edit(&mut self.notes);
        if let Some(writer) = self.writer.as_mut() {
            writer.enqueue(self.notes.0.clone(), cx.background_executor());
        }
        self.publish(cx);
    }

    fn publish(&mut self, cx: &mut Context<Self>) {
        let changed = (self.list).changed_to(Arc::new(RecentList::from(&self.notes)));
        if !changed.is_empty() {
            self.list = Arc::clone(&changed.snapshot);
            cx.emit(changed);
        }
    }

    fn change(&mut self, change: PathChange, cx: &mut Context<Self>) {
        self.renamed.retain(|_, to| change.follow(to));
        self.edit(|notes| notes.changed(change), cx);
    }

    fn on_renamed(&mut self, moved: &[(PathBuf, PathBuf)], cx: &mut Context<Self>) {
        let listed = |from: &PathBuf| self.list.paths().contains(from);
        let moved: HashMap<_, _> = (moved.iter()).filter(|(f, _)| listed(f)).cloned().collect();
        if moved.is_empty() {
            return;
        }
        let to = |path: &Path| moved.get(path).cloned().unwrap_or_else(|| path.into());
        self.renamed.values_mut().for_each(|at| *at = to(at));
        self.renamed.extend(moved.clone());
        self.edit(|notes| notes.follow(|path| Some(to(path))), cx);
    }
}

pub(super) fn init(cx: &mut App) {
    if cx.try_global::<Held>().is_none() {
        let details = note_details(cx);
        let recent = cx.new(|cx| Recent::new(&details, cx));
        cx.set_global(Held(recent));
    }
}

pub(super) fn recent_notes(cx: &App) -> Entity<Recent> {
    cx.global::<Held>().0.clone()
}

pub fn read_recent() -> (RecentNotes, Option<RecentWriter>) {
    let Some(file) = runtime::default_recent_path() else {
        return Default::default();
    };
    read_recent_in(file)
}

fn read_recent_in(file: PathBuf) -> (RecentNotes, Option<RecentWriter>) {
    match runtime::load_recent(&file) {
        Ok(list) => (list, Some(RecentWriter::new(file))),
        Err(e) => {
            crate::report(format_args!("{}: {e}", file.display()));
            Default::default()
        }
    }
}

pub fn set_recent(recent: (RecentNotes, Option<RecentWriter>), cx: &mut App) {
    recent_notes(cx).update(cx, |r, cx| {
        (r.notes, r.writer) = recent;
        r.publish(cx);
    });
}

#[cfg(test)]
pub(super) fn set_recent_file_for_test(file: PathBuf, cx: &mut App) {
    set_recent(read_recent_in(file), cx);
}

pub(super) fn recent(cx: &App) -> RecentNotes {
    recent_notes(cx).read(cx).notes.clone()
}

pub fn caret_of(path: &CanonicalPath, cx: &App) -> Option<usize> {
    recent_notes(cx).read(cx).notes.caret_of(path.as_path())
}

pub(super) fn opened(path: &CanonicalPath, caret: usize, cx: &mut App) {
    recent_notes(cx).update(cx, |r, cx| {
        r.renamed.remove(path.as_path());
        r.edit(|notes| notes.opened(path.as_path(), caret), cx);
    });
    note_details::look(cx);
}

pub(super) fn left(path: &CanonicalPath, caret: usize, cx: &mut App) {
    recent_notes(cx).update(cx, |r, cx| {
        let to = r.renamed.get(path.as_path()).cloned();
        let path = to.unwrap_or_else(|| path.as_path().to_path_buf());
        r.edit(|notes| notes.left(&path, caret), cx);
    });
}

pub(super) fn changed(change: PathChange, cx: &mut App) {
    recent_notes(cx).update(cx, |r, cx| r.change(change, cx));
}

pub(super) fn forget(path: &Path, cx: &mut App) {
    recent_notes(cx).update(cx, |r, cx| r.edit(|notes| _ = notes.remove(path), cx));
}

pub(super) fn flush(cx: &mut App) -> Option<Task<()>> {
    recent_notes(cx).update(cx, |r, cx| {
        let list = r.notes.0.clone();
        let writer = r.writer.as_mut()?;
        Some(writer.flush(list, cx.background_executor()))
    })
}
