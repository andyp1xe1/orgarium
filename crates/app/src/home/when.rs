//! When a note last changed, in words.
use chrono::{DateTime, Datelike, Local};

/// When `then` was, seen from `now`: "Just now", "12 min ago", "3 h ago", "Yesterday", a weekday within the week,
/// else the day and month, with the year when it is not this one.
pub fn ago(then: DateTime<Local>, now: DateTime<Local>) -> String {
    let secs = (now - then).num_seconds().max(0);
    let days = (now.date_naive() - then.date_naive()).num_days();
    match (secs, days) {
        (0..60, _) => "Just now".into(),
        (60..3600, _) => format!("{} min ago", secs / 60),
        (_, ..=0) => format!("{} h ago", secs / 3600),
        (_, 1) => "Yesterday".into(),
        (_, 2..7) => then.format("%A").to_string(),
        _ if then.year() == now.year() => then.format("%-d %b").to_string(),
        _ => then.format("%-d %b %Y").to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::ago;
    use chrono::{DateTime, Duration, Local, TimeZone};

    fn at(y: i32, m: u32, d: u32, h: u32, min: u32) -> DateTime<Local> {
        Local.with_ymd_and_hms(y, m, d, h, min, 0).unwrap()
    }

    #[test]
    fn ago_reads_like_a_person_would_say_it() {
        let now = at(2026, 12, 4, 15, 30);
        let cases = [
            (now, "Just now"),
            (now + Duration::minutes(5), "Just now"),
            (now - Duration::minutes(12), "12 min ago"),
            (at(2026, 12, 4, 9, 0), "6 h ago"),
            (at(2026, 12, 3, 23, 50), "Yesterday"),
            (at(2026, 12, 1, 10, 0), "Tuesday"),
            (at(2026, 7, 3, 10, 0), "3 Jul"),
            (at(2025, 7, 3, 10, 0), "3 Jul 2025"),
        ];
        for (then, want) in cases {
            assert_eq!(ago(then, now), want, "{then}");
        }
    }
}
