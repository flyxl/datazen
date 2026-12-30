//! Connection-scoped Navigator queries. The host validates the attachment
//! again when each request reaches the driver.

use std::collections::BTreeMap;
use std::sync::mpsc::Receiver;

use crate::{NativeStructureTarget, ObjectKind, TableSchema};

/// Registry facts used to offer navigator actions. Neither variant proves
/// ownership of a live session or authorizes a write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditorProfile<'a> {
    Sql,
    File(FileCatalog<'a>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileCatalog<'a> {
    pub engine: &'a str,
    pub name: &'static str,
}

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
    pub file_csv_import: bool,
    pub server_status: bool,
    pub process_list: bool,
    pub terminate_process: bool,
    pub privileges: bool,
    pub grant_options: Vec<PrivilegeGroup>,
    pub revoke_table_privilege: bool,
    pub drop_privilege_role: bool,
    pub document_reads: bool,
    pub document_writes: bool,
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
pub struct PrivilegeGroup {
    pub label: String,
    pub privileges: Vec<String>,
}

impl Attachment {
    pub fn grant_privileges(&self) -> impl Iterator<Item = &String> {
        self.grant_options
            .iter()
            .flat_map(|group| &group.privileges)
    }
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

pub enum DocumentChange {
    Insert(serde_json::Map<String, serde_json::Value>),
    Update {
        id: serde_json::Value,
        fields: serde_json::Map<String, serde_json::Value>,
    },
    Delete {
        id: serde_json::Value,
    },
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
    Privileges {
        database: String,
    },
    GrantPrivileges {
        database: String,
        username: String,
        privileges: Vec<String>,
        grant_option: bool,
    },
    RevokeTablePrivilege {
        database: String,
        grant: crate::PrivilegeGrant,
    },
    DropPrivilegeRole {
        database: String,
        username: String,
    },
    FindDocuments {
        database: String,
        collection: String,
        filter: serde_json::Map<String, serde_json::Value>,
        pipeline: Option<Vec<serde_json::Map<String, serde_json::Value>>>,
        limit: u32,
    },
    MutateDocument {
        database: String,
        collection: String,
        change: DocumentChange,
    },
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
    ValueMatches {
        count: u64,
        columns: Vec<String>,
    },
    DatabaseCounts(BTreeMap<u32, usize>),
    Privileges(Vec<crate::PrivilegeGrant>),
    PrivilegesGranted,
    PrivilegeRevoked,
    PrivilegeRoleDropped,
    Documents {
        columns: Vec<String>,
        rows: Vec<Vec<serde_json::Value>>,
    },
    DocumentChanged,
    ServerStatus(serde_json::Value),
    ProcessList(serde_json::Value),
    ProcessTerminated,
}

pub type Pending = Receiver<Result<Reply, String>>;
