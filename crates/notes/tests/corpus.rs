use org_model::{AtomKind, BlockKind, MarkKind};

#[test]
#[ignore = "real notes; make test-corpus"]
fn corpus_id_links_resolve() {
    let mut notes: Vec<_> = testkit::corpus_roots()
        .iter()
        .flat_map(|root| {
            notebook::Complete::scan(root)
                .notes()
                .iter()
                .map(|n| notebook::Note::clone(n))
                .collect::<Vec<_>>()
        })
        .collect();
    notes.sort_by(|a, b| (&a.path, a.heading, &a.id).cmp(&(&b.path, b.heading, &b.id)));
    notes.dedup();
    let index = notebook::Complete::from_notes(Default::default(), notes);
    let (mut total, mut missing) = (0, 0);
    for note in index.notes().iter().filter(|n| !n.heading) {
        let doc = org_syntax::parse(&std::fs::read_to_string(&note.path).unwrap());
        for b in &doc.blocks {
            let rich = match &b.kind {
                BlockKind::Paragraph(p) => &p.text,
                BlockKind::ListItem(i) => &i.text,
                BlockKind::Heading(h) => &h.title,
                _ => continue,
            };
            let marks = rich.marks.iter().filter_map(|m| match &m.kind {
                MarkKind::Link(t) => Some(t.clone()),
                _ => None,
            });
            let atoms = rich.atoms.iter().filter_map(|a| match &a.kind {
                AtomKind::Link(t) => Some(t.clone()),
                _ => None,
            });
            for target in marks.chain(atoms).filter(|t| t.starts_with("id:")) {
                total += 1;
                if !matches!(
                    notebook::parse_link(&target, &note.path),
                    Some(notebook::LinkTarget::Id(id)) if index.lookup_id(&id).is_some()
                ) {
                    missing += 1;
                }
            }
        }
    }
    eprintln!(
        "{} notes, {total} id links, {missing} unresolved",
        index.notes().len()
    );
    assert!(
        total == 0 || missing * 10 < total,
        "most ID links should resolve"
    );
}
