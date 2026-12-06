//! What the window's frame keeps between launches: whether the drawer docks beside a note, and how wide it is.
//! One `key = value` line each, in the state folder; a line that does not read is left out.
use gpui::{App, Global};
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UiState {
    pub pinned: bool,
    pub width: f32,
}

impl Default for UiState {
    fn default() -> Self {
        UiState {
            pinned: false,
            width: 260.,
        }
    }
}

#[derive(Default)]
struct Kept {
    state: UiState,
    /// None until a launch reads it, as in most tests: kept in memory only.
    file: Option<PathBuf>,
}
impl Global for Kept {}

/// `text` as the file holds it.
pub fn parse(text: &str) -> UiState {
    let mut state = UiState::default();
    for (key, value) in text.lines().filter_map(|l| l.split_once('=')) {
        match (key.trim(), value.trim()) {
            ("drawer", "pinned") => state.pinned = true,
            ("drawer", "floating") => state.pinned = false,
            ("drawer-width", w) => state.width = w.parse().unwrap_or(state.width),
            _ => {}
        }
    }
    state
}

pub fn render(state: &UiState) -> String {
    let drawer = if state.pinned { "pinned" } else { "floating" };
    format!(
        "drawer = {drawer}\ndrawer-width = {}\n",
        state.width.round()
    )
}

/// Read the user's file at launch.
pub fn load(cx: &mut App) {
    load_from(runtime::default_ui_path(), cx);
}

fn load_from(file: Option<PathBuf>, cx: &mut App) {
    let text = file.as_ref().and_then(|f| std::fs::read_to_string(f).ok());
    let state = text.as_deref().map(parse).unwrap_or_default();
    cx.set_global(Kept { state, file });
}

#[cfg(test)]
pub(super) fn load_for_test(file: PathBuf, cx: &mut App) {
    load_from(Some(file), cx);
}

pub fn get(cx: &App) -> UiState {
    cx.try_global::<Kept>().map(|k| k.state).unwrap_or_default()
}

/// Keep `change` from now on, written in the background, if it changes anything.
pub fn update(change: impl FnOnce(&mut UiState), cx: &mut App) {
    let kept = cx.default_global::<Kept>();
    let mut state = kept.state;
    change(&mut state);
    if state == kept.state {
        return;
    }
    let file = kept.file.clone();
    cx.global_mut::<Kept>().state = state;
    if let Some(file) = file {
        let text = render(&state);
        runtime::spawn_io(cx, move || {
            if let Some(dir) = file.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            if let Err(e) = runtime::atomic_write(&file, text.as_bytes()) {
                crate::report(format!("{}: {e}", file.display()));
            }
        })
        .detach();
    }
}
