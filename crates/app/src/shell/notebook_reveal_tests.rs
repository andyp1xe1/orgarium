use super::history::Listing;
use super::notebook_commands_tests::{page_on_plan, rescan, selected, with_page, with_page_in};
use super::notebook_page_tests::drawn;
use super::notebook_tree::{Key, NotebookTree};
use super::notebook_tree_tests::tree;
use super::tests::{app, folder, real};
use super::views_tests::set_tabs;
use gpui::{AppContext, VisualTestContext};
use notebook::{Index, Listed, Progress};
use runtime::spine::Reach;
use runtime::test_support::delta::change_to;
use std::fs;
use std::path::Path;
use std::sync::Arc;
use testkit::under;

#[test]
fn a_reveal_that_cannot_show_now_does_not_wait_or_rename_another_row() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (frame, work, cx) = page_on_plan(&mut app, &real(&dir));
    let plan = under(&work, "meetings/plan.org");
    let standup = under(&work, "meetings/standup.org");
    let standup_id = runtime::encode_path(&standup);
    let set_filter = |text: &str, cx: &mut VisualTestContext| {
        with_page_in(&frame, cx, |p, w, cx| {
            p.filter.update(cx, |f, cx| f.set_value(text, w, cx));
            p.resort(cx);
        });
        cx.run_until_parked();
    };
    with_page(&frame, cx, |p, cx| p.set_tree(false, cx));
    set_filter("standup", cx);
    with_page(&frame, cx, |p, cx| {
        p.list
            .update(cx, |l, cx| l.select(&standup_id.clone().into(), cx));
        p.reveal_note(&plan, cx);
    });
    set_filter("", cx);
    let after_filter = selected(&frame, cx);

    with_page(&frame, cx, |p, cx| {
        p.list
            .update(cx, |l, cx| l.select(&standup_id.clone().into(), cx));
    });
    let later = under(&work, "meetings/later.org");
    with_page(&frame, cx, |p, cx| p.reveal_note(&later, cx));
    fs::write(&later, "#+title: Later\n").unwrap();
    rescan(&frame, cx);
    let after_created = selected(&frame, cx);

    tree(&frame, cx);
    fs::write(under(&work, "hiring/release.org"), "").unwrap();
    rescan(&frame, cx);
    set_filter("standup", cx);
    let release = runtime::encode_path(&work.join("release.org"));
    with_page_in(&frame, cx, |p, w, cx| {
        p.hold(&release, super::paste::How::Copy, cx);
        p.paste(work.join("hiring"), w, cx);
    });
    cx.run_until_parked();
    cx.simulate_prompt_answer("Rename");
    cx.run_until_parked();
    let renamed = runtime::encode_path(&under(&work, "hiring/release 2.org"));
    let paste_edit = with_page(&frame, cx, |p, cx| p.list.read(cx).editing());
    assert_eq!(paste_edit.as_deref(), Some(renamed.as_str()));
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    with_page(&frame, cx, |p, cx| p.reveal_note(&standup, cx));
    cx.run_until_parked();
    let editing = with_page(&frame, cx, |p, cx| p.list.read(cx).editing());
    assert_eq!(
        (after_filter, after_created, editing),
        (Some(standup_id.clone()), Some(standup_id), None),
        "filtered reveal, absent reveal, and paste rename leave nothing behind"
    );
}

#[test]
fn a_pick_drops_if_the_user_acts_before_the_first_load_finishes() {
    let dir = tempfile::tempdir().unwrap();
    let root = real(&dir);
    let mut app = app();
    let (_, _, cx) = page_on_plan(&mut app, &root);
    for act in ["none", "sort", "filter", "tree", "new_note", "absent"] {
        let cold = root.join(format!("cold-{act}"));
        let plan = under(&cold, "meetings/plan.org");
        let later = under(&cold, "meetings/later.org");
        fs::create_dir_all(plan.parent().unwrap()).unwrap();
        fs::write(&plan, "#+title: Plan\n").unwrap();
        fs::write(under(&cold, "meetings/standup.org"), "#+title: Standup\n").unwrap();
        let plan_id: gpui::SharedString = runtime::encode_path(&plan).into();
        let tab = runtime::spine::Key::Notebook(cold.clone());
        let reach = Reach {
            root: cold.clone(),
            folder: cold.clone(),
            inbox: cold.clone(),
            tree: true,
        };
        let listing = Listing {
            tab,
            filter: String::new(),
            selected: Some(plan_id.clone()),
        };
        let pause = runtime::test_support::IoPause::before();
        let t = cx.update(|w, cx| cx.new(|cx| NotebookTree::new(listing, reach, w, cx)));
        cx.update(|w, cx| {
            t.update(cx, |p, cx| match act {
                "none" => {}
                "sort" => p
                    .list
                    .update(cx, |_, cx| cx.emit(ui_kit::ListEvent::Sort(0))),
                "filter" => {
                    p.filter.update(cx, |f, cx| f.set_value("plan", w, cx));
                    p.resort(cx);
                }
                "tree" => p.set_tree(false, cx),
                "new_note" => p.new_note(cold.clone(), w, cx),
                "absent" => p.reveal_note(&later, cx),
                _ => unreachable!(),
            })
        });
        cx.run_until_parked();
        drop(pause);
        cx.run_until_parked();
        if act == "absent" {
            fs::write(&later, "#+title: Later\n").unwrap();
            t.update(cx, |p, cx| {
                p.notebook().clone().update(cx, |nb, cx| {
                    nb.dispatch_watch_event(&runtime::WatchEvent::Rescan, cx)
                })
            });
            cx.run_until_parked();
        }
        let got = t.read_with(cx, |p, cx| p.list.read(cx).selected(cx));
        let want = match act {
            "none" => Some(plan_id),
            "new_note" => Some(super::notebook_commands::NEW_NOTE_ID.into()),
            _ => None,
        };
        assert_eq!(got, want, "{act}");
    }
}

#[test]
fn new_folder_discards_if_another_rename_is_waiting_when_it_finishes() {
    let dir = tempfile::tempdir().unwrap();
    let root = real(&dir);
    let mut app = app();
    let (frame, work, cx) = page_on_plan(&mut app, &root);
    let meetings = work.join("meetings");
    tree(&frame, cx);
    let plan = runtime::encode_path(&under(&work, "meetings/plan.org"));
    let pause = runtime::test_support::IoPause::before();
    with_page_in(&frame, cx, |p, w, cx| {
        p.new_folder(meetings.clone(), w, cx);
        p.start_rename_file(&plan, w, cx);
    });
    cx.run_until_parked();
    cx.simulate_input("plan2");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    pause.release();
    cx.run_until_parked();
    drop(pause);
    cx.run_until_parked();
    assert!(
        !meetings.join("Untitled folder").exists(),
        "a folder made while another rename waits is discarded"
    );
}

#[test]
fn new_folder_is_unavailable_during_a_walk_or_hold_and_opens_once_ready() {
    let dir = tempfile::tempdir().unwrap();
    let root = real(&dir);
    let cold = root.join("cold");
    for i in 0..40 {
        fs::create_dir_all(cold.join(format!("a{i:02}"))).unwrap();
    }
    let mut app = app();
    let (frame, work, cx) = page_on_plan(&mut app, &root);
    set_tabs(vec![folder(work.clone()), folder(cold.clone())], cx);
    let disabled = |cx: &mut VisualTestContext, id: &str| {
        cx.update(|w, _| w.refresh());
        cx.run_until_parked();
        cx.update(|_, cx| {
            cx.global::<ui_kit::Controls>()
                .buttons
                .get(id)
                .map(|b| b.disabled)
        })
    };
    let pause = runtime::test_support::IoPause::before();
    cx.update(|w, cx| frame.update(cx, |f, cx| f.show_notebook_page(cold.clone(), w, cx)));
    cx.run_until_parked();
    pause.disarm();
    assert_eq!(disabled(cx, "new-folder"), Some(true));
    with_page_in(&frame, cx, |p, w, cx| p.new_folder(cold.clone(), w, cx));
    cx.run_until_parked();
    assert!(!cold.join("Untitled folder").exists());

    drop(pause);
    cx.run_until_parked();
    assert_eq!(disabled(cx, "new-folder"), Some(false));
    with_page_in(&frame, cx, |p, w, cx| p.new_folder(cold.clone(), w, cx));
    cx.run_until_parked();
    assert_eq!(
        with_page(&frame, cx, |p, cx| p.list.read(cx).editing()).as_deref(),
        Some("folder:Untitled folder")
    );
    assert!(drawn(cx, "row-folder:Untitled folder"));
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();

    cx.update(|w, cx| frame.update(cx, |f, cx| f.show_notebook_page(work.clone(), w, cx)));
    cx.run_until_parked();
    tree(&frame, cx);
    let notebook = with_page(&frame, cx, |p, _| p.notebook().clone());
    let read = notebook.read_with(cx, |n, _| n.snapshot());
    let held = catching_up_with_unread_plan(&work, &read);
    notebook.update(cx, |_, cx| cx.emit(change_to(&read, held.clone())));
    cx.run_until_parked();
    assert_eq!(disabled(cx, "new-folder"), Some(true));
    with_page_in(&frame, cx, |p, w, cx| {
        p.show_menu(None, gpui::point(gpui::px(8.), gpui::px(8.)), w, cx);
    });
    assert_eq!(disabled(cx, "menu-New folder here"), Some(true));
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    with_page_in(&frame, cx, |p, w, cx| p.new_folder(work.clone(), w, cx));
    cx.run_until_parked();
    assert!(!work.join("Untitled folder").exists());

    notebook.update(cx, |_, cx| cx.emit(change_to(&held, read)));
    cx.run_until_parked();
    assert_eq!(disabled(cx, "new-folder"), Some(false));
}

fn catching_up_with_unread_plan(work: &Path, read: &Index) -> Arc<Index> {
    let done = read.complete().unwrap();
    let backend = under(work, "hiring/2025/backend.org");
    let plan = under(work, "meetings/plan.org");
    Arc::new(Index::partial(
        work.to_path_buf(),
        Progress::CatchingUp,
        done.notes()
            .iter()
            .filter(|n| n.path == backend)
            .cloned()
            .collect(),
        vec![Listed {
            path: plan,
            modified: None,
        }],
        done.folders().to_vec(),
        done.others().to_vec(),
    ))
}

#[test]
fn a_ready_reveal_and_a_keystroke_selection_each_drop_a_waiting_pick() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (frame, work, cx) = page_on_plan(&mut app, &real(&dir));
    let notebook = with_page(&frame, cx, |p, _| p.notebook().clone());
    let read = notebook.read_with(cx, |n, _| n.snapshot());
    let catching_up = catching_up_with_unread_plan(&work, &read);
    let backend = under(&work, "hiring/2025/backend.org");
    let plan = under(&work, "meetings/plan.org");
    let backend_id: gpui::SharedString = runtime::encode_path(&backend).into();
    let plan_id: gpui::SharedString = runtime::encode_path(&plan).into();

    let tab = with_page(&frame, cx, |p, _| p.tab.clone());
    let reach = Reach {
        root: work.clone(),
        folder: work.clone(),
        inbox: work.clone(),
        tree: false,
    };
    let t = cx.update(|w, cx| {
        cx.new(|cx| {
            let mut t = NotebookTree::new(Listing::of(tab), reach, w, cx);
            t.sort = (Key::Title, false);
            t.snapshot = catching_up.clone();
            t.seed(cx);
            t.reveal_note(&plan, cx);
            t.reveal_note(&backend, cx);
            t
        })
    });
    cx.run_until_parked();
    notebook.update(cx, |_, cx| cx.emit(change_to(&catching_up, read.clone())));
    cx.run_until_parked();
    assert_eq!(
        t.read_with(cx, |t, cx| t.list.read(cx).selected(cx)),
        Some(backend_id),
        "a ready reveal clears an earlier waiting pick"
    );

    with_page_in(&frame, cx, |p, w, cx| {
        p.set_tree(false, cx);
        p.sort = (Key::Title, false);
        p.snapshot = catching_up.clone();
        p.pick = Some(plan_id);
        p.seed(cx);
        p.list.update(cx, |l, cx| {
            l.clear_selection(cx);
            l.focus(w, cx);
        });
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("down");
    cx.run_until_parked();
    let mine = selected(&frame, cx);
    assert!(mine.is_some());
    notebook.update(cx, |_, cx| cx.emit(change_to(&catching_up, read)));
    cx.run_until_parked();
    assert_eq!(
        selected(&frame, cx),
        mine,
        "a keystroke selection drops a waiting pick"
    );
}

#[test]
fn paste_rename_does_not_take_over_an_open_name_field() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (frame, work, cx) = page_on_plan(&mut app, &real(&dir));
    tree(&frame, cx);
    fs::write(under(&work, "hiring/release.org"), "").unwrap();
    rescan(&frame, cx);
    let release = runtime::encode_path(&work.join("release.org"));
    let standup = runtime::encode_path(&under(&work, "meetings/standup.org"));
    with_page_in(&frame, cx, |p, w, cx| {
        p.hold(&release, super::paste::How::Copy, cx);
        p.paste(work.join("hiring"), w, cx);
    });
    cx.run_until_parked();
    let pause = runtime::test_support::IoPause::before();
    cx.simulate_prompt_answer("Rename");
    cx.run_until_parked();
    pause.disarm();
    with_page_in(&frame, cx, |p, w, cx| p.start_rename_file(&standup, w, cx));
    cx.run_until_parked();
    drop(pause);
    cx.run_until_parked();
    let editing = with_page(&frame, cx, |p, cx| p.list.read(cx).editing());
    assert_eq!(
        editing.as_deref(),
        Some(standup.as_str()),
        "a late paste Rename does not overwrite an open rename field"
    );
}

#[test]
fn a_cancelled_or_held_new_folder_mid_write_leaves_no_folder_on_disk() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (frame, work, cx) = page_on_plan(&mut app, &real(&dir));
    tree(&frame, cx);
    let meetings = work.join("meetings");
    let untitled = || -> usize {
        fs::read_dir(&meetings)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with("Untitled folder")
            })
            .count()
    };
    let start = |cx: &mut VisualTestContext| {
        let pause = runtime::test_support::IoPause::before();
        with_page_in(&frame, cx, |p, w, cx| p.new_folder(meetings.clone(), w, cx));
        cx.run_until_parked();
        pause.disarm();
        pause
    };
    let editing =
        |cx: &mut VisualTestContext| with_page(&frame, cx, |p, cx| p.list.read(cx).editing());

    let pause = start(cx);
    with_page_in(&frame, cx, |p, w, cx| {
        p.filter.update(cx, |f, cx| f.set_value("keep", w, cx));
        p.resort(cx);
    });
    drop(pause);
    cx.run_until_parked();
    assert_eq!((untitled(), editing(cx)), (0, None), "filter cancel");

    with_page_in(&frame, cx, |p, w, cx| {
        p.filter.update(cx, |f, cx| f.set_value("", w, cx));
        p.resort(cx);
    });
    cx.run_until_parked();

    let pause = start(cx);
    with_page_in(&frame, cx, |p, w, cx| p.new_folder(meetings.clone(), w, cx));
    cx.run_until_parked();
    drop(pause);
    cx.run_until_parked();
    assert_eq!(untitled(), 1, "second new_folder discards first");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(untitled(), 0);

    let pause = start(cx);
    let notebook = with_page(&frame, cx, |p, _| p.notebook().clone());
    let read = notebook.read_with(cx, |n, _| n.snapshot());
    let held = catching_up_with_unread_plan(&work, &read);
    let fired = std::rc::Rc::new(std::cell::Cell::new(false));
    let seen = fired.clone();
    let _hold = cx.update(|_, cx| {
        cx.subscribe(&notebook, move |nb, e: &runtime::IndexChanged, cx| {
            if !seen.replace(true) {
                let (from, next) = (e.snapshot.clone(), held.clone());
                nb.update(cx, |_, cx| cx.emit(change_to(&from, next)));
            }
        })
    });
    drop(pause);
    cx.run_until_parked();
    assert!(fired.get(), "hold started before naming");
    assert_eq!((untitled(), editing(cx)), (0, None), "mid-write hold");
}

#[test]
fn reveal_note_during_a_hold_selects_a_note_that_arrived_during_the_hold() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (frame, work, cx) = page_on_plan(&mut app, &real(&dir));
    with_page(&frame, cx, |p, cx| {
        p.set_tree(false, cx);
        p.sort = (Key::Title, false);
        p.resort(cx);
    });
    cx.run_until_parked();
    let notebook = with_page(&frame, cx, |p, _| p.notebook().clone());
    let read = notebook.read_with(cx, |n, _| n.snapshot());
    let fresh = under(&work, "meetings/fresh.org");
    fs::write(&fresh, "#+title: Fresh\n").unwrap();
    let after = Arc::new(Index::from(notebook::Complete::scan(&work)));
    let done = after.complete().unwrap();
    let plan = under(&work, "meetings/plan.org");
    let held = Arc::new(Index::partial(
        work.clone(),
        Progress::CatchingUp,
        done.notes()
            .iter()
            .filter(|n| n.path != plan)
            .cloned()
            .collect(),
        vec![Listed {
            path: plan,
            modified: None,
        }],
        done.folders().to_vec(),
        done.others().to_vec(),
    ));
    notebook.update(cx, |_, cx| cx.emit(change_to(&read, held.clone())));
    cx.run_until_parked();
    with_page(&frame, cx, |p, cx| p.reveal_note(&fresh, cx));
    notebook.update(cx, |_, cx| cx.emit(change_to(&held, after)));
    cx.run_until_parked();
    assert_eq!(selected(&frame, cx), Some(runtime::encode_path(&fresh)));
}
