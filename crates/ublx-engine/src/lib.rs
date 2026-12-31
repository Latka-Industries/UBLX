//! Snapshot pipeline, Nefaxer/Zahir runners, file operations, and shared host utilities.

pub mod batch_snapshot;
pub mod db_ops;
pub mod doctor;
pub mod enhancer;
pub mod file_ops;
pub mod freshness;
pub mod integrations;
pub mod lenses;
pub mod orchestrator;
pub mod snapshot_pipeline;
pub mod snapshot_progress;
pub mod tokio_rt;
pub mod utils;

/// Compatibility module matching the historical `crate::engine` layout.
pub mod engine {
    pub use super::db_ops;
    pub use super::orchestrator;
}

pub use batch_snapshot::*;
pub use snapshot_pipeline::*;
pub use ublx_config as config;
pub use ublx_theme as themes;
