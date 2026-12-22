mod common;
#[path = "relayout/moves.rs"]
mod moves;
#[path = "relayout/pinned.rs"]
mod pinned;
#[path = "relayout/reveals.rs"]
mod reveals;
use common::{app, open};
use gpui::{Bounds, Entity, Focusable, Pixels, VisualTestContext, point, px};
use moves::{Oracle, click, keywords_above, scroll, vertical};
use note_page::TextPage;
use org_text::{Dir, Selection, TextEditor, Unit};
use testkit::{Rng, random};

#[derive(Debug)]
struct Drawn {
    rows: Vec<(Pixels, Pixels)>,
    lefts: Vec<Pixels>,
    texts: Vec<String>,
    blocks: Vec<(Pixels, Pixels)>,
    quotes: Vec<[Pixels; 4]>,
    pills: Vec<Near>,
    chips: Vec<Bounds<Pixels>>,
    selection: Vec<[Pixels; 4]>,
    caret: Vec<Near>,
}

fn drawn(view: &Entity<TextPage>, cx: &mut VisualTestContext) -> Drawn {
    cx.run_until_parked();
    view.read_with(cx, |v, _| Drawn {
        rows: v.rows(),
        lefts: v.row_lefts(),
        texts: v.row_texts(),
        blocks: v.block_boxes(),
        quotes: v.quote_cards(),
        pills: in_page(v, v.pills_drawn()),
        chips: v.chip_boxes(),
        selection: v.selection_boxes(),
        caret: in_page(
            v,
            v.point_of(v.editor.sel.head)
                .map(|p| Bounds::new(p, Default::default()))
                .into_iter()
                .collect(),
        ),
    })
}

#[derive(Debug)]
struct Near([f32; 4]);

impl PartialEq for Near {
    fn eq(&self, other: &Self) -> bool {
        self.0
            .iter()
            .zip(other.0)
            .all(|(a, b)| (a - b).abs() < 0.01)
    }
}

fn in_page(v: &TextPage, drawn: Vec<Bounds<Pixels>>) -> Vec<Near> {
    let (top, h) = v.rows()[0];
    let origin = v.row_point(0, px(0.)).expect("a row") - point(px(0.), top + h / 2.);
    let at = f32::from;
    (drawn.into_iter())
        .map(|b| {
            let o = b.origin - origin;
            Near([at(o.x), at(o.y), at(b.size.width), at(b.size.height)])
        })
        .collect()
}

impl PartialEq for Drawn {
    fn eq(&self, b: &Self) -> bool {
        let a = self;
        (a.rows == b.rows && a.lefts == b.lefts && a.texts == b.texts)
            && (a.blocks == b.blocks && a.quotes == b.quotes)
            && (a.pills == b.pills && a.chips == b.chips)
            && (a.selection == b.selection && a.caret == b.caret)
    }
}

fn difference(a: &Drawn, b: &Drawn) -> String {
    fn first<T: PartialEq + std::fmt::Debug>(what: &str, a: &[T], b: &[T]) -> Option<String> {
        let n = a.iter().zip(b).take_while(|(x, y)| x == y).count();
        (a.len() != b.len() || n < a.len()).then(|| {
            format!(
                "{what} {n} of {}/{}: {:?} against fresh {:?}",
                a.len(),
                b.len(),
                a.get(n),
                b.get(n)
            )
        })
    }
    first("row", &a.rows, &b.rows)
        .or_else(|| {
            let n = a
                .lefts
                .iter()
                .zip(&b.lefts)
                .take_while(|(x, y)| x == y)
                .count();
            first("row's left", &a.lefts, &b.lefts)
                .map(|d| format!("{d} in row {:?}", a.texts.get(n)))
        })
        .or_else(|| first("row text", &a.texts, &b.texts))
        .or_else(|| first("block", &a.blocks, &b.blocks))
        .or_else(|| first("quote", &a.quotes, &b.quotes))
        .or_else(|| first("pill", &a.pills, &b.pills))
        .or_else(|| first("chip", &a.chips, &b.chips))
        .or_else(|| first("selection", &a.selection, &b.selection))
        .unwrap_or_else(|| format!("caret {:?} against fresh {:?}", a.caret, b.caret))
}

fn reopen(view: &Entity<TextPage>, cx: &mut VisualTestContext, text: &str, sel: Selection) {
    view.update(cx, |v, cx| {
        *v = TextPage::new(text, cx);
        v.editor.sel = sel;
        cx.notify();
    });
    cx.update(|window, cx| window.focus(&view.focus_handle(cx), cx));
}

const INSERTIONS: [&str; 18] = [
    "#+author: x\n",
    "#+TODO: NEXT | DONE\n",
    "#+title: ",
    " :t:u:",
    ":PROPERTIES:\n",
    ":END:\n",
    "\n",
    "\n\n",
    "  ",
    "- ",
    "#+begin_quote\n",
    "#+end_quote\n",
    "#+begin_center\n",
    "#+end_center\n",
    "x",
    " ",
    "y z",
    "  - item\n",
];

const SETTINGS: [&str; 3] = [
    "#+title: Trip\n#+author: me\n#+date: <2026-11-28 Sat>\n#+filetags: :a:bb:\n\n",
    ":PROPERTIES:\n:ID: 1\n:END:\n#+title: A title long enough to wrap onto a second row of the column when it opens\n",
    "#+author: me\n\n#+filetags: :one:two:three:four:five:six:seven:eight:nine:ten:eleven:twelve:\n",
];

fn document(rng: &mut Rng, seeds: &[String]) -> String {
    let mut out = String::new();
    if rng.one_in(2) {
        out.push_str(SETTINGS[rng.below(SETTINGS.len())]);
    }
    for n in 0..2 + rng.below(5) {
        let piece = match if n == 0 && rng.one_in(3) { 6 } else { rng.below(8) } {
            7 => "See [[https://example.org/a][the site]] and [[id:x]] on <2026-11-28 Sat>.\n* H\nSCHEDULED: <2026-11-28 Sat>\n".to_owned(),
            6 => format!(
                "{}#+begin_src text\n{}#+end_src\n",
                "x\n\n".repeat(20 + rng.below(40)),
                "x\n".repeat(150 + rng.below(150))
            ),
            0 => "- a\n\n  t1\n\n\n  t2\n- b\n  - c\n\n  more under b\n".to_owned(),
            1 => "#+begin_quote\nq1\n#+begin_center\nc\n#+end_center\nq2\n#+end_quote\n".to_owned(),
            2 => format!(
                "#+begin_src text\n{}#+end_src\n",
                "  a line of code\n".repeat(10 + rng.below(250))
            ),
            3 => "* A heading :tag:\n:PROPERTIES:\n:ID: 2\n:END:\nA paragraph that runs on long enough to wrap onto a second row of the column when it is laid out.\n** A heading whose title runs on long enough to push its tags below it :x:yy:\n".to_owned(),
            4 => random::document(rng, 6),
            _ => seeds[rng.below(seeds.len())].clone(),
        };
        out.push_str(&piece);
        out.push_str(["", "\n", "\n\n"][rng.below(3)]);
    }
    out
}

fn typed(model: &mut TextEditor, s: &str) {
    for c in s.chars() {
        model.type_text(c.encode_utf8(&mut [0; 4]));
    }
}

fn delete(
    rng: &mut Rng,
    (view, cx): (&Entity<TextPage>, &mut VisualTestContext),
    model: &mut TextEditor,
) -> String {
    let text = model.text().to_owned();
    let back = rng.one_in(2);
    if rng.one_in(2) {
        let starts: Vec<usize> = std::iter::once(0)
            .chain(text.match_indices('\n').map(|(n, _)| n + 1))
            .collect();
        let at = (starts[rng.below(starts.len())] + usize::from(back)).min(text.len());
        view.update(cx, |v, cx| v.set_caret(at, cx));
        model.set_selection(Selection::caret(at));
    }
    let (key, dir) = if back {
        ("backspace", Dir::Back)
    } else {
        ("delete", Dir::Forward)
    };
    cx.simulate_keystrokes(key);
    model.delete(dir, Unit::Grapheme);
    format!("{key} at {}", model.sel.head)
}

fn act(
    rng: &mut Rng,
    (view, cx): (&Entity<TextPage>, &mut VisualTestContext),
    model: &mut TextEditor,
    (seeds, oracle): (&[String], Oracle),
) -> String {
    let text = model.text().to_owned();
    let caret = |at: usize, cx: &mut VisualTestContext, model: &mut TextEditor| {
        view.update(cx, |v, cx| v.set_caret(at, cx));
        model.set_selection(Selection::caret(at));
    };
    match rng.below(14) {
        0..=2 => {
            let s = ["x", " ", "*", "y z"][rng.below(4)];
            cx.simulate_input(s);
            typed(model, s);
            format!("type {s:?}")
        }
        3 => {
            let s = match rng.below(3) {
                0 => random::insertion(rng, seeds),
                _ => INSERTIONS[rng.below(INSERTIONS.len())].to_owned(),
            };
            let (at, s) = match rng.below(4) {
                0 => (0, "\n".repeat(1 + rng.below(3))),
                _ => (random::boundary(rng, &text), s),
            };
            caret(at, cx, model);
            cx.simulate_input(&s);
            typed(model, &s);
            format!("input {s:?} at {}", model.sel.head)
        }
        4 | 5 => delete(rng, (view, cx), model),
        6 => {
            let undo = rng.one_in(2);
            cx.simulate_keystrokes(if undo { "ctrl-z" } else { "ctrl-shift-z" });
            if undo {
                model.undo();
            } else {
                model.redo();
            }
            format!("undo {undo}")
        }
        7 => {
            let back = rng.one_in(2);
            cx.simulate_keystrokes(if back { "left" } else { "right" });
            model.move_caret(
                if back { Dir::Back } else { Dir::Forward },
                Unit::Grapheme,
                false,
            );
            format!("left {back}")
        }
        8 => {
            let r = random::range(rng, &text);
            let sel = Selection {
                anchor: r.start,
                head: r.end,
            };
            view.update(cx, |v, cx| v.select(sel, cx));
            model.set_selection(sel);
            format!("select {r:?}")
        }
        10 => vertical(rng, (view, cx), model, oracle),
        11 => click(rng, (view, cx), model, oracle.0),
        12 => scroll(rng, cx),
        13 => keywords_above(rng, (view, cx), model),
        _ => {
            let at = random::boundary(rng, &text);
            caret(at, cx, model);
            format!("caret {at}")
        }
    }
}

fn misplaced(view: &Entity<TextPage>, cx: &mut VisualTestContext) -> Option<String> {
    let (values, tags, width) = view.read_with(cx, |v, _| {
        (v.setting_value_xs(), v.heading_tag_ends(), v.column_width())
    });
    let column = px(note_page::style::SETTING_KEYS);
    if let Some(x) = values.iter().find(|x| **x != column) {
        return Some(format!("a setting's value at {x:?}, not {column:?}"));
    }
    (tags.iter().find(|x| **x != width))
        .map(|x| format!("heading tags end at {x:?}, not {width:?}"))
}

#[test]
fn a_page_laid_out_again_draws_what_a_fresh_page_draws() {
    let seeds = testkit::seeds();
    let mut rng = Rng::new(5);
    let (mut a, mut b) = (app(), app());
    let (view, cx) = open(&mut a, "");
    let (fresh, fresh_cx) = open(&mut b, "");
    for case in 0..testkit::cases(8, 480) {
        let start = document(&mut rng, &seeds);
        reopen(&view, cx, &start, Selection::default());
        let mut model = TextEditor::new(start.clone());
        let mut log = Vec::new();
        for step in 0..16 {
            let after_vertical = (log.iter().rev())
                .find(|l: &&String| !l.starts_with("scroll"))
                .is_some_and(|l| l.starts_with("up") || l.starts_with("down"));
            let oracle = ((&fresh, &mut *fresh_cx), after_vertical);
            log.push(act(&mut rng, (&view, cx), &mut model, (&seeds, oracle)));
            let page = drawn(&view, cx);
            let (text, sel) = view.read_with(cx, |v, _| (v.text().to_owned(), v.editor.sel));
            let clicked = (log.iter().rev()).find(|l: &&String| !l.starts_with("scroll"));
            let by_key = !clicked.is_some_and(|l| l.starts_with("click"));
            let why = if let Some(why) = misplaced(&view, cx) {
                Some(why)
            } else if let Some(why) = reveals::wrong_reveal(&view, cx, &model).filter(|_| by_key) {
                Some(why)
            } else if (text.as_str(), sel) != (model.text(), model.sel) {
                Some(format!(
                    "the page holds {sel:?}, the editor alone {:?}",
                    model.sel
                ))
            } else {
                reopen(&fresh, fresh_cx, model.text(), model.sel);
                let want = drawn(&fresh, fresh_cx);
                (page != want).then(|| difference(&page, &want))
            };
            if let Some(why) = why {
                panic!(
                    "case {case} step {step}: {log:?}\n  start: {start:?}\n  text: {text:?}\n  {why}"
                );
            }
        }
    }
}

fn typed_as_fresh(text: &str, at: usize, keys: &[&str]) {
    let (mut a, mut b) = (app(), app());
    let (view, cx) = open(&mut a, text);
    let (fresh, fresh_cx) = open(&mut b, "");
    let mut model = TextEditor::new(text);
    view.update(cx, |v, cx| v.set_caret(at, cx));
    model.set_selection(Selection::caret(at));
    for (n, key) in keys.iter().enumerate() {
        if *key == "backspace" {
            cx.simulate_keystrokes(key);
            model.delete(Dir::Back, Unit::Grapheme);
        } else if *key == "ctrl-z" {
            cx.simulate_keystrokes(key);
            model.undo();
        } else if *key == "left" || *key == "right" {
            cx.simulate_keystrokes(key);
            let dir = if *key == "left" {
                Dir::Back
            } else {
                Dir::Forward
            };
            model.move_caret(dir, Unit::Grapheme, false);
        } else {
            cx.simulate_input(key);
            typed(&mut model, key);
        }
        let page = drawn(&view, cx);
        let held = view.read_with(cx, |v, _| (v.text().to_owned(), v.editor.sel));
        assert_eq!(
            (held.0.as_str(), held.1),
            (model.text(), model.sel),
            "key {n}"
        );
        reopen(&fresh, fresh_cx, model.text(), model.sel);
        let want = drawn(&fresh, fresh_cx);
        assert!(
            page == want,
            "key {n}: {:?}\n  {}",
            model.text(),
            difference(&page, &want)
        );
    }
}

#[test]
fn a_title_put_in_above_the_page_title_with_the_caret_below_is_drawn_as_fresh() {
    let text = "#+title: A\n#+author: me\n\nBody\n";
    let (mut a, mut b) = (app(), app());
    let (view, cx) = open(&mut a, text);
    let (fresh, fresh_cx) = open(&mut b, "");
    let body = text.find("Body").unwrap() + 2;
    view.update(cx, |v, cx| v.set_caret(body, cx));
    cx.run_until_parked();
    let put = "#+title: B\n";
    view.update(cx, |v, cx| {
        v.editor.set_selection(Selection::caret(0));
        v.editor.type_text(put);
        v.select(Selection::caret(body + put.len()), cx);
    });
    let page = drawn(&view, cx);
    let (text, sel) = view.read_with(cx, |v, _| (v.text().to_owned(), v.editor.sel));
    reopen(&fresh, fresh_cx, &text, sel);
    let want = drawn(&fresh, fresh_cx);
    assert!(page == want, "{}", difference(&page, &want));
}

#[test]
fn each_pinned_edit_draws_as_fresh() {
    for (text, at, keys) in pinned::edits() {
        typed_as_fresh(&text, at, &keys);
    }
}
