//! Connection-scoped Navigator queries. The host validates the attachment
//! again when each request reaches the driver.

use std::collections::BTreeMap;
use std::sync::mpsc::Receiver;

use crate::{NativeStructureTarget, ObjectKind, TableSchema};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attachment {
    pub connection: String,
    pub generation: u32,
    pub attachment_token: String,
    pub engine: String,
    pub quote_char: char,
    pub default_database: Option<String>,
    pub object_kinds: Vec<ObjectKind>,
    pub object_databases: Vec<String>,
    pub database_counts: bool,
    pub relation_reads: bool,
    pub batch_export: bool,
    pub sqlite_csv_import: bool,
    pub server_status: bool,
    pub process_list: bool,
    pub terminate_process: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SchemaObject {
    pub kind: ObjectKind,
    pub name: String,
    pub schema: Option<String>,
    pub signature: Option<String>,
    pub target_schema: Option<String>,
    pub target_name: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ObjectTarget {
    pub database: String,
    pub object: SchemaObject,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ValueMatch {
    Contains,
    NotContains,
    Exact,
    Prefix,
    Suffix,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ValuePredicate {
    pub mode: ValueMatch,
    pub value: String,
    pub columns: Vec<String>,
}

pub enum Operation {
    List {
        database: String,
        kind: ObjectKind,
    },
    Definition(ObjectTarget),
    RelationSchema(NativeStructureTarget),
    RelationDdl(NativeStructureTarget),
    SearchValues {
        target: NativeStructureTarget,
        mode: ValueMatch,
        value: String,
        cell_types: std::collections::BTreeSet<&'static str>,
    },
    DatabaseCounts,
    ServerStatus,
    ProcessList,
    TerminateProcess {
        pid: i64,
    },
}

pub struct Request {
    pub attachment: Attachment,
    pub operation: Operation,
}

pub enum Reply {
    Objects(Vec<SchemaObject>),
    Definition(String),
    RelationSchema(TableSchema),
    ValueMatches { count: u64, columns: Vec<String> },
    DatabaseCounts(BTreeMap<u32, usize>),
    ServerStatus(serde_json::Value),
    ProcessList(serde_json::Value),
    ProcessTerminated,
}

pub type Pending = Receiver<Result<Reply, String>>;
