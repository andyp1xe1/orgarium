mod index;
mod paths;
mod rewrite;
mod scope;
mod title;
pub use index::{Complete, Entry, Index, Progress};
use org_model::{BlockKind, Document, DrawerBody, Property};
use paths::{Style, file_link, relative, resolve_file};
pub use paths::{expand_home, home_dir, normalize, tilde, under_home};
pub use rewrite::{PathChange, file_target, remap_path, rewrite_links_edits};
pub use scope::{Filter, Listed, Scan, Scope, listed_root};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::SystemTime;
pub use title::{
    apply_edits, check_name, check_title, explicit_title, explicit_title_in, free_path,
    new_note_content, renamed_path, same_name, sanitize_filename, set_title_edits, stem,
    stem_matches_title, taken, title,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    pub path: PathBuf,
    pub title: String,
    pub titled: bool,
    pub id: Option<String>,
    pub heading: bool,
    pub tags: Vec<String>,
    pub modified: Option<SystemTime>,
    pub links: Vec<Link>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Link {
    Id(String),
    File { path: PathBuf, relative: bool },
}

impl Link {
    pub fn moved(&self, old_note: &Path, new_note: &Path) -> Link {
        let dir = |note: &Path| note.parent().unwrap_or(Path::new(".")).to_path_buf();
        match self {
            Link::File {
                path,
                relative: true,
            } => Link::File {
                path: normalize(&dir(new_note).join(relative(path, &dir(old_note)))),
                relative: true,
            },
            link => link.clone(),
        }
    }
}

fn links_of(doc: &Document, from: &Path) -> Vec<Link> {
    let mut out = Vec::new();
    rewrite::walk_links(doc, &mut |found| out.extend(link_to(&found.target, from)));
    out
}

fn link_to(target: &str, from: &Path) -> Option<Link> {
    match parse_link(target, from)? {
        LinkTarget::Id(id) => Some(Link::Id(id)),
        LinkTarget::File { path, relative } => Some(Link::File { path, relative }),
        LinkTarget::External(_) => None,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkTarget {
    Id(String),
    File { path: PathBuf, relative: bool },
    External(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Note,
    Heading(usize),
}

pub fn parse_link(target: &str, from: &Path) -> Option<LinkTarget> {
    if let Some(id) = target.strip_prefix("id:") {
        let id = id.split("::").next().unwrap_or(id);
        return Some(LinkTarget::Id(id.to_owned()));
    }
    if let Some(link) = file_link(target) {
        let (style, path) = resolve_file(link.file, from, home_dir().as_deref());
        let relative = style == Style::Relative;
        return Some(LinkTarget::File { path, relative });
    }
    (target.contains(':') && !target.starts_with("file:"))
        .then(|| LinkTarget::External(target.to_owned()))
}

fn id_of(drawer: &BlockKind) -> Option<String> {
    id_properties(drawer)
        .next()
        .map(|(_, p)| p.value.trim().to_owned())
        .filter(|v| !v.is_empty())
}

/// Each `ID` property of a property drawer, with its line in the block's source.
fn id_properties(kind: &BlockKind) -> impl Iterator<Item = (usize, &Property)> {
    let props = match kind {
        BlockKind::Drawer(d) => match &d.body {
            DrawerBody::Properties(props) => props.as_slice(),
            DrawerBody::Lines(_) => &[],
        },
        _ => &[],
    };
    (1..)
        .zip(props)
        .filter(|(_, p)| p.key.eq_ignore_ascii_case("id"))
}

/// Where each `ID` property of a property drawer sits in the text `doc` was parsed from.
pub fn id_lines(doc: &Document) -> Vec<(Range<usize>, &Property)> {
    let mut out = Vec::new();
    let mut pos = doc.leading.len();
    for block in &doc.blocks {
        let lines: Vec<&str> = block.source.split_inclusive('\n').collect();
        for (i, prop) in id_properties(&block.kind) {
            let Some(line) = lines.get(i) else { break };
            let at = pos + lines[..i].iter().map(|l| l.len()).sum::<usize>();
            out.push((at..at + line.len(), prop));
        }
        pos += block.source.len() + block.trailing.len();
    }
    out
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Summary {
    pub title: String,
    pub titled: bool,
    pub tags: Vec<String>,
}

pub fn read_summary(path: &Path) -> std::io::Result<Summary> {
    let doc = org_syntax::parse(&std::fs::read_to_string(path)?);
    let explicit = explicit_title(&doc);
    Ok(Summary {
        titled: explicit.is_some(),
        title: explicit.unwrap_or_else(|| title(&doc, path)),
        tags: file_tags(&doc),
    })
}

/// Org reads every `#+filetags:` line.
pub fn file_tags(doc: &Document) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for b in &doc.blocks {
        let BlockKind::Keyword(k) = &b.kind else {
            continue;
        };
        if !k.key.eq_ignore_ascii_case("filetags") {
            continue;
        }
        for tag in org_syntax::tags::file_tags(&k.value.text) {
            if !out.iter().any(|t| t == tag) {
                out.push(tag.to_owned());
            }
        }
    }
    out
}

pub fn read_text(path: &Path) -> std::io::Result<(String, Option<SystemTime>)> {
    let mut file = std::fs::File::open(path)?;
    let modified = file.metadata()?.modified().ok();
    let mut text = String::new();
    std::io::Read::read_to_string(&mut file, &mut text)?;
    Ok((text, modified))
}

pub fn notes_in(doc: &Document, path: &Path) -> Vec<Note> {
    notes_read(doc, path, None)
}

pub fn notes_read(doc: &Document, path: &Path, modified: Option<SystemTime>) -> Vec<Note> {
    let explicit = explicit_title(doc);
    let mut out = vec![Note {
        path: path.to_path_buf(),
        titled: explicit.is_some(),
        title: explicit.unwrap_or_else(|| title(doc, path)),
        id: None,
        heading: false,
        tags: file_tags(doc),
        modified,
        links: links_of(doc, path),
    }];
    for (place, id) in ids(doc) {
        match place {
            Place::Note => out[0].id = Some(id),
            Place::Heading(i) => out.push(Note {
                path: path.to_path_buf(),
                title: heading_title(doc, i),
                titled: false,
                id: Some(id),
                heading: true,
                tags: Vec::new(),
                modified,
                links: Vec::new(),
            }),
        }
    }
    out
}

pub fn locate(doc: &Document, id: &str) -> Option<Place> {
    ids(doc)
        .into_iter()
        .find_map(|(place, x)| x.eq_ignore_ascii_case(id).then_some(place))
}

fn ids(doc: &Document) -> Vec<(Place, String)> {
    let mut place = Place::Note;
    let mut out = Vec::new();
    for (i, b) in doc.blocks.iter().enumerate() {
        match &b.kind {
            BlockKind::Heading(_) => place = Place::Heading(i),
            k @ BlockKind::Drawer(_) => out.extend(id_of(k).map(|id| (place, id))),
            _ => {}
        }
    }
    out
}

fn heading_title(doc: &Document, i: usize) -> String {
    match &doc.blocks[i].kind {
        BlockKind::Heading(h) => title::plain(&h.title),
        _ => String::new(),
    }
}
