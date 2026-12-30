use crate::{DIALECT_FILTER_OPERATORS, SHARED_FILTER_OPERATORS};

use super::types::{NamedView, PortFilterCondition, TableStateForView, ViewFilterReadout};

pub struct ViewFromTableStateOptions<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub is_default: bool,
    pub now: &'a str,
}

pub fn view_from_table_state(
    state: &TableStateForView,
    options: &ViewFromTableStateOptions<'_>,
) -> NamedView {
    NamedView {
        id: options.id.to_owned(),
        name: options.name.to_owned(),
        scope: state.scope.clone(),
        filters: state.filters.clone(),
        filter_logic: state.filter_logic.clone(),
        raw_where: state.raw_where.clone(),
        sorts: state.sorts.clone(),
        visible_columns: state.visible_columns.clone(),
        column_order: state.column_order.clone(),
        is_default: options.is_default,
        created_at: options.now.to_owned(),
        updated_at: None,
    }
}

fn filter_operator(id: &str) -> Option<crate::FilterOperator> {
    SHARED_FILTER_OPERATORS
        .iter()
        .chain(DIALECT_FILTER_OPERATORS)
        .copied()
        .find(|known| known.as_str() == id)
}

pub fn is_host_filter_operator(operator: &str) -> bool {
    filter_operator(operator).is_some()
}

pub fn read_view_filters(conditions: &[PortFilterCondition]) -> ViewFilterReadout {
    let mut readout = ViewFilterReadout::default();
    for condition in conditions {
        let Some(operator) = filter_operator(&condition.operator) else {
            if !readout.unknown_operators.contains(&condition.operator) {
                readout.unknown_operators.push(condition.operator.clone());
            }
            continue;
        };
        readout.filters.push(crate::FilterCondition {
            column: condition.column.clone(),
            operator,
            value: condition.value.clone(),
            connector: condition.connector,
        });
    }
    readout
}
