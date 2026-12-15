use super::frame::Frame;
use super::{Shell, history::Step};
use gpui::{
    App, Context, Entity, TestAppContext, TestDispatcher, VisualTestContext, Window, WindowHandle,
    px, size,
};
use std::{fs, path::Path, path::PathBuf, time::Duration};

pub(super) fn cmd(key: &str) -> String {
    let m = if cfg!(target_os = "macos") {
        "cmd"
    } else {
        "ctrl"
    };
    format!("{m}-{key}")
}

pub(super) fn step_key(step: Step) -> &'static str {
    let [back, forward] = super::header::step_keys(cfg!(target_os = "macos"));
    match step {
        Step::Back => back,
        Step::Forward => forward,
    }
}

pub(super) fn real(dir: &tempfile::TempDir) -> PathBuf {
    runtime::canonicalize(dir.path()).unwrap()
}

pub(super) fn under(root: &std::path::Path, rel: &str) -> PathBuf {
    rel.split('/')
        .fold(root.to_path_buf(), |p, part| p.join(part))
}

pub(super) fn app() -> TestAppContext {
    // On Windows the headless platform shapes no text (GPUI's no-op text system), so take the real one's.
    let text = gpui_platform::current_platform(cfg!(not(windows))).text_system();
    let app = TestAppContext::build_with_text_system(TestDispatcher::new(7), None, text);
    app.update(|cx| super::registry::init_runtime(cx, false, None));
    app
}

pub(super) fn set_config(config: runtime::Config, cx: &mut App) {
    super::settings::settings(cx).update(cx, |s, cx| s.set(config, cx));
}

pub(super) fn open(
    app: &mut TestAppContext,
    path: PathBuf,
) -> (Entity<Shell>, &mut VisualTestContext) {
    app.update(crate::init);
    let canon = runtime::CanonicalPath::resolve(&path).unwrap();
    app.update(|cx| {
        let mut listed = super::settings::roots(cx);
        if let notebook::Scope::Loose(_) = notebook::Scope::for_note(canon.as_path(), &listed) {
            listed.push(canon.as_path().parent().unwrap().to_path_buf());
            set_config(
                runtime::Config {
                    tabs: listed.into_iter().map(folder).collect(),
                    ..Default::default()
                },
                cx,
            );
        }
    });
    let listed = app.update(|cx| super::settings::roots(cx));
    let (frame, cx) = app.add_window_view(move |window, cx| {
        let scope = notebook::Scope::for_note(canon.as_path(), &listed);
        let config = super::settings::config(cx);
        let base = runtime::read_note(&canon).unwrap();
        let modified = std::fs::metadata(canon.as_path())
            .and_then(|m| m.modified())
            .ok();
        let loaded = super::doc::LoadedNote {
            path: canon,
            scope,
            config,
            base,
            modified,
        };
        Frame::note(loaded, None, window, cx)
    });
    let shell = frame.read_with(cx, |f, _| f.shell().unwrap().clone());
    cx.simulate_resize(size(px(900.), px(800.)));
    cx.run_until_parked();
    (shell, cx)
}

pub(super) fn close_windows(app: &TestAppContext) {
    app.update(|cx| {
        for w in cx.windows() {
            let _ = w.update(cx, |_, window, _| window.remove_window());
        }
    });
    app.run_until_parked();
}

pub(super) fn folder(path: PathBuf) -> runtime::Tab {
    runtime::Tab::Notebook {
        root: path,
        look: runtime::Look::default(),
    }
}

pub(super) fn frame(cx: &mut VisualTestContext) -> Entity<Frame> {
    cx.update(|window, _| window.root::<Frame>().flatten().unwrap())
}

#[derive(Clone)]
pub(super) struct NoteWindow {
    frame: WindowHandle<Frame>,
    shell: Entity<Shell>,
}

impl NoteWindow {
    pub fn update<R>(
        &self,
        cx: &mut App,
        f: impl FnOnce(&mut Shell, &mut Window, &mut Context<Shell>) -> R,
    ) -> Result<R, ()> {
        let shell = self.shell.clone();
        (self.frame)
            .update(cx, |_, window, cx| {
                shell.update(cx, |s, cx| f(s, window, cx))
            })
            .map_err(|_| ())
    }

    pub fn read_with<R>(&self, cx: &App, f: impl FnOnce(&Shell, &App) -> R) -> Result<R, ()> {
        Ok(f(self.shell.read(cx), cx))
    }
}

pub(super) fn note_windows(cx: &App) -> Vec<NoteWindow> {
    let windows = cx
        .windows()
        .into_iter()
        .filter_map(|w| w.downcast::<Frame>());
    windows
        .filter_map(|frame| {
            let shell = frame.read(cx).ok()?.shell()?.clone();
            Some(NoteWindow { frame, shell })
        })
        .collect()
}

pub(super) fn text(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> String {
    shell.read_with(cx, |s, cx| s.page.read(cx).text().to_owned())
}

pub(super) fn caret(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> usize {
    shell.read_with(cx, |s, cx| s.page.read(cx).editor.sel.head)
}

pub(super) fn follow(shell: &Entity<Shell>, cx: &mut VisualTestContext, label: &str) -> usize {
    let at = text(shell, cx).find(label).unwrap() + 1;
    let page = shell.read_with(cx, |s, _| s.page.clone());
    page.update(cx, |p, cx| p.set_caret(at, cx));
    cx.simulate_keystrokes(&cmd("enter"));
    at
}

pub(super) fn notes(dir: &Path, a: &str, b: &str) -> (PathBuf, PathBuf) {
    let (pa, pb) = (dir.join("a.org"), dir.join("b.org"));
    fs::write(&pa, a).unwrap();
    fs::write(&pb, b).unwrap();
    (pa, pb)
}

fn set_leased(shell: &Entity<Shell>, cx: &mut VisualTestContext, leased: bool) {
    shell.update(cx, |s, cx| {
        let path = s.path.clone();
        s.store.update(cx, |st, cx| {
            st.send(&path, runtime::Input::LeaseChanged { leased }, cx)
        });
    });
}

pub(super) fn watch_changed(shell: &Entity<Shell>, cx: &mut VisualTestContext, path: &Path) {
    let ev = runtime::WatchEvent::Changed(vec![path.to_path_buf()]);
    shell.update(cx, |s, cx| {
        s.notebook
            .update(cx, |nb, cx| nb.dispatch_watch_event(&ev, cx));
    });
    cx.run_until_parked();
}

#[test]
fn saves_exact_source_and_autosaves_edits() {
    let dir = tempfile::tempdir().unwrap();
    let path = real(&dir).join("note.org");
    let source = "\n#+TiTlE: Sample  \n\nText with *bold* and λ";
    fs::write(&path, source).unwrap();
    let mut app = app();
    let clock = app.executor();
    let (_, cx) = open(&mut app, path.clone());
    cx.simulate_keystrokes(&cmd("s"));
    assert_eq!(fs::read_to_string(&path).unwrap(), source);
    cx.simulate_keystrokes(&cmd("end"));
    cx.simulate_input("!");
    assert_eq!(fs::read_to_string(&path).unwrap(), source);
    clock.advance_clock(Duration::from_millis(500));
    cx.run_until_parked();
    assert_eq!(fs::read_to_string(&path).unwrap(), format!("{source}!"));
    cx.simulate_input("?");
    cx.simulate_keystrokes(&cmd("s"));
    assert_eq!(fs::read_to_string(&path).unwrap(), format!("{source}!?"));
}

#[test]
fn follows_a_saved_heading_id_and_restores_the_caret_on_back() {
    let dir = tempfile::tempdir().unwrap();
    let path = real(&dir).join("note.org");
    let source = "Jump to [[id:new][there]].\n\n* Target\n:PROPERTIES:\n:ID: old\n:END:\n";
    fs::write(&path, source).unwrap();
    let mut app = app();
    let (shell, cx) = open(&mut app, path.clone());
    let page = shell.read_with(cx, |s, _| s.page.clone());
    page.update(cx, |p, cx| p.set_caret(source.find("old").unwrap(), cx));
    cx.simulate_keystrokes("shift-right shift-right shift-right");
    cx.simulate_input("new");
    let link_caret = follow(&shell, cx, "there");
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        source.replace("old", "new")
    );
    assert_eq!(caret(&shell, cx), source.find("* Target").unwrap());
    cx.simulate_keystrokes(step_key(Step::Back));
    assert_eq!(caret(&shell, cx), link_caret);
}

#[test]
fn an_id_opens_where_its_heading_is_now_and_back_reads_the_note_again() {
    let dir = tempfile::tempdir().unwrap();
    let target = "* Other\n* Target\n:PROPERTIES:\n:ID: t\n:END:\n";
    let (a, b) = notes(&real(&dir), "See [[id:t][target]].\n", target);
    let mut app = app();
    let (shell, cx) = open(&mut app, a.clone());
    let moved = format!("* New first\nText\n{target}");
    fs::write(&b, &moved).unwrap();
    follow(&shell, cx, "target");
    assert_eq!(text(&shell, cx), moved);
    assert_eq!(caret(&shell, cx), moved.find("* Target").unwrap());

    let grown = "See [[id:new][the new part]].\n* New\n:PROPERTIES:\n:ID: new\n:END:\n";
    fs::write(&a, grown).unwrap();
    cx.simulate_keystrokes(step_key(Step::Back));
    assert_eq!(text(&shell, cx), grown, "Back reads the note again");
    follow(&shell, cx, "the new part");
    assert_eq!(
        super::report_tests::alerted(cx),
        None,
        "its new IDs lead somewhere"
    );
    shell.read_with(cx, |s, _| assert_eq!(s.path.as_path(), a));
    assert_eq!(caret(&shell, cx), grown.find("* New").unwrap());
}

type Gone = (&'static str, &'static str, fn(&Path));

#[test]
fn a_link_whose_target_is_gone_is_reported_once_and_leaves_the_page_and_the_history() {
    const TARGET: &str = "* Target\n:PROPERTIES:\n:ID: target-id\n:END:\n";
    let cases: [Gone; 3] = [
        ("its ID went", TARGET, |b| {
            fs::write(b, "* Target, its ID gone\n").unwrap()
        }),
        ("its note was deleted", TARGET, |b| {
            fs::remove_file(b).unwrap()
        }),
        ("it never was", "B\n", |_| {}),
    ];
    for (what, b_text, gone) in cases {
        let dir = tempfile::tempdir().unwrap();
        let a_text = "See [[id:target-id][target]].\n";
        let (a, b) = notes(&real(&dir), a_text, b_text);
        let mut app = app();
        let (shell, cx) = open(&mut app, a.clone());
        gone(&b);
        let at = follow(&shell, cx, "target");
        let message = super::report_tests::alerted(cx);
        assert!(message.is_some(), "{what}: a dialog says why");
        assert_eq!(super::report_tests::alerted(cx), None, "{what}: only one");
        if b_text != TARGET {
            assert!(message.unwrap().contains("target-id"), "{what}");
        }
        shell.read_with(cx, |s, _| assert_eq!(s.path.as_path(), a, "{what}"));
        frame(cx).read_with(cx, |f, _| {
            assert!(!f.history.can(Step::Back) && !f.history.can(Step::Forward));
        });
        assert_eq!(text(&shell, cx), a_text, "{what}");
        assert_eq!(caret(&shell, cx), at, "{what}");
    }
}

#[test]
fn edits_in_two_notes_save_across_a_link_and_back() {
    let dir = tempfile::tempdir().unwrap();
    let (a_text, b_text) = (
        "See [[id:t][target]].\n",
        "* Target\n:PROPERTIES:\n:ID: t\n:END:\n",
    );
    let (a, b) = notes(&real(&dir), a_text, b_text);
    let mut app = app();
    let clock = app.executor();
    let (shell, cx) = open(&mut app, a.clone());
    cx.simulate_keystrokes(&cmd("end"));
    cx.simulate_input("A");
    let link = follow(&shell, cx, "target");
    cx.simulate_keystrokes(&cmd("end"));
    cx.simulate_input("B");
    cx.simulate_keystrokes(step_key(Step::Back));
    assert_eq!(caret(&shell, cx), link);
    clock.advance_clock(Duration::from_millis(500));
    cx.run_until_parked();
    assert_eq!(fs::read_to_string(&a).unwrap(), format!("{a_text}A"));
    assert_eq!(fs::read_to_string(&b).unwrap(), format!("{b_text}B"));
    shell.read_with(cx, |s, _| assert_eq!(s.path.as_path(), a));
}

#[test]
fn the_link_bar_names_a_note_as_following_the_link_finds_it() {
    let dir = tempfile::tempdir().unwrap();
    let root = real(&dir);
    fs::create_dir_all(root.join(".git")).unwrap();
    let a = root.join("a.org");
    let body = ":PROPERTIES:\n:ID: Root-A\n:END:\n#+title: Alpha\n\nTo [[id:root-a][myself]], to [[id:ROOT-A][me]], and [[file:b.org][b]], [[id:gone][nowhere]].\n";
    fs::write(&a, body).unwrap();
    fs::write(root.join("b.org"), "#+title: Beta\n").unwrap();
    let mut app = app();
    let (shell, cx) = open(&mut app, a);
    for (label, shown) in [
        ("myself", "Alpha"),
        ("me]", "Alpha"),
        ("b]", "Beta"),
        ("nowhere", "No such note"),
    ] {
        let at = body.find(label).unwrap();
        let named = shell.update(cx, |s, cx| {
            s.page.update(cx, |p, cx| {
                p.set_caret(at, cx);
                p.link_destination()
            })
        });
        assert_eq!(named.as_deref(), Some(shown), "{label}");
    }
}

#[test]
fn external_conflict_blocks_overwrite_and_stays_on_note() {
    let dir = tempfile::tempdir().unwrap();
    let (a, _) = notes(
        &real(&dir),
        "See [[id:t][target]].\n",
        "* Target\n:PROPERTIES:\n:ID: t\n:END:\n",
    );
    let mut app = app();
    let (shell, cx) = open(&mut app, a.clone());
    cx.simulate_keystrokes(&cmd("end"));
    cx.simulate_input("local");
    fs::write(&a, "external edit\n").unwrap();
    follow(&shell, cx, "target");
    assert_eq!(fs::read_to_string(&a).unwrap(), "external edit\n");
    let failure = super::report_tests::alerted(cx);
    assert!(failure.is_some_and(|e| e.contains("changed on disk")));
    shell.read_with(cx, |s, _| assert_eq!(s.path.as_path(), a));
}

#[test]
fn document_lease_blocks_navigation_but_not_close() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b) = notes(
        &real(&dir),
        "See [[id:t][target]].\n",
        "* Target\n:PROPERTIES:\n:ID: t\n:END:\n",
    );
    let mut app = app();
    let (shell, cx) = open(&mut app, a.clone());
    set_leased(&shell, cx, true);
    follow(&shell, cx, "target");
    shell.read_with(cx, |s, _| assert_eq!(s.path.as_path(), a));

    set_leased(&shell, cx, false);
    follow(&shell, cx, "target");
    shell.read_with(cx, |s, _| assert_eq!(s.path.as_path(), b));

    set_leased(&shell, cx, true);
    assert!(shell.update_in(cx, |s, w, cx| s.request_close(w, cx)));
}

#[test]
fn external_change_auto_reloads_clean_note_and_defers_while_leased() {
    let dir = tempfile::tempdir().unwrap();
    let path = real(&dir).join("note.org");
    fs::write(&path, "line 1\nline 2\n").unwrap();
    let mut app = app();
    let (shell, cx) = open(&mut app, path.clone());
    let page = shell.read_with(cx, |s, _| s.page.clone());
    page.update(cx, |p, cx| p.set_caret("line 1\nli".len(), cx));

    fs::write(&path, "line 1\nline two\n").unwrap();
    watch_changed(&shell, cx, &path);
    assert_eq!(text(&shell, cx), "line 1\nline two\n");
    assert_eq!(caret(&shell, cx), "line 1\nli".len());

    set_leased(&shell, cx, true);
    fs::write(&path, "line 1\nline three\n").unwrap();
    watch_changed(&shell, cx, &path);
    assert_eq!(text(&shell, cx), "line 1\nline two\n", "held back by lease");

    set_leased(&shell, cx, false);
    cx.run_until_parked();
    assert_eq!(text(&shell, cx), "line 1\nline three\n");

    set_leased(&shell, cx, true);
    fs::write(&path, "line 1\nline four\n").unwrap();
    watch_changed(&shell, cx, &path);
    fs::write(&path, "line 1\nline three\n").unwrap();
    watch_changed(&shell, cx, &path);
    set_leased(&shell, cx, false);
    cx.run_until_parked();
    assert_eq!(text(&shell, cx), "line 1\nline three\n", "no stale text");
}

#[test]
fn conflict_actions_reload_from_disk_or_keep_local_text() {
    let dir = tempfile::tempdir().unwrap();
    let path = real(&dir).join("note.org");
    fs::write(&path, "base\n").unwrap();
    let mut app = app();
    let (shell, cx) = open(&mut app, path.clone());

    cx.simulate_keystrokes(&cmd("end"));
    cx.simulate_input("mine");
    fs::write(&path, "disk\n").unwrap();
    watch_changed(&shell, cx, &path);
    shell.read_with(cx, |s, cx| assert!(s.is_conflict(cx)));

    shell.update(cx, |s, cx| s.keep_mine(cx));
    cx.run_until_parked();
    assert_eq!(fs::read_to_string(&path).unwrap(), "base\nmine");
    shell.read_with(cx, |s, cx| {
        assert!(!s.is_conflict(cx));
        assert!(!super::report_tests::save_failed(s, cx));
    });

    cx.simulate_input("!");
    fs::write(&path, "from disk 2\n").unwrap();
    watch_changed(&shell, cx, &path);
    shell.read_with(cx, |s, cx| assert!(s.is_conflict(cx)));

    shell.update(cx, |s, cx| s.reload_from_disk(cx));
    cx.run_until_parked();
    assert_eq!(text(&shell, cx), "from disk 2\n");
    shell.read_with(cx, |s, cx| {
        assert!(!s.is_conflict(cx));
        assert!(!super::report_tests::save_failed(s, cx));
    });

    fs::remove_file(&path).unwrap();
    watch_changed(&shell, cx, &path);
    shell.read_with(cx, |s, cx| assert!(s.is_conflict(cx), "deleted"));
    shell.update(cx, |s, cx| s.keep_mine(cx));
    cx.run_until_parked();
    assert_eq!(fs::read_to_string(&path).unwrap(), "from disk 2\n");
    shell.read_with(cx, |s, cx| {
        assert!(!s.is_conflict(cx));
        assert!(!super::report_tests::save_failed(s, cx));
    });
}

#[test]
fn open_or_focus_reuses_existing_window_and_opens_second_for_another_note() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b) = notes(&real(&dir), "#+title: A\n", "#+title: B\n");
    let ca = runtime::CanonicalPath::resolve(&a).unwrap();
    let cb = runtime::CanonicalPath::resolve(&b).unwrap();
    let app = app();
    app.update(crate::init);
    for (note, windows, what) in [
        (&ca, 1, "opens a window for the note"),
        (&ca, 1, "reuses the window for the same note"),
        (&cb, 2, "opens a second window for another note"),
    ] {
        app.update(|cx| crate::open_or_focus(note.clone(), cx));
        app.run_until_parked();
        assert_eq!(app.update(|cx| cx.windows().len()), windows, "{what}");
    }
    close_windows(&app);
}
