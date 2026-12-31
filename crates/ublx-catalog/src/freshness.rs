//! Agent catalog freshness: last snapshot time, row counts, Zahir presence, tree vs DB.

use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::time::UNIX_EPOCH;

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::db_ops::UblxDbStatements;
use crate::open::open_catalog_for_read;
use crate::paths::UblxPaths;
use crate::util::normalize_snapshot_rel_path_str;
use crate::zarr::collapse_zarr_path_mtimes;

/// Agent JSON contract version for 0.4.0 (`schema_version`).
pub const SCHEMA_VERSION: u32 = 1;

/// Hidden-file skip pattern used by Nefaxer (`show_hidden_files = false`).
pub const HIDDEN_EXCLUDE_PATTERN: &str = ".*";

/// Discovery stats for one indexed root (`ublx roots` / `GET /roots`).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct RootDiscovery {
    pub path: String,
    pub last_snapshot_ns: Option<i64>,
    pub snapshot_rows: i64,
    pub has_zahir: bool,
}

/// Freshness fields shared by `query --json` and `doctor --json`.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct CatalogFreshness {
    pub last_snapshot_ns: Option<i64>,
    pub tree_newer_than_db: bool,
}

/// Walk excludes and symlink policy for [`tree_newer_than_catalog`].
#[derive(Clone, Debug, Default)]
pub struct WalkOpts {
    pub exclude: Vec<String>,
    pub follow_links: bool,
}

impl WalkOpts {
    /// Defaults with catalog-built-in excludes and hidden files skipped.
    #[must_use]
    pub fn defaults_for(dir: &Path) -> Self {
        Self {
            exclude: default_walk_excludes(dir, false, &[]),
            follow_links: false,
        }
    }
}

/// Latest `delta_log.created_ns` (same source as TUI/web **Last Snapshot**).
#[must_use]
pub fn last_snapshot_ns(conn: &Connection) -> Option<i64> {
    conn.query_row("SELECT MAX(created_ns) FROM delta_log", [], |row| {
        row.get::<_, Option<i64>>(0)
    })
    .ok()
    .flatten()
}

/// Snapshot row count (`snapshot_rows`).
#[must_use]
pub fn snapshot_rows(conn: &Connection) -> i64 {
    conn.query_row("SELECT COUNT(*) FROM snapshot", [], |row| row.get(0))
        .unwrap_or(0)
}

/// True when any snapshot row has non-empty `zahir_json`.
#[must_use]
pub fn catalog_has_zahir(conn: &Connection) -> bool {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM snapshot WHERE zahir_json IS NOT NULL AND zahir_json != '')",
        [],
        |row| row.get::<_, i64>(0),
    )
    .map(|n| n != 0)
    .unwrap_or(false)
}

/// Freshness for an already-open catalog.
#[must_use]
pub fn freshness_from_conn(conn: &Connection, dir: &Path, opts: &WalkOpts) -> CatalogFreshness {
    CatalogFreshness {
        last_snapshot_ns: last_snapshot_ns(conn),
        tree_newer_than_db: tree_newer_than_catalog(dir, conn, opts),
    }
}

/// Open `dir`'s catalog and collect discovery stats.
///
/// Unreadable or pre-0.4.0 catalogs still return the path, with a null snapshot time and zero counts.
#[must_use]
pub fn discover_root(dir: &Path) -> RootDiscovery {
    let path = dir.display().to_string();
    match open_catalog_for_read(dir) {
        Ok(handle) => RootDiscovery {
            path,
            last_snapshot_ns: last_snapshot_ns(&handle.conn),
            snapshot_rows: snapshot_rows(&handle.conn),
            has_zahir: catalog_has_zahir(&handle.conn),
        },
        Err(_) => RootDiscovery {
            path,
            last_snapshot_ns: None,
            snapshot_rows: 0,
            has_zahir: false,
        },
    }
}

/// True when the tree looks newer than the catalog: extra/missing paths or a stored mtime mismatch.
#[must_use]
pub fn tree_newer_than_catalog(dir: &Path, conn: &Connection, opts: &WalkOpts) -> bool {
    let catalog = match load_snapshot_mtimes(conn) {
        Ok(map) => map,
        Err(_) => return true,
    };
    let mut seen: HashMap<String, i64> = HashMap::new();
    if walk_indexable_paths(dir, dir, opts, &mut seen).is_err() {
        return true;
    }
    // Snapshot stores one collapsed row per `*.zarr` store; inners must use that same identity.
    let seen = collapse_zarr_path_mtimes(seen);
    if seen.len() != catalog.len() {
        return true;
    }
    for (rel, disk_mtime) in &seen {
        match catalog.get(rel) {
            Some(Some(stored)) if stored == disk_mtime => {}
            Some(None) => {}
            _ => return true,
        }
    }
    catalog.keys().any(|rel| !seen.contains_key(rel))
}

/// Default walk excludes: implicit artifacts, built-in snapshot skips, optional hidden `.*`.
#[must_use]
pub fn default_walk_excludes(
    dir: &Path,
    show_hidden_files: bool,
    user_exclude: &[String],
) -> Vec<String> {
    let mut exclude = UblxPaths::new(dir).exclude();
    exclude.extend(user_exclude.iter().cloned());
    if !show_hidden_files {
        exclude.push(HIDDEN_EXCLUDE_PATTERN.to_string());
    }
    exclude
}

/// True when `name` matches any exclude pattern as a path segment (Nefaxer glob: `*` / `?`).
#[must_use]
pub fn name_excluded(name: &str, exclude: &[String]) -> bool {
    is_os_junk_name(name)
        || exclude
            .iter()
            .any(|pattern| pattern_matches_segment(pattern, name))
}

fn load_snapshot_mtimes(
    conn: &Connection,
) -> Result<HashMap<String, Option<i64>>, rusqlite::Error> {
    let mut stmt = conn.prepare(UblxDbStatements::SELECT_SNAPSHOT_PATH_MTIME_ALL)?;
    let rows = stmt.query_map([], |row| {
        Ok((
            normalize_snapshot_rel_path_str(&row.get::<_, String>(0)?),
            row.get::<_, Option<i64>>(1)?,
        ))
    })?;
    let mut out = HashMap::new();
    for r in rows {
        let (path, mtime) = r?;
        out.insert(path, mtime);
    }
    Ok(out)
}

fn walk_indexable_paths(
    root: &Path,
    current: &Path,
    opts: &WalkOpts,
    out: &mut HashMap<String, i64>,
) -> std::io::Result<()> {
    let entries = match fs::read_dir(current) {
        Ok(rd) => rd,
        Err(_) => return Ok(()),
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name_excluded(name, &opts.exclude) {
            continue;
        }
        let meta = match fs::symlink_metadata(&path) {
            Ok(m) => m,
            Err(_) => continue,
        };
        if meta.file_type().is_symlink() && !opts.follow_links {
            continue;
        }
        let followed = if meta.file_type().is_symlink() && opts.follow_links {
            fs::metadata(&path).unwrap_or(meta)
        } else {
            meta
        };
        if followed.is_dir() {
            let rel = relative_snapshot_path(root, &path);
            out.insert(rel, mtime_ns_from_meta(&followed));
            walk_indexable_paths(root, &path, opts, out)?;
            continue;
        }
        if !followed.is_file() {
            continue;
        }
        let rel = relative_snapshot_path(root, &path);
        out.insert(rel, mtime_ns_from_meta(&followed));
    }
    Ok(())
}

fn relative_snapshot_path(root: &Path, path: &Path) -> String {
    let rel = path.strip_prefix(root).unwrap_or(path);
    normalize_snapshot_rel_path_str(&rel.to_string_lossy())
}

fn mtime_ns_from_meta(meta: &fs::Metadata) -> i64 {
    meta.modified().map_or(0, |t| {
        t.duration_since(UNIX_EPOCH)
            .map_or(0, |d| i64::try_from(d.as_nanos()).unwrap_or(i64::MAX))
    })
}

fn is_os_junk_name(name: &str) -> bool {
    matches!(
        name,
        ".DS_Store"
            | ".AppleDouble"
            | ".LSOverride"
            | "Thumbs.db"
            | "ehthumbs.db"
            | "Desktop.ini"
            | "$RECYCLE.BIN"
            | ".directory"
    ) || name.starts_with("._")
        || name.starts_with(".Trash-")
}

fn pattern_matches_segment(pattern: &str, name: &str) -> bool {
    if pattern == HIDDEN_EXCLUDE_PATTERN {
        return name.starts_with('.');
    }
    let pattern = pattern.strip_prefix('!').unwrap_or(pattern);
    if !pattern.contains('*') && !pattern.contains('?') {
        return name == pattern;
    }
    glob_match(pattern.as_bytes(), name.as_bytes())
}

fn glob_match(pattern: &[u8], name: &[u8]) -> bool {
    glob_match_at(pattern, name, 0, 0)
}

fn glob_match_at(pattern: &[u8], name: &[u8], mut pi: usize, mut ni: usize) -> bool {
    while pi < pattern.len() {
        match pattern[pi] {
            b'*' => {
                pi += 1;
                if pi == pattern.len() {
                    return true;
                }
                while ni <= name.len() {
                    if glob_match_at(pattern, name, pi, ni) {
                        return true;
                    }
                    ni += 1;
                }
                return false;
            }
            b'?' => {
                if ni >= name.len() {
                    return false;
                }
                pi += 1;
                ni += 1;
            }
            c => {
                if ni >= name.len() || name[ni] != c {
                    return false;
                }
                pi += 1;
                ni += 1;
            }
        }
    }
    ni == name.len()
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;

    fn mem_catalog() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE snapshot (
                path TEXT PRIMARY KEY,
                mtime_ns INTEGER,
                zahir_json TEXT
            );
            CREATE TABLE delta_log (created_ns INTEGER NOT NULL);
            INSERT INTO snapshot (path, mtime_ns, zahir_json) VALUES
                ('a.rs', 10, ''),
                ('b.rs', 20, '{\"ok\":true}');
            INSERT INTO delta_log (created_ns) VALUES (100), (250);",
        )
        .unwrap();
        conn
    }

    #[test]
    fn last_snapshot_and_zahir_and_rows() {
        let conn = mem_catalog();
        assert_eq!(last_snapshot_ns(&conn), Some(250));
        assert_eq!(snapshot_rows(&conn), 2);
        assert!(catalog_has_zahir(&conn));
    }

    #[test]
    fn hidden_and_env_globs_match_segments() {
        assert!(pattern_matches_segment(".*", ".github"));
        assert!(!pattern_matches_segment(".git", ".github"));
        assert!(pattern_matches_segment(".env.*", ".env.local"));
        assert!(!pattern_matches_segment(".env.*", ".env"));
        assert!(pattern_matches_segment("target", "target"));
        assert!(is_os_junk_name(".DS_Store"));
        assert!(is_os_junk_name("._Icon"));
    }

    fn unique_tmp(prefix: &str) -> std::path::PathBuf {
        let tmp = std::env::temp_dir().join(format!(
            "{prefix}_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("unix epoch")
                .as_nanos()
        ));
        std::fs::create_dir_all(&tmp).unwrap();
        tmp
    }

    fn collect_walk_mtimes(root: &Path, current: &Path, out: &mut HashMap<String, i64>) {
        let entries = std::fs::read_dir(current).unwrap();
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if name_excluded(name, &WalkOpts::defaults_for(root).exclude) {
                continue;
            }
            let meta = std::fs::symlink_metadata(&path).unwrap();
            if meta.file_type().is_symlink() {
                continue;
            }
            let rel = relative_snapshot_path(root, &path);
            out.insert(rel, mtime_ns_from_meta(&meta));
            if meta.is_dir() {
                collect_walk_mtimes(root, &path, out);
            }
        }
    }

    fn catalog_from_collapsed_walk(dir: &Path) -> Connection {
        let mut seen = HashMap::new();
        collect_walk_mtimes(dir, dir, &mut seen);
        let collapsed = crate::zarr::collapse_zarr_path_mtimes(seen);
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE snapshot (
                path TEXT PRIMARY KEY,
                mtime_ns INTEGER,
                zahir_json TEXT
            );",
        )
        .unwrap();
        for (path, mtime) in collapsed {
            conn.execute(
                "INSERT INTO snapshot (path, mtime_ns, zahir_json) VALUES (?1, ?2, '')",
                rusqlite::params![path, mtime],
            )
            .unwrap();
        }
        conn
    }

    #[test]
    fn freshness_false_when_catalog_matches_collapsed_zarr_store() {
        let tmp = unique_tmp("ublx_fresh_zarr");
        std::fs::write(tmp.join("keep.txt"), b"visible").unwrap();
        std::fs::create_dir_all(tmp.join("grid.zarr").join("c")).unwrap();
        std::fs::write(tmp.join("grid.zarr").join("zarr.json"), b"{}").unwrap();
        std::fs::write(tmp.join("grid.zarr").join("c").join("0"), b"chunk").unwrap();

        let conn = catalog_from_collapsed_walk(&tmp);
        let opts = WalkOpts::defaults_for(&tmp);
        assert!(
            !tree_newer_than_catalog(&tmp, &conn, &opts),
            "collapsed zarr snapshot should match the live tree"
        );

        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(tmp.join("grid.zarr").join("c").join("0"), b"changed-chunk").unwrap();
        assert!(
            tree_newer_than_catalog(&tmp, &conn, &opts),
            "inner zarr change should mark the tree newer"
        );

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
