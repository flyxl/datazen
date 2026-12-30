//! React `components/connection/` ports, at the same path as the source tree.
//!
//! One module per React file. Parallel migration tracks add one `mod` line each
//! to this file rather than sharing a component file.

pub mod batch_export_dialog;
pub mod batch_export_parts;
pub mod connection_advanced_settings;
pub mod connection_defaults;
pub mod connection_form_body;
pub mod connection_import_fields;
pub mod connection_share_dialog;
pub mod connection_share_dialog_host;
pub mod file_connection_fields;
pub mod http_proxy_tunnel_fields;
pub mod index_connection_fields;
pub mod object_filter_dialog;
pub mod save_tunnel_dialog;
pub mod shared;
pub mod ssh_tunnel_fields;
pub mod standard_connection_fields;
mod tunnel_controls;
pub mod tunnel_field_contracts;
pub mod use_connection_clipboard_fill;
pub mod use_connection_import;
pub mod websocket_tunnel_fields;

pub(crate) mod ssh_definition;
