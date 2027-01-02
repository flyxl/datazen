
mod scope;

use crate::cell_types::{resolve_cell_type, CellTypeHints};
#[cfg(test)]
use crate::cell_types::{CellType, CellTypeMatch, CellTypeRule};
use crate::connection_types::{ColumnSchema, Value};
use crate::filter_types::{FilterCondition, FilterConnector, FilterOperator};
pub use scope::{ValueSearchTypeGroup, ValueSearchTypeScope};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AnyColumnExpansion {
    pub conditions: Vec<FilterCondition>,
    pub searchable_columns: Vec<String>,
    pub skipped_columns: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AnyColumnFilterOptions {
    pub groups: Vec<ValueSearchTypeGroup>,
    pub hints: Option<CellTypeHints>,
}

fn scope_for_groups(groups: &[ValueSearchTypeGroup]) -> ValueSearchTypeScope {
    if groups.is_empty() {
        ValueSearchTypeScope::Text
    } else if groups.contains(&ValueSearchTypeGroup::Number)
        && groups.contains(&ValueSearchTypeGroup::Datetime)
    {
        ValueSearchTypeScope::TextNumberDatetime
    } else if groups.contains(&ValueSearchTypeGroup::Number) {
        ValueSearchTypeScope::TextNumber
    } else {
        ValueSearchTypeScope::TextDatetime
    }
}

pub fn expand_any_column_filter(
    columns: &[ColumnSchema],
    value: &str,
    options: &AnyColumnFilterOptions,
) -> AnyColumnExpansion {
    let searchable = scope::cell_types_for_scope(scope_for_groups(&options.groups));
    let trimmed = value.trim();
    let mut conditions = Vec::new();
    let mut searchable_columns = Vec::new();
    let mut skipped_columns = Vec::new();

    for column in columns {
        let cell_type = resolve_cell_type(Some(&column.data_type), options.hints.as_ref());
        if !searchable.contains(&cell_type) {
            skipped_columns.push(column.name.clone());
            continue;
        }
        searchable_columns.push(column.name.clone());
        if trimmed.is_empty() {
            continue;
        }
        conditions.push(FilterCondition {
            column: column.name.clone(),
            operator: FilterOperator::Contains,
            value: Some(Value::String(trimmed.to_owned())),
            connector: if conditions.is_empty() {
                None
            } else {
                Some(FilterConnector::Or)
            },
        });
    }

    AnyColumnExpansion {
        conditions,
        searchable_columns,
        skipped_columns,
    }
}

#[cfg(test)]
mod tests;
