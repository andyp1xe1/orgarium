use super::drawer_tests::{away, click, drawer, drawer_has_keys, key, plan, row, row_menu, shown};
use super::frame::Frame;
use super::notebook_page_tests::drawn;
use super::notebook_tree::NotebookTree;
use super::paste_tests::{CUT, cut_shown};
use super::report_tests::alerted;
use super::tests::{app, frame, real, text};
use gpui::{Entity, Focusable, Keystroke, Modifiers, VisualTestContext};
use std::path::Path;
use testkit::under;

#[test]
fn a_character_on_a_drawer_row_goes_into_its_note_plain_shifted_or_changed_by_its_keys() {
    let ctrl_alt = Modifiers::control() | Modifiers::alt();
    for (held, modifiers, prefer_character_input, goes_in) in [
        ("altgr", ctrl_alt, true, true),
        ("ctrl+alt", ctrl_alt, false, false),
        ("nothing", Modifiers::none(), false, true),
        ("shift", Modifiers::shift(), false, true),
        ("ctrl", Modifiers::control(), false, false),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let mut app = app();
        let (_, work, cx) = plan(&mut app, &real(&dir));
        cx.simulate_keystrokes(key());
        let release = runtime::canonicalize(&under(&work, "release.org")).unwrap();
        click(cx, &row(&release));
        assert_eq!(drawer(cx), (true, true), "{held}: docked");
        assert!(drawer_has_keys(cx), "{held}: the row keeps the keys");
        let shell = frame(cx).read_with(cx, |f: &Frame, _| f.shell().cloned().unwrap());
        let before = text(&shell, cx).matches('€').count();
        let keystroke = Keystroke {
            modifiers,
            key: "e".into(),
            key_char: Some("€".into()),
        };
        cx.simulate_event(gpui::KeyDownEvent {
            keystroke,
            is_held: false,
            prefer_character_input,
        });
        let note = text(&shell, cx);
        let times = note.matches('€').count();
        assert_eq!(times, before + usize::from(goes_in), "{held}: {note:?}");
        if !goes_in {
            cx.simulate_keystrokes(CUT);
            let cut = format!("cut-{}", runtime::encode_path(&release));
            assert_eq!(cut_shown(cx), [cut], "{held}: Ctrl+X still cuts");
        }
    }
}

fn refuse_a_rename_whose_row_went(cx: &mut VisualTestContext, work: &Path) -> Entity<NotebookTree> {
    let tree = row_menu(cx, work);
    click(cx, "menu-Rename file");
    away(cx);
    cx.simulate_input("later");
    let pause = runtime::test_support::IoPause::before();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(pause.try_take_started(), "the rename waits for the disk");
    pause.disarm();

    let release = work.join("release.org");
    std::fs::rename(&release, work.join("later.org")).unwrap();
    tree.update(cx, |t, cx| {
        t.notebook().clone().update(cx, |nb, cx| {
            nb.dispatch_watch_event(&runtime::WatchEvent::Rescan, cx)
        })
    });
    cx.run_until_parked();
    assert!(!drawn(cx, &row(&release)), "its row is gone");
    let editing = tree.read_with(cx, |t, cx| t.list.read(cx).editing());
    assert!(editing.is_some(), "while its name still waits");
    drop(pause);
    cx.run_until_parked();
    tree
}

#[test]
fn a_rename_refused_after_its_row_went_says_why_and_lets_the_drawer_go() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (_, work, cx) = plan(&mut app, &real(&dir));
    let tree = refuse_a_rename_whose_row_went(cx, &work);
    assert_eq!(alerted(cx).as_deref(), Some("later.org is there already"));
    let editing = tree.read_with(cx, |t, cx| t.list.read(cx).editing());
    assert_eq!(editing, None);
    assert_eq!(drawer(cx), (false, false), "and the drawer goes");
}

#[test]
fn enter_on_the_alert_for_a_refused_rename_closes_it_and_leaves_the_note_as_it_was() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (shell, work, cx) = plan(&mut app, &real(&dir));
    cx.update(|_, cx| ui_kit::prompt::install(|_| note_page::style::palette(), cx));
    refuse_a_rename_whose_row_went(cx, &work);
    assert!(drawn(cx, "prompt"), "the alert shows");
    assert_eq!(drawer(cx), (false, false), "over the note");
    let keys_at = cx.update(|window, _| window.context_stack());
    let alert_has_keys = keys_at.iter().any(|c| c.contains(ui_kit::prompt::PROMPT));
    assert!(alert_has_keys, "the alert has the keys: {keys_at:?}");
    let (note, before) = (shown(&shell, cx), text(&shell, cx));
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(shown(&shell, cx), note, "Enter opens no other note");
    assert!(!drawn(cx, "prompt"), "it closes the alert");
    assert_eq!(text(&shell, cx), before, "and writes nothing in the note");
    let note_has_keys =
        cx.update(|window, cx| shell.read(cx).page.focus_handle(cx).is_focused(window));
    assert!(note_has_keys, "then the note has the keys");
}
