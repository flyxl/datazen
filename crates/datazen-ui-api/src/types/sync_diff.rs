
use serde::{Deserialize, Serialize};

use crate::types::driver_sdk::TableOptionsSnapshot;

wire_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    pub enum TableCompareStatus {
        Identical => "identical",
        Different => "different",
        SourceOnly => "source_only",
        TargetOnly => "target_only",
    }
}

wire_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub enum SyncObjectKind {
        Table => "table",
        View => "view",
        Function => "function",
        Procedure => "procedure",
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TableComparison {
    pub table: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<SyncObjectKind>,
    pub status: TableCompareStatus,
    pub source_rows: Option<i64>,
    pub target_rows: Option<i64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ColumnDiffEntry {
    pub name: String,
    pub data_type: String,
    pub nullable: bool,
    pub is_primary_key: bool,
}

impl ColumnDiffEntry {
    pub fn new(
        name: impl Into<String>,
        data_type: impl Into<String>,
        nullable: bool,
        is_primary_key: bool,
    ) -> Self {
        Self {
            name: name.into(),
            data_type: data_type.into(),
            nullable,
            is_primary_key,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangedColumnDiff {
    pub name: String,
    pub source: ColumnDiffEntry,
    pub target: ColumnDiffEntry,
    pub changes: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckConstraintDiffEntry {
    pub name: String,
    pub expression: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TableOptionsDiff {
    pub source: TableOptionsSnapshot,
    pub target: TableOptionsSnapshot,
    pub changes: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TableSchemaDiff {
    pub table: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_only: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub missing_on_target: Option<Vec<ColumnDiffEntry>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extra_on_target: Option<Vec<ColumnDiffEntry>>,
    pub added: Vec<ColumnDiffEntry>,
    pub removed: Vec<ColumnDiffEntry>,
    pub changed: Vec<ChangedColumnDiff>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub missing_check_constraints: Option<Vec<CheckConstraintDiffEntry>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extra_check_constraints: Option<Vec<CheckConstraintDiffEntry>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub table_options: Option<TableOptionsDiff>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_ddl: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_ddl: Option<String>,
}

impl TableSchemaDiff {
    pub fn missing(&self) -> &[ColumnDiffEntry] {
        self.missing_on_target.as_deref().unwrap_or(&self.added)
    }

    pub fn extra(&self) -> &[ColumnDiffEntry] {
        self.extra_on_target.as_deref().unwrap_or(&self.removed)
    }

    pub fn missing_checks(&self) -> &[CheckConstraintDiffEntry] {
        self.missing_check_constraints
            .as_deref()
            .unwrap_or_default()
    }

    pub fn extra_checks(&self) -> &[CheckConstraintDiffEntry] {
        self.extra_check_constraints.as_deref().unwrap_or_default()
    }

    pub fn is_identical(&self) -> bool {
        self.target_only != Some(true)
            && self.missing().is_empty()
            && self.extra().is_empty()
            && self.changed.is_empty()
            && self.missing_checks().is_empty()
            && self.extra_checks().is_empty()
            && self.table_options.is_none()
    }
}

#[cfg(test)]
mod tests;
