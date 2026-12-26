use super::model::{Config, Look, Problem, Query, Removal, Sources, Tab, inside};
use super::nest::{nested, resolve_folder};
use super::parse::Loaded;
use super::{ConfigFile, normalize};
use std::io::{self, ErrorKind};
use std::path::Path;
use toml_edit::{Array, ArrayOfTables, DocumentMut, Item, Table, Value, value};

impl ConfigFile {
    pub fn add_notebook(&self, folder: &Path) -> io::Result<bool> {
        let mut doc = self.read()?;
        let folder = normalize(folder);
        let mut paths: Vec<_> = self
            .parse(&doc)?
            .config
            .notebooks()
            .map(resolve_folder)
            .collect();
        let resolved = resolve_folder(&folder);
        if paths.contains(&resolved) {
            return Ok(false);
        }
        paths.push(resolved.clone());
        let pairs = nested(&paths);
        if let Some(pair) = pairs
            .iter()
            .find(|p| p.inner == resolved || p.outer == resolved)
        {
            let msg = if pair.inner == resolved {
                format!(
                    "{} is inside the notebook {}",
                    folder.display(),
                    pair.outer.display()
                )
            } else {
                format!(
                    "{} holds the notebook {}",
                    folder.display(),
                    pair.inner.display()
                )
            };
            return Err(refused(format!("{msg}, and notebooks do not nest")));
        }
        let mut entry = Table::new();
        entry.insert("notebook", value(self.shown(&folder)?));
        tabs(&mut doc).push(entry);
        self.write(&doc).map(|()| true)
    }

    pub fn add_view(
        &self,
        id: &str,
        query: &Query,
        inbox: Option<&Path>,
        look: &Look,
    ) -> io::Result<()> {
        let mut doc = self.read()?;
        self.parse(&doc)?;
        let entry = self.view_entry(id, query, inbox, look)?;
        let list = tabs(&mut doc);
        list.push(entry);
        let n = list.len();
        let problem = (self.parse(&doc)?.config.problems.into_iter())
            .find(|p| matches!(p, Problem::Tab { n: m, .. } if *m == n));
        match problem {
            Some(problem) => Err(refused(problem)),
            None => self.write(&doc),
        }
    }

    pub fn remove_tab(&self, index: usize) -> io::Result<Removal> {
        let doc = self.read()?;
        let loaded = self.parse(&doc)?;
        self.remove(index, doc, &loaded)
    }

    fn remove(&self, index: usize, mut doc: DocumentMut, loaded: &Loaded) -> io::Result<Removal> {
        let config = &loaded.config;
        let tab = config
            .tabs
            .get(index)
            .cloned()
            .ok_or_else(|| no_tab(index))?;
        let mut gone = vec![loaded.at[index]];
        let mut changed = Vec::new();
        let mut removal = Removal {
            tab,
            views_gone: Vec::new(),
            views_changed: Vec::new(),
            inbox_moves: false,
        };
        if let Tab::Notebook { root, .. } = &removal.tab {
            for (k, view) in config.tabs.iter().enumerate() {
                if !matches!(view, Tab::View { .. }) {
                    continue;
                }
                let entry = loaded.at[k];
                let table = tabs(&mut doc).get_mut(entry).expect("parsed");
                match narrow(table, view, root) {
                    None => {
                        gone.push(entry);
                        removal.views_gone.push(view.clone());
                    }
                    Some(true) => changed.push((k, entry)),
                    Some(false) => {}
                }
            }
            removal.inbox_moves = move_inbox(&mut doc, config, root);
        }
        gone.sort_unstable();
        let list = tabs(&mut doc);
        for entry in gone.iter().rev() {
            list.remove(*entry);
        }
        let after = self.parse(&doc)?;
        for (k, entry) in changed {
            let entry = entry - gone.iter().filter(|g| **g < entry).count();
            let now = after
                .at
                .iter()
                .position(|e| *e == entry)
                .expect("still valid");
            let pair = (config.tabs[k].clone(), after.config.tabs[now].clone());
            removal.views_changed.push(pair);
        }
        self.write(&doc)?;
        Ok(removal)
    }

    pub fn remove_notebook(&self, folder: &Path) -> io::Result<Option<Removal>> {
        let folder = resolve_folder(&normalize(folder));
        let doc = self.read()?;
        let loaded = self.parse(&doc)?;
        let index = loaded.config.tabs.iter().position(
            |t| matches!(t, Tab::Notebook { root, .. } if resolve_folder(root) == folder),
        );
        index.map(|i| self.remove(i, doc, &loaded)).transpose()
    }

    pub fn move_tab(&self, from: usize, to: usize) -> io::Result<bool> {
        let mut doc = self.read()?;
        let at = self.parse(&doc)?.at;
        if let Some(i) = [from, to].into_iter().find(|i| *i >= at.len()) {
            return Err(no_tab(i));
        }
        if from == to {
            return Ok(false);
        }
        let moved = at[from];
        let shift = |e: usize| if e > moved { e - 1 } else { e };
        let mut others = at.clone();
        others.remove(from);
        let dest = match others.get(to) {
            Some(e) => shift(*e),
            None => shift(*others.last().expect("two tabs at least")) + 1,
        };
        let list = tabs(&mut doc);
        let entry = list.remove(moved);
        list.insert(dest, entry);
        order(list);
        self.write(&doc).map(|()| true)
    }

    pub fn set_name(&self, folder: &Path, name: Option<&str>) -> io::Result<bool> {
        let mut doc = self.read()?;
        let loaded = self.parse(&doc)?;
        let folder = normalize(folder);
        let index = loaded
            .config
            .tabs
            .iter()
            .position(|t| matches!(t, Tab::Notebook { root, .. } if *root == folder));
        let Some(index) = index else {
            return Ok(false);
        };
        let table = tabs(&mut doc).get_mut(loaded.at[index]).expect("parsed");
        if table.get("name").and_then(Item::as_str) == name {
            return Ok(false);
        }
        match name {
            Some(name) => _ = table.insert("name", value(name)),
            None => _ = table.remove("name"),
        }
        self.write(&doc).map(|()| true)
    }

    fn view_entry(
        &self,
        id: &str,
        query: &Query,
        inbox: Option<&Path>,
        look: &Look,
    ) -> io::Result<Table> {
        let mut t = Table::new();
        t.insert("id", value(id));
        match &query.sources {
            Sources::All => {}
            Sources::Folders(folders) if folders.is_empty() => {
                return Err(refused("a view reads from one folder or more"));
            }
            Sources::Folders(folders) => {
                let shown = folders.iter().map(|f| self.shown(f));
                t.insert("folders", value(shown.collect::<io::Result<Array>>()?));
            }
        }
        if let Some(filter) = &query.filter {
            t.insert("filter", value(filter));
        }
        if let Some(inbox) = inbox {
            t.insert("inbox", value(self.shown(inbox)?));
        }
        for (key, text) in [("name", &look.name), ("theme", &look.theme)] {
            if let Some(text) = text {
                t.insert(key, value(text));
            }
        }
        Ok(t)
    }
}

fn narrow(table: &mut Table, view: &Tab, root: &Path) -> Option<bool> {
    let Tab::View { query, inbox, .. } = view else {
        return Some(false);
    };
    let mut changed = false;
    if let Sources::Folders(sources) = &query.sources {
        let gone: Vec<_> = (0..sources.len())
            .filter(|i| sources[*i].starts_with(root))
            .collect();
        if gone.len() == sources.len() {
            return None;
        }
        if let Some(Item::Value(Value::Array(list))) = table.get_mut("folders") {
            for i in gone.iter().rev() {
                list.remove(*i);
            }
            list.fmt();
        }
        changed = !gone.is_empty();
    }
    if table.contains_key("inbox") && inbox.as_ref().is_some_and(|p| p.starts_with(root)) {
        table.remove("inbox");
        changed = true;
    }
    Some(changed)
}

/// toml_edit writes tables by position, not list order.
fn order(list: &mut ArrayOfTables) {
    let mut slots: Vec<_> = list.iter().filter_map(Table::position).collect();
    slots.sort_unstable();
    let Some(last) = slots.last().copied() else {
        return;
    };
    for (i, t) in list.iter_mut().enumerate() {
        t.set_position(Some(slots.get(i).copied().unwrap_or(last)));
    }
}

fn move_inbox(doc: &mut DocumentMut, config: &Config, root: &Path) -> bool {
    let first = config.notebooks().next();
    let moves = match &config.inbox {
        Some(inbox) => inside(inbox, root),
        None => first == Some(root),
    };
    if moves && config.inbox.is_some() {
        doc.remove("inbox");
    }
    moves
}

fn tabs(doc: &mut DocumentMut) -> &mut ArrayOfTables {
    doc.entry("tab")
        .or_insert(Item::ArrayOfTables(ArrayOfTables::new()))
        .as_array_of_tables_mut()
        .expect("checked by parse")
}

fn refused(msg: impl ToString) -> io::Error {
    io::Error::new(ErrorKind::InvalidInput, msg.to_string())
}

fn no_tab(index: usize) -> io::Error {
    refused(format!("there is no tab {index}"))
}
