//! `ublx roots` — indexed project discovery for the agent loop (THI-946).

use serde::{Deserialize, Serialize};

use crate::cli::output::emit_json;
use crate::cli_parser::RootsCli;
use crate::config::all_indexed_roots_alphabetical;
use crate::utils::format_timestamp_ns;
use ublx_catalog::freshness::{SCHEMA_VERSION, discover_root};

#[derive(Debug, Serialize, Deserialize)]
struct RootsJson {
    schema_version: u32,
    roots: Vec<RootJsonRow>,
}

#[derive(Debug, Serialize, Deserialize)]
struct RootJsonRow {
    path: String,
    last_snapshot_ns: Option<i64>,
    snapshot_rows: i64,
    has_zahir: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    current: Option<bool>,
}

/// HTTP `GET /roots` row (`path` + `current` plus discovery fields).
#[derive(Debug, Deserialize)]
struct ServeRootRow {
    path: String,
    #[serde(default)]
    current: bool,
    #[serde(default)]
    last_snapshot_ns: Option<i64>,
    #[serde(default)]
    snapshot_rows: i64,
    #[serde(default)]
    has_zahir: bool,
}

/// Run `ublx roots`. Local listing uses the same recents+DB source as TUI switch / `GET /roots`.
///
/// # Errors
///
/// Returns `Err` when the remote request fails or JSON serialization fails.
pub fn run(args: &RootsCli) -> Result<(), anyhow::Error> {
    let rows: Vec<RootJsonRow> =
        if let Some(base) = crate::cli::remote::resolve_base(args.remote.url.as_deref()) {
            let remote: Vec<ServeRootRow> = crate::cli::remote::get_json(&base, "/roots")?;
            remote
                .into_iter()
                .map(|r| RootJsonRow {
                    path: r.path,
                    last_snapshot_ns: r.last_snapshot_ns,
                    snapshot_rows: r.snapshot_rows,
                    has_zahir: r.has_zahir,
                    current: Some(r.current),
                })
                .collect()
        } else {
            all_indexed_roots_alphabetical()
                .into_iter()
                .map(|p| {
                    let stats = discover_root(&p);
                    RootJsonRow {
                        path: p.display().to_string(),
                        last_snapshot_ns: stats.last_snapshot_ns,
                        snapshot_rows: stats.snapshot_rows,
                        has_zahir: stats.has_zahir,
                        current: None,
                    }
                })
                .collect()
        };
    emit_roots(&rows, args.json)
}

fn emit_roots(rows: &[RootJsonRow], json: bool) -> Result<(), anyhow::Error> {
    if json {
        return emit_json(&RootsJson {
            schema_version: SCHEMA_VERSION,
            roots: rows
                .iter()
                .map(|r| RootJsonRow {
                    path: r.path.clone(),
                    last_snapshot_ns: r.last_snapshot_ns,
                    snapshot_rows: r.snapshot_rows,
                    has_zahir: r.has_zahir,
                    current: r.current,
                })
                .collect(),
        });
    }
    println!(
        "{:<20} {:>8}  {:<5}  PATH",
        "LAST_SNAPSHOT", "ROWS", "ZAHIR"
    );
    for r in rows {
        let stamp = r
            .last_snapshot_ns
            .map(format_timestamp_ns)
            .unwrap_or_else(|| "-".to_string());
        println!(
            "{:<20} {:>8}  {:<5}  {}",
            stamp,
            r.snapshot_rows,
            if r.has_zahir { "yes" } else { "no" },
            r.path
        );
    }
    eprintln!("{} roots", rows.len());
    Ok(())
}
