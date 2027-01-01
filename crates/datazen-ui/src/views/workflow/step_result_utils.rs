//! Present the canonical workflow report without rebuilding a UI-only DTO.
//! Rows remain borrowed from the original engine payload; order, precision
//! and the distinction between missing and explicit NULL are preserved.

use rune::Color;
use serde_json::Value;

use crate::icons::{ICON_CLOCK, ICON_SKIP_FORWARD};
use crate::ui::prelude::*;

pub use datazen_ui_api::{
    StepExecutionResult, StepStatus as WorkflowStepStatus, WorkflowExecutionResult,
};

/// The admitted legacy summary never had a step type. A blank string carries
/// that absence in the canonical DTO without a second report shape.
pub(super) fn reported_step_type(step: &StepExecutionResult) -> Option<&str> {
    (!step.step_type.is_empty()).then_some(step.step_type.as_str())
}

/// Text ✓/✗ are in the font pool; skipped and timed out use the real icons.
pub(super) fn step_status_mark(status: WorkflowStepStatus, key: impl Into<String>, k: &Kit) -> El {
    let mark = match status {
        WorkflowStepStatus::Success => text("✓").font(k.ty.text_xsmall),
        WorkflowStepStatus::Failed => text("✗").font(k.ty.text_xsmall),
        WorkflowStepStatus::Skipped => icon(&ICON_SKIP_FORWARD, 12.0),
        WorkflowStepStatus::TimedOut => icon(&ICON_CLOCK, 12.0),
    };
    mark.key(key.into()).color(step_status_ink(status, k)).shrink()
}

fn step_status_ink(status: WorkflowStepStatus, k: &Kit) -> Color {
    match status {
        WorkflowStepStatus::Success => k.c.success.fg,
        WorkflowStepStatus::Skipped => k.c.warning.fg,
        WorkflowStepStatus::Failed | WorkflowStepStatus::TimedOut => k.c.danger.fg,
    }
}

/// React's default column typing (`c.dataType || 'text'`), the type every
/// column `stepToStatementResult` assembles carries when the step's result
/// declared none — or declared as an empty string, which React's falsy `||`
/// defaults exactly like an absent one.
const DEFAULT_COLUMN_TYPE: &str = "text";

/// One preview column: React's `{ name, dataType? }` from
/// `extractStepColumnNames`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StepColumn {
    pub name: String,
    pub data_type: Option<String>,
}

// The wire types `stepToStatementResult` assembles (`driverCommands.ts`):
// the same `ColumnInfo`/`StatementResult` the aggregate exports. The step
// conversion fills the React defaults (`dataType || 'text'`, `nullable:
// true`) and never sets the provenance legs — they stay `None`.
pub use datazen_ui_api::{ColumnInfo, StatementResult};

/// The original host cells and the normalized column mapping for this result.
pub struct StepRows<'a> {
    view: &'a Value,
    raw: &'a [Value],
    pub columns: Vec<StepColumn>,
    named: bool,
}

impl StepColumn {
    pub(super) fn statement_type(&self) -> &str {
        self.data_type
            .as_deref()
            .filter(|kind| !kind.is_empty())
            .unwrap_or(DEFAULT_COLUMN_TYPE)
    }
}

impl<'a> StepRows<'a> {
    pub fn len(&self) -> usize {
        self.raw.len()
    }

    pub fn is_empty(&self) -> bool {
        self.raw.is_empty()
    }

    pub fn headers(&self) -> impl Iterator<Item = (&str, &str)> {
        self.columns
            .iter()
            .map(|column| (column.name.as_str(), column.statement_type()))
    }

    pub fn rows_count(&self) -> usize {
        self.view
            .get("rows_count")
            .and_then(Value::as_u64)
            .map_or(self.len(), |count| count as usize)
    }

    pub(super) fn is_projectable(&self) -> bool {
        // Non-objects in name-based rows render as blanks. Positional tails
        // must all be arrays, even beyond first-frame samples.
        !self.columns.is_empty() && (self.named || self.raw.iter().all(Value::is_array))
    }

    pub(super) fn named(&self) -> bool {
        self.named
    }

    pub(super) fn cell(&self, row: usize, column: usize) -> Option<&'a Value> {
        let row = self.raw.get(row)?;
        if self.named {
            row.get(self.columns.get(column)?.name.as_str())
        } else {
            row.get(column)
        }
    }

    pub(super) fn row(&self, index: usize) -> impl Iterator<Item = Option<&'a Value>> + '_ {
        let width = if self.named {
            self.columns.len()
        } else {
            self.raw
                .get(index)
                .and_then(Value::as_array)
                .map_or(0, Vec::len)
        };
        (0..width).map(move |column| self.cell(index, column))
    }

    pub fn is_chartable(&self) -> bool {
        chartable(
            self.len(),
            self.columns.iter().map(StepColumn::statement_type),
            |row, column| self.cell(row, column),
        )
    }

    fn owned_rows(&self) -> Vec<Vec<Option<Value>>> {
        (0..self.len())
            .map(|row| self.row(row).map(|cell| cell.cloned()).collect())
            .collect()
    }
}

/// React's `extractStepColumnNames`: the `columns` array wins when it has
/// entries, otherwise the first row object's keys; nothing extractable is
/// `[]`. React's `undefined` result is the caller's `Option<&Value>` (the
/// same stance the `StepExecutionResult::result` field takes).
///
/// A `columns` entry without a string `name` is dropped rather than kept as
/// a nameless column: React would hand `{ name: undefined }` on to the row
/// mapping (`obj[undefined]` → null cells), the port refuses to invent a
/// column nobody can read — and if that empties the set, the row-key
/// fallback takes over exactly like React's `cols.length > 0` check.
pub fn extract_step_column_names(result: &Value) -> Vec<StepColumn> {
    if let Some(cols) = result.get("columns").and_then(Value::as_array) {
        let named: Vec<StepColumn> = cols
            .iter()
            .filter_map(|col| {
                let name = col.get("name")?.as_str()?.to_owned();
                let data_type = col
                    .get("dataType")
                    .and_then(Value::as_str)
                    .map(str::to_owned);
                Some(StepColumn { name, data_type })
            })
            .collect();
        if !named.is_empty() {
            return named;
        }
    }
    if let Some(rows) = result.get("rows").and_then(Value::as_array) {
        if let Some(first) = rows.first().and_then(Value::as_object) {
            return first
                .keys()
                .map(|name| StepColumn {
                    name: name.clone(),
                    data_type: None,
                })
                .collect();
        }
    }
    Vec::new()
}

/// Borrow the layout even for a malformed positional tail, so export can
/// still enforce its size guard before it decides whether to display rows.
pub(super) fn step_row_layout(step: &StepExecutionResult) -> Option<StepRows<'_>> {
    let result = step.result.as_ref()?;
    let slot = result.get("rows")?;
    let view = if slot.is_object() { slot } else { result };
    let raw = view.get("rows")?.as_array()?;
    let named = raw.first().is_some_and(Value::is_object);
    let columns = extract_step_column_names(view);
    Some(StepRows {
        view,
        raw,
        columns,
        named,
    })
}

pub fn step_rows(step: &StepExecutionResult) -> Option<StepRows<'_>> {
    step_row_layout(step).filter(StepRows::is_projectable)
}

/// Materialize the wire shape only for consumers that ask for owned rows.
pub fn step_to_statement_result(step: &StepExecutionResult) -> Option<StatementResult> {
    let view = step_rows(step)?;
    Some(StatementResult {
        sql: step.sql_executed.clone().unwrap_or_default(),
        columns: view
            .headers()
            .map(|(name, data_type)| ColumnInfo {
                name: name.to_owned(),
                data_type: data_type.to_owned(),
                nullable: true,
            })
            .collect(),
        rows: view.owned_rows(),
        execution_time_ms: view
            .view
            .get("execution_time_ms")
            .and_then(Value::as_u64)
            .unwrap_or(step.execution_time_ms),
        source: None,
        runtime_binding: None,
        provenance: None,
        rows_affected: None,
        truncated: None,
        pinned: None,
    })
}

// The chart's mode check uses the same numeric declaration and the first
// 50 actual cells regardless of which workflow surface is rendering.
fn chartable<'a, 'b>(
    len: usize,
    types: impl Iterator<Item = &'a str>,
    cell: impl Fn(usize, usize) -> Option<&'b Value>,
) -> bool {
    len != 0
        && types.enumerate().any(|(index, declared)| {
            infers_numeric(
                declared,
                (0..len.min(50)).filter_map(|row| cell(row, index)),
            )
        })
}

fn infers_numeric<'a>(declared: &str, sample: impl Iterator<Item = &'a Value>) -> bool {
    let declared = declared.to_lowercase();
    if declared.contains("bool") {
        return false; // React: 'boolean'
    }
    if [
        "int", "serial", "double", "numeric", "decimal", "real", "float", "money", "bigint",
        "smallint",
    ]
    .iter()
    .any(|word| declared.contains(word))
    {
        return true; // React: 'numeric' by declaration
    }
    if ["timestamp", "date", "time"]
        .iter()
        .any(|word| declared.contains(word))
    {
        return false; // React: 'datetime' by declaration
    }
    // Null values don't supply evidence for or against a numeric field.
    let mut non_null = sample.filter(|value| !value.is_null());
    non_null
        .next()
        .is_some_and(|first| numeric_like(first) && non_null.all(numeric_like))
}

/// React's `isNumericLike`: a JSON number, or a non-empty string that parses
/// to a number that is not `NaN` (React's `Number('NaN')` is `NaN`, so a
/// NaN sentinel string is not numeric-like; Rust's parser would otherwise
/// accept it). The other JS-number-string edges — hex literals, the exact
/// `Infinity` spellings — stay the port's honesty: decimal and scientific
/// notation are the shapes a result set actually carries.
fn numeric_like(value: &Value) -> bool {
    match value {
        Value::Number(_) => true,
        Value::String(text) => {
            let trimmed = text.trim();
            !trimmed.is_empty() && trimmed.parse::<f64>().is_ok_and(|n| !n.is_nan())
        }
        _ => false,
    }
}

/// React's `String(value)` projection for preview cells and AI results:
/// arrays join their elements with commas, objects become
/// `[object Object]`; `null`/`undefined` are the caller's null branch.
pub fn js_string(value: &Value) -> String {
    match value {
        Value::Null => "null".to_owned(),
        Value::Bool(flag) => flag.to_string(),
        Value::Number(number) => number.to_string(),
        Value::String(text) => text.clone(),
        Value::Array(items) => items.iter().map(js_string).collect::<Vec<_>>().join(","),
        Value::Object(_) => "[object Object]".to_owned(),
    }
}

#[cfg(test)]
mod tests;
