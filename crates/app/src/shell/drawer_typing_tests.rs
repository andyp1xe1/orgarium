use super::drawer_tests::{click, drawer, drawer_has_keys, key, plan, row};
use super::frame::Frame;
use super::paste_tests::{CUT, cut_shown};
use super::tests::{app, frame, real, text};
use gpui::{Keystroke, Modifiers};
use testkit::under;

#[test]
fn a_character_typed_on_a_drawer_row_goes_into_its_note_unless_a_command_key_is_held() {
    let altgr = |m: Modifiers| Modifiers {
        control: true,
        alt: true,
        ..m
    };
    let cmd = |m: Modifiers| Modifiers {
        platform: true,
        ..m
    };
    let ctrl_alt = altgr(Modifiers::none());
    for (held, modifiers, key_name, typed, goes_in) in [
        ("nothing", Modifiers::none(), "e", "€", true),
        ("shift", Modifiers::shift(), "e", "€", true),
        ("ctrl", Modifiers::control(), "e", "€", false),
        ("alt", Modifiers::alt(), "e", "€", false),
        ("ctrl+alt", ctrl_alt, "e", "€", true),
        ("ctrl+alt+shift", altgr(Modifiers::shift()), "e", "€", true),
        ("cmd", Modifiers::command(), "e", "€", false),
        ("ctrl+cmd", cmd(Modifiers::control()), "e", "€", false),
        ("alt+cmd", cmd(Modifiers::alt()), "e", "€", false),
        ("ctrl+alt+cmd", altgr(Modifiers::command()), "e", "€", false),
        ("tab", Modifiers::none(), "tab", "\t", true),
        ("shift tab", Modifiers::shift(), "tab", "\t", true),
        ("ctrl+alt space", ctrl_alt, "space", " ", true),
        ("ctrl+alt enter", ctrl_alt, "enter", "\n", false),
        ("ctrl+alt tab", ctrl_alt, "tab", "\t", false),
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
        let before = text(&shell, cx).matches(typed).count();
        let keystroke = Keystroke {
            modifiers,
            key: key_name.into(),
            key_char: Some(typed.into()),
        };
        cx.update(|window, cx| window.dispatch_keystroke(keystroke, cx));
        cx.run_until_parked();
        let note = text(&shell, cx);
        let times = note.matches(typed).count();
        assert_eq!(times, before + usize::from(goes_in), "{held}: {note:?}");
        if !goes_in {
            cx.simulate_keystrokes(CUT);
            let cut = format!("cut-{}", runtime::encode_path(&release));
            assert_eq!(cut_shown(cx), [cut], "{held}: Ctrl+X still cuts");
        }
    }
}
