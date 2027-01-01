//! Shared structured scope for the native comparison and React-compatible profiles.
use datazen::migration::data_sync::SyncSourceFilter;
use datazen_ui_api::{
    native_transfer_scope::{Condition, Predicate, Recordset, SourceSelection},
    FilterConnector,
};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Scope {
    #[serde(default)]
    filters: Vec<Condition>,
    #[serde(default = "conjunction")]
    logic: FilterConnector,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    recordset: Option<Recordset>,
}

fn conjunction() -> FilterConnector {
    FilterConnector::And
}

pub(crate) fn to_core(
    selection: &SourceSelection,
) -> Result<Option<SyncSourceFilter>, serde_json::Error> {
    let (filters, logic) = selection.predicate.as_ref().map_or_else(
        || (Vec::new(), conjunction()),
        |predicate| (predicate.filters.clone(), predicate.logic),
    );
    if filters.is_empty() && selection.recordset.is_none() {
        return Ok(None);
    }
    serde_json::to_value(Scope {
        filters,
        logic,
        recordset: selection.recordset.clone(),
    })
    .map(SyncSourceFilter)
    .map(Some)
}

pub(crate) fn from_core(
    filter: Option<SyncSourceFilter>,
) -> Result<SourceSelection, serde_json::Error> {
    let Some(filter) = filter else {
        return Ok(SourceSelection::default());
    };
    let Scope {
        filters,
        logic,
        recordset,
    } = serde_json::from_value(filter.0)?;
    Ok(SourceSelection {
        predicate: (!filters.is_empty()).then_some(Predicate { filters, logic }),
        recordset,
    })
}

#[cfg(test)]
#[path = "scope/tests.rs"]
mod tests;
