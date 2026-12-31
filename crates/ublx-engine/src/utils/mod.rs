//! Shared utilities: path/clipboard/terminal helpers, byte formatting, notifications, and small I/O
//! affordances (not the TUI or engine proper).

mod clipboard;
mod embedded_cover;
mod error_writer;
mod external_tools;
mod format;
mod path;
mod perf;
mod terminal_osc;
mod tet_info;
mod tools;

pub use clipboard::*;
pub use embedded_cover::*;
pub use error_writer::*;
pub use external_tools::*;
pub use format::*;
pub use path::*;
pub use perf::*;
pub use terminal_osc::*;
pub use tet_info::*;
pub use tools::*;
pub use ublx_config::{
    BumperBuffer, BumperMessage, ToastSlot, flush_bumper_to_stderr, init_logging, level_short,
    show_toast_slot, toast_content_line_count, wrap_text_to_width,
};
#[cfg(feature = "tui")]
pub use ublx_config::{level_style, move_log_events};
