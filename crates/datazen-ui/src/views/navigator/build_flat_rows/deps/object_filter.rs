use super::super::inputs::{ConnectionSnapshot, TableInfo, TableType};
pub use datazen_ui_api::{
    is_system_database_name, is_system_schema_name, should_show_database, should_show_schema,
    ObjectFilterPrefs,
};
use datazen_ui_api::{object_filter_from_options, NameWildcard};
use serde_json::Value;

pub fn get_object_filter(conn: &ConnectionSnapshot) -> ObjectFilterPrefs {
    object_filter_from_options(conn.options.as_ref().and_then(Value::as_object))
}

pub fn match_name_pattern(name: &str, pattern: &str) -> bool {
    NameWildcard::WholeName.matches(name, pattern)
}

pub fn matches_table_name_filter(name: &str, filter: &ObjectFilterPrefs) -> bool {
    NameWildcard::WholeName.accepts(name, filter)
}

pub fn filter_table_items<'a>(
    items: impl IntoIterator<Item = &'a TableInfo>,
    filter: &ObjectFilterPrefs,
) -> Vec<TableInfo> {
    items
        .into_iter()
        .filter(|item| table_item_matches(item, filter))
        .cloned()
        .collect()
}

pub(crate) fn table_item_matches(item: &TableInfo, filter: &ObjectFilterPrefs) -> bool {
    !(filter.hide_system_schemas == Some(true) && item.table_type == TableType::SystemTable)
        && item
            .schema
            .as_deref()
            .is_none_or(|name| should_show_schema(name, filter))
        && matches_table_name_filter(&item.name, filter)
}
