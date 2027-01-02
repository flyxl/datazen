use crate::native_navigator_objects::Attachment;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub attachment: Attachment,
    pub epoch: u64,
    pub database: String,
    pub display_schema: String,
    pub tables: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Column {
    pub name: String,
    pub sql_type: String,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Identity {
    pub database: String,
    pub schema: Option<String>,
    pub table: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForeignKey {
    pub target: Identity,
    pub columns: Vec<String>,
    pub target_columns: Vec<Option<String>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PredictionIndex {
    pub name: String,
    pub unique: bool,
    pub columns: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PredictionMetadata {
    Unsupported,
    Incomplete,
    Complete {
        nullable: std::collections::BTreeMap<String, bool>,
        indexes: Vec<PredictionIndex>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Table {
    pub prediction: PredictionMetadata,
    pub relation: Identity,
    pub columns: Vec<Column>,
    pub primary_keys: Vec<String>,
    pub foreign_keys: Vec<ForeignKey>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Unsupported,
    Stale,
    Unavailable,
}

#[derive(Clone, Debug)]
pub struct Reply {
    pub request: Request,
    pub result: Result<Vec<Table>, Error>,
}

pub type Pending = std::sync::mpsc::Receiver<Reply>;
