use super::{focused_enter, is_mounted, HistoryDetail};
use crate::icons::{ICON_PLAY, ICON_TRASH};
use crate::schema_workflows_state::{workflow_run_fields, workflow_run_variables};
use crate::ui::prelude::*;
use crate::ui::spinner::{Spinner, SpinnerSize, SpinnerTone};
use crate::views::workflow::execution_result_panel::{StepUiSlots, WorkflowExecutionResultPanel};
use crate::views::workflow_page::{variable_field, WorkflowVariableItem, WorkflowVariableOwner};
use crate::AppState;
use datazen_ui_api::{NativeWorkflowRun, NativeWorkflowRunScope};
use rune::{Color, TextEdit};
use std::rc::Rc;

pub(super) struct CompactRun {
    pub(super) owner: Rc<NativeWorkflowRunScope>,
    pub(super) workflow_id: String,
    pub(super) variables: Vec<(WorkflowVariableItem, TextEdit)>,
    pub(super) open_select: Option<String>,
    pub(super) detail: Option<HistoryDetail>,
}

impl AppState {
    fn compact_scope_is_mounted(&self, scope: &NativeWorkflowRunScope) -> bool {
        is_mounted(self)
            && self.connection.connect_loading.is_none()
            && self.connection.desktop_connection.as_deref() == Some(scope.target.connection_id.as_str())
            && self.connection.navigator_value_search_session_generation == Some(scope.session_generation)
    }

    pub(super) fn select_compact_workflow(&mut self, id: &str) {
        if !is_mounted(self) || self.ai.ai_workflow_history.show_history {
            return;
        }
        let Some(target) = self.desktop.native_from_catalog_target() else {
            return;
        };
        let Some(session_generation) = self.connection.navigator_value_search_session_generation else {
            return;
        };
        let scope = NativeWorkflowRunScope {
            target,
            session_generation,
        };
        if !self.compact_scope_is_mounted(&scope) {
            return;
        }
        let mut matches = self
            .workflow.workflow_list
            .iter()
            .filter(|row| row.saved_id.as_deref() == Some(id));
        let (Some(row), None) = (matches.next(), matches.next()) else {
            return;
        };

        let selected = CompactRun {
            owner: Rc::new(scope),
            workflow_id: id.to_owned(),
            variables: workflow_run_fields(&row.variables),
            open_select: None,
            detail: None,
        };
        self.retire_compact_workflow();
        self.ai.ai_workflow_history.error = None;
        self.ai.ai_workflow_history.run = Some(selected);
    }

    pub(super) fn retire_compact_workflow(&mut self) {
        if let Some(run) = self.ai.ai_workflow_history.run.take() {
            self.workflow.workflow_runs.retire_compact(&run.owner);
        }
    }

    pub(crate) fn compact_run_is_selected(&self, owner: &Rc<NativeWorkflowRunScope>) -> bool {
        !self.ai.ai_workflow_history.show_history && self.matches_compact_run(owner)
    }

    fn matches_compact_run(&self, owner: &Rc<NativeWorkflowRunScope>) -> bool {
        self.compact_scope_is_mounted(owner)
            && self
                .ai.ai_workflow_history
                .run
                .as_ref()
                .is_some_and(|run| Rc::ptr_eq(&run.owner, owner))
    }

    pub(crate) fn edit_compact_run_variable(
        &mut self,
        owner: &Rc<NativeWorkflowRunScope>,
        name: &str,
    ) -> &mut TextEdit {
        if self.compact_run_is_selected(owner) && !self.workflow_run_is_pending() {
            if let Some(edit) = self.ai.ai_workflow_history.run.as_mut().and_then(|run| {
                run.variables
                    .iter_mut()
                    .find(|(field, _)| field.name == name)
                    .map(|(_, edit)| edit)
            }) {
                return edit;
            }
        }
        &mut self.shell.detached_input
    }

    pub(crate) fn compact_variable_select(
        &self,
        owner: &Rc<NativeWorkflowRunScope>,
    ) -> Option<&str> {
        if !self.compact_run_is_selected(owner) {
            return None;
        }
        self.ai.ai_workflow_history
            .run
            .as_ref()?
            .open_select
            .as_deref()
    }

    pub(crate) fn set_compact_variable_select(
        &mut self,
        owner: &Rc<NativeWorkflowRunScope>,
        name: Option<String>,
    ) {
        if self.compact_run_is_selected(owner) && !self.workflow_run_is_pending() {
            if let Some(run) = self.ai.ai_workflow_history.run.as_mut() {
                run.open_select = name;
            }
        }
    }

    pub(super) fn execute_compact_workflow(&mut self, owner: &Rc<NativeWorkflowRunScope>) {
        if !self.compact_run_is_selected(owner) || self.workflow_run_is_pending() {
            return;
        }
        if self.desktop.native_from_catalog_target().as_ref() != Some(&owner.target) {
            self.retire_compact_workflow();
            self.compact_workflow_error(
                "The SQL connection changed. Select the workflow again.".into(),
            );
            return;
        }
        let Some(run) = self.ai.ai_workflow_history.run.as_mut() else {
            return;
        };
        let variables = match workflow_run_variables(&run.variables) {
            Ok(variables) => variables,
            Err(error) => {
                self.compact_workflow_error(error);
                return;
            }
        };
        let workflow_id = run.workflow_id.clone();
        run.detail = None;
        run.open_select = None;
        self.ai.ai_workflow_history.error = None;
        self.start_compact_workflow_run(Rc::clone(owner), workflow_id, variables);
    }

    pub(crate) fn compact_workflow_error(&mut self, error: String) {
        self.ai.ai_workflow_history.error = Some(error);
    }

    pub(crate) fn finish_compact_workflow_run(
        &mut self,
        owner: &Rc<NativeWorkflowRunScope>,
        id: &str,
        reply: Result<NativeWorkflowRun, String>,
    ) {
        if !self.matches_compact_run(owner) {
            return;
        }
        if self.desktop.native_from_catalog_target().as_ref() != Some(&owner.target) {
            self.retire_compact_workflow();
            return;
        }
        let Some(run) = self.ai.ai_workflow_history.run.as_mut() else {
            return;
        };
        if run.workflow_id != id {
            return;
        }
        match reply {
            Ok(answer) if answer.workflow_id == id => {
                run.detail = Some(HistoryDetail::new(answer.report))
            }
            Ok(_) => self
                .compact_workflow_error("The workflow result did not match the saved ID.".into()),
            Err(error) => self.compact_workflow_error(error),
        }
    }
}

pub(super) fn mount_runs(
    mut surface: El,
    state: &AppState,
    k: &Kit,
    dark: bool,
    layer: &mut Vec<El>,
) -> El {
    let panel = &state.ai.ai_workflow_history;
    for workflow in state.workflow.workflow_list.iter() {
        let label = text(workflow.name.as_str())
            .font(k.ty.text_small)
            .color(k.c.text_base)
            .truncate();
        let Some(id) = workflow.saved_id.as_deref().filter(|id| !id.is_empty()) else {
            surface = surface.child(label);
            continue;
        };
        let picked = panel.run.as_ref().is_some_and(|run| run.workflow_id == id);
        let pick_key = format!("ai-workflow-select-{id}");
        let pick_id = id.to_owned();
        let pick = move |state: &mut AppState| state.select_compact_workflow(&pick_id);
        let mount = crate::ui::layout::stack(pick_key.clone(), 2.0)
            .flex_width()
            .px(8.0)
            .py(6.0)
            .role("button")
            .label(workflow.name.as_str())
            .focusable(true)
            .focus_selected(picked)
            .fill(if picked {
                k.alpha(k.c.bg_accent, 0.1)
            } else {
                Color::TRANSPARENT
            })
            .hover(k.c.hover)
            .child(label)
            .children(workflow.description.as_deref().map(|description| {
                text(description)
                    .font(k.ty.text_xsmall)
                    .color(k.c.text_muted)
                    .truncate()
            }))
            .on_press(pick.clone());
        let delete_key = format!("ai-workflow-delete-{id}");
        let (delete_id, name) = (id.to_owned(), workflow.name.clone());
        let delete =
            move |state: &mut AppState| state.ask_compact_workflow_delete(&delete_id, &name);
        surface = surface.child(
            row()
                .w_full()
                .center_y()
                .gap(4.0)
                .child(focused_enter(mount, pick_key, move |state, _| pick(state)))
                .child(focused_enter(
                    button::small(t("workflows.delete"), ButtonVariant::Ghost)
                        .icon(&ICON_TRASH)
                        .on_press(delete.clone())
                        .build_keyed(k, delete_key.clone()),
                    delete_key,
                    move |state, _| delete(state),
                )),
        );
    }
    let Some(run) = panel
        .run
        .as_ref()
        .filter(|run| state.compact_run_is_selected(&run.owner))
    else {
        return surface;
    };
    let field_owner = WorkflowVariableOwner::Compact(Rc::clone(&run.owner));
    let mut inputs = crate::ui::layout::stack("ai-workflow-run-inputs", 8.0)
        .w_full()
        .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
        .py(8.0);
    for (variable, edit) in &run.variables {
        inputs = inputs.child(variable_field(
            state,
            &field_owner,
            variable,
            edit,
            k,
            dark,
            layer,
        ));
    }
    let running = state.compact_workflow_pending(&run.owner);
    let mut action = button::small(
        if running {
            t("workflows.running")
        } else {
            t("workflows.run")
        },
        ButtonVariant::Submit,
    )
    .disabled(state.workflow_run_is_pending());
    if !running {
        action = action.icon(&ICON_PLAY);
    }
    let owner = Rc::clone(&run.owner);
    let trigger = move |state: &mut AppState| state.execute_compact_workflow(&owner);
    let key = "ai-workflow-run-button";
    let mut actions = row().center_y().gap(6.0).child(focused_enter(
        action.on_press(trigger.clone()).build_keyed(k, key),
        key.to_owned(),
        move |state, _| trigger(state),
    ));
    actions.push_if(running, || {
        Spinner::new("ai-workflow-run-spinner")
            .size(SpinnerSize::Sm)
            .tone(SpinnerTone::Accent)
            .build(dark)
    });
    surface = surface.child(inputs.child(actions));
    if let Some(detail) = &run.detail {
        let owner = Rc::clone(&run.owner);
        let lease = Rc::clone(&detail.lease);
        let slots = StepUiSlots {
            read: |state: &AppState, index| {
                state
                    .ai.ai_workflow_history
                    .run
                    .as_ref()?
                    .detail
                    .as_ref()?
                    .steps
                    .get(&index)
            },
            change: Rc::new(move |state: &mut AppState, index, action| {
                state.compact_run_is_selected(&owner)
                    && state
                        .ai.ai_workflow_history
                        .run
                        .as_mut()
                        .and_then(|run| run.detail.as_mut())
                        .is_some_and(|detail| detail.change(&lease, index, action))
            }),
        };
        surface = surface.child(
            WorkflowExecutionResultPanel::new(&detail.report, slots).build(state, dark, layer),
        );
    }
    surface
}
