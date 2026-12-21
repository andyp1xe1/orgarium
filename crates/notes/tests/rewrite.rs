use notebook::{
    LinkTarget, apply_edits, explicit_title, file_target, parse_link, remap_path,
    rewrite_links_edits, sanitize_filename, set_title_edits, stem_matches_title, title,
};
use std::path::{Path, PathBuf};
use testkit::under;
use testkit::{Rng, cases};

#[test]
fn a_title_comes_from_the_title_lines_or_the_file_stem() {
    let cases = [
        ("* Just a heading\nBody.\n", None, "notes"),
        (
            "#+TITLE: Real title\n* Heading\n",
            Some("Real title"),
            "Real title",
        ),
        (
            "#+title: A\n#+author: x\n#+title: B\n* H\n#+title: C\n",
            Some("A B C"),
            "A B C",
        ),
    ];
    for (src, explicit, shown) in cases {
        let doc = org_syntax::parse(src);
        assert_eq!(explicit_title(&doc).as_deref(), explicit, "{src:?}");
        assert_eq!(title(&doc, Path::new("/n/notes.org")), shown, "{src:?}");
    }
}

#[test]
fn set_title_edits_rewrite_or_insert_the_title_line() {
    let cases = [
        (
            ":PROPERTIES:\n:ID: 1\n:END:\n#+TITLE: Old\n#+author: Ada\n#+title: Extra\n* H\n",
            ":PROPERTIES:\n:ID: 1\n:END:\n#+TITLE: New\n#+author: Ada\n* H\n",
        ),
        (
            ":PROPERTIES:\n:ID: 1\n:END:\n* H\n",
            ":PROPERTIES:\n:ID: 1\n:END:\n#+title: New\n* H\n",
        ),
        ("* H\n", "#+title: New\n* H\n"),
    ];
    for (src, want) in cases {
        let after = apply_edits(src, &set_title_edits(src, "New"));
        assert_eq!(after, want);
        let doc = org_syntax::parse(&after);
        assert_eq!(explicit_title(&doc).as_deref(), Some("New"), "{src:?}");
    }
}

#[test]
fn sanitize_and_stem_matching_handle_punctuation_and_reserved_names() {
    assert_eq!(
        sanitize_filename("Q1: Goals / Risks?").as_deref(),
        Some("Q1 Goals Risks")
    );
    assert!(stem_matches_title("Q1 Goals Risks", "Q1: Goals / Risks?"));
    assert!(stem_matches_title("plan", "Plan"));
    assert!(!stem_matches_title("README", "Orgarium"));
    assert_eq!(sanitize_filename("CON").as_deref(), Some("CON_"));
    assert_eq!(sanitize_filename("...").as_deref(), None);
}

#[test]
fn rewrites_incoming_outgoing_and_folder_links_preserving_syntax_and_ignoring_code() {
    let root = Path::new("/nb");
    let src = "\
* See [[file:meetings/plan.org::*Goals][Our *plan*]] and [[meetings/plan.org]]
- Plain file:meetings/plan.org and [[id:keep-me][ID]] and [[https://example.org][web]]
| [[file:meetings/plan.org][in table]] |
#+begin_src org
[[file:meetings/plan.org][code stays untouched]]
#+end_src
# [[file:meetings/plan.org][comment stays untouched]]
";
    let old_note = root.join("index.org");
    let from = under(root, "meetings/plan.org");
    let to = under(root, "archive/Q1 plan.org");
    let edits = rewrite_links_edits(src, &old_note, &from, &to, None);
    let out = apply_edits(src, &edits);
    assert!(out.contains("[[file:archive/Q1 plan.org::*Goals][Our *plan*]]"));
    assert!(out.contains("[[archive/Q1 plan.org]]"));
    assert!(out.contains("Plain [[file:archive/Q1 plan.org]] and"));
    assert!(out.contains("[[id:keep-me][ID]]"));
    assert!(out.contains("| [[file:archive/Q1 plan.org][in table]] |"));
    assert!(out.contains("[[file:meetings/plan.org][code stays untouched]]"));
    assert!(out.contains("# [[file:meetings/plan.org][comment stays untouched]]"));

    let mixed = "See [[meetings/Plan.Org]] and [[NOTE.ORG]].\n";
    let edits = rewrite_links_edits(
        mixed,
        &old_note,
        &under(root, "meetings/Plan.Org"),
        &under(root, "archive/Q1 Plan.Org"),
        None,
    );
    assert_eq!(
        apply_edits(mixed, &edits),
        "See [[archive/Q1 Plan.Org]] and [[NOTE.ORG]].\n"
    );
}

#[test]
fn moving_a_folder_keeps_internal_sibling_links_untouched_and_updates_boundary_links() {
    let root = Path::new("/nb");
    let old_note = under(root, "meetings/a.org");
    let src = "Sibling [[file:b.org][B]] and parent [[file:../index.org][Index]].\n";
    let from = root.join("meetings");
    let to = under(root, "archive/2026/calls");
    let edits = rewrite_links_edits(src, &old_note, &from, &to, None);
    assert_eq!(edits.len(), 1, "sibling link must not be touched");
    let out = apply_edits(src, &edits);
    assert_eq!(
        out,
        "Sibling [[file:b.org][B]] and parent [[file:../../../index.org][Index]].\n"
    );
}

#[test]
fn home_relative_links_stay_home_relative() {
    let home = Path::new("/home/ada");
    let old_note = under(home, "notes/a.org");
    let src = "See [[file:~/notes/b.org][B]].\n";
    let edits = rewrite_links_edits(
        src,
        &old_note,
        &under(home, "notes/b.org"),
        &under(home, "notes/sub/c.org"),
        Some(home),
    );
    assert_eq!(
        apply_edits(src, &edits),
        "See [[file:~/notes/sub/c.org][B]].\n"
    );
}

#[test]
fn a_bare_tilde_link_names_the_home_folder() {
    let home = Path::new("/home/ada");
    let src = "See [[file:~][Home]].\n";
    let note = under(home, "notes/a.org");
    let moved = under(home, "notes/sub/a.org");
    let edits = rewrite_links_edits(src, &note, &note, &moved, Some(home));
    assert!(edits.is_empty(), "a link from home stays as written");
}

#[test]
fn file_target_uses_forward_slashes_and_tilde_home() {
    let home = Path::new("/home/ada");
    assert_eq!(
        file_target(&home.join("notes").join("plan.org"), Some(home)),
        "file:~/notes/plan.org"
    );
    assert_eq!(file_target(home, Some(home)), "file:~");
    assert_eq!(
        file_target(Path::new("/srv/notes/plan.org"), Some(home)),
        "file:/srv/notes/plan.org"
    );
    assert_eq!(
        file_target(Path::new("/srv/notes/plan.org"), None),
        "file:/srv/notes/plan.org"
    );
}

#[test]
fn property_every_rewritten_link_resolves_to_remapped_destination() {
    let dirs = ["", "a", "a/b", "c", "c/d/e"];
    let names = ["one.org", "two.org", "three plan.org", "four.org"];
    let root = PathBuf::from("/vault");
    for seed in 0..cases(20, 600) {
        let mut rng = Rng::new(seed as u64 + 7);
        let mk = |r: &mut Rng| -> PathBuf {
            let d = r.pick(&dirs);
            let n = r.pick(&names);
            if d.is_empty() {
                root.join(n)
            } else {
                root.join(d).join(n)
            }
        };
        let note = mk(&mut rng);
        let target = mk(&mut rng);
        let (from, to) = if rng.one_in(2) {
            (mk(&mut rng), mk(&mut rng))
        } else {
            let d1 = dirs[1 + rng.below(dirs.len() - 1)];
            let d2 = dirs[1 + rng.below(dirs.len() - 1)];
            (root.join(d1), root.join(d2))
        };
        if from == to || to.starts_with(&from) {
            continue;
        }
        let rel = notebook::Index::target(
            &notebook::Note {
                path: target.clone(),
                title: "T".into(),
                titled: false,
                id: None,
                heading: false,
                tags: Vec::new(),
                modified: None,
                links: Vec::new(),
            },
            &note,
        );
        let src = format!("Link [[{rel}][label]].\n");
        let edits = rewrite_links_edits(&src, &note, &from, &to, None);
        let after = apply_edits(&src, &edits);
        let new_note = remap_path(&note, &from, &to).unwrap_or(note.clone());
        let expected_target = remap_path(&target, &from, &to).unwrap_or(target.clone());
        let start = after.find("[[").unwrap() + 2;
        let end = after.find("][").unwrap();
        let new_target_str = &after[start..end];
        let reached = match parse_link(new_target_str, &new_note) {
            Some(LinkTarget::File { path, .. }) => Some(path),
            _ => None,
        };
        assert_eq!(
            reached,
            Some(expected_target),
            "seed={seed} from={} to={} note={} target={} after={after:?}",
            from.display(),
            to.display(),
            note.display(),
            target.display(),
        );
    }
}
