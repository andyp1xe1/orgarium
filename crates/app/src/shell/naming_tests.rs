use super::notebook_commands_tests::{field_error, page_on_plan, rescan, with_page, with_page_in};
use super::tests::{app, real};
use std::fs;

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
    fs::write(work.join("meetings/late.org"), "").unwrap();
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
fn a_name_check_says_it_is_reading_while_the_notebook_is_partial_and_answers_once_read() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (frame, work, cx) = page_on_plan(&mut app, &real(&dir));
    fs::write(work.join("meetings/late.org"), "").unwrap();
    let pause = runtime::test_support::IoPause::before();
    rescan(&frame, cx);
    assert!(pause.try_take_started(), "the walk");
    pause.release();
    cx.run_until_parked();
    with_page_in(&frame, cx, |p, w, cx| {
        p.new_note(p.folder.join("meetings"), w, cx)
    });
    cx.run_until_parked();
    cx.simulate_input("late");
    let reading = Some("Reading the notebook…".to_owned());
    assert_eq!(field_error(cx), reading, "a new note found, not read");
    cx.simulate_keystrokes("enter");
    assert_eq!(field_error(cx), reading, "Enter waits too");
    drop(pause);
    cx.run_until_parked();
    let taken = Some("late.org is there already".to_owned());
    assert_eq!(field_error(cx), taken, "read, the check runs again");
}

#[test]
fn a_new_folder_s_name_prompt_never_says_it_is_reading_once_the_notebook_was_read() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (frame, _, cx) = page_on_plan(&mut app, &real(&dir));
    with_page(&frame, cx, |p, cx| p.new_folder(p.folder.clone(), cx));
    cx.run_until_parked();
    let editing = with_page(&frame, cx, |p, cx| p.list.read(cx).editing());
    assert!(editing.is_some(), "the new folder is named");
    let pause = runtime::test_support::IoPause::before();
    rescan(&frame, cx);
    assert!(pause.try_take_started(), "the folder's rescan walks");
    cx.simulate_input("x");
    assert_eq!(field_error(cx), None, "while it walks");
    pause.release();
    cx.run_until_parked();
    cx.simulate_input("y");
    assert_eq!(field_error(cx), None, "while it reads again");
}
