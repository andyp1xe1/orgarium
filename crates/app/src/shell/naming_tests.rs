use super::notebook_commands_tests::{
    field_error, page_on_plan, rescan, unread_only, with_page, with_page_in,
};
use super::notebook_page_tests::drawn;
use super::report_tests::alerted;
use super::tests::{app, folder, real};
use super::views_tests::{set_tabs, show};
use runtime::spine::Key;
use runtime::test_support::delta::change_to;
use std::fs;
use testkit::under;

#[test]
fn a_name_taken_after_the_prompt_opened_is_refused_from_the_notebook_s_current_snapshot() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (frame, work, cx) = page_on_plan(&mut app, &real(&dir));
    with_page_in(&frame, cx, |p, w, cx| {
        p.new_note(p.folder.join("meetings"), w, cx)
    });
    cx.run_until_parked();
    cx.simulate_input("late");
    assert_eq!(field_error(cx), None, "free when the prompt opened");
    fs::write(under(&work, "meetings/late.org"), "").unwrap();
    rescan(&frame, cx);
    cx.simulate_input("r");
    cx.simulate_keystrokes("backspace");
    assert_eq!(
        field_error(cx).as_deref(),
        Some("late.org is there already")
    );
    cx.simulate_keystrokes("enter");
    let names = fs::read_dir(work.join("meetings")).unwrap().count();
    assert_eq!(names, 3, "Enter is refused too");
}

#[test]
fn a_name_check_refuses_a_path_the_walk_found_while_partial() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (frame, work, cx) = page_on_plan(&mut app, &real(&dir));
    fs::write(under(&work, "meetings/late.org"), "").unwrap();
    let pause = runtime::test_support::IoPause::before();
    rescan(&frame, cx);
    assert!(pause.try_take_started(), "the walk");
    pause.release();
    cx.run_until_parked();
    let progress = with_page(&frame, cx, |p, cx| {
        p.notebook().read(cx).snapshot().progress()
    });
    assert_eq!(progress, notebook::Progress::CatchingUp);
    with_page_in(&frame, cx, |p, w, cx| {
        p.new_note(p.folder.join("meetings"), w, cx)
    });
    cx.run_until_parked();
    cx.simulate_input("Late");
    assert_eq!(
        field_error(cx).as_deref(),
        Some("Late.org is there already"),
        "walked, not read yet"
    );
    cx.simulate_keystrokes("enter");
    assert_eq!(
        field_error(cx).as_deref(),
        Some("Late.org is there already"),
        "Enter is refused too"
    );
    drop(pause);
    cx.run_until_parked();
}

#[test]
fn a_name_prompt_while_walking_refuses_an_unwalked_clash_through_the_disk() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (frame, work, cx) = page_on_plan(&mut app, &real(&dir));
    let other = real(&dir).join("other");
    fs::create_dir_all(&other).unwrap();
    fs::write(other.join("Plan.org"), "kept\n").unwrap();
    set_tabs(vec![folder(work), folder(other.clone())], cx);
    let pause = runtime::test_support::IoPause::before();
    show(&frame, &Key::Notebook(other.clone()), cx);
    assert!(pause.try_take_started(), "the first walk");
    assert_eq!(with_page(&frame, cx, |p, cx| p.empty(cx)), "");
    pause.disarm();
    with_page_in(&frame, cx, |p, w, cx| p.new_note(other.clone(), w, cx));
    cx.run_until_parked();
    cx.simulate_input("plan");
    assert_eq!(field_error(cx), None, "never says it is reading");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(alerted(cx), None);
    assert_eq!(
        field_error(cx).as_deref(),
        Some("plan.org is there already"),
        "refused on disk, whatever the case"
    );
    let editing = with_page(&frame, cx, |p, cx| p.list.read(cx).editing().is_some());
    assert!(editing, "the prompt stays open");
    assert_eq!(
        fs::read_to_string(other.join("Plan.org")).unwrap(),
        "kept\n"
    );
    drop(pause);
    cx.run_until_parked();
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
    let read = notebook.read_with(cx, |n, _| n.snapshot());
    let change = change_to(&read, std::sync::Arc::new(unread));
    notebook.update(cx, |_, cx| cx.emit(change));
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

#[test]
fn renaming_a_note_to_mixed_case_org_keeps_it_in_the_tree_and_keeps_its_extension() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (frame, work, cx) = page_on_plan(&mut app, &real(&dir));
    let plan = under(&work, "meetings/plan.org");
    let id = runtime::encode_path(&plan);
    with_page_in(&frame, cx, |p, w, cx| p.start_rename_file(&id, w, cx));
    cx.run_until_parked();
    cx.simulate_keystrokes("backspace backspace backspace backspace");
    cx.simulate_input("Plan.ORG");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let upper = under(&work, "meetings/Plan.ORG");
    assert!(upper.exists());
    let has = |p: &std::path::Path, cx: &mut gpui::VisualTestContext| {
        with_page(&frame, cx, |t, _| t.order.keys().iter().any(|k| k == p))
    };
    assert!(has(&upper, cx), "Plan.ORG stays in its notebook tree");

    let mixed = under(&work, "meetings/Plan.Org");
    fs::rename(&upper, &mixed).unwrap();
    rescan(&frame, cx);
    assert!(has(&mixed, cx));
    let mixed_id = runtime::encode_path(&mixed);
    with_page_in(&frame, cx, |p, w, cx| p.start_rename_file(&mixed_id, w, cx));
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let names: Vec<_> = fs::read_dir(work.join("meetings"))
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .filter(|n| n.to_string_lossy().starts_with("Plan"))
        .collect();
    assert_eq!(names, ["Plan.Org"], "an unchanged stem renames nothing");

    with_page_in(&frame, cx, |p, w, cx| p.start_rename_file(&mixed_id, w, cx));
    cx.run_until_parked();
    cx.simulate_keystrokes("backspace backspace backspace backspace");
    cx.simulate_input("Budget");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let budget = under(&work, "meetings/Budget.Org");
    assert!(budget.exists(), "renaming keeps the note's extension");
    assert!(has(&budget, cx));
}

#[test]
fn a_moved_folder_matched_by_an_underscore_rule_stays_in_the_tree() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (frame, work, cx) = page_on_plan(&mut app, &real(&dir));
    fs::create_dir(work.join(".git")).unwrap();
    fs::write(work.join(".gitignore"), "_*\n").unwrap();
    rescan(&frame, cx);
    with_page(&frame, cx, |p, cx| p.set_tree(true, cx));
    let meetings = work.join("meetings");
    with_page_in(&frame, cx, |p, w, cx| p.new_note(meetings.clone(), w, cx));
    cx.run_until_parked();
    let moved = work.join("aaa");
    let spot = super::files::Spot::Exact(moved.clone());
    let task = cx.update(|_, cx| {
        super::files::move_path(work.clone(), meetings, spot, runtime::Links::AsWritten, cx)
    });
    cx.run_until_parked();
    assert!(task.is_ready());
    let pending = with_page(&frame, cx, |p, _| p.pending_new_note.clone());
    assert_eq!(pending, Some(moved));
}

#[test]
fn a_new_folder_gone_before_it_is_named_raises_no_alert_and_one_with_a_file_in_it_stays() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (frame, work, cx) = page_on_plan(&mut app, &real(&dir));
    let new = work.join("Untitled folder");
    for (case, stays) in [("gone", false), ("gone unseen", false), ("filled", true)] {
        with_page_in(&frame, cx, |p, w, cx| p.new_folder(work.clone(), w, cx));
        cx.run_until_parked();
        let editing = with_page(&frame, cx, |p, cx| p.list.read(cx).editing());
        assert_eq!(editing.as_deref(), Some("folder:Untitled folder"), "{case}");
        match stays {
            true => fs::write(new.join("kept.txt"), "").unwrap(),
            false => fs::remove_dir(&new).unwrap(),
        }
        match case {
            "gone" => rescan(&frame, cx),
            _ => cx.simulate_keystrokes("escape"),
        }
        let alert = alerted(cx);
        assert_eq!(alert.is_some(), stays, "{case}: {alert:?}");
        let editing = with_page(&frame, cx, |p, cx| p.list.read(cx).editing());
        assert_eq!(editing, None, "{case}: its name field goes");
        let row = drawn(cx, "row-folder:Untitled folder");
        assert_eq!((new.exists(), row), (stays, stays), "{case}: folder, row");
    }
}
