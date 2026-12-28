//! Bridge the grid's page-local selection, schema and staged writes to
//! the shared paste planner. The copy records belong to the UI thread.
//! The API's process-wide clipboard state would mix independent sessions.

use std::cell::RefCell;

use datazen_ui_api as api;
use serde_json::Value;

use datazen_ui_api::normalize_clipboard_text;
pub use datazen_ui_api::RowCopyPayload;

use crate::support::cell_types::{cell_type_to_data_type_family, resolve_cell_type};
use crate::support::data_type_colors::DataTypeFamily;
use crate::table_data_connection_state::{
    CellCoord, CellRange, ColumnSchema, GridSelection, TableChangeContext,
};

use super::grid_clipboard_helpers::{ClipboardMatrix, GridClipboardRange, PasteProblem};

// ── Selection geometry (stores/tableData/gridSelection.ts, carried) ──────────

/// Column name → index in render order; `None` when not displayed.
fn column_index_from_coord(coord: &CellCoord, column_order: &[String]) -> Option<usize> {
    column_order
        .iter()
        .position(|name| name == &coord.column_name)
}

/// `normalizeCellRange`: rows grow downwards, columns grow in render
/// order — never lexicographic (`id` sorts before `name` while the grid
/// may show the opposite). An unknown column has no position to compare,
/// so the range is "not found".
pub fn normalize_cell_range(range: &CellRange, column_order: &[String]) -> Option<CellRange> {
    let start_column = column_index_from_coord(&range.start, column_order)?;
    let end_column = column_index_from_coord(&range.end, column_order)?;
    let top_row = range.start.row_index.min(range.end.row_index);
    let bottom_row = range.start.row_index.max(range.end.row_index);
    let (left, right) = if start_column <= end_column {
        (&range.start, &range.end)
    } else {
        (&range.end, &range.start)
    };
    Some(CellRange {
        start: CellCoord {
            row_index: top_row,
            column_name: left.column_name.clone(),
        },
        end: CellCoord {
            row_index: bottom_row,
            column_name: right.column_name.clone(),
        },
    })
}

/// Normalized anchor→focus rectangle; `None` unless both corners exist
/// and are displayable.
pub fn normalize_selection_range(
    selection: &GridSelection,
    column_order: &[String],
) -> Option<CellRange> {
    let anchor = selection.anchor.as_ref()?;
    let focus = selection.focus.as_ref()?;
    normalize_cell_range(
        &CellRange {
            start: anchor.clone(),
            end: focus.clone(),
        },
        column_order,
    )
}

/// Row indices covered by the selection (unordered, de-duplicated). The
/// only source for row-level batch actions in `cell` mode; it is never
/// written back into `selected_rows` (00-contracts §4.2, rule 3).
pub fn rows_covered_by_selection(
    selection: &GridSelection,
    selected_rows: &std::collections::HashSet<usize>,
) -> std::collections::HashSet<usize> {
    use crate::table_data_connection_state::GridSelectionMode;
    if selection.mode == GridSelectionMode::Row {
        return selected_rows.clone();
    }
    if selection.mode != GridSelectionMode::Cell {
        return std::collections::HashSet::new();
    }
    let (Some(anchor), Some(focus)) = (selection.anchor.as_ref(), selection.focus.as_ref()) else {
        return std::collections::HashSet::new();
    };
    // Row coverage never depends on column order, so the rectangle is
    // rebuilt directly from the two corners.
    let mut rows = std::collections::HashSet::new();
    let add_range_rows =
        |start: &CellCoord, end: &CellCoord, rows: &mut std::collections::HashSet<usize>| {
            let top = start.row_index.min(end.row_index);
            let bottom = start.row_index.max(end.row_index);
            for row_index in top..=bottom {
                rows.insert(row_index);
            }
        };
    add_range_rows(anchor, focus, &mut rows);
    for extra in &selection.extra_ranges {
        add_range_rows(&extra.start, &extra.end, &mut rows);
    }
    rows
}

/// Every coordinate of a normalized rectangle, row-major. The **one**
/// place a region is expanded into coordinates (00-contracts §4.1).
pub fn cell_coords_in_range(range: &CellRange, column_order: &[String]) -> Vec<CellCoord> {
    let Some(normalized) = normalize_cell_range(range, column_order) else {
        return Vec::new();
    };
    let Some(left) = column_index_from_coord(&normalized.start, column_order) else {
        return Vec::new();
    };
    let Some(right) = column_index_from_coord(&normalized.end, column_order) else {
        return Vec::new();
    };
    let mut coords = Vec::new();
    for row_index in normalized.start.row_index..=normalized.end.row_index {
        for column in left..=right {
            if let Some(column_name) = column_order.get(column) {
                coords.push(CellCoord {
                    row_index,
                    column_name: column_name.clone(),
                });
            }
        }
    }
    coords
}

/// One cell a paste wants to write (`CellPasteWrite`). "Do not write"
/// cells are simply absent from a plan's list; `value: None` always
/// means "write SQL NULL" and nothing else.
#[derive(Clone, Debug, PartialEq)]
pub struct CellPasteWrite {
    /// 0-based row index inside the current page. Render-only: never
    /// used to build SQL.
    pub row_index: usize,
    /// **Column name**, not index: indices drift when columns are hidden
    /// or reordered.
    pub column_name: String,
    /// The value to write; `None` means SQL `NULL`.
    pub value: Option<Value>,
}

/// Whether a column may be written by a **paste** (`ColumnWritability`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ColumnWritability {
    pub writable: bool,
    /// Why not, when not writable. `None` when writable.
    pub reason: Option<&'static str>,
}

fn api_column(column: &ColumnSchema) -> api::types::ColumnSchema {
    api::types::ColumnSchema {
        name: column.name.clone(),
        data_type: column.data_type.clone(),
        nullable: column.nullable,
        default_value: column.default_value.clone(),
        is_primary_key: Some(column.is_primary_key),
        is_auto_increment: Some(column.is_auto_increment),
        comment: column.comment.clone(),
    }
}

pub fn column_writability(column: Option<&ColumnSchema>) -> ColumnWritability {
    let gate = api::column_writability(column.map(api_column).as_ref());
    ColumnWritability {
        writable: gate.writable,
        reason: gate.reason.map(|reason| reason.as_str()),
    }
}

/// What one paste-chunk staging did, for the caller's summary line
/// (`StagePasteWritesResult`, `stores/tableData/pendingEditActions.ts`).
/// The staging action itself is host-injected — the panel's action
/// table supplies it, exactly as the React hook receives it via
/// options.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StagePasteWritesResult {
    /// Cells that really entered `pendingChanges`.
    pub staged: usize,
    /// Cells that were skipped (the reason is in `problems`).
    pub skipped: usize,
    pub problems: Vec<PasteCellProblem>,
}

/// One staging refusal (`PasteCellProblem`): which cell, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PasteCellProblem {
    pub row_index: usize,
    pub column_name: String,
    pub code: &'static str,
    pub detail: Option<String>,
}

// ── Copy source tracking (cross-table guard, L1) ─────────────────────────────

/// Where the last in-app copy came from. `column_names[index]` belongs
/// to matrix column `index`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClipboardSource {
    /// Table identity, from [`table_change_key`].
    pub table_key: String,
    /// Source column names, in matrix order. A TSV copy carries no
    /// header, but this does.
    pub column_names: Vec<String>,
    /// Source column type families (DB-05 will offer the finer
    /// `CellType`; the family is what exists in commit order).
    pub column_types: Vec<DataTypeFamily>,
}

// A record only proves the source while the system clipboard still
// contains the corresponding text. Windows can normalize its line endings.
thread_local! {
    static COPY_SOURCE: RefCell<Option<(ClipboardSource, Option<String>)>> = const { RefCell::new(None) };
    static ROW_COPY: RefCell<Option<(RowCopyPayload, String)>> = const { RefCell::new(None) };
}

pub fn record_clipboard_source(source: ClipboardSource, text: Option<&str>) {
    COPY_SOURCE.set(Some((source, text.map(normalize_clipboard_text))));
}

pub fn peek_clipboard_source() -> Option<ClipboardSource> {
    COPY_SOURCE.with_borrow(|record| Some(record.as_ref()?.0.clone()))
}

pub fn source_for_clipboard_text(text: &str) -> Option<ClipboardSource> {
    COPY_SOURCE.with_borrow(|record| {
        let (source, copied) = record.as_ref()?;
        let copied = copied.as_ref()?;
        (normalize_clipboard_text(text) == *copied).then(|| source.clone())
    })
}

pub fn clear_clipboard_source() {
    COPY_SOURCE.set(None);
}

pub fn record_row_copy(payload: RowCopyPayload, text: &str) {
    ROW_COPY.set(Some((payload, normalize_clipboard_text(text))));
}

pub fn peek_row_copy() -> Option<RowCopyPayload> {
    ROW_COPY.with_borrow(|record| Some(record.as_ref()?.0.clone()))
}

pub fn row_copy_for_clipboard_text(text: &str) -> Option<RowCopyPayload> {
    ROW_COPY.with_borrow(|record| {
        let (payload, copied) = record.as_ref()?;
        (normalize_clipboard_text(text) == *copied).then(|| payload.clone())
    })
}

pub fn clear_row_copy() {
    ROW_COPY.set(None);
}

fn api_context(context: &TableChangeContext) -> api::InboundTableChangeContext {
    api::InboundTableChangeContext {
        connection_id: context.connection_id.clone().unwrap_or_default(),
        db_session_id: context.db_session_id.clone(),
        driver_type: context.driver_type.clone().unwrap_or_default(),
        database: context.database.clone().unwrap_or_default(),
        schema: context.schema.clone(),
        table: context.table.clone(),
    }
}

pub fn table_change_key(context: Option<&TableChangeContext>) -> String {
    api::table_change_key(context.map(api_context).as_ref())
}

/// `(rowIndex, columnName)` → stable key, shared with
/// `pending_cell_keys` and the tests.
pub fn pending_cell_key(row_index: usize, column_name: &str) -> String {
    format!("{row_index}:{column_name}")
}

// ── Paste planning ───────────────────────────────────────────────────────────

/// `PasteOverflow`: `Expand` grows the region (the PRD behaviour),
/// `Clip` keeps the paste inside the selected rectangle.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PasteOverflow {
    #[default]
    Expand,
    Clip,
}

/// `PastePlanOptions` (the defaults resolved: `overflow` = Expand,
/// `null_literal` = "NULL").
pub struct PastePlanOptions<'a> {
    pub matrix: &'a ClipboardMatrix,
    /// Landing cell — always the **top-left** of the normalized region,
    /// never the raw anchor.
    pub anchor: &'a CellCoord,
    /// Displayed columns, in render order.
    pub column_order: &'a [String],
    /// The page's column metadata (`TableState.columns`).
    pub columns: &'a [ColumnSchema],
    /// The original region when pasting into a region; `None` for a
    /// single cell.
    pub region: Option<GridClipboardRange>,
    /// Rows on the current page: both the expansion bound and the
    /// truncation bound.
    pub page_row_count: usize,
    pub overflow: PasteOverflow,
    /// Case-insensitive NULL literal (default `'NULL'`); `\N` is always
    /// recognized as well.
    pub null_literal: &'a str,
    /// `(rowIndex, columnName)` keys already staged, to count what the
    /// paste will overwrite.
    pub pending_cell_keys: Option<&'a std::collections::HashSet<String>>,
    /// Where the clipboard content came from, when this application
    /// copied it (L1).
    pub source: Option<&'a ClipboardSource>,
    /// The target table's context, used only for the same-table test.
    pub context: Option<&'a TableChangeContext>,
}

/// How the block was aligned.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PasteAlignment {
    ByName,
    ByPosition,
    /// The block never reached planning (empty/oversized).
    #[default]
    Unknown,
}

/// `PastePlan`: only the cells to write; "do not write" cells are
/// absent from `writes`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PastePlan {
    pub writes: Vec<CellPasteWrite>,
    /// Area actually written; `None` when nothing is written.
    pub bounds: Option<GridClipboardRange>,
    pub problems: Vec<PasteProblem>,
    /// Cells skipped (read-only column, NOT NULL conflict, out of
    /// bounds, off-grid).
    pub skipped: usize,
    /// Staged changes the paste will overwrite.
    pub overwritten_pending: usize,
    /// Columns skipped wholesale because they are not writable
    /// (deduplicated, in order).
    pub skipped_columns: Vec<String>,
    /// `None` = the source is unknown (it cannot be judged), which is
    /// **not** the same as `Some(false)`.
    pub cross_table: Option<bool>,
    pub alignment: PasteAlignment,
    /// Source columns dropped by name alignment. **Not one of their
    /// cells is written.**
    pub dropped_columns: Vec<String>,
    /// The caller **must** confirm before staging. Always `true` unless
    /// the source proves same-table.
    pub requires_confirmation: bool,
    /// Source columns that found a same-named target column (0 when
    /// aligning by position).
    pub matched_columns: usize,
    /// Matrix width, for the confirmation text.
    pub total_columns: usize,
}

/// The hook uses unsigned page indices. Plan relative to the anchor so even
/// a high page index fits the API's signed coordinates. Keep one preceding
/// row to distinguish a clipped anchor from a completely empty page.
pub fn plan_paste(options: &PastePlanOptions) -> PastePlan {
    let base = options.anchor.row_index.saturating_sub(1);
    let local_row = |row: usize| i64::try_from(row.saturating_sub(base)).unwrap_or(i64::MAX);
    let page_row_count = if options.page_row_count == 0 {
        0
    } else {
        local_row(options.page_row_count).max(1)
    };
    let mut plan = api::plan_paste(&api::PastePlanOptions {
        matrix: options.matrix,
        anchor: api::GridClipboardAnchor {
            row_index: local_row(options.anchor.row_index),
            column_name: options.anchor.column_name.clone(),
        },
        column_order: options.column_order.to_vec(),
        columns: options.columns.iter().map(api_column).collect(),
        region: options
            .region
            .as_ref()
            .map(|region| api::GridClipboardRange {
                top_row: local_row(region.top_row),
                bottom_row: local_row(region.bottom_row),
                left_column: region.left_column.clone(),
                right_column: region.right_column.clone(),
            }),
        page_row_count,
        overflow: match options.overflow {
            PasteOverflow::Clip => api::PasteOverflow::Clip,
            PasteOverflow::Expand => api::PasteOverflow::Expand,
        },
        null_literal: options.null_literal.to_owned(),
        // The pending keys use absolute page indices. Count them after translation.
        pending_cell_keys: Default::default(),
        source: options.source.map(|source| api::ClipboardSource {
            table_key: source.table_key.clone(),
            column_names: source.column_names.clone(),
            column_types: source
                .column_types
                .iter()
                .map(|ty| ty.as_str().to_owned())
                .collect(),
        }),
        context: options.context.map(api_context),
    });

    // The grid clips to zero columns when there is no region. The shared
    // planner uses the full page in that case. Keep alignment, clipping
    // and batch diagnostics, but no cell was a candidate for writing.
    if options.overflow == PasteOverflow::Clip
        && options.region.is_none()
        && plan.alignment != api::PasteAlignment::Unknown
    {
        plan.skipped += plan.writes.len();
        plan.writes.clear();
        plan.skipped_columns.clear();
        plan.bounds = None;
        plan.problems.retain(|problem| {
            matches!(
                problem.code,
                api::PasteProblemCode::OutOfBounds | api::PasteProblemCode::ColumnMismatch
            )
        });
    }

    let page_row = |row: i64| base + row as usize;
    let writes: Vec<_> = plan
        .writes
        .into_iter()
        .map(|write| CellPasteWrite {
            row_index: page_row(write.row_index),
            column_name: write.column_name,
            value: (!write.value.is_null()).then_some(write.value),
        })
        .collect();
    let overwritten_pending = options.pending_cell_keys.map_or(0, |keys| {
        writes
            .iter()
            .filter(|write| keys.contains(&pending_cell_key(write.row_index, &write.column_name)))
            .count()
    });
    PastePlan {
        writes,
        bounds: plan.bounds.map(|bounds| GridClipboardRange {
            top_row: page_row(bounds.top_row),
            bottom_row: page_row(bounds.bottom_row),
            left_column: bounds.left_column,
            right_column: bounds.right_column,
        }),
        problems: plan.problems.into_iter().map(Into::into).collect(),
        skipped: plan.skipped,
        overwritten_pending,
        skipped_columns: plan.skipped_columns,
        cross_table: plan.cross_table,
        alignment: match plan.alignment {
            api::PasteAlignment::ByName => PasteAlignment::ByName,
            api::PasteAlignment::ByPosition => PasteAlignment::ByPosition,
            api::PasteAlignment::Unknown => PasteAlignment::Unknown,
        },
        dropped_columns: plan.dropped_columns,
        requires_confirmation: plan.requires_confirmation,
        matched_columns: plan.matched_columns,
        total_columns: plan.total_columns,
    }
}

/// `recordClipboardSource`'s `columnTypes`: the family each source
/// column classifies into (`classifyDataType` with no driver hints —
/// the hint-less call is exactly the behaviour a caller that has no
/// `DatabaseTypeMeta` at hand gets, 00-contracts R4).
pub fn classify_data_type_family(data_type: Option<&str>) -> DataTypeFamily {
    cell_type_to_data_type_family(resolve_cell_type(data_type, None))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hooks::grid_clipboard_helpers::{
        parse_clipboard_matrix, paste_code, ClipboardParseResult,
    };

    #[test]
    fn page_indices_survive_clipping_and_pending_write_detection() {
        let ClipboardParseResult::Ok { matrix, .. } = parse_clipboard_matrix("a\nb\nc") else {
            panic!("three valid rows");
        };
        let start = usize::MAX - 2;
        let anchor = CellCoord {
            row_index: start,
            column_name: "v".into(),
        };
        let columns = [ColumnSchema {
            name: "v".into(),
            data_type: "text".into(),
            nullable: true,
            default_value: None,
            is_primary_key: false,
            is_auto_increment: false,
            comment: None,
        }];
        let pending = [pending_cell_key(start + 1, "v")].into_iter().collect();
        let mut options = PastePlanOptions {
            matrix: &matrix,
            anchor: &anchor,
            column_order: &["v".into()],
            columns: &columns,
            region: None,
            page_row_count: usize::MAX,
            overflow: PasteOverflow::Expand,
            null_literal: "NULL",
            pending_cell_keys: Some(&pending),
            source: None,
            context: None,
        };

        let plan = plan_paste(&options);
        assert_eq!(plan.writes.len(), 2);
        assert_eq!(plan.writes[0].row_index, start);
        assert_eq!(plan.writes[1].row_index, start + 1);
        let bounds = plan.bounds.unwrap();
        assert_eq!((bounds.top_row, bounds.bottom_row), (start, start + 1));
        assert_eq!(plan.overwritten_pending, 1);
        assert_eq!(plan.skipped, 1);
        assert_eq!(plan.problems[0].code, paste_code::OUT_OF_BOUNDS);

        // Clip with no selected region must not silently grow to the entire page.
        options.overflow = PasteOverflow::Clip;
        let clipped = plan_paste(&options);
        assert!(clipped.writes.is_empty());
        assert!(clipped.bounds.is_none());
        assert_eq!(clipped.overwritten_pending, 0);
        assert_eq!(clipped.skipped, 3);
        assert_eq!(clipped.problems, plan.problems);
    }

    #[test]
    fn clipboard_proof_is_isolated_between_ui_threads() {
        record_clipboard_source(
            ClipboardSource {
                table_key: "a".into(),
                column_names: vec!["v".into()],
                column_types: vec![DataTypeFamily::Text],
            },
            Some("a\nb"),
        );
        record_row_copy(
            RowCopyPayload {
                table_key: "a".into(),
                column_names: vec!["v".into()],
                rows: vec![vec![Value::Null]],
            },
            "a\nb",
        );
        std::thread::spawn(|| {
            assert!(source_for_clipboard_text("a\nb").is_none());
            assert!(row_copy_for_clipboard_text("a\nb").is_none());
        })
        .join()
        .unwrap();
        assert!(source_for_clipboard_text("a\rb").is_some());
        assert!(row_copy_for_clipboard_text("a\r\nb").is_some());
        clear_clipboard_source();
        clear_row_copy();
    }
}
