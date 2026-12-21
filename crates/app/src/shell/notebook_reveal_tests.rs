use super::history::Listing;
use super::notebook_commands::NEW_NOTE_ID;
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
    for act in [
        "none",
        "sort",
        "filter",
        "tree",
        "new_note",
        "new_folder",
        "absent",
    ] {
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
                "new_folder" => p.new_folder(cold.clone(), w, cx),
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
            "new_folder" => Some("folder:Untitled folder".into()),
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
fn new_folder_during_a_walk_waits_for_the_load_and_opens_in_view() {
    let dir = tempfile::tempdir().unwrap();
    let root = real(&dir);
    let cold = root.join("cold");
    for i in 0..40 {
        fs::create_dir_all(cold.join(format!("a{i:02}"))).unwrap();
    }
    let mut app = app();
    let (frame, work, cx) = page_on_plan(&mut app, &root);
    set_tabs(vec![folder(work), folder(cold.clone())], cx);
    let pause = runtime::test_support::IoPause::before();
    cx.update(|w, cx| frame.update(cx, |f, cx| f.show_notebook_page(cold.clone(), w, cx)));
    cx.run_until_parked();
    pause.disarm();
    assert!(!with_page(&frame, cx, |p, cx| {
        p.known(&p.snapshot, &p.filter.read(cx).value())
    }));
    with_page_in(&frame, cx, |p, w, cx| p.new_folder(cold.clone(), w, cx));
    cx.run_until_parked();
    assert!(
        !drawn(cx, "row-folder:Untitled folder"),
        "nothing drawn before the first load"
    );
    drop(pause);
    cx.run_until_parked();
    let editing = with_page(&frame, cx, |p, cx| p.list.read(cx).editing());
    assert_eq!(editing.as_deref(), Some("folder:Untitled folder"));
    assert!(
        drawn(cx, "row-folder:Untitled folder"),
        "the new folder stays scrolled in view after the first load lands"
    );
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
fn deferred_new_folder_and_paste_rename_do_not_take_over_an_open_name_field() {
    let dir = tempfile::tempdir().unwrap();
    let root = real(&dir);
    let cold = root.join("cold");
    for i in 0..40 {
        fs::create_dir_all(cold.join(format!("a{i:02}"))).unwrap();
    }
    let mut app = app();
    let (frame, work, cx) = page_on_plan(&mut app, &root);
    set_tabs(vec![folder(work.clone()), folder(cold.clone())], cx);
    let pause = runtime::test_support::IoPause::before();
    cx.update(|w, cx| frame.update(cx, |f, cx| f.show_notebook_page(cold.clone(), w, cx)));
    cx.run_until_parked();
    pause.disarm();
    with_page_in(&frame, cx, |p, w, cx| {
        p.new_folder(cold.clone(), w, cx);
        p.new_note(cold.clone(), w, cx);
    });
    cx.run_until_parked();
    drop(pause);
    cx.run_until_parked();
    let state = with_page(&frame, cx, |p, cx| {
        (p.list.read(cx).editing(), p.pending_new_note.clone())
    });
    assert_eq!(state, (Some(NEW_NOTE_ID.into()), Some(cold.clone())));
    assert!(!cold.join("Untitled folder").exists());

    let cold2 = root.join("cold2");
    fs::create_dir_all(cold2.join("a00")).unwrap();
    set_tabs(vec![folder(work.clone()), folder(cold2.clone())], cx);
    let pause = runtime::test_support::IoPause::before();
    cx.update(|w, cx| frame.update(cx, |f, cx| f.show_notebook_page(cold2.clone(), w, cx)));
    cx.run_until_parked();
    pause.disarm();
    with_page_in(&frame, cx, |p, w, cx| {
        p.new_folder(cold2.clone(), w, cx);
        p.filter.update(cx, |f, cx| f.set_value("keep", w, cx));
        p.resort(cx);
    });
    drop(pause);
    cx.run_until_parked();
    assert_eq!(
        with_page(&frame, cx, |p, cx| p.filter.read(cx).value().to_string()),
        "keep"
    );
    assert!(!cold2.join("Untitled folder").exists());

    cx.update(|w, cx| frame.update(cx, |f, cx| f.show_notebook_page(work.clone(), w, cx)));
    cx.run_until_parked();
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
