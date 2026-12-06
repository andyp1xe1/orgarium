//! The list: selection and opening by keys and by mouse, folders, rows that change, sorting, and long lists.
mod list_support;
use list_support::*;

#[gpui::test]
fn the_first_row_starts_selected_and_the_arrows_and_enter_open_another(cx: &mut TestAppContext) {
    let (h, cx) = open(cx, vec![leaf("a"), leaf("b"), leaf("c")]);
    assert_eq!(selected(&h, cx).as_deref(), Some("a"));
    cx.simulate_keystrokes("down down up");
    assert_eq!(selected(&h, cx).as_deref(), Some("b"));
    cx.simulate_keystrokes("enter");
    assert_eq!(events(&h, cx), [ListEvent::Open("b".into())]);
}

#[gpui::test]
fn a_folder_opens_by_enter_or_right_and_closes_by_left(cx: &mut TestAppContext) {
    let (h, cx) = open(cx, vec![folder("f", vec![leaf("f/a")]), leaf("b")]);
    assert!(!drawn(cx, "row-f/a"));
    cx.simulate_keystrokes("enter");
    assert!(drawn(cx, "row-f/a"), "Enter opens a folder");
    assert_eq!(events(&h, cx), [], "and opens nothing else");
    cx.simulate_keystrokes("left");
    assert!(!drawn(cx, "row-f/a"));
    cx.simulate_keystrokes("right down enter");
    assert_eq!(events(&h, cx), [ListEvent::Open("f/a".into())]);
}

#[gpui::test]
fn a_double_click_opens_a_row_and_a_single_click_selects_it(cx: &mut TestAppContext) {
    let (h, cx) = open(cx, vec![leaf("a"), leaf("b")]);
    let b = cx.update(|_, cx| Controls::get(cx, "row-b")).unwrap();
    cx.simulate_click(b.center(), Modifiers::none());
    cx.run_until_parked();
    assert_eq!(selected(&h, cx).as_deref(), Some("b"));
    assert_eq!(events(&h, cx), []);
    cx.simulate_event(gpui::MouseDownEvent {
        position: b.center(),
        button: gpui::MouseButton::Left,
        modifiers: Modifiers::none(),
        click_count: 2,
        first_mouse: false,
    });
    cx.simulate_event(gpui::MouseUpEvent {
        position: b.center(),
        button: gpui::MouseButton::Left,
        modifiers: Modifiers::none(),
        click_count: 2,
    });
    cx.run_until_parked();
    assert_eq!(events(&h, cx), [ListEvent::Open("b".into())]);
}

#[gpui::test]
fn new_rows_keep_the_selection_and_the_open_folders_or_select_the_first(cx: &mut TestAppContext) {
    let rows = || {
        vec![
            leaf("a"),
            folder("f", vec![leaf("f/x"), leaf("f/y")]),
            leaf("c"),
        ]
    };
    let (h, cx) = open(cx, rows());
    cx.simulate_keystrokes("down right down down");
    assert_eq!(selected(&h, cx).as_deref(), Some("f/y"));
    set_rows(&h, rows().into_iter().skip(1).collect(), cx);
    assert_eq!(selected(&h, cx).as_deref(), Some("f/y"), "kept by its id");
    assert!(drawn(cx, "row-f/x"), "and the folder stays open");
    set_rows(&h, vec![leaf("c"), leaf("d")], cx);
    assert_eq!(
        selected(&h, cx).as_deref(),
        Some("c"),
        "the first, once it is gone"
    );
    set_rows(&h, Vec::new(), cx);
    assert_eq!(selected(&h, cx), None);
    assert!(!drawn(cx, "row-c"));
}

#[gpui::test]
fn a_click_on_a_column_title_asks_to_sort_by_it(cx: &mut TestAppContext) {
    let (h, cx) = open(cx, vec![leaf("a")]);
    let title = cx.update(|_, cx| Controls::get(cx, "column-1")).unwrap();
    cx.simulate_click(title.center(), Modifiers::none());
    cx.run_until_parked();
    assert_eq!(events(&h, cx), [ListEvent::Sort(1)]);
}

#[gpui::test]
fn a_long_list_draws_only_the_rows_in_view_and_scrolls_to_a_selected_one(cx: &mut TestAppContext) {
    let rows: Vec<Row> = (0..1000).map(|i| leaf(&i.to_string())).collect();
    let (h, cx) = open(cx, rows);
    assert!(drawn(cx, "row-0"));
    assert!(!drawn(cx, "row-999"));
    h.update(cx, |h, cx| {
        h.list.update(cx, |l, cx| l.select(&"999".into(), cx))
    });
    assert!(drawn(cx, "row-999"));
    assert!(!drawn(cx, "row-0"));
}

#[gpui::test]
fn a_tags_cell_draws_a_chip_for_each_tag(cx: &mut TestAppContext) {
    let tagged = Row {
        cells: vec![
            "Trip".into(),
            Cell::Tags(vec!["travel".into(), "outdoor".into()]),
            "today".into(),
        ],
        ..leaf("t")
    };
    let untagged = Row {
        cells: vec!["Plan".into(), Cell::Tags(Vec::new()), "".into()],
        ..leaf("p")
    };
    let (_, cx) = open(cx, vec![tagged, untagged]);
    assert!(drawn(cx, "row-t-1-tag-0"));
    assert!(drawn(cx, "row-t-1-tag-1"));
    assert!(!drawn(cx, "row-t-1-tag-2"));
    assert!(!drawn(cx, "row-p-1-tag-0"));
}

#[gpui::test]
fn new_columns_replace_the_titles_and_the_cells_drawn(cx: &mut TestAppContext) {
    let (h, cx) = open(cx, vec![leaf("a")]);
    assert!(drawn(cx, "column-2"));
    let row = Row {
        cells: vec!["Note a".into(), "today".into()],
        ..leaf("a")
    };
    h.update(cx, |h, cx| {
        h.list.update(cx, |l, cx| {
            let columns = vec![Column::fill("Title"), Column::fixed("Modified", 90.)];
            l.set_columns(columns, cx);
            l.set_rows(&[row], cx);
        })
    });
    assert!(drawn(cx, "column-1"));
    assert!(!drawn(cx, "column-2"), "the third title is gone");
}

#[gpui::test]
fn an_empty_list_keeps_the_keys_and_passes_on_those_it_does_not_take(cx: &mut TestAppContext) {
    let (h, cx) = open(cx, Vec::new());
    assert!(!drawn(cx, "row-a"));
    cx.simulate_keystrokes("tab");
    assert_eq!(
        h.read_with(cx, |h, _| h.outer),
        1,
        "a key bound around the list reaches it"
    );
    set_rows(&h, vec![leaf("a"), leaf("b")], cx);
    cx.simulate_keystrokes("down");
    assert_eq!(selected(&h, cx).as_deref(), Some("b"));
}

fn click_at(cx: &mut VisualTestContext, at: gpui::Point<gpui::Pixels>, button: gpui::MouseButton) {
    cx.simulate_event(gpui::MouseDownEvent {
        position: at,
        button,
        modifiers: Modifiers::none(),
        click_count: 1,
        first_mouse: false,
    });
    cx.simulate_event(gpui::MouseUpEvent {
        position: at,
        button,
        modifiers: Modifiers::none(),
        click_count: 1,
    });
    cx.run_until_parked();
}

#[gpui::test]
fn a_right_click_selects_a_row_and_asks_for_its_menu_there(cx: &mut TestAppContext) {
    let (h, cx) = open(cx, vec![leaf("a"), leaf("b")]);
    let b = cx.update(|_, cx| Controls::get(cx, "row-b")).unwrap();
    click_at(cx, b.center(), gpui::MouseButton::Right);
    assert_eq!(selected(&h, cx).as_deref(), Some("b"));
    assert_eq!(
        events(&h, cx),
        [ListEvent::Menu {
            id: "b".into(),
            at: b.center()
        }]
    );
}

#[gpui::test]
fn a_row_s_buttons_and_keys_ask_for_its_menu_to_remove_it_and_to_rename_it(
    cx: &mut TestAppContext,
) {
    let (h, cx) = open(cx, vec![leaf("a"), leaf("b")]);
    assert!(drawn(cx, "row-a-menu") && drawn(cx, "row-a-remove"));
    let more = cx.update(|_, cx| Controls::get(cx, "row-b-menu")).unwrap();
    click_at(cx, more.center(), gpui::MouseButton::Left);
    assert!(matches!(&events(&h, cx)[..], [ListEvent::Menu { id, .. }] if id == "b"));
    let x = cx
        .update(|_, cx| Controls::get(cx, "row-a-remove"))
        .unwrap();
    click_at(cx, x.center(), gpui::MouseButton::Left);
    assert_eq!(events(&h, cx), [ListEvent::Remove("a".into())]);
    h.update_in(cx, |h, window, cx| {
        h.list.clone().update(cx, |l, cx| l.focus(window, cx))
    });
    cx.simulate_keystrokes("delete f2 shift-f10");
    let got = events(&h, cx);
    assert_eq!(
        got[..2],
        [ListEvent::Remove("a".into()), ListEvent::Rename("a".into())]
    );
    assert!(
        matches!(&got[2..], [ListEvent::Menu { id, .. }] if id == "a"),
        "{got:?}"
    );
}

#[gpui::test]
fn a_name_typed_in_place_is_given_on_enter_and_dropped_on_escape(cx: &mut TestAppContext) {
    let (h, cx) = open(cx, vec![leaf("a"), leaf("b")]);
    let edit = |h: &Entity<Harness>, cx: &mut VisualTestContext| {
        h.update_in(cx, |h, window, cx| {
            h.list
                .update(cx, |l, cx| l.edit("a".into(), "Old", window, cx))
        });
        cx.run_until_parked();
    };
    edit(&h, cx);
    assert_eq!(
        h.read_with(cx, |h, cx| h.list.read(cx).editing())
            .as_deref(),
        Some("a")
    );
    cx.simulate_input("New");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(
        events(&h, cx),
        [ListEvent::Renamed {
            id: "a".into(),
            to: "New".into()
        }]
    );
    assert_eq!(h.read_with(cx, |h, cx| h.list.read(cx).editing()), None);
    edit(&h, cx);
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(events(&h, cx), [], "Escape renames nothing");
    assert_eq!(h.read_with(cx, |h, cx| h.list.read(cx).editing()), None);
}

/// Whether row `name` was last drawn with the selection fill.
fn marked(cx: &mut VisualTestContext, name: &str) -> bool {
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    cx.update(|_, cx| {
        cx.global::<Controls>()
            .marks
            .iter()
            .any(|(n, _)| n.as_ref() == name)
    })
}

#[gpui::test]
fn the_selection_shows_only_while_the_list_has_the_keys(cx: &mut TestAppContext) {
    let (h, cx) = open(cx, vec![leaf("a"), leaf("b")]);
    assert!(marked(cx, "row-a"), "focused: the selected row is marked");
    cx.update(|window, cx| {
        let elsewhere = cx.focus_handle();
        window.focus(&elsewhere, cx);
    });
    assert!(!marked(cx, "row-a"), "the keys elsewhere: no row is");
    assert_eq!(
        selected(&h, cx).as_deref(),
        Some("a"),
        "and the list still knows which"
    );
}
