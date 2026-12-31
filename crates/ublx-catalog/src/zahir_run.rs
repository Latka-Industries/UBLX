//! Built-in Zahir run rule for snapshot auto-enrichment (THI-943).
//!
//! Snapshot writes the path catalog first. Auto-Zahir then selects files by kind/size,
//! priority, and a locked budget, and patches snapshot rows as results arrive.

use crate::zahir::ZahirFT;

/// Code / Text / Markdown / Log auto-run only at or above this size.
pub const AUTO_ZAHIR_TEXT_MIN_BYTES: u64 = 4 * 1024;

/// Auto-Zahir stops starting new files after this many files.
pub const AUTO_ZAHIR_BUDGET_FILES: usize = 10_000;

/// Auto-Zahir stops starting new files after this many bytes of selected file sizes.
pub const AUTO_ZAHIR_BUDGET_BYTES: u64 = 2 * 1024 * 1024 * 1024;

/// Kind/size eligibility for auto-Zahir (does not apply empty/directory skips).
#[must_use]
pub fn kind_size_auto_zahir(file_type: ZahirFT, size: u64) -> bool {
    match file_type {
        ZahirFT::Unknown => false,
        ZahirFT::Code | ZahirFT::Text | ZahirFT::Markdown | ZahirFT::Log => {
            size >= AUTO_ZAHIR_TEXT_MIN_BYTES
        }
        ZahirFT::Image
        | ZahirFT::Video
        | ZahirFT::Audio
        | ZahirFT::Csv
        | ZahirFT::Json
        | ZahirFT::Parquet
        | ZahirFT::ArrowIpc
        | ZahirFT::Avro
        | ZahirFT::Orc
        | ZahirFT::Sqlite
        | ZahirFT::Npy
        | ZahirFT::Npz
        | ZahirFT::Hdf5
        | ZahirFT::NetCdf
        | ZahirFT::Mtx
        | ZahirFT::Mat
        | ZahirFT::Zarr
        | ZahirFT::Tetration
        | ZahirFT::Pickle
        | ZahirFT::Pdf
        | ZahirFT::Docx
        | ZahirFT::Xlsx
        | ZahirFT::Pptx
        | ZahirFT::Epub
        | ZahirFT::Html
        | ZahirFT::Onnx
        | ZahirFT::Gguf
        | ZahirFT::Tflite
        | ZahirFT::Safetensors
        | ZahirFT::Zip
        | ZahirFT::Archive
        | ZahirFT::Toml
        | ZahirFT::Yaml
        | ZahirFT::Xml
        | ZahirFT::Ini => size > 0,
    }
}

/// Lower is higher priority. Eligible files already match the kind/size table.
///
/// 0: SQLite, Parquet, CSV, JSON, arrays, models (and other structured tabular types)
/// 1: documents and settings (plus Zip/Archive)
/// 2: media
/// 3: Code / Text / Markdown / Log
#[must_use]
pub fn auto_zahir_priority_tier(file_type: ZahirFT) -> u8 {
    match file_type {
        ZahirFT::Sqlite
        | ZahirFT::Parquet
        | ZahirFT::Csv
        | ZahirFT::Json
        | ZahirFT::ArrowIpc
        | ZahirFT::Avro
        | ZahirFT::Orc
        | ZahirFT::Npy
        | ZahirFT::Npz
        | ZahirFT::Hdf5
        | ZahirFT::NetCdf
        | ZahirFT::Mtx
        | ZahirFT::Mat
        | ZahirFT::Zarr
        | ZahirFT::Tetration
        | ZahirFT::Pickle
        | ZahirFT::Onnx
        | ZahirFT::Gguf
        | ZahirFT::Tflite
        | ZahirFT::Safetensors => 0,
        ZahirFT::Pdf
        | ZahirFT::Docx
        | ZahirFT::Xlsx
        | ZahirFT::Pptx
        | ZahirFT::Epub
        | ZahirFT::Html
        | ZahirFT::Toml
        | ZahirFT::Yaml
        | ZahirFT::Xml
        | ZahirFT::Ini
        | ZahirFT::Zip
        | ZahirFT::Archive => 1,
        ZahirFT::Image | ZahirFT::Video | ZahirFT::Audio => 2,
        ZahirFT::Code | ZahirFT::Text | ZahirFT::Markdown | ZahirFT::Log => 3,
        ZahirFT::Unknown => 4,
    }
}

/// One file that still needs auto-Zahir.
#[derive(Clone, Debug)]
pub struct AutoZahirCandidate {
    pub rel_path: String,
    pub size: u64,
    pub file_type: ZahirFT,
}

/// Result of applying priority + the locked budget.
#[derive(Clone, Debug, Default)]
pub struct AutoZahirSelection {
    /// Relative paths in run order.
    pub rel_paths: Vec<String>,
    /// True when some eligible files were left path-only because the budget was spent.
    pub budget_hit: bool,
    pub selected_bytes: u64,
}

/// Sort by priority tier then smaller files first, then spend the 10k / 2 GiB budget.
#[must_use]
pub fn select_auto_zahir(mut candidates: Vec<AutoZahirCandidate>) -> AutoZahirSelection {
    candidates.sort_by(|a, b| {
        auto_zahir_priority_tier(a.file_type)
            .cmp(&auto_zahir_priority_tier(b.file_type))
            .then(a.size.cmp(&b.size))
            .then(a.rel_path.cmp(&b.rel_path))
    });

    let mut rel_paths = Vec::new();
    let mut selected_bytes = 0u64;
    let mut budget_hit = false;
    for c in candidates {
        if rel_paths.len() >= AUTO_ZAHIR_BUDGET_FILES {
            budget_hit = true;
            break;
        }
        let next_bytes = selected_bytes.saturating_add(c.size);
        if next_bytes > AUTO_ZAHIR_BUDGET_BYTES {
            budget_hit = true;
            break;
        }
        selected_bytes = next_bytes;
        rel_paths.push(c.rel_path);
    }
    AutoZahirSelection {
        rel_paths,
        budget_hit,
        selected_bytes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_never_auto_runs() {
        assert!(!kind_size_auto_zahir(ZahirFT::Unknown, 10_000));
    }

    #[test]
    fn text_requires_4kib() {
        assert!(!kind_size_auto_zahir(ZahirFT::Text, 4095));
        assert!(kind_size_auto_zahir(ZahirFT::Text, 4096));
        assert!(kind_size_auto_zahir(ZahirFT::Code, 4096));
        assert!(!kind_size_auto_zahir(ZahirFT::Markdown, 100));
        assert!(!kind_size_auto_zahir(ZahirFT::Log, 0));
    }

    #[test]
    fn structured_types_run_when_non_empty() {
        assert!(kind_size_auto_zahir(ZahirFT::Sqlite, 1));
        assert!(kind_size_auto_zahir(ZahirFT::Json, 1));
        assert!(kind_size_auto_zahir(ZahirFT::Image, 1));
        assert!(!kind_size_auto_zahir(ZahirFT::Pdf, 0));
    }

    #[test]
    fn priority_then_smaller_first() {
        let selected = select_auto_zahir(vec![
            AutoZahirCandidate {
                rel_path: "big.rs".into(),
                size: 8000,
                file_type: ZahirFT::Code,
            },
            AutoZahirCandidate {
                rel_path: "photo.jpg".into(),
                size: 100,
                file_type: ZahirFT::Image,
            },
            AutoZahirCandidate {
                rel_path: "notes.md".into(),
                size: 5000,
                file_type: ZahirFT::Markdown,
            },
            AutoZahirCandidate {
                rel_path: "data.sqlite".into(),
                size: 50,
                file_type: ZahirFT::Sqlite,
            },
            AutoZahirCandidate {
                rel_path: "doc.pdf".into(),
                size: 20,
                file_type: ZahirFT::Pdf,
            },
        ]);
        assert_eq!(
            selected.rel_paths,
            vec!["data.sqlite", "doc.pdf", "photo.jpg", "notes.md", "big.rs"]
        );
        assert!(!selected.budget_hit);
    }

    #[test]
    fn budget_stops_at_file_count() {
        let candidates = (0..AUTO_ZAHIR_BUDGET_FILES + 3)
            .map(|i| AutoZahirCandidate {
                rel_path: format!("f{i}.json"),
                size: 10,
                file_type: ZahirFT::Json,
            })
            .collect();
        let selected = select_auto_zahir(candidates);
        assert_eq!(selected.rel_paths.len(), AUTO_ZAHIR_BUDGET_FILES);
        assert!(selected.budget_hit);
    }
}
