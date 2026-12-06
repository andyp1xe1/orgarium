//! The window state kept between launches.
use super::ui_state::{UiState, get, load_for_test, parse, render, update};

#[test]
fn the_file_reads_back_what_it_wrote_and_skips_lines_it_does_not_know() {
    let state = UiState {
        pinned: true,
        width: 312.,
    };
    assert_eq!(parse(&render(&state)), state);
    let odd = parse("drawer = sideways\ndrawer-width = wide\ncolour = red\n");
    assert_eq!(odd, UiState::default());
}

#[test]
fn a_change_is_written_to_the_file_and_read_at_the_next_launch() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("state/ui");
    let app = super::tests::app();
    app.update(|cx| load_for_test(file.clone(), cx));
    assert_eq!(app.update(|cx| get(cx)), UiState::default(), "no file yet");
    app.update(|cx| update(|s| (s.pinned, s.width) = (true, 300.), cx));
    app.run_until_parked();
    let next = super::tests::app();
    next.update(|cx| load_for_test(file, cx));
    assert_eq!(
        next.update(|cx| get(cx)),
        UiState {
            pinned: true,
            width: 300.
        }
    );
}
