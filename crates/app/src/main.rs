//! Orgarium: open an Org note and edit it.
// The Windows GUI build opens no console. The console build, on the PATH, starts it.
#![cfg_attr(
    all(windows, feature = "windows-gui", not(test)),
    windows_subsystem = "windows"
)]
mod cli;
#[cfg(test)]
mod cli_tests;
mod launch;
mod licenses;
mod shell;

use gpui::{App, Global, KeyBinding, QuitMode, Task};
use runtime::{CanonicalPath, InstanceGuard, InstanceRole, Request, SingleInstance};
use shell::{GoBack, GoForward, GoHome, Quit, SaveNow, ToggleDrawer};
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

/// The notes a launch names, resolved. With none, and no `-d`, the launch shows the dashboard.
fn initial_notes(notes: Vec<PathBuf>) -> Vec<CanonicalPath> {
    notes
        .iter()
        .map(|path| {
            CanonicalPath::resolve(path).unwrap_or_else(|e| {
                eprintln!("orgarium: {}: {e}", path.display());
                std::process::exit(1)
            })
        })
        .collect()
}

fn main() {
    let launch = match cli::parse(std::env::args_os().skip(1)) {
        Ok(cli::Command::Open(launch)) => launch,
        Ok(cli::Command::Licenses) => return print!("{}", licenses::text()),
        Ok(cli::Command::Help) => return print!("{}", cli::HELP),
        Ok(cli::Command::Version) => {
            return println!("orgarium {}", env!("CARGO_PKG_VERSION"));
        }
        Ok(cli::Command::Quit) if SingleInstance::ask_to_quit() => return,
        Ok(cli::Command::Quit) => {
            report("not running");
            std::process::exit(1)
        }
        Err(e) => fail(format_args!("{e}\n{}", cli::USAGE)),
    };
    let recent = shell::read_recent();
    let paths = initial_notes(launch.notes);
    let daemon = launch.daemon;
    let dashboard = paths.is_empty() && !daemon;
    if daemon && paths.is_empty() && SingleInstance::is_ready() {
        return report("already running");
    }
    let standalone = std::env::var_os("ORGARIUM_STANDALONE").is_some();
    // The GUI build has no terminal to give back, so it always runs in the foreground.
    let foreground = launch.foreground || cfg!(all(windows, feature = "windows-gui"));
    if !foreground && !standalone {
        let flags: &[&str] = if daemon { &["-d"] } else { &[] };
        std::process::exit(launch::in_background(flags, &paths, &paths));
    }
    let primary = if standalone {
        None
    } else {
        match SingleInstance::acquire(&paths) {
            InstanceRole::HandedOff if dashboard => {
                return report("already running, showed the dashboard there");
            }
            InstanceRole::HandedOff => return report("already running, opened the notes there"),
            InstanceRole::Primary { guard, incoming } => Some((guard, incoming)),
            InstanceRole::Standalone => None,
        }
    };
    let listed = shell::read_listed();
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
        shell::set_listed(listed, cx);
        shell::set_recent(recent, cx);
        shell::ui_state::load(cx);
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
                        Request::Show => shell::show_dashboard(cx),
                        Request::Quit => shell::request_quit(cx),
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
            let mut opened = dashboard && cx.update(open_dashboard);
            for path in paths {
                opened |= cx
                    .update(|cx| open_or_focus_at(path, None, false, cx))
                    .await;
            }
            cx.update(|cx| {
                if !opened && !daemon {
                    failed.set(1);
                    return cx.quit();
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
    open_or_focus_at(path, None, false, cx).detach();
}

/// Open a note off-thread for launch, IPC, and open-URL events, at `caret` or else where it was left.
pub(crate) fn open_or_focus_at(
    path: CanonicalPath,
    caret: Option<usize>,
    require_existing: bool,
    cx: &mut App,
) -> Task<bool> {
    if shell::focus_existing(&path, cx) {
        return Task::ready(true);
    }
    let load = shell::load_note(path.clone(), require_existing, cx);
    cx.spawn(async move |cx| match load.await {
        Ok(loaded) => cx.update(|cx| {
            if shell::focus_existing(&loaded.path, cx) {
                return true;
            }
            let caret = caret.or_else(|| shell::caret_of(&loaded.path, cx));
            match shell::open_note_window(loaded, caret, cx) {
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
            if !require_existing || e.kind() != std::io::ErrorKind::NotFound {
                report(format_args!("{path}: {e}"));
            }
            false
        }
    })
}

/// Open a window on the dashboard. False, and reported, if the window does not open.
fn open_dashboard(cx: &mut App) -> bool {
    match shell::open_dashboard_window(cx) {
        Ok(()) => {
            cx.activate(true);
            true
        }
        Err(e) => {
            report(e);
            false
        }
    }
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
        KeyBinding::new(
            shell::header::home_key(cfg!(target_os = "macos")),
            GoHome,
            None,
        ),
        KeyBinding::new(
            shell::header::drawer_key(cfg!(target_os = "macos")),
            ToggleDrawer,
            None,
        ),
    ]);
    shell::bind_keys(cx);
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
