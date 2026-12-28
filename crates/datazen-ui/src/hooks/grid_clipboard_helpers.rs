//! Adapt the shared clipboard parser and serializer to the grid hook's
//! string error codes, borrowed options and page-local coordinates.

use datazen_ui_api as api;
use serde_json::Value;

use crate::table_data_connection_state::CellCoord;

pub use datazen_ui_api::{
    escape_html_cell_text as escape_html_cell,
    escape_markdown_cell_text_value as escape_markdown_cell_text, sniff_clipboard_delimiter,
    ClipboardDelimiter, ClipboardFormat, ClipboardMatrix, GRID_PASTE_CHUNK_CELLS,
    GRID_PASTE_CONFIRM_CELLS, GRID_PASTE_MAX_BYTES, GRID_PASTE_MAX_CELLS,
};

/// The problem codes this port raises. Carried as `&'static str` — the
/// React side's closed string union, one table with the back end's
/// message prefixes (see `crates/datazen/src/table_editing`).
pub mod paste_code {
    pub const EMPTY: &str = "grid.paste.empty";
    pub const TOO_LARGE: &str = "grid.paste.tooLarge";
    pub const RAGGED_ROW: &str = "grid.paste.raggedRow";
    pub const UNCLOSED_QUOTE: &str = "grid.paste.unclosedQuote";
    pub const OUT_OF_BOUNDS: &str = "grid.paste.outOfBounds";
    pub const NO_WRITABLE_CELL: &str = "grid.paste.noWritableCell";
    pub const NOT_NULL_EMPTY: &str = "grid.paste.notNullEmpty";
    pub const IDENTITY_CHANGED: &str = "grid.paste.identityChanged";
    pub const CROSS_TABLE: &str = "grid.paste.crossTable";
    pub const COLUMN_MISMATCH: &str = "grid.paste.columnMismatch";
    pub const CLIPBOARD_WRITE_FAILED: &str = "grid.clipboard.writeFailed";
    pub const CLIPBOARD_READ_FAILED: &str = "grid.clipboard.readFailed";
    pub const CELL_READ_ONLY: &str = "grid.cell.readOnly";
    pub const PASTE_ROWS_NOT_ROW_DATA: &str = "grid.pasteRows.notRowData";
    pub const PASTE_ROWS_NO_WRITABLE_COLUMN: &str = "grid.pasteRows.noWritableColumn";
    pub const CELL_AMBIGUOUS_IDENTITY: &str = "grid.cell.ambiguousIdentity";
}

/// One structured problem of a paste plan (`PasteProblem`,
/// `lib/gridErrors.ts`). Produced entirely in the client: the code is
/// carried directly, never parsed back out of a message. `detail` never
/// carries a cell value — pasted content is user data and stays local.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PasteProblem {
    /// The `grid.*` code (see [`paste_code`]).
    pub code: &'static str,
    /// 0-based clipboard-matrix row; `None` for a whole-batch problem.
    pub row: Option<usize>,
    /// Column name; `None` when the problem is not about one column.
    pub column: Option<String>,
    /// Extra explanation (a column-name list, a count).
    pub detail: Option<String>,
}

impl PasteProblem {
    /// `PasteProblem`'s object literal: row/column default to `null`.
    pub fn new(code: &'static str) -> Self {
        Self {
            code,
            row: None,
            column: None,
            detail: None,
        }
    }
}

impl From<api::PasteProblem> for PasteProblem {
    fn from(problem: api::PasteProblem) -> Self {
        Self {
            code: problem.code.as_str(),
            row: problem.row.and_then(|row| usize::try_from(row).ok()),
            column: problem.column,
            detail: problem.detail,
        }
    }
}

/// A rectangular landing area. Columns by name, rows by current-page index.
///
/// React `GridClipboardRange`; `GridClipboardAnchor` is React's local
/// `ClipboardCellCoord` — structurally the store's `CellCoord`, reused
/// here rather than mirrored a second time (the hook bridges the two
/// worlds; the lib layering that kept them apart in TS is a module
/// boundary, not a type boundary).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GridClipboardRange {
    pub top_row: usize,
    pub bottom_row: usize,
    pub left_column: String,
    pub right_column: String,
}

/// The paste anchor: the cell a paste lands on (`GridClipboardAnchor`).
pub type GridClipboardAnchor = CellCoord;

/// `ClipboardParseResult`: the refusal is structured and total — an
/// empty, oversized or ragged block never yields partial output.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClipboardParseResult {
    Ok {
        matrix: ClipboardMatrix,
        problems: Vec<PasteProblem>,
    },
    Refused {
        /// `grid.paste.empty` / `grid.paste.tooLarge` / `grid.paste.raggedRow`.
        code: &'static str,
        cells: usize,
        byte_length: usize,
        /// First inconsistent matrix row (0-based) — ragged only.
        row: Option<usize>,
        /// Field count of the first row — ragged only.
        expected: Option<usize>,
        /// Field count of the offending row — ragged only.
        actual: Option<usize>,
    },
}

pub fn parse_clipboard_matrix(text: &str) -> ClipboardParseResult {
    match api::parse_clipboard_matrix(text) {
        api::ClipboardParseResult::Ok { matrix, problems } => ClipboardParseResult::Ok {
            matrix,
            problems: problems.into_iter().map(Into::into).collect(),
        },
        api::ClipboardParseResult::Refused(reason) => ClipboardParseResult::Refused {
            code: reason.code.as_str(),
            cells: reason.cells,
            byte_length: reason.byte_length,
            row: reason.row,
            expected: reason.expected,
            actual: reason.actual,
        },
    }
}

/// Coordinates (produced by the region expansion) → positional matrix.
/// The coordinates arrive in row-major order; the function groups them
/// into rows and never walks a rectangle itself. A missing cell reads
/// as `Value::Null` (React's `?? null`).
pub fn build_selection_matrix(
    rows: &[std::collections::HashMap<String, Value>],
    coords: &[CellCoord],
) -> Vec<Vec<Value>> {
    let mut out: Vec<Vec<Value>> = Vec::new();
    let mut current_row_index = None;
    for coord in coords {
        if current_row_index != Some(coord.row_index) {
            out.push(Vec::new());
            current_row_index = Some(coord.row_index);
        }
        let cell = rows
            .get(coord.row_index)
            .and_then(|row| row.get(&coord.column_name))
            .cloned()
            .unwrap_or(Value::Null);
        if let Some(current) = out.last_mut() {
            current.push(cell);
        }
    }
    out
}

/// Row indices → positional matrix over `column_order` (whole-row copy).
/// `row_indices` must come from `rows_covered_by_selection`; a caller
/// recomputing a row set here would create the second source of truth
/// the contracts forbid.
pub fn build_rows_matrix(
    rows: &[std::collections::HashMap<String, Value>],
    column_order: &[String],
    row_indices: &[usize],
) -> Vec<Vec<Value>> {
    let mut ordered: Vec<usize> = row_indices.to_vec();
    ordered.sort_unstable();
    ordered
        .into_iter()
        .map(|row_index| {
            column_order
                .iter()
                .map(|column_name| {
                    rows.get(row_index)
                        .and_then(|row| row.get(column_name))
                        .cloned()
                        .unwrap_or(Value::Null)
                })
                .collect()
        })
        .collect()
}

/// `SerializeCellsOptions`. `include_header`: default `false` for tsv and
/// plain (Excel alignment), `true` for csv; html/markdown always write
/// one. `null_literal`: default `''`. `json_objects` / `json_indent`
/// shape the `json` flavor.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SerializeCellsOptions<'a> {
    pub format: Option<ClipboardFormat>,
    /// Column names, in the order of the selection.
    pub column_names: &'a [String],
    pub include_header: Option<bool>,
    pub null_literal: Option<&'a str>,
    pub json_objects: Option<bool>,
    pub json_indent: Option<usize>,
}

/// Positional row + column names → named record (`null` for a missing
/// cell).
pub fn row_to_named_record(
    column_names: &[String],
    row: &[Value],
) -> serde_json::Map<String, Value> {
    let mut record = serde_json::Map::new();
    for (index, name) in column_names.iter().enumerate() {
        record.insert(name.clone(), row.get(index).cloned().unwrap_or(Value::Null));
    }
    record
}

/// Format the grid's positional values using the shared clipboard formats.
pub fn serialize_cells(rows: &[Vec<Value>], options: &SerializeCellsOptions) -> String {
    // The grid uses Display for floating-point cells, but preserves
    // exact integers and numbers nested inside objects or arrays.
    fn text(value: &Value, null_literal: &str) -> String {
        match value {
            Value::Null => null_literal.to_owned(),
            Value::String(s) => s.clone(),
            Value::Number(n) if n.is_f64() => {
                n.as_f64().map_or_else(|| n.to_string(), |v| v.to_string())
            }
            _ => value.to_string(),
        }
    }
    api::SerializeCellsOptions {
        format: options.format.unwrap_or(ClipboardFormat::Tsv),
        column_names: options.column_names.to_vec(),
        include_header: options.include_header,
        null_literal: options.null_literal.unwrap_or_default().to_owned(),
        json_objects: options.json_objects.unwrap_or_default(),
        json_indent: options.json_indent.unwrap_or_default(),
    }
    .serialize_with(rows, text, row_to_named_record)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn text_flavors_format_floats_without_changing_nested_numbers_or_named_json() {
        let rows = [vec![json!(1.0), json!([1.0]), json!(u64::MAX)]];
        assert_eq!(
            serialize_cells(&rows, &SerializeCellsOptions::default()),
            "1\t[1.0]\t18446744073709551615"
        );
        let json = serialize_cells(
            &rows,
            &SerializeCellsOptions {
                format: Some(ClipboardFormat::Json),
                column_names: &[String::new(), "array".into(), "integer".into()],
                json_objects: Some(true),
                ..Default::default()
            },
        );
        assert_eq!(
            serde_json::from_str::<Value>(&json).unwrap(),
            json!([{"": 1.0, "array": [1.0], "integer": u64::MAX}])
        );
    }
}
