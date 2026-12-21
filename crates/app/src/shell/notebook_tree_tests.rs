use super::files::{Spot, move_path};
use super::notebook_commands::NEW_NOTE_ID;
use super::notebook_commands_tests::{
    blur, page_on_plan, rescan, selected, with_page, with_page_in,
};
use super::registry::recent;
use super::report_tests::alerted;
use super::tests::{app, real};
use gpui::VisualTestContext;
use gpui::{Modifiers, MouseButton, point, px};
use runtime::CanonicalPath;
use runtime::test_support::delta::change_to;
use std::fs;
use std::path::Path;
use testkit::under;
use ui_kit::Controls;

pub(super) fn tree(frame: &gpui::Entity<super::frame::Frame>, cx: &mut VisualTestContext) {
    with_page(frame, cx, |p, cx| p.set_tree(true, cx));
    cx.run_until_parked();
}

#[test]
fn new_folder_goes_in_the_selected_folder_types_its_name_in_place_and_goes_on_blur() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (frame, work, cx) = page_on_plan(&mut app, &real(&dir));
    tree(&frame, cx);
    let meetings = work.join("meetings");
    with_page(&frame, cx, |p, cx| {
        p.list
            .update(cx, |l, cx| l.select(&"folder:meetings".into(), cx));
    });
    let target = with_page(&frame, cx, |p, cx| p.target_dir(cx));
    assert_eq!(target, meetings, "the selected folder takes what is new");
    let plan = runtime::encode_path(&meetings.join("plan.org"));
    for (in_tree, at, dir) in [
        (true, Some(plan.as_str()), &meetings),
        (true, None, &work),
        (false, Some(plan.as_str()), &work),
        (false, None, &work),
    ] {
        let got = with_page(&frame, cx, |p, cx| {
            p.set_tree(in_tree, cx);
            p.dir_at(at)
        });
        assert_eq!(&got, dir, "{at:?}, in the tree: {in_tree}");
    }
    with_page(&frame, cx, |p, cx| p.set_tree(true, cx));

    let filter = with_page(&frame, cx, |p, _| p.filter.clone());
    cx.update(|window, cx| filter.update(cx, |f, cx| f.set_value("standup", window, cx)));
    with_page(&frame, cx, |p, cx| p.new_folder(meetings.clone(), cx));
    cx.run_until_parked();
    assert!(meetings.join("Untitled folder").is_dir());
    assert_eq!(
        cx.update(|_, cx| filter.read(cx).value().to_string()),
        "",
        "the filter would hide it"
    );
    rescan(&frame, cx);
    let editing = with_page(&frame, cx, |p, cx| p.list.read(cx).editing());
    assert_eq!(editing.as_deref(), Some("folder:meetings/Untitled folder"));
    cx.simulate_input("Q2");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(meetings.join("Q2").is_dir() && !meetings.join("Untitled folder").exists());

    for leave in ["escape", "blur", "refused"] {
        with_page(&frame, cx, |p, cx| p.new_folder(meetings.clone(), cx));
        cx.run_until_parked();
        rescan(&frame, cx);
        match leave {
            "blur" => blur(cx),
            "refused" => {
                fs::create_dir(meetings.join("Q3")).unwrap();
                cx.simulate_input("Q3");
                cx.simulate_keystrokes("enter");
                cx.run_until_parked();
                cx.simulate_keystrokes("escape");
            }
            key => cx.simulate_keystrokes(key),
        }
        cx.run_until_parked();
        assert!(
            !meetings.join("Untitled folder").exists(),
            "{leave} leaves no folder"
        );
        let editing = with_page(&frame, cx, |p, cx| p.list.read(cx).editing());
        assert_eq!(editing, None, "{leave}");
    }
}

pub(super) fn drag(
    frame: &gpui::Entity<super::frame::Frame>,
    id: &str,
    onto: Option<&str>,
    cx: &mut VisualTestContext,
) -> Vec<String> {
    for row in [Some(id), onto].into_iter().flatten() {
        let row: gpui::SharedString = row.to_owned().into();
        with_page(frame, cx, |p, cx| {
            p.list.update(cx, |l, cx| l.select(&row, cx))
        });
    }
    let at = |cx: &mut VisualTestContext, name: &str| {
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        let bounds = cx.update(|_, cx| Controls::get(cx, name));
        bounds.unwrap_or_else(|| panic!("{name} is not drawn"))
    };
    let from = at(cx, &format!("row-{id}")).center();
    let none = Modifiers::none();
    cx.simulate_mouse_down(from, MouseButton::Left, none);
    cx.simulate_mouse_move(from + point(px(0.), px(6.)), MouseButton::Left, none);
    let to = match onto {
        Some(onto) => at(cx, &format!("row-{onto}")).center(),
        None => {
            let body = at(cx, "body");
            point(body.center().x, body.bottom() - px(4.))
        }
    };
    cx.simulate_mouse_move(to, MouseButton::Left, none);
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    let shown = cx.update(|_, cx| cx.global::<Controls>().shown.clone());
    let lit = shown.iter().filter(|n| n.starts_with("drop-"));
    let lit = lit.map(|n| n.to_string()).collect();
    cx.simulate_mouse_up(to, MouseButton::Left, none);
    cx.run_until_parked();
    lit
}

#[test]
fn notes_and_folders_move_with_the_recent_notes_and_open_notes_but_not_over_another() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (frame, work, cx) = page_on_plan(&mut app, &real(&dir));
    tree(&frame, cx);
    let plan = runtime::encode_path(&under(&work, "meetings/plan.org"));
    let lit = drag(&frame, &plan, Some("folder:hiring/2025"), cx);
    assert_eq!(lit, ["drop-folder:hiring/2025"]);
    let moved = under(&work, "hiring/2025/plan.org");
    assert!(moved.exists() && !under(&work, "meetings/plan.org").exists());
    assert_eq!(cx.update(|_, cx| recent(cx).caret_of(&moved)), Some(7));
    rescan(&frame, cx);
    assert_eq!(selected(&frame, cx), Some(runtime::encode_path(&moved)));
    assert_eq!(
        drag(&frame, &runtime::encode_path(&moved), None, cx),
        ["drop-top"]
    );
    assert!(work.join("plan.org").exists(), "and to the top");

    let standup = runtime::encode_path(&under(&work, "meetings/standup.org"));
    let lit = drag(&frame, "folder:hiring", Some("folder:meetings"), cx);
    let band = [format!("drop-{standup}"), "drop-folder:meetings".into()];
    assert_eq!(lit, band, "the folder with its rows");
    assert!(under(&work, "meetings/hiring/2025/backend.org").exists());
    fs::write(under(&work, "meetings/hiring/standup.org"), "").unwrap();
    drag(&frame, &standup, Some("folder:meetings/hiring"), cx);
    let asked = cx.pending_prompt().map(|(message, _)| message);
    assert_eq!(
        asked.as_deref(),
        Some("standup.org is there already"),
        "a name only the disk knew"
    );
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
    assert!(under(&work, "meetings/standup.org").exists());

    let open = CanonicalPath::resolve(&under(&work, "meetings/standup.org")).unwrap();
    cx.cx.update(|cx| crate::open_or_focus(open, cx));
    cx.run_until_parked();
    fs::create_dir(work.join("archive")).unwrap();
    rescan(&frame, cx);
    drag(&frame, "folder:meetings", Some("folder:archive"), cx);
    let moved_open = under(&work, "archive/meetings/standup.org");
    assert!(moved_open.exists() && !work.join("meetings").exists());
    assert!(
        cx.cx
            .update(|cx| super::registry::live_shell_at(&moved_open, cx).is_some()),
        "open note inside moved folder stays open at its new path"
    );
    drags_light_only_where_they_would_move(&frame, &work, cx);
}

fn drags_light_only_where_they_would_move(
    frame: &gpui::Entity<super::frame::Frame>,
    work: &std::path::Path,
    cx: &mut VisualTestContext,
) {
    fs::create_dir(under(work, "archive/meetings/archive")).unwrap();
    rescan(frame, cx);
    let plan = runtime::encode_path(&work.join("plan.org"));
    let release = runtime::encode_path(&work.join("release.org"));
    for (case, id, onto) in [
        ("into itself", "folder:archive", "folder:archive"),
        ("where it is", plan.as_str(), release.as_str()),
    ] {
        assert_eq!(
            drag(frame, id, Some(onto), cx),
            Vec::<String>::new(),
            "{case}"
        );
        assert!(!cx.has_pending_prompt(), "{case}");
    }
    assert!(under(work, "archive/meetings").is_dir() && work.join("plan.org").exists());
    let inner = "folder:archive/meetings/archive";
    assert_eq!(
        drag(frame, inner, None, cx),
        ["drop-top"],
        "over the folder that holds it"
    );
    assert_eq!(
        cx.pending_prompt(),
        Some(("archive is there already".into(), String::new()))
    );
    cx.simulate_prompt_answer("Keep both");
    cx.run_until_parked();
    assert!(work.join("archive 2").is_dir() && !under(work, "archive/meetings/archive").exists());
}

#[test]
fn a_list_draws_once_the_keys_it_sorts_and_filters_by_are_known() {
    use super::notebook_tree::Key::{Modified, Tags, Title};
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (frame, work, cx) = page_on_plan(&mut app, &real(&dir));
    let notebook = with_page(&frame, cx, |p, _| p.notebook().clone());
    let read = notebook.read_with(cx, |n, _| n.snapshot());
    let [walking, listed, rescanned] = partials(&work, &read.complete().unwrap());
    let id = |rel: &str| -> gpui::SharedString { runtime::encode_path(&under(&work, rel)).into() };
    let (plan, new) = (id("meetings/plan.org"), id("meetings/found.org"));
    let cases = [
        (&walking, true, Title, "", false, false),
        (&walking, false, Modified, "", false, false),
        (&listed, true, Title, "", true, false),
        (&listed, false, Title, "", false, false),
        (&listed, false, Modified, "", true, false),
        (&listed, false, Tags, "", false, false),
        (&listed, false, Modified, "plan", false, false),
        (&read, false, Title, "", true, false),
        (&read, false, Modified, "plan", true, false),
        (&rescanned, false, Title, "", true, false),
        (&rescanned, false, Modified, "", true, true),
    ];
    let mut last = read.clone();
    for (snap, in_tree, key, filter, shows, shows_new) in cases {
        let change = change_to(&last, snap.clone());
        last = snap.clone();
        notebook.update(cx, |_, cx| cx.emit(change));
        with_page_in(&frame, cx, |p, window, cx| {
            p.set_tree(in_tree, cx);
            let at = p.view.keys().iter().position(|k| *k == key).unwrap();
            p.list
                .update(cx, |_, cx| cx.emit(ui_kit::ListEvent::Sort(at)));
            p.filter.update(cx, |f, cx| f.set_value(filter, window, cx));
        });
        cx.run_until_parked();
        let drawn = |row: &gpui::SharedString, cx: &mut VisualTestContext| {
            with_page(&frame, cx, |p, cx| {
                p.show(cx);
                p.list.update(cx, |l, cx| {
                    l.clear_selection(cx);
                    l.select(row, cx);
                });
                p.list.read(cx).selected(cx).is_some()
            })
        };
        let case = format!("{key:?} in the tree {in_tree}, filter {filter:?}");
        assert_eq!(drawn(&plan, cx), shows, "{case}, {:?}", snap.progress());
        assert_eq!(
            drawn(&new, cx),
            shows_new,
            "{case}, a note found by a rescan"
        );
        let empty = with_page(&frame, cx, |p, cx| p.empty(cx));
        if !shows {
            assert_eq!(empty, "", "{case}");
        }
        if snap.progress() == notebook::Progress::Listed && !in_tree && key == Modified {
            let (title, tags) = with_page(&frame, cx, |p, _| {
                let entry = p.snapshot.entry(&under(&work, "meetings/plan.org"));
                let n = super::notebook_rows::Item {
                    entry: entry.unwrap(),
                    under: &p.folder,
                };
                (n.title().into_owned(), n.tags().to_vec())
            });
            assert_eq!(title, "plan", "unread note shows its file name as title");
            assert!(tags.is_empty(), "unread note shows no tags");
        }
    }
}

fn partials(work: &Path, done: &notebook::Complete) -> [std::sync::Arc<notebook::Index>; 3] {
    use notebook::{Index, Listed, Progress};
    let walked = |n: &std::sync::Arc<notebook::Note>| Listed {
        path: n.path.clone(),
        modified: n.modified,
    };
    let from_walk = done.notes().iter().filter(|n| !n.heading).map(walked);
    let found = Listed {
        path: under(work, "meetings/found.org"),
        modified: None,
    };
    let at = |progress, read: &[std::sync::Arc<notebook::Note>], unread| {
        let (root, folders, others) = (
            work.to_path_buf(),
            done.folders().to_vec(),
            done.others().to_vec(),
        );
        std::sync::Arc::new(Index::partial(
            root,
            progress,
            read.to_vec(),
            unread,
            folders,
            others,
        ))
    };
    [
        at(Progress::Walking, &[], Vec::new()),
        at(Progress::Listed, &[], from_walk.collect()),
        at(Progress::CatchingUp, done.notes(), vec![found]),
    ]
}

pub(super) fn move_now(work: &Path, from: &Path, to: &Path, cx: &mut VisualTestContext) {
    let (root, from, to) = (work.to_path_buf(), from.to_path_buf(), to.to_path_buf());
    let done = std::rc::Rc::new(std::cell::Cell::new(None));
    let put = done.clone();
    cx.update(|_, cx| {
        let task = move_path(root, from, Spot::Exact(to), runtime::Links::AsWritten, cx);
        cx.spawn(async move |_| put.set(Some(task.await.is_ok())))
            .detach();
    });
    cx.run_until_parked();
    assert_eq!(done.get(), Some(true), "the move went through");
}

fn marked(cx: &mut VisualTestContext, name: &str) -> bool {
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    cx.update(|_, cx| (cx.global::<Controls>().marks.iter()).any(|(n, _)| n.as_ref() == name))
}

#[test]
fn a_new_note_being_named_follows_its_folder_moving() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (frame, work, cx) = page_on_plan(&mut app, &real(&dir));
    tree(&frame, cx);
    let meetings = work.join("meetings");
    with_page_in(&frame, cx, |p, w, cx| p.new_note(meetings.clone(), w, cx));
    cx.run_until_parked();
    move_now(&work, &meetings, &work.join("meet"), cx);
    let editing = with_page(&frame, cx, |p, cx| p.list.read(cx).editing());
    assert_eq!(editing.as_deref(), Some(NEW_NOTE_ID));
    cx.simulate_input("Hello");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(alerted(cx), None);
    assert!(!meetings.exists(), "the moved folder is not made again");
}

#[test]
fn the_current_note_moved_out_of_the_tree_is_no_longer_marked_there() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (frame, work, cx) = page_on_plan(&mut app, &real(&dir));
    let plan = under(&work, "meetings/plan.org");
    let id = format!("row-{}", runtime::encode_path(&plan));
    with_page(&frame, cx, |p, cx| p.reveal_note(&plan, cx));
    cx.run_until_parked();
    blur(cx);
    assert!(marked(cx, &id), "the current note is marked");
    let outside = dir.path().join("elsewhere");
    fs::create_dir_all(&outside).unwrap();
    let outside = outside.canonicalize().unwrap().join("plan.org");
    move_now(&work, &plan, &outside, cx);
    fs::write(&plan, "#+title: A new plan\n").unwrap();
    rescan(&frame, cx);
    blur(cx);
    assert!(
        !marked(cx, &id),
        "a new note at the old path is not the current one"
    );
}

#[test]
fn new_folder_with_no_filter_keeps_live_note_order() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (frame, work, cx) = page_on_plan(&mut app, &real(&dir));
    tree(&frame, cx);
    let touch = |rel: &str, secs: i64| {
        let f = fs::File::options()
            .write(true)
            .open(under(&work, rel))
            .unwrap();
        let now = std::time::SystemTime::now();
        let at = match secs < 0 {
            true => now - std::time::Duration::from_secs(secs.unsigned_abs()),
            false => now + std::time::Duration::from_secs(secs as u64),
        };
        f.set_modified(at).unwrap();
    };
    touch("meetings/standup.org", -5000);
    touch("meetings/plan.org", -1000);
    rescan(&frame, cx);
    with_page(&frame, cx, |p, cx| {
        p.sort = (super::notebook_tree::Key::Modified, false);
        p.resort(cx);
    });
    cx.run_until_parked();
    let meetings = |cx: &mut VisualTestContext| -> Vec<String> {
        with_page(&frame, cx, |p, _| {
            (p.order.keys().iter())
                .map(|k| super::notebook_rows::relative(&work, k))
                .filter(|k| k.starts_with("meetings/"))
                .collect()
        })
    };
    assert_eq!(meetings(cx), ["meetings/standup.org", "meetings/plan.org"]);
    touch("meetings/standup.org", 5000);
    rescan(&frame, cx);
    assert_eq!(meetings(cx), ["meetings/standup.org", "meetings/plan.org"]);
    with_page(&frame, cx, |p, cx| p.new_folder(work.join("meetings"), cx));
    cx.run_until_parked();
    assert_eq!(meetings(cx), ["meetings/standup.org", "meetings/plan.org"]);
}

#[test]
fn a_new_note_draft_cancels_when_its_folder_moves_out_or_to_a_hidden_folder() {
    for hidden in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let root = real(&dir);
        let mut app = app();
        let (frame, work, cx) = page_on_plan(&mut app, &root);
        tree(&frame, cx);
        let meetings = work.join("meetings");
        with_page_in(&frame, cx, |p, w, cx| p.new_note(meetings.clone(), w, cx));
        cx.run_until_parked();
        let dest = match hidden {
            true => {
                fs::create_dir(work.join(".hidden")).unwrap();
                under(&work, ".hidden/meetings")
            }
            false => {
                let other = root.join("other");
                fs::create_dir_all(&other).unwrap();
                other.join("meetings")
            }
        };
        move_now(&work, &meetings, &dest, cx);
        let state = with_page(&frame, cx, |p, cx| {
            (p.list.read(cx).editing(), p.pending_new_note.clone())
        });
        assert_eq!(state, (None, None), "hidden={hidden}");
    }
}

#[test]
fn a_folder_moved_out_of_the_notebook_clears_its_expanded_state() {
    let dir = tempfile::tempdir().unwrap();
    let root = real(&dir);
    let mut app = app();
    let (frame, work, cx) = page_on_plan(&mut app, &root);
    tree(&frame, cx);
    let plan = runtime::encode_path(&under(&work, "meetings/plan.org"));
    with_page(&frame, cx, |p, cx| {
        p.list.update(cx, |l, cx| l.select(&plan.into(), cx));
    });
    assert!(with_page(&frame, cx, |p, cx| {
        p.list.read(cx).is_expanded("folder:meetings")
    }));
    let outside = root.join("other");
    fs::create_dir_all(&outside).unwrap();
    move_now(&work, &work.join("meetings"), &outside.join("meetings"), cx);
    assert!(!with_page(&frame, cx, |p, cx| {
        p.list.read(cx).is_expanded("folder:meetings")
    }));
}
