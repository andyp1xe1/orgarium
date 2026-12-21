use org_model::Moment;
use org_text::{Selection, TextEditor};

fn now() -> Moment {
    Moment {
        date: chrono::NaiveDate::from_ymd_opt(2026, 11, 27).unwrap(),
        time: chrono::NaiveTime::from_hms_opt(10, 5, 0),
        until: None,
    }
}

fn caret_at(text: &str, needle: &str) -> TextEditor {
    let mut e = TextEditor::new(text);
    e.set_selection(Selection::caret(text.find(needle).unwrap()));
    e
}

#[test]
fn a_command_of_several_edits_is_one_undo_step() {
    let text = "* TODO a             :t:\nSCHEDULED: <2026-11-20 Fri>\n** b\n";
    let mut e = caret_at(text, "a");
    e.cycle_todo(0, true, now());
    assert!(e.text().contains("CLOSED:"), "{:?}", e.text());
    e.undo();
    assert_eq!(
        e.text(),
        text,
        "the state, the tags' spaces and CLOSED: go together"
    );
    assert!(e.shift_level(0, true, true));
    assert_eq!(
        e.text(),
        "** TODO a            :t:\nSCHEDULED: <2026-11-20 Fri>\n*** b\n"
    );
    e.undo();
    assert_eq!(e.text(), text, "the whole subtree in one step");
}

#[test]
fn the_heading_comes_from_the_caret() {
    let text = "Intro\n* a\nSCHEDULED: <2026-11-20 Fri>\nbody\n** b\n";
    let e = caret_at(text, "Intro");
    assert_eq!(e.heading_at_caret(), None);
    let e = caret_at(text, "body");
    assert_eq!(e.heading_at_caret(), Some(1), "the text below a heading");
    assert_eq!(
        e.heading_line_at_caret(),
        None,
        "levels move only from the line"
    );
    let e = caret_at(text, "a\n");
    assert_eq!(e.heading_line_at_caret(), Some(1));
}

type OddCase = (&'static str, bool, bool, Option<&'static str>);

const ODD_LEVELS: [OddCase; 21] = [
    (
        "#+STARTUP: odd\n* x\n",
        true,
        false,
        Some("#+STARTUP: odd\n*** x\n"),
    ),
    (
        "#+STARTUP: odd\n** x\n",
        true,
        false,
        Some("#+STARTUP: odd\n*** x\n"),
    ),
    (
        "#+STARTUP: odd\n*** x\n",
        false,
        false,
        Some("#+STARTUP: odd\n* x\n"),
    ),
    (
        "#+STARTUP: odd\n** x\n",
        false,
        false,
        Some("#+STARTUP: odd\n* x\n"),
    ),
    (
        "#+STARTUP: odd\n**** x\n",
        false,
        false,
        Some("#+STARTUP: odd\n*** x\n"),
    ),
    ("#+STARTUP: odd\n* x\n", false, false, None),
    (
        "#+STARTUP: odd\n* x\n*** y\n** z\n* w\n",
        true,
        true,
        Some("#+STARTUP: odd\n*** x\n***** y\n*** z\n* w\n"),
    ),
    (
        "#+STARTUP: odd\n*** x\n***** y\n**** z\n*** w\n",
        false,
        true,
        Some("#+STARTUP: odd\n* x\n*** y\n*** z\n*** w\n"),
    ),
    (
        "#+STARTUP: odd\n#+STARTUP: oddeven\n* x\n",
        true,
        false,
        Some("#+STARTUP: odd\n#+STARTUP: oddeven\n** x\n"),
    ),
    (
        "#+STARTUP: oddeven odd\n* x\n",
        true,
        false,
        Some("#+STARTUP: oddeven odd\n*** x\n"),
    ),
    (
        "#+startup: ODD\n* x\n",
        true,
        false,
        Some("#+startup: ODD\n*** x\n"),
    ),
    (
        "#+STARTUP: odd\n**** x\n",
        true,
        false,
        Some("#+STARTUP: odd\n***** x\n"),
    ),
    (
        "#+STARTUP: odd\n****** x\n",
        false,
        false,
        Some("#+STARTUP: odd\n***** x\n"),
    ),
    (
        "* x\n#+STARTUP: odd\n",
        true,
        false,
        Some("*** x\n#+STARTUP: odd\n"),
    ),
    (
        "#+STARTUP: odd\n#+STARTUP: hidestars\n* x\n",
        true,
        false,
        Some("#+STARTUP: odd\n#+STARTUP: hidestars\n*** x\n"),
    ),
    (
        ":NOTES:\n#+STARTUP: odd\n:END:\n* x\n",
        true,
        false,
        Some(":NOTES:\n#+STARTUP: odd\n:END:\n*** x\n"),
    ),
    (
        "#+BEGIN: clocktable\n#+STARTUP: odd\n#+END:\n* x\n",
        true,
        false,
        Some("#+BEGIN: clocktable\n#+STARTUP: odd\n#+END:\n*** x\n"),
    ),
    (
        "* y\n:PROPERTIES:\n#+STARTUP: odd\n:END:\n* x\n",
        true,
        false,
        Some("* y\n:PROPERTIES:\n#+STARTUP: odd\n:END:\n*** x\n"),
    ),
    (
        "#+begin_src\n#+STARTUP: odd\n#+end_src\n* x\n",
        true,
        false,
        Some("#+begin_src\n#+STARTUP: odd\n#+end_src\n** x\n"),
    ),
    (
        "#+STARTUP: hidestars\u{a0}odd\n* x\n",
        true,
        false,
        Some("#+STARTUP: hidestars\u{a0}odd\n** x\n"),
    ),
    (
        "#+STARTUP: odd\u{a0}\n* x\n",
        true,
        false,
        Some("#+STARTUP: odd\u{a0}\n** x\n"),
    ),
];

#[test]
fn levels_stop_at_one_step_by_two_under_odd_and_subtrees_end_at_a_sibling() {
    let mut e = TextEditor::new("* a\n** b\n");
    assert!(!e.shift_level(0, false, false), "no level 0");
    assert!(!e.shift_level(0, false, true));
    assert_eq!(e.text(), "* a\n** b\n");
    let mut e = TextEditor::new("** a\ntext\n*** b\n- item\n** c\n");
    assert!(e.shift_level(0, false, true));
    assert_eq!(e.text(), "* a\ntext\n** b\n- item\n** c\n");
    for (before, demote, subtree, after) in ODD_LEVELS {
        let mut e = caret_at(before, "x");
        let h = e.heading_at_caret().unwrap();
        let shifted = e.shift_level(h, demote, subtree);
        assert_eq!(shifted, after.is_some(), "{before:?}");
        assert_eq!(e.text(), after.unwrap_or(before), "{before:?}");
    }
}

#[test]
fn the_tags_caret_is_in_the_last_tag_or_at_the_line_end() {
    let e = TextEditor::new("* TODO a   :x:yz:\nbody\n");
    assert_eq!(e.tags_caret(0), Some("* TODO a   :x:yz".len()));
    let e = TextEditor::new("* a\nbody\n");
    assert_eq!(e.tags_caret(0), Some(3));
}

#[test]
fn states_cycle_through_none_and_priorities_stop_at_the_ends() {
    let mut e = TextEditor::new("#+TODO: A B | C\n* x\n");
    let mut seen = Vec::new();
    for _ in 0..4 {
        e.cycle_todo(1, true, now());
        let line = e.text().lines().nth(1).unwrap().to_owned();
        seen.push(line);
    }
    assert_eq!(seen, ["* A x", "* B x", "* C x", "* x"]);
    let mut e = TextEditor::new("* x\n");
    let mut seen = Vec::new();
    for _ in 0..3 {
        e.shift_priority(0, true, false);
        seen.push(e.text().trim_end().to_owned());
    }
    assert_eq!(seen, ["* [#B] x", "* [#A] x", "* x"]);
}

#[test]
fn the_checkbox_at_the_caret_toggles_only_its_mark() {
    let mut e = caret_at("- [ ] a\n  more\n- b\n", "more");
    assert!(e.toggle_checkbox_at_caret());
    assert_eq!(e.text(), "- [X] a\n  more\n- b\n");
    let mut e = caret_at("- [ ] a\n- b\n", "b");
    assert!(!e.toggle_checkbox_at_caret(), "no box to toggle");
    let mut e = caret_at("- [-] a\n", "a");
    e.toggle_checkbox_at_caret();
    assert_eq!(e.text(), "- [X] a\n", "a partial box is ticked, as in Org");
}

#[test]
fn a_state_change_from_the_body_maps_the_caret_through_every_edit() {
    let text = "* DONE a             :t:\nCLOSED: [2026-11-01 Sun 10:00]\nbody\n* b\n";
    let mut e = caret_at(text, "body");
    for _ in 0..4 {
        e.cycle_todo(0, true, now());
        let at = e.text().find("body").unwrap();
        assert_eq!(e.sel, Selection::caret(at), "{:?}", e.text());
        assert_eq!(e.heading_at_caret(), Some(0));
    }
}

#[test]
fn a_toggle_that_changes_nothing_takes_no_undo_step() {
    let text = "- [X] p\n  - [X] a\n  - [X] b\nend\n";
    let mut e = TextEditor::new(text);
    e.set_selection(Selection::caret(text.len()));
    e.type_text("!");
    e.undo();
    assert_eq!(e.text(), text);
    assert!(e.toggle_checkbox(0), "Org takes the toggle");
    assert_eq!(e.text(), text, "the parent follows its ticked children");
    assert!(e.redo(), "redo is still there");
    assert_eq!(e.text(), "- [X] p\n  - [X] a\n  - [X] b\nend\n!");
}

fn tick_time(n: usize) -> std::time::Duration {
    let mut text = String::from("* h [/] [%]\n");
    for k in 0..n {
        text.push_str(&format!("- [ ] item {k} [/]\n  - [ ] sub\n"));
    }
    (0..3)
        .map(|_| {
            let mut e = TextEditor::new(text.as_str());
            let last = e.note.doc().blocks.len() - 1;
            let t = std::time::Instant::now();
            e.toggle_checkbox(last);
            t.elapsed()
        })
        .min()
        .unwrap()
}

#[test]
#[ignore = "timings; make bench"]
fn bench_ticking_a_box_grows_with_the_list_not_faster() {
    let (small, large) = (tick_time(500), tick_time(2000));
    let ratio = large.as_secs_f64() / small.as_secs_f64();
    assert!(
        ratio < 8.,
        "2,000 items take {ratio:.1} times 500: {large:?} against {small:?}"
    );
}
