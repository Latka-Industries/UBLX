//! **Settings** overlay helpers. Shared bool/typed-column rows live in `ublx-config`.

pub use ublx_config::settings::*;

pub mod bool_rows {
    pub use ublx_config::settings::{
        SettingsBoolKey, bool_key, bool_row_count, bool_row_label, local_bool_is_explicit,
        overlay_bool, write_bool,
    };
}
pub mod typed_column_tables_row {
    pub use ublx_config::settings::{
        TYPED_COLUMN_TABLES_VARIANTS, cycle_typed_column_tables,
        local_typed_column_tables_is_explicit, overlay_typed_column_tables,
        typed_column_tables_button_label, typed_column_tables_row_index,
        typed_column_tables_toml_value, write_typed_column_tables,
    };
}

mod command_mode_leader_row;
mod context;
mod layout_edit;
mod sync;
mod tab;

pub use command_mode_leader_row::*;
pub use context::*;
pub use layout_edit::*;
pub use sync::*;
pub use tab::*;

#[cfg(test)]
mod tests;
