use super::drawer_tests::{click, drawer, drawer_has_keys, key, plan, row};
use super::frame::Frame;
use super::paste_tests::{CUT, cut_shown};
use super::tests::{app, frame, real, text};
use gpui::{Keystroke, Modifiers};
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
