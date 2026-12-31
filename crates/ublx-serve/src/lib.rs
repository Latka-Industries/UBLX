//! `ublx serve` — local HTTP API over `.ublx` (THI-156 / v0.1.13).

mod catalog;
mod content;
mod error;
mod export;
mod fs;
mod lenses_mut;
mod roots;
mod settings;
pub mod settings_api;
mod snapshot;
mod state;

use std::sync::{Arc, Mutex};

/// Compatibility facades so moved serve modules keep historical `crate::` paths.
pub mod app {
    pub use ublx_engine::tokio_rt;
}
pub mod cli {
    pub use crate::settings_api;
    pub use ublx_catalog::open as catalog;
    pub use ublx_catalog::read as catalog_read;
}
pub use ublx_config as config;
pub mod engine {
    pub use ublx_engine::db_ops;
}
pub mod handlers {
    pub use ublx_engine::run_snap_pipeline_from_dir_db;
    pub use ublx_preview::{directory_tree_nodes, sectioned_preview_from_zahir};
}
pub use ublx_engine::integrations;
pub mod layout {
    pub mod setup {
        pub use ublx_config::SettingsConfigScope;
    }
}
pub mod modules {
    pub use ublx_engine::{enhancer, file_ops, lenses};
    pub mod settings {
        pub use ublx_config::settings::*;
    }
}
pub mod render {
    pub use ublx_preview::{kv_tables, templates, viewers};
}
pub use ublx_engine::utils;
pub use ublx_theme as themes;

use clap::Parser;

/// `ublx serve [DIR]` — JSON API via panza (`--host` / `--port` / `--open`).
#[derive(Parser, Debug)]
pub struct ServeCli {
    /// Indexed directory whose catalog to serve
    #[arg(value_name = "DIR", default_value = ".")]
    pub dir: std::path::PathBuf,
    /// Fail if no catalog exists (default: start serve and snapshot in the background).
    #[arg(long = "no-auto-snapshot")]
    pub no_auto_snapshot: bool,
    #[command(flatten)]
    pub serve: panza::ServeArgs,
}

use axum::Router;
use axum::extract::Request;
use axum::http::{HeaderValue, header};
use axum::middleware::{Next, from_fn};
use axum::response::Response;
use axum::routing::{get, post};
use log::info;
use panza::{ServeMeta, StaticMount, run as panza_run};

use crate::app::tokio_rt;
use crate::cli::catalog::{
    catalog_db_present, open_catalog_for_read, open_placeholder_catalog, resolve_catalog_paths,
};
use crate::config::{record_ublx_session_open, remember_indexed_root_path};

use self::catalog::{
    get_categories, get_delta, get_duplicates, get_entries, get_entry, get_lens, get_lenses,
};
use self::content::get_entry_content;
use self::export::{post_export_lenses, post_export_zahir};
use self::fs::{post_bulk_rename, post_delete, post_enhance, post_enhance_policy, post_rename};
use self::lenses_mut::{
    delete_lens_paths, delete_lens_route, patch_lens, post_lens, post_lens_paths,
};
use self::roots::{get_current_root, get_doctor, get_roots, put_current_root};
use self::settings::{get_settings, patch_settings_route};
use self::snapshot::{begin_snapshot_job, get_snapshot, post_snapshot};
use self::state::{AppState, AppStateInner, ServeCatalog, SnapshotJob};

/// Run `ublx serve` until the process is interrupted.
///
/// When no catalog exists, starts with an in-memory placeholder and kicks a background snapshot
/// (TUI first-run parity) unless `--no-auto-snapshot` is set.
///
/// # Errors
///
/// Returns `Err` when the catalog cannot be opened (or is missing with `--no-auto-snapshot`)
/// or the server fails to bind.
pub fn run(args: &ServeCli, mount: StaticMount) -> Result<(), anyhow::Error> {
    let catalog_paths = resolve_catalog_paths(&args.dir)?;
    let missing = !catalog_db_present(&catalog_paths);
    if missing && args.no_auto_snapshot {
        anyhow::bail!(
            "no catalog DB for {} (expected {}); run `ublx` or `ublx -s` in that directory first \
             (or omit --no-auto-snapshot to index on serve start)",
            catalog_paths.dir.display(),
            catalog_paths.db_path.display()
        );
    }

    let handle = if missing {
        info!(
            "serve cold start: no catalog for {} — placeholder + auto-snapshot",
            catalog_paths.dir.display()
        );
        open_placeholder_catalog(catalog_paths)?
    } else {
        open_catalog_for_read(&args.dir)?
    };

    info!(
        "serve catalog ready: dir={} db={}",
        handle.paths.dir.display(),
        handle.read_path.display()
    );
    // Same as TUI session open: ensure `recents/{hash}.txt` exists so the switcher lists this root.
    let _ = remember_indexed_root_path(&handle.paths.dir);
    let _ = record_ublx_session_open(&handle.paths.dir);

    let state: AppState = Arc::new(Mutex::new(AppStateInner {
        catalog: ServeCatalog {
            dir: handle.paths.dir,
            read_path: handle.read_path,
            conn: handle.conn,
        },
        snapshot: SnapshotJob::idle(),
    }));

    if missing {
        begin_snapshot_job(&state).map_err(|e| anyhow::anyhow!("{e}"))?;
    }

    let api = Router::new()
        .route("/roots", get(get_roots))
        .route(
            "/roots/current",
            get(get_current_root).put(put_current_root),
        )
        .route("/doctor", get(get_doctor))
        .route("/snapshot", get(get_snapshot).post(post_snapshot))
        .route("/categories", get(get_categories))
        .route("/entries", get(get_entries))
        .route("/entries/{*path}", get(get_entry))
        .route("/content/{*path}", get(get_entry_content))
        .route("/delta", get(get_delta))
        .route("/duplicates", get(get_duplicates))
        .route("/lenses", get(get_lenses).post(post_lens))
        .route(
            "/lenses/{name}",
            get(get_lens).patch(patch_lens).delete(delete_lens_route),
        )
        .route(
            "/lenses/{name}/paths",
            post(post_lens_paths).delete(delete_lens_paths),
        )
        .route("/fs/rename", post(post_rename))
        .route("/fs/bulk-rename", post(post_bulk_rename))
        .route("/fs/delete", post(post_delete))
        .route("/fs/enhance", post(post_enhance))
        .route("/fs/enhance-policy", post(post_enhance_policy))
        .route("/export/zahir", post(post_export_zahir))
        .route("/export/lenses", post(post_export_lenses))
        .route(
            "/settings/{scope}",
            get(get_settings).patch(patch_settings_route),
        )
        // Same URL after root switch must not reuse a prior root's JSON/bytes.
        .layer(from_fn(no_store_cache))
        .with_state(state);

    tokio_rt::runtime().block_on(panza_run(
        ServeMeta {
            service: "ublx",
            version: env!("CARGO_PKG_VERSION"),
        },
        args.serve.clone(),
        api,
        mount,
    ))
}

/// Mark API responses uncacheable — `/settings/local`, `/roots/current`, `/entries`, …
/// keep the same path when the serve root changes.
async fn no_store_cache(req: Request, next: Next) -> Response {
    let mut res = next.run(req).await;
    res.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    res
}

/// Encode a catalog-relative path for `/entries/{*path}` (preserve `/`, encode each segment).
#[must_use]
pub fn encode_entry_path(path: &str) -> String {
    use std::fmt::Write as _;
    path.split('/')
        .map(|seg| {
            let mut out = String::with_capacity(seg.len());
            for b in seg.bytes() {
                match b {
                    b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                        out.push(b as char);
                    }
                    _ => {
                        out.push('%');
                        let _ = write!(out, "{b:02X}");
                    }
                }
            }
            out
        })
        .collect::<Vec<_>>()
        .join("/")
}

#[cfg(test)]
mod migrate_tests {
    use super::*;
    use clap::Parser;
    use std::fs;
    use ublx_catalog::UblxPaths;

    #[test]
    fn serve_refuses_pre_040_catalog() {
        let dir = std::env::temp_dir().join(format!(
            "ublx-thi948-serve-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("unix epoch")
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        let dir = dir.canonicalize().unwrap();
        fs::write(dir.join("keep.txt"), b"keep").unwrap();
        let paths = UblxPaths::new(&dir);
        paths.ensure_db_dir().unwrap();
        let conn = rusqlite::Connection::open(paths.db()).unwrap();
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
VALUES ('keep.txt', 1, 4, 'Text', '');
",
        )
        .unwrap();
        drop(conn);

        let args = ServeCli::try_parse_from([
            "ublx",
            dir.to_str().unwrap(),
            "--no-auto-snapshot",
            "--port",
            "18788",
        ])
        .unwrap();
        let err = run(&args, StaticMount::None).expect_err("serve must refuse pre-0.4.0 catalog");
        assert!(
            err.to_string().contains("pre-0.4.0 catalog"),
            "serve refuse message: {err}"
        );

        let _ = fs::remove_file(paths.db());
        let _ = fs::remove_dir_all(&dir);
    }
}
