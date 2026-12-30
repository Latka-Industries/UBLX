//! Nefax / Zahir option aliases and pre-index tuning used by [`crate::UblxOpts`].

use std::path::Path;

use nefaxer::tuning_for_path;

use crate::{UblxSettings, parse_drive_type};

pub type NefaxOpts = nefaxer::NefaxOpts;
pub type NefaxDriveType = nefaxer::disk_detect::DriveType;
pub type ZahirOutputMode = zahirscan::OutputMode;
pub type ZahirRC = zahirscan::RuntimeConfig;

fn nefax_opts_with_tuning(
    exclude: &[String],
    num_threads: usize,
    drive_type: NefaxDriveType,
    use_parallel_walk: bool,
) -> NefaxOpts {
    let mut opts = NefaxOpts {
        num_threads: Some(num_threads),
        drive_type: Some(drive_type),
        use_parallel_walk: Some(use_parallel_walk),
        ..NefaxOpts::default()
    };
    opts.exclude.extend(exclude.iter().map(ToString::to_string));
    opts
}

/// Build `NefaxOpts` for indexing `dir` with `exclude`. When `cached_settings` is `Some`, use those values and skip disk check; otherwise call [`tuning_for_path`](nefaxer::tuning_for_path).
#[must_use]
pub fn pre_opts_for_nefaxer(
    dir_to_ublx: &Path,
    exclude: &[String],
    cached_settings: Option<&UblxSettings>,
) -> NefaxOpts {
    let (num_threads, drive_type, use_parallel_walk) = match cached_settings {
        Some(s) => (
            s.num_threads,
            parse_drive_type(&s.drive_type),
            s.parallel_walk,
        ),
        None => tuning_for_path(dir_to_ublx, None),
    };
    nefax_opts_with_tuning(exclude, num_threads, drive_type, use_parallel_walk)
}
