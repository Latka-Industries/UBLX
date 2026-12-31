# UBLX 0.4.0 catalog spec

Locked contract for the **0.4.0 catalog** release. Implementation issues must follow this document. This file is the spec from [THI-939](https://linear.app/thicclatka/issue/THI-939/040-spec-crate-map-json-contract-install-path).

**Status of `main` at spec time:** workspace version is still `0.3.2`. Crate split, zahirscan pin, default excludes, Zahir run rule, batch snapshot, and pretty `--snapshot-only` already landed. This spec does **not** bump versions, publish crates, or implement remaining 0.4.0 work.

Parent: [THI-938](https://linear.app/thicclatka/issue/THI-938/040-catalog-queryable-ubli-workspace-crates-batch-roots).

---

## 1. Workspace crate map

One Cargo workspace. One installed binary: **`ublx`**.

| Crate | Path | Role |
| ----- | ---- | ---- |
| `ublx` | repo root | Thin binary: CLI parse, TUI/headless dispatch, optional serve/UI embed |
| `ublx-catalog` | `crates/ublx-catalog` | Path resolve, SQLite `db_ops`, catalog open/read, default excludes, Zahir run-rule constants |
| `ublx-config` | `crates/ublx-config` | TOML config, paths, options. `ublx-theme` is optional behind the `tui` feature |
| `ublx-preview` | `crates/ublx-preview` | Serve-safe viewers, KV tables, templates |
| `ublx-engine` | `crates/ublx-engine` | Snapshot pipeline, Nefaxer/Zahir runners, doctor, batch snapshot |
| `ublx-serve` | `crates/ublx-serve` | Local HTTP API (`ublx serve`) |
| `ublx-tui` | `crates/ublx-tui` | Ratatui loop, layout, terminal chrome |
| `ublx-web` | `crates/ublx-web` | Leptos WASM UI source. Not a Cargo dependency of `ublx` |
| `ublx-theme` | `crates/ublx-theme` | Named palettes and CSS tokens. Optional for non-TUI builds |

Users install **`ublx`**. The `ublx-*` crates exist so `ublx` can be published. They are not a second product install path.

**Landed:** [THI-942](https://linear.app/thicclatka/issue/THI-942) crate extract; workspace members match the table above.

---

## 2. crates.io publish rule and linked versions

Publish **`ublx` and every `ublx-*` crate, including `ublx-web`**.

Cargo dependencies of published `ublx` use **`path` + `version`**. Local builds use the path. `cargo install ublx` resolves those crates from crates.io.

**Linked versions:** `ublx` and every `ublx-*` crate share one workspace version. At the 0.4.0 cut that version is **`0.4.0`**. `ublx-catalog` leaves the independent `0.1.x` line. `ublx-web` leaves `0.1.0`.

One release bump updates every crate. Do not bump an `ublx-*` crate on its own after 0.4.0.

Internal deps pin that same version, for example:

```toml
ublx-catalog = { path = "crates/ublx-catalog", version = "0.4.0" }
```

`ublx-web` is published as the WASM UI **source** crate. `ublx` still does **not** Cargo-depend on it: `cargo install` cannot build the SPA (wasm-bindgen + Tailwind). `cargo install ublx --features ui` keeps embedding `assets/web-ui/` from the `ublx` tarball.

`ublx-web` needs crates.io metadata, license files, and docs.rs target `wasm32-unknown-unknown`. It must stay publishable (`publish` is not `false`).

Release publishes every `ublx-*` crate, then `ublx`, all at the workspace version. Publish order must put each crate on crates.io before a dependent crate is verified. First `ublx-web` publish is at 0.4.0 (trusted publishing cannot create a new crate name). Do not yank catalog `0.1.x`.

Install stays:

```bash
cargo install ublx
cargo install ublx --features serve
cargo install ublx --features ui
cargo install ublx --no-default-features --features serve
```

Homebrew / git / GitHub source builds remain valid. Homebrew builds with `--features ui`.

**Landed on `main` (still `0.3.2`):** path+version deps, linked workspace versions, `ublx` does not depend on `ublx-web`, `ui` embeds `assets/web-ui/`, `ublx-web` has crates.io metadata, licenses, and docs.rs wasm target, `release.yml` publishes `ublx-catalog` then the other already-published `ublx-*` crates, then `ublx`. zahirscan is pinned at **0.4.1** ([THI-940](https://linear.app/thicclatka/issue/THI-940)); this spec does not change that pin.

**Still open:** [THI-941](https://linear.app/thicclatka/issue/THI-941) — bump the workspace to `0.4.0`, publish catalog `0.4.0` before `ublx` `0.4.0`, first `ublx-web` publish, then trusted publishing.

---

## 3. Agent JSON contract

Field names are **snake_case** and stable. Do not rename a locked field. Adding a field is allowed. Removing or renaming a locked field requires a `schema_version` bump.

CLI JSON is UTF-8, pretty-printed (`serde_json` with `preserve_order`). Human tables stay the default; `--json` selects this contract.

`ublx query` and `ublx doctor` fail closed when the catalog is missing. `--url` / `UBLX_URL` talk to a running `ublx serve`.

Agent loop (after [THI-946](https://linear.app/thicclatka/issue/THI-946)):

```text
roots → doctor → ublx --snapshot-only DIR if stale → query
```

Do not add union search or NL filters in 0.4.0.

### 3.1 Schema version

Intended stable name: **`schema_version`** (integer).

The 0.4.0 agent contract uses **`schema_version`: `1`**.

Every agent `--json` object includes `schema_version`. A bare JSON array cannot carry that field, so 0.4.0 wraps current array payloads (see 3.2). Current `main` does **not** emit `schema_version` yet.

### 3.2 `query --json`

Shared list/detail row type: `ublx_catalog::read::EntryRow`.

**Locked names that exist on `main`:**

| Field | Type | When present |
| ----- | ---- | ------------ |
| `path` | string | always |
| `category` | string | always |
| `size` | unsigned integer (bytes) | always |
| `has_zahir` | bool | always on list and detail rows |
| `mtime_ns` | integer or omitted | detail (`--path`); omitted on list rows |
| `zahir` | object or omitted | `--path --zahir` when Zahir JSON exists; omitted on list rows |

Windowed list (`--limit`) object:

| Field | Type |
| ----- | ---- |
| `total` | unsigned integer (matching rows before limit/offset) |
| `offset` | unsigned integer |
| `limit` | unsigned integer |
| `entries` | array of entry rows |

Delta row:

| Field | Type |
| ----- | ---- |
| `created_ns` | integer |
| `path` | string |
| `delta_type` | string (`added`, `mod`, or `removed`) |

String lists (`--categories`, `--lenses`) are arrays of strings on `main`.

**Current `main` emit shapes (no `schema_version`):**

| Command | JSON |
| ------- | ---- |
| `query DIR --json` | array of entry rows |
| `query DIR --limit N --json` | `{ total, offset, limit, entries }` |
| `query DIR --path P --json` | one entry row |
| `query DIR --categories --json` / `--lenses --json` | array of strings |
| `query DIR --delta --json` | array of delta rows |

**0.4.0 target (THI-946 implements; this spec does not):** wrap or extend every `query --json` payload so it is an object with `schema_version`. Keep the locked field names above.

Intended 0.4.0 shapes:

```json
{
  "schema_version": 1,
  "last_snapshot_ns": 0,
  "tree_newer_than_db": false,
  "entries": [{ "path": "src/main.rs", "category": "Code", "size": 123, "has_zahir": true }]
}
```

```json
{
  "schema_version": 1,
  "last_snapshot_ns": 0,
  "tree_newer_than_db": false,
  "total": 1,
  "offset": 0,
  "limit": 20,
  "entries": [{ "path": "src/main.rs", "category": "Code", "size": 123, "has_zahir": true }]
}
```

```json
{
  "schema_version": 1,
  "last_snapshot_ns": 0,
  "tree_newer_than_db": false,
  "path": "src/main.rs",
  "category": "Code",
  "size": 123,
  "mtime_ns": 0,
  "has_zahir": true
}
```

```json
{ "schema_version": 1, "categories": ["Code", "Text"] }
```

```json
{ "schema_version": 1, "lenses": ["docs"] }
```

```json
{
  "schema_version": 1,
  "delta": [{ "created_ns": 0, "path": "src/main.rs", "delta_type": "mod" }]
}
```

List rows already include `has_zahir`. THI-946 must keep that name.

Local `query --json` and remote `query --url --json` must emit the same agent contract after THI-946. Serve `GET /entries` may keep current SPA shapes until the web client is updated; the agent contract is the CLI.

### 3.3 `doctor --json`

Report type: `ublx_engine::doctor::DoctorReport`. `GET /doctor` returns the same object as `ublx doctor --json` for the current serve root (no `--fix` over HTTP).

**Locked names that exist on `main`:**

| Field | Type | Notes |
| ----- | ---- | ----- |
| `dir` | string | indexed directory |
| `db_path` | string | catalog DB path |
| `read_path` | string or omitted | path actually opened |
| `artifacts` | array | see below |
| `journal_mode` | string or omitted | |
| `stats` | object or omitted | see below |
| `removed` | array of strings or omitted | present after `--fix` |
| `checks` | array | `{ name, status, detail }` |
| `summary` | string | `pass`, `warn`, or `fail` |

Artifact object: `kind`, `path`, `exists`, optional `size_bytes`. `kind` values: `db`, `tmp`, `wal`, `shm`, `tmp_wal`, `tmp_shm`.

Stats object: `snapshot_rows`, `distinct_categories`, `delta_rows`, `lenses`, `lens_paths`, `path_rows`, `null_hashes`, `empty_categories`, `settings_row`.

Check `status` uses the same lowercase strings as `summary`. Check `name` values in use: `snapshot_lock`, `open`, `db_file`, `tmp_artifact`, `wal_shm`, `journal_mode`, `stats`, `settings`, `null_hashes`, `zahir`, `empty_categories`, `integrity`, `schema`, `fix`.

The `zahir` check reports running or partial until the auto-Zahir queue drains or the budget is spent (`warn`). Complete or missing sidecar is `pass`.

**0.4.0 target (THI-946):** keep every locked name. Add:

| Field | Type | Meaning |
| ----- | ---- | ------- |
| `schema_version` | integer | `1` for this contract |
| `last_snapshot_ns` | integer or `null` | latest snapshot time in nanoseconds; same source as TUI/web **Last Snapshot** (`delta_log.created_ns` max). Name already used by the web `CatalogFlags` type |
| `tree_newer_than_db` | bool | `true` when the tree looks newer than the catalog DB |

`ublx doctor --json` on `main` is already an object; THI-946 adds the three fields above without renaming existing ones.

### 3.4 `roots`

There is **no** `ublx roots` subcommand on `main`. Serve `GET /roots` is the current HTTP listing.

**Locked names that exist on `GET /roots`:**

| Field | Type |
| ----- | ---- |
| `path` | string (indexed project root) |
| `current` | bool (this serve process’s live catalog) |

Current `GET /roots` body: a JSON **array** of those objects. The web client deserializes that array and ignores unknown fields.

**0.4.0 target (THI-946):**

CLI:

```text
ublx roots --json
```

Intended CLI object:

```json
{
  "schema_version": 1,
  "roots": [
    {
      "path": "/path/to/project",
      "last_snapshot_ns": 0,
      "snapshot_rows": 0,
      "has_zahir": false
    }
  ]
}
```

Intended stable names for discovery fields that do not exist yet:

| Field | Type | Meaning |
| ----- | ---- | ------- |
| `path` | string | already on `GET /roots` |
| `last_snapshot_ns` | integer or `null` | last snapshot time |
| `snapshot_rows` | integer | catalog row count; name already used in doctor `stats` |
| `has_zahir` | bool | whether Zahir is present on that catalog; name already used on query list rows |
| `current` | bool | keep on `GET /roots`; optional on CLI `roots` |

`GET /roots` remains the HTTP equivalent. THI-946 must add `last_snapshot_ns`, `snapshot_rows`, and `has_zahir` on each row and keep `path` and `current`. Prefer keeping `GET /roots` as an array so the current SPA client stays valid. If THI-946 wraps `GET /roots`, that same PR must update `ublx-web`.

---

## 4. Batch CLI

Headless only. One folder → one catalog (`.ublx` under the user `ubli` cache). Nested catalogs stay distinct.

**Explicit dirs:**

```bash
ublx --snapshot-only DIR [DIR…]
```

Each `DIR` is snapshotted as its own catalog. A later overlapping nested `DIR` refreshes that nested catalog; it does not merge rows into the parent.

**`--children`:**

```bash
ublx --snapshot-only --children DIR
```

Snapshots each **immediate** subdirectory of `DIR` as its own catalog. Does not snapshot `DIR` itself. Skip hidden names (leading `.`) and built-in snapshot artifact / default-exclude names. Do not require a project marker such as `.git`. Grandchildren are not separate roots.

Fail closed:

- `--children` requires `--snapshot-only`
- `--children` cannot be combined with extra `DIR` arguments
- multiple `DIR` arguments require `--snapshot-only`
- `--export` applies to one catalog

A failed root does not stop the rest of the batch. The process exits non-zero if any root failed.

**Landed:** [THI-945](https://linear.app/thicclatka/issue/THI-945).

---

## 5. Default excludes

Built-in snapshot skip names and globs live in the binary (`DEFAULT_SNAPSHOT_EXCLUDE`). Nefaxer matches each pattern against path segments, so `target` drops that directory and everything under it, `.git` drops the whole git tree, and `.github` is a different segment and stays indexable. `.env.*` is a Nefaxer glob (`*` / `?`).

Locked default list:

| Kind | Patterns |
| ---- | -------- |
| Artifacts | `target`, `node_modules`, `dist`, `build`, `out`, `object`, `.venv`, `venv`, `__pycache__`, `.mypy_cache`, `.ruff_cache`, `.pytest_cache`, `.next`, `coverage` |
| Likely secrets | `.env`, `.env.*` |
| VCS | `.git` |

Keep `.github`. User `exclude` still **appends**. Defaults are not copied into `.ublx.toml` / `ublx.toml`.

Implicit names also excluded: `.nefaxer`, `ublx.toml`, `.ublx.toml`, `ublx-export`.

**Landed:** [THI-944](https://linear.app/thicclatka/issue/THI-944).

---

## 6. Built-in Zahir run rule

Snapshot writes the path catalog first and makes it readable immediately. Auto-Zahir continues and patches rows.

Keep existing skips: empty files; ordinary directories. Zarr store roots are the directory exception.

Always auto-run when non-empty: Image, Video, Audio, Csv, Json, Parquet, ArrowIpc, Avro, Orc, Sqlite, Npy, Npz, Hdf5, NetCdf, Mtx, Mat, Zarr, Tetration, Pickle, Pdf, Docx, Xlsx, Pptx, Epub, Html, Onnx, Gguf, Tflite, Safetensors, Zip, Archive, Toml, Yaml, Xml, Ini.

Auto-run when size ≥ 4 KiB: Code, Text, Markdown, Log.

Never auto-run: Unknown.

Budget: **10,000** auto-Zahir files or **2 GiB** of those file sizes, whichever first. Hitting the budget stops new auto-Zahir, finishes in-flight work, and leaves remaining eligible files path-only. Snapshot still succeeds.

Later snapshot keeps existing Zahir JSON, does not recharge budget for unchanged enriched files, and spends remaining budget on files that still need Zahir.

Priority for the 10k: stale or missing Zahir that match the table; then SQLite, Parquet, CSV, JSON, arrays, models; then documents and settings; then media; then Code/Text/Markdown/Log. Within a tier, smaller files first.

Manual Enhance still works, including while background Zahir is running.

`doctor` reports Zahir running or partial until the queue drains or the budget is spent.

Not a live tree watcher. Live watch stays out of 0.4.0.

Subtree `[[enhance_policy]]` may still skip auto-Zahir for a prefix (`manual`); it does not replace the built-in kind/size table.

**Landed:** [THI-943](https://linear.app/thicclatka/issue/THI-943) kind/size table, budget, priority, catalog-first write, doctor `zahir` check, keep prior Zahir JSON for unchanged files.

**Note:** current `--snapshot-only` waits for the selected auto-Zahir queue before the command returns. The catalog file is committed before that queue runs, so another process can read path rows while Zahir patches. TUI snapshot already runs on a worker thread.

---

## 7. Pre-0.4.0 force-migrate

Pre-0.4.0 catalogs and configs are not kept readable. First 0.4.0 open **force-migrates**. There is no old-format reader and no compatibility reader for old snapshot rows.

DB:

- Detect pre-0.4.0 / missing catalog version
- Rewrite the ubli in place to 0.4.0
- Resnapshot under new excludes + Zahir run rule
- Keep lenses; drop lens paths that no longer exist after excludes
- `query` / `doctor` / `serve` refuse a pre-0.4.0 DB until migration + snapshot finish

TOML — rewrite global and local `ublx.toml` / `.ublx.toml`:

- Drop `enable_enhance_all` and `ask_enhance_on_new_root`; the built-in Zahir run rule replaces those global Enhance-as-setting keys
- Keep subtree `[[enhance_policy]]`; `manual` still skips auto-Zahir for that prefix
- Keep theme, layout, hash, hidden files, user `exclude`, and other still-valid keys
- Do **not** copy built-in excludes into the file

Old binaries will not be supported after 0.4.0.

**Still open:** [THI-948](https://linear.app/thicclatka/issue/THI-948). A parallel migrate PR may land separately; this spec only locks the contract.

---

## 8. Out of scope for 0.4.0

- Browse / GPUI
- Union search
- Zahir extractor rewrite
- Unpublishing crates.io `ublx` crates
- Independent crate version lines
- Making `ublx` Cargo-depend on `ublx-web`
- Live tree watcher
- NL filters
- This spec PR: no THI-946 CLI, no THI-948 migrate, no THI-947 docs sweep, no THI-941 version bump or publish

---

## 9. Implementation map

| Issue | Work | Status on `main` at spec time |
| ----- | ---- | ----------------------------- |
| [THI-939](https://linear.app/thicclatka/issue/THI-939) | This spec | this document |
| [THI-940](https://linear.app/thicclatka/issue/THI-940) | Pin zahirscan 0.4.1 | landed |
| [THI-941](https://linear.app/thicclatka/issue/THI-941) | Keep catalog published; 0.4.0 bump + `ublx-web` first publish | packaging landed at `0.3.2`; 0.4.0 cut still open |
| [THI-942](https://linear.app/thicclatka/issue/THI-942) | Extract `ublx-*` crates | landed |
| [THI-943](https://linear.app/thicclatka/issue/THI-943) | Built-in Zahir run rule | landed |
| [THI-944](https://linear.app/thicclatka/issue/THI-944) | Default excludes | landed |
| [THI-945](https://linear.app/thicclatka/issue/THI-945) | Batch `--snapshot-only` / `--children` | landed |
| [THI-946](https://linear.app/thicclatka/issue/THI-946) | `roots`, freshness, `schema_version` | open — implement the names in §3 |
| [THI-947](https://linear.app/thicclatka/issue/THI-947) | README / CLI / config / FAQ / ublx-docs | open |
| [THI-948](https://linear.app/thicclatka/issue/THI-948) | Force-migrate pre-0.4.0 DBs and tomls | open |

Pretty default `--snapshot-only` progress is landed and is not a separate lock item.

Docs updates for users belong in THI-947. This spec is the contract those docs should match.
