//! As Org 9.8.13's `org-auto-repeat-maybe`.
mod scan;

use crate::edit::TextEditor;
use crate::entry::{
    body_bounds, entry_end, inherited_prop, last_meta_block, local_prop, property_drawer,
    startup_options,
};
use org_model::{
    BlockKind, Document, DrawerBody, LiteralKind, Moment, PlanningKind, Timestamp, When,
};
use org_syntax::TodoKeywords;
use scan::{collect_entry_repeats, has_active_repeater};
use std::ops::Range;

struct RepeatConfig {
    log_repeat: bool,
    log_drawer: Option<String>,
    reversed: bool,
}

impl TextEditor {
    pub(crate) fn repeat_heading(
        &mut self,
        h: usize,
        prev: Option<&str>,
        done: &str,
        now: Moment,
    ) -> bool {
        let end = entry_end(self.note.doc(), h);
        if collect_entry_repeats(&self.note, h, end, now).is_empty() {
            return false;
        }
        let words = TodoKeywords::of(self.note.doc());
        let to_state = repeat_target_state(self.note.doc(), h, prev, &words);
        let config = RepeatConfig::of(self.note.doc(), h);
        let clock = entry_has_clock(self.note.doc(), h, end);

        self.write_keyword(h, to_state.as_deref());
        self.drop_closed_and_plain_scheduled(h);

        let end = entry_end(self.note.doc(), h);
        let edits = collect_entry_repeats(&self.note, h, end, now);
        self.edit_many(edits);

        let stamp = inactive_stamp(now);
        if config.log_repeat || clock {
            self.write_last_repeat(h, &stamp);
        }
        if config.log_repeat {
            let note = format_state_note(done, prev, &stamp);
            self.write_state_log(h, &note, config.log_drawer.as_deref(), config.reversed);
        }
        true
    }

    fn drop_closed_and_plain_scheduled(&mut self, h: usize) {
        let drop_scheduled = self.note.block(h + 1).is_some_and(|(b, r)| match &b.kind {
            BlockKind::Planning(p) => p.items.iter().any(|it| {
                it.kind == PlanningKind::Scheduled
                    && !has_active_repeater(
                        &self.text()[r.start + it.date.start..r.start + it.date.end],
                    )
            }),
            _ => false,
        });
        self.set_planning(h, PlanningKind::Closed, None);
        if drop_scheduled {
            self.set_planning(h, PlanningKind::Scheduled, None);
        }
    }

    fn write_last_repeat(&mut self, h: usize, stamp: &str) {
        let doc = self.note.doc();
        if let Some(prop_idx) = property_drawer(doc, Some(h)) {
            let Some((_, range)) = self.note.block(prop_idx) else {
                return;
            };
            let Some((body_start, close_start)) = body_bounds(self.text(), range) else {
                return;
            };
            let entry = format!(":LAST_REPEAT: {stamp}");
            if let Some(line) =
                find_property_line(self.text(), body_start..close_start, "LAST_REPEAT")
            {
                self.edit(line, &entry);
            } else {
                self.edit(close_start..close_start, &format!("{entry}\n"));
            }
            return;
        }
        let meta = last_meta_block(doc, h);
        let Some((_, meta_range)) = self.note.block(meta) else {
            return;
        };
        let tail = if meta_range.end == self.text().len() {
            "\n"
        } else {
            ""
        };
        let drawer = format!("\n:PROPERTIES:\n:LAST_REPEAT: {stamp}\n:END:{tail}");
        self.edit(meta_range.end..meta_range.end, &drawer);
    }

    fn write_state_log(&mut self, h: usize, note: &str, drawer: Option<&str>, reversed: bool) {
        if let Some(name) = drawer {
            self.write_log_in_drawer(h, note, name, reversed);
        } else {
            self.write_log_plain(h, note, reversed);
        }
    }

    fn write_log_in_drawer(&mut self, h: usize, note: &str, name: &str, reversed: bool) {
        let doc = self.note.doc();
        let meta = last_meta_block(doc, h);
        let end = entry_end(doc, h);
        let existing = ((meta + 1)..end).find(|&i| {
            matches!(&doc.blocks[i].kind, BlockKind::Drawer(d) if d.name.eq_ignore_ascii_case(name))
        });
        if let Some(idx) = existing {
            let Some((_, range)) = self.note.block(idx) else {
                return;
            };
            let Some((body_start, close_start)) = body_bounds(self.text(), range) else {
                return;
            };
            let at = if reversed { body_start } else { close_start };
            self.edit(at..at, &format!("{note}\n"));
            return;
        }
        let Some((_, meta_range)) = self.note.block(meta) else {
            return;
        };
        let tail = if meta_range.end == self.text().len() {
            "\n"
        } else {
            ""
        };
        let block = format!("\n:{name}:\n{note}\n:END:{tail}");
        self.edit(meta_range.end..meta_range.end, &block);
    }

    fn write_log_plain(&mut self, h: usize, note: &str, reversed: bool) {
        let meta = last_meta_block(self.note.doc(), h);
        let Some((_, meta_range)) = self.note.block(meta) else {
            return;
        };
        let text = self.text();
        if meta_range.end == text.len() {
            self.edit(meta_range.end..meta_range.end, &format!("\n{note}"));
            return;
        }
        let mut at = skip_blank_lines(text, meta_range.end + 1);
        if !reversed {
            let (next, needs_nl) = skip_state_notes(text, at);
            if needs_nl {
                self.edit(next..next, &format!("\n{note}"));
                return;
            }
            at = next;
        }
        let insert = if line_has_content(text, at) {
            format!("{note}\n")
        } else {
            note.to_owned()
        };
        self.edit(at..at, &insert);
    }
}

impl RepeatConfig {
    fn of(doc: &Document, h: usize) -> Self {
        let mut cfg = Self {
            log_repeat: true,
            log_drawer: None,
            reversed: true,
        };
        for tok in startup_options(doc) {
            match tok.as_str() {
                "logdrawer" => cfg.log_drawer = Some("LOGBOOK".into()),
                "nologdrawer" => cfg.log_drawer = None,
                "logrepeat" | "lognoterepeat" => cfg.log_repeat = true,
                "nologrepeat" => cfg.log_repeat = false,
                "logstatesreversed" => cfg.reversed = true,
                "nologstatesreversed" => cfg.reversed = false,
                _ => {}
            }
        }
        if let Some(val) = inherited_prop(doc, h, "LOG_INTO_DRAWER") {
            match val {
                "nil" => cfg.log_drawer = None,
                "t" => cfg.log_drawer = Some("LOGBOOK".into()),
                s if !s.is_empty() => cfg.log_drawer = Some(s.to_owned()),
                _ => {}
            }
        }
        if let Some(logging) = local_prop(doc, Some(h), "LOGGING") {
            cfg.log_repeat = false;
            for tok in logging.split_whitespace() {
                match tok.to_ascii_lowercase().as_str() {
                    "logrepeat" | "lognoterepeat" => cfg.log_repeat = true,
                    "nologrepeat" => cfg.log_repeat = false,
                    _ => {}
                }
            }
        }
        cfg
    }
}

fn entry_has_clock(doc: &Document, h: usize, end: usize) -> bool {
    let clock = |line: &str| {
        org_syntax::clock(line) && line.trim_start_matches([' ', '\t']).starts_with("CLOCK:")
    };
    doc.blocks[(h + 1)..end].iter().any(|b| match &b.kind {
        BlockKind::Literal(l) => l.kind == LiteralKind::Clock && clock(&l.text),
        BlockKind::Drawer(d) => match &d.body {
            DrawerBody::Lines(lines) => lines.lines().any(clock),
            DrawerBody::Properties(_) => false,
        },
        _ => false,
    })
}

fn repeat_target_state(
    doc: &Document,
    h: usize,
    prev: Option<&str>,
    words: &TodoKeywords,
) -> Option<String> {
    if let Some(prop) = local_prop(doc, Some(h), "REPEAT_TO_STATE")
        && words.order.iter().any(|w| w == prop)
    {
        return Some(prop.to_owned());
    }
    let prev = prev?;
    let mut decls = org_syntax::todo_declarations(&doc.blocks);
    if decls.is_empty() {
        return (prev == "TODO" || prev == "DONE").then(|| "TODO".into());
    }
    decls.sort_by_key(|k| match k.key.to_ascii_lowercase().as_str() {
        "typ_todo" => 0,
        "todo" => 1,
        _ => 2,
    });
    for k in decls {
        let (open, done) = org_syntax::todo_line(&k.value.text);
        let mut seq = open.into_iter().chain(done);
        let Some(head) = seq.next() else {
            continue;
        };
        if head == prev || seq.any(|w| w == prev) {
            return Some(if k.key.eq_ignore_ascii_case("typ_todo") {
                prev.to_owned()
            } else {
                head
            });
        }
    }
    None
}

fn inactive_stamp(now: Moment) -> String {
    org_syntax::write_timestamp(&Timestamp {
        active: false,
        when: When::At(now),
        repeater: None,
        warning: None,
    })
}

fn format_state_note(done: &str, prev: Option<&str>, stamp: &str) -> String {
    let to = format!("\"{done}\"");
    let from = format!("\"{}\"", prev.unwrap_or(""));
    format!("- State {to:<12} from {from:<12} {stamp}")
}

fn find_property_line(text: &str, range: Range<usize>, key: &str) -> Option<Range<usize>> {
    let mut at = range.start;
    for line in text[range.clone()].split_inclusive('\n') {
        let body = line.trim_end_matches(['\r', '\n']);
        let trimmed = body.trim_start_matches([' ', '\t']);
        if let Some(rest) = trimmed.strip_prefix(':')
            && let Some((name, after)) = rest.split_once(':')
            && name.eq_ignore_ascii_case(key)
            && (after.is_empty() || after.starts_with([' ', '\t']))
        {
            return Some(at..at + body.len());
        }
        at += line.len();
    }
    None
}

fn skip_blank_lines(text: &str, mut at: usize) -> usize {
    while at < text.len() {
        let rest = &text[at..];
        let line_len = rest.find('\n').map_or(rest.len(), |n| n + 1);
        if rest[..line_len]
            .trim_matches([' ', '\t', '\r', '\n'])
            .is_empty()
        {
            at += line_len;
        } else {
            break;
        }
    }
    at
}

fn line_has_content(text: &str, at: usize) -> bool {
    let line = text[at..].split('\n').next().unwrap_or("");
    !line.trim_matches([' ', '\t', '\r']).is_empty()
}

fn skip_state_notes(text: &str, mut at: usize) -> (usize, bool) {
    let mut skipped = false;
    while at < text.len() {
        let rest = &text[at..];
        let line_len = rest.find('\n').map_or(rest.len(), |n| n + 1);
        let line = &rest[..line_len];
        if !is_state_note_line(line.trim_end_matches(['\r', '\n'])) {
            break;
        }
        skipped = true;
        at += line_len;
        if !line.ends_with('\n') {
            return (at, true);
        }
    }
    (at, skipped && at == text.len() && !text.ends_with('\n'))
}

fn is_state_note_line(line: &str) -> bool {
    let s = line.trim_start_matches([' ', '\t']);
    let Some(s) = s.strip_prefix('-') else {
        return false;
    };
    if !s.starts_with(' ') {
        return false;
    }
    let Some(s) = s.trim_start_matches(' ').strip_prefix("State ") else {
        return false;
    };
    let s = skip_quoted(s.trim_start_matches(' '));
    let Some(s) = s.trim_start_matches(' ').strip_prefix("from ") else {
        return false;
    };
    let s = skip_quoted(s.trim_start_matches(' ')).trim_start_matches(' ');
    org_syntax::parse_timestamp(s).is_some_and(|(t, _)| !t.active)
}

fn skip_quoted(s: &str) -> &str {
    if let Some(rest) = s.strip_prefix('"')
        && let Some(end) = rest.find('"')
        && !rest[..end].contains(char::is_whitespace)
    {
        return &rest[end + 1..];
    }
    s
}
