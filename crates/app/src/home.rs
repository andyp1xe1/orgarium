//! The dashboard: the banner, the notes opened lately, the listed notebooks, and ways to open or start a note. It
//! fills a window of its own at a bare launch, and sits in a note window behind its first note. See
//! `docs/notebooks.org`.
use crate::shell;
use gpui::{
    App, AppContext, Context, Entity, EventEmitter, FocusHandle, Focusable, PathPromptOptions,
    PromptLevel, SharedString, Task, TitlebarOptions, Window, WindowBounds, WindowDecorations,
    WindowOptions, px, size,
};
use runtime::CanonicalPath;
use std::io;
use std::path::{Path, PathBuf};

#[cfg(test)]
mod tests;
mod view;

/// How many recent notes the screen lists.
const SHOWN: usize = 8;

pub struct Home {
    /// In a note window, which takes the notes it opens; else a window of its own.
    embedded: bool,
    focus: FocusHandle,
    /// What the top shows: Orgarium's own banner, until a setting names another.
    banner: crate::banner::Banner,
    recent: Vec<PathBuf>,
    notebooks: Vec<PathBuf>,
    error: Option<SharedString>,
    _task: Option<Task<()>>,
}

/// Notes the dashboard opened while it sits in a note window: the window goes to the first, and the rest open in
/// windows of their own.
pub struct OpenNotes(pub Vec<CanonicalPath>);

impl EventEmitter<OpenNotes> for Home {}

impl Focusable for Home {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// What a path prompt is for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Ask {
    OpenFiles,
    AddNotebook,
    NewNote,
}

/// Bring the launch screen forward, opening it if no window shows it.
pub fn show(cx: &mut App) {
    // What a window shows now: a dashboard window becomes a note window once a note opens in it.
    let shows_home = |w: &gpui::AnyWindowHandle, cx: &mut App| {
        w.update(cx, |root, _, _| root.downcast::<Home>().is_ok())
            .unwrap_or(false)
    };
    let open = cx.windows().into_iter().find(|w| shows_home(w, cx));
    if let Some(home) = open
        && home
            .update(cx, |_, window, _| window.activate_window())
            .is_ok()
    {
        return;
    }
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(gpui::Bounds::centered(
            None,
            size(px(760.), px(680.)),
            cx,
        ))),
        titlebar: Some(TitlebarOptions {
            title: Some("Orgarium".into()),
            appears_transparent: true,
            ..Default::default()
        }),
        window_decorations: Some(WindowDecorations::Client),
        window_min_size: Some(size(px(420.), px(360.))),
        app_id: Some("orgarium".into()),
        ..Default::default()
    };
    match cx.open_window(options, |_, cx| cx.new(|cx| Home::new(false, cx))) {
        Ok(_) => cx.activate(true),
        Err(e) => crate::report(format_args!("could not open a window: {e}")),
    }
}

impl Home {
    /// A dashboard for a note window to show; it reports the notes it opens with [`OpenNotes`].
    pub fn embedded(cx: &mut App) -> Entity<Self> {
        cx.new(|cx| Home::new(true, cx))
    }

    fn new(embedded: bool, cx: &mut Context<Self>) -> Self {
        let mut home = Home {
            embedded,
            focus: cx.focus_handle(),
            banner: crate::banner::Banner::orgarium(),
            recent: Vec::new(),
            notebooks: Vec::new(),
            error: None,
            _task: None,
        };
        home.refresh(cx);
        home
    }

    /// Take the listed notebooks and the recent notes, keeping those still there, checked off the UI thread.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.notebooks = shell::listed(cx).to_vec();
        let recent = shell::recent_notes(cx);
        let read = runtime::spawn_io(cx, move || {
            let paths = recent.into_iter().map(|n| n.path.as_path().to_path_buf());
            paths.filter(|p| p.is_file()).take(SHOWN).collect()
        });
        self._task = Some(cx.spawn(async move |this, cx| {
            let recent = read.await;
            let _ = this.update(cx, |home, cx| {
                home.recent = recent;
                cx.notify();
            });
        }));
    }

    fn fail(&mut self, msg: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.error = Some(msg.into());
        cx.notify();
    }

    /// Open `paths`. In a note window, the window takes them. In a window of its own, this window becomes the first
    /// note's in place, and the rest open in windows of their own.
    fn open(&mut self, paths: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        let embedded = self.embedded;
        self._task = Some(cx.spawn_in(window, async move |this, cx| {
            let resolve = |path: PathBuf| move || CanonicalPath::resolve(&path);
            let mut notes = Vec::new();
            for path in paths {
                let Ok(found) = cx.update(|_, cx| runtime::spawn_io(cx, resolve(path))) else {
                    return;
                };
                notes.extend(found.await);
            }
            if notes.is_empty() {
                let _ = this.update(cx, |home, cx| home.fail("The note did not open.", cx));
                return;
            }
            if embedded {
                let _ = this.update(cx, |_, cx| cx.emit(OpenNotes(notes)));
                return;
            }
            let first = notes.remove(0);
            let elsewhere = cx.update(|window, cx| {
                notes.into_iter().for_each(|n| crate::open_or_focus(n, cx));
                let elsewhere = shell::focus_existing(&first, cx);
                if elsewhere {
                    window.remove_window();
                }
                elsewhere
            });
            if elsewhere.unwrap_or(true) {
                return;
            }
            let Ok(load) = cx.update(|_, cx| shell::load_note(first.clone(), false, cx)) else {
                return;
            };
            match load.await {
                Ok(loaded) => {
                    let _ = cx.update(|window, cx| {
                        let caret = shell::caret_of(&loaded.path, cx);
                        crate::turn_into_note(loaded, caret, window, cx)
                    });
                }
                Err(e) => {
                    let _ = this.update(cx, |home, cx| home.fail(format!("{first}: {e}"), cx));
                }
            }
        }));
    }

    /// Start an untitled note in `dir` and open it.
    fn new_note(&mut self, dir: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let make = runtime::spawn_io(cx, move || untitled_in(&dir));
        self._task = Some(cx.spawn_in(window, async move |this, cx| {
            let made = make.await;
            let _ = this.update_in(cx, |home, window, cx| match made {
                Ok(note) => home.open(vec![note], window, cx),
                Err(e) => home.fail(format!("The note was not made: {e}"), cx),
            });
        }));
    }

    /// List `dir` in the config as a notebook.
    fn add_notebook(&mut self, dir: PathBuf, cx: &mut Context<Self>) {
        self.change_listing(move |config| config.add_notebook(&dir).map(drop), cx);
    }

    /// Ask whether to take `dir` off the list of notebooks, and take it off if so. Its notes stay where they are.
    fn confirm_unlist(&mut self, dir: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let name = name_of(&dir);
        let answer = window.prompt(
            PromptLevel::Warning,
            &format!("Remove {name} from your notebooks?"),
            Some("Its folder and notes stay where they are. Only the list in config.toml changes."),
            &["Remove", "Cancel"],
            cx,
        );
        self._task = Some(cx.spawn(async move |this, cx| {
            if answer.await == Ok(0) {
                let unlist = move |config: &runtime::ConfigFile| unlist(config, &dir);
                let _ = this.update(cx, |home, cx| home.change_listing(unlist, cx));
            }
        }));
    }

    /// Edit the config's list of notebooks off the UI thread, then show the list it holds now.
    fn change_listing(
        &mut self,
        edit: impl FnOnce(&runtime::ConfigFile) -> io::Result<()> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        let Some(config) = shell::config_file(cx) else {
            return self.fail("There is no config to list notebooks in.", cx);
        };
        let change = runtime::spawn_io(cx, move || {
            edit(&config)?;
            Ok::<_, io::Error>(shell::read_listed(Some(&config)))
        });
        self._task = Some(cx.spawn(async move |this, cx| {
            let added = change.await;
            let _ = this.update(cx, |home, cx| match added {
                Ok(listed) => {
                    shell::set_listed(listed, cx);
                    home.error = None;
                    home.refresh(cx);
                }
                Err(e) => home.fail(e.to_string(), cx),
            });
        }));
    }

    /// Ask for files or a folder, then do what `ask` is for.
    fn ask(&mut self, ask: Ask, window: &mut Window, cx: &mut Context<Self>) {
        let files = ask == Ask::OpenFiles;
        let prompt = match ask {
            Ask::OpenFiles => "Open",
            Ask::AddNotebook => "Add notebook",
            Ask::NewNote => "Make the note here",
        };
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files,
            directories: !files,
            multiple: files,
            prompt: Some(prompt.into()),
        });
        self._task = Some(cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = chosen.await else {
                return;
            };
            let _ = this.update_in(cx, |home, window, cx| match (ask, paths.first()) {
                (Ask::OpenFiles, _) => home.open(paths, window, cx),
                (Ask::AddNotebook, Some(dir)) => home.add_notebook(dir.clone(), cx),
                (Ask::NewNote, Some(dir)) => home.new_note(dir.clone(), window, cx),
                (_, None) => {}
            });
        }));
    }
}

/// Take `dir` off the list in `config`. The config names a folder as the user wrote it and `dir` has its links
/// resolved, so each listed folder is resolved before they are compared.
fn unlist(config: &runtime::ConfigFile, dir: &Path) -> io::Result<()> {
    for listed in config.load()?.notebooks {
        if listed.path == dir || listed.path.canonicalize().is_ok_and(|p| p == dir) {
            config.remove_notebook(&listed.path)?;
        }
    }
    Ok(())
}

/// Make an empty note in `dir` named `untitled.org`, or `untitled-2.org` and on when that is taken.
pub(crate) fn untitled_in(dir: &Path) -> io::Result<PathBuf> {
    for n in 1..1000 {
        let name = match n {
            1 => "untitled.org".to_owned(),
            n => format!("untitled-{n}.org"),
        };
        let path = dir.join(name);
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(_) => return Ok(path),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "every untitled name is taken",
    ))
}

/// `path` for people: under the home folder as `~`.
fn shown(path: &Path) -> String {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" });
    match home.as_deref().and_then(|h| path.strip_prefix(h).ok()) {
        Some(rest) if rest.as_os_str().is_empty() => "~".into(),
        Some(rest) => format!("~{}{}", std::path::MAIN_SEPARATOR, rest.display()),
        None => path.display().to_string(),
    }
}

fn name_of(path: &Path) -> String {
    let name = path.file_stem().or(path.file_name());
    name.map_or_else(|| shown(path), |n| n.to_string_lossy().into_owned())
}
