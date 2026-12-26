use super::registry::{Notebooks, left, notebooks_mut, open_notes, store};
use gpui::{App, AsyncApp, Global, PromptLevel, Task};
use runtime::{CanonicalPath, QuitSignal, SaveError};
use std::cell::Cell;
use std::rc::Rc;

fn flush_recent(cx: &mut App) -> Option<Task<()>> {
    for (_, shell) in open_notes(None, cx) {
        let (path, caret) = (shell.read(cx).path.clone(), shell.read(cx).caret(cx));
        left(&path, caret, cx);
    }
    super::recent_notes::flush(cx)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Ask {
    Window,
    WindowAndTerminal,
    Nobody,
}

enum Choice {
    KeepMine,
    Retry,
    Discard,
    Cancel,
}

pub(super) async fn save_or_ask(
    paths: Vec<CanonicalPath>,
    ask: Ask,
    cx: &mut AsyncApp,
) -> Option<Vec<CanonicalPath>> {
    let mut unsaved = Vec::new();
    loop {
        let todo = paths
            .iter()
            .filter(|p| !unsaved.contains(*p))
            .cloned()
            .collect();
        let flush = cx.update(|cx| store(cx).update(cx, |s, cx| s.flush(todo, false, false, cx)));
        let Err((path, err)) = flush.await else {
            return Some(unsaved);
        };
        match choose(&path, &err, ask, cx).await {
            Choice::KeepMine => {
                let keep = cx
                    .update(|cx| store(cx).update(cx, |s, cx| s.flush_one(&path, true, false, cx)));
                let _ = keep.await;
            }
            Choice::Retry => {}
            Choice::Discard => unsaved.push(path),
            Choice::Cancel => return None,
        }
    }
}

async fn choose(path: &CanonicalPath, err: &SaveError, ask: Ask, cx: &mut AsyncApp) -> Choice {
    if ask == Ask::Nobody {
        return Choice::Discard;
    }
    let name = path.file_stem();
    let conflict = matches!(err, SaveError::Conflict);
    let (message, detail, answers) = if conflict {
        (
            format!("{name} changed on disk"),
            "Keep mine overwrites the file. Discard mine leaves it as it is on disk.".to_owned(),
            ["Keep mine", "Discard mine", "Cancel"],
        )
    } else {
        (
            format!("Couldn't save {name}"),
            err.to_string(),
            ["Try again", "Discard mine", "Cancel"],
        )
    };
    if ask == Ask::WindowAndTerminal {
        crate::report(format_args!(
            "{message}. Choose in the window, or press Ctrl-C again to quit without saving it."
        ));
    }
    let answer = cx.update(|cx| {
        let (handle, _) = open_notes(None, cx)
            .into_iter()
            .find(|(_, s)| s.read(cx).path == *path)?;
        handle
            .update(cx, |_, window, cx| {
                window.activate_window();
                window.prompt(PromptLevel::Warning, &message, Some(&detail), &answers, cx)
            })
            .ok()
    });
    let Some(answer) = answer else {
        return Choice::Discard;
    };
    match answer.await {
        Ok(0) if conflict => Choice::KeepMine,
        Ok(0) => Choice::Retry,
        Ok(1) => Choice::Discard,
        _ => Choice::Cancel,
    }
}

struct ExitStatus(Rc<Cell<i32>>);
impl Global for ExitStatus {}

pub fn watch_exit_status(cell: Rc<Cell<i32>>, cx: &mut App) {
    cx.set_global(ExitStatus(cell));
}

fn quitting(cx: &App) -> bool {
    cx.try_global::<Notebooks>()
        .is_some_and(|n| n.quit_task.is_some())
}

fn finish_quit(status: i32, cx: &mut App) {
    #[cfg(test)]
    if cx.has_global::<Notebooks>() {
        cx.global_mut::<Notebooks>().quit_count += 1;
    }
    if let Some(cell) = cx.try_global::<ExitStatus>() {
        cell.0.set(status);
    }
    cx.quit();
}

pub fn request_quit(cx: &mut App) {
    start_quit(Ask::Window, 0, cx);
}

pub fn quit_on_signal(signal: QuitSignal, cx: &mut App) {
    let status = signal.exit_status();
    match signal {
        QuitSignal::Interrupt if quitting(cx) => finish_quit(status, cx),
        QuitSignal::Interrupt => start_quit(Ask::WindowAndTerminal, status, cx),
        QuitSignal::Terminate => start_quit(Ask::Nobody, status, cx),
    }
}

fn start_quit(ask: Ask, status: i32, cx: &mut App) {
    if ask != Ask::Nobody && quitting(cx) {
        return;
    }
    let shells = open_notes(None, cx);
    for (handle, shell) in &shells {
        let page = shell.read(cx).page.clone();
        let _ = handle.update(cx, |_, window, cx| {
            page.update(cx, |p, cx| p.dismiss_overlays(window, cx));
        });
    }
    let paths = shells
        .iter()
        .map(|(_, s)| s.read(cx).path.clone())
        .collect();
    let task = cx.spawn(async move |cx| {
        let Some(unsaved) = save_or_ask(paths, ask, cx).await else {
            cx.update(|cx| {
                if let Some(n) = notebooks_mut(cx) {
                    n.quit_task = None;
                }
            });
            return;
        };
        cx.update(|cx| {
            store(cx).update(cx, |s, _| unsaved.iter().for_each(|p| s.discard(p)));
        });
        if let Some(written) = cx.update(flush_recent) {
            written.await;
        }
        cx.update(|cx| super::settings::flush(cx)).await;
        cx.update(|cx| finish_quit(status, cx));
    });
    match notebooks_mut(cx) {
        Some(n) => n.quit_task = Some(task),
        None => task.detach(),
    }
}

/// GPUI gives this 200 ms, and it cannot ask or cancel.
pub(super) fn save_on_exit(cx: &mut App) -> impl Future<Output = ()> + use<> {
    let notes = store(cx).read(cx).write_on_exit(cx);
    let config = super::settings::flush(cx);
    async move {
        notes.await;
        config.await;
    }
}
