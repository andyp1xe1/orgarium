use super::notebook_commands::{NEW_NOTE_ID, Row};
use super::notebook_rows::{Item, compare, folders, matches, needs_read, note_row, relative};
use super::notebook_tree::{Key, NotebookEvent, NotebookTree};
use gpui::{App, Context, SharedString};
use notebook::{Entry, Index};
use runtime::{IndexChanged, Notebook};
use std::cmp::Ordering;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use ui_kit::Remap;

pub(super) struct Hold {
    pub snapshot: Arc<Index>,
    pub moves: Vec<(PathBuf, PathBuf)>,
}

impl NotebookTree {
    pub(super) fn on_index(&mut self, event: &IndexChanged, cx: &mut Context<Self>) {
        let filter = self.filter.read(cx).value().to_string();
        let shown = self.known(&self.snapshot, &filter);
        self.follow_drafts(&event.moved, cx);
        if shown && self.should_hold(&event.snapshot, &event.moved, &filter) {
            let hold = self.hold.get_or_insert_with(|| Hold {
                snapshot: event.snapshot.clone(),
                moves: Vec::new(),
            });
            hold.snapshot = event.snapshot.clone();
            hold.moves.extend(event.moved.iter().cloned());
            return;
        }
        let hold = self.hold.take();
        if let Some(hold) = &hold {
            self.apply_moves(&hold.moves, cx);
        }
        self.apply_moves(&event.moved, cx);
        self.snapshot = event.snapshot.clone();
        if !shown {
            if self.known(&self.snapshot, &filter) {
                self.seed(cx);
            }
            return;
        }
        let (gone, new) = match hold.is_some() || !event.moved.is_empty() {
            true => self.since_shown(&filter),
            false => self.changed(event, &filter),
        };
        let tree = self.tree();
        let same = |a: &PathBuf, b: &PathBuf| !tree || a.parent() == b.parent();
        let cmp = order_by(&self.snapshot, &self.folder, self.sort, tree);
        self.order.apply(gone, new, same, cmp);
        self.show(cx);
    }

    fn should_hold(&self, next: &Index, moves: &[(PathBuf, PathBuf)], filter: &str) -> bool {
        if !self.known(next, filter) {
            return true;
        }
        let held = self.hold.as_ref().map_or(&[][..], |h| &h.moves);
        self.order.keys().iter().any(|p| {
            if !matches!(self.snapshot.entry(p), Some(Entry::Read(_))) {
                return false;
            }
            let at = follow_moves(&follow_moves(p, held), moves);
            matches!(next.entry(&at), Some(Entry::Unread(_)))
        })
    }

    fn follow_drafts(&mut self, moves: &[(PathBuf, PathBuf)], cx: &mut Context<Self>) {
        let mut dropped = false;
        for (from, to) in moves {
            if let Some(dir) = self.pending_new_note.take() {
                let nb = self.notebook().read(cx);
                self.pending_new_note = match notebook::remap_path(&dir, from, to) {
                    Some(next) if listed_dir(&self.folder, nb, &next) => Some(next),
                    Some(_) => {
                        dropped = true;
                        None
                    }
                    None => Some(dir),
                };
            }
            if let Some(dir) = self.pending_new_folder.take() {
                self.pending_new_folder = Some(notebook::remap_path(&dir, from, to).unwrap_or(dir));
            }
            if let Some((dir, task)) = self.creating_folder.take() {
                let nb = self.notebook().read(cx);
                self.creating_folder = match notebook::remap_path(&dir, from, to) {
                    Some(next) if listed_dir(&self.folder, nb, &next) => Some((next, task)),
                    Some(_) => None,
                    None => Some((dir, task)),
                };
            }
        }
        if dropped {
            self.list.update(cx, |l, cx| {
                l.remap(
                    |id, _| match id == NEW_NOTE_ID {
                        true => Remap::Gone,
                        false => Remap::Keep,
                    },
                    cx,
                )
            });
            cx.emit(NotebookEvent::Unnamed);
        }
    }

    fn apply_moves(&mut self, moves: &[(PathBuf, PathBuf)], cx: &mut Context<Self>) {
        for (from, to) in moves {
            self.apply_move(from, to, cx);
        }
    }

    fn apply_move(&mut self, from: &Path, to: &Path, cx: &mut Context<Self>) {
        let nb = self.notebook().clone();
        let folder = self.folder.clone();
        let kept_note = |p: &Path, cx: &App| listed_note(&folder, nb.read(cx), p);
        let kept_dir = |p: &Path, cx: &App| listed_dir(&folder, nb.read(cx), p);
        if let Some(cur) = self.current.take() {
            self.current = match notebook::remap_path(&cur, from, to) {
                Some(next) if kept_note(&next, cx) => Some(next),
                Some(_) => None,
                None => Some(cur),
            };
        }
        self.order
            .rekey_with(|k| notebook::remap_path(k, from, to).filter(|p| kept_note(p, cx)));
        let map_id = |id: &str, cx: &App| -> Remap {
            match Row::from_id(&folder, id) {
                Some(Row::Note(p)) => match notebook::remap_path(&p, from, to) {
                    Some(next) if kept_note(&next, cx) => Remap::To(Row::Note(next).to_id(&folder)),
                    Some(_) => Remap::Gone,
                    None => Remap::Keep,
                },
                Some(Row::Folder(p)) => match notebook::remap_path(&p, from, to) {
                    Some(next) if kept_dir(&next, cx) => {
                        Remap::To(Row::Folder(next).to_id(&folder))
                    }
                    Some(_) => Remap::Gone,
                    None => Remap::Keep,
                },
                None => Remap::Keep,
            }
        };
        let follow_id = |id: SharedString| match map_id(&id, cx) {
            Remap::Keep => Some(id),
            Remap::To(next) => Some(next),
            Remap::Gone => None,
        };
        let pick = self.pick.take().and_then(follow_id);
        self.list.update(cx, |l, cx| l.remap(map_id, cx));
        self.pick = pick;
    }

    fn changed(&self, event: &IndexChanged, filter: &str) -> (Vec<PathBuf>, Vec<PathBuf>) {
        let under = |p: &&PathBuf| p.starts_with(&self.folder);
        let mut gone: Vec<PathBuf> = event.removed.iter().filter(under).cloned().collect();
        let mut new = Vec::new();
        for path in event.added.iter().chain(&event.updated).filter(under) {
            match (self.order.contains(path), self.fits(path, filter)) {
                (true, false) => gone.push(path.clone()),
                (false, true) => new.push(path.clone()),
                _ => {}
            }
        }
        (gone, new)
    }

    fn since_shown(&self, filter: &str) -> (Vec<PathBuf>, Vec<PathBuf>) {
        let shows = |p: &PathBuf| p.starts_with(&self.folder) && self.fits(p, filter);
        let gone = (self.order.keys().iter())
            .filter(|p| !shows(p))
            .cloned()
            .collect();
        let new = (self.snapshot.listed())
            .map(|e| e.path().to_path_buf())
            .filter(|p| !self.order.contains(p) && shows(p))
            .collect();
        (gone, new)
    }

    pub(super) fn resort(&mut self, cx: &mut Context<Self>) {
        self.cancel_pending();
        self.seed(cx);
    }

    pub(super) fn seed(&mut self, cx: &mut Context<Self>) {
        if let Some(hold) = self.hold.take() {
            self.apply_moves(&hold.moves, cx);
            self.snapshot = hold.snapshot;
        }
        let filter = self.filter.read(cx).value().to_string();
        let known = self.known(&self.snapshot, &filter);
        let keys: Vec<PathBuf> = match known {
            true => (self.snapshot.listed())
                .map(|e| e.path().to_path_buf())
                .filter(|p| p.starts_with(&self.folder) && self.fits(p, &filter))
                .collect(),
            false => Vec::new(),
        };
        let cmp = order_by(&self.snapshot, &self.folder, self.sort, self.tree());
        self.order.reset(keys, cmp);
        self.draw(true, cx);
    }

    pub(super) fn show(&mut self, cx: &mut Context<Self>) {
        self.draw(false, cx);
    }

    fn fits(&self, path: &Path, filter: &str) -> bool {
        let Some(entry) = self.snapshot.entry(path) else {
            return false;
        };
        let item = Item {
            entry,
            under: &self.folder,
        };
        let needs = needs_read(self.sort.0, self.tree(), filter);
        (item.read() || !needs) && matches(&item, filter)
    }

    fn draw(&mut self, reset: bool, cx: &mut Context<Self>) {
        let filter = self.filter.read(cx).value().to_string();
        let known = self.known(&self.snapshot, &filter);
        let (view, (key, last_first)) = (self.view, self.sort);
        let (snapshot, under) = (&self.snapshot, self.folder.as_path());
        let item = |p: &PathBuf| {
            Some(Item {
                entry: snapshot.entry(p)?,
                under,
            })
        };
        let kept: Vec<Item> = self.order.keys().iter().filter_map(item).collect();
        let dirs: Vec<String> = match known && filter.trim().is_empty() {
            true => (snapshot.folders_so_far().iter())
                .filter(|f| f.starts_with(under))
                .map(|f| relative(under, f))
                .collect(),
            false => Vec::new(),
        };
        let now = chrono::Local::now();
        let row = |n: &Item| note_row(n, view, now);
        let draft = self.draft_row(view);
        let rows = match view.tree {
            true => folders(
                &kept,
                &dirs,
                draft.as_ref().map(|(f, r)| (f.as_str(), r.clone())),
                &row,
            ),
            false => (draft.into_iter().map(|(_, r)| r))
                .chain(kept.iter().map(row))
                .collect(),
        };
        let at = view.keys().iter().position(|k| *k == key);
        let waiting = self.pick.as_ref().is_some_and(|id| {
            matches!(
                self.row(id),
                Some(Row::Note(p)) if matches!(self.snapshot.entry(&p), Some(Entry::Unread(_)))
            )
        });
        let pick = self.pick.take_if(|_| known);
        let mut restore = None;
        self.list.update(cx, |l, cx| {
            match reset {
                true => l.reset_rows(&rows, cx),
                false => l.update_rows(&rows, cx),
            }
            if let Some(at) = at {
                l.sorted(at, last_first, cx);
            }
            if let Some(id) = pick
                && l.selected(cx).is_none()
                && !l.select(&id, cx)
                && waiting
            {
                restore = Some(id);
            }
        });
        if restore.is_some() {
            self.pick = restore;
        }
        cx.notify();
    }
}

fn listed_note(folder: &Path, nb: &Notebook, path: &Path) -> bool {
    path.starts_with(folder) && nb.covers(path) != Some(false)
}

fn listed_dir(folder: &Path, nb: &Notebook, path: &Path) -> bool {
    path.starts_with(folder) && (path == folder || nb.covers(&path.join("_.org")) != Some(false))
}

fn follow_moves(path: &Path, moves: &[(PathBuf, PathBuf)]) -> PathBuf {
    moves.iter().fold(path.to_path_buf(), |p, (from, to)| {
        notebook::remap_path(&p, from, to).unwrap_or(p)
    })
}

fn order_by<'a>(
    snapshot: &'a Index,
    under: &'a Path,
    (key, last_first): (Key, bool),
    tree: bool,
) -> impl FnMut(&PathBuf, &PathBuf) -> Ordering + 'a {
    move |a, b| {
        let item = |p: &PathBuf| {
            Some(Item {
                entry: snapshot.entry(p)?,
                under,
            })
        };
        let order = match (item(a), item(b)) {
            (Some(a), Some(b)) => compare(key, tree, &a, &b),
            _ => a.cmp(b),
        };
        if last_first { order.reverse() } else { order }
    }
}
