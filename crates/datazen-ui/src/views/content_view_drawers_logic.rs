//! Remaining pure reference contracts for the old content drawer.
//!
//! The real workspace renders Detail and AI from their owned state. AI
//! context now uses the live editor and the canonical bounded snapshot;
//! the synthetic drawer projection is no longer needed. The legacy
//! focused-pane and write-back reference contracts remain until their
//! actual result-owner equivalents have been verified.

use std::collections::HashMap;

use serde_json::Value;

pub use crate::pane_keys::{pane_key, resolve_focused_pane_id, DEFAULT_PANE_ID};

/// A result column's name and driver type declaration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ColumnMeta {
    pub name: String,
    pub data_type: String,
}

/// The narrow write-back fact shipped by the backend for one result.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ResultSource {
    /// `source.writableMapping === 'verified'`.
    pub writable_mapping_verified: bool,
}

/// Remaining legacy statement-result reference contract.
#[derive(Clone, Debug, Default)]
pub struct StatementResult {
    pub columns: Vec<ColumnMeta>,
    pub rows: Vec<Vec<Value>>,
    pub source: Option<ResultSource>,
    pub has_runtime_binding: bool,
}

/// Remaining legacy focused-pane reference contract.
#[derive(Clone, Debug, Default)]
pub struct QueryExec {
    pub results: Vec<StatementResult>,
    pub active_result_idx: usize,
    pub result_detail_row_index: Option<usize>,
}

impl QueryExec {
    /// React `activeQueryResult`.
    pub fn active_result(&self) -> Option<&StatementResult> {
        self.results.get(self.active_result_idx)
    }
}

/// Which panel kind is active — the drawer's derivations branch on this.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelKind {
    // consumer: panel-store wiring (not landed); remove when the real active panel feeds the drawer.
    Table,
    // consumer: panel-store wiring (not landed); remove when the real active panel feeds the drawer.
    View,
    Query,
    /// KV panel or anything else: no row-detail derivation.
    Other,
}

crate::state_macros::named_enum! {
    /// Why a result cannot be written back (`GridReadOnlyReason`).
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum ReadOnlyReason {
        UnknownOrigin => "unknownOrigin",
        AmbiguousOrigin => "ambiguousOrigin",
        MultiTable => "multiTable",
        Aggregate => "aggregate",
        Distinct => "distinct",
        SetOperation => "setOperation",
        DerivedSource => "derivedSource",
        View => "view",
        NoPrimaryKey => "noPrimaryKey",
        KeyNotSelected => "keyNotSelected",
        SessionReadOnly => "sessionReadOnly",
        KeyValueNull => "keyValueNull",
        DuplicateIdentity => "duplicateIdentity",
        RowNotFound => "rowNotFound",
    }
    /// The `query.gridReadOnly.<reason>` i18n suffix.
    pub fn as_str;
}

impl ReadOnlyReason {
    /// React `gridReadOnlyMessageKey(reason)`.
    pub fn message_key(self) -> String {
        format!("query.gridReadOnly.{}", self.as_str())
    }
}

/// Parse one reason from the backend's snake/camel wire word. Unknown words
/// fall back to `unknownOrigin`, exactly the default the drawer uses while a
/// verdict is still unresolved.
pub fn parse_reason(raw: Option<&str>) -> Option<ReadOnlyReason> {
    let raw = raw?;
    let reason = match raw {
        "unknownOrigin" | "unknown_origin" => ReadOnlyReason::UnknownOrigin,
        "ambiguousOrigin" | "ambiguous_origin" => ReadOnlyReason::AmbiguousOrigin,
        "multiTable" | "multi_table" => ReadOnlyReason::MultiTable,
        "aggregate" => ReadOnlyReason::Aggregate,
        "distinct" => ReadOnlyReason::Distinct,
        "setOperation" | "set_operation" => ReadOnlyReason::SetOperation,
        "derivedSource" | "derived_source" => ReadOnlyReason::DerivedSource,
        "view" => ReadOnlyReason::View,
        "noPrimaryKey" | "no_primary_key" => ReadOnlyReason::NoPrimaryKey,
        "keyNotSelected" | "key_not_selected" => ReadOnlyReason::KeyNotSelected,
        "sessionReadOnly" | "session_read_only" => ReadOnlyReason::SessionReadOnly,
        "keyValueNull" | "key_value_null" => ReadOnlyReason::KeyValueNull,
        "duplicateIdentity" | "duplicate_identity" => ReadOnlyReason::DuplicateIdentity,
        "rowNotFound" | "row_not_found" => ReadOnlyReason::RowNotFound,
        _ => ReadOnlyReason::UnknownOrigin,
    };
    Some(reason)
}

/// React `UNJUDGED`: a result nobody judged yet is read-only.
pub fn unjudged() -> ServerEditability {
    ServerEditability {
        writable: false,
        identity_columns: Vec::new(),
        editable_columns: Vec::new(),
        reason: None,
    }
}

/// React `ServerEditability` (identity/editable columns reduced to names).
#[derive(Clone, Debug, Default)]
pub struct ServerEditability {
    pub writable: bool,
    pub identity_columns: Vec<String>,
    // consumer: the origin-channel column guard (not landed); remove when that channel opens.
    pub editable_columns: Vec<String>,
    pub reason: Option<ReadOnlyReason>,
}

/// React `resolveResultWriteBack`. The origin channel is closed in this build,
/// so only the narrow `verified` mapping or an explicit session-read-only
/// refusal can decide the verdict.
pub fn resolve_result_write_back(legacy_verified: bool, server: &ServerEditability) -> bool {
    if !server.writable && server.reason == Some(ReadOnlyReason::SessionReadOnly) {
        return false;
    }
    if legacy_verified {
        return true;
    }
    false // originChannelWritable is permanently false (release channel closed)
}

/// React `resolveRowAddressability`: a NULL key or a duplicate identity on the
/// page makes the row unaddressable, whatever channel granted the write.
pub fn resolve_row_addressability(
    identity_columns: &[String],
    rows: &[Vec<Value>],
    columns: &[ColumnMeta],
    row_index: usize,
) -> Option<ReadOnlyReason> {
    if row_index >= rows.len() {
        return Some(ReadOnlyReason::RowNotFound);
    }
    if identity_columns.is_empty() {
        return None;
    }
    let row = &rows[row_index];
    let mut values: Vec<&Value> = Vec::with_capacity(identity_columns.len());
    for identity in identity_columns {
        // React returns 'rowNotFound' when the identity column is not in the
        // result, and 'keyValueNull' when the row's value is missing/null.
        let Some(index) = columns.iter().position(|column| column.name == *identity) else {
            return Some(ReadOnlyReason::RowNotFound);
        };
        let Some(value) = row.get(index) else {
            return Some(ReadOnlyReason::KeyValueNull);
        };
        if value.is_null() {
            return Some(ReadOnlyReason::KeyValueNull);
        }
        values.push(value);
    }
    for (other_index, other) in rows.iter().enumerate() {
        if other_index == row_index {
            continue;
        }
        let same = identity_columns
            .iter()
            .enumerate()
            .all(|(position, identity)| {
                columns
                    .iter()
                    .position(|column| column.name == *identity)
                    .and_then(|index| other.get(index))
                    .is_some_and(|value| *value == *values[position])
            });
        if same {
            return Some(ReadOnlyReason::DuplicateIdentity);
        }
    }
    None
}

/// React `queryResultEditable`: non-query panels are always editable here; a
/// query result needs a granted write-back verdict.
pub fn query_result_editable(
    kind: PanelKind,
    result: Option<&StatementResult>,
    verdict: &ServerEditability,
) -> bool {
    if kind != PanelKind::Query {
        return true;
    }
    let Some(result) = result else {
        return false;
    };
    resolve_result_write_back(
        result
            .source
            .is_some_and(|source| source.writable_mapping_verified),
        verdict,
    )
}

/// React `queryReadOnlyReason` — the reason belongs to the drawer on this row.
pub fn query_read_only_reason(
    kind: PanelKind,
    result: Option<&StatementResult>,
    verdict: &ServerEditability,
    row_index: Option<usize>,
) -> Option<ReadOnlyReason> {
    if kind != PanelKind::Query {
        return None;
    }
    if !query_result_editable(kind, result, verdict) {
        return Some(verdict.reason.unwrap_or(ReadOnlyReason::UnknownOrigin));
    }
    let result = result?;
    let row_index = row_index?;
    resolve_row_addressability(
        &verdict.identity_columns,
        &result.rows,
        &result.columns,
        row_index,
    )
}

/// Resolve the exec the drawer must judge: exactly the focused pane's entry.
/// React reads only `paneKey(activePanel.id, resolveFocusedPaneId(...))` — a
/// missing entry means no row, never the default pane's row.
pub fn resolve_active_exec<'a>(
    panel_id: &str,
    focused_pane: Option<&str>,
    panes: &'a HashMap<String, QueryExec>,
) -> Option<&'a QueryExec> {
    let key = pane_key(panel_id, focused_pane);
    panes.get(&key)
}

/// React `useResizable` bounds for the AI sidebar.
pub fn clamp_sidebar_width(width: f32) -> f32 {
    width.clamp(240.0, 600.0)
}
