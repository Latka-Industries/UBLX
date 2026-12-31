//! Catalog format version for 0.4.0 force-migrate (THI-948).
//!
//! Pre-0.4.0 DBs have no `catalog_meta` row (or a version other than [`CATALOG_VERSION`]).
//! Query / doctor / serve refuse those files until a snapshot rewrites them.

use std::path::Path;

use anyhow::{Context, bail};
use rusqlite::{Connection, OptionalExtension};

use crate::db_ops::{SnapshotReaderPreference, UblxDbSchema, snapshot_reader_path_with};

/// On-disk catalog format written by this crate. Independent of the workspace crate version.
pub const CATALOG_VERSION: &str = "0.4.0";

/// True when `conn` has `catalog_meta.version` equal to [`CATALOG_VERSION`].
#[must_use]
pub fn catalog_is_current_conn(conn: &Connection) -> bool {
    catalog_version_from_conn(conn).as_deref() == Some(CATALOG_VERSION)
}

/// Stored catalog version, or `None` when the table/row is missing or unreadable.
#[must_use]
pub fn catalog_version_from_conn(conn: &Connection) -> Option<String> {
    let has_table: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='catalog_meta'",
            [],
            |row| row.get(0),
        )
        .ok()?;
    if has_table != 1 {
        return None;
    }
    conn.query_row("SELECT version FROM catalog_meta WHERE id = 1", [], |row| {
        row.get(0)
    })
    .optional()
    .ok()
    .flatten()
}

/// True when a readable catalog file exists and is not [`CATALOG_VERSION`].
///
/// Missing catalogs are not a migrate case (callers treat them as absent).
#[must_use]
pub fn catalog_needs_force_migrate(db_path: &Path) -> bool {
    let Some(read_path) = snapshot_reader_path_with(db_path, SnapshotReaderPreference::PreferUblx)
    else {
        return false;
    };
    let Ok(conn) = Connection::open(&read_path) else {
        return true;
    };
    !catalog_is_current_conn(&conn)
}

/// Write [`CATALOG_VERSION`] into `catalog_meta` (creates the table when missing).
///
/// # Errors
///
/// Returns [`anyhow::Error`] on `SQLite` errors.
pub fn stamp_catalog_version(conn: &Connection) -> Result<(), anyhow::Error> {
    conn.execute_batch(UblxDbSchema::CREATE_CATALOG_META)
        .context("failed to create catalog_meta")?;
    conn.execute(
        "INSERT OR REPLACE INTO catalog_meta (id, version) VALUES (1, ?1)",
        [CATALOG_VERSION],
    )
    .context("failed to stamp catalog version")?;
    Ok(())
}

/// Error when query / doctor / serve open a pre-0.4.0 catalog.
#[must_use]
pub fn pre_040_refuse_message(dir: &Path, db_path: &Path) -> String {
    format!(
        "pre-0.4.0 catalog for {} ({}); run `ublx` or `ublx --snapshot-only` in that directory to migrate and resnapshot",
        dir.display(),
        db_path.display()
    )
}

/// Fail closed when the opened catalog is missing [`CATALOG_VERSION`].
///
/// # Errors
///
/// Returns `Err` when the catalog is pre-0.4.0 or the version cannot be read as current.
pub fn refuse_if_pre_040(
    conn: &Connection,
    dir: &Path,
    db_path: &Path,
) -> Result<(), anyhow::Error> {
    if catalog_is_current_conn(conn) {
        return Ok(());
    }
    bail!("{}", pre_040_refuse_message(dir, db_path));
}

/// Drop lens membership for paths that are not in the current snapshot (e.g. after new excludes).
/// Lens names stay even when every path was dropped.
///
/// # Errors
///
/// Returns [`anyhow::Error`] on `SQLite` errors.
pub fn prune_lens_paths_missing_from_snapshot(conn: &Connection) -> Result<(), anyhow::Error> {
    conn.execute_batch(
        "
DELETE FROM lens_path
WHERE path_id IN (
    SELECT p.id FROM path p
    WHERE NOT EXISTS (SELECT 1 FROM snapshot s WHERE s.path = p.path)
);
DELETE FROM path
WHERE id NOT IN (SELECT path_id FROM lens_path);
",
    )
    .context("failed to prune lens paths missing from snapshot")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db_ops::UblxDbSchema;
    use rusqlite::Connection;

    fn mem_schema_without_meta() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "
CREATE TABLE snapshot (
    path TEXT PRIMARY KEY,
    mtime_ns INTEGER NOT NULL,
    size INTEGER NOT NULL,
    hash BLOB,
    category TEXT,
    zahir_json TEXT
);
",
        )
        .unwrap();
        conn
    }

    #[test]
    fn missing_catalog_meta_is_pre_040() {
        let conn = mem_schema_without_meta();
        assert!(!catalog_is_current_conn(&conn));
        assert!(catalog_version_from_conn(&conn).is_none());
        let err = refuse_if_pre_040(&conn, Path::new("/tmp/root"), Path::new("/tmp/root.ublx"))
            .unwrap_err();
        assert!(
            err.to_string().contains("pre-0.4.0 catalog"),
            "refuse message: {err}"
        );
    }

    #[test]
    fn stamped_schema_is_current() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(&UblxDbSchema::create_ublx_db_sql())
            .unwrap();
        stamp_catalog_version(&conn).unwrap();
        assert!(catalog_is_current_conn(&conn));
        assert_eq!(
            catalog_version_from_conn(&conn).as_deref(),
            Some(CATALOG_VERSION)
        );
        refuse_if_pre_040(&conn, Path::new("/tmp/root"), Path::new("/tmp/root.ublx")).unwrap();
    }

    #[test]
    fn older_catalog_version_is_pre_040() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(&UblxDbSchema::create_ublx_db_sql())
            .unwrap();
        conn.execute(
            "INSERT INTO catalog_meta (id, version) VALUES (1, '0.3.2')",
            [],
        )
        .unwrap();
        assert!(!catalog_is_current_conn(&conn));
    }

    #[test]
    fn file_without_catalog_version_needs_force_migrate() {
        let path = std::env::temp_dir().join(format!(
            "ublx-thi-948-old-{}.ublx",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("unix epoch")
                .as_nanos()
        ));
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch(
            "
CREATE TABLE snapshot (
    path TEXT PRIMARY KEY,
    mtime_ns INTEGER NOT NULL,
    size INTEGER NOT NULL,
    hash BLOB,
    category TEXT,
    zahir_json TEXT
);
INSERT INTO snapshot (path, mtime_ns, size, category, zahir_json)
VALUES ('old.txt', 1, 1, 'Text', '');
",
        )
        .unwrap();
        drop(conn);
        assert!(catalog_needs_force_migrate(&path));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn prune_lens_paths_drops_missing_snapshot_rows_and_keeps_lens() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(&UblxDbSchema::create_ublx_db_sql())
            .unwrap();
        conn.execute_batch(
            "
INSERT INTO snapshot (path, mtime_ns, size, category, zahir_json)
VALUES ('keep.txt', 1, 1, 'Text', '');
INSERT INTO lens (name) VALUES ('picks');
INSERT INTO path (path) VALUES ('keep.txt');
INSERT INTO path (path) VALUES ('target/secret.txt');
INSERT INTO lens_path (lens_id, path_id, position)
SELECT lens.id, path.id, 0 FROM lens, path WHERE lens.name = 'picks' AND path.path = 'keep.txt';
INSERT INTO lens_path (lens_id, path_id, position)
SELECT lens.id, path.id, 1 FROM lens, path WHERE lens.name = 'picks' AND path.path = 'target/secret.txt';
",
        )
        .unwrap();
        prune_lens_paths_missing_from_snapshot(&conn).unwrap();
        let lens_count: i64 = conn
            .query_row("SELECT COUNT(*) FROM lens WHERE name = 'picks'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(lens_count, 1);
        let kept: Vec<String> = {
            let mut stmt = conn
                .prepare(
                    "SELECT p.path FROM lens_path lp JOIN path p ON p.id = lp.path_id ORDER BY lp.position",
                )
                .unwrap();
            stmt.query_map([], |row| row.get(0))
                .unwrap()
                .map(|r| r.unwrap())
                .collect()
        };
        assert_eq!(kept, vec!["keep.txt".to_string()]);
        let dropped: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM path WHERE path = 'target/secret.txt'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(dropped, 0);
    }
}
