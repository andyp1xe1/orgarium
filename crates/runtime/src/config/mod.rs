mod model;
mod nest;
mod parse;
mod write;

use crate::write_state;
use notebook::normalize;
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use toml_edit::DocumentMut;

pub use model::{Config, Look, Problem, Query, Removal, Sources, Tab};
pub use nest::{Nested, nested, resolve_folder};

const MAX_LINKS: usize = 40;

#[derive(Clone, Debug)]
pub struct ConfigFile {
    pub path: PathBuf,
    pub home: Option<PathBuf>,
}

impl ConfigFile {
    /// `$XDG_CONFIG_HOME` or `~/.config` on Unix, `%APPDATA%` on Windows.
    pub fn user() -> Option<Self> {
        let home = notebook::home_dir();
        let path = config_dir(home.as_deref())?.join("config.toml");
        Some(ConfigFile { path, home })
    }

    pub fn load(&self) -> io::Result<Config> {
        Ok(self.parse(&self.read()?)?.config)
    }

    pub fn load_existing(&self) -> io::Result<Option<Config>> {
        let Some(text) = self.read_text()? else {
            return Ok(None);
        };
        let doc = text.parse().map_err(|e| self.invalid(e))?;
        Ok(Some(self.parse(&doc)?.config))
    }

    fn read(&self) -> io::Result<DocumentMut> {
        let text = self.read_text()?.unwrap_or_default();
        text.parse().map_err(|e| self.invalid(e))
    }

    fn read_text(&self) -> io::Result<Option<String>> {
        match fs::read_to_string(&self.path) {
            Ok(text) => Ok(Some(text)),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn write(&self, doc: &DocumentMut) -> io::Result<()> {
        write_state(&self.leads_to(), doc.to_string().as_bytes())
    }

    /// The file itself when `path` is a link, whether or not it exists.
    fn leads_to(&self) -> PathBuf {
        let mut path = self.path.clone();
        for _ in 0..MAX_LINKS {
            let Ok(to) = fs::read_link(&path) else {
                break;
            };
            path = path.parent().unwrap_or(Path::new("")).join(to);
        }
        path
    }

    fn expand(&self, path: &str) -> PathBuf {
        let home = self.home.as_deref();
        let path = notebook::expand_home(path, home).unwrap_or_else(|| PathBuf::from(path));
        let dir = self.path.parent().unwrap_or(Path::new(""));
        normalize(&dir.join(path))
    }

    fn shown(&self, folder: &Path) -> io::Result<String> {
        let home = self.home.as_deref();
        if notebook::under_home(folder, home)
            .unwrap_or(folder)
            .to_str()
            .is_none()
        {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                format!(
                    "{}: a TOML file can only name a folder in UTF-8",
                    folder.display()
                ),
            ));
        }
        let shown = notebook::tilde(folder, home, '/');
        Ok(shown.unwrap_or_else(|| folder.to_string_lossy().into_owned()))
    }

    fn invalid(&self, msg: impl std::fmt::Display) -> io::Error {
        io::Error::new(
            ErrorKind::InvalidData,
            format!("{}: {msg}", self.path.display()),
        )
    }
}

fn config_dir(home: Option<&Path>) -> Option<PathBuf> {
    #[cfg(windows)]
    {
        // Windows keeps settings in the roaming app data folder, not under the home folder.
        let _ = home;
        Some(PathBuf::from(std::env::var_os("APPDATA")?).join("orgarium"))
    }
    #[cfg(not(windows))]
    match std::env::var_os("XDG_CONFIG_HOME").filter(|d| !d.is_empty()) {
        Some(dir) => Some(PathBuf::from(dir).join("orgarium")),
        None => Some(home?.join(".config").join("orgarium")),
    }
}
