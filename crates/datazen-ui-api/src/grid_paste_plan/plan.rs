use std::borrow::Borrow;
use std::collections::{HashMap, HashSet};

use serde_json::Value;

use super::clipboard::{pending_cell_key, table_change_key};
use super::types::{
    CellPasteWrite, ColumnWritability, ColumnWritabilityReason, PasteAlignment, PasteOverflow,
    PastePlan, PastePlanOptions,
};
use crate::types::ColumnSchema;
use crate::{
    ClipboardMatrix, PasteProblem, PasteProblemCode, GRID_PASTE_MAX_BYTES, GRID_PASTE_MAX_CELLS,
};

fn problem(
    code: PasteProblemCode,
    row: Option<i64>,
    column: Option<&str>,
    detail: Option<String>,
) -> PasteProblem {
    PasteProblem {
        code,
        row,
        column: column.map(str::to_owned),
        detail,
    }
}

fn empty_plan(width: usize) -> PastePlan {
    PastePlan {
        writes: Vec::new(),
        bounds: None,
        problems: Vec::new(),
        skipped: 0,
        overwritten_pending: 0,
        skipped_columns: Vec::new(),
        cross_table: None,
        alignment: PasteAlignment::Unknown,
        dropped_columns: Vec::new(),
        requires_confirmation: true,
        matched_columns: 0,
        total_columns: width,
    }
}

pub fn column_writability(column: Option<&ColumnSchema>) -> ColumnWritability {
    match column {
        None => ColumnWritability {
            writable: false,
            reason: Some(ColumnWritabilityReason::UnknownColumn),
        },
        Some(schema) if schema.is_auto_increment == Some(true) => ColumnWritability {
            writable: false,
            reason: Some(ColumnWritabilityReason::AutoIncrement),
        },
        _ => ColumnWritability {
            writable: true,
            reason: None,
        },
    }
}

pub fn plan_paste(options: &PastePlanOptions<impl Borrow<ClipboardMatrix>>) -> PastePlan {
    let matrix = options.matrix.borrow();
    let height = matrix.cells.len();
    let width = matrix.cells.first().map_or(0, Vec::len);
    let mut plan = empty_plan(width);

    if height == 0 || width == 0 {
        plan.problems = vec![problem(PasteProblemCode::Empty, None, None, None)];
        return plan;
    }
    let cell_count = height.saturating_mul(width);
    if cell_count > GRID_PASTE_MAX_CELLS || matrix.byte_length > GRID_PASTE_MAX_BYTES {
        plan.problems = vec![problem(
            PasteProblemCode::TooLarge,
            None,
            None,
            Some(cell_count.to_string()),
        )];
        return plan;
    }

    // Resolve names once per column, not once per cell. For repeated names
    // the original first-match lookup determines both clipping and bounds.
    let mut positions = HashMap::with_capacity(options.column_order.len());
    for (index, name) in options.column_order.iter().enumerate() {
        positions.entry(name.as_str()).or_insert(index);
    }
    let position = |name: &String| positions.get(name.as_str()).copied();
    let mut mapping = Vec::new();
    if let Some(source) = options
        .source
        .as_ref()
        .filter(|s| s.column_names.len() == width)
    {
        mapping = source.column_names.iter().map(position).collect();
        plan.matched_columns = mapping.iter().flatten().count();
        if plan.matched_columns != 0 {
            plan.alignment = PasteAlignment::ByName;
            let mut dropped = HashSet::new();
            for (name, target) in source.column_names.iter().zip(&mapping) {
                if target.is_none() && dropped.insert(name) {
                    plan.dropped_columns.push(name.clone());
                }
            }
        }
    }
    if plan.matched_columns == 0 {
        let landing = options
            .region
            .as_ref()
            .map_or(&options.anchor.column_name, |r| &r.left_column);
        let Some(left) = position(landing) else {
            plan.problems = vec![problem(PasteProblemCode::NoWritableCell, None, None, None)];
            return plan;
        };
        plan.alignment = PasteAlignment::ByPosition;
        mapping = (0..width)
            .map(|offset| options.column_order.get(left + offset).and_then(position))
            .collect();
    }

    let source_key = options
        .source
        .as_ref()
        .map(|source| source.table_key.as_str());
    let target_key = options
        .context
        .as_ref()
        .map(|context| table_change_key(Some(context)));
    plan.cross_table = source_key
        .zip(target_key.as_deref())
        .map(|(source, target)| source != target);
    plan.requires_confirmation = plan.cross_table != Some(false);

    let row_start = options.anchor.row_index;
    if row_start < 0 || options.page_row_count <= 0 {
        plan.problems = vec![problem(PasteProblemCode::OutOfBounds, None, None, None)];
        return plan;
    }

    let column_by_name: HashMap<&str, &ColumnSchema> = options
        .columns
        .iter()
        .map(|column| (column.name.as_str(), column))
        .collect();
    let clip = options
        .region
        .as_ref()
        .filter(|_| options.overflow == PasteOverflow::Clip);
    let right = clip.map_or(options.column_order.len(), |r| {
        position(&r.right_column).map_or(0, |i| i + 1)
    });
    let last_row = options.page_row_count - 1;
    let bottom_edge = clip.map_or(last_row, |r| r.bottom_row.min(last_row));
    let null_literal = options.null_literal.to_lowercase();
    let is_null = |text: &str| {
        text.is_empty()
            || text == "\\N"
            || if text.is_ascii() {
                text.eq_ignore_ascii_case(&null_literal)
            } else {
                text.to_lowercase() == null_literal
            }
    };
    let mut writes = Vec::new();
    let mut problems = Vec::new();
    let mut unwritable_columns = HashSet::new();
    let mut skipped_column_order: Vec<String> = Vec::new();
    let mut skipped = 0usize;
    let mut clipped = 0usize;
    let mut overwritten_pending = 0usize;
    let mut min_row: Option<i64> = None;
    let mut max_row: Option<i64> = None;
    let mut min_column: Option<usize> = None;
    let mut max_column: Option<usize> = None;

    for matrix_row in 0..height {
        let row_index = row_start + matrix_row as i64;
        if row_index > bottom_edge {
            clipped += width;
            continue;
        }
        for (matrix_column, target) in mapping.iter().enumerate() {
            let Some(column_position) = target.filter(|index| *index < right) else {
                skipped += 1;
                continue;
            };
            let column_name = &options.column_order[column_position];
            let column = column_by_name.get(column_name.as_str()).copied();
            let writability = column_writability(column);
            if !writability.writable {
                skipped += 1;
                if unwritable_columns.insert(column_name) {
                    if writability.reason == Some(ColumnWritabilityReason::AutoIncrement) {
                        skipped_column_order.push(column_name.clone());
                    }
                    problems.push(problem(
                        PasteProblemCode::ReadOnly,
                        None,
                        Some(column_name),
                        writability.reason.map(|reason| reason.as_str().to_owned()),
                    ));
                }
                continue;
            }
            let text = matrix
                .cells
                .get(matrix_row)
                .and_then(|row| row.get(matrix_column))
                .map_or("", String::as_str);
            let quoted = matrix
                .quoted
                .get(matrix_row)
                .and_then(|row| row.get(matrix_column))
                .copied()
                .unwrap_or(false);
            let value = if quoted {
                Value::String(text.to_owned())
            } else if is_null(text) {
                if column.is_some_and(|schema| !schema.nullable) {
                    skipped += 1;
                    problems.push(problem(
                        PasteProblemCode::NotNullEmpty,
                        Some(matrix_row as i64),
                        Some(column_name),
                        None,
                    ));
                    continue;
                }
                Value::Null
            } else {
                Value::String(text.to_owned())
            };
            if !options.pending_cell_keys.is_empty()
                && options
                    .pending_cell_keys
                    .contains(&pending_cell_key(row_index, column_name))
            {
                overwritten_pending += 1;
            }
            writes.push(CellPasteWrite {
                row_index,
                column_name: column_name.clone(),
                value,
            });
            min_row = Some(min_row.map_or(row_index, |value| value.min(row_index)));
            max_row = Some(max_row.map_or(row_index, |value| value.max(row_index)));
            min_column =
                Some(min_column.map_or(column_position, |value| value.min(column_position)));
            max_column =
                Some(max_column.map_or(column_position, |value| value.max(column_position)));
        }
    }

    if !plan.dropped_columns.is_empty() {
        problems.push(problem(
            PasteProblemCode::ColumnMismatch,
            None,
            None,
            Some(plan.dropped_columns.join(", ")),
        ));
    }
    if clipped > 0 {
        problems.push(problem(
            PasteProblemCode::OutOfBounds,
            None,
            None,
            Some(clipped.to_string()),
        ));
    }
    if writes.is_empty() && !unwritable_columns.is_empty() {
        let target_columns: HashSet<_> = mapping.iter().flatten().collect();
        if !target_columns.is_empty() && unwritable_columns.len() >= target_columns.len() {
            problems.push(problem(PasteProblemCode::NoWritableCell, None, None, None));
        }
    }

    plan.writes = writes;
    plan.problems = problems;
    plan.skipped = skipped + clipped;
    plan.overwritten_pending = overwritten_pending;
    plan.skipped_columns = skipped_column_order;
    plan.bounds = match (min_row, max_row, min_column, max_column) {
        (Some(top), Some(bottom), Some(left), Some(right)) => Some(crate::GridClipboardRange {
            top_row: top,
            bottom_row: bottom,
            left_column: options.column_order[left].clone(),
            right_column: options.column_order[right].clone(),
        }),
        _ => None,
    };
    plan
}
