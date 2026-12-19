use super::drawer::Drawer;
use super::frame::{Frame, Shown};
use super::history::{Listing, Rescoped, Screen};
use super::settings::{ConfigChanged, Settings};
use super::{Shell, spine_tabs};
use gpui::{Context, Entity, Window};
use runtime::spine::Key;

impl Drawer {
    fn drop_changed(&mut self, change: &ConfigChanged) {
        self.trees.retain(|k, _| !change.changed(k));
        if self.from.as_ref().is_some_and(|(_, k)| change.left(k)) {
            self.from = None;
        }
        self.left_on_note.retain(|k, _| !change.left(k));
        if self.spring.as_ref().is_some_and(|(k, _)| change.left(k)) {
            self.spring = None;
        }
        if self.hovered.as_ref().is_some_and(|k| change.left(k)) {
            self.hovered = None;
        }
        if self
            .preview
            .as_ref()
            .is_some_and(|k| change.left(k) || (*k != Key::Home && !change.has_reach(k)))
        {
            self.preview = None;
        }
        if self
            .parting
            .borrow()
            .as_ref()
            .is_some_and(|k| change.left(k))
        {
            *self.parting.borrow_mut() = None;
        }
    }
}

impl Frame {
    pub(super) fn light_tab(&mut self, tab: Key, window: &mut Window, cx: &mut Context<Self>) {
        self.drawer.last_lit = tab.clone();
        let spine = spine_tabs::spine(cx);
        let kept = |k: &Key| *k == tab || spine.iter().any(|t| t.key() == k);
        self.drawer.trees.retain(|k, _| kept(k));
        self.drawer.left_on_note.retain(|k, _| kept(k));
        self.choose(&tab, window, cx);
        self.leave_shown_on(&tab, cx);
    }

    fn leave_shown_on(&mut self, tab: &Key, cx: &mut Context<Self>) {
        match &self.shown {
            Shown::Note(shell) if *tab != Key::Home => {
                let note = shell.read(cx).path.as_path().to_path_buf();
                self.drawer.left_on_note.insert(tab.clone(), note);
            }
            _ => {
                self.drawer.left_on_note.remove(tab);
            }
        }
        self.reveal_shown_on(tab, cx);
    }

    fn reveal_shown_on(&self, tab: &Key, cx: &mut Context<Self>) {
        if let (Some((tree, _)), Shown::Note(shell)) = (self.drawer.trees.get(tab), &self.shown) {
            let tree = tree.clone();
            let note = shell.read(cx).path.as_path().to_path_buf();
            tree.update(cx, |t, cx| t.reveal_note(&note, cx));
        }
    }

    pub(super) fn on_config(
        &mut self,
        _: &Entity<Settings>,
        change: &ConfigChanged,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let waits = matches!(
            &self.shown,
            Shown::Note(shell) if change.roots_changed() || shell.read(cx).rescoping()
        );
        self.drawer.awaiting_rescope = waits;
        if self
            .tab_menu
            .as_ref()
            .is_some_and(|m| change.changed(&m.tab))
        {
            self.dismiss_tab_menu(window, cx);
        }
        self.drawer.drop_changed(change);
        self.refresh_shown_for_config(change, window, cx);
        if !waits {
            self.relight(false, window, cx);
        } else {
            self.keys_back_if_hidden(window, cx);
            cx.notify();
        }
    }

    fn refresh_shown_for_config(
        &mut self,
        change: &ConfigChanged,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match &self.shown {
            Shown::Note(_) | Shown::Dashboard(_) => {}
            Shown::Notebook(page) => {
                let listing = page.read(cx).listing(cx);
                if change.left(&listing.tab) {
                    self.go_home(window, cx);
                } else if change.changed(&listing.tab) {
                    let shown = self.page_of(listing.clone(), window, cx);
                    self.replace_shown(shown, Screen::Notebook(listing), window, cx);
                }
            }
            Shown::Empty(tab) => {
                let tab = tab.clone();
                if change.left(&tab) {
                    self.go_home(window, cx);
                } else if change.changed(&tab) || change.has_reach(&tab) {
                    let listing = Listing::of(tab);
                    let shown = self.page_of(listing.clone(), window, cx);
                    self.replace_shown(shown, Screen::Notebook(listing), window, cx);
                }
            }
        }
    }

    pub(super) fn on_rescoped(
        &mut self,
        _: &Entity<Shell>,
        _: &Rescoped,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.drawer.awaiting_rescope = false;
        self.relight(true, window, cx);
    }

    fn relight(&mut self, rescoped: bool, window: &mut Window, cx: &mut Context<Self>) {
        let tab = self.lit(cx);
        let spine = spine_tabs::spine(cx);
        let chosen_valid = self.drawer.chosen == tab
            || self.drawer.chosen == Key::Home
            || spine
                .iter()
                .find(|t| t.key() == &self.drawer.chosen)
                .is_some_and(|t| t.reach(&spine).is_some());
        if tab != self.drawer.last_lit || !chosen_valid {
            self.light_tab(tab, window, cx);
        } else {
            if rescoped {
                self.leave_shown_on(&tab, cx);
            }
            let chosen = self.drawer.chosen.clone();
            self.ensure_drawer_view(&chosen, window, cx);
            if let Some(preview) = self.drawer.preview.clone() {
                self.ensure_drawer_view(&preview, window, cx);
            }
        }
        if !self.drawer.has_view(&self.drawer.chosen) {
            (self.drawer.open, self.drawer.peeking) = (false, false);
        }
        self.keys_back_if_hidden(window, cx);
        cx.notify();
    }

    fn ensure_drawer_view(&mut self, tab: &Key, window: &mut Window, cx: &mut Context<Self>) {
        let had_tree = self.drawer.trees.contains_key(tab);
        self.view_of(tab, window, cx);
        if !had_tree {
            self.reveal_shown_on(tab, cx);
        }
    }
}
