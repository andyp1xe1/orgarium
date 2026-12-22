use super::notebook_commands_tests::{page_on_plan, selected, with_page};
use super::notebook_hold_tests::listed;
use super::notebook_live_tests::by;
use super::notebook_tree::Key;
use super::tests::{app, real};
use runtime::test_support::delta::change_to;
use testkit::under;

#[test]
fn a_note_moved_through_a_folder_left_out_while_holding_is_followed_to_where_it_ends() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (frame, work, cx) = page_on_plan(&mut app, &real(&dir));
    with_page(&frame, cx, |p, cx| p.set_tree(false, cx));
    by(&frame, Key::Title, cx);
    let plan = under(&work, "meetings/plan.org");
    let (between, end) = (under(&work, ".tmp/plan.org"), work.join("plan.org"));
    with_page(&frame, cx, |p, cx| {
        p.current = Some(plan.clone());
        let id = runtime::encode_path(&plan).into();
        p.list.update(cx, |l, cx| l.select(&id, cx))
    });
    let nb = with_page(&frame, cx, |p, _| p.notebook().clone());
    let read = nb.read_with(cx, |n, _| n.snapshot());
    let unread = listed(&read, &[], &[]);
    nb.update(cx, |_, cx| cx.emit(change_to(&read, unread.clone())));
    cx.run_until_parked();

    let moved = listed(&read, &[&plan], &[&end]);
    let mut delta = change_to(&unread, moved.clone());
    delta.moved = vec![(plan.clone(), between.clone()), (between, end.clone())];
    nb.update(cx, |_, cx| cx.emit(delta));
    cx.run_until_parked();
    std::fs::rename(&plan, &end).unwrap();
    let caught = std::sync::Arc::new(notebook::Complete::scan(&work).into());
    nb.update(cx, |_, cx| cx.emit(change_to(&moved, caught)));
    cx.run_until_parked();

    let current = with_page(&frame, cx, |p, _| p.current.clone());
    assert_eq!(current.as_ref(), Some(&end));
    assert_eq!(selected(&frame, cx), Some(runtime::encode_path(&end)));
}

#[test]
fn a_new_folder_draft_follows_its_folder_until_it_leaves_the_notebook_s_notes() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (frame, work, cx) = page_on_plan(&mut app, &real(&dir));
    let nb = with_page(&frame, cx, |p, _| p.notebook().clone());
    let read = nb.read_with(cx, |n, _| n.snapshot());
    let (draft, kept) = (work.join("meetings"), under(&work, "archive/meetings"));
    let hidden = under(&work, ".hidden/meetings");
    with_page(&frame, cx, |p, _| {
        p.pending_new_folder = Some(draft.clone())
    });
    for (from, to, left) in [(&draft, &kept, Some(&kept)), (&kept, &hidden, None)] {
        let mut delta = change_to(&read, read.clone());
        delta.moved = vec![(from.clone(), to.clone())];
        nb.update(cx, |_, cx| cx.emit(delta));
        cx.run_until_parked();
        let now = with_page(&frame, cx, |p, _| p.pending_new_folder.clone());
        assert_eq!(now.as_ref(), left);
    }
}
