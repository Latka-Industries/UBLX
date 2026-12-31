//! Headless CLI subcommands (`query`, `doctor`, `serve`) and shared catalog resolve/open.
//!
//! Keep this module free of ratatui / TUI dependencies so catalog commands stay lean.
//! `serve` is behind Cargo feature `serve` (opt-in; `ui` implies it).

mod doctor;
mod output;
mod query;
mod remote;
mod roots;
#[cfg(feature = "ui")]
pub(crate) mod web_embed;

/// Catalog resolve/open lives in `ublx-catalog` (THI-155 Phase 2); kept here as `cli::catalog`.
pub use ublx_catalog::open as catalog;
/// Shared read-only queries live in `ublx-catalog`; kept here as `cli::catalog_read`.
pub use ublx_catalog::read as catalog_read;

pub use ublx_catalog::open::{
    CatalogHandle, CatalogPaths, catalog_db_present, open_catalog_for_read,
    open_placeholder_catalog, resolve_catalog_paths, snapshot_likely_in_progress,
};
pub use ublx_catalog::read::{
    CatalogNotFound, DeltaRow, ENTRY_LIST_LIMIT_MAX, EntryListFilter, EntryListPage,
    EntryListWindow, EntryRow,
};

use crate::cli_parser::Commands;

/// Dispatch a parsed subcommand. Returns after the handler finishes (or errors).
///
/// # Errors
///
/// Propagates handler errors (missing DB, invalid DIR, `SQLite` failures).
pub fn run(command: &Commands) -> Result<(), anyhow::Error> {
    match command {
        Commands::Query(args) => query::run(args),
        Commands::Doctor(args) => doctor::run(args),
        Commands::Roots(args) => roots::run(args),
        #[cfg(feature = "serve")]
        Commands::Serve(args) => {
            let mount = static_mount();
            ublx_serve::run(args, mount)
        }
    }
}

#[cfg(feature = "serve")]
fn static_mount() -> panza::StaticMount {
    #[cfg(feature = "ui")]
    {
        use log::{info, warn};
        use std::path::PathBuf;
        if let Some(dir) = std::env::var_os("UBLX_WEB_DIST").map(PathBuf::from) {
            if !dir.join("index.html").is_file() {
                warn!(
                    "UBLX_WEB_DIST={}/index.html missing — run crates/ublx-web/build.sh",
                    dir.display()
                );
            } else {
                info!("serve UI static mount (Dir): {}", dir.display());
            }
            return panza::StaticMount::Dir(dir);
        }
        let assets = web_embed::embedded_assets();
        if assets.contains_key("index.html") {
            info!("serve UI static mount (Embedded): {} assets", assets.len());
        } else {
            warn!(
                "feature `ui` Embedded map has no index.html — rebuild after crates/ublx-web/build.sh"
            );
        }
        panza::StaticMount::Embedded(assets)
    }
    #[cfg(not(feature = "ui"))]
    {
        panza::StaticMount::None
    }
}
