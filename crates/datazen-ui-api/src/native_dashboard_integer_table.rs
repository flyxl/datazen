//! Explicit stock Dashboard integer table actions.
pub use super::native_dashboard_workflow_widget::{RunSummary, Target};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action { Run, History, Detail(String) }

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IntegerTable { pub columns: Vec<String>, pub rows: Vec<Vec<Option<i64>>> }

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome { Published(String), History(Vec<RunSummary>), Detail(IntegerTable), Unavailable }
