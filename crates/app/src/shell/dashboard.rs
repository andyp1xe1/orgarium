use super::registry::{indexed_note, recent};
use super::settings::{names, roots};
use super::shown;
use crate::banner::Banner;
use gpui::{
    AppContext, Context, Entity, EventEmitter, FontWeight, IntoElement, ParentElement,
    PathPromptOptions, Render, SharedString, Styled, Subscription, Task, Window, div, px,
};
use note_page::style;
use notebook::Scope;
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use ui_kit::Probed;
use ui_kit::{Cell, Column, ListEvent, ListState, Row, list};

pub(super) const BANNER: &str = "banner";
const BANNER_WIDTH: f32 = 360.;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DashboardEvent {
    Open(Vec<PathBuf>),
    Lock(bool),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Entry {
    pub path: PathBuf,
    pub title: String,
    pub notebook: String,
    pub tags: Vec<String>,
    pub modified: Option<SystemTime>,
}

const SHOWN: usize = 12;

const TITLE: usize = 0;
const NOTEBOOK: usize = 1;
const TAGS: usize = 2;
const MODIFIED: usize = 3;

const MODIFIED_FROM: f32 = 380.;
const NOTEBOOK_FROM: f32 = 540.;
const TAGS_FROM: f32 = 700.;

fn column(key: usize) -> Column {
    match key {
        TITLE => Column::fill("Title"),
        NOTEBOOK => Column::fixed("Notebook", 160.),
        TAGS => Column::fixed("Tags", 200.),
        _ => Column::fixed("Modified", 100.).end(),
    }
}

fn keys_for(width: f32) -> Vec<usize> {
    let mut keys = vec![TITLE];
    keys.extend((width >= NOTEBOOK_FROM).then_some(NOTEBOOK));
    keys.extend((width >= TAGS_FROM).then_some(TAGS));
    keys.extend((width >= MODIFIED_FROM).then_some(MODIFIED));
    keys
}

pub struct Dashboard {
    pub(super) recent: Entity<ListState>,
    side: bool,
    keys: Vec<usize>,
    pub(super) entries: Vec<Entry>,
    reading: Option<Reading>,
    pub(super) sort: Option<(usize, bool)>,
    pub(super) menu: Option<super::dashboard_commands::Open>,
    banner: Banner,
    _events: [Subscription; 2],
    pub(super) _work: Option<Task<()>>,
}

/// A read of the recent notes in flight, and the sort picked while it runs.
struct Reading {
    sort: Option<(usize, bool)>,
    _task: Task<()>,
}

impl EventEmitter<DashboardEvent> for Dashboard {}

impl Dashboard {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::with_keys(vec![TITLE, NOTEBOOK, TAGS, MODIFIED], window, cx)
    }

    pub fn side(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut home = Self::with_keys(keys_for(super::drawer::WIDTH), window, cx);
        home.side = true;
        home
    }

    fn with_keys(keys: Vec<usize>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let columns = keys.iter().map(|k| column(*k)).collect();
        let list = cx.new(|cx| ListState::new(columns, cx));
        let settings = super::settings::settings(cx);
        let _events = [
            cx.subscribe_in(&list, window, |d, _, e: &ListEvent, w, cx| {
                d.on_recent(e, w, cx)
            }),
            cx.subscribe(&settings, |d, _, _: &super::settings::ConfigChanged, cx| {
                d.refresh(cx)
            }),
        ];
        let mut dashboard = Dashboard {
            recent: list,
            side: false,
            keys,
            entries: Vec::new(),
            reading: None,
            sort: None,
            menu: None,
            banner: Banner::orgarium(),
            _events,
            _work: None,
        };
        dashboard.refresh(cx);
        dashboard
    }

    pub(super) fn refresh(&mut self, cx: &mut Context<Self>) {
        let places = Places::new(cx);
        let recent = recent(cx).0.into_iter().take(SHOWN);
        let known: Vec<Known> = recent.map(|n| known_entry(&n.path, &places, cx)).collect();
        let missing: Vec<Known> = (known.iter())
            .filter(|k| !k.read || !k.placed)
            .cloned()
            .collect();
        let entries: Vec<Entry> = known.into_iter().map(|k| k.entry).collect();
        let sort = self.reading.take().map_or(self.sort, |r| r.sort);
        if missing.is_empty() {
            (self.sort, self.entries) = (sort, entries);
            return self.show(cx);
        }
        match self.sort {
            None => self.entries = entries.clone(),
            Some(_) => (self.entries).retain(|e| entries.iter().any(|at| at.path == e.path)),
        }
        self.draw(cx);
        let task = self.read_missing(entries, missing, places, cx);
        self.reading = Some(Reading { sort, _task: task });
    }

    fn read_missing(
        &mut self,
        mut entries: Vec<Entry>,
        missing: Vec<Known>,
        places: Places,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        let roots = places.roots.clone();
        let read = runtime::spawn_io(cx, move || {
            let read = |k: Known| {
                let scope = (!k.placed).then(|| Scope::for_note(&k.entry.path, &roots));
                let entry = if k.read { k.entry } else { read_entry(k.entry) };
                (entry, scope)
            };
            missing.into_iter().map(read).collect()
        });
        cx.spawn(async move |this, cx| {
            let read: Vec<(Entry, Option<Scope>)> = read.await;
            for (mut e, scope) in read {
                if let Some(scope) = scope {
                    e.notebook = places.name(&scope);
                }
                if let Some(at) = entries.iter_mut().find(|at| at.path == e.path) {
                    *at = e;
                }
            }
            let _ = this.update(cx, |d, cx| {
                let sort = d.reading.take().map_or(d.sort, |r| r.sort);
                (d.sort, d.entries) = (sort, entries);
                d.show(cx);
            });
        })
    }

    pub fn focus(dashboard: &Entity<Self>, window: &mut Window, cx: &mut gpui::App) {
        let list = dashboard.read(cx).recent.clone();
        list.update(cx, |l, cx| l.focus(window, cx));
    }

    pub(super) fn fit(&mut self, width: f32, cx: &mut Context<Self>) {
        let keys = keys_for(width);
        if keys != self.keys {
            self.keys = keys;
            let columns = self.keys.iter().map(|k| column(*k)).collect();
            self.recent.update(cx, |l, cx| l.set_columns(columns, cx));
            self.draw(cx);
        }
    }

    pub(super) fn key_at(&self, at: usize) -> usize {
        self.keys.get(at).copied().unwrap_or(TITLE)
    }

    pub(super) fn sort_by(&mut self, column: usize, cx: &mut Context<Self>) {
        let now = self.reading.as_ref().map_or(self.sort, |r| r.sort);
        let next = match now {
            Some((at, last_first)) if at == column => Some((column, !last_first)),
            _ => Some((column, column == MODIFIED)),
        };
        match &mut self.reading {
            Some(reading) => reading.sort = next,
            None => {
                self.sort = next;
                self.show(cx);
            }
        }
    }

    pub(super) fn show(&mut self, cx: &mut Context<Self>) {
        if let Some((column, last_first)) = self.sort {
            self.entries.sort_by(|a, b| {
                let order = match column {
                    TITLE => a.title.to_lowercase().cmp(&b.title.to_lowercase()),
                    MODIFIED => a.modified.cmp(&b.modified),
                    NOTEBOOK => a.notebook.to_lowercase().cmp(&b.notebook.to_lowercase()),
                    _ => a.tags.cmp(&b.tags),
                };
                if last_first { order.reverse() } else { order }
            });
        }
        self.draw(cx);
    }

    fn draw(&mut self, cx: &mut Context<Self>) {
        let (sort, entries, keys) = (self.sort, &self.entries, &self.keys);
        let rows = rows(entries, keys);
        let shown = sort
            .and_then(|(key, last_first)| Some((keys.iter().position(|k| *k == key)?, last_first)));
        self.recent.update(cx, |l, cx| {
            l.update_rows(&rows, cx);
            if let Some((column, last_first)) = shown {
                l.sorted(column, last_first, cx);
            }
        });
    }

    fn open_files(&mut self, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Open".into()),
        });
        self._work = Some(cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = picked.await {
                let _ = this.update(cx, |_, cx| cx.emit(DashboardEvent::Open(paths)));
            }
        }));
    }
}

impl Render for Dashboard {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = style::palette();
        let open_file = ui_kit::Button::new("open-file", "Open file…", p)
            .on_click(cx.listener(|d, _, _, cx| d.open_files(cx)));
        let notes = list(&self.recent, p)
            .with_menu()
            .removable()
            .empty("The notes you open show up here.");
        if self.side {
            let notes = notes.named("home").open_on_click();
            let notes = if self.keys.len() == 1 {
                notes.headless()
            } else {
                notes
            };
            return div()
                .size_full()
                .child(notes)
                .children(self.menu.as_ref().map(|m| m.menu.clone()));
        }
        let notes = notes.named("recent");
        div()
            .size_full()
            .flex()
            .flex_col()
            .px(px(8.))
            .pb(px(8.))
            .child(
                div()
                    .probe(BANNER)
                    .flex_none()
                    .flex()
                    .justify_center()
                    .px(px(8.))
                    .pt(px(28.))
                    .pb(px(16.))
                    .child(self.banner.draw(BANNER_WIDTH)),
            )
            .child(bar("Recent notes", open_file))
            .child(div().flex_1().min_h_0().child(notes))
            .children(self.menu.as_ref().map(|m| m.menu.clone()))
    }
}

fn bar(title: &'static str, button: ui_kit::Button) -> impl IntoElement {
    div()
        .flex_none()
        .h(px(36.))
        .px(px(8.))
        .flex()
        .items_center()
        .justify_between()
        .font_family(style::SANS)
        .text_size(px(13.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(style::ink())
        .child(title)
        .child(button)
}

struct Places {
    roots: Vec<PathBuf>,
    names: std::collections::HashMap<PathBuf, String>,
    home: Option<PathBuf>,
}

impl Places {
    fn new(cx: &gpui::App) -> Self {
        Self {
            roots: roots(cx),
            names: names(cx),
            home: notebook::home_dir(),
        }
    }

    fn name(&self, scope: &Scope) -> String {
        let home = self.home.as_deref();
        match scope {
            Scope::Folder(root) => shown::notebook(root, &self.names, home),
            Scope::Loose(_) => shown::folder(scope.root(), home),
        }
    }
}

/// A recent note as far as Home knows it without the disk: read when a notebook has read it,
/// placed when a listed notebook holds it.
#[derive(Clone)]
struct Known {
    entry: Entry,
    read: bool,
    placed: bool,
}

fn known_entry(path: &Path, places: &Places, cx: &gpui::App) -> Known {
    let listed = notebook::listed_root(path, &places.roots);
    let mut entry = Entry {
        path: path.to_path_buf(),
        title: notebook::stem(path),
        notebook: listed.map_or_else(String::new, |root| {
            places.name(&Scope::Folder(root.to_path_buf()))
        }),
        tags: Vec::new(),
        modified: None,
    };
    let note = indexed_note(path, cx);
    let read = note.is_some();
    if let Some(n) = note {
        (entry.title, entry.tags, entry.modified) = (n.title, n.tags, n.modified);
    }
    Known {
        entry,
        read,
        placed: listed.is_some(),
    }
}

#[expect(clippy::disallowed_methods, reason = "#221")]
fn read_entry(mut e: Entry) -> Entry {
    if let Ok(summary) = notebook::read_summary(&e.path) {
        (e.title, e.tags) = (summary.title, summary.tags);
    }
    e.modified = std::fs::metadata(&e.path).and_then(|m| m.modified()).ok();
    e
}

fn rows(entries: &[Entry], keys: &[usize]) -> Vec<Row> {
    let now = chrono::Local::now();
    let cell = |e: &Entry, key: usize| match key {
        TITLE => e.title.clone().into(),
        NOTEBOOK => e.notebook.clone().into(),
        TAGS => Cell::Tags(e.tags.iter().map(|t| t.clone().into()).collect()),
        _ => e
            .modified
            .map(|t| shown::modified(t, now))
            .unwrap_or_default()
            .into(),
    };
    let row = |e: &Entry| Row {
        id: SharedString::from(runtime::encode_path(&e.path)),
        cells: keys.iter().map(|k| cell(e, *k)).collect(),
        ..Row::default()
    };
    entries.iter().map(row).collect()
}
