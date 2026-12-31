//! `ZahirScan` integration: batch (sequential) and stream entry points, plus Zarr path helpers.
//!
//! File-type hints and `zahir_json` serialization moved to `ublx_catalog::zahir` (the crate that writes
//! those snapshot columns) and are re-exported here. Zarr store collapse lives in `ublx_catalog::zarr`
//! so snapshot, freshness, and auto-Zahir share one identity rule.

use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;

use log::debug;
use zahirscan;

use crate::config::UblxOpts;
use ublx_catalog::str_contains_ignore_ascii_case;
use ublx_catalog::zarr::is_zarr_store_root_path;

use super::nefax_ops;

const ZARR_SUFFIX: &str = zahirscan::utils::zarr_paths::ZARR_EXTENSION;

/// Zarr store identity and Nefax collapse. Shared with catalog freshness.
pub use ublx_catalog::{
    collapse_zarr_path_mtimes, is_zarr_store_root_rel_path, nefax_collapse_zarr_inners,
    nefax_diff_collapse_zarr_inners, nefax_diff_reconcile_zarr_stores,
    zarr_collapse_to_store_root_path, zarr_collapse_to_store_root_path_or_same,
};

pub type ZahirOutputSink = zahirscan::OutputSink;
pub type ZahirOutputMode = zahirscan::OutputMode;
pub type ZahirRC = zahirscan::RuntimeConfig;

/// Snapshot-facing aliases and the pure file-type / `zahir_json` helpers are owned by `ublx-catalog`
/// (it writes those columns); the `extract_zahir` runners below stay here.
pub use ublx_catalog::{
    ZahirFT, ZahirOutput, ZahirResult, file_type_from_metadata_name, get_zahir_output_by_path,
    zahir_metadata_name_from_indexed_file, zahir_metadata_name_from_path_hint,
    zahir_output_to_json, zahir_output_to_json_for_path,
};

/// Safe ffprobe invocation (JSON format/streams). Delegates to [`zahirscan::utils::ffprobe_handler::run_ffprobe_safe`].
pub use zahirscan::utils::ffprobe_handler::run_ffprobe_safe;

/// `true` when `s` is the zahir display name for Zarr (e.g. snapshot `category` for a Zarr store).
#[inline]
#[must_use]
pub fn is_zarr_category_str(s: &str) -> bool {
    file_type_from_metadata_name(s) == Some(ZahirFT::Zarr)
}

/// Sniff delimiter from the first lines of `content` (comma, semicolon, tab, pipe, colon).
/// Use as a **fallback** when the file path has no recognized extension (see [`delimiter_from_path_for_viewer`]).
#[must_use]
pub fn detect_delimiter_byte(content: &str) -> u8 {
    zahirscan::parsers::structured::detect_delimiter_byte(content)
}

/// Delimiter implied by the path’s extension, when it matches zahirscan’s delimited types.
/// `.csv` → comma, `.tsv` / `.tab` → tab, `.psv` → pipe; otherwise [`None`] (caller should use [`detect_delimiter_byte`]).
#[must_use]
pub fn delimiter_from_path_for_viewer(path: &str) -> Option<u8> {
    let ext = Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)?;
    match ext.as_str() {
        "csv" => Some(b','),
        "tsv" | "tab" => Some(b'\t'),
        "psv" => Some(b'|'),
        _ => None,
    }
}

// --- extract_zahir entry points ---------------------------------------------

/// True if we should run zahir on this path (new or mtime changed). Skip when prior exists and mtime is unchanged.
#[must_use]
pub fn needs_zahir(
    prior_nefax: Option<&nefax_ops::NefaxResult>,
    path: &PathBuf,
    current_mtime_ns: i64,
) -> bool {
    match prior_nefax.and_then(|p| p.get(path)) {
        Some(prior_meta) => prior_meta.mtime_ns != current_mtime_ns,
        None => true,
    }
}

/// When `paths` is empty, log and return a default result so callers skip `extract_zahir`.
fn zahir_empty_when_no_paths(
    paths: &[String],
    mode_label: &'static str,
) -> Option<zahirscan::ZahirScanResult> {
    if paths.is_empty() {
        debug!("zahir {mode_label}: no paths received, returning empty result");
        Some(zahirscan::ZahirScanResult::default())
    } else {
        None
    }
}

/// Run zahir on a full set of paths (sequential mode). Uses [`OutputMode::Full`] and the given config.
///
/// If the path list is empty, returns [`ZahirScanResult::default`] without calling zahirscan.
///
/// # Errors
///
/// Returns [`anyhow::Error`] when zahirscan fails (including when no paths are scannable).
pub fn run_zahir_batch(
    paths: &[impl AsRef<Path>],
    ublx_opts: &UblxOpts,
) -> Result<zahirscan::ZahirScanResult, anyhow::Error> {
    let config = ublx_opts.zahir_runtime_config();
    let path_strings: Vec<String> = paths
        .iter()
        .map(|p| p.as_ref().to_string_lossy().into_owned())
        .collect();
    if let Some(empty) = zahir_empty_when_no_paths(&path_strings, "batch") {
        return Ok(empty);
    }
    zahirscan::extract_zahir(
        path_strings,
        config.output_mode,
        Some(&config),
        None,
        &ZahirOutputSink::Collect,
    )
}

/// Run zahir on paths from a channel. Drains `paths_rx` until closed (same as [`zahirscan::extract_zahir_from_stream`]), then runs [`extract_zahir`].
/// Use `ZahirOutputSink::Collect` to get all outputs in the result (default).
/// Use `ZahirOutputSink::Channel(tx)` to stream each `(path, Output)` to a receiver so ublx can write to the DB incrementally.
///
/// If no paths were received, returns [`ZahirScanResult::default`] without calling zahirscan.
///
/// # Errors
///
/// Returns [`anyhow::Error`] when zahirscan fails (including when no paths are scannable).
pub fn run_zahir_from_stream(
    paths_rx: &Receiver<String>,
    ublx_opts: &UblxOpts,
    output_sink: &ZahirOutputSink,
) -> Result<zahirscan::ZahirScanResult, anyhow::Error> {
    let config = ublx_opts.zahir_runtime_config();
    let path_strings: Vec<String> = paths_rx.iter().collect();
    if let Some(empty) = zahir_empty_when_no_paths(&path_strings, "stream") {
        return Ok(empty);
    }
    zahirscan::extract_zahir(
        path_strings,
        config.output_mode,
        Some(&config),
        None,
        output_sink,
    )
}

/// Keep only Zarr **store root** paths (drop `…/store.zarr/…` inners).
///
/// Same shape as zahirscan [`filter_zarr_input_paths`](zahirscan::utils::zarr_paths::filter_zarr_input_paths),
/// with an ASCII case-insensitive `.zarr` suffix so `store.Zarr` is treated as a store.
#[must_use]
pub fn zahir_zarr_path_filter(paths: &[impl AsRef<Path>]) -> Vec<String> {
    paths
        .iter()
        .map(|p| p.as_ref().to_string_lossy().into_owned())
        .filter(|p| {
            if !str_contains_ignore_ascii_case(p, ZARR_SUFFIX) {
                return true;
            }
            is_zarr_store_root_path(p)
        })
        .collect()
}
