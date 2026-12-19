use std::path::{Path, PathBuf};
use testkit::under;

const BANNED: [(&str, &str); 9] = [
    (
        "StatefulInteractiveElement",
        "gives elements on_click, tooltip and active styles",
    ),
    ("prelude::*", "brings in StatefulInteractiveElement"),
    ("cursor_pointer", "a pointer cursor on a hand-made control"),
    ("PointingHand", "a pointer cursor on a hand-made control"),
    (".on_mouse_down(", "a hand-made press handler"),
    (".on_mouse_up(", "a hand-made release handler"),
    (".on_any_mouse_down(", "a hand-made press handler"),
    (".on_mouse_down_out(", "a hand-made outside-press handler"),
    ("on_mouse_event", "raw mouse input"),
];

const ALLOWED: [(&str, &str); 3] = [
    ("page/src/element.rs", "on_mouse_event"),
    ("page/src/text/element.rs", "on_mouse_event"),
    ("app/src/shell/chrome.rs", ".on_mouse_down("),
];

fn offences(path: &str, src: &str) -> Vec<String> {
    let mut found = Vec::new();
    for (n, line) in src.lines().enumerate() {
        if line.trim_start().starts_with("//") {
            continue;
        }
        for (pattern, why) in BANNED {
            let allowed = ALLOWED.iter().any(|&(f, p)| f == path && p == pattern);
            if line.contains(pattern) && !allowed {
                found.push(format!("{path}:{}: `{pattern}`: {why}", n + 1));
            }
        }
    }
    found
}

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sources(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

#[test]
fn page_code_builds_no_clickable_element_of_its_own() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut files = Vec::new();
    sources(&under(&root, "page/src"), &mut files);
    sources(&under(&root, "app/src"), &mut files);
    assert!(files.len() > 10, "found the page's sources");
    let mut found = Vec::new();
    for file in files {
        let rel = file.strip_prefix(&root).unwrap().to_string_lossy();
        let rel = rel.replace('\\', "/");
        found.extend(offences(&rel, &std::fs::read_to_string(&file).unwrap()));
    }
    assert!(
        found.is_empty(),
        "use a kit component (ui_kit::Button, Segmented, Dropdown, menu::choice):\n{}",
        found.join("\n")
    );
}

#[test]
fn a_hand_made_button_is_caught() {
    let src = "use gpui::prelude::*;\n\
               div().id(\"x\").cursor_pointer().on_mouse_down(Left, f)\n\
               // cursor_pointer in a comment is fine\n";
    let found = offences("page/src/view.rs", src);
    assert_eq!(found.len(), 3, "{found:?}");
    assert!(found[0].starts_with("page/src/view.rs:1:"));
    let raw = "window.on_mouse_event(f)";
    assert!(offences("page/src/element.rs", raw).is_empty());
    assert_eq!(offences("page/src/view.rs", raw).len(), 1);
}
