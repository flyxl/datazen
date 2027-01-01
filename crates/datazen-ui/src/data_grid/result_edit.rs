//! Cell editing for retained query results. Coordinates for staged values
//! always refer to the original rows, even after filtering the grid.
use crate::state_def::result_edits::display_value;
use crate::support::cell_types::{is_integer_cell_type, resolve_cell_type, CellType};
use crate::{i18n::t, AppState};
use rune::{El, Key, TextEdit, Tx};
use serde_json::Value;
const EDITOR: &str = "query-result-cell-input";
/// Check the selected result again at dispatch. Safe mode, permissions or
/// a running submission can change between rendering and activation.
pub(crate) fn editable_type(state: &AppState, column: u32) -> Option<CellType> {
    let grid = state.results.grid.as_ref()?;
    let tab = state.results.selected()?;
    if !state.query_result_writable() || tab.result_edits.running.is_some() {
        return None;
    }
    let name = grid.column_name(column)?;
    if tab
        .artifact
        .as_ref()?
        .writable_keys
        .iter()
        .any(|key| key == name)
    {
        return None;
    }
    match resolve_cell_type(grid.query_column_type(column), None) {
        CellType::Unknown | CellType::Bytes => None,
        kind => Some(kind),
    }
}

pub(crate) fn start_edit(state: &mut AppState, tx: &mut Tx, row: u32, column: u32) -> bool {
    if editable_type(state, column).is_none() {
        return false;
    }
    // Enter on a writable column remains handled even if the row was removed.
    let Some(grid) = state.results.grid.as_ref().filter(|grid| row < grid.rows) else {
        return true;
    };
    let value = pending_text(state, row, column).unwrap_or_else(|| grid.cell(row, column));
    let Some(tab) = state.results.selected_mut() else {
        return true;
    };
    tab.result_edits.error = None;
    tab.result_edits.editor = Some((row, column));
    let mut edit = TextEdit::new(value);
    edit.set_selection(0, edit.text.len());
    state.results.edit_input = edit;
    state.results.focused = false;
    state.sql.focused = false;
    tx.instant();
    tx.focus(EDITOR, tx.by_keys());
    true
}

pub(crate) fn pending_text(state: &AppState, row: u32, column: u32) -> Option<String> {
    let row = state.results.grid.as_ref()?.original_row(row);
    state
        .results
        .selected()?
        .result_edits
        .pending
        .get(&(row, column))
        .map(display_value)
}

fn parse_value(input: &str, data_type: Option<&str>, kind: CellType) -> Option<Value> {
    match kind {
        CellType::Number if is_integer_cell_type(data_type, None) => {
            input.trim().parse::<i64>().ok().map(Value::from)
        }
        CellType::Number => input
            .trim()
            .parse::<f64>()
            .ok()
            .and_then(serde_json::Number::from_f64)
            .map(Value::Number),
        CellType::Bool => input.trim().parse::<bool>().ok().map(Value::Bool),
        CellType::Json => serde_json::from_str(input).ok(),
        CellType::Unknown | CellType::Bytes => None,
        _ => Some(Value::String(input.to_owned())),
    }
}

pub(crate) fn stage(state: &mut AppState, row: usize, column: u32, value: &str) {
    let Some(kind) = editable_type(state, column) else {
        return;
    };
    let Some(grid) = state.results.grid.as_ref() else {
        return;
    };
    let original = grid.unfiltered_cell(row, column);
    let data_type = grid.query_column_type(column);
    let parsed = parse_value(value, data_type, kind);
    let invalid_key = match kind {
        CellType::Bool => "cellEditor.invalidBoolean",
        CellType::Json => "cellEditor.invalidJson",
        _ => "cellEditor.invalidNumber",
    };
    let Some(edits) = state
        .results
        .selected_mut()
        .map(|tab| &mut tab.result_edits)
    else {
        return;
    };
    edits.committed = false;
    edits.error = None;
    edits.preview = None;
    if let Some(value) = parsed {
        if display_value(&value) == original {
            edits.pending.remove(&(row, column));
        } else {
            edits.pending.insert((row, column), value);
        }
    } else {
        edits.error = Some(t(invalid_key).into());
    }
}

pub(crate) fn editor(
    state: &AppState,
    row: u32,
    column: u32,
    width: f32,
    height: f32,
    dark: bool,
) -> Option<El> {
    let tab = state.results.selected()?;
    if tab.result_edits.editor != Some((row, column)) {
        return None;
    }
    let id = tab.id;
    Some(
        crate::ui::field::TextField::new(EDITOR, &state.results.edit_input)
            .height(height - 4.0)
            .width((width - 16.0).max(24.0))
            .label(t("query.result"))
            .on_edit(|state: &mut AppState| &mut state.results.edit_input)
            .on_key(move |state: &mut AppState, key, tx| {
                if matches!(key.key, Key::Escape | Key::Tab) {
                    if let Some(tab) = state.results.selected_mut().filter(|tab| tab.id == id) {
                        tab.result_edits.editor = None;
                        tx.focus("result-data-grid-scroll", true);
                        state.results.focused = true;
                    }
                    return key.key == Key::Escape;
                }
                false
            })
            .on_submit(move |state: &mut AppState, tx| {
                let Some(grid) = state.results.grid.as_ref().filter(|grid| row < grid.rows) else {
                    return;
                };
                let original_row = grid.original_row(row);
                if let Some(tab) = state.results.selected_mut().filter(|tab| tab.id == id) {
                    tab.result_edits.editor = None;
                    let value = std::mem::take(&mut state.results.edit_input.text);
                    stage(state, original_row, column, &value);
                    tx.focus("result-data-grid-scroll", tx.by_keys());
                    state.results.focused = true;
                }
            })
            .build(dark),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_result_edits_reject_invalid_values_without_coercing_text() {
        use CellType::*;
        assert_eq!(
            parse_value("  9 ", Some("INT8"), Number),
            Some(Value::from(9))
        );
        assert_eq!(parse_value("9.5", Some("INT8"), Number), None);
        assert_eq!(
            parse_value("9.5", Some("numeric"), Number),
            Some(Value::from(9.5))
        );
        assert_eq!(parse_value("NaN", Some("numeric"), Number), None);
        assert_eq!(parse_value(" true ", None, Bool), Some(Value::Bool(true)));
        assert_eq!(parse_value("yes", None, Bool), None);
        assert_eq!(parse_value("null", None, Json), Some(Value::Null));
        assert_eq!(parse_value("{", None, Json), None);
        assert_eq!(
            parse_value(" null ", None, Text),
            Some(Value::from(" null "))
        );
        for kind in [Unknown, Bytes] {
            assert_eq!(parse_value("1", None, kind), None);
        }
        // Preserve actual typed parser contracts, not the old detached
        // Detail VM's coercion of invalid numeric/boolean values to NULL.
        assert_eq!(
            parse_value("9223372036854775807", Some("BIGINT"), Number),
            Some(Value::from(i64::MAX))
        );
        assert_eq!(parse_value("2e3", Some("INT"), Number), None);
        assert_eq!(
            parse_value("2e3", Some("DOUBLE"), Number),
            Some(Value::from(2000.0))
        );
        assert_eq!(parse_value("True", None, Bool), None);
        assert_eq!(
            parse_value(r#"{"b":2,"a":[1,true]}"#, None, Json),
            Some(serde_json::json!({"a":[1,true],"b":2}))
        );
    }
}
