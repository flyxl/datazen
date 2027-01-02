use crate::state_def::result_edits::EditJob;
use crate::ui::prelude::*;
use crate::ui::{dialog::on_activate, kit::kit};
use crate::views::pending_plan_dialog;
use crate::{i18n::t, AppState};

const PREVIEW_TRIGGER: &str = "result-edit-preview";

pub(crate) fn reason(state: &AppState) -> Option<&'static str> {
    if state.query_result_writable() {
        None
    } else if state.desktop.read_native_safe_mode() != Ok(false)
        && state.query.active_editor.results.selected().is_some_and(|tab| {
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

pub(crate) fn pending_bar(state: &AppState, dark: bool) -> Option<El> {
    let edits = &state.query.active_editor.results.selected()?.result_edits;
    if edits.pending.is_empty() {
        return None;
    }
    let writable = state.query_result_writable();
    let disabled = !writable || edits.running.is_some();
    let previewing = matches!(
        edits.running.as_ref().map(|running| &running.job),
        Some(EditJob::Preview { .. })
    );
    let kit = kit(dark);
    let button = |label, key, variant| button::small(t(label), variant).build_keyed(kit, key);
    let preview = |state: &mut AppState, tx: &mut Tx| {
        state.submit_query_edits(true, tx.by_keys() || tx.focus_visible())
    };
    let commit = |state: &mut AppState, tx: &mut Tx| state.submit_query_edits(false, false);
    let rollback = |state: &mut AppState, _: &mut Tx| {
        if let Some(tab) = state
            .query.active_editor.results
            .selected_mut()
            .filter(|tab| tab.result_edits.running.is_none())
        {
            tab.result_edits = Default::default();
        }
    };
    let mut bar = crate::ui::layout::full_row("result-pending-changes")
        .px(8.0)
        .py(4.0)
        .gap(6.0)
        .center_y()
        .fill(kit.c.layer_01)
        .child(
            styled_text(
                t("tableData.pendingCells").replace("{count}", &edits.pending.len().to_string()),
                kit.ty.text_xsmall,
                kit.c.text_muted,
            )
            .grow(1.0)
            .truncate(),
        )
        .child(on_activate(
            button("tableData.preview", PREVIEW_TRIGGER, ButtonVariant::Ghost)
                .disabled(!writable || (edits.running.is_some() && !previewing)),
            PREVIEW_TRIGGER.into(),
            preview,
        ))
        .child(on_activate(
            button(
                "tableData.commit",
                "result-edit-commit",
                ButtonVariant::Contrast,
            )
            .disabled(disabled),
            "result-edit-commit".into(),
            commit,
        ))
        .child(on_activate(
            button(
                "tableData.rollback",
                "result-edit-rollback",
                ButtonVariant::Ghost,
            )
            .disabled(edits.running.is_some()),
            "result-edit-rollback".into(),
            rollback,
        ));
    bar.push_if(previewing, || {
        styled_text(t("common.loading"), kit.ty.text_xsmall, kit.c.text_muted)
            .key("result-edit-preview-loading")
            .role("status")
    });
    Some(bar)
}

pub(crate) fn notice(state: &AppState, dark: bool) -> Option<El> {
    let edits = &state.query.active_editor.results.selected()?.result_edits;
    let kit = kit(dark);
    let (message, key, role, color) = match &edits.error {
        Some(error) => (
            error.as_str(),
            "result-edit-error",
            "alert",
            kit.c.danger.fg,
        ),
        None if edits.committed => (
            t("query.resultEditCommitted"),
            "result-edit-notice",
            "status",
            kit.c.success.fg,
        ),
        None => return None,
    };
    Some(
        styled_text(message, kit.ty.text_xsmall, color)
            .key(key)
            .role(role)
            .px(8.0)
            .py(6.0)
            .wrap(),
    )
}

pub(crate) fn preview(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    let Some(tab) = state
        .query.active_editor.results
        .selected()
        .filter(|_| state.query_result_writable())
    else {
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
            if let Some(tab) = state.query.active_editor.results.selected_mut().filter(|tab| {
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
    use crate::state_def::result_edits::{finish_preview, ResultEdits, RunningEdit};
    use datazen_ui_api::{NativeQueryEditPlan, NativeQueryEditsOutcome, PlannedStatement};
    use serde_json::Value;

    #[test]
    fn preview_keeps_the_staged_value_and_uses_the_host_plan() {
        let mut edits = ResultEdits::default();
        edits.pending.insert((3, 1), Value::from("after"));
        let sql = "UPDATE records SET label = $1 WHERE id = $2".to_owned();
        let summaries = vec!["SET label=\"after\"".to_owned(), "PK id=17".to_owned()];
        let updates = vec![PlannedStatement {
            sql_template: sql.clone(),
            parameter_summary: summaries.clone(),
        }];
        let statement_allocation = updates.as_ptr();
        finish_preview(
            &mut edits,
            19,
            true,
            NativeQueryEditsOutcome {
                plan: Some(NativeQueryEditPlan {
                    table: "records".into(),
                    fingerprint: "host-fingerprint".into(),
                    updates,
                }),
                ..Default::default()
            },
        );

        let reviewed = edits.preview.as_ref().expect("host preview");
        assert_eq!(reviewed.epoch, 19);
        assert!(reviewed.ring);
        assert_eq!(reviewed.plan.table, "records");
        assert_eq!(reviewed.plan.fingerprint, "host-fingerprint");
        assert_eq!(reviewed.plan.updates.as_ptr(), statement_allocation);
        assert_eq!(reviewed.plan.updates[0].sql_template, sql);
        assert_eq!(reviewed.plan.updates[0].parameter_summary, summaries);
        assert_eq!(edits.pending.get(&(3, 1)), Some(&Value::from("after")));
        assert!(!edits.committed);
    }

    #[test]
    fn parked_result_releases_its_preview_when_the_same_job_delivers() {
        let mut edits = ResultEdits::default();
        edits.running = Some(RunningEdit {
            execution_id: "original-execution".into(),
            job: EditJob::Preview {
                epoch: 1,
                ring: false,
                show: true,
            },
        });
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

    #[test]
    fn a_partial_commit_patches_the_parked_editor_and_keeps_unsaved_rows() {
        use datazen_ui_api::{AdapterDelivery, NativeQueryArtifact, TablePage};
        let mut state = AppState::default();
        let owner = state.open_query_tab("Owner").unwrap();
        let generation = state.next_query_generation();
        state.deliver_query_result(
            generation,
            TablePage {
                table: "result".into(),
                columns: vec!["label".into()],
                rows: vec![
                    vec!["before".into()],
                    vec!["not null".into()],
                    vec!["unwritten".into()],
                ],
                page: 0,
                page_size: 25,
                total_rows: 3,
                sort: None,
                filter: None,
                primary_key: Vec::new(),
                read_only: None,
            },
        );
        state
            .query.active_editor.results
            .grid
            .as_mut()
            .unwrap()
            .set_result_nulls(vec![vec![false]; 3]);
        let tab = state.query.active_editor.results.selected_mut().unwrap();
        let result_id = tab.id;
        tab.artifact = Some(NativeQueryArtifact {
            execution_id: "first".into(),
            artifact_id: "page".into(),
            statement_index: 0,
            columns: vec!["label".into()],
            row_count: 3,
            writable_keys: vec!["id".into()],
        });
        let edits = &mut tab.result_edits;
        edits.pending.insert((0, 0), Value::from("after"));
        edits.pending.insert((1, 0), Value::Null);
        edits.pending.insert((2, 0), Value::from("draft"));
        edits.running = Some(RunningEdit {
            execution_id: "first".into(),
            job: EditJob::Commit(vec![(0, 0), (1, 0), (2, 0)]),
        });
        let other = state.open_query_tab("Other").unwrap();
        state.load_result_page(vec!["label".into()], vec![vec!["different".into()]]);
        let reply = || AdapterDelivery::NativeQueryEditsCommitted {
            result_id,
            outcome: NativeQueryEditsOutcome {
                applied: 2,
                error: Some("partial".into()),
                plan: None,
            },
        };
        state.deliver_host_job(reply());
        state.deliver_host_job(reply());
        assert_eq!(
            state.query.active_editor.results.grid.as_ref().unwrap().unfiltered_cell(0, 0),
            "different"
        );
        assert!(state.select_tab(owner));
        let grid = state.query.active_editor.results.grid.as_ref().unwrap();
        assert_eq!(grid.unfiltered_cell(0, 0), "after");
        assert_eq!(grid.unfiltered_cell(1, 0), "");
        assert!(grid.is_result_null(1, 0));
        assert_eq!(grid.unfiltered_cell(2, 0), "unwritten");
        let edits = &state.query.active_editor.results.selected().unwrap().result_edits;
        assert_eq!(edits.pending.len(), 1);
        assert_eq!(edits.pending.get(&(2, 0)), Some(&Value::from("draft")));
        assert_eq!(edits.error.as_deref(), Some("partial"));
        assert!(edits.running.is_none());
        assert!(state.select_tab(other));
        assert_eq!(
            state.query.active_editor.results.grid.as_ref().unwrap().unfiltered_cell(0, 0),
            "different"
        );
    }
}
