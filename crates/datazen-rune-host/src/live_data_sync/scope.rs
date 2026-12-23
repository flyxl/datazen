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
mod tests {
    use super::*;

    #[test]
    fn react_profile_preserves_structured_scope_and_exact_numbers() {
        let saved = SyncSourceFilter(serde_json::json!({
            "filters": [{ "column": "active", "operator": "eq", "value": true }],
            "logic": "or",
            "recordset": {
                "orderBy": "id",
                "start": { "value": 9_007_199_254_740_993_u64, "inclusive": false },
                "limit": 10
            },
        }));
        let native = from_core(Some(saved)).unwrap();
        let serialized = to_core(&native).unwrap().unwrap();
        assert_eq!(
            serialized.0["recordset"]["start"]["value"],
            9_007_199_254_740_993_u64
        );
        assert_eq!(serialized.0["logic"], "or");
        assert_eq!(from_core(Some(serialized)).unwrap(), native);
    }
}
