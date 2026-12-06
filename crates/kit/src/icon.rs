//! Icons: SVG from Lucide (ISC, see icons/LICENSE-LUCIDE), bundled into
//! the binary and drawn in the color of the text around them.
use gpui::{Hsla, Styled, Svg, px, svg};

/// An icon the controls draw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Check,
    ChevronDown,
    ChevronLeft,
    ChevronRight,
    ChevronUp,
    Copy,
    Ellipsis,
    ExternalLink,
    FileText,
    Folder,
    FolderOpen,
    FolderPlus,
    House,
    List,
    ListTree,
    Minus,
    PanelLeft,
    Pencil,
    Plus,
    Repeat,
    Square,
    Unlink,
    X,
}

impl Icon {
    pub const ALL: [Icon; 23] = [
        Icon::Check,
        Icon::ChevronDown,
        Icon::ChevronLeft,
        Icon::ChevronRight,
        Icon::ChevronUp,
        Icon::Copy,
        Icon::Ellipsis,
        Icon::ExternalLink,
        Icon::FileText,
        Icon::Folder,
        Icon::FolderOpen,
        Icon::FolderPlus,
        Icon::House,
        Icon::List,
        Icon::ListTree,
        Icon::Minus,
        Icon::PanelLeft,
        Icon::Pencil,
        Icon::Plus,
        Icon::Repeat,
        Icon::Square,
        Icon::Unlink,
        Icon::X,
    ];

    /// The SVG source.
    pub fn bytes(self) -> &'static [u8] {
        match self {
            Icon::Check => include_bytes!("../icons/check.svg"),
            Icon::ChevronDown => include_bytes!("../icons/chevron-down.svg"),
            Icon::ChevronLeft => include_bytes!("../icons/chevron-left.svg"),
            Icon::ChevronRight => include_bytes!("../icons/chevron-right.svg"),
            Icon::ChevronUp => include_bytes!("../icons/chevron-up.svg"),
            Icon::Copy => include_bytes!("../icons/copy.svg"),
            Icon::Ellipsis => include_bytes!("../icons/ellipsis.svg"),
            Icon::ExternalLink => include_bytes!("../icons/external-link.svg"),
            Icon::FileText => include_bytes!("../icons/file-text.svg"),
            Icon::Folder => include_bytes!("../icons/folder.svg"),
            Icon::FolderOpen => include_bytes!("../icons/folder-open.svg"),
            Icon::FolderPlus => include_bytes!("../icons/folder-plus.svg"),
            Icon::House => include_bytes!("../icons/house.svg"),
            Icon::List => include_bytes!("../icons/list.svg"),
            Icon::ListTree => include_bytes!("../icons/list-tree.svg"),
            Icon::Minus => include_bytes!("../icons/minus.svg"),
            Icon::PanelLeft => include_bytes!("../icons/panel-left.svg"),
            Icon::Pencil => include_bytes!("../icons/pencil.svg"),
            Icon::Plus => include_bytes!("../icons/plus.svg"),
            Icon::Repeat => include_bytes!("../icons/repeat.svg"),
            Icon::Square => include_bytes!("../icons/square.svg"),
            Icon::Unlink => include_bytes!("../icons/unlink.svg"),
            Icon::X => include_bytes!("../icons/x.svg"),
        }
    }

    /// The icon `size` px square, in `color`; an SVG takes no color from its parent.
    pub fn draw(self, size: f32, color: Hsla) -> Svg {
        svg()
            .data(self.bytes())
            .size(px(size))
            .flex_none()
            .text_color(color)
    }
}

/// Whether a control's `text` uses a character as an icon: a mark alone or at its start or end, such as `×`, `+ Add` or `Type ▾`; prose such as `2 × 3` is not.
pub fn is_glyph(text: &str) -> bool {
    edges(text).any(|word| !word.chars().any(char::is_alphanumeric))
}

/// Whether `text` starts or ends with an arrow, shape or sign that only an icon should draw, such as `↻ weekly`.
pub fn has_edge_symbol(text: &str) -> bool {
    edges(text).any(|word| word.chars().any(symbol) && !word.chars().any(char::is_alphanumeric))
}

/// The first and last words of `text`.
fn edges(text: &str) -> impl Iterator<Item = &str> {
    let mut words = text.split_whitespace();
    let first = words.next();
    first.into_iter().chain(words.next_back())
}

/// Arrows, math and technical signs, shapes, dingbats, single angle quotes, and the multiplication sign.
fn symbol(c: char) -> bool {
    matches!(c as u32, 0x2190..=0x2BFF | 0x2039 | 0x203A | 0xD7)
}
