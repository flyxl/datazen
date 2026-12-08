//! Add a hidden SQL report through an already-open SQL connection. Saving
//! the recipe never runs SQL. Dropping/releasing a draft never saves it.
#[derive(Clone, PartialEq, Eq)]
pub struct LeaseId(String);
impl LeaseId {
    #[doc(hidden)]
    pub fn from_host_id(id: String) -> Self {
        Self(id)
    }
}
#[derive(Clone)]
pub struct Prepared {
    pub lease: LeaseId,
    pub board_id: String,
    pub connection_id: String,
    pub database_options: DatabaseOptions,
    pub preview_database: Option<String>,
}
#[derive(Clone)]
pub struct DatabaseOptions {
    pub names: Vec<String>,
    pub default: Option<String>,
}

#[derive(Clone)]
pub struct Request {
    pub lease: LeaseId,
    pub board_id: String,
    pub connection_id: String,
    pub database: String,
    pub sql: String,
    pub title: Option<String>,
    pub view_mode: crate::dashboard_types::ViewMode,
    pub chart_config: Option<crate::ChartConfig>,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    Unsupported,
    Unavailable,
    Stale,
    InvalidInput,
    PersistFailed,
}
