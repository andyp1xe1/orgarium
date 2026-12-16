use super::registry::open_notes;
use gpui::{App, AsyncApp, Entity};
use notebook::{Complete, Scope};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

pub(super) type OpenShells = Vec<(PathBuf, Entity<super::Shell>)>;

pub(super) struct RewriteSnapshot {
    open_shells: OpenShells,
    closed: Vec<PathBuf>,
}

impl RewriteSnapshot {
    pub(super) fn after(self, from: &Path, to: &Path) -> (OpenShells, Vec<(PathBuf, PathBuf)>) {
        let pair = |p: PathBuf| {
            let next = notebook::remap_path(&p, from, to).unwrap_or_else(|| p.clone());
            (p, next)
        };
        (
            self.open_shells,
            self.closed.into_iter().map(pair).collect(),
        )
    }
}

pub(super) fn snapshot_for_rewrite(index: &Complete, cx: &App) -> RewriteSnapshot {
    let scope = Scope::Folder(index.root().to_path_buf());
    let open_shells: OpenShells = open_notes(None, cx)
        .into_iter()
        .filter_map(|(_, s)| {
            let p = s.read(cx).path.as_path().to_path_buf();
            scope.holds(&p).then_some((p, s))
        })
        .collect();
    let open_set: HashSet<PathBuf> = open_shells.iter().map(|(p, _)| p.clone()).collect();
    let closed = (index.note_files())
        .filter(|p| !open_set.contains(*p))
        .map(Path::to_path_buf)
        .collect();
    RewriteSnapshot {
        open_shells,
        closed,
    }
}

pub(super) fn rewrite_open_links(
    open_shells: &[(PathBuf, Entity<super::Shell>)],
    from: &Path,
    to: &Path,
    home: Option<&Path>,
    cx: &mut App,
) {
    for (old_path, shell) in open_shells {
        let page = shell.read(cx).page.clone();
        let edits = notebook::rewrite_links_edits(page.read(cx).text(), old_path, from, to, home);
        if !edits.is_empty() {
            page.update(cx, |p, cx| p.apply_edits(&edits, cx));
        }
    }
}

pub(super) async fn rewrite_after_move(
    before: RewriteSnapshot,
    from: &Path,
    to: &Path,
    home: Option<PathBuf>,
    cx: &mut AsyncApp,
) {
    let (open_shells, closed_pairs) = before.after(from, to);
    cx.update(|cx| rewrite_open_links(&open_shells, from, to, home.as_deref(), cx));
    if !closed_pairs.is_empty() {
        let (f, t, h) = (from.to_path_buf(), to.to_path_buf(), home);
        let rewritten = cx
            .update(|cx| {
                runtime::spawn_io(cx, move || {
                    runtime::rewrite_closed_links(closed_pairs, &f, &t, h.as_deref())
                })
            })
            .await;
        if !rewritten.is_empty() {
            let paths = rewritten.into_iter().map(|(p, _)| p).collect();
            super::files::refresh_indexed(paths, cx).await;
        }
    }
}
