use super::frame::{Frame, Shown};
use super::home_list::{HomeChanged, HomeRow, HomeRows, home_list};
use super::note_details::note_details;
use super::recent_notes::{changed, forget, left, opened, set_recent_file_for_test};
use super::registry::{acquire_notebook, registry, store};
use super::tests::{app, folder, real, set_config};
use gpui::{App, Entity, TestAppContext, VisualTestContext, px, size};
use notebook::{PathChange, Scope};
use runtime::spine::Key;
use runtime::test_support::IoPause;
use runtime::{CanonicalPath, FileNews, Notebook, NotebooksChanged, StoreEvent, WatchEvent};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

fn write(path: &Path, title: &str) -> PathBuf {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, format!("#+title: {title}\n")).unwrap();
    path.to_path_buf()
}

fn list(root: &Path, notes: &[&PathBuf], app: &TestAppContext) {
    let file = root.join("recent");
    let lines = notes.iter().map(|p| format!("0\t{}\n", p.display()));
    fs::write(&file, lines.collect::<String>()).unwrap();
    app.update(|cx| {
        crate::init(cx);
        set_recent_file_for_test(file, cx);
    });
}

fn home(app: &mut TestAppContext) -> (Entity<Frame>, &mut VisualTestContext) {
    let (frame, cx) = app.add_window_view(Frame::dashboard);
    cx.simulate_resize(size(px(980.), px(700.)));
    cx.run_until_parked();
    (frame, cx)
}

fn drawn(frame: &Entity<Frame>, cx: &VisualTestContext) -> Vec<String> {
    frame.read_with(cx, |f, cx| match &f.shown {
        Shown::Dashboard(d) => d.read(cx).shown().map(HomeRow::name).collect(),
        _ => panic!("the window shows Home"),
    })
}

fn show(frame: &Entity<Frame>, key: Key, cx: &mut VisualTestContext) {
    cx.update(|window, cx| frame.update(cx, |f, cx| f.show_page(key, window, cx)));
    cx.run_until_parked();
}

fn entry(path: &Path, cx: &App) -> HomeRow {
    let snapshot = home_list(cx).read(cx).rows();
    snapshot.row(path).expect("a shown note").clone()
}

fn tell(news: Vec<FileNews>, cx: &mut VisualTestContext) {
    cx.update(|_, cx| note_details(cx).update(cx, |d, cx| d.on_files(news, cx)));
    cx.run_until_parked();
}

fn canon(path: &Path) -> CanonicalPath {
    CanonicalPath::from_resolved(path.to_path_buf())
}

fn changed_on_disk(notebook: &Entity<Notebook>, path: &Path, app: &TestAppContext) {
    let event = WatchEvent::Changed(vec![path.to_path_buf()]);
    app.update(|cx| notebook.update(cx, |nb, cx| nb.dispatch_watch_event(&event, cx)));
    app.run_until_parked();
}

fn saved(path: &Path, app: &TestAppContext) {
    let event = StoreEvent::Saved {
        path: canon(path),
        rev: 1,
        text: "".into(),
    };
    app.update(|cx| store(cx).update(cx, |_, cx| cx.emit(event)));
}

fn by_path(snapshot: &HomeRows) -> BTreeMap<PathBuf, HomeRow> {
    let entries = snapshot.rows().iter();
    entries.map(|e| (e.path.clone(), e.clone())).collect()
}

fn follow(change: PathChange, cx: &mut App) {
    changed(change, cx);
    super::note_details::follow(change, cx);
}

fn apply(at: &mut Arc<HomeRows>, change: &HomeChanged) {
    let mut entries = by_path(at);
    let keys = (change.added.iter()).chain(&change.removed);
    let keys: Vec<_> = keys.chain(&change.updated).collect();
    for (from, to) in &change.moved {
        assert!(change.removed.contains(from) && change.snapshot.row(to).is_some());
    }
    let distinct: BTreeSet<_> = keys.iter().collect();
    assert_eq!(distinct.len(), keys.len(), "no path is in two of the lists");
    assert!(!keys.is_empty(), "nothing is told when nothing changed");
    for path in &change.removed {
        assert!(entries.remove(path).is_some(), "only a shown note leaves");
    }
    for path in &change.added {
        assert!(!entries.contains_key(path), "only a new note arrives");
    }
    for path in change.added.iter().chain(&change.updated) {
        let next = change.snapshot.row(path).unwrap().clone();
        assert_ne!(entries.insert(path.clone(), next.clone()), Some(next));
    }
    assert_eq!(
        entries,
        by_path(&change.snapshot),
        "the change is the whole"
    );
    *at = Arc::clone(&change.snapshot);
}

#[test]
fn each_change_of_the_recent_notes_and_the_live_notebooks_tells_all_that_changed() {
    let dir = tempfile::tempdir().unwrap();
    let root = real(&dir);
    let notes: Vec<PathBuf> = (0..14)
        .map(|i| {
            write(
                &root.join("loose").join(format!("n{i}.org")),
                &format!("N{i}"),
            )
        })
        .collect();
    let work = root.join("work");
    let inside = write(&work.join("in.org"), "Inside");
    let app = app();
    list(&root, &notes.iter().collect::<Vec<_>>(), &app);
    app.run_until_parked();
    let at = Rc::new(RefCell::new(app.update(|cx| home_list(cx).read(cx).rows())));
    let scopes: Rc<RefCell<Vec<NotebooksChanged>>> = Rc::default();
    let (seen, told) = (Rc::clone(&at), Rc::clone(&scopes));
    app.update(|cx| {
        cx.subscribe(&home_list(cx), move |_, e: &HomeChanged, _| {
            apply(&mut seen.borrow_mut(), e)
        })
        .detach();
        cx.subscribe(&registry(cx).unwrap(), move |_, e: &NotebooksChanged, _| {
            told.borrow_mut().push(e.clone())
        })
        .detach();
    });
    let step = |run: &mut dyn FnMut(&mut App)| {
        app.update(|cx| run(cx));
        app.run_until_parked();
        app.update(|cx| {
            let now = home_list(cx).read(cx).rows();
            assert_eq!(*at.borrow(), now, "every change was told");
            assert!(now.rows().iter().all(|e| e.read && e.scope.is_some()));
        });
    };
    step(&mut |cx| opened(&canon(&notes[13]), 0, cx));
    step(&mut |cx| opened(&canon(&notes[13]), 0, cx));
    step(&mut |cx| opened(&canon(&inside), 0, cx));
    let before = Arc::clone(&at.borrow());
    step(&mut |cx| left(&canon(&inside), 3, cx));
    assert!(
        Arc::ptr_eq(&before, &at.borrow()),
        "a caret alone tells nothing"
    );
    let config = runtime::Config {
        tabs: vec![folder(work.clone())],
        ..Default::default()
    };
    step(&mut |cx| set_config(config.clone(), cx));
    let mut held = None;
    let scope = Scope::Folder(work.clone());
    step(&mut |cx| held = Some(acquire_notebook(scope.clone(), cx)));
    let moved = root.join("loose").join("moved.org");
    fs::rename(&notes[1], &moved).unwrap();
    step(&mut |cx| {
        let (from, to) = (notes[1].as_path(), moved.as_path());
        follow(PathChange::Moved { from, to }, cx)
    });
    step(&mut |cx| follow(PathChange::Removed(&moved), cx));
    step(&mut |cx| forget(&notes[2], cx));
    step(&mut |_| held = None);
    step(&mut |cx| set_config(Default::default(), cx));
    let told: Vec<_> = scopes.borrow().iter().cloned().collect();
    let [open, close] = told.as_slice() else {
        panic!("one notebook opened and closed: {told:?}");
    };
    assert_eq!(
        (&open.added, open.snapshot.len()),
        (&vec![scope.clone()], 1)
    );
    assert_eq!((&close.removed, close.snapshot.len()), (&vec![scope], 0));
}

#[test]
fn a_notebook_that_opens_and_closes_over_a_recent_note_never_blanks_it_and_reads_nothing_twice() {
    let dir = tempfile::tempdir().unwrap();
    let root = real(&dir);
    let work = root.join("work");
    let a = write(&work.join("a.org"), "Alpha");
    let app = app();
    let config = runtime::Config {
        tabs: vec![folder(work.clone())],
        ..Default::default()
    };
    app.update(|cx| set_config(config, cx));
    list(&root, &[&a], &app);
    app.run_until_parked();
    app.update(|cx| {
        cx.subscribe(&home_list(cx), |_, e: &HomeChanged, _| {
            let e = &e.snapshot.rows()[0];
            assert!(e.read && e.note.title.is_some(), "never blank: {e:?}");
        })
        .detach()
    });
    let scope = Scope::Folder(work.clone());
    let notebook = app.update(|cx| acquire_notebook(scope.clone(), cx));
    app.run_until_parked();
    write(&a, "Alpha two");
    changed_on_disk(&notebook, &a, &app);
    let title = |app: &TestAppContext| app.update(|cx| entry(&a, cx).name());
    assert_eq!(title(&app), "Alpha two", "Home follows the live notebook");

    let pause = IoPause::before();
    app.update(|_| drop(notebook));
    app.run_until_parked();
    assert_eq!(pause.count(), 0, "closing it reads nothing");
    assert_eq!(title(&app), "Alpha two");
    drop(pause);

    let notebook = app.update(|cx| acquire_notebook(scope, cx));
    app.run_until_parked();
    write(&a, "Alpha three");
    saved(&a, &app);
    app.update(|_| drop(notebook));
    app.run_until_parked();
    let last = title(&app);
    assert_eq!(last, "Alpha three", "a save the closed notebook never read");

    let scope = Scope::Folder(work);
    let notebook = app.update(|cx| acquire_notebook(scope, cx));
    app.run_until_parked();
    app.update(|cx| {
        drop(notebook);
        left(&canon(&a), 1, cx);
    });
    app.run_until_parked();
    assert_eq!(title(&app), "Alpha three", "left as its notebook closes");
}

#[test]
fn a_note_its_notebook_does_not_hold_is_read_from_disk_before_it_is_placed() {
    let dir = tempfile::tempdir().unwrap();
    let root = real(&dir);
    let work = root.join("work");
    let (a, b) = (write(&work.join("a.org"), "A"), work.join("b.org"));
    fs::write(&b, b"#+title: caf\xe9\n").unwrap();
    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(60);
    for path in [&a, &b] {
        let file = fs::File::options().write(true).open(path).unwrap();
        file.set_modified(old).unwrap();
    }
    let mut app = app();
    let config = runtime::Config {
        tabs: vec![folder(work.clone())],
        ..Default::default()
    };
    app.update(|cx| set_config(config, cx));
    list(&root, &[&a, &b], &app);
    let scope = Scope::Folder(work.clone());
    let notebook = app.update(|cx| acquire_notebook(scope, cx));
    let (frame, cx) = home(&mut app);
    let date = cx.update(|_, cx| entry(&b, cx).note.modified);
    assert!(date.is_some(), "a note that is not UTF-8 keeps its date");
    let list = frame.read_with(cx, |f, cx| match &f.shown {
        Shown::Dashboard(d) => d.read(cx).recent.clone(),
        _ => panic!("the window shows Home"),
    });
    list.update(cx, |_, cx| cx.emit(ui_kit::ListEvent::Sort(3)));
    cx.run_until_parked();
    let made = cx.update(|_, cx| super::files::create_named_note(work, "New".into(), cx));
    cx.run_until_parked();
    drop(made);
    assert_eq!(
        drawn(&frame, cx),
        ["New", "A", "b"],
        "the newest goes first"
    );
    fs::remove_file(&a).unwrap();
    changed_on_disk(&notebook, &a, &cx.cx);
    assert_eq!(
        drawn(&frame, cx),
        ["New", "A", "b"],
        "until it is known gone"
    );
    tell(vec![FileNews::Gone(a.clone())], cx);
    assert_eq!(drawn(&frame, cx), ["New", "b"], "a deleted one leaves");
    let kept = cx.update(|_, cx| super::recent_notes::recent(cx).0.len());
    assert_eq!(kept, 3, "and the list keeps it");
    write(&a, "A again");
    changed_on_disk(&notebook, &a, &cx.cx);
    let modified = runtime::modified(&a);
    let path = a.clone();
    tell(vec![FileNews::There { path, modified }], cx);
    assert_eq!(drawn(&frame, cx).len(), 3, "until it is back");
}

#[test]
fn a_note_its_notebook_ignores_is_read_apart_and_again_after_a_save() {
    let dir = tempfile::tempdir().unwrap();
    let root = real(&dir);
    let work = root.join("work");
    let a = write(&work.join("a.org"), "Alpha");
    fs::create_dir_all(work.join(".git")).unwrap();
    fs::write(work.join(".gitignore"), "a.org\n").unwrap();
    let app = app();
    list(&root, &[&a], &app);
    let notebook = app.update(|cx| acquire_notebook(Scope::Folder(work.clone()), cx));
    app.run_until_parked();
    let seen = app.update(|cx| entry(&a, cx));
    assert_eq!((seen.name().as_str(), seen.read), ("Alpha", true));
    assert_eq!(seen.scope, Some(Scope::Folder(work)));
    write(&a, "Alpha two");
    saved(&a, &app);
    app.run_until_parked();
    assert_eq!(app.update(|cx| entry(&a, cx).name()), "Alpha two");
    drop(notebook);
}

#[test]
fn home_follows_its_notes_in_place_and_keeps_its_order_and_selection_while_away() {
    let dir = tempfile::tempdir().unwrap();
    let root = real(&dir);
    let work = root.join("work");
    let paths = ["a", "b", "c"].map(|n| write(&work.join(format!("{n}.org")), n));
    let mut app = app();
    let config = runtime::Config {
        tabs: vec![folder(work.clone())],
        ..Default::default()
    };
    app.update(|cx| set_config(config, cx));
    list(&root, &paths.iter().collect::<Vec<_>>(), &app);
    app.run_until_parked();
    let (frame, cx) = home(&mut app);
    assert_eq!(drawn(&frame, cx), ["a", "b", "c"], "Home draws at once");
    cx.simulate_keystrokes("down down");
    let selected = |cx: &VisualTestContext| {
        frame.read_with(cx, |f, cx| match &f.shown {
            Shown::Dashboard(d) => d.read(cx).recent.read(cx).selected(cx),
            _ => None,
        })
    };
    let at = selected(cx).expect("a row is selected");
    let scope = Scope::Folder(work.clone());
    let notebook = cx.update(|_, cx| acquire_notebook(scope, cx));
    cx.run_until_parked();
    write(&paths[0], "z");
    changed_on_disk(&notebook, &paths[0], &cx.cx);
    assert_eq!(
        drawn(&frame, cx),
        ["z", "b", "c"],
        "a title changes in place"
    );
    show(&frame, Key::Notebook(work.clone()), cx);
    write(&paths[1], "y");
    changed_on_disk(&notebook, &paths[1], &cx.cx);
    cx.update(|_, cx| opened(&canon(&paths[2]), 0, cx));
    let new = write(&work.join("d.org"), "d");
    changed_on_disk(&notebook, &new, &cx.cx);
    cx.update(|_, cx| opened(&canon(&new), 0, cx));
    show(&frame, Key::Home, cx);
    assert_eq!(
        drawn(&frame, cx),
        ["d", "z", "y", "c"],
        "a new note goes first and a listed one keeps its place"
    );
    assert_eq!(selected(cx), Some(at));
    let to = work.join("moved.org");
    fs::rename(&paths[1], &to).unwrap();
    cx.update(|_, cx| {
        let from = paths[1].as_path();
        notebook.update(cx, |nb, cx| _ = nb.record_moved(from, &to, cx));
        follow(PathChange::Moved { from, to: &to }, cx)
    });
    cx.run_until_parked();
    assert_eq!(drawn(&frame, cx), ["d", "z", "y", "c"], "nor does a move");
    let to = runtime::encode_path(&to).into();
    assert_eq!(selected(cx), Some(to), "and the selection goes with it");
}

#[test]
fn a_recent_note_no_notebook_covers_follows_what_other_programs_do_to_its_file() {
    let dir = tempfile::tempdir().unwrap();
    let root = real(&dir);
    let loose = root.join("loose");
    let [a, b] = ["a", "b"].map(|n| write(&loose.join(format!("{n}.org")), n));
    let missing = loose.join("missing.org");
    let mut app = app();
    list(&root, &[&a, &missing, &b], &app);
    let (frame, cx) = home(&mut app);
    tell(vec![FileNews::Gone(missing.clone())], cx);
    assert_eq!(drawn(&frame, cx), ["a", "b"], "a missing note is not shown");
    let there = |path: &PathBuf| FileNews::There {
        path: path.clone(),
        modified: runtime::modified(path),
    };
    let pause = IoPause::before();
    tell(vec![there(&a)], cx);
    assert_eq!(pause.count(), 0, "a file that did not change is not read");
    drop(pause);
    write(&a, "changed");
    tell(vec![FileNews::Changed(a.clone())], cx);
    assert_eq!(drawn(&frame, cx), ["changed", "b"]);
    let to = loose.join("c.org");
    fs::rename(&a, &to).unwrap();
    let from = a.clone();
    let moved = |from: PathBuf, to: &PathBuf| FileNews::Moved {
        from,
        to: to.clone(),
    };
    tell(vec![moved(from, &to)], cx);
    assert_eq!(
        drawn(&frame, cx),
        ["changed", "b"],
        "a rename keeps the row"
    );
    let listed = cx.update(|_, cx| super::recent_notes::recent(cx).0[0].path.clone());
    assert_eq!(listed, to);
    cx.update(|_, cx| left(&canon(&a), 4, cx));
    let notes = cx.update(|_, cx| super::recent_notes::recent(cx));
    assert_eq!(
        notes.caret_of(&to),
        Some(4),
        "a window still at the old name"
    );
    assert_eq!(notes.caret_of(&a), None);
    fs::remove_file(&to).unwrap();
    tell(vec![FileNews::Gone(to.clone())], cx);
    assert_eq!(drawn(&frame, cx), ["b"]);
    write(&to, "back");
    write(&missing, "found");
    tell(vec![there(&to), there(&missing)], cx);
    assert_eq!(drawn(&frame, cx), ["back", "found", "b"]);

    fs::remove_file(&missing).unwrap();
    tell(vec![FileNews::Gone(missing.clone())], cx);
    fs::rename(&to, &missing).unwrap();
    let pause = IoPause::before();
    tell(vec![moved(to, &missing)], cx);
    assert_eq!(
        drawn(&frame, cx),
        ["back", "b"],
        "over a note that was gone"
    );
    let started = pause.count();
    for _ in 0..5 {
        tell(vec![FileNews::Changed(missing.clone())], cx);
    }
    assert_eq!(
        pause.count(),
        started,
        "news while a note is read starts no other read"
    );
    write(&missing, "last");
    drop(pause);
    cx.run_until_parked();
    assert_eq!(drawn(&frame, cx), ["last", "b"]);
}

fn moved(from: &Path, to: &Path) -> FileNews {
    FileNews::Moved {
        from: from.to_path_buf(),
        to: to.to_path_buf(),
    }
}

#[test]
fn a_note_known_gone_before_its_notebook_hears_of_it_stays_gone() {
    let dir = tempfile::tempdir().unwrap();
    let root = real(&dir);
    let work = root.join("work");
    let [a, b] = ["a", "b"].map(|n| write(&work.join(format!("{n}.org")), n));
    let mut app = app();
    list(&root, &[&a, &b], &app);
    let notebook = app.update(|cx| acquire_notebook(Scope::Folder(work), cx));
    let (frame, cx) = home(&mut app);
    fs::remove_file(&a).unwrap();
    tell(vec![FileNews::Gone(a.clone())], cx);
    assert_eq!(drawn(&frame, cx), ["b"], "the notebook still lists it");
    changed_on_disk(&notebook, &a, &cx.cx);
    assert_eq!(drawn(&frame, cx), ["b"]);
}

#[test]
fn a_look_at_the_files_while_they_are_read_reads_none_twice() {
    let dir = tempfile::tempdir().unwrap();
    let root = real(&dir);
    let a = write(&root.join("a.org"), "a");
    let app = app();
    let pause = IoPause::before();
    list(&root, &[&a], &app);
    app.run_until_parked();
    let there = |modified| FileNews::There {
        path: a.clone(),
        modified,
    };
    let look = |modified| {
        app.update(|cx| {
            let news = vec![there(modified)];
            note_details(cx).update(cx, |d, cx| d.on_files(news, cx))
        });
        pause.release();
        app.run_until_parked();
    };
    look(runtime::modified(&a));
    assert_eq!(pause.count(), 1, "the read saw what the look saw");
    assert_eq!(app.update(|cx| entry(&a, cx).name()), "a");
    look(Some(std::time::SystemTime::UNIX_EPOCH));
    assert_eq!(pause.count(), 2, "another date is read again");
}

#[test]
fn a_note_renamed_over_another_takes_its_place_in_the_list() {
    let dir = tempfile::tempdir().unwrap();
    let root = real(&dir);
    let [a, b, c] = ["a", "b", "c"].map(|n| write(&root.join(format!("{n}.org")), n));
    let mut app = app();
    list(&root, &[&a, &b, &c], &app);
    let (frame, cx) = home(&mut app);
    fs::rename(&c, &a).unwrap();
    tell(vec![moved(&c, &a)], cx);
    assert_eq!(drawn(&frame, cx), ["c", "b"]);
    let notes = cx.update(|_, cx| super::recent_notes::recent(cx).0);
    let paths: Vec<_> = notes.into_iter().map(|n| n.path).collect();
    assert_eq!(paths, [a, b]);
}

#[test]
fn a_folder_renamed_outside_moves_its_notes_in_one_change() {
    let dir = tempfile::tempdir().unwrap();
    let root = real(&dir);
    let (old, new) = (root.join("old"), root.join("new"));
    let notes = ["a.org", "b.org", "c.org"];
    let paths = notes.map(|n| write(&old.join(n), n));
    let app = app();
    list(&root, &paths.iter().collect::<Vec<_>>(), &app);
    app.run_until_parked();
    let told: Rc<RefCell<Vec<HomeChanged>>> = Rc::default();
    let seen = Rc::clone(&told);
    app.update(|cx| {
        cx.subscribe(&home_list(cx), move |_, e: &HomeChanged, _| {
            seen.borrow_mut().push(e.clone())
        })
        .detach()
    });
    fs::rename(&old, &new).unwrap();
    let news = notes.map(|n| moved(&old.join(n), &new.join(n))).to_vec();
    app.update(|cx| note_details(cx).update(cx, |d, cx| d.on_files(news, cx)));
    app.run_until_parked();
    let moves = told.borrow().iter().filter(|e| !e.moved.is_empty()).count();
    assert_eq!((moves, told.borrow()[0].moved.len()), (1, 3));
    for change in told.borrow().iter() {
        let rows = change.snapshot.rows();
        assert_eq!(rows.iter().map(HomeRow::name).collect::<Vec<_>>(), notes);
    }
}
