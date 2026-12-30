//! Handler logic for small, named features (search, ublx-settings, theme-selector, dupe-finder, lens).

pub mod enhancer {
    pub use super::enhancer_menu::handle_enhance_policy_menu;
    pub use ublx_engine::enhancer::*;
}
mod enhancer_menu;
pub mod exporter;
pub use ublx_engine::file_ops;
mod finders;
pub mod first_run;
pub use ublx_engine::lenses;
pub mod opener;
pub mod settings;
pub mod theme_selector;
pub mod ublx_switch;

pub use finders::*;
