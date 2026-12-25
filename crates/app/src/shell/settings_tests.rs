use super::frame::{Frame, Shown};
use super::registry::{live_notebook, quit_count_for_test};
use super::settings::{config, roots};
use super::tests::{app, app_with, close_windows, folder, real, set_config};
use gpui::{AppContext, Entity, TestAppContext, VisualTestContext, WindowHandle, px, size};
use notebook::Scope;
use runtime::spine::Key;
use runtime::test_support::IoPause;
use runtime::{Config, ConfigFile};
use std::fs;
use std::path::Path;
use testkit::under;

pub(super) fn config_of(roots: &[&Path]) -> Config {
    Config {
        tabs: roots.iter().map(|r| folder(r.to_path_buf())).collect(),
        listed_notebooks: roots.iter().map(|r| r.to_path_buf()).collect(),
        ..Default::default()
    }
}

fn apply(roots: &[&Path], cx: &mut VisualTestContext) {
    cx.update(|_, cx| set_config(config_of(roots), cx));
    cx.run_until_parked();
}

fn loaded_note(path: &Path, cx: &gpui::App) -> super::doc::LoadedNote {
    let canon = runtime::CanonicalPath::resolve(path).unwrap();
    let roots = roots(cx);
    super::doc::LoadedNote {
        scope: Scope::for_note(canon.as_path(), &roots),
        config: config(cx),
        base: runtime::read_note(&canon).unwrap(),
        modified: runtime::modified(canon.as_path()),
        path: canon,
    }
}

fn open_win(app: &TestAppContext, path: Option<&Path>) -> WindowHandle<Frame> {
    let win = app.update(|cx| {
        let loaded = path.map(|p| loaded_note(p, cx));
        cx.open_window(Default::default(), |window, cx| {
            cx.new(|cx| match loaded {
                Some(loaded) => Frame::note(loaded, None, window, cx),
                None => Frame::dashboard(window, cx),
            })
        })
        .unwrap()
    });
    app.run_until_parked();
    win
}

pub(super) fn open_note_view<'a>(
    app: &'a mut TestAppContext,
    path: &Path,
) -> (Entity<Frame>, &'a mut VisualTestContext) {
    let path = path.to_path_buf();
    let (frame, cx) = app
        .add_window_view(move |window, cx| Frame::note(loaded_note(&path, cx), None, window, cx));
    cx.simulate_resize(size(px(900.), px(760.)));
    cx.run_until_parked();
    (frame, cx)
}

fn check_remove_notebook(is_repo: bool) {
    let dir = tempfile::tempdir().unwrap();
    let root = real(&dir);
    let work = root.join("work");
    fs::create_dir_all(&work).unwrap();
    if is_repo {
        fs::create_dir_all(work.join(".git")).unwrap();
    }
    let a = work.join("a.org");
    fs::write(&a, "#+title: Alpha\nbody").unwrap();
    let file = ConfigFile {
        path: root.join("config.toml"),
        home: Some(root.clone()),
    };
    file.add_notebook(&work).unwrap();
    let app = app_with(Some(file.clone()));
    app.update(|cx| {
        crate::init(cx);
        let cfg = super::notebooks::read_config_in(Some(file.clone())).unwrap();
        set_config(cfg, cx);
    });
    let key = Key::Notebook(work.clone());
    let (w1, w2) = (open_win(&app, None), open_win(&app, Some(&a)));
    let _ = w1.update(&mut app.to_async(), |f, w, cx| {
        f.show_page(key.clone(), w, cx)
    });
    app.run_until_parked();
    let before_nb = app.update(|cx| {
        w2.read(cx)
            .unwrap()
            .shell()
            .unwrap()
            .read(cx)
            .notebook
            .clone()
    });
    let _ = w2.update(&mut app.to_async(), |f, _, cx| {
        let page = f.shell().unwrap().read(cx).page.clone();
        page.update(cx, |p, cx| {
            let end = p.text().len();
            p.apply_edits(&[(end..end, "!".into())], cx);
        });
    });
    let task = app.update(|cx| super::notebooks::unlist(work.clone(), cx));
    app.run_until_parked();
    assert!(task.is_ready());
    app.update(|cx| {
        let f1 = w1.read(cx).unwrap();
        assert!(matches!(f1.shown, Shown::Dashboard(_)) && f1.lit(cx) == Key::Home);
        assert!(!f1.drawer.trees.contains_key(&key) && !f1.drawer.left_on_note.contains_key(&key));
        let f2 = w2.read(cx).unwrap();
        let shell = f2.shell().expect("window 2 stays on its note").read(cx);
        assert_eq!(shell.page.read(cx).text(), "#+title: Alpha\nbody!");
        if is_repo {
            assert_eq!(
                *shell.notebook.read(cx).scope(),
                Scope::Folder(work.clone())
            );
            assert_eq!(shell.notebook, before_nb, "kept, not read twice");
            assert_eq!(f2.lit(cx), key);
            assert!(f2.drawer.trees.contains_key(&key));
        } else {
            assert_eq!(*shell.notebook.read(cx).scope(), Scope::Loose(a.clone()));
            assert_eq!(
                (f2.lit(cx), f2.drawer.chosen.clone()),
                (Key::Home, Key::Home)
            );
            assert!(
                !f2.drawer.trees.contains_key(&key) && !f2.drawer.left_on_note.contains_key(&key)
            );
        }
    });
    drop(before_nb);
    if !is_repo {
        assert!(app.update(|cx| live_notebook(&Scope::Folder(work.clone()), cx).is_none()));
    }
    let _ = w2.update(&mut app.to_async(), |f, _, cx| {
        f.shell().unwrap().update(cx, |s, cx| s.save_now(cx));
    });
    app.run_until_parked();
    assert_eq!(fs::read_to_string(&a).unwrap(), "#+title: Alpha\nbody!");
    if is_repo {
        let _ = w2.update(&mut app.to_async(), |f, w, cx| f.go_home(w, cx));
        app.run_until_parked();
        app.update(|cx| {
            let f2 = w2.read(cx).unwrap();
            assert!(
                !f2.drawer.trees.contains_key(&key) && !f2.drawer.left_on_note.contains_key(&key)
            );
            assert!(live_notebook(&Scope::Folder(work.clone()), cx).is_none());
        });
    }
    close_windows(&app);
}

#[test]
fn removing_a_notebook_updates_every_window_keeps_open_notes_and_releases_it() {
    check_remove_notebook(false);
    check_remove_notebook(true);
}

#[test]
fn listing_a_loose_note_s_folder_lights_its_tab_and_completes_links_to_the_notebook() {
    let dir = tempfile::tempdir().unwrap();
    let work = real(&dir).join("work");
    fs::create_dir_all(&work).unwrap();
    let (a, b) = (work.join("a.org"), work.join("b.org"));
    fs::write(&a, "#+title: Alpha\n\n").unwrap();
    fs::write(&b, "#+title: Beta\n").unwrap();

    let mut app = app();
    app.update(crate::init);
    let (frame, cx) = open_note_view(&mut app, &a);
    let shell = frame.read_with(cx, |f, cx| {
        assert_eq!(f.lit(cx), Key::Home);
        let shell = f.shell().unwrap().clone();
        assert_eq!(
            *shell.read(cx).notebook.read(cx).scope(),
            Scope::Loose(a.clone())
        );
        shell
    });

    cx.simulate_keystrokes(&super::tests::cmd("end"));
    cx.simulate_input("[[Beta");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let before = shell.read_with(cx, |s, cx| s.page.read(cx).text().to_owned());
    assert!(
        !before.contains("b.org"),
        "loose note does not see b.org: {before}"
    );

    apply(&[&work], cx);
    frame.read_with(cx, |f, cx| {
        assert_eq!(f.lit(cx), Key::Notebook(work.clone()));
        assert_eq!(f.drawer.chosen, Key::Notebook(work.clone()));
    });
    assert_eq!(
        shell.read_with(cx, |s, cx| s.notebook.read(cx).scope().clone()),
        Scope::Folder(work.clone())
    );
    cx.simulate_input("\n[[Beta");
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let text = shell.read_with(cx, |s, cx| s.page.read(cx).text().to_owned());
    assert!(text.contains("[[file:b.org][Beta]]"), "completed: {text}");
}

#[test]
fn inbox_page_and_drawer_follow_config_changes_across_notebooks_and_empty_state() {
    let dir = tempfile::tempdir().unwrap();
    let root = real(&dir);
    let (first, second, third) = (root.join("first"), root.join("second"), root.join("third"));
    for d in [&first, &second] {
        fs::create_dir_all(d.join("inbox")).unwrap();
    }
    fs::create_dir_all(&third).unwrap();
    fs::write(under(&first, "inbox/one.org"), "#+title: One\n").unwrap();
    fs::write(under(&second, "inbox/two.org"), "#+title: Two\n").unwrap();
    let loose = root.join("loose.org");
    fs::write(&loose, "#+title: Loose\n").unwrap();

    let mut app = app();
    app.update(|cx| {
        crate::init(cx);
        set_config(config_of(&[&first, &second, &third]), cx);
    });
    let (frame, cx) = app.add_window_view(Frame::dashboard);
    cx.simulate_resize(size(px(900.), px(760.)));
    cx.update(|w, cx| frame.update(cx, |f, cx| f.show_page(Key::Inbox, w, cx)));
    cx.run_until_parked();

    let inbox_folder = |cx: &mut VisualTestContext| {
        frame.read_with(cx, |f, cx| match &f.shown {
            Shown::Notebook(page) => Some(page.read(cx).tree.read(cx).folder.clone()),
            Shown::Empty(Key::Inbox) => None,
            _ => panic!("expected Inbox page or empty state"),
        })
    };
    let history = |cx: &mut VisualTestContext| {
        frame.read_with(cx, |f, _| {
            (f.history.stacks().0.len(), f.history.stacks().1.len())
        })
    };
    let before_history = history(cx);
    assert_eq!(inbox_folder(cx), Some(first.join("inbox")));

    apply(&[&second, &third], cx);
    assert_eq!(
        (inbox_folder(cx), history(cx)),
        (Some(second.join("inbox")), before_history)
    );
    apply(&[], cx);
    assert_eq!((inbox_folder(cx), history(cx)), (None, before_history));
    apply(&[&first, &second, &third], cx);
    assert_eq!(
        (inbox_folder(cx), history(cx)),
        (Some(first.join("inbox")), before_history)
    );

    cx.update(|w, cx| frame.update(cx, |f, cx| f.open_note(loose.clone(), w, cx)));
    cx.run_until_parked();
    let k2 = Key::Notebook(second.clone());
    cx.update(|w, cx| {
        frame.update(cx, |f, cx| {
            f.toggle_tab(&Key::Inbox, w, cx);
            f.preview(&k2, w, cx);
        })
    });
    apply(&[&second, &third], cx);
    cx.update(|w, cx| {
        let f = frame.read(cx);
        assert!(
            f.drawer_shown(w),
            "chosen Inbox rebuilt while previewing another tab"
        );
        assert_eq!(
            f.drawer.trees.get(&Key::Inbox).unwrap().0.read(cx).folder,
            second.join("inbox")
        );
    });

    cx.update(|w, cx| {
        frame.update(cx, |f, cx| {
            f.choose(&Key::Home, w, cx);
            f.preview(&Key::Inbox, w, cx);
        })
    });
    apply(&[], cx);
    frame.read_with(cx, |f, _| assert_eq!(f.drawer.preview, None));

    apply(&[&second], cx);
    cx.update(|w, cx| frame.update(cx, |f, cx| f.toggle_tab(&Key::Inbox, w, cx)));
    apply(&[], cx);
    frame.read_with(cx, |f, _| assert_eq!(f.drawer.chosen, Key::Home));
}

#[test]
fn floating_drawer_stays_open_on_untouched_tab_and_removed_tab_menu_closes() {
    let dir = tempfile::tempdir().unwrap();
    let root = real(&dir);
    let (first, second, third) = (root.join("first"), root.join("second"), root.join("third"));
    for d in [&first, &second, &third] {
        fs::create_dir_all(d).unwrap();
    }
    let a = first.join("a.org");
    fs::write(&a, "#+title: A\n").unwrap();

    let mut app = app();
    app.update(|cx| {
        crate::init(cx);
        set_config(config_of(&[&first, &second, &third]), cx);
    });
    let (_, cx) = super::tests::open(&mut app, a);
    let frame: Entity<Frame> = super::tests::frame(cx);
    let (k1, k2) = (Key::Notebook(first.clone()), Key::Notebook(second.clone()));

    cx.update(|w, cx| frame.update(cx, |f, cx| f.toggle_tab(&k2, w, cx)));
    cx.run_until_parked();
    let tree_before = frame.read_with(cx, |f, _| {
        assert!(f.drawer.open && f.drawer.chosen == k2);
        f.drawer.tree().unwrap()
    });

    apply(&[&first, &second], cx);
    frame.read_with(cx, |f, _| {
        assert!(f.drawer.open && f.drawer.chosen == k2);
        assert_eq!(f.drawer.tree().as_ref(), Some(&tree_before), "tree reused");
    });

    cx.update(|w, cx| {
        frame.update(cx, |f, cx| {
            f.tab_menu(k2.clone(), Default::default(), w, cx)
        })
    });
    cx.run_until_parked();
    assert!(frame.read_with(cx, |f, _| f.tab_menu.is_some()));

    apply(&[&first], cx);
    frame.read_with(cx, |f, _| {
        assert!(f.tab_menu.is_none() && !f.drawer.open && f.drawer.chosen == k1);
    });

    for (tab, next) in [
        (Key::Inbox, vec![second.as_path(), first.as_path()]),
        (k1, vec![]),
    ] {
        let pause = IoPause::before();
        cx.update(|w, cx| frame.update(cx, |f, cx| f.tab_menu(tab, Default::default(), w, cx)));
        cx.run_until_parked();
        assert!(pause.try_take_started());
        cx.update(|_, cx| set_config(config_of(&next), cx));
        pause.disarm();
        pause.release();
        cx.run_until_parked();
        assert!(frame.read_with(cx, |f, _| f.tab_menu.is_none()));
    }
}

#[test]
fn config_changes_during_a_load_and_in_quick_succession_end_in_the_latest_scope() {
    let dir = tempfile::tempdir().unwrap();
    let root = real(&dir);
    let (work, other) = (root.join("work"), root.join("other"));
    fs::create_dir_all(&work).unwrap();
    fs::create_dir_all(&other).unwrap();
    let (a, x) = (work.join("a.org"), other.join("x.org"));
    fs::write(&a, "#+title: A\n").unwrap();
    fs::write(&x, "#+title: X\n").unwrap();

    let mut app = app();
    app.update(|cx| {
        crate::init(cx);
        set_config(config_of(&[&work, &other]), cx);
    });
    let (frame, cx) = open_note_view(&mut app, &x);
    let (kw, ko) = (Key::Notebook(work.clone()), Key::Notebook(other.clone()));

    let pause = IoPause::before();
    cx.update(|w, cx| {
        let shell = frame.read(cx).shell().unwrap().clone();
        shell.update(cx, |s, cx| s.open(a.clone(), w, cx));
    });
    cx.run_until_parked();
    assert!(pause.try_take_started(), "resolve paused");
    pause.release();
    cx.run_until_parked();
    assert!(pause.try_take_started(), "load_note paused");
    cx.update(|_, cx| set_config(config_of(&[&other]), cx));
    pause.disarm();
    pause.release();
    cx.run_until_parked();
    frame.read_with(cx, |f, cx| {
        assert_eq!(
            *f.shell().unwrap().read(cx).notebook.read(cx).scope(),
            Scope::Loose(a.clone())
        );
        assert_eq!(
            (f.lit(cx), f.drawer.left_on_note.get(&ko)),
            (Key::Home, Some(&x))
        );
        assert!(live_notebook(&Scope::Folder(work.clone()), cx).is_none());
    });

    apply(&[&work, &other], cx);
    assert_eq!(frame.read_with(cx, |f, cx| f.lit(cx)), kw);

    let pause = IoPause::before();
    cx.update(|_, cx| set_config(config_of(&[&other]), cx));
    cx.run_until_parked();
    assert!(pause.try_take_started(), "first rescope paused");
    cx.update(|w, cx| {
        frame.update(cx, |f, cx| {
            f.back_to_lit(w, cx);
            f.toggle_drawer(w, cx);
        })
    });
    frame.read_with(cx, |f, _| assert!(!f.drawer.trees.contains_key(&kw)));
    cx.update(|_, cx| set_config(config_of(&[&work, &other]), cx));
    pause.disarm();
    pause.release();
    cx.run_until_parked();
    assert_eq!(frame.read_with(cx, |f, cx| f.lit(cx)), kw);

    let pause = IoPause::before();
    cx.update(|_, cx| set_config(config_of(&[&other]), cx));
    cx.run_until_parked();
    assert!(pause.try_take_started(), "second rescope paused");
    pause.disarm();
    cx.update(|w, cx| {
        let shell = frame.read(cx).shell().unwrap().clone();
        shell.update(cx, |s, cx| s.open(x.clone(), w, cx));
    });
    pause.release();
    cx.run_until_parked();
    frame.read_with(cx, |f, cx| {
        assert!(!f.drawer.awaiting_rescope && f.lit(cx) == ko)
    });
}

#[test]
fn held_clip_is_let_go_only_when_its_listed_notebook_is_removed() {
    let dir = tempfile::tempdir().unwrap();
    let root = real(&dir);
    let (repo, work) = (root.join("repo"), root.join("work"));
    fs::create_dir_all(repo.join(".git")).unwrap();
    fs::create_dir_all(&work).unwrap();
    let (r, w) = (repo.join("r.org"), work.join("w.org"));
    fs::write(&r, "#+title: R\n").unwrap();
    fs::write(&w, "#+title: W\n").unwrap();

    let mut app = app();
    app.update(|cx| {
        crate::init(cx);
        set_config(config_of(&[&work]), cx);
    });
    let (frame, cx) = open_note_view(&mut app, &r);
    let tree = frame.read_with(cx, |f, _| f.drawer.tree().unwrap());
    let id = runtime::encode_path(&r);
    tree.update(cx, |t, cx| t.hold(&id, super::paste::How::Copy, cx));
    apply(&[], cx);
    assert!(tree.read_with(cx, |t, cx| t.can_paste(&repo, cx)));

    apply(&[&work], cx);
    cx.update(|w, cx| frame.update(cx, |f, cx| f.show_notebook_page(work.clone(), w, cx)));
    cx.run_until_parked();
    let page_tree = frame.read_with(cx, |f, cx| match &f.shown {
        Shown::Notebook(p) => p.read(cx).tree.clone(),
        _ => panic!("expected work page"),
    });
    let wid = runtime::encode_path(&w);
    page_tree.update(cx, |t, cx| t.hold(&wid, super::paste::How::Copy, cx));
    assert!(tree.read_with(cx, |t, cx| t.can_paste(&repo, cx)));
    apply(&[], cx);
    assert!(!tree.read_with(cx, |t, cx| t.can_paste(&repo, cx)));
}

#[test]
fn config_edits_asked_for_at_once_all_land_in_order_and_before_a_quit() {
    let dir = tempfile::tempdir().unwrap();
    let root = real(&dir);
    let folders = ["a", "b", "c"].map(|n| root.join(n));
    for f in &folders {
        fs::create_dir_all(f).unwrap();
    }
    let [a, b, c] = folders;
    let file = ConfigFile {
        path: root.join("config.toml"),
        home: Some(root.clone()),
    };
    file.add_notebook(&a).unwrap();
    let app = app_with(Some(file.clone()));
    app.update(crate::init);
    let pause = IoPause::before();
    let tasks = app.update(|cx| {
        drop(super::notebooks::list_folder(b.clone(), cx));
        let added = super::notebooks::list_folder(c.clone(), cx);
        let removed = super::notebooks::unlist(a.clone(), cx);
        super::registry::request_quit(cx);
        (added, removed)
    });
    app.run_until_parked();
    let quits = |app: &TestAppContext| app.update(|cx| quit_count_for_test(cx));
    assert_eq!(quits(&app), 0, "quit waits for the edits");
    pause.disarm();
    drop(pause);
    app.run_until_parked();
    assert!(tasks.0.is_ready() && tasks.1.is_ready());
    assert_eq!(quits(&app), 1);
    let written = file.load().unwrap();
    assert_eq!(written.notebooks().collect::<Vec<_>>(), [&b, &c]);
    assert_eq!(app.update(|cx| roots(cx)), [b, c]);
}
