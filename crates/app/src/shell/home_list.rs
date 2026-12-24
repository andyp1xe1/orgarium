use super::note_details::{NoteDetails, note_details};
use super::recent_notes::{Recent, recent_notes};
use super::settings::{ConfigChanged, names, settings};
use super::shown;
use gpui::{App, AppContext, Context, Entity, EventEmitter, Global, Subscription};
use notebook::{Note, Scope};
use runtime::{Changed, DetailsChanged, RecentChanged};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

const SHOWN: usize = 12;

pub(super) type HomeChanged = Changed<PathBuf, Arc<HomeRows>>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct HomeRow {
    pub path: PathBuf,
    pub rank: usize,
    pub scope: Option<Scope>,
    pub notebook: String,
    pub note: Option<Arc<Note>>,
    pub modified: Option<SystemTime>,
    pub read: bool,
}

impl HomeRow {
    pub fn name(&self) -> String {
        let stem = || notebook::stem(&self.path);
        self.note.as_ref().map_or_else(stem, |n| n.title.clone())
    }

    pub fn tags(&self) -> &[String] {
        self.note.as_ref().map_or(&[], |n| &n.tags)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct HomeRows(Vec<HomeRow>);

impl HomeRows {
    pub fn rows(&self) -> &[HomeRow] {
        &self.0
    }

    pub fn row(&self, path: &Path) -> Option<&HomeRow> {
        self.0.iter().find(|r| r.path == path)
    }

    fn changed_to(&self, next: Arc<Self>, moved: Vec<(PathBuf, PathBuf)>) -> HomeChanged {
        fn by_path(rows: &HomeRows) -> BTreeMap<&PathBuf, &HomeRow> {
            rows.0.iter().map(|r| (&r.path, r)).collect()
        }
        let now = Arc::clone(&next);
        Changed::between(&by_path(self), &by_path(&now), moved, next)
    }
}

struct Held(Entity<HomeList>);
impl Global for Held {}

pub(super) struct HomeList {
    recent: Entity<Recent>,
    details: Entity<NoteDetails>,
    rows: Arc<HomeRows>,
    _events: [Subscription; 3],
}

impl EventEmitter<HomeChanged> for HomeList {}

impl HomeList {
    fn new(cx: &mut Context<Self>) -> Self {
        let (recent, details) = (recent_notes(cx), note_details(cx));
        let _events = [
            cx.subscribe(&recent, |h, _, _: &RecentChanged, cx| {
                h.join(Vec::new(), cx)
            }),
            cx.subscribe(&details, |h, _, e: &DetailsChanged, cx| {
                h.join(e.moved.clone(), cx)
            }),
            cx.subscribe(&settings(cx), |h, _, _: &ConfigChanged, cx| {
                h.join(Vec::new(), cx)
            }),
        ];
        Self {
            recent,
            details,
            rows: Arc::default(),
            _events,
        }
    }

    pub(super) fn rows(&self) -> Arc<HomeRows> {
        Arc::clone(&self.rows)
    }

    fn join(&mut self, moved: Vec<(PathBuf, PathBuf)>, cx: &mut Context<Self>) {
        let list = self.recent.read(cx).list();
        let details = self.details.read(cx).details();
        let gone = |path: &PathBuf| details.get(path).is_some_and(|d| d.gone);
        let (mut shown, mut wanted) = (Vec::new(), BTreeSet::new());
        for path in list.paths() {
            if shown.len() == SHOWN {
                break;
            }
            wanted.insert(path.clone());
            if !gone(path) {
                shown.push(path.clone());
            }
        }
        self.details.update(cx, |d, cx| d.want(wanted, cx));
        let details = self.details.read(cx).details();
        let (names, home) = (names(cx), notebook::home_dir());
        let row = |(rank, path): (usize, PathBuf)| {
            let detail = details.get(&path).cloned().unwrap_or_default();
            let place = |s: &Scope| shown::place(s, &names, home.as_deref());
            HomeRow {
                path,
                rank,
                notebook: detail.scope.as_ref().map(place).unwrap_or_default(),
                scope: detail.scope,
                note: detail.note,
                modified: detail.modified,
                read: detail.read,
            }
        };
        let rows = shown.into_iter().enumerate().map(row).collect();
        let changed = self.rows.changed_to(Arc::new(HomeRows(rows)), moved);
        if !changed.is_empty() {
            self.rows = Arc::clone(&changed.snapshot);
            cx.emit(changed);
        }
    }
}

pub(super) fn init(cx: &mut App) {
    if cx.try_global::<Held>().is_none() {
        let list = cx.new(HomeList::new);
        cx.set_global(Held(list));
    }
}

pub(super) fn home_list(cx: &App) -> Entity<HomeList> {
    cx.global::<Held>().0.clone()
}
