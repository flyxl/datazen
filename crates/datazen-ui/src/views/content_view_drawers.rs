//! Remaining reference derivations for the old drawer contracts.
//!
//! The disconnected renderer and its mirror state are gone: the actual
//! workspace mounts Table/Query Detail, AI Chat and KV tools directly.
//! Keep these pure compatibility derivations only until their outstanding
//! contracts have been verified against the live result/AI owners.

#[path = "content_view_drawers_logic.rs"]
pub mod logic;
pub use logic::*;
