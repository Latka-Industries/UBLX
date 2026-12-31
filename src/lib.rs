//! UBLX binary crate: clap dispatch, feature flags, and thin re-exports of workspace crates.

pub mod cli;
pub mod cli_parser;

pub use ublx_catalog as catalog;
pub use ublx_config as config;
pub use ublx_engine as engine_crate;
pub use ublx_engine::{
    batch_snapshot, engine, integrations, snapshot_pipeline, snapshot_progress, utils,
};
pub use ublx_theme as themes;

#[cfg(feature = "tui")]
pub use ublx_tui::{app, handlers, layout, modules, render, ui};

#[cfg(feature = "serve")]
pub use ublx_serve as serve;
