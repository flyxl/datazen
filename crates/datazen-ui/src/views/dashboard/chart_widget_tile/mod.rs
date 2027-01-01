//! Shared dashboard tile header controls.
mod header;
pub(in crate::views) use header::{card_header_shell, header_icon, view_segment};

pub use datazen_ui_api::dashboard_types::{ViewMode as TileViewMode, WidgetRunStatus};
