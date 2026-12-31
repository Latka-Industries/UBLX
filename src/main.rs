use std::path::{Path, PathBuf};
use std::time::Instant;

use clap::Parser;
use log::{debug, info};

use ublx::cli;
use ublx::cli_parser;
use ublx::config;
use ublx::engine::db_ops;
#[cfg(feature = "tui")]
use ublx::handlers;
use ublx::integrations::{NefaxResult, load_prior_nefax_or_exit};
#[cfg(not(feature = "tui"))]
use ublx::snapshot_pipeline;
use ublx::themes;
use ublx::utils;

/// When not headless, allocates a toast bumper and wires logging to it. Headless snapshot/export
/// uses logging only (no TUI bumper). Snapshot-only defaults to pretty progress.
fn setup_bumper(headless_status: bool, snapshot: bool, dev: bool) -> Option<utils::BumperBuffer> {
    if headless_status {
        if snapshot {
            utils::build_logger_snapshot_only_no_tui();
        } else {
            utils::build_logger_cli_subcommand(log::LevelFilter::Info);
        }
        None
    } else {
        let b = utils::BumperBuffer::new(config::TOAST_CONFIG.bumper_cap_for(dev));
        utils::init_logging(b.clone(), dev);
        Some(b)
    }
}

/// Loads Nefax snapshot data, optional TUI preload, and cached settings from the DB according to
/// headless mode: snapshot path loads prior Nefax + settings; export-only loads settings; TUI loads
/// the combined [`db_ops::load_tui_start_data`] pass.
fn load_startup_db_data(
    headless_mode_flags: cli_parser::HeadlessModeFlags,
    dir_to_ublx_ref: &Path,
    db_path_ref: &Path,
) -> (
    Option<NefaxResult>,
    Option<db_ops::TuiStartPreload>,
    Option<config::UblxSettings>,
) {
    let (prior_nefax_owned, tui_start, cached_settings) = if headless_mode_flags.snapshot {
        (
            load_prior_nefax_or_exit(dir_to_ublx_ref, db_path_ref),
            None,
            db_ops::load_settings_from_db(db_path_ref).ok().flatten(),
        )
    } else if headless_mode_flags.export {
        (
            None,
            None,
            db_ops::load_settings_from_db(db_path_ref).ok().flatten(),
        )
    } else {
        #[cfg(feature = "tui")]
        {
            let load = utils::fatal_error_handler(
                db_ops::load_tui_start_data(db_path_ref),
                "failed to load snapshot: {}",
            );
            let (prior, preload, cached) = load.split_for_app();
            (prior, Some(preload), cached)
        }
        #[cfg(not(feature = "tui"))]
        {
            (
                None,
                None,
                db_ops::load_settings_from_db(db_path_ref).ok().flatten(),
            )
        }
    };
    (prior_nefax_owned, tui_start, cached_settings)
}

/// Resolves the indexing directory, installs the panic hook, builds [`config::UblxPaths`], records
/// whether a DB already existed, and ensures the ublx tree and `SQLite` DB exist.
fn setup_workspace_and_db(
    args: &cli_parser::Args,
) -> (PathBuf, config::UblxPaths, PathBuf, bool, bool) {
    let dir_to_ublx = utils::validate_dir(&single_index_dir(args));
    utils::install_panic_hook_with_ublx_log(&dir_to_ublx);
    info!("indexing directory: {}", dir_to_ublx.display());

    let paths = config::UblxPaths::new(&dir_to_ublx);
    let had_index_db_before_ensure = paths.db().exists();
    ublx::snapshot_progress::prepare_roots(std::slice::from_ref(&dir_to_ublx));
    ublx::snapshot_progress::begin_root(&dir_to_ublx, !had_index_db_before_ensure);
    let had_any_cached_db_before_this_root = config::has_any_cached_ublx_db();

    let db_path = utils::fatal_error_handler(
        db_ops::ensure_ublx_and_db(&dir_to_ublx),
        "failed to set up ublx db: {}",
    );
    config::rewrite_pre_040_tomls(&paths);
    info!("db: {}", db_path.display());

    (
        dir_to_ublx,
        paths,
        db_path,
        had_index_db_before_ensure,
        had_any_cached_db_before_this_root,
    )
}

/// Builds [`config::UblxOpts`] for the current root (theme list, bumper, optional DB-backed
/// settings).
fn build_ublx_opts(
    dir_to_ublx: &Path,
    paths: &config::UblxPaths,
    cached_settings: Option<&config::UblxSettings>,
    bumper: Option<&utils::BumperBuffer>,
) -> config::UblxOpts {
    let valid_themes: Vec<&str> = themes::theme_ordered_list()
        .iter()
        .map(|t| t.name)
        .collect();
    let for_dir_config = ublx::config::UblxOptsForDirExtras {
        valid_theme_names: &valid_themes,
        bumper,
    };
    config::UblxOpts::for_dir(
        dir_to_ublx,
        paths,
        None,
        None,
        None,
        cached_settings,
        &for_dir_config,
    )
}

/// Inputs for [`run_app_and_postprocess`]: paths, opts, DB preload, and run flags.
#[cfg_attr(not(feature = "tui"), allow(dead_code))]
struct RunAppInvocation<'a> {
    headless: &'a cli_parser::HeadlessModeFlags,
    dir_to_ublx: &'a Path,
    db_path: &'a Path,
    paths: &'a config::UblxPaths,
    ublx_opts: &'a mut config::UblxOpts,
    prior_nefax_owned: Option<NefaxResult>,
    tui_start: Option<db_ops::TuiStartPreload>,
    bumper: Option<&'a utils::BumperBuffer>,
    dev: bool,
    start_time: Option<Instant>,
    initial_prompt: bool,
}

/// Runs the app (TUI or headless). After a snapshot-only run with no local config file, writes
/// a minimal `.ublx.toml` so the next TUI session has a local overlay.
#[cfg(feature = "tui")]
fn run_app_and_postprocess(inv: RunAppInvocation<'_>) {
    let headless_params = handlers::RunAppParamsHeadless {
        snapshot_only: inv.headless.snapshot,
        export_only: inv.headless.export,
    };
    let mut run_params = handlers::RunAppParams {
        headless: &headless_params,
        dir_to_ublx: inv.dir_to_ublx,
        db_path: inv.db_path,
        ublx_opts: inv.ublx_opts,
        prior_nefax: inv.prior_nefax_owned.as_ref(),
        tui_start: inv.tui_start,
        bumper: inv.bumper,
        dev: inv.dev,
        start_time: inv.start_time,
        initial_prompt: inv.initial_prompt,
    };
    utils::fatal_error_handler(handlers::run_app(&mut run_params), "{}");

    if inv.headless.snapshot && inv.paths.toml_path().is_none() {
        utils::fatal_error_handler(
            config::write_local_snapshot_toml(inv.paths),
            "failed to write local config: {}",
        );
    }
    if inv.headless.snapshot {
        let _ = config::remember_indexed_root_path(inv.dir_to_ublx);
    }
}

/// Headless-only dispatch when built without the `tui` feature (THI-213).
#[cfg(not(feature = "tui"))]
fn run_app_and_postprocess(inv: RunAppInvocation<'_>) {
    let snapshot = inv.headless.snapshot;
    let export = inv.headless.export;
    if !snapshot && !export {
        eprintln!(
            "error: interactive TUI requires the `tui` Cargo feature (enabled by default).\n\
             Rebuild without `--no-default-features`, or use `ublx query` / `ublx doctor` / `ublx serve`."
        );
        std::process::exit(2);
    }
    if snapshot {
        utils::fatal_error_handler(
            snapshot_pipeline::run_snapshot_pipeline_headless(
                inv.dir_to_ublx,
                inv.ublx_opts,
                inv.prior_nefax_owned.as_ref(),
                inv.start_time,
            )
            .map_err(|e| std::io::Error::other(e.to_string())),
            "{}",
        );
        if inv.paths.toml_path().is_none() {
            utils::fatal_error_handler(
                config::write_local_snapshot_toml(inv.paths),
                "failed to write local config: {}",
            );
        }
        let _ = config::remember_indexed_root_path(inv.dir_to_ublx);
    }
    if export {
        utils::fatal_error_handler(
            db_ops::export_zahir_json_flat(inv.dir_to_ublx, inv.db_path)
                .map_err(|e| std::io::Error::other(e.to_string())),
            "{}",
        );
    }
}

fn db_ops_catalog_needs_migrate(db_path: &Path) -> bool {
    ublx::catalog::catalog_needs_force_migrate(db_path)
}

/// First positional DIR, or `.` when none were given.
fn single_index_dir(args: &cli_parser::Args) -> PathBuf {
    args.dir_to_ublx
        .first()
        .cloned()
        .unwrap_or_else(|| PathBuf::from("."))
}

fn is_batch_snapshot(args: &cli_parser::Args, flags: cli_parser::HeadlessModeFlags) -> bool {
    flags.snapshot && (args.children.is_some() || args.dir_to_ublx.len() > 1)
}

/// Fail closed when TUI/web or export would otherwise open more than one catalog.
fn batch_cli_error(
    args: &cli_parser::Args,
    flags: cli_parser::HeadlessModeFlags,
) -> Option<String> {
    if args.children.is_some() && !args.dir_to_ublx.is_empty() {
        return Some(
            "--children takes one DIR and cannot be combined with extra DIR arguments".to_string(),
        );
    }
    if args.children.is_some() && !flags.snapshot {
        return Some(
            "--children requires --snapshot-only; TUI and web UI open one catalog at a time"
                .to_string(),
        );
    }
    if args.dir_to_ublx.len() > 1 && !flags.snapshot {
        return Some(
            "multiple DIR arguments require --snapshot-only; TUI and web UI open one catalog at a time"
                .to_string(),
        );
    }
    if flags.export && (args.children.is_some() || args.dir_to_ublx.len() > 1) {
        return Some("--export applies to one catalog; pass a single DIR".to_string());
    }
    None
}

fn run_batch_snapshot_cli(args: &cli_parser::Args) {
    let (roots, skipped) = if let Some(parent) = args.children.as_ref() {
        match ublx::batch_snapshot::collect_children_snapshot_plan(parent) {
            Ok(plan) => (plan.roots, plan.skipped),
            Err(e) => {
                eprintln!("error: {e}");
                std::process::exit(1);
            }
        }
    } else {
        (args.dir_to_ublx.clone(), Vec::new())
    };
    let report = ublx::batch_snapshot::run_batch_snapshot(&roots, skipped);
    ublx::batch_snapshot::print_batch_snapshot_report(&report);
    if report.any_failed() {
        std::process::exit(1);
    }
}

/// Parses CLI, wires logging and DB, builds opts, and runs or exits (e.g. `--themes`).
fn main() {
    let args = cli_parser::Args::parse();
    if args.themes {
        cli_parser::print_available_themes();
        return;
    }

    if let Some(ref command) = args.command {
        let log_level = match command {
            #[cfg(feature = "serve")]
            cli_parser::Commands::Serve(_) => log::LevelFilter::Info,
            _ => log::LevelFilter::Warn,
        };
        utils::build_logger_cli_subcommand(log_level);
        utils::fatal_error_handler(cli::run(command), "{}");
        return;
    }

    let headless_mode_flags = cli_parser::headless_handler(&args.headless);
    if let Some(err) = batch_cli_error(&args, headless_mode_flags) {
        eprintln!("error: {err}");
        std::process::exit(2);
    }
    if is_batch_snapshot(&args, headless_mode_flags) {
        utils::build_logger_snapshot_only_no_tui();
        run_batch_snapshot_cli(&args);
        return;
    }

    let start_time = headless_mode_flags.snapshot.then(Instant::now);
    let bumper = setup_bumper(
        headless_mode_flags.is_headless(),
        headless_mode_flags.snapshot,
        args.dev,
    );
    let (
        dir_to_ublx,
        paths,
        db_path,
        had_index_db_before_ensure,
        had_any_cached_db_before_this_root,
    ) = setup_workspace_and_db(&args);

    let initial_prompt = config::should_show_initial_prompt(
        headless_mode_flags.snapshot,
        had_index_db_before_ensure,
        had_any_cached_db_before_this_root,
    );

    if headless_mode_flags.export && db_ops_catalog_needs_migrate(&db_path) {
        eprintln!(
            "error: {}",
            ublx::catalog::pre_040_refuse_message(&dir_to_ublx, &db_path)
        );
        std::process::exit(1);
    }

    let (prior_nefax_owned, tui_start, cached_settings) =
        load_startup_db_data(headless_mode_flags, &dir_to_ublx, &db_path);

    if cached_settings.is_some() {
        debug!("using cached settings from ublx db (skipping disk check)");
    }

    let mut ublx_opts = build_ublx_opts(
        &dir_to_ublx,
        &paths,
        cached_settings.as_ref(),
        bumper.as_ref(),
    );

    debug!("UBLX CONFIG: {ublx_opts:#?}");

    run_app_and_postprocess(RunAppInvocation {
        headless: &headless_mode_flags,
        dir_to_ublx: &dir_to_ublx,
        db_path: &db_path,
        paths: &paths,
        ublx_opts: &mut ublx_opts,
        prior_nefax_owned,
        tui_start,
        bumper: bumper.as_ref(),
        dev: args.dev,
        start_time,
        initial_prompt,
    });
    if let Some(start) = start_time {
        ublx::snapshot_progress::finish_timing(start.elapsed());
    }
}
