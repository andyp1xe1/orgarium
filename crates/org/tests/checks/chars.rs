use crate::emacs::script;
use org_model::AtomKind;
use org_syntax::heading_parts;
use org_syntax::spans::{Span, SpanKind, spans};
use testkit::emacs::{Emacs, ORG};

type Taken = fn(char) -> bool;

const PLACES: [(&str, Taken); 3] = [("tag", in_tag), ("label", in_label), ("drawer", in_drawer)];

fn in_drawer(c: char) -> bool {
    let doc = org_syntax::parse(&format!(":{c}:\nx\n:END:\n"));
    matches!(doc.blocks[0].kind, org_model::BlockKind::Drawer(_))
}

fn in_tag(c: char) -> bool {
    let line = format!("* T :a{c}b:");
    heading_parts(&line, 1, |_| false).tags.is_some()
}

fn in_label(c: char) -> bool {
    matches!(
        spans(&format!("[fn:{c}]"))[..],
        [Span {
            kind: SpanKind::Atom(AtomKind::FootnoteRef(_)),
            ..
        }]
    )
}

fn taken_by_org(line: &str) -> impl Iterator<Item = (char, bool)> {
    let fields: Vec<u32> = line
        .split(' ')
        .map(|f| u32::from_str_radix(f, 16).unwrap())
        .collect();
    let [start, end, taken] = fields[..] else {
        panic!("{line:?} is a run")
    };
    (start..=end).map(move |code| (char::from_u32(code).unwrap(), taken == 1))
}

#[test]
#[ignore = "compares with Org; make test-org"]
fn emacs_takes_the_characters_we_take_in_tags_footnote_labels_and_drawer_names() {
    let emacs = match Emacs::find() {
        Ok(e) => e,
        Err(why) => return testkit::skipped("characters of tags, labels and drawer names", &why),
    };
    let (_, theirs) = emacs.run(&script("chars.el"), &PLACES.map(|(name, _)| name));
    let mut wrong = Vec::new();
    for ((name, ours), theirs) in PLACES.into_iter().zip(theirs) {
        let chars: Vec<(char, bool)> = theirs.lines().flat_map(taken_by_org).collect();
        assert!(chars.len() > 100_000, "{} characters tried", chars.len());
        for (c, taken) in chars.into_iter().filter(|&(c, taken)| ours(c) != taken) {
            let who = if taken { "only Org" } else { "only we" };
            wrong.push(format!("{name} U+{:04X} {c:?}: {who} take it", c as u32));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} differ from Org {ORG}:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}
