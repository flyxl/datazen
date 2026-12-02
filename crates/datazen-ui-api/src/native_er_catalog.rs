//! Read-only Native SQLite ER projection. This data is not a table-structure
//! cache entry: it has no DDL, writable metadata, index or editor actions.
use crate::native_navigator_objects::Attachment;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub attachment: Attachment,
    pub epoch: u64,
    pub database: String,
    /// Navigator presentation namespace; SQLite driver namespace is None.
    pub display_schema: String,
    pub tables: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Column {
    pub name: String,
    pub sql_type: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForeignKey {
    pub target_table: String,
    pub columns: Vec<String>,
    pub target_columns: Vec<Option<String>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Table {
    pub name: String,
    pub columns: Vec<Column>,
    pub primary_keys: Vec<String>,
    pub foreign_keys: Vec<ForeignKey>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error { Stale, Unavailable }

#[derive(Clone, Debug)]
pub struct Reply {
    pub request: Request,
    pub result: Result<Vec<Table>, Error>,
}

pub type Pending = std::sync::mpsc::Receiver<Reply>;
