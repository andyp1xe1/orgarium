use list_support::*;

mod list_support;
mod support;

fn drag(cx: &mut VisualTestContext, from: &str, to: Point<Pixels>) {
    hold(cx, from, to);
    release(cx, to);
}

fn hold(cx: &mut VisualTestContext, from: &str, to: Point<Pixels>) {
    let at = center(cx, from);
    let none = Modifiers::none();
    cx.simulate_mouse_down(at, MouseButton::Left, none);
    cx.simulate_mouse_move(at + point(px(0.), px(6.)), MouseButton::Left, none);
    cx.simulate_mouse_move(to, MouseButton::Left, none);
    cx.run_until_parked();
}

fn move_to(cx: &mut VisualTestContext, to: Point<Pixels>) {
    cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
}

fn release(cx: &mut VisualTestContext, at: Point<Pixels>) {
    cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
}

fn moved(into: Option<&str>) -> ListEvent {
    ListEvent::Moved {
        into: into.map(SharedString::from),
    }
}

/// Where drags landed, leaving out the starts each reports.
fn landed(h: &Entity<Harness>, cx: &mut VisualTestContext) -> Vec<ListEvent> {
    let all = events(h, cx).into_iter();
    all.filter(|e| !matches!(e, ListEvent::Drag(_))).collect()
}

type Pair = (&'static str, Option<&'static str>);

fn refuse(h: &Entity<Harness>, cx: &mut VisualTestContext, refused: &'static [Pair]) {
    let (list, dragged) = cx.update(|_, cx| (h.read(cx).list.clone(), h.read(cx).dragged.clone()));
    cx.update(|_, cx| {
        list.update(cx, |l, cx| {
            let moves: Moves = Box::new(move |into, _| {
                let id = dragged.borrow().clone().unwrap_or_default();
                !refused.contains(&(id.as_ref(), into))
            });
            l.set_moves(Some(moves), cx)
        })
    });
}

const WHERE_IT_IS: &[Pair] = &[
    ("c", Some("f")),
    ("f", Some("f")),
    ("f", None),
    ("a", None),
    ("a", Some("e")),
];

#[gpui::test]
fn a_row_dragged_onto_a_folder_moves_into_it_and_onto_a_row_into_that_row_s_folder(
    cx: &mut TestAppContext,
) {
    let empty = Row {
        folder: true,
        ..leaf("e")
    };
    let (h, cx) = open(cx, vec![folder("f", vec![leaf("c")]), leaf("a"), empty]);
    cx.simulate_keystrokes("down right");
    events(&h, cx);
    let to = center(cx, "row-f");
    drag(cx, "row-a", to);
    let start = ListEvent::Drag("a".into());
    assert_eq!(
        events(&h, cx),
        [start, moved(Some("f"))],
        "a drag says which row, then where"
    );
    let to = center(cx, "row-e");
    drag(cx, "row-a", to);
    assert_eq!(
        landed(&h, cx),
        [moved(Some("e"))],
        "a folder with no rows in it"
    );
    let to = center(cx, "row-a");
    drag(cx, "row-c", to);
    assert_eq!(
        landed(&h, cx),
        [moved(None)],
        "onto a top-level row: the top"
    );
    drag(cx, "row-c", point(px(250.), px(280.)));
    assert_eq!(landed(&h, cx), [moved(None)], "below the rows: the top");
}

#[gpui::test]
fn a_drop_the_owner_refuses_does_not_move_and_one_it_allows_does(cx: &mut TestAppContext) {
    let empty = Row {
        folder: true,
        ..leaf("e")
    };
    let rows = vec![folder("f", vec![leaf("c"), leaf("d")]), leaf("a"), empty];
    let (h, cx) = open(cx, rows);
    cx.simulate_keystrokes("down right");
    events(&h, cx);
    refuse(&h, cx, WHERE_IT_IS);
    for (from, to, moves) in [
        ("row-c", "row-d", None),
        ("row-f", "row-c", None),
        ("row-f", "row-f", None),
        ("row-a", "row-a", None),
        ("row-a", "row-e", None),
        ("row-a", "row-f", Some(moved(Some("f")))),
    ] {
        let at = center(cx, to);
        drag(cx, from, at);
        assert_eq!(landed(&h, cx), Vec::from_iter(moves), "{from} onto {to}");
    }
    let list = cx.update(|_, cx| h.read(cx).list.clone());
    cx.update(|_, cx| list.update(cx, |l, cx| l.set_moves(None, cx)));
    let f = center(cx, "row-f");
    hold(cx, "row-a", f);
    assert!(
        !drawn(cx, "drop-f"),
        "a list with no rule for moves does not drag"
    );
    release(cx, f);
    assert_eq!(events(&h, cx), [], "and moves nothing");
}

#[gpui::test]
fn a_sidebar_list_has_no_titles_and_opens_a_note_on_one_click_but_not_a_folder(
    cx: &mut TestAppContext,
) {
    let (h, cx) = open(cx, vec![folder("f", vec![leaf("c")]), leaf("a")]);
    assert!(drawn(cx, "column-0"));
    h.update(cx, |h, cx| {
        h.side = true;
        cx.notify();
    });
    assert!(!drawn(cx, "column-0"));
    events(&h, cx);
    let a = center(cx, "row-a");
    cx.simulate_click(a, Modifiers::none());
    assert_eq!(events(&h, cx), [ListEvent::Open("a".into())]);
    let f = center(cx, "row-f");
    cx.simulate_click(f, Modifiers::none());
    assert_eq!(events(&h, cx), [], "a folder opens in place");
    assert!(drawn(cx, "row-c"));
    let more = center(cx, "row-f-menu");
    cx.simulate_click(more, Modifiers::none());
    assert!(matches!(&events(&h, cx)[..], [ListEvent::Menu { id: Some(id), .. }] if id == "f"));
    assert!(drawn(cx, "row-c"), "its menu's button leaves it open");
}

fn wait(cx: &mut VisualTestContext, ms: u64) {
    for _ in 0..ms / 16 {
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(16));
        cx.run_until_parked();
    }
}

fn lit(cx: &mut VisualTestContext) -> Vec<String> {
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    cx.update(|_, cx| {
        let c = cx.global::<Controls>();
        let lit = c.shown.iter().filter(|n| n.starts_with("drop-"));
        lit.map(|n| n.to_string()).collect()
    })
}

#[gpui::test]
fn a_drag_lights_the_folder_it_would_land_in_with_its_rows_and_nothing_where_it_would_not_move(
    cx: &mut TestAppContext,
) {
    let (h, cx) = open(cx, vec![folder("f", vec![leaf("c"), leaf("d")]), leaf("a")]);
    cx.simulate_keystrokes("down right");
    events(&h, cx);
    refuse(&h, cx, WHERE_IT_IS);
    for (from, to, shown) in [
        ("row-a", "row-f", ["drop-c", "drop-d", "drop-f"].as_slice()),
        ("row-a", "row-c", &["drop-c", "drop-d", "drop-f"]),
        ("row-c", "row-a", &["drop-top"]),
        ("row-c", "row-d", &[]),
        ("row-f", "row-c", &[]),
    ] {
        let at = center(cx, to);
        hold(cx, from, at);
        assert_eq!(lit(cx), shown, "{from} over {to}");
        release(cx, at);
        events(&h, cx);
        assert_eq!(lit(cx), Vec::<String>::new(), "nothing once let go");
    }
    let f = center(cx, "row-f");
    hold(cx, "row-a", f);
    let g = Row {
        folder: true,
        ..leaf("g")
    };
    let rows = vec![g, folder("f", vec![leaf("c")]), leaf("a")];
    update_rows(&h, rows, cx);
    assert_eq!(lit(cx), ["drop-g"], "the rows changed under the pointer");
}

#[gpui::test]
fn a_closed_folder_held_under_a_drag_opens_so_it_can_go_into_one_inside(cx: &mut TestAppContext) {
    let inner = folder("f/g", vec![leaf("f/g/c")]);
    let (h, cx) = open(cx, vec![folder("f", vec![inner]), leaf("a")]);
    let (f, a) = (center(cx, "row-f"), center(cx, "row-a"));
    hold(cx, "row-a", f);
    wait(cx, 400);
    move_to(cx, a);
    move_to(cx, f);
    wait(cx, 400);
    assert!(!drawn(cx, "row-f/g"), "not while passing over it");
    wait(cx, 400);
    assert!(drawn(cx, "row-f/g"), "it opens");
    let g = center(cx, "row-f/g");
    move_to(cx, g);
    wait(cx, 800);
    assert!(drawn(cx, "row-f/g/c"), "and the one inside");
    release(cx, g);
    assert_eq!(landed(&h, cx), [moved(Some("f/g"))]);
}

#[gpui::test]
fn a_closed_folder_held_under_a_drag_still_opens_once_it_moves(cx: &mut TestAppContext) {
    let (h, cx) = open(cx, vec![folder("f", vec![leaf("f/c")]), leaf("a")]);
    let f = center(cx, "row-f");
    hold(cx, "row-a", f);
    wait(cx, 400);
    let moved = |id: &str, _: &gpui::App| match id.strip_prefix('f') {
        Some(rest) => Remap::To(format!("g{rest}").into()),
        None => Remap::Keep,
    };
    h.update(cx, |h, cx| h.list.update(cx, |l, cx| l.remap(moved, cx)));
    wait(cx, 700);
    assert!(
        drawn(cx, "row-g/c"),
        "the folder under the pointer opens by its new id"
    );
    let stale = h.read_with(cx, |h, cx| h.list.read(cx).is_expanded("f"));
    assert!(!stale, "and its old id is not left open");
}

#[gpui::test]
fn a_drag_near_the_list_s_edges_scrolls_it_opens_nothing_on_the_way_and_drops_where_it_lands(
    cx: &mut TestAppContext,
) {
    let rows: Vec<Row> = (0..30)
        .map(|i| folder(&format!("{i:02}"), vec![leaf(&format!("{i:02}/c"))]))
        .collect();
    let (h, cx) = open(cx, rows);
    let body = support::bounds(cx, "body").unwrap();
    let (top, bottom) = (body.top() + px(4.), body.bottom() - px(4.));
    let opened = |cx: &mut VisualTestContext| {
        (1..29)
            .filter(|i| drawn(cx, &format!("row-{i:02}/c")))
            .count()
    };
    for (from, edge, end, into) in [
        ("row-00", bottom, "row-29", "28"),
        ("row-27", top, "row-00", "01"),
    ] {
        assert!(!drawn(cx, end));
        hold(cx, from, point(px(250.), edge));
        wait(cx, 1500);
        assert!(drawn(cx, end), "it scrolled to {end}");
        assert_eq!(opened(cx), 0, "none of the folders it scrolled past opened");
        let to = center(cx, &format!("row-{into}"));
        move_to(cx, to);
        release(cx, to);
        let dragged = &from["row-".len()..];
        assert_eq!(landed(&h, cx), [moved(Some(into))], "{dragged}");
    }
}

#[gpui::test]
fn a_folder_held_under_a_drag_that_moves_into_a_closed_folder_does_not_open_there(
    cx: &mut TestAppContext,
) {
    let rows = vec![
        folder("f", vec![leaf("f/c")]),
        folder("h", vec![leaf("h/x")]),
        leaf("a"),
    ];
    let (h, cx) = open(cx, rows);
    let f = center(cx, "row-f");
    hold(cx, "row-a", f);
    wait(cx, 400);
    let moved = |id: &str, _: &gpui::App| match id.strip_prefix('f') {
        Some(rest) => Remap::To(format!("h/f{rest}").into()),
        None => Remap::Keep,
    };
    h.update(cx, |h, cx| h.list.update(cx, |l, cx| l.remap(moved, cx)));
    let inside = folder("h/f", vec![leaf("h/f/c")]);
    update_rows(
        &h,
        vec![folder("h", vec![inside, leaf("h/x")]), leaf("a")],
        cx,
    );
    wait(cx, 700);
    let opened = h.read_with(cx, |h, cx| h.list.read(cx).is_expanded("h/f"));
    assert!(!opened, "the folder the pointer left stays closed");
    assert!(drawn(cx, "row-h/x"), "the one now under the pointer opens");
}

#[gpui::test]
fn a_folder_under_a_drag_opens_if_it_gains_a_child_and_stays_shut_if_emptied(
    cx: &mut TestAppContext,
) {
    let empty_f = || Row {
        folder: true,
        ..leaf("f")
    };
    let (h, cx) = open(cx, vec![empty_f(), leaf("a")]);
    let f = center(cx, "row-f");
    hold(cx, "row-a", f);
    update_rows(&h, vec![folder("f", vec![leaf("f/c")]), leaf("a")], cx);
    wait(cx, 700);
    assert!(
        drawn(cx, "row-f/c"),
        "gaining a child starts the hover open"
    );
    release(cx, f);

    let (h, cx) = open(cx, vec![folder("f", vec![leaf("f/c")]), leaf("a")]);
    let f = center(cx, "row-f");
    hold(cx, "row-a", f);
    wait(cx, 400);
    update_rows(&h, vec![empty_f(), leaf("a")], cx);
    wait(cx, 400);
    assert!(
        !h.read_with(cx, |h, cx| h.list.read(cx).is_expanded("f")),
        "emptying the folder cancels its hover open"
    );
    release(cx, f);

    let (h, cx) = open(cx, vec![folder("f", vec![leaf("f/c")]), leaf("a")]);
    let f = center(cx, "row-f");
    hold(cx, "row-a", f);
    wait(cx, 400);
    update_rows(
        &h,
        vec![folder("f", vec![leaf("f/c")]), leaf("a"), leaf("b")],
        cx,
    );
    wait(cx, 300);
    assert!(
        drawn(cx, "row-f/c"),
        "an unrelated row update does not reset the hover timer"
    );
}
