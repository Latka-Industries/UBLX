# CLI (`src/cli`)

Headless catalog subcommands — no ratatui / TUI deps.

| Module           | Role                                                                             |
| ---------------- | -------------------------------------------------------------------------------- |
| **catalog**      | Resolve DIR → `.ublx` path; open read connection; snapshot-in-progress heuristic. Lives in `ublx-catalog` (`open`), re-exported here |
| **catalog_read** | Shared list/detail/delta/lens queries (query + serve). Lives in `ublx-catalog` (`read`), re-exported here |
| **output**       | Shared JSON / string-list emit                                                   |
| **remote**       | HTTP client for `--url` / `UBLX_URL` (query + doctor → serve)                    |
| **query**        | `ublx query` — list / filter / detail / delta / lenses (THI-153)                 |
| **doctor**       | `ublx doctor` — PASS/WARN/FAIL report, `--fix`, snapshot lock (THI-154)          |
| **roots**        | `ublx roots` — indexed roots with last snapshot, row count, and `has_zahir` (THI-946) |
| **serve**        | `ublx serve` — local HTTP API via panza (THI-156); Cargo feature `serve` (opt-in; `ui` implies it) |

Clap definitions live in `src/cli_parser.rs` (`Commands`, `QueryCli`, `DoctorCli`, `RootsCli`, `ServeCli`). `main` dispatches via `cli::run` when a subcommand is present; otherwise the existing TUI / `-s`/`-x` path runs. Build with `--features serve` (or `ui`) to include the serve subcommand.

Headless batch snapshot (no TUI): `ublx --snapshot-only DIR [DIR…]` or `ublx --snapshot-only --children DIR`. One folder → one ubli. `--children` snapshots each **immediate** subdirectory, skips hidden and default-exclude names, and does not snapshot `DIR` itself. Multiple `DIR`s or `--children` without `--snapshot-only` fail closed. `--export` applies to one catalog. A failed root does not stop the rest of the batch; the process exits non-zero if any root failed.

## Agent JSON (`schema_version` 1)

CLI `--json` is pretty-printed UTF-8. Every agent object includes **`schema_version`: `1`**. Adding a field is allowed; renaming or removing a locked field needs a version bump.

Agent loop: `roots` → `doctor` → `ublx --snapshot-only DIR` if `tree_newer_than_db` or the snapshot is stale → `query --json`. `query` and `doctor` fail closed when the catalog is missing or still pre-0.4.0.

| Command | JSON |
| ------- | ---- |
| `query DIR --json` | `{ schema_version, last_snapshot_ns, tree_newer_than_db, entries }` |
| `query DIR --limit N --json` | same plus `total`, `offset`, `limit` |
| `query DIR --path P --json` | one entry object with freshness fields |
| `query DIR --categories --json` / `--lenses --json` | `{ schema_version, categories }` / `{ schema_version, lenses }` |
| `query DIR --delta --json` | `{ schema_version, delta }` |
| `doctor DIR --json` | doctor report plus `schema_version`, `last_snapshot_ns`, `tree_newer_than_db` |
| `roots --json` | `{ schema_version, roots: [{ path, last_snapshot_ns, snapshot_rows, has_zahir }] }` |

List rows keep `path`, `category`, `size`, `has_zahir`. Detail rows may add `mtime_ns` and, with `--zahir`, nested `zahir`. Local `query --json` wraps the agent contract. Serve `GET /entries` and `GET /roots` keep SPA shapes (bare arrays). `GET /doctor` matches `ublx doctor --json`.

## Remote client (v0.1.14+)

`ublx query`, `ublx doctor`, and `ublx roots` accept `--url <base>` (or env `UBLX_URL`). When set, `DIR` is ignored and the CLI talks to a running `ublx serve` over HTTP. CLI `--json` still emits the agent contract (`schema_version`).

```bash
export UBLX_URL=http://127.0.0.1:8787
ublx query --contains src --json
ublx query --path README.md --zahir
ublx query --delta --delta-type mod
ublx doctor --json
ublx roots --json
# --fix / --force are local-only with doctor
```

## `ublx serve` (v0.1.13+; feature `serve` / `ui`)

Requires a build with `--features serve` or `--features ui` (Homebrew uses `ui`).

```bash
cargo run -p ublx --features serve -- serve . --port 8787
# or: cargo install ublx --features serve
ublx serve . --port 8787
# Fresh directory (no `.ublx` yet): serve binds immediately and snapshots in the background
# (same idea as TUI first-run). Opt out with `--no-auto-snapshot` (fail-fast for agents).
ublx serve . --open
ublx serve . --no-auto-snapshot   # error if catalog missing
curl -s http://127.0.0.1:8787/health
curl -s http://127.0.0.1:8787/roots
curl -s http://127.0.0.1:8787/roots/current
curl -s -X PUT http://127.0.0.1:8787/roots/current \
  -H 'content-type: application/json' \
  -d '{"dir":"/path/to/other/indexed/project"}'
curl -s http://127.0.0.1:8787/doctor
curl -s -X POST http://127.0.0.1:8787/snapshot
curl -s http://127.0.0.1:8787/snapshot   # poll until state != running
curl -s http://127.0.0.1:8787/categories
curl -s 'http://127.0.0.1:8787/entries?category=Code&contains=src'
curl -s 'http://127.0.0.1:8787/entries?limit=200&offset=0'
curl -s 'http://127.0.0.1:8787/entries/README.md?zahir=1'
curl -s 'http://127.0.0.1:8787/delta?type=mod'
curl -s http://127.0.0.1:8787/duplicates
curl -s http://127.0.0.1:8787/lenses
curl -s http://127.0.0.1:8787/settings/local
curl -s -X PATCH http://127.0.0.1:8787/settings/local \
  -H 'content-type: application/json' \
  -d '{"show_hidden_files":true}'
```

Notes:

- Cold start (THI-172 / v0.2.2): missing catalog → in-memory placeholder + auto `POST`-equivalent snapshot unless `--no-auto-snapshot`; serve also writes `recents/{hash}.txt` (same as TUI session open) so the project switcher lists the root after the DB lands
- `GET /roots` — indexed projects (same source as TUI switch). Rows keep `path` and `current` and add `last_snapshot_ns`, `snapshot_rows`, `has_zahir`. Body stays a JSON **array**. `PUT /roots/current` swaps the live catalog (blocked with 409 while a snapshot is `running`)
- `GET /doctor` — same diagnose report as `ublx doctor --json` for the current root (no `--fix` over HTTP), including `schema_version`, `last_snapshot_ns`, `tree_newer_than_db`
- `POST /snapshot` — **202** + background job (TUI pipeline). No `enhance_all` body. Auto-Zahir follows the built-in run rule. `GET /snapshot` for `idle|running|done|failed`; catalog connection is reopened after rename
- Pre-0.4.0 catalogs: query / doctor / serve refuse the DB until `ublx` or `ublx --snapshot-only` force-migrates and resnapshots
- `GET /categories` — exact category strings for `?category=` (case-sensitive, e.g. `Code` not `code`)
- `GET /entries` — list rows `{ path, category, size, has_zahir }` (no nested zahir). Filters: `category`, `min_size`, `max_size`, `contains` (path substring). **Window (THI-205):** `limit` + optional `offset` → `{ total, offset, limit, entries }` (SQL `LIMIT`/`OFFSET`, `limit` clamped to 1..=10000). Omit `limit` → legacy bare JSON array (full filtered set; current SPA client). CLI `query --json` wraps this as the agent contract.
- `GET /delta?type=` — wire values `added` | `mod` | `removed` (`modified` accepted as alias for `mod`)
- `GET /duplicates` — `{ mode: "hash"|"name_size", groups: [{ id, label, paths }] }` (read-only; no on-demand blake3 fill)
- `GET /entries/{*path}?zahir=1` — entry detail; when zahir is set, also `metadata_tables` / `writing_tables` (host-parsed KV / column-stat sections; honors effective `typed_column_tables`)
- `GET /content/{*path}` — disk file body for Viewer (`file_content_for_viewer`); `?format=text|html|raw|cover` (default: HTML for Markdown, syntect cats, CSV/delimited paths, Text, Image/`*.svg`, PDF, Video, and Audio/Epub cover preview). Optional `?theme=<Palette name>` overrides the syntect pack for HTML code highlight (theme-picker live preview); omitted → effective settings theme. `raw` returns browser-friendly image bytes (pass-through for PNG/JPEG/GIF/WebP/SVG; TIFF/BMP/oversize → PNG preview; **PDF** page via Poppler/MuPDF — optional `?page=N`, default 1; **Video** mid-frame via ffmpeg). HTML/JSON for PDF also includes `page` / `page_count` (from `pdfinfo`) so the web Viewer can Shift+J/K (and Shift+B/E) through pages like the TUI. Missing tools return 400 with the same honesty strings as the TUI. `cover` returns embedded art bytes (Audio / Epub). Path must stay under the current root.
- `GET /settings/{scope}` — `scope` is `global`|`local`; returns path, exists, live `toml` text, bools, layout, theme list, `bg_opacity`, `typed_column_tables` (`none`|`abbrev`|`full`), and `css` (effective palette → HSL tokens)
- `PATCH /settings/{scope}` — structured JSON fields only (no raw TOML body); response is the refreshed view (includes updated `css` / `typed_column_tables`)

Hard nefax failures in the orchestrator can still process-exit (same as TUI on-demand snapshot). Prefer panza’s `GET /health` for liveness only.

Bind/health/static shell comes from [panza](https://crates.io/crates/panza) (`--host` / `--port` / `--open`). Feature `serve` enables the subcommand (`StaticMount::None` by default). With `--features ui` (implies `serve`), assets are **`StaticMount::Embedded`** (rust-embed of `assets/web-ui/`); set `UBLX_WEB_DIST` for a Dir mount during the `mise run web` loop.

## Embedded web UI (v0.2.0 / THI-157)

Opt-in Cargo feature **`ui`**: Leptos CSR + **leptos-shadcn-ui**, same-origin against the JSON API above. Default builds stay API-only.

Design / packaging: [`docs/WEB_UI.md`](../../docs/WEB_UI.md).
