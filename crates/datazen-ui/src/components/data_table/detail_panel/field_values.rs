//! Value classification, display text and legacy inline-edit decisions.
use super::super::{
    column_presentation_plan::PresentationResult,
    quick_look_dialog::{is_blob_type, is_json_value, pretty_json},
    table_header::Column,
};
use super::QUICK_LOOK_MIN_LENGTH;
use crate::support::{formatters::format_cell, to_edit_string::count_code_points};
use crate::ui::prelude::t;
use rune::Key;
use serde_json::Value;

/// The columns the search box leaves visible: React's `filteredColumns`
/// `useMemo` — an empty or blank query keeps every column, otherwise a
/// case-insensitive substring test on the name.
pub fn filtered_columns<'a>(columns: &'a [Column], query: &str) -> Vec<&'a Column> {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return columns.iter().collect();
    }
    columns
        .iter()
        .filter(|column| column.name.to_lowercase().contains(&needle))
        .collect()
}

/// React's `multiRow`: the bulk-edit badge shows when a row is selected and
/// more than one row is in the selection.
pub fn multi_row(row_index: Option<usize>, selected_rows: usize) -> bool {
    row_index.is_some() && selected_rows > 1
}

/// The badge text: `t('detail.editingRows', { count })` — the pack keeps the
/// `{count}` placeholder and the caller formats it (the i18n module's rule).
pub fn editing_rows_text(selected_rows: usize) -> String {
    t("detail.editingRows").replace("{count}", &selected_rows.to_string())
}

/// One field's classification, React's `FieldRow` locals — the same verdicts
/// the same inputs always produce.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldFacts {
    /// `value === null || value === undefined` (`Value::Null` covers both).
    pub is_null: bool,
    /// `type.includes('json') || isJsonValue(value)`.
    pub is_json: bool,
    /// `isBlobType(type)` (the lowercased type name).
    pub is_blob: bool,
    /// `type.includes('text') || isJson || isBlob`.
    pub is_long_text: bool,
    /// `isJson || isBlob || (typeof value === 'string' && value.length > 120)`.
    pub can_quick_look: bool,
    /// `isJson ? prettyJson(value) : null`.
    pub pretty: Option<String>,
}

/// React's `FieldRow` classification. `ty` is the raw column type; the type
/// tests run on its lowercased form (`(column.type ?? '').toLowerCase()`).
pub fn field_facts(ty: Option<&str>, value: &Value) -> FieldFacts {
    let type_lower = ty.unwrap_or_default().to_lowercase();
    let is_json = type_lower.contains("json") || is_json_value(value);
    let is_blob = is_blob_type(&type_lower);
    let is_long_text = type_lower.contains("text") || is_json || is_blob;
    let can_quick_look = is_json
        || is_blob
        || matches!(value, Value::String(s) if count_code_points(s) > QUICK_LOOK_MIN_LENGTH);
    let pretty = if is_json { pretty_json(value) } else { None };
    FieldFacts {
        is_null: value.is_null(),
        is_json,
        is_blob,
        is_long_text,
        can_quick_look,
        pretty,
    }
}

/// The display `<pre>`'s content chain, React's nested ternary in both the
/// editable-display and read-only branches:
///
/// 1. `NULL` — decided before anything else (`isNull`);
/// 2. a presentation plan's `text` result (the T05 read path — consulted
///    only here, never by the editor);
/// 3. `pretty ?? formatCell(value)` (pretty JSON, else the shared formatter).
pub fn displayed_text(
    facts: &FieldFacts,
    value: &Value,
    plan: Option<&super::super::column_presentation_plan::ColumnPresentationPlan>,
) -> String {
    if facts.is_null {
        return "NULL".to_owned();
    }
    if let Some(plan) = plan {
        if let PresentationResult::Text { text, .. } = plan.present(value) {
            return text;
        }
    }
    facts.pretty.clone().unwrap_or_else(|| format_cell(value))
}

/// The blob line's count: a string counts its length, anything else its
/// formatted form (`typeof value === 'string' ? value.length :
/// formatCell(value).length`). Code points, per the crate convention.
pub fn blob_byte_count(value: &Value) -> usize {
    match value {
        Value::String(text) => count_code_points(text),
        other => count_code_points(&format_cell(other)),
    }
}

/// The blob line: `t('detail.blobData') · <n> t('detail.bytes')`.
pub fn blob_line(value: &Value) -> String {
    format!(
        "{} · {} {}",
        t("detail.blobData"),
        blob_byte_count(value),
        t("detail.bytes")
    )
}

// ---------------------------------------------------------------------------
// The inline editor's commit semantics (InlineFieldEditor)
// ---------------------------------------------------------------------------

/// What the editor's commit does, React's `commit` callbacks in order.
#[derive(Clone, Debug, PartialEq)]
pub enum FieldCommit {
    /// `trimmed === toEditString(value)` or `trimmed === '' && isNull` —
    /// nothing to commit.
    NoChange,
    /// `trimmed === ''` → `onCommit(null)`.
    Null,
    /// The typed value to commit.
    Value(Value),
}

/// React's `InlineFieldEditor.commit`, as a pure function over the editor's
/// text. `display` is `toEditString(value)` (the equality guard); the type
/// tests run on the lowercased column type, exactly as the editor receives
/// it.
///
/// The typed arms:
///
/// * int/serial/bigint and float/double/numeric/decimal/real →
///   `Number(trimmed)`; an unparseable text is JS's `NaN`, which the wire
///   carries as `null` — the null commit is that equivalence, kept verbatim;
/// * bool → `trimmed === 'true'`;
/// * json → `JSON.parse(trimmed)`, the raw string when it does not parse;
/// * otherwise the string itself.
pub fn commit_field_edit(
    ty: &str,
    trimmed: &str,
    display: &str,
    value_is_null: bool,
) -> FieldCommit {
    if trimmed == display {
        return FieldCommit::NoChange;
    }
    if trimmed.is_empty() && value_is_null {
        return FieldCommit::NoChange;
    }
    if trimmed.is_empty() {
        return FieldCommit::Null;
    }
    let number = || match trimmed.parse::<f64>() {
        Ok(number) => {
            // JS's `Number("3")` is the JSON integer `3`, and the crate's
            // display paths (`number_text`, `float_whole_to_i64`) already
            // keep whole floats integral — the commit does too.
            if number.is_finite()
                && number.fract() == 0.0
                && number.abs() <= 9_007_199_254_740_991.0
            {
                FieldCommit::Value(serde_json::json!(number as i64))
            } else {
                FieldCommit::Value(serde_json::json!(number))
            }
        }
        // JS commits NaN; JSON.stringify(NaN) is null, so the wire value is
        // null — the faithful commit.
        Err(_) => FieldCommit::Null,
    };
    if ty.contains("int") || ty.contains("serial") || ty.contains("bigint") {
        return number();
    }
    if ty.contains("bool") {
        return FieldCommit::Value(serde_json::json!(trimmed == "true"));
    }
    if ty.contains("float")
        || ty.contains("double")
        || ty.contains("numeric")
        || ty.contains("decimal")
        || ty.contains("real")
    {
        return number();
    }
    if ty.contains("json") {
        return match serde_json::from_str::<Value>(trimmed) {
            Ok(parsed) => FieldCommit::Value(parsed),
            // React's catch → onCommit(trimmed): the raw string.
            Err(_) => FieldCommit::Value(Value::String(trimmed.to_owned())),
        };
    }
    FieldCommit::Value(Value::String(trimmed.to_owned()))
}

/// What the editor does with a key, React's `handleKeyDown`:
/// Escape restores the value and cancels (BUG-005: the caller returns to the
/// display state), Enter commits when the field is not long text (React
/// `preventDefault`s it so the textarea keeps no newline), anything else is
/// the editor's own typing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditorKeyDecision {
    /// Escape: restore + cancel.
    Cancel,
    /// Enter on a single-line field: commit.
    Commit,
    /// Anything else (including Enter on a long-text field).
    None,
}

/// The decision for one key. Keys arrive as the host runtime reports them
/// (the same `Key` enum the `on_key` handler set sees).
pub fn editor_key_decision(key: &Key, is_long_text: bool) -> EditorKeyDecision {
    match key {
        Key::Escape => EditorKeyDecision::Cancel,
        Key::Enter if !is_long_text => EditorKeyDecision::Commit,
        _ => EditorKeyDecision::None,
    }
}
