//! Start the app in the background and give the terminal back.
use runtime::{CanonicalPath, SingleInstance};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const START_TIMEOUT: Duration = Duration::from_secs(10);
const POLL: Duration = Duration::from_millis(50);

/// How a start in the background ended.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Started {
    /// An app has its windows open, either the one just started or one that won the race to start.
    Running,
    /// The started app exited with an error before its windows opened.
    Failed,
    TimedOut,
}

/// Hand `open` to the running app, or with nothing to open ask it for the launch screen; else start one in the
/// background with `flags` and `notes` and wait until it is up.
pub(crate) fn in_background(
    flags: &[&str],
    notes: &[CanonicalPath],
    open: &[CanonicalPath],
) -> i32 {
    let handed = match open {
        [] => SingleInstance::ask_home(),
        open => SingleInstance::open_in_running(open),
    };
    if handed {
        return 0;
    }
    let Some(log) = runtime::default_log_path() else {
        crate::report("no folder for the log, run with -f");
        return 1;
    };
    let mut child = match spawn(flags, notes, &log) {
        Ok(child) => child,
        Err(e) => {
            crate::report(format_args!("could not start in the background: {e}"));
            return 1;
        }
    };
    let exited = || child.try_wait().ok().flatten().map(|s| s.success());
    match wait_for(exited, SingleInstance::is_ready, START_TIMEOUT) {
        Started::Running => 0,
        Started::Failed => {
            crate::report(format_args!(
                "could not start, the log is {}",
                log.display()
            ));
            print_tail(&log);
            1
        }
        Started::TimedOut => {
            crate::report(format_args!(
                "no answer after {START_TIMEOUT:?}, the log is {}",
                log.display()
            ));
            1
        }
    }
}

fn spawn(
    flags: &[&str],
    notes: &[CanonicalPath],
    log: &Path,
) -> std::io::Result<std::process::Child> {
    if let Some(dir) = log.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let out = std::fs::File::create(log)?;
    let mut cmd = Command::new(std::env::current_exe()?);
    cmd.arg("-f")
        .args(flags)
        .arg("--")
        .args(notes.iter().map(CanonicalPath::as_path))
        .current_dir("/")
        .stdin(Stdio::null())
        .stdout(out.try_clone()?)
        .stderr(out);
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut cmd, 0);
    #[cfg(windows)]
    {
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        std::os::windows::process::CommandExt::creation_flags(
            &mut cmd,
            DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP,
        );
    }
    cmd.spawn()
}

/// Poll until the started app is up, exits, or `timeout` passes. `exited` gives whether the exit was a success.
pub(crate) fn wait_for(
    mut exited: impl FnMut() -> Option<bool>,
    mut answers: impl FnMut() -> bool,
    timeout: Duration,
) -> Started {
    let deadline = Instant::now() + timeout;
    loop {
        match exited() {
            Some(true) => return Started::Running,
            Some(false) => return Started::Failed,
            None if answers() => return Started::Running,
            None if Instant::now() >= deadline => return Started::TimedOut,
            None => std::thread::sleep(POLL),
        }
    }
}

fn print_tail(log: &Path) {
    let text = std::fs::read_to_string(log).unwrap_or_default();
    let lines: Vec<_> = text.lines().collect();
    for line in &lines[lines.len().saturating_sub(10)..] {
        eprintln!("  {line}");
    }
}
