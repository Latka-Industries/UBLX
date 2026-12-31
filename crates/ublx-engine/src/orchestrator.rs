use log::{debug, error, info};
use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc;

use crate::config::{UblxOpts, UblxPaths};
use crate::engine::db_ops;
use crate::integrations;
use crate::utils;
use ublx_catalog::{
    AutoZahirCandidate, ZahirFT, ZahirQueueState, ZahirQueueStatus, file_type_from_metadata_name,
    kind_size_auto_zahir, select_auto_zahir, write_zahir_status,
    zahir_metadata_name_from_indexed_file, zahir_status_path,
};

type PreRunSetup = (PathBuf, HashMap<String, String>, HashMap<String, String>);

fn pre_run_setup(dir_to_ublx: &Path) -> PreRunSetup {
    let dir_to_ublx_abs = utils::canonicalize_dir_to_ublx(dir_to_ublx);
    let db_path = UblxPaths::new(dir_to_ublx).db();
    let prior_zahir_json = db_ops::load_snapshot_zahir_json_map(&db_path).unwrap_or_default();
    let prior_category = db_ops::load_snapshot_category_map(&db_path).unwrap_or_default();
    (dir_to_ublx_abs, prior_zahir_json, prior_category)
}

/// Enhance-policy predicate handed to `db_ops` so the catalog crate never sees [`UblxOpts`].
#[inline]
fn batch_zahir_predicate(ublx_opts: &UblxOpts) -> impl Fn(&str) -> bool + Sync {
    move |rel_path: &str| ublx_opts.batch_zahir_for_path(rel_path)
}

#[inline]
fn snapshot_prior_ctx<'a>(
    prior_zahir_json: &'a HashMap<String, String>,
    prior_category: &'a HashMap<String, String>,
    batch_zahir_for_path: &'a (dyn Fn(&str) -> bool + Sync),
) -> db_ops::SnapshotPriorContext<'a> {
    db_ops::SnapshotPriorContext {
        prior_zahir_json,
        prior_category,
        batch_zahir_for_path,
    }
}

fn io_other(msg: impl ToString) -> io::Error {
    io::Error::other(msg.to_string())
}

/// Log a nefax error and return it. Callers decide whether to exit or continue a batch.
fn on_nefax_error(dir_to_ublx: &Path, e: &impl std::fmt::Display) -> io::Error {
    let _ = utils::write_nefax_error_to_log(dir_to_ublx, e);
    let msg = utils::NefaxZahirErrors::nefax_failed(e);
    error!("{msg}");
    io_other(msg)
}

/// Run nefaxer; on success return `(nefax, diff)`, on error log and return `Err`.
fn run_nefax<F>(
    dir_to_ublx: &Path,
    ublx_opts: &UblxOpts,
    prior_nefax: Option<&integrations::NefaxResult>,
    entry_callback: Option<F>,
) -> io::Result<(integrations::NefaxResult, integrations::NefaxDiff)>
where
    F: FnMut(&integrations::NefaxEntry),
{
    match integrations::run_nefaxer(dir_to_ublx, ublx_opts, prior_nefax, entry_callback) {
        Ok(result) => Ok(result),
        Err(e) => Err(on_nefax_error(dir_to_ublx, &e)),
    }
}

fn file_type_for_path(dir_to_ublx_abs: &Path, path: &Path) -> ZahirFT {
    if integrations::is_zarr_store_root_rel_path(path) {
        return ZahirFT::Zarr;
    }
    let rel = utils::path_to_slash_string(path);
    let full = dir_to_ublx_abs.join(path);
    zahir_metadata_name_from_indexed_file(&full, &rel)
        .and_then(|name| file_type_from_metadata_name(&name))
        .unwrap_or(ZahirFT::Unknown)
}

/// True when this index run should invoke Zahir for the path: mtime/new-file, or no usable prior `zahir_json`.
#[inline]
fn path_needs_zahir_extract(
    prior_nefax: Option<&integrations::NefaxResult>,
    path: &PathBuf,
    mtime_ns: i64,
    rel_str: &str,
    prior_zahir_json: &HashMap<String, String>,
) -> bool {
    integrations::needs_zahir(prior_nefax, path, mtime_ns)
        || prior_zahir_json.get(rel_str).is_none_or(String::is_empty)
}

struct AutoZahirCtx<'a> {
    dir_to_ublx_abs: &'a Path,
    ublx_opts: &'a UblxOpts,
    prior_nefax: Option<&'a integrations::NefaxResult>,
    prior_zahir_json: &'a HashMap<String, String>,
}

/// Eligible stale/missing files that match the locked kind/size table and subtree policy.
fn auto_zahir_candidates(
    nefax: &integrations::NefaxResult,
    ctx: &AutoZahirCtx<'_>,
) -> Vec<AutoZahirCandidate> {
    let mut out = Vec::new();
    for (path, meta) in nefax {
        let is_zarr = integrations::is_zarr_store_root_rel_path(path);
        if !is_zarr && meta.size == 0 {
            continue;
        }
        let rel_str = utils::path_to_slash_string(path);
        if !ctx.ublx_opts.batch_zahir_for_path(&rel_str) {
            continue;
        }
        if !is_zarr && utils::rel_path_is_directory(ctx.dir_to_ublx_abs, path) {
            continue;
        }
        let file_type = file_type_for_path(ctx.dir_to_ublx_abs, path);
        let size_for_rule = if is_zarr { meta.size.max(1) } else { meta.size };
        if !kind_size_auto_zahir(file_type, size_for_rule) {
            continue;
        }
        if !path_needs_zahir_extract(
            ctx.prior_nefax,
            path,
            meta.mtime_ns,
            rel_str.as_str(),
            ctx.prior_zahir_json,
        ) {
            continue;
        }
        out.push(AutoZahirCandidate {
            rel_path: rel_str,
            size: meta.size,
            file_type,
        });
    }
    out
}

fn write_status(dir_to_ublx: &Path, status: &ZahirQueueStatus) {
    let path = zahir_status_path(&UblxPaths::new(dir_to_ublx));
    if let Err(e) = write_zahir_status(&path, status) {
        debug!("could not write zahir status {}: {e}", path.display());
    }
}

fn note_zahir_progress(dir_to_ublx: &Path, queued: usize, done: usize, budget_hit: bool) {
    write_status(
        dir_to_ublx,
        &ZahirQueueStatus {
            state: ZahirQueueState::Running,
            queued,
            done,
            budget_hit,
        },
    );
    crate::snapshot_progress::zahir_progress(done, queued);
}

fn patch_output(
    dir_to_ublx: &Path,
    dir_to_ublx_abs: &Path,
    db_path: &Path,
    path_abs: &str,
    output: &integrations::ZahirOutput,
) {
    let path_str = match Path::new(path_abs).strip_prefix(dir_to_ublx_abs) {
        Ok(rel) => rel.to_string_lossy().into_owned(),
        Err(_) => return,
    };
    if let Err(e) = db_ops::patch_live_snapshot_zahir_json(db_path, dir_to_ublx, &path_str, output)
    {
        error!("failed to patch zahir_json for {path_str}: {e}");
    }
}

fn run_auto_zahir_and_patch(
    dir_to_ublx: &Path,
    dir_to_ublx_abs: &Path,
    ublx_opts: &UblxOpts,
    selected_rel: &[String],
    budget_hit: bool,
) -> io::Result<()> {
    let db_path = UblxPaths::new(dir_to_ublx).db();
    write_status(
        dir_to_ublx,
        &ZahirQueueStatus {
            state: ZahirQueueState::Running,
            queued: selected_rel.len(),
            done: 0,
            budget_hit,
        },
    );

    if selected_rel.is_empty() {
        write_status(
            dir_to_ublx,
            &ZahirQueueStatus {
                state: if budget_hit {
                    ZahirQueueState::Partial
                } else {
                    ZahirQueueState::Complete
                },
                queued: 0,
                done: 0,
                budget_hit,
            },
        );
        return Ok(());
    }

    let abs_paths: Vec<PathBuf> = selected_rel
        .iter()
        .map(|rel| {
            let full = dir_to_ublx_abs.join(rel);
            integrations::zarr_collapse_to_store_root_path_or_same(&full)
        })
        .collect();

    let mut done = 0usize;
    if ublx_opts.is_sequential_mode() {
        let zahir_result = match integrations::run_zahir_batch(&abs_paths, ublx_opts) {
            Ok(r) => r,
            Err(e) => {
                let msg = utils::NefaxZahirErrors::zahir_sequential_failed(&e);
                error!("{msg}");
                return Err(io_other(msg));
            }
        };
        utils::write_zahir_failures_to_log_error(dir_to_ublx, &zahir_result);
        let map = integrations::get_zahir_output_by_path(&zahir_result, Some(dir_to_ublx_abs));
        for (rel, output) in &map {
            if let Err(e) =
                db_ops::patch_live_snapshot_zahir_json(&db_path, dir_to_ublx, rel, output)
            {
                error!("failed to patch zahir_json for {rel}: {e}");
            }
            done += 1;
            note_zahir_progress(dir_to_ublx, selected_rel.len(), done, budget_hit);
        }
    } else {
        let ublx_opts_for_zahir = ublx_opts.clone();
        let (path_tx, path_rx) = mpsc::channel();
        let (output_tx, output_rx) = mpsc::channel();
        let zahir_handle = std::thread::spawn(move || {
            let output_sink = integrations::ZahirOutputSink::Channel(output_tx);
            integrations::run_zahir_from_stream(&path_rx, &ublx_opts_for_zahir, &output_sink)
        });
        for p in &abs_paths {
            let _ = path_tx.send(p.to_string_lossy().into_owned());
        }
        drop(path_tx);
        while let Ok((path_abs, output)) = output_rx.recv() {
            patch_output(dir_to_ublx, dir_to_ublx_abs, &db_path, &path_abs, &output);
            done += 1;
            note_zahir_progress(dir_to_ublx, selected_rel.len(), done, budget_hit);
        }
        match zahir_handle.join() {
            Ok(Ok(r)) => {
                utils::write_zahir_failures_to_log_error(dir_to_ublx, &r);
            }
            Ok(Err(e)) => {
                let msg = utils::NefaxZahirErrors::zahir_stream_failed(&e);
                error!("{msg}");
                return Err(io_other(msg));
            }
            Err(_) => {
                error!("{}", utils::NefaxZahirErrors::ZAHIR_THREAD_PANICKED);
                return Err(io_other(utils::NefaxZahirErrors::ZAHIR_THREAD_PANICKED));
            }
        }
    }

    write_status(
        dir_to_ublx,
        &ZahirQueueStatus {
            state: if budget_hit {
                ZahirQueueState::Partial
            } else {
                ZahirQueueState::Complete
            },
            queued: selected_rel.len(),
            done,
            budget_hit,
        },
    );
    Ok(())
}

/// Run the index → path catalog → auto-Zahir pipeline.
/// Returns (added, modified, removed) counts for this run.
///
/// # Errors
///
/// Returns [`std::io::Error`] when indexing, catalog write, or auto-Zahir fails. Callers may exit or continue a batch.
pub fn run(
    dir_to_ublx: &Path,
    ublx_opts: &UblxOpts,
    prior_nefax: Option<&integrations::NefaxResult>,
) -> io::Result<(usize, usize, usize)> {
    let paths = UblxPaths::new(dir_to_ublx);
    crate::config::rewrite_pre_040_tomls(&paths);
    let db_path = paths.db();
    let migrating = ublx_catalog::catalog_needs_force_migrate(&db_path);
    if migrating {
        info!(
            "force-migrating pre-0.4.0 catalog for {} (resnapshot under current excludes + Zahir rule)",
            dir_to_ublx.display()
        );
    }
    if !db_ops::snapshot_has_indexed_paths(&db_path) {
        let _ = db_ops::UblxCleanup::delete_nefaxer_files(dir_to_ublx);
    }
    let (dir_to_ublx_abs, prior_zahir_json, prior_category) = pre_run_setup(dir_to_ublx);
    let prior_nefax = if migrating { None } else { prior_nefax };
    let (nefax, diff) =
        run_nefax::<fn(&integrations::NefaxEntry)>(dir_to_ublx, ublx_opts, prior_nefax, None)?;
    let nefax = integrations::nefax_collapse_zarr_inners(nefax);
    let diff = integrations::nefax_diff_reconcile_zarr_stores(diff, &nefax, prior_nefax);

    info!(
        "indexed {} paths (added: {}, removed: {}, modified: {})",
        nefax.len(),
        diff.added.len(),
        diff.removed.len(),
        diff.modified.len()
    );
    crate::snapshot_progress::indexed(
        nefax.len(),
        diff.added.len(),
        diff.removed.len(),
        diff.modified.len(),
    );

    let batch_zahir = batch_zahir_predicate(ublx_opts);
    let prior_ctx = snapshot_prior_ctx(&prior_zahir_json, &prior_category, &batch_zahir);
    if let Err(e) = db_ops::write_path_catalog_to_db(
        dir_to_ublx,
        &nefax,
        &diff,
        &ublx_opts.to_ublx_settings(),
        &prior_ctx,
    ) {
        error!("failed to write path catalog: {e}");
        return Err(io_other(format!("failed to write path catalog: {e}")));
    }

    write_status(
        dir_to_ublx,
        &ZahirQueueStatus {
            state: ZahirQueueState::Running,
            queued: 0,
            done: 0,
            budget_hit: false,
        },
    );

    let ctx = AutoZahirCtx {
        dir_to_ublx_abs: dir_to_ublx_abs.as_path(),
        ublx_opts,
        prior_nefax,
        prior_zahir_json: &prior_zahir_json,
    };
    let selection = select_auto_zahir(auto_zahir_candidates(&nefax, &ctx));
    info!(
        "auto-Zahir on {} paths (budget_hit={}, bytes={})",
        selection.rel_paths.len(),
        selection.budget_hit,
        selection.selected_bytes
    );
    crate::snapshot_progress::auto_zahir(
        selection.rel_paths.len(),
        selection.budget_hit,
        selection.selected_bytes,
    );
    run_auto_zahir_and_patch(
        dir_to_ublx,
        &dir_to_ublx_abs,
        ublx_opts,
        &selection.rel_paths,
        selection.budget_hit,
    )?;
    Ok((diff.added.len(), diff.modified.len(), diff.removed.len()))
}

/// Sequential path kept for callers; both modes now share catalog-first + auto-Zahir.
///
/// # Errors
///
/// Returns [`std::io::Error`] when the snapshot pipeline fails.
pub fn run_sequential(
    dir_to_ublx: &Path,
    ublx_opts: &UblxOpts,
    prior_nefax: Option<&integrations::NefaxResult>,
) -> io::Result<(usize, usize, usize)> {
    run(dir_to_ublx, ublx_opts, prior_nefax)
}

/// Stream path kept for callers; both modes now share catalog-first + auto-Zahir.
///
/// # Errors
///
/// Returns [`std::io::Error`] when the snapshot pipeline fails.
pub fn run_stream(
    dir_to_ublx: &Path,
    ublx_opts: &UblxOpts,
    prior_nefax: Option<&integrations::NefaxResult>,
) -> io::Result<(usize, usize, usize)> {
    run(dir_to_ublx, ublx_opts, prior_nefax)
}
