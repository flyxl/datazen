//! Reusable DataZen components grouped by feature.

pub mod admin;
pub mod ai;
pub mod chart;
pub mod connection;
pub mod data_table;
pub mod db_type_badge;
pub mod export;
pub mod filter;
pub mod filter_editor;
pub mod history;
pub mod mcp_approval_host;
pub mod migration;
pub(crate) mod presentation_choices;
pub mod query;
pub mod schema;
// T195: the web-shape menu bar (MenuBar.tsx).
pub mod menu_bar;
pub mod sql_editor;
pub mod status_bar;
pub mod themed_icon;
// T282: the theme toggle (the chrome's theme picker).
pub mod theme_toggle;
// T219: the SQL code block (SqlCodeBlock.tsx).
pub mod sql_code_block;
pub mod sql_syntax_preview;
