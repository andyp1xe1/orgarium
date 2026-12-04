//! Focused regression tests for PR #1 review findings (data loss, ownership, reload, the recent list).
use super::Shell;
use super::registry::set_recent_writer_for_test;
use super::tests::{app, cmd, follow, notes, open, real, text};
use runtime::test_support::IoPause;
use runtime::{AUTOSAVE_DELAY, CanonicalPath, WatchEvent, load_recent};
use std::fs;

#[test]
fn edits_typed_while_navigation_is_saving_are_not_lost() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b) = notes(&real(&dir), "Jump [[file:b.org][to b]]\n", "#+title: B\n");
    let mut app = app();
    let (shell, cx) = open(&mut app, a.clone());

    let pause = IoPause::before();
    cx.simulate_keystrokes(&cmd("end"));
    cx.simulate_input("1");
    follow(&shell, cx, "to b");
    cx.run_until_parked();
    assert!(pause.try_take_started(), "write #1 paused");

    // Type another character while write #1 is in flight!
    cx.simulate_keystrokes(&cmd("end"));
    cx.simulate_input("2");

    // Release write #1 -> live flush sees newer revision and queues write #2.
    pause.release();
    cx.run_until_parked();
    assert!(pause.try_take_started(), "write #2 for extra char paused");

    pause.disarm();
    pause.release();
    cx.run_until_parked();
    assert_eq!(
        fs::read_to_string(&a).unwrap(),
        "Jump [[file:b.org][to b]]\n12"
    );
    assert_eq!(
        shell.read_with(cx, |s, _| s.path.as_path().to_path_buf()),
        b
    );
}

#[test]
fn edits_typed_while_close_is_saving_reach_disk_before_closing() {
    let dir = tempfile::tempdir().unwrap();
    let path = real(&dir).join("note.org");
    fs::write(&path, "start").unwrap();
    let mut app = app();
    let (shell, cx) = open(&mut app, path.clone());

    // Pause AFTER disk commit, before result delivery, to test the real result-delivery boundary.
    let pause = IoPause::after_commit();
    cx.simulate_keystrokes(&cmd("end"));
    cx.simulate_input("A");
    let closed_now = shell.update_in(cx, |s, w, cx| s.request_close(w, cx));
    assert!(!closed_now);
    cx.run_until_parked();
    assert!(pause.try_take_started(), "write #1 paused after commit");
    assert_eq!(fs::read_to_string(&path).unwrap(), "startA");

    // Type another char between disk commit and UI-thread result delivery.
    cx.simulate_input("B");
    pause.release();
    cx.run_until_parked();
    assert!(
        pause.try_take_started(),
        "second write flushed the extra char"
    );
    assert_eq!(
        cx.windows().len(),
        1,
        "window stays open until newest edit is saved"
    );

    pause.disarm();
    pause.release();
    cx.run_until_parked();
    assert_eq!(fs::read_to_string(&path).unwrap(), "startAB");
    assert_eq!(cx.windows().len(), 0);
}

#[test]
fn following_link_to_already_open_dirty_note_preserves_dirty_state() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b) = notes(
        &real(&dir),
        "Link [[id:target-b][to b]]\n",
        ":PROPERTIES:\n:ID: target-b\n:END:\n#+title: B\nbody",
    );
    let ca = CanonicalPath::resolve(&a).unwrap();
    let cb = CanonicalPath::resolve(&b).unwrap();
    let app = app();
    app.update(|cx| {
        crate::init(cx);
        crate::open_or_focus(ca.clone(), cx);
        crate::open_or_focus(cb.clone(), cx);
    });
    app.run_until_parked();

    let (wa, wb) = app.update(|cx| {
        let wins: Vec<_> = cx
            .windows()
            .into_iter()
            .filter_map(|w| w.downcast::<Shell>())
            .collect();
        assert_eq!(wins.len(), 2);
        let find = |p: &CanonicalPath| {
            wins.iter()
                .copied()
                .find(|w| w.read_with(cx, |s, _| &s.path == p).unwrap_or(false))
                .unwrap()
        };
        (find(&ca), find(&cb))
    });

    // Edit note B in window 2 (leaving it dirty with autosave pending).
    app.update(|cx| {
        let _ = wb.update(cx, |s, _, cx| {
            s.page.update(cx, |p, cx| {
                p.editor.type_text("EDITED ");
                cx.emit(note_page::PageEvent::Changed(p.editor.note.revision()));
            });
        });
    });

    // Follow link from window 1 to [[id:target-b]].
    app.update(|cx| {
        let _ = wa.update(cx, |s, w, cx| s.follow("id:target-b", w, cx));
    });
    app.run_until_parked();

    // Window 2 must still be dirty (NOT reset to clean), and window 1 stayed on note A.
    app.update(|cx| {
        let clean_b = super::store(cx).read(cx).is_clean(&cb, cx);
        assert!(
            !clean_b,
            "following link must not wipe open note's dirty state"
        );
        let path_a = wa.read_with(cx, |s, _| s.path.clone()).unwrap();
        assert_eq!(path_a, ca);
    });

    // Autosave for window 2 still fires and persists the edit to disk.
    app.executor().advance_clock(AUTOSAVE_DELAY);
    app.run_until_parked();
    assert!(fs::read_to_string(&b).unwrap().contains("EDITED "));

    app.update(|cx| {
        for w in cx.windows() {
            let _ = w.update(cx, |_, window, _| window.remove_window());
        }
    });
    app.run_until_parked();
}

#[test]
fn deferred_reload_does_not_apply_stale_text_after_disk_reverts() {
    let dir = tempfile::tempdir().unwrap();
    let path = real(&dir).join("note.org");
    fs::write(&path, "v1\n").unwrap();
    let mut app = app();
    let (shell, cx) = open(&mut app, path.clone());

    shell.update(cx, |s, cx| {
        let path = s.path.clone();
        s.store.update(cx, |st, cx| {
            st.send(&path, runtime::Input::LeaseChanged { leased: true }, cx)
        });
    });

    // External tool writes v2 while leased -> reload deferred.
    fs::write(&path, "v2\n").unwrap();
    shell.update(cx, |s, cx| {
        let ev = WatchEvent::Changed(vec![path.clone()]);
        s.notebook
            .update(cx, |nb, cx| nb.dispatch_watch_event(&ev, cx));
    });
    cx.run_until_parked();
    assert_eq!(text(&shell, cx), "v1\n");

    // Disk reverts back to v1 before lease clears.
    fs::write(&path, "v1\n").unwrap();
    shell.update(cx, |s, cx| {
        let ev = WatchEvent::Changed(vec![path.clone()]);
        s.notebook
            .update(cx, |nb, cx| nb.dispatch_watch_event(&ev, cx));
    });
    cx.run_until_parked();

    // Clearing the lease must NOT restore stale v2!
    shell.update(cx, |s, cx| {
        let path = s.path.clone();
        s.store.update(cx, |st, cx| {
            st.send(&path, runtime::Input::LeaseChanged { leased: false }, cx)
        });
    });
    cx.run_until_parked();
    assert_eq!(text(&shell, cx), "v1\n");
}

#[test]
fn clean_quit_awaits_final_recent_write() {
    let dir = tempfile::tempdir().unwrap();
    let root = real(&dir);
    let path = root.join("note.org");
    let recent_file = root.join("recent");
    fs::write(&path, "clean note\n").unwrap();

    let mut app = app();
    let (shell, cx) = open(&mut app, path.clone());
    cx.update(|_, cx| set_recent_writer_for_test(recent_file.clone(), cx));

    let pause = IoPause::before();
    shell.update(cx, |s, cx| s.request_quit(cx));
    cx.run_until_parked();
    assert!(
        pause.try_take_started(),
        "clean quit must write the recent list before exiting"
    );
    assert!(!recent_file.exists(), "the write is still paused");

    pause.release();
    cx.run_until_parked();
    let entries = load_recent(&recent_file).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].path.as_path(), path.as_path());
}

#[test]
fn opening_one_note_twice_at_once_never_opens_an_unowned_duplicate_window() {
    let dir = tempfile::tempdir().unwrap();
    let root = real(&dir);
    let a = root.join("a.org");
    fs::write(&a, "base\n").unwrap();

    // Even concurrent duplicate open_or_focus_at calls must open only one window.
    let ca = CanonicalPath::resolve(&a).unwrap();
    let app = app();
    app.update(|cx| {
        crate::init(cx);
        crate::open_or_focus_at(ca.clone(), cx).detach();
        crate::open_or_focus_at(ca.clone(), cx).detach();
    });
    app.run_until_parked();
    app.update(|cx| assert_eq!(cx.windows().len(), 1));
    app.update(|cx| {
        let win = cx.windows()[0].downcast::<Shell>().unwrap();
        let _ = win.update(cx, |s, _, cx| {
            s.page.update(cx, |p, cx| {
                p.editor.type_text("saved ");
                cx.emit(note_page::PageEvent::Changed(p.editor.note.revision()));
            });
            s.save_now(cx);
        });
    });
    app.run_until_parked();
    assert_eq!(fs::read_to_string(&a).unwrap(), "saved base\n");
    app.update(|cx| {
        for w in cx.windows() {
            let _ = w.update(cx, |_, window, _| window.remove_window());
        }
    });
    app.run_until_parked();
}

#[test]
fn reload_is_blocked_while_keep_mine_write_is_in_flight() {
    let dir = tempfile::tempdir().unwrap();
    let path = real(&dir).join("note.org");
    fs::write(&path, "base").unwrap();
    let mut app = app();
    let (shell, cx) = open(&mut app, path.clone());

    cx.simulate_keystrokes(&cmd("end"));
    cx.simulate_input("-local");
    fs::write(&path, "external").unwrap();
    shell.update(cx, |s, cx| {
        let ev = WatchEvent::Changed(vec![path.clone()]);
        s.notebook
            .update(cx, |nb, cx| nb.dispatch_watch_event(&ev, cx));
    });
    cx.run_until_parked();
    shell.read_with(cx, |s, cx| assert!(s.is_conflict(cx)));

    // Pause Keep mine, then attempt Reload while the write is still in flight.
    let pause = IoPause::before();
    shell.update(cx, |s, cx| s.keep_mine(cx));
    cx.run_until_parked();
    assert!(pause.try_take_started(), "Keep mine write paused");

    shell.update(cx, |s, cx| s.reload_from_disk(cx));
    cx.run_until_parked();

    pause.disarm();
    pause.release();
    cx.run_until_parked();
    assert_eq!(text(&shell, cx), "base-local");
    assert_eq!(fs::read_to_string(&path).unwrap(), "base-local");
    shell.read_with(cx, |s, cx| {
        assert!(!s.is_conflict(cx));
        assert_eq!(s.error, None);
    });
}

#[test]
fn deleted_open_note_enters_conflict_and_keep_mine_recreates_it() {
    let dir = tempfile::tempdir().unwrap();
    let path = real(&dir).join("note.org");
    fs::write(&path, "base\n").unwrap();
    let mut app = app();
    let (shell, cx) = open(&mut app, path.clone());

    fs::remove_file(&path).unwrap();
    shell.update(cx, |s, cx| {
        let ev = WatchEvent::Changed(vec![path.clone()]);
        s.notebook
            .update(cx, |nb, cx| nb.dispatch_watch_event(&ev, cx));
    });
    cx.run_until_parked();
    shell.read_with(cx, |s, cx| {
        assert!(s.is_conflict(cx), "deleted open note must surface conflict");
    });

    shell.update(cx, |s, cx| s.keep_mine(cx));
    cx.run_until_parked();
    assert_eq!(fs::read_to_string(&path).unwrap(), "base\n");
    shell.read_with(cx, |s, cx| {
        assert!(!s.is_conflict(cx));
        assert_eq!(s.error, None);
    });
}

#[test]
fn reverting_disk_to_base_clears_conflict_and_resumes_autosave() {
    let dir = tempfile::tempdir().unwrap();
    let path = real(&dir).join("note.org");
    fs::write(&path, "base\n").unwrap();
    let mut app = app();
    let clock = app.executor();
    let (shell, cx) = open(&mut app, path.clone());

    cx.simulate_keystrokes(&cmd("end"));
    cx.simulate_input("mine");
    fs::write(&path, "external\n").unwrap();
    shell.update(cx, |s, cx| {
        let ev = WatchEvent::Changed(vec![path.clone()]);
        s.notebook
            .update(cx, |nb, cx| nb.dispatch_watch_event(&ev, cx));
    });
    cx.run_until_parked();
    shell.read_with(cx, |s, cx| assert!(s.is_conflict(cx)));

    fs::write(&path, "base\n").unwrap();
    shell.update(cx, |s, cx| {
        let ev = WatchEvent::Changed(vec![path.clone()]);
        s.notebook
            .update(cx, |nb, cx| nb.dispatch_watch_event(&ev, cx));
    });
    cx.run_until_parked();
    shell.read_with(cx, |s, cx| {
        assert!(
            !s.is_conflict(cx),
            "reverting disk to base must clear conflict"
        );
    });
    clock.advance_clock(AUTOSAVE_DELAY);
    cx.run_until_parked();
    assert_eq!(fs::read_to_string(&path).unwrap(), "base\nmine");
}

#[test]
fn two_windows_in_the_same_notebook_share_one_index_and_quit_flushes_both() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b) = notes(&real(&dir), "#+title: A\n", "#+title: B\n");
    let ca = CanonicalPath::resolve(&a).unwrap();
    let cb = CanonicalPath::resolve(&b).unwrap();
    let app = app();
    app.update(|cx| {
        crate::init(cx);
        super::registry::set_listed(vec![real(&dir)], cx);
        crate::open_or_focus(ca.clone(), cx);
        crate::open_or_focus(cb.clone(), cx);
    });
    app.run_until_parked();
    let (w1, w2) = app.update(|cx| {
        let wins: Vec<_> = cx
            .windows()
            .into_iter()
            .filter_map(|w| w.downcast::<Shell>())
            .collect();
        assert_eq!(wins.len(), 2);
        let find = |p: &CanonicalPath| {
            wins.iter()
                .copied()
                .find(|w| w.read_with(cx, |s, _| &s.path == p).unwrap_or(false))
                .unwrap()
        };
        (find(&ca), find(&cb))
    });
    let (idx1, idx2) = app.update(|cx| {
        let i1 = w1.read_with(cx, |s, _| s.notebook.entity_id()).unwrap();
        let i2 = w2.read_with(cx, |s, _| s.notebook.entity_id()).unwrap();
        (i1, i2)
    });
    assert_eq!(idx1, idx2, "shared NotebookIndex per notebook root");
    app.update(|cx| {
        let _ = w1.update(cx, |s, _, cx| {
            s.page.update(cx, |p, cx| {
                p.editor.type_text("A1");
                cx.emit(note_page::PageEvent::Changed(p.editor.note.revision()));
            });
        });
        let _ = w2.update(cx, |s, _, cx| {
            s.page.update(cx, |p, cx| {
                p.editor.type_text("B1");
                cx.emit(note_page::PageEvent::Changed(p.editor.note.revision()));
            });
        });
        let _ = w1.update(cx, |s, _, cx| s.request_quit(cx));
    });
    app.run_until_parked();
    assert!(fs::read_to_string(&a).unwrap().contains("A1"));
    assert!(fs::read_to_string(&b).unwrap().contains("B1"));
    app.update(|cx| {
        for w in cx.windows() {
            let _ = w.update(cx, |_, window, _| window.remove_window());
        }
    });
    app.run_until_parked();
}
