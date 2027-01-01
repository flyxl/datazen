//! The data-sync and schema-diff shapes the aggregate declares — ported
//! from React `packages/frontend/src/types/index.ts` (tasklist T211).
//!
//! The React file's "Data Sync types" section is one vocabulary in two
//! halves: the comparison listing ([`TableCompareStatus`],
//! [`SyncObjectKind`], [`TableComparison`]) and the schema-diff detail
//! ([`ColumnDiffEntry`], [`ChangedColumnDiff`],
//! [`CheckConstraintDiffEntry`], [`TableOptionsDiff`],
//! [`TableSchemaDiff`]). Both halves flow through IPC (the data-sync
//! window's compare/deploy journeys), so the wire family's camelCase serde
//! law applies throughout.
//!
//! backend-client's own `types/schemaDiff.ts` carries a same-named
//! `TableSchemaDiff` family for the web-surface domain — that port lands
//! with its own module; these are the aggregate's frontend declarations,
//! exactly the split React has.
//!
//! [`TableOptionsDiff`]'s legs are [`TableOptionsSnapshot`] —
//! [`crate::types::driver_sdk`]'s wasm-safe mirror of the driver-sdk shape
//! the aggregate re-exports.
//!
//! Pure contracts — no IO, no state — so the module compiles for wasm32
//! exactly like its `chart_types` sibling.

use serde::{Deserialize, Serialize};

use crate::types::driver_sdk::TableOptionsSnapshot;

wire_enum! {
    /// React `TableCompareStatus = 'identical' | 'different' | 'source_only' |
    /// 'target_only'` — how one object's presence compares across the two
    /// sides.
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
    /// React `SyncObjectKind = 'table' | 'view' | 'function' | 'procedure'` —
    /// the object kinds a sync can pair across two sides.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub enum SyncObjectKind {
        Table => "table",
        View => "view",
        Function => "function",
        Procedure => "procedure",
    }
}

/// React `TableComparison` — one object's comparison row.
///
/// `kind` is plain `?:` (absent stays absent); `sourceRows`/`targetRows`
/// are required-but-nullable (`number | null` — a side without the object
/// has no row count, and catalog counts stay `i64`, the family's width).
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

/// React `ColumnDiffEntry` — one column's identity as the diff lists it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ColumnDiffEntry {
    pub name: String,
    pub data_type: String,
    pub nullable: bool,
    pub is_primary_key: bool,
}

/// React `ChangedColumnDiff` — one column that differs on both sides: the
/// column, each side's entry, and the names of the changed aspects (the
/// UI's change chips).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangedColumnDiff {
    pub name: String,
    pub source: ColumnDiffEntry,
    pub target: ColumnDiffEntry,
    pub changes: Vec<String>,
}

/// React `CheckConstraintDiffEntry` — one check constraint as the diff
/// lists it: its name and its expression.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckConstraintDiffEntry {
    pub name: String,
    pub expression: String,
}

/// React `TableOptionsDiff` — the two sides' storage options plus the
/// names of the changed aspects.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TableOptionsDiff {
    pub source: TableOptionsSnapshot,
    pub target: TableOptionsSnapshot,
    pub changes: Vec<String>,
}

/// React `TableSchemaDiff` — one table's full diff, the schema-diff
/// panel's model.
///
/// The alias pairs are deliberate: `added`/`removed` are the legacy
/// spellings of `missingOnTarget`/`extraOnTarget` (absent-on-target → ADD
/// on deploy; present-on-target-only → DROP on deploy), and the React file
/// requires both to be present — `added`/`removed` have no `?`, they are
/// required arrays, while the `missingOnTarget`/`extraOnTarget` spellings
/// are optional. `targetOnly` marks the selected-table-exists-only-on-
/// target case (planned as DROP TABLE).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TableSchemaDiff {
    pub table: String,
    /// The selected table exists only on the target and is planned as
    /// DROP TABLE.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_only: Option<bool>,
    /// Present on source, missing on target → ADD on deploy.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub missing_on_target: Option<Vec<ColumnDiffEntry>>,
    /// Present on target only → DROP on deploy.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extra_on_target: Option<Vec<ColumnDiffEntry>>,
    /// Alias of `missingOnTarget` (legacy, required).
    pub added: Vec<ColumnDiffEntry>,
    /// Alias of `extraOnTarget` (legacy, required).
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

#[cfg(test)]
mod tests;
