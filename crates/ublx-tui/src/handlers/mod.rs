//! TUI event handlers: session lifecycle ([`core`]), mode transitions, and the right-hand preview stack.

mod core;
pub mod state_transitions;
pub mod viewing;

pub use core::*;
pub use ublx_engine::snapshot_pipeline::*;
pub use ublx_preview::{directory_tree_nodes, sectioned_preview_from_zahir};
