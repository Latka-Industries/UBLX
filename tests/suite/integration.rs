//! Subprocess and full-frame smoke tests (binary + render pipeline without a real terminal).

use std::path::Path;
use std::process::Command;
use ublx::config::{
    DEFAULT_COMMAND_MODE_LEADER, UblxPaths, cache_dir, last_applied_config_path, path_to_hex,
};
use ublx::engine::db_ops::DuplicateGroupingMode;

fn ublx_bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_ublx"))
}

fn remove_if_exists(path_ref: &Path) {
    if path_ref.exists() {
        let _ = std::fs::remove_file(path_ref);
    }
}

/// Remove cache artifacts for the deterministic integration dir:
/// per-root DB files and per-root cached applied config.
fn cleanup_integration_test_cache(dir_ref: &Path) {
    let paths = UblxPaths::new(dir_ref);
    remove_if_exists(&paths.db());
    remove_if_exists(&paths.wal());
    remove_if_exists(&paths.shm());
    remove_if_exists(&paths.tmp());
    remove_if_exists(&paths.tmp_wal());
    remove_if_exists(&paths.tmp_shm());
    remove_if_exists(&paths.hidden_toml());
    remove_if_exists(&paths.visible_toml());
    if let Some(cfg) = last_applied_config_path(dir_ref) {
        remove_if_exists(&cfg);
    }
    if let Some(cache) = cache_dir() {
        let recents = cache
            .join("recents")
            .join(format!("{}.txt", path_to_hex(dir_ref)));
        remove_if_exists(&recents);
    }
}

fn unique_integration_dir(prefix: &str) -> std::path::PathBuf {
    let tmp = std::env::current_dir()
        .unwrap()
        .join("target")
        .join(format!(
            "{prefix}_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("unix epoch")
                .as_nanos()
        ));
    let _ = std::fs::create_dir_all(&tmp);
    tmp.canonicalize().expect("canonicalize integration dir")
}

fn combined_output(out: &std::process::Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

fn query_json(stdout: &[u8]) -> serde_json::Value {
    serde_json::from_slice(stdout).expect("query --json object")
}

fn query_entry_rows(stdout: &[u8]) -> Vec<serde_json::Value> {
    query_json(stdout)
        .get("entries")
        .and_then(|v| v.as_array())
        .cloned()
        .expect("query --json entries")
}

fn query_string_list(stdout: &[u8], key: &str) -> Vec<String> {
    query_json(stdout)
        .get(key)
        .and_then(|v| v.as_array())
        .expect("query --json string list")
        .iter()
        .filter_map(|v| v.as_str().map(str::to_string))
        .collect()
}

#[test]
fn help_exits_zero() {
    let out = ublx_bin().arg("--help").output().unwrap();
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("ublx") || stdout.contains("DIR"),
        "stdout: {}",
        stdout
    );
}

#[test]
fn snapshot_only_writes_db_and_hidden_toml() {
    let tmp = std::env::current_dir()
        .unwrap()
        .join("target")
        .join("ublx_integration_test_dir");
    let _ = std::fs::create_dir_all(&tmp);
    // Must match `validate_dir` → `canonicalize()` in main: `UblxPaths::db_stem` hashes this path.
    let tmp = tmp
        .canonicalize()
        .expect("canonicalize integration test dir");
    cleanup_integration_test_cache(&tmp);
    let paths = UblxPaths::new(&tmp);
    let out = ublx_bin()
        .arg("--snapshot-only")
        .arg(&tmp)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "exit: {:?}, stderr: {}",
        out.status.code(),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        paths.db().exists(),
        "expected ubli db after --snapshot-only"
    );
    assert!(
        paths.hidden_toml().exists(),
        "expected .ublx.toml after --snapshot-only in fresh dir"
    );
    let toml = std::fs::read_to_string(paths.hidden_toml()).unwrap();
    assert!(
        !toml.contains("enable_enhance_all") && !toml.contains("ask_enhance_on_new_root"),
        "fresh snapshot toml must not write removed Enhance-as-setting keys, got: {toml}"
    );
    cleanup_integration_test_cache(&tmp);
}

fn write_pre_040_catalog(dir: &Path, snapshot_paths: &[&str], lens_paths: &[&str]) {
    let paths = UblxPaths::new(dir);
    paths.ensure_db_dir().expect("ubli cache dir");
    let db = paths.db();
    let conn = rusqlite::Connection::open(&db).expect("open pre-0.4.0 db");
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
CREATE TABLE settings (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    num_threads INTEGER NOT NULL,
    drive_type TEXT NOT NULL,
    parallel_walk INTEGER NOT NULL,
    config_source TEXT
);
CREATE TABLE delta_log (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    created_ns INTEGER NOT NULL,
    path TEXT NOT NULL,
    mtime_ns INTEGER,
    size INTEGER,
    hash BLOB,
    delta_type TEXT NOT NULL
);
CREATE TABLE path (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    path TEXT NOT NULL UNIQUE
);
CREATE TABLE lens (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL UNIQUE
);
CREATE TABLE lens_path (
    lens_id INTEGER NOT NULL,
    path_id INTEGER NOT NULL,
    position INTEGER NOT NULL,
    PRIMARY KEY (lens_id, path_id)
);
INSERT INTO settings (id, num_threads, drive_type, parallel_walk) VALUES (1, 1, 'SSD', 0);
INSERT INTO lens (name) VALUES ('picks');
",
    )
    .expect("pre-0.4.0 schema");
    for (i, rel) in snapshot_paths.iter().enumerate() {
        conn.execute(
            "INSERT INTO snapshot (path, mtime_ns, size, category, zahir_json) VALUES (?1, 1, 1, 'Text', '')",
            [*rel],
        )
        .unwrap();
        if lens_paths.contains(rel) {
            conn.execute("INSERT INTO path (path) VALUES (?1)", [*rel])
                .unwrap();
            conn.execute(
                "INSERT INTO lens_path (lens_id, path_id, position)
                 SELECT lens.id, path.id, ?1 FROM lens, path WHERE lens.name = 'picks' AND path.path = ?2",
                rusqlite::params![i as i64, *rel],
            )
            .unwrap();
        }
    }
}

#[test]
fn pre_040_catalog_is_detected_and_query_doctor_refuse_until_migrate() {
    let tmp = unique_integration_dir("ublx_thi948_refuse");
    cleanup_integration_test_cache(&tmp);
    std::fs::write(tmp.join("keep.txt"), b"keep").unwrap();
    std::fs::create_dir_all(tmp.join("target")).unwrap();
    std::fs::write(tmp.join("target").join("secret.txt"), b"secret").unwrap();
    write_pre_040_catalog(
        &tmp,
        &["keep.txt", "target/secret.txt"],
        &["keep.txt", "target/secret.txt"],
    );
    std::fs::write(
        tmp.join(".ublx.toml"),
        "theme = \"Babel Blend\"\nhash = false\nshow_hidden_files = true\nenable_enhance_all = true\nask_enhance_on_new_root = true\nexclude = [\"secret_notes\"]\n\n[[enhance_policy]]\npath = \"vendor\"\npolicy = \"manual\"\n",
    )
    .unwrap();

    let query = ublx_bin()
        .args(["query", tmp.to_str().expect("utf8")])
        .output()
        .unwrap();
    let query_out = combined_output(&query);
    assert!(
        !query.status.success(),
        "query must refuse pre-0.4.0 catalog: {query_out}"
    );
    assert!(
        query_out.contains("pre-0.4.0 catalog"),
        "query refuse message: {query_out}"
    );

    let doctor = ublx_bin()
        .args(["doctor", tmp.to_str().expect("utf8")])
        .output()
        .unwrap();
    let doctor_out = combined_output(&doctor);
    assert!(
        !doctor.status.success(),
        "doctor must refuse pre-0.4.0 catalog: {doctor_out}"
    );
    assert!(
        doctor_out.contains("pre-0.4.0 catalog"),
        "doctor refuse message: {doctor_out}"
    );

    let snap = ublx_bin()
        .arg("--snapshot-only")
        .arg(&tmp)
        .output()
        .unwrap();
    assert!(
        snap.status.success(),
        "migrate snapshot failed: {}",
        combined_output(&snap)
    );

    let toml = std::fs::read_to_string(tmp.join(".ublx.toml")).unwrap();
    assert!(
        !toml.contains("enable_enhance_all") && !toml.contains("ask_enhance_on_new_root"),
        "migrated toml must drop removed Enhance-as-setting keys: {toml}"
    );
    assert!(
        toml.contains("enhance_policy") && toml.contains("vendor"),
        "migrated toml must keep subtree enhance_policy: {toml}"
    );
    assert!(toml.contains("Babel Blend"), "kept theme: {toml}");
    assert!(toml.contains("secret_notes"), "kept user exclude: {toml}");
    assert!(
        !toml.contains("\"target\"") && !toml.contains("node_modules"),
        "must not copy built-in excludes into toml: {toml}"
    );

    let query_ok = ublx_bin()
        .args(["query", tmp.to_str().expect("utf8"), "--json"])
        .output()
        .unwrap();
    assert!(
        query_ok.status.success(),
        "query after migrate: {}",
        combined_output(&query_ok)
    );
    let query_payload = query_json(&query_ok.stdout);
    assert_eq!(
        query_payload.get("schema_version").and_then(|v| v.as_u64()),
        Some(1),
        "query --json schema_version: {query_payload}"
    );
    let rows = query_entry_rows(&query_ok.stdout);
    assert!(
        rows.iter()
            .any(|r| r.get("path").and_then(|p| p.as_str()) == Some("keep.txt")),
        "keep.txt should remain after migrate: {rows:?}"
    );
    assert!(
        rows.iter()
            .all(|r| r.get("path").and_then(|p| p.as_str()) != Some("target/secret.txt")),
        "excluded target path must be gone after migrate: {rows:?}"
    );

    let lenses = ublx_bin()
        .args(["query", tmp.to_str().expect("utf8"), "--lenses", "--json"])
        .output()
        .unwrap();
    assert!(
        lenses.status.success(),
        "lenses after migrate: {}",
        combined_output(&lenses)
    );
    let lens_names = query_string_list(&lenses.stdout, "lenses");
    assert!(
        lens_names.iter().any(|n| n == "picks"),
        "lens names must be kept: {lens_names:?}"
    );

    let lens_rows = ublx_bin()
        .args([
            "query",
            tmp.to_str().expect("utf8"),
            "--lens",
            "picks",
            "--json",
        ])
        .output()
        .unwrap();
    assert!(
        lens_rows.status.success(),
        "lens entries after migrate: {}",
        combined_output(&lens_rows)
    );
    let lens_entries = query_entry_rows(&lens_rows.stdout);
    assert!(
        lens_entries
            .iter()
            .any(|r| r.get("path").and_then(|p| p.as_str()) == Some("keep.txt")),
        "lens should keep surviving path: {lens_entries:?}"
    );
    assert!(
        lens_entries
            .iter()
            .all(|r| r.get("path").and_then(|p| p.as_str()) != Some("target/secret.txt")),
        "lens should drop excluded path: {lens_entries:?}"
    );

    let doctor_ok = ublx_bin()
        .args(["doctor", tmp.to_str().expect("utf8")])
        .output()
        .unwrap();
    assert!(
        doctor_ok.status.success(),
        "doctor after migrate: {}",
        combined_output(&doctor_ok)
    );

    cleanup_integration_test_cache(&tmp);
    let _ = std::fs::remove_dir_all(&tmp);
}

#[cfg(feature = "serve")]
#[test]
fn serve_refuses_pre_040_catalog_until_migrate() {
    let tmp = unique_integration_dir("ublx_thi948_serve");
    cleanup_integration_test_cache(&tmp);
    std::fs::write(tmp.join("keep.txt"), b"keep").unwrap();
    write_pre_040_catalog(&tmp, &["keep.txt"], &["keep.txt"]);

    let serve = ublx_bin()
        .args([
            "serve",
            tmp.to_str().expect("utf8"),
            "--no-auto-snapshot",
            "--port",
            "18787",
        ])
        .output()
        .unwrap();
    let serve_out = combined_output(&serve);
    assert!(
        !serve.status.success(),
        "serve must refuse pre-0.4.0 catalog: {serve_out}"
    );
    assert!(
        serve_out.contains("pre-0.4.0 catalog"),
        "serve refuse message: {serve_out}"
    );

    cleanup_integration_test_cache(&tmp);
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn snapshot_only_auto_zahir_enriches_json_without_enhance_all() {
    let tmp = std::env::current_dir()
        .unwrap()
        .join("target")
        .join(format!(
            "ublx_thi943_auto_zahir_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("unix epoch")
                .as_nanos()
        ));
    let _ = std::fs::create_dir_all(&tmp);
    let tmp = tmp.canonicalize().expect("canonicalize thi-943 fixture");
    cleanup_integration_test_cache(&tmp);
    std::fs::write(tmp.join("data.json"), br#"{"ok":true}"#).unwrap();
    std::fs::write(
        tmp.join(".ublx.toml"),
        "enable_enhance_all = false\nask_enhance_on_new_root = true\nhash = false\n",
    )
    .unwrap();

    let out = ublx_bin()
        .arg("--snapshot-only")
        .arg(&tmp)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "exit: {:?}, stderr: {}",
        out.status.code(),
        String::from_utf8_lossy(&out.stderr)
    );

    let query = ublx_bin()
        .args(["query", tmp.to_str().expect("utf8"), "--json"])
        .output()
        .unwrap();
    assert!(
        query.status.success(),
        "query failed: {}",
        String::from_utf8_lossy(&query.stderr)
    );
    let rows = query_entry_rows(&query.stdout);
    let json_row = rows
        .iter()
        .find(|row| row.get("path").and_then(|p| p.as_str()) == Some("data.json"))
        .expect("data.json in catalog");
    assert_eq!(
        json_row.get("has_zahir").and_then(|v| v.as_bool()),
        Some(true),
        "built-in rule should auto-Zahir non-empty JSON: {json_row}"
    );

    let migrated_toml = std::fs::read_to_string(tmp.join(".ublx.toml")).unwrap();
    assert!(
        !migrated_toml.contains("enable_enhance_all")
            && !migrated_toml.contains("ask_enhance_on_new_root"),
        "snapshot-only should strip pre-0.4.0 Enhance-as-setting keys, got: {migrated_toml}"
    );

    let help = ublx_bin().arg("--help").output().unwrap();
    let help_txt = String::from_utf8_lossy(&help.stdout);
    assert!(
        !help_txt.contains("--enhance-all") && !help_txt.contains("--full-snapshot"),
        "help must not advertise Enhance-all snapshot flags: {help_txt}"
    );
    assert!(
        help_txt.contains("--children"),
        "help should document --children: {help_txt}"
    );
    assert!(
        help_txt.contains("roots"),
        "help should document roots: {help_txt}"
    );

    cleanup_integration_test_cache(&tmp);
    let _ = std::fs::remove_dir_all(&tmp);
}

fn query_snapshot_paths(dir: &Path) -> Vec<String> {
    let out = ublx_bin()
        .args(["query", dir.to_str().expect("utf8 temp dir"), "--json"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "query failed: {:?}, stderr: {}",
        out.status.code(),
        String::from_utf8_lossy(&out.stderr)
    );
    query_entry_rows(&out.stdout)
        .iter()
        .filter_map(|row| row.get("path").and_then(|p| p.as_str()).map(str::to_string))
        .collect()
}

fn path_has_segment(path: &str, segment: &str) -> bool {
    path.split('/').any(|part| part == segment)
}

#[test]
fn snapshot_defaults_skip_artifacts_secrets_and_git_but_keep_github() {
    let tmp = std::env::current_dir()
        .unwrap()
        .join("target")
        .join(format!(
            "ublx_thi944_defaults_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("unix epoch")
                .as_nanos()
        ));
    let _ = std::fs::create_dir_all(&tmp);
    let tmp = tmp.canonicalize().expect("canonicalize thi-944 fixture");
    cleanup_integration_test_cache(&tmp);

    std::fs::create_dir_all(tmp.join("target")).unwrap();
    std::fs::write(tmp.join("target").join("artifact.bin"), b"obj").unwrap();
    std::fs::create_dir_all(tmp.join("node_modules").join("pkg")).unwrap();
    std::fs::write(tmp.join("node_modules").join("pkg").join("index.js"), b"x").unwrap();
    std::fs::create_dir_all(tmp.join(".git")).unwrap();
    std::fs::write(tmp.join(".git").join("HEAD"), b"ref: refs/heads/main\n").unwrap();
    std::fs::create_dir_all(tmp.join(".github").join("workflows")).unwrap();
    std::fs::write(
        tmp.join(".github").join("workflows").join("ci.yml"),
        b"name: ci\n",
    )
    .unwrap();
    std::fs::write(tmp.join(".env"), b"SECRET=1\n").unwrap();
    std::fs::write(tmp.join(".env.local"), b"SECRET=2\n").unwrap();
    std::fs::write(tmp.join("keep.txt"), b"visible").unwrap();
    std::fs::write(
        tmp.join(".ublx.toml"),
        "exclude = []\nshow_hidden_files = true\nhash = false\n",
    )
    .unwrap();

    let paths = UblxPaths::new(&tmp);
    let out = ublx_bin()
        .arg("--snapshot-only")
        .arg(&tmp)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "exit: {:?}, stderr: {}",
        out.status.code(),
        String::from_utf8_lossy(&out.stderr)
    );

    let indexed = query_snapshot_paths(&tmp);
    assert!(
        indexed.iter().any(|p| p == "keep.txt"),
        "keep.txt should be indexed: {indexed:?}"
    );
    assert!(
        indexed
            .iter()
            .any(|p| p == ".github/workflows/ci.yml" || p == ".github"),
        ".github should stay indexable when hidden files are shown: {indexed:?}"
    );
    assert!(
        !indexed.iter().any(|p| path_has_segment(p, "target")),
        "target should be skipped: {indexed:?}"
    );
    assert!(
        !indexed.iter().any(|p| path_has_segment(p, "node_modules")),
        "node_modules should be skipped: {indexed:?}"
    );
    assert!(
        !indexed.iter().any(|p| path_has_segment(p, ".git")),
        ".git should be skipped: {indexed:?}"
    );
    assert!(
        !indexed.iter().any(|p| p == ".env" || p.ends_with("/.env")),
        ".env should be skipped: {indexed:?}"
    );
    assert!(
        !indexed
            .iter()
            .any(|p| p == ".env.local" || p.ends_with("/.env.local")),
        ".env.local should be skipped: {indexed:?}"
    );

    let toml = std::fs::read_to_string(paths.hidden_toml()).unwrap();
    assert_eq!(
        toml, "exclude = []\nshow_hidden_files = true\nhash = false\n",
        "snapshot must not copy built-in defaults into toml"
    );

    cleanup_integration_test_cache(&tmp);
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn snapshot_user_exclude_still_appends_to_defaults() {
    let tmp = std::env::current_dir()
        .unwrap()
        .join("target")
        .join(format!(
            "ublx_thi944_user_exclude_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("unix epoch")
                .as_nanos()
        ));
    let _ = std::fs::create_dir_all(&tmp);
    let tmp = tmp
        .canonicalize()
        .expect("canonicalize thi-944 user exclude");
    cleanup_integration_test_cache(&tmp);

    std::fs::create_dir_all(tmp.join("secret_notes")).unwrap();
    std::fs::write(tmp.join("secret_notes").join("a.txt"), b"nope").unwrap();
    std::fs::create_dir_all(tmp.join("target")).unwrap();
    std::fs::write(tmp.join("target").join("x"), b"obj").unwrap();
    std::fs::write(tmp.join("keep.txt"), b"visible").unwrap();
    std::fs::write(
        tmp.join(".ublx.toml"),
        "exclude = [\"secret_notes\"]\nshow_hidden_files = true\nhash = false\n",
    )
    .unwrap();

    let out = ublx_bin()
        .arg("--snapshot-only")
        .arg(&tmp)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "exit: {:?}, stderr: {}",
        out.status.code(),
        String::from_utf8_lossy(&out.stderr)
    );

    let indexed = query_snapshot_paths(&tmp);
    assert!(
        indexed.iter().any(|p| p == "keep.txt"),
        "keep.txt should be indexed: {indexed:?}"
    );
    assert!(
        !indexed.iter().any(|p| path_has_segment(p, "secret_notes")),
        "user exclude secret_notes should append: {indexed:?}"
    );
    assert!(
        !indexed.iter().any(|p| path_has_segment(p, "target")),
        "defaults should still skip target: {indexed:?}"
    );

    cleanup_integration_test_cache(&tmp);
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn snapshot_only_fresh_toml_does_not_include_default_excludes() {
    let tmp = std::env::current_dir()
        .unwrap()
        .join("target")
        .join(format!(
            "ublx_thi944_fresh_toml_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("unix epoch")
                .as_nanos()
        ));
    let _ = std::fs::create_dir_all(&tmp);
    let tmp = tmp.canonicalize().expect("canonicalize thi-944 fresh toml");
    cleanup_integration_test_cache(&tmp);
    std::fs::write(tmp.join("keep.txt"), b"visible").unwrap();

    let paths = UblxPaths::new(&tmp);
    let out = ublx_bin()
        .arg("--snapshot-only")
        .arg(&tmp)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "exit: {:?}, stderr: {}",
        out.status.code(),
        String::from_utf8_lossy(&out.stderr)
    );
    let toml = std::fs::read_to_string(paths.hidden_toml()).unwrap();
    for pattern in ["node_modules", ".env.*", ".git", "target"] {
        assert!(
            !toml.contains(pattern),
            "fresh .ublx.toml must not copy default exclude {pattern}: {toml}"
        );
    }

    cleanup_integration_test_cache(&tmp);
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn snapshot_only_batch_explicit_dirs_each_get_own_catalog() {
    let parent = unique_integration_dir("ublx_thi945_batch");
    let a = parent.join("proj_a");
    let b = parent.join("proj_b");
    let nested = a.join("nested");
    std::fs::create_dir_all(&nested).unwrap();
    std::fs::create_dir_all(&b).unwrap();
    std::fs::write(a.join("a.txt"), b"aaa").unwrap();
    std::fs::write(nested.join("n.txt"), b"nnn").unwrap();
    std::fs::write(b.join("b.txt"), b"bbb").unwrap();
    let a = a.canonicalize().unwrap();
    let b = b.canonicalize().unwrap();
    let nested = nested.canonicalize().unwrap();
    for dir in [&a, &b, &nested] {
        cleanup_integration_test_cache(dir);
    }

    let out = ublx_bin()
        .arg("--snapshot-only")
        .arg(&a)
        .arg(&b)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "batch failed: {:?}, out: {}",
        out.status.code(),
        combined_output(&out)
    );
    let text = combined_output(&out);
    assert!(
        text.contains("created"),
        "expected created progress: {text}"
    );
    assert!(text.contains("2 created"), "expected batch summary: {text}");

    let paths_a = UblxPaths::new(&a);
    let paths_b = UblxPaths::new(&b);
    assert!(paths_a.db().exists(), "proj_a catalog missing");
    assert!(paths_b.db().exists(), "proj_b catalog missing");
    assert_ne!(paths_a.db(), paths_b.db(), "catalog DBs must be distinct");

    let a_paths = query_snapshot_paths(&a);
    let b_paths = query_snapshot_paths(&b);
    assert!(
        a_paths.iter().any(|p| p == "a.txt"),
        "a catalog: {a_paths:?}"
    );
    assert!(
        !a_paths.iter().any(|p| p == "b.txt"),
        "a catalog must not mix b.txt: {a_paths:?}"
    );
    assert!(
        b_paths.iter().any(|p| p == "b.txt"),
        "b catalog: {b_paths:?}"
    );
    assert!(
        !b_paths.iter().any(|p| p == "a.txt"),
        "b catalog must not mix a.txt: {b_paths:?}"
    );

    let nested_out = ublx_bin()
        .arg("--snapshot-only")
        .arg(&a)
        .arg(&nested)
        .output()
        .unwrap();
    assert!(
        nested_out.status.success(),
        "nested batch failed: {}",
        combined_output(&nested_out)
    );
    let nested_text = combined_output(&nested_out);
    assert!(
        nested_text.contains("refreshed") && nested_text.contains("created"),
        "nested batch should refresh a and create nested: {nested_text}"
    );
    let paths_nested = UblxPaths::new(&nested);
    assert!(paths_nested.db().exists(), "nested catalog missing");
    assert_ne!(paths_a.db(), paths_nested.db());
    let nested_paths = query_snapshot_paths(&nested);
    assert!(
        nested_paths.iter().any(|p| p == "n.txt"),
        "nested catalog: {nested_paths:?}"
    );
    assert!(
        !nested_paths.iter().any(|p| p == "a.txt"),
        "nested catalog must stay distinct from parent: {nested_paths:?}"
    );

    for dir in [&a, &b, &nested] {
        cleanup_integration_test_cache(dir);
    }
    let _ = std::fs::remove_dir_all(&parent);
}

#[test]
fn snapshot_only_children_immediate_subdirs_skip_hidden_and_artifacts() {
    let parent = unique_integration_dir("ublx_thi945_children");
    let alpha = parent.join("alpha");
    let beta = parent.join("beta");
    std::fs::create_dir_all(alpha.join("grandchild")).unwrap();
    std::fs::create_dir_all(&beta).unwrap();
    std::fs::create_dir_all(parent.join(".secret")).unwrap();
    std::fs::create_dir_all(parent.join(".git")).unwrap();
    std::fs::create_dir_all(parent.join("target")).unwrap();
    std::fs::write(alpha.join("a.txt"), b"a").unwrap();
    std::fs::write(alpha.join("grandchild").join("g.txt"), b"g").unwrap();
    std::fs::write(beta.join("b.txt"), b"b").unwrap();
    let parent = parent.canonicalize().unwrap();
    let alpha = alpha.canonicalize().unwrap();
    let beta = beta.canonicalize().unwrap();
    let grandchild = alpha.join("grandchild").canonicalize().unwrap();
    for dir in [&parent, &alpha, &beta, &grandchild] {
        cleanup_integration_test_cache(dir);
    }

    let out = ublx_bin()
        .args(["--snapshot-only", "--children"])
        .arg(&parent)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "children snapshot failed: {}",
        combined_output(&out)
    );
    let text = combined_output(&out);
    assert!(text.contains("created"), "expected created lines: {text}");
    assert!(text.contains("skipped"), "expected skipped lines: {text}");
    assert!(
        text.contains("skipped"),
        "expected skip counts in summary: {text}"
    );

    assert!(
        UblxPaths::new(&alpha).db().exists(),
        "alpha catalog missing"
    );
    assert!(UblxPaths::new(&beta).db().exists(), "beta catalog missing");
    assert!(
        !UblxPaths::new(&parent).db().exists(),
        "--children must not snapshot the parent DIR"
    );
    assert!(
        !UblxPaths::new(&grandchild).db().exists(),
        "grandchild must not become its own catalog"
    );
    assert!(
        !UblxPaths::new(&parent.join(".secret")).db().exists(),
        "hidden child must be skipped"
    );
    assert!(
        !UblxPaths::new(&parent.join("target")).db().exists(),
        "target child must be skipped"
    );
    assert!(
        !UblxPaths::new(&parent.join(".git")).db().exists(),
        ".git child must be skipped"
    );

    let alpha_paths = query_snapshot_paths(&alpha);
    assert!(
        alpha_paths.iter().any(|p| p == "a.txt"),
        "alpha should index without a .git marker: {alpha_paths:?}"
    );
    assert!(
        alpha_paths
            .iter()
            .any(|p| p == "grandchild/g.txt" || p == "grandchild"),
        "grandchild files belong in the immediate child catalog: {alpha_paths:?}"
    );

    for dir in [&parent, &alpha, &beta, &grandchild] {
        cleanup_integration_test_cache(dir);
    }
    let _ = std::fs::remove_dir_all(&parent);
}

#[test]
fn snapshot_only_batch_continues_after_failed_root() {
    let parent = unique_integration_dir("ublx_thi945_fail");
    let ok = parent.join("ok_proj");
    std::fs::create_dir_all(&ok).unwrap();
    std::fs::write(ok.join("ok.txt"), b"ok").unwrap();
    let ok = ok.canonicalize().unwrap();
    cleanup_integration_test_cache(&ok);
    let missing = parent.join("does_not_exist");

    let out = ublx_bin()
        .arg("--snapshot-only")
        .arg(&missing)
        .arg(&ok)
        .output()
        .unwrap();
    assert!(
        !out.status.success(),
        "batch with a failed root must exit non-zero"
    );
    let text = combined_output(&out);
    assert!(text.contains("failed"), "expected failed line: {text}");
    assert!(
        text.contains("created") || text.contains("refreshed"),
        "remaining root should still run: {text}"
    );
    assert!(
        UblxPaths::new(&ok).db().exists(),
        "ok_proj should still snapshot"
    );

    cleanup_integration_test_cache(&ok);
    let _ = std::fs::remove_dir_all(&parent);
}

#[test]
fn multiple_dirs_or_children_without_snapshot_only_fail_closed() {
    let parent = unique_integration_dir("ublx_thi945_failclosed");
    let a = parent.join("one");
    let b = parent.join("two");
    std::fs::create_dir_all(&a).unwrap();
    std::fs::create_dir_all(&b).unwrap();

    let multi = ublx_bin().arg(&a).arg(&b).output().unwrap();
    assert!(
        !multi.status.success(),
        "multiple DIRs without --snapshot-only must fail"
    );
    let multi_err = combined_output(&multi);
    assert!(
        multi_err.contains("--snapshot-only") && multi_err.contains("one catalog"),
        "expected fail-closed error: {multi_err}"
    );

    let children = ublx_bin()
        .args(["--children"])
        .arg(&parent)
        .output()
        .unwrap();
    assert!(
        !children.status.success(),
        "--children without --snapshot-only must fail"
    );
    let children_err = combined_output(&children);
    assert!(
        children_err.contains("--snapshot-only"),
        "expected --children fail-closed error: {children_err}"
    );

    let _ = std::fs::remove_dir_all(&parent);
}

#[test]
fn snapshot_only_single_root_still_works() {
    let tmp = unique_integration_dir("ublx_thi945_single");
    cleanup_integration_test_cache(&tmp);
    std::fs::write(tmp.join("keep.txt"), b"k").unwrap();
    let out = ublx_bin()
        .arg("--snapshot-only")
        .arg(&tmp)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "single-root snapshot-only failed: {}",
        combined_output(&out)
    );
    assert!(UblxPaths::new(&tmp).db().exists());
    let paths = query_snapshot_paths(&tmp);
    assert!(paths.iter().any(|p| p == "keep.txt"), "{paths:?}");
    cleanup_integration_test_cache(&tmp);
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn snapshot_only_default_log_is_info_and_honors_rust_log() {
    let tmp = unique_integration_dir("ublx_log_info");
    cleanup_integration_test_cache(&tmp);
    std::fs::write(tmp.join("keep.txt"), b"k").unwrap();

    let default = ublx_bin()
        .env_remove("RUST_LOG")
        .arg("--snapshot-only")
        .arg(&tmp)
        .output()
        .unwrap();
    assert!(
        default.status.success(),
        "default snapshot-only failed: {}",
        combined_output(&default)
    );
    let default_err = String::from_utf8_lossy(&default.stderr);
    assert!(
        !default_err.contains(" DEBUG "),
        "default --snapshot-only must not force debug: {default_err}"
    );
    assert!(
        !default_err.contains("[UBLX INFO"),
        "default --snapshot-only should print pretty progress, not log records: {default_err}"
    );
    assert!(
        default_err.contains("folder")
            && default_err.contains("paths")
            && default_err.contains("changes")
            && default_err.contains("zahir")
            && default_err.contains("status")
            && default_err.contains("---")
            && default_err.contains("/path")
            && (default_err.contains("created") || default_err.contains("refreshed")),
        "expected pretty snapshot header and progress: {default_err}"
    );

    let info = ublx_bin()
        .env("RUST_LOG", "info")
        .arg("--snapshot-only")
        .arg(&tmp)
        .output()
        .unwrap();
    assert!(
        info.status.success(),
        "RUST_LOG=info snapshot-only failed: {}",
        combined_output(&info)
    );
    let info_err = String::from_utf8_lossy(&info.stderr);
    assert!(
        info_err.contains("[UBLX INFO") && info_err.contains("indexing directory:"),
        "RUST_LOG=info should keep the log format: {info_err}"
    );
    assert!(
        !info_err.contains(" DEBUG "),
        "RUST_LOG=info must not force debug: {info_err}"
    );

    let debug = ublx_bin()
        .env("RUST_LOG", "debug")
        .arg("--snapshot-only")
        .arg(&tmp)
        .output()
        .unwrap();
    assert!(
        debug.status.success(),
        "RUST_LOG=debug snapshot-only failed: {}",
        combined_output(&debug)
    );
    let debug_err = String::from_utf8_lossy(&debug.stderr);
    assert!(
        debug_err.contains(" DEBUG "),
        "RUST_LOG=debug should show debug lines: {debug_err}"
    );
    assert!(
        debug_err.contains("UBLX CONFIG:"),
        "RUST_LOG=debug should dump config: {debug_err}"
    );

    let warn = ublx_bin()
        .env("RUST_LOG", "warn")
        .arg("--snapshot-only")
        .arg(&tmp)
        .output()
        .unwrap();
    assert!(
        warn.status.success(),
        "RUST_LOG=warn snapshot-only failed: {}",
        combined_output(&warn)
    );
    let warn_err = String::from_utf8_lossy(&warn.stderr);
    assert!(
        !warn_err.contains(" DEBUG ") && !warn_err.contains(" INFO "),
        "RUST_LOG=warn must hide info/debug: {warn_err}"
    );

    cleanup_integration_test_cache(&tmp);
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn agent_cli_roots_freshness_and_schema_version() {
    let tmp = unique_integration_dir("ublx_thi946_agent");
    cleanup_integration_test_cache(&tmp);
    std::fs::write(tmp.join("keep.txt"), b"visible").unwrap();
    std::fs::write(
        tmp.join(".ublx.toml"),
        "hash = false\nshow_hidden_files = true\n",
    )
    .unwrap();

    let snap = ublx_bin()
        .arg("--snapshot-only")
        .arg(&tmp)
        .output()
        .unwrap();
    assert!(
        snap.status.success(),
        "snapshot failed: {}",
        combined_output(&snap)
    );

    let query = ublx_bin()
        .args(["query", tmp.to_str().expect("utf8"), "--json"])
        .output()
        .unwrap();
    assert!(
        query.status.success(),
        "query failed: {}",
        combined_output(&query)
    );
    let query_payload = query_json(&query.stdout);
    assert_eq!(
        query_payload.get("schema_version").and_then(|v| v.as_u64()),
        Some(1)
    );
    assert!(
        query_payload
            .get("last_snapshot_ns")
            .and_then(|v| v.as_i64())
            .is_some(),
        "query freshness last_snapshot_ns: {query_payload}"
    );
    assert_eq!(
        query_payload
            .get("tree_newer_than_db")
            .and_then(|v| v.as_bool()),
        Some(false),
        "fresh snapshot should not look newer: {query_payload}"
    );
    let rows = query_entry_rows(&query.stdout);
    let keep = rows
        .iter()
        .find(|r| r.get("path").and_then(|p| p.as_str()) == Some("keep.txt"))
        .expect("keep.txt");
    assert!(
        keep.get("has_zahir").and_then(|v| v.as_bool()).is_some(),
        "list rows keep has_zahir: {keep}"
    );

    let page = ublx_bin()
        .args([
            "query",
            tmp.to_str().expect("utf8"),
            "--limit",
            "10",
            "--json",
        ])
        .output()
        .unwrap();
    assert!(page.status.success(), "{}", combined_output(&page));
    let page_payload = query_json(&page.stdout);
    assert_eq!(
        page_payload.get("schema_version").and_then(|v| v.as_u64()),
        Some(1)
    );
    assert!(page_payload.get("total").is_some());
    assert!(
        page_payload
            .get("entries")
            .and_then(|v| v.as_array())
            .is_some()
    );

    let detail = ublx_bin()
        .args([
            "query",
            tmp.to_str().expect("utf8"),
            "--path",
            "keep.txt",
            "--json",
        ])
        .output()
        .unwrap();
    assert!(detail.status.success(), "{}", combined_output(&detail));
    let detail_payload = query_json(&detail.stdout);
    assert_eq!(
        detail_payload
            .get("schema_version")
            .and_then(|v| v.as_u64()),
        Some(1)
    );
    assert_eq!(
        detail_payload.get("path").and_then(|p| p.as_str()),
        Some("keep.txt")
    );
    assert!(detail_payload.get("has_zahir").is_some());

    let cats = ublx_bin()
        .args([
            "query",
            tmp.to_str().expect("utf8"),
            "--categories",
            "--json",
        ])
        .output()
        .unwrap();
    assert!(cats.status.success(), "{}", combined_output(&cats));
    let cat_payload = query_json(&cats.stdout);
    assert_eq!(
        cat_payload.get("schema_version").and_then(|v| v.as_u64()),
        Some(1)
    );
    assert!(
        cat_payload
            .get("categories")
            .and_then(|v| v.as_array())
            .is_some()
    );

    let doctor = ublx_bin()
        .args(["doctor", tmp.to_str().expect("utf8"), "--json"])
        .output()
        .unwrap();
    assert!(
        doctor.status.success(),
        "doctor failed: {}",
        combined_output(&doctor)
    );
    let doctor_payload: serde_json::Value =
        serde_json::from_slice(&doctor.stdout).expect("doctor --json");
    assert_eq!(
        doctor_payload
            .get("schema_version")
            .and_then(|v| v.as_u64()),
        Some(1)
    );
    assert!(doctor_payload.get("dir").is_some());
    assert!(doctor_payload.get("summary").is_some());
    assert!(
        doctor_payload
            .get("last_snapshot_ns")
            .and_then(|v| v.as_i64())
            .is_some()
    );
    assert_eq!(
        doctor_payload
            .get("tree_newer_than_db")
            .and_then(|v| v.as_bool()),
        Some(false),
        "doctor freshness after snapshot: {doctor_payload}"
    );

    let roots = ublx_bin().args(["roots", "--json"]).output().unwrap();
    assert!(
        roots.status.success(),
        "roots failed: {}",
        combined_output(&roots)
    );
    let roots_payload: serde_json::Value =
        serde_json::from_slice(&roots.stdout).expect("roots --json");
    assert_eq!(
        roots_payload.get("schema_version").and_then(|v| v.as_u64()),
        Some(1)
    );
    let root_rows = roots_payload
        .get("roots")
        .and_then(|v| v.as_array())
        .expect("roots array");
    let listed = root_rows.iter().find(|r| {
        r.get("path")
            .and_then(|p| p.as_str())
            .is_some_and(|p| p == tmp.to_str().unwrap())
    });
    let listed = listed.expect("snapshot root listed by ublx roots");
    assert!(listed.get("last_snapshot_ns").is_some());
    assert!(
        listed
            .get("snapshot_rows")
            .and_then(|v| v.as_i64())
            .is_some_and(|n| n > 0)
    );
    assert!(listed.get("has_zahir").and_then(|v| v.as_bool()).is_some());

    std::thread::sleep(std::time::Duration::from_millis(20));
    std::fs::write(tmp.join("newer.txt"), b"changed").unwrap();
    let stale = ublx_bin()
        .args(["query", tmp.to_str().expect("utf8"), "--json"])
        .output()
        .unwrap();
    assert!(stale.status.success(), "{}", combined_output(&stale));
    let stale_payload = query_json(&stale.stdout);
    assert_eq!(
        stale_payload
            .get("tree_newer_than_db")
            .and_then(|v| v.as_bool()),
        Some(true),
        "new file should mark tree newer: {stale_payload}"
    );

    cleanup_integration_test_cache(&tmp);
    let _ = std::fs::remove_dir_all(&tmp);
}

fn query_tree_newer(dir: &Path) -> bool {
    let query = ublx_bin()
        .args(["query", dir.to_str().expect("utf8"), "--json"])
        .output()
        .unwrap();
    assert!(
        query.status.success(),
        "query failed: {}",
        combined_output(&query)
    );
    query_json(&query.stdout)
        .get("tree_newer_than_db")
        .and_then(|v| v.as_bool())
        .expect("tree_newer_than_db")
}

fn doctor_tree_newer(dir: &Path) -> bool {
    let doctor = ublx_bin()
        .args(["doctor", dir.to_str().expect("utf8"), "--json"])
        .output()
        .unwrap();
    assert!(
        doctor.status.success(),
        "doctor failed: {}",
        combined_output(&doctor)
    );
    let payload: serde_json::Value = serde_json::from_slice(&doctor.stdout).expect("doctor --json");
    payload
        .get("tree_newer_than_db")
        .and_then(|v| v.as_bool())
        .expect("doctor tree_newer_than_db")
}

fn delta_rows(dir: &Path, delta_type: &str) -> Vec<(i64, String)> {
    let paths = UblxPaths::new(dir);
    ublx::engine::db_ops::load_delta_log_rows_by_type(&paths.db(), delta_type).unwrap_or_default()
}

fn latest_delta_paths(dir: &Path, delta_type: &str) -> Vec<String> {
    let rows = delta_rows(dir, delta_type);
    let Some(latest) = rows.first().map(|(ns, _)| *ns) else {
        return Vec::new();
    };
    let snapshot_ns =
        ublx::engine::db_ops::load_delta_log_snapshot_timestamps(&UblxPaths::new(dir).db())
            .ok()
            .and_then(|ts| ts.first().copied())
            .unwrap_or(latest);
    rows.into_iter()
        .filter(|(ns, _)| *ns == snapshot_ns)
        .map(|(_, path)| path)
        .collect()
}

#[test]
fn zarr_store_freshness_and_resnapshot_are_store_identity() {
    let tmp = unique_integration_dir("ublx_zarr_identity");
    cleanup_integration_test_cache(&tmp);
    std::fs::write(tmp.join("keep.txt"), b"visible").unwrap();
    std::fs::create_dir_all(tmp.join("grid.zarr").join("c")).unwrap();
    std::fs::write(tmp.join("grid.zarr").join("zarr.json"), b"{}").unwrap();
    std::fs::write(tmp.join("grid.zarr").join("c").join("0"), b"chunk").unwrap();

    let first = ublx_bin()
        .env("RUST_LOG", "info")
        .arg("--snapshot-only")
        .arg(&tmp)
        .output()
        .unwrap();
    assert!(
        first.status.success(),
        "first snapshot failed: {}",
        combined_output(&first)
    );

    assert!(
        !query_tree_newer(&tmp),
        "fresh zarr snapshot should not look newer"
    );
    assert!(
        !doctor_tree_newer(&tmp),
        "doctor should report a fresh zarr snapshot as current"
    );
    let rows = query_entry_rows(
        &ublx_bin()
            .args(["query", tmp.to_str().expect("utf8"), "--json"])
            .output()
            .unwrap()
            .stdout,
    );
    let paths: Vec<&str> = rows
        .iter()
        .filter_map(|r| r.get("path").and_then(|p| p.as_str()))
        .collect();
    assert!(
        paths.contains(&"grid.zarr"),
        "store root missing from catalog: {paths:?}"
    );
    assert!(
        !paths.iter().any(|p| p.starts_with("grid.zarr/")),
        "zarr inners should be collapsed: {paths:?}"
    );

    let second = ublx_bin()
        .env("RUST_LOG", "info")
        .arg("--snapshot-only")
        .arg(&tmp)
        .output()
        .unwrap();
    assert!(
        second.status.success(),
        "second snapshot failed: {}",
        combined_output(&second)
    );
    let second_err = String::from_utf8_lossy(&second.stderr);
    assert!(
        second_err.contains("added: 0")
            && second_err.contains("removed: 0")
            && second_err.contains("modified: 0"),
        "unchanged zarr resnapshot must be a no-op delta: {second_err}"
    );
    let added_after_second = delta_rows(&tmp, "added");
    let modified_after_second = delta_rows(&tmp, "mod");
    assert_eq!(
        added_after_second
            .iter()
            .filter(|(_, p)| p.contains("grid.zarr"))
            .count(),
        1,
        "store should be added only on the first snapshot: {added_after_second:?}"
    );
    assert!(
        modified_after_second
            .iter()
            .all(|(_, p)| !p.contains("grid.zarr")),
        "second snapshot invented zarr mods: {modified_after_second:?}"
    );
    assert!(!query_tree_newer(&tmp));
    assert!(!doctor_tree_newer(&tmp));

    std::thread::sleep(std::time::Duration::from_millis(20));
    std::fs::write(tmp.join("grid.zarr").join("c").join("0"), b"changed-chunk").unwrap();
    assert!(
        query_tree_newer(&tmp),
        "inner zarr change should mark the tree newer"
    );

    let third = ublx_bin()
        .env("RUST_LOG", "info")
        .arg("--snapshot-only")
        .arg(&tmp)
        .output()
        .unwrap();
    assert!(
        third.status.success(),
        "third snapshot failed: {}",
        combined_output(&third)
    );
    let third_err = String::from_utf8_lossy(&third.stderr);
    assert!(
        third_err.contains("added: 0") && third_err.contains("modified: 1"),
        "inner zarr change should modify the store root once: {third_err}"
    );
    let added_after = latest_delta_paths(&tmp, "added");
    let modified_after = latest_delta_paths(&tmp, "mod");
    assert!(
        !added_after.iter().any(|p| p.contains("grid.zarr")),
        "inner change must not add the already-indexed store: {added_after:?}"
    );
    assert!(
        modified_after.iter().any(|p| p == "grid.zarr"),
        "inner change should modify grid.zarr: {modified_after:?}"
    );
    assert_eq!(
        delta_rows(&tmp, "added")
            .iter()
            .filter(|(_, p)| p.contains("grid.zarr"))
            .count(),
        1,
        "inner change must not append another zarr add"
    );
    assert!(!query_tree_newer(&tmp));

    cleanup_integration_test_cache(&tmp);
    let _ = std::fs::remove_dir_all(&tmp);
}

#[cfg(feature = "tui")]
#[test]
fn draw_one_snapshot_frame_renders_main_chrome() {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::buffer::Buffer;
    use ublx::config::LayoutOverlay;
    use ublx::layout::setup::{RightPaneContent, UblxState, ViewContents, ViewData};
    use ublx::render::{DrawFrameArgs, draw_ublx_frame};

    let backend = TestBackend::new(100, 40);
    let mut terminal = Terminal::new(backend).expect("test terminal");

    let mut state = UblxState::new();
    let view = ViewData {
        filtered_categories: vec!["misc".to_string()],
        contents: ViewContents::SnapshotIndices(vec![]),
        category_list_len: 1,
        content_len: 0,
    };
    let right = RightPaneContent::empty();
    let layout = LayoutOverlay::default();
    let args = DrawFrameArgs {
        bg_opacity: 1.0,
        transparent_page_chrome: false,
        delta_data: None,
        all_rows: None,
        dir_to_ublx: None,
        theme_name: None,
        layout: &layout,
        last_snapshot_ns: None,
        dev: false,
        duplicate_groups: None,
        duplicate_mode: DuplicateGroupingMode::Hash,
        lens_names: None,
        command_mode_leader: DEFAULT_COMMAND_MODE_LEADER,
    };

    terminal
        .draw(|f| {
            draw_ublx_frame(f, &mut state, &view, &right, &args);
        })
        .expect("draw one frame");

    let buf: &Buffer = terminal.backend().buffer();
    let flat: String = buf.content().iter().map(|c| c.symbol()).collect();

    assert!(
        flat.contains("UBLX") || flat.contains("Snapshot"),
        "expected tab row / brand in buffer; sample: {}",
        flat.chars().take(400).collect::<String>()
    );
}
