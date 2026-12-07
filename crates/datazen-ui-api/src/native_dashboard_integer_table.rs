//! Explicit stock Dashboard integer table actions.
pub use super::native_dashboard_workflow_widget::{RunSummary, Target};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action { Run, History, Detail(String) }

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IntegerTable { pub columns: Vec<String>, pub rows: Vec<Vec<Option<i64>>> }

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome { Published(String), History(Vec<RunSummary>), Detail(IntegerTable), Unavailable }

/// Opaque equality-only witness, never accepted as execution authority.
#[derive(Clone, PartialEq, Eq)]
pub struct DisplayLease([u8;16]);
impl DisplayLease {
    #[doc(hidden)]
    pub fn from_host_nonce(nonce:[u8;16])->Self { Self(nonce) }
}
impl std::fmt::Debug for DisplayLease {
    fn fmt(&self, f:&mut std::fmt::Formatter<'_>)->std::fmt::Result { f.write_str("DisplayLease") }
}
