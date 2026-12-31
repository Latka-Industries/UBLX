//! `ublx doctor` — diagnose `.ublx` DB / path / schema (THI-154).

use ublx_engine::doctor::{DoctorReport, Status, apply_fix, diagnose, diagnose_with_paths};

use crate::cli::output::emit_json;
use crate::cli_parser::DoctorCli;
use crate::utils::{EXIT_ERROR, format_bytes};
use ublx_catalog::open::{resolve_catalog_paths, snapshot_likely_in_progress};

/// Run `ublx doctor`. Prints a PASS/WARN/FAIL report; exits non-zero on FAIL.
///
/// With `--fix`, removes leftover tmp/wal/shm aux files after the diagnosis pass
/// (connection closed first). Does not delete the main `.ublx` DB.
///
/// Blocked when a snapshot appears in progress (`.ublx_tmp` + tmp wal/shm) unless `--force`.
///
/// With `--url` / `UBLX_URL`, calls remote `GET /doctor` (`--fix` / `--force` are local-only).
///
/// # Errors
///
/// Returns `Err` when the directory is invalid, aux cleanup fails, the remote request fails, or JSON serialization fails.
pub fn run(args: &DoctorCli) -> Result<(), anyhow::Error> {
    if let Some(base) = crate::cli::remote::resolve_base(args.remote.url.as_deref()) {
        if args.fix || args.force {
            anyhow::bail!(
                "--fix and --force are local-only; omit them when using --url / UBLX_URL"
            );
        }
        let report: DoctorReport = crate::cli::remote::get_json(&base, "/doctor")?;
        return finish_report(&report, args.json);
    }

    let catalog_paths = resolve_catalog_paths(&args.dir)?;
    let forced_through_lock = snapshot_likely_in_progress(&catalog_paths);
    if forced_through_lock && !args.force {
        return refuse_while_snapshot_running(args);
    }

    let mut report = diagnose_with_paths(&catalog_paths);
    if forced_through_lock {
        report.push(
            "snapshot_lock",
            Status::Warn,
            "snapshot appeared in progress; continued due to --force",
        );
    }
    if args.fix {
        apply_fix(&mut report, &catalog_paths)?;
    }
    finish_report(&report, args.json)
}

fn refuse_while_snapshot_running(args: &DoctorCli) -> Result<(), anyhow::Error> {
    let report = diagnose(&args.dir)?;
    emit_report(&report, args.json)?;
    if !args.json {
        eprintln!();
        eprintln!("ublx doctor: blocked — snapshot appears in progress.");
        eprintln!("Re-run with --force only if you are sure no snapshot is writing.");
    }
    std::process::exit(EXIT_ERROR);
}

fn emit_report(report: &DoctorReport, json: bool) -> Result<(), anyhow::Error> {
    if json {
        emit_json(report)
    } else {
        print_human(report);
        Ok(())
    }
}

fn finish_report(report: &DoctorReport, json: bool) -> Result<(), anyhow::Error> {
    emit_report(report, json)?;
    if report.summary == Status::Fail {
        std::process::exit(EXIT_ERROR);
    }
    Ok(())
}

fn print_human(report: &DoctorReport) {
    println!("ublx doctor — {}", report.summary.as_str());
    println!("dir:      {}", report.dir);
    println!("db path:  {}", report.db_path);
    if let Some(ref read) = report.read_path {
        println!("opened:   {read}");
    }
    if let Some(ref mode) = report.journal_mode {
        println!("journal:  {mode}");
    }
    println!();
    println!("artifacts:");
    for a in &report.artifacts {
        let size = a
            .size_bytes
            .map(|b| format!(" ({})", format_bytes(b)))
            .unwrap_or_default();
        let mark = if a.exists { "yes" } else { "no " };
        println!("  [{mark}] {:8} {}{size}", a.kind, a.path);
    }
    if let Some(ref removed) = report.removed {
        println!();
        if removed.is_empty() {
            println!("fix: nothing to remove");
        } else {
            println!("fix: removed {}", removed.join(", "));
        }
    }
    println!(
        "last snapshot: {}",
        report
            .last_snapshot_ns
            .map(crate::utils::format_timestamp_ns)
            .unwrap_or_else(|| "-".to_string())
    );
    println!(
        "tree newer than db: {}",
        if report.tree_newer_than_db {
            "yes"
        } else {
            "no"
        }
    );
    if let Some(ref stats) = report.stats {
        println!();
        println!("stats:");
        println!("  snapshot rows:       {}", stats.snapshot_rows);
        println!("  distinct categories: {}", stats.distinct_categories);
        println!("  delta_log rows:      {}", stats.delta_rows);
        println!("  lenses:              {}", stats.lenses);
        println!("  lens_path rows:      {}", stats.lens_paths);
        println!("  path rows:           {}", stats.path_rows);
        println!("  null hashes:         {}", stats.null_hashes);
        println!("  empty categories:    {}", stats.empty_categories);
    }
    println!();
    println!("checks:");
    for c in &report.checks {
        println!("  {:4}  {:18}  {}", c.status.as_str(), c.name, c.detail);
    }
    println!();
    println!("summary: {}", report.summary.as_str());
}
