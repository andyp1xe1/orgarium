use notebook::{Entry, Index, Listed, Progress, Scope, notes_in};
use runtime::LiveIndex;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

enum Step {
    Read,
    Unreadable,
    Unfinished,
    LiveEdit,
    Moved(&'static str),
    Removed,
}

struct Case {
    step: Step,
    late_read: bool,
    read: Option<Option<SystemTime>>,
    progress: Progress,
    here: &'static [&'static str],
    handed: &'static [&'static str],
}

const WALKED: Option<SystemTime> = Some(SystemTime::UNIX_EPOCH);

fn unread(snap: &Index) -> Vec<PathBuf> {
    let unread = snap.listed().filter(|e| matches!(e, Entry::Unread(_)));
    unread.map(|e| e.path().to_path_buf()).collect()
}

fn listed(path: &Path) -> Listed {
    Listed {
        path: path.to_path_buf(),
        modified: WALKED,
    }
}

#[test]
fn a_note_listed_but_unread_is_never_taken_for_one_read() {
    let root = PathBuf::from("/nb");
    let a = root.join("a.org");
    let parsed = || notes_in(&org_syntax::parse("#+title: A\n"), &a);
    type Paths = &'static [&'static str];
    let case = |step, late_read, read, here: Paths, handed: Paths| Case {
        step,
        late_read,
        read,
        progress: match here.is_empty() {
            true => Progress::Read,
            false => Progress::CatchingUp,
        },
        here,
        handed,
    };
    let cases = [
        case(Step::Read, false, Some(None), &[], &[]),
        case(Step::Unreadable, false, None, &[], &[]),
        case(Step::Unfinished, false, None, &[], &[]),
        case(Step::LiveEdit, false, Some(WALKED), &[], &[]),
        case(
            Step::Moved("/nb/sub/b.org"),
            true,
            None,
            &["/nb/sub/b.org"],
            &[],
        ),
        case(Step::Moved("/nb/sub/b.txt"), true, None, &[], &[]),
        case(
            Step::Moved("/other/b.org"),
            true,
            None,
            &[],
            &["/other/b.org"],
        ),
        case(Step::Removed, true, None, &[], &[]),
    ];
    let is_note = |p: &Path| p.extension().is_some_and(|e| e == "org");
    for Case {
        step,
        late_read,
        read,
        progress,
        here,
        handed,
    } in cases
    {
        let mut idx = LiveIndex::new(Scope::Folder(root.clone()));
        let scan = idx.next_gen();
        assert!(idx.list(scan, &[listed(&a)]));
        let snap = idx.snapshot();
        assert_eq!(snap.progress(), Progress::Listed);
        assert!(snap.read_so_far().is_empty() && snap.complete().is_none());
        let (mut arrivals, mut reread) = (runtime::Arrivals::default(), Vec::new());
        match step {
            Step::Read => _ = idx.apply_changes(scan, vec![(a.clone(), parsed())], vec![]),
            Step::Unreadable => _ = idx.apply_changes(scan, vec![], vec![a.clone()]),
            Step::Unfinished => {}
            Step::LiveEdit => _ = idx.upsert(a.clone(), parsed()),
            Step::Moved(to) => (_, arrivals, reread) = idx.moved(&a, Path::new(to), is_note),
            Step::Removed => _ = idx.remove_under(&a),
        }
        if late_read {
            idx.apply_changes(scan, vec![(a.clone(), parsed())], vec![]);
        }
        idx.finish_scan(scan, &[a.clone()].into_iter().collect::<HashSet<_>>());
        let snap = idx.snapshot();
        let notes: Vec<_> = (snap.read_so_far().iter())
            .map(|n| (n.path.clone(), n.modified))
            .collect();
        let paths = |ps: &[&str]| ps.iter().map(PathBuf::from).collect::<Vec<_>>();
        assert_eq!(
            notes,
            read.map(|at| (a.clone(), at))
                .into_iter()
                .collect::<Vec<_>>()
        );
        assert_eq!(unread(&snap), paths(here), "unread where it lands");
        assert_eq!(snap.progress(), progress, "never read until it is read");
        assert_eq!(reread, paths(here), "read again where it lands");
        assert_eq!(
            arrivals.files,
            paths(handed),
            "handed to the notebook it lands in"
        );
    }

    let mut idx = LiveIndex::new(Scope::Folder(root.clone()));
    let scan = idx.next_gen();
    idx.list(scan, &[listed(&a)]);
    idx.apply_changes(scan, vec![(a.clone(), parsed())], vec![]);
    idx.finish_scan(scan, &[a.clone()].into_iter().collect());
    let rescan = idx.next_gen();
    let b = root.join("b.org");
    assert!(idx.list(rescan, &[listed(&a), listed(&b)]));
    let snap = idx.snapshot();
    assert_eq!(
        unread(&snap),
        std::slice::from_ref(&b),
        "a note read stays read when listed again"
    );
    assert_eq!(
        snap.progress(),
        Progress::CatchingUp,
        "a rescan's new note waits to be read"
    );
    let files: Vec<_> = snap.listed().map(|e| e.path().to_path_buf()).collect();
    assert_eq!(
        files,
        [a.clone(), b.clone()],
        "every note file, read or not"
    );

    let refresh = idx.next_gen();
    let relisted = idx.next_gen();
    let c = root.join("c.org");
    idx.list(relisted, &[listed(&c)]);
    let parsed_c = notes_in(&org_syntax::parse("#+title: C\n"), &c);
    idx.apply_changes(refresh, vec![(c.clone(), parsed_c)], vec![]);
    let snap = idx.snapshot();
    let read_c = snap.read_so_far().iter().any(|n| n.path == c);
    assert!(
        unread(&snap).contains(&c) && !read_c,
        "a read older than its listing waits for the newer read"
    );

    let mut idx = LiveIndex::new(Scope::Folder(root.clone()));
    let scan = idx.next_gen();
    let opened = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(7);
    idx.upsert_read(a.clone(), parsed(), Some(opened));
    idx.list(scan, &[listed(&a)]);
    idx.apply_changes(scan, vec![(a.clone(), parsed())], vec![]);
    idx.finish_scan(scan, &[a.clone()].into_iter().collect());
    let time = idx
        .snapshot()
        .read_so_far()
        .iter()
        .find(|n| n.path == a)
        .map(|n| n.modified);
    assert_eq!(
        time,
        Some(Some(opened)),
        "a note opened before its scan keeps the time it was read with"
    );
    let older = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(3);
    idx.upsert_read(a.clone(), parsed(), Some(older));
    let time = idx
        .snapshot()
        .read_so_far()
        .iter()
        .find(|n| n.path == a)
        .map(|n| n.modified);
    assert_eq!(
        time,
        Some(Some(opened)),
        "an older read never takes back a newer time"
    );
}

enum Op {
    Begin(u64),
    List(u64, &'static [&'static str]),
    Read(u64, &'static str),
    Finish(u64, &'static [&'static str]),
    Arrive(&'static str),
    Move(&'static str, &'static str),
}

#[test]
fn the_first_scan_ends_once_and_a_rescan_never_takes_back_a_read_notebook() {
    use Op::*;
    use Progress::{CatchingUp, Listed as Found, Read as Done, Walking};
    let root = PathBuf::from("/nb");
    let cases: [(&str, &[(Op, Progress)]); 9] = [
        (
            "empty notebook",
            &[
                (Begin(1), Walking),
                (List(1, &[]), Found),
                (Finish(1, &[]), Done),
            ],
        ),
        (
            "two chunks",
            &[
                (Begin(1), Walking),
                (List(1, &["a", "b"]), Found),
                (Read(1, "a"), Found),
                (Read(1, "b"), Found),
                (Finish(1, &["a", "b"]), Done),
            ],
        ),
        (
            "replaced mid-walk",
            &[
                (Begin(1), Walking),
                (Begin(2), Walking),
                (List(1, &["a"]), Walking),
                (Finish(1, &["a"]), Walking),
                (List(2, &["a"]), Found),
                (Read(2, "a"), Found),
                (Finish(2, &["a"]), Done),
            ],
        ),
        (
            "replaced mid-read",
            &[
                (Begin(1), Walking),
                (List(1, &["a", "b"]), Found),
                (Read(1, "a"), Found),
                (Begin(2), Found),
                (Finish(1, &["a"]), Found),
                (List(2, &["a", "b"]), Found),
                (Read(2, "b"), Found),
                (Finish(2, &["a", "b"]), Done),
            ],
        ),
        (
            "listed out of order",
            &[
                (Begin(3), Walking),
                (List(3, &["a"]), Found),
                (List(1, &["a", "b"]), Found),
                (Finish(1, &["a"]), Found),
                (Read(3, "a"), Found),
                (Finish(3, &["a"]), Done),
            ],
        ),
        (
            "arrived across the end of the scan",
            &[
                (Begin(1), Walking),
                (List(1, &["a"]), Found),
                (Arrive("n"), Found),
                (Read(1, "a"), Found),
                (Finish(1, &["a"]), CatchingUp),
                (Read(9, "n"), Done),
            ],
        ),
        (
            "a rescan of a read notebook",
            &[
                (Begin(1), Walking),
                (List(1, &["a"]), Found),
                (Read(1, "a"), Found),
                (Finish(1, &["a"]), Done),
                (Begin(5), Done),
                (List(5, &["a"]), Done),
                (Read(5, "a"), Done),
                (Finish(5, &["a"]), Done),
                (Begin(6), Done),
                (List(6, &["a", "b"]), CatchingUp),
                (Read(6, "b"), Done),
                (Finish(6, &["a", "b"]), Done),
            ],
        ),
        (
            "an unread note moved",
            &[
                (Begin(1), Walking),
                (List(1, &["a", "b"]), Found),
                (Read(1, "a"), Found),
                (Move("b", "c"), Found),
                (Finish(1, &["a"]), CatchingUp),
                (Read(9, "c"), Done),
            ],
        ),
        (
            "an unread note moved out of the notes",
            &[
                (Begin(1), Walking),
                (List(1, &["a", "b"]), Found),
                (Read(1, "a"), Found),
                (Move("b", "b.txt"), Found),
                (Finish(1, &["a"]), Done),
            ],
        ),
    ];
    let at = |name: &str| match name.contains('.') {
        true => root.join(name),
        false => root.join(format!("{name}.org")),
    };
    let note = |name: &str| notes_in(&org_syntax::parse("#+title: T\n"), &at(name));
    let is_note = |p: &Path| p.extension().is_some_and(|e| e == "org");
    for (case, ops) in cases {
        let mut idx = LiveIndex::new(Scope::Folder(root.clone()));
        while idx.next_gen() < 8 {}
        for (i, (op, progress)) in ops.iter().enumerate() {
            match *op {
                Begin(g) => idx.begin_scan(g),
                List(g, names) => {
                    let found: Vec<_> = names.iter().map(|n| listed(&at(n))).collect();
                    idx.list(g, &found);
                }
                Read(g, name) => _ = idx.apply_changes(g, vec![(at(name), note(name))], vec![]),
                Finish(g, names) => _ = idx.finish_scan(g, &names.iter().map(|n| at(n)).collect()),
                Arrive(name) => _ = idx.list_arrived(&[at(name)]),
                Move(from, to) => _ = idx.moved(&at(from), &at(to), is_note),
            }
            let snap = idx.snapshot();
            assert_eq!(idx.progress(), *progress, "{case}, step {i}");
            assert_eq!(snap.progress(), *progress, "{case}, step {i}");
            assert_eq!(
                snap.complete().is_some(),
                *progress == Done,
                "{case}, step {i}"
            );
        }
    }
}
