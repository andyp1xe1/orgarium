use super::Shell;
use super::registry::{
    quit_count_for_test, quit_on_signal, set_recent_file_for_test, watch_exit_status,
};
use super::report_tests::save_failed;
use super::tests::{app, cmd, notes, open, real, watch_changed};
use runtime::test_support::IoPause;
use runtime::{AUTOSAVE_DELAY, CanonicalPath, QuitSignal, load_recent};
use std::fs;

#[test]
fn closing_a_window_keeps_its_note_and_caret_in_place_in_the_recent_notes() {
    let dir = tempfile::tempdir().unwrap();
    let root = real(&dir);
    let (a, b) = notes(&root, "#+title: A\n", "#+title: B\n");
    let ca = CanonicalPath::resolve(&a).unwrap();
    let cb = CanonicalPath::resolve(&b).unwrap();
    let recent_file = root.join("recent");

    let app = app();
    app.update(|cx| {
        crate::init(cx);
        set_recent_file_for_test(recent_file.clone(), cx);
        crate::open_or_focus(ca.clone(), cx);
        crate::open_or_focus(cb.clone(), cx);
    });
    app.run_until_parked();

    let wa = app.update(|cx| {
        super::tests::note_windows(cx)
            .into_iter()
            .find(|w| w.read_with(cx, |s, _| s.path == ca).unwrap_or(false))
            .unwrap()
    });
    app.update(|cx| {
        let _ = wa.update(cx, |s, w, cx| {
            s.page.update(cx, |p, cx| p.set_caret(3, cx));
            if s.request_close(w, cx) {
                w.remove_window();
            }
        });
    });
    app.run_until_parked();

    let list = load_recent(&recent_file).unwrap().0;
    let got: Vec<_> = list.iter().map(|n| (n.path.clone(), n.caret)).collect();
    assert_eq!(got, [(b, 0), (a, 3)]);

    super::tests::close_windows(&app);
}

#[test]
fn an_autosave_and_a_quit_keep_the_caret_left_after_the_last_save() {
    let dir = tempfile::tempdir().unwrap();
    let root = real(&dir);
    let path = root.join("note.org");
    let recent_file = root.join("recent");
    fs::write(&path, "start").unwrap();

    let mut app = app();
    let clock = app.executor();
    let (shell, cx) = open(&mut app, path.clone());
    cx.update(|_, cx| set_recent_file_for_test(recent_file.clone(), cx));

    cx.simulate_keystrokes(&cmd("end"));
    cx.simulate_input("!");
    clock.advance_clock(AUTOSAVE_DELAY);
    cx.run_until_parked();
    let list = load_recent(&recent_file).unwrap().0;
    let got: Vec<_> = list.iter().map(|n| (n.path.clone(), n.caret)).collect();
    assert_eq!(
        got,
        [(path.clone(), "start!".len())],
        "the autosave kept it"
    );

    cx.simulate_input("?");
    let pause = IoPause::before();
    shell.update(cx, |s, cx| s.request_quit(cx));
    cx.run_until_parked();
    assert!(pause.try_take_started(), "dirty note flush paused");

    let page = shell.read_with(cx, |s, _| s.page.clone());
    page.update(cx, |p, cx| p.set_caret(0, cx));

    pause.disarm();
    pause.release();
    cx.run_until_parked();

    assert_eq!(fs::read_to_string(&path).unwrap(), "start!?");
    let list = load_recent(&recent_file).unwrap().0;
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].caret, 0, "quit kept the caret left after the save");
}

#[test]
fn close_or_quit_with_an_open_picker_dismisses_it_saves_and_goes() {
    for quit in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let path = real(&dir).join("note.org");
        fs::write(&path, "start").unwrap();
        let mut app = app();
        let (shell, cx) = open(&mut app, path.clone());
        cx.simulate_keystrokes(&cmd("end"));
        cx.simulate_input("!");
        cx.simulate_keystrokes(super::guard_tests::date_key());
        cx.run_until_parked();
        assert!(shell.read_with(cx, |s, cx| s.page.read(cx).has_overlay()));

        if quit {
            shell.update(cx, |s, cx| s.request_quit(cx));
        } else {
            shell.update_in(cx, |s, w, cx| s.request_close(w, cx));
        }
        cx.run_until_parked();
        assert_eq!(fs::read_to_string(&path).unwrap(), "start!", "quit: {quit}");
        if quit {
            assert!(!shell.read_with(cx, |s, cx| s.page.read(cx).has_overlay()));
            assert_eq!(cx.update(|_, cx| quit_count_for_test(cx)), 1);
        } else {
            let windows = cx.windows().len();
            assert_eq!(windows, 0, "the picker does not keep the window open");
        }
    }
}

fn conflicted<'a>(
    app: &'a mut gpui::TestAppContext,
    path: &std::path::Path,
) -> (gpui::Entity<Shell>, &'a mut gpui::VisualTestContext) {
    let (shell, cx) = open(app, path.to_path_buf());
    cx.simulate_keystrokes(&cmd("end"));
    cx.simulate_input(" mine");
    fs::write(path, "theirs").unwrap();
    (shell, cx)
}

#[test]
fn conflict_on_close_asks_and_keep_mine_overwrites_disk() {
    let dir = tempfile::tempdir().unwrap();
    let path = real(&dir).join("note.org");
    fs::write(&path, "start").unwrap();
    let mut app = app();
    let (shell, cx) = conflicted(&mut app, &path);

    assert!(!shell.update_in(cx, |s, w, cx| s.request_close(w, cx)));
    cx.run_until_parked();
    assert!(
        cx.has_pending_prompt(),
        "a conflict asks instead of refusing"
    );
    assert_eq!(cx.windows().len(), 1);

    cx.simulate_prompt_answer("Keep mine");
    cx.run_until_parked();
    assert_eq!(fs::read_to_string(&path).unwrap(), "start mine");
    assert_eq!(cx.windows().len(), 0);
}

#[test]
fn conflict_on_quit_asks_and_cancel_stays_then_discard_quits_leaving_disk() {
    let dir = tempfile::tempdir().unwrap();
    let path = real(&dir).join("note.org");
    fs::write(&path, "start").unwrap();
    let mut app = app();
    let (shell, cx) = conflicted(&mut app, &path);

    shell.update(cx, |s, cx| s.request_quit(cx));
    cx.run_until_parked();
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
    assert_eq!(cx.update(|_, cx| quit_count_for_test(cx)), 0);
    assert_eq!(super::tests::text(&shell, cx), "start mine");

    shell.update(cx, |s, cx| s.request_quit(cx));
    cx.run_until_parked();
    assert!(cx.has_pending_prompt(), "after Cancel, Quit asks again");
    cx.simulate_prompt_answer("Discard mine");
    cx.run_until_parked();
    assert_eq!(cx.update(|_, cx| quit_count_for_test(cx)), 1);
    assert_eq!(fs::read_to_string(&path).unwrap(), "theirs");
}

#[cfg(unix)]
#[test]
fn failed_write_on_quit_asks_and_try_again_saves() {
    let dir = tempfile::tempdir().unwrap();
    let root = real(&dir);
    let path = root.join("note.org");
    fs::write(&path, "start").unwrap();
    let mut app = app();
    let (shell, cx) = open(&mut app, path.clone());
    cx.simulate_keystrokes(&cmd("end"));
    cx.simulate_input("!");
    let Some(read_only) = testkit::read_only(&root, "a failed write on quit") else {
        return;
    };
    shell.update(cx, |s, cx| s.request_quit(cx));
    cx.run_until_parked();
    assert!(cx.has_pending_prompt(), "a failed write asks");
    assert_eq!(cx.update(|_, cx| quit_count_for_test(cx)), 0);

    drop(read_only);
    cx.simulate_prompt_answer("Try again");
    cx.run_until_parked();
    assert_eq!(fs::read_to_string(&path).unwrap(), "start!");
    assert_eq!(cx.update(|_, cx| quit_count_for_test(cx)), 1);
}

fn exit_status(cx: &mut gpui::VisualTestContext) -> std::rc::Rc<std::cell::Cell<i32>> {
    let cell = std::rc::Rc::new(std::cell::Cell::new(0));
    cx.update(|_, cx| watch_exit_status(cell.clone(), cx));
    cell
}

#[test]
fn second_ctrl_c_quits_without_waiting_for_the_answer_and_exits_with_130() {
    let dir = tempfile::tempdir().unwrap();
    let path = real(&dir).join("note.org");
    fs::write(&path, "start").unwrap();
    let mut app = app();
    let (_, cx) = conflicted(&mut app, &path);
    let status = exit_status(cx);

    cx.cx.update(|cx| quit_on_signal(QuitSignal::Interrupt, cx));
    cx.run_until_parked();
    assert!(cx.has_pending_prompt());
    assert_eq!(cx.update(|_, cx| quit_count_for_test(cx)), 0);

    cx.cx.update(|cx| quit_on_signal(QuitSignal::Interrupt, cx));
    assert_eq!(cx.update(|_, cx| quit_count_for_test(cx)), 1);
    assert_eq!(fs::read_to_string(&path).unwrap(), "theirs");
    cx.run_until_parked();
    assert_eq!(status.get(), 128 + 2);
}

#[test]
fn sigterm_saves_what_it_can_and_quits_without_asking_with_143() {
    let dir = tempfile::tempdir().unwrap();
    let root = real(&dir);
    let (a, b) = super::tests::notes(&root, "a", "b");
    let mut app = app();
    let (_, cx_b) = open(&mut app, b.clone());
    cx_b.simulate_keystrokes(&cmd("end"));
    cx_b.simulate_input("!");
    let (_, cx) = conflicted(&mut app, &a);
    let status = exit_status(cx);

    cx.cx.update(|cx| quit_on_signal(QuitSignal::Terminate, cx));
    cx.run_until_parked();
    assert!(!cx.has_pending_prompt());
    assert_eq!(cx.update(|_, cx| quit_count_for_test(cx)), 1);
    assert_eq!(fs::read_to_string(&a).unwrap(), "theirs");
    assert_eq!(fs::read_to_string(&b).unwrap(), "b!");
    assert_eq!(status.get(), 128 + 15);
}

#[test]
fn a_quit_the_app_did_not_start_saves_open_notes_and_leaves_a_file_changed_on_disk() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b) = super::tests::notes(&real(&dir), "start", "b");
    let mut app = app();
    let (_, cx_b) = open(&mut app, b.clone());
    cx_b.simulate_keystrokes(&cmd("end"));
    cx_b.simulate_input("!");
    let (_, cx) = conflicted(&mut app, &a);

    let app: &gpui::TestAppContext = cx;
    app.update(|cx| cx.shutdown());
    assert_eq!(fs::read_to_string(&b).unwrap(), "b!", "saved");
    assert_eq!(
        fs::read_to_string(&a).unwrap(),
        "theirs",
        "left as it is on disk"
    );
}

fn pause_nav_load(shell: &gpui::Entity<Shell>, cx: &mut gpui::VisualTestContext) -> IoPause {
    let pause = IoPause::before();
    shell.update_in(cx, |s, w, cx| s.follow("file:b.org", w, cx));
    cx.run_until_parked();
    assert!(pause.try_take_started(), "resolve_canon paused");
    pause.release();
    cx.run_until_parked();
    assert!(pause.try_take_started(), "load_note paused");
    pause
}

#[test]
fn disk_change_during_navigation_blocks_leaving_the_current_note() {
    for case in ["deleted", "read_error", "in_flight_read"] {
        let dir = tempfile::tempdir().unwrap();
        let (a, _b) = notes(&real(&dir), "Go [[file:b.org][to b]].\n", "#+title: B\n");
        let mut app = app();
        let (shell, cx) = open(&mut app, a.clone());
        let pause = pause_nav_load(&shell, cx);

        match case {
            "deleted" => {
                pause.disarm();
                fs::remove_file(&a).unwrap();
                watch_changed(&shell, cx, &a);
                assert!(shell.read_with(cx, |s, cx| s.is_conflict(cx)));
            }
            "read_error" => {
                pause.disarm();
                fs::write(&a, [0xff, 0xfe]).unwrap();
                watch_changed(&shell, cx, &a);
                assert!(shell.read_with(cx, save_failed));
            }
            "in_flight_read" => {
                fs::write(&a, "external update\n").unwrap();
                shell.update(cx, |s, cx| {
                    let ev = runtime::WatchEvent::Changed(vec![a.clone()]);
                    s.notebook
                        .update(cx, |nb, cx| nb.dispatch_watch_event(&ev, cx));
                });
                cx.run_until_parked();
                pause.disarm();
            }
            _ => unreachable!(),
        }

        pause.release();
        cx.run_until_parked();
        assert_eq!(
            shell.read_with(cx, |s, _| s.path.as_path().to_path_buf()),
            a,
            "{case}: must stay on current note when it is no longer clean"
        );
        drop(pause);
        cx.run_until_parked();
    }
}

#[test]
fn navigation_focuses_other_window_when_target_opens_while_loading() {
    let dir = tempfile::tempdir().unwrap();
    let root = real(&dir);
    let b_text = "Intro\n* Target\n:PROPERTIES:\n:ID: target-b\n:END:\n";
    let (a, b) = notes(&root, "Link [[id:target-b][to b]].\n", b_text);
    let ca = CanonicalPath::resolve(&a).unwrap();
    let cb = CanonicalPath::resolve(&b).unwrap();

    let app = app();
    app.update(|cx| {
        crate::init(cx);
        super::tests::set_config(
            runtime::Config {
                tabs: vec![super::tests::folder(root)],
                ..Default::default()
            },
            cx,
        );
        crate::open_or_focus(ca.clone(), cx);
    });
    app.run_until_parked();
    let wa = app.update(|cx| super::tests::note_windows(cx).into_iter().next().unwrap());

    let pause = IoPause::before();
    app.update(|cx| {
        let _ = wa.update(cx, |s, w, cx| s.follow("id:target-b", w, cx));
    });
    app.run_until_parked();
    assert!(pause.try_take_started(), "resolve_canon paused");
    pause.release();
    app.run_until_parked();
    assert!(pause.try_take_started(), "load_note(b) paused");
    pause.disarm();

    app.update(|cx| crate::open_or_focus(cb.clone(), cx));
    app.run_until_parked();
    let wb = app.update(|cx| {
        let wins = super::tests::note_windows(cx);
        assert_eq!(wins.len(), 2);
        wins.into_iter()
            .find(|w| w.read_with(cx, |s, _| s.path == cb).unwrap_or(false))
            .unwrap()
    });
    app.update(|cx| {
        let _ = wa.update(cx, |_, w, _| w.activate_window());
    });
    assert_eq!(
        app.update(|cx| wb.read_with(cx, |s, cx| s.caret(cx)).unwrap()),
        0
    );

    pause.release();
    app.run_until_parked();

    app.update(|cx| {
        assert_eq!(cx.windows().len(), 2);
        assert_eq!(wa.read_with(cx, |s, _| s.path.clone()).unwrap(), ca);
        assert_eq!(
            wb.read_with(cx, |s, cx| s.caret(cx)).unwrap(),
            b_text.find("* Target").unwrap(),
            "other window's caret must jump to the navigation arrival"
        );
        let b_active = wb.update(cx, |_, w, _| w.is_window_active()).unwrap();
        assert!(b_active, "other window must be activated on AlreadyOpen");
        for w in cx.windows() {
            let _ = w.update(cx, |_, window, _| window.remove_window());
        }
    });
    app.run_until_parked();
}
