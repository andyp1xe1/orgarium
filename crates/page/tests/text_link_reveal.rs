mod common;
use common::{app, events, open};
use gpui::{Entity, Modifiers, MouseButton, Pixels, VisualTestContext, px};
use note_page::TextPage;

const LINK: &str = "[[https://example.org/a][the site]]";
const DATE: &str = "<2026-11-28 Sat>";

fn shown(view: &Entity<TextPage>, cx: &mut VisualTestContext, at: usize) -> String {
    cx.run_until_parked();
    view.read_with(cx, |v, _| v.shown_at(at))
}

fn walk(view: &Entity<TextPage>, cx: &mut VisualTestContext, key: &str, n: usize) -> Vec<usize> {
    (0..n)
        .map(|_| {
            cx.simulate_keystrokes(key);
            view.read_with(cx, |v, _| v.editor.sel.head)
        })
        .collect()
}

fn touches(head: usize, start: usize, inner: &str) -> bool {
    start <= head && head <= start + inner.len()
}

#[test]
fn the_arrows_open_a_link_and_a_pill_as_they_reach_them_and_close_them_as_they_leave() {
    let org = format!("See {LINK} and {DATE} here.\n");
    let (link, date) = (org.find(LINK).unwrap(), org.find(DATE).unwrap());
    let mut cx = app();
    let (view, cx) = open(&mut cx, &org);
    let end = org.len() - 1;
    let right = walk(&view, cx, "right", end);
    assert_eq!(
        right,
        (1..=end).collect::<Vec<_>>(),
        "every offset, in order"
    );
    view.update(cx, |v, cx| v.set_caret(0, cx));
    for key in ["right", "left"] {
        if key == "left" {
            view.update(cx, |v, cx| v.set_caret(end, cx));
        }
        for _ in 0..end {
            cx.simulate_keystrokes(key);
            let head = view.read_with(cx, |v, _| v.editor.sel.head);
            let text = shown(&view, cx, head);
            assert_eq!(
                text.contains(LINK),
                touches(head, link, LINK),
                "{key} {head}"
            );
            assert_eq!(
                text.contains(DATE),
                touches(head, date, DATE),
                "{key} {head}"
            );
            assert!(!view.read_with(cx, |v, _| v.is_picking()), "only the text");
        }
    }
}

fn drawn_where_it_is(
    view: &Entity<TextPage>,
    cx: &mut VisualTestContext,
    letter: std::ops::Range<usize>,
) {
    view.update(cx, |v, cx| v.set_caret(letter.end, cx));
    cx.run_until_parked();
    let (caret, boxes) = view.read_with(cx, |v, _| {
        let near = [v.grapheme_box(letter.end), v.grapheme_box(letter.start)];
        (v.point_of(letter.end).unwrap(), near)
    });
    let on_edge = boxes.iter().flatten().any(|b| {
        let x = [b.left(), b.right()]
            .iter()
            .any(|x| (caret.x - *x).abs() < px(0.5));
        x && b.top() <= caret.y && caret.y <= b.bottom()
    });
    assert!(
        on_edge,
        "the caret at {} is drawn at {caret:?}, off {boxes:?}",
        letter.end
    );
    let sel = org_text::Selection {
        anchor: letter.start,
        head: letter.end,
    };
    view.update(cx, |v, cx| v.select(sel, cx));
    cx.run_until_parked();
    let (lit, letter_box, text) = view.read_with(cx, |v, _| {
        let b = v.grapheme_box(letter.start);
        let at = b.map(|b| (v.to_page_point(b.origin).x, b.size.width));
        let text = v.text()[letter.clone()].to_owned();
        (v.selection_boxes(), at.map(|(x, w)| (x, x + w)), text)
    });
    let Some(letter_box) = letter_box else {
        assert!(
            text.trim().is_empty(),
            "only a space that ends a row has no box: {text:?}"
        );
        return;
    };
    assert_eq!(lit.len(), 1, "one highlight for {letter:?}");
    let (l, r) = (lit[0][0], lit[0][2]);
    assert!(
        (l - letter_box.0).abs() < px(0.5) && (r - letter_box.1).abs() < px(0.5),
        "{letter:?} is lit over {l:?}..{r:?}, drawn over {letter_box:?}"
    );
}

#[test]
#[cfg_attr(
    windows,
    ignore = "Windows draws right-to-left text in logical order (#122)"
)]
fn the_arrows_stop_everywhere_in_links_and_pills_on_wrapped_rows_and_in_right_to_left_text() {
    let wrapped = format!(
        "{}{LINK} {DATE} {}\n",
        "word ".repeat(28),
        "more ".repeat(20)
    );
    let rtl = format!("שלום {LINK} עולם {DATE} סוף\n");
    let bare = format!("{}[[https://example.org/a/b/c]] end\n", "x ".repeat(60));
    for org in [wrapped, rtl, bare] {
        let mut cx = app();
        let (view, cx) = open(&mut cx, &org);
        let end = org.len() - 1;
        let stops: Vec<usize> = (org[..end].char_indices())
            .map(|(i, c)| i + c.len_utf8())
            .collect();
        let n = stops.len();
        assert_eq!(walk(&view, cx, "right", n), stops, "Right in {org:?}");
        let mut prev = 0;
        for &o in &stops {
            drawn_where_it_is(&view, cx, prev..o);
            prev = o;
        }
        let mut back: Vec<usize> = stops[..n - 1].iter().rev().copied().collect();
        back.push(0);
        assert_eq!(walk(&view, cx, "left", n), back, "Left in {org:?}");
    }
}

#[test]
fn a_click_opens_a_link_where_it_lands_and_ctrl_click_follows_it() {
    let org = format!("See {LINK} and [[https://example.org/page]] here.\n");
    let mut cx = app();
    let (view, cx) = open(&mut cx, &org);
    let opened = events(&view, cx);
    let site = org.find("site").unwrap() + 2;
    let p = view.read_with(cx, |v, _| v.point_of(site).unwrap());
    cx.simulate_click(p, Modifiers::secondary_key());
    assert_eq!(*opened.borrow(), ["https://example.org/a"]);
    assert_eq!(
        view.read_with(cx, |v, _| v.editor.sel.head),
        0,
        "Ctrl+click leaves the caret"
    );
    cx.simulate_click(p + gpui::point(px(1.), px(0.)), Modifiers::none());
    assert_eq!(view.read_with(cx, |v, _| v.editor.sel.head), site);
    assert!(shown(&view, cx, site).contains(LINK), "the click opened it");
    assert_eq!(opened.borrow().len(), 1, "a plain click follows nothing");
    let page = org.find("page").unwrap() + 2;
    view.update(cx, |v, cx| v.set_caret(org.len() - 1, cx));
    cx.run_until_parked();
    let p = view.read_with(cx, |v, _| v.point_of(page).unwrap());
    cx.simulate_click(p + gpui::point(px(1.), px(0.)), Modifiers::none());
    let head = view.read_with(cx, |v, _| v.editor.sel.head);
    assert_eq!(
        head, page,
        "a closed link without a label opens at the letter clicked"
    );
}

#[test]
fn typing_in_an_open_links_label_or_target_keeps_it_open_with_the_caret() {
    let org = format!("See {LINK} here.\n");
    let mut cx = app();
    let (view, cx) = open(&mut cx, &org);
    for (needle, k, typed) in [("site", 2, "X"), ("example", 3, "Y")] {
        let text = view.read_with(cx, |v, _| v.text().to_owned());
        let at = text.find(needle).unwrap() + k;
        view.update(cx, |v, cx| v.set_caret(at, cx));
        cx.simulate_input(typed);
        let (text, head) = view.read_with(cx, |v, _| (v.text().to_owned(), v.editor.sel.head));
        assert_eq!(head, at + 1);
        let link = view
            .read_with(cx, |v, _| v.editor.link_at(head))
            .expect("a link");
        assert!(shown(&view, cx, head).contains(&text[link.range]), "open");
    }
    let text = view.read_with(cx, |v, _| v.text().to_owned());
    assert_eq!(text, "See [[https://exaYmple.org/a][the siXte]] here.\n");
    cx.simulate_keystrokes("end");
    assert!(!shown(&view, cx, 0).contains("[["), "leaving closes it");
}

fn blocks_at(
    view: &Entity<TextPage>,
    cx: &mut VisualTestContext,
    at: usize,
) -> Vec<(Pixels, Pixels)> {
    view.update(cx, |v, cx| v.set_caret(at, cx));
    cx.run_until_parked();
    view.read_with(cx, |v, _| v.block_boxes())
}

#[test]
fn opening_a_link_or_a_pill_moves_nothing_unless_its_line_wraps_further() {
    let org = format!("* Plan\nSCHEDULED: {DATE}\nA {LINK} and {DATE}.\n\nBelow.\n");
    let mut cx = app();
    let (view, cx) = open(&mut cx, &org);
    let away = blocks_at(&view, cx, org.len());
    for needle in ["SCHEDULED", "site", "2026-11-28 Sat>."] {
        let at = org.find(needle).unwrap() + 1;
        assert_eq!(blocks_at(&view, cx, at), away, "the caret at {needle}");
    }
    let mut cx2 = app();
    let long = format!(
        "{}{LINK} {}\n\nBelow.\n",
        "word ".repeat(26),
        "w ".repeat(3)
    );
    let (view, cx) = open(&mut cx2, &long);
    let away = blocks_at(&view, cx, long.len());
    let open = blocks_at(&view, cx, long.find("site").unwrap());
    let grown = open[0].1 - away[0].1;
    assert!(grown > px(0.), "this line wraps further when open");
    assert_eq!(open[0].0, away[0].0);
    for (o, a) in open[1..].iter().zip(&away[1..]) {
        let moved = o.0 - a.0 - grown;
        assert!(
            moved.abs() < px(1. / 16.),
            "below moves by the growth alone"
        );
        assert_eq!(o.1, a.1);
    }
}

#[test]
fn a_click_on_a_date_pill_opens_the_picker_alone_and_the_arrows_open_its_text() {
    let org = format!("* Trip {DATE}\nSCHEDULED: {DATE}\nMeet {DATE} there.\n\nEnd\n");
    let starts: Vec<usize> = org.match_indices(DATE).map(|(i, _)| i).collect();
    let mut cx = app();
    let (view, cx) = open(&mut cx, &org);
    let end = org.len();
    for (n, &at) in starts.iter().enumerate() {
        view.update(cx, |v, cx| v.set_caret(end, cx));
        cx.run_until_parked();
        let pill = view.read_with(cx, |v, _| v.pills_drawn()[n].center());
        cx.simulate_click(pill, Modifiers::none());
        assert!(
            view.read_with(cx, |v, _| v.is_picking()),
            "pill {n} opens the picker"
        );
        let sel = view.read_with(cx, |v, _| v.editor.sel);
        assert_eq!(
            sel,
            org_text::Selection::caret(end),
            "pill {n} leaves the caret"
        );
        assert!(
            !shown(&view, cx, at).contains(DATE),
            "pill {n} stays a pill"
        );
        cx.simulate_keystrokes("escape");
        view.update(cx, |v, cx| v.set_caret(at, cx));
        cx.simulate_keystrokes("right");
        assert!(
            shown(&view, cx, at).contains(DATE),
            "the arrows open pill {n}"
        );
        assert!(!view.read_with(cx, |v, _| v.is_picking()));
        cx.simulate_keystrokes("alt-.");
        let picking = view.read_with(cx, |v, _| v.picking());
        assert_eq!(picking.as_deref(), Some(DATE), "Alt+. opens date {n}");
        cx.simulate_keystrokes("escape");
    }
}

#[test]
fn a_drag_that_opens_a_link_keeps_its_end_under_the_pointer() {
    let org = "Go [[https://example.org/a/very/long/path/that/goes/on/and/on][here]] then on to the end of the line.\n";
    let mut cx = app();
    let (view, cx) = open(&mut cx, org);
    let from = view.read_with(cx, |v, _| v.point_of(1).unwrap());
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    let then = org.find("then").unwrap() + 2;
    let p = view.read_with(cx, |v, _| v.point_of(then).unwrap());
    cx.simulate_mouse_move(p, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    let (head, at) = view.read_with(cx, |v, _| {
        let head = v.editor.sel.head;
        (head, v.point_of(head).unwrap())
    });
    assert!(
        shown(&view, cx, 0).contains("[[https"),
        "the drag opened the link"
    );
    assert!(
        (at.x - p.x).abs() < px(12.) && (at.y - p.y).abs() < px(10.),
        "the end, {head}, is drawn at {at:?}, under the pointer at {p:?}"
    );
    cx.simulate_mouse_up(p, MouseButton::Left, Modifiers::none());
}

#[test]
fn a_selection_from_inside_a_closed_links_brackets_is_highlighted_from_its_end() {
    let org = "a [[https://x.org/p]] b c d\n";
    let mut cx = app();
    let (view, cx) = open(&mut cx, org);
    let inside = org.find("]] b").unwrap() + 1;
    view.update(cx, |v, cx| v.set_caret(inside, cx));
    cx.simulate_keystrokes("shift-right shift-right shift-right shift-right");
    cx.run_until_parked();
    let (sel, boxes, pill) = view.read_with(cx, |v, _| {
        let pill = v.to_page_point(v.pills_drawn()[0].origin).x + v.pills_drawn()[0].size.width;
        (v.editor.sel.range(), v.selection_boxes(), pill)
    });
    assert!(!shown(&view, cx, 0).contains("[["), "the link closed");
    assert_eq!(boxes.len(), 1);
    assert!(
        (boxes[0][0] - pill).abs() < px(1.),
        "from the pill's end: {boxes:?} {pill:?}"
    );
    cx.simulate_keystrokes("backspace");
    let mut want = org.to_owned();
    want.replace_range(sel, "");
    assert_eq!(
        view.read_with(cx, |v, _| v.text().to_owned()),
        want,
        "what was selected goes"
    );
}

#[test]
fn alt_period_on_or_beside_any_date_opens_that_date_and_done_writes_it_in_place() {
    let org = format!("* Trip\nSCHEDULED: {DATE}\nMeet {DATE} there.\n");
    let next = "<2026-11-29 Sun>";
    let starts: Vec<usize> = org.match_indices(DATE).map(|(i, _)| i).collect();
    let mut cx = app();
    let (view, cx) = open(&mut cx, &org);
    for (n, &start) in starts.iter().enumerate() {
        for at in [start, start + 5, start + DATE.len()] {
            common::reload(&view, cx, &org);
            view.update(cx, |v, cx| v.set_caret(at, cx));
            cx.run_until_parked();
            cx.simulate_keystrokes("alt-.");
            let picking = view.read_with(cx, |v, _| v.picking());
            assert_eq!(picking.as_deref(), Some(DATE), "date {n} from {at}");
            cx.simulate_keystrokes("right enter");
            let mut want = org.clone();
            want.replace_range(start..start + DATE.len(), next);
            assert_eq!(
                view.read_with(cx, |v, _| v.text().to_owned()),
                want,
                "date {n} from {at}"
            );
        }
    }
}

#[test]
fn a_link_whose_target_runs_over_lines_opens_on_its_own_rows() {
    for org in [
        "See [[https://a\n  b][the site]] here.\n\nBelow.\n",
        "See [[https://a \n\tb]] here.\n\nBelow.\n",
    ] {
        let mut cx = app();
        let (view, cx) = open(&mut cx, org);
        let away = blocks_at(&view, cx, org.len());
        let open = blocks_at(&view, cx, org.find("://").unwrap());
        assert_eq!(open, away, "nothing moves in {org:?}");
        let text = shown(&view, cx, 0);
        assert!(
            text.contains("[[https://a b]"),
            "the line break shows as a space: {text:?}"
        );
    }
}

fn work_after(view: &Entity<TextPage>, cx: &mut VisualTestContext, at: usize, key: &str) -> usize {
    view.update(cx, |v, cx| v.set_caret(at, cx));
    cx.run_until_parked();
    let before = note_page::block_work();
    cx.simulate_keystrokes(key);
    cx.run_until_parked();
    note_page::block_work() - before
}

#[test]
fn opening_a_link_near_the_top_of_a_long_note_lays_out_only_its_block() {
    for n in [250, 5000] {
        let org = format!("See {LINK} here.\n\n{}", "A line of text.\n\n".repeat(n));
        let mut cx = app();
        let (view, cx) = open(&mut cx, &org);
        let before_link = org.find(LINK).unwrap() - 1;
        let into = work_after(&view, cx, before_link, "right");
        assert!(shown(&view, cx, before_link).contains(LINK), "it opened");
        let out = work_after(&view, cx, before_link + 1, "left left");
        assert!(!shown(&view, cx, before_link).contains(LINK), "it closed");
        assert!(
            into <= 4 && out <= 4,
            "{n} paragraphs: {into} and {out} blocks"
        );
    }
}

#[test]
fn a_line_break_in_an_open_links_target_is_lit_as_its_space() {
    let org = "See [[file:a\n    b][label]] here.\n";
    let mut cx = app();
    let (view, cx) = open(&mut cx, org);
    let a = org.find("a\n").unwrap() + 1;
    view.update(cx, |v, cx| v.set_caret(a, cx));
    cx.simulate_keystrokes("shift-right");
    cx.run_until_parked();
    let (sel, boxes) = view.read_with(cx, |v, _| (v.editor.sel.range(), v.selection_boxes()));
    assert_eq!(&org[sel], "\n    ", "the break and its indentation, as one");
    assert_eq!(boxes.len(), 1, "{boxes:?}");
    assert!(
        boxes[0][2] - boxes[0][0] > px(2.),
        "lit as the space it shows: {boxes:?}"
    );
}

#[test]
fn a_drag_reads_what_it_reveals_at_most_once_a_frame_and_keeps_its_end_under_the_pointer_through_a_resize()
 {
    let org = format!(
        "Go {} then on to the end of the line.\n\nMore {LINK} text.\n",
        "[[https://example.org/a/very/long/path/that/goes/on][here]]"
    );
    let mut cx = app();
    let (view, cx) = open(&mut cx, &org);
    let from = view.read_with(cx, |v, _| v.point_of(1).unwrap());
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    for needle in ["then", "end of", "More", "text"] {
        let p = view.read_with(cx, |v, _| {
            v.point_of(org.find(needle).unwrap() + 1).unwrap()
        });
        let (scans, frames) = (org_text::reveal_scans(), note_page::prepaints());
        cx.simulate_mouse_move(p, MouseButton::Left, Modifiers::none());
        cx.run_until_parked();
        let scans = org_text::reveal_scans() - scans;
        let frames = note_page::prepaints() - frames;
        assert!(
            scans <= frames,
            "to {needle}: {scans} reads in {frames} frames"
        );
    }
    let p = view.read_with(cx, |v, _| {
        v.point_of(org.find("More").unwrap() + 2).unwrap()
    });
    cx.simulate_mouse_move(p, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    cx.simulate_resize(gpui::size(px(860.), px(800.)));
    cx.run_until_parked();
    let at = view.read_with(cx, |v, _| v.point_of(v.editor.sel.head).unwrap());
    assert!(
        (at.x - p.x).abs() < px(12.) && (at.y - p.y).abs() < px(14.),
        "after the resize the end is drawn at {at:?}, the pointer is at {p:?}"
    );
    cx.simulate_mouse_up(p, MouseButton::Left, Modifiers::none());
}
