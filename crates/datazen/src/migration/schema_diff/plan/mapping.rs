//! Map source column types and safely stage cross-dialect default changes.

use super::defaults::{
    apply_mysql_boolean_default_mapping, is_postgres_boolean_type, mapped_mysql_boolean_default,
    resolve_type,
};
use super::PlanOptions;
use super::super::types::{normalize_dialect, PlanRequirement};
use datazen_driver_api::TableSchema;
use std::collections::HashSet;

pub(super) fn apply_type_mapping(
    op: &mut super::super::operations::MigrationOperation,
    opts: &PlanOptions<'_>,
    table: &str,
    source_schema: &TableSchema,
    source_dialect: &str,
    target_dialect: &str,
    requirements: &mut Vec<PlanRequirement>,
) -> bool {
    let operation_key = op.key();
    let translate_mysql_boolean_defaults = opts.cross_dialect
        && normalize_dialect(source_dialect) == "mysql"
        && normalize_dialect(target_dialect) == "postgresql";
    match op {
        super::super::operations::MigrationOperation::AddColumn { column, .. } => {
            let source_type = column.data_type.clone();
            match resolve_type(opts, table, &column.name, &column.data_type) {
                Ok(ty) => {
                    if let Err(reason) = apply_mysql_boolean_default_mapping(
                        column,
                        &source_type,
                        &ty,
                        translate_mysql_boolean_defaults,
                    ) {
                        requirements.push(PlanRequirement::Unsupported {
                            operation: operation_key.clone(),
                            reason,
                        });
                        return false;
                    }
                    column.data_type = ty;
                }
                Err(reason) => {
                    requirements.push(PlanRequirement::Unsupported {
                        operation: operation_key.clone(),
                        reason,
                    });
                    return false;
                }
            }
        }
        super::super::operations::MigrationOperation::CreateTable { columns, .. } => {
            for column in columns {
                let source_type = column.data_type.clone();
                match resolve_type(opts, table, &column.name, &column.data_type) {
                    Ok(ty) => {
                        if let Err(reason) = apply_mysql_boolean_default_mapping(
                            column,
                            &source_type,
                            &ty,
                            translate_mysql_boolean_defaults,
                        ) {
                            requirements.push(PlanRequirement::Unsupported {
                                operation: operation_key.clone(),
                                reason,
                            });
                            return false;
                        }
                        column.data_type = ty;
                    }
                    Err(reason) => {
                        requirements.push(PlanRequirement::Unsupported {
                            operation: operation_key.clone(),
                            reason,
                        });
                        return false;
                    }
                }
            }
        }
        super::super::operations::MigrationOperation::AlterColumnType { column, to, .. } => {
            match resolve_type(opts, table, column, to) {
                Ok(ty) => *to = ty,
                Err(reason) => {
                    requirements.push(PlanRequirement::Unsupported {
                        operation: operation_key.clone(),
                        reason,
                    });
                    return false;
                }
            }
        }
        super::super::operations::MigrationOperation::SetDefault { column, to, .. }
            if translate_mysql_boolean_defaults && to.is_some() =>
        {
            if let Some(source_column) = source_schema
                .columns
                .iter()
                .find(|source_column| source_column.name == *column)
            {
                match resolve_type(opts, table, column, &source_column.data_type) {
                    Ok(target_type) => {
                        let source_type = source_column.data_type.clone();
                        let mut default_column = super::super::types::ColumnSnapshot {
                            name: source_column.name.clone(),
                            data_type: source_type.clone(),
                            nullable: source_column.nullable,
                            default_value: to.clone(),
                            comment: source_column.comment.clone(),
                            is_primary_key: source_column.is_primary_key,
                            is_auto_increment: source_column.is_auto_increment,
                        };
                        if let Err(reason) = apply_mysql_boolean_default_mapping(
                            &mut default_column,
                            &source_type,
                            &target_type,
                            translate_mysql_boolean_defaults,
                        ) {
                            requirements.push(PlanRequirement::Unsupported {
                                operation: operation_key.clone(),
                                reason,
                            });
                            return false;
                        }
                        *to = default_column.default_value;
                    }
                    Err(reason) => {
                        requirements.push(PlanRequirement::Unsupported {
                            operation: operation_key.clone(),
                            reason,
                        });
                        return false;
                    }
                }
            } else {
                requirements.push(PlanRequirement::Unsupported {
                    operation: operation_key.clone(),
                    reason: format!(
                        "Cannot safely translate MySQL default on column `{column}` because source metadata is missing"
                    ),
                });
                return false;
            }
        }
        _ => {}
    }
    true
}

/// PostgreSQL cannot always cast an existing default while changing a column
/// type. For MySQL→PostgreSQL boolean mappings, make the transition explicit:
/// drop the current default, change the type, then install the mapped source
/// default. This also normalizes defaults whose raw source/target text matches
/// (for example MySQL `1` versus PostgreSQL integer `1`).
pub(super) fn stage_mysql_boolean_type_change_defaults(
    operations: &mut Vec<super::super::operations::MigrationOperation>,
    source_schema: &TableSchema,
    target_schema: &TableSchema,
    source_dialect: &str,
    target_dialect: &str,
    requirements: &mut Vec<PlanRequirement>,
) {
    use super::super::operations::MigrationOperation;

    if normalize_dialect(source_dialect) != "mysql"
        || normalize_dialect(target_dialect) != "postgresql"
    {
        return;
    }

    let type_changes = operations
        .iter()
        .filter_map(|op| match op {
            MigrationOperation::AlterColumnType {
                table, column, to, ..
            } if is_postgres_boolean_type(to) => Some((table.clone(), column.clone(), to.clone())),
            _ => None,
        })
        .collect::<Vec<_>>();
    if type_changes.is_empty() {
        return;
    }

    let mut staged = Vec::new();
    let mut staged_columns = HashSet::new();
    let mut unsupported_columns = HashSet::new();

    for (table, column, target_type) in type_changes {
        let operation_key = format!("column:{table}.{column}");
        if requirements.iter().any(|requirement| {
            matches!(requirement,
                PlanRequirement::Unsupported { operation, .. } if operation == &operation_key)
        }) {
            unsupported_columns.insert((table, column));
            continue;
        }

        let Some(source_column) = source_schema
            .columns
            .iter()
            .find(|source_column| source_column.name == column)
        else {
            requirements.push(PlanRequirement::Unsupported {
                operation: operation_key,
                reason: "Cannot safely map PostgreSQL boolean default because the source column metadata is missing".into(),
            });
            unsupported_columns.insert((table, column));
            continue;
        };
        let Some(target_column) = target_schema
            .columns
            .iter()
            .find(|target_column| target_column.name == column)
        else {
            requirements.push(PlanRequirement::Unsupported {
                operation: operation_key,
                reason: "Cannot safely stage PostgreSQL boolean type change because the target column metadata is missing".into(),
            });
            unsupported_columns.insert((table, column));
            continue;
        };

        let desired_default = match source_column.default_value.as_deref() {
            None => None,
            Some(default) => match mapped_mysql_boolean_default(
                &source_column.data_type,
                &target_type,
                default,
                true,
            ) {
                Ok(mapped) => Some(mapped.unwrap_or(default).to_string()),
                Err(()) => {
                    requirements.push(PlanRequirement::Unsupported {
                        operation: operation_key,
                        reason: format!(
                            "Cannot safely translate MySQL default `{default}` on column `{column}` for PostgreSQL type `{target_type}`"
                        ),
                    });
                    unsupported_columns.insert((table, column));
                    continue;
                }
            },
        };

        if let Some(current_default) = &target_column.default_value {
            staged.push(MigrationOperation::SetDefault {
                table: table.clone(),
                column: column.clone(),
                from: Some(current_default.clone()),
                to: None,
            });
        }
        if let Some(default) = desired_default {
            staged.push(MigrationOperation::SetDefault {
                table: table.clone(),
                column: column.clone(),
                from: None,
                to: Some(default),
            });
        }
        staged_columns.insert((table, column));
    }

    operations.retain(|op| match op {
        MigrationOperation::AlterColumnType { table, column, .. } => {
            !unsupported_columns.contains(&(table.clone(), column.clone()))
        }
        MigrationOperation::SetDefault { table, column, .. } => {
            !staged_columns.contains(&(table.clone(), column.clone()))
                && !unsupported_columns.contains(&(table.clone(), column.clone()))
        }
        _ => true,
    });
    operations.extend(staged);
}
