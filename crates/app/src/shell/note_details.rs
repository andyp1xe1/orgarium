use super::registry::{notebooks_holding, registry, store};
use super::settings::{ConfigChanged, roots, settings};
use gpui::{
    App, AppContext, Context, Entity, EntityId, EventEmitter, Global, Subscription, Task, Window,
};
use notebook::{Entry, PathChange, Progress, Scope};
use runtime::{
    Detail, Details, DetailsChanged, FileNews, FileWatch, IndexChanged, NoteMeta, Notebook,
    NotebooksChanged, StoreEvent,
};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

struct Held(Entity<NoteDetails>);
impl Global for Held {}

pub(super) struct NoteDetails {
    wanted: BTreeSet<PathBuf>,
    details: Arc<Details>,
    watched: HashMap<EntityId, Subscription>,
    scopes: HashMap<PathBuf, Scope>,
    unplaced: HashSet<PathBuf>,
    kept: HashMap<PathBuf, NoteMeta>,
    stale: HashSet<PathBuf>,
    stale_since_asked: HashSet<PathBuf>,
    seen: HashMap<PathBuf, Option<SystemTime>>,
    gone: HashSet<PathBuf>,
    moved: Vec<(PathBuf, PathBuf)>,
    reading: Option<Task<()>>,
    files: Option<(FileWatch, Task<()>)>,
    _events: [Subscription; 3],
}

impl EventEmitter<DetailsChanged> for NoteDetails {}

struct Lookup {
    path: PathBuf,
    scope: bool,
    meta: bool,
}

type Found = (PathBuf, Option<Scope>, Option<Option<NoteMeta>>);

enum Live {
    Read(NoteMeta),
    Waiting(Option<SystemTime>),
    Uncovered,
}

impl NoteDetails {
    fn new(look_at_files: bool, cx: &mut Context<Self>) -> Self {
        let registry = registry(cx).expect("the registry comes before the note details");
        let _events = [
            cx.subscribe(&settings(cx), |d, _, e: &ConfigChanged, cx| {
                d.on_config(e, cx)
            }),
            cx.subscribe(&registry, |d, _, _: &NotebooksChanged, cx| d.settle(cx)),
            cx.subscribe(&store(cx), |d, _, e: &StoreEvent, cx| d.on_store(e, cx)),
        ];
        Self {
            wanted: BTreeSet::new(),
            details: Arc::default(),
            watched: HashMap::new(),
            scopes: HashMap::new(),
            unplaced: HashSet::new(),
            kept: HashMap::new(),
            stale: HashSet::new(),
            stale_since_asked: HashSet::new(),
            seen: HashMap::new(),
            gone: HashSet::new(),
            moved: Vec::new(),
            reading: None,
            files: look_at_files.then(|| Self::files(cx)),
            _events,
        }
    }

    fn files(cx: &mut Context<Self>) -> (FileWatch, Task<()>) {
        let (watch, news) = FileWatch::start(cx.background_executor());
        let hear = cx.spawn(async move |this, cx| {
            while let Ok(news) = news.recv().await {
                if this.update(cx, |d, cx| d.on_files(news, cx)).is_err() {
                    return;
                }
            }
        });
        (watch, hear)
    }

    pub(super) fn details(&self) -> Arc<Details> {
        Arc::clone(&self.details)
    }

    pub(super) fn want(&mut self, wanted: BTreeSet<PathBuf>, cx: &mut Context<Self>) {
        if self.wanted != wanted {
            self.set_wanted(wanted);
            self.settle(cx);
        }
    }

    fn set_wanted(&mut self, wanted: BTreeSet<PathBuf>) {
        if let Some((files, _)) = &self.files {
            files.want(wanted.clone());
        }
        self.wanted = wanted;
    }

    fn look(&self) {
        if let Some((files, _)) = &self.files {
            files.look();
        }
    }

    pub(super) fn on_files(&mut self, news: Vec<FileNews>, cx: &mut Context<Self>) {
        for news in news {
            match news {
                FileNews::There { path, modified } => {
                    self.gone.remove(&path);
                    let known = (self.details.get(&path)).filter(|d| d.read && !d.gone);
                    match known {
                        Some(d) if d.note.modified != modified => self.mark_stale(&path),
                        Some(_) => {}
                        None => _ = self.seen.insert(path, modified),
                    }
                }
                FileNews::Changed(path) => self.mark_stale(&path),
                FileNews::Gone(path) => {
                    self.kept.remove(&path);
                    self.gone.insert(path);
                }
                FileNews::Moved { from, to } => self.follow(PathChange::Moved {
                    from: &from,
                    to: &to,
                }),
            }
        }
        self.settle(cx);
    }

    fn on_config(&mut self, event: &ConfigChanged, cx: &mut Context<Self>) {
        if event.roots_changed() {
            let removed = event.before.notebooks().any(|r| event.root_removed(r));
            let may_differ = |scope: &Scope| match scope {
                Scope::Folder(repo) => event.now.notebooks().any(|r| r.starts_with(repo)),
                Scope::Loose(_) => removed,
            };
            let unplaced = self.scopes.iter().filter(|(_, scope)| may_differ(scope));
            self.unplaced.extend(unplaced.map(|(path, _)| path.clone()));
            self.reading = None;
            self.settle(cx);
        }
    }

    fn on_index(&mut self, event: &IndexChanged, cx: &mut Context<Self>) {
        for path in &event.removed {
            self.mark_stale(path);
        }
        let there = event.added.iter().chain(&event.updated);
        let back = there.filter(|p| self.gone.contains(*p)).count() > 0;
        if back || event.removed.iter().any(|p| self.wanted.contains(p)) {
            self.look();
        }
        self.settle(cx);
    }

    fn on_store(&mut self, event: &StoreEvent, cx: &mut Context<Self>) {
        if let StoreEvent::Saved { path, .. } = event
            && self.wanted.contains(path.as_path())
        {
            self.mark_stale(path.as_path());
            self.look();
            self.settle(cx);
        }
    }

    fn mark_stale(&mut self, path: &Path) {
        if self.wanted.contains(path) {
            self.stale.insert(path.to_path_buf());
            self.stale_since_asked.insert(path.to_path_buf());
        }
    }

    fn follow(&mut self, change: PathChange) {
        let goes = |path: &Path| change.apply(path).is_none_or(|to| to != path);
        let mut moved = Vec::new();
        for (from, detail) in self.details.iter().filter(|(p, _)| goes(p)) {
            if let Some(to) = change.apply(from) {
                let told = (detail.note.title.is_some()).then(|| detail.note.clone());
                moved.push((from.clone(), to, self.kept.get(from).cloned().or(told)));
            }
        }
        let wanted = self.wanted.iter().filter_map(|p| change.apply(p)).collect();
        self.set_wanted(wanted);
        self.scopes.retain(|p, _| !goes(p));
        self.kept.retain(|p, _| !goes(p));
        self.gone.retain(|p| !goes(p));
        for (from, to, note) in moved {
            self.gone.remove(&to);
            self.mark_stale(&to);
            self.kept.extend(note.map(|note| (to.clone(), note)));
            self.moved.push((from, to));
        }
    }

    fn settle(&mut self, cx: &mut Context<Self>) {
        let wanted = &self.wanted;
        self.scopes.retain(|p, _| wanted.contains(p));
        self.kept.retain(|p, _| wanted.contains(p));
        self.seen.retain(|p, _| wanted.contains(p));
        for paths in [&mut self.stale, &mut self.unplaced, &mut self.gone] {
            paths.retain(|p| wanted.contains(p));
        }
        let notebooks = notebooks_holding(self.wanted.iter().map(PathBuf::as_path), cx);
        self.watch(&notebooks, cx);
        let roots = roots(cx);
        let (mut details, mut lookups) = (BTreeMap::new(), Vec::new());
        for path in self.wanted.clone() {
            let listed = notebook::listed_root(&path, &roots);
            let scope = listed
                .map(|root| Scope::Folder(root.to_path_buf()))
                .or_else(|| self.scopes.get(&path).cloned());
            let live = live(&path, scope.as_ref(), &notebooks, cx);
            let uncovered = matches!(live, Live::Uncovered);
            let gone = self.gone.contains(&path);
            let (note, read) = match gone {
                true => (NoteMeta::default(), true),
                false => self.known(&path, live),
            };
            let lookup = Lookup {
                scope: listed.is_none() && (scope.is_none() || self.unplaced.contains(&path)),
                meta: uncovered && !gone && (!read || self.stale.contains(&path)),
                path: path.clone(),
            };
            if lookup.scope || lookup.meta {
                lookups.push(lookup);
            }
            let detail = Detail {
                scope,
                note,
                read,
                gone,
            };
            details.insert(path, detail);
        }
        self.publish(details, cx);
        self.look_up(lookups, roots, cx);
    }

    fn known(&mut self, path: &Path, live: Live) -> (NoteMeta, bool) {
        let modified = match live {
            Live::Read(note) => {
                self.kept.remove(path);
                return (note, true);
            }
            Live::Waiting(modified) => modified,
            Live::Uncovered => None,
        };
        let told = || self.details.get(path).filter(|d| d.note.title.is_some());
        let kept = (self.kept.get(path).cloned()).or_else(|| told().map(|d| d.note.clone()));
        match kept {
            Some(note) => {
                self.kept.insert(path.to_path_buf(), note.clone());
                (note, true)
            }
            None => (
                NoteMeta {
                    modified,
                    ..Default::default()
                },
                false,
            ),
        }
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

    fn look_up(&mut self, lookups: Vec<Lookup>, roots: Vec<PathBuf>, cx: &mut Context<Self>) {
        if lookups.is_empty() || self.reading.is_some() {
            return;
        }
        self.stale_since_asked.clear();
        let read = runtime::spawn_io(cx, move || {
            let read = |l: Lookup| {
                let scope = l.scope.then(|| Scope::for_note(&l.path, &roots));
                let meta = l.meta.then(|| runtime::read_note_meta(&l.path));
                (l.path, scope, meta)
            };
            lookups.into_iter().map(read).collect::<Vec<_>>()
        });
        self.reading = Some(cx.spawn(async move |this, cx| {
            let found = read.await;
            let _ = this.update(cx, |d, cx| d.on_found(found, cx));
        }));
    }

    fn on_found(&mut self, found: Vec<Found>, cx: &mut Context<Self>) {
        self.reading = None;
        for (path, scope, meta) in found {
            if let Some(scope) = scope {
                self.unplaced.remove(&path);
                self.scopes.insert(path.clone(), scope);
            }
            let Some(meta) = meta else {
                continue;
            };
            if !self.stale_since_asked.contains(&path) {
                self.stale.remove(&path);
            }
            match meta {
                Some(meta) => {
                    let seen = self.seen.remove(&path);
                    if seen.is_some_and(|modified| modified != meta.modified) {
                        self.stale.insert(path.clone());
                    }
                    self.kept.insert(path, meta);
                }
                None => {
                    self.look();
                    self.kept.entry(path).or_default();
                }
            }
        }
        self.settle(cx);
    }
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
            Some(Entry::Read(note)) => return Live::Read(note.into()),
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

pub(super) fn init(look_at_files: bool, cx: &mut App) {
    if cx.try_global::<Held>().is_none() {
        let details = cx.new(|cx| NoteDetails::new(look_at_files, cx));
        cx.set_global(Held(details));
    }
}

pub(super) fn note_details(cx: &App) -> Entity<NoteDetails> {
    cx.global::<Held>().0.clone()
}

pub(super) fn look(cx: &App) {
    note_details(cx).read(cx).look();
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
    note_details(cx).update(cx, |d, cx| {
        d.follow(change);
        d.settle(cx);
    });
}
