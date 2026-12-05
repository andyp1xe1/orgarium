//! Naming a new note before it is made: a field where + was pressed. The file is named as typed, and the note starts
//! with that name as its title.
use super::Home;
use gpui::{AppContext, Context, Entity, SharedString, Subscription, Window};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use ui_kit::{InputEvent, InputState};

pub(super) struct Naming {
    pub dir: PathBuf,
    pub field: Entity<InputState>,
    /// Why the name was not taken, shown under the field.
    pub problem: Option<SharedString>,
    /// A note already there by the name typed, which Enter opens.
    taken: Option<PathBuf>,
    _events: Subscription,
}

impl Home {
    /// Ask for the new note's name in `dir`, with the keys in the field.
    pub(super) fn start_naming(
        &mut self,
        dir: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let field = cx.new(|cx| InputState::new(window, cx).placeholder("Name of the new note"));
        let events = cx.subscribe_in(
            &field,
            window,
            |home, _, e: &InputEvent, window, cx| match e {
                InputEvent::PressEnter { .. } => home.finish_naming(window, cx),
                InputEvent::Change => {
                    if let Some(naming) = &mut home.naming {
                        (naming.problem, naming.taken) = (None, None);
                    }
                    cx.notify();
                }
                _ => {}
            },
        );
        field.update(cx, |f, cx| f.focus(window, cx));
        self.naming = Some(Naming {
            dir,
            field,
            problem: None,
            taken: None,
            _events: events,
        });
        cx.notify();
    }

    /// Make no note after all, and give the keys back to the dashboard.
    pub(super) fn cancel_naming(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.naming.take().is_some() {
            window.focus(&self.focus.clone(), cx);
            cx.notify();
        }
    }

    /// Make the note the field names and open it; or say why not, or open the note already there by that name.
    fn finish_naming(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(naming) = &mut self.naming else {
            return;
        };
        if let Some(taken) = naming.taken.clone() {
            self.naming = None;
            return self.open(vec![taken], window, cx);
        }
        let typed = naming.field.read(cx).value().to_string();
        let (file, title) = match file_name(&typed) {
            Ok(Some(named)) => named,
            Ok(None) => return,
            Err(problem) => {
                naming.problem = Some(problem.into());
                return cx.notify();
            }
        };
        let dir = naming.dir.clone();
        let make = runtime::spawn_io(cx, move || make_note(&dir.join(file), &title));
        self._task = Some(cx.spawn_in(window, async move |this, cx| {
            let made = make.await;
            let _ = this.update_in(cx, |home, window, cx| match made {
                Ok(note) => {
                    home.naming = None;
                    home.open(vec![note], window, cx);
                }
                Err(Made::Taken(note)) => {
                    if let Some(naming) = &mut home.naming {
                        naming.problem =
                            Some("A note by that name is already there. Enter opens it.".into());
                        naming.taken = Some(note);
                    }
                    cx.notify();
                }
                Err(Made::Failed(e)) => home.fail(format!("The note was not made: {e}"), cx),
            });
        }));
    }
}

/// The file a typed `name` names, and the note's title: the name as typed, with `.org` added unless it ends so.
/// None for an empty name; a reason when the name cannot be a note's.
pub(crate) fn file_name(name: &str) -> Result<Option<(String, String)>, &'static str> {
    let name = name.trim();
    let title = name.strip_suffix(".org").unwrap_or(name).trim();
    if title.is_empty() {
        return Ok(None);
    }
    if name.contains(['/', '\\']) {
        return Err("A name can't hold / or \\.");
    }
    if name.starts_with('.') {
        return Err("A name can't start with a dot: the notebook would not see the note.");
    }
    Ok(Some((format!("{title}.org"), title.to_owned())))
}

/// Why a note was not made.
enum Made {
    /// A note is already at that path; it is left as it is.
    Taken(PathBuf),
    Failed(io::Error),
}

/// A new note at `path` whose title is `title`; never over a note already there.
fn make_note(path: &Path, title: &str) -> Result<PathBuf, Made> {
    let file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path);
    match file {
        Ok(mut file) => {
            let text = format!("#+title: {title}\n");
            file.write_all(text.as_bytes()).map_err(Made::Failed)?;
            Ok(path.to_path_buf())
        }
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Err(Made::Taken(path.to_path_buf())),
        Err(e) => Err(Made::Failed(e)),
    }
}
