use org_model::{ATOM, BlockKind, Rich};
use org_text::Note;
use std::ops::Range;

#[derive(Clone, Debug, PartialEq)]
pub struct Section {
    pub title: String,
    pub keyword: Option<String>,
    pub level: usize,
    pub heading: Range<usize>,
    pub range: Range<usize>,
    pub children: Vec<Section>,
}

pub fn outline(note: &Note) -> Vec<Section> {
    let mut top: Vec<Section> = Vec::new();
    let mut open: Vec<Section> = Vec::new();
    for (_, block, lines) in note.blocks() {
        let BlockKind::Heading(h) = &block.kind else {
            continue;
        };
        close(&mut open, &mut top, h.level, lines.start);
        open.push(Section {
            title: plain(&h.title),
            keyword: h.keyword.clone(),
            level: h.level,
            heading: lines.clone(),
            range: lines.start..note.len(),
            children: Vec::new(),
        });
    }
    close(&mut open, &mut top, 0, note.len());
    top
}

fn close(open: &mut Vec<Section>, top: &mut Vec<Section>, level: usize, at: usize) {
    while open.last().is_some_and(|s| s.level >= level) {
        let mut done = open.pop().expect("an open section");
        done.range.end = at;
        match open.last_mut() {
            Some(parent) => parent.children.push(done),
            None => top.push(done),
        }
    }
}

fn plain(rich: &Rich) -> String {
    let mut atoms = rich.atoms.iter();
    let text: String = rich
        .text
        .split(ATOM)
        .enumerate()
        .flat_map(|(i, piece)| {
            let atom = (i > 0).then(|| atoms.next().map_or("", |a| a.source.as_str()));
            atom.into_iter().chain([piece])
        })
        .collect();
    text.trim().to_owned()
}
