//! Table mapping + per-table gate → TableResult (no row compare yet).

use std::collections::{HashMap, HashSet};

use datazen_driver_api::{TableInfo, TableSchema, TableType};

use super::gate::{check_base_table, check_table_gate, GateVerdict};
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
    let mut mapped_sources = HashSet::new();
    let mut mapped_targets = HashSet::new();

    let effective: Vec<TableMapping> = if mappings.is_empty() {
        source_tables
            .iter()
            .filter(|t| matches!(t.table_type, TableType::Table))
            .filter(|t| target_by_name.contains_key(t.name.as_str()))
            .map(|t| TableMapping::auto(&t.name))
            .collect()
    } else {
        mappings.to_vec()
    };

    for mapping in &effective {
        mapped_sources.insert(mapping.source_table.clone());
        if !mapping.target_table.is_empty() {
            mapped_targets.insert(mapping.target_table.clone());
        }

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

        match check_table_gate(family, src_schema, tgt_schema) {
            GateVerdict::Compatible { .. } => {
                results.push(TableResult::matched(
                    &mapping.source_table,
                    &mapping.target_table,
                    vec![],
                ));
            }
            GateVerdict::Incompatible { issues } => {
                results.push(TableResult::incompatible(
                    &mapping.source_table,
                    &mapping.target_table,
                    issues
                        .into_iter()
                        .map(|i| i.message)
                        .collect::<Vec<_>>()
                        .join("; "),
                ));
            }
        }
    }

    if mappings.is_empty() {
        for src in source_tables {
            if matches!(src.table_type, TableType::Table) && !mapped_sources.contains(&src.name) {
                results.push(TableResult::unmapped_source(&src.name));
            }
        }
        for tgt in target_tables {
            if matches!(tgt.table_type, TableType::Table) && !mapped_targets.contains(&tgt.name) {
                results.push(TableResult::unmapped_target(&tgt.name));
            }
        }
    }

    results
}

#[cfg(test)]
mod tests;
