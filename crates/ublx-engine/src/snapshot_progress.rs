//! Pretty `--snapshot-only` progress for the default CLI.
//!
//! When `RUST_LOG` is unset, snapshot-only prints these lines instead of
//! `[UBLX INFO target]` records. Setting `RUST_LOG` restores the log format.

use colored::Colorize;
use std::io::{self, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use crate::utils::format_bytes;

static PRETTY: AtomicBool = AtomicBool::new(false);
static HEADER_PRINTED: AtomicBool = AtomicBool::new(false);
static NAME_WIDTH: AtomicUsize = AtomicUsize::new(0);
static PATH_TOTAL: AtomicUsize = AtomicUsize::new(0);
static ROOT: Mutex<RootProgress> = Mutex::new(RootProgress::empty());

const PATH_WIDTH: usize = 11;
const CHANGE_WIDTH: usize = 12;
const ZAHIR_WIDTH: usize = 5;
const STATUS_WIDTH: usize = 9;
const FOLDER_HEADER: &str = "folder";

#[derive(Clone, Copy)]
enum Align {
    Left,
    Right,
}

struct RootProgress {
    name: String,
    created: bool,
    paths: Option<usize>,
    changes: String,
    changes_plain: String,
    zahir: Option<usize>,
    budget_hit: bool,
    live: bool,
}

impl RootProgress {
    const fn empty() -> Self {
        Self {
            name: String::new(),
            created: false,
            paths: None,
            changes: String::new(),
            changes_plain: String::new(),
            zahir: None,
            budget_hit: false,
            live: false,
        }
    }

    fn start(name: String, created: bool) -> Self {
        Self {
            name,
            created,
            live: pretty_enabled() && io::stderr().is_terminal(),
            ..Self::empty()
        }
    }
}

/// Enable or disable pretty snapshot progress for this process.
pub fn set_pretty(enabled: bool) {
    PRETTY.store(enabled, Ordering::Relaxed);
    HEADER_PRINTED.store(false, Ordering::Relaxed);
    PATH_TOTAL.store(0, Ordering::Relaxed);
}

/// True when default `--snapshot-only` should print pretty progress.
#[must_use]
pub fn pretty_enabled() -> bool {
    PRETTY.load(Ordering::Relaxed)
}

/// Set the name column from every root this run will print.
pub fn prepare_roots(roots: &[PathBuf]) {
    let width = roots
        .iter()
        .map(|root| visible_width(&root_label(root)))
        .max()
        .unwrap_or(0)
        .max(visible_width(FOLDER_HEADER));
    NAME_WIDTH.store(width, Ordering::Relaxed);
    PATH_TOTAL.store(0, Ordering::Relaxed);
}

fn emit(line: impl AsRef<str>) {
    let _ = writeln!(io::stderr(), "{}", line.as_ref());
}

fn root_label(dir: &Path) -> String {
    dir.file_name()
        .and_then(|name| name.to_str())
        .map_or_else(|| dir.display().to_string(), str::to_string)
}

fn strip_ansi(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars();
    while let Some(ch) = chars.next() {
        if ch == '\u{1b}' {
            for next in chars.by_ref() {
                if next.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            out.push(ch);
        }
    }
    out
}

fn visible_width(text: &str) -> usize {
    strip_ansi(text).chars().count()
}

fn pad(text: &str, width: usize, align: Align) -> String {
    let vis = visible_width(text);
    if vis >= width {
        return text.to_string();
    }
    let gap = " ".repeat(width - vis);
    match align {
        Align::Left => format!("{text}{gap}"),
        Align::Right => format!("{gap}{text}"),
    }
}

fn name_width(name: &str) -> usize {
    NAME_WIDTH
        .load(Ordering::Relaxed)
        .max(visible_width(name))
        .max(visible_width(FOLDER_HEADER))
}

fn remember_name_width(name: &str) {
    let _ = NAME_WIDTH.fetch_max(visible_width(name), Ordering::Relaxed);
}

fn path_cell(paths: usize) -> String {
    let unit = if paths == 1 { "path " } else { "paths" };
    format!("{paths:>5} {unit}")
}

fn change_summary(added: usize, removed: usize, modified: usize) -> (String, String) {
    if added == 0 && removed == 0 && modified == 0 {
        let text = "no changes".to_string();
        return (text.clone(), text);
    }
    let mut plain = Vec::new();
    let mut colored = Vec::new();
    if added > 0 {
        let token = format!("+{added}");
        colored.push(token.green().to_string());
        plain.push(token);
    }
    if removed > 0 {
        let token = format!("-{removed}");
        colored.push(token.red().to_string());
        plain.push(token);
    }
    if modified > 0 {
        let token = format!("~{modified}");
        colored.push(token.yellow().to_string());
        plain.push(token);
    }
    (plain.join(" "), colored.join(" "))
}

fn zahir_cell(count: Option<usize>, budget_hit: bool) -> String {
    match count {
        Some(n) if budget_hit => format!("{n}+"),
        Some(n) => n.to_string(),
        None => String::new(),
    }
}

fn table_row(name: &str, paths: &str, changes: &str, zahir: &str, status: &str) -> String {
    [
        pad(name, name_width(name), Align::Left),
        pad(paths, PATH_WIDTH, Align::Right),
        pad(
            changes,
            CHANGE_WIDTH.max(visible_width(changes)),
            Align::Left,
        ),
        pad(zahir, ZAHIR_WIDTH, Align::Right),
        pad(status, STATUS_WIDTH, Align::Left),
    ]
    .join("  ")
}

fn with_root(f: impl FnOnce(&mut RootProgress)) {
    if let Ok(mut root) = ROOT.lock() {
        f(&mut root);
    }
}

fn paint_live(root: &RootProgress, status: &str) {
    if !root.live {
        return;
    }
    let _ = write!(
        io::stderr(),
        "\r\x1b[2K{}  {}",
        pad(&root.name, name_width(&root.name), Align::Left),
        status.dimmed()
    );
    let _ = io::stderr().flush();
}

fn clear_live(root: &mut RootProgress) {
    if root.live {
        let _ = write!(io::stderr(), "\r\x1b[2K");
        let _ = io::stderr().flush();
        root.live = false;
    }
}

fn header_line() -> String {
    table_row(FOLDER_HEADER, "paths", "changes", "zahir", "status")
        .dimmed()
        .to_string()
}

fn rule_line() -> String {
    table_row(
        &"-".repeat(name_width(FOLDER_HEADER)),
        &"-".repeat(PATH_WIDTH),
        &"-".repeat(CHANGE_WIDTH),
        &"-".repeat(ZAHIR_WIDTH),
        &"-".repeat(STATUS_WIDTH),
    )
    .dimmed()
    .to_string()
}

fn format_timing(elapsed: Duration, paths: usize) -> String {
    let total = format!("{:.2}s", elapsed.as_secs_f64());
    if paths == 0 {
        return total;
    }
    let per = elapsed.as_secs_f64() / paths as f64;
    if per >= 0.01 {
        format!("{total}  {per:.2}s/path")
    } else {
        format!("{total}  {:.2}ms/path", per * 1000.0)
    }
}

fn ensure_header() {
    if !pretty_enabled() || HEADER_PRINTED.swap(true, Ordering::Relaxed) {
        return;
    }
    emit(header_line());
    emit(rule_line());
}

fn finish_line(root: &RootProgress) -> String {
    let status = if root.created { "created" } else { "refreshed" };
    let changes = if root.changes.is_empty() {
        "no changes"
    } else {
        root.changes.as_str()
    };
    table_row(
        &root.name.magenta().bold().to_string(),
        &path_cell(root.paths.unwrap_or(0)),
        changes,
        &zahir_cell(root.zahir, root.budget_hit),
        &status.green().to_string(),
    )
}

/// Start one snapshot root. `created` is true when this run writes a new catalog.
pub fn begin_root(dir: &Path, created: bool) {
    with_root(|root| {
        let name = root_label(dir);
        remember_name_width(&name);
        *root = RootProgress::start(name, created);
        if pretty_enabled() {
            ensure_header();
            paint_live(root, "indexing…");
        }
    });
}

/// Path-catalog counts after indexing.
pub fn indexed(paths: usize, added: usize, removed: usize, modified: usize) {
    with_root(|root| {
        if root.paths.is_none() {
            PATH_TOTAL.fetch_add(paths, Ordering::Relaxed);
        }
        root.paths = Some(paths);
        let (plain, colored) = change_summary(added, removed, modified);
        root.changes_plain = plain;
        root.changes = colored;
        if pretty_enabled() {
            paint_live(
                root,
                &format!("{}  {}", path_cell(paths), root.changes_plain),
            );
        }
    });
}

/// Auto-Zahir selection for this snapshot. Silent when nothing was queued.
pub fn auto_zahir(paths: usize, budget_hit: bool, bytes: u64) {
    if paths == 0 && !budget_hit {
        return;
    }
    let mut detail = format!("zahir 0/{paths}");
    if bytes > 0 {
        detail.push_str("  ");
        detail.push_str(&format_bytes(bytes));
    }
    if budget_hit {
        detail.push_str("  budget hit");
    }
    with_root(|root| {
        root.zahir = Some(paths);
        root.budget_hit = budget_hit;
        if pretty_enabled() {
            paint_live(root, &detail);
        }
    });
}

/// In-flight auto-Zahir count for the current root.
pub fn zahir_progress(done: usize, queued: usize) {
    if queued == 0 {
        return;
    }
    with_root(|root| {
        if pretty_enabled() {
            paint_live(root, &format!("zahir {done}/{queued}"));
        }
    });
}

/// Headless snapshot finished for the current root.
pub fn done() {
    with_root(|root| {
        if !pretty_enabled() {
            return;
        }
        clear_live(root);
        emit(finish_line(root));
    });
}

/// Print total time and average per path after every root, including Zahir, is done.
pub fn finish_timing(elapsed: Duration) {
    if !pretty_enabled() {
        return;
    }
    emit(
        format_timing(elapsed, PATH_TOTAL.load(Ordering::Relaxed))
            .dimmed()
            .to_string(),
    );
}

/// Batch root that failed before or during snapshot.
pub fn failed_root(dir: &Path, error: &str) {
    with_root(|root| {
        if pretty_enabled() {
            ensure_header();
            clear_live(root);
            let name = root_label(dir);
            remember_name_width(&name);
            emit(format!(
                "{}  {error}",
                table_row(
                    &name.magenta().bold().to_string(),
                    "",
                    "",
                    "",
                    &"failed".red().bold().to_string(),
                )
            ));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_root(name: &str, paths: usize, zahir: Option<usize>) -> RootProgress {
        RootProgress {
            name: name.to_string(),
            created: false,
            paths: Some(paths),
            changes: "no changes".to_string(),
            changes_plain: "no changes".to_string(),
            zahir,
            budget_hit: false,
            live: false,
        }
    }

    #[test]
    fn finish_lines_share_column_starts() {
        NAME_WIDTH.store(0, Ordering::Relaxed);
        prepare_roots(&[PathBuf::from("panza"), PathBuf::from("tet-py")]);
        let header = strip_ansi(&header_line());
        let a = strip_ansi(&finish_line(&sample_root("panza", 12, None)));
        let b = strip_ansi(&finish_line(&sample_root("tet-py", 77, Some(3))));
        let starts = field_starts(name_width("panza"));
        assert_eq!(&header[starts[0]..starts[0] + 6], "folder", "{header}");
        assert_eq!(
            &header[starts[1] + PATH_WIDTH - 5..starts[1] + PATH_WIDTH],
            "paths",
            "{header}"
        );
        assert_eq!(&header[starts[2]..starts[2] + 7], "changes", "{header}");
        assert_eq!(
            &header[starts[3] + ZAHIR_WIDTH - 5..starts[3] + ZAHIR_WIDTH],
            "zahir",
            "{header}"
        );
        assert_eq!(&header[starts[4]..starts[4] + 6], "status", "{header}");
        let rule = strip_ansi(&rule_line());
        assert_eq!(rule.len(), header.len(), "{rule}\n{header}");
        assert!(
            a[starts[1]..starts[1] + PATH_WIDTH].contains("12 paths"),
            "{a}"
        );
        assert!(
            b[starts[1]..starts[1] + PATH_WIDTH].contains("77 paths"),
            "{b}"
        );
        assert_eq!(&a[starts[2]..starts[2] + 10], "no changes", "{a}");
        assert_eq!(&b[starts[2]..starts[2] + 10], "no changes", "{b}");
        assert_eq!(&a[starts[3]..starts[3] + ZAHIR_WIDTH], "     ", "{a}");
        assert_eq!(
            &b[starts[3] + ZAHIR_WIDTH - 1..starts[3] + ZAHIR_WIDTH],
            "3",
            "{b}"
        );
        assert_eq!(&a[starts[4]..starts[4] + 9], "refreshed", "{a}");
        assert_eq!(&b[starts[4]..starts[4] + 9], "refreshed", "{b}");
    }

    fn field_starts(name_w: usize) -> [usize; 5] {
        let paths = name_w + 2;
        let changes = paths + PATH_WIDTH + 2;
        let zahir = changes + CHANGE_WIDTH + 2;
        let status = zahir + ZAHIR_WIDTH + 2;
        [0, paths, changes, zahir, status]
    }

    #[test]
    fn timing_footer_is_total_and_average_per_path() {
        assert_eq!(
            format_timing(Duration::from_secs_f64(0.10), 89),
            "0.10s  1.12ms/path"
        );
        assert_eq!(
            format_timing(Duration::from_secs_f64(1.20), 4),
            "1.20s  0.30s/path"
        );
    }

    #[test]
    fn created_line_omits_catalog_path() {
        NAME_WIDTH.store(0, Ordering::Relaxed);
        let mut root = sample_root("fresh", 1, None);
        root.created = true;
        root.changes = "+1".to_string();
        root.changes_plain = "+1".to_string();
        let line = finish_line(&root);
        assert_eq!(line.lines().count(), 1, "{line}");
        assert!(line.contains("1 path"), "{line}");
        assert!(line.contains("created"), "{line}");
        assert!(!line.contains("catalog"), "{line}");
        assert!(!line.contains(".ublx"), "{line}");
    }
}
