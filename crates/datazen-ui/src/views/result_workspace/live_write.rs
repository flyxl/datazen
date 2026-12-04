//! Pending edits belong to one retained result and use original row coordinates.
use std::collections::BTreeMap;

use datazen_ui_api::{AdapterJob, NativeQueryEdit, NativeQueryEdits, NativeQueryEditsOutcome};
use rune::{row, text, El, Key, TextEdit, Tx};
use rune_kit::{Button, ButtonVariant, ControlSize};
use serde_json::Value;

use crate::support::cell_types::{is_integer_cell_type, resolve_cell_type, CellType};
use crate::types::{ResultView, Section};
use crate::ui::{dialog::focused_enter, kit::kit};
use crate::views::pending_plan_dialog::{self, PlannedStatement, RowChangePlanVm};
use crate::{i18n::t, state_def::QueryResultTab, AppState};

pub(crate) const EDITOR: &str = "query-result-cell-input";
const PREVIEW_TRIGGER: &str = "result-edit-preview";

#[derive(Debug)]
struct Preview {
    epoch: u64,
    ring: bool,
    plan: RowChangePlanVm,
}

#[derive(Debug)]
enum EditJob {
    Preview { epoch: u64, ring: bool, show: bool },
    Commit(Vec<(usize, u32)>),
}

#[derive(Debug)]
struct RunningEdit {
    execution_id: String,
    job: EditJob,
}

#[derive(Debug, Default)]
pub(crate) struct ResultEdits {
    pub(crate) pending: BTreeMap<(usize, u32), Value>,
    editor: Option<(u32, u32)>,
    running: Option<RunningEdit>,
    preview: Option<Preview>,
    preview_sequence: u32,
    error: Option<String>,
    committed: bool,
}

impl ResultEdits {
    pub(crate) fn dismiss(&mut self) {
        self.editor = None;
        self.preview = None;
        if let Some(RunningEdit {
            job: EditJob::Preview { show, .. },
            ..
        }) = &mut self.running
        {
            *show = false;
        }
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
    state.active == Section::Workspace
        && crate::views::workspace::query_selected(state)
        && state.desktop.read_native_safe_mode() == Ok(false)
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
    tab.result_edits.preview = None;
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

fn submit(state: &mut AppState, tx: &mut Tx, preview: bool) {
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
            execution_id: execution_id.clone(),
            preview,
            cells,
        }));
    if let Some(tab) = active_mut(state) {
        let edits = &mut tab.result_edits;
        edits.committed = false;
        edits.error = None;
        edits.preview = None;
        if accepted {
            let job = if preview {
                edits.preview_sequence = edits.preview_sequence.wrapping_add(1);
                EditJob::Preview {
                    epoch: (u64::from(result_id) << 32) | u64::from(edits.preview_sequence),
                    ring: tx.by_keys() || tx.focus_visible(),
                    show: true,
                }
            } else {
                EditJob::Commit(coordinates)
            };
            edits.running = Some(RunningEdit { execution_id, job });
        } else {
            edits.error = Some("The query write worker did not start.".into());
        }
    }
}

pub(crate) fn delivered(state: &mut AppState, id: u32, outcome: NativeQueryEditsOutcome) {
    let selected = state.selected_query_result == Some(id);
    let can_show = selected && writable(state);
    let Some(tab) = state.retained_query_result_mut(id) else {
        return;
    };
    let edits = &mut tab.result_edits;
    let Some(RunningEdit { execution_id, job }) = edits.running.take() else {
        return;
    };
    if !tab
        .artifact
        .as_ref()
        .is_some_and(|source| source.execution_id == execution_id)
    {
        return;
    }
    let coordinates = match job {
        EditJob::Preview { epoch, ring, show } => {
            if show && can_show {
                finish_preview(edits, epoch, ring, outcome);
            }
            return;
        }
        EditJob::Commit(coordinates) => coordinates,
    };
    let mut applied = Vec::new();
    for (row, column) in coordinates.into_iter().take(outcome.applied) {
        if let Some(value) = edits.pending.remove(&(row, column)) {
            applied.push((
                row,
                column,
                if value.is_null() {
                    String::new()
                } else {
                    display_value(&value)
                },
                value.is_null(),
            ));
        }
    }
    edits.committed = outcome.applied > 0 && outcome.error.is_none();
    edits.error = outcome.error;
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

fn finish_preview(
    edits: &mut ResultEdits,
    epoch: u64,
    ring: bool,
    outcome: NativeQueryEditsOutcome,
) {
    if let Some(error) = outcome.error {
        edits.error = Some(error);
        return;
    }
    let Some(plan) = outcome.plan.filter(|plan| !plan.updates.is_empty()) else {
        edits.error = Some(t("tableData.noPendingChanges").into());
        return;
    };
    edits.preview = Some(Preview {
        epoch,
        ring,
        plan: RowChangePlanVm {
            table: plan.table,
            fingerprint: plan.fingerprint,
            updates: plan
                .updates
                .into_iter()
                .map(|(sql_template, parameter_summary)| PlannedStatement {
                    sql_template,
                    parameter_summary,
                })
                .collect(),
            ..Default::default()
        },
    });
}

pub(crate) fn pending_bar(state: &AppState, dark: bool) -> Option<El> {
    let edits = &active(state)?.result_edits;
    if edits.pending.is_empty() {
        return None;
    }
    let writable = writable(state);
    let disabled = !writable || edits.running.is_some();
    let previewing = matches!(
        edits.running.as_ref().map(|running| &running.job),
        Some(EditJob::Preview { .. })
    );
    let kit = kit(dark);
    let button = |label, key, variant| {
        Button::new(t(label))
            .variant(variant)
            .control_size(ControlSize::Small)
            .build(kit)
            .key(key)
    };
    let preview = |state: &mut AppState, tx: &mut Tx| submit(state, tx, true);
    let commit = |state: &mut AppState, tx: &mut Tx| submit(state, tx, false);
    let rollback = |state: &mut AppState, _: &mut Tx| {
        if let Some(tab) = active_mut(state).filter(|tab| tab.result_edits.running.is_none()) {
            tab.result_edits = Default::default();
        }
    };
    let mut bar = row()
        .key("result-pending-changes")
        .w_full()
        .px(8.0)
        .py(4.0)
        .gap(6.0)
        .center_y()
        .fill(kit.c.layer_01)
        .child(
            text(t("tableData.pendingCells").replace("{count}", &edits.pending.len().to_string()))
                .font(kit.ty.text_xsmall)
                .color(kit.c.text_muted)
                .grow(1.0)
                .truncate(),
        )
        .child(focused_enter(
            button("tableData.preview", PREVIEW_TRIGGER, ButtonVariant::Ghost)
                .disabled(!writable || (edits.running.is_some() && !previewing))
                .on_press_tx(preview),
            PREVIEW_TRIGGER.into(),
            preview,
        ))
        .child(focused_enter(
            button(
                "tableData.commit",
                "result-edit-commit",
                ButtonVariant::Contrast,
            )
            .disabled(disabled)
            .on_press_tx(commit),
            "result-edit-commit".into(),
            commit,
        ))
        .child(focused_enter(
            button(
                "tableData.rollback",
                "result-edit-rollback",
                ButtonVariant::Ghost,
            )
            .disabled(edits.running.is_some())
            .on_press_tx(rollback),
            "result-edit-rollback".into(),
            rollback,
        ));
    if previewing {
        bar = bar.child(
            text(t("common.loading"))
                .key("result-edit-preview-loading")
                .role("status")
                .font(kit.ty.text_xsmall)
                .color(kit.c.text_muted),
        );
    }
    Some(bar)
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
    let Some(tab) = active(state).filter(|_| writable(state)) else {
        return;
    };
    let Some(preview) = &tab.result_edits.preview else {
        return;
    };
    let (id, epoch, ring) = (tab.id, preview.epoch, preview.ring);
    pending_plan_dialog::mount(
        &preview.plan,
        epoch,
        dark,
        layer,
        move |state: &mut AppState, tx| {
            if let Some(tab) = active_mut(state).filter(|tab| {
                tab.id == id
                    && tab
                        .result_edits
                        .preview
                        .as_ref()
                        .is_some_and(|plan| plan.epoch == epoch)
            }) {
                tab.result_edits.preview = None;
                tx.return_focus(PREVIEW_TRIGGER, ring || tx.by_keys() || tx.focus_visible());
            }
        },
    );
}

#[cfg(test)]
mod preview_tests {
    use super::*;
    use datazen_ui_api::NativeQueryEditPlan;

    #[test]
    fn preview_keeps_the_staged_value_and_uses_the_host_plan() {
        let mut edits = ResultEdits::default();
        edits.pending.insert((3, 1), Value::from("after"));
        let sql = "UPDATE records SET label = $1 WHERE id = $2".to_owned();
        let summaries = vec!["SET label=\"after\"".to_owned(), "PK id=17".to_owned()];
        finish_preview(
            &mut edits,
            19,
            true,
            NativeQueryEditsOutcome {
                plan: Some(NativeQueryEditPlan {
                    table: "records".into(),
                    fingerprint: "host-fingerprint".into(),
                    updates: vec![(sql.clone(), summaries.clone())],
                }),
                ..Default::default()
            },
        );

        let reviewed = edits.preview.as_ref().expect("host preview");
        assert_eq!(reviewed.epoch, 19);
        assert!(reviewed.ring);
        assert_eq!(reviewed.plan.table, "records");
        assert_eq!(reviewed.plan.fingerprint, "host-fingerprint");
        assert_eq!(reviewed.plan.updates[0].sql_template, sql);
        assert_eq!(reviewed.plan.updates[0].parameter_summary, summaries);
        assert_eq!(edits.pending.get(&(3, 1)), Some(&Value::from("after")));
        assert!(!edits.committed);
    }

    #[test]
    fn parked_result_releases_its_preview_when_the_same_job_delivers() {
        let mut edits = ResultEdits {
            running: Some(RunningEdit {
                execution_id: "original-execution".into(),
                job: EditJob::Preview {
                    epoch: 1,
                    ring: false,
                    show: true,
                },
            }),
            ..Default::default()
        };
        edits.dismiss();
        assert!(matches!(
            edits.running,
            Some(RunningEdit {
                job: EditJob::Preview { show: false, .. },
                ..
            })
        ));
        assert!(edits.preview.is_none());
    }
}
