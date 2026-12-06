use chrono::{NaiveDate, NaiveTime, Weekday};
use gpui::{Bounds, point, px, size};
use ui_kit::calendar::{
    CalendarEvent as Cal, CalendarState, CalendarView, DOT, Nav, ROW, WIDTH, band_bars, cap,
    cell_at, weeks,
};
use ui_kit::clock::{ClockEvent, ClockPick, ClockState, Mode, dial_value};

fn d(y: i32, m: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, day).unwrap()
}

fn hm(h: u32, m: u32) -> NaiveTime {
    NaiveTime::from_hms_opt(h, m, 0).unwrap()
}

#[test]
fn weeks_start_on_the_chosen_day_and_cover_the_month() {
    let nov = weeks(d(2026, 11, 1), Weekday::Mon);
    assert_eq!(nov[0][0], d(2026, 10, 26));
    assert_eq!(nov.last().unwrap()[6], d(2026, 12, 6));
    let sun = weeks(d(2026, 11, 1), Weekday::Sun);
    assert_eq!(sun[0][0], d(2026, 11, 1));
    // March 2026 starts on a Sunday: six weeks from Monday, five from
    // Sunday.
    assert_eq!(weeks(d(2026, 3, 1), Weekday::Mon).len(), 6);
    assert_eq!(weeks(d(2026, 3, 1), Weekday::Sun).len(), 5);
}

#[test]
fn arrows_move_the_cursor_across_months_and_enter_gives_its_day() {
    let mut c = CalendarState::new(d(2026, 11, 26));
    c.show(d(2026, 11, 30));
    let key = |c: &mut CalendarState, nav| c.apply(&Cal::Key(nav, false));
    key(&mut c, Nav::Right);
    assert_eq!((c.cursor(), c.month()), (d(2026, 12, 1), 12));
    key(&mut c, Nav::Up);
    assert_eq!((c.cursor(), c.month()), (d(2026, 11, 24), 11));
    key(&mut c, Nav::Home);
    assert_eq!(c.cursor(), d(2026, 11, 23), "Monday");
    key(&mut c, Nav::End);
    assert_eq!(c.cursor(), d(2026, 11, 29), "Sunday");
    key(&mut c, Nav::PageDown);
    assert_eq!(c.cursor(), d(2026, 12, 29));
    assert_eq!(key(&mut c, Nav::Pick), Some(d(2026, 12, 29)));
}

#[test]
fn month_and_year_views_return_to_days() {
    let mut c = CalendarState::new(d(2026, 11, 26));
    c.apply(&Cal::View(CalendarView::Year));
    c.apply(&Cal::Key(Nav::Down, false));
    c.apply(&Cal::Key(Nav::Pick, false));
    assert_eq!((c.view(), c.year()), (CalendarView::Month, 2031));
    c.apply(&Cal::Key(Nav::Home, false));
    assert_eq!(
        c.apply(&Cal::Key(Nav::Pick, false)),
        None,
        "a month is no day"
    );
    assert_eq!(
        (c.view(), c.year(), c.month()),
        (CalendarView::Day, 2031, 1)
    );
}

#[test]
fn the_pointer_and_the_keys_share_the_hover() {
    let mut c = CalendarState::new(d(2026, 11, 26));
    c.apply(&Cal::Hover(Some(d(2026, 11, 27))));
    assert_eq!(c.hovered(), Some(d(2026, 11, 27)));
    c.apply(&Cal::Drag(d(2026, 11, 28)));
    assert_eq!(c.hovered(), Some(d(2026, 11, 28)));
    c.apply(&Cal::Key(Nav::Right, false));
    assert_eq!(c.hovered(), None, "the keyboard takes over");
    c.apply(&Cal::Hover(None));
    assert_eq!(c.hovered(), None);
}

#[test]
fn the_band_is_one_bar_a_week_round_at_its_ends_and_flat_where_it_wraps() {
    let shown = weeks(d(2026, 11, 1), Weekday::Mon);
    let grid = Bounds::new(
        point(px(13.5), px(40.25)),
        size(px(WIDTH), px(ROW * shown.len() as f32)),
    );
    let cell = WIDTH / 7.;
    let left = f32::from(grid.left());
    let x = |col: f32| left + cell * (col + 0.5);
    // Fri 20 in column 4 (from Monday) to Tue 24 in column 1.
    let bars = band_bars(grid, &shown, Some((d(2026, 11, 20), d(2026, 11, 24))));
    let got: Vec<(f32, f32, bool, bool)> = bars
        .iter()
        .map(|b| {
            let (l, r) = (f32::from(b.bounds.left()), f32::from(b.bounds.right()));
            (l, r, b.round_left, b.round_right)
        })
        .collect();
    let want = [
        (x(4.) - DOT / 2., left + WIDTH, true, false),
        (left, x(1.) + DOT / 2., false, true),
    ];
    assert_eq!(got.len(), 2, "{bars:?}");
    for (g, w) in got.iter().zip(want) {
        let near = (g.0 - w.0).abs() < 0.01 && (g.1 - w.1).abs() < 0.01;
        assert!(near && (g.2, g.3) == (w.2, w.3), "{got:?}");
    }
    assert!(bars.iter().all(|b| b.bounds.size.height == px(DOT)));
    // One day is no band; it shows as a picked circle alone.
    let one = Some((d(2026, 11, 22), d(2026, 11, 22)));
    assert!(band_bars(grid, &shown, one).is_empty());
    assert_eq!(cap(d(2026, 11, 22), one), (true, true));
}

#[test]
fn every_pixel_of_the_grid_is_on_a_day_and_days_follow_in_order() {
    let rows = 6;
    let grid = Bounds::new(
        point(px(13.5), px(40.25)),
        size(px(WIDTH), px(ROW * rows as f32)),
    );
    for row in 0..rows {
        // Along the middle, the top and the bottom pixel row of each week.
        for y in [0.5, ROW / 2., ROW - 0.5] {
            let y = grid.top() + px(row as f32 * ROW + y);
            let mut last = 0;
            for x in 0..WIDTH as usize * 4 {
                let p = point(grid.left() + px(x as f32 / 4.), y);
                let (r, col) =
                    cell_at(grid, rows, p).unwrap_or_else(|| panic!("{p:?} is on no day"));
                assert_eq!(r, row, "{p:?}");
                assert!(col == last || col == last + 1, "{p:?}: {last} then {col}");
                last = col;
            }
            assert_eq!(last, 6, "the row reaches Sunday");
        }
    }
    // Down a column, each pixel is on a day of that column.
    let x = grid.left() + px(WIDTH / 14.);
    for y in 0..(ROW * rows as f32) as usize {
        let p = point(x, grid.top() + px(y as f32 + 0.5));
        assert_eq!(cell_at(grid, rows, p).map(|c| c.1), Some(0), "{p:?}");
    }
    let outside = [
        point(grid.left() - px(0.5), grid.top() + px(4.)),
        point(grid.right(), grid.top() + px(4.)),
        point(grid.left() + px(4.), grid.bottom()),
    ];
    for p in outside {
        assert_eq!(cell_at(grid, rows, p), None, "{p:?}");
    }
}

#[test]
fn a_day_covers_half_the_gap_to_each_neighbour() {
    let grid = Bounds::new(point(px(0.), px(0.)), size(px(WIDTH), px(ROW * 5.)));
    let w = WIDTH / 7.;
    for col in 0..7 {
        let centre = w * (col as f32 + 0.5);
        // Just inside either edge of the cell, the day is still this one.
        for x in [centre - w / 2. + 0.01, centre + w / 2. - 0.01] {
            let p = point(px(x), px(ROW * 2.5));
            assert_eq!(cell_at(grid, 5, p), Some((2, col)), "x = {x}");
        }
    }
}

#[test]
fn the_clock_reads_digits_and_steps() {
    let mut c = ClockState::new(hm(9, 0));
    let feed = |c: &mut ClockState, e| {
        if let Some(ClockPick::Changed(t)) = c.apply(&e) {
            c.show(t);
        }
    };
    for k in [1, 4, 3, 5] {
        feed(&mut c, ClockEvent::Digit(k));
    }
    assert_eq!(c.time(), hm(14, 35));
    assert_eq!(c.mode(), Mode::Minute);
    feed(&mut c, ClockEvent::Step(-36));
    assert_eq!(c.time(), hm(14, 59), "wraps");
    feed(&mut c, ClockEvent::Mode(Mode::Hour));
    feed(&mut c, ClockEvent::Digit(7));
    assert_eq!(c.time(), hm(7, 59));
    assert_eq!(c.mode(), Mode::Minute, "a digit above 2 is a whole hour");
}

#[test]
fn the_clock_proposes_and_its_owner_decides() {
    let mut c = ClockState::new(hm(9, 0));
    assert_eq!(c.apply(&ClockEvent::Enter), None, "the hour moves on");
    assert_eq!(c.mode(), Mode::Minute);
    assert_eq!(
        c.apply(&ClockEvent::Step(5)),
        Some(ClockPick::Changed(hm(9, 5)))
    );
    assert_eq!(c.time(), hm(9, 0), "shown only when the owner takes it");
    assert_eq!(c.apply(&ClockEvent::Enter), Some(ClockPick::Done(hm(9, 0))));
    c.suggest(hm(10, 0));
    assert!(!c.is_chosen());
    c.set_mode(Mode::Hour);
    assert_eq!(
        c.apply(&ClockEvent::Drag(3)),
        None,
        "no drag before a press"
    );
    assert_eq!(
        c.apply(&ClockEvent::Press(3)),
        Some(ClockPick::Changed(hm(3, 0)))
    );
    assert_eq!(c.apply(&ClockEvent::Release), None);
    assert_eq!(c.mode(), Mode::Minute, "an hour let go moves on");
}

#[test]
fn the_dial_reads_hours_on_two_rings_and_minutes_round_it() {
    assert_eq!(dial_value(0., -92., Mode::Hour), 12);
    assert_eq!(dial_value(92., 0., Mode::Hour), 3);
    assert_eq!(dial_value(0., -62., Mode::Hour), 0);
    assert_eq!(dial_value(-62., 0., Mode::Hour), 21);
    assert_eq!(dial_value(0., 92., Mode::Minute), 30);
    assert_eq!(dial_value(-92., 0., Mode::Minute), 45);
}

#[test]
fn turned_text_runs_down_as_long_as_its_letters_and_is_cut_short_to_its_room() {
    use ui_kit::sideways::{Reading, turn};
    let font: &[u8] = include_bytes!("../../page/fonts/NotoSans-Medium.ttf");
    let turn = |text: &str, room: f32| turn(font, text, 11., room, Reading::Down);
    let work = turn("work", 200.).unwrap();
    let workbook = turn("workbook", 200.).unwrap();
    let up = ui_kit::sideways::turn(font, "work", 11., 200., Reading::Up).unwrap();
    assert_eq!(
        (up.width, up.height),
        (work.width, work.height),
        "read up, the same size"
    );
    assert_ne!(up.svg, work.svg, "but drawn the other way");
    assert!(work.height > work.width, "taller than wide: {work:?}");
    assert!(
        (workbook.width - work.width).abs() < 0.01,
        "one line wide, whatever its length"
    );
    assert!(workbook.height > work.height * 1.5);
    let cut = turn("a very long notebook name", 60.).unwrap();
    assert!(cut.height <= 60., "{}", cut.height);
    assert!(std::str::from_utf8(&cut.svg).unwrap().starts_with("<svg"));
    assert_eq!(turn("", 60.), None);
    let bad = ui_kit::sideways::turn(b"not a font", "work", 11., 60., Reading::Down);
    assert_eq!(bad, None);
}
