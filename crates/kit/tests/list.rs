mod list_support;
mod support;
use list_support::*;

#[gpui::test]
fn no_row_starts_selected_down_starts_at_the_first_and_enter_opens_another(
    cx: &mut TestAppContext,
) {
    let (h, cx) = open(cx, vec![leaf("a"), leaf("b"), leaf("c")]);
    assert_eq!(selected(&h, cx), None);
    cx.simulate_keystrokes("down");
    assert_eq!(
        selected(&h, cx).as_deref(),
        Some("a"),
        "Down starts at the first"
    );
    cx.simulate_keystrokes("down down up");
    assert_eq!(selected(&h, cx).as_deref(), Some("b"));
    cx.simulate_keystrokes("enter");
    assert_eq!(events(&h, cx), [ListEvent::Open("b".into())]);
}

#[gpui::test]
fn up_with_no_row_selected_starts_at_the_last(cx: &mut TestAppContext) {
    let (h, cx) = open(cx, vec![leaf("a"), leaf("b"), leaf("c")]);
    cx.simulate_keystrokes("up");
    assert_eq!(selected(&h, cx).as_deref(), Some("c"));
}

#[gpui::test]
fn a_folder_opens_by_enter_or_right_and_closes_by_left(cx: &mut TestAppContext) {
    let (h, cx) = open(cx, vec![folder("f", vec![leaf("f/a")]), leaf("b")]);
    assert!(!drawn(cx, "row-f/a"));
    cx.simulate_keystrokes("down enter");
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
fn new_rows_keep_the_selection_and_the_open_folders_or_select_none(cx: &mut TestAppContext) {
    let rows = || {
        vec![
            leaf("a"),
            folder("f", vec![leaf("f/x"), leaf("f/y")]),
            leaf("c"),
        ]
    };
    let (h, cx) = open(cx, rows());
    cx.simulate_keystrokes("down down right down down");
    assert_eq!(selected(&h, cx).as_deref(), Some("f/y"));
    set_rows(&h, rows().into_iter().skip(1).collect(), cx);
    assert_eq!(selected(&h, cx).as_deref(), Some("f/y"), "kept by its id");
    assert!(drawn(cx, "row-f/x"), "and the folder stays open");
    set_rows(&h, vec![leaf("c"), leaf("d")], cx);
    assert_eq!(selected(&h, cx), None, "none, once it is gone");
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
    cx.simulate_keystrokes("down down");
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
fn a_right_click_selects_a_row_and_asks_for_its_menu_and_below_the_rows_for_the_place_s(
    cx: &mut TestAppContext,
) {
    let (h, cx) = open(cx, vec![leaf("a"), leaf("b")]);
    let b = cx.update(|_, cx| Controls::get(cx, "row-b")).unwrap();
    click_at(cx, b.center(), gpui::MouseButton::Right);
    assert_eq!(selected(&h, cx).as_deref(), Some("b"));
    assert_eq!(
        events(&h, cx),
        [ListEvent::Menu {
            id: Some("b".into()),
            at: b.center()
        }]
    );
    let below = point(b.center().x, b.bottom() + px(40.));
    click_at(cx, below, gpui::MouseButton::Right);
    assert_eq!(selected(&h, cx), None, "below the rows, no row");
    assert_eq!(
        events(&h, cx),
        [ListEvent::Menu {
            id: None,
            at: below
        }],
        "the menu of the place the list stands for"
    );
}

#[gpui::test]
fn a_row_s_buttons_and_keys_ask_for_its_menu_to_remove_rename_cut_copy_and_paste_it(
    cx: &mut TestAppContext,
) {
    let (h, cx) = open(cx, vec![leaf("a"), leaf("b")]);
    assert!(drawn(cx, "row-a-menu") && drawn(cx, "row-a-remove"));
    let more = cx.update(|_, cx| Controls::get(cx, "row-b-menu")).unwrap();
    click_at(cx, more.center(), gpui::MouseButton::Left);
    assert!(matches!(&events(&h, cx)[..], [ListEvent::Menu { id: Some(id), .. }] if id == "b"));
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
        matches!(&got[2..], [ListEvent::Menu { id: Some(id), .. }] if id == "a"),
        "{got:?}"
    );
    cx.simulate_keystrokes("secondary-x secondary-c secondary-v");
    assert_eq!(
        events(&h, cx),
        [
            ListEvent::Cut("a".into()),
            ListEvent::Copy("a".into()),
            ListEvent::Paste(Some("a".into()))
        ]
    );
}

#[gpui::test]
fn a_cut_row_is_greyed_a_cut_folder_closes_and_escape_asks_to_let_it_go(cx: &mut TestAppContext) {
    let (h, cx) = open(cx, vec![folder("f", vec![leaf("c")]), leaf("a")]);
    cx.update(|_, cx| cx.bind_keys([gpui::KeyBinding::new("escape", Outer, Some("Outer"))]));
    let list = h.read_with(cx, |h, _| h.list.clone());
    let shown = |cx: &mut VisualTestContext| {
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        let c = cx.update(|_, cx| cx.global::<Controls>().shown.clone());
        c.iter()
            .filter(|n| n.starts_with("cut-"))
            .map(|n| n.to_string())
            .collect::<Vec<_>>()
    };
    for (id, closes) in [("f", true), ("a", false)] {
        cx.update(|_, cx| list.update(cx, |l, cx| l.select(&"f".into(), cx)));
        cx.simulate_keystrokes("right");
        assert!(drawn(cx, "row-c"));
        cx.update(|_, cx| list.update(cx, |l, cx| l.select(&"c".into(), cx)));
        cx.update(|_, cx| list.update(cx, |l, cx| l.set_cut(Some(id.into()), cx)));
        assert_eq!(shown(cx), [format!("cut-{id}")], "{id} is greyed");
        assert_eq!(drawn(cx, "row-c"), !closes, "{id}");
        let picked = if closes { "f" } else { "c" };
        assert_eq!(selected(&h, cx).as_deref(), Some(picked), "{id}");
        events(&h, cx);
        cx.simulate_keystrokes("escape");
        assert_eq!(events(&h, cx), [ListEvent::Uncut], "{id}");
        assert_eq!(
            shown(cx),
            [format!("cut-{id}")],
            "the owner lets it go, not the list"
        );
        cx.update(|_, cx| list.update(cx, |l, cx| l.set_cut(None, cx)));
        assert_eq!(shown(cx), Vec::<String>::new());
        cx.simulate_keystrokes("escape");
        assert_eq!(events(&h, cx), [], "nothing cut: {id}");
    }
    assert_eq!(
        h.read_with(cx, |h, _| h.outer),
        2,
        "Escape goes on when nothing is cut"
    );
}

#[gpui::test]
fn a_name_typed_in_place_is_given_on_enter_kept_until_answered_and_dropped_on_escape(
    cx: &mut TestAppContext,
) {
    let (h, cx) = open(cx, vec![leaf("a"), leaf("b")]);
    let edit = |h: &Entity<Harness>, cx: &mut VisualTestContext| {
        h.update_in(cx, |h, window, cx| {
            h.list.update(cx, |l, cx| {
                l.edit(
                    "a".into(),
                    "Old",
                    ui_kit::Hint::new("Name", "rename", "keep"),
                    std::rc::Rc::new(|_, _| Ok(())),
                    window,
                    cx,
                )
            })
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
    let editing = |h: &Entity<Harness>, cx: &mut VisualTestContext| {
        h.read_with(cx, |h, cx| h.list.read(cx).editing())
    };
    assert_eq!(editing(&h, cx).as_deref(), Some("a"), "until answered");
    let waiting = |h: &Entity<Harness>, cx: &mut VisualTestContext| {
        h.read_with(cx, |h, cx| h.list.read(cx).waiting(cx))
    };
    assert!(waiting(&h, cx));
    for button in ["row-b", "row-b-menu", "row-b-remove"] {
        let at = cx.update(|_, cx| Controls::get(cx, button)).unwrap();
        let key = match button {
            "row-b" => gpui::MouseButton::Right,
            _ => gpui::MouseButton::Left,
        };
        click_at(cx, at.center(), key);
        assert_eq!(events(&h, cx), [], "{button}: nothing while it waits");
    }
    let answer = |h: &Entity<Harness>, id: &str, to, cx: &mut VisualTestContext| {
        h.update_in(cx, |h, window, cx| {
            h.list.update(cx, |l, cx| l.answer(id, to, window, cx))
        })
    };
    assert!(!answer(&h, "b", Ok(()), cx), "only the one named");
    assert!(answer(&h, "a", Err("New is there already".into()), cx));
    assert_eq!(editing(&h, cx).as_deref(), Some("a"), "a refusal keeps it");
    assert!(!waiting(&h, cx), "and it waits no more");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(events(&h, cx).len(), 1, "named again");
    assert!(answer(&h, "a", Ok(()), cx));
    assert_eq!(editing(&h, cx), None);
    edit(&h, cx);
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(
        events(&h, cx),
        [ListEvent::EditCancelled],
        "Escape cancels without renaming"
    );
    assert_eq!(h.read_with(cx, |h, cx| h.list.read(cx).editing()), None);
}

fn marked(cx: &mut VisualTestContext, name: &str) -> bool {
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    marked_now(cx, name)
}

fn marked_now(cx: &mut VisualTestContext, name: &str) -> bool {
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
    assert!(!marked(cx, "row-a"), "none selected, none marked");
    cx.simulate_keystrokes("down");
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

#[gpui::test]
fn a_row_selected_to_name_it_is_marked_in_the_first_frame_that_draws_its_field(
    cx: &mut TestAppContext,
) {
    let (h, cx) = open(cx, vec![leaf("a"), leaf("b")]);
    cx.update(|window, cx| {
        let elsewhere = cx.focus_handle();
        window.focus(&elsewhere, cx);
    });
    assert!(!marked(cx, "row-b"));
    h.update_in(cx, |h, window, cx| {
        h.list.update(cx, |l, cx| {
            l.select(&"b".into(), cx);
            l.edit(
                "b".into(),
                "",
                ui_kit::Hint::new("Name", "rename", "keep"),
                std::rc::Rc::new(|_, _| Ok(())),
                window,
                cx,
            );
        })
    });
    cx.run_until_parked();
    assert!(
        marked_now(cx, "row-b"),
        "not a frame later, which may wait for the caret to blink"
    );
}

#[gpui::test]
fn an_empty_folder_expands_on_click_enter_and_arrows_without_emitting_open(
    cx: &mut TestAppContext,
) {
    let empty = Row {
        id: "folder:empty".into(),
        cells: vec!["empty".into()],
        icon: Some(ui_kit::Icon::Folder),
        folder: true,
        ..Row::default()
    };
    let (h, cx) = open(cx, vec![empty, leaf("a")]);
    let expanded = |cx: &mut VisualTestContext| {
        h.read_with(cx, |h, cx| h.list.read(cx).is_expanded("folder:empty"))
    };
    assert!(!expanded(cx));
    let pos = cx
        .update(|_, cx| Controls::get(cx, "row-folder:empty"))
        .unwrap();
    cx.simulate_click(pos.center(), Modifiers::none());
    cx.run_until_parked();
    assert_eq!(selected(&h, cx).as_deref(), Some("folder:empty"));
    assert!(expanded(cx), "clicking an empty folder expands it");
    assert_eq!(events(&h, cx), [], "and does not emit Open");
    cx.simulate_keystrokes("left");
    assert!(!expanded(cx), "Left collapses an empty folder");
    cx.simulate_keystrokes("right");
    assert!(expanded(cx), "Right expands an empty folder");
    cx.simulate_keystrokes("enter");
    assert!(!expanded(cx), "Enter toggles an empty folder");
    assert_eq!(events(&h, cx), []);
    h.update(cx, |h, cx| {
        h.list.update(cx, |l, cx| {
            l.set_rows(
                &[Row {
                    id: "folder:empty".into(),
                    cells: vec!["empty".into()],
                    folder: true,
                    ..Row::default()
                }],
                cx,
            );
        });
    });
    cx.simulate_keystrokes("right");
    assert!(expanded(cx));
    h.update(cx, |h, cx| {
        h.list.update(cx, |l, _| {
            l.remap_expanded("folder:empty", "folder:renamed")
        });
    });
    assert!(h.read_with(cx, |h, cx| h.list.read(cx).is_expanded("folder:renamed")));
    assert!(!expanded(cx));
}

#[gpui::test]
fn a_name_typed_in_place_still_takes_the_keys_once_its_row_scrolls_out_of_view(
    cx: &mut TestAppContext,
) {
    let rows: Vec<Row> = (0..100).map(|i| leaf(&i.to_string())).collect();
    let (h, cx) = open(cx, rows);
    let edit = |h: &Entity<Harness>, cx: &mut VisualTestContext| {
        h.update_in(cx, |h, window, cx| {
            h.list.update(cx, |l, cx| {
                l.edit(
                    "0".into(),
                    "Old",
                    ui_kit::Hint::new("Name", "rename", "keep"),
                    std::rc::Rc::new(|_, _| Ok(())),
                    window,
                    cx,
                )
            })
        });
        cx.run_until_parked();
    };
    let scroll = |by: f32, cx: &mut VisualTestContext| {
        cx.simulate_event(gpui::ScrollWheelEvent {
            position: point(px(250.), px(150.)),
            delta: gpui::ScrollDelta::Pixels(point(px(0.), px(by))),
            modifiers: Modifiers::none(),
            touch_phase: gpui::TouchPhase::Moved,
        });
        cx.run_until_parked();
    };
    let quads = |cx: &mut VisualTestContext| {
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        cx.update(|window, _| format!("{:?}", window.painted_quads()))
    };
    edit(&h, cx);
    assert!(drawn(cx, "row-0"));
    scroll(-2000., cx);
    assert!(!drawn(cx, "row-0"), "the edited row is out of view");
    cx.simulate_input("New");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(
        events(&h, cx),
        [ListEvent::Renamed {
            id: "0".into(),
            to: "New".into()
        }],
        "typing and Enter reach the field out of view"
    );
    h.update_in(cx, |h, window, cx| {
        h.list.update(cx, |l, cx| l.answer("0", Ok(()), window, cx))
    });
    scroll(2000., cx);
    edit(&h, cx);
    scroll(-2000., cx);
    assert!(!drawn(cx, "row-0"));
    let editing = quads(cx);
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(
        events(&h, cx),
        [ListEvent::EditCancelled],
        "Escape reaches it"
    );
    assert_eq!(h.read_with(cx, |h, cx| h.list.read(cx).editing()), None);
    assert_eq!(editing, quads(cx), "the field out of view paints nothing");
}
