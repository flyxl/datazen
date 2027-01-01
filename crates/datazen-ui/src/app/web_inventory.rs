//! Request coalescing for one browser-owned connection inventory.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum InventoryRequest {
    #[default]
    Idle,
    Loading,
    RefreshAgain,
}

impl InventoryRequest {
    /// Ordinary mounts coalesce. A later explicit refresh supersedes one
    /// pending snapshot; repeated refreshes reserve at most one follow-up.
    pub(super) fn begin(&mut self, refresh: bool) -> bool {
        match self {
            Self::Idle => {
                *self = Self::Loading;
                true
            }
            _ if refresh => {
                *self = Self::RefreshAgain;
                false
            }
            _ => false,
        }
    }

    /// Return whether the old result should be discarded and a fresh read
    /// started. No retry follows completion without an explicit request.
    pub(super) fn finish(&mut self) -> bool {
        std::mem::take(self) == Self::RefreshAgain
    }
}

/// Creation capabilities are independent of the readable connection inventory.
/// A result can only publish into the particular modal that asked for it.
pub(super) mod creation_catalog;

#[cfg(test)]
mod tests;
