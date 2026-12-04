//! Shell page lifecycle, store/index event handling, saving, and close/quit flushing.
use super::registry::{
    Ask, acquire_notebook, collect_session, enqueue_session, is_open_elsewhere, listed,
    register_shell, save_or_ask, store as global_store,
};
use super::reload::remap_caret;
use super::{Arrival, Miss, Shell, header::Control};
use gpui::{App, AppContext, Context, Entity, Task, Window};
use note_page::{NoteRef, PageEvent, TextPage};
use notebook::{Index, Place, Scope};
use runtime::{
    CanonicalPath, DiskState, DocumentStore, Input, NoteReader, Notebook, Phase, SaveError,
    SessionEntry, StoreEvent,
};
use std::path::Path;
use std::sync::Arc;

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

/// Off-thread read result passed into `Shell::new` and `Shell::commit_open`.
pub(crate) struct LoadedNote {
    pub path: CanonicalPath,
    pub scope: Scope,
    pub base: DiskState,
}

/// Read `path` and find its notebook once off-thread.
pub(crate) fn load_note(
    path: CanonicalPath,
    require_existing: bool,
    cx: &mut App,
) -> Task<std::io::Result<LoadedNote>> {
    let listed = listed(cx);
    runtime::spawn_io(cx, move || {
        let base = if require_existing {
            runtime::read_existing(&path)?
        } else {
            runtime::read_note(&path)?
        };
        let scope = Scope::for_note(path.as_path(), &listed);
        Ok(LoadedNote { path, scope, base })
    })
}

impl Shell {
    /// Construct a shell for an already-read note and its notebook, optionally restoring `caret`.
    pub fn new(
        path: CanonicalPath,
        scope: Scope,
        base: DiskState,
        caret: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let store = global_store(cx);
        let notebook = acquire_notebook(scope, cx);
        let page = Self::new_page(disk_text(&base), cx);
        register_shell(window.window_handle(), cx.entity().downgrade(), cx);
        let mut shell = Self {
            path: path.clone(),
            _events: None,
            _store_events: cx.subscribe_in(&store, window, Self::on_store),
            _notebook_events: cx.subscribe(&notebook, Self::on_index),
            page: page.clone(),
            store,
            notebook,
            error: None,
            pending_nav: None,
            pending_close: None,
            history: Default::default(),
            controls: Control::ALL.iter().map(|_| cx.focus_handle()).collect(),
        };
        shell.mount_page(page, path, Some(base), caret, false, window, cx);
        shell
    }

    /// Wire a freshly built `TextPage` into store, notebook index, caret, focus, and subscriptions.
    #[allow(clippy::too_many_arguments)]
    fn mount_page(
        &mut self,
        page: Entity<TextPage>,
        path: CanonicalPath,
        register_base: Option<DiskState>,
        caret: Option<usize>,
        persist: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        super::registry::record_recent(&path, cx);
        let reader = page_reader(&page);
        match register_base {
            Some(base) => {
                let rev = page.read(cx).editor.note.revision();
                self.store
                    .update(cx, |s, _| s.register(path.clone(), base, rev, reader));
            }
            None => self.store.update(cx, |s, _| s.rebind_reader(&path, reader)),
        }
        let doc = page.read(cx).editor.note.doc().clone();
        self.notebook
            .update(cx, |nb, cx| nb.update_from_doc(&path, &doc, cx));
        let snap = self.notebook.read(cx).snapshot();
        page.update(cx, |p, cx| {
            offer(p, &snap, path.as_path(), cx);
            if let Some(at) = caret {
                p.set_caret(p.text().floor_char_boundary(at.min(p.text().len())), cx);
            }
        });
        window.focus(&gpui::Focusable::focus_handle(&page, cx), cx);
        if self.path != path {
            let old = self.path.clone();
            self.store.update(cx, |s, cx| s.unregister(&old, cx));
        }
        self._events = Some(cx.subscribe_in(&page, window, Self::on_page));
        (self.page, self.path, self.error) = (page, path, None);
        if persist {
            self.save_session(cx);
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
            PageEvent::Changed(rev) => self.send_store(Input::Edited { rev: *rev }, cx),
            PageEvent::Open(target) => self.follow(target, window, cx),
            PageEvent::OverlayChanged(leased) => {
                self.send_store(Input::LeaseChanged { leased: *leased }, cx)
            }
        }
    }

    fn on_store(
        &mut self,
        _: &Entity<DocumentStore>,
        event: &StoreEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            StoreEvent::Saved { path, text, .. } if *path == self.path => {
                self.notebook
                    .update(cx, |nb, cx| nb.update_from_text(path, text, cx));
                self.error = None;
                self.save_session(cx);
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
            StoreEvent::PhaseChanged { path, phase } if *path == self.path => {
                self.error = match phase {
                    Phase::Synced | Phase::Dirty => None,
                    Phase::Conflict(DiskState::Present { .. }) => {
                        Some(SaveError::Conflict.to_string())
                    }
                    Phase::Conflict(DiskState::Missing) => Some("File was deleted on disk".into()),
                    Phase::Error(msg) => Some(msg.clone()),
                };
                cx.notify();
            }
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

    pub(super) fn still_at(&self, path: &CanonicalPath, rev: u64, cx: &App) -> bool {
        self.path == *path && self.page_rev(cx) == rev && !self.store.read(cx).is_leased(&self.path)
    }

    /// Single gate for swapping the active page; enforces leases, single ownership, and index updates.
    pub(super) fn commit_open(
        &mut self,
        note: LoadedNote,
        arrival: Arrival,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), Miss> {
        let LoadedNote { path, scope, base } = note;
        if self.store.read(cx).is_leased(&self.path) {
            return Err(Miss::Leased);
        }
        if is_open_elsewhere(&path, Some(cx.entity_id()), cx) {
            return Err(Miss::AlreadyOpen);
        }
        let page = Self::new_page(disk_text(&base), cx);
        let at = match arrival {
            Arrival::Caret(at) => Some(at),
            Arrival::Id(id) => find(&page, path.as_path(), id.as_deref(), cx).map_err(|e| {
                self.fail(e, cx);
                Miss::NoId
            })?,
        };
        if *self.notebook.read(cx).scope() != scope {
            self.notebook = acquire_notebook(scope, cx);
            self._notebook_events = cx.subscribe(&self.notebook, Self::on_index);
        }
        self.mount_page(page, path, Some(base), at, true, window, cx);
        Ok(())
    }

    pub(super) fn session_entry(&self, cx: &App) -> SessionEntry {
        SessionEntry {
            path: self.path.clone(),
            caret: self.page.read(cx).editor.sel.head,
        }
    }

    fn save_session(&self, cx: &mut Context<Self>) {
        enqueue_session(
            collect_session(Some(self.session_entry(cx)), Some(cx.entity_id()), cx),
            cx,
        );
    }

    pub(super) fn fail(&mut self, error: String, cx: &mut Context<Self>) {
        self.error = Some(error);
        cx.notify();
    }

    /// Trigger an immediate off-thread save (Ctrl+S / Cmd+S).
    pub fn save_now(&mut self, cx: &mut Context<Self>) {
        let path = self.path.clone();
        self.store
            .update(cx, |s, cx| s.flush_one(&path, false, false, cx))
            .detach();
    }

    fn finish_close(
        &mut self,
        path: &CanonicalPath,
        owner: gpui::EntityId,
        discard: bool,
        cx: &mut Context<Self>,
    ) {
        self.store.update(cx, |st, cx| {
            if discard {
                st.discard(path);
            } else {
                st.unregister(path, cx);
            }
        });
        enqueue_session(collect_session(None, Some(owner), cx), cx);
    }

    /// Close this window: close overlays and save the note, asking in a dialog if it does not save. True if it closes now.
    pub fn request_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.page.update(cx, |p, cx| p.dismiss_overlays(window, cx));
        let (owner, path) = (cx.entity_id(), self.path.clone());
        if self.store.read(cx).is_clean(&path, cx) {
            self.finish_close(&path, owner, false, cx);
            return true;
        }
        self.pending_close = Some(cx.spawn_in(window, async move |this, cx| {
            let Some(unsaved) = save_or_ask(vec![path.clone()], Ask::Window, cx).await else {
                return;
            };
            let _ = this.update_in(cx, |s, window, cx| {
                s.finish_close(&path, owner, !unsaved.is_empty(), cx);
                window.remove_window();
            });
        }));
        false
    }

    /// Quit through the shared app-level quit.
    pub fn request_quit(&mut self, cx: &mut Context<Self>) {
        cx.defer(super::registry::request_quit);
    }
}

pub(super) fn find(
    page: &Entity<TextPage>,
    path: &Path,
    id: Option<&str>,
    cx: &Context<Shell>,
) -> Result<Option<usize>, String> {
    let Some(id) = id else { return Ok(None) };
    let note = &page.read(cx).editor.note;
    match notebook::locate(note.doc(), id) {
        Some(Place::Note) => Ok(None),
        Some(Place::Heading(i)) => Ok(note.block(i).map(|(_, r)| r.start)),
        None => Err(format!("{}: no ID {id}", path.display())),
    }
}

/// Share `snap` via `Arc` for `[[` completion and link-title lookup with zero disk I/O.
fn offer(page: &mut TextPage, snap: &Arc<Index>, from: &Path, cx: &mut Context<TextPage>) {
    let notes = snap
        .notes()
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
