//! As `org-set-regexps-and-options`.
use org_model::{Block, BlockKind, Document, DrawerBody, Keyword, LiteralKind};

pub fn todo_name(word: &str) -> &str {
    match word.find('(') {
        Some(open) if word.len() - open >= 2 && word.ends_with(')') => &word[..open],
        _ => word,
    }
}

pub fn todo_line(value: &str) -> (Vec<String>, Vec<String>) {
    let words: Vec<&str> = value.split_whitespace().collect();
    let names = |ws: &[&str]| -> Vec<String> {
        ws.iter()
            .filter(|w| **w != "|")
            .map(|w| todo_name(w))
            .filter(|n| !n.is_empty())
            .map(String::from)
            .collect()
    };
    let all = names(&words);
    let after = words
        .iter()
        .position(|w| *w == "|")
        .map(|bar| names(&words[bar + 1..]));
    let done = match after {
        Some(after) if !after.is_empty() => after,
        _ => all.last().cloned().into_iter().collect(),
    };
    let open = all.into_iter().filter(|n| !done.contains(n)).collect();
    (open, done)
}

pub fn todo_declarations(blocks: &[Block]) -> Vec<Keyword> {
    crate::keywords::keywords(blocks, declares)
}

fn declares(k: &Keyword) -> bool {
    ["todo", "seq_todo", "typ_todo"]
        .iter()
        .any(|t| k.key.eq_ignore_ascii_case(t))
}

/// Org reads every `#+TYP_TODO:`, then `#+TODO:`, then `#+SEQ_TODO:`, each in file order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TodoKeywords {
    pub open: Vec<String>,
    pub done: Vec<String>,
    pub order: Vec<String>,
}

impl TodoKeywords {
    pub fn of(doc: &Document) -> Self {
        Self::declared(&doc.blocks).unwrap_or_else(|| Self {
            open: vec!["TODO".into()],
            done: vec!["DONE".into()],
            order: vec!["TODO".into(), "DONE".into()],
        })
    }

    pub fn declared(blocks: &[Block]) -> Option<Self> {
        let declarations = todo_declarations(blocks);
        if declarations.is_empty() {
            return None;
        }
        let (mut open, mut done, mut order) = (Vec::new(), Vec::new(), Vec::new());
        let rank = |k: &Keyword| match k.key.to_ascii_lowercase().as_str() {
            "typ_todo" => 0,
            "todo" => 1,
            _ => 2,
        };
        let mut declarations = declarations;
        declarations.sort_by_key(rank);
        for k in declarations {
            let (o, d) = todo_line(&k.value.text);
            order.extend(o.iter().chain(&d).cloned());
            open.extend(o);
            done.extend(d);
        }
        Some(Self { open, done, order })
    }

    pub fn words(&self) -> Vec<String> {
        self.order.clone()
    }

    /// As `org-todo` with `right` and `left`.
    pub fn next(&self, current: Option<&str>, forward: bool) -> Option<String> {
        let all: Vec<&String> = self.order.iter().collect();
        let at = current.and_then(|c| all.iter().position(|k| *k == c));
        let n = all.len() as isize + 1;
        let i = at.map_or(0, |i| i as isize + 1);
        let next = (i + if forward { 1 } else { -1 }).rem_euclid(n);
        (next > 0).then(|| all[next as usize - 1].clone())
    }

    pub fn is_done(&self, keyword: &str) -> bool {
        self.done.iter().any(|d| d == keyword)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suffixes_go_only_when_complete() {
        assert_eq!(todo_name("WAIT(w@/!)"), "WAIT");
        assert_eq!(todo_name("E(f)(g)"), "E");
        assert_eq!(todo_name("WAIT("), "WAIT(");
        assert_eq!(todo_name("("), "(");
        assert_eq!(todo_name("X(y)z"), "X(y)z");
        assert_eq!(todo_name("(x)"), "");
    }

    #[test]
    fn bars_split_only_as_whole_words_and_never_become_states() {
        let line = |v: &str| todo_line(v);
        assert_eq!(
            line("TODO(t)| DONE"),
            (vec!["TODO(t)|".into()], vec!["DONE".into()])
        );
        assert_eq!(line("A B"), (vec!["A".into()], vec!["B".into()]));
        assert_eq!(
            line("A | B | C"),
            (vec!["A".into()], vec!["B".into(), "C".into()])
        );
        assert_eq!(line("A |"), (vec![], vec!["A".into()]));
        assert_eq!(line("| |"), (vec![], vec![]));
        assert_eq!(line(""), (vec![], vec![]));
    }
}
