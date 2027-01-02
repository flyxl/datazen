
use crate::NativeQueryDatabase;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum RelationKind {
    Table,
    View,
    MaterializedView,
    SystemTable,
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct QualifiedRelation {
    pub database: String,
    pub schema: Option<String>,
    pub name: String,
    pub kind: RelationKind,
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum ReadKind {
    Catalog,
    Columns(QualifiedRelation),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReadRequest {
    pub live_generation: u32,
    pub mount_epoch: u64,
    pub nonce: u64,
    pub target: NativeQueryDatabase,
    pub kind: ReadKind,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Column {
    pub name: String,
    pub data_type: String,
    pub nullable: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ReadData {
    Catalog(Vec<QualifiedRelation>),
    Columns {
        relation: QualifiedRelation,
        columns: Vec<Column>,
        primary_key: Vec<String>,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReadError {
    Unavailable,
    Busy,
    StaleSession,
    UnknownRelation,
    UnsupportedIdentity,
    AmbiguousRelation,
    TimedOut,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReadReply {
    pub request: ReadRequest,
    pub result: Result<ReadData, ReadError>,
}

pub type ReadReceiver = std::sync::mpsc::Receiver<ReadReply>;
