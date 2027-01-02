
use crate::NativeDashboardBoard;

#[derive(Clone)]
pub struct Target {
    pub board: NativeDashboardBoard,
    pub widget: Option<Widget>,
}

#[derive(Clone)]
pub struct Widget {
    pub id: String,
    pub title: String,
    pub workflow_id: String,
}

pub struct Review {
    pub target: Target,
    pub revision: [u8; 32],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Missing,
    Changed,
    Unavailable,
    SaveFailed,
}
