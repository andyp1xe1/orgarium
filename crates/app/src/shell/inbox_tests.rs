use super::frame::{Frame, Shown};
use super::history::Step;
use super::notebook_page_tests::notebook;
use super::tests::{app, cmd, real};
use gpui::{Entity, VisualTestContext, px, size};
use runtime::spine::Key;
use std::path::Path;
use testkit::under;
#[derive(Clone, Copy, Debug)]
enum At {
    Home,
    Page(&'static str),
    Note,
    Pinned,
    HomeButton,
}

fn dashboard(
    app: &mut gpui::TestAppContext,
    tabs: Vec<runtime::Tab>,
) -> (Entity<Frame>, &mut VisualTestContext) {
    app.update(|cx| {
        crate::init(cx);
        super::tests::set_config(
            runtime::Config {
                tabs,
                ..Default::default()
            },
            cx,
        );
    });
    let (frame, cx) = app.add_window_view(Frame::dashboard);
    cx.simulate_resize(size(px(980.), px(760.)));
    cx.run_until_parked();
    (frame, cx)
}

fn go(frame: &Entity<Frame>, at: At, work: &Path, cx: &mut VisualTestContext) {
    let page = |key: &str| match key {
        "Inbox" => Key::Inbox,
        _ => Key::Notebook(work.to_path_buf()),
    };
    let note = under(work, "meetings/plan.org");
    cx.update(|window, cx| {
        frame.update(cx, |f, cx| match at {
            At::Home => {}
            At::Page(key) => f.show_page(page(key), window, cx),
            At::Note | At::Pinned | At::HomeButton => f.open_note(note, window, cx),
        })
    });
    cx.run_until_parked();
    if let At::Note | At::Pinned | At::HomeButton = at {
        let pinned = matches!(at, At::Pinned);
        cx.update(|window, cx| frame.update(cx, |f, cx| f.set_pinned(pinned, window, cx)));
        cx.run_until_parked();
    }
}
fn naming(frame: &Entity<Frame>, cx: &mut VisualTestContext) -> Option<(&'static str, Key, bool)> {
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    cx.update(|window, cx| {
        let f = frame.read(cx);
        let editing = |t: &Entity<super::notebook_tree::NotebookTree>| {
            t.read(cx).list.read(cx).editing().as_deref()
                == Some(super::notebook_commands::NEW_NOTE_ID)
        };
        if let Shown::Notebook(page) = &f.shown
            && editing(&page.read(cx).tree)
        {
            return Some(("page", page.read(cx).tab.clone(), false));
        }
        f.drawer
            .tree()
            .filter(|t| f.drawer_shown(window) && editing(t))?;
        Some(("drawer", f.drawer.chosen.clone(), f.docks(window)))
    })
}

fn screen(frame: &Entity<Frame>, cx: &mut VisualTestContext) -> (String, bool) {
    frame.read_with(cx, |f, cx| {
        let name = match &f.shown {
            Shown::Dashboard(_) => "Home".to_owned(),
            Shown::Notebook(p) => match &p.read(cx).tab {
                Key::Notebook(root) => root.file_name().unwrap().to_string_lossy().into_owned(),
                _ => "Inbox".to_owned(),
            },
            Shown::Note(shell) => shell.read(cx).name(),
            Shown::Empty(_) => "Inbox".to_owned(),
        };
        (name, f.history.can(Step::Forward))
    })
}

#[test]
fn ctrl_n_names_a_note_in_the_lit_tab_s_inbox_and_escape_leaves_no_file() {
    let cases = [
        (
            At::Home,
            980.,
            "inbox",
            ("page", "Inbox", false),
            ("Inbox", "Home"),
        ),
        (
            At::Page("Inbox"),
            980.,
            "inbox",
            ("page", "Inbox", false),
            ("Inbox", "Inbox"),
        ),
        (
            At::Page("work"),
            980.,
            "",
            ("page", "work", false),
            ("work", "work"),
        ),
        (
            At::Note,
            980.,
            "",
            ("drawer", "work", false),
            ("work", "plan"),
        ),
        (
            At::Pinned,
            980.,
            "",
            ("drawer", "work", true),
            ("work", "plan"),
        ),
        (
            At::Pinned,
            500.,
            "",
            ("drawer", "work", false),
            ("work", "plan"),
        ),
        (
            At::HomeButton,
            980.,
            "inbox",
            ("drawer", "Inbox", false),
            ("Inbox", "plan"),
        ),
        (
            At::Home,
            500.,
            "inbox",
            ("page", "Inbox", false),
            ("Inbox", "Home"),
        ),
    ];
    for (at, width, into, (named, named_tab, docked), (lit, back)) in cases {
        let dir = tempfile::tempdir().unwrap();
        let work = runtime::canonicalize(&notebook(&real(&dir))).unwrap();
        let tab = runtime::Tab::Notebook {
            root: work.clone(),
            look: runtime::Look::default(),
        };
        let mut app = app();
        let (frame, cx) = dashboard(&mut app, vec![tab]);
        cx.simulate_resize(size(px(width), px(760.)));
        let made = under(&work, into).join("Idea.org");
        let case = format!("at {at:?} {width}");
        let key = |name: &str| match name {
            "Inbox" => Key::Inbox,
            _ => Key::Notebook(work.clone()),
        };
        go(&frame, at, &work, cx);
        let press = |cx: &mut VisualTestContext| {
            match at {
                At::HomeButton => cx.update(|window, cx| {
                    frame.update(cx, |f, cx| f.new_note(Key::Home, window, cx))
                }),
                _ => cx.simulate_keystrokes(&cmd("n")),
            }
            cx.run_until_parked();
        };
        press(cx);
        let want_naming = Some((named, key(named_tab), docked));
        assert_eq!(naming(&frame, cx), want_naming, "{case}");
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert_eq!(naming(&frame, cx), None, "{case}");
        assert_eq!(screen(&frame, cx), (back.to_owned(), false), "{case}");
        let inbox_made = !into.is_empty() && under(&work, into).exists();
        assert!(!made.exists() && !inbox_made, "{case}");
        let want = key(lit);

        press(cx);
        cx.simulate_input("Id");
        press(cx);
        assert_eq!(
            naming(&frame, cx),
            want_naming,
            "{case}: again, it keeps naming"
        );
        cx.simulate_input("ea");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        let (shown, key, caret) = frame.read_with(cx, |f, cx| {
            let shell = f.shell().unwrap().read(cx);
            let caret = shell.page.read(cx).editor.sel.head;
            (shell.path.as_path().to_path_buf(), f.lit(cx), caret)
        });
        assert_eq!(shown, made, "{case}");
        assert_eq!(key, want, "{case}");
        assert_eq!(caret, "#+title: Idea\n".len(), "{case}");
        cx.update(|window, cx| frame.update(cx, |f, cx| f.step(Step::Back, window, cx)));
        cx.run_until_parked();
        assert_eq!(screen(&frame, cx).0, back, "{case}");
        cx.update(|window, cx| {
            frame.update(cx, |f, cx| {
                f.tab_menu(Key::Inbox, Default::default(), window, cx)
            })
        });
        cx.run_until_parked();
        let reveals = frame.read_with(cx, |f, _| f.tab_menu_reveals());
        let inbox_there = under(&work, "inbox").exists();
        assert_eq!(reveals, Some(inbox_there), "{case}");
        super::tests::close_windows(&app);
    }
}

#[test]
fn with_no_notebook_ctrl_n_and_new_note_open_the_inbox_s_page_which_says_why() {
    let mut app = app();
    let (frame, cx) = dashboard(&mut app, Vec::new());
    for press in [cmd("n"), String::new()] {
        cx.update(|window, cx| frame.update(cx, |f, cx| f.go_home(window, cx)));
        cx.run_until_parked();
        match press.is_empty() {
            true => {
                cx.update(|window, cx| frame.update(cx, |f, cx| f.new_note(Key::Home, window, cx)))
            }
            false => cx.simulate_keystrokes(&press),
        }
        cx.run_until_parked();
        let empty = frame.read_with(cx, |f, _| matches!(&f.shown, Shown::Empty(Key::Inbox)));
        assert!(empty, "{press:?}");
    }
}

#[test]
fn the_inbox_lists_its_notes_with_no_tree_to_switch_to_and_no_new_folder() {
    let dir = tempfile::tempdir().unwrap();
    let work = runtime::canonicalize(&notebook(&real(&dir))).unwrap();
    let tab = runtime::Tab::Notebook {
        root: work.clone(),
        look: runtime::Look::default(),
    };
    let mut app = app();
    let (frame, cx) = dashboard(&mut app, vec![tab]);
    cx.update(|_, cx| super::ui_state::keep(&Key::Inbox, false, |s| s.tree = true, cx));
    for (key, trees) in [(Key::Inbox, false), (Key::Notebook(work.clone()), true)] {
        cx.update(|window, cx| frame.update(cx, |f, cx| f.show_page(key.clone(), window, cx)));
        cx.run_until_parked();
        let tree = frame.read_with(cx, |f, cx| match &f.shown {
            Shown::Notebook(page) => page.read(cx).tree.clone(),
            _ => panic!("{key:?} shows its page"),
        });
        tree.update(cx, |t, cx| t.set_tree(true, cx));
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        let mut shown = |name| cx.update(|_, cx| ui_kit::Controls::get(cx, name)).is_some();
        let (switch, folder) = (shown("view-tree"), shown("new-folder"));
        assert_eq!((switch, folder), (trees, trees), "{key:?}");
        assert_eq!(tree.read_with(cx, |t, _| t.tree()), trees, "{key:?}");
    }
}
