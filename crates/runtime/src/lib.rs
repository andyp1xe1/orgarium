mod config;
mod copy;
mod files;
mod instance;
mod io;
mod live_index;
mod marks;
mod moves;
mod note_state;
mod notebook;
mod path;
mod recent;
mod signals;
pub mod spine;
mod state;
mod store;
#[cfg(any(test, feature = "test-support"))]
#[path = "../tests/support/mod.rs"]
pub mod test_support;
mod watch;

pub use config::{
    Config, ConfigFile, Folder, Look, Nested, Problem, Query, Removal, Sources, Tab, nested,
    resolve_folder,
};
pub use copy::{Copied, Links, copy_as, copy_free, new_ids};
pub use files::{
    check_free, create_folder, create_named_note, create_untitled_note, move_free,
    rename_no_overwrite, rewrite_closed_links, rewrite_closed_title, to_trash,
};
pub use instance::{InstanceGuard, InstanceRole, Request, SingleInstance};
pub use io::{
    ContentHash, atomic_write, compare_and_write, hash_bytes, read_existing, read_note, spawn_io,
    unblock,
};
pub use moves::{Kind, Lands, Move, Moving, check_move};
pub use note_state::{
    DiskState, Effect, Input, IoOutcome, IoSlot, NoteState, Phase, SaveError, SaveMode,
};
pub use notebook::{Arrivals, LiveIndex, Notebook};
pub use path::{CanonicalPath, canonicalize, decode_path, encode_path};
pub use recent::{RECENT_LIMIT, RecentNote, RecentNotes, RecentWriter, load_recent, save_recent};
pub use signals::{QuitSignal, QuitSignals};
pub use state::{default_log_path, default_recent_path, default_ui_path};
pub use store::{AUTOSAVE_DELAY, DocumentStore, FlushResult, NoteReader, StoreEvent};
pub use watch::{WATCH_DEBOUNCE, WatchEvent, WatchSource, start_os_watcher};
