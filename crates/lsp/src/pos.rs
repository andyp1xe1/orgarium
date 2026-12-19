use lsp_types::{Position, Range};

pub fn position(text: &str, at: usize) -> Position {
    let before = &text[..at];
    let start = before.rfind('\n').map_or(0, |i| i + 1);
    Position {
        line: before.matches('\n').count() as u32,
        character: before[start..].encode_utf16().count() as u32,
    }
}

pub fn offset(text: &str, p: Position) -> usize {
    let start: usize = text
        .split_inclusive('\n')
        .take(p.line as usize)
        .map(str::len)
        .sum();
    let line = text[start..].split('\n').next().unwrap_or("");
    let mut units = 0;
    for (i, c) in line.char_indices() {
        if units >= p.character as usize {
            return start + i;
        }
        units += c.len_utf16();
    }
    start + line.len()
}

pub fn range(text: &str, r: std::ops::Range<usize>) -> Range {
    Range {
        start: position(text, r.start),
        end: position(text, r.end),
    }
}

pub fn span(text: &str, r: Range) -> std::ops::Range<usize> {
    offset(text, r.start)..offset(text, r.end)
}
