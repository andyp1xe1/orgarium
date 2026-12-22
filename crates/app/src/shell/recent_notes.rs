use super::registry::{notebooks_holding, registry, store};
use super::settings::{ConfigChanged, names, roots, settings};
use super::shown;
use gpui::{App, AppContext, Context, Entity, EntityId, EventEmitter, Global, Subscription, Task};
use notebook::{Entry, Progress, Scope};
use runtime::{
    CanonicalPath, IndexChanged, Notebook, NotebooksChanged, RecentChanged, RecentEntry,
    RecentMeta, RecentNotes, RecentSnapshot, RecentWriter, StoreEvent,
};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

pub(super) const SHOWN: usize = 12;

struct Held(Entity<Recent>);
impl Global for Held {}

pub(super) struct Recent {
    list: RecentNotes,
    /// None when the list did not read, so a broken file is never written over.
    writer: Option<RecentWriter>,
    snapshot: Arc<RecentSnapshot>,
    watched: HashMap<EntityId, Subscription>,
    scopes: HashMap<PathBuf, Scope>,
    fallback: HashMap<PathBuf, RecentMeta>,
    stale: HashSet<PathBuf>,
    unplaced: HashSet<PathBuf>,
    moved: Vec<(PathBuf, PathBuf)>,
    reading: Option<(Vec<Lookup>, Task<()>)>,
    _events: [Subscription; 3],
}

impl EventEmitter<RecentChanged> for Recent {}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Lookup {
    path: PathBuf,
    scope: bool,
    meta: bool,
}

enum Live {
    Read(RecentMeta),
    Waiting(Option<SystemTime>),
    Uncovered,
}

impl Recent {
    fn new(cx: &mut Context<Self>) -> Self {
        let registry = registry(cx).expect("the registry comes before the recent notes");
        let _events = [
            cx.subscribe(&settings(cx), |r, _, e: &ConfigChanged, cx| {
                r.on_config(e, cx)
            }),
            cx.subscribe(&registry, |r, _, _: &NotebooksChanged, cx| r.settle(cx)),
            cx.subscribe(&store(cx), |r, _, e: &StoreEvent, cx| r.on_store(e, cx)),
        ];
        Self {
            list: RecentNotes::default(),
            writer: None,
            snapshot: Arc::default(),
            watched: HashMap::new(),
            scopes: HashMap::new(),
            fallback: HashMap::new(),
            stale: HashSet::new(),
            unplaced: HashSet::new(),
            moved: Vec::new(),
            reading: None,
            _events,
        }
    }

    pub(super) fn snapshot(&self) -> Arc<RecentSnapshot> {
        Arc::clone(&self.snapshot)
    }

    fn edit(&mut self, edit: impl FnOnce(&mut RecentNotes), cx: &mut Context<Self>) {
        edit(&mut self.list);
        if let Some(writer) = self.writer.as_mut() {
            writer.enqueue(self.list.0.clone(), cx.background_executor());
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
        }
        self.settle(cx);
    }

    fn on_index(&mut self, event: &IndexChanged, cx: &mut Context<Self>) {
        for path in &event.removed {
            self.mark_stale(path);
        }
        self.settle(cx);
    }

    fn mark_stale(&mut self, path: &Path) {
        if self.snapshot.entry(path).is_some() {
            self.stale.insert(path.to_path_buf());
            (self.reading).take_if(|(asked, _)| asked.iter().any(|l| l.path == path));
        }
    }

    fn on_store(&mut self, event: &StoreEvent, cx: &mut Context<Self>) {
        if let StoreEvent::Saved { path, .. } = event {
            self.mark_stale(path.as_path());
            self.settle(cx);
        }
    }

    fn follow(&mut self, change: notebook::PathChange) {
        let moved = |path: &Path| change.apply(path).is_none_or(|to| to != path);
        self.scopes.retain(|path, _| !moved(path));
        for entry in self.snapshot.entries() {
            if let Some(to) = change.apply(&entry.path).filter(|to| *to != entry.path) {
                self.stale.insert(to.clone());
                self.moved.push((entry.path.clone(), to));
            }
        }
        for (path, meta) in std::mem::take(&mut self.fallback) {
            if let Some(to) = change.apply(&path) {
                self.fallback.insert(to, meta);
            }
        }
    }

    fn settle(&mut self, cx: &mut Context<Self>) {
        let shown: Vec<PathBuf> = (self.list.0.iter().take(SHOWN))
            .map(|n| n.path.clone())
            .collect();
        self.scopes.retain(|p, _| shown.contains(p));
        self.fallback.retain(|p, _| shown.contains(p));
        self.stale.retain(|p| shown.contains(p));
        self.unplaced.retain(|p| shown.contains(p));
        let notebooks = notebooks_holding(shown.iter().map(PathBuf::as_path), cx);
        self.watch(&notebooks, cx);
        let (roots, names, home) = (roots(cx), names(cx), notebook::home_dir());
        let (mut entries, mut lookups) = (Vec::new(), Vec::new());
        for (rank, path) in shown.into_iter().enumerate() {
            let listed = notebook::listed_root(&path, &roots);
            let scope = listed
                .map(|root| Scope::Folder(root.to_path_buf()))
                .or_else(|| self.scopes.get(&path).cloned());
            let live = live(&path, scope.as_ref(), &notebooks, cx);
            if matches!(live, Live::Read(_)) {
                self.fallback.remove(&path);
            } else if !self.fallback.contains_key(&path)
                && let Some(told) = self.told(&path)
            {
                self.fallback.insert(path.clone(), told);
            }
            let known = self.fallback.get(&path);
            let lookup = Lookup {
                scope: listed.is_none() && (scope.is_none() || self.unplaced.contains(&path)),
                meta: matches!(live, Live::Uncovered)
                    && (known.is_none() || self.stale.contains(&path)),
                path: path.clone(),
            };
            if lookup.scope || lookup.meta {
                lookups.push(lookup);
            }
            let (meta, read) = match (live, known) {
                (Live::Read(meta), _) => (meta, true),
                (_, Some(meta)) => (meta.clone(), true),
                (Live::Waiting(modified), None) => (
                    RecentMeta {
                        modified,
                        ..Default::default()
                    },
                    false,
                ),
                (Live::Uncovered, None) => (RecentMeta::default(), false),
            };
            let place = |s: &Scope| shown::place(s, &names, home.as_deref());
            entries.push(RecentEntry {
                path,
                rank,
                notebook: scope.as_ref().map(place).unwrap_or_default(),
                scope,
                title: meta.title,
                tags: meta.tags,
                modified: meta.modified,
                read,
            });
        }
        self.publish(entries, cx);
        self.look_up(lookups, roots, cx);
    }

    fn told(&self, path: &Path) -> Option<RecentMeta> {
        let from = self.moved.iter().find(|(_, to)| to == path);
        let entry = self.snapshot.entry(from.map_or(path, |(from, _)| from))?;
        entry.title.is_some().then(|| RecentMeta {
            title: entry.title.clone(),
            tags: entry.tags.clone(),
            modified: entry.modified,
        })
    }

    fn watch(&mut self, notebooks: &[Entity<Notebook>], cx: &mut Context<Self>) {
        (self.watched).retain(|id, _| notebooks.iter().any(|nb| nb.entity_id() == *id));
        for nb in notebooks {
            let listen = || cx.subscribe(nb, |r, _, e: &IndexChanged, cx| r.on_index(e, cx));
            self.watched.entry(nb.entity_id()).or_insert_with(listen);
        }
    }

    fn publish(&mut self, entries: Vec<RecentEntry>, cx: &mut Context<Self>) {
        let next = Arc::new(RecentSnapshot::new(entries));
        let changed = self
            .snapshot
            .changed_to(next, std::mem::take(&mut self.moved));
        if !changed.is_empty() {
            self.snapshot = Arc::clone(&changed.snapshot);
            cx.emit(changed);
        }
    }

    fn look_up(&mut self, lookups: Vec<Lookup>, roots: Vec<PathBuf>, cx: &mut Context<Self>) {
        if lookups.is_empty() {
            self.reading = None;
            return;
        }
        if (self.reading.as_ref()).is_some_and(|(reading, _)| *reading == lookups) {
            return;
        }
        let asked = lookups.clone();
        let read = runtime::spawn_io(cx, move || {
            let read = |l: Lookup| {
                let scope = l.scope.then(|| Scope::for_note(&l.path, &roots));
                let meta = l.meta.then(|| runtime::read_recent_meta(&l.path));
                (l.path, scope, meta)
            };
            lookups.into_iter().map(read).collect::<Vec<_>>()
        });
        let task = cx.spawn(async move |this, cx| {
            let read = read.await;
            let _ = this.update(cx, |r, cx| {
                r.reading = None;
                for (path, scope, meta) in read {
                    if let Some(meta) = meta {
                        r.stale.remove(&path);
                        r.fallback.insert(path.clone(), meta);
                    }
                    if let Some(scope) = scope {
                        r.unplaced.remove(&path);
                        r.scopes.insert(path, scope);
                    }
                }
                r.settle(cx);
            });
        });
        self.reading = Some((asked, task));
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

pub(super) fn init(cx: &mut App) {
    if cx.try_global::<Held>().is_none() {
        let recent = cx.new(Recent::new);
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
        (r.list, r.writer) = recent;
        r.settle(cx);
    });
}

#[cfg(test)]
pub(super) fn set_recent_file_for_test(file: PathBuf, cx: &mut App) {
    set_recent(read_recent_in(file), cx);
}

pub(super) fn recent(cx: &App) -> RecentNotes {
    recent_notes(cx).read(cx).list.clone()
}

pub fn caret_of(path: &CanonicalPath, cx: &App) -> Option<usize> {
    recent_notes(cx).read(cx).list.caret_of(path.as_path())
}

pub(super) fn opened(path: &CanonicalPath, caret: usize, cx: &mut App) {
    edit(cx, |list| list.opened(path.as_path(), caret));
}

pub(super) fn left(path: &CanonicalPath, caret: usize, cx: &mut App) {
    edit(cx, |list| list.left(path.as_path(), caret));
}

pub(super) fn changed(change: notebook::PathChange, cx: &mut App) {
    recent_notes(cx).update(cx, |r, cx| {
        r.follow(change);
        r.edit(|list| list.changed(change), cx);
    });
}

pub(super) fn forget(path: &Path, cx: &mut App) {
    edit(cx, |list| _ = list.remove(path));
}

pub(super) fn flush(cx: &mut App) -> Option<Task<()>> {
    recent_notes(cx).update(cx, |r, cx| {
        let list = r.list.0.clone();
        let writer = r.writer.as_mut()?;
        Some(writer.flush(list, cx.background_executor()))
    })
}

fn edit(cx: &mut App, edit: impl FnOnce(&mut RecentNotes)) {
    recent_notes(cx).update(cx, |r, cx| r.edit(edit, cx));
}
