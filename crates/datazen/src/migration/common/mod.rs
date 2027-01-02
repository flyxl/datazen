//! Pure algorithms shared by migration engines.
//!
//! No job runtime, host, transport or concrete driver dependencies. Each domain
//! owns its plans, validation policy and execution; this crate only supplies
//! typed recordset bounds, source filter predicates and endpoint category/family classification.

pub mod pairing;
pub mod recordset;
pub mod recordset_bounds;
#[cfg(any(feature = "data_sync", feature = "data_transfer"))]
pub(crate) mod endpoint;
#[cfg(any(feature = "data_sync", feature = "data_transfer"))]
pub(crate) mod source_filter;
