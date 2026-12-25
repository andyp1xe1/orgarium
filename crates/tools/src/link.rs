use org_model::{AtomKind, MarkKind};
use org_syntax::spans::{Span, SpanKind, spans};
use org_text::Note;

pub fn link_at(note: &Note, at: usize) -> Option<String> {
    let i = note.block_holding(at)?;
    let (_, lines) = note.block(i)?;
    find(&spans(&note.text()[lines.clone()]), at - lines.start)
}

fn find(spans: &[Span], at: usize) -> Option<String> {
    let span = spans
        .iter()
        .find(|s| s.range.start <= at && at < s.range.end)?;
    match &span.kind {
        SpanKind::Atom(AtomKind::Link(target)) => Some(target.clone()),
        SpanKind::Mark {
            kind: MarkKind::Link(target),
            ..
        } => Some(target.clone()),
        SpanKind::Mark { children, .. } => find(children, at),
        _ => None,
    }
}
