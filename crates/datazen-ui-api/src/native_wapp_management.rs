//! Native Workspace App review, inventory, and lifecycle action receipts.

use crate::types;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NativeWappAction {
    Install { pick_token: String },
    SetEnabled { id: String, enabled: bool },
    Remove { id: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NativeWappActionOutcome {
    Installed,
    Enabled { id: String, enabled: bool },
    Removed { id: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeWappActionError {
    Unavailable,
    Failed,
}

pub struct NativeWappActionDelivery {
    pub generation: u64,
    pub result: Result<NativeWappActionOutcome, NativeWappActionError>,
}

/// Display-only data: neither a package path nor an installation capability.
pub struct ReviewedWapp {
    /// Opaque receipt for the exact package snapshot the host reviewed.
    pub pick_token: String,
    pub label: String,
    pub name: String,
    pub version: String,
    pub description: Option<String>,
    pub author: Option<String>,
    pub permissions: Vec<String>,
}

pub struct WappReviewDelivery {
    pub epoch: u64,
    pub preview: Option<ReviewedWapp>,
}

/// An installed Workspace App list from one adapter/profile. The view only
/// accepts the latest requested generation.
pub struct WappListDelivery {
    pub generation: u32,
    pub result: Result<Vec<types::wapp::WappSummary>, WappListError>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WappListError {
    Unavailable,
    Unreadable,
}
