//! Core Data Synchronization types (Navicat-style Diff Sync).
//!
//! Hard product gate: same dialect family + identical structure + identical PK.
//! This module only models the domain; pairing/schema checks live in later slices.

use datazen_driver_api::Value;
use serde::{Deserialize, Serialize};

use super::error::DataSyncError;
use super::filter::SyncSourceFilter;

pub type Row = Vec<Option<Value>>;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Endpoint {
    /// Runtime database session id (`dbSessionId`, in-memory only). The
    /// persistent connection-config id is resolved separately from the live
    /// session view (`view.connection_id`), never carried here.
    pub db_session_id: String,
    pub database: String,
    pub schema: Option<String>,
}

impl Endpoint {
    pub fn new(
        db_session_id: impl Into<String>,
        database: impl Into<String>,
        schema: Option<String>,
    ) -> Self {
        Self {
            db_session_id: db_session_id.into(),
            database: database.into(),
            schema,
        }
    }

    pub fn normalized_schema(&self) -> Option<&str> {
        self.schema
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
    }

    /// Same session + database + schema (self-sync of one database).
    pub fn same_database_as(&self, other: &Endpoint) -> bool {
        self.db_session_id == other.db_session_id
            && self.database == other.database
            && self.normalized_schema() == other.normalized_schema()
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum MatchingStrategy {
    #[default]
    PrimaryKey,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum LargeValueMode {
    #[default]
    Full,
    Hash,
}

/// Behaviour when an UPDATE or DELETE no longer matches the target row that
/// was captured during comparison.
///
/// `Abort` is deliberately the default. `Skip` is useful for long-running
/// synchronizations where independent rows may continue after a concurrent
/// edit. `Force` only removes the optimistic target-row predicate from
/// UPDATE/DELETE; INSERT conflicts remain database errors.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum ConflictPolicy {
    #[default]
    Abort,
    Skip,
    Force,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SyncOptions {
    pub insert: bool,
    pub update: bool,
    pub delete: bool,
    pub matching_strategy: MatchingStrategy,
    pub batch_size: u32,
    pub large_value_mode: LargeValueMode,
    #[serde(default)]
    pub conflict_policy: ConflictPolicy,
}

impl Default for SyncOptions {
    fn default() -> Self {
        Self {
            insert: true,
            update: true,
            delete: false,
            matching_strategy: MatchingStrategy::PrimaryKey,
            batch_size: 1000,
            large_value_mode: LargeValueMode::Full,
            conflict_policy: ConflictPolicy::Abort,
        }
    }
}

impl SyncOptions {
    pub fn validate(&self) -> Result<(), DataSyncError> {
        if self.batch_size == 0 || self.batch_size > 1000 {
            return Err(DataSyncError::validation(
                "batchSize must be between 1 and 1000",
            ));
        }
        Ok(())
    }

    pub fn allows(&self, operation: ChangeOperation) -> bool {
        match operation {
            ChangeOperation::Insert => self.insert,
            ChangeOperation::Update => self.update,
            ChangeOperation::Delete => self.delete,
            ChangeOperation::Unchanged => false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ColumnMapping {
    pub source_column: String,
    pub target_column: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TableMapping {
    pub source_table: String,
    pub target_table: String,
    pub enabled: bool,
    #[serde(default)]
    pub matching_columns: Vec<ColumnMapping>,
    /// Optional structured predicate applied symmetrically to source and target rows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_filter: Option<SyncSourceFilter>,
}

impl TableMapping {
    pub fn auto(source_table: impl Into<String>) -> Self {
        let name = source_table.into();
        Self {
            target_table: name.clone(),
            source_table: name,
            enabled: true,
            matching_columns: Vec::new(),
            source_filter: None,
        }
    }

    pub fn mapped(source_table: impl Into<String>, target_table: impl Into<String>) -> Self {
        Self {
            source_table: source_table.into(),
            target_table: target_table.into(),
            enabled: true,
            matching_columns: Vec::new(),
            source_filter: None,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TableMappingStatus {
    Matched,
    UnmappedSource,
    UnmappedTarget,
    Disabled,
    Incompatible,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SyncTask {
    pub id: String,
    pub source: Endpoint,
    pub target: Endpoint,
    pub options: SyncOptions,
    pub mappings: Vec<TableMapping>,
}

impl SyncTask {
    pub fn new(
        id: impl Into<String>,
        source: Endpoint,
        target: Endpoint,
        options: SyncOptions,
        mappings: Vec<TableMapping>,
    ) -> Result<Self, DataSyncError> {
        let task = Self {
            id: id.into(),
            source,
            target,
            options,
            mappings,
        };
        task.validate()?;
        Ok(task)
    }

    pub fn validate(&self) -> Result<(), DataSyncError> {
        if self.id.trim().is_empty() {
            return Err(DataSyncError::validation("sync task id is required"));
        }
        if self.source.db_session_id.trim().is_empty()
            || self.target.db_session_id.trim().is_empty()
        {
            return Err(DataSyncError::validation(
                "source and target db session ids are required",
            ));
        }
        if self.source.database.trim().is_empty() || self.target.database.trim().is_empty() {
            return Err(DataSyncError::validation(
                "source and target databases are required",
            ));
        }
        if self.source.same_database_as(&self.target) {
            return Err(DataSyncError::validation(
                "self-sync of the same database is not allowed",
            ));
        }
        self.options.validate()?;
        Ok(())
    }

    pub fn enabled_mappings(&self) -> impl Iterator<Item = &TableMapping> {
        self.mappings.iter().filter(|m| m.enabled)
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ChangeOperation {
    Insert,
    Update,
    Delete,
    Unchanged,
}

impl ChangeOperation {
    pub fn default_selected(self, options: &SyncOptions) -> bool {
        match self {
            Self::Insert | Self::Update => options.allows(self),
            Self::Delete => false,
            Self::Unchanged => false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RowChange {
    pub operation: ChangeOperation,
    pub key: Vec<Value>,
    pub source_row: Option<Row>,
    pub target_row: Option<Row>,
    pub changed_columns: Vec<String>,
    pub selected: bool,
}

impl RowChange {
    pub fn insert(key: Vec<Value>, source_row: Row, options: &SyncOptions) -> Self {
        let operation = ChangeOperation::Insert;
        Self {
            selected: operation.default_selected(options),
            operation,
            key,
            source_row: Some(source_row),
            target_row: None,
            changed_columns: Vec::new(),
        }
    }

    pub fn update(
        key: Vec<Value>,
        source_row: Row,
        target_row: Row,
        changed_columns: Vec<String>,
        options: &SyncOptions,
    ) -> Self {
        let operation = ChangeOperation::Update;
        Self {
            selected: operation.default_selected(options),
            operation,
            key,
            source_row: Some(source_row),
            target_row: Some(target_row),
            changed_columns,
        }
    }

    pub fn delete(key: Vec<Value>, target_row: Row, options: &SyncOptions) -> Self {
        let operation = ChangeOperation::Delete;
        Self {
            selected: operation.default_selected(options),
            operation,
            key,
            source_row: None,
            target_row: Some(target_row),
            changed_columns: Vec::new(),
        }
    }

    pub fn unchanged(key: Vec<Value>, source_row: Row, target_row: Row) -> Self {
        Self {
            operation: ChangeOperation::Unchanged,
            key,
            source_row: Some(source_row),
            target_row: Some(target_row),
            changed_columns: Vec::new(),
            selected: false,
        }
    }

    pub fn eligible_for_changeset(&self, options: &SyncOptions) -> bool {
        self.selected
            && self.operation != ChangeOperation::Unchanged
            && options.allows(self.operation)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TableResult {
    pub source_table: String,
    pub target_table: String,
    pub status: TableMappingStatus,
    pub incompatible_reason: Option<String>,
    /// Canonical projection used by both reads; never target physical order.
    #[serde(default)]
    pub columns: Vec<String>,
    #[serde(default)]
    pub column_types: Vec<String>,
    #[serde(default)]
    pub primary_keys: Vec<String>,
    #[serde(default)]
    pub unchanged_count: usize,
    pub rows: Vec<RowChange>,
    #[serde(default)]
    pub warnings: Vec<String>,
    /// Structured predicate used for this comparison. Values remain bound by the
    /// read path and are retained in the reviewed plan context.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_filter: Option<SyncSourceFilter>,
}

impl TableResult {
    pub fn matched(
        source_table: impl Into<String>,
        target_table: impl Into<String>,
        rows: Vec<RowChange>,
    ) -> Self {
        Self {
            source_table: source_table.into(),
            target_table: target_table.into(),
            status: TableMappingStatus::Matched,
            incompatible_reason: None,
            rows,
            warnings: Vec::new(),
            columns: Vec::new(),
            column_types: Vec::new(),
            primary_keys: Vec::new(),
            unchanged_count: 0,
            source_filter: None,
        }
    }

    pub fn incompatible(
        source_table: impl Into<String>,
        target_table: impl Into<String>,
        reason: impl Into<String>,
    ) -> Self {
        Self {
            source_table: source_table.into(),
            target_table: target_table.into(),
            status: TableMappingStatus::Incompatible,
            incompatible_reason: Some(reason.into()),
            rows: Vec::new(),
            warnings: Vec::new(),
            columns: Vec::new(),
            column_types: Vec::new(),
            primary_keys: Vec::new(),
            unchanged_count: 0,
            source_filter: None,
        }
    }

    pub fn disabled(source_table: impl Into<String>, target_table: impl Into<String>) -> Self {
        Self {
            source_table: source_table.into(),
            target_table: target_table.into(),
            status: TableMappingStatus::Disabled,
            incompatible_reason: None,
            rows: Vec::new(),
            warnings: Vec::new(),
            columns: Vec::new(),
            column_types: Vec::new(),
            primary_keys: Vec::new(),
            unchanged_count: 0,
            source_filter: None,
        }
    }

    pub fn unmapped_source(source_table: impl Into<String>) -> Self {
        let name = source_table.into();
        Self {
            source_table: name,
            target_table: String::new(),
            status: TableMappingStatus::UnmappedSource,
            incompatible_reason: None,
            rows: Vec::new(),
            warnings: Vec::new(),
            columns: Vec::new(),
            column_types: Vec::new(),
            primary_keys: Vec::new(),
            unchanged_count: 0,
            source_filter: None,
        }
    }

    pub fn unmapped_target(target_table: impl Into<String>) -> Self {
        let name = target_table.into();
        Self {
            source_table: String::new(),
            target_table: name,
            status: TableMappingStatus::UnmappedTarget,
            incompatible_reason: None,
            rows: Vec::new(),
            warnings: Vec::new(),
            columns: Vec::new(),
            column_types: Vec::new(),
            primary_keys: Vec::new(),
            unchanged_count: 0,
            source_filter: None,
        }
    }

    pub fn insert_count(&self) -> usize {
        self.count_op(ChangeOperation::Insert)
    }

    pub fn update_count(&self) -> usize {
        self.count_op(ChangeOperation::Update)
    }

    pub fn delete_count(&self) -> usize {
        self.count_op(ChangeOperation::Delete)
    }

    pub fn unchanged_row_count(&self) -> usize {
        self.unchanged_count + self.count_op(ChangeOperation::Unchanged)
    }

    fn count_op(&self, op: ChangeOperation) -> usize {
        self.rows.iter().filter(|r| r.operation == op).count()
    }

    pub fn has_row_differences(&self) -> bool {
        self.status == TableMappingStatus::Matched
            && self
                .rows
                .iter()
                .any(|r| r.operation != ChangeOperation::Unchanged)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ComparisonResult {
    pub tables: Vec<TableResult>,
}

impl ComparisonResult {
    pub fn new(tables: Vec<TableResult>) -> Self {
        Self { tables }
    }

    pub fn insert_count(&self) -> usize {
        self.tables.iter().map(TableResult::insert_count).sum()
    }

    pub fn update_count(&self) -> usize {
        self.tables.iter().map(TableResult::update_count).sum()
    }

    pub fn delete_count(&self) -> usize {
        self.tables.iter().map(TableResult::delete_count).sum()
    }

    pub fn unchanged_table_count(&self) -> usize {
        self.tables
            .iter()
            .filter(|t| t.status == TableMappingStatus::Matched && !t.has_row_differences())
            .count()
    }

    pub fn incompatible_count(&self) -> usize {
        self.tables
            .iter()
            .filter(|t| t.status == TableMappingStatus::Incompatible)
            .count()
    }

    pub fn tables_with_differences(&self) -> usize {
        self.tables
            .iter()
            .filter(|t| t.has_row_differences())
            .count()
    }
}

/// Values compare only within the same variant. `0` ≠ `"0"`, `NULL` ≠ `''`.
pub fn values_equal(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Null, Value::Null) => true,
        (Value::Bool(a), Value::Bool(b)) => a == b,
        (Value::Integer(a), Value::Integer(b)) => a == b,
        (Value::Float(a), Value::Float(b)) => a.to_bits() == b.to_bits(),
        (Value::String(a), Value::String(b)) => a == b,
        (Value::Bytes(a), Value::Bytes(b)) => a == b,
        (Value::Timestamp(a), Value::Timestamp(b)) => a == b,
        (Value::Json(a), Value::Json(b)) => a == b,
        _ => false,
    }
}

pub fn optional_values_equal(left: &Option<Value>, right: &Option<Value>) -> bool {
    match (left, right) {
        (None, None) => true,
        (Some(a), Some(b)) => values_equal(a, b),
        (None, Some(Value::Null)) | (Some(Value::Null), None) => true,
        _ => false,
    }
}

pub fn keys_equal(left: &[Value], right: &[Value]) -> bool {
    left.len() == right.len()
        && left
            .iter()
            .zip(right.iter())
            .all(|(a, b)| values_equal(a, b))
}

pub fn rows_equal(left: &[Option<Value>], right: &[Option<Value>]) -> bool {
    left.len() == right.len()
        && left
            .iter()
            .zip(right.iter())
            .all(|(a, b)| optional_values_equal(a, b))
}

#[cfg(test)]
mod tests;
