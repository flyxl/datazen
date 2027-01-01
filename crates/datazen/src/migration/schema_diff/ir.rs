//! Schema Diff IR: convert snapshots into dialect-neutral operations.

use super::{compare::diff_indexes, operations::MigrationOperation, types::ColumnChange};
use datazen_driver_api::TypeNormalizer;
use datazen_driver_api::{ForeignKeyDeferrability, ForeignKeyInfo, TableSchema};

pub fn diff_to_operations(
    table: &str,
    source: &TableSchema,
    target: &TableSchema,
    normalizer: Option<&dyn TypeNormalizer>,
) -> Vec<MigrationOperation> {
    let diff = super::compare::diff_table_schemas(table, source, target, normalizer);
    let mut ops = Vec::new();

    let is_new_table = target.columns.is_empty() && !source.columns.is_empty();

    if is_new_table {
        ops.push(MigrationOperation::CreateTable {
            table: table.into(),
            columns: source
                .columns
                .iter()
                .map(super::compare::column_snapshot)
                .collect(),
            primary_keys: source.effective_primary_keys(),
            table_options: source.table_options.clone(),
        });
    } else if source.columns.is_empty() && !target.columns.is_empty() {
        // A missing desired table is represented explicitly so a target-only
        // table cannot be reduced to a sequence of column drops. The renderer
        // emits plain DROP TABLE without CASCADE; the deploy gate therefore
        // requires destructive approval and never advertises DDL rollback.
        ops.push(MigrationOperation::DropTable {
            table: table.into(),
        });
        return ops;
    } else {
        for c in diff.missing_on_target {
            ops.push(MigrationOperation::AddColumn {
                table: table.into(),
                column: c,
            });
        }
        for c in diff.extra_on_target {
            ops.push(MigrationOperation::DropColumn {
                table: table.into(),
                column: c,
            });
        }
        for c in diff.changed {
            for change in c.changes {
                let op = match change {
                    ColumnChange::DataType => MigrationOperation::AlterColumnType {
                        table: table.into(),
                        column: c.name.clone(),
                        from: c.target.data_type.clone(),
                        to: c.source.data_type.clone(),
                    },
                    ColumnChange::Nullable => MigrationOperation::SetNullable {
                        table: table.into(),
                        column: c.name.clone(),
                        nullable: c.source.nullable,
                    },
                    ColumnChange::Default => MigrationOperation::SetDefault {
                        table: table.into(),
                        column: c.name.clone(),
                        from: c.target.default_value.clone(),
                        to: c.source.default_value.clone(),
                    },
                    ColumnChange::Comment => MigrationOperation::SetComment {
                        table: table.into(),
                        column: c.name.clone(),
                        from: c.target.comment.clone(),
                        to: c.source.comment.clone(),
                    },
                    ColumnChange::AutoIncrement => MigrationOperation::SetAutoIncrement {
                        table: table.into(),
                        column: c.name.clone(),
                        from: c.target.is_auto_increment,
                        to: c.source.is_auto_increment,
                    },
                    // Column-level PK flag; table-level ops come from effective_primary_keys diff below.
                    ColumnChange::PrimaryKey => continue,
                };
                ops.push(op);
            }
        }

        let source_pks = source.effective_primary_keys();
        let target_pks = target.effective_primary_keys();
        if source_pks != target_pks {
            if !target_pks.is_empty() {
                ops.push(MigrationOperation::DropPrimaryKey {
                    table: table.into(),
                    columns: target_pks,
                });
            }
            if !source_pks.is_empty() {
                ops.push(MigrationOperation::AddPrimaryKey {
                    table: table.into(),
                    columns: source_pks,
                });
            }
        }
    }

    let indexes = diff_indexes(source, target);
    for index in indexes.missing_on_target {
        ops.push(MigrationOperation::CreateIndex {
            table: table.into(),
            index,
        });
    }
    for index in indexes.extra_on_target {
        ops.push(MigrationOperation::DropIndex {
            table: table.into(),
            index,
        });
    }

    let source_by_name = source
        .foreign_keys
        .iter()
        .map(|foreign_key| (foreign_key.name.as_str(), foreign_key))
        .collect::<std::collections::HashMap<_, _>>();
    let target_by_name = target
        .foreign_keys
        .iter()
        .map(|foreign_key| (foreign_key.name.as_str(), foreign_key))
        .collect::<std::collections::HashMap<_, _>>();

    for (name, source_foreign_key) in &source_by_name {
        match target_by_name.get(name) {
            None => ops.push(MigrationOperation::AddForeignKey {
                table: table.into(),
                foreign_key: (*source_foreign_key).clone(),
            }),
            Some(target_foreign_key)
                if !foreign_key_definition_equal(source_foreign_key, target_foreign_key) =>
            {
                ops.push(MigrationOperation::DropForeignKey {
                    table: table.into(),
                    foreign_key: (*target_foreign_key).clone(),
                });
                ops.push(MigrationOperation::AddForeignKey {
                    table: table.into(),
                    foreign_key: (*source_foreign_key).clone(),
                });
            }
            Some(_) => {}
        }
    }

    for (name, target_foreign_key) in &target_by_name {
        if !source_by_name.contains_key(name) {
            ops.push(MigrationOperation::DropForeignKey {
                table: table.into(),
                foreign_key: (*target_foreign_key).clone(),
            });
        }
    }

    for constraint in &diff.missing_check_constraints {
        ops.push(MigrationOperation::AddCheckConstraint {
            table: table.into(),
            constraint: datazen_driver_api::CheckConstraint {
                name: constraint.name.clone(),
                expression: constraint.expression.clone(),
            },
        });
    }
    for constraint in &diff.extra_check_constraints {
        ops.push(MigrationOperation::DropCheckConstraint {
            table: table.into(),
            constraint: datazen_driver_api::CheckConstraint {
                name: constraint.name.clone(),
                expression: constraint.expression.clone(),
            },
        });
    }

    if !is_new_table {
        if let Some(table_options) = diff.table_options {
            ops.push(MigrationOperation::SetTableOptions {
                table: table.into(),
                from: table_options.target,
                to: table_options.source,
            });
        }
    }

    ops
}

fn foreign_key_definition_equal(left: &ForeignKeyInfo, right: &ForeignKeyInfo) -> bool {
    left.columns == right.columns
        && left.referenced_table == right.referenced_table
        && left.referenced_columns == right.referenced_columns
        && normalize_action(&left.on_update) == normalize_action(&right.on_update)
        && normalize_action(&left.on_delete) == normalize_action(&right.on_delete)
        && left.deferrability != ForeignKeyDeferrability::Unknown
        && left.deferrability == right.deferrability
}

fn normalize_action(action: &str) -> String {
    let normalized = action.trim().to_ascii_uppercase();
    if normalized.is_empty() {
        "NO ACTION".into()
    } else {
        normalized
    }
}

#[cfg(test)]
mod tests;
