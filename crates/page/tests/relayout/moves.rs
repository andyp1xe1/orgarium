use super::common::pick::bounds;
use super::reopen;
use gpui::{Entity, Modifiers, Pixels, Point, VisualTestContext, point, px};
use note_page::TextPage;
use org_text::{Selection, TextEditor};
use testkit::Rng;

pub(super) fn keywords_above(
    rng: &mut Rng,
    (view, cx): (&Entity<TextPage>, &mut VisualTestContext),
    model: &mut TextEditor,
) -> String {
    const LINES: [&str; 5] = [
        "#+title: B\n",
        "#+author: x\n",
        "#+name: n\n",
        "#+title: C\n#+date: today\n",
        "#+caption[a short one]: c\n",
    ];
    let s = LINES[rng.below(LINES.len())];
    let text = model.text().to_owned();
    let starts: Vec<usize> = std::iter::once(0)
        .chain(text.match_indices('\n').map(|(n, _)| n + 1))
        .take(4)
        .filter(|&n| n <= text.len())
        .collect();
    let at = starts[rng.below(starts.len())];
    let keep = model.sel;
    let moved = |o: usize| if o >= at { o + s.len() } else { o };
    let after = Selection {
        anchor: moved(keep.anchor),
        head: moved(keep.head),
    };
    model.set_selection(Selection::caret(at));
    model.type_text(s);
    model.set_selection(after);
    view.update(cx, |v, cx| {
        v.editor.set_selection(Selection::caret(at));
        v.editor.type_text(s);
        v.select(after, cx);
    });
    format!("{s:?} at {at}, the caret kept at {}", after.head)
}

pub(super) fn scroll(rng: &mut Rng, cx: &mut VisualTestContext) -> String {
    let dy = px(rng.below(1200) as f32 - 600.);
    cx.simulate_event(gpui::ScrollWheelEvent {
        position: point(px(450.), px(400.)),
        delta: gpui::ScrollDelta::Pixels(point(px(0.), dy)),
        modifiers: Modifiers::none(),
        touch_phase: gpui::TouchPhase::Moved,
    });
    format!("scroll {dy:?}")
}

pub(super) type Oracle<'a> = ((&'a Entity<TextPage>, &'a mut VisualTestContext), bool);

pub(super) fn origin(view: &Entity<TextPage>, cx: &mut VisualTestContext) -> gpui::Point<Pixels> {
    view.read_with(cx, |v, _| {
        let (top, h) = v.rows()[0];
        v.row_point(0, px(0.)).expect("a row") - point(px(0.), top + h / 2.)
    })
}

pub(super) fn destination(
    (fresh, cx): (&Entity<TextPage>, &mut VisualTestContext),
    (model, scroll): (&TextEditor, Pixels),
    act: impl FnOnce(&mut VisualTestContext, gpui::Point<Pixels>),
) -> Selection {
    reopen(fresh, cx, model.text(), model.sel);
    cx.run_until_parked();
    fresh.update(cx, |v, cx| v.scroll_to(scroll, cx));
    cx.run_until_parked();
    let at = origin(fresh, cx);
    act(cx, at);
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    fresh.read_with(cx, |v, _| v.editor.sel)
}

pub(super) fn vertical(
    rng: &mut Rng,
    (view, cx): (&Entity<TextPage>, &mut VisualTestContext),
    model: &mut TextEditor,
    (fresh, after_vertical): Oracle,
) -> String {
    let key = ["up", "down"][rng.below(2)];
    let scroll = view.read_with(cx, |v, _| v.scrolled());
    let want = (!after_vertical)
        .then(|| destination(fresh, (model, scroll), |cx, _| cx.simulate_keystrokes(key)));
    cx.simulate_keystrokes(key);
    let got = follow(view, cx, model);
    if let Some(want) = want {
        assert_eq!(got, want, "{key} from {:?}", model.sel);
    }
    model.set_selection(got);
    format!("{key} to {}", got.head)
}

pub(super) fn follow(
    view: &Entity<TextPage>,
    cx: &mut VisualTestContext,
    model: &TextEditor,
) -> Selection {
    cx.run_until_parked();
    let (text, sel) = view.read_with(cx, |v, _| (v.text().to_owned(), v.editor.sel));
    assert_eq!(text, model.text(), "a key or a click that only moves wrote");
    sel
}

pub(super) fn click(
    rng: &mut Rng,
    (view, cx): (&Entity<TextPage>, &mut VisualTestContext),
    model: &mut TextEditor,
    fresh: (&Entity<TextPage>, &mut VisualTestContext),
) -> String {
    let x = px(rng.below(700) as f32);
    let bar = bounds(cx, "link-bar").map(|b| b.dilate(px(1.)));
    let shown: Vec<_> = view.read_with(cx, |v, _| {
        let checkboxes: Vec<Point<Pixels>> = (v.editor.note.blocks())
            .filter_map(|(_, _, lines)| v.margin_marker(lines.start))
            .filter_map(|(name, center)| name.starts_with("check").then_some(center))
            .collect();
        let near = |a: Pixels, b: Pixels| (a - b).abs() <= px(12.);
        let acts = |p: &Point<Pixels>| {
            bar.is_some_and(|b| b.contains(p))
                || (checkboxes.iter()).any(|c| near(p.x, c.x) && near(p.y, c.y))
        };
        let rows = (0..v.rows().len()).filter_map(|n| Some((n, v.row_point(n, x)?)));
        rows.filter(|(_, p)| p.y > px(0.) && p.y < px(800.))
            .filter(|(_, p)| !acts(p))
            .collect()
    });
    if shown.is_empty() {
        return "no row in view".into();
    }
    let (n, p) = shown[rng.below(shown.len())];
    let in_page = p - origin(view, cx);
    let scroll = view.read_with(cx, |v, _| v.scrolled());
    let want = destination(fresh, (model, scroll), |cx, at| {
        cx.simulate_click(at + in_page, Modifiers::none())
    });
    cx.simulate_click(p, Modifiers::none());
    cx.simulate_keystrokes("escape");
    let got = follow(view, cx, model);
    assert_eq!(got, want, "click on row {n} at {x:?} from {:?}", model.sel);
    view.update(cx, |v, cx| v.select(got, cx));
    model.set_selection(got);
    format!("click row {n} at {x:?}")
}
