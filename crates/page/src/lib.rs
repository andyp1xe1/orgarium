//! The note page: the note's Org text drawn through its decorations, with the caret, the selection, and the keys and controls that edit it.
mod auto_scroll;
mod blink;
mod block;
mod breaker;
pub mod chips;
mod context;
mod dates;
mod down;
mod element;
mod gutter;
mod hover;
mod input;
mod keys;
mod layout;
mod line;
mod link_bar;
mod link_field;
mod links;
mod marker_press;
mod markers;
mod measure;
mod menu;
mod mouse;
mod notes;
mod order;
mod picker;
mod pills;
mod probes;
mod quotes;
mod relay;
mod reuse;
mod rows;
mod runs;
mod segments;
pub use element::prepaints;
pub use layout::block_work;
pub use segments::row_work;
pub mod style;
mod view;

pub use links::Names;
pub use notes::NoteRef;
pub use view::TextPage;

pub enum PageEvent {
    /// The note changed; carries the source revision.
    Changed(u64),
    /// Follow a link target.
    Open(String),
    /// An overlay (menu, picker, context menu, or link field) opened or closed.
    OverlayChanged(bool),
}

use gpui::{App, KeyBinding, actions};

actions!(
    note_page,
    [
        Left,
        Right,
        Up,
        Down,
        SelectLeft,
        SelectRight,
        SelectUp,
        SelectDown,
        WordLeft,
        WordRight,
        SelectWordLeft,
        SelectWordRight,
        Home,
        End,
        SelectHome,
        SelectEnd,
        DocStart,
        DocEnd,
        SelectDocStart,
        SelectDocEnd,
        Backspace,
        Delete,
        DeleteWordBack,
        DeleteWordForward,
        Enter,
        LineBreak,
        Indent,
        Outdent,
        SelectAll,
        Undo,
        Redo,
        Bold,
        Italic,
        Underline,
        Code,
        Strike,
        Copy,
        Cut,
        Paste,
        Cancel,
        EditLink,
        RemoveLink,
        OpenLink,
        CopyLink,
        CycleTodo,
        CycleTodoBack,
        PriorityUp,
        PriorityDown,
        EditTags,
        ScheduleDate,
        DeadlineDate,
        InsertDate,
        ToggleCheckbox,
        DemoteSubtree,
        PromoteSubtree,
        PageUp,
        PageDown,
        SelectPageUp,
        SelectPageDown,
    ]
);

pub const CONTEXT: &str = "Page";

/// Everything the page needs once per app: GPUI Kit, fonts, key bindings.
pub fn init(cx: &mut App) {
    init_for(cx, cfg!(target_os = "macos"));
}

/// As [`init`], with the key bindings of macOS or of Linux.
pub fn init_for(cx: &mut App, mac: bool) {
    gpui_base::init(cx);
    load_fonts(cx);
    bind_keys_for(cx, mac);
}

/// The sans face at medium weight, for text the app draws itself, such as a notebook's name turned on its tab.
pub const SANS_MEDIUM: &[u8] = include_bytes!("../fonts/NotoSans-Medium.ttf");

/// Every face the page names, as shipped in `fonts/`.
pub const FONTS: [&[u8]; 12] = [
    include_bytes!("../fonts/ETbb-Regular.otf"),
    include_bytes!("../fonts/ETbb-Italic.otf"),
    include_bytes!("../fonts/ETbb-Bold.otf"),
    include_bytes!("../fonts/ETbb-BoldItalic.otf"),
    include_bytes!("../fonts/IBMPlexMono-Regular.ttf"),
    include_bytes!("../fonts/IBMPlexMono-Italic.ttf"),
    include_bytes!("../fonts/IBMPlexMono-Bold.ttf"),
    include_bytes!("../fonts/IBMPlexMono-BoldItalic.ttf"),
    include_bytes!("../fonts/NotoSans-Regular.ttf"),
    include_bytes!("../fonts/NotoSans-Medium.ttf"),
    include_bytes!("../fonts/NotoSans-SemiBold.ttf"),
    include_bytes!("../fonts/NotoSans-Bold.ttf"),
];

/// Register the bundled faces. Each weight ships as a static face because variable fonts render every weight as regular here.
pub fn load_fonts(cx: &mut App) {
    let fonts = FONTS.into_iter().map(std::borrow::Cow::Borrowed).collect();
    if let Err(e) = cx.text_system().add_fonts(fonts) {
        eprintln!("page: bundled fonts failed to load: {e}");
    }
}

/// Key bindings for the page; `ctrl` on Linux, `cmd` on macOS.
pub fn bind_keys(cx: &mut App) {
    bind_keys_for(cx, cfg!(target_os = "macos"));
}

/// The key bindings of macOS or of Linux.
pub fn bind_keys_for(cx: &mut App, mac: bool) {
    let (m, word) = if mac {
        ("cmd", "alt")
    } else {
        ("ctrl", "ctrl")
    };
    ui_kit::bind_keys(cx);
    bind_command_keys(cx, mac);
    let ctx = Some(CONTEXT);
    cx.bind_keys([
        KeyBinding::new("left", Left, ctx),
        KeyBinding::new("right", Right, ctx),
        KeyBinding::new("up", Up, ctx),
        KeyBinding::new("down", Down, ctx),
        KeyBinding::new("shift-left", SelectLeft, ctx),
        KeyBinding::new("shift-right", SelectRight, ctx),
        KeyBinding::new("shift-up", SelectUp, ctx),
        KeyBinding::new("shift-down", SelectDown, ctx),
        KeyBinding::new(&format!("{word}-left"), WordLeft, ctx),
        KeyBinding::new(&format!("{word}-right"), WordRight, ctx),
        KeyBinding::new(&format!("{word}-shift-left"), SelectWordLeft, ctx),
        KeyBinding::new(&format!("{word}-shift-right"), SelectWordRight, ctx),
        KeyBinding::new("home", Home, ctx),
        KeyBinding::new("end", End, ctx),
        KeyBinding::new("shift-home", SelectHome, ctx),
        KeyBinding::new("shift-end", SelectEnd, ctx),
        KeyBinding::new(&format!("{m}-home"), DocStart, ctx),
        KeyBinding::new(&format!("{m}-end"), DocEnd, ctx),
        KeyBinding::new(&format!("{m}-shift-home"), SelectDocStart, ctx),
        KeyBinding::new(&format!("{m}-shift-end"), SelectDocEnd, ctx),
        KeyBinding::new("backspace", Backspace, ctx),
        KeyBinding::new("shift-backspace", Backspace, ctx),
        KeyBinding::new("delete", Delete, ctx),
        KeyBinding::new(&format!("{word}-backspace"), DeleteWordBack, ctx),
        KeyBinding::new(&format!("{word}-delete"), DeleteWordForward, ctx),
        KeyBinding::new("enter", Enter, ctx),
        KeyBinding::new("shift-enter", LineBreak, ctx),
        KeyBinding::new("tab", Indent, ctx),
        KeyBinding::new("shift-tab", Outdent, ctx),
        KeyBinding::new(&format!("{m}-a"), SelectAll, ctx),
        KeyBinding::new(&format!("{m}-z"), Undo, ctx),
        KeyBinding::new(&format!("{m}-shift-z"), Redo, ctx),
        KeyBinding::new(&format!("{m}-y"), Redo, ctx),
        KeyBinding::new(&format!("{m}-b"), Bold, ctx),
        KeyBinding::new(&format!("{m}-i"), Italic, ctx),
        KeyBinding::new(&format!("{m}-u"), Underline, ctx),
        KeyBinding::new(&format!("{m}-e"), Code, ctx),
        KeyBinding::new(&format!("{m}-shift-x"), Strike, ctx),
        KeyBinding::new(&format!("{m}-c"), Copy, ctx),
        KeyBinding::new(&format!("{m}-x"), Cut, ctx),
        KeyBinding::new(&format!("{m}-v"), Paste, ctx),
        KeyBinding::new("escape", Cancel, ctx),
        KeyBinding::new("escape", Cancel, Some("LinkEdit")),
        KeyBinding::new(&format!("{m}-k"), EditLink, ctx),
        KeyBinding::new(&format!("{m}-shift-k"), RemoveLink, ctx),
        KeyBinding::new(&format!("{m}-enter"), OpenLink, ctx),
        KeyBinding::new(&format!("{m}-shift-c"), CopyLink, ctx),
        KeyBinding::new("escape", Cancel, Some("DatePicker")),
    ]);
}

/// Key bindings for the heading, checkbox, date, and page keys: with Alt on Linux, and with Ctrl on macOS, where Option types a character.
fn bind_command_keys(cx: &mut App, mac: bool) {
    let k = if mac { "ctrl" } else { "alt" };
    let ctx = Some(CONTEXT);
    cx.bind_keys([
        KeyBinding::new(&format!("{k}-t"), CycleTodo, ctx),
        KeyBinding::new(&format!("{k}-shift-t"), CycleTodoBack, ctx),
        KeyBinding::new(&format!("{k}-p"), PriorityUp, ctx),
        KeyBinding::new(&format!("{k}-shift-p"), PriorityDown, ctx),
        KeyBinding::new(&format!("{k}-q"), EditTags, ctx),
        KeyBinding::new(&format!("{k}-s"), ScheduleDate, ctx),
        KeyBinding::new(&format!("{k}-d"), DeadlineDate, ctx),
        KeyBinding::new(&format!("{k}-."), InsertDate, ctx),
        KeyBinding::new(&format!("{k}-x"), ToggleCheckbox, ctx),
        KeyBinding::new(&format!("{k}-shift-right"), DemoteSubtree, ctx),
        KeyBinding::new(&format!("{k}-shift-left"), PromoteSubtree, ctx),
    ]);
    cx.bind_keys([
        KeyBinding::new("pageup", PageUp, ctx),
        KeyBinding::new("pagedown", PageDown, ctx),
        KeyBinding::new("shift-pageup", SelectPageUp, ctx),
        KeyBinding::new("shift-pagedown", SelectPageDown, ctx),
    ]);
}
