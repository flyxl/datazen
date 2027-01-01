//! Owner-scoped requests and deliveries for native All and String search.
//!
//! Both searches share generic envelopes; their actions and hit shapes stay
//! distinct. The crate root remains the public import surface.

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NativeKvStringSearchOwner {
    pub connection_id: String,
    pub session_generation: u32,
    pub db_index: u32,
    pub pane_id: String,
    pub view_epoch: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum NativeKvStringSearchAction {
    Attach,
    Retire,
    Start { query: String },
    Next { lease: u64 },
    Cancel { lease: Option<u64> },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NativeKvSearchRequest<A> {
    pub owner: NativeKvStringSearchOwner,
    pub request_id: u64,
    pub action: A,
}

pub type NativeKvStringSearchRequest = NativeKvSearchRequest<NativeKvStringSearchAction>;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NativeKvStringSearchHit {
    pub key: String,
    pub preview: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeKvStringSearchOutcome {
    More,
    Complete,
    Limit,
    Cancelled,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NativeKvSearchBatch<H> {
    pub lease: u64,
    pub scanned_keys: u64,
    pub outcome: NativeKvStringSearchOutcome,
    pub hits: Vec<H>,
}

pub type NativeKvStringSearchBatch = NativeKvSearchBatch<NativeKvStringSearchHit>;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum NativeKvStringSearchReply {
    Attached,
    Retired,
    Cancelled,
    Batch(NativeKvStringSearchBatch),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum NativeKvStringSearchError {
    Busy,
    Stale,
    Unavailable,
    Invalid,
    PermissionDenied,
    /// No safe proof of Redis task retirement; reconnect to obtain a new physical session.
    Quarantined {
        permission_denied: bool,
    },
    Failed(String),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NativeKvSearchDelivery<A, R> {
    pub request: NativeKvSearchRequest<A>,
    pub result: Result<R, NativeKvStringSearchError>,
}

pub type NativeKvStringSearchDelivery =
    NativeKvSearchDelivery<NativeKvStringSearchAction, NativeKvStringSearchReply>;

/// Left-rail All and String share the connection-owned physical scan slot.
pub type NativeKvAllSearchRequest = NativeKvSearchRequest<NativeKvAllSearchAction>;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum NativeKvAllSearchAction {
    Start { query: String },
    Next { lease: u64 },
    Cancel { target: NativeKvAllSearchTarget },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeKvAllSearchTarget {
    Lease(u64),
    PendingStart { request_id: u64 },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Ord, PartialOrd)]
pub enum NativeKvAllMatchOrigin {
    Key,
    StringValue,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NativeKvAllSearchHit {
    pub key: String,
    pub origin: NativeKvAllMatchOrigin,
    pub preview: String,
}

pub type NativeKvAllSearchBatch = NativeKvSearchBatch<NativeKvAllSearchHit>;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum NativeKvAllSearchReply {
    Batch(NativeKvAllSearchBatch),
    Cancelled,
}

pub type NativeKvAllSearchDelivery =
    NativeKvSearchDelivery<NativeKvAllSearchAction, NativeKvAllSearchReply>;
