use notebook::Complete;
use runtime::{Kind, Lands, Links, Move, MovePath, Moving, check_move, check_move_path};
use std::fs;
use std::path::{Path, PathBuf};
use testkit::under;

const REWRITE: Links = Links::Rewrite { home: None };

enum Want {
    NoOp,
    Impossible,
    Clash(&'static str, &'static str, bool),
    Free(&'static str),
    Cross(&'static str, usize, Option<(&'static str, bool)>),
}

struct Case {
    case: &'static str,
    from: &'static str,
    into: Option<&'static str>,
    kind: Kind,
    live: bool,
    want: Want,
}

const CASES: [Case; 13] = [
    Case {
        case: "where it is",
        from: "a.org",
        into: Some(""),
        kind: Kind::Move,
        live: false,
        want: Want::NoOp,
    },
    Case {
        case: "into itself",
        from: "f",
        into: Some("f"),
        kind: Kind::Move,
        live: false,
        want: Want::Impossible,
    },
    Case {
        case: "under itself",
        from: "f",
        into: Some("f/f"),
        kind: Kind::Move,
        live: false,
        want: Want::Impossible,
    },
    Case {
        case: "a name taken",
        from: "f/m.org",
        into: Some(""),
        kind: Kind::Move,
        live: false,
        want: Want::Clash("m.org", "m.org", true),
    },
    Case {
        case: "a name taken in another case",
        from: "f/M.org",
        into: Some(""),
        kind: Kind::Move,
        live: false,
        want: Want::Clash("M.org", "m.org", true),
    },
    Case {
        case: "over its folder",
        from: "f/f",
        into: Some(""),
        kind: Kind::Copy,
        live: false,
        want: Want::Clash("f", "f", false),
    },
    Case {
        case: "a name only the disk knows",
        from: "a.org",
        into: Some("f"),
        kind: Kind::Move,
        live: false,
        want: Want::Free("f/a.org"),
    },
    Case {
        case: "a folder out",
        from: "f",
        into: None,
        kind: Kind::Move,
        live: false,
        want: Want::Cross("f", 4, None),
    },
    Case {
        case: "a folder copied out",
        from: "f",
        into: None,
        kind: Kind::Copy,
        live: false,
        want: Want::Cross("f", 3, None),
    },
    Case {
        case: "a note out",
        from: "a.org",
        into: None,
        kind: Kind::Move,
        live: false,
        want: Want::Cross("a.org", 4, None),
    },
    Case {
        case: "a note no one links",
        from: "lone.org",
        into: None,
        kind: Kind::Move,
        live: false,
        want: Want::Cross("lone.org", 0, None),
    },
    Case {
        case: "as the live index holds it",
        from: "lone.org",
        into: None,
        kind: Kind::Move,
        live: true,
        want: Want::Cross("lone.org", 1, None),
    },
    Case {
        case: "out onto a name taken there",
        from: "m.org",
        into: None,
        kind: Kind::Copy,
        live: false,
        want: Want::Cross("m.org", 0, Some(("m.org", true))),
    },
];

fn notebooks(top: &Path) -> (PathBuf, PathBuf, [Complete; 3]) {
    let (work, other) = (top.join("work"), top.join("other"));
    fs::create_dir_all(under(&work, "f/f")).unwrap();
    fs::create_dir(&other).unwrap();
    let a = ":PROPERTIES:\n:ID: A\n:END:\n[[file:f/n.org]] [[id:N]] [[id:gone]]\n";
    let n = ":PROPERTIES:\n:ID: N\n:END:\n[[file:../a.org]] [[id:a::*H]]\n";
    let notes = [
        ("a.org", a),
        ("f/n.org", n),
        ("f/m.org", "[[file:n.org]] [[id:N]]\n"),
    ];
    for (rel, text) in notes.into_iter().chain([("m.org", ""), ("lone.org", "")]) {
        fs::write(work.join(rel), text).unwrap();
    }
    fs::write(other.join("m.org"), "").unwrap();
    let (index, there) = (Complete::scan(&work), Complete::scan(&other));
    fs::write(under(&work, "f/a.org"), "").unwrap();
    let lone = work.join("lone.org");
    let unsaved = notebook::notes_in(&org_syntax::parse("[[file:a.org]]\n"), &lone);
    let notes = index.notes().iter().filter(|n| n.path != lone).cloned();
    let unsaved = unsaved.into_iter().map(std::sync::Arc::new);
    let live = Complete::from_shared(work.clone(), notes.chain(unsaved).collect());
    (work, other, [index, there, live])
}

#[test]
fn a_move_is_answered_from_the_indexes_alone_and_one_to_another_notebook_counts_the_links_it_breaks()
 {
    let dir = tempfile::tempdir().unwrap();
    let (work, other, [index, there, live]) = notebooks(dir.path());
    let at = |root: &Path, rel: &str| {
        rel.split('/')
            .filter(|c| !c.is_empty())
            .fold(root.to_path_buf(), |p, c| p.join(c))
    };
    for row in CASES {
        let from_index = if row.live { &live } else { &index };
        let (dir, to_index) = match row.into {
            Some(rel) => (at(&work, rel), from_index),
            None => (other.clone(), &there),
        };
        let from = at(&work, row.from);
        let moving = Moving {
            from: &from,
            dir: &dir,
            kind: row.kind,
            from_index,
            to_index,
        };
        let want = match row.want {
            Want::NoOp => Move::NoOp,
            Want::Impossible => Move::Impossible,
            Want::Clash(rel, existing, can_replace) => Move::Clash {
                target: at(&work, rel),
                existing: at(&work, existing),
                can_replace,
            },
            Want::Free(rel) => Move::Ok(at(&work, rel)),
            Want::Cross(rel, breaks, lands) => Move::CrossNotebook {
                target: at(&other, rel),
                breaks,
                lands: match lands {
                    None => Lands::Free,
                    Some((existing, can_replace)) => Lands::Clash {
                        existing: at(&other, existing),
                        can_replace,
                    },
                },
            },
        };
        let path = match &want {
            Move::NoOp => MovePath::NoOp,
            Move::Impossible => MovePath::Impossible,
            Move::Clash { target, .. } | Move::Ok(target) | Move::CrossNotebook { target, .. } => {
                MovePath::To(target.clone())
            }
        };
        assert_eq!(check_move_path(&from, &dir), path, "{}: path", row.case);
        assert_eq!(check_move(moving), want, "{}", row.case);
    }
}

type Put = fn(&std::path::Path) -> std::io::Result<std::path::PathBuf>;

#[test]
fn a_move_or_copy_lands_at_the_name_asked_or_the_first_free_one_never_over_one_taken() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path().to_path_buf();
    for rel in ["a.org", "x.org", "y.org", "b/a.org", "b/x.org"] {
        fs::create_dir_all(d.join(rel).parent().unwrap()).unwrap();
        fs::write(d.join(rel), rel).unwrap();
    }
    let rows: [(&str, Put, Result<&str, std::io::ErrorKind>); 4] = [
        (
            "a copy as a free name",
            |d| Ok(runtime::copy_as(&d.join("a.org"), &under(d, "b/c.org"), &REWRITE)?.to),
            Ok("b/c.org"),
        ),
        (
            "a copy as a name taken",
            |d| Ok(runtime::copy_as(&d.join("a.org"), &under(d, "b/a.org"), &REWRITE)?.to),
            Err(std::io::ErrorKind::AlreadyExists),
        ),
        (
            "a move to the first free name",
            |d| runtime::move_free(&d.join("x.org"), &d.join("b")),
            Ok("b/x 2.org"),
        ),
        (
            "a move as a name taken",
            |d| {
                runtime::rename_no_overwrite(&d.join("y.org"), &under(d, "b/a.org"))
                    .map(|()| under(d, "b/a.org"))
            },
            Err(std::io::ErrorKind::AlreadyExists),
        ),
    ];
    for (case, put, landed) in rows {
        let got = put(&d).map_err(|e| e.kind());
        assert_eq!(got, landed.map(|rel| d.join(rel)), "{case}");
    }
    assert_eq!(
        fs::read_to_string(under(&d, "b/a.org")).unwrap(),
        "b/a.org",
        "never over one taken"
    );
}
