//! Column (and index) comparison with source = desired.

use super::types::{
    ChangedColumnDiff, CheckConstraintSnapshot, ColumnChange, ColumnSnapshot, TableColumnDiff,
    TableOptionChange, TableOptionsDiff,
};
use datazen_driver_api::sync::{IRColumn, IRTable, IRType};
use datazen_driver_api::TypeNormalizer;
use datazen_driver_api::{CheckConstraint, ColumnSchema, IndexInfo, TableSchema};
use std::collections::HashMap;

pub fn column_snapshot(col: &ColumnSchema) -> ColumnSnapshot {
    ColumnSnapshot {
        name: col.name.clone(),
        data_type: col.data_type.clone(),
        nullable: col.nullable,
        default_value: col.default_value.clone(),
        comment: col.comment.clone(),
        is_primary_key: col.is_primary_key,
        is_auto_increment: col.is_auto_increment,
    }
}

/// Diff table schemas. **Source is the desired state.**
pub fn diff_table_schemas(
    table: &str,
    src: &TableSchema,
    tgt: &TableSchema,
    normalizer: Option<&dyn TypeNormalizer>,
) -> TableColumnDiff {
    let src_map: HashMap<&str, &ColumnSchema> =
        src.columns.iter().map(|c| (c.name.as_str(), c)).collect();
    let tgt_map: HashMap<&str, &ColumnSchema> =
        tgt.columns.iter().map(|c| (c.name.as_str(), c)).collect();

    let mut missing_on_target = Vec::new();
    let mut extra_on_target = Vec::new();
    let mut changed = Vec::new();

    for col in &src.columns {
        if !tgt_map.contains_key(col.name.as_str()) {
            missing_on_target.push(column_snapshot(col));
        }
    }

    for col in &tgt.columns {
        if !src_map.contains_key(col.name.as_str()) {
            extra_on_target.push(column_snapshot(col));
        }
    }

    for col in &src.columns {
        if let Some(tgt_col) = tgt_map.get(col.name.as_str()) {
            let mut changes = Vec::new();
            let types_equal = match normalizer {
                Some(n) => n.normalize_type(&col.data_type) == n.normalize_type(&tgt_col.data_type),
                None => col.data_type == tgt_col.data_type,
            };
            if !types_equal {
                changes.push(super::types::ColumnChange::DataType);
            }
            if col.nullable != tgt_col.nullable {
                changes.push(super::types::ColumnChange::Nullable);
            }
            if col.is_primary_key != tgt_col.is_primary_key {
                changes.push(super::types::ColumnChange::PrimaryKey);
            }
            if col.default_value != tgt_col.default_value {
                changes.push(super::types::ColumnChange::Default);
            }
            if col.comment != tgt_col.comment {
                changes.push(super::types::ColumnChange::Comment);
            }
            if col.is_auto_increment != tgt_col.is_auto_increment {
                changes.push(super::types::ColumnChange::AutoIncrement);
            }
            if !changes.is_empty() {
                changed.push(ChangedColumnDiff {
                    name: col.name.clone(),
                    source: column_snapshot(col),
                    target: column_snapshot(tgt_col),
                    changes,
                });
            }
        }
    }

    let (missing_check_constraints, extra_check_constraints) =
        diff_check_constraints(&src.check_constraints, &tgt.check_constraints);

    let mut table_option_changes = Vec::new();
    if src.table_options.comment != tgt.table_options.comment {
        table_option_changes.push(TableOptionChange::Comment);
    }
    if src.table_options.engine != tgt.table_options.engine {
        table_option_changes.push(TableOptionChange::Engine);
    }
    if src.table_options.charset != tgt.table_options.charset {
        table_option_changes.push(TableOptionChange::Charset);
    }
    let table_options = (!table_option_changes.is_empty()).then(|| TableOptionsDiff {
        source: src.table_options.clone(),
        target: tgt.table_options.clone(),
        changes: table_option_changes,
    });

    TableColumnDiff {
        table: table.to_string(),
        added: missing_on_target.clone(),
        removed: extra_on_target.clone(),
        missing_on_target,
        extra_on_target,
        changed,
        missing_check_constraints,
        extra_check_constraints,
        table_options,
    }
}

pub fn diff_check_constraints(
    source: &[CheckConstraint],
    target: &[CheckConstraint],
) -> (Vec<CheckConstraintSnapshot>, Vec<CheckConstraintSnapshot>) {
    let source_by_name = source
        .iter()
        .map(|constraint| (constraint.name.as_str(), constraint))
        .collect::<HashMap<_, _>>();
    let target_by_name = target
        .iter()
        .map(|constraint| (constraint.name.as_str(), constraint))
        .collect::<HashMap<_, _>>();
    let mut missing = Vec::new();
    let mut extra = Vec::new();

    for (name, source_constraint) in &source_by_name {
        match target_by_name.get(name) {
            None => missing.push(CheckConstraintSnapshot {
                name: source_constraint.name.clone(),
                expression: source_constraint.expression.clone(),
            }),
            Some(target_constraint)
                if source_constraint.expression.trim() != target_constraint.expression.trim() =>
            {
                extra.push(CheckConstraintSnapshot {
                    name: target_constraint.name.clone(),
                    expression: target_constraint.expression.clone(),
                });
                missing.push(CheckConstraintSnapshot {
                    name: source_constraint.name.clone(),
                    expression: source_constraint.expression.clone(),
                });
            }
            Some(_) => {}
        }
    }
    for (name, target_constraint) in &target_by_name {
        if !source_by_name.contains_key(name) {
            extra.push(CheckConstraintSnapshot {
                name: target_constraint.name.clone(),
                expression: target_constraint.expression.clone(),
            });
        }
    }
    missing.sort_by(|left, right| left.name.cmp(&right.name));
    extra.sort_by(|left, right| left.name.cmp(&right.name));
    (missing, extra)
}

#[derive(Debug, Clone)]
pub struct IndexDiff {
    pub missing_on_target: Vec<IndexInfo>,
    pub extra_on_target: Vec<IndexInfo>,
}

fn index_definition_equal(a: &IndexInfo, b: &IndexInfo) -> bool {
    a.is_unique == b.is_unique
        && a.index_type.eq_ignore_ascii_case(&b.index_type)
        && a.columns == b.columns
}

pub fn diff_indexes(src: &TableSchema, tgt: &TableSchema) -> IndexDiff {
    let src_by_name: HashMap<&str, &IndexInfo> =
        src.indexes.iter().map(|i| (i.name.as_str(), i)).collect();
    let tgt_by_name: HashMap<&str, &IndexInfo> =
        tgt.indexes.iter().map(|i| (i.name.as_str(), i)).collect();

    let mut missing_on_target = Vec::new();
    let mut extra_on_target = Vec::new();

    for (name, src_idx) in &src_by_name {
        if src_idx.is_primary {
            continue;
        }
        match tgt_by_name.get(name) {
            None => missing_on_target.push((*src_idx).clone()),
            Some(tgt_idx) if tgt_idx.is_primary => {}
            Some(tgt_idx) if !index_definition_equal(src_idx, tgt_idx) => {
                extra_on_target.push((*tgt_idx).clone());
                missing_on_target.push((*src_idx).clone());
            }
            Some(_) => {}
        }
    }

    for (name, tgt_idx) in &tgt_by_name {
        if tgt_idx.is_primary {
            continue;
        }
        if !src_by_name.contains_key(name) {
            extra_on_target.push((*tgt_idx).clone());
        }
    }

    IndexDiff {
        missing_on_target,
        extra_on_target,
    }
}

// ---------------------------------------------------------------- IR 对比

/// Stable display string for IR types in schema-diff snapshots.
pub fn format_ir_type(t: &IRType) -> String {
    match t {
        IRType::Bool => "Bool".into(),
        IRType::Int8 => "Int8".into(),
        IRType::Int16 => "Int16".into(),
        IRType::Int32 => "Int32".into(),
        IRType::Int64 => "Int64".into(),
        IRType::Float32 => "Float32".into(),
        IRType::Float64 => "Float64".into(),
        IRType::Decimal { precision, scale } => format!("Decimal({precision},{scale})"),
        IRType::Char { length } => format!("Char({length})"),
        IRType::Varchar { length } => format!("Varchar({length:?})"),
        IRType::Text => "Text".into(),
        IRType::Binary { length } => format!("Binary({length:?})"),
        IRType::Blob => "Blob".into(),
        IRType::Date => "Date".into(),
        IRType::Time { with_timezone } => format!("Time(tz={with_timezone})"),
        IRType::Timestamp { with_timezone } => format!("Timestamp(tz={with_timezone})"),
        IRType::Json => "Json".into(),
        IRType::Uuid => "Uuid".into(),
        IRType::Bit { length } => format!("Bit({length})"),
        IRType::Other(s) => format!("Other({s})"),
    }
}

fn ir_column_snapshot(col: &IRColumn) -> ColumnSnapshot {
    ColumnSnapshot {
        name: col.name.clone(),
        data_type: format_ir_type(&col.ir_type),
        nullable: col.nullable,
        default_value: None,
        comment: None,
        is_primary_key: col.is_primary_key,
        is_auto_increment: false,
    }
}

/// Compare schemas using IR types so dialect aliases that map to the same [`IRType`] are not reported as dataType changes.
pub fn diff_table_schemas_ir(table: &str, src_ir: &IRTable, tgt_ir: &IRTable) -> TableColumnDiff {
    let src_map: HashMap<&str, &IRColumn> = src_ir
        .columns
        .iter()
        .map(|c| (c.name.as_str(), c))
        .collect();
    let tgt_map: HashMap<&str, &IRColumn> = tgt_ir
        .columns
        .iter()
        .map(|c| (c.name.as_str(), c))
        .collect();
    let mut missing_on_target = Vec::new();
    let mut extra_on_target = Vec::new();
    let mut changed = Vec::new();
    for col in &src_ir.columns {
        if !tgt_map.contains_key(col.name.as_str()) {
            missing_on_target.push(ir_column_snapshot(col));
        }
    }
    for col in &tgt_ir.columns {
        if !src_map.contains_key(col.name.as_str()) {
            extra_on_target.push(ir_column_snapshot(col));
        }
    }
    for col in &src_ir.columns {
        if let Some(tgt_col) = tgt_map.get(col.name.as_str()) {
            let mut changes = Vec::new();
            if col.ir_type != tgt_col.ir_type {
                changes.push(ColumnChange::DataType);
            }
            if col.nullable != tgt_col.nullable {
                changes.push(ColumnChange::Nullable);
            }
            if col.is_primary_key != tgt_col.is_primary_key {
                changes.push(ColumnChange::PrimaryKey);
            }
            if !changes.is_empty() {
                changed.push(ChangedColumnDiff {
                    name: col.name.clone(),
                    source: ir_column_snapshot(col),
                    target: ir_column_snapshot(tgt_col),
                    changes,
                });
            }
        }
    }
    TableColumnDiff {
        table: table.to_string(),
        added: missing_on_target.clone(),
        removed: extra_on_target.clone(),
        missing_on_target,
        extra_on_target,
        changed,
        missing_check_constraints: Vec::new(),
        extra_check_constraints: Vec::new(),
        table_options: None,
    }
}

#[cfg(test)]
mod tests;
