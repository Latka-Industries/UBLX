//! Key/value table parsing for Metadata / Writing JSON (from zahirscan).

pub mod column_metadata;
pub mod consts;
pub mod export;
pub mod format;
pub mod parse_ctx;
pub mod schema;
pub mod sections;
pub mod tabular;
pub mod walk;
pub mod xlsx;

pub use export::{SectionView, TreeNodeView, parse_json_to_views, tree_node_to_view};
pub use parse_ctx::KvParseCtx;
pub use schema::tree_roots_to_lines;
pub use sections::*;
pub use walk::WalkKeyVars;
