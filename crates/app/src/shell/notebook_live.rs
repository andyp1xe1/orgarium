use super::notebook_rows::{
    Item, compare, folders, matches, needs_read, note_row, relative, row_shown,
};
use super::notebook_tree::{Key, NotebookTree};
use gpui::Context;
use notebook::Index;
use runtime::IndexChanged;
use std::cmp::Ordering;
use std::path::{Path, PathBuf};

impl NotebookTree {
    pub(super) fn on_index(&mut self, event: &IndexChanged, cx: &mut Context<Self>) {
        let filter = self.filter.read(cx).value().to_string();
        if self.seeded && !self.known(&event.snapshot, &filter) {
            self.missed = Some(event.snapshot.clone());
            return;
        }
        self.snapshot = event.snapshot.clone();
        if !self.seeded {
            return self.resort(cx);
        }
        let (gone, new) = match self.missed.take() {
            Some(_) => self.since_shown(&filter),
            None => self.changed(event, &filter),
        };
        let tree = self.tree();
        let same = |a: &PathBuf, b: &PathBuf| !tree || a.parent() == b.parent();
        let cmp = order_by(&self.snapshot, &self.folder, self.sort, tree);
        self.order.apply(gone, new, same, cmp);
        self.show(cx);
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
        if let Some(next) = self.missed.take() {
            self.snapshot = next;
        }
        let filter = self.filter.read(cx).value().to_string();
        self.seeded = self.known(&self.snapshot, &filter);
        let keys: Vec<PathBuf> = match self.seeded {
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
        let (view, (key, last_first)) = (self.view, self.sort);
        let (snapshot, under) = (&self.snapshot, self.folder.as_path());
        let item = |p: &PathBuf| {
            Some(Item {
                entry: snapshot.entry(p)?,
                under,
            })
        };
        let kept: Vec<Item> = self.order.keys().iter().filter_map(item).collect();
        let dirs: Vec<String> = match self.seeded && filter.trim().is_empty() {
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
        let shows = (self.reveal.as_ref()).is_some_and(|id| row_shown(view.tree, id, &kept, &dirs));
        let reveal = if shows { self.reveal.take() } else { None };
        self.list.update(cx, |l, cx| {
            match reset {
                true => l.reset_rows(&rows, cx),
                false => l.update_rows(&rows, cx),
            }
            if let Some(at) = at {
                l.sorted(at, last_first, cx);
            }
            if let Some(id) = &reveal {
                l.select(id, cx);
            }
        });
        if let Some(id) = reveal.filter(|_| std::mem::take(&mut self.edit_revealed)) {
            self.edit_later(id, cx);
        }
        if let Some(pick) = self.pick.take_if(|_| self.seeded) {
            self.select(pick, cx);
        }
        cx.notify();
    }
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
