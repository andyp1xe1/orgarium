use super::notebook_commands_tests::{field_error, page_on_plan, rescan, with_page_in};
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
