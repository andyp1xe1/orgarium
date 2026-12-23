mod changed;
mod config;
mod copy;
mod details;
mod entries;
mod file_watch;
mod files;
mod instance;
mod io;
mod live_index;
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
#[allow(clippy::disallowed_types, reason = "tests")]
pub mod test_support;
mod watch;

pub use changed::{Changed, DetailsChanged, IndexChanged, NotebooksChanged, RecentChanged};
pub use config::{
    Config, ConfigFile, Look, Nested, Problem, Query, Removal, Sources, Tab, nested, resolve_folder,
};
pub use copy::{Copied, Links, copy_as, copy_free, new_ids};
pub use details::{Detail, Details, NoteMeta, read_note_meta};
pub use file_watch::{FileNews, FileWatch};
pub use files::{
    check_free, clash_on_disk, create_empty_note, create_folder, create_named_note,
    create_untitled_note, move_free, remove_empty_folder, rename_no_overwrite,
    rewrite_closed_links, rewrite_closed_title, to_trash,
};
pub use instance::{InstanceGuard, InstanceRole, Request, SingleInstance};
pub use io::{
    ContentHash, atomic_write, compare_and_write, hash_bytes, is_dir, is_file, is_gone, modified,
    read_existing, read_note, spawn_io, unblock, write_state,
};
pub use moves::{Kind, Lands, Move, MovePath, Moving, check_move, check_move_path};
pub use note_state::{
    DiskState, Effect, Input, IoOutcome, IoSlot, NoteState, Phase, SaveError, SaveMode,
};
pub use notebook::{Arrivals, LiveIndex, Notebook};
pub use path::{CanonicalPath, canonicalize, decode_path, encode_path};
pub use recent::{
    RECENT_LIMIT, RecentList, RecentNote, RecentNotes, RecentWriter, load_recent, save_recent,
};
pub use signals::{QuitSignal, QuitSignals};
pub use state::{default_log_path, default_recent_path, default_ui_path};
pub use store::{AUTOSAVE_DELAY, DocumentStore, FlushResult, NoteReader, StoreEvent};
pub use watch::{WATCH_DEBOUNCE, WatchEvent, WatchSource, Watches, start_os_watcher, walk_watched};
