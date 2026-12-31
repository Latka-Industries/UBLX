//! Subprocess and full-frame smoke tests (binary + render pipeline without a real terminal).

use std::path::Path;
use std::process::Command;
use ublx::config::{DEFAULT_COMMAND_MODE_LEADER, UblxPaths, last_applied_config_path};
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
    let rows: Vec<serde_json::Value> =
        serde_json::from_slice(&query.stdout).expect("query --json entries");
    let json_row = rows
        .iter()
        .find(|row| row.get("path").and_then(|p| p.as_str()) == Some("data.json"))
        .expect("data.json in catalog");
    assert_eq!(
        json_row.get("has_zahir").and_then(|v| v.as_bool()),
        Some(true),
        "built-in rule should auto-Zahir non-empty JSON: {json_row}"
    );

    let help = ublx_bin().arg("--help").output().unwrap();
    let help_txt = String::from_utf8_lossy(&help.stdout);
    assert!(
        !help_txt.contains("--enhance-all") && !help_txt.contains("--full-snapshot"),
        "help must not advertise Enhance-all snapshot flags: {help_txt}"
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
    let rows: Vec<serde_json::Value> =
        serde_json::from_slice(&out.stdout).expect("query --json entries");
    rows.iter()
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
