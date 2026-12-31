//! Batch `--snapshot-only`: same per-root pipeline, sequential, continue after a failed root.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use log::info;

use crate::config::{
    DEFAULT_SNAPSHOT_EXCLUDE, UblxOpts, UblxOptsForDirExtras, UblxPaths,
    remember_indexed_root_path, write_local_snapshot_toml,
};
use crate::engine::db_ops;
use crate::integrations::try_load_prior_nefax;
use crate::snapshot_pipeline::run_snapshot_pipeline_headless;
use crate::themes;
use crate::utils::try_validate_dir;

/// One snapshot-only root after a batch (or single-root) run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SnapshotRootStatus {
    Created,
    Refreshed,
    Failed { error: String },
}

/// Result line for one processed root.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnapshotRootResult {
    pub root: PathBuf,
    pub status: SnapshotRootStatus,
}

/// Immediate child skipped by `--children` (hidden or artifact name).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkippedChild {
    pub path: PathBuf,
}

/// Collected `--children` plan: roots to snapshot plus skipped names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChildrenSnapshotPlan {
    pub roots: Vec<PathBuf>,
    pub skipped: Vec<SkippedChild>,
}

/// Batch snapshot summary printed after all roots.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BatchSnapshotReport {
    pub results: Vec<SnapshotRootResult>,
    pub skipped: Vec<SkippedChild>,
    pub elapsed: Duration,
}

impl BatchSnapshotReport {
    #[must_use]
    pub fn created_count(&self) -> usize {
        self.results
            .iter()
            .filter(|r| r.status == SnapshotRootStatus::Created)
            .count()
    }

    #[must_use]
    pub fn refreshed_count(&self) -> usize {
        self.results
            .iter()
            .filter(|r| r.status == SnapshotRootStatus::Refreshed)
            .count()
    }

    #[must_use]
    pub fn failed_count(&self) -> usize {
        self.results
            .iter()
            .filter(|r| matches!(r.status, SnapshotRootStatus::Failed { .. }))
            .count()
    }

    #[must_use]
    pub fn skipped_count(&self) -> usize {
        self.skipped.len()
    }

    #[must_use]
    pub fn any_failed(&self) -> bool {
        self.failed_count() > 0
    }
}

/// True when `--children` should skip this immediate child directory name.
///
/// Hidden names (leading `.`) and [`DEFAULT_SNAPSHOT_EXCLUDE`] names/globs are skipped.
/// This reuses the snapshot exclude list; it does not invent a second one.
#[must_use]
pub fn children_dir_name_skipped(name: &str) -> bool {
    if name.starts_with('.') {
        return true;
    }
    DEFAULT_SNAPSHOT_EXCLUDE
        .iter()
        .any(|pattern| exclude_pattern_matches_name(name, pattern))
}

fn exclude_pattern_matches_name(name: &str, pattern: &str) -> bool {
    if pattern.contains('*') || pattern.contains('?') {
        glob_match(pattern, name)
    } else {
        name == pattern
    }
}

/// Nefaxer-style `*` / `?` glob against one path segment.
fn glob_match(pattern: &str, name: &str) -> bool {
    glob_match_bytes(pattern.as_bytes(), name.as_bytes())
}

fn glob_match_bytes(pattern: &[u8], name: &[u8]) -> bool {
    match pattern.split_first() {
        None => name.is_empty(),
        Some((b'*', rest)) => {
            glob_match_bytes(rest, name)
                || name
                    .split_first()
                    .is_some_and(|(_, tail)| glob_match_bytes(pattern, tail))
        }
        Some((b'?', rest)) => name
            .split_first()
            .is_some_and(|(_, tail)| glob_match_bytes(rest, tail)),
        Some((ch, rest)) => name
            .split_first()
            .is_some_and(|(n, tail)| n == ch && glob_match_bytes(rest, tail)),
    }
}

/// Immediate subdirectory roots of `parent` for `--children`.
///
/// Does not include `parent` itself. Skips hidden and artifact names. Does not require `.git`.
/// Nested catalogs stay distinct because each immediate child is its own root.
///
/// # Errors
///
/// Returns a message when `parent` is not a directory or cannot be listed.
pub fn collect_children_snapshot_plan(parent: &Path) -> Result<ChildrenSnapshotPlan, String> {
    let parent = try_validate_dir(parent)?;
    let mut roots = Vec::new();
    let mut skipped = Vec::new();
    let rd = fs::read_dir(&parent).map_err(|e| format!("cannot list {}: {e}", parent.display()))?;
    for entry in rd {
        let entry = entry.map_err(|e| format!("cannot list {}: {e}", parent.display()))?;
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !path.is_dir() {
            continue;
        }
        if children_dir_name_skipped(name) {
            skipped.push(SkippedChild { path });
            continue;
        }
        match try_validate_dir(&path) {
            Ok(canon) => roots.push(canon),
            Err(_) => skipped.push(SkippedChild { path }),
        }
    }
    roots.sort();
    skipped.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(ChildrenSnapshotPlan { roots, skipped })
}

/// Snapshot one root with the existing `--snapshot-only` pipeline.
///
/// Writes a local `.ublx.toml` when none exists, and registers the root in recents.
#[must_use]
pub fn snapshot_one_root(dir: &Path) -> SnapshotRootResult {
    match snapshot_one_root_inner(dir) {
        Ok((root, created)) => SnapshotRootResult {
            root,
            status: if created {
                SnapshotRootStatus::Created
            } else {
                SnapshotRootStatus::Refreshed
            },
        },
        Err((root, error)) => {
            crate::snapshot_progress::failed_root(&root, &error);
            SnapshotRootResult {
                root,
                status: SnapshotRootStatus::Failed { error },
            }
        }
    }
}

fn snapshot_one_root_inner(dir: &Path) -> Result<(PathBuf, bool), (PathBuf, String)> {
    let root = try_validate_dir(dir).map_err(|e| (dir.to_path_buf(), e))?;
    crate::utils::set_index_dir_for_ublx_log(&root);
    let paths = UblxPaths::new(&root);
    let created = !paths.db().exists();
    let db_path = db_ops::ensure_ublx_and_db(&root)
        .map_err(|e| (root.clone(), format!("failed to set up ublx db: {e}")))?;
    crate::config::rewrite_pre_040_tomls(&paths);
    let prior_nefax = try_load_prior_nefax(&root, &db_path)
        .map_err(|e| (root.clone(), format!("failed to load snapshot: {e}")))?;
    let cached_settings = db_ops::load_settings_from_db(&db_path).ok().flatten();
    let valid_themes: Vec<&str> = themes::theme_ordered_list()
        .iter()
        .map(|t| t.name)
        .collect();
    let for_dir_config = UblxOptsForDirExtras {
        valid_theme_names: &valid_themes,
        bumper: None,
    };
    let ublx_opts = UblxOpts::for_dir(
        &root,
        &paths,
        None,
        None,
        None,
        cached_settings.as_ref(),
        &for_dir_config,
    );
    info!("batch snapshot root: {}", root.display());
    crate::snapshot_progress::begin_root(&root, created);
    if let Err(e) = run_snapshot_pipeline_headless(
        &root,
        &ublx_opts,
        prior_nefax.as_ref(),
        Some(Instant::now()),
    ) {
        return Err((root, e.to_string()));
    }
    if paths.toml_path().is_none()
        && let Err(e) = write_local_snapshot_toml(&paths)
    {
        return Err((root, format!("failed to write local config: {e}")));
    }
    let _ = remember_indexed_root_path(&root);
    Ok((root, created))
}

/// Snapshot each root sequentially. A failed root is recorded; remaining roots still run.
#[must_use]
pub fn run_batch_snapshot(roots: &[PathBuf], skipped: Vec<SkippedChild>) -> BatchSnapshotReport {
    let start = Instant::now();
    crate::snapshot_progress::prepare_roots(roots);
    let mut results = Vec::with_capacity(roots.len());
    for root in roots {
        results.push(snapshot_one_root(root));
    }
    BatchSnapshotReport {
        results,
        skipped,
        elapsed: start.elapsed(),
    }
}

/// Print skipped/failed roots and a short created/refreshed/skipped/failed summary.
///
/// Successful roots already appeared in progress, so they are not listed again.
pub fn print_batch_snapshot_report(report: &BatchSnapshotReport) {
    for skipped in &report.skipped {
        println!("skipped  {}", skipped.path.display());
    }
    if !crate::snapshot_progress::pretty_enabled() {
        for result in &report.results {
            if let SnapshotRootStatus::Failed { error } = &result.status {
                println!("failed   {}  {error}", result.root.display());
            }
        }
    }
    println!("{}", batch_summary_line(report));
    crate::snapshot_progress::finish_timing(report.elapsed);
}

fn batch_summary_line(report: &BatchSnapshotReport) -> String {
    let mut parts = Vec::new();
    let created = report.created_count();
    let refreshed = report.refreshed_count();
    let skipped = report.skipped_count();
    let failed = report.failed_count();
    if created > 0 {
        parts.push(format!("{created} created"));
    }
    if refreshed > 0 {
        parts.push(format!("{refreshed} refreshed"));
    }
    if skipped > 0 {
        parts.push(format!("{skipped} skipped"));
    }
    if failed > 0 {
        parts.push(format!("{failed} failed"));
    }
    let summary = if parts.is_empty() {
        "0 catalogs".to_string()
    } else {
        parts.join(", ")
    };
    if crate::snapshot_progress::pretty_enabled() || report.elapsed.is_zero() {
        summary
    } else {
        format!("{summary} in {:.2}s", report.elapsed.as_secs_f64())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn children_skip_hidden_and_default_artifact_names() {
        assert!(children_dir_name_skipped(".git"));
        assert!(children_dir_name_skipped(".hidden"));
        assert!(children_dir_name_skipped("target"));
        assert!(children_dir_name_skipped("node_modules"));
        assert!(children_dir_name_skipped("venv"));
        assert!(!children_dir_name_skipped("ublx"));
        assert!(!children_dir_name_skipped("project"));
    }

    #[test]
    fn collect_children_skips_hidden_artifacts_and_keeps_unmarked_dirs() {
        let tmp = std::env::temp_dir().join(format!(
            "ublx_thi945_children_{}_{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("unix epoch")
                .as_nanos()
        ));
        let _ = fs::create_dir_all(&tmp);
        fs::create_dir_all(tmp.join("alpha")).unwrap();
        fs::create_dir_all(tmp.join("alpha").join("nested")).unwrap();
        fs::create_dir_all(tmp.join("beta")).unwrap();
        fs::create_dir_all(tmp.join(".secret")).unwrap();
        fs::create_dir_all(tmp.join(".git")).unwrap();
        fs::create_dir_all(tmp.join("target")).unwrap();
        fs::write(tmp.join("readme.txt"), b"file").unwrap();

        let plan = collect_children_snapshot_plan(&tmp).expect("plan");
        let names: Vec<String> = plan
            .roots
            .iter()
            .filter_map(|p| p.file_name().and_then(|n| n.to_str()).map(str::to_string))
            .collect();
        assert_eq!(names, vec!["alpha".to_string(), "beta".to_string()]);
        assert!(
            !plan
                .roots
                .iter()
                .any(|p| p.file_name().is_some_and(|n| n == "nested")),
            "grandchildren must not be separate roots: {:?}",
            plan.roots
        );
        let skipped: Vec<String> = plan
            .skipped
            .iter()
            .filter_map(|s| {
                s.path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .map(str::to_string)
            })
            .collect();
        for name in [".git", ".secret", "target"] {
            assert!(
                skipped.iter().any(|s| s == name),
                "expected skipped {name} in {skipped:?}"
            );
        }
        let _ = fs::remove_dir_all(&tmp);
    }
}
