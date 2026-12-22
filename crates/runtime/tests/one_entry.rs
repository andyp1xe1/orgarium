#![allow(clippy::disallowed_types, clippy::disallowed_methods, reason = "tests")]
use gpui::{AppContext, TestAppContext};
use notebook::{Filter, Kind, Listed, Note, Scan, Scope, notes_in};
use notify::event::{Event, EventKind, RemoveKind};
use runtime::test_support::IoPause;
use runtime::test_support::delta::check_delta;
use runtime::{Arrivals, DocumentStore, LiveIndex, Notebook, WATCH_DEBOUNCE, WatchSource};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use testkit::{Rng, cases, under};

fn note(path: &Path) -> Vec<Note> {
    notes_in(&org_syntax::parse("#+title: T\n"), path)
}

fn rules(root: &Path, ignore: &str) -> Filter {
    fs::create_dir_all(root.join(".git")).unwrap();
    fs::write(root.join(".gitignore"), ignore).unwrap();
    Scope::Folder(root.to_path_buf()).scan(|| false).filter
}

fn walk(filter: &Filter, notes: &[&Path], folders: &[&Path], others: &[&Path]) -> Scan {
    let all = |paths: &[&Path]| paths.iter().map(|p| p.to_path_buf()).collect::<Vec<_>>();
    let listed = |path| Listed {
        path,
        modified: None,
    };
    Scan {
        notes: all(notes).into_iter().map(listed).collect(),
        folders: all(folders),
        others: all(others),
        filter: filter.clone(),
    }
}

fn scanned(idx: &mut LiveIndex, scan: Scan) {
    let g = idx.next_gen();
    let files = idx.apply_walk(g, scan);
    let parsed = files.iter().map(|p| (p.clone(), note(p))).collect();
    idx.apply_changes(g, parsed, Vec::new());
    idx.finish_scan(g);
}

fn held(idx: &LiveIndex, path: &Path) -> Option<Kind> {
    let snap = idx.snapshot();
    if snap.folders_so_far().iter().any(|f| f == path) {
        Some(Kind::Folder)
    } else if snap.entry(path).is_some() {
        Some(Kind::Note)
    } else {
        snap.taken(path).then_some(Kind::Other)
    }
}

fn folders(paths: &[&Path]) -> Arrivals {
    Arrivals {
        folders: paths.iter().map(|p| p.to_path_buf()).collect(),
        ..Arrivals::default()
    }
}

#[test]
fn a_path_is_what_its_newest_change_says() {
    let root = PathBuf::from("/nb");
    let (x, inside) = (root.join("x.org"), under(&root, "x.org/in.org"));
    let open = Scope::Folder(root.clone()).filter();
    let mut idx = LiveIndex::new(Scope::Folder(root.clone()));
    scanned(&mut idx, walk(&open, &[], &[], &[]));

    let late = idx.next_gen();
    idx.arrived(&folders(&[&x]));
    idx.apply_changes(late, vec![(x.clone(), note(&x))], vec![]);
    assert_eq!(held(&idx, &x), Some(Kind::Folder), "a late read is refused");

    idx.upsert(inside.clone(), note(&inside));
    idx.upsert(x.clone(), note(&x));
    assert_eq!(held(&idx, &x), Some(Kind::Note));
    assert_eq!(held(&idx, &inside), None, "a note holds nothing under it");

    idx.arrived(&folders(&[&x.join("deep")]));
    assert_eq!(held(&idx, &x), Some(Kind::Folder));
    assert_eq!(held(&idx, &x.join("deep")), Some(Kind::Folder));
}

#[test]
fn a_refused_report_changes_nothing_else() {
    let root = PathBuf::from("/nb");
    let (x, inside) = (root.join("x.org"), under(&root, "x.org/in.org"));
    let open = Scope::Folder(root.clone()).filter();
    let mut idx = LiveIndex::new(Scope::Folder(root));
    scanned(&mut idx, walk(&open, &[&x], &[], &[]));
    let late = idx.next_gen();
    idx.remove_under(&inside);
    assert!(!idx.apply_changes(late, vec![(inside.clone(), note(&inside))], vec![]));
    assert_eq!(held(&idx, &x), Some(Kind::Note));
}

#[test]
fn a_folder_made_again_is_listed_though_a_note_in_it_changed_since() {
    let root = PathBuf::from("/nb");
    let (sub, a, b) = (
        root.join("sub"),
        under(&root, "sub/a.org"),
        under(&root, "sub/b.org"),
    );
    let open = Scope::Folder(root.clone()).filter();
    let mut idx = LiveIndex::new(Scope::Folder(root));
    scanned(&mut idx, walk(&open, &[&a], &[&sub], &[]));
    idx.remove_under(&sub);
    let g = idx.next_gen();
    idx.upsert(a.clone(), note(&a));
    idx.apply_walk(g, walk(&open, &[&a, &b], &[&sub], &[]));
    assert_eq!(held(&idx, &sub), Some(Kind::Folder));
    assert_eq!(held(&idx, &b), Some(Kind::Note));
}

#[test]
fn a_first_walk_gives_way_to_what_changed_since_it_began() {
    let root = PathBuf::from("/nb");
    let (a, b, new) = (root.join("a.org"), root.join("b.org"), root.join("new.org"));
    let (sub, inside) = (root.join("sub"), under(&root, "sub/in.org"));
    let open = Scope::Folder(root.clone()).filter();
    let mut idx = LiveIndex::new(Scope::Folder(root));
    let g = idx.next_gen();
    idx.begin_scan(g);
    idx.upsert(a.clone(), note(&a));
    idx.upsert(new.clone(), note(&new));
    let last = idx.take_delta().snapshot;
    idx.remove_under(&sub);
    idx.apply_walk(g, walk(&open, &[&a, &b, &inside], &[&sub], &[]));
    let change = idx.take_delta();
    check_delta(&last, &change).unwrap();
    assert_eq!(change.added, std::slice::from_ref(&b));
    assert!(change.updated.is_empty(), "what was read stays read");
    assert_eq!(held(&idx, &new), Some(Kind::Note));
    assert_eq!(held(&idx, &sub), None);
    assert_eq!(held(&idx, &inside), None);
}

#[test]
fn a_rescan_that_saw_the_notebook_before_it_vanished_brings_nothing_back() {
    let root = PathBuf::from("/nb");
    let (sub, pic) = (root.join("sub"), under(&root, "sub/pic.png"));
    let open = Scope::Folder(root.clone()).filter();
    let mut idx = LiveIndex::new(Scope::Folder(root.clone()));
    scanned(&mut idx, walk(&open, &[], &[], &[]));
    idx.remove_under(&root.join("gone-before"));
    let g = idx.next_gen();
    idx.remove_under(&root);
    idx.apply_walk(g, walk(&open, &[], &[&sub], &[&pic]));
    assert_eq!((held(&idx, &sub), held(&idx, &pic)), (None, None));
}

#[test]
fn what_a_walk_s_rules_leave_out_displaces_nothing_it_lists() {
    let dir = tempfile::tempdir().unwrap();
    let root = runtime::canonicalize(dir.path()).unwrap();
    let (x, inside) = (root.join("x.org"), under(&root, "x.org/in.org"));
    let filter = rules(&root, "x.org/\n");
    let mut idx = LiveIndex::new(Scope::Folder(root));
    let g = idx.next_gen();
    idx.upsert(inside.clone(), note(&inside));
    idx.apply_walk(g, walk(&filter, &[&x], &[], &[]));
    assert_eq!(held(&idx, &inside), None);
    assert_eq!(held(&idx, &x), Some(Kind::Note));
}

#[test]
fn a_move_replaces_what_was_there_whatever_either_was() {
    let dir = tempfile::tempdir().unwrap();
    let root = runtime::canonicalize(dir.path()).unwrap();
    let (sub, a) = (root.join("sub"), under(&root, "sub/a.org"));
    let (dst, build) = (root.join("dst"), root.join("build"));
    let filter = rules(&root, "build/\n");
    for (to, want) in [(&dst, Some(Kind::Folder)), (&build, None)] {
        let mut idx = LiveIndex::new(Scope::Folder(root.clone()));
        scanned(&mut idx, walk(&filter, &[&a], &[&sub], &[&dst, &build]));
        idx.moved(&sub, to);
        assert_eq!(held(&idx, to), want);
        let note = want.map(|_| Kind::Note);
        assert_eq!(held(&idx, &to.join("a.org")), note);
    }
}

#[test]
fn an_older_walk_or_read_never_undoes_a_newer_one() {
    let dir = tempfile::tempdir().unwrap();
    let root = runtime::canonicalize(dir.path()).unwrap();
    let a = root.join("a.org");
    let (hide, allow) = (rules(&root, "a.org\n"), rules(&root, ""));

    let mut idx = LiveIndex::new(Scope::Folder(root.clone()));
    let older = idx.next_gen();
    scanned(&mut idx, walk(&allow, &[&a], &[], &[]));
    idx.apply_walk(older, walk(&hide, &[], &[], &[]));
    assert_eq!(held(&idx, &a), Some(Kind::Note));

    let read = idx.next_gen();
    let g = idx.next_gen();
    idx.apply_walk(g, walk(&hide, &[], &[], &[]));
    let g = idx.next_gen();
    idx.apply_walk(g, walk(&allow, &[], &[], &[]));
    idx.apply_changes(read, vec![(a.clone(), note(&a))], vec![]);
    assert_eq!(held(&idx, &a), None, "read before the rules hid it");
}

#[gpui::test]
async fn what_vanishes_before_its_walk_lists_stays_gone(cx: &mut TestAppContext) {
    for name in ["a.png", "plain", "v1.2", "x.org"] {
        let dir = tempfile::tempdir().unwrap();
        let root = runtime::canonicalize(dir.path()).unwrap();
        rules(&root, "*\n!*/\n!*.org\n!*.png\n");
        let gone = root.join(name);
        if name == "a.png" {
            fs::write(&gone, "").unwrap();
        } else {
            fs::create_dir(&gone).unwrap();
            fs::write(gone.join("in.png"), "").unwrap();
        }
        let pause = IoPause::after_commit();
        let (tx, rx) = async_channel::unbounded();
        let store = cx.new(|_| DocumentStore::new());
        let scope = Scope::Folder(root.clone());
        let nb = cx.update(|cx| Notebook::open(scope, store, WatchSource::Channel(rx), cx));
        cx.run_until_parked();
        assert!(pause.try_take_started(), "walked, not listed");
        fs::rename(&gone, dir.path().join(".away")).unwrap();
        let event = Event::new(EventKind::Remove(RemoveKind::Any)).add_path(gone);
        tx.try_send(Ok(event)).unwrap();
        cx.executor().advance_clock(WATCH_DEBOUNCE);
        cx.run_until_parked();
        drop(pause);
        cx.run_until_parked();
        let done = nb.read_with(cx, |n, _| n.snapshot()).complete().unwrap();
        let held = (done.folders(), done.others());
        assert_eq!(held, (&[][..], &[][..]), "{name}");
    }
}

const PATHS: [&str; 8] = [
    "x.org",
    "x.org/in.org",
    "x.org/d",
    "x.org/d/p.png",
    "d",
    "d/in.org",
    "d/p.png",
    "b.org",
];

#[test]
fn no_path_is_ever_held_twice_or_under_a_file() {
    let root = PathBuf::from("/nb");
    let open = Scope::Folder(root.clone()).filter();
    for seed in 0..cases(60, 2000) {
        let mut rng = Rng::new(seed as u64 + 11);
        let mut idx = LiveIndex::new(Scope::Folder(root.clone()));
        let (mut last, mut late) = (idx.snapshot(), idx.next_gen());
        for step in 0..60 {
            let path = under(&root, rng.pick(&PATHS));
            match rng.below(8) {
                0 => _ = idx.upsert(path.clone(), note(&path)),
                1 => _ = idx.arrived(&folders(&[&path])),
                2 => {
                    let others = vec![path];
                    _ = idx.arrived(&Arrivals {
                        others,
                        ..Arrivals::default()
                    });
                }
                3 => _ = idx.remove_under(&path),
                4 => _ = idx.moved(&path, &under(&root, rng.pick(&PATHS))),
                5 => _ = idx.apply_changes(late, vec![(path.clone(), note(&path))], vec![]),
                6 => late = idx.next_gen(),
                _ => {
                    let inside = path.join("in.org");
                    let above: Vec<&Path> = path.ancestors().take_while(|d| *d != root).collect();
                    let scan = walk(&open, &[&inside], &above, &[]);
                    let g = if rng.one_in(2) { late } else { idx.next_gen() };
                    idx.apply_walk(g, scan);
                    idx.finish_scan(g);
                }
            }
            let change = idx.take_delta();
            check_delta(&last, &change).unwrap_or_else(|e| panic!("seed={seed} step={step}: {e}"));
            last = change.snapshot;
            let all: Vec<PathBuf> = PATHS.iter().map(|p| under(&root, p)).collect();
            for p in all.iter().filter(|p| held(&idx, p).is_some()) {
                let parent = p.ancestors().skip(1).take_while(|d| *d != root);
                let mut files = parent.filter(|d| held(&idx, d).is_some_and(|k| k != Kind::Folder));
                assert_eq!(files.next(), None, "seed={seed} step={step}: over {p:?}");
            }
            let notes: BTreeSet<_> = last.listed().map(|e| e.path().to_path_buf()).collect();
            let twice = last.folders_so_far().iter().find(|f| notes.contains(*f));
            assert_eq!(twice, None, "seed={seed} step={step}");
        }
    }
}
