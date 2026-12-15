use super::history::Visit;
use super::registry::{
    Ask, acquire_notebook, caret_of, is_open_elsewhere, left, opened, save_or_ask,
    store as global_store,
};
use super::reload::remap_caret;
use super::settings::{config, roots};
use super::{Arrival, Miss, Shell};
use gpui::{App, AppContext, Context, Entity, Task, Window};
use note_page::{NoteRef, PageEvent, TextPage};
use notebook::{Index, Place, Scope};
use runtime::{
    CanonicalPath, DiskState, DocumentStore, Input, NoteReader, Notebook, Phase, SaveError,
    StoreEvent,
};
use std::path::Path;
use std::sync::Arc;
use std::time::SystemTime;

fn page_reader(page: &Entity<TextPage>) -> NoteReader {
    let (r, s) = (page.downgrade(), page.downgrade());
    NoteReader::new(
        move |cx| r.upgrade().map(|p| p.read(cx).editor.note.revision()),
        move |cx| {
            s.upgrade().map(|p| {
                let p = p.read(cx);
                (p.editor.note.revision(), p.text().to_owned())
            })
        },
    )
}

fn disk_text(base: &DiskState) -> String {
    match base {
        DiskState::Present { text, .. } => text.to_string(),
        DiskState::Missing => String::new(),
    }
}

pub(crate) struct LoadedNote {
    pub path: CanonicalPath,
    pub scope: Scope,
    pub config: Arc<runtime::Config>,
    pub base: DiskState,
    pub modified: Option<SystemTime>,
}

pub(crate) fn load_note(
    path: CanonicalPath,
    require_existing: bool,
    cx: &mut App,
) -> Task<std::io::Result<LoadedNote>> {
    let loaded_config = config(cx);
    let roots: Vec<_> = loaded_config.notebooks().map(Path::to_path_buf).collect();
    runtime::spawn_io(cx, move || {
        let base = if require_existing {
            runtime::read_existing(&path)?
        } else {
            let _ = runtime::create_empty_note(path.as_path());
            runtime::read_note(&path)?
        };
        let scope = Scope::for_note(path.as_path(), &roots);
        let modified = runtime::modified(path.as_path());
        Ok(LoadedNote {
            path,
            scope,
            config: loaded_config,
            base,
            modified,
        })
    })
}

impl Shell {
    pub fn new(
        loaded: LoadedNote,
        caret: Option<usize>,
        chosen: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let store = global_store(cx);
        let settings = super::settings::settings(cx);
        let notebook = acquire_notebook(loaded.scope, cx);
        let page = Self::new_page(disk_text(&loaded.base), cx);
        let mut shell = Self {
            path: loaded.path.clone(),
            _events: None,
            _store_events: Some(cx.subscribe_in(&store, window, Self::on_store)),
            _notebook_events: Some(cx.subscribe(&notebook, Self::on_index)),
            _settings_events: Some(cx.subscribe(&settings, Self::on_config)),
            page: page.clone(),
            store,
            notebook,
            last_title: String::new(),
            pending_nav: None,
            keys_stay: false,
            chosen,
            pending_close: None,
            pending_rescope: None,
        };
        let base = Some((loaded.base, loaded.modified));
        shell.mount_page(page, loaded.path, base, caret, false, window, cx);
        shell.rescope_if_stale(&loaded.config, cx);
        shell
    }

    #[allow(clippy::too_many_arguments)]
    fn mount_page(
        &mut self,
        page: Entity<TextPage>,
        path: CanonicalPath,
        register_base: Option<(DiskState, Option<SystemTime>)>,
        caret: Option<usize>,
        notify: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.path != path {
            left(&self.path.clone(), self.caret(cx), cx);
        }
        let (reader, is_new) = (page_reader(&page), register_base.is_some());
        let read_at = register_base.as_ref().and_then(|(_, at)| *at);
        match register_base {
            Some((base, _)) => {
                let rev = page.read(cx).editor.note.revision();
                self.store
                    .update(cx, |s, _| s.register(path.clone(), base, rev, reader));
            }
            None => self.store.update(cx, |s, _| s.rebind_reader(&path, reader)),
        }
        let doc = page.read(cx).editor.note.doc().clone();
        self.notebook
            .update(cx, |nb, cx| nb.update_from_read(&path, &doc, read_at, cx));
        let snap = self.notebook.read(cx).snapshot();
        page.update(cx, |p, cx| {
            offer(p, &snap, path.as_path(), cx);
            if let Some(at) = caret {
                p.set_caret(p.text().floor_char_boundary(at.min(p.text().len())), cx);
            }
        });
        if !std::mem::take(&mut self.keys_stay) {
            window.focus(&gpui::Focusable::focus_handle(&page, cx), cx);
        }
        if self.path != path {
            let old = self.path.clone();
            self.store.update(cx, |s, cx| s.unregister(&old, cx));
        }
        self._events = Some(cx.subscribe_in(&page, window, Self::on_page));
        (self.page, self.path) = (page, path);
        self.last_title = self.title(cx);
        let (path, caret) = (self.path.clone(), self.caret(cx));
        if is_new && self.chosen {
            opened(&path, caret, cx);
        } else {
            left(&path, caret, cx);
        }
        if notify {
            cx.notify();
        }
    }

    fn new_page(text: String, cx: &mut Context<Self>) -> Entity<TextPage> {
        cx.new(|cx| {
            let mut page = TextPage::new(text, cx);
            page.set_transparent();
            page
        })
    }

    fn on_page(
        &mut self,
        _: &Entity<TextPage>,
        event: &PageEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            PageEvent::Changed(rev) => {
                self.send_store(Input::Edited { rev: *rev }, cx);
                self.sync_live_title(cx);
            }
            PageEvent::Open(target) => self.follow(target, window, cx),
            PageEvent::OverlayChanged(leased) => {
                self.send_store(Input::LeaseChanged { leased: *leased }, cx)
            }
        }
    }

    fn sync_live_title(&mut self, cx: &mut Context<Self>) {
        let p = self.page.read(cx);
        let caret = p.editor.sel.head;
        let near_top = p.editor.note.block_holding(caret).is_none_or(|i| i < 16);
        if !near_top {
            return;
        }
        let doc = p.editor.note.doc();
        let now = notebook::title(doc, self.path.as_path());
        if now != self.last_title {
            self.last_title = now;
            let doc = doc.clone();
            let path = self.path.clone();
            self.notebook
                .update(cx, |nb, cx| _ = nb.update_from_doc(&path, &doc, cx));
            cx.notify();
        }
    }

    pub(super) fn switch_notebook(&mut self, scope: Scope, cx: &mut Context<Self>) -> bool {
        if *self.notebook.read(cx).scope() == scope {
            return false;
        }
        self.notebook = acquire_notebook(scope, cx);
        self._notebook_events = Some(cx.subscribe(&self.notebook, Self::on_index));
        true
    }

    pub(super) fn on_path_moved(&mut self, from: &Path, to: &Path, cx: &mut Context<Self>) {
        let Some(next) = notebook::remap_path(self.path.as_path(), from, to) else {
            return;
        };
        let was_rescoping = self.pending_rescope.take().is_some();
        self.path = CanonicalPath::from_resolved(next);
        self.switch_notebook(Scope::for_note(self.path.as_path(), &roots(cx)), cx);
        self.last_title = self.title(cx);
        let snap = self.notebook.read(cx).snapshot();
        let path = self.path.as_path().to_path_buf();
        self.page.update(cx, |p, cx| offer(p, &snap, &path, cx));
        if was_rescoping {
            cx.emit(super::history::Rescoped);
        }
        cx.notify();
    }

    fn on_store(
        &mut self,
        _: &Entity<DocumentStore>,
        event: &StoreEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            StoreEvent::Saved { path, .. } if *path == self.path => {
                left(&self.path.clone(), self.caret(cx), cx);
                cx.notify();
            }
            StoreEvent::Reload {
                path, text, epoch, ..
            } if *path == self.path => {
                let apply = self
                    .store
                    .read(cx)
                    .state(&self.path)
                    .filter(|s| s.epoch == *epoch)
                    .map(|s| s.leased);
                if let Some(was_leased) = apply {
                    self.apply_reload(text, window, cx);
                    if was_leased {
                        self.send_store(Input::LeaseChanged { leased: false }, cx);
                    }
                }
            }
            StoreEvent::PhaseChanged { path, .. } if *path == self.path => cx.notify(),
            _ => {}
        }
    }

    fn on_index(&mut self, _: Entity<Notebook>, snap: &Arc<Index>, cx: &mut Context<Self>) {
        let path = self.path.as_path();
        self.page.update(cx, |page, cx| offer(page, snap, path, cx));
    }

    fn apply_reload(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let caret = {
            let p = self.page.read(cx);
            remap_caret(p.text(), p.editor.sel.head, text)
        };
        let (page, path) = (Self::new_page(text.to_owned(), cx), self.path.clone());
        self.mount_page(page, path, None, Some(caret), true, window, cx);
    }

    pub(super) fn reload_from_disk(&mut self, cx: &mut Context<Self>) {
        self.send_store(Input::ReloadRequested, cx);
    }

    pub(super) fn keep_mine(&mut self, cx: &mut Context<Self>) {
        let path = self.path.clone();
        self.store
            .update(cx, |s, cx| s.flush_one(&path, true, false, cx))
            .detach();
    }

    fn send_store(&self, input: Input, cx: &mut Context<Self>) {
        let p = self.path.clone();
        self.store.update(cx, |s, cx| s.send(&p, input, cx));
    }

    pub(super) fn is_conflict(&self, cx: &App) -> bool {
        matches!(
            self.store.read(cx).state(&self.path).map(|s| &s.phase),
            Some(Phase::Conflict(_))
        )
    }

    pub(super) fn page_rev(&self, cx: &App) -> u64 {
        self.page.read(cx).editor.note.revision()
    }

    pub(super) fn can_leave(&self, cx: &App) -> bool {
        let store = self.store.read(cx);
        !store.is_leased(&self.path) && store.is_clean(&self.path, cx)
    }

    pub(super) fn still_at(&self, path: &CanonicalPath, rev: u64, cx: &App) -> bool {
        self.path == *path && self.page_rev(cx) == rev && self.can_leave(cx)
    }

    pub(super) fn commit_open(
        &mut self,
        note: LoadedNote,
        arrival: Arrival,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), Miss> {
        if !self.can_leave(cx) {
            return Err(Miss::CannotLeave);
        }
        if is_open_elsewhere(&note.path, window.window_handle(), cx) {
            return Err(Miss::AlreadyOpen);
        }
        let page = Self::new_page(disk_text(&note.base), cx);
        let at = match arrival {
            Arrival::Caret(at) => Some(at),
            Arrival::Id(id) => find(&page, note.path.as_path(), id.as_deref(), cx)
                .map_err(|e| {
                    self.fail(e, cx);
                    Miss::NoId
                })?
                .or_else(|| {
                    (note.path != self.path)
                        .then(|| caret_of(&note.path, cx))
                        .flatten()
                }),
        };
        let was_rescoping = self.pending_rescope.take().is_some();
        self.switch_notebook(note.scope, cx);
        let base = Some((note.base, note.modified));
        self.mount_page(page, note.path, base, at, true, window, cx);
        if !self.rescope_if_stale(&note.config, cx) && was_rescoping {
            cx.emit(super::history::Rescoped);
        }
        Ok(())
    }

    pub(super) fn is_leased(&self, cx: &App) -> bool {
        self.store.read(cx).is_leased(&self.path)
    }

    pub(super) fn is_saving(&self, cx: &App) -> bool {
        (self.store.read(cx).state(&self.path)).is_some_and(runtime::NoteState::is_saving)
    }

    pub(super) fn caret(&self, cx: &App) -> usize {
        self.page.read(cx).editor.sel.head
    }

    pub(super) fn retire(&mut self) {
        self._events = None;
        self._store_events = None;
        self._notebook_events = None;
        self._settings_events = None;
        (self.pending_nav, self.pending_close, self.pending_rescope) = (None, None, None);
    }

    pub(super) fn fail(&mut self, error: String, cx: &mut Context<Self>) {
        cx.emit(super::history::Failed(error));
    }

    pub fn save_now(&mut self, cx: &mut Context<Self>) {
        let path = self.path.clone();
        self.store
            .update(cx, |s, cx| s.flush_one(&path, false, false, cx))
            .detach();
    }

    fn finish_close(&mut self, path: &CanonicalPath, discard: bool, cx: &mut Context<Self>) {
        self.store.update(cx, |st, cx| {
            if discard {
                st.discard(path);
            } else {
                st.unregister(path, cx);
            }
        });
        left(path, self.caret(cx), cx);
    }

    pub(super) fn leave(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<Option<Visit>> {
        let path = self.path.clone();
        if self.is_leased(cx) {
            return Task::ready(None);
        }
        let flush = self
            .store
            .update(cx, |s, cx| s.flush_one(&path, false, true, cx));
        cx.spawn_in(window, async move |this, cx| {
            let rev = match flush.await {
                Ok(rev) => rev,
                Err(SaveError::Leased) => return None,
                Err(e) => {
                    let failed = format!("{}: {e}", path.file_stem());
                    let _ = this.update(cx, |s, cx| s.fail(failed, cx));
                    return None;
                }
            };
            let left = this.update(cx, |s, cx| {
                s.still_at(&path, rev, cx).then(|| {
                    let here = s.here(cx);
                    s.finish_close(&path, false, cx);
                    here
                })
            });
            left.ok().flatten()
        })
    }

    pub fn request_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.page.update(cx, |p, cx| p.dismiss_overlays(window, cx));
        let path = self.path.clone();
        if self.store.read(cx).is_clean(&path, cx) {
            self.finish_close(&path, false, cx);
            return true;
        }
        self.pending_close = Some(cx.spawn_in(window, async move |this, cx| {
            let Some(unsaved) = save_or_ask(vec![path.clone()], Ask::Window, cx).await else {
                return;
            };
            let _ = this.update_in(cx, |s, window, cx| {
                s.finish_close(&path, !unsaved.is_empty(), cx);
                window.remove_window();
            });
        }));
        false
    }

    #[cfg(test)]
    pub fn request_quit(&mut self, cx: &mut Context<Self>) {
        cx.defer(super::registry::request_quit);
    }
}

pub(super) fn find(
    page: &Entity<TextPage>,
    path: &Path,
    id: Option<&str>,
    cx: &App,
) -> Result<Option<usize>, String> {
    let Some(id) = id else { return Ok(None) };
    let note = &page.read(cx).editor.note;
    match notebook::locate(note.doc(), id) {
        Some(Place::Note) => Ok(None),
        Some(Place::Heading(i)) => Ok(note.block(i).map(|(_, r)| r.start)),
        None => Err(format!("{}: no ID {id}", path.display())),
    }
}

pub(super) fn offer(
    page: &mut TextPage,
    snap: &Arc<Index>,
    from: &Path,
    cx: &mut Context<TextPage>,
) {
    let notes = snap
        .read_so_far()
        .iter()
        .filter(|n| n.path != from || n.heading)
        .map(|n| NoteRef {
            title: n.title.clone().into(),
            target: Index::target(n, from),
            detail: n
                .path
                .strip_prefix(snap.root())
                .unwrap_or(&n.path)
                .with_extension("")
                .display()
                .to_string()
                .into(),
        })
        .collect();
    page.set_notes(notes, cx);
    let (snap, from) = (Arc::clone(snap), from.to_path_buf());
    page.set_link_names(move |target| snap.title_of(target, &from), cx);
}
