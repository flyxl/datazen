//! Optional desktop API for an explicit, persisted startup diagnostic file preference.
//! These DTOs contain no filesystem paths, profile identities or diagnostic records.

/// A verified stored preference is independent of whether output can be
/// written on a particular launch. A missing token makes that state read-only.
/// The host binds offered tokens to the exact verified profile and revision.
#[derive(Clone, PartialEq, Eq)]
pub enum NativeStartupDiagnosticsStatus {
    NotConfigured { enable_token: Option<String> },
    Disabled { enable_token: Option<String> },
    Enabled { disable_token: Option<String> },
    Busy,
    Unavailable,
}

/// A setter outcome. A successful publication with uncertain durability
/// is deliberately not reported as durable success.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeStartupDiagnosticsWrite {
    Saved,
    SavedDurabilityUnknown,
    Unchanged,
    Busy,
    Stale,
    Unavailable,
}
