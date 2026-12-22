#![allow(clippy::disallowed_types, clippy::disallowed_methods, reason = "tests")]
use gpui::{AppContext, Entity, TestAppContext};
use notebook::{Index, Listed, Note, Progress, Scope, notes_in};
use runtime::test_support::delta::check_delta;
use runtime::test_support::walked;
use runtime::{
    Arrivals, DocumentStore, IndexChanged, LiveIndex, Notebook, WatchEvent, WatchSource,
};
use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};
use testkit::under;
use testkit::{Rng, cases};

const NAMES: [&str; 5] = ["a.org", "b.org", "c.org", "d.org", "e.org"];
const DIRS: [&str; 3] = ["", "sub", "sub2"];

fn parsed(path: &Path, title: &str, heading: bool) -> Vec<Note> {
    let head = if heading {
        "* H\n:PROPERTIES:\n:ID: h\n:END:\n"
    } else {
        ""
    };
    notes_in(
        &org_syntax::parse(&format!("#+title: {title}\n{head}")),
        path,
    )
}

struct Scan {
    at: u64,
    listed: Vec<PathBuf>,
    gone: Vec<PathBuf>,
}

fn pick_file(rng: &mut Rng, root: &Path) -> PathBuf {
    root.join(rng.pick(&DIRS)).join(rng.pick(&NAMES))
}

fn scan_step(idx: &mut LiveIndex, scan: &mut Option<Scan>, rng: &mut Rng, root: &Path) -> bool {
    let Some(s) = scan else {
        let at = idx.next_gen();
        idx.begin_scan(at);
        let listed: BTreeSet<PathBuf> = (0..rng.below(6)).map(|_| pick_file(rng, root)).collect();
        let modified = SystemTime::UNIX_EPOCH + Duration::from_secs(rng.below(3) as u64);
        let entries: Vec<Listed> = (listed.iter())
            .map(|p| Listed {
                path: p.clone(),
                modified: Some(modified),
            })
            .collect();
        idx.apply_walk(at, walked(root, &entries));
        let (listed, gone) = (listed.into_iter().collect(), Vec::new());
        *scan = Some(Scan { at, listed, gone });
        return true;
    };
    if s.listed.is_empty() || rng.one_in(4) {
        let seen: HashSet<PathBuf> = s
            .listed
            .iter()
            .filter(|p| !s.gone.contains(p))
            .cloned()
            .collect();
        let changed = idx.finish_scan(s.at, &seen);
        *scan = None;
        return changed;
    }
    let path = s.listed[rng.below(s.listed.len())].clone();
    match rng.one_in(5) {
        true => {
            s.gone.push(path.clone());
            idx.apply_changes(s.at, Vec::new(), vec![path])
        }
        false => {
            let notes = parsed(&path, &format!("Scan {}", rng.below(3)), rng.one_in(3));
            idx.apply_changes(s.at, vec![(path, notes)], Vec::new())
        }
    }
}

fn mutate(idx: &mut LiveIndex, scan: &mut Option<Scan>, rng: &mut Rng, root: &Path) -> bool {
    match rng.below(8) {
        0 | 1 => {
            let path = pick_file(rng, root);
            let notes = parsed(&path, &format!("T{}", rng.below(3)), rng.one_in(3));
            idx.upsert(path, notes)
        }
        2 => idx.remove(pick_file(rng, root)),
        3 => {
            let files = vec![pick_file(rng, root)];
            let arrivals = Arrivals {
                files,
                ..Default::default()
            };
            idx.arrived(&arrivals).0
        }
        4 => {
            let (from, to) = match rng.one_in(2) {
                true => (pick_file(rng, root), pick_file(rng, root)),
                false => (
                    root.join(rng.pick(&DIRS[1..])),
                    root.join(rng.pick(&DIRS[1..])),
                ),
            };
            idx.moved(&from, &to).0
        }
        5 => idx.remove_under(&root.join(rng.pick(&DIRS[1..]))),
        6 => match rng.below(4) {
            0 | 1 => {
                let folders = vec![root.join(rng.pick(&DIRS[1..]))];
                let arrivals = Arrivals {
                    folders,
                    ..Default::default()
                };
                idx.arrived(&arrivals).0
            }
            2 => {
                let others = vec![root.join("pic.png")];
                let arrivals = Arrivals {
                    others,
                    ..Default::default()
                };
                idx.arrived(&arrivals).0
            }
            _ => idx.remove_under(&root.join("pic.png")),
        },
        _ => scan_step(idx, scan, rng, root),
    }
}

#[test]
fn a_drained_change_turns_the_last_snapshot_into_the_next_after_any_burst() {
    let root = PathBuf::from("/nb");
    for seed in 0..cases(40, 1000) {
        let mut rng = Rng::new(seed as u64 + 7);
        let mut idx = LiveIndex::new(Scope::Folder(root.clone()));
        let mut last: Arc<Index> = idx.snapshot();
        let (mut scan, mut said_changed) = (None, false);
        for step in 0..60 {
            said_changed |= mutate(&mut idx, &mut scan, &mut rng, &root);
            if step < 59 && rng.one_in(3) {
                let change = idx.take_delta();
                if let Err(e) = check_delta(&last, &change) {
                    panic!("seed={seed} step={step}: {e}");
                }
                let quiet = !said_changed;
                assert!(
                    !quiet || change.is_empty(),
                    "seed={seed} step={step}: a change no write reported"
                );
                (last, said_changed) = (change.snapshot, false);
            }
        }
        let change = idx.take_delta();
        check_delta(&last, &change).unwrap_or_else(|e| panic!("seed={seed} last: {e}"));
        let again = idx.take_delta();
        assert!(
            again.is_empty(),
            "seed={seed}: a drain leaves nothing behind"
        );
    }
}

type Log = Arc<Mutex<Vec<IndexChanged>>>;

fn open(root: &Path, cx: &mut TestAppContext) -> (Entity<Notebook>, Log, gpui::Subscription) {
    let store = cx.new(|_| DocumentStore::new());
    let (_tx, rx) = async_channel::unbounded();
    let scope = Scope::Folder(root.to_path_buf());
    let nb = cx.update(|cx| Notebook::open(scope, store, WatchSource::Channel(rx), cx));
    nb.update(cx, |n, _| n.set_batch_size(2));
    let log: Log = Arc::default();
    let (seen, last) = (
        Arc::clone(&log),
        Mutex::new(nb.read_with(cx, |n, _| n.snapshot())),
    );
    let sub = cx.update(|cx| {
        cx.subscribe(&nb, move |_, e: &IndexChanged, _| {
            let mut last = last.lock().unwrap();
            check_delta(&last, e).unwrap();
            *last = Arc::clone(&e.snapshot);
            seen.lock().unwrap().push(e.clone());
        })
    });
    (nb, log, sub)
}

fn keys(log: &Log, pick: fn(&IndexChanged) -> &Vec<PathBuf>) -> BTreeSet<PathBuf> {
    let log = log.lock().unwrap();
    log.iter().flat_map(|e| pick(e).iter().cloned()).collect()
}

fn set<const N: usize>(paths: [&PathBuf; N]) -> BTreeSet<PathBuf> {
    paths.into_iter().cloned().collect()
}

#[gpui::test]
async fn the_walk_adds_listed_notes_and_the_reads_update_them(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let root = runtime::canonicalize(dir.path()).unwrap();
    let [a, b, bad, c] = ["a.org", "b.org", "bad.org", "c.org"].map(|n| root.join(n));
    for p in [&a, &b, &c] {
        fs::write(p, "#+title: T\n").unwrap();
    }
    fs::write(&bad, [0xff, 0xfe]).unwrap();
    let (_nb, log, _sub) = open(&root, cx);
    cx.run_until_parked();

    let events = log.lock().unwrap().clone();
    let first = &events[0];
    assert_eq!(
        first.added,
        vec![a.clone(), b.clone(), bad.clone(), c.clone()]
    );
    assert!(first.removed.is_empty() && first.updated.is_empty());
    assert_eq!(keys(&log, |e| &e.updated), set([&a, &b, &c]));
    assert_eq!(keys(&log, |e| &e.removed), set([&bad]));
    let last = events.last().unwrap();
    assert!(
        last.is_empty() && last.snapshot.complete().is_some(),
        "read: {:?} +{:?} -{:?} ~{:?}",
        last.snapshot.progress(),
        last.added,
        last.removed,
        last.updated
    );
}

#[gpui::test]
async fn a_rescan_of_a_read_notebook_names_only_what_changed(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let root = runtime::canonicalize(dir.path()).unwrap();
    let [a, b, c, d] = ["a.org", "b.org", "c.org", "d.org"].map(|n| root.join(n));
    for p in [&a, &b, &c] {
        fs::write(p, "#+title: T\n").unwrap();
    }
    let (nb, log, _sub) = open(&root, cx);
    cx.run_until_parked();
    log.lock().unwrap().clear();

    fs::remove_file(&a).unwrap();
    fs::write(&c, "#+title: Changed\n").unwrap();
    fs::write(&d, "#+title: New\n").unwrap();
    nb.update(cx, |n, cx| n.dispatch_watch_event(&WatchEvent::Rescan, cx));
    cx.run_until_parked();

    assert_eq!(keys(&log, |e| &e.removed), set([&a]));
    assert_eq!(keys(&log, |e| &e.added), set([&d]));
    assert_eq!(
        keys(&log, |e| &e.updated),
        set([&c, &d]),
        "d read after listed"
    );
    assert!(nb.read_with(cx, |n, _| n.snapshot().complete().is_some()));
}

#[gpui::test]
async fn a_note_arriving_in_a_read_notebook_is_added_then_updated_once_read(
    cx: &mut TestAppContext,
) {
    let dir = tempfile::tempdir().unwrap();
    let root = runtime::canonicalize(dir.path()).unwrap();
    let (nb, log, _sub) = open(&root, cx);
    cx.run_until_parked();
    log.lock().unwrap().clear();

    let (new, bad) = (root.join("new.org"), root.join("bad.org"));
    fs::write(&new, "#+title: New\n").unwrap();
    fs::write(&bad, [0xff, 0xfe]).unwrap();
    let arrivals = Arrivals {
        files: vec![bad.clone(), new.clone()],
        ..Default::default()
    };
    nb.update(cx, |n, cx| n.record_arrived(&arrivals, cx));
    cx.run_until_parked();

    let events = log.lock().unwrap().clone();
    assert_eq!(events[0].added, vec![bad.clone(), new.clone()]);
    assert_eq!(events[0].snapshot.progress(), Progress::CatchingUp);
    assert_eq!(keys(&log, |e| &e.updated), set([&new]));
    assert_eq!(keys(&log, |e| &e.removed), set([&bad]));
    assert_eq!(events.last().unwrap().snapshot.progress(), Progress::Read);
}

#[gpui::test]
async fn a_move_removes_the_old_paths_and_adds_the_new(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let root = runtime::canonicalize(dir.path()).unwrap();
    let (sub, sub2) = (root.join("sub"), root.join("sub2"));
    fs::create_dir(&sub).unwrap();
    let [a, x, y] = [root.join("a.org"), sub.join("x.org"), sub.join("y.org")];
    for p in [&a, &x, &y] {
        fs::write(p, "#+title: T\n").unwrap();
    }
    let empty = root.join("empty");
    fs::create_dir(&empty).unwrap();
    let (nb, log, _sub) = open(&root, cx);
    cx.run_until_parked();

    let other = tempfile::tempdir().unwrap();
    let outside = runtime::canonicalize(other.path()).unwrap();
    let hidden = root.join(".hidden");
    fs::create_dir(&hidden).unwrap();
    let moves = [
        (
            a.clone(),
            root.join("b.org"),
            vec![a.clone()],
            vec![root.join("b.org")],
        ),
        (
            sub.clone(),
            sub2.clone(),
            vec![x, y],
            vec![sub2.join("x.org"), sub2.join("y.org")],
        ),
        (empty.clone(), root.join("empty2"), vec![], vec![]),
        (root.join("empty2"), hidden.join("empty2"), vec![], vec![]),
        (
            root.join("b.org"),
            outside.join("b.org"),
            vec![root.join("b.org")],
            vec![],
        ),
    ];
    for (from, to, removed, added) in moves {
        log.lock().unwrap().clear();
        fs::rename(&from, &to).unwrap();
        nb.update(cx, |n, cx| n.record_moved(&from, &to, cx));
        cx.run_until_parked();
        let events = log.lock().unwrap().clone();
        assert_eq!(events.len(), 1, "{from:?}: one change");
        assert_eq!((&events[0].removed, &events[0].added), (&removed, &added));
        assert_eq!(events[0].moved, [(from, to)]);
        assert!(events[0].updated.is_empty());
    }
    let folders = nb.read_with(cx, |n, _| n.snapshot().folders_so_far().to_vec());
    assert!(!folders.contains(&hidden.join("empty2")));
}

#[gpui::test]
async fn a_folder_or_other_file_alone_changes_no_note(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let root = runtime::canonicalize(dir.path()).unwrap();
    let (nb, log, _sub) = open(&root, cx);
    cx.run_until_parked();
    log.lock().unwrap().clear();

    let (folder, pic) = (root.join("new"), root.join("pic.png"));
    fs::create_dir(&folder).unwrap();
    fs::write(&pic, "png").unwrap();
    for arrivals in [
        Arrivals {
            folders: vec![folder.clone()],
            ..Default::default()
        },
        Arrivals {
            others: vec![pic.clone()],
            ..Default::default()
        },
    ] {
        nb.update(cx, |n, cx| n.record_arrived(&arrivals, cx));
    }
    cx.run_until_parked();

    let events = log.lock().unwrap().clone();
    assert_eq!(events.len(), 2);
    assert!(events.iter().all(IndexChanged::is_empty));
    assert!(events[1].snapshot.folders_so_far().contains(&folder));
}

#[gpui::test]
async fn a_notebook_covers_its_tracked_notes_only(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let root = runtime::canonicalize(dir.path()).unwrap();
    fs::create_dir(root.join(".git")).unwrap();
    fs::write(root.join(".gitignore"), "build/\n").unwrap();
    let (nb, _log, _sub) = open(&root, cx);
    let ignored = under(&root, "build/c.org");
    assert_eq!(
        nb.read_with(cx, |n, _| n.snapshot().covers(&ignored, false)),
        None,
        "no rules read yet"
    );
    let hidden = under(&root, ".hidden/d.org");
    let early = nb.read_with(cx, |n, _| n.snapshot().covers(&hidden, false));
    assert_eq!(early, Some(false), "no rule admits it");
    cx.run_until_parked();

    let cases = [
        ("a.org", true),
        ("sub/b.org", true),
        ("build/c.org", false),
        (".hidden/d.org", false),
        ("pic.png", false),
    ];
    for (rel, covered) in cases {
        let path = root.join(rel);
        let found = nb.read_with(cx, |n, _| n.snapshot().covers(&path, false));
        assert_eq!(found, Some(covered), "{rel}");
    }
    let outside = root.parent().unwrap().join("elsewhere.org");
    assert_eq!(
        nb.read_with(cx, |n, _| n.snapshot().covers(&outside, false)),
        Some(false)
    );
}

#[gpui::test]
async fn a_loose_note_is_covered_at_once_and_its_neighbours_are_not(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let root = runtime::canonicalize(dir.path()).unwrap();
    for name in ["loose.org", "notes.txt"] {
        let note = root.join(name);
        fs::write(&note, "#+title: Loose\n").unwrap();
        let store = cx.new(|_| DocumentStore::new());
        let (_tx, rx) = async_channel::unbounded();
        let scope = Scope::Loose(note.clone());
        let nb = cx.update(|cx| Notebook::open(scope, store, WatchSource::Channel(rx), cx));
        let covers = |p: &Path, cx: &mut TestAppContext| {
            nb.read_with(cx, |n, _| n.snapshot().covers(p, false))
        };
        assert_eq!(
            covers(&note, cx),
            Some(true),
            "{name}: no rules to wait for"
        );
        assert_eq!(covers(&root.join("other.org"), cx), Some(false), "{name}");
        cx.run_until_parked();
        assert_eq!(covers(&note, cx), Some(true), "{name}");
        fs::write(&note, "#+title: Refreshed\n").unwrap();
        nb.update(cx, |n, cx| {
            n.dispatch_watch_event(&WatchEvent::Changed(vec![note.clone()]), cx)
        });
        cx.run_until_parked();
        let title = nb.read_with(cx, |n, _| {
            n.snapshot().entry(&note).and_then(|e| match e {
                notebook::Entry::Read(n) => Some(n.title.clone()),
                notebook::Entry::Unread(_) => None,
            })
        });
        assert_eq!(title.as_deref(), Some("Refreshed"), "{name}");
    }
}
