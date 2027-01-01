//! Convert the owned Grid edit request to the Core change-set contract.

use std::collections::BTreeMap;

use datazen::table_editing::PendingRowChange;
use datazen_driver_api::Value as Cell;
use datazen_ui_api::{BinaryCellOriginal, RowEdit};

pub(super) fn pending_changes(rows: Vec<RowEdit>) -> Result<Vec<PendingRowChange>, String> {
    if rows.iter().any(|row| {
        row.delete_originals.as_ref().is_some_and(|originals| {
            originals.is_empty() || !row.changes.is_empty() || !row.binary_changes.is_empty()
        })
    }) {
        return Err(
            "A staged deletion requires original values and cannot include column writes.".into(),
        );
    }
    if rows.iter().any(|row| {
        row.binary_changes.iter().any(|change| {
            change.replacement.len() > datazen_ui_api::NATIVE_BINARY_CELL_FILE_BYTES
                || row
                    .changes
                    .iter()
                    .any(|(column, _, _)| column == &change.column)
        })
    }) {
        return Err("Invalid staged binary replacement.".into());
    }
    Ok(rows.into_iter().map(pending_row).collect())
}

fn pending_row(row: RowEdit) -> PendingRowChange {
    let delete_marked = row.delete_originals.is_some();
    let mut original_values = row
        .delete_originals
        .unwrap_or_default()
        .into_iter()
        .map(|(column, value)| (column, value.map(Cell::String)))
        .collect::<BTreeMap<_, _>>();
    let mut current_values = BTreeMap::new();
    let mut changed_columns = Vec::with_capacity(row.changes.len() + row.binary_changes.len());

    for (column, original, value) in row.changes {
        original_values.insert(column.clone(), original.map(Cell::String));
        current_values.insert(column.clone(), value.map(Cell::String));
        changed_columns.push(column);
    }
    for edit in row.binary_changes {
        let column = edit.column;
        // Unknown is absent from the original map; a known SQL NULL is present.
        let original = match edit.original {
            BinaryCellOriginal::Null => Some(None),
            BinaryCellOriginal::Bytes(bytes) => Some(Some(Cell::Bytes(bytes.to_vec()))),
            BinaryCellOriginal::Unavailable => None,
        };
        if let Some(original) = original {
            original_values.insert(column.clone(), original);
        }
        current_values.insert(column.clone(), Some(Cell::Bytes(edit.replacement.to_vec())));
        changed_columns.push(column);
    }
    PendingRowChange {
        row_identity: row
            .identity
            .into_iter()
            .map(|(column, value)| (column, Some(Cell::String(value))))
            .collect(),
        original_values,
        current_values,
        changed_columns,
        delete_marked,
        insert_marked: false,
        expression_values: Default::default(),
    }
}

#[cfg(test)]
mod tests;
