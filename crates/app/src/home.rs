//! The launch screen: the banner, the notes opened lately, the listed notebooks, and ways to open or start a note.
//! See `docs/notebooks.org`.
use crate::shell::{self, drag_area, framed};
use gpui::{
    App, AppContext, Context, FontWeight, InteractiveElement, IntoElement, ParentElement,
    PathPromptOptions, PromptLevel, Render, SharedString, Styled, Task, TitlebarOptions, Window,
    WindowBounds, WindowDecorations, WindowOptions, div, px, size,
};
use note_page::style;
use runtime::CanonicalPath;
use std::io;
use std::path::{Path, PathBuf};
use ui_kit::{Button, Icon};

#[cfg(test)]
#[path = "home_tests.rs"]
mod tests;

/// How many recent notes the screen lists.
const SHOWN: usize = 8;

pub struct Home {
    /// What the top shows: Orgarium's own banner, until a setting names another.
    banner: crate::banner::Banner,
    recent: Vec<PathBuf>,
    notebooks: Vec<PathBuf>,
    error: Option<SharedString>,
    _task: Option<Task<()>>,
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
    let open = cx.windows().into_iter().find_map(|w| w.downcast::<Home>());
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
    match cx.open_window(options, |_, cx| cx.new(Home::new)) {
        Ok(_) => cx.activate(true),
        Err(e) => crate::report(format_args!("could not open a window: {e}")),
    }
}

impl Home {
    fn new(cx: &mut Context<Self>) -> Self {
        let mut home = Home {
            banner: crate::banner::Banner::orgarium(),
            recent: Vec::new(),
            notebooks: Vec::new(),
            error: None,
            _task: None,
        };
        home.refresh(cx);
        home
    }

    /// Read the recent notes that are still there, and take the listed notebooks.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.notebooks = shell::listed(cx).to_vec();
        let Some(file) = shell::recent_file(cx) else {
            return;
        };
        let read = runtime::spawn_io(cx, move || {
            let recent = runtime::load_recent(&file).unwrap_or_default();
            recent
                .into_iter()
                .filter(|p| p.is_file())
                .take(SHOWN)
                .collect()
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

    /// Open `paths` each in its window, and close this screen once one opens.
    fn open(&mut self, paths: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        let handle = window.window_handle();
        self._task = Some(cx.spawn(async move |this, cx| {
            let mut opened = false;
            for path in paths {
                let resolve =
                    cx.update(|cx| runtime::spawn_io(cx, move || CanonicalPath::resolve(&path)));
                if let Ok(canon) = resolve.await {
                    opened |= cx
                        .update(|cx| crate::open_or_focus_at(canon, None, false, cx))
                        .await;
                }
            }
            if opened {
                let _ = handle.update(cx, |_, window, _| window.remove_window());
            } else {
                let _ = this.update(cx, |home, cx| home.fail("The note did not open.", cx));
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

impl Home {
    fn header(&self) -> impl IntoElement {
        let pal = ui_kit::Palette {
            ink: style::muted(),
            ..style::palette()
        };
        let control = |id: &'static str, icon, name: &'static str| {
            Button::new(id, "", pal)
                .icon(icon)
                .label(name)
                .min_w(px(36.))
                .h(px(28.))
        };
        div()
            .h(px(40.))
            .w_full()
            .flex()
            .items_center()
            .px_3()
            .child(drag_area().flex_1().h_full())
            .child(
                div()
                    .flex()
                    .gap_1()
                    .child(
                        control("minimize", Icon::Minus, "Minimize")
                            .on_click(|_, window, _| window.minimize_window()),
                    )
                    .child(
                        control("maximize", Icon::Square, "Maximize")
                            .on_click(|_, window, _| window.zoom_window()),
                    )
                    .child(
                        control("close", Icon::X, "Close")
                            .on_click(|_, window, _| window.remove_window()),
                    ),
            )
    }

    fn actions(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = style::palette();
        let ask = |id: &'static str, text: &'static str, ask: Ask| {
            Button::new(id, text, pal)
                .on_click(cx.listener(move |home, _, window, cx| home.ask(ask, window, cx)))
        };
        div()
            .flex()
            .gap_2()
            .child(ask("new-note", "New note", Ask::NewNote).primary())
            .child(ask("open-file", "Open file…", Ask::OpenFiles))
            .child(ask("open-folder", "Open folder…", Ask::AddNotebook))
    }

    fn section(
        title: &'static str,
        empty: &'static str,
        rows: Vec<gpui::AnyElement>,
    ) -> impl IntoElement {
        let quiet = |text| div().px_2().text_color(style::muted()).child(text);
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                quiet(title)
                    .text_size(px(12.))
                    .font_weight(FontWeight::MEDIUM)
                    .pb_1(),
            )
            .children(rows.is_empty().then(|| quiet(empty).text_size(px(13.))))
            .children(rows)
    }

    fn recent_rows(&self, cx: &mut Context<Self>) -> Vec<gpui::AnyElement> {
        let pal = style::palette();
        let rows = self.recent.iter().enumerate().map(|(i, note)| {
            let folder = note.parent().map(shown).unwrap_or_default();
            let path = note.clone();
            Button::new(
                SharedString::from(format!("recent-{i}")),
                name_of(note),
                pal,
            )
            .detail(folder)
            .w_full()
            .on_click(
                cx.listener(move |home, _, window, cx| home.open(vec![path.clone()], window, cx)),
            )
            .into_any_element()
        });
        rows.collect()
    }

    fn notebook_rows(&self, cx: &mut Context<Self>) -> Vec<gpui::AnyElement> {
        let pal = style::palette();
        let rows = self.notebooks.iter().enumerate().map(|(i, dir)| {
            let (name, folder, listed) = (name_of(dir), dir.clone(), dir.clone());
            div()
                .id(SharedString::from(format!("notebook-{i}")))
                .flex()
                .items_center()
                .gap_2()
                .px_2()
                .h(px(32.))
                .text_size(px(13.))
                .child(div().flex_1().text_color(style::ink()).child(name.clone()))
                .child(div().text_color(style::muted()).child(shown(dir)))
                .child(
                    Button::new(SharedString::from(format!("new-in-{i}")), "", pal)
                        .icon(Icon::Plus)
                        .label(format!("New note in {name}"))
                        .about(format!("New note in {name}"))
                        .on_click(cx.listener(move |home, _, window, cx| {
                            home.new_note(folder.clone(), window, cx)
                        })),
                )
                .child(
                    Button::new(SharedString::from(format!("remove-{i}")), "", pal)
                        .icon(Icon::X)
                        .label(format!("Remove {name} from notebooks"))
                        .about("Remove from notebooks")
                        .on_click(cx.listener(move |home, _, window, cx| {
                            home.confirm_unlist(listed.clone(), window, cx)
                        })),
                )
                .into_any_element()
        });
        rows.collect()
    }
}

impl Render for Home {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let column = div()
            .w_full()
            .max_w(px(560.))
            .flex()
            .flex_col()
            .gap(px(32.))
            .py(px(40.))
            .font_family(style::SANS)
            .text_size(px(14.))
            .child(self.banner.draw(520.))
            .child(self.actions(cx))
            .children(self.error.clone().map(|e| {
                div()
                    .id("home-error")
                    .text_color(gpui::rgb(0xb3261e))
                    .child(e)
            }))
            .child(Self::section(
                "Recent notes",
                "The notes you open show up here.",
                self.recent_rows(cx),
            ))
            .child(Self::section(
                "Notebooks",
                "Open a folder of notes to list it here.",
                self.notebook_rows(cx),
            ));
        let body = div()
            .size_full()
            .flex()
            .flex_col()
            .child(self.header())
            .child(
                ui_kit::scrolling("home")
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .justify_center()
                    .px(px(32.))
                    .child(column),
            );
        framed(body, window).key_context("Home")
    }
}
