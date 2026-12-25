pub mod commands;
pub mod cookies;
pub mod keys;
pub mod planning;
pub mod repeat;

pub type Case = (&'static str, String, &'static str, String);

pub type Exception = (Case, &'static str, &'static str);

pub fn case(commands: &'static str, text: &str, at: &'static str, status: &str) -> Case {
    (commands, text.to_owned(), at, status.to_owned())
}

pub fn ok(commands: &'static str, text: &str, at: &'static str) -> Case {
    let steps = commands.split(' ').count();
    case(commands, text, at, &vec!["ok"; steps].join(" "))
}

/// Org's `org-tags-column` of -77, as `string-width` counts.
pub fn aligned(head: &str, tags: &str) -> String {
    let pad = 77usize
        .saturating_sub(org_syntax::width(head) + tags.len())
        .max(1);
    format!("{head}{}{tags}", " ".repeat(pad))
}
