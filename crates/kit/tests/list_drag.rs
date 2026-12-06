//! The list's rows dragged onto folders, and a list drawn as a sidebar.
use list_support::*;

mod list_support;

/// Press on the row `from`, move onto `to`, and let go there.
fn drag(cx: &mut VisualTestContext, from: &str, to: Point<Pixels>) {
    let at = center(cx, from);
    let none = Modifiers::none();
    cx.simulate_mouse_down(at, MouseButton::Left, none);
    cx.simulate_mouse_move(at + point(px(0.), px(6.)), MouseButton::Left, none);
    cx.simulate_mouse_move(to, MouseButton::Left, none);
    cx.simulate_mouse_up(to, MouseButton::Left, none);
    cx.run_until_parked();
}

fn moved(id: &str, into: Option<&str>) -> ListEvent {
    ListEvent::Moved {
        id: id.into(),
        into: into.map(SharedString::from),
    }
}

#[gpui::test]
fn a_row_dragged_onto_a_folder_moves_into_it_and_onto_a_row_into_that_row_s_folder(
    cx: &mut TestAppContext,
) {
    let empty = Row {
        folder: true,
        ..leaf("e")
    };
    let (h, cx) = open(cx, vec![folder("f", vec![leaf("c")]), leaf("a"), empty]);
    cx.simulate_keystrokes("right");
    events(&h, cx);
    let to = center(cx, "row-f");
    drag(cx, "row-a", to);
    assert_eq!(events(&h, cx), [moved("a", Some("f"))]);
    let to = center(cx, "row-e");
    drag(cx, "row-a", to);
    assert_eq!(
        events(&h, cx),
        [moved("a", Some("e"))],
        "a folder with no rows in it"
    );
    let to = center(cx, "row-a");
    drag(cx, "row-c", to);
    assert_eq!(
        events(&h, cx),
        [moved("c", None)],
        "onto a top-level row: the top"
    );
    drag(cx, "row-c", point(px(250.), px(280.)));
    assert_eq!(
        events(&h, cx),
        [moved("c", None)],
        "below the rows: the top"
    );
}

#[gpui::test]
fn a_row_dropped_where_it_is_or_a_folder_dropped_inside_itself_does_not_move(
    cx: &mut TestAppContext,
) {
    let (h, cx) = open(cx, vec![folder("f", vec![leaf("c"), leaf("d")]), leaf("a")]);
    cx.simulate_keystrokes("right");
    events(&h, cx);
    for (from, to) in [
        ("row-c", "row-d"),
        ("row-f", "row-c"),
        ("row-f", "row-f"),
        ("row-a", "row-a"),
    ] {
        let at = center(cx, to);
        drag(cx, from, at);
        assert_eq!(events(&h, cx), [], "{from} onto {to}");
    }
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
}
