use std::collections::BTreeSet;

use datazen::services::value_search::{search_table_values, SearchMode, SearchTableValuesRequest};
use datazen_driver_api::{
    filters::{FilterCondition, FilterConnector, FilterOperator},
    ConnectionHandle, DatabaseDriver, Value,
};
use datazen_ui_api::native_navigator_objects::{Reply, ValueMatch, ValuePredicate};
use datazen_ui_api::resolve_cell_type;

use super::live_table_targets::TableTarget;

pub(super) async fn search(
    driver: &dyn DatabaseDriver,
    handle: &ConnectionHandle,
    table: &str,
    target: &TableTarget,
    mode: ValueMatch,
    value: &str,
    cell_types: &BTreeSet<&'static str>,
) -> Result<Reply, String> {
    let schema = driver
        .get_table_schema(handle, table, &target.database, target.schema.as_deref())
        .await
        .map_err(|_| "The selected table's columns could not be read.")?;
    let columns: Vec<_> = schema
        .columns
        .into_iter()
        .filter(|column| {
            cell_types.contains(resolve_cell_type(Some(&column.data_type), None).as_str())
        })
        .map(|column| column.name)
        .collect();
    if columns.is_empty() {
        return Ok(Reply::ValueMatches { count: 0, columns });
    }
    let mode = match mode {
        ValueMatch::Contains => SearchMode::Contains,
        ValueMatch::NotContains => SearchMode::NotContains,
        ValueMatch::Exact => SearchMode::Exact,
        ValueMatch::Prefix => SearchMode::Prefix,
        ValueMatch::Suffix => SearchMode::Suffix,
    };
    let result = search_table_values(
        driver,
        handle,
        &target.database,
        target.schema.as_deref(),
        &SearchTableValuesRequest {
            db_session_id: String::new(),
            table: table.to_owned(),
            columns,
            value: value.to_owned(),
            mode,
            database: Some(target.database.clone()),
            schema: target.schema.clone(),
        },
    )
    .await
    .map_err(|_| "The selected table could not be searched.")?;
    Ok(Reply::ValueMatches {
        count: result.matches,
        columns: result.searched_columns,
    })
}

pub(super) fn filters(search: ValuePredicate) -> Vec<FilterCondition> {
    let (operator, connector) = match search.mode {
        ValueMatch::Contains => (FilterOperator::Contains, FilterConnector::Or),
        ValueMatch::NotContains => (FilterOperator::NotContains, FilterConnector::And),
        ValueMatch::Exact => (FilterOperator::Eq, FilterConnector::Or),
        ValueMatch::Prefix => (FilterOperator::StartsWith, FilterConnector::Or),
        ValueMatch::Suffix => (FilterOperator::EndsWith, FilterConnector::Or),
    };
    search
        .columns
        .into_iter()
        .map(|column| FilterCondition {
            column,
            operator,
            value: Value::String(search.value.clone()),
            connector: Some(connector),
        })
        .collect()
}
