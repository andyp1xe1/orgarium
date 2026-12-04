//! Runtime primitives: resolved paths, off-thread file I/O, per-note state machine, document store, unified notebook watcher/index, session persistence, the user's config, and single-instance hand-off.
mod config;
mod instance;
mod io;
mod note_state;
mod notebook;
mod path;
mod recent;
mod session;
mod signals;
mod store;
#[cfg(any(test, feature = "test-support"))]
#[path = "../tests/support/mod.rs"]
pub mod test_support;
mod watch;

pub use config::{Config, ConfigFile, ListedNotebook};
pub use instance::{InstanceGuard, InstanceRole, Request, SingleInstance};
pub use io::{
    ContentHash, atomic_write, compare_and_write, hash_bytes, read_existing, read_note, spawn_io,
    unblock,
};
pub use note_state::{
    DiskState, Effect, Input, IoOutcome, IoSlot, NoteState, Phase, SaveError, SaveMode,
};
pub use notebook::{LiveIndex, Notebook};
pub use path::{CanonicalPath, decode_path, encode_path};
pub use recent::{RECENT_LIMIT, default_recent_path, load_recent, record_recent};
pub use session::{
    SessionEntry, SessionWriter, default_log_path, default_session_path, load_session, save_session,
};
pub use signals::{QuitSignal, QuitSignals};
pub use store::{AUTOSAVE_DELAY, DocumentStore, FlushResult, NoteReader, StoreEvent};
pub use watch::{WATCH_DEBOUNCE, WatchEvent, WatchSource, start_os_watcher};
