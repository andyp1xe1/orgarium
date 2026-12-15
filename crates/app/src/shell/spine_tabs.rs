use super::settings::config;
use super::shown;
use gpui::App;
use note_page::theme::{self, Theme};
use runtime::spine::{Name, Tab};
use std::path::Path;

pub(super) fn spine(cx: &App) -> Vec<Tab> {
    runtime::spine::spine(&config(cx))
}

pub(super) fn name(tab: &Tab, home: Option<&Path>) -> String {
    match tab.name() {
        Name::Home => "Home".to_owned(),
        Name::Text(name) => name,
        Name::Notebook(root) => shown::notebook(root, &Default::default(), home),
    }
}

pub(super) fn theme(tab: &Tab, spine: &[Tab]) -> Theme {
    let Some(user) = tab.user() else {
        return Theme::warm();
    };
    let named = user.look().theme.as_deref().and_then(theme::named);
    named.unwrap_or_else(|| match (user, tab.borrows(spine)) {
        (runtime::Tab::Notebook { root, .. }, _) => {
            let folder = root.file_name().map(|n| n.to_string_lossy());
            theme::for_folder(&folder.unwrap_or_default())
        }
        (runtime::Tab::View { .. }, Some(notebook)) => theme(&notebook, spine),
        (runtime::Tab::View { id, look, .. }, None) => {
            theme::for_folder(look.name.as_deref().unwrap_or(id))
        }
    })
}
