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

pub fn multi_row(row_index: Option<usize>, selected_rows: usize) -> bool {
    row_index.is_some() && selected_rows > 1
}

pub fn editing_rows_text(selected_rows: usize) -> String {
    t("detail.editingRows").replace("{count}", &selected_rows.to_string())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldFacts {
    pub is_null: bool,
    pub is_json: bool,
    pub is_blob: bool,
    pub is_long_text: bool,
    pub can_quick_look: bool,
    pub pretty: Option<String>,
}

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

pub fn blob_byte_count(value: &Value) -> usize {
    match value {
        Value::String(text) => count_code_points(text),
        other => count_code_points(&format_cell(other)),
    }
}

pub fn blob_line(value: &Value) -> String {
    format!(
        "{} · {} {}",
        t("detail.blobData"),
        blob_byte_count(value),
        t("detail.bytes")
    )
}


#[derive(Clone, Debug, PartialEq)]
pub enum FieldCommit {
    NoChange,
    Null,
    Value(Value),
}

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
            if number.is_finite()
                && number.fract() == 0.0
                && number.abs() <= 9_007_199_254_740_991.0
            {
                FieldCommit::Value(serde_json::json!(number as i64))
            } else {
                FieldCommit::Value(serde_json::json!(number))
            }
        }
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
            Err(_) => FieldCommit::Value(Value::String(trimmed.to_owned())),
        };
    }
    FieldCommit::Value(Value::String(trimmed.to_owned()))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditorKeyDecision {
    Cancel,
    Commit,
    None,
}

pub fn editor_key_decision(key: &Key, is_long_text: bool) -> EditorKeyDecision {
    match key {
        Key::Escape => EditorKeyDecision::Cancel,
        Key::Enter if !is_long_text => EditorKeyDecision::Commit,
        _ => EditorKeyDecision::None,
    }
}
