mod common;
use common::{app, open};
use gpui::{Bounds, Entity, Pixels, VisualTestContext};
use note_page::TextPage;
use org_text::Selection;
use std::ops::Range;
use testkit::Rng;

const NOTE: &str = "#+title: Spans\n#+filetags: :one:two:\n\n\
* TODO [#B] Pack the [[id:x][bags]] :trip:\nSCHEDULED: <2026-11-28 Sat 09:00>\n:PROPERTIES:\n:ID: s\n:END:\n\
Meet *Ana* at <2026-12-01 Tue 10:00-11:30> or [2026-12-02 Wed], ~code~ and =v=.\n\n\
- [ ] first <2026-12-03 Thu>\n- [X] second\n  1. deeper\n\n\
#+begin_quote\nSaid /so/.\n#+end_quote\n\n** DONE Done :x:y:\nCLOSED: [2026-11-30 Mon 12:00]\n";

const CLOSED: [&str; 5] = [
    "SCHEDULED: <2026-11-28 Sat 09:00>",
    "<2026-12-01 Tue 10:00-11:30>",
    "[2026-12-02 Wed]",
    "<2026-12-03 Thu>",
    "CLOSED: [2026-11-30 Mon 12:00]",
];

const MARKS: [&str; 4] = ["*Ana*", "~code~", "=v=", "/so/"];

fn selectable(at: usize) -> bool {
    let inside = |p: &&str| {
        let start = NOTE.find(*p).unwrap();
        start < at && at < start + p.len()
    };
    NOTE.is_char_boundary(at) && !CLOSED.iter().any(inside)
}

fn as_cut(span: Range<usize>) -> Range<usize> {
    let emptied = |m: &Range<usize>| {
        (m.start..=m.start + 1).contains(&span.start) && (m.end - 1..=m.end).contains(&span.end)
    };
    let mut marks = MARKS.iter().map(|m| {
        let start = NOTE.find(*m).unwrap();
        start..start + m.len()
    });
    marks.find(emptied).unwrap_or(span)
}

fn span(rng: &mut Rng, empty: bool) -> Range<usize> {
    let next = |mut at: usize| {
        while !selectable(at) {
            at += 1;
        }
        at
    };
    let a = next(rng.below(NOTE.len()));
    if empty {
        return a..a;
    }
    let most = if rng.one_in(4) { 200 } else { 12 };
    as_cut(a..next((a + 1 + rng.below(most)).min(NOTE.len())))
}

type Drawn = (
    Vec<String>,
    Vec<(Pixels, Pixels)>,
    Vec<Bounds<Pixels>>,
    Vec<Bounds<Pixels>>,
);

fn drawn(view: &Entity<TextPage>, cx: &mut VisualTestContext) -> Drawn {
    cx.run_until_parked();
    view.read_with(cx, |v, _| {
        (v.row_texts(), v.rows(), v.chip_boxes(), v.pills_drawn())
    })
}

fn select(view: &Entity<TextPage>, cx: &mut VisualTestContext, sel: Selection) {
    view.update(cx, |v, cx| v.select(sel, cx));
    cx.run_until_parked();
}

fn fresh(org: &str, at: usize) -> Drawn {
    let mut cx = app();
    let (view, cx) = open(&mut cx, org);
    select(&view, cx, Selection::caret(at));
    drawn(&view, cx)
}

#[test]
fn a_span_cut_and_pasted_back_is_the_same_org_and_draws_the_same() {
    let mut rng = Rng::new(10);
    for case in 0..testkit::cases(8, 240) {
        let span = span(&mut rng, case % 8 == 0);
        let mut cx = app();
        let (view, cx) = open(&mut cx, NOTE);
        let sel = Selection {
            anchor: span.start,
            head: span.end,
        };
        select(&view, cx, sel);
        let what = format!("case {case}, span {span:?}");
        let selected = view.read_with(cx, |v, _| v.editor.sel.range());
        assert_eq!(selected, span, "{what}: selected as asked");
        if span.is_empty() {
            cx.simulate_keystrokes("ctrl-c ctrl-x");
            let copied = cx.update(|_, cx| cx.read_from_clipboard());
            assert!(copied.is_none(), "{what}: nothing to copy");
            assert_eq!(
                view.read_with(cx, |v, _| v.text().to_owned()),
                NOTE,
                "{what}: nothing cut"
            );
            assert_eq!(
                drawn(&view, cx),
                fresh(NOTE, span.end),
                "{what}: drawn as before"
            );
            continue;
        }
        cx.simulate_keystrokes("ctrl-c");
        let copied = cx.update(|_, cx| cx.read_from_clipboard().and_then(|c| c.text()));
        assert_eq!(copied.as_deref(), Some(&NOTE[span.clone()]), "{what}: copy");
        cx.simulate_keystrokes("ctrl-x");
        let cut = view.read_with(cx, |v, _| v.text().to_owned());
        assert_eq!(
            cut,
            format!("{}{}", &NOTE[..span.start], &NOTE[span.end..]),
            "{what}: cut"
        );
        cx.simulate_keystrokes("ctrl-v");
        let back = view.read_with(cx, |v, _| v.text().to_owned());
        assert_eq!(back, NOTE, "{what}: pasted back");
        let head = view.read_with(cx, |v, _| v.editor.sel);
        assert_eq!(
            head,
            Selection::caret(span.end),
            "{what}: the caret after the paste"
        );
        assert_eq!(
            drawn(&view, cx),
            fresh(NOTE, span.end),
            "{what}: drawn as a fresh page"
        );
    }
}

#[test]
fn every_chip_and_pill_copied_alone_pastes_back_as_itself() {
    let widgets = [
        "TODO",
        "[#B]",
        ":trip:",
        "[[id:x][bags]]",
        "SCHEDULED: <2026-11-28 Sat 09:00>",
        "<2026-12-01 Tue 10:00-11:30>",
        "[2026-12-02 Wed]",
        "[ ]",
        "[X]",
        ":one:two:",
        "*Ana*",
        "~code~",
        "=v=",
        ":x:y:",
        "CLOSED: [2026-11-30 Mon 12:00]",
    ];
    for w in widgets {
        let at = NOTE.find(w).unwrap();
        let mut cx = app();
        let (view, cx) = open(&mut cx, NOTE);
        let sel = Selection {
            anchor: at,
            head: at + w.len(),
        };
        select(&view, cx, sel);
        let range = view.read_with(cx, |v, _| v.editor.sel.range());
        assert_eq!(range, at..at + w.len(), "{w} is selected whole");
        cx.simulate_keystrokes("ctrl-c ctrl-x");
        let copied = cx.update(|_, cx| cx.read_from_clipboard().and_then(|c| c.text()));
        assert_eq!(copied.as_deref(), Some(w), "{w} copies as its Org");
        cx.simulate_keystrokes("ctrl-v");
        assert_eq!(view.read_with(cx, |v, _| v.text().to_owned()), NOTE, "{w}");
        assert_eq!(
            drawn(&view, cx),
            fresh(NOTE, at + w.len()),
            "{w} draws as before"
        );
    }
}

#[test]
fn copying_returns_exact_org_for_a_note_or_whole_blocks() {
    let heading = "* TODO [#A] Préparer :work:\nDEADLINE: <2026-11-28 Sat>\n\n";
    let org = format!("#+title: Test\n\n{heading}Read *this* on <2026-12-01 Tue>.");
    let mut cx = app();
    let (view, cx) = open(&mut cx, &org);
    cx.simulate_keystrokes("ctrl-a ctrl-c");
    let copied = cx.update(|_, cx| cx.read_from_clipboard().and_then(|c| c.text()));
    assert_eq!(copied.as_deref(), Some(org.as_str()));

    let start = org.find("* TODO").unwrap();
    view.update(cx, |v, cx| {
        v.editor.set_selection(Selection {
            anchor: start,
            head: start + heading.len(),
        });
        cx.notify();
    });
    cx.simulate_keystrokes("ctrl-c");
    let copied = cx.update(|_, cx| cx.read_from_clipboard().and_then(|c| c.text()));
    assert_eq!(copied.as_deref(), Some(heading));
}
