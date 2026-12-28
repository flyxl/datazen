//! Panel count strategy from `stores/tableData/countStrategy.ts` (T089).
//! The panel supplies the catalog estimate. All consumers use the UI API's
//! shared threshold policy and wire types.

use crate::table_data_connection_state::CountStrategy;

pub use datazen_ui_api::types::{RowCountMode, DEFAULT_ROW_COUNT_MODE};
pub const DEFAULT_ROW_COUNT_ESTIMATE_THRESHOLD: f64 =
    datazen_ui_api::types::DEFAULT_ROW_COUNT_ESTIMATE_THRESHOLD as f64;

/// The slice of a schema-store table this lookup reads.
#[derive(Clone, Debug, PartialEq)]
pub struct CatalogTable {
    pub name: String,
    pub schema: Option<String>,
    /// `null` / missing becomes "no prior". `NaN` is kept and the auto
    /// mode then declines (`Number.isFinite`).
    pub row_count: Option<f64>,
}

/// Settings the panel reads. `None` mode or threshold falls back to the
/// defaults (`??` in the React call).
#[derive(Clone, Debug, PartialEq)]
pub struct CountSettings {
    pub mode: Option<RowCountMode>,
    pub threshold: Option<f64>,
}

/// `TableChangeContext` fields the lookup uses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CountContext {
    pub table: String,
    pub schema: Option<String>,
}

/// `resolvePanelCountStrategy`. `tables` is
/// `getConnectionSchema(dbSessionId)?.tables`; `None` means no schema.
///
/// The return is `None` when the strategy is `undefined` (auto, and the
/// driver should decide).
pub fn resolve_panel_count_strategy(
    context: &CountContext,
    tables: Option<&[CatalogTable]>,
    settings: &CountSettings,
) -> Option<CountStrategy> {
    resolve_count_strategy(
        settings.mode.unwrap_or(DEFAULT_ROW_COUNT_MODE),
        settings
            .threshold
            .unwrap_or(DEFAULT_ROW_COUNT_ESTIMATE_THRESHOLD),
        catalog_row_count(context, tables),
    )
}

/// `catalogRowCount`. First table whose name matches and whose schema is
/// compatible: a missing schema on either side matches anything.
pub fn catalog_row_count(context: &CountContext, tables: Option<&[CatalogTable]>) -> Option<f64> {
    let tables = tables?;
    let found = tables.iter().find(|info| {
        info.name == context.table && schemas_compatible(&context.schema, &info.schema)
    })?;
    found.row_count
}

/// Evaluate a panel or load request with the shared count policy.
pub fn resolve_count_strategy(
    mode: RowCountMode,
    threshold: f64,
    known_row_count: Option<f64>,
) -> Option<CountStrategy> {
    datazen_ui_api::resolve_count_strategy(&datazen_ui_api::CountStrategyInput {
        mode,
        threshold,
        known_row_count,
    })
}

fn schemas_compatible(context_schema: &Option<String>, info_schema: &Option<String>) -> bool {
    schema_missing(context_schema) || schema_missing(info_schema) || context_schema == info_schema
}

/// JS falsy: `undefined`, `null`, `""`.
fn schema_missing(schema: &Option<String>) -> bool {
    match schema {
        None => true,
        Some(value) => value.is_empty(),
    }
}
