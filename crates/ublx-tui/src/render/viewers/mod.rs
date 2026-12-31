//! TUI file viewers. Serve-safe formatters live in `ublx-preview`.

pub use ublx_preview::viewers::*;

pub mod async_tools;
pub mod markdown;

pub mod images {
    pub use ublx_preview::viewers::images::*;
    mod core;
    pub use core::*;
}

#[cfg(test)]
mod tests;
