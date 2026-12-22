use gpui::{Entity, VisualTestContext};
use note_page::TextPage;
use org_model::{AtomKind, BlockKind, MarkKind};
use org_syntax::spans::{Span, SpanKind, spans};
use org_text::TextEditor;
use std::ops::Range;

fn links(spans: Vec<Span>, base: usize, out: &mut Vec<(Range<usize>, Option<Range<usize>>)>) {
    for s in spans {
        let at = |r: Range<usize>| base + r.start..base + r.end;
        match s.kind {
            SpanKind::Atom(AtomKind::Link(_)) => out.push((at(s.range), None)),
            SpanKind::Mark {
                kind: MarkKind::Link(_),
                inner,
                ..
            } => out.push((at(s.range), Some(at(inner)))),
            SpanKind::Mark { children, .. } => links(children, base, out),
            SpanKind::Atom(_) | SpanKind::Opaque(_) => {}
        }
    }
}

pub(super) fn wrong_reveal(
    view: &Entity<TextPage>,
    cx: &mut VisualTestContext,
    model: &TextEditor,
) -> Option<String> {
    if !model.sel.is_empty() {
        return None;
    }
    let (text, head) = (model.text(), model.sel.head);
    for (_, block, lines) in model.note.blocks() {
        let prose = matches!(
            block.kind,
            BlockKind::Paragraph(_) | BlockKind::ListItem(_) | BlockKind::Heading(_)
        );
        if !prose || !text[lines.clone()].contains("[[") {
            continue;
        }
        let mut found = Vec::new();
        links(spans(&text[lines.clone()]), lines.start, &mut found);
        let shown = view.read_with(cx, |v, _| v.shown_at(lines.start));
        for (range, label) in found {
            let org = &text[range.clone()];
            let marked = |l: &Range<usize>| {
                text[l.clone()].contains(['*', '/', '_', '+', '=', '~', '[', '\\', '<'])
            };
            let (syntax, plain) = match label {
                Some(l) if marked(&l) => (&text[range.start..l.start], None),
                l => (org, l.map(|l| &text[l])),
            };
            if org.contains('\n') || text[lines.clone()].matches(syntax).count() > 1 {
                continue;
            }
            let open = range.start <= head && head <= range.end;
            if shown.contains(syntax) != open {
                return Some(format!(
                    "the link {org:?} shows open: {}, with the caret at {head}: {shown:?}",
                    !open
                ));
            }
            if let Some(l) = plain.filter(|l| !open && !shown.contains(*l)) {
                return Some(format!(
                    "the closed link {org:?} does not show its label {l:?}: {shown:?}"
                ));
            }
        }
    }
    None
}
