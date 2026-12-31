//! Catalog paths, `SQLite` schema/ops, and headless open/read (THI-155 Phase 2).
//!
//! Layers, bottom up:
//! - [`paths`]: names, user dirs, and [`UblxPaths`] for an indexed root.
//! - [`db_ops`]: `.ublx` schema plus snapshot / settings / `delta_log` / lens reads and writes.
//! - [`open`] / [`read`]: resolve a directory to a read connection and run shared list/detail queries.
//!
//! Nothing here depends on the TUI, `UblxOpts`, or the `ublx` `serve` feature: `nefaxer` / `zahirscan`
//! types are used directly ([`nefax`], [`zahir`]) and callers pass plain data ([`UblxSettings`]) or
//! closures instead of app options.

pub mod db_ops;
pub mod freshness;
pub mod nefax;
pub mod open;
pub mod paths;
pub mod read;
pub mod settings;
pub mod util;
pub mod version;
pub mod zahir;
pub mod zahir_run;
pub mod zahir_status;
pub mod zarr;

pub use nefax::{NefaxDiff, NefaxPathMeta, NefaxResult};
pub use paths::{
    DEFAULT_SNAPSHOT_EXCLUDE, UBLX_NAMES, UblxNames, UblxPaths, cache_dir, config_dir, db_dir,
    get_log_path, global_config_toml, hash_suffix_from_db_stem, is_hex_hash16,
    last_applied_config_path, normalize_rel_path_for_policy, path_is_under_or_equal, path_to_hex,
    rel_path_is_exact_local_config_toml,
};
pub use settings::UblxSettings;
pub use util::{
    canonicalize_dir_to_ublx, expand_home_dir_arg, get_created_ns,
    name_has_suffix_ignore_ascii_case, normalize_snapshot_rel_path_str,
    path_last_segment_has_suffix_ignore_ascii_case, snapshot_rel_path_buf,
    str_contains_ignore_ascii_case, try_validate_dir,
};
pub use version::{
    CATALOG_VERSION, catalog_is_current_conn, catalog_needs_force_migrate,
    catalog_version_from_conn, pre_040_refuse_message, prune_lens_paths_missing_from_snapshot,
    refuse_if_pre_040, stamp_catalog_version,
};
pub use zahir::{
    ZahirFT, ZahirOutput, ZahirResult, file_type_from_metadata_name, get_zahir_output_by_path,
    zahir_metadata_name_from_indexed_file, zahir_metadata_name_from_path_hint,
    zahir_output_to_json, zahir_output_to_json_for_path,
};
pub use zahir_run::{
    AUTO_ZAHIR_BUDGET_BYTES, AUTO_ZAHIR_BUDGET_FILES, AUTO_ZAHIR_TEXT_MIN_BYTES,
    AutoZahirCandidate, AutoZahirSelection, auto_zahir_priority_tier, kind_size_auto_zahir,
    select_auto_zahir,
};
pub use zahir_status::{
    ZahirQueueState, ZahirQueueStatus, load_zahir_status, write_zahir_status, zahir_status_path,
    zahir_status_path_for_db,
};
pub use zarr::{
    collapse_zarr_path_mtimes, is_zarr_store_root_rel_path, nefax_collapse_zarr_inners,
    nefax_diff_collapse_zarr_inners, nefax_diff_reconcile_zarr_stores,
    zarr_collapse_to_store_root_path, zarr_collapse_to_store_root_path_or_same,
    zarr_store_root_path_str,
};
