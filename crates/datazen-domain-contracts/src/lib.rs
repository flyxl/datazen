//! Transport-neutral domain values shared by Core and the Rune UI.
//!
//! No application rules, ports, storage, I/O, runtime or driver dependencies.
//! Compatibility imports and persistence/display policy remain with consumers.
pub mod ai_write;
pub mod dashboard;
pub mod editor_preferences;
pub mod snippets;
pub mod named_views;
pub mod wapp;
