//! Owner-tagged, fail-closed native Query history retention protocol.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Surface {
    Settings,
    GlobalHistory,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Owner {
    pub surface: Surface,
    pub epoch: u64,
    pub operation_serial: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Days(u16),
    ClearAll,
}

#[derive(Clone, PartialEq, Eq)]
pub struct Nonce([u8; 16]);

impl Nonce {
    /// Host-created from random bytes. Consumers only echo a received nonce.
    pub fn from_host_bytes(bytes: [u8; 16]) -> Self {
        Self(bytes)
    }
}

impl std::fmt::Debug for Nonce {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("Nonce(<opaque>)")
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    Review { choice: Choice },
    Confirm { nonce: Nonce },
    Cancel { nonce: Option<Nonce> },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Reviewed {
        nonce: Option<Nonce>,
        cutoff_utc: Option<String>,
        count: u64,
    },
    Committed {
        count: u64,
    },
    Canceled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Unsupported,
    Busy,
    Stale,
    Invalid,
    Unavailable,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Delivery {
    pub owner: Owner,
    pub result: Result<Outcome, Error>,
}
