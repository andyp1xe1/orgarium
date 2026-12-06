//! A notebook's colour: one of 12 by name, else one picked from its folder's name by a fixed hash.
use note_page::chips::{NOTEBOOK_COLORS, fnv1a, notebook};

#[test]
fn fnv1a_is_the_standard_32_bit_hash() {
    assert_eq!(fnv1a(""), 0x811c_9dc5);
    assert_eq!(fnv1a("a"), 0xe40c_292c);
    assert_eq!(fnv1a("foobar"), 0xbf9c_f968);
}

#[test]
fn a_named_colour_is_taken_in_any_case_and_any_other_name_is_refused() {
    let named = notebook(Some("Teal"), "work");
    assert_eq!(named, notebook(Some("teal"), "anything"));
    assert_ne!(named, notebook(Some("pink"), "work"));
    assert_eq!(notebook(Some("mauve"), "work"), None);
}

#[test]
fn without_a_name_the_folder_picks_the_same_colour_every_time_among_the_12() {
    assert_eq!(notebook(None, "work"), notebook(None, "work"));
    assert_eq!(notebook(None, "work"), notebook(Some("red"), ""));
    assert_eq!(notebook(None, "notes"), notebook(Some("violet"), ""));
    let all: std::collections::HashSet<String> = (0..200)
        .filter_map(|i| notebook(None, &format!("folder-{i}")))
        .map(|c| format!("{:?}", c.1))
        .collect();
    assert_eq!(all.len(), NOTEBOOK_COLORS.len(), "every colour is reached");
}
