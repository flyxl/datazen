//! Reusable UI primitives for DataZen's Rune interface.
//!
//! Thin wrappers over `rune` primitives and shared theme/tokens, so feature
//! views (for example the connection navigator) compose consistent controls
//! instead of ad-hoc styling.

/// Shared by the Kit button metrics and custom-painted action buttons, in points.
pub(crate) const BUTTON_RADIUS: f32 = 9.0;

pub mod badge;
pub mod banner;
pub mod binary_viewer;
pub mod confirm_dialog;
pub mod copyable;
pub mod dialog;
pub mod field;
pub mod json_viewer;
pub mod kit;
pub mod label;
pub mod menu;
pub mod nav;
pub mod palette;
pub mod path_input;
pub mod result_message;
pub mod select;
pub mod slider;
pub mod spinner;
pub mod table;
pub mod tabs;
pub mod temporal_input;
pub mod theme;
pub mod toast;
pub mod toggle;
pub mod toolbar;
pub mod tooltip;
pub mod tree;
