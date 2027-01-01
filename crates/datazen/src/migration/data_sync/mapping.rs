//! Table mapping + per-table gate → TableResult (no row compare yet).

use std::collections::HashMap;

use datazen_driver_api::{TableInfo, TableSchema, TableType};

pub use datazen_sql::sync::{unmapped_tables, UnmappedTable};

use super::gate::{check_base_table, check_table_gate};
use super::model::{TableMapping, TableMappingStatus, TableResult};

pub fn classify_tables(
    family: &str,
    source_tables: &[TableInfo],
    target_tables: &[TableInfo],
    mappings: &[TableMapping],
    source_schemas: &HashMap<String, TableSchema>,
    target_schemas: &HashMap<String, TableSchema>,
) -> Vec<TableResult> {
    let source_by_name: HashMap<&str, &TableInfo> =
        source_tables.iter().map(|t| (t.name.as_str(), t)).collect();
    let target_by_name: HashMap<&str, &TableInfo> =
        target_tables.iter().map(|t| (t.name.as_str(), t)).collect();

    let mut results = Vec::new();
    // Explicit mappings already own the filter and matching-column DTOs.
    // Only automatic matching needs to construct a new list.
    let auto = mappings.is_empty().then(|| {
        source_tables
            .iter()
            .filter(|t| matches!(t.table_type, TableType::Table))
            .filter(|t| target_by_name.contains_key(t.name.as_str()))
            .map(|t| TableMapping::auto(&t.name))
            .collect::<Vec<_>>()
    });

    for mapping in auto.as_deref().unwrap_or(mappings) {
        if !mapping.enabled {
            results.push(TableResult::disabled(
                &mapping.source_table,
                &mapping.target_table,
            ));
            continue;
        }

        let src_info = source_by_name.get(mapping.source_table.as_str());
        let tgt_info = target_by_name.get(mapping.target_table.as_str());

        if src_info.is_none() {
            let mut r = TableResult::incompatible(
                &mapping.source_table,
                &mapping.target_table,
                format!("source table '{}' not found", mapping.source_table),
            );
            r.status = TableMappingStatus::Incompatible;
            results.push(r);
            continue;
        }
        if tgt_info.is_none() {
            results.push(TableResult::incompatible(
                &mapping.source_table,
                &mapping.target_table,
                format!("target table '{}' not found", mapping.target_table),
            ));
            continue;
        }

        let mut issues = Vec::new();
        if let Some(issue) = check_base_table(
            &src_info.unwrap().table_type,
            "source",
            &mapping.source_table,
        ) {
            issues.push(issue.message);
        }
        if let Some(issue) = check_base_table(
            &tgt_info.unwrap().table_type,
            "target",
            &mapping.target_table,
        ) {
            issues.push(issue.message);
        }
        if !issues.is_empty() {
            results.push(TableResult::incompatible(
                &mapping.source_table,
                &mapping.target_table,
                issues.join("; "),
            ));
            continue;
        }

        let Some(src_schema) = source_schemas.get(&mapping.source_table) else {
            results.push(TableResult::incompatible(
                &mapping.source_table,
                &mapping.target_table,
                format!(
                    "source schema for '{}' was not loaded",
                    mapping.source_table
                ),
            ));
            continue;
        };
        let Some(tgt_schema) = target_schemas.get(&mapping.target_table) else {
            results.push(TableResult::incompatible(
                &mapping.source_table,
                &mapping.target_table,
                format!(
                    "target schema for '{}' was not loaded",
                    mapping.target_table
                ),
            ));
            continue;
        };

        if let Some(reason) =
            check_table_gate(family, src_schema, tgt_schema).into_incompatible_reason()
        {
            results.push(TableResult::incompatible(
                &mapping.source_table,
                &mapping.target_table,
                reason,
            ));
        } else {
            results.push(TableResult::matched(
                &mapping.source_table,
                &mapping.target_table,
                vec![],
            ));
        }
    }

    if let Some(auto) = &auto {
        let names = |table: &TableInfo| matches!(table.table_type, TableType::Table);
        results.extend(
            unmapped_tables(
                source_tables
                    .iter()
                    .filter(|table| names(table))
                    .map(|table| table.name.as_str()),
                target_tables
                    .iter()
                    .filter(|table| names(table))
                    .map(|table| table.name.as_str()),
                auto.iter()
                    .map(|mapping| (mapping.source_table.as_str(), mapping.target_table.as_str())),
            )
            .into_iter()
            .map(|name| match name {
                UnmappedTable::Source(name) => TableResult::unmapped_source(name),
                UnmappedTable::Target(name) => TableResult::unmapped_target(name),
            }),
        );
    }

    results
}

#[cfg(test)]
mod tests;
