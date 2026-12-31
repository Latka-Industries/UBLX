use std::path::PathBuf;

use crate::themes;
use clap::{Parser, Subcommand};

#[cfg(feature = "serve")]
pub use ublx_serve::ServeCli;

#[derive(Parser)]
#[command(
    name = "ublx",
    version,
    about = "UBLX is a TUI to index once, enrich with metadata, and browse a flat snapshot in a 3-pane layout with multiple modes."
)]
pub struct Args {
    #[command(subcommand)]
    pub command: Option<Commands>,
    /// Directory to index (when no subcommand). Repeat DIR with `--snapshot-only` to snapshot several roots.
    #[arg(value_name = "DIR")]
    pub dir_to_ublx: Vec<PathBuf>,
    /// With `--snapshot-only`, snapshot each immediate subdirectory of DIR as its own catalog.
    /// Skips hidden names and built-in snapshot artifact names. Does not snapshot DIR itself.
    #[arg(long = "children", value_name = "DIR")]
    pub children: Option<PathBuf>,
    #[command(flatten)]
    pub headless: HeadlessCli,
    /// Dev mode: tui-logger drain + `move_events` + trace-level default filter
    #[arg(long = "dev")]
    pub dev: bool,
    /// Print available themes grouped by appearance
    #[arg(long = "themes")]
    pub themes: bool,
}

/// Headless catalog subcommands (`query`, `doctor`, `roots`, and optionally `serve`).
#[derive(Subcommand, Debug)]
pub enum Commands {
    /// Query the `.ublx` catalog (list / detail / delta / lenses)
    Query(QueryCli),
    /// Diagnose `.ublx` DB / path / schema
    Doctor(DoctorCli),
    /// List indexed roots with snapshot time, row count, and Zahir presence
    Roots(RootsCli),
    /// Serve a local read-only HTTP API over the `.ublx` catalog
    #[cfg(feature = "serve")]
    Serve(ServeCli),
}

/// Shared `--url` / `UBLX_URL` for headless commands that can talk to `ublx serve`.
#[derive(Parser, Debug, Default)]
pub struct RemoteCli {
    /// Base URL of a running `ublx serve` (env: `UBLX_URL`). When set, local `DIR` is ignored.
    #[arg(long, env = "UBLX_URL")]
    pub url: Option<String>,
}

/// `ublx query [DIR]`
#[derive(Parser, Debug)]
#[allow(clippy::struct_excessive_bools)]
pub struct QueryCli {
    /// Indexed directory whose catalog to query (ignored when `--url` / `UBLX_URL` is set)
    #[arg(value_name = "DIR", default_value = ".")]
    pub dir: PathBuf,
    #[command(flatten)]
    pub remote: RemoteCli,
    /// Emit JSON instead of a human table
    #[arg(long)]
    pub json: bool,
    /// Filter snapshot rows by exact category name
    #[arg(long)]
    pub category: Option<String>,
    /// Keep rows with size >= N bytes
    #[arg(long = "min-size")]
    pub min_size: Option<u64>,
    /// Keep rows with size <= N bytes
    #[arg(long = "max-size")]
    pub max_size: Option<u64>,
    /// Keep rows whose path contains this substring
    #[arg(long)]
    pub contains: Option<String>,
    /// Max rows to return (SQL window). With this set, JSON is `{ total, offset, limit, entries }`.
    #[arg(long)]
    pub limit: Option<usize>,
    /// Skip this many matching rows (with `--limit`)
    #[arg(long, default_value_t = 0)]
    pub offset: usize,
    /// Show one snapshot row by exact relative path
    #[arg(long)]
    pub path: Option<String>,
    /// With `--path`, include `zahir_json`
    #[arg(long)]
    pub zahir: bool,
    /// List distinct snapshot categories
    #[arg(long)]
    pub categories: bool,
    /// List lens names
    #[arg(long)]
    pub lenses: bool,
    /// List paths in a named lens
    #[arg(long)]
    pub lens: Option<String>,
    /// List `delta_log` rows (newest first)
    #[arg(long)]
    pub delta: bool,
    /// With `--delta`, filter by type: `added`, `mod`, or `removed`
    #[arg(long = "delta-type")]
    pub delta_type: Option<String>,
}

/// `ublx doctor [DIR]`
#[derive(Parser, Debug)]
pub struct DoctorCli {
    /// Indexed directory whose catalog to diagnose (ignored when `--url` / `UBLX_URL` is set)
    #[arg(value_name = "DIR", default_value = ".")]
    pub dir: PathBuf,
    #[command(flatten)]
    pub remote: RemoteCli,
    /// Emit machine-readable JSON instead of human text
    #[arg(long)]
    pub json: bool,
    /// Remove leftover tmp / wal / shm aux files (not the main `.ublx` DB)
    #[arg(long)]
    pub fix: bool,
    /// Run even if a snapshot appears in progress (tmp + wal/shm present)
    #[arg(long)]
    pub force: bool,
}

/// `ublx roots`
#[derive(Parser, Debug)]
pub struct RootsCli {
    #[command(flatten)]
    pub remote: RemoteCli,
    /// Emit JSON instead of a human table
    #[arg(long)]
    pub json: bool,
}

/// Headless indexing flag
#[derive(Parser)]
#[allow(clippy::struct_excessive_bools)]
pub struct HeadlessCli {
    /// Headless snapshot. Writes the path catalog, then auto-Zahir using the built-in run rule. Writes a local config file when this dir has none.
    /// Pass several DIRs, or `--children DIR`, to snapshot many roots in one run.
    #[arg(long = "snapshot-only", short = 's')]
    pub snapshot_only: bool,
    /// Headless: write each Zahir JSON to `ublx-export/` as flat `{path}.json` files.
    #[arg(long = "export", short = 'x')]
    pub export_zahir: bool,
}

pub fn print_available_themes() {
    for entry in themes::theme_selector_entries() {
        match entry {
            themes::SelectorEntry::Section(label) => {
                println!("{label}:");
            }
            themes::SelectorEntry::Item(theme) => {
                println!("  - {}", theme.name);
            }
        }
    }
}

/// Normalized headless CLI: optional snapshot pass, optional export pass (both may be set → snapshot then export).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeadlessModeFlags {
    /// `--snapshot-only` / `-s`.
    pub snapshot: bool,
    /// `--export` / `-x`.
    pub export: bool,
}

impl HeadlessModeFlags {
    #[must_use]
    pub fn new(args_headless: &HeadlessCli) -> Self {
        Self {
            snapshot: args_headless.snapshot_only,
            export: args_headless.export_zahir,
        }
    }

    /// True when any headless work runs (no TUI): snapshot pass and/or export.
    #[must_use]
    pub fn is_headless(self) -> bool {
        self.snapshot || self.export
    }
}

#[must_use]
pub fn headless_handler(args_headless: &HeadlessCli) -> HeadlessModeFlags {
    HeadlessModeFlags::new(args_headless)
}
