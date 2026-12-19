mod act;
mod fold;
mod format;
mod link;
mod lint;
mod outline;

pub use act::{Action, act, actions};
pub use fold::folds;
pub use format::format;
pub use link::link_at;
pub use lint::{Finding, lint};
pub use outline::{Section, outline};

use std::ops::Range;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    pub range: Range<usize>,
    pub text: String,
}

impl Edit {
    pub fn between(old: &str, new: &str) -> Option<Edit> {
        if old == new {
            return None;
        }
        let mut start = old
            .bytes()
            .zip(new.bytes())
            .take_while(|(a, b)| a == b)
            .count();
        while !(old.is_char_boundary(start) && new.is_char_boundary(start)) {
            start -= 1;
        }
        let room = old.len().min(new.len()) - start;
        let mut tail = old
            .bytes()
            .rev()
            .zip(new.bytes().rev())
            .take(room)
            .take_while(|(a, b)| a == b)
            .count();
        while !(old.is_char_boundary(old.len() - tail) && new.is_char_boundary(new.len() - tail)) {
            tail -= 1;
        }
        Some(Edit {
            range: start..old.len() - tail,
            text: new[start..new.len() - tail].to_owned(),
        })
    }
}
