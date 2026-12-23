use super::dashboard::{Dashboard, DashboardEvent};
use super::registry::forget;
use gpui::{AppContext, Context, Entity, Pixels, Point, SharedString, Subscription, Window};
use note_page::style;
use runtime::CanonicalPath;
use std::path::PathBuf;
use ui_kit::ListEvent;
use ui_kit::menu::{Commands, MenuEvent};

pub(super) struct Open {
    pub menu: Entity<Commands>,
    row: Row,
    _events: Subscription,
}

#[derive(Clone, Debug)]
enum Row {
    Recent(PathBuf),
}

const RECENT: [&str; 4] = [
    "Open",
    "Open in new window",
    "Show in file manager",
    "Remove from recent",
];

impl Dashboard {
    pub(super) fn on_recent(
        &mut self,
        event: &ListEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let path = |id: &SharedString| runtime::decode_path(id);
        match event {
            ListEvent::Open(id) => cx.emit(DashboardEvent::Open(path(id).into_iter().collect())),
            ListEvent::Sort(column) => {
                let key = self.key_at(*column);
                self.sort_by(key, cx)
            }
            ListEvent::Menu { id, at } => {
                if let Some(p) = id.as_ref().and_then(path) {
                    self.show_menu(Row::Recent(p), *at, window, cx);
                }
            }
            ListEvent::Remove(id) => {
                self.recent.update(cx, |l, cx| l.focus(window, cx));
                if let Some(p) = path(id) {
                    self.run(Row::Recent(p), 3, cx);
                }
            }
            ListEvent::Rename(_)
            | ListEvent::Cut(_)
            | ListEvent::Copy(_)
            | ListEvent::Paste(_)
            | ListEvent::Renamed { .. }
            | ListEvent::EditCancelled
            | ListEvent::Drag(_)
            | ListEvent::Moved { .. }
            | ListEvent::Uncut => {}
        }
    }

    fn show_menu(
        &mut self,
        row: Row,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let items = RECENT
            .iter()
            .map(|l| (SharedString::from(*l), true))
            .collect();
        let p = style::palette();
        let menu = cx.new(|cx| Commands::new("Commands", items, at, p, window, cx));
        let _events = cx.subscribe_in(&menu, window, |d, _, e: &MenuEvent, w, cx| {
            d.on_menu(e, w, cx)
        });
        self.recent.update(cx, |l, cx| l.hold(true, cx));
        self.menu = Some(Open { menu, row, _events });
        cx.emit(DashboardEvent::Lock(true));
        cx.notify();
    }

    pub(super) fn close_menu(&mut self, cx: &mut Context<Self>) {
        if self.menu.take().is_some() {
            self.recent.update(cx, |l, cx| l.hold(false, cx));
            cx.emit(DashboardEvent::Lock(false));
            cx.notify();
        }
    }

    fn on_menu(&mut self, event: &MenuEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = self.menu.take() else {
            return;
        };
        self.recent.update(cx, |l, cx| {
            l.hold(false, cx);
            l.focus(window, cx);
        });
        if let MenuEvent::Picked(n) = event {
            self.run(open.row, *n, cx);
        }
        cx.emit(DashboardEvent::Lock(false));
        cx.notify();
    }

    fn run(&mut self, row: Row, n: usize, cx: &mut Context<Self>) {
        match (row, n) {
            (Row::Recent(p), 0) => cx.emit(DashboardEvent::Open(vec![p])),
            (Row::Recent(p), 1) => open_new_window(p, cx),
            (Row::Recent(p), 2) => cx.reveal_path(&p),
            (Row::Recent(p), _) => forget(&p, cx),
        }
    }
}

pub(super) fn open_new_window<T: 'static>(path: PathBuf, cx: &mut Context<T>) {
    let resolve = runtime::spawn_io(cx, move || CanonicalPath::resolve(&path));
    cx.spawn(async move |_, cx| {
        if let Ok(path) = resolve.await {
            cx.update(|cx| crate::open_or_focus(path, cx));
        }
    })
    .detach();
}
