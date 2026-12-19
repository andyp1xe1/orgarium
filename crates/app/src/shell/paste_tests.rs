use super::notebook_commands_tests::{page_on_plan, rescan, with_page, with_page_in};
use super::notebook_tree_tests::{drag, tree};
use super::report_tests::alerted;
use super::tests::{app, real};
use gpui::VisualTestContext;
use std::fs;
use std::path::{Path, PathBuf};
use testkit::under;

pub(super) type Frame = gpui::Entity<super::frame::Frame>;

pub(super) fn keys_on(frame: &Frame, row: Option<&str>, keys: &str, cx: &mut VisualTestContext) {
    let row = row.map(|r| gpui::SharedString::from(r.to_owned()));
    with_page_in(frame, cx, |p, w, cx| {
        p.list.update(cx, |l, cx| {
            match &row {
                Some(row) => l.select(row, cx),
                None => l.clear_selection(cx),
            }
            l.focus(w, cx);
        })
    });
    cx.simulate_keystrokes(keys);
    cx.run_until_parked();
}

pub(super) fn put(
    frame: &Frame,
    hold: Option<(&str, &str)>,
    into: Option<&str>,
    answer: Option<&str>,
    cx: &mut VisualTestContext,
) -> Option<(String, String)> {
    if let Some((row, keys)) = hold {
        keys_on(frame, Some(row), keys, cx);
    }
    keys_on(frame, into, "secondary-v", cx);
    let asked = cx.pending_prompt();
    if let Some(answer) = answer {
        cx.simulate_prompt_answer(answer);
        cx.run_until_parked();
    }
    asked
}

fn at(work: &Path, rel: &str) -> PathBuf {
    rel.split('/').fold(work.to_path_buf(), |p, c| p.join(c))
}

pub(super) fn row_id(work: &Path, rel: &str) -> String {
    match rel.starts_with("folder:") {
        true => rel.to_owned(),
        false => runtime::encode_path(&at(work, rel)),
    }
}

fn held(frame: &Frame, cx: &mut VisualTestContext) -> bool {
    let work = with_page(frame, cx, |p, _| p.root.clone());
    held_on(frame, &row_id(&work, "release.org"), cx)
}

pub(super) fn held_on(frame: &Frame, row: &str, cx: &mut VisualTestContext) -> bool {
    keys_on(frame, Some(row), "shift-f10", cx);
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    let buttons = cx.update(|_, cx| cx.global::<ui_kit::Controls>().buttons.clone());
    let paste = buttons.get("menu-Paste").expect("the row menu shows Paste");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    !paste.disabled
}

struct Case {
    case: &'static str,
    hold: (&'static str, &'static str),
    into: &'static str,
    answer: Option<&'static str>,
    asked: Option<&'static str>,
    made: &'static [&'static str],
    gone: &'static [&'static str],
    held: bool,
}

pub(super) const CUT: &str = "secondary-x";
pub(super) const COPY: &str = "secondary-c";
const RELEASE: (&str, &str) = ("release.org", COPY);
const THERE: Option<&str> = Some("release.org is there already");

const PASTES: [Case; 10] = [
    Case {
        case: "a copy into a free name",
        hold: RELEASE,
        into: "folder:hiring",
        answer: None,
        asked: None,
        made: &["hiring/release.org", "release.org"],
        gone: &[],
        held: true,
    },
    Case {
        case: "Keep both",
        hold: RELEASE,
        into: "folder:hiring",
        answer: Some("Keep both"),
        asked: THERE,
        made: &["hiring/release 2.org"],
        gone: &[],
        held: true,
    },
    Case {
        case: "Replace",
        hold: RELEASE,
        into: "folder:hiring",
        answer: Some("Replace"),
        asked: THERE,
        made: &["hiring/release.org"],
        gone: &["hiring/release 3.org"],
        held: true,
    },
    Case {
        case: "Cancel",
        hold: RELEASE,
        into: "folder:hiring",
        answer: Some("Cancel"),
        asked: THERE,
        made: &[],
        gone: &["hiring/release 3.org"],
        held: true,
    },
    Case {
        case: "a copy where it is",
        hold: RELEASE,
        into: "release.org",
        answer: None,
        asked: None,
        made: &["release.org"],
        gone: &["release 2.org"],
        held: true,
    },
    Case {
        case: "a name only the disk knew",
        hold: RELEASE,
        into: "folder:meetings",
        answer: Some("Keep both"),
        asked: THERE,
        made: &["meetings/release.org", "meetings/release 2.org"],
        gone: &[],
        held: true,
    },
    Case {
        case: "inside itself",
        hold: ("folder:hiring", CUT),
        into: "folder:hiring/2025",
        answer: None,
        asked: None,
        made: &["hiring/2025/backend.org"],
        gone: &["hiring/2025/hiring"],
        held: true,
    },
    Case {
        case: "over the folder that holds it",
        hold: ("folder:hiring/hiring", CUT),
        into: "release.org",
        answer: Some("Keep both"),
        asked: Some("hiring is there already"),
        made: &["hiring 2"],
        gone: &["hiring/hiring"],
        held: false,
    },
    Case {
        case: "a cut where it is",
        hold: ("meetings/plan.org", CUT),
        into: "folder:meetings",
        answer: None,
        asked: None,
        made: &["meetings/plan.org"],
        gone: &[],
        held: false,
    },
    Case {
        case: "a cut",
        hold: ("meetings/plan.org", CUT),
        into: "folder:hiring",
        answer: None,
        asked: None,
        made: &["hiring/plan.org"],
        gone: &["meetings/plan.org"],
        held: false,
    },
];

#[test]
fn a_paste_does_nothing_where_it_is_or_inside_itself_and_asks_where_a_name_is_taken() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (frame, work, cx) = page_on_plan(&mut app, &real(&dir));
    tree(&frame, cx);
    let release = work.join("release.org");
    fs::write(&release, ":PROPERTIES:\n:ID: first\n:END:\n#+title: R\n").unwrap();
    fs::create_dir_all(under(&work, "hiring/hiring")).unwrap();
    rescan(&frame, cx);
    fs::write(under(&work, "meetings/release.org"), "").unwrap();
    for row in PASTES {
        let case = row.case;
        let hold = (row_id(&work, row.hold.0), row.hold.1);
        let into = row_id(&work, row.into);
        let asked = put(&frame, Some((&hold.0, hold.1)), Some(&into), row.answer, cx);
        assert_eq!(
            asked.map(|(m, _)| m).as_deref(),
            row.asked,
            "{case}: asked or silent"
        );
        for rel in row.made {
            assert!(at(&work, rel).exists(), "{case}: {rel} is there");
        }
        for rel in row.gone {
            assert!(!at(&work, rel).exists(), "{case}: {rel} is not");
        }
        assert_eq!(held(&frame, cx), row.held, "{case}: still held");
    }
    let copied = fs::read_to_string(under(&work, "hiring/release.org")).unwrap();
    assert!(!copied.contains("first"), "a copy gets a new ID: {copied}");
    let trashed = fs::read_dir(real(&dir).join("bin")).unwrap().count();
    assert_eq!(trashed, 1, "Replace trashed the one there");
    asks_without_replace_over_its_folder(&frame, &work, cx);
    paste_is_off_on_what_is_held_and_inside_it(&frame, &work, cx);
    later_steps(&frame, &work, cx);
}

fn asks_without_replace_over_its_folder(frame: &Frame, work: &Path, cx: &mut VisualTestContext) {
    fs::create_dir_all(under(work, "meetings/meetings")).unwrap();
    rescan(frame, cx);
    let note = row_id(work, "release.org");
    let hold = Some(("folder:meetings/meetings", CUT));
    let over = put(frame, hold, Some(&note), Some("Cancel"), cx);
    let copy = Some((note.as_str(), COPY));
    let taken = put(frame, copy, Some("folder:hiring"), Some("Cancel"), cx);
    let detail = |asked: Option<(String, String)>| asked.map(|(_, d)| d);
    assert_eq!(
        detail(over).as_deref(),
        Some(""),
        "over its folder: no Replace to explain"
    );
    let replace = Some("Replace puts the one there in the trash.");
    assert_eq!(
        detail(taken).as_deref(),
        replace,
        "a name taken offers Replace"
    );
}

fn paste_is_off_on_what_is_held_and_inside_it(
    frame: &Frame,
    work: &Path,
    cx: &mut VisualTestContext,
) {
    keys_on(frame, Some("folder:hiring"), "secondary-x", cx);
    let backend = row_id(work, "hiring/2025/backend.org");
    for (row, offered) in [
        ("folder:hiring", false),
        ("folder:hiring/2025", false),
        (backend.as_str(), false),
        ("folder:meetings", true),
    ] {
        keys_on(frame, Some(row), "shift-f10", cx);
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        let paste = cx.update(|_, cx| {
            cx.global::<ui_kit::Controls>()
                .buttons
                .get("menu-Paste")
                .cloned()
        });
        let paste = paste.unwrap_or_else(|| panic!("the menu on {row} shows Paste"));
        assert_eq!(!paste.disabled, offered, "Paste on {row}");
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
    }
    keys_on(frame, Some("folder:hiring"), "escape", cx);
}

fn later_steps(frame: &Frame, work: &Path, cx: &mut VisualTestContext) {
    let id = |rel: &str| runtime::encode_path(&at(work, rel));
    let release = id("release.org");
    let hold = Some((release.as_str(), COPY));
    put(frame, hold, Some("folder:hiring"), Some("Rename"), cx);
    rescan(frame, cx);
    let editing = with_page(frame, cx, |p, cx| p.list.read(cx).editing());
    let named = id("hiring/release 3.org");
    assert_eq!(
        editing.as_deref(),
        Some(named.as_str()),
        "Rename names it in place"
    );
    cx.simulate_keystrokes("escape");

    let plan = id("hiring/plan.org");
    keys_on(frame, Some(&plan), "secondary-x", cx);
    drag(frame, &plan, Some("folder:meetings"), cx);
    put(frame, None, Some("folder:hiring/2025"), None, cx);
    assert!(
        under(work, "hiring/2025/plan.org").exists(),
        "the clip follows a move"
    );

    fs::write(work.join("gone.org"), "").unwrap();
    rescan(frame, cx);
    keys_on(frame, Some(&id("gone.org")), "secondary-x", cx);
    fs::remove_file(work.join("gone.org")).unwrap();
    put(frame, None, Some("folder:meetings"), None, cx);
    assert!(!under(work, "meetings/gone.org").exists());
    let gone = alerted(cx).unwrap_or_default();
    assert!(gone.contains("gone.org"), "a source gone says so: {gone}");
    assert!(!held(frame, cx), "and lets it go");

    fs::create_dir(work.join("lost")).unwrap();
    rescan(frame, cx);
    fs::remove_dir(work.join("lost")).unwrap();
    let held_note = Some((release.as_str(), CUT));
    put(frame, held_note, Some("folder:lost"), None, cx);
    let why = alerted(cx).unwrap_or_default();
    assert!(
        !why.contains("no longer there"),
        "a folder gone is not the note gone: {why}"
    );
    assert!(
        work.join("release.org").exists() && held(frame, cx),
        "and the cut is kept"
    );
}

fn cut_shown(cx: &mut VisualTestContext) -> Vec<String> {
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    let shown = cx.update(|_, cx| cx.global::<ui_kit::Controls>().shown.clone());
    let cut = shown.iter().filter(|n| n.starts_with("cut-"));
    cut.map(|n| n.to_string()).collect()
}

#[test]
fn a_cut_row_is_greyed_a_cut_folder_closes_and_escape_or_a_paste_where_it_is_lets_go() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (frame, work, cx) = page_on_plan(&mut app, &real(&dir));
    tree(&frame, cx);
    let open = |cx: &mut VisualTestContext| {
        with_page(&frame, cx, |p, cx| {
            p.list.read(cx).is_expanded("folder:hiring")
        })
    };
    let inside: gpui::SharedString = "folder:hiring/2025".into();
    with_page(&frame, cx, |p, cx| {
        p.list.update(cx, |l, cx| l.select(&inside, cx))
    });
    assert!(open(cx));
    keys_on(&frame, Some("folder:hiring"), "secondary-x", cx);
    assert_eq!(cut_shown(cx), ["cut-folder:hiring"]);
    assert!(!open(cx), "a cut folder closes");
    keys_on(&frame, Some("folder:hiring"), "escape", cx);
    assert!(!held(&frame, cx), "Escape lets go");
    assert_eq!(cut_shown(cx), Vec::<String>::new());

    let plan = runtime::encode_path(&work.join("meetings").join("plan.org"));
    keys_on(&frame, Some(&plan), "secondary-x", cx);
    assert_eq!(
        cut_shown(cx),
        [format!("cut-{plan}")],
        "a cut note is greyed"
    );
    keys_on(&frame, Some(&plan), "secondary-c", cx);
    assert_eq!(cut_shown(cx), Vec::<String>::new(), "a copy is not");
    keys_on(&frame, Some(&plan), "secondary-x", cx);
    assert_eq!(put(&frame, None, Some("folder:meetings"), None, cx), None);
    assert!(!held(&frame, cx), "a paste where it is lets go");
    assert_eq!(cut_shown(cx), Vec::<String>::new());
}

fn press(cx: &mut VisualTestContext, at: gpui::Point<gpui::Pixels>, button: gpui::MouseButton) {
    cx.simulate_mouse_down(at, button, gpui::Modifiers::none());
    cx.simulate_mouse_up(at, button, gpui::Modifiers::none());
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
}

#[test]
fn a_right_click_below_the_rows_shows_the_menu_of_the_tree_s_top_and_pastes_there() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (frame, work, cx) = page_on_plan(&mut app, &real(&dir));
    tree(&frame, cx);
    keys_on(&frame, Some(&row_id(&work, "meetings/plan.org")), CUT, cx);
    let body = cx
        .update(|_, cx| ui_kit::Controls::get(cx, "body"))
        .unwrap();
    let below = gpui::point(body.center().x, body.bottom() - gpui::px(8.));
    press(cx, below, gpui::MouseButton::Right);
    let buttons = cx.update(|_, cx| cx.global::<ui_kit::Controls>().buttons.clone());
    let menu: Vec<_> = ["New note here", "New folder here", "Paste", "Rename"]
        .map(|item| buttons.get(&*format!("menu-{item}")).map(|b| !b.disabled))
        .into();
    assert_eq!(menu, [Some(true), Some(true), Some(true), None]);
    let paste = cx
        .update(|_, cx| ui_kit::Controls::get(cx, "menu-Paste"))
        .unwrap();
    press(cx, paste.center(), gpui::MouseButton::Left);
    assert!(work.join("plan.org").is_file() && !at(&work, "meetings/plan.org").exists());
}

#[test]
fn a_case_only_clash_on_a_move_is_found_before_saving_and_replace_trashes_the_file_there() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (frame, work, cx) = page_on_plan(&mut app, &real(&dir));
    tree(&frame, cx);
    let src = under(&work, "meetings/Foo.org");
    let dst = under(&work, "hiring/foo.org");
    fs::write(&src, "from-disk\n").unwrap();
    fs::write(&dst, "old\n").unwrap();
    rescan(&frame, cx);

    let canon = runtime::CanonicalPath::resolve(&src).unwrap();
    cx.cx.update(|cx| crate::open_or_focus(canon, cx));
    cx.run_until_parked();
    cx.cx.update(|cx| {
        let shell = super::registry::live_shell_at(&src, cx).unwrap();
        let page = shell.read(cx).page.clone();
        page.update(cx, |p, cx| p.apply_edits(&[(0..0, "unsaved\n".into())], cx));
    });

    let id = row_id(&work, "meetings/Foo.org");
    let asked = put(&frame, Some((&id, CUT)), Some("folder:hiring"), None, cx);
    assert_eq!(
        asked.map(|(m, _)| m).as_deref(),
        Some("Foo.org is there already")
    );
    assert_eq!(
        fs::read_to_string(&src).unwrap(),
        "from-disk\n",
        "clash found before saving open note"
    );
    cx.simulate_prompt_answer("Replace");
    cx.run_until_parked();
    assert_eq!(super::report_tests::alerted(cx), None);
    let moved = under(&work, "hiring/Foo.org");
    assert_eq!(fs::read_to_string(&moved).unwrap(), "unsaved\nfrom-disk\n");
    assert!(!src.exists());
    let trashed = fs::read_dir(real(&dir).join("bin")).unwrap().count();
    assert_eq!(trashed, 1, "existing foo.org went to the trash");

    let src2 = under(&work, "meetings/Bar.org");
    fs::write(&src2, "new-bar\n").unwrap();
    rescan(&frame, cx);
    fs::write(under(&work, "hiring/bar.org"), "late-bar\n").unwrap();
    let id2 = row_id(&work, "meetings/Bar.org");
    let asked = put(
        &frame,
        Some((&id2, CUT)),
        Some("folder:hiring"),
        Some("Replace"),
        cx,
    );
    assert_eq!(
        asked.map(|(m, _)| m).as_deref(),
        Some("Bar.org is there already")
    );
    assert_eq!(super::report_tests::alerted(cx), None);
    assert_eq!(
        fs::read_to_string(under(&work, "hiring/Bar.org")).unwrap(),
        "new-bar\n"
    );
    assert!(!src2.exists());
    assert_eq!(fs::read_dir(real(&dir).join("bin")).unwrap().count(), 2);
}
