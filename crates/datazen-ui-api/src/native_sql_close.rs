
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Owner {
    pub connection_id: String,
    pub session_generation: u32,
    pub host_token: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub request_id: u64,
    pub owner: Owner,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Busy,
    Closed,
    DetachedCleanupUnconfirmed,
    Stale,
    Unavailable,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Delivery {
    pub request: Request,
    pub outcome: Outcome,
}
