//! TOML config, ublx paths, CLI/options validation, theme/toast/parallelism knobs, and streaming
//! / profile wiring. Re-exports the stable config surface for the app.

mod command_mode;
mod nefax;
mod notifications;
mod opts;
mod parallel;
mod paths;
mod profile;
pub mod settings;
mod streaming;
mod theme;
mod toast;
mod validation;

pub use command_mode::*;
pub use nefax::*;
pub use notifications::*;
pub use opts::*;
pub use parallel::*;
pub use paths::*;
pub use profile::*;
pub use settings::*;
pub use streaming::*;
pub use toast::*;
pub use validation::*;

/// Which config file the Settings tab edits (`~/.config/ublx/ublx.toml` vs project `ublx.toml`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SettingsConfigScope {
    #[default]
    Global,
    Local,
}

#[cfg(test)]
mod tests;
