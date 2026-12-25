use super::registry::{live_notebooks, notebooks_holding, registry, store};
use super::settings::{ConfigChanged, roots, settings};
use gpui::{
    App, AppContext, Context, Entity, EntityId, EventEmitter, Global, Subscription, Task, Window,
};
use notebook::{Entry, Note, PathChange, Progress, Scope};
use runtime::{
    Ask, Detail, Details, DetailsChanged, IndexChanged, NoteFiles, Notebook, NotebooksChanged,
    StoreEvent,
};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

struct Held(Entity<NoteDetails>);
impl Global for Held {}

pub(super) struct NoteDetails {
    wanted: BTreeSet<PathBuf>,
    files: NoteFiles,
    details: Arc<Details>,
    moved: Vec<(PathBuf, PathBuf)>,
    watched: HashMap<EntityId, Subscription>,
    looking: Option<Task<()>>,
    look_again: bool,
    _events: [Subscription; 3],
}

impl EventEmitter<DetailsChanged> for NoteDetails {}

enum Live {
    Read(Arc<Note>),
    Waiting(Option<SystemTime>),
    Uncovered,
}

impl NoteDetails {
    fn new(cx: &mut Context<Self>) -> Self {
        let registry = registry(cx).expect("the registry comes before the note details");
        let _events = [
            cx.subscribe(&settings(cx), |d, _, e: &ConfigChanged, cx| {
                if e.roots_changed() {
                    d.look(cx);
                    d.settle(cx);
                }
            }),
            cx.subscribe(&registry, |d, _, _: &NotebooksChanged, cx| {
                d.settle(cx);
            }),
            cx.subscribe(&store(cx), |d, _, e: &StoreEvent, cx| {
                if let StoreEvent::Saved { path, .. } = e
                    && d.files.get(path.as_path()).is_some_and(|f| f.read)
                {
                    d.look(cx);
                }
            }),
        ];
        Self {
            wanted: BTreeSet::new(),
            files: NoteFiles::default(),
            details: Arc::default(),
            moved: Vec::new(),
            watched: HashMap::new(),
            looking: None,
            look_again: false,
            _events,
        }
    }

    pub(super) fn details(&self) -> Arc<Details> {
        Arc::clone(&self.details)
    }

    pub(super) fn want(&mut self, wanted: BTreeSet<PathBuf>, cx: &mut Context<Self>) {
        if self.wanted != wanted {
            self.wanted = wanted;
            self.settle(cx);
        }
    }

    fn look(&mut self, cx: &mut Context<Self>) {
        if self.looking.is_some() {
            self.look_again = true;
            return;
        }
        let roots = roots(cx);
        let notebooks = notebooks_holding(self.wanted.iter().map(PathBuf::as_path), cx);
        let covers = |p: &&PathBuf| !matches!(live(p, None, &notebooks, cx), Live::Uncovered);
        let ask = Ask {
            covered: self.wanted.iter().filter(covers).cloned().collect(),
            wanted: self.wanted.clone(),
            roots,
        };
        let (files, bg) = (self.files.clone(), cx.background_executor().clone());
        self.looking = Some(cx.spawn(async move |this, cx| {
            let files = files.look(ask, &bg).await;
            let _ = this.update(cx, |d, cx| d.on_looked(files, cx));
        }));
    }

    fn on_looked(&mut self, files: NoteFiles, cx: &mut Context<Self>) {
        self.looking = None;
        self.files = files;
        self.follow_ids(cx);
        if std::mem::take(&mut self.look_again) {
            self.look(cx);
        }
        self.settle(cx);
    }

    fn follow_ids(&mut self, cx: &App) {
        let gone = |p: &&PathBuf| self.files.get(p).is_some_and(|d| d.gone);
        let lost = self.wanted.iter().filter(gone);
        let lost = lost.filter_map(|p| Some((p.clone(), self.details.get(p)?.note.clone()?)));
        for (from, note) in lost.collect::<Vec<_>>() {
            let Some(to) = note.id.as_ref().and_then(|id| with_id(id, cx)) else {
                continue;
            };
            if to != from {
                self.files.forget(&from);
                self.wanted.remove(&from);
                self.wanted.insert(to.clone());
                self.moved.push((from, to));
            }
        }
    }

    fn follow(&mut self, change: PathChange, cx: &mut Context<Self>) {
        let moves = self.wanted.iter();
        let moves = moves.filter_map(|from| Some((from.clone(), change.apply(from)?)));
        self.moved.extend(moves.filter(|(from, to)| from != to));
        self.wanted = (self.wanted.iter())
            .filter_map(|p| change.apply(p))
            .collect();
        self.files.follow(|path| change.apply(path));
        self.looking = None;
        self.look(cx);
        self.settle(cx);
    }

    fn on_index(&mut self, event: &IndexChanged, cx: &mut Context<Self>) {
        let gone = |p: &PathBuf| self.files.get(p).is_some_and(|d| d.gone);
        let back = event.added.iter().chain(&event.updated).any(gone);
        if back || event.removed.iter().any(|p| self.wanted.contains(p)) {
            self.look(cx);
        }
        if !event.added.is_empty() {
            self.follow_ids(cx);
        }
        self.settle(cx);
    }

    fn settle(&mut self, cx: &mut Context<Self>) {
        let notebooks = notebooks_holding(self.wanted.iter().map(PathBuf::as_path), cx);
        self.watch(&notebooks, cx);
        let (roots, mut details, mut unknown) = (roots(cx), BTreeMap::new(), false);
        for path in self.wanted.clone() {
            let file = self.files.get(&path).cloned();
            let listed = notebook::listed_root(&path, &roots);
            let listed = listed.map(|root| Scope::Folder(root.to_path_buf()));
            let scope = listed.or_else(|| file.as_ref()?.scope.clone());
            let live = live(&path, scope.as_ref(), &notebooks, cx);
            unknown |= file.is_none();
            let read = file.filter(|f| f.read);
            unknown |= matches!(live, Live::Uncovered) && read.is_none();
            let detail = match (live, read) {
                (_, Some(file)) if file.gone => Detail {
                    note: (self.details.get(&path)).and_then(|d| d.note.clone()),
                    ..file
                },
                (Live::Read(note), _) => {
                    self.files.read_again(&path);
                    Detail {
                        modified: note.modified,
                        note: Some(note),
                        read: true,
                        ..Default::default()
                    }
                }
                (_, Some(file)) => file,
                (live, None) => self.told(&path).unwrap_or_else(|| Detail {
                    modified: match live {
                        Live::Waiting(modified) => modified,
                        _ => None,
                    },
                    ..Default::default()
                }),
            };
            details.insert(path, Detail { scope, ..detail });
        }
        self.publish(details, cx);
        if unknown && self.looking.is_none() {
            self.look(cx);
        }
    }

    fn told(&self, path: &Path) -> Option<Detail> {
        let from = self.moved.iter().rfind(|(_, to)| to == path);
        let told = self.details.get(from.map_or(path, |(from, _)| from))?;
        (told.read && !told.gone).then(|| told.clone())
    }

    fn watch(&mut self, notebooks: &[Entity<Notebook>], cx: &mut Context<Self>) {
        (self.watched).retain(|id, _| notebooks.iter().any(|nb| nb.entity_id() == *id));
        for nb in notebooks {
            let listen = || cx.subscribe(nb, |d, _, e: &IndexChanged, cx| d.on_index(e, cx));
            self.watched.entry(nb.entity_id()).or_insert_with(listen);
        }
    }

    fn publish(&mut self, details: BTreeMap<PathBuf, Detail>, cx: &mut Context<Self>) {
        let next = Arc::new(Details::new(details));
        let moved = std::mem::take(&mut self.moved);
        let changed = self.details.changed_to(next, moved);
        if !changed.is_empty() {
            self.details = Arc::clone(&changed.snapshot);
            cx.emit(changed);
        }
    }
}

fn with_id(id: &str, cx: &App) -> Option<PathBuf> {
    live_notebooks(cx).iter().find_map(|nb| {
        let snapshot = nb.read(cx).snapshot();
        let path = snapshot.complete()?.lookup_id(id)?.to_path_buf();
        let Some(Entry::Read(note)) = snapshot.entry(&path) else {
            return None;
        };
        let same = note.id.as_ref().is_some_and(|i| i.eq_ignore_ascii_case(id));
        same.then_some(path)
    })
}

fn live(path: &Path, own: Option<&Scope>, notebooks: &[Entity<Notebook>], cx: &App) -> Live {
    let holding = (notebooks.iter().map(|nb| nb.read(cx))).filter(|nb| nb.scope().holds(path));
    let mut holding: Vec<&Notebook> = holding.collect();
    holding.sort_by_key(|nb| Some(nb.scope()) != own);
    let mut best = Live::Uncovered;
    for nb in holding {
        let snapshot = nb.snapshot();
        if snapshot.covers(path, false) == Some(false) {
            continue;
        }
        let found = match snapshot.entry(path) {
            Some(Entry::Read(note)) => return Live::Read(Arc::clone(note)),
            Some(Entry::Unread(listed)) => Live::Waiting(listed.modified),
            None if snapshot.progress() == Progress::Read => continue,
            None => Live::Waiting(None),
        };
        if matches!(best, Live::Uncovered) {
            best = found;
        }
    }
    best
}

pub(super) fn init(cx: &mut App) {
    if cx.try_global::<Held>().is_none() {
        let details = cx.new(NoteDetails::new);
        cx.set_global(Held(details));
    }
}

pub(super) fn note_details(cx: &App) -> Entity<NoteDetails> {
    cx.global::<Held>().0.clone()
}

pub(super) fn look(cx: &mut App) {
    note_details(cx).update(cx, |d, cx| d.look(cx));
}

pub(super) fn look_when_active<T: 'static>(
    window: &mut Window,
    cx: &mut Context<T>,
) -> Subscription {
    cx.observe_window_activation(window, |_, window, cx| {
        if window.is_window_active() {
            look(cx);
        }
    })
}

pub(super) fn follow(change: PathChange, cx: &mut App) {
    note_details(cx).update(cx, |d, cx| d.follow(change, cx));
}
