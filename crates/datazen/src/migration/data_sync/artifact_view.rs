//! Read-only projection of a frozen `ChangeSetArtifact` back into the
//! review/execution shapes the Data Sync window already consumes.
//!
//! The Artifact is the single source of truth after `dataSyncPrepare`
//! terminates. The legacy comparison store is rebuilt *from* the Artifact —
//! never from client rows — so preview, paging and selection validation keep
//! one contract (§5.1).
//!
//! B2 sync 域刀（commands-layer-review §3.5）自桌面
//! `commands/sync/artifact_view.rs` 整体下沉：纯数据投影，只依赖 data_sync
//! 自身类型，桌面宿主与未来的 Web 宿主共用同一份。

use std::collections::HashMap;

use super::job::artifact::{ChangeBlock, ChangeSetArtifact, TableMeta};
use super::{ComparisonResult, RowChange, TableResult};

/// Rebuild the server-owned comparison from the frozen blocks.
///
/// `blocks` is the only row source; `table_meta` carries the per-table
/// columns/PK baseline that the review panel and the statement generator need.
pub fn comparison_from_artifact(artifact: &ChangeSetArtifact) -> ComparisonResult {
    let mut tables = Vec::with_capacity(artifact.table_meta.len());
    if artifact.table_meta.is_empty() {
        return ComparisonResult { tables };
    }
    // Only indexed references are retained; blocks outside the frozen table
    // catalog remain excluded, and each relation keeps original block order.
    let mut rows_by_relation: HashMap<_, Vec<&ChangeBlock>> = artifact
        .table_meta
        .iter()
        .map(|meta| (&meta.relation, Vec::new()))
        .collect();
    for block in &artifact.blocks {
        if let Some(rows) = rows_by_relation.get_mut(&block.relation) {
            rows.push(block);
        }
    }
    for meta in &artifact.table_meta {
        let source_table = artifact
            .mappings
            .iter()
            .find(|mapping| mapping.target_table == meta.relation.table)
            .map(|mapping| mapping.source_table.clone())
            .unwrap_or_else(|| meta.relation.table.clone());
        let rows = rows_by_relation
            .get(&meta.relation)
            .into_iter()
            .flatten()
            .map(|block| row_change(block))
            .collect();
        tables.push(table_result(
            source_table,
            meta.relation.table.clone(),
            rows,
            meta,
        ));
    }
    ComparisonResult { tables }
}

fn row_change(block: &ChangeBlock) -> RowChange {
    RowChange {
        operation: block.operation,
        key: block.key.clone(),
        source_row: block.after.clone(),
        target_row: block.before.clone(),
        changed_columns: block.changed_columns.clone(),
        selected: true,
    }
}

fn table_result(
    source_table: String,
    target_table: String,
    rows: Vec<RowChange>,
    meta: &TableMeta,
) -> TableResult {
    let mut result = TableResult::matched(source_table, target_table, rows);
    result.columns = meta
        .columns
        .iter()
        .map(|column| column.name.clone())
        .collect();
    result.column_types = meta
        .columns
        .iter()
        .map(|column| column.data_type.clone())
        .collect();
    result.primary_keys = meta.pk_columns.clone();
    result.unchanged_count = meta.unchanged_count;
    result.source_filter = meta.source_filter.clone();
    result
}

#[cfg(test)]
mod tests;
