use super::settings::edit;
use gpui::{App, Task};
use runtime::{Config, ConfigFile, Query, Sources, Tab};
use std::path::PathBuf;

pub fn read_config() -> Option<Config> {
    read_config_in(ConfigFile::user())
}

pub(super) fn read_config_in(file: Option<ConfigFile>) -> Option<Config> {
    let config = match file?.load_existing() {
        Ok(Some(config)) => config,
        Ok(None) => return None,
        Err(e) => {
            crate::report(e);
            return None;
        }
    };
    for problem in &config.problems {
        crate::report(format!("config.toml: {problem}"));
    }
    let listed = config.listed_notebooks.into_iter();
    let real = |folder: PathBuf| runtime::resolve_folder(&folder);
    Some(Config {
        tabs: (config.tabs.into_iter())
            .filter_map(|tab| checked(tab, &real))
            .collect(),
        inbox: config.inbox.map(real),
        listed_notebooks: listed
            .map(|p| runtime::canonicalize(&p).unwrap_or(p))
            .collect(),
        problems: Vec::new(),
        ..config
    })
}

fn checked(tab: Tab, real: &impl Fn(PathBuf) -> PathBuf) -> Option<Tab> {
    if let Some(theme) = &tab.look().theme
        && note_page::theme::named(theme).is_none()
    {
        crate::report(format!(
            "config.toml: {}: theme {theme:?} is not one of {}",
            label(&tab),
            note_page::theme::names().join(", ")
        ));
    }
    resolved(tab, real)
}

fn label(tab: &Tab) -> String {
    match (tab, &tab.look().name) {
        (Tab::Notebook { root, .. }, _) => root.display().to_string(),
        (Tab::View { id, .. }, name) => name.clone().unwrap_or_else(|| id.clone()),
    }
}

fn resolved(tab: Tab, real: &impl Fn(PathBuf) -> PathBuf) -> Option<Tab> {
    Some(match tab {
        Tab::Notebook { root, look } => Tab::Notebook {
            root: runtime::canonicalize(&root).ok()?,
            look,
        },
        Tab::View {
            id,
            query,
            inbox,
            look,
        } => Tab::View {
            id,
            query: Query {
                sources: match query.sources {
                    Sources::Folders(f) => Sources::Folders(f.into_iter().map(real).collect()),
                    Sources::All => Sources::All,
                },
                ..query
            },
            inbox: inbox.map(real),
            look,
        },
    })
}

pub(super) fn list_folder(folder: PathBuf, cx: &App) -> Task<Result<PathBuf, String>> {
    let list = move |file: &ConfigFile| {
        file.add_notebook(&folder)?;
        runtime::canonicalize(&folder)
    };
    edit(list, cx)
}

pub(super) fn unlist(root: PathBuf, cx: &App) -> Task<Result<(), String>> {
    edit(move |file| file.remove_notebook(&root).map(drop), cx)
}
