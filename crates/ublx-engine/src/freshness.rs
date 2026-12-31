//! Snapshot walk options and catalog freshness for doctor / query / roots.

use std::path::Path;

use ublx_catalog::freshness::{
    CatalogFreshness, WalkOpts, default_walk_excludes, freshness_from_conn, name_excluded,
};
use ublx_catalog::open::CatalogHandle;
use ublx_config::{UblxOpts, UblxPaths};

/// Overlay used at last snapshot (cache), else merged global + local TOML.
#[must_use]
pub fn walk_opts_for_dir(dir: &Path) -> WalkOpts {
    let paths = UblxPaths::new(dir);
    let overlay = UblxOpts::load_overlay_from_cache(&paths)
        .unwrap_or_else(|| UblxOpts::load_merged_overlay(&paths, None));
    let user_exclude = overlay.exclude.unwrap_or_default();
    let show_hidden = overlay.show_hidden_files.unwrap_or(false);
    WalkOpts {
        exclude: default_walk_excludes(dir, show_hidden, &user_exclude),
        follow_links: overlay.follow_links.unwrap_or(false),
    }
}

/// Freshness for an open catalog handle.
#[must_use]
pub fn freshness_for_handle(handle: &CatalogHandle) -> CatalogFreshness {
    let opts = walk_opts_for_dir(&handle.paths.dir);
    freshness_from_conn(&handle.conn, &handle.paths.dir, &opts)
}

/// Freshness when the catalog cannot be opened: null snapshot time; tree vs DB file mtime.
#[must_use]
pub fn freshness_without_catalog(dir: &Path, db_path: &Path) -> CatalogFreshness {
    let opts = walk_opts_for_dir(dir);
    CatalogFreshness {
        last_snapshot_ns: None,
        tree_newer_than_db: tree_newer_than_db_file(dir, db_path, &opts),
    }
}

fn tree_newer_than_db_file(dir: &Path, db_path: &Path, opts: &WalkOpts) -> bool {
    let db_mtime = std::fs::metadata(db_path)
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .and_then(|d| i64::try_from(d.as_nanos()).ok());
    let Some(db_mtime) = db_mtime else {
        return dir.is_dir();
    };
    newest_indexable_mtime(dir, opts).is_some_and(|tree| tree > db_mtime)
}

fn newest_indexable_mtime(current: &Path, opts: &WalkOpts) -> Option<i64> {
    let entries = std::fs::read_dir(current).ok()?;
    let mut newest: Option<i64> = None;
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name_excluded(name, &opts.exclude) {
            continue;
        }
        let meta = std::fs::symlink_metadata(&path).ok()?;
        if meta.file_type().is_symlink() && !opts.follow_links {
            continue;
        }
        if path.is_dir() {
            if let Some(child) = newest_indexable_mtime(&path, opts) {
                newest = Some(newest.map_or(child, |n| n.max(child)));
            }
            let dir_mtime = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .and_then(|d| i64::try_from(d.as_nanos()).ok())
                .unwrap_or(0);
            newest = Some(newest.map_or(dir_mtime, |n| n.max(dir_mtime)));
            continue;
        }
        if !path.is_file() {
            continue;
        }
        let mtime = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .and_then(|d| i64::try_from(d.as_nanos()).ok())
            .unwrap_or(0);
        newest = Some(newest.map_or(mtime, |n| n.max(mtime)));
    }
    newest
}
