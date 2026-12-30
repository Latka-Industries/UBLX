//! Serve-safe viewers, KV tables, templates, and preview helpers.

pub mod kv_tables;
pub mod preview;
pub mod templates;
pub mod viewers;

pub use preview::{directory_tree_nodes, sectioned_preview_from_zahir};
pub use templates::TemplateView;

/// Tree-drawing characters for directory-style trees.
pub struct TreeChars {
    pub branch: &'static str,
    pub last_branch: &'static str,
    pub vertical: &'static str,
    pub space: &'static str,
}

impl TreeChars {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            branch: "├─ ",
            last_branch: "└─ ",
            vertical: "│  ",
            space: "   ",
        }
    }
}

impl Default for TreeChars {
    fn default() -> Self {
        Self::new()
    }
}

pub const TREE_CHARS: TreeChars = TreeChars::new();

/// Per-pane content from zahir JSON. Templates always present; metadata and writing only if keys exist.
pub struct SectionedPreview {
    pub templates: String,
    /// Structured parse of `templates` (empty if raw dump / invalid).
    pub template_views: Vec<TemplateView>,
    pub metadata: Option<String>,
    pub writing: Option<String>,
}
