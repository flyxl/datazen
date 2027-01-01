//! Port of `packages/frontend/src/windows/workflow/workflowStepResultUtils.tsx`
//! (the workflow run's step-result helpers) plus the view models those helpers
//! operate on, and the chartability judgement the execution-result panel
//! renders from.
//!
//! The React file exports three helpers, all ported here:
//!
//! - **`StepStatusIcon`** — the status → mark ladder: the glyph and the
//!   Tailwind colour class the icon paints in
//!   ([`WorkflowStepStatus::icon_glyph`] and
//!   [`WorkflowStepStatus::icon_ink`], with [`StatusInk::color`] resolving
//!   the class onto the kit's semantic palette: `text-green-500` → the
//!   success green, `text-yellow-500` → the warning yellow, `text-red-400`
//!   → the danger red).
//! - **`extractStepColumnNames`** — [`extract_step_column_names`]: the
//!   declared `columns` array wins, else the first row object's keys, else
//!   nothing.
//! - **`stepToStatementResult`** — [`step_to_statement_result`]: the two
//!   null guards (no result rows / nothing extractable as columns), the
//!   [`ColumnInfo`] assembly (`dataType || 'text'`, `nullable: true`), the
//!   object/array row conversion and the sql/timing projections, returned
//!   as the [`StatementResult`] mirror.
//!
//! The full and compact views both read an original report through `StepRows`.
//! The formal statement adapter remains available to explicitly own rows;
//! no rendering path materializes it.
//!
//! The chartability judgement (`isChartableResult` from
//! `lib/chart/fieldInference.ts`) stays the chartability-relevant slice
//! ([`StepRows::is_chartable`]); the rest of that file (the full field
//! inference) is T079's port, not this one's.
//!
//! The view models mirror the contract types in
//! `packages/backend-client/src/types/workflow.ts` (`StepExecutionResult`,
//! `WorkflowExecutionResult`, `StepStatus`) and
//! `packages/backend-client/src/types/driverCommands.ts` (`ColumnInfo`,
//! `StatementResult`, `Value`). The API crate (`datazen-ui-api`) only
//! carries the lite run report (`WorkflowStepResult { step, ok, summary }`),
//! so the full shapes live here until the host contract formalises them —
//! WorkflowPage (T147) is the first consumer that needs typed steps — and
//! `WorkflowExecutionResult::from_step_results` is the honest projection
//! that bridges the two today.

use rune::Color;
use serde_json::Value;

use crate::ui::kit::kit;

/// React's default column typing (`c.dataType || 'text'`), the type every
/// column `stepToStatementResult` assembles carries when the step's result
/// declared none — or declared as an empty string, which React's falsy `||`
/// defaults exactly like an absent one.
const DEFAULT_COLUMN_TYPE: &str = "text";

/// Mirror of `StepStatus` (`'success' | 'failed' | 'skipped' | 'timed_out'`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkflowStepStatus {
    Success,
    Failed,
    Skipped,
    TimedOut,
}

impl WorkflowStepStatus {
    /// Parse the contract's status string; anything it does not name is the
    /// failure bucket, exactly like React's icon ladders (unknown → `✗`
    /// red).
    ///
    /// The panel matches on the enum (the lite run report carries booleans,
    /// and `from_step_results` maps them); the string parse is the ladder's
    /// entry for the day a host contract hands statuses as strings —
    /// WorkflowPage (T147) is the first consumer — the same reusable-VM
    /// stance as the enum's own allow, pinned by the tests.
    pub fn from_str(value: &str) -> Self {
        match value {
            "success" => Self::Success,
            "skipped" => Self::Skipped,
            "timed_out" => Self::TimedOut,
            _ => Self::Failed,
        }
    }

    /// React's `StepStatusIcon` glyph for the status — the literal text mark
    /// the component renders (`✓` / `⏭` / `⏱` / `✗`).
    ///
    /// The glyph strings are the ladder's honest data. A consumer whose font
    /// pool cannot shape `⏭`/`⏱` draws the lucide skip-forward / clock icons
    /// in the ink's place instead — the precedent `execution_result_panel`
    /// set for its own inline ladder (which comes from that panel's own
    /// React source, whose colour ladder does not special-case `timed_out`;
    /// this utils ladder does, painting it the warning yellow).
    pub fn icon_glyph(self) -> &'static str {
        match self {
            Self::Success => "✓",
            Self::Skipped => "⏭",
            Self::TimedOut => "⏱",
            Self::Failed => "✗",
        }
    }

    /// React's `StepStatusIcon` colour ladder: green for success, yellow for
    /// skipped and timed-out, red for the failure bucket every unnamed
    /// status parses into.
    pub fn icon_ink(self) -> StatusInk {
        match self {
            Self::Success => StatusInk::Success,
            Self::Skipped | Self::TimedOut => StatusInk::Warning,
            Self::Failed => StatusInk::Danger,
        }
    }
}

/// React's `StepStatusIcon` ink ladder, mapped onto the kit's semantic
/// palette: `text-green-500` → the success green, `text-yellow-500` → the
/// warning yellow, `text-red-400` → the danger red. The ink resolves through
/// the kit's palette — the same tokens `execution_result_panel` paints its
/// own ✓/✗ with — so no raw `oklch` literals enter the port (those live only
/// in `ui/palette.rs`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusInk {
    Success,
    Warning,
    Danger,
}

impl StatusInk {
    /// The ink resolved through the kit's semantic palette for one
    /// appearance.
    pub fn color(self, dark: bool) -> Color {
        let palette = &kit(dark).c;
        match self {
            Self::Success => palette.success.fg,
            Self::Warning => palette.warning.fg,
            Self::Danger => palette.danger.fg,
        }
    }
}

/// Mirror of `StepExecutionResult`. `step_type` is `Option`: the React type
/// declares it required, but the lite run report the page feeds today types
/// no steps, and the panel omits the `[{type}]` chip rather than displaying a
/// type nobody reported (the chip returns when the typed contract lands).
#[derive(Clone, Debug)]
pub struct StepExecutionResult {
    pub step_id: String,
    pub step_type: Option<String>,
    pub status: WorkflowStepStatus,
    /// `result?: Record<string, unknown>` — carried as the raw JSON the
    /// host's engine would send; `None` is React's `undefined`.
    pub result: Option<Value>,
    pub execution_time_ms: u64,
    pub error: Option<String>,
    pub connection_name: Option<String>,
    pub sql_executed: Option<String>,
}

/// Mirror of `WorkflowExecutionResult`.
#[derive(Clone, Debug)]
pub struct WorkflowExecutionResult {
    pub success: bool,
    pub final_output: String,
    pub steps: Vec<StepExecutionResult>,
    pub total_time_ms: u64,
    pub error: Option<String>,
}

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

impl WorkflowExecutionResult {
    /// Preserve the real engine's bounded result shape and stable step identities.
    pub fn from_native_report(result: datazen_ui_api::WorkflowExecutionResult) -> Self {
        let steps = result
            .steps
            .into_iter()
            .map(|step| StepExecutionResult {
                step_id: step.step_id,
                step_type: Some(step.step_type),
                status: WorkflowStepStatus::from_str(step.status.as_str()),
                result: step.result,
                execution_time_ms: step.execution_time_ms,
                error: step.error,
                connection_name: step.connection_name,
                sql_executed: step.sql_executed,
            })
            .collect();
        Self {
            success: result.success,
            final_output: result.final_output,
            steps,
            total_time_ms: result.total_time_ms,
            error: result.error,
        }
    }

    /// The honest bridge from the port's lite run report (name / ok /
    /// summary per step) to this VM: every step keeps its text as the id, a
    /// failure carries its summary as the step's error line, and nothing the
    /// lite report never said is invented — no step types, no timing, no
    /// payloads, no workflow-level output or error. The typed contract
    /// replaces this projection when the host formalises the full step
    /// shapes (WorkflowPage, T147, is the first consumer that needs them).
    pub fn from_step_results(results: &[datazen_ui_api::WorkflowStepResult]) -> Self {
        let steps = results
            .iter()
            .map(|r| StepExecutionResult {
                step_id: r.step.clone(),
                step_type: None,
                status: if r.ok {
                    WorkflowStepStatus::Success
                } else {
                    WorkflowStepStatus::Failed
                },
                result: None,
                execution_time_ms: 0,
                error: (!r.ok).then(|| r.summary.clone()),
                connection_name: None,
                sql_executed: None,
            })
            .collect();
        Self {
            success: results.iter().all(|r| r.ok),
            final_output: String::new(),
            steps,
            total_time_ms: 0,
            error: None,
        }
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
