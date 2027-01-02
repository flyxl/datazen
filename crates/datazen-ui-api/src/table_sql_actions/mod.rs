#[cfg(test)]
mod tests;

use crate::{DatabaseRegistry, TableSqlActionKind};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableContext {
    pub connection_id: String,
    pub db_session_id: String,
    pub database_type: String,
    pub database: String,
    pub schema: Option<String>,
    pub table_name: String,
}

pub fn quote_table_identifier(context: &TableContext, registry: &DatabaseRegistry) -> String {
    [context.schema.as_deref(), Some(context.table_name.as_str())]
        .into_iter()
        .flatten()
        .filter(|segment| !segment.is_empty())
        .map(|segment| crate::escape_ident(segment, Some(&context.database_type), registry))
        .collect::<Vec<_>>()
        .join(".")
}

pub fn build_safe_table_sql_template(
    context: &TableContext,
    action: TableSqlActionKind,
    registry: &DatabaseRegistry,
) -> Option<String> {
    let quoted_table = quote_table_identifier(context, registry);
    match action {
        TableSqlActionKind::OpenData => None,
        TableSqlActionKind::Select => Some(format!("SELECT * FROM {quoted_table};")),
        TableSqlActionKind::Insert => Some(format!(
            "INSERT INTO {quoted_table} /* driver-generated columns and values */;"
        )),
        TableSqlActionKind::Update => Some(format!(
            "UPDATE {quoted_table} SET /* driver-generated assignments */ WHERE /* driver-generated predicate */;"
        )),
        TableSqlActionKind::Ddl => Some(format!(
            "/* Driver-generated DDL for {quoted_table}; use the existing DDL command. */"
        )),
    }
}

pub fn build_no_primary_key_edit_template(
    context: &TableContext,
    registry: &DatabaseRegistry,
) -> String {
    let quoted_table = quote_table_identifier(context, registry);
    [
        "-- This table has no primary key: the grid cannot safely address a row.",
        "-- Select the rows first, then write the UPDATE/DELETE against the same predicate.",
        &format!("SELECT * FROM {quoted_table} WHERE /* e.g. id = 123 */;"),
    ]
    .join("\n")
}
