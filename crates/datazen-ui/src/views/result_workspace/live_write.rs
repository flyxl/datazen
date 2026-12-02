//! Pending edits belong to one retained result and use original row coordinates.
use std::collections::BTreeMap;

use datazen_ui_api::{AdapterJob, NativeQueryEdit, NativeQueryEdits, NativeQueryEditsOutcome};
use rune::{row, text, El, Key, TextEdit, Tx};
use rune_kit::{Button, ButtonVariant, ControlSize};
use serde_json::Value;

use crate::support::cell_types::{is_integer_cell_type, resolve_cell_type, CellType};
use crate::{i18n::t, state_def::QueryResultTab, types::ResultView, ui::kit::kit, AppState};

pub(crate) const EDITOR: &str = "query-result-cell-input";

#[derive(Debug, Default)]
pub(crate) struct ResultEdits {
    pub(crate) pending: BTreeMap<(usize, u32), Value>,
    editor: Option<(u32, u32)>,
    running: Option<Vec<(usize, u32)>>,
    preview: Option<Vec<String>>,
    error: Option<String>,
    committed: bool,
}

impl ResultEdits {
    pub(crate) fn dismiss(&mut self) {
        self.editor = None;
        self.preview = None;
    }
}

fn active(state: &AppState) -> Option<&QueryResultTab> {
    let id = state.selected_query_result?;
    state.query_result_tabs.iter().find(|tab| tab.id == id)
}

fn active_mut(state: &mut AppState) -> Option<&mut QueryResultTab> {
    let id = state.selected_query_result?;
    state.query_result_tabs.iter_mut().find(|tab| tab.id == id)
}

pub(crate) fn writable(state: &AppState) -> bool {
    state.desktop.read_native_safe_mode() == Ok(false)
        && state.query_editor_matches_connection()
        && !state.query_loading_for_editor()
        && state.effective_result_view() == ResultView::Table
        && active(state)
            .and_then(|tab| tab.artifact.as_ref())
            .is_some_and(|source| !source.writable_keys.is_empty())
}

pub(crate) fn reason(state: &AppState) -> Option<&'static str> {
    if writable(state) {
        None
    } else if state.desktop.read_native_safe_mode() != Ok(false)
        && active(state).is_some_and(|tab| {
            tab.artifact
                .as_ref()
                .is_some_and(|source| !source.writable_keys.is_empty())
        })
    {
        Some("resultFind.safeMode")
    } else {
        Some("query.gridReadOnly.unknownOrigin")
    }
}

pub(crate) fn editable_column(state: &AppState, column: u32) -> bool {
    let Some((grid, tab)) = state.result_grid.as_ref().zip(active(state)) else {
        return false;
    };
    writable(state)
        && tab.result_edits.running.is_none()
        && grid
            .column_name(column)
            .zip(tab.artifact.as_ref())
            .is_some_and(|(name, source)| !source.writable_keys.iter().any(|key| key == name))
        && !matches!(
            resolve_cell_type(grid.query_column_type(column), None),
            CellType::Unknown | CellType::Bytes
        )
}

pub(crate) fn start_edit(state: &mut AppState, tx: &mut Tx, row: u32, column: u32) {
    if !editable_column(state, column) {
        return;
    }
    let Some(grid) = state.result_grid.as_ref().filter(|grid| row < grid.rows) else {
        return;
    };
    let value = pending_text(state, row, column).unwrap_or_else(|| grid.cell(row, column));
    let Some(tab) = active_mut(state) else { return };
    tab.result_edits.error = None;
    tab.result_edits.editor = Some((row, column));
    let mut edit = TextEdit::new(value);
    edit.set_selection(0, edit.text.len());
    state.result_edit_input = edit;
    state.result_focused = false;
    state.sql.focused = false;
    tx.instant();
    tx.focus(EDITOR, tx.by_keys());
}

pub(crate) fn pending_text(state: &AppState, row: u32, column: u32) -> Option<String> {
    let row = state.result_grid.as_ref()?.original_row(row);
    active(state)?
        .result_edits
        .pending
        .get(&(row, column))
        .map(display_value)
}

fn display_value(value: &Value) -> String {
    value
        .as_str()
        .map(str::to_owned)
        .unwrap_or_else(|| value.to_string())
}

fn parse_value(input: &str, data_type: Option<&str>) -> Option<Value> {
    match resolve_cell_type(data_type, None) {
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
    if !editable_column(state, column) {
        return;
    }
    let Some(grid) = state.result_grid.as_ref() else {
        return;
    };
    let original = grid.unfiltered_cell(row, column);
    let data_type = grid.query_column_type(column);
    let parsed = parse_value(value, data_type);
    let invalid_key = match resolve_cell_type(data_type, None) {
        CellType::Bool => "cellEditor.invalidBoolean",
        CellType::Json => "cellEditor.invalidJson",
        _ => "cellEditor.invalidNumber",
    };
    let Some(tab) = active_mut(state) else { return };
    tab.result_edits.committed = false;
    tab.result_edits.error = None;
    if let Some(value) = parsed {
        if display_value(&value) == original {
            tab.result_edits.pending.remove(&(row, column));
        } else {
            tab.result_edits.pending.insert((row, column), value);
        }
    } else {
        tab.result_edits.error = Some(t(invalid_key).into());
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
    let tab = active(state)?;
    if tab.result_edits.editor != Some((row, column)) {
        return None;
    }
    let id = tab.id;
    Some(
        crate::ui::field::TextField::new(EDITOR, &state.result_edit_input)
            .height(height - 4.0)
            .width((width - 16.0).max(24.0))
            .label(t("query.result"))
            .on_edit(|state: &mut AppState| &mut state.result_edit_input)
            .on_key(move |state: &mut AppState, key, tx| {
                if key.key == Key::Escape || key.key == Key::Tab {
                    if let Some(tab) = active_mut(state).filter(|tab| tab.id == id) {
                        tab.result_edits.editor = None;
                        tx.focus("result-data-grid-scroll", true);
                        state.result_focused = true;
                    }
                    return key.key == Key::Escape;
                }
                false
            })
            .on_submit(move |state: &mut AppState, tx| {
                let Some(grid) = state.result_grid.as_ref().filter(|grid| row < grid.rows) else {
                    return;
                };
                let original_row = grid.original_row(row);
                if let Some(tab) = active_mut(state).filter(|tab| tab.id == id) {
                    tab.result_edits.editor = None;
                    let value = std::mem::take(&mut state.result_edit_input.text);
                    stage(state, original_row, column, &value);
                    tx.focus("result-data-grid-scroll", tx.by_keys());
                    state.result_focused = true;
                }
            })
            .build(dark),
    )
}

pub(crate) fn submit(state: &mut AppState, preview: bool) {
    if !writable(state) {
        return;
    }
    let Some((grid, tab)) = state.result_grid.as_ref().zip(active(state)) else {
        return;
    };
    if tab.result_edits.running.is_some() || tab.result_edits.pending.is_empty() {
        return;
    }
    let Some(source) = tab.artifact.as_ref() else {
        return;
    };
    let result_id = tab.id;
    let coordinates = tab.result_edits.pending.keys().copied().collect::<Vec<_>>();
    let cells = tab
        .result_edits
        .pending
        .iter()
        .filter_map(|(&(row, raw), value)| {
            Some(NativeQueryEdit {
                row,
                column: grid.column_name(raw)?.to_owned(),
                value: value.clone(),
            })
        })
        .collect::<Vec<_>>();
    if cells.len() != coordinates.len() {
        return;
    }
    let execution_id = source.execution_id.clone();
    let accepted = state
        .desktop
        .begin_job(AdapterJob::CommitNativeQueryEdits(NativeQueryEdits {
            result_id,
            execution_id,
            preview,
            cells,
        }));
    if let Some(tab) = active_mut(state) {
        let edits = &mut tab.result_edits;
        edits.committed = false;
        edits.error = None;
        edits.preview = None;
        if accepted {
            edits.running = Some(coordinates);
        } else {
            edits.error = Some("The query write worker did not start.".into());
        }
    }
}

pub(crate) fn delivered(state: &mut AppState, id: u32, outcome: NativeQueryEditsOutcome) {
    let selected = state.selected_query_result == Some(id);
    let Some(tab) = state.retained_query_result_mut(id) else {
        return;
    };
    let edits = &mut tab.result_edits;
    let Some(coordinates) = edits.running.take() else {
        return;
    };
    let mut applied = Vec::new();
    for (row, column) in coordinates.into_iter().take(outcome.applied) {
        if let Some(value) = edits.pending.remove(&(row, column)) {
            applied.push((row, column, if value.is_null() { String::new() } else { display_value(&value) }, value.is_null()));
        }
    }
    edits.committed = outcome.applied > 0 && outcome.error.is_none();
    edits.error = outcome.error;
    edits.preview = outcome.plan;
    let grid = if selected {
        state.result_grid.as_mut()
    } else {
        tab.grid.as_mut()
    };
    if let Some(grid) = grid {
        for (row, column, value, is_null) in applied {
            grid.patch_result_cell(row, column, value, is_null);
        }
    }
}

pub(crate) fn pending_bar(state: &AppState, dark: bool) -> Option<El> {
    let edits = &active(state)?.result_edits;
    if edits.pending.is_empty() {
        return None;
    }
    let disabled = !writable(state) || edits.running.is_some();
    let kit = kit(dark);
    let button = |label, key| {
        Button::new(t(label))
            .variant(ButtonVariant::Ghost)
            .control_size(ControlSize::Small)
            .build(kit)
            .key(key)
    };
    Some(
        row()
            .key("result-pending-changes")
            .w_full()
            .px(8.0)
            .py(4.0)
            .gap(6.0)
            .center_y()
            .fill(kit.c.layer_01)
            .child(
                text(
                    t("tableData.pendingCells")
                        .replace("{count}", &edits.pending.len().to_string()),
                )
                .font(kit.ty.text_xsmall)
                .color(kit.c.text_muted)
                .grow(1.0)
                .truncate(),
            )
            .child(
                button("common.preview", "result-edit-preview")
                    .disabled(disabled)
                    .on_press(|s: &mut AppState| submit(s, true)),
            )
            .child(
                button("tableData.commit", "result-edit-commit")
                    .disabled(disabled)
                    .on_press(|s: &mut AppState| submit(s, false)),
            )
            .child(
                button("tableData.rollback", "result-edit-rollback")
                    .disabled(edits.running.is_some())
                    .on_press(|s: &mut AppState| {
                        if let Some(tab) = active_mut(s) {
                            tab.result_edits = Default::default();
                        }
                    }),
            ),
    )
}

pub(crate) fn notice(state: &AppState, dark: bool) -> Option<El> {
    let edits = &active(state)?.result_edits;
    let kit = kit(dark);
    if let Some(error) = &edits.error {
        Some(
            text(error.as_str())
                .key("result-edit-error")
                .role("alert")
                .font(kit.ty.text_xsmall)
                .color(kit.c.danger.fg)
                .px(8.0)
                .py(6.0)
                .wrap(),
        )
    } else if edits.committed {
        Some(
            text(t("query.resultEditCommitted"))
                .key("result-edit-notice")
                .role("status")
                .font(kit.ty.text_xsmall)
                .color(kit.c.success.fg)
                .px(8.0)
                .py(6.0)
                .wrap(),
        )
    } else {
        None
    }
}

pub(crate) fn preview(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    let Some(plan) = active(state).and_then(|tab| tab.result_edits.preview.as_ref()) else {
        return;
    };
    if state.effective_result_view() != ResultView::Table {
        return;
    }
    let kit = kit(dark);
    let close = |state: &mut AppState, tx: &mut Tx| {
        if let Some(tab) = active_mut(state) {
            tab.result_edits.preview = None;
        }
        tx.return_focus("result-edit-preview", tx.by_keys() || tx.focus_visible());
    };
    let mut dialog = crate::ui::dialog::Dialog::new("result-edit-plan", t("common.preview"))
        .open(true)
        .width(560.0)
        .fit()
        .body_max_height(360.0)
        .on_close_tx_with_focused_enter(close);
    for statement in plan {
        dialog = dialog.child(
            text(statement.as_str())
                .font(kit.ty.mono)
                .color(kit.c.text_base)
                .wrap(),
        );
    }
    let button = Button::new(t("common.close"))
        .build(kit)
        .key("result-edit-plan-footer-close")
        .on_press_tx(close);
    dialog.footer(button).build(kit, layer);
}
