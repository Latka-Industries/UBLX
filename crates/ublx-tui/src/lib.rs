//! Ratatui application loop, layout, and terminal chrome for UBLX.

pub mod app;
pub mod engine;
pub mod handlers;
pub mod layout;
pub mod modules;
pub mod render;
pub mod ui;

pub use ublx_catalog as catalog;
pub use ublx_config as config;
pub use ublx_engine::integrations;
pub use ublx_engine::utils;
pub use ublx_theme as themes;

#[cfg(test)]
mod utils_performance_tests;
#[cfg(test)]
mod utils_tests;

/// Copy hot-reloadable right-pane display fields from opts into panel state.
pub fn sync_panels_display(opts: &config::UblxOpts, panels: &mut layout::setup::PanelState) {
    panels.typed_column_tables = opts.typed_column_tables;
}
