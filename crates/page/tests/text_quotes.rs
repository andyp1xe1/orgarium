mod common;
use common::{app, open, put_caret, reload};
use gpui::px;
use note_page::style::{self, SERIF};
use org_text::Selection;

const NOTE: &str = "Before.\n\n#+begin_quote\nOne line.\n#+end_quote\n\n#+begin_quote\nOuter.\n#+begin_center\nInner.\n#+end_center\n#+end_quote\n\nAfter.\n";

#[test]
fn a_one_line_quote_is_a_compact_card_from_fence_to_fence() {
    let mut cx = app();
    let (view, cx) = open(&mut cx, NOTE);
    put_caret(&view, cx, 0);
    let (cards, boxes, rows) =
        view.read_with(cx, |v, _| (v.quote_cards(), v.block_boxes(), v.rows()));
    let [top, bottom, _, _] = cards[0];
    let (open, line, close) = (boxes[1], boxes[2], boxes[3]);
    assert_eq!(top, open.0, "the card starts at its opening fence");
    assert_eq!(bottom, close.0 + close.1, "and ends with its closing fence");
    let text_row = rows.iter().find(|r| r.0 == line.0).unwrap().1;
    assert!(
        bottom - top <= text_row + px(36.),
        "compact: {:?}",
        bottom - top
    );
    let face = view
        .read_with(cx, |v, _| v.face_at(NOTE.find("One").unwrap()))
        .unwrap();
    assert_eq!(
        face,
        (SERIF.to_owned(), px(style::BODY)),
        "in the body face"
    );
}

const ITALIC: &[(&str, &[(&str, bool)])] = &[
    (
        "Before.\n\n#+begin_quote\nPlain.\n#+end_quote\n\nAfter.\n",
        &[("Before", false), ("Plain", true), ("After", false)],
    ),
    (
        "#+begin_quote\nWith /marked/ *bold* ~code~ =verbatim= /~both~/ _under_ +struck+ [[https://example.org][label]] \\alpha note[fn:2].\n#+end_quote\n",
        &[
            ("With", true),
            ("marked", false),
            ("bold", true),
            ("code", false),
            ("verbatim", false),
            ("both", true),
            ("under", true),
            ("struck", true),
            ("label", true),
            ("\\alpha", true),
            ("[fn:2]", true),
        ],
    ),
    (
        "#+begin_quote\n1. Item\n\n#+begin_center\nMiddle.\n#+end_center\n\n[fn:1] Defined.\n#+end_quote\n",
        &[("Item", true), ("Middle", true), ("Defined", true)],
    ),
    (
        "#+begin_quote\n| Cell |\n\n#+begin_src text\nSource\n#+end_src\n\n:NOTE:\nDrawer\n:END:\n\n#+caption: Keyword\n#+end_quote\n",
        &[
            ("Cell", false),
            ("Source", false),
            ("Drawer", false),
            ("Keyword", false),
        ],
    ),
    (
        "#+begin_note\nAbove.\n#+begin_quote\nInner.\n#+end_quote\nBelow.\n#+end_note\n",
        &[("Above", false), ("Inner", true), ("Below", false)],
    ),
    (
        "#+begin_center\nCentered.\n#+end_center\n\n#+begin_note\nSpecial.\n#+end_note\n",
        &[("Centered", false), ("Special", false)],
    ),
];

#[test]
fn only_prose_in_a_quote_is_italic_and_a_mark_in_it_upright() {
    let mut cx = app();
    let (view, cx) = open(&mut cx, "");
    let mut wrong = Vec::new();
    for (org, rows) in ITALIC {
        let org = format!("Away.\n\n{org}");
        reload(&view, cx, &org);
        put_caret(&view, cx, 0);
        for (needle, italic) in *rows {
            let at = org.find(needle).unwrap();
            if view.read_with(cx, |v, _| v.italic_at(at)) != *italic {
                wrong.push(format!("{needle:?} should be italic: {italic}, in {org:?}"));
            }
        }
    }
    reload(&view, cx, "Away.\n\n#+begin_quote\nText.\n#+end_quote\n");
    put_caret(&view, cx, 0);
    for (from, to, italic) in [("quote", "center", false), ("center", "quote", true)] {
        view.update(cx, |v, cx| {
            let fences = v.text().match_indices(from);
            let edits: Vec<_> = fences
                .map(|(at, _)| (at..at + from.len(), to.to_owned()))
                .collect();
            v.apply_edits(&edits, cx);
        });
        cx.run_until_parked();
        let now = view.read_with(cx, |v, _| v.italic_at(v.text().find("Text").unwrap()));
        if now != italic {
            wrong.push(format!(
                "\"Text\" should be italic: {italic}, {from} retyped to {to}"
            ));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn a_nested_quote_is_a_card_inside_its_card() {
    let mut cx = app();
    let (view, cx) = open(&mut cx, NOTE);
    put_caret(&view, cx, 0);
    let cards = view.read_with(cx, |v, _| v.quote_cards());
    assert_eq!(cards.len(), 3);
    let (outer, inner) = (cards[1], cards[2]);
    assert!(
        inner[0] > outer[0] && inner[1] < outer[1],
        "{outer:?} holds {inner:?}"
    );
    assert!(inner[2] > outer[2], "inset");
}

#[test]
fn revealing_a_fence_moves_nothing() {
    let mut cx = app();
    let (view, cx) = open(&mut cx, NOTE);
    put_caret(&view, cx, 0);
    let before = view.read_with(cx, |v, _| (v.block_boxes(), v.quote_cards()));
    for fence in [
        "#+begin_quote\nOne",
        "#+end_quote\n\n#+begin",
        "#+begin_center",
        "#+end_center",
    ] {
        put_caret(&view, cx, NOTE.find(fence).unwrap() + 3);
        let shown = view.read_with(cx, |v, _| v.shown_at(NOTE.find(fence).unwrap()));
        assert!(shown.starts_with("#+"), "{fence:?} shows as text");
        let now = view.read_with(cx, |v, _| (v.block_boxes(), v.quote_cards()));
        assert_eq!(now, before, "{fence:?}");
    }
}

fn nested(depth: usize) -> String {
    let names = ["quote", "center", "note", "aside", "box", "panel", "frame"];
    let mut out = String::from("Before.\n\n");
    for (k, name) in names.iter().enumerate().take(depth) {
        let words = "ab ".repeat(90);
        out.push_str(&format!("#+begin_{name}\nLevel {k} {words}\n"));
    }
    for name in names.iter().take(depth).rev() {
        out.push_str(&format!("#+end_{name}\n"));
    }
    out.push_str("\nAfter.\n");
    out
}

fn text_inside_cards(org: &str, width: f32) {
    let mut cx = app();
    let (view, cx) = open(&mut cx, org);
    cx.simulate_resize(gpui::size(px(width), px(800.)));
    put_caret(&view, cx, 0);
    let cards = view.read_with(cx, |v, _| v.quote_cards());
    for c in &cards {
        assert!(
            c[3] - c[2] >= px(note_page::style::QUOTE_MIN),
            "a card {c:?} at {width}"
        );
    }
    for (k, line) in org
        .lines()
        .enumerate()
        .filter(|(_, l)| l.starts_with("Level") || l.trim_start().starts_with("text"))
    {
        let start = org.lines().take(k).map(|l| l.len() + 1).sum::<usize>();
        let end = start + line.len();
        view.update(cx, |v, cx| {
            v.select(
                Selection {
                    anchor: start,
                    head: end,
                },
                cx,
            )
        });
        cx.run_until_parked();
        let boxes = view.read_with(cx, |v, _| v.selection_boxes());
        let top = boxes[0][1];
        let inner = cards
            .iter()
            .rfind(|c| c[0] <= top && top < c[1])
            .expect("a card around it");
        for b in &boxes {
            assert!(
                b[0] >= inner[2] && b[2] <= inner[3],
                "{line:?} at {width}: {b:?} outside {inner:?}"
            );
        }
    }
}

#[test]
fn text_stays_inside_its_card_however_deep_and_in_a_narrow_column() {
    for depth in [1, 4, 7] {
        text_inside_cards(&nested(depth), 900.);
    }
    text_inside_cards(&nested(7), 420.);
}

#[test]
fn a_quote_in_a_list_item_is_a_card_under_the_item_text() {
    let org = &format!(
        "- an item\n\n  #+begin_quote\n  text {}\n  #+end_quote\n\nAfter.\n",
        "ab ".repeat(90)
    );
    text_inside_cards(org, 900.);
    let mut cx = app();
    let (view, cx) = open(&mut cx, org);
    put_caret(&view, cx, org.len());
    let (cards, lefts) = view.read_with(cx, |v, _| (v.quote_cards(), v.row_lefts()));
    assert!(
        cards[0][2] >= lefts[0],
        "the card starts under the item's text: {cards:?} {lefts:?}"
    );
}

#[test]
fn a_click_on_an_empty_quote_lands_on_a_fence_and_opens_it() {
    let org = "Before\n\n#+begin_quote\n#+end_quote\n\nAfter\n";
    let mut cx = app();
    let (view, cx) = open(&mut cx, org);
    put_caret(&view, cx, 0);
    let card = view.read_with(cx, |v, _| v.quote_cards()[0]);
    let p = view.read_with(cx, |v, _| {
        let (top, h) = v.rows()[0];
        v.row_point(0, px(200.)).unwrap()
            + gpui::point(px(0.), (card[0] + card[1]) / 2. - top - h / 2.)
    });
    cx.simulate_click(p, gpui::Modifiers::none());
    cx.run_until_parked();
    let line = common::caret_line(&view, cx, org);
    assert!(
        line == 2 || line == 3,
        "a click in the card lands on a fence: {line}"
    );
    let at = view.read_with(cx, |v, _| v.editor.sel.head);
    assert!(
        view.read_with(cx, |v, _| v.shown_at(at)).starts_with("#+"),
        "and opens it"
    );
}

#[test]
fn a_revealed_fence_wider_than_its_row_wraps_within_its_block() {
    let args = ":class wide ".repeat(12);
    let org = format!("#+begin_quote {args}\nOne line.\n#+end_quote\n\nAfter.\n");
    let mut cx = app();
    let (view, cx) = open(&mut cx, &org);
    put_caret(&view, cx, org.len());
    let closed = view.read_with(cx, |v, _| v.block_boxes());
    put_caret(&view, cx, 3);
    let open = view.read_with(cx, |v, _| v.block_boxes());
    let grew = open[0].1 - closed[0].1;
    assert!(grew > px(0.), "the fence wraps onto rows of its own");
    assert_eq!(open[0].0, closed[0].0, "nothing above moves");
    for (a, b) in closed.iter().zip(&open).skip(1) {
        assert_eq!(
            b.0 - a.0,
            grew,
            "the blocks below move by the rows it grew, no more"
        );
    }
}

#[test]
fn enter_in_a_quote_moves_one_row_down_at_the_quotes_left() {
    for (org, needle) in [
        ("#+begin_quote\nHello\n#+end_quote\n", "Hello"),
        (
            "#+begin_quote\n#+begin_center\nInner\n#+end_center\n#+end_quote\n",
            "Inner",
        ),
        (
            "- item\n\n  #+begin_quote\n  Quoted\n  #+end_quote\n",
            "Quoted",
        ),
    ] {
        let mut cx = app();
        let (view, cx) = open(&mut cx, org);
        let start = org.find(needle).unwrap();
        let end = start + needle.len();
        put_caret(&view, cx, end);
        let (before_row, line_x) = view.read_with(cx, |v, _| {
            (v.caret_row().unwrap(), v.point_of(start).unwrap().x)
        });
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        let (after_row, gap_x, head) = view.read_with(cx, |v, _| {
            let head = v.editor.sel.head;
            (v.caret_row().unwrap(), v.point_of(head).unwrap().x, head)
        });
        assert_eq!(after_row, before_row + 1, "one row down in {org:?}");
        assert_eq!(gap_x, line_x, "blank line aligns with text in {org:?}");
        cx.simulate_input("Next");
        cx.run_until_parked();
        let typed_x = view.read_with(cx, |v, _| v.point_of(head).unwrap().x);
        assert_eq!(typed_x, gap_x, "typing does not jump horizontally");
    }
}

#[test]
fn selection_across_a_blank_line_in_a_nested_quote_stays_inside_its_card() {
    let org = "#+begin_quote\n#+begin_center\nOne\n\nTwo\n#+end_center\n#+end_quote\n";
    let mut cx = app();
    let (view, cx) = open(&mut cx, org);
    let from = org.find("One").unwrap();
    let to = org.find("Two").unwrap() + 3;
    view.update(cx, |v, cx| {
        v.select(
            Selection {
                anchor: from,
                head: to,
            },
            cx,
        );
    });
    cx.run_until_parked();
    let (cards, boxes) = view.read_with(cx, |v, _| (v.quote_cards(), v.selection_boxes()));
    assert_eq!(
        boxes.len(),
        4,
        "One, its newline sliver, blank line, Two: {boxes:?}"
    );
    let inner = cards[1];
    let gap = boxes[2];
    assert!(
        gap[0] == boxes[0][0] && gap[0] >= inner[2] && gap[2] <= inner[3],
        "blank line selection {gap:?} sits inside inner card {inner:?} aligned with {:?}",
        boxes[0]
    );
}
