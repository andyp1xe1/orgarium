use super::shown::{folder, modified, notebook};
use chrono::{Local, TimeZone};
use std::collections::HashMap;
use std::path::{MAIN_SEPARATOR as SEP, Path, PathBuf};
use std::time::SystemTime;
use testkit::{as_written, under};

fn at(y: i32, m: u32, d: u32, h: u32, min: u32) -> chrono::DateTime<Local> {
    Local.with_ymd_and_hms(y, m, d, h, min, 0).unwrap()
}

fn time(t: chrono::DateTime<Local>) -> SystemTime {
    t.into()
}

#[test]
fn a_time_is_as_short_as_it_can_be_next_to_now() {
    let now = at(2026, 12, 5, 18, 0);
    assert_eq!(modified(time(at(2026, 12, 5, 14, 2)), now), "14:02");
    assert_eq!(modified(time(at(2026, 12, 4, 23, 59)), now), "Yesterday");
    assert_eq!(modified(time(at(2026, 12, 3, 9, 0)), now), "3 Dec");
    assert_eq!(modified(time(at(2025, 12, 3, 9, 0)), now), "3 Dec 2025");
    assert_eq!(
        modified(time(at(2026, 12, 6, 9, 0)), now),
        "09:00",
        "a clock ahead reads as today"
    );
}

#[test]
fn a_folder_under_home_starts_with_a_tilde() {
    let home = Path::new("/home/me");
    assert_eq!(
        folder(&home.join("notes").join("work"), Some(home)),
        format!("~{SEP}notes{SEP}work")
    );
    assert_eq!(
        folder(&as_written(home, "notes/work"), Some(home)),
        format!("~{SEP}notes{SEP}work")
    );
    assert_eq!(folder(home, Some(home)), "~");
    assert_eq!(folder(Path::new("/srv/notes"), Some(home)), "/srv/notes");
    assert_eq!(folder(Path::new("/srv/notes"), None), "/srv/notes");
}

#[test]
fn a_notebook_is_named_by_the_config_else_by_its_folder_and_home_is_home() {
    let home = PathBuf::from("/home/me");
    let names = HashMap::from([(home.join("work"), "Work notes".to_owned())]);
    assert_eq!(
        notebook(&home.join("work"), &names, Some(&home)),
        "Work notes"
    );
    assert_eq!(
        notebook(&under(&home, "src/orgarium/docs"), &names, Some(&home)),
        "docs"
    );
    assert_eq!(notebook(&home, &names, Some(&home)), "Home");
}
