use super::notebook_tree::Key;
use super::settings::{ConfigChanged, Settings};
use gpui::{App, Entity, Global};
use runtime::Config;
use runtime::spine::Key as Tab;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq)]
pub struct UiState {
    pub pinned: bool,
    pub width: f32,
    pub float_width: f32,
    pub(super) tabs: BTreeMap<String, TabState>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Side {
    pub sort: (Key, bool),
    pub tree: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct TabState {
    pub page: Side,
    pub drawer: Side,
}

impl Default for TabState {
    fn default() -> Self {
        TabState {
            page: Side {
                sort: (Key::Modified, true),
                tree: true,
            },
            drawer: Side {
                sort: (Key::Title, false),
                tree: true,
            },
        }
    }
}

impl TabState {
    pub(super) fn side(&mut self, drawer: bool) -> &mut Side {
        if drawer {
            &mut self.drawer
        } else {
            &mut self.page
        }
    }
}

impl Default for UiState {
    fn default() -> Self {
        UiState {
            pinned: false,
            width: 260.,
            float_width: 280.,
            tabs: BTreeMap::new(),
        }
    }
}

#[derive(Default)]
struct Kept {
    state: UiState,
    file: Option<PathBuf>,
}
impl Global for Kept {}

pub fn parse(text: &str) -> UiState {
    let mut state = UiState::default();
    for (key, value) in text.lines().filter_map(|l| l.split_once('=')) {
        match (key.trim(), value.trim()) {
            ("drawer", "pinned") => state.pinned = true,
            ("drawer", "floating") => state.pinned = false,
            ("drawer-width", w) => state.width = w.parse().unwrap_or(state.width),
            ("drawer-float-width", w) => state.float_width = w.parse().unwrap_or(state.float_width),
            ("tab", tab) => {
                if let Some((tab, drawer, side)) = parse_tab(tab) {
                    *state.tabs.entry(tab).or_default().side(drawer) = side;
                }
            }
            _ => {}
        }
    }
    state
}

fn parse_tab(text: &str) -> Option<(String, bool, Side)> {
    let mut parts = text.splitn(5, ' ');
    let drawer = match parts.next()? {
        "page" => false,
        "drawer" => true,
        _ => return None,
    };
    let name = parts.next()?;
    let key = KEYS.iter().find(|(_, n)| *n == name)?.0;
    let last_first = match parts.next()? {
        "asc" => false,
        "desc" => true,
        _ => return None,
    };
    let tree = match parts.next()? {
        "tree" => true,
        "list" => false,
        _ => return None,
    };
    let tab = parts.next().filter(|t| !t.is_empty())?;
    let side = Side {
        sort: (key, last_first),
        tree,
    };
    Some((tab.to_owned(), drawer, side))
}

const KEYS: [(Key, &str); 4] = [
    (Key::Title, "title"),
    (Key::Folder, "folder"),
    (Key::Tags, "tags"),
    (Key::Modified, "modified"),
];

pub fn render(state: &UiState) -> String {
    let drawer = if state.pinned { "pinned" } else { "floating" };
    let mut text = format!(
        "drawer = {drawer}\ndrawer-width = {}\ndrawer-float-width = {}\n",
        state.width.round(),
        state.float_width.round()
    );
    for (tab, kept) in &state.tabs {
        for (place, side) in [("page", kept.page), ("drawer", kept.drawer)] {
            let (key, last_first) = side.sort;
            let name = KEYS
                .iter()
                .find(|(k, _)| *k == key)
                .map_or("title", |(_, n)| n);
            let order = if last_first { "desc" } else { "asc" };
            let view = if side.tree { "tree" } else { "list" };
            text += &format!("tab = {place} {name} {order} {view} {tab}\n");
        }
    }
    text
}

pub(super) fn id(tab: &Tab) -> String {
    match tab {
        Tab::Home => "home".into(),
        Tab::Inbox => "inbox".into(),
        Tab::Notebook(root) => format!("notebook:{}", runtime::encode_path(root)),
        Tab::View(view) => format!("view:{view}"),
    }
}

pub(super) fn tab(tab: &Tab, cx: &App) -> TabState {
    let kept = cx.try_global::<Kept>();
    kept.and_then(|k| k.state.tabs.get(&id(tab)).copied())
        .unwrap_or_default()
}

pub(super) fn keep(tab: &Tab, drawer: bool, change: impl FnOnce(&mut Side), cx: &mut App) {
    let id = id(tab);
    update(|s| change(s.tabs.entry(id).or_default().side(drawer)), cx);
}

pub fn load(config: Option<&Config>, cx: &mut App) {
    load_from(runtime::default_ui_path(), config, cx);
}

fn load_from(file: Option<PathBuf>, config: Option<&Config>, cx: &mut App) {
    #[expect(clippy::disallowed_methods, reason = "#223")]
    let text = file.as_ref().and_then(|f| std::fs::read_to_string(f).ok());
    let state = text.as_deref().map(parse).unwrap_or_default();
    cx.set_global(Kept { state, file });
    if let Some(config) = config {
        prune(config, cx);
    }
}

#[cfg(test)]
pub(super) fn load_for_test(file: PathBuf, config: Option<&Config>, cx: &mut App) {
    load_from(Some(file), config, cx);
}

pub(super) fn subscribe(settings: &Entity<Settings>, cx: &mut App) {
    cx.subscribe(settings, |_, change: &ConfigChanged, cx| {
        prune(&change.now, cx);
    })
    .detach();
}

fn prune(config: &Config, cx: &mut App) {
    let notebooks = config.listed_notebooks.iter().cloned().map(Tab::Notebook);
    let views = config.listed_views.iter().cloned().map(Tab::View);
    let active = config.tabs.iter().map(|t| match t {
        runtime::Tab::Notebook { root, .. } => Tab::Notebook(root.clone()),
        runtime::Tab::View { id, .. } => Tab::View(id.clone()),
    });
    let built_in = [Tab::Home, Tab::Inbox].into_iter();
    let tabs = built_in.chain(notebooks).chain(views).chain(active);
    let ids: BTreeSet<String> = tabs.map(|t| id(&t)).collect();
    update(|s| s.tabs.retain(|tab, _| ids.contains(tab)), cx);
}

pub fn get(cx: &App) -> UiState {
    cx.try_global::<Kept>()
        .map(|k| k.state.clone())
        .unwrap_or_default()
}

pub fn update(change: impl FnOnce(&mut UiState), cx: &mut App) {
    let kept = cx.default_global::<Kept>();
    let mut state = kept.state.clone();
    change(&mut state);
    if state == kept.state {
        return;
    }
    let file = kept.file.clone();
    cx.global_mut::<Kept>().state = state.clone();
    if let Some(file) = file {
        let text = render(&state);
        runtime::spawn_io(cx, move || {
            if let Err(e) = runtime::write_state(&file, text.as_bytes()) {
                crate::report(format!("{}: {e}", file.display()));
            }
        })
        .detach();
    }
}
