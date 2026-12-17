use super::frame::{Frame, Shown};
use super::notebook_page_tests::{dashboard, notebook, open_first_notebook, shows_notebook};
use super::notebook_tree::NotebookTree;
use super::registry::{recent, set_bin_for_test, set_recent_file_for_test};
use super::report_tests::alerted;
use super::tests::{app, real, under};
use gpui::{Entity, TestAppContext, VisualTestContext};
use runtime::{CanonicalPath, WatchEvent};
use std::fs;
use std::path::{Path, PathBuf};
use ui_kit::Controls;

pub(super) fn page_on_plan<'a>(
    app: &'a mut TestAppContext,
    root: &Path,
) -> (Entity<Frame>, PathBuf, &'a mut VisualTestContext) {
    let work = notebook(root);
    let plan = under(&work, "meetings/plan.org");
    let file = root.join("recent");
    fs::write(&file, format!("7\t{}\n", plan.display())).unwrap();
    let bin = root.join("bin");
    fs::create_dir_all(&bin).unwrap();
    app.update(|cx| {
        crate::init(cx);
        set_recent_file_for_test(file, cx);
        set_bin_for_test(bin, cx);
    });
    let (frame, cx) = dashboard(app, &work);
    open_first_notebook(cx);
    assert!(shows_notebook(cx));
    let id = runtime::encode_path(&plan);
    let list = with_page(&frame, cx, |p, _| p.list.clone());
    cx.update(|window, cx| {
        list.update(cx, |l, cx| {
            l.select(&id.into(), cx);
            l.focus(window, cx);
        })
    });
    cx.run_until_parked();
    (frame, work, cx)
}

pub(super) fn with_page<R>(
    frame: &Entity<Frame>,
    cx: &mut VisualTestContext,
    f: impl FnOnce(&mut NotebookTree, &mut gpui::Context<NotebookTree>) -> R,
) -> R {
    let tree = frame.read_with(cx, |f, cx| match &f.shown {
        Shown::Notebook(p) => p.read(cx).tree.clone(),
        _ => panic!("the window shows no notebook"),
    });
    tree.update(cx, f)
}

pub(super) fn with_page_in<R>(
    frame: &Entity<Frame>,
    cx: &mut VisualTestContext,
    f: impl FnOnce(&mut NotebookTree, &mut gpui::Window, &mut gpui::Context<NotebookTree>) -> R,
) -> R {
    let tree = with_page(frame, cx, |_, cx| cx.entity());
    cx.update(|window, cx| tree.update(cx, |t, cx| f(t, window, cx)))
}

pub(super) fn rescan(frame: &Entity<Frame>, cx: &mut VisualTestContext) {
    with_page(frame, cx, |p, cx| {
        p.notebook().clone().update(cx, |nb, cx| {
            nb.dispatch_watch_event(&WatchEvent::Rescan, cx)
        })
    });
    cx.run_until_parked();
}

pub(super) fn blur(cx: &mut VisualTestContext) {
    cx.update(|window, _| {
        window.activate_window();
        window.refresh();
    });
    cx.run_until_parked();
    cx.update(|window, cx| window.blur(cx));
    cx.run_until_parked();
}

pub(super) fn selected(frame: &Entity<Frame>, cx: &mut VisualTestContext) -> Option<String> {
    with_page(frame, cx, |p, cx| {
        p.list.read(cx).selected(cx).map(|s| s.to_string())
    })
}

#[test]
fn f2_renames_file_in_tree_view_and_title_in_list_view_independently() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (frame, work, cx) = page_on_plan(&mut app, &real(&dir));
    cx.simulate_keystrokes("f2");
    cx.simulate_input("Q1 plan");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let renamed = under(&work, "meetings/Q1 plan.org");
    assert!(renamed.exists() && !under(&work, "meetings/plan.org").exists());
    assert!(
        fs::read_to_string(&renamed)
            .unwrap()
            .starts_with("#+title: Quarterly planning\n"),
        "renaming the file leaves #+title: intact"
    );
    assert_eq!(alerted(cx), None);
    let kept = cx.update(|_, cx| recent(cx).caret_of(&renamed));
    assert_eq!(kept, Some(7), "the recent notes follow, with the caret");
    assert_eq!(selected(&frame, cx), Some(runtime::encode_path(&renamed)));

    with_page(&frame, cx, |p, cx| p.set_tree(false, cx));
    cx.run_until_parked();
    let id = runtime::encode_path(&renamed);
    with_page(&frame, cx, |p, cx| {
        p.list.update(cx, |l, cx| l.select(&id.into(), cx));
    });
    cx.simulate_keystrokes("f2");
    cx.simulate_input("Q2 roadmap");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(renamed.exists(), "editing title never renames the file");
    assert!(
        fs::read_to_string(&renamed)
            .unwrap()
            .starts_with("#+title: Q2 roadmap\n")
    );
    assert_eq!(alerted(cx), None);

    let standup_id = runtime::encode_path(&under(&work, "meetings/standup.org"));
    with_page_in(&frame, cx, |p, w, cx| {
        p.rename_file_only = false;
        p.rename(&standup_id, "Daily standup", w, cx);
    });
    cx.run_until_parked();
    assert!(
        under(&work, "meetings/standup.org").exists(),
        "no silent filename sync"
    );
    assert_eq!(
        fs::read_to_string(under(&work, "meetings/standup.org")).unwrap(),
        "#+title: Daily standup\n"
    );
}

type Start = fn(&mut NotebookTree, &mut gpui::Window, &mut gpui::Context<NotebookTree>);
type Naming = (
    Start,
    &'static str,
    Option<&'static str>,
    Result<&'static str, String>,
);

pub(super) fn field_error(cx: &mut VisualTestContext) -> Option<String> {
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    cx.update(|_, cx| {
        let c = cx.global::<Controls>();
        let error = c.texts.get("prompt-field-error");
        let error = error.filter(|_| c.drawn.contains_key("prompt-field-error"));
        error.map(|e| e.to_string())
    })
}

#[test]
fn the_app_refuses_names_that_will_not_do_or_are_taken_and_the_disk_s_refusal_reaches_the_field() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (frame, work, cx) = page_on_plan(&mut app, &real(&dir));
    let file: Start = |p, w, cx| {
        let id = runtime::encode_path(&p.folder.join("meetings").join("plan.org"));
        p.start_rename_file(&id, w, cx)
    };
    let upper: Start = |p, w, cx| {
        let id = runtime::encode_path(&p.folder.join("meetings").join("PLAN.org"));
        p.start_rename_file(&id, w, cx)
    };
    let title: Start = |p, w, cx| {
        let id = runtime::encode_path(&p.folder.join("meetings").join("plan.org"));
        p.start_rename_title(&id, w, cx)
    };
    let folder: Start = |p, w, cx| p.start_rename("folder:meetings", w, cx);
    let note: Start = |p, w, cx| p.new_note(p.folder.join("meetings"), w, cx);
    fs::write(work.join("notes.txt"), "").unwrap();
    rescan(&frame, cx);
    with_page_in(&frame, cx, title);
    cx.run_until_parked();
    let editing = |cx: &mut VisualTestContext| {
        with_page(&frame, cx, |p, cx| p.list.read(cx).editing().is_some())
    };
    assert!(editing(cx), "the title prompt opens");
    cx.simulate_input("  ");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(
        (field_error(cx), alerted(cx), editing(cx)),
        (None, None, false),
        "an empty title cancels"
    );
    let taken = |name: &str| Err(format!("{name} is there already"));
    let cases: [Naming; 10] = [
        (file, "a:b", None, Err("A name cannot hold ':'.".into())),
        (
            file,
            "nul",
            None,
            Err("Windows keeps the name \"nul\" for itself.".into()),
        ),
        (file, "Standup", None, taken("Standup.org")),
        (folder, "notes.txt", None, taken("notes.txt")),
        (note, "plan", None, taken("plan.org")),
        (
            file,
            "later",
            Some("meetings/later.org"),
            taken("later.org"),
        ),
        (
            note,
            "fresh",
            Some("meetings/fresh.org"),
            taken("fresh.org"),
        ),
        (file, "PLAN", None, Ok("meetings/PLAN.org")),
        (upper, "PLAN", None, Ok("meetings/PLAN.org")),
        (folder, "Meetings", None, Ok("Meetings/PLAN.org")),
    ];
    for (how, typed, on_disk, want) in cases {
        with_page_in(&frame, cx, how);
        cx.run_until_parked();
        cx.simulate_input(typed);
        if let Some(there) = on_disk {
            fs::write(under(&work, there), "").unwrap();
        }
        cx.simulate_keystrokes("enter");
        let editing = with_page(&frame, cx, |p, cx| p.list.read(cx).editing().is_some());
        assert_eq!(alerted(cx), None, "{typed}");
        match want {
            Err(why) => {
                assert_eq!(field_error(cx), Some(why), "{typed}");
                assert!(editing, "{typed}: the field stays");
                cx.simulate_keystrokes("escape");
                cx.run_until_parked();
            }
            Ok(landed) => {
                assert!(!editing, "{typed}");
                rescan(&frame, cx);
                let there = under(&work, landed);
                let names = fs::read_dir(there.parent().unwrap()).unwrap();
                assert!(names.flatten().any(|e| e.path() == there), "{landed}");
            }
        }
    }
    let plan = runtime::encode_path(&under(&work, "Meetings/PLAN.org"));
    with_page_in(&frame, cx, |p, w, cx| p.rename(&plan, "standup", w, cx));
    let said = alerted(cx);
    assert_eq!(
        said.as_deref(),
        Some("standup.org is there already"),
        "no field"
    );
    with_page_in(&frame, cx, |p, w, cx| {
        p.rename("folder:Meetings", "calls", w, cx)
    });
    cx.run_until_parked();
    let moved = under(&work, "calls/PLAN.org");
    assert!(moved.exists() && !work.join("Meetings").exists());
    assert_eq!(cx.update(|_, cx| recent(cx).caret_of(&moved)), Some(7));
    let left = fs::read_dir(work.join("calls")).unwrap().count();
    assert_eq!(left, 4, "nothing made by what was refused");
}

#[test]
fn delete_sends_a_note_to_the_trash_and_off_the_recent_notes() {
    let dir = tempfile::tempdir().unwrap();
    let root = real(&dir);
    let mut app = app();
    let (_, work, cx) = page_on_plan(&mut app, &root);
    cx.simulate_keystrokes("delete");
    cx.run_until_parked();
    assert!(!under(&work, "meetings/plan.org").exists());
    assert!(under(&root, "bin/plan.org").exists(), "it is in the trash");
    assert!(cx.update(|_, cx| recent(cx).0.is_empty()));
}

#[test]
fn an_open_note_can_be_renamed_moved_and_trashed_with_links_rewritten() {
    let dir = tempfile::tempdir().unwrap();
    let root = real(&dir);
    let mut app = app();
    let (frame, work, cx) = page_on_plan(&mut app, &root);
    let standup = under(&work, "meetings/standup.org");
    let release = "#+title: Release checklist\nSee [[file:meetings/standup.org][Standup]].\n";
    fs::write(work.join("release.org"), release).unwrap();
    let back = "#+title: Standup\nBack to [[file:../release.org][Release]].\n";
    fs::write(&standup, back).unwrap();
    rescan(&frame, cx);

    let open = CanonicalPath::resolve(&standup).unwrap();
    cx.cx.update(|cx| crate::open_or_focus(open, cx));
    cx.run_until_parked();
    let standup_id = runtime::encode_path(&standup);
    with_page_in(&frame, cx, |p, w, cx| {
        p.rename_file_only = true;
        p.rename(&standup_id, "Daily sync", w, cx);
    });
    cx.run_until_parked();
    let daily = under(&work, "meetings/Daily sync.org");
    assert!(daily.exists() && !under(&work, "meetings/standup.org").exists());
    assert_eq!(alerted(cx), None);
    assert!(
        fs::read_to_string(work.join("release.org"))
            .unwrap()
            .contains("[[file:meetings/Daily sync.org][Standup]]"),
        "closed incoming link rewritten"
    );
    let open_paths = cx.cx.update(|cx| {
        let shells = super::registry::open_notes(None, cx).into_iter();
        let path = |s: gpui::Entity<super::Shell>| s.read(cx).path.as_path().to_path_buf();
        shells.map(|(_, s)| path(s)).collect::<Vec<_>>()
    });
    assert_eq!(
        open_paths,
        std::slice::from_ref(&daily),
        "open window rebound to new path"
    );

    let daily_id = runtime::encode_path(&daily);
    with_page_in(&frame, cx, |p, w, cx| {
        p.hold(&daily_id, super::paste::How::Cut, cx);
        p.paste(p.dir_at(Some("folder:hiring/2025")), w, cx)
    });
    cx.run_until_parked();
    let moved = under(&work, "hiring/2025/Daily sync.org");
    assert!(moved.exists() && !daily.exists());
    assert!(
        fs::read_to_string(work.join("release.org"))
            .unwrap()
            .contains("[[file:hiring/2025/Daily sync.org][Standup]]"),
        "incoming link updated after move"
    );
    let open_text = cx.cx.update(|cx| {
        let shell = super::registry::live_shell_at(&moved, cx).expect("still open at moved path");
        shell.read(cx).page.read(cx).text().to_owned()
    });
    assert!(
        open_text.contains("[[file:../../release.org][Release]]"),
        "outgoing relative link rewritten live in open note: {open_text}"
    );

    let moved_id = runtime::encode_path(&moved);
    with_page(&frame, cx, |p, cx| p.trash(&moved_id, cx));
    cx.run_until_parked();
    assert!(!moved.exists());
    assert!(under(&root, "bin/Daily sync.org").exists());
    assert!(
        cx.cx
            .update(|cx| super::registry::open_notes(None, cx).is_empty())
    );
}

#[test]
fn new_note_names_in_place_cancels_on_escape_or_blur_and_creates_with_title_on_enter() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (frame, work, cx) = page_on_plan(&mut app, &real(&dir));
    let tree = frame.read_with(cx, |f, cx| match &f.shown {
        Shown::Notebook(p) => p.read(cx).tree.clone(),
        _ => unreachable!(),
    });
    cx.update(|window, cx| tree.update(cx, |p, cx| p.new_note(work.clone(), window, cx)));
    cx.run_until_parked();
    assert_eq!(
        with_page(&frame, cx, |p, cx| p.list.read(cx).editing()).as_deref(),
        Some(super::notebook_commands::NEW_NOTE_ID)
    );
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(!work.join("Untitled.org").exists());
    assert_eq!(
        with_page(&frame, cx, |p, _| p.pending_new_note.clone()),
        None
    );

    cx.update(|window, cx| tree.update(cx, |p, cx| p.new_note(work.clone(), window, cx)));
    cx.run_until_parked();
    cx.simulate_input("Stray");
    blur(cx);
    assert!(!work.join("Stray.org").exists(), "a blur cancels");
    assert_eq!(
        with_page(&frame, cx, |p, cx| p.list.read(cx).editing()),
        None
    );
    assert_eq!(
        with_page(&frame, cx, |p, _| p.pending_new_note.clone()),
        None
    );

    cx.update(|window, cx| tree.update(cx, |p, cx| p.new_note(work.clone(), window, cx)));
    cx.run_until_parked();
    cx.simulate_input("Sprint plan");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let created = work.join("Sprint plan.org");
    let shown = frame.read_with(cx, |f, cx| {
        f.shell().map(|s| s.read(cx).path.as_path().to_path_buf())
    });
    assert_eq!(shown, Some(created.clone()));
    assert_eq!(
        fs::read_to_string(&created).unwrap(),
        "#+title: Sprint plan\n\n"
    );
}

#[test]
fn copy_link_links_by_id_when_a_note_has_one_and_else_by_its_file() {
    let dir = tempfile::tempdir().unwrap();
    let root = real(&dir);
    let mut app = app();
    let (frame, work, cx) = page_on_plan(&mut app, &root);
    let release = work.join("release.org");
    fs::write(
        &release,
        ":PROPERTIES:\n:ID: rel-1\n:END:\n#+title: Release checklist\n",
    )
    .unwrap();
    rescan(&frame, cx);
    let copy = |path: &Path, cx: &mut VisualTestContext| {
        let path = path.to_path_buf();
        with_page(&frame, cx, |p, cx| p.copy_link_for_test(&path, cx));
        cx.run_until_parked();
        cx.update(|_, cx| cx.read_from_clipboard().and_then(|c| c.text()))
    };
    assert_eq!(
        copy(&release, cx).as_deref(),
        Some("[[id:rel-1][Release checklist]]")
    );
    let plan = copy(&under(&work, "meetings/plan.org"), cx).unwrap();
    assert!(
        plan.starts_with("[[file:")
            && plan.ends_with("meetings/plan.org][Quarterly planning]]")
            && !plan.contains('\\'),
        "{plan}"
    );

    let notebook = with_page(&frame, cx, |p, _| p.notebook().clone());
    let walked = notebook::Listed {
        path: release.clone(),
        modified: None,
    };
    let unread = unread_only(&work, walked);
    cx.write_to_clipboard(gpui::ClipboardItem::new_string(String::new()));
    notebook.update(cx, |_, cx| cx.emit(std::sync::Arc::new(unread)));
    assert_eq!(
        copy(&release, cx).as_deref(),
        Some("[[id:rel-1][Release checklist]]"),
        "a note listed but not read is read before its link is made"
    );

    let gone = work.join("gone.org");
    let walked = notebook::Listed {
        path: gone.clone(),
        modified: None,
    };
    let unread = unread_only(&work, walked);
    cx.write_to_clipboard(gpui::ClipboardItem::new_string(String::new()));
    notebook.update(cx, |_, cx| cx.emit(std::sync::Arc::new(unread)));
    let copied = copy(&gone, cx).unwrap_or_default();
    assert!(
        copied.is_empty(),
        "nothing is made for a note gone: {copied}"
    );
}

#[test]
fn a_rename_waiting_for_its_note_to_be_read_gives_way_to_a_name_typed_meanwhile() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (frame, work, cx) = page_on_plan(&mut app, &real(&dir));
    let plan = under(&work, "meetings/plan.org");
    let walked = notebook::Listed {
        path: plan.clone(),
        modified: None,
    };
    let unread = unread_only(&work, walked);
    let notebook = with_page(&frame, cx, |p, _| p.notebook().clone());
    notebook.update(cx, |_, cx| cx.emit(std::sync::Arc::new(unread)));
    let id = runtime::encode_path(&plan);
    with_page_in(&frame, cx, |p, w, cx| {
        p.start_rename_title(&id, w, cx);
        p.new_note(p.folder.join("meetings"), w, cx);
    });
    cx.run_until_parked();
    let editing = with_page(&frame, cx, |p, cx| p.list.read(cx).editing());
    assert!(
        editing.as_ref().is_some_and(|e| e.as_ref() != id),
        "{editing:?}"
    );
}

fn unread_only(root: &Path, walked: notebook::Listed) -> notebook::Index {
    let progress = notebook::Progress::CatchingUp;
    notebook::Index::partial(root.into(), progress, vec![], vec![walked], vec![], vec![])
}
