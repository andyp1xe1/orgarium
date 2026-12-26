use super::notebooks::read_config_in;
use async_channel::{Receiver, Sender};
use gpui::{
    App, AppContext, AsyncApp, BackgroundExecutor, Context, Entity, EventEmitter, Global, Task,
    WeakEntity,
};
use runtime::spine::{Key, Tab};
use runtime::{Config, ConfigFile};
use std::collections::{BTreeSet, HashMap};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

struct Held(Entity<Settings>);
impl Global for Held {}

type Answer = Box<dyn FnOnce() + Send>;
type Edit = Box<dyn FnOnce(&ConfigFile) -> Answer + Send>;

enum Turn {
    Edit(Edit),
    Flush(Sender<()>),
}

pub(super) struct Settings {
    config: Arc<Config>,
    file: Option<FileTask>,
}

struct FileTask {
    turns: Sender<Turn>,
    _write: Task<()>,
    _set: Task<()>,
}

#[derive(Clone, Debug)]
pub(super) struct ConfigChanged {
    pub before: Arc<Config>,
    pub now: Arc<Config>,
    before_spine: Vec<Tab>,
    now_spine: Vec<Tab>,
}

impl EventEmitter<ConfigChanged> for Settings {}

impl ConfigChanged {
    fn new(before: Arc<Config>, now: Arc<Config>) -> Self {
        let before_spine = runtime::spine::spine(&before);
        let now_spine = runtime::spine::spine(&now);
        Self {
            before,
            now,
            before_spine,
            now_spine,
        }
    }

    pub fn roots_changed(&self) -> bool {
        roots_differ(&self.before, &self.now)
    }

    pub fn root_removed(&self, root: &Path) -> bool {
        self.before.notebooks().any(|r| r == root) && !self.now.notebooks().any(|r| r == root)
    }

    /// On the spine before and not now.
    pub fn left(&self, tab: &Key) -> bool {
        self.before_spine.iter().any(|t| t.key() == tab)
            && !self.now_spine.iter().any(|t| t.key() == tab)
    }

    /// On the spine before, and now gone or with another entry or reach.
    pub fn changed(&self, tab: &Key) -> bool {
        let Some(was) = self.before_spine.iter().find(|t| t.key() == tab) else {
            return false;
        };
        let Some(is) = self.now_spine.iter().find(|t| t.key() == tab) else {
            return true;
        };
        was.user() != is.user() || was.reach(&self.before_spine) != is.reach(&self.now_spine)
    }

    pub(super) fn has_reach(&self, tab: &Key) -> bool {
        runtime::spine::find(tab, &self.now_spine)
            .reach(&self.now_spine)
            .is_some()
    }
}

impl Settings {
    pub(super) fn init(
        config: Option<Config>,
        file: Option<ConfigFile>,
        cx: &mut App,
    ) -> Option<Entity<Settings>> {
        if cx.try_global::<Held>().is_some() {
            return None;
        }
        let entity = cx.new(|cx| Settings {
            config: Arc::new(config.unwrap_or_default()),
            file: file.map(|file| {
                let (turns, asked) = async_channel::unbounded();
                let (written, edited) = async_channel::unbounded();
                let bg = cx.background_executor().clone();
                FileTask {
                    turns,
                    _write: cx.background_spawn(write(file, asked, written, bg)),
                    _set: cx.spawn(async move |this, cx| set_edited(this, edited, cx).await),
                }
            }),
        });
        cx.set_global(Held(entity.clone()));
        Some(entity)
    }

    pub(super) fn set(&mut self, config: Config, cx: &mut Context<Self>) {
        if *self.config == config {
            return;
        }
        let now = Arc::new(config);
        let before = std::mem::replace(&mut self.config, Arc::clone(&now));
        cx.emit(ConfigChanged::new(before, now));
    }
}

async fn write(
    file: ConfigFile,
    asked: Receiver<Turn>,
    written: Sender<(Answer, Option<Config>)>,
    bg: BackgroundExecutor,
) {
    while let Ok(turn) = asked.recv().await {
        match turn {
            Turn::Edit(edit) => {
                let file = file.clone();
                let run = move || (edit(&file), read_config_in(Some(file)));
                _ = written.try_send(runtime::unblock(&bg, run).await);
            }
            Turn::Flush(done) => _ = done.try_send(()),
        }
    }
}

async fn set_edited(
    this: WeakEntity<Settings>,
    edited: Receiver<(Answer, Option<Config>)>,
    cx: &mut AsyncApp,
) {
    while let Ok((answer, config)) = edited.recv().await {
        if let Some(config) = config
            && this.update(cx, |s, cx| s.set(config, cx)).is_err()
        {
            return;
        }
        answer();
    }
}

fn ask(turn: Turn, cx: &App) -> bool {
    let held = cx.try_global::<Held>();
    let file = held.and_then(|h| h.0.read(cx).file.as_ref());
    file.is_some_and(|f| f.turns.try_send(turn).is_ok())
}

pub(super) fn edit<T: Send + 'static>(
    change: impl FnOnce(&ConfigFile) -> io::Result<T> + Send + 'static,
    cx: &App,
) -> Task<Result<T, String>> {
    let (done, answered) = async_channel::bounded(1);
    let edit: Edit = Box::new(move |file| {
        let result = change(file).map_err(|e| e.to_string());
        Box::new(move || _ = done.try_send(result))
    });
    if !ask(Turn::Edit(edit), cx) {
        return Task::ready(Err("no folder for config.toml".into()));
    }
    cx.background_spawn(async move {
        let gone = |_| Err("config.toml was not changed".into());
        answered.recv().await.unwrap_or_else(gone)
    })
}

pub(super) fn flush(cx: &App) -> impl Future<Output = ()> + use<> {
    let (done, written) = async_channel::bounded(1);
    ask(Turn::Flush(done), cx);
    async move { _ = written.recv().await }
}

pub(super) fn roots_differ(a: &Config, b: &Config) -> bool {
    let a: BTreeSet<&Path> = a.notebooks().collect();
    let b: BTreeSet<&Path> = b.notebooks().collect();
    a != b
}

pub(super) fn settings(cx: &App) -> Entity<Settings> {
    cx.global::<Held>().0.clone()
}

pub(super) fn config(cx: &App) -> Arc<Config> {
    cx.try_global::<Held>()
        .map(|h| Arc::clone(&h.0.read(cx).config))
        .unwrap_or_default()
}

pub(super) fn roots(cx: &App) -> Vec<PathBuf> {
    config(cx).notebooks().map(PathBuf::from).collect()
}

pub(super) fn names(cx: &App) -> HashMap<PathBuf, String> {
    let config = config(cx);
    let named = config
        .tabs
        .iter()
        .filter_map(|t| Some((t.root()?.to_path_buf(), t.look().name.clone()?)));
    named.collect()
}
