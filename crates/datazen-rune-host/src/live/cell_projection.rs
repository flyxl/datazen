//! Shared live cell-to-text and typed binary presentation projection.
use super::*;

pub(super) fn native_cell_presentation(
    rows: &[Vec<Option<Cell>>],
    allow_binary: bool,
) -> Vec<Vec<datazen_ui_api::NativeCellCopyKind>> {
    use datazen_ui_api::{
        NativeCellCopyKind::{BinaryPreview, Null, Scalar, Text, Unsupported},
        NATIVE_BINARY_PREVIEW_CELL_BYTES, NATIVE_BINARY_PREVIEW_PAGE_BYTES,
        NATIVE_BINARY_PREVIEW_PAGE_CELLS,
    };
    let mut bytes_left = NATIVE_BINARY_PREVIEW_PAGE_BYTES;
    let mut cells_left = NATIVE_BINARY_PREVIEW_PAGE_CELLS;
    rows.iter()
        .map(|row| {
            row.iter()
                .map(|cell| match cell {
                    Some(Cell::Null) => Null,
                    Some(Cell::String(_)) => Text,
                    Some(Cell::Integer(_) | Cell::Bool(_)) => Scalar,
                    Some(Cell::Float(value)) if value.is_finite() => Scalar,
                    Some(Cell::Json(json)) if json.is_string() => Text,
                    Some(Cell::Json(json)) if json.is_boolean() || json.is_number() => Scalar,
                    // Only actual bytes qualify, never an array-shaped document.
                    Some(Cell::Bytes(bytes))
                        if allow_binary
                            && cells_left > 0
                            && bytes.len() <= NATIVE_BINARY_PREVIEW_CELL_BYTES
                            && bytes.len() <= bytes_left =>
                    {
                        cells_left -= 1;
                        bytes_left -= bytes.len();
                        BinaryPreview(Arc::from(bytes.as_slice()))
                    }
                    _ => Unsupported,
                })
                .collect()
        })
        .collect()
}

/// One driver cell as the grid's text: null is the empty string, bytes land
/// as their lossy text, everything else its own display form.
pub(super) fn cell_to_text(cell: Option<Cell>) -> String {
    match cell {
        Some(Cell::String(text) | Cell::Timestamp(text)) => text,
        cell => cell_text(cell.as_ref()),
    }
}

/// Preserve the ordinary grid's scalar display without treating a JSON
/// document as bytes. The SQL editor's own projection remains unchanged.
pub(super) fn table_cell_text(cell: Option<&Cell>) -> String {
    use serde_json::Value as Json;
    match cell {
        Some(Cell::Json(Json::String(text))) => text.clone(),
        Some(Cell::Json(Json::Null)) => String::new(),
        Some(Cell::Json(Json::Number(number))) if number.is_f64() => number
            .as_f64()
            .map_or_else(|| number.to_string(), |value| value.to_string()),
        _ => cell_text(cell),
    }
}

pub(super) fn cell_text(cell: Option<&Cell>) -> String {
    match cell {
        None | Some(Cell::Null) => String::new(),
        Some(Cell::Bool(value)) => value.to_string(),
        Some(Cell::Integer(value)) => value.to_string(),
        Some(Cell::Float(value)) => value.to_string(),
        Some(Cell::String(value) | Cell::Timestamp(value)) => value.clone(),
        Some(Cell::Bytes(bytes)) => String::from_utf8_lossy(bytes).into_owned(),
        Some(Cell::Json(value)) => value.to_string(),
    }
}
