//! Sidecar status for auto-Zahir after the path catalog is committed.
//!
//! Stored next to the `.ublx` DB so `doctor` can report running / partial without a schema change.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::paths::UblxPaths;

/// Auto-Zahir queue state for one indexed root.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ZahirQueueState {
    #[default]
    Complete,
    Running,
    Partial,
}

/// On-disk Zahir queue snapshot.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZahirQueueStatus {
    pub state: ZahirQueueState,
    #[serde(default)]
    pub queued: usize,
    #[serde(default)]
    pub done: usize,
    #[serde(default)]
    pub budget_hit: bool,
}

/// Sidecar path next to the catalog DB: `{stem}.ublx.zahir.json`.
#[must_use]
pub fn zahir_status_path_for_db(db_path: &Path) -> PathBuf {
    let mut name = db_path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "catalog.ublx".to_string());
    name.push_str(".zahir.json");
    db_path.with_file_name(name)
}

#[must_use]
pub fn zahir_status_path(paths: &UblxPaths) -> PathBuf {
    zahir_status_path_for_db(&paths.db())
}

/// Write the sidecar. Failures are ignored by callers that treat status as best-effort.
///
/// # Errors
///
/// Returns I/O or JSON errors.
pub fn write_zahir_status(path: &Path, status: &ZahirQueueStatus) -> Result<(), anyhow::Error> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let body = serde_json::to_vec_pretty(status)?;
    fs::write(path, body)?;
    Ok(())
}

/// Load sidecar status. Missing or invalid files yield `None`.
#[must_use]
pub fn load_zahir_status(path: &Path) -> Option<ZahirQueueStatus> {
    let bytes = fs::read(path).ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// Remove the sidecar after a successful drain (optional; complete status may stay).
pub fn clear_zahir_status(path: &Path) {
    let _ = fs::remove_file(path);
}
