use super::cross_tests::drag_onto;
use super::notebook_commands::NEW_NOTE_ID;
use super::notebook_commands_tests::{page_on_plan, rescan, with_page, with_page_in};
use super::notebook_page_tests::drawn;
use super::paste_tests::{COPY, CUT, Frame, keys_on, put, row_id};
use super::tests::{app, folder, real};
use gpui::{Entity, VisualTestContext};
use notebook::Scope;
use runtime::spine::Key;
use runtime::{Look, Query, Sources};
use std::fs;
use std::path::{Path, PathBuf};
use testkit::under;

fn view(id: &str, folder: PathBuf, filter: Option<&str>, inbox: Option<PathBuf>) -> runtime::Tab {
    runtime::Tab::View {
        id: id.into(),
        query: Query {
            sources: Sources::Folders(vec![folder]),
            filter: filter.map(Into::into),
        },
        inbox,
        look: Look::default(),
    }
}

/// `meetings` keeps its new notes, `hiring` sends them to the Inbox, `aside` puts them in
/// hiring/, and `tagged` waits for lists over queries.
fn with_views(work: &Path, cx: &mut VisualTestContext) {
    set_tabs(
        vec![
            folder(work.to_path_buf()),
            view(
                "meetings",
                work.join("meetings"),
                None,
                Some(work.join("meetings")),
            ),
            view("hiring", work.join("hiring"), None, None),
            view(
                "aside",
                work.join("meetings"),
                None,
                Some(work.join("hiring")),
            ),
            view("tagged", work.to_path_buf(), Some("#release"), None),
        ],
        cx,
    );
}

pub(super) fn set_tabs(tabs: Vec<runtime::Tab>, cx: &mut VisualTestContext) {
    let config = runtime::Config {
        tabs,
        ..Default::default()
    };
    cx.update(|_, cx| super::tests::set_config(config, cx));
    cx.run_until_parked();
}

pub(super) fn show(frame: &Entity<super::frame::Frame>, key: &Key, cx: &mut VisualTestContext) {
    cx.update(|window, cx| frame.update(cx, |f, cx| f.show_page(key.clone(), window, cx)));
    cx.run_until_parked();
}

fn key(id: &str) -> Key {
    Key::View(id.into())
}

#[test]
fn a_folder_view_is_a_tab_whose_page_lists_its_folder() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (frame, work, cx) = page_on_plan(&mut app, &real(&dir));
    with_views(&work, cx);
    let spine = cx.update(|_, cx| super::spine_tabs::spine(cx));
    let keys: Vec<_> = spine.iter().map(|t| t.key().clone()).collect();
    let mut want = vec![Key::Home, Key::Inbox, Key::Notebook(work.clone())];
    want.extend(["meetings", "hiring", "aside"].map(key));
    assert_eq!(keys, want);
    for id in ["meetings", "hiring", "aside"] {
        assert!(drawn(cx, &format!("tab-view-{id}")), "{id}");
    }
    show(&frame, &key("meetings"), cx);
    assert_eq!(with_page(&frame, cx, |p, _| p.tab.clone()), key("meetings"));
    let row = |rel: &str| format!("row-{}", row_id(&work, rel));
    assert!(drawn(cx, &row("meetings/plan.org")));
    assert!(!drawn(cx, &row("release.org")));
}

#[test]
fn a_view_takes_a_drop_only_where_it_then_shows_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (frame, work, cx) = page_on_plan(&mut app, &real(&dir));
    with_views(&work, cx);
    let release = row_id(&work, "release.org");
    for id in ["hiring", "aside"] {
        drag_onto(cx, &release, &format!("tab-view-{id}"));
        assert!(work.join("release.org").exists(), "{id} takes no drop");
    }
    with_page(&frame, cx, |p, cx| p.start_drag(&release, cx));
    for (id, takes) in [("hiring", false), ("aside", false), ("meetings", true)] {
        show(&frame, &key(id), cx);
        let lit = with_page(&frame, cx, |p, cx| p.takes_drop(&p.dir_at(None), cx));
        assert_eq!(lit, takes, "{id}'s list");
    }
    show(&frame, &Key::Notebook(work.clone()), cx);
    drag_onto(cx, &release, "tab-view-meetings");
    assert!(
        under(&work, "meetings/release.org").exists(),
        "meetings keeps it"
    );
}

#[test]
fn the_menu_below_the_rows_shows_the_inbox_in_the_file_manager_once_the_walk_finds_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (frame, work, cx) = page_on_plan(&mut app, &real(&dir));
    show(&frame, &Key::Inbox, cx);
    let shows = |cx: &mut VisualTestContext| {
        let at = Default::default();
        with_page_in(&frame, cx, |p, w, cx| p.show_menu(None, at, w, cx));
        assert!(drawn(cx, "menu-New note here"));
        let shows = drawn(cx, "menu-Show in file manager");
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        shows
    };
    assert!(!shows(cx), "not made");
    let inbox = work.join("inbox");
    fs::create_dir_all(&inbox).unwrap();
    fs::write(inbox.join("first.org"), "").unwrap();
    let pause = runtime::test_support::IoPause::before();
    rescan(&frame, cx);
    assert!(pause.try_take_started());
    assert!(!shows(cx), "not yet walked");
    pause.release();
    cx.run_until_parked();
    assert!(shows(cx), "made, once the walk finds it while partial");
    drop(pause);
    cx.run_until_parked();
    assert!(shows(cx), "made, once read");
    fs::remove_dir_all(&inbox).unwrap();
    rescan(&frame, cx);
    assert!(!shows(cx), "gone");
    let made = cx.update(|_, cx| super::files::create_named_note(inbox.clone(), "n".into(), cx));
    cx.run_until_parked();
    assert!(made.is_ready() && inbox.join("n.org").exists());
    assert!(shows(cx), "made by a new note");
}

fn shown(frame: &Frame, cx: &mut VisualTestContext) -> Key {
    with_page(frame, cx, |p, _| p.tab.clone())
}

fn new_note(frame: &Frame, cx: &mut VisualTestContext) {
    with_page_in(frame, cx, |p, w, cx| {
        p.start_new_note(p.target_dir(cx), w, cx)
    });
    cx.run_until_parked();
}

/// The page shown, and the folder its tree names a new note in.
fn naming(frame: &Frame, cx: &mut VisualTestContext) -> (Key, Option<PathBuf>) {
    with_page(frame, cx, |p, cx| {
        let editing = p.list.read(cx).editing().as_deref() == Some(NEW_NOTE_ID);
        (
            p.tab.clone(),
            p.pending_new_note.clone().filter(|_| editing),
        )
    })
}

fn hold(frame: &Frame, work: &Path, rel: &str, keys: &str, back: &Key, cx: &mut VisualTestContext) {
    show(frame, &Key::Notebook(work.to_path_buf()), cx);
    keys_on(frame, Some(&row_id(work, rel)), keys, cx);
    show(frame, back, cx);
}

fn refused(cx: &mut VisualTestContext, answer: &str) -> bool {
    let answered = std::panic::AssertUnwindSafe(|| cx.simulate_prompt_answer(answer));
    let refused = std::panic::catch_unwind(answered).is_err();
    cx.run_until_parked();
    refused
}

#[test]
fn a_view_whose_inbox_another_notebook_s_tab_shows_pastes_there_and_names_there() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (frame, work, cx) = page_on_plan(&mut app, &real(&dir));
    let personal = real(&dir).join("personal");
    fs::create_dir_all(&personal).unwrap();
    fs::write(personal.join("release.org"), "theirs").unwrap();
    fs::write(work.join("linked.org"), "[[file:release.org]]\n").unwrap();
    rescan(&frame, cx);
    let into = Some(personal.clone());
    let away = view("away", work.join("meetings"), None, into);
    set_tabs(
        vec![folder(work.clone()), folder(personal.clone()), away],
        cx,
    );
    let theirs = Scope::Folder(personal.clone());
    let theirs = cx.update(|_, cx| super::registry::acquire_notebook(theirs, cx));
    cx.run_until_parked();
    let index = theirs.read_with(cx, |nb, _| nb.snapshot().complete());
    assert!(index.is_some_and(|i| i.has(&personal.join("release.org"))));
    let away = key("away");
    show(&frame, &away, cx);
    assert_eq!(put(&frame, None, None, None, cx), None, "nothing held");
    assert_eq!(fs::read_dir(&personal).unwrap().count(), 1, "nothing held");

    hold(&frame, &work, "linked.org", CUT, &away, cx);
    let asked = put(&frame, None, None, Some("Move anyway"), cx).map(|(m, _)| m);
    assert_eq!(asked.as_deref(), Some("1 link will break"), "a cross move");
    assert!(personal.join("linked.org").exists() && !work.join("linked.org").exists());
    assert_eq!(shown(&frame, cx), away, "the view stays");

    hold(&frame, &work, "release.org", COPY, &away, cx);
    let asked = put(&frame, None, None, None, cx).map(|(m, _)| m);
    assert_eq!(asked.as_deref(), Some("release.org is there already"));
    assert!(
        refused(cx, "Rename"),
        "no Rename where the row is not in view"
    );
    for answer in ["Keep both", "Replace"] {
        put(&frame, None, None, Some(answer), cx);
    }
    assert!(personal.join("release 2.org").exists(), "Keep both");
    let text = fs::read_to_string(personal.join("release.org")).unwrap();
    assert_eq!(text, fs::read_to_string(work.join("release.org")).unwrap());
    let left = with_page(&frame, cx, |p, cx| {
        (p.pick.clone(), p.list.read(cx).editing())
    });
    assert_eq!(left, (None, None), "nothing left to pick or rename");

    new_note(&frame, cx);
    let there = Key::Notebook(personal.clone());
    assert_eq!(naming(&frame, cx), (there, Some(personal)));
}

#[test]
fn a_view_showing_its_own_inbox_a_notebook_and_an_unlisted_repository_name_and_paste_in_place() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (frame, work, cx) = page_on_plan(&mut app, &real(&dir));
    let repo = real(&dir).join("repo");
    fs::create_dir_all(repo.join(".git")).unwrap();
    fs::write(repo.join("r.org"), "#+title: R\n").unwrap();
    with_views(&work, cx);
    let cases = [
        (key("meetings"), work.join("meetings"), "release.org"),
        (
            Key::Notebook(work.clone()),
            work.clone(),
            "meetings/standup.org",
        ),
        (
            Key::Notebook(repo.clone()),
            repo.clone(),
            "meetings/plan.org",
        ),
    ];
    for (tab, inbox, rel) in cases {
        show(&frame, &tab, cx);
        new_note(&frame, cx);
        assert_eq!(naming(&frame, cx), (tab.clone(), Some(inbox.clone())));
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        hold(&frame, &work, rel, COPY, &tab, cx);
        assert_eq!(put(&frame, None, None, None, cx), None, "{tab:?}");
        let name = Path::new(rel).file_name().unwrap();
        assert!(inbox.join(name).exists(), "{tab:?} pastes in place");
        assert_eq!(shown(&frame, cx), tab);
    }
}

#[test]
fn a_view_whose_inbox_another_view_shows_names_there_once_and_leaves_its_folder_unshown() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (frame, work, cx) = page_on_plan(&mut app, &real(&dir));
    let hiring = work.join("hiring");
    let tabs = vec![
        view("hiring", hiring.clone(), None, None),
        view("aside", work.join("meetings"), None, Some(hiring.clone())),
        folder(work.clone()),
    ];
    set_tabs(tabs, cx);
    show(&frame, &key("aside"), cx);
    with_page_in(&frame, cx, |p, window, cx| {
        p.show_menu(None, Default::default(), window, cx)
    });
    assert!(drawn(cx, "menu-New note here") && drawn(cx, "menu-Paste"));
    assert!(!drawn(cx, "menu-Show in file manager"));
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    new_note(&frame, cx);
    assert_eq!(naming(&frame, cx), (key("hiring"), Some(hiring)));
}

#[test]
fn paste_rename_clears_a_hiding_filter_and_is_not_offered_for_a_folder_in_list_mode() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (frame, work, cx) = page_on_plan(&mut app, &real(&dir));
    super::notebook_tree_tests::tree(&frame, cx);
    fs::write(under(&work, "meetings/release.org"), "").unwrap();
    fs::create_dir(under(&work, "meetings/hiring")).unwrap();
    rescan(&frame, cx);
    keys_on(&frame, Some(&row_id(&work, "release.org")), COPY, cx);
    with_page_in(&frame, cx, |p, w, cx| {
        p.filter.update(cx, |f, cx| f.set_value("plan", w, cx));
        p.resort(cx);
    });
    cx.run_until_parked();
    assert!(put(&frame, None, Some("folder:meetings"), Some("Rename"), cx).is_some());
    let editing = with_page(&frame, cx, |p, cx| p.list.read(cx).editing());
    assert_eq!(
        editing.as_deref(),
        Some(row_id(&work, "meetings/release 2.org").as_str())
    );
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();

    keys_on(&frame, Some("folder:hiring"), COPY, cx);
    with_page(&frame, cx, |p, cx| p.set_tree(false, cx));
    with_page_in(&frame, cx, |p, w, cx| p.paste(work.join("meetings"), w, cx));
    cx.run_until_parked();
    assert!(cx.pending_prompt().is_some());
    assert!(refused(cx, "Rename"));
}
