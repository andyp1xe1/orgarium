use super::frame::Frame;
use super::history::Listing;
use super::notebook_commands_tests::{
    page_on_plan, rescan, selected, unread_only, with_page, with_page_in,
};
use super::notebook_live_tests::by;
use super::notebook_page_tests::drawn;
use super::notebook_rows::{Item, relative};
use super::notebook_tree::{Key, NotebookTree};
use super::notebook_tree_tests::tree;
use super::tests::{app, real};
use gpui::{AppContext, Entity, VisualTestContext};
use notebook::{Complete, Entry, Index, Listed, Progress, Scope};
use runtime::spine::Reach;
use runtime::test_support::delta::change_to;
use std::fs;
use std::path::Path;
use std::sync::Arc;
use testkit::under;

fn shown(frame: &Entity<Frame>, work: &Path, cx: &mut VisualTestContext) -> Vec<(String, String)> {
    with_page(frame, cx, |p, _| {
        let title = |path: &Path| match p.snapshot.entry(path) {
            Some(Entry::Read(n)) => n.title.clone(),
            Some(Entry::Unread(_)) => "unread".to_string(),
            None => "gone".to_string(),
        };
        (p.order.keys().iter())
            .map(|k| (relative(work, k), title(k)))
            .collect()
    })
}

pub(super) fn listed(read: &Index, leave: &[&Path], add: &[&Path]) -> Arc<Index> {
    let unread = (read.listed())
        .map(|e| e.path().to_path_buf())
        .filter(|p| !leave.contains(&p.as_path()))
        .chain(add.iter().map(|p| p.to_path_buf()))
        .map(|path| Listed {
            path,
            modified: None,
        })
        .collect();
    let folders = read.folders_so_far().to_vec();
    let root = read.root().to_path_buf();
    let rules = Scope::Folder(root.clone()).scan(|| false).filter;
    let index = Index::partial(
        root,
        Progress::Listed,
        Vec::new(),
        unread,
        folders,
        Vec::new(),
    );
    Arc::new(index.with_rules(Arc::new(rules)))
}

#[test]
fn a_shown_list_holds_its_rows_while_its_notebook_reads_again_and_then_catches_up_in_place() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (frame, work, cx) = page_on_plan(&mut app, &real(&dir));
    with_page(&frame, cx, |p, cx| p.set_tree(false, cx));
    by(&frame, Key::Title, cx);
    let plan = runtime::encode_path(&under(&work, "meetings/plan.org"));
    with_page(&frame, cx, |p, cx| {
        p.list
            .update(cx, |l, cx| l.select(&plan.clone().into(), cx))
    });
    let before = shown(&frame, &work, cx);
    let notebook = with_page(&frame, cx, |p, _| p.notebook().clone());
    let read = notebook.read_with(cx, |n, _| n.snapshot());
    let emit = |from: &Index, to: Arc<Index>, cx: &mut VisualTestContext| {
        notebook.update(cx, |_, cx| cx.emit(change_to(from, to)));
        cx.run_until_parked();
    };

    let unread = listed(&read, &[], &[]);
    emit(&read, unread.clone(), cx);
    assert_eq!(
        shown(&frame, &work, cx),
        before,
        "nothing blanks or unreads"
    );
    assert_eq!(selected(&frame, cx), Some(plan.clone()));
    let (release, q2) = (under(&work, "release.org"), under(&work, "meetings/q2.org"));
    let changed = listed(&read, &[&release], &[&q2]);
    emit(&unread, changed.clone(), cx);
    assert_eq!(
        shown(&frame, &work, cx),
        before,
        "nor does a change while held"
    );

    fs::remove_file(&release).unwrap();
    fs::write(&q2, "#+title: Q2\n").unwrap();
    fs::write(under(&work, "meetings/standup.org"), "#+title: A standup\n").unwrap();
    let caught = Arc::new(Index::from(Complete::scan(&work)));
    emit(&changed, caught, cx);
    let caught_up = [
        ("hiring/2025/backend.org", "Interview notes"),
        ("meetings/q2.org", "Q2"),
        ("meetings/plan.org", "Quarterly planning"),
        ("meetings/standup.org", "A standup"),
    ];
    let caught_up: Vec<(String, String)> = (caught_up.iter())
        .map(|(k, t)| (k.to_string(), t.to_string()))
        .collect();
    assert_eq!(shown(&frame, &work, cx), caught_up);
    assert_eq!(selected(&frame, cx), Some(plan));
}

#[test]
fn a_held_list_stays_held_through_catching_up_until_its_rows_are_read() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (frame, work, cx) = page_on_plan(&mut app, &real(&dir));
    with_page(&frame, cx, |p, cx| p.set_tree(false, cx));
    by(&frame, Key::Title, cx);
    let plan = runtime::encode_path(&under(&work, "meetings/plan.org"));
    with_page(&frame, cx, |p, cx| {
        p.list
            .update(cx, |l, cx| l.select(&plan.clone().into(), cx))
    });
    let before = shown(&frame, &work, cx);
    let notebook = with_page(&frame, cx, |p, _| p.notebook().clone());
    let read = notebook.read_with(cx, |n, _| n.snapshot());
    let unread = listed(&read, &[], &[]);
    notebook.update(cx, |_, cx| cx.emit(change_to(&read, unread.clone())));
    cx.run_until_parked();

    let done = read.complete().unwrap();
    let backend = under(&work, "hiring/2025/backend.org");
    let read_one: Vec<_> = done
        .notes()
        .iter()
        .filter(|n| n.path == backend)
        .cloned()
        .collect();
    let unread_rest: Vec<_> = done
        .notes()
        .iter()
        .filter(|n| !n.heading && n.path != backend)
        .map(|n| Listed {
            path: n.path.clone(),
            modified: n.modified,
        })
        .collect();
    let catching_up = Arc::new(Index::partial(
        work.clone(),
        Progress::CatchingUp,
        read_one,
        unread_rest,
        done.folders().to_vec(),
        done.others().to_vec(),
    ));
    notebook.update(cx, |_, cx| cx.emit(change_to(&unread, catching_up.clone())));
    cx.run_until_parked();
    assert_eq!(shown(&frame, &work, cx), before);
    assert_eq!(selected(&frame, cx), Some(plan.clone()));

    notebook.update(cx, |_, cx| cx.emit(change_to(&catching_up, read)));
    cx.run_until_parked();
    assert_eq!(shown(&frame, &work, cx), before);
    assert_eq!(selected(&frame, cx), Some(plan));
}

#[test]
fn a_move_while_holding_survives_redraw_and_lands_in_place_on_catch_up() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (frame, work, cx) = page_on_plan(&mut app, &real(&dir));
    with_page(&frame, cx, |p, cx| p.set_tree(false, cx));
    by(&frame, Key::Title, cx);
    let (plan, q2) = (
        under(&work, "meetings/plan.org"),
        under(&work, "meetings/q2.org"),
    );
    let plan_id = runtime::encode_path(&plan);
    with_page(&frame, cx, |p, cx| {
        p.list
            .update(cx, |l, cx| l.select(&plan_id.clone().into(), cx))
    });
    let notebook = with_page(&frame, cx, |p, _| p.notebook().clone());
    let read = notebook.read_with(cx, |n, _| n.snapshot());
    let unread = listed(&read, &[], &[]);
    notebook.update(cx, |_, cx| cx.emit(change_to(&read, unread.clone())));
    cx.run_until_parked();

    let moved_unread = listed(&read, &[&plan], &[&q2]);
    let mut delta = change_to(&unread, moved_unread.clone());
    delta.moved = vec![(plan.clone(), q2.clone())];
    notebook.update(cx, |_, cx| cx.emit(delta));
    cx.run_until_parked();
    with_page(&frame, cx, |p, cx| p.show(cx));
    cx.run_until_parked();
    assert_eq!(selected(&frame, cx), Some(plan_id.clone()));
    assert!(drawn(cx, &format!("row-{plan_id}")));

    fs::rename(&plan, &q2).unwrap();
    let caught = Arc::new(Index::from(Complete::scan(&work)));
    notebook.update(cx, |_, cx| cx.emit(change_to(&moved_unread, caught)));
    cx.run_until_parked();
    let order: Vec<String> = shown(&frame, &work, cx)
        .into_iter()
        .map(|(p, _)| p)
        .collect();
    assert_eq!(
        order,
        [
            "hiring/2025/backend.org",
            "meetings/q2.org",
            "release.org",
            "meetings/standup.org",
        ]
    );
    let q2_id = runtime::encode_path(&q2);
    assert_eq!(selected(&frame, cx), Some(q2_id.clone()));
    assert!(drawn(cx, &format!("row-{q2_id}")));
}

#[test]
fn copy_link_and_rename_title_read_the_latest_snapshot_while_holding() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (frame, work, cx) = page_on_plan(&mut app, &real(&dir));
    tree(&frame, cx);
    let release = work.join("release.org");
    fs::write(
        &release,
        ":PROPERTIES:\n:ID: rel-1\n:END:\n#+title: Release checklist\n",
    )
    .unwrap();
    rescan(&frame, cx);
    let notebook = with_page(&frame, cx, |p, _| p.notebook().clone());
    let read = notebook.read_with(cx, |n, _| n.snapshot());
    let unread = listed(&read, &[], &[]);
    notebook.update(cx, |_, cx| cx.emit(change_to(&read, unread.clone())));
    cx.run_until_parked();
    let walking = Arc::new(Index::partial(
        work.clone(),
        Progress::Walking,
        vec![],
        vec![],
        vec![],
        vec![],
    ));
    notebook.update(cx, |_, cx| cx.emit(change_to(&unread, walking.clone())));
    cx.run_until_parked();
    let release_note: Vec<_> = (read.complete().unwrap().notes().iter())
        .filter(|n| n.path == release)
        .cloned()
        .collect();
    let refreshed = Arc::new(Index::partial(
        work.clone(),
        Progress::Walking,
        release_note,
        vec![],
        vec![],
        vec![],
    ));
    notebook.update(cx, |_, cx| cx.emit(change_to(&walking, refreshed)));
    cx.run_until_parked();

    cx.write_to_clipboard(gpui::ClipboardItem::new_string(String::new()));
    with_page(&frame, cx, |p, cx| p.copy_link_for_test(&release, cx));
    cx.run_until_parked();
    let got = cx.update(|_, cx| cx.read_from_clipboard().and_then(|c| c.text()));
    assert_eq!(got.as_deref(), Some("[[id:rel-1][Release checklist]]"));

    let release_id = runtime::encode_path(&release);
    with_page_in(&frame, cx, |p, w, cx| {
        p.start_rename_title(&release_id, w, cx)
    });
    cx.run_until_parked();
    assert_eq!(
        with_page(&frame, cx, |p, cx| p.list.read(cx).editing()).as_deref(),
        Some(release_id.as_str())
    );
}

#[test]
fn a_read_list_sorted_by_modified_holds_its_titles_and_tags_through_listed() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (frame, work, cx) = page_on_plan(&mut app, &real(&dir));
    with_page(&frame, cx, |p, cx| p.set_tree(false, cx));
    by(&frame, Key::Modified, cx);
    let notebook = with_page(&frame, cx, |p, _| p.notebook().clone());
    let read = notebook.read_with(cx, |n, _| n.snapshot());
    let unread = listed(&read, &[], &[]);
    notebook.update(cx, |_, cx| cx.emit(change_to(&read, unread)));
    cx.run_until_parked();
    let (title, tags) = with_page(&frame, cx, |p, _| {
        let entry = p
            .snapshot
            .entry(&under(&work, "meetings/plan.org"))
            .unwrap();
        let item = Item {
            entry,
            under: &p.folder,
        };
        (item.title().into_owned(), item.tags().to_vec())
    });
    assert_eq!(title, "Quarterly planning");
    assert_eq!(tags, ["planning", "q1"]);
}

#[test]
fn empty_waits_for_unread_notes_at_catching_up_and_ignores_blank_filters() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (frame, work, cx) = page_on_plan(&mut app, &real(&dir));
    with_page(&frame, cx, |p, cx| p.set_tree(false, cx));
    by(&frame, Key::Title, cx);
    let notebook = with_page(&frame, cx, |p, _| p.notebook().clone());
    let read = notebook.read_with(cx, |n, _| n.snapshot());
    let catching_up = Arc::new(unread_only(
        &work,
        Listed {
            path: under(&work, "meetings/plan.org"),
            modified: None,
        },
    ));
    notebook.update(cx, |_, cx| cx.emit(change_to(&read, catching_up)));
    cx.run_until_parked();
    for text in ["plan", "   "] {
        with_page_in(&frame, cx, |p, w, cx| {
            p.filter.update(cx, |f, cx| f.set_value(text, w, cx));
            p.resort(cx);
        });
        cx.run_until_parked();
        assert_eq!(with_page(&frame, cx, |p, cx| p.empty(cx)), "", "{text:?}");
    }
}

#[test]
fn pick_waits_through_catching_up_until_its_unread_note_is_read() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (frame, work, cx) = page_on_plan(&mut app, &real(&dir));
    let notebook = with_page(&frame, cx, |p, _| p.notebook().clone());
    let read = notebook.read_with(cx, |n, _| n.snapshot());
    let done = read.complete().unwrap();
    let backend = under(&work, "hiring/2025/backend.org");
    let plan = under(&work, "meetings/plan.org");
    let catching_up = Arc::new(Index::partial(
        work.clone(),
        Progress::CatchingUp,
        done.notes()
            .iter()
            .filter(|n| n.path == backend)
            .cloned()
            .collect(),
        vec![Listed {
            path: plan.clone(),
            modified: None,
        }],
        done.folders().to_vec(),
        done.others().to_vec(),
    ));
    let tab = with_page(&frame, cx, |p, _| p.tab.clone());
    let plan_id: gpui::SharedString = runtime::encode_path(&plan).into();
    let listing = Listing {
        tab,
        filter: String::new(),
        selected: Some(plan_id.clone()),
    };
    let reach = Reach {
        root: work.clone(),
        folder: work.clone(),
        inbox: work.clone(),
        tree: false,
    };
    let t = cx.update(|w, cx| {
        cx.new(|cx| {
            let mut t = NotebookTree::new(listing, reach, w, cx);
            t.sort = (Key::Title, false);
            t.snapshot = catching_up.clone();
            t.pick = Some(plan_id.clone());
            t.seed(cx);
            t
        })
    });
    cx.run_until_parked();
    notebook.update(cx, |_, cx| cx.emit(change_to(&catching_up, read)));
    cx.run_until_parked();
    assert_eq!(
        t.read_with(cx, |t, cx| t.list.read(cx).selected(cx)),
        Some(plan_id)
    );
}

#[test]
fn a_new_note_draft_follows_its_folder_moving_while_holding() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (frame, work, cx) = page_on_plan(&mut app, &real(&dir));
    tree(&frame, cx);
    by(&frame, Key::Tags, cx);
    let nb = with_page(&frame, cx, |p, _| p.notebook().clone());
    let read = nb.read_with(cx, |n, _| n.snapshot());
    let unread = listed(&read, &[], &[]);
    nb.update(cx, |_, cx| cx.emit(change_to(&read, unread.clone())));
    cx.run_until_parked();

    let meetings = work.join("meetings");
    with_page_in(&frame, cx, |p, w, cx| p.new_note(meetings.clone(), w, cx));
    cx.run_until_parked();
    let moved = under(&work, "archive/meetings");
    let mut delta = change_to(&unread, unread.clone());
    delta.moved = vec![(meetings, moved.clone())];
    nb.update(cx, |_, cx| cx.emit(delta));
    cx.run_until_parked();
    assert_eq!(
        with_page(&frame, cx, |p, _| p.pending_new_note.clone()),
        Some(moved.clone())
    );

    let mut hide = change_to(&unread, unread.clone());
    hide.moved = vec![(moved, under(&work, ".hidden/meetings"))];
    nb.update(cx, |_, cx| cx.emit(hide));
    cx.run_until_parked();
    assert_eq!(
        with_page(&frame, cx, |p, cx| (
            p.list.read(cx).editing(),
            p.pending_new_note.clone()
        )),
        (None, None)
    );
}

#[test]
fn an_index_change_while_dragging_over_a_row_does_not_panic() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (frame, work, cx) = page_on_plan(&mut app, &real(&dir));
    tree(&frame, cx);
    let plan = runtime::encode_path(&under(&work, "meetings/plan.org"));
    let at = |cx: &mut VisualTestContext, name: &str| {
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        cx.update(|_, cx| ui_kit::Controls::get(cx, name))
            .unwrap()
            .center()
    };
    let (from, to) = (at(cx, &format!("row-{plan}")), at(cx, "row-folder:hiring"));
    let none = gpui::Modifiers::none();
    cx.simulate_mouse_down(from, gpui::MouseButton::Left, none);
    cx.simulate_mouse_move(
        from + gpui::point(gpui::px(0.), gpui::px(6.)),
        gpui::MouseButton::Left,
        none,
    );
    cx.simulate_mouse_move(to, gpui::MouseButton::Left, none);
    cx.run_until_parked();
    let nb = with_page(&frame, cx, |p, _| p.notebook().clone());
    let snap = nb.read_with(cx, |n, _| n.snapshot());
    nb.update(cx, |_, cx| cx.emit(change_to(&snap, snap.clone())));
    cx.run_until_parked();
    cx.simulate_mouse_up(to, gpui::MouseButton::Left, none);
    cx.run_until_parked();
}

#[test]
fn a_move_and_removal_in_one_change_leaves_no_stale_key() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (frame, work, cx) = page_on_plan(&mut app, &real(&dir));
    with_page(&frame, cx, |p, cx| p.set_tree(false, cx));
    let (a, b) = (under(&work, "meetings/plan.org"), work.join("b.org"));
    let note = with_page(&frame, cx, |p, _| match p.snapshot.entry(&a) {
        Some(Entry::Read(n)) => n.clone(),
        _ => unreachable!(),
    });
    let mut idx = runtime::LiveIndex::new(notebook::Scope::Folder(work.clone()));
    let scan = idx.next_gen();
    let found = Listed {
        path: a.clone(),
        modified: None,
    };
    idx.apply_walk(scan, runtime::test_support::walked(&work, &[found]));
    idx.apply_changes(scan, vec![(a.clone(), vec![note])], Vec::new());
    idx.finish_scan(scan, &std::collections::HashSet::from([a.clone()]));
    let start = idx.take_delta().snapshot;
    with_page(&frame, cx, |p, cx| {
        p.snapshot = start;
        p.resort(cx);
    });
    idx.moved(&a, &b);
    idx.remove_under(&b);
    let delta = idx.take_delta();
    with_page(&frame, cx, |p, cx| p.on_index(&delta, cx));
    assert!(shown(&frame, &work, cx).is_empty());
    assert_eq!(with_page(&frame, cx, |p, cx| p.empty(cx)), "No notes yet.");
}
