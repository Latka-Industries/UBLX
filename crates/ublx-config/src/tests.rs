//! Config overlays: layout TOML, merge, enhance policy, typed columns, command-mode leader.

use crate::{
    EnhancePolicy, EnhancePolicyEntry, LayoutOverlay, Osc11BackgroundFormat, UblxOpts, UblxOverlay,
};
use crate::{NefaxOpts, ZahirRC};

#[test]
fn layout_overlay_default() {
    let layout = LayoutOverlay::default();
    assert_eq!(layout.left_pct, 10);
    assert_eq!(layout.middle_pct, 30);
    assert_eq!(layout.right_pct, 60);
}

#[test]
fn layout_overlay_parse_toml() {
    let toml = r#"
[layout]
left_pct = 25
middle_pct = 35
right_pct = 40
"#;
    let overlay: UblxOverlay = toml::from_str(toml).unwrap();
    let layout = overlay.layout.unwrap();
    assert_eq!(layout.left_pct, 25);
    assert_eq!(layout.middle_pct, 35);
    assert_eq!(layout.right_pct, 40);
}

#[test]
fn ublx_overlay_merge_local_overrides_global_run_snapshot_on_startup() {
    let global = UblxOverlay {
        run_snapshot_on_startup: Some(false),
        ..Default::default()
    };
    let local = UblxOverlay {
        run_snapshot_on_startup: Some(true),
        ..Default::default()
    };
    let m = UblxOverlay::merge(Some(global), Some(local));
    assert_eq!(m.run_snapshot_on_startup, Some(true));
}

#[test]
fn ublx_overlay_merge_global_run_snapshot_when_no_local() {
    let global = UblxOverlay {
        run_snapshot_on_startup: Some(false),
        ..Default::default()
    };
    let m = UblxOverlay::merge(Some(global), None);
    assert_eq!(m.run_snapshot_on_startup, Some(false));
}

#[test]
fn ublx_overlay_merge_local_does_not_override_global_only_keys() {
    use crate::CommandModeOverlay;

    let global = UblxOverlay {
        opacity_format: Some(Osc11BackgroundFormat::Rgba),
        command_mode: Some(CommandModeOverlay {
            leader: Some("a".into()),
        }),
        ..Default::default()
    };
    let local = UblxOverlay {
        opacity_format: Some(Osc11BackgroundFormat::Hex8),
        command_mode: Some(CommandModeOverlay {
            leader: Some("b".into()),
        }),
        ..Default::default()
    };
    let m = UblxOverlay::merge(Some(global), Some(local));
    assert_eq!(m.opacity_format, Some(Osc11BackgroundFormat::Rgba));
    assert_eq!(
        m.command_mode.as_ref().and_then(|c| c.leader.as_deref()),
        Some("a")
    );
}

#[test]
fn ublx_overlay_merge_layout() {
    let mut base = UblxOverlay::default();
    let other = UblxOverlay {
        layout: Some(LayoutOverlay {
            left_pct: 10,
            middle_pct: 45,
            right_pct: 45,
        }),
        ..Default::default()
    };
    base.merge_from(&other);
    let layout = base.layout.unwrap();
    assert_eq!(layout.left_pct, 10);
    assert_eq!(layout.middle_pct, 45);
    assert_eq!(layout.right_pct, 45);
}

#[test]
fn follow_links_hot_reload_sets_nefax_opts() {
    let mut opts = opts_with(vec![]);
    assert!(!opts.nefax_opts.follow_links);
    opts.apply_hot_reload_overlay(&UblxOverlay {
        follow_links: Some(true),
        ..Default::default()
    });
    assert!(opts.nefax_opts.follow_links);
    opts.apply_hot_reload_overlay(&UblxOverlay {
        follow_links: Some(false),
        ..Default::default()
    });
    assert!(!opts.nefax_opts.follow_links);
}

fn opts_with(entries: Vec<EnhancePolicyEntry>) -> UblxOpts {
    UblxOpts {
        nefax_opts: NefaxOpts::default(),
        zahir_rc: ZahirRC::new(),
        max_workers_available: 1,
        nefax_workers_override: None,
        zahir_workers_override: None,
        ublx_workers_override: None,
        tokio_runtime_workers: 2,
        streaming: false,
        config_source: None,
        theme: None,
        layout: LayoutOverlay::default(),
        bg_opacity: None,
        opacity_format: Osc11BackgroundFormat::default(),
        editor_path: None,
        with_hash_cache_before_apply: None,
        enhance_policy: entries,
        run_snapshot_on_startup: true,
        typed_column_tables: crate::ColumnStatsDisplay::default(),
        command_mode_leader: crate::DEFAULT_COMMAND_MODE_LEADER,
    }
}

#[test]
fn manual_skips_auto_zahir_for_subtree() {
    let o = opts_with(vec![EnhancePolicyEntry {
        path: "blocked".into(),
        policy: EnhancePolicy::Manual,
    }]);
    assert!(!o.batch_zahir_for_path("blocked/file.txt"));
    assert!(o.batch_zahir_for_path("other/file.txt"));
}

#[test]
fn auto_allows_built_in_rule_for_subtree() {
    let o = opts_with(vec![EnhancePolicyEntry {
        path: "force".into(),
        policy: EnhancePolicy::Auto,
    }]);
    assert!(o.batch_zahir_for_path("force/a.rs"));
    assert!(o.batch_zahir_for_path("outside/a.rs"));
}

#[test]
fn longest_prefix_wins() {
    let o = opts_with(vec![
        EnhancePolicyEntry {
            path: "a".into(),
            policy: EnhancePolicy::Manual,
        },
        EnhancePolicyEntry {
            path: "a/b".into(),
            policy: EnhancePolicy::Auto,
        },
    ]);
    assert!(!o.batch_zahir_for_path("a/x"));
    assert!(o.batch_zahir_for_path("a/b/x"));
}

#[test]
fn deserializes_legacy_always_never_toml() {
    let s = r#"
        [[enhance_policy]]
        path = "legacy"
        policy = "always"
        [[enhance_policy]]
        path = "legacy2"
        policy = "never"
    "#;
    let overlay: UblxOverlay = toml::from_str(s).expect("parse");
    let entries = overlay.enhance_policy.expect("entries");
    assert_eq!(entries[0].policy, EnhancePolicy::Auto);
    assert_eq!(entries[1].policy, EnhancePolicy::Manual);
}

#[test]
fn typed_column_tables_overlay_merge_local_overrides_global() {
    use crate::ColumnStatsDisplay;
    let global = UblxOverlay {
        typed_column_tables: Some(ColumnStatsDisplay::Full),
        ..Default::default()
    };
    let local = UblxOverlay {
        typed_column_tables: Some(ColumnStatsDisplay::None),
        ..Default::default()
    };
    let m = UblxOverlay::merge(Some(global), Some(local));
    assert_eq!(m.typed_column_tables, Some(ColumnStatsDisplay::None));
}

#[test]
fn typed_column_tables_overlay_parse_toml() {
    use crate::ColumnStatsDisplay;
    let overlay: UblxOverlay = toml::from_str("typed_column_tables = \"abbrev\"\n").unwrap();
    assert_eq!(
        overlay.typed_column_tables,
        Some(ColumnStatsDisplay::Abbrev)
    );
}

#[test]
fn typed_column_tables_overlay_parse_legacy_column_stats_alias() {
    use crate::ColumnStatsDisplay;
    let overlay: UblxOverlay = toml::from_str("column_stats = \"full\"\n").unwrap();
    assert_eq!(overlay.typed_column_tables, Some(ColumnStatsDisplay::Full));
}

#[test]
fn overlay_backfill_adds_typed_column_tables_when_missing() {
    use crate::{ColumnStatsDisplay, default_overlay_for_new_file};
    let template = default_overlay_for_new_file("default");
    let mut existing = UblxOverlay {
        theme: Some("custom".into()),
        ..Default::default()
    };
    assert!(existing.backfill_missing_from_template(&template, false));
    assert_eq!(
        existing.typed_column_tables,
        Some(ColumnStatsDisplay::Abbrev)
    );
    assert_eq!(existing.theme.as_deref(), Some("custom"));
}

#[test]
fn overlay_backfill_does_not_overwrite_existing_typed_column_tables() {
    use crate::{ColumnStatsDisplay, default_overlay_for_new_file};
    let template = default_overlay_for_new_file("default");
    let mut existing = UblxOverlay {
        typed_column_tables: Some(ColumnStatsDisplay::Full),
        ..Default::default()
    };
    existing.backfill_missing_from_template(&template, false);
    assert_eq!(existing.typed_column_tables, Some(ColumnStatsDisplay::Full));
}

#[test]
fn overlay_backfill_skips_global_only_keys_on_local_scope() {
    use crate::default_overlay_for_new_file;
    let template = default_overlay_for_new_file("default");
    let mut existing = UblxOverlay::default();
    assert!(existing.backfill_missing_from_template(&template, true));
    assert!(existing.opacity_format.is_none());
    assert_eq!(
        existing.typed_column_tables,
        Some(crate::ColumnStatsDisplay::Abbrev)
    );
}

#[test]
fn ensure_global_config_backfills_existing_file_on_disk() {
    use crate::{ColumnStatsDisplay, ensure_global_config_file_with_defaults, load_ublx_toml};
    use std::fs;
    let path = std::env::temp_dir().join(format!(
        "ublx-global-config-test-{}-column-stats",
        std::process::id()
    ));
    let _cleanup = TempConfigCleanup(path.clone());
    fs::write(&path, "theme = \"custom\"\n").unwrap();
    assert!(ensure_global_config_file_with_defaults(&path, "default"));
    let overlay = load_ublx_toml(Some(path), None).unwrap();
    assert_eq!(overlay.theme.as_deref(), Some("custom"));
    assert_eq!(
        overlay.typed_column_tables,
        Some(ColumnStatsDisplay::Abbrev)
    );
}

#[test]
fn settings_typed_column_tables_row_layout_indices() {
    use crate::SettingsConfigScope;
    use crate::settings::{bool_row_count, typed_column_tables_row_index};

    assert_eq!(
        typed_column_tables_row_index(SettingsConfigScope::Global),
        4
    );
    assert_eq!(typed_column_tables_row_index(SettingsConfigScope::Local), 4);
    assert_eq!(bool_row_count(SettingsConfigScope::Global), 4);
    assert_eq!(bool_row_count(SettingsConfigScope::Local), 4);
}

#[test]
fn overlay_ignores_removed_enhance_as_setting_keys() {
    let overlay: UblxOverlay = toml::from_str(
        "show_hidden_files = true\nenable_enhance_all = true\nask_enhance_on_new_root = false\nhash = false\n",
    )
    .expect("legacy Enhance-as-setting keys must not fail config load");
    assert_eq!(overlay.show_hidden_files, Some(true));
    assert_eq!(overlay.hash, Some(false));
}

#[test]
fn typed_column_tables_cycle_order() {
    use crate::ColumnStatsDisplay;
    use crate::settings::cycle_typed_column_tables;

    assert_eq!(
        cycle_typed_column_tables(ColumnStatsDisplay::None),
        ColumnStatsDisplay::Abbrev
    );
    assert_eq!(
        cycle_typed_column_tables(ColumnStatsDisplay::Abbrev),
        ColumnStatsDisplay::Full
    );
    assert_eq!(
        cycle_typed_column_tables(ColumnStatsDisplay::Full),
        ColumnStatsDisplay::None
    );
}

#[test]
fn command_mode_leader_parse_and_cycle() {
    use crate::{
        CommandModeOverlay, UblxOverlay, cycle_command_mode_leader, parse_command_mode_leader,
        validate_hot_reload_overlay,
    };

    assert_eq!(parse_command_mode_leader("A").unwrap(), 'a');
    assert!(parse_command_mode_leader("j").is_err());
    assert!(parse_command_mode_leader("k").is_err());
    assert!(parse_command_mode_leader("ab").is_err());
    assert_eq!(cycle_command_mode_leader('a'), 'b');
    assert_eq!(cycle_command_mode_leader('i'), 'l'); // skips j/k
    assert_eq!(cycle_command_mode_leader('z'), 'a');

    let bad = UblxOverlay {
        command_mode: Some(CommandModeOverlay {
            leader: Some("j".into()),
        }),
        ..Default::default()
    };
    let err = validate_hot_reload_overlay(&bad, &[]).unwrap_err();
    assert!(err.iter().any(|e| e.field == "command_mode.leader"));
}

#[test]
fn command_mode_overlay_parse_toml() {
    let toml = r#"
[command_mode]
leader = "b"
"#;
    let overlay: UblxOverlay = toml::from_str(toml).unwrap();
    assert_eq!(
        overlay
            .command_mode
            .as_ref()
            .and_then(|c| c.leader.as_deref()),
        Some("b")
    );
}

struct TempConfigCleanup(std::path::PathBuf);

impl Drop for TempConfigCleanup {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn snapshot_theme_names() -> Vec<&'static str> {
    ublx_theme::theme_ordered_list()
        .iter()
        .map(|t| t.name)
        .collect()
}

struct TempIndexedRoot {
    dir: std::path::PathBuf,
}

impl TempIndexedRoot {
    fn new(label: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "ublx-thi-944-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("system time before unix epoch")
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).expect("create temp indexed root");
        Self { dir }
    }

    fn write_local_toml(&self, body: &str) {
        std::fs::write(self.dir.join(".ublx.toml"), body).expect("write local toml");
    }

    fn opts(&self) -> UblxOpts {
        let paths = crate::UblxPaths::new(&self.dir);
        let names = snapshot_theme_names();
        UblxOpts::for_dir(
            &self.dir,
            &paths,
            None,
            None,
            None,
            None,
            &crate::UblxOptsForDirExtras {
                valid_theme_names: &names,
                bumper: None,
            },
        )
    }
}

impl Drop for TempIndexedRoot {
    fn drop(&mut self) {
        if let Some(cache) = crate::last_applied_config_path(&self.dir) {
            let _ = std::fs::remove_file(cache);
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn for_dir_applies_snapshot_defaults_when_user_exclude_is_empty() {
    let root = TempIndexedRoot::new("empty-exclude");
    root.write_local_toml("exclude = []\nshow_hidden_files = true\n");
    let opts = root.opts();
    for pattern in crate::DEFAULT_SNAPSHOT_EXCLUDE {
        assert!(
            opts.nefax_opts.exclude.iter().any(|p| p == pattern),
            "missing default {pattern} in {:?}",
            opts.nefax_opts.exclude
        );
    }
    assert!(
        !opts.nefax_opts.exclude.iter().any(|p| p == ".*"),
        "hidden-file skip should be off when show_hidden_files is true: {:?}",
        opts.nefax_opts.exclude
    );
}

#[test]
fn for_dir_appends_user_exclude_after_snapshot_defaults() {
    let root = TempIndexedRoot::new("user-exclude");
    root.write_local_toml("exclude = [\"secret_notes\"]\nshow_hidden_files = true\n");
    let opts = root.opts();
    let defaults_end = opts
        .nefax_opts
        .exclude
        .iter()
        .position(|p| p == ".git")
        .expect("defaults include .git");
    let user_pos = opts
        .nefax_opts
        .exclude
        .iter()
        .position(|p| p == "secret_notes")
        .expect("user exclude secret_notes");
    assert!(
        user_pos > defaults_end,
        "user exclude should append after defaults: {:?}",
        opts.nefax_opts.exclude
    );
}

#[test]
fn nefaxer_env_glob_matches_dotenv_variants_and_not_github() {
    assert!(nefaxer::engine::glob_match(".env", ".env"));
    assert!(nefaxer::engine::glob_match(".env.*", ".env.local"));
    assert!(!nefaxer::engine::glob_match(".env.*", ".env"));
    assert!(!nefaxer::engine::glob_match(".git", ".github"));
    assert!(nefaxer::engine::glob_match(".git", ".git"));
    // Hidden-file pattern `.*` matches `.github`; defaults must not add `.github` themselves.
    assert!(nefaxer::engine::glob_match(".*", ".github"));
}

#[test]
fn rewrite_pre_040_toml_strips_removed_keys_and_keeps_user_settings() {
    use crate::rewrite_pre_040_toml_file;
    let path = std::env::temp_dir().join(format!(
        "ublx-thi-948-toml-{}-{}.toml",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("system time before unix epoch")
            .as_nanos()
    ));
    std::fs::write(
        &path,
        r#"
theme = "Babel Blend"
hash = true
show_hidden_files = true
enable_enhance_all = true
ask_enhance_on_new_root = false
exclude = ["secret_notes"]

[[enhance_policy]]
path = "vendor"
policy = "manual"

[layout]
left_pct = 10
middle_pct = 30
right_pct = 60
"#,
    )
    .unwrap();
    assert!(rewrite_pre_040_toml_file(&path));
    let rewritten = std::fs::read_to_string(&path).unwrap();
    assert!(
        !rewritten.contains("enable_enhance_all"),
        "stripped enable_enhance_all: {rewritten}"
    );
    assert!(
        !rewritten.contains("ask_enhance_on_new_root"),
        "stripped ask_enhance_on_new_root: {rewritten}"
    );
    assert!(
        rewritten.contains("enhance_policy"),
        "kept subtree enhance_policy: {rewritten}"
    );
    assert!(
        rewritten.contains("vendor"),
        "kept enhance_policy path: {rewritten}"
    );
    assert!(rewritten.contains("Babel Blend"), "kept theme: {rewritten}");
    assert!(
        rewritten.contains("secret_notes"),
        "kept user exclude: {rewritten}"
    );
    assert!(
        rewritten.contains("show_hidden_files"),
        "kept hidden files: {rewritten}"
    );
    assert!(rewritten.contains("hash"), "kept hash: {rewritten}");
    for builtin in crate::DEFAULT_SNAPSHOT_EXCLUDE {
        assert!(
            !rewritten.contains(&format!("\"{builtin}\"")),
            "must not copy built-in exclude {builtin} into toml: {rewritten}"
        );
    }
    let overlay: UblxOverlay = toml::from_str(&rewritten).unwrap();
    assert_eq!(overlay.theme.as_deref(), Some("Babel Blend"));
    assert_eq!(
        overlay.exclude.as_deref(),
        Some(["secret_notes".to_string()].as_slice())
    );
    assert_eq!(overlay.hash, Some(true));
    let policies = overlay.enhance_policy.expect("kept enhance_policy");
    assert_eq!(policies.len(), 1);
    assert_eq!(policies[0].path, "vendor");
    let _ = std::fs::remove_file(&path);
}

#[test]
fn rewrite_pre_040_toml_is_noop_when_already_current() {
    use crate::rewrite_pre_040_toml_file;
    let path = std::env::temp_dir().join(format!(
        "ublx-thi-948-toml-current-{}-{}.toml",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("system time before unix epoch")
            .as_nanos()
    ));
    let body = "theme = \"default\"\nexclude = [\"secret_notes\"]\n";
    std::fs::write(&path, body).unwrap();
    assert!(!rewrite_pre_040_toml_file(&path));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), body);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn default_overlay_for_new_file_does_not_write_snapshot_defaults() {
    use crate::default_overlay_for_new_file;
    let overlay = default_overlay_for_new_file("default");
    assert!(
        overlay.exclude.is_none(),
        "new toml template must not copy built-in snapshot excludes"
    );
    let serialized = toml::to_string(&overlay).expect("serialize overlay");
    assert!(
        !serialized.contains("exclude"),
        "serialized new toml must not include an exclude list: {serialized}"
    );
}
