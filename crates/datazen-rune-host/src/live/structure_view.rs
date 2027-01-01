//! Consume driver schema facts into the mounted, immutable structure view.
//!
//! Callers retain attachment admission and decide whether FK rules can be
//! used. DDL remains the existing driver command boundary.

use super::live_table_targets::TableTarget;
use datazen_driver_api::{
    ColumnSchema, ConnectionHandle, DatabaseDriver, ForeignKeyInfo, IndexInfo, TableSchema,
};
use datazen_ui_api::{
    ColumnSpec, ForeignKeySpec, IndexSpec, NativeForeignKeyActions, StructureColumnDetail,
    TableStructure,
};

pub(super) fn column(value: ColumnSchema) -> ColumnSpec {
    ColumnSpec {
        name: value.name,
        sql_type: value.data_type,
        nullable: value.nullable,
    }
}

pub(super) fn index(value: IndexInfo) -> IndexSpec {
    IndexSpec {
        name: value.name,
        columns: value.columns,
        unique: value.is_unique,
        index_type: (!value.index_type.trim().is_empty()).then_some(value.index_type),
        primary: Some(value.is_primary),
    }
}

pub(super) fn foreign_key(value: ForeignKeyInfo) -> ForeignKeySpec {
    ForeignKeySpec {
        name: value.name,
        columns: value.columns,
        target_table: value.referenced_table,
        target_columns: value.referenced_columns,
    }
}

pub(super) fn project(
    schema: TableSchema,
    ddl: String,
    collect_fk_actions: bool,
) -> (TableStructure, Vec<NativeForeignKeyActions>) {
    let primary_keys = schema.effective_primary_keys();
    let (columns, column_details) = schema
        .columns
        .into_iter()
        .map(|mut value| {
            let detail = StructureColumnDetail {
                name: value.name.clone(),
                default_value: value.default_value.take(),
                comment: value.comment.take(),
                auto_increment: value.is_auto_increment,
            };
            (column(value), detail)
        })
        .unzip();
    let mut primary_index_names = Vec::new();
    let indexes = schema
        .indexes
        .into_iter()
        .map(|value| {
            if value.is_primary {
                primary_index_names.push(value.name.clone());
            }
            index(value)
        })
        .collect();
    let mut actions = Vec::new();
    let foreign_keys = schema
        .foreign_keys
        .into_iter()
        .map(|value| {
            let rules = collect_fk_actions.then(|| {
                (
                    known_fk_action(&value.on_update),
                    known_fk_action(&value.on_delete),
                )
            });
            let key = foreign_key(value);
            if let Some((on_update, on_delete)) = rules {
                actions.push(NativeForeignKeyActions {
                    key: key.clone(),
                    on_update,
                    on_delete,
                });
            }
            key
        })
        .collect();

    (
        TableStructure {
            ddl,
            columns,
            column_details,
            column_error: None,
            primary_keys,
            indexes,
            primary_index_names,
            foreign_keys,
        },
        actions,
    )
}

fn known_fk_action(raw: &str) -> Option<String> {
    let rule = raw.trim();
    [
        "NO ACTION",
        "RESTRICT",
        "CASCADE",
        "SET NULL",
        "SET DEFAULT",
    ]
    .iter()
    .any(|action| rule.eq_ignore_ascii_case(action))
    .then(|| rule.to_owned())
}

pub(super) async fn relation_ddl(
    driver: &dyn DatabaseDriver,
    handle: &ConnectionHandle,
    table: &str,
    target: &TableTarget,
    kind: &str,
) -> String {
    let mut input = serde_json::json!({
        "kind": kind, "name": table, "database": target.database, "schema": target.schema,
    });
    if kind == "view" {
        input["fullDefinition"] = serde_json::Value::Bool(true);
    }
    driver
        .execute_command(handle, "get_object_ddl", input)
        .await
        .ok()
        .and_then(|result| result.data["ddl"].as_str().map(str::to_owned))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests;
