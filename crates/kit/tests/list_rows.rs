mod list_support;
mod support;
use list_support::*;
use support::bounds;

fn leaves(ids: std::ops::Range<usize>) -> Vec<Row> {
    ids.map(|i| leaf(&i.to_string())).collect()
}

fn scroll(by: f32, cx: &mut VisualTestContext) {
    cx.simulate_event(gpui::ScrollWheelEvent {
        position: point(px(250.), px(150.)),
        delta: gpui::ScrollDelta::Pixels(point(px(0.), px(by))),
        modifiers: Modifiers::none(),
        touch_phase: gpui::TouchPhase::Moved,
    });
    cx.run_until_parked();
}

fn top(cx: &mut VisualTestContext, name: &str) -> Pixels {
    let at = bounds(cx, name).unwrap_or_else(|| panic!("{name} is not drawn"));
    at.origin.y
}

fn with_list<R>(
    h: &Entity<Harness>,
    cx: &mut VisualTestContext,
    f: impl FnOnce(&mut ListState, &mut Context<ListState>) -> R,
) -> R {
    let out = h.update(cx, |h, cx| h.list.update(cx, f));
    cx.run_until_parked();
    out
}

fn reset_rows(h: &Entity<Harness>, rows: Vec<Row>, cx: &mut VisualTestContext) {
    with_list(h, cx, |l, cx| l.reset_rows(&rows, cx));
}

fn edit(h: &Entity<Harness>, id: &str, cx: &mut VisualTestContext) {
    h.update_in(cx, |h, window, cx| {
        h.list.update(cx, |l, cx| {
            l.edit(
                id.to_string().into(),
                "Old",
                ui_kit::Hint::new("Name", "rename", "keep"),
                std::rc::Rc::new(|_, _| Ok(())),
                window,
                cx,
            )
        })
    });
    cx.run_until_parked();
}

fn answer(h: &Entity<Harness>, id: &str, cx: &mut VisualTestContext) -> bool {
    h.update_in(cx, |h, window, cx| {
        h.list.update(cx, |l, cx| l.answer(id, Ok(()), window, cx))
    })
}

fn remap(h: &Entity<Harness>, from: &'static str, to: &'static str, cx: &mut VisualTestContext) {
    with_list(h, cx, |l, cx| {
        l.remap(
            |id, _| match id == from {
                true => Remap::To(to.into()),
                false => Remap::Keep,
            },
            cx,
        )
    });
}

fn refuse(h: &Entity<Harness>, id: &str, cx: &mut VisualTestContext) -> bool {
    h.update_in(cx, |h, window, cx| {
        h.list
            .update(cx, |l, cx| l.answer(id, Err("taken".into()), window, cx))
    })
}

fn editing(h: &Entity<Harness>, cx: &mut VisualTestContext) -> Option<SharedString> {
    h.read_with(cx, |h, cx| h.list.read(cx).editing())
}

fn renamed(id: &str) -> Vec<ListEvent> {
    vec![ListEvent::Renamed {
        id: id.into(),
        to: "New".into(),
    }]
}

#[gpui::test]
fn rows_in_view_stay_put_when_rows_above_them_come_go_or_change(cx: &mut TestAppContext) {
    let flat = leaves(0..100);
    let notes = (0..50).map(|i| leaf(&format!("f/{i}"))).collect();
    let tree: Vec<Row> = [folder("f", notes)]
        .into_iter()
        .chain(leaves(0..50))
        .collect();
    let changed = |row: &Row| Row {
        cells: vec!["Renamed".into()],
        ..row.clone()
    };
    let inside = |rows: &[Row], f: &dyn Fn(Vec<Row>) -> Vec<Row>| {
        let children = f(rows[0].children.clone());
        [folder("f", children)]
            .into_iter()
            .chain(rows[1..].to_vec())
            .collect()
    };
    type Edit<'a> = Box<dyn Fn(&[Row]) -> Vec<Row> + 'a>;
    let cases: Vec<(&str, bool, Edit)> = vec![
        (
            "rows added above",
            false,
            Box::new(|r| {
                [leaf("a"), leaf("b")]
                    .into_iter()
                    .chain(r.to_vec())
                    .collect()
            }),
        ),
        (
            "rows removed above",
            false,
            Box::new(|r| [&r[..1], &r[3..]].concat()),
        ),
        (
            "rows changed above",
            false,
            Box::new(|r| [vec![changed(&r[0])], r[1..].to_vec()].concat()),
        ),
        (
            "the row cut by the top removed",
            false,
            Box::new(|r| [&r[..33], &r[34..]].concat()),
        ),
        (
            "a note added in an open folder above",
            true,
            Box::new(|r| inside(r, &|c| [vec![leaf("f/new")], c].concat())),
        ),
        (
            "a closed folder added above",
            true,
            Box::new(|r| {
                [folder("e", vec![leaf("e/x")])]
                    .into_iter()
                    .chain(r.to_vec())
                    .collect()
            }),
        ),
        (
            "notes removed in an open folder above",
            true,
            Box::new(|r| inside(r, &|c| [&c[..1], &c[3..]].concat())),
        ),
        (
            "notes changed in an open folder above",
            true,
            Box::new(|r| inside(r, &|c| c.iter().map(changed).collect())),
        ),
    ];
    let (h, cx) = open(cx, flat.clone());
    for (case, is_tree, edit) in cases {
        let (rows, first, watch) = match is_tree {
            true => (tree.clone(), "f/0", "row-f/36"),
            false => (flat.clone(), "0", "row-36"),
        };
        reset_rows(&h, rows.clone(), cx);
        with_list(&h, cx, |l, cx| l.select(&first.into(), cx));
        assert!(
            drawn(cx, &format!("row-{first}")),
            "{case}: starts at the top"
        );
        scroll(-1000., cx);
        let before = top(cx, watch);
        update_rows(&h, edit(&rows), cx);
        assert_eq!(top(cx, watch), before, "{case}");
    }
}

#[gpui::test]
fn a_row_added_at_the_top_shows_while_the_list_is_at_the_top(cx: &mut TestAppContext) {
    let (h, cx) = open(cx, leaves(0..50));
    let first = top(cx, "row-0");
    update_rows(
        &h,
        [leaf("new")].into_iter().chain(leaves(0..50)).collect(),
        cx,
    );
    assert_eq!(top(cx, "row-new"), first);
}

#[gpui::test]
fn a_scroll_asked_for_follows_its_row_or_is_dropped_with_it(cx: &mut TestAppContext) {
    let (h, cx) = open(cx, leaves(0..100));
    let ahead: Vec<Row> = (0..10).map(|i| leaf(&format!("new{i}"))).collect();
    let more: Vec<Row> = ahead.into_iter().chain(leaves(0..100)).collect();
    with_list(&h, cx, |l, cx| {
        l.select(&"50".into(), cx);
        l.update_rows(&more, cx);
    });
    assert!(drawn(cx, "row-50"), "scrolled to the row asked for");
    assert!(!drawn(cx, "row-40"), "not to the place it had");
    reset_rows(&h, leaves(0..100), cx);
    let fewer = [leaves(0..70), leaves(71..100)].concat();
    with_list(&h, cx, |l, cx| {
        l.select(&"70".into(), cx);
        l.update_rows(&fewer, cx);
    });
    assert!(drawn(cx, "row-0"), "no scroll once its row is gone");
}

#[gpui::test]
fn rows_reset_show_the_top_and_drop_a_scroll_asked_for(cx: &mut TestAppContext) {
    let (h, cx) = open(cx, leaves(0..100));
    scroll(-1000., cx);
    assert!(!drawn(cx, "row-0"));
    reset_rows(&h, leaves(0..100), cx);
    assert!(drawn(cx, "row-0"));
    with_list(&h, cx, |l, cx| {
        l.select(&"80".into(), cx);
        l.reset_rows(&leaves(0..100), cx);
    });
    assert!(drawn(cx, "row-0"));
    assert_eq!(selected(&h, cx).as_deref(), Some("80"));
}

#[gpui::test]
fn a_moved_row_keeps_the_selection_and_its_name_waits_for_the_answer(cx: &mut TestAppContext) {
    let (h, cx) = open(cx, vec![leaf("a"), leaf("b"), leaf("c")]);
    with_list(&h, cx, |l, cx| l.select(&"b".into(), cx));
    edit(&h, "b", cx);
    cx.simulate_input("New");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(events(&h, cx), renamed("b"));
    remap(&h, "b", "z", cx);
    assert_eq!(selected(&h, cx).as_deref(), Some("z"));
    update_rows(&h, vec![leaf("a"), leaf("z"), leaf("c")], cx);
    assert_eq!(selected(&h, cx).as_deref(), Some("z"), "kept by its new id");
    assert_eq!(editing(&h, cx).as_deref(), Some("b"), "named by its old id");
    assert_eq!(events(&h, cx), []);
    assert!(answer(&h, "b", cx));
    assert_eq!(editing(&h, cx), None);
}

#[gpui::test]
fn a_row_named_in_place_that_goes_cancels_unless_its_name_waits(cx: &mut TestAppContext) {
    let (h, cx) = open(cx, vec![leaf("a"), leaf("b"), leaf("c")]);
    edit(&h, "a", cx);
    update_rows(&h, vec![leaf("b"), leaf("c")], cx);
    assert_eq!(events(&h, cx), [ListEvent::EditCancelled]);
    assert_eq!(editing(&h, cx), None);
    let list_has_keys = |cx: &mut VisualTestContext| {
        cx.update(|window, cx| h.read(cx).list.read(cx).contains_focus(window, cx))
    };
    assert!(
        list_has_keys(cx),
        "the keys go back to the list, as on Escape"
    );
    edit(&h, "c", cx);
    let elsewhere = cx.update(|window, cx| {
        let elsewhere = cx.focus_handle();
        window.focus(&elsewhere, cx);
        elsewhere
    });
    update_rows(&h, vec![leaf("b")], cx);
    assert_eq!(events(&h, cx), [ListEvent::EditCancelled]);
    assert!(
        cx.update(|window, _| elsewhere.is_focused(window)),
        "keys that went elsewhere stay there"
    );
    edit(&h, "b", cx);
    cx.simulate_input("New");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(events(&h, cx), renamed("b"));
    update_rows(&h, vec![leaf("c")], cx);
    assert_eq!(events(&h, cx), [], "a name that waits stays");
    assert_eq!(editing(&h, cx).as_deref(), Some("b"));
    assert!(answer(&h, "b", cx), "until answered");
    assert_eq!(editing(&h, cx), None);
}

#[gpui::test]
fn a_name_typed_in_place_still_takes_the_keys_once_its_row_scrolls_out_of_view(
    cx: &mut TestAppContext,
) {
    let (h, cx) = open(cx, leaves(0..100));
    let quads = |cx: &mut VisualTestContext| {
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        cx.update(|window, _| format!("{:?}", window.painted_quads()))
    };
    for id in ["0", "50"] {
        with_list(&h, cx, |l, cx| l.select(&id.into(), cx));
        edit(&h, id, cx);
        assert!(drawn(cx, &format!("row-{id}")));
        scroll(if id == "0" { -2000. } else { 2000. }, cx);
        assert!(!drawn(cx, &format!("row-{id}")), "{id}: out of view");
        cx.simulate_input("New");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert_eq!(
            events(&h, cx),
            renamed(id),
            "{id}: typing and Enter reach it"
        );
        assert!(answer(&h, id, cx));
        with_list(&h, cx, |l, cx| l.select(&id.into(), cx));
        edit(&h, id, cx);
        scroll(if id == "0" { -2000. } else { 2000. }, cx);
        assert!(!drawn(cx, &format!("row-{id}")));
        let editing_quads = quads(cx);
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert_eq!(
            events(&h, cx),
            [ListEvent::EditCancelled],
            "{id}: Escape reaches it"
        );
        assert_eq!(editing(&h, cx), None);
        assert_eq!(
            editing_quads,
            quads(cx),
            "{id}: the field out of view paints nothing"
        );
    }
}

#[gpui::test]
fn a_row_in_view_that_moves_away_leaves_the_others_in_place(cx: &mut TestAppContext) {
    let (h, cx) = open(cx, leaves(0..100));
    scroll(-1000., cx);
    let before = top(cx, "row-36");
    let first = (30..40)
        .find(|i| bounds(cx, &format!("row-{i}")).is_some())
        .unwrap()
        .to_string();
    let rest = || {
        leaves(0..100)
            .into_iter()
            .filter(|r| r.id != first.as_str())
    };
    for (to, rows) in [
        (
            "the top",
            [leaf(&first)].into_iter().chain(rest()).collect::<Vec<_>>(),
        ),
        ("the end", rest().chain([leaf(&first)]).collect()),
    ] {
        update_rows(&h, rows, cx);
        assert_eq!(top(cx, "row-36"), before, "row {first} moved to {to}");
    }
}

#[gpui::test]
fn a_moved_row_keeps_its_selection_through_a_cut_redraw(cx: &mut TestAppContext) {
    let (h, cx) = open(
        cx,
        vec![folder("f", vec![leaf("f/x")]), leaf("a"), leaf("b")],
    );
    with_list(&h, cx, |l, cx| l.select(&"f/x".into(), cx));
    with_list(&h, cx, |l, cx| l.select(&"b".into(), cx));
    remap(&h, "b", "z", cx);
    with_list(&h, cx, |l, cx| l.set_cut(Some("f".into()), cx));
    assert_eq!(selected(&h, cx).as_deref(), Some("z"), "after the cut");
    update_rows(
        &h,
        vec![folder("f", vec![leaf("f/x")]), leaf("a"), leaf("z")],
        cx,
    );
    assert_eq!(
        selected(&h, cx).as_deref(),
        Some("z"),
        "after the rows came"
    );
}

#[gpui::test]
fn a_name_refused_after_its_row_went_is_dropped(cx: &mut TestAppContext) {
    let (h, cx) = open(cx, vec![leaf("a"), leaf("b"), leaf("c")]);
    edit(&h, "b", cx);
    cx.simulate_input("New");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    events(&h, cx);
    update_rows(&h, vec![leaf("a"), leaf("c")], cx);
    assert!(!refuse(&h, "b", cx));
    cx.run_until_parked();
    assert_eq!(editing(&h, cx), None);
    assert_eq!(events(&h, cx), [ListEvent::EditCancelled]);
    assert!(cx.update(|window, cx| h.read(cx).list.read(cx).contains_focus(window, cx)));
}

#[gpui::test]
fn a_name_being_typed_follows_its_row_to_a_new_id(cx: &mut TestAppContext) {
    let (h, cx) = open(cx, vec![leaf("a"), leaf("b"), leaf("c")]);
    edit(&h, "b", cx);
    remap(&h, "b", "z", cx);
    update_rows(&h, vec![leaf("a"), leaf("z"), leaf("c")], cx);
    assert_eq!(events(&h, cx), [], "its row is still there");
    assert_eq!(editing(&h, cx).as_deref(), Some("z"));
    cx.simulate_input("New");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(
        events(&h, cx),
        renamed("z"),
        "Enter names the row by its new id"
    );
}

#[gpui::test]
fn a_moved_folder_takes_its_rows_selection_and_opening_along(cx: &mut TestAppContext) {
    let (h, cx) = open(cx, vec![folder("f", vec![leaf("f/x")]), leaf("a")]);
    with_list(&h, cx, |l, cx| {
        l.select(&"f/x".into(), cx);
        l.set_current(Some("f/x".into()), cx);
    });
    with_list(&h, cx, |l, cx| {
        l.remap(
            |id, _| match id == "f" || id.starts_with("f/") {
                true => Remap::To(format!("g{}", &id[1..]).into()),
                false => Remap::Keep,
            },
            cx,
        )
    });
    assert_eq!(selected(&h, cx).as_deref(), Some("g/x"));
    assert!(
        drawn(cx, "row-g/x"),
        "the folder stays open under its new id"
    );
    assert!(h.read_with(cx, |h, cx| h.list.read(cx).is_expanded("g")));
    update_rows(&h, vec![folder("g", vec![leaf("g/x")]), leaf("a")], cx);
    assert_eq!(
        selected(&h, cx).as_deref(),
        Some("g/x"),
        "and the rows that follow agree"
    );
}

#[gpui::test]
fn a_moved_out_folder_clears_its_expansion_selection_and_edit(cx: &mut TestAppContext) {
    let (h, cx) = open(cx, vec![folder("f", vec![leaf("f/x")]), leaf("a")]);
    with_list(&h, cx, |l, cx| l.select(&"f/x".into(), cx));
    edit(&h, "f/x", cx);
    assert!(h.read_with(cx, |h, cx| h.list.read(cx).is_expanded("f")));
    with_list(&h, cx, |l, cx| {
        l.remap(
            |id, _| match id == "f" || id.starts_with("f/") {
                true => Remap::Gone,
                false => Remap::Keep,
            },
            cx,
        )
    });
    assert!(!h.read_with(cx, |h, cx| h.list.read(cx).is_expanded("f")));
    assert_eq!(selected(&h, cx), None);
    assert_eq!(editing(&h, cx), None);
    assert_eq!(events(&h, cx), [ListEvent::EditCancelled]);
    assert!(with_list(&h, cx, |l, cx| l.select(&"a".into(), cx)));
    assert!(!with_list(&h, cx, |l, cx| l.select(&"missing".into(), cx)));
    assert_eq!(selected(&h, cx).as_deref(), Some("a"));
}
