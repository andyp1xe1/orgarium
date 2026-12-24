use note_page::style::{quote_fill, selection_over};
use note_page::theme::{HUES, Theme, with};
use ui_kit::look::contrast;

fn reads(theme: &Theme, name: &str, shown: [f32; 2]) {
    let mut grounds = vec![("paper", theme.paper), ("chip", theme.chip)];
    let quotes = [
        ("a quote", "the selection on a quote"),
        ("a quote in a quote", "the selection on a quote in a quote"),
    ];
    for (shade, (quote, selected)) in quotes.into_iter().enumerate() {
        let (fill, tint) = with(*theme, || {
            let fill = quote_fill(shade);
            (fill, selection_over(fill))
        });
        let (a, least) = (tint.a, shown[shade]);
        assert!(
            a >= least - 1e-4,
            "{name}: {selected} is {a:.2} opaque, not {least:.2}"
        );
        grounds.extend([(quote, fill), (selected, ui_kit::solid(tint, fill))]);
    }
    for (what, text) in [
        ("ink", theme.ink),
        ("muted", theme.muted),
        ("accent", theme.accent),
    ] {
        for (on, ground) in &grounds {
            let c = contrast(text, *ground);
            assert!(c >= 4.5, "{name}: {what} on {on} is {c:.2}:1");
        }
    }
    let ring = ui_kit::solid(theme.accent.opacity(0.8), theme.paper);
    let c = contrast(ring, theme.paper);
    assert!(c >= 3., "{name}: the ring is {c:.2}:1");
    let (fg, bg) = theme.chosen;
    assert!(contrast(fg, bg) >= 4.5, "{name}: a chosen option");
}

#[test]
fn every_notebook_s_theme_reads_as_the_warm_one_does() {
    reads(&Theme::warm(), "warm", [0.15, 0.06]);
    for (name, hue) in HUES {
        reads(&Theme::of_hue(hue), name, [0.22, 0.15]);
    }
}

#[test]
fn a_notebook_s_paper_and_accent_take_its_hue() {
    for (name, hue) in HUES {
        let t = Theme::of_hue(hue);
        assert_eq!(t.paper.h, hue, "{name}");
        assert_eq!(t.accent.h, hue, "{name}");
        assert!(t.paper.l > 0.97, "{name}: the paper stays light");
    }
}

fn apart(a: f32, b: f32) -> f32 {
    let d = (a - b).rem_euclid(1.);
    d.min(1. - d)
}

#[test]
fn each_theme_gives_what_chips_mean_its_own_shades_which_stay_apart_and_read() {
    let warm = Theme::warm();
    assert_eq!(
        (warm.todo, warm.open, warm.done),
        (0.02, 0.11, 0.36),
        "the warm theme keeps its red, amber, and green"
    );
    for (name, hue) in HUES {
        let t = Theme::of_hue(hue);
        assert!(
            apart(t.todo, t.done) >= 0.2,
            "{name}: TODO and DONE stay apart"
        );
        assert!(
            apart(t.open, t.done) >= 0.15,
            "{name}: open and DONE stay apart"
        );
        assert!(
            apart(t.todo, t.open) >= 0.045,
            "{name}: TODO and other open states stay apart"
        );
        assert!(
            apart(t.today, t.overdue) >= 0.045,
            "{name}: today and overdue stay apart"
        );
        for (what, warm, now) in [
            ("TODO", 0.02, t.todo),
            ("open", 0.11, t.open),
            ("DONE", 0.36, t.done),
        ] {
            assert!(
                apart(warm, now) <= 15. / 360. + 1e-4,
                "{name}: {what} moves 15° at most"
            );
        }
        let [a, b, c] = t.priority;
        assert!(
            apart(a, b) > 0.04 && apart(b, c) > 0.04,
            "{name}: priorities stay apart"
        );
        assert!(
            apart(t.todo, hue) <= apart(0.02, hue),
            "{name}: TODO leans toward the notebook's hue"
        );
        for meaning in [t.todo, t.open, t.done, a, b, c, t.overdue, t.today] {
            let (fg, bg) = t.tone.of(meaning);
            let c = contrast(fg, bg);
            assert!(c >= 4.5, "{name}: a chip of hue {meaning:.2} is {c:.2}:1");
        }
        for (what, text) in [("warn", t.warn), ("error", t.error)] {
            let c = contrast(text, t.paper);
            assert!(c >= 4.5, "{name}: {what} on the paper is {c:.2}:1");
        }
    }
}
