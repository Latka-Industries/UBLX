# ublx-preview

Serve-safe file viewers, key/value tables, templates, and preview helpers for [UBLX](https://github.com/Latka-Industries/UBLX).

This crate exists so `ublx` and the other `ublx-*` crates can be published. It is not a public API. Its version matches `ublx`. Most users should install **`ublx`**, not this crate directly.

HTTP `ublx serve` uses this crate without linking ratatui. TUI chrome stays in `ublx-tui`.

## License

Dual-licensed under MIT or Apache-2.0 (same as UBLX).
