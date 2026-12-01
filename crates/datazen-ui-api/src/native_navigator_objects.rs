//! Connection-scoped Navigator queries. The host validates the attachment
//! again when each request reaches the driver.

use std::collections::BTreeMap;
use std::sync::mpsc::Receiver;

use crate::ObjectKind;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attachment {
    pub connection: String,
    pub generation: u32,
    pub attachment_token: String,
    pub engine: String,
    pub default_database: Option<String>,
    pub object_kinds: Vec<ObjectKind>,
    pub object_databases: Vec<String>,
    pub database_counts: bool,
    pub batch_export: bool,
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

pub enum Operation {
    List { database: String, kind: ObjectKind },
    Definition(ObjectTarget),
    DatabaseCounts,
    ServerStatus,
    ProcessList,
    TerminateProcess { pid: i64 },
}

pub struct Request {
    pub attachment: Attachment,
    pub operation: Operation,
}

pub enum Reply {
    Objects(Vec<SchemaObject>),
    Definition(String),
    DatabaseCounts(BTreeMap<u32, usize>),
    ServerStatus(serde_json::Value),
    ProcessList(serde_json::Value),
    ProcessTerminated,
}

pub type Pending = Receiver<Result<Reply, String>>;
