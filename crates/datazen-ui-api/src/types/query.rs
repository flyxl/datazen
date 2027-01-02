
use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::connection_types::Value;


pub type Id = String;

pub type Timestamp = u64;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct Counter(pub u64);

impl Serialize for Counter {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for Counter {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Wire {
            Number(u64),
            String(String),
        }
        match serde::Deserialize::deserialize(deserializer)? {
            Wire::Number(n) => Ok(Self(n)),
            Wire::String(s) => s
                .parse::<u64>()
                .map_err(|_| serde::de::Error::custom(format!("invalid counter: {s:?}")))
                .map(Self),
        }
    }
}


#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NamespaceTarget {
    pub database: Option<String>,
    pub catalog: Option<String>,
    pub schema: Option<String>,
    pub path: Vec<String>,
}

impl NamespaceTarget {
    pub fn new(
        database: Option<String>,
        catalog: Option<String>,
        schema: Option<String>,
        path: Vec<String>,
    ) -> Self {
        Self {
            database,
            catalog,
            schema,
            path,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ObjectTarget {
    pub kind: String,
    pub name: String,
    pub signature: Option<String>,
}

impl ObjectTarget {
    pub fn new(kind: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            kind: kind.into(),
            name: name.into(),
            signature: None,
        }
    }

    pub fn with_signature(mut self, signature: impl Into<String>) -> Self {
        self.signature = Some(signature.into());
        self
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecutionTarget {
    pub connection_id: Id,
    pub namespace: NamespaceTarget,
    pub object: Option<ObjectTarget>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionHandle {
    pub db_session_id: Id,
    pub runtime_epoch: Id,
}

wire_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub enum TransactionState {
        None => "none",
        Active => "active",
        Aborted => "aborted",
        Unknown => "unknown",
        Unsupported => "unsupported",
    }
}

wire_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub enum SessionContextConfidence {
        Confirmed => "confirmed",
        Partial => "partial",
        Unknown => "unknown",
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionContext {
    pub namespace: NamespaceTarget,
    pub search_path: Option<Vec<String>>,
    pub effective_identity: Option<String>,
    pub transaction_state: TransactionState,
    pub autocommit: Option<bool>,
    pub confidence: SessionContextConfidence,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CapabilitySnapshot {
    pub driver_id: String,
    pub driver_version: String,
    pub protocol_version: u32,
    pub capability_revision: Counter,
    pub confirmed: BTreeMap<String, Value>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResultProvenance {
    pub organization_id: Id,
    pub principal_id: Id,
    pub connection_id: Id,
    pub config_revision: Counter,
    pub context_before: SessionContext,
    pub context_after: SessionContext,
    pub requested_target: ExecutionTarget,
    pub capability_snapshot: CapabilitySnapshot,
    pub executed_at: Timestamp,
}

impl ResultProvenance {
    pub fn for_invalidation(
        connection_id: Id,
        config_revision: Counter,
        requested_target: ExecutionTarget,
    ) -> Self {
        let context = SessionContext {
            namespace: NamespaceTarget::default(),
            search_path: None,
            effective_identity: None,
            transaction_state: TransactionState::None,
            autocommit: None,
            confidence: SessionContextConfidence::Unknown,
        };
        Self {
            organization_id: String::new(),
            principal_id: String::new(),
            connection_id,
            config_revision,
            context_before: context.clone(),
            context_after: context,
            requested_target,
            capability_snapshot: CapabilitySnapshot {
                driver_id: String::new(),
                driver_version: String::new(),
                protocol_version: 0,
                capability_revision: Counter(0),
                confirmed: BTreeMap::new(),
            },
            executed_at: 0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeResultBinding {
    pub handle: SessionHandle,
    pub resource_binding_id: Id,
    pub execution_id: Id,
}

wire_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub enum WritableMapping {
        Verified => "verified",
        ReadOnly => "readOnly",
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StatementResultSource {
    pub execution_id: Id,
    pub statement_index: u32,
    pub context: SessionContext,
    pub relation: Option<ExecutionTarget>,
    pub writable_mapping: WritableMapping,
}


wire_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub enum ResultCompleteness {
        Pending => "pending",
        Complete => "complete",
        Truncated => "truncated",
    }
}


#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ColumnInfo {
    pub name: String,
    pub data_type: String,
    pub nullable: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueryResult {
    pub columns: Vec<ColumnInfo>,
    pub rows: Vec<Vec<Option<Value>>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rows_affected: Option<u64>,
    pub execution_time_ms: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StatementResult {
    pub source: Option<StatementResultSource>,
    pub runtime_binding: Option<RuntimeResultBinding>,
    pub provenance: Option<ResultProvenance>,
    pub sql: String,
    pub columns: Vec<ColumnInfo>,
    pub rows: Vec<Vec<Option<Value>>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rows_affected: Option<u64>,
    pub execution_time_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truncated: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinned: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MultiQueryResult {
    pub results: Vec<StatementResult>,
    pub total_time_ms: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueryResultArtifacts {
    pub execution_id: Id,
    pub artifact_ids: Vec<String>,
    pub result_completeness: ResultCompleteness,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum QueryStreamEvent {
    #[serde(rename_all = "camelCase")]
    ExecutionStarted { execution_id: Id },
    #[serde(rename_all = "camelCase")]
    PublishedArtifacts { artifacts: QueryResultArtifacts },
    #[serde(rename_all = "camelCase")]
    StatementStart {
        index: u32,
        sql: String,
        columns: Vec<ColumnInfo>,
    },
    #[serde(rename_all = "camelCase")]
    Rows {
        index: u32,
        rows: Vec<Vec<Option<Value>>>,
    },
    #[serde(rename_all = "camelCase")]
    StatementSnapshot { index: u32, result: StatementResult },
    #[serde(rename_all = "camelCase")]
    StatementEnd {
        index: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rows_affected: Option<u64>,
        execution_time_ms: u64,
        truncated: bool,
    },
    #[serde(rename_all = "camelCase")]
    Done { total_time_ms: u64 },
}

#[cfg(test)]
mod tests;
