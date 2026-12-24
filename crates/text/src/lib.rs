mod checkbox;
mod commands;
mod cookies;
mod deco;
mod edit;
mod entry;
mod heading;
mod indent;
mod keep;
mod links;
mod look;
mod marks;
mod objects;
mod outline;
mod reparse;
mod repeat;
mod select;
mod settings;
mod shown;
mod undo;
#[cfg(feature = "probes")]
pub use deco::reveal_scans;
pub use deco::{Bullet, Deco, DecoKind, Face, Reveal, Widget};
pub use edit::{Dir, Selection, TextEditor, Unit};
pub use indent::Indent;
#[cfg(feature = "probes")]
pub use keep::link_scans;
pub use links::{Link, LinkEdit, LinkQuery, LinkQueryKind, valid_target};
pub use look::Look;
use org_model::{Block, Document};
pub use select::{Granularity, spanning};
#[cfg(feature = "probes")]
pub use settings::settings_visits;
pub use shown::{Piece, Shown};
use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_REVISION: AtomicU64 = AtomicU64::new(1);

pub struct Note {
    text: String,
    doc: Arc<Document>,
    revision: u64,
    lines: Vec<Range<usize>>,
    ids: Vec<u64>,
    indents: Vec<Indent>,
    open_ended: Vec<bool>,
    settings: Range<usize>,
    settings_read_to: usize,
    settings_title: Option<usize>,
    cx: org_syntax::Context,
    todo: org_syntax::TodoKeywords,
}

pub(crate) fn heading_done(block: &Block, todo: &org_syntax::TodoKeywords) -> bool {
    match &block.kind {
        org_model::BlockKind::Heading(h) => h.keyword.as_deref().is_some_and(|k| todo.is_done(k)),
        _ => false,
    }
}

fn next_id() -> u64 {
    NEXT_REVISION.fetch_add(1, Ordering::Relaxed)
}

impl Note {
    pub fn new(text: impl Into<String>) -> Self {
        let mut note = Note {
            text: text.into(),
            doc: Arc::default(),
            revision: 0,
            lines: Vec::new(),
            ids: Vec::new(),
            indents: Vec::new(),
            open_ended: Vec::new(),
            settings: 0..0,
            settings_read_to: 0,
            settings_title: None,
            cx: org_syntax::Context::of(&Default::default()),
            todo: org_syntax::TodoKeywords::of(&Default::default()),
        };
        note.read();
        note
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn doc(&self) -> &Document {
        &self.doc
    }

    pub fn ids(&self) -> &[u64] {
        &self.ids
    }

    pub fn len(&self) -> usize {
        self.text.len()
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    pub fn block(&self, i: usize) -> Option<(&Block, Range<usize>)> {
        Some((self.doc.blocks.get(i)?, self.lines.get(i)?.clone()))
    }

    pub fn blocks(&self) -> impl Iterator<Item = (usize, &Block, Range<usize>)> {
        self.doc
            .blocks
            .iter()
            .zip(&self.lines)
            .enumerate()
            .map(|(i, (b, r))| (i, b, r.clone()))
    }

    pub fn block_holding(&self, offset: usize) -> Option<usize> {
        let i = self.block_at_or_before(offset)?;
        (offset <= self.lines[i].end).then_some(i)
    }

    pub fn block_at_or_before(&self, offset: usize) -> Option<usize> {
        let n = self.lines.partition_point(|r| r.start <= offset);
        n.checked_sub(1)
    }

    pub fn blocks_in(&self, range: Range<usize>) -> Range<usize> {
        if range.is_empty() {
            return self.block_holding(range.start).map_or(0..0, |i| i..i + 1);
        }
        let first = self.lines.partition_point(|r| r.end < range.start);
        let end = self.lines.partition_point(|r| r.start < range.end);
        first..end.max(first)
    }

    pub fn replace(&mut self, range: Range<usize>, with: &str) {
        let (range, with) = reparse::trim(&self.text, range, with);
        if range.is_empty() && with.is_empty() {
            return;
        }
        self.revision = next_id();
        self.reread(range, with);
    }

    fn read(&mut self) {
        self.revision = next_id();
        let old = std::mem::replace(&mut self.doc, Arc::new(org_syntax::parse(&self.text)));
        self.cx = org_syntax::Context::of(&self.doc);
        let was_todo = std::mem::replace(&mut self.todo, org_syntax::TodoKeywords::of(&self.doc));
        self.lines.clear();
        block_lines(
            &self.text,
            &self.doc.blocks,
            self.doc.leading.len(),
            &mut self.lines,
        );
        self.open_ended = self.doc.blocks.iter().map(org_syntax::open_ended).collect();
        let (old_ids, old_indents) = (
            std::mem::take(&mut self.ids),
            std::mem::take(&mut self.indents),
        );
        self.ids = vec![0; self.doc.blocks.len()];
        self.indents = indent::indents(&self.doc.blocks, org_syntax::Containers::default());
        let found = settings::run(&self.doc.blocks);
        let was_title = std::mem::replace(&mut self.settings_title, found.title);
        self.settings_read_to = found.reach;
        let was = std::mem::replace(&mut self.settings, found.run);
        let n = self.doc.blocks.len();
        self.ids = if was_todo == self.todo {
            self.same_ids(
                (&old.blocks, &old_indents, &old_ids),
                (was, was_title),
                0..n,
            )
        } else {
            (0..n).map(|_| next_id()).collect()
        };
    }
}

fn block_lines(text: &str, blocks: &[Block], mut at: usize, out: &mut Vec<Range<usize>>) {
    for b in blocks {
        let end = (at + b.source.len()).min(text.len());
        let lines_end = if text[..end].ends_with('\n') {
            end - 1
        } else {
            end
        };
        out.push(at..lines_end);
        at = end + b.trailing.len();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOTE: &str = "\n#+title: T\n\n* TODO Head :a:\nSCHEDULED: <2026-11-28 Sat>\nText *bold*\nmore\n\n| a | b |\n|---+---|\n- item\n";

    #[test]
    fn blocks_know_their_lines() {
        let note = Note::new(NOTE);
        let lines: Vec<&str> = note.blocks().map(|(_, _, r)| &NOTE[r]).collect();
        assert_eq!(
            lines,
            [
                "#+title: T",
                "* TODO Head :a:",
                "SCHEDULED: <2026-11-28 Sat>",
                "Text *bold*\nmore",
                "| a | b |\n|---+---|",
                "- item",
            ]
        );
        assert_eq!(note.block_holding(0), None, "the leading blank line");
        assert_eq!(note.block_at_or_before(0), None, "the leading blank line");
        assert_eq!(note.block_holding(12), None, "an interior blank line");
        assert_eq!(note.block_at_or_before(12), Some(0));
        assert_eq!(note.block_holding(14), Some(1));
        assert_eq!(note.block_holding(NOTE.len()), None, "the trailing newline");
        assert_eq!(note.block_at_or_before(NOTE.len()), Some(5));
    }

    #[test]
    fn edits_are_text_and_the_blocks_follow() {
        let mut note = Note::new("* Head\nText\n");
        note.replace(0..1, "**");
        assert_eq!(note.text(), "** Head\nText\n");
        let (b, r) = note.block(0).unwrap();
        assert!(matches!(&b.kind, org_model::BlockKind::Heading(h) if h.level == 2));
        assert_eq!(r, 0..7);
    }

    #[test]
    fn final_block_without_newline_ends_at_eof() {
        for text in ["First", "* Heading", "First\nSecond", "First\n\nLast"] {
            let note = Note::new(text);
            let (_, _, last) = note.blocks().last().unwrap();
            assert_eq!(last.end, text.len(), "block range for {text:?}");
        }
    }
}
