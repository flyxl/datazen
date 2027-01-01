//! Plan and validate changes to a single source/target table pair.

use super::defaults::strip_dialect_specific_defaults;
use super::mapping::{apply_type_mapping, stage_mysql_boolean_type_change_defaults};
use super::PlanOptions;
use super::super::types::{
    normalize_dialect, rendered_risk, resolve_table_for_dialect, ColumnSnapshot, PlanRequirement,
    PlanStatement, StatementRisk,
};
use datazen_driver_api::{SchemaMigration, TableSchema};
use std::collections::{HashMap, HashSet};

fn is_narrowing_nullability(src_nullable: bool, tgt_nullable: bool) -> bool {
    // Deploy makes target match source: going from nullable→NOT NULL is narrowing.
    !src_nullable && tgt_nullable
}

fn integer_rank(ty: &str) -> Option<u8> {
    let base = ty.split('(').next()?.trim();
    match base {
        "bigint" | "int8" => Some(4),
        "int" | "integer" | "int4" | "mediumint" => Some(3),
        "smallint" | "int2" => Some(2),
        "tinyint" | "int1" => Some(1),
        _ => None,
    }
}

fn effective_risk(
    op: &super::super::operations::MigrationOperation,
    destructive_narrowing: &HashSet<String>,
) -> StatementRisk {
    if destructive_narrowing.contains(&op.key()) {
        StatementRisk::Destructive
    } else {
        op.risk()
    }
}

pub(super) fn plan_single_table(
    table: &str,
    src: &TableSchema,
    tgt: &TableSchema,
    source_dialect: &str,
    target_dialect: &str,
    opts: &PlanOptions<'_>,
    statements: &mut Vec<PlanStatement>,
    warnings: &mut Vec<String>,
    requirements: &mut Vec<super::super::types::PlanRequirement>,
    migration_layout_blocked: &mut bool,
) {
    let table = match datazen_driver_api::validate_migration_identifier(table) {
        Ok(value) => value,
        Err(reason) => {
            requirements.push(super::super::types::PlanRequirement::Unsupported {
                operation: table.to_string(),
                reason: format!("Invalid target table identifier: {reason}"),
            });
            return;
        }
    };

    let Some(driver) = datazen_driver_api::create_driver(target_dialect) else {
        requirements.push(super::super::types::PlanRequirement::Unsupported {
            operation: table.to_string(),
            reason: format!("No registered driver for target database: {target_dialect}"),
        });
        return;
    };
    // Structural-migration rules are read through the narrow migration
    // contract; the driver's execution surface stays out of planning.
    let migration = datazen_driver_api::LegacySchemaMigration::new(driver.as_ref());

    let normalizer = if opts.cross_dialect {
        None
    } else {
        migration.type_normalizer()
    };
    let normalizer_ref = normalizer.as_deref();
    let mut operations = super::super::ir::diff_to_operations(table, src, tgt, normalizer_ref);

    if !operations.is_empty() {
        if let Some(reason) = table_migration_blocker_reason(src, tgt) {
            requirements.push(PlanRequirement::Unsupported {
                operation: format!("table:{table}"),
                reason,
            });
            *migration_layout_blocked = true;
            return;
        }
    }

    // Type mapping belongs at the boundary between source snapshot and target driver.
    // The IR remains dialect-neutral; only replace types before rendering.
    if opts.type_mapper.is_some() {
        operations.retain_mut(|op| {
            apply_type_mapping(
                op,
                opts,
                table,
                src,
                source_dialect,
                target_dialect,
                requirements,
            )
        });
    }

    stage_mysql_boolean_type_change_defaults(
        &mut operations,
        src,
        tgt,
        source_dialect,
        target_dialect,
        requirements,
    );

    // Cross-dialect: strip source-dialect-specific defaults before rendering.
    if opts.cross_dialect {
        operations.retain_mut(|op| strip_dialect_specific_defaults(op, warnings, requirements));
        operations.retain(|op| {
            if matches!(op, super::super::operations::MigrationOperation::SetTableOptions { .. }) {
                warnings.push(format!(
                    "Skipped cross-dialect table options for {}: target engine, character set, and table comment remain unchanged.",
                    op.key()
                ));
                false
            } else if matches!(
                op,
                super::super::operations::MigrationOperation::AddCheckConstraint { .. }
                    | super::super::operations::MigrationOperation::DropCheckConstraint { .. }
            ) {
                requirements.push(PlanRequirement::Unsupported {
                    operation: op.key(),
                    reason: "CHECK expressions are dialect-specific; compare and migrate them on the same database family".into(),
                });
                false
            } else {
                true
            }
        });
    }

    let mut destructive_narrowing = HashSet::new();
    for op in &operations {
        match op {
            super::super::operations::MigrationOperation::AlterColumnType {
                table,
                column,
                from,
                to,
            } => {
                let desired = ColumnSnapshot {
                    name: column.clone(),
                    data_type: to.clone(),
                    nullable: true,
                    default_value: None,
                    comment: None,
                    is_primary_key: false,
                    is_auto_increment: false,
                };
                let current = ColumnSnapshot {
                    name: column.clone(),
                    data_type: from.clone(),
                    nullable: true,
                    default_value: None,
                    comment: None,
                    is_primary_key: false,
                    is_auto_increment: false,
                };
                if is_type_narrowing(&desired, &current) {
                    destructive_narrowing.insert(op.key());
                    warnings.push(format!(
                        "Type change on {table}.{column} from {from} to {to} may truncate existing data"
                    ));
                }
            }
            super::super::operations::MigrationOperation::SetNullable {
                table,
                column,
                nullable,
            } if is_narrowing_nullability(*nullable, !nullable) => {
                destructive_narrowing.insert(op.key());
                warnings.push(format!(
                    "Setting {table}.{column} to NOT NULL may fail if existing rows contain NULL"
                ));
            }
            _ => {}
        }
    }

    let all_operations = operations.clone();

    // Safety policy is domain-level: destructive operations require explicit approval.
    operations.retain(|op| {
        if !opts.allow_destructive
            && effective_risk(op, &destructive_narrowing) == StatementRisk::Destructive
        {
            warnings.push(format!("Skipped destructive operation {}", op.key()));
            false
        } else {
            true
        }
    });

    // Adding a NOT NULL column without a source default would fail for existing rows.
    // Do not invent a business value. Add it nullable and require explicit backfill.
    for op in &mut operations {
        if let super::super::operations::MigrationOperation::AddColumn { table, column } = op {
            if !column.nullable && column.default_value.is_none() {
                column.nullable = true;
                requirements.push(super::super::types::PlanRequirement::Backfill {
                    table: table.clone(),
                    column: column.name.clone(),
                    reason: "Populate existing rows before enforcing NOT NULL.".into(),
                });
            }
        }
    }

    if !opts.include_indexes {
        operations.retain(|op| {
            !matches!(
                op,
                super::super::operations::MigrationOperation::CreateIndex { .. }
                    | super::super::operations::MigrationOperation::DropIndex { .. }
            )
        });
    }

    if opts.cross_dialect {
        for op in &mut operations {
            match op {
                super::super::operations::MigrationOperation::AddForeignKey { foreign_key, .. }
                | super::super::operations::MigrationOperation::DropForeignKey { foreign_key, .. } => {
                    foreign_key.referenced_table =
                        resolve_table_for_dialect(target_dialect, &foreign_key.referenced_table);
                }
                _ => {}
            }
        }
    }

    if normalize_dialect(target_dialect) == "mysql" {
        adjust_mysql_index_columns(&mut operations, src, tgt, warnings);
    }

    let Some(capabilities) = migration.migration_capabilities() else {
        requirements.push(super::super::types::PlanRequirement::Unsupported {
            operation: table.to_string(),
            reason: format!(
                "Driver {} does not expose schema migration capabilities",
                target_dialect
            ),
        });
        return;
    };

    operations.retain(|op| {
        let driver_op = op.to_driver_api();
        if !capabilities.supports(&driver_op) {
            requirements.push(super::super::types::PlanRequirement::Unsupported {
                operation: op.key(),
                reason: format!("Operation is not supported by {}", target_dialect),
            });
            false
        } else {
            if capabilities.requires_table_rebuild(&driver_op) {
                warnings.push(format!(
                    "{} may require a table rewrite on {}",
                    op.key(),
                    target_dialect
                ));
            }
            true
        }
    });

    let selected_count = operations.len();
    super::super::dependencies::retain_dependency_closed(&all_operations, &mut operations);
    if selected_count != operations.len() {
        warnings.push(format!("Skipped {} dependent operations on {table}; their prerequisites or replacement partners were excluded", selected_count - operations.len()));
    }
    let operations = match super::super::dependencies::try_resolve_dependencies(&operations) {
        Ok(operations) => operations,
        Err(reason) => {
            requirements.push(PlanRequirement::Unsupported {
                operation: table.into(),
                reason: format!("Could not determine a safe operation order: {reason}"),
            });
            return;
        }
    };
    let Some(renderer) = migration.migration_renderer() else {
        requirements.push(super::super::types::PlanRequirement::Unsupported {
            operation: table.to_string(),
            reason: format!(
                "Driver {} does not expose schema migration rendering",
                target_dialect
            ),
        });
        return;
    };

    let needs_table_rebuild = normalize_dialect(target_dialect) == "sqlite"
        && operations
            .iter()
            .any(|op| capabilities.requires_table_rebuild(&op.to_driver_api()));
    if needs_table_rebuild {
        let blocked_by_review = operations.len() != all_operations.len();
        let blocked_by_backfill = requirements.iter().any(|requirement| {
            matches!(requirement, PlanRequirement::Backfill { table: required_table, .. } if required_table == table)
        });
        let indexes_were_excluded = !opts.include_indexes && src.indexes != tgt.indexes;
        if normalize_dialect(source_dialect) != "sqlite"
            || normalize_dialect(target_dialect) != "sqlite"
            || opts.cross_dialect
            || opts.type_mapper.is_some()
            || blocked_by_review
            || blocked_by_backfill
            || indexes_were_excluded
        {
            requirements.push(PlanRequirement::Unsupported {
                operation: format!("table:{table}"),
                reason: "SQLite table rebuild requires a same-dialect, fully approved table snapshot with no pending backfill or excluded index changes".into(),
            });
            return;
        }

        match renderer.render_table_rebuild(table, src, tgt) {
            Ok(rebuild_statements) if !rebuild_statements.is_empty() => {
                let destructive = operations.iter().any(|op| {
                    destructive_narrowing.contains(&op.key())
                        || effective_risk(op, &destructive_narrowing) == StatementRisk::Destructive
                });
                for statement in rebuild_statements {
                    let risk = if destructive {
                        StatementRisk::Destructive
                    } else {
                        match statement.risk {
                            datazen_driver_api::MigrationRisk::Additive => StatementRisk::Rewrite,
                            datazen_driver_api::MigrationRisk::Rewrite => StatementRisk::Rewrite,
                            datazen_driver_api::MigrationRisk::Destructive => {
                                StatementRisk::Destructive
                            }
                        }
                    };
                    statements.push(PlanStatement {
                        sql: statement.sql,
                        risk,
                        rollback_sql: None,
                        summary: statement.summary,
                        requires_transaction: true,
                    });
                }
            }
            Ok(_) => requirements.push(PlanRequirement::Unsupported {
                operation: format!("table:{table}"),
                reason: "SQLite renderer returned an empty table rebuild".into(),
            }),
            Err(reason) => requirements.push(PlanRequirement::Unsupported {
                operation: format!("table:{table}"),
                reason,
            }),
        }
        return;
    }

    for op in operations {
        let key = op.key();
        match op.render_with(renderer.as_ref()) {
            Ok(stmt) => {
                let mut risk = rendered_risk(stmt.risk);
                if destructive_narrowing.contains(&key) {
                    risk = StatementRisk::Destructive;
                }
                statements.push(PlanStatement {
                    sql: stmt.sql,
                    risk,
                    rollback_sql: stmt.rollback_sql,
                    summary: stmt.summary,
                    requires_transaction: false,
                });
            }
            Err(reason) => requirements.push(PlanRequirement::Unsupported {
                operation: key,
                reason,
            }),
        }
    }
}

pub fn table_migration_blocker_reason(
    source: &TableSchema,
    target: &TableSchema,
) -> Option<String> {
    let source_blockers = &source.table_options.migration_blockers;
    let target_blockers = &target.table_options.migration_blockers;
    if source_blockers.is_empty() && target_blockers.is_empty() {
        return None;
    }

    let mut details = Vec::new();
    if !source_blockers.is_empty() {
        details.push(format!("source: {}", source_blockers.join(", ")));
    }
    if !target_blockers.is_empty() {
        details.push(format!("target: {}", target_blockers.join(", ")));
    }
    Some(format!(
        "This table has physical layout metadata that the migration model cannot represent ({}); no DDL plan can safely alter it. Resolve the layout or compare a table whose physical structure is fully represented.",
        details.join("; ")
    ))
}

pub(super) fn is_type_narrowing(desired: &ColumnSnapshot, current: &ColumnSnapshot) -> bool {
    let desired_l = desired.data_type.to_ascii_lowercase();
    let current_l = current.data_type.to_ascii_lowercase();
    if desired_l == current_l {
        return false;
    }
    // varchar(n) → varchar(m) with m < n
    if let (Some(dn), Some(cn)) = (extract_len(&desired_l), extract_len(&current_l)) {
        return dn < cn;
    }
    // Integer family narrowing (e.g. INT → SMALLINT).
    if let (Some(dr), Some(cr)) = (integer_rank(&desired_l), integer_rank(&current_l)) {
        return dr < cr;
    }
    false
}

fn extract_len(ty: &str) -> Option<usize> {
    let start = ty.find('(')?;
    let end = ty.find(')')?;
    ty[start + 1..end].parse().ok()
}

fn is_mysql_blob_or_text(ty: &str) -> bool {
    let lower = ty.trim().to_ascii_lowercase();
    let base = lower.split('(').next().unwrap_or("").trim();
    if matches!(
        base,
        "text"
            | "tinytext"
            | "mediumtext"
            | "longtext"
            | "blob"
            | "tinyblob"
            | "mediumblob"
            | "longblob"
    ) {
        return true;
    }
    if (base == "varchar" || base == "char") && extract_len(&lower).map_or(false, |len| len > 768) {
        return true;
    }
    false
}

fn adjust_mysql_index_columns(
    operations: &mut [super::super::operations::MigrationOperation],
    src: &TableSchema,
    tgt: &TableSchema,
    warnings: &mut Vec<String>,
) {
    let mut target_col_types: HashMap<String, String> = HashMap::new();

    for c in &tgt.columns {
        target_col_types.insert(c.name.to_ascii_lowercase(), c.data_type.clone());
    }

    for op in operations.iter() {
        match op {
            super::super::operations::MigrationOperation::CreateTable { columns, .. } => {
                for c in columns {
                    target_col_types.insert(c.name.to_ascii_lowercase(), c.data_type.clone());
                }
            }
            super::super::operations::MigrationOperation::AddColumn { column, .. } => {
                target_col_types.insert(column.name.to_ascii_lowercase(), column.data_type.clone());
            }
            super::super::operations::MigrationOperation::AlterColumnType { column, to, .. } => {
                target_col_types.insert(column.to_ascii_lowercase(), to.clone());
            }
            _ => {}
        }
    }

    for c in &src.columns {
        target_col_types
            .entry(c.name.to_ascii_lowercase())
            .or_insert_with(|| c.data_type.clone());
    }

    for op in operations.iter_mut() {
        if let super::super::operations::MigrationOperation::CreateIndex { table, index } = op {
            for col in &mut index.columns {
                if col.contains('(') {
                    continue;
                }
                let clean_name = col.trim().trim_matches('`').to_ascii_lowercase();
                if let Some(ty) = target_col_types.get(&clean_name) {
                    if is_mysql_blob_or_text(ty) {
                        warnings.push(format!(
                            "Added prefix length (255) for BLOB/TEXT column '{clean_name}' in index '{}' on table '{table}' for MySQL compatibility",
                            index.name
                        ));
                        *col = format!("{}(255)", col.trim().trim_matches('`'));
                    }
                }
            }
        }
    }
}
