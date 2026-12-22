use notebook::{
    Complete, Index, Link, LinkTarget, Listed, Place, Progress, Scope, file_tags, id_lines, locate,
    notes_in, parse_link,
};
use std::path::{Path, PathBuf};
use testkit::under;

#[test]
fn a_note_has_the_tags_of_all_its_filetags_lines_once_each_and_a_heading_none() {
    let text = "#+FILETAGS: :work:plans:\n* H\n:PROPERTIES:\n:ID: h\n:END:\n#+filetags: plans q1\n";
    let doc = org_syntax::parse(text);
    assert_eq!(file_tags(&doc), ["work", "plans", "q1"]);
    let notes = notes_in(&doc, Path::new("n.org"));
    assert_eq!(notes[0].tags, ["work", "plans", "q1"]);
    assert!(notes[1].heading && notes[1].tags.is_empty());
    assert!(file_tags(&org_syntax::parse("#+title: T\n* H :tag:\n")).is_empty());
}

#[test]
fn the_id_lines_are_the_ids_the_index_reads_and_no_other_line() {
    let text = concat!(
        ":PROPERTIES:\n:ID: a\n:END:\n#+title: T\nThe :ID: here is text.\n",
        "* H\n  :properties:\n  :CUSTOM_ID: k\n\t:id:   b\r\n  :END:\n",
        ":LOGBOOK:\n:ID: f\n:END:\n#+begin_src org\n:PROPERTIES:\n:ID: d\n:END:\n#+end_src\n",
    );
    let doc = org_syntax::parse(text);
    let lines: Vec<_> = (id_lines(&doc).into_iter())
        .map(|(at, p)| (&text[at], p.value.as_str()))
        .collect();
    assert_eq!(lines, [(":ID: a\n", "a"), ("\t:id:   b\r\n", "b")]);
    let ids: Vec<_> = notes_in(&doc, Path::new("n.org"))
        .into_iter()
        .map(|n| n.id)
        .collect();
    assert_eq!(ids, [Some("a".to_owned()), Some("b".to_owned())]);
}

#[test]
fn indexes_titles_ids_and_resolves_links() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("notes");
    let sub = dir.join("zettel");
    std::fs::create_dir_all(&sub).unwrap();
    std::fs::create_dir_all(dir.join(".git")).unwrap();
    let a = sub.join("a.org");
    let b = dir.join("b.org");
    std::fs::write(
        &a,
        ":PROPERTIES:\n:ID: AAA\n:END:\n#+title: Alpha\n* Part\n:PROPERTIES:\n:ID: PPP\n:END:\n",
    )
    .unwrap();
    std::fs::write(&b, "* Beta heading\n").unwrap();
    std::fs::write(dir.join("pic.png"), "").unwrap();
    let index = Complete::scan(Scope::for_note(&a, &[] as &[PathBuf]).root());
    let titles: Vec<_> = index
        .notes()
        .iter()
        .map(|n| (n.title.as_str(), n.id.as_deref()))
        .collect();
    assert_eq!(
        titles,
        [("b", None), ("Alpha", Some("AAA")), ("Part", Some("PPP"))]
    );
    let on_disk = |p: &Path| std::fs::metadata(p).unwrap().modified().ok();
    let times: Vec<_> = index.notes().iter().map(|n| n.modified).collect();
    assert_eq!(times, [on_disk(&b), on_disk(&a), on_disk(&a)]);
    assert_eq!(parse_link("id:PPP", &b), Some(LinkTarget::Id("PPP".into())));
    assert_eq!(index.lookup_id("PPP"), Some(a.as_path()));
    let doc = org_syntax::parse(&std::fs::read_to_string(&a).unwrap());
    assert_eq!(locate(&doc, "ppp"), Some(Place::Heading(2)));
    assert_eq!(locate(&doc, "AAA"), Some(Place::Note));
    assert_eq!(locate(&doc, "BBB"), None);
    let file = LinkTarget::File {
        path: b.clone(),
        relative: true,
    };
    assert_eq!(parse_link("file:../b.org", &a), Some(file));
    let home = parse_link("file:~/z.org", &a);
    assert!(
        matches!(
            home,
            Some(LinkTarget::File {
                relative: false,
                ..
            })
        ),
        "from home"
    );
    assert_eq!(Index::target(&index.notes()[0], &a), "file:../b.org");
    assert_eq!(
        parse_link("https://x.org", &a),
        Some(LinkTarget::External("https://x.org".into()))
    );
    for (target, from, title) in [
        ("id:aaa", &a, Some("Alpha")),
        ("id:AAA", &a, Some("Alpha")),
        ("id:ppp", &b, Some("Part")),
        ("file:a.org", &a, Some("Alpha")),
        ("file:../b.org", &a, Some("b")),
        ("id:none", &a, None),
        ("https://x.org", &a, None),
    ] {
        assert_eq!(index.title_of(target, from).as_deref(), title, "{target}");
    }
    for (path, held) in [
        (a.clone(), true),
        (sub.join("A.ORG"), true),
        (b.clone(), true),
        (sub.clone(), true),
        (dir.join("ZETTEL"), true),
        (dir.join("c.org"), false),
        (sub.join("a"), false),
        (dir.join(".git"), false),
        (dir.join("pic.png"), true),
        (dir.join("PIC.PNG"), true),
    ] {
        assert_eq!(index.has(&path), held, "{}", path.display());
    }
    assert_eq!(index.clash(&sub.join("A.ORG")), Some(a.as_path()));
    assert_eq!(index.clash(&dir.join("ZETTEL")), Some(sub.as_path()));
    assert_eq!(index.clash(&dir.join("c.org")), None);
}

#[test]
fn a_note_records_the_links_it_holds_resolved_from_where_it_is_and_none_in_code() {
    let note = Path::new("nb").join("sub").join("n.org");
    let file = |rel: &str| Link::File {
        path: under(Path::new("nb"), rel),
        relative: true,
    };
    let id = |id: &str| Link::Id(id.into());
    for (case, text, links) in [
        ("relative", "[[file:../a.org][A]]\n", vec![file("a.org")]),
        ("bare", "[[b.org]]\n", vec![file("sub/b.org")]),
        ("plain", "see file:c.org here\n", vec![file("sub/c.org")]),
        (
            "to a heading",
            "[[file:d.org::*H]]\n",
            vec![file("sub/d.org")],
        ),
        (
            "by id",
            "[[id:abc][x]] and [[id:def::*H]]\n",
            vec![id("abc"), id("def")],
        ),
        (
            "in a table",
            "| [[file:t.org]] |\n",
            vec![file("sub/t.org")],
        ),
        ("on the web", "[[https://x.org]]\n", vec![]),
        (
            "in code",
            "#+begin_src org\n[[file:e.org]]\n#+end_src\n",
            vec![],
        ),
    ] {
        let notes = notes_in(&org_syntax::parse(text), &note);
        assert_eq!(notes[0].links, links, "{case}");
    }
    let home = notes_in(&org_syntax::parse("[[file:~/z.org]]\n"), &note);
    assert!(
        matches!(
            home[0].links[..],
            [Link::File {
                relative: false,
                ..
            }]
        ),
        "from home"
    );
    let text = "[[file:f.org]]\n* H\n:PROPERTIES:\n:ID: h\n:END:\n[[id:g]]\n";
    let notes = notes_in(&org_syntax::parse(text), &note);
    assert_eq!(
        notes[0].links,
        [file("sub/f.org"), id("g")],
        "the file holds them all"
    );
    assert!(
        notes[1].heading && notes[1].links.is_empty(),
        "a heading holds none of its own"
    );
    let moved = file("sub/f.org").moved(&note, &Path::new("nb").join("x").join("y").join("n.org"));
    assert_eq!(
        moved,
        file("x/y/f.org"),
        "a relative link reads from where the note now is"
    );
    assert_eq!(id("g").moved(&note, Path::new("n.org")), id("g"));
}

#[test]
fn the_index_finds_the_notes_under_a_folder_and_the_links_into_it_or_to_an_id() {
    let nb = Path::new("nb");
    let at = |rel: &str| under(nb, rel);
    let texts = [
        (
            "a.org",
            ":PROPERTIES:\n:ID: A\n:END:\n[[file:f/n.org]] [[file:f/n.org]] [[id:n]]\n",
        ),
        (
            "f/n.org",
            ":PROPERTIES:\n:ID: N\n:END:\n[[file:../a.org]]\n",
        ),
        ("f/g/m.org", "[[file:../n.org]]\n"),
        ("fx.org", "[[file:f/g]]\n"),
    ];
    let notes = texts
        .iter()
        .flat_map(|(rel, text)| notes_in(&org_syntax::parse(text), &at(rel)));
    let index = Complete::from_notes(nb.to_path_buf(), notes.collect());
    let paths =
        |notes: Vec<&notebook::Note>| -> Vec<_> { notes.iter().map(|n| n.path.clone()).collect() };
    let under = index
        .notes_under(&at("f"))
        .iter()
        .map(|n| n.as_ref())
        .collect();
    assert_eq!(
        paths(under),
        [at("f/g/m.org"), at("f/n.org")],
        "and not fx.org"
    );
    let into = index.links_into(&at("f")).collect();
    assert_eq!(
        paths(into),
        [at("fx.org"), at("a.org"), at("a.org"), at("f/g/m.org")]
    );
    assert_eq!(index.links_into(&at("fx.org")).count(), 0);
    assert_eq!(
        paths(index.links_to_id("N").collect()),
        [at("a.org")],
        "ids match as the index keys them"
    );
    assert_eq!(index.links_to_id("A").count(), 0);
}

#[test]
fn only_a_read_index_is_complete_and_a_partial_one_lists_what_it_found() {
    let nb = Path::new("nb");
    let read = notes_in(
        &org_syntax::parse("* H\n:PROPERTIES:\n:ID: h\n:END:\n"),
        &nb.join("a.org"),
    );
    let read: Vec<_> = read.into_iter().map(std::sync::Arc::new).collect();
    let found = Listed {
        path: nb.join("b.org"),
        modified: None,
    };
    for progress in [Progress::Walking, Progress::Listed, Progress::CatchingUp] {
        let index = Index::partial(
            nb.to_path_buf(),
            progress,
            read.clone(),
            vec![found.clone()],
            vec![nb.join("f")],
            vec![nb.join("pic.png")],
        );
        assert!(index.complete().is_none(), "{progress:?}");
        assert_eq!(index.progress(), progress);
        let paths: Vec<_> = index.listed().map(|e| e.path().to_path_buf()).collect();
        assert_eq!(
            paths,
            [nb.join("a.org"), nb.join("b.org")],
            "a heading is no file"
        );
        assert_eq!(index.read_so_far().len(), 2);
        assert_eq!(index.folders_so_far(), [nb.join("f")]);
        assert_eq!(
            index.title_of("id:h", &nb.join("c.org")).as_deref(),
            Some("H")
        );
        for (rel, taken) in [
            ("a.org", true),
            ("A.ORG", true),
            ("b.org", true),
            ("B.org", true),
            ("f", true),
            ("F", true),
            ("pic.png", true),
            ("PIC.PNG", true),
            ("f/a.org", false),
            ("c.org", false),
        ] {
            assert_eq!(index.taken(&nb.join(rel)), taken, "{progress:?} {rel}");
        }
    }
    assert_eq!(Index::default().progress(), Progress::Walking);
    let complete = Complete::from_shared(nb.to_path_buf(), read)
        .with_folders(vec![nb.join("f")])
        .with_others(vec![nb.join("pic.png")]);
    let index = Index::from(complete);
    assert_eq!(index.progress(), Progress::Read);
    for (rel, taken) in [
        ("a.org", true),
        ("A.ORG", true),
        ("f", true),
        ("F", true),
        ("pic.png", true),
        ("PIC.PNG", true),
        ("f/a.org", false),
        ("b.org", false),
    ] {
        assert_eq!(index.taken(&nb.join(rel)), taken, "complete {rel}");
    }
    let complete = index.complete().expect("a read index is complete");
    assert_eq!(complete.lookup_id("H"), Some(nb.join("a.org").as_path()));
}

#[test]
#[should_panic(expected = "a partial index is never read")]
fn a_partial_index_cannot_say_it_was_read() {
    Index::partial(
        PathBuf::new(),
        Progress::Read,
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
    );
}

#[test]
fn an_index_given_no_rules_leaves_out_only_what_none_could_admit() {
    let root = PathBuf::from("/nb");
    let index = Index::from(Complete::from_notes(root.clone(), Vec::new()));
    assert_eq!(index.covers(&root.join("a.org"), false), None);
    assert_eq!(index.covers(&root.join(".a.org"), false), Some(false));
    assert_eq!(index.covers(Path::new("/other/a.org"), false), Some(false));
}
