use super::drawer_tests::{click, on_spine, plan, root_of, tab};
use super::frame::Frame;
use super::history::Listing;
use super::notebook_commands_tests::{
    field_error, page_on_plan, rescan, selected, with_page, with_page_in,
};
use super::notebook_rows::relative;
use super::notebook_tree::{Key, NotebookTree};
use super::notebook_tree_tests::{move_now, tree};
use super::tests::{app, frame, real};
use gpui::{AppContext, Entity, VisualTestContext};
use runtime::spine::Reach;
use runtime::test_support::delta::change_to;
use std::fs;
use std::path::Path;
use std::time::{Duration, SystemTime};
use testkit::under;

pub(super) fn by(frame: &Entity<Frame>, key: Key, cx: &mut VisualTestContext) {
    with_page(frame, cx, |p, cx| {
        p.sort = (key, false);
        p.resort(cx);
    });
    cx.run_until_parked();
}

fn keys_of(t: &NotebookTree, work: &Path) -> Vec<String> {
    let keys = t.order.keys().iter();
    keys.map(|p| relative(work, p)).collect()
}

fn keys(frame: &Entity<Frame>, work: &Path, cx: &mut VisualTestContext) -> Vec<String> {
    with_page(frame, cx, |p, _| keys_of(p, work))
}

fn write(work: &Path, rel: &str, text: &str) {
    let path = under(work, rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn age(work: &Path, rel: &str, hours: i64) {
    let file = fs::File::options()
        .write(true)
        .open(under(work, rel))
        .unwrap();
    let now = SystemTime::now();
    let at = match hours < 0 {
        true => now - Duration::from_secs(hours.unsigned_abs() * 3600),
        false => now + Duration::from_secs(hours as u64 * 3600),
    };
    file.set_modified(at).unwrap();
}

fn filter(frame: &Entity<Frame>, text: &str, cx: &mut VisualTestContext) {
    with_page_in(frame, cx, |p, w, cx| {
        p.filter.update(cx, |f, cx| f.set_value(text, w, cx));
        p.resort(cx);
    });
    cx.run_until_parked();
}

fn id(work: &Path, rel: &str) -> String {
    runtime::encode_path(&under(work, rel))
}

#[test]
fn a_list_keeps_its_rows_in_place_as_notes_change_and_sorts_again_when_asked() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (frame, work, cx) = page_on_plan(&mut app, &real(&dir));
    with_page(&frame, cx, |p, cx| p.set_tree(false, cx));
    by(&frame, Key::Title, cx);
    let start = [
        "hiring/2025/backend.org",
        "meetings/plan.org",
        "release.org",
        "meetings/standup.org",
    ];
    assert_eq!(keys(&frame, &work, cx), start);
    let plan = id(&work, "meetings/plan.org");
    with_page(&frame, cx, |p, cx| {
        p.list
            .update(cx, |l, cx| l.select(&plan.clone().into(), cx))
    });
    write(&work, "meetings/standup.org", "#+title: A standup\n");
    write(
        &work,
        "meetings/plan.org",
        "#+title: Quarterly planning\n#+filetags: :later:\n",
    );
    age(&work, "release.org", 5);
    rescan(&frame, cx);
    assert_eq!(
        keys(&frame, &work, cx),
        start,
        "edits leave every row in place"
    );
    write(&work, "meetings/q2.org", "#+title: Q2\n");
    rescan(&frame, cx);
    let landed = [start[0], "meetings/q2.org", start[1], start[2], start[3]];
    assert_eq!(
        keys(&frame, &work, cx),
        landed,
        "a new note lands where it sorts"
    );
    assert_eq!(
        selected(&frame, cx),
        Some(plan.clone()),
        "and moves no selection"
    );
    by(&frame, Key::Title, cx);
    let sorted = [start[3], start[0], "meetings/q2.org", start[1], start[2]];
    assert_eq!(
        keys(&frame, &work, cx),
        sorted,
        "picking the sort sorts again"
    );

    filter(&frame, "#later", cx);
    assert_eq!(keys(&frame, &work, cx), ["meetings/plan.org"]);
    write(&work, "meetings/plan.org", "#+title: Quarterly planning\n");
    write(
        &work,
        "release.org",
        "#+title: Release\n#+filetags: :later:\n",
    );
    rescan(&frame, cx);
    assert_eq!(
        keys(&frame, &work, cx),
        ["release.org"],
        "a note that stops matching the filter leaves, one that starts arrives"
    );
    filter(&frame, "nothing like it", cx);
    let empty = with_page(&frame, cx, |p, cx| p.empty(cx));
    assert_eq!(empty, "No note matches the filter.");
}

#[test]
fn a_tree_puts_a_new_note_among_its_folder_s_notes_and_leaves_a_closed_folder_closed() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (frame, work, cx) = page_on_plan(&mut app, &real(&dir));
    tree(&frame, cx);
    age(&work, "hiring/2025/backend.org", -2);
    rescan(&frame, cx);
    by(&frame, Key::Modified, cx);
    let closed = |cx: &mut VisualTestContext| {
        with_page(&frame, cx, |p, cx| {
            !p.list.read(cx).is_expanded("folder:hiring")
        })
    };
    assert!(closed(cx));
    write(&work, "hiring/2025/a.org", "#+title: A\n");
    age(&work, "hiring/2025/a.org", 2);
    write(&work, "release.org", "#+title: Release\n");
    age(&work, "release.org", 3);
    rescan(&frame, cx);
    let hiring: Vec<String> = keys(&frame, &work, cx)
        .into_iter()
        .filter(|k| k.starts_with("hiring/2025/"))
        .collect();
    assert_eq!(hiring, ["hiring/2025/backend.org", "hiring/2025/a.org"]);
    assert!(closed(cx), "a closed folder stays closed");
}

#[test]
fn a_tree_over_a_read_notebook_draws_at_once_and_hears_only_its_own_folder() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (frame, work, cx) = page_on_plan(&mut app, &real(&dir));
    let tab = with_page(&frame, cx, |p, _| p.tab.clone());
    let meetings = work.join("meetings");
    let reach = Reach {
        root: work.clone(),
        folder: meetings.clone(),
        inbox: meetings.clone(),
        tree: false,
    };
    let t =
        cx.update(|window, cx| cx.new(|cx| NotebookTree::new(Listing::of(tab), reach, window, cx)));
    let mut seen = t.read_with(cx, |t, _| keys_of(t, &work));
    seen.sort();
    assert_eq!(
        seen,
        ["meetings/plan.org", "meetings/standup.org"],
        "drawn at once"
    );
    write(&work, "hiring/elsewhere.org", "#+title: Elsewhere\n");
    write(&work, "meetings/here.org", "#+title: Here\n");
    rescan(&frame, cx);
    let seen = t.read_with(cx, |t, _| keys_of(t, &work));
    assert_eq!(seen.len(), 3, "{seen:?}");
    assert!(seen.contains(&"meetings/here.org".to_string()));
}

#[test]
fn notes_and_folders_moved_keep_their_place_and_selection_in_the_list() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (frame, work, cx) = page_on_plan(&mut app, &real(&dir));
    with_page(&frame, cx, |p, cx| p.set_tree(false, cx));
    by(&frame, Key::Folder, cx);
    let start = [
        "release.org",
        "hiring/2025/backend.org",
        "meetings/plan.org",
        "meetings/standup.org",
    ];
    assert_eq!(keys(&frame, &work, cx), start);
    fs::create_dir(work.join("zeta")).unwrap();
    let (plan, zeta) = (
        under(&work, "meetings/plan.org"),
        under(&work, "zeta/plan.org"),
    );
    move_now(&work, &plan, &zeta, cx);
    let moved = [start[0], start[1], "zeta/plan.org", start[3]];
    assert_eq!(keys(&frame, &work, cx), moved, "a moved note keeps its row");
    assert_eq!(selected(&frame, cx), Some(id(&work, "zeta/plan.org")));
    move_now(&work, &work.join("meetings"), &work.join("aaa"), cx);
    let moved = [start[0], start[1], "zeta/plan.org", "aaa/standup.org"];
    assert_eq!(keys(&frame, &work, cx), moved, "and so do a moved folder's");
    by(&frame, Key::Folder, cx);
    let sorted = [start[0], "aaa/standup.org", start[1], "zeta/plan.org"];
    assert_eq!(keys(&frame, &work, cx), sorted);
}

#[test]
fn a_move_takes_a_pending_reveal_and_pick_and_a_name_being_typed_with_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (frame, work, cx) = page_on_plan(&mut app, &real(&dir));
    let (plan, moved) = (under(&work, "meetings/plan.org"), under(&work, "plan.org"));
    let was: gpui::SharedString = runtime::encode_path(&plan).into();
    let now: gpui::SharedString = runtime::encode_path(&moved).into();
    filter(&frame, "nothing like it", cx);
    with_page(&frame, cx, |p, _| p.reveal = Some(was.clone()));
    move_now(&work, &plan, &moved, cx);
    assert_eq!(
        with_page(&frame, cx, |p, _| p.reveal.take()),
        Some(now.clone())
    );
    let walking = std::sync::Arc::new(notebook::Index::partial(
        work.clone(),
        notebook::Progress::Walking,
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
    ));
    let mut moved_event = change_to(&walking, walking.clone());
    moved_event.moved = vec![(moved.clone(), plan.clone())];
    with_page(&frame, cx, |p, cx| {
        p.snapshot = walking.clone();
        p.pick = Some(Some(now.clone()));
        p.on_index(&moved_event, cx);
    });
    assert_eq!(with_page(&frame, cx, |p, _| p.pick.take()), Some(Some(was)));
    move_now(&work, &moved, &plan, cx);
    filter(&frame, "", cx);

    tree(&frame, cx);
    write(&work, "hiring/taken.org", "");
    rescan(&frame, cx);
    let standup = id(&work, "meetings/standup.org");
    with_page_in(&frame, cx, |p, w, cx| p.start_rename_file(&standup, w, cx));
    cx.run_until_parked();
    let (from, to) = (
        under(&work, "meetings/standup.org"),
        under(&work, "hiring/standup.org"),
    );
    move_now(&work, &from, &to, cx);
    let editing = with_page(&frame, cx, |p, cx| p.list.read(cx).editing());
    assert_eq!(
        editing.as_deref(),
        Some(id(&work, "hiring/standup.org").as_str())
    );
    cx.simulate_input("plan");
    assert_eq!(
        field_error(cx),
        None,
        "a name taken only where it was is free"
    );
    cx.simulate_keystrokes("backspace backspace backspace backspace");
    cx.simulate_input("taken");
    assert!(
        field_error(cx).is_some(),
        "a name taken where it is now is not"
    );
}

#[test]
fn an_empty_list_says_why_only_once_it_knows() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (frame, work, cx) = page_on_plan(&mut app, &real(&dir));
    let empty = |cx: &mut VisualTestContext| with_page(&frame, cx, |p, cx| p.empty(cx));
    assert_eq!(empty(cx), "");
    for rel in [
        "release.org",
        "meetings/plan.org",
        "meetings/standup.org",
        "hiring/2025/backend.org",
    ] {
        fs::remove_file(under(&work, rel)).unwrap();
    }
    rescan(&frame, cx);
    assert_eq!(empty(cx), "No notes yet.");
}

#[test]
fn a_blank_list_draws_sorted_once_its_notebook_is_read() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (frame, work, cx) = page_on_plan(&mut app, &real(&dir));
    with_page(&frame, cx, |p, cx| p.set_tree(false, cx));
    by(&frame, Key::Title, cx);
    let notebook = with_page(&frame, cx, |p, _| p.notebook().clone());
    let read = notebook.read_with(cx, |n, _| n.snapshot());
    let walking = std::sync::Arc::new(notebook::Index::partial(
        work.clone(),
        notebook::Progress::Walking,
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
    ));
    notebook.update(cx, |_, cx| cx.emit(change_to(&read, walking.clone())));
    cx.run_until_parked();
    let held = keys(&frame, &work, cx);
    by(&frame, Key::Title, cx);
    assert_eq!(
        (held.len(), keys(&frame, &work, cx)),
        (4, Vec::<String>::new())
    );
    notebook.update(cx, |_, cx| cx.emit(change_to(&walking, read)));
    cx.run_until_parked();
    let sorted = [
        "hiring/2025/backend.org",
        "meetings/plan.org",
        "release.org",
        "meetings/standup.org",
    ];
    assert_eq!(keys(&frame, &work, cx), sorted);
}

#[test]
fn a_drawer_tree_left_for_another_tab_keeps_its_rows_selection_and_open_folders() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (_, work, cx) = plan(&mut app, &real(&dir));
    on_spine(cx);
    let trees: Vec<_> = frame(cx).read_with(cx, |f: &Frame, _| {
        f.drawer.trees.values().map(|(t, _)| t.clone()).collect()
    });
    let t = (trees.into_iter())
        .find(|t| t.read_with(cx, |t, _| t.folder.ends_with("work")))
        .unwrap();
    let standup: gpui::SharedString = id(&work, "meetings/standup.org").into();
    t.update(cx, |t, cx| {
        t.list.update(cx, |l, cx| l.select(&standup, cx))
    });
    let before = t.read_with(cx, |t, _| keys_of(t, &work));
    click(cx, &tab(&root_of(&work).join("personal")));
    write(&work, "meetings/standup.org", "#+title: Zz standup\n");
    write(&work, "meetings/aaa.org", "#+title: Aaa\n");
    t.update(cx, |t, cx| {
        t.notebook().clone().update(cx, |nb, cx| {
            nb.dispatch_watch_event(&runtime::WatchEvent::Rescan, cx)
        })
    });
    cx.run_until_parked();
    click(cx, &tab(&work));
    let after = t.read_with(cx, |t, _| keys_of(t, &work));
    let kept: Vec<String> = (after.iter())
        .filter(|k| before.contains(k))
        .cloned()
        .collect();
    assert_eq!(kept, before, "{after:?}");
    assert!(after.contains(&"meetings/aaa.org".to_string()));
    let (selected, open) = t.read_with(cx, |t, cx| {
        let l = t.list.read(cx);
        (l.selected(cx), l.is_expanded("folder:meetings"))
    });
    assert_eq!((selected, open), (Some(standup), true));
}

#[test]
fn a_note_moved_or_renamed_where_its_notebook_does_not_list_it_leaves_the_list() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (frame, work, cx) = page_on_plan(&mut app, &real(&dir));
    with_page(&frame, cx, |p, cx| p.set_tree(false, cx));
    by(&frame, Key::Title, cx);
    let standup = id(&work, "meetings/standup.org");
    with_page_in(&frame, cx, |p, w, cx| p.start_rename_file(&standup, w, cx));
    cx.run_until_parked();
    cx.simulate_input(".standup");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(under(&work, "meetings/.standup.org").exists());
    for rel in ["release.org", "hiring/2025/backend.org"] {
        fs::remove_file(under(&work, rel)).unwrap();
    }
    rescan(&frame, cx);
    assert_eq!(keys(&frame, &work, cx), ["meetings/plan.org"]);
    fs::create_dir(work.join(".hidden")).unwrap();
    let (from, to) = (
        under(&work, "meetings/plan.org"),
        under(&work, ".hidden/plan.org"),
    );
    move_now(&work, &from, &to, cx);
    let empty = with_page(&frame, cx, |p, cx| p.empty(cx));
    assert_eq!(
        (keys(&frame, &work, cx), empty),
        (Vec::<String>::new(), "No notes yet.")
    );
}

#[test]
fn a_new_folder_being_named_is_discarded_where_its_parent_moved() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (frame, work, cx) = page_on_plan(&mut app, &real(&dir));
    tree(&frame, cx);
    let meetings = work.join("meetings");
    with_page(&frame, cx, |p, cx| p.new_folder(meetings.clone(), cx));
    cx.run_until_parked();
    rescan(&frame, cx);
    move_now(&work, &meetings, &work.join("aaa"), cx);
    let editing = with_page(&frame, cx, |p, cx| p.list.read(cx).editing());
    assert_eq!(editing.as_deref(), Some("folder:aaa/Untitled folder"));
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(super::report_tests::alerted(cx), None);
    assert!(!under(&work, "aaa/Untitled folder").exists());
}

#[test]
fn a_drawer_tree_beside_an_open_note_keeps_a_moved_note_s_row_and_selection() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (_, work, cx) = plan(&mut app, &real(&dir));
    on_spine(cx);
    let trees: Vec<_> = frame(cx).read_with(cx, |f: &Frame, _| {
        f.drawer.trees.values().map(|(t, _)| t.clone()).collect()
    });
    let t = (trees.into_iter())
        .find(|t| t.read_with(cx, |t, _| t.folder.ends_with("work")))
        .unwrap();
    let was: gpui::SharedString = id(&work, "meetings/plan.org").into();
    t.update(cx, |t, cx| t.list.update(cx, |l, cx| l.select(&was, cx)));
    fs::create_dir(work.join("zeta")).unwrap();
    let (from, to) = (
        under(&work, "meetings/plan.org"),
        under(&work, "zeta/plan.org"),
    );
    let before = t.read_with(cx, |t, _| keys_of(t, &work));
    move_now(&work, &from, &to, cx);
    let after = t.read_with(cx, |t, _| keys_of(t, &work));
    let at = before.iter().position(|k| k == "meetings/plan.org");
    assert!(at.is_some(), "{before:?}");
    assert_eq!(at, after.iter().position(|k| k == "zeta/plan.org"));
    let now = id(&work, "zeta/plan.org");
    let selected = t.read_with(cx, |t, cx| t.list.read(cx).selected(cx));
    assert_eq!(selected.as_deref(), Some(now.as_str()));
}
