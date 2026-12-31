# UBLX

[![Crates.io](https://img.shields.io/crates/v/ublx.svg)](https://crates.io/crates/ublx)
[![docs.rs](https://img.shields.io/docsrs/ublx)](https://docs.rs/ublx)
![CI](https://github.com/Latka-Industries/UBLX/workflows/CI/badge.svg)
![UBLX Web](https://github.com/Latka-Industries/UBLX/workflows/UBLX%20Web/badge.svg)
![Rust](https://img.shields.io/badge/rust-1.95-orange.svg)

_[Ublx ... Safe when taken as directed.][ubik]_

**Catalog, not a file manager.** UBLX turns **one folder into one ubli** (a per-root SQLite catalog): index once, enrich with ZahirScan, browse in the terminal. Indexing uses [Nefaxer][nefaxer]; deep metadata uses [ZahirScan][zahirscan]. Headless `query` / `doctor` / `roots` ship by default; optional `serve` exposes an HTTP API, and `ui` embeds a browser SPA.

**In active development — expect breaking changes.**

This README documents the **0.4.0** catalog contract. Full guides live on the docs site.

## Install

Users install **`ublx`**. The `ublx-*` crates exist so `ublx` can be published. They are not a second product install path.

### Homebrew

```bash
brew tap Latka-Industries/ublx https://github.com/Latka-Industries/UBLX
brew install Latka-Industries/ublx/ublx
```

Homebrew builds with the embedded serve UI (`--features ui`). Git / source builds remain valid.

### Cargo

```bash
cargo install ublx                     # TUI + query/doctor/roots (default)
cargo install ublx --features serve    # + `ublx serve` HTTP API
cargo install ublx --features ui       # + serve + embedded Leptos SPA
cargo install ublx --no-default-features --features serve   # serve/query without TUI
```

Default crates.io install is TUI + catalog CLI. `serve` / `ui` are opt-in; `ui` implies `serve`. `cargo install ublx --features ui` still embeds `assets/web-ui/` from the `ublx` tarball. `ublx` does **not** Cargo-depend on `ublx-web`.

### Workspace crates (0.4.0)

Publish **`ublx` and every `ublx-*` crate, including `ublx-web`**. Linked versions: `ublx` and every `ublx-*` crate share one workspace version (**`0.4.0` at this release**). One release bump updates every crate.

| Crate | Role |
| ----- | ---- |
| `ublx` | Installed binary: CLI, TUI/headless dispatch, optional serve/UI embed |
| `ublx-catalog` | Path resolve, SQLite, catalog open/read, default excludes, Zahir run-rule constants |
| `ublx-config` | TOML config, paths, options |
| `ublx-engine` | Snapshot pipeline, Nefaxer/Zahir runners, doctor, batch snapshot |
| `ublx-preview` | Serve-safe viewers, KV tables, templates |
| `ublx-serve` | Local HTTP API (`ublx serve`) |
| `ublx-tui` | Ratatui loop, layout, terminal chrome |
| `ublx-theme` | Named palettes and CSS tokens |
| `ublx-web` | Leptos WASM UI **source**. Published on crates.io; users still install `ublx` |

`cargo install` cannot build the SPA (wasm-bindgen + Tailwind). The published `ublx-web` crate is the UI source; `--features ui` keeps shipping the prebuilt `assets/web-ui/` assets.

## Quick start

```bash
ublx /path/to/your/project
```

One folder → one ubli under the user `ubli` cache. Nested catalogs stay distinct.

Headless index: `ublx --snapshot-only /path/to/project`. Batch several catalogs:

```bash
ublx --snapshot-only DIR [DIR…]
ublx --snapshot-only --children DIR   # immediate subdirs; skips hidden and artifact names
```

`--children` does not snapshot `DIR` itself. Multiple `DIR` arguments and `--children` require `--snapshot-only`. `--export` applies to one catalog.

### Agent loop

```text
ublx roots --json
ublx doctor DIR --json
ublx --snapshot-only DIR     # if last_snapshot_ns is stale or tree_newer_than_db is true
ublx query DIR --json
```

CLI `--json` objects carry **`schema_version`: `1`**. Query and doctor also report `last_snapshot_ns` and `tree_newer_than_db`. `query` / `doctor` fail closed when the catalog is missing or still pre-0.4.0.

Catalog CLI (after a 0.4.0 index exists):

```bash
ublx roots --json
ublx query . --categories
ublx query . --category Code --json
ublx query . --path src/main.rs --zahir
ublx query . --contains src --limit 20
ublx doctor .
ublx doctor --fix .    # remove leftover tmp/wal/shm (blocked while a snapshot is writing)
```

With a running serve (`--features serve` or `ui`), point query/doctor/roots at it:

```bash
export UBLX_URL=http://127.0.0.1:8787
ublx query --contains src --json
ublx doctor --json
ublx roots --json
```

See `ublx --help`, `ublx query --help`, `ublx doctor --help`, `ublx roots --help`. With `--features serve` (or `ui`): `ublx serve --help`.

## 0.4.0 behavior

**Zahir.** Snapshot writes the path catalog first, then auto-runs ZahirScan by a built-in kind/size rule (budget: 10,000 files or 2 GiB). Manual **Enhance** still updates a file after snapshot. `enable_enhance_all`, `ask_enhance_on_new_root`, `--enhance-all`, and `--full-snapshot` are gone.

**Default excludes.** Built-in snapshot skip names live in the binary: `target`, `node_modules`, `dist`, `build`, `out`, `object`, `.venv`, `venv`, `__pycache__`, `.mypy_cache`, `.ruff_cache`, `.pytest_cache`, `.next`, `coverage`, `.env`, `.env.*`, `.git`. Keep `.github`. User `exclude` still **appends**. Defaults are not copied into `.ublx.toml` / `ublx.toml`. Implicit names also skipped: `.nefaxer`, `ublx.toml`, `.ublx.toml`, `ublx-export`.

**Force-migrate.** Pre-0.4.0 catalogs and tomls are not kept readable. The first 0.4.0 snapshot rewrites the ubli in place, resnapshots under current excludes and the Zahir rule, keeps lenses, and drops lens paths that no longer exist after excludes. Global and local `ublx.toml` / `.ublx.toml` drop `enable_enhance_all` and `ask_enhance_on_new_root`. Subtree `[[enhance_policy]]` stays; `manual` still skips auto-Zahir for that folder. `query` / `doctor` / `serve` refuse a pre-0.4.0 DB until that migrate + snapshot finish.

## Documentation

Full guides, config tables, TUI keys, and workflows live on the docs site (README here stays a 0.4.0 summary).

|                               |                                                   |
| ----------------------------- | ------------------------------------------------- |
| **[Install][ublx-gs]**        | Homebrew, Cargo, prerequisites, first run         |
| [CLI][ublx-cli]               | `ublx --help`, batch snapshot, `query` / `doctor` / `roots` |
| [Configuration][ublx-config]  | `ublx.toml`, default excludes, themes             |
| [TUI & modes][ublx-tui]       | Snapshot, Delta, Lenses, panes, keybindings       |
| [Guides][ublx-guides]         | Zahir run rule, manual Enhance, headless export   |
| [FAQ][ublx-faq]               | Common questions                                  |
| **[API (docs.rs)][ublx-api]** | Rust crate reference                              |

Not a file manager — for that, see [yazi][yazi]. UBLX targets **project trees**: one folder, one ubli, previews, diffs, and export.

## License

Dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE).

[ubik]: https://bookshop.org/p/books/ubik-philip-k-dick/1fc432e3ade32290
[nefaxer]: https://github.com/Latka-Industries/nefaxer
[zahirscan]: https://github.com/Latka-Industries/zahirscan
[yazi]: https://github.com/sxyazi/yazi
[ublx-gs]: https://ublx.dev/getting-started
[ublx-cli]: https://ublx.dev/cli
[ublx-config]: https://ublx.dev/configuration
[ublx-tui]: https://ublx.dev/tui/
[ublx-guides]: https://ublx.dev/guides/
[ublx-faq]: https://ublx.dev/guides/faq
[ublx-api]: https://docs.rs/ublx
