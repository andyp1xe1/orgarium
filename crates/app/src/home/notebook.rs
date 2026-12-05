//! A notebook's page on the dashboard: its notes, newest first, and a field that narrows them by title. Titles come
//! from the notebook's live index, so the page follows changes on disk.
use super::{Home, when};
use crate::shell;
use chrono::Local;
use gpui::{AppContext, Context, Entity, Subscription, Task, Window};
use notebook::{Index, Scope};
use runtime::Notebook;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;
use ui_kit::{InputEvent, InputState};

/// A note on the page.
#[derive(Clone, Debug)]
pub(super) struct Entry {
    pub path: PathBuf,
    pub title: String,
    /// Its subfolder inside the notebook, if any.
    pub place: String,
    /// When it last changed, in words.
    pub when: String,
}

pub(super) struct NotebookPage {
    pub dir: PathBuf,
    pub entries: Vec<Entry>,
    /// Whether the notebook has been read through once.
    pub ready: bool,
    pub filter: Entity<InputState>,
    /// Keeps the notebook's index alive while the page shows it.
    _notebook: Entity<Notebook>,
    _events: [Subscription; 2],
    _read: Option<Task<()>>,
}

impl Home {
    /// Show the notebook in `dir` on its own page, with the keys in its filter.
    pub(super) fn open_notebook(
        &mut self,
        dir: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let notebook = shell::acquire_notebook(Scope::Folder(dir.clone()), cx);
        let filter = cx.new(|cx| InputState::new(window, cx).placeholder("Filter by title"));
        let events = [
            cx.subscribe(&filter, |_, _, e: &InputEvent, cx| {
                if matches!(e, InputEvent::Change) {
                    cx.notify();
                }
            }),
            cx.subscribe(&notebook, |home, _, index: &Arc<Index>, cx| {
                home.list_notes(index.clone(), cx)
            }),
        ];
        filter.update(cx, |f, cx| f.focus(window, cx));
        let index = notebook.read(cx).snapshot();
        self.notebook = Some(NotebookPage {
            dir,
            entries: Vec::new(),
            ready: false,
            filter,
            _notebook: notebook,
            _events: events,
            _read: None,
        });
        self.list_notes(index, cx);
    }

    /// Back to the dashboard from a notebook's page, with the keys, which the page's field held. False when no page
    /// shows.
    pub fn close_notebook(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let shown = self.notebook.take().is_some();
        if shown {
            window.focus(&self.focus.clone(), cx);
        }
        cx.notify();
        shown
    }

    pub fn in_notebook(&self) -> bool {
        self.notebook.is_some()
    }

    /// The page's notes from `index`, newest first, dated off the UI thread.
    fn list_notes(&mut self, index: Arc<Index>, cx: &mut Context<Self>) {
        let Some(page) = &mut self.notebook else {
            return;
        };
        let (dir, ready) = (page.dir.clone(), index.is_ready());
        let files: Vec<_> = (index.notes().iter())
            .filter(|n| !n.heading)
            .map(|n| (n.path.clone(), n.title.clone()))
            .collect();
        let read = runtime::spawn_io(cx, move || entries(&dir, files));
        page._read = Some(cx.spawn(async move |this, cx| {
            let entries = read.await;
            let _ = this.update(cx, |home, cx| {
                if let Some(page) = &mut home.notebook {
                    (page.entries, page.ready) = (entries, ready);
                    cx.notify();
                }
            });
        }));
    }
}

/// `files` in `dir` with their titles, newest first; a file gone since the index read it is left out.
fn entries(dir: &Path, files: Vec<(PathBuf, String)>) -> Vec<Entry> {
    let changed = |p: &PathBuf| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    let mut dated: Vec<(SystemTime, PathBuf, String)> = (files.into_iter())
        .filter_map(|(path, title)| Some((changed(&path)?, path, title)))
        .collect();
    dated.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    let now = Local::now();
    let place = |p: &Path| {
        let folder = p.parent().and_then(|f| f.strip_prefix(dir).ok());
        folder.map(|f| f.display().to_string()).unwrap_or_default()
    };
    (dated.into_iter())
        .map(|(at, path, title)| Entry {
            place: place(&path),
            when: when::ago(at.into(), now),
            path,
            title,
        })
        .collect()
}

/// Whether `title` holds `filter`, ignoring case; an empty filter holds for every title.
pub(super) fn matches(title: &str, filter: &str) -> bool {
    title.to_lowercase().contains(&filter.trim().to_lowercase())
}
