use notebook::{Complete, Link};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Move {
    NoOp,
    Impossible,
    Clash {
        target: PathBuf,
        existing: PathBuf,
        can_replace: bool,
    },
    CrossNotebook {
        target: PathBuf,
        breaks: usize,
        lands: Lands,
    },
    Ok(PathBuf),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Lands {
    Free,
    Clash {
        existing: PathBuf,
        can_replace: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Move,
    Copy,
}

#[derive(Clone, Copy)]
pub struct Moving<'a> {
    pub from: &'a Path,
    pub dir: &'a Path,
    pub kind: Kind,
    pub from_index: &'a Complete,
    pub to_index: &'a Complete,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MovePath {
    NoOp,
    Impossible,
    To(PathBuf),
}

pub fn check_move_path(from: &Path, dir: &Path) -> MovePath {
    let Some(name) = from.file_name().filter(|_| !dir.starts_with(from)) else {
        return MovePath::Impossible;
    };
    match dir.join(name) {
        target if target == from => MovePath::NoOp,
        target => MovePath::To(target),
    }
}

pub fn check_move(m: Moving) -> Move {
    let target = match check_move_path(m.from, m.dir) {
        MovePath::Impossible => return Move::Impossible,
        MovePath::NoOp => return Move::NoOp,
        MovePath::To(target) => target,
    };
    let lands = lands(m.from, &target, m.to_index);
    if m.from_index.root() != m.to_index.root() {
        let breaks = breaks(&m);
        return Move::CrossNotebook {
            target,
            breaks,
            lands,
        };
    }
    match lands {
        Lands::Free => Move::Ok(target),
        Lands::Clash {
            existing,
            can_replace,
        } => Move::Clash {
            target,
            existing,
            can_replace,
        },
    }
}

fn clash_in(index: &Complete, target: &Path) -> Option<PathBuf> {
    let extra = index
        .folders()
        .iter()
        .chain(index.others())
        .map(PathBuf::as_path);
    index
        .note_files()
        .chain(extra)
        .find(|p| notebook::same_name(p, target))
        .map(Path::to_path_buf)
}

fn lands(from: &Path, target: &Path, to_index: &Complete) -> Lands {
    let existing = clash_in(to_index, target);
    let inside =
        from.starts_with(target) || existing.as_deref().is_some_and(|e| from.starts_with(e));
    match (inside, existing) {
        (true, existing) => Lands::Clash {
            existing: existing.unwrap_or_else(|| target.to_path_buf()),
            can_replace: false,
        },
        (false, Some(existing)) => Lands::Clash {
            existing,
            can_replace: true,
        },
        (false, None) => Lands::Free,
    }
}

fn breaks(m: &Moving) -> usize {
    let inside = |p: &Path| p.starts_with(m.from);
    let moving = m.from_index.notes_under(m.from);
    let leaves = |link: &&Link| match link {
        Link::File {
            path,
            relative: true,
        } => !inside(path),
        Link::File { path, .. } => m.kind == Kind::Move && inside(path),
        Link::Id(id) => m
            .from_index
            .lookup_id(id)
            .is_some_and(|to| !inside(to) || m.kind == Kind::Copy),
    };
    let leaving = moving.iter().flat_map(|n| &n.links).filter(leaves).count();
    if m.kind == Kind::Copy {
        return leaving;
    }
    let by_path = m.from_index.links_into(m.from);
    let ids = moving.iter().filter_map(|n| n.id.as_deref());
    let by_id = ids.flat_map(|id| m.from_index.links_to_id(id));
    let arriving = by_path.chain(by_id).filter(|n| !inside(&n.path)).count();
    leaving + arriving
}
