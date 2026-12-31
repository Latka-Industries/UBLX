//! TUI drawing for key/value tables; parse helpers live in `ublx-preview`.

pub use ublx_preview::kv_tables::*;

pub mod draw;
pub mod ratatui_table;

pub use draw::*;

#[cfg(test)]
mod tests;
