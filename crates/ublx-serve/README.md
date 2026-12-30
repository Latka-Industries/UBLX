# ublx-serve

Local HTTP API (`ublx serve`) for [UBLX](https://github.com/Latka-Industries/UBLX).

This crate exists so `ublx` and the other `ublx-*` crates can be published. It is not a public API. Its version matches `ublx`. Most users should install **`ublx`**, not this crate directly.

The published `ublx` binary enables this crate only with `--features serve` or `--features ui`. Preview calls go through `ublx-preview` and do not depend on the TUI.

## License

Dual-licensed under MIT or Apache-2.0 (same as UBLX).
