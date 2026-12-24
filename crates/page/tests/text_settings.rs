mod common;
use common::{app, block_heights, open, put_caret, reload};
use gpui::{Bounds, Entity, Modifiers, MouseButton, Pixels, Point, VisualTestContext, point, px};
use note_page::TextPage;
use org_text::Selection;
use std::ops::RangeInclusive;

const NOTE: &str = "#+title: Trip\n#+AUTHOR: me\n#+date: <2026-11-28 Sat>\n#+filetags: :travel:boat:\n\nBody text.\n";

fn labels(view: &Entity<TextPage>, cx: &mut VisualTestContext) -> Vec<String> {
    view.read_with(cx, |v, _| {
        (v.chips_painted().iter())
            .map(|c| c.0.to_string())
            .collect()
    })
}

#[test]
fn the_settings_show_a_page_title_and_rows_of_keys_and_values() {
    let mut cx = app();
    let (view, cx) = open(&mut cx, NOTE);
    view.update(cx, |v, _| v.record_chips());
    put_caret(&view, cx, NOTE.len());
    let keys = ["AUTHOR", "date", "filetags", "travel", "boat"];
    let painted = labels(&view, cx);
    assert_eq!(painted, keys, "keys as written, and tags as chips");
    let (texts, lefts) = view.read_with(cx, |v, _| (v.row_texts(), v.row_lefts()));
    assert_eq!(texts[..2], ["Trip", "me"]);
    assert_eq!(lefts[0], px(0.), "the title at the body's left edge");
    assert!(lefts[1] > lefts[0], "a value right of the key column");
    let h = block_heights(&view, cx);
    assert!(h[0] > h[1], "the title is large: {h:?}");
    assert!(
        h[1..4].windows(2).all(|w| w[0] == w[1]),
        "rows alike: {h:?}"
    );
    let pills = view.read_with(cx, |v, _| v.pills_drawn());
    assert_eq!(pills.len(), 1, "the date is a pill");
    assert_eq!(view.read_with(cx, |v, _| v.text().to_owned()), NOTE);
}

#[test]
fn the_title_is_the_first_title_line_and_keywords_below_text_are_org_text() {
    let mut cx = app();
    let (view, cx) = open(&mut cx, "");
    let org = "#+author: me\n\nBody\n";
    reload(&view, cx, org);
    put_caret(&view, cx, org.len());
    let texts = view.read_with(cx, |v, _| v.row_texts());
    assert_eq!(texts, ["me", "", "Body", ""], "no title, none shown");
    let setting = block_heights(&view, cx)[0];
    let org = "#+title: A\n#+title: B\n\nBody\n";
    reload(&view, cx, org);
    view.update(cx, |v, _| v.record_chips());
    put_caret(&view, cx, org.len());
    assert_eq!(labels(&view, cx), ["title"], "a second title is a setting");
    let h = block_heights(&view, cx);
    assert!(h[0] > h[1] && h[1] == setting, "{h:?}");
    put_caret(&view, cx, 0);
    assert_eq!(view.read_with(cx, |v, _| v.shown_at(11)), "#+title: B");
    let org = "Body\n#+author: me\n";
    reload(&view, cx, org);
    put_caret(&view, cx, 0);
    let shown = view.read_with(cx, |v, _| v.shown_at(5));
    assert_eq!(shown, "#+author: me", "keywords below other text");
}

#[test]
fn a_setting_under_the_pointer_is_tinted_until_the_pointer_or_a_drag_leaves() {
    let mut cx = app();
    let (view, cx) = open(&mut cx, NOTE);
    put_caret(&view, cx, NOTE.len());
    let me = view.read_with(cx, |v, _| v.point_of(NOTE.find("me").unwrap()).unwrap());
    cx.simulate_mouse_move(me, None, Modifiers::none());
    cx.run_until_parked();
    let (tint, boxes) = view.read_with(cx, |v, _| (v.hover_tint(), v.block_boxes()));
    let tint = tint.expect("a tint behind the row");
    assert_eq!((tint.top(), tint.size.height), boxes[1]);
    view.update(cx, |v, cx| {
        v.record_chips();
        cx.notify();
    });
    cx.run_until_parked();
    let (painted, chips) = view.read_with(cx, |v, _| (v.chips_painted().to_vec(), v.chip_boxes()));
    let key = painted.iter().find(|c| c.0.as_ref() == "AUTHOR");
    assert_eq!(
        key.expect("the key").2.a,
        0.,
        "the key has no fill over the tint"
    );
    let row = boxes[1].0 + boxes[1].1 / 2.;
    assert_eq!(chips[0].center().y, row, "the key is centred on its row");
    let body = NOTE.find("Body").unwrap() + 3;
    let body = view.read_with(cx, |v, _| v.point_of(body).unwrap());
    cx.simulate_mouse_move(body, None, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(view.read_with(cx, |v, _| v.hover_tint()), None, "it left");
    cx.simulate_mouse_move(me, None, Modifiers::none());
    cx.run_until_parked();
    assert!(view.read_with(cx, |v, _| v.hover_tint()).is_some());
    cx.simulate_mouse_down(me, gpui::MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(body, Some(gpui::MouseButton::Left), Modifiers::none());
    cx.simulate_mouse_up(body, gpui::MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(
        view.read_with(cx, |v, _| v.hover_tint()),
        None,
        "a drag left"
    );
}

type Click = (
    &'static str,
    fn(&TextPage, &str) -> Point<Pixels>,
    fn(&str) -> RangeInclusive<usize>,
    Option<&'static str>,
);

fn at(org: &str, text: &str) -> RangeInclusive<usize> {
    let at = org.find(text).unwrap();
    at..=at
}

const CLICKS: [Click; 9] = [
    (
        NOTE,
        |v, org| v.point_of(org.find("me").unwrap() + 1).unwrap(),
        |org| at(org, "e\n#+date"),
        Some("#+AUTHOR: me"),
    ),
    (
        NOTE,
        |v, _| v.chip_point(1, 0).unwrap(),
        |org| {
            let line = org.find("#+AUTHOR").unwrap();
            line + 3..=line + "#+AUTHOR".len() - 1
        },
        Some("#+AUTHOR: me"),
    ),
    (
        NOTE,
        |v, _| v.chip_point(3, 2).unwrap(),
        |org| at(org, "boat"),
        Some("#+filetags: :travel:boat:"),
    ),
    (
        "#+filetags: :a: b\n\nBody\n",
        |v, _| v.chip_point(0, 2).unwrap(),
        |org| at(org, "b\n"),
        None,
    ),
    (
        "#+filetags: ::foo::\n\nBody\n",
        |v, _| v.chip_point(0, 1).unwrap(),
        |org| at(org, "foo"),
        None,
    ),
    (
        "#+title: A\n#+filetags: :work:\n\nBody\n",
        |v, _| v.row_point(1, px(600.)).unwrap(),
        |org| at(org, ":work:"),
        None,
    ),
    (
        KEYS,
        |v, _| {
            let key = v.chip_boxes()[3];
            v.chip_point(4, 0).unwrap() + point(key.size.width / 2. - px(9.), px(0.))
        },
        |org| at(org, ": me\n\nBody"),
        None,
    ),
    (
        "#+title:\n#+author: me\n\nBody\n",
        |v, _| v.row_point(0, px(4.)).unwrap(),
        |_| 0..="#+title:".len(),
        Some("#+title:"),
    ),
    (
        "#+title: A\n# note\n#+author: me\n\nBody\n",
        |v, org| v.point_of(org.find("ote").unwrap()).unwrap(),
        |org| at(org, "ote"),
        Some("# note"),
    ),
];

#[test]
fn a_click_anywhere_in_the_settings_lands_on_its_text_and_opens_them() {
    let mut cx = app();
    let (view, cx) = open(&mut cx, "");
    for (org, place, lands, shows) in CLICKS {
        reload(&view, cx, org);
        put_caret(&view, cx, org.len());
        let p = view.read_with(cx, |v, _| place(v, org));
        cx.simulate_click(p, Modifiers::none());
        cx.run_until_parked();
        let sel = view.read_with(cx, |v, _| v.editor.sel);
        let want = lands(org);
        assert!(
            sel.is_empty() && want.contains(&sel.head),
            "{org:?}: {sel:?} for {want:?}"
        );
        let first = view.read_with(cx, |v, _| v.shown_at(0));
        assert!(first.starts_with("#+"), "{org:?}: the whole block opens");
        if let Some(shows) = shows {
            assert_eq!(
                view.read_with(cx, |v, _| v.shown_at(sel.head)),
                shows,
                "{org:?}"
            );
        }
        put_caret(&view, cx, org.len());
        let p = view.read_with(cx, |v, _| place(v, org));
        drag_to_the_end(&view, cx, p);
        let sel = view.read_with(cx, |v, _| v.editor.sel);
        assert!(want.contains(&sel.anchor), "{org:?}: {sel:?} from {want:?}");
        assert!(sel.head > want.end() + 1, "{org:?}: a drag selects");
    }
}

fn drag_to_the_end(view: &Entity<TextPage>, cx: &mut VisualTestContext, from: Point<Pixels>) {
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    for _ in 0..2 {
        let end = view.read_with(cx, |v, _| v.point_of(v.text().len() - 1).unwrap());
        cx.simulate_mouse_move(end, Some(MouseButton::Left), Modifiers::none());
        cx.run_until_parked();
    }
    let end = view.read_with(cx, |v, _| v.point_of(v.text().len() - 1).unwrap());
    cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
}

#[test]
fn a_selection_over_closed_settings_covers_their_keys() {
    let mut cx = app();
    let (view, cx) = open(&mut cx, KEYS);
    put_caret(&view, cx, KEYS.len());
    let covered = |cx: &mut VisualTestContext| {
        view.read_with(cx, |v, _| {
            let boxes = v.selection_boxes();
            let on = |k: &Bounds<Pixels>| {
                let c = k.center();
                (boxes.iter()).any(|[l, t, r, b]| *l < c.x && c.x < *r && *t < c.y && c.y < *b)
            };
            v.chip_boxes().iter().map(on).collect::<Vec<_>>()
        })
    };
    assert_eq!(covered(cx), [false; 4], "nothing is selected");
    let date = KEYS.find("#+date").unwrap();
    let select = |cx: &mut VisualTestContext, anchor: usize| {
        view.update(cx, |v, cx| {
            let head = KEYS.len();
            v.editor.set_selection(Selection { anchor, head });
            cx.notify();
        });
        cx.run_until_parked();
    };
    select(cx, date);
    assert_eq!(covered(cx), [false, true, true, true], "from the date on");
    select(cx, 0);
    assert_eq!(covered(cx), [true; 4], "all");
}

const KEYS: &str = "#+title: T\n#+AUTHOR: me\n#+date: today\n   #+indented: yes\n#+a_very_long_custom_keyword_name: me\n\nBody\n";

fn key_and_value(
    view: &Entity<TextPage>,
    cx: &mut VisualTestContext,
    org: &str,
    line: &str,
) -> (Pixels, Pixels) {
    let at = org.find(line).unwrap();
    let key = at + line.find("#+").unwrap();
    let value = at + line.find(": ").unwrap() + 2;
    view.read_with(cx, |v, _| {
        (v.point_of(key).unwrap().x, v.point_of(value).unwrap().x)
    })
}

#[test]
fn values_stay_in_their_column_whatever_the_key() {
    let mut cx = app();
    let org = KEYS.replace("\n\nBody", "\n#+email: \n\nBody");
    let (view, cx) = open(&mut cx, &org);
    put_caret(&view, cx, org.len());
    let lines = [
        "#+AUTHOR: me",
        "#+date: today",
        "   #+indented: yes",
        "#+a_very_long_custom_keyword_name: me",
        "#+email: ",
    ];
    let values: Vec<Pixels> = lines
        .iter()
        .map(|l| key_and_value(&view, cx, &org, l).1)
        .collect();
    assert!(
        values.windows(2).all(|w| w[0] == w[1]),
        "one value column: {values:?}"
    );
    let keys = view.read_with(cx, |v, _| v.chip_boxes());
    let column = view.read_with(cx, |v, _| v.row_lefts()[1]);
    for k in &keys {
        assert!(
            k.right() < column,
            "a key's box ends before the value: {k:?} {column:?}"
        );
    }
    put_caret(&view, cx, 0);
    let open: Vec<(Pixels, Pixels)> = lines
        .iter()
        .map(|l| key_and_value(&view, cx, &org, l))
        .collect();
    assert!(
        open.iter().all(|(_, v)| *v == values[0]),
        "values do not move: {open:?}"
    );
    let (first, _) = open[0];
    assert_eq!(open[1].0, first, "open keys start at one x");
    assert!(
        open[2].0 > first,
        "an indented key keeps its indent after that x"
    );
    assert!(
        open[3].0 < first,
        "a key wider than the column starts left of it"
    );
}

#[test]
fn a_key_wider_than_its_column_is_cut_with_an_ellipsis() {
    let mut cx = app();
    let (view, cx) = open(&mut cx, KEYS);
    view.update(cx, |v, _| v.record_chips());
    put_caret(&view, cx, KEYS.len());
    let labels = labels(&view, cx);
    assert_eq!(labels[..3], ["AUTHOR", "date", "indented"]);
    assert!(
        labels[3].starts_with("a_") && labels[3].ends_with('\u{2026}'),
        "{labels:?}"
    );
}

fn wheel(cx: &mut VisualTestContext, at: gpui::Point<Pixels>, dy: f32) {
    cx.simulate_event(gpui::ScrollWheelEvent {
        position: at,
        delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(dy))),
        modifiers: Modifiers::none(),
        touch_phase: gpui::TouchPhase::Moved,
    });
    cx.run_until_parked();
}

#[test]
fn the_tint_follows_the_page_under_a_still_pointer() {
    let org = format!(
        "#+title: T\n#+author: me\n\n{}",
        "Body line.\n\n".repeat(80)
    );
    let mut cx = app();
    let (view, cx) = open(&mut cx, &org);
    put_caret(&view, cx, org.len());
    view.update(cx, |v, cx| {
        v.editor.set_selection(Selection::caret(org.len()));
        cx.notify();
    });
    wheel(cx, gpui::point(px(450.), px(400.)), 10000.);
    let me = view.read_with(cx, |v, _| v.point_of(org.find("me").unwrap()).unwrap());
    let body = view.read_with(cx, |v, _| v.point_of(org.find("Body").unwrap()).unwrap());
    wheel(cx, me, -400.);
    cx.simulate_mouse_move(me, None, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(
        view.read_with(cx, |v, _| v.hover_tint()),
        None,
        "a body line under the pointer"
    );
    wheel(cx, me, 400.);
    assert!(
        view.read_with(cx, |v, _| v.hover_tint()).is_some(),
        "the setting came under it"
    );
    cx.simulate_mouse_move(body, None, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(
        view.read_with(cx, |v, _| v.hover_tint()),
        None,
        "and left it"
    );
}

#[test]
fn a_click_on_a_settings_date_opens_the_picker_and_leaves_the_settings_closed() {
    let mut cx = app();
    let (view, cx) = open(&mut cx, NOTE);
    put_caret(&view, cx, NOTE.len());
    let at = NOTE.find('<').unwrap();
    let pill = view.read_with(cx, |v, _| v.pills_drawn()[0].center());
    cx.simulate_click(pill, Modifiers::none());
    cx.run_until_parked();
    assert!(
        view.read_with(cx, |v, _| v.is_picking()),
        "the picker opens"
    );
    let caret = view.read_with(cx, |v, _| v.editor.sel);
    assert_eq!(caret, Selection::caret(NOTE.len()), "the caret stays");
    let line = view.read_with(cx, |v, _| v.shown_at(at));
    assert_eq!(line, " Sat 28 Nov ", "the settings stay closed");
}
