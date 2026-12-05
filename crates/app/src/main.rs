//! Orgarium: open an Org note and edit it.
mod banner;
mod cli;
#[cfg(test)]
mod cli_tests;
mod home;
mod launch;
mod licenses;
mod shell;

use gpui::{
    App, AppContext, Bounds, Global, KeyBinding, QuitMode, Task, TitlebarOptions, Window,
    WindowBounds, WindowDecorations, WindowOptions, px, size,
};
use runtime::{CanonicalPath, InstanceGuard, InstanceRole, Request, SingleInstance};
use shell::{GoBack, GoForward, Quit, SaveNow, Shell};
use std::path::PathBuf;

struct PrimaryLock(InstanceGuard);
impl Global for PrimaryLock {}

/// Print a message on stderr. Unlike `eprintln!`, it cannot panic once the terminal that started the app is gone.
pub(crate) fn report(msg: impl std::fmt::Display) {
    report_to(std::io::stderr(), msg);
}

fn report_to(mut out: impl std::io::Write, msg: impl std::fmt::Display) {
    let _ = writeln!(out, "orgarium: {msg}");
}

fn fail(msg: impl std::fmt::Display) -> ! {
    eprintln!("orgarium: {msg}");
    std::process::exit(2);
}

/// The notes named on the command line, with symbolic links resolved; a note that is not there ends the launch.
fn resolve_notes(notes: Vec<PathBuf>) -> Vec<CanonicalPath> {
    let resolve = |path: &PathBuf| {
        CanonicalPath::resolve(path).unwrap_or_else(|e| {
            eprintln!("orgarium: {}: {e}", path.display());
            std::process::exit(1)
        })
    };
    notes.iter().map(resolve).collect()
}

/// A launch with nothing to open, while the app runs: bring its frontmost window forward as it is, or show the
/// dashboard when no window is open.
fn come_forward(cx: &mut App) {
    let stack = cx.window_stack().and_then(|s| s.into_iter().next());
    let front = stack.or_else(|| cx.windows().into_iter().last());
    match front {
        Some(w)
            if w.update(cx, |_, window, _| window.activate_window())
                .is_ok() =>
        {
            cx.activate(true)
        }
        _ => home::show(cx),
    }
}

fn main() {
    let launch = match cli::parse(std::env::args_os().skip(1)) {
        Ok(cli::Command::Open(launch)) => launch,
        Ok(cli::Command::Licenses) => return print!("{}", licenses::text()),
        Ok(cli::Command::Help) => return print!("{}", cli::HELP),
        Ok(cli::Command::Quit) if SingleInstance::ask_to_quit() => return,
        Ok(cli::Command::Quit) => {
            report("not running");
            std::process::exit(1)
        }
        Err(e) => fail(format_args!("{e}\n{}", cli::USAGE)),
    };
    let paths = resolve_notes(launch.notes);
    let daemon = launch.daemon;
    let standalone = std::env::var_os("ORGARIUM_STANDALONE").is_some();
    if !launch.foreground && !standalone {
        let flags: &[&str] = if daemon { &["-d"] } else { &[] };
        std::process::exit(launch::in_background(flags, &paths));
    }
    let primary = if standalone {
        None
    } else {
        match SingleInstance::acquire(&paths) {
            InstanceRole::HandedOff if paths.is_empty() && SingleInstance::ask_show() => {
                return report("already running, brought it forward");
            }
            InstanceRole::HandedOff => return report("already running, opened the notes there"),
            InstanceRole::Primary { guard, incoming } => Some((guard, incoming)),
            InstanceRole::Standalone => None,
        }
    };
    let config = runtime::ConfigFile::user();
    let listed = shell::read_listed(config.as_ref());
    let recent = runtime::default_recent_path()
        .and_then(|f| runtime::load_recent(&f).ok())
        .unwrap_or_default();
    let (url_tx, url_rx) = async_channel::unbounded::<PathBuf>();
    let status = std::rc::Rc::new(std::cell::Cell::new(0));
    let app = gpui_platform::application();
    app.on_open_urls(move |urls| {
        for path in urls.iter().filter_map(|u| parse_open_url(u)) {
            let _ = url_tx.try_send(path);
        }
    });
    let (watched, failed) = (status.clone(), status.clone());
    app.run(move |cx: &mut App| {
        init(cx);
        // Questions such as "Remove this notebook?" in the app's own dialog, not the platform's or GPUI's.
        ui_kit::prompt::install(|_| note_page::style::palette(), cx);
        shell::set_listed(listed, cx);
        shell::set_config(config, cx);
        shell::set_recent(recent, cx);
        shell::watch_exit_status(watched, cx);
        if daemon {
            cx.set_quit_mode(QuitMode::Explicit);
        }
        match runtime::QuitSignals::listen() {
            Ok(mut signals) => cx
                .spawn(async move |cx| {
                    while let Some(signal) = signals.recv().await {
                        cx.update(|cx| shell::quit_on_signal(signal, cx));
                    }
                })
                .detach(),
            Err(e) => report(format_args!("not listening for Ctrl-C: {e}")),
        }
        if let Some((guard, incoming)) = primary {
            cx.set_global(PrimaryLock(guard));
            cx.spawn(async move |cx| {
                while let Ok(request) = incoming.recv().await {
                    cx.update(|cx| match request {
                        Request::Open(path) => open_or_focus(path, cx),
                        Request::Quit => shell::request_quit(cx),
                        Request::Show => come_forward(cx),
                    });
                }
            })
            .detach();
        }
        cx.spawn(async move |cx| {
            while let Ok(path) = url_rx.recv().await {
                let task =
                    cx.update(|cx| runtime::spawn_io(cx, move || CanonicalPath::resolve(&path)));
                if let Ok(canon) = task.await {
                    cx.update(|cx| open_or_focus(canon, cx));
                }
            }
        })
        .detach();
        cx.spawn(async move |cx| {
            let (named, mut opened) = (!paths.is_empty(), false);
            for path in paths {
                opened |= cx.update(|cx| open_or_focus_at(path, cx)).await;
            }
            cx.update(|cx| {
                // Notes named on the command line that do not open are an error; with none named, the dashboard
                // offers what to open.
                if named && !opened && !daemon {
                    failed.set(1);
                    return cx.quit();
                }
                if !named && !daemon {
                    home::show(cx);
                }
                if opened {
                    cx.activate(true);
                }
                if let Some(lock) = cx.try_global::<PrimaryLock>() {
                    lock.0.mark_ready();
                }
            });
        })
        .detach();
    });
    match status.get() {
        0 => {}
        status => std::process::exit(status),
    }
}

/// Focus an existing window already showing `path`, or read the note and notebook root off-thread and open a window.
pub(crate) fn open_or_focus(path: CanonicalPath, cx: &mut App) {
    open_or_focus_at(path, cx).detach();
}

/// Unified off-thread opener for launch, the dashboard, IPC, and macOS open-URL events (reads each note once). A
/// note opens where its caret was when it was last seen.
pub(crate) fn open_or_focus_at(path: CanonicalPath, cx: &mut App) -> Task<bool> {
    if shell::focus_existing(&path, cx) {
        return Task::ready(true);
    }
    let caret = shell::caret_of(&path, cx);
    let load = shell::load_note(path.clone(), false, cx);
    cx.spawn(async move |cx| match load.await {
        Ok(loaded) => cx.update(|cx| {
            if shell::focus_existing(&loaded.path, cx) {
                return true;
            }
            match open_window_with(loaded, caret, cx) {
                Ok(()) => {
                    cx.activate(true);
                    true
                }
                Err(e) => {
                    report(e);
                    false
                }
            }
        }),
        Err(e) => {
            report(format_args!("{path}: {e}"));
            false
        }
    })
}

fn open_window_with(
    loaded: shell::LoadedNote,
    caret: Option<usize>,
    cx: &mut App,
) -> Result<(), String> {
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            None,
            size(px(980.), px(840.)),
            cx,
        ))),
        titlebar: Some(TitlebarOptions {
            title: Some("Orgarium".into()),
            appears_transparent: true,
            ..Default::default()
        }),
        window_decorations: Some(WindowDecorations::Client),
        window_min_size: Some(size(px(360.), px(240.))),
        app_id: Some("orgarium".into()),
        ..Default::default()
    };
    cx.open_window(options, |window, cx| {
        let shell =
            cx.new(|cx| Shell::new(loaded.path, loaded.scope, loaded.base, caret, window, cx));
        guard_close(&shell, window, cx);
        shell
    })
    .map(|_| ())
    .map_err(|e| format!("could not open a window: {e}"))
}

/// Show `loaded` in `window` in place of what it shows: the dashboard of a bare launch becomes a note window, with
/// no new window and nothing moving.
pub(crate) fn turn_into_note(
    loaded: shell::LoadedNote,
    caret: Option<usize>,
    window: &mut Window,
    cx: &mut App,
) {
    let shell = window.replace_root(cx, |window, cx| {
        Shell::new(loaded.path, loaded.scope, loaded.base, caret, window, cx)
    });
    guard_close(&shell, window, cx);
}

/// When the window manager closes the window, ask the note to close as its close button does: saving first.
fn guard_close(shell: &gpui::Entity<Shell>, window: &mut Window, cx: &mut App) {
    let weak = shell.downgrade();
    window.on_window_should_close(cx, move |w, cx| {
        weak.update(cx, |s, cx| s.request_close(w, cx))
            .unwrap_or(true)
    });
}

fn init(cx: &mut App) {
    shell::init_store(cx);
    note_page::init(cx);
    let m = if cfg!(target_os = "macos") {
        "cmd"
    } else {
        "ctrl"
    };
    let [back, forward] = shell::header::step_keys(cfg!(target_os = "macos"));
    cx.bind_keys([
        KeyBinding::new(&format!("{m}-q"), Quit, None),
        KeyBinding::new(&format!("{m}-s"), SaveNow, None),
        KeyBinding::new(back, GoBack, None),
        KeyBinding::new(forward, GoForward, None),
    ]);
    shell::header::bind_keys(cx);
}

/// Convert a `file://` URL or raw filesystem path delivered by macOS `on_open_urls` into a `PathBuf`.
pub(crate) fn parse_open_url(raw: &str) -> Option<PathBuf> {
    if let Some(rest) = raw.strip_prefix("file://") {
        let rest = rest.split(['?', '#']).next().unwrap_or(rest);
        let path_part = rest.strip_prefix("localhost").unwrap_or(rest);
        #[cfg(windows)]
        let path_part = path_part
            .strip_prefix('/')
            .filter(|s| s.as_bytes().get(1) == Some(&b':'))
            .unwrap_or(path_part);
        return runtime::decode_path(path_part);
    }
    (!raw.is_empty() && !raw.contains("://")).then(|| PathBuf::from(raw))
}
