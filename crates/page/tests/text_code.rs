mod common;
use common::{app, open, put_caret};
use gpui::px;
use note_page::style::{self, MONO, SERIF};

#[test]
fn inline_code_is_set_as_a_code_block_is() {
    let org = "* A ~héading~ with code\n\nProse with ~inline~ and =verbatim= code.\n\n#+begin_src sh\nblock\n#+end_src\n\nEnd.\n";
    let mut cx = app();
    let (view, cx) = open(&mut cx, org);
    put_caret(&view, cx, org.len());
    let face = |at: &str| {
        view.read_with(cx, |v, _| v.face_at(org.find(at).unwrap() + 1))
            .unwrap()
    };
    let (block, inline, verbatim) = (face("block"), face("inline"), face("verbatim"));
    let prose = face("Prose");
    assert_eq!(block.0, MONO);
    assert_eq!(inline, block, "the same family and size in prose");
    assert_eq!(verbatim, block);
    assert_eq!(prose, (SERIF.to_owned(), px(style::BODY)));
    assert_eq!(block.1, style::code_size(SERIF, px(style::BODY)));
    let heading = face("héading");
    assert_eq!(heading.0, MONO);
    assert_eq!(
        heading.1,
        style::code_size(SERIF, style::heading(1).size),
        "in a heading"
    );
    assert!(heading.1 > inline.1);
}

#[test]
fn code_takes_the_x_height_of_the_text_around_it() {
    let size = style::code_size(SERIF, px(17.));
    let x = |family, size: gpui::Pixels| f32::from(size) * style::x_height(family);
    assert!((x(MONO, size) - x(SERIF, px(17.))).abs() < 0.15, "{size:?}");
    assert_eq!(
        f32::from(size) * 4.,
        (f32::from(size) * 4.).round(),
        "a quarter pixel"
    );
}

fn middles(
    view: &gpui::Entity<note_page::TextPage>,
    cx: &mut gpui::VisualTestContext,
    org: &str,
) -> Vec<(usize, gpui::Point<gpui::Pixels>)> {
    use unicode_segmentation::UnicodeSegmentation;
    let line = org.split('\n').next().unwrap();
    view.read_with(cx, |v, _| {
        (line.grapheme_indices(true))
            .filter(|(_, g)| !g.trim().is_empty() && *g != "~")
            .filter_map(|(i, _)| Some((i, v.grapheme_box(i)?.center())))
            .collect()
    })
}

#[test]
#[cfg_attr(
    windows,
    ignore = "Windows draws right-to-left text in logical order (#122)"
)]
fn right_to_left_text_with_inline_code_is_ordered_as_without_it() {
    for (org, words) in [
        ("אבג ~foo~ דהו\n\nEnd.\n", ["אבג", "foo", "דהו"]),
        ("אבג foo דהו\n\nEnd.\n", ["אבג", "foo", "דהו"]),
        ("abc ~גדה~ xyz\n\nEnd.\n", ["abc", "גדה", "xyz"]),
    ] {
        let mut cx = app();
        let (view, cx) = open(&mut cx, org);
        put_caret(&view, cx, org.len());
        let at = middles(&view, cx, org);
        let x = |w: &str| {
            let start = org.find(w).unwrap();
            at.iter().find(|(i, _)| *i >= start).unwrap().1.x
        };
        let [a, b, c] = words.map(x);
        let rtl = org.starts_with('א');
        let ordered = if rtl { c < b && b < a } else { a < b && b < c };
        assert!(ordered, "{org:?}: {a:?} {b:?} {c:?}");
        for (i, p) in at {
            put_caret(&view, cx, org.len());
            cx.simulate_click(p, gpui::Modifiers::none());
            cx.run_until_parked();
            let head = view.read_with(cx, |v, _| v.editor.sel.head);
            let g = org[i..].chars().next().unwrap().len_utf8();
            let hidden = |a: usize, b: usize| org[a.min(b)..a.max(b)].chars().all(|c| c == '~');
            let near = hidden(head, i) || hidden(head, i + g);
            assert!(near, "{org:?}: a click on {i} lands on {head}");
        }
    }
}

#[test]
fn every_piece_of_a_row_sits_on_one_baseline() {
    let org = "Words, ~code~, 漢字 and 😀 ~more code~ end.\n";
    let mut cx = app();
    let (view, cx) = open(&mut cx, org);
    put_caret(&view, cx, org.len());
    let lines = view.read_with(cx, |v, _| v.baselines_at(0));
    assert!(lines.len() >= 4, "{lines:?}");
    assert!(
        lines.iter().all(|b| (*b - lines[0]).abs() < px(0.01)),
        "{lines:?}"
    );
}

#[test]
fn a_link_underline_runs_through_its_code_at_one_height() {
    let org = "See [[https://example.com][the ~code~ docs]] now.\n";
    let mut cx = app();
    let (view, cx) = open(&mut cx, org);
    put_caret(&view, cx, org.len());
    let lines = view.read_with(cx, |v, _| v.underlines_at(org.find("now").unwrap()));
    assert!(!lines.is_empty());
    assert!(lines.iter().all(|l| l[2] == lines[0][2]), "{lines:?}");
    let (from, to) = view.read_with(cx, |v, _| {
        let x = |s: &str| v.point_of(org.find(s).unwrap()).unwrap().x;
        (x("the"), x("docs"))
    });
    let covers = |x: gpui::Pixels| lines.iter().any(|l| l[0] <= x && x <= l[1]);
    assert!(covers(from + px(2.)) && covers(to + px(2.)), "{lines:?}");
    let code = view.read_with(cx, |v, _| {
        v.point_of(org.find("code").unwrap() + 2).unwrap().x
    });
    assert!(covers(code), "under the code too: {lines:?}");
}

fn work_a_key(n: usize) -> usize {
    let org = format!("{}end\n", "word ~code~ ".repeat(n));
    let mut cx = app();
    let (view, cx) = open(&mut cx, &org);
    put_caret(&view, cx, org.len() - 1);
    let before = note_page::row_work();
    cx.simulate_input("x");
    cx.run_until_parked();
    note_page::row_work() - before
}

#[test]
fn a_key_in_a_paragraph_of_code_looks_at_each_row_and_size_change_once() {
    let (short, long) = (work_a_key(200), work_a_key(800));
    assert!(
        long <= short * 5,
        "grows with the paragraph, not faster: {short} then {long}"
    );
}

#[test]
fn a_code_box_leaves_room_above_capitals() {
    let org = "Once marked ~DONE~, it stays.\n";
    let mut cx = app();
    let (view, cx) = open(&mut cx, org);
    put_caret(&view, cx, org.len());
    let boxes = view.read_with(cx, |v, _| v.inline_code_boxes());
    let baseline = view.read_with(cx, |v, _| {
        let y = v.baselines_at(org.find("DONE").unwrap())[0];
        v.to_page_point(gpui::point(px(0.), y)).y
    });
    let caps = style::code_size(SERIF, px(style::BODY)) * 0.698;
    let room = baseline - caps - boxes[0].top();
    assert!(room >= px(3.), "room above the capitals: {room:?}");
}
