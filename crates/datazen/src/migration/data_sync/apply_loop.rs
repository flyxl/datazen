//! In-memory Compare → ChangeSet → Apply → Recompare helper for the P0 acceptance loop.

use std::collections::BTreeMap;

use datazen_driver_api::Value;

use super::compare::{cmp_keys, compare_sorted_rows, extract_key};
use super::error::DataSyncError;
use super::model::{ChangeOperation, Row, RowChange, SyncOptions, TableResult};

fn key_bytes(key: &[Value]) -> Vec<u8> {
    serde_json::to_vec(key).unwrap_or_default()
}

pub fn rows_to_map(
    rows: &[Row],
    pk_indexes: &[usize],
) -> Result<BTreeMap<Vec<u8>, Row>, DataSyncError> {
    let mut map = BTreeMap::new();
    for row in rows {
        let key = extract_key(row, pk_indexes)?;
        map.insert(key_bytes(&key), row.clone());
    }
    Ok(map)
}

pub fn map_to_sorted_rows(map: &BTreeMap<Vec<u8>, Row>, pk_indexes: &[usize]) -> Vec<Row> {
    let mut rows: Vec<Row> = map.values().cloned().collect();
    rows.sort_by(|a, b| {
        let ka = extract_key(a, pk_indexes).unwrap_or_default();
        let kb = extract_key(b, pk_indexes).unwrap_or_default();
        cmp_keys(&ka, &kb)
    });
    rows
}

/// Apply a ChangeSet's selected rows onto an in-memory target table.
pub fn apply_changeset_to_rows(
    target: &mut BTreeMap<Vec<u8>, Row>,
    changes: &[RowChange],
    pk_indexes: &[usize],
) -> Result<usize, DataSyncError> {
    let mut applied = 0usize;
    for change in changes {
        match change.operation {
            ChangeOperation::Insert | ChangeOperation::Update => {
                let row = change
                    .source_row
                    .clone()
                    .ok_or_else(|| DataSyncError::validation("apply requires a source row"))?;
                let key = extract_key(&row, pk_indexes)?;
                target.insert(key_bytes(&key), row);
                applied += 1;
            }
            ChangeOperation::Delete => {
                target.remove(&key_bytes(&change.key));
                applied += 1;
            }
            ChangeOperation::Unchanged => {}
        }
    }
    Ok(applied)
}

pub fn recompare_table(
    source_rows: &[Row],
    target_rows: &[Row],
    pk_indexes: &[usize],
    column_names: &[String],
    options: &SyncOptions,
) -> Result<TableResult, DataSyncError> {
    let rows = compare_sorted_rows(source_rows, target_rows, pk_indexes, column_names, options)?;
    Ok(TableResult::matched("src", "tgt", rows))
}

pub fn remaining_mutating_changes(result: &TableResult) -> usize {
    result.insert_count() + result.update_count() + result.delete_count()
}

#[cfg(test)]
mod tests;
