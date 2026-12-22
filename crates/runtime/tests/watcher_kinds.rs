#![allow(clippy::disallowed_types, clippy::disallowed_methods, reason = "tests")]
use gpui::{AppContext, Entity, TestAppContext};
use notebook::Scope;
use notify::event::{CreateKind, Event, EventKind, ModifyKind, RemoveKind, RenameMode};
use runtime::test_support::IoPause;
use runtime::{DocumentStore, Notebook, WATCH_DEBOUNCE, WatchSource};
use std::fs;
use std::path::{Path, PathBuf};
use testkit::under;

const GONE: EventKind = EventKind::Modify(ModifyKind::Name(RenameMode::From));

type Events = async_channel::Sender<notify::Result<Event>>;

fn open(scope: Scope, cx: &mut TestAppContext) -> (Entity<Notebook>, Events) {
    let (tx, rx) = async_channel::unbounded();
    let store = cx.new(|_| DocumentStore::new());
    let nb = cx.update(|cx| Notebook::open(scope, store, WatchSource::Channel(rx), cx));
    cx.run_until_parked();
    (nb, tx)
}

fn send(tx: &Events, events: &[(EventKind, &Path)], cx: &mut TestAppContext) {
    for (kind, path) in events {
        tx.try_send(Ok(Event::new(*kind).add_path(path.to_path_buf())))
            .unwrap();
    }
    cx.executor().advance_clock(WATCH_DEBOUNCE);
    cx.run_until_parked();
}

fn held(nb: &Entity<Notebook>, cx: &mut TestAppContext) -> Vec<PathBuf> {
    let done = nb
        .read_with(cx, |n, _| n.snapshot())
        .complete()
        .expect("read");
    let notes = done.note_files().map(Path::to_path_buf);
    let rest = done.folders().iter().chain(done.others()).cloned();
    let mut held: Vec<PathBuf> = notes.chain(rest).collect();
    held.sort();
    held
}

#[gpui::test]
async fn a_folder_moved_away_goes_whatever_its_name_and_the_rules_for_files(
    cx: &mut TestAppContext,
) {
    let dir = tempfile::tempdir().unwrap();
    let real = runtime::canonicalize(dir.path()).unwrap();
    let root = real.join("my.notes");
    let folder = root.join("v1.2");
    fs::create_dir_all(root.join(".git")).unwrap();
    fs::create_dir(&folder).unwrap();
    fs::write(root.join(".gitignore"), "*\n!*/\n!*.org\n").unwrap();
    fs::write(root.join("a.org"), "").unwrap();
    fs::write(folder.join("in.org"), "").unwrap();
    let (nb, tx) = open(Scope::Folder(root.clone()), cx);
    assert_eq!(held(&nb, cx).len(), 3);

    fs::rename(&folder, real.join("elsewhere")).unwrap();
    send(&tx, &[(GONE, &folder)], cx);
    assert_eq!(held(&nb, cx), [root.join("a.org")]);

    fs::rename(&root, real.join("away")).unwrap();
    send(&tx, &[(GONE, &root)], cx);
    assert!(held(&nb, cx).is_empty(), "the notebook itself moved away");
}

#[gpui::test]
async fn a_file_and_a_folder_that_take_each_other_s_name_are_never_both_held(
    cx: &mut TestAppContext,
) {
    let dir = tempfile::tempdir().unwrap();
    let root = runtime::canonicalize(dir.path()).unwrap();
    fs::create_dir(root.join(".git")).unwrap();
    fs::write(root.join(".gitignore"), "build/\n").unwrap();
    let (named, build) = (root.join("x.org"), root.join("build"));
    fs::create_dir(&named).unwrap();
    fs::write(named.join("in.org"), "").unwrap();
    fs::write(&build, "").unwrap();
    let (nb, tx) = open(Scope::Folder(root.clone()), cx);
    assert_eq!(held(&nb, cx).len(), 3);

    let removed = EventKind::Remove(RemoveKind::Any);
    fs::remove_dir_all(&named).unwrap();
    fs::write(&named, "").unwrap();
    let made = EventKind::Create(CreateKind::File);
    send(&tx, &[(removed, &named), (made, &named)], cx);
    assert_eq!(held(&nb, cx), [build.clone(), named.clone()]);
    let moved = root.join("y.org");
    fs::rename(&named, &moved).unwrap();
    nb.update(cx, |n, cx| n.record_moved(&named, &moved, cx));
    assert_eq!(held(&nb, cx), [build.clone(), moved.clone()]);

    fs::remove_file(&build).unwrap();
    fs::create_dir(&build).unwrap();
    let made = EventKind::Create(CreateKind::Folder);
    send(&tx, &[(removed, &build), (made, &build)], cx);
    assert_eq!(held(&nb, cx), [moved], "build/ is ignored, build was not");
}

#[gpui::test]
async fn a_loose_note_replaced_by_a_folder_goes(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let note = under(&runtime::canonicalize(dir.path()).unwrap(), "loose");
    fs::write(&note, "").unwrap();
    let (nb, tx) = open(Scope::Loose(note.clone()), cx);
    assert_eq!(held(&nb, cx), std::slice::from_ref(&note));
    fs::remove_file(&note).unwrap();
    fs::create_dir(&note).unwrap();
    let removed = EventKind::Remove(RemoveKind::Any);
    let made = EventKind::Create(CreateKind::Folder);
    send(&tx, &[(removed, &note), (made, &note)], cx);
    assert!(held(&nb, cx).is_empty());
}

#[gpui::test]
async fn a_vanished_path_is_what_the_index_held_not_what_its_name_suggests(
    cx: &mut TestAppContext,
) {
    let dir = tempfile::tempdir().unwrap();
    let root = runtime::canonicalize(dir.path()).unwrap();
    let (license, untold) = (root.join("LICENSE"), root.join("untold.org"));
    fs::write(&license, "").unwrap();
    let (nb, tx) = open(Scope::Folder(root.clone()), cx);
    assert_eq!(held(&nb, cx), std::slice::from_ref(&license));

    fs::write(&untold, "").unwrap();
    fs::remove_file(&license).unwrap();
    let removed = EventKind::Remove(RemoveKind::Any);
    send(&tx, &[(removed, &license)], cx);
    assert!(held(&nb, cx).is_empty(), "a file gone walks nothing again");
}

#[gpui::test]
async fn a_folder_that_vanishes_before_its_walk_lists_is_not_kept(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let root = runtime::canonicalize(dir.path()).unwrap();
    let folder = root.join("brief");
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join("a.png"), "").unwrap();
    let pause = IoPause::after_commit();
    let (nb, tx) = open(Scope::Folder(root.clone()), cx);
    assert!(pause.try_take_started(), "walked, not listed");
    fs::remove_dir_all(&folder).unwrap();
    send(&tx, &[(EventKind::Remove(RemoveKind::Any), &folder)], cx);
    pause.disarm();
    pause.release();
    cx.run_until_parked();
    assert!(held(&nb, cx).is_empty());
}
