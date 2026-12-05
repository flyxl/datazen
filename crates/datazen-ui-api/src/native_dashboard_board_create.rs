//! Standalone New Panel, distinct from first-board and widget creation.
use crate::NativeDashboardBoard;

pub const MAX_NAME_BYTES: usize = 256;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    /// Exact board the existing native page presented at activation.
    pub expected: NativeDashboardBoard,
    pub name: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Unavailable,
    InvalidName,
    InvalidCatalog,
    CatalogChanged,
    PersistFailed,
}
