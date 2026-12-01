//! React `windows/connection/navigator/` ports, one module per React file.
//!
//! The connection navigator host is a later task; these standalone views are
//! host-wireable now and carry per-item `#[allow(dead_code)]` with that removal
//! stage on every reusable item.

pub mod build_flat_rows;
pub(crate) mod connection_export_live;
pub mod database_value_search_dialog;
pub mod global_object_search;
pub(crate) mod native_objects;
pub(crate) mod native_value_search;
pub(crate) mod native_monitor;
pub(crate) mod native_batch_export;
pub(crate) mod native_object_search;
pub mod navigator_dialogs;
pub(crate) mod folder_live;
pub mod navigator_toolbar;
pub mod navigator_tree_row;
pub(crate) mod port_host;
pub(crate) mod order_live;
pub mod tree_row_aria;
pub mod tree_status_dot;
pub mod types;
pub mod use_connection_drag;
pub mod use_kv_db_counts;
pub mod use_navigator_context_menus;
pub mod use_navigator_db_state;
pub mod utils;
