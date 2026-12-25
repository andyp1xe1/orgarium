use super::home_list::{HomeChanged, HomeRow, HomeRows, home_list};
use super::shown;
use crate::banner::Banner;
use gpui::{
    AppContext, Context, Entity, EventEmitter, FontWeight, IntoElement, ParentElement,
    PathPromptOptions, Render, SharedString, Styled, Subscription, Task, Window, div, px,
};
use note_page::style;
use std::cmp::Ordering;
use std::path::PathBuf;
use std::sync::Arc;
use ui_kit::Probed;
use ui_kit::{Cell, Column, ListEvent, ListState, LiveOrder, Remap, Row, list};

pub(super) const BANNER: &str = "banner";
const BANNER_WIDTH: f32 = 360.;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DashboardEvent {
    Open(Vec<PathBuf>),
    Lock(bool),
}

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
    snapshot: Arc<HomeRows>,
    order: LiveOrder<PathBuf>,
    pub(super) sort: Option<(usize, bool)>,
    pending_sort: Option<(usize, bool)>,
    pub(super) menu: Option<super::dashboard_commands::Open>,
    banner: Banner,
    _events: [Subscription; 2],
    pub(super) _work: Option<Task<()>>,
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
        let home = home_list(cx);
        let _events = [
            cx.subscribe_in(&list, window, |d, _, e: &ListEvent, w, cx| {
                d.on_recent(e, w, cx)
            }),
            cx.subscribe(&home, |d, _, e: &HomeChanged, cx| d.on_change(e, cx)),
        ];
        let mut dashboard = Dashboard {
            recent: list,
            side: false,
            keys,
            snapshot: home.read(cx).rows(),
            order: LiveOrder::default(),
            sort: None,
            pending_sort: None,
            menu: None,
            banner: Banner::orgarium(),
            _events,
            _work: None,
        };
        let paths = dashboard.snapshot.rows().iter().map(|e| e.path.clone());
        dashboard.order.set(paths);
        dashboard.draw(cx);
        dashboard
    }

    fn on_change(&mut self, event: &HomeChanged, cx: &mut Context<Self>) {
        self.snapshot = Arc::clone(&event.snapshot);
        let to = |path: &PathBuf| {
            let mut moved = event.moved.iter();
            moved
                .find(|(from, _)| from == path)
                .map(|(_, to)| to.clone())
        };
        if self.order.rekey_with(to) {
            let map = |id: &str, _: &gpui::App| {
                let next = runtime::decode_path(id).and_then(|p| to(&p));
                next.map_or(Remap::Keep, |p| Remap::To(runtime::encode_path(&p).into()))
            };
            self.recent.update(cx, |l, cx| l.remap(map, cx));
        }
        let (snapshot, sort) = (&self.snapshot, self.sort);
        let fits = |e: &&HomeRow| sort.is_none_or(|(column, _)| ready(e, column));
        let there = snapshot.rows().iter().filter(fits);
        self.order.apply(
            event.removed.iter().cloned(),
            there.map(|e| e.path.clone()),
            |_, _| true,
            |a, b| compare(snapshot, sort, a, b),
        );
        if !self.settle_sort(cx) {
            self.draw(cx);
        }
    }

    fn settle_sort(&mut self, cx: &mut Context<Self>) -> bool {
        let entries = self.snapshot.rows();
        let settled = |(column, _): &(usize, bool)| entries.iter().all(|e| ready(e, *column));
        let Some(sort) = self.pending_sort.take_if(|sort| settled(sort)) else {
            return false;
        };
        self.sort = Some(sort);
        let paths = entries.iter().map(|e| e.path.clone());
        (self.order).reset(paths, |a, b| compare(&self.snapshot, self.sort, a, b));
        let rows = self.rows();
        self.recent.update(cx, |l, cx| l.reset_rows(&rows, cx));
        self.mark_sorted(cx);
        true
    }

    pub(super) fn shown(&self) -> impl Iterator<Item = &HomeRow> {
        let keys = self.order.keys().iter();
        keys.filter_map(|path| self.snapshot.row(path))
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
        let next = match self.pending_sort.or(self.sort) {
            Some((at, last_first)) if at == column => (column, !last_first),
            _ => (column, column == MODIFIED),
        };
        self.pending_sort = Some(next);
        self.settle_sort(cx);
    }

    pub(super) fn visited(&mut self, cx: &mut Context<Self>) {
        self.close_menu(cx);
        self.shows(cx);
    }

    pub(super) fn shows(&mut self, cx: &mut Context<Self>) {
        super::note_details::look(cx);
        self.draw(cx);
    }

    fn draw(&mut self, cx: &mut Context<Self>) {
        let rows = self.rows();
        self.recent.update(cx, |l, cx| l.update_rows(&rows, cx));
        self.mark_sorted(cx);
    }

    fn mark_sorted(&mut self, cx: &mut Context<Self>) {
        let Some((key, last_first)) = self.sort else {
            return;
        };
        if let Some(column) = self.keys.iter().position(|k| *k == key) {
            self.recent
                .update(cx, |l, cx| l.sorted(column, last_first, cx));
        }
    }

    fn rows(&self) -> Vec<Row> {
        let now = chrono::Local::now();
        let cell = |e: &HomeRow, key: usize| match key {
            TITLE => e.name().into(),
            NOTEBOOK => e.notebook.clone().into(),
            TAGS => Cell::Tags(e.tags().iter().map(|t| t.clone().into()).collect()),
            _ => e
                .modified
                .map(|t| shown::modified(t, now))
                .unwrap_or_default()
                .into(),
        };
        let row = |e: &HomeRow| Row {
            id: SharedString::from(runtime::encode_path(&e.path)),
            cells: self.keys.iter().map(|k| cell(e, *k)).collect(),
            ..Row::default()
        };
        self.shown().map(row).collect()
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

fn ready(entry: &HomeRow, column: usize) -> bool {
    match column {
        NOTEBOOK => !entry.notebook.is_empty(),
        MODIFIED => entry.read || entry.modified.is_some(),
        _ => entry.read,
    }
}

fn compare(snapshot: &HomeRows, sort: Option<(usize, bool)>, a: &PathBuf, b: &PathBuf) -> Ordering {
    let (Some(a), Some(b)) = (snapshot.row(a), snapshot.row(b)) else {
        return a.cmp(b);
    };
    let Some((column, last_first)) = sort else {
        return a.rank.cmp(&b.rank);
    };
    let order = match column {
        TITLE => a.name().to_lowercase().cmp(&b.name().to_lowercase()),
        MODIFIED => a.modified.cmp(&b.modified),
        NOTEBOOK => a.notebook.to_lowercase().cmp(&b.notebook.to_lowercase()),
        _ => a.tags().cmp(b.tags()),
    };
    let order = if last_first { order.reverse() } else { order };
    order.then_with(|| a.path.cmp(&b.path))
}
