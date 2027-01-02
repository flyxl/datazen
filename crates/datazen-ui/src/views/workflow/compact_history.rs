use crate::state_def::WorkflowOperationNotice;
use crate::ui::prelude::*;
use std::{collections::BTreeMap, rc::Rc, sync::Arc};

use crate::components::ai::AiChatTab;
use crate::icons::{ICON_HISTORY, ICON_WAND_SPARKLES};
use crate::ui::{dialog::focused_enter, kit::kit};
use crate::{AppState, Section};

use super::execution_result_panel::{StepUi, StepUiSlots};
use super::history_section::{HistoryListItem, HistoryTabSlots, WorkflowHistoryTab};
use super::page_model::{HistorySurface, WorkflowConfirmKind, WorkflowListItem, WorkflowSideTab};
use super::WorkflowExecutionResult;

mod run;

const HISTORY_TAB: &str = "ai-workflow-history-tab";
const WORKFLOWS_TAB: &str = "ai-workflow-list-tab";

impl HistorySurface {
    pub(crate) fn is_current(&self, state: &AppState) -> bool {
        match self {
            Self::Standalone => {
                state.active == Section::Workflows
                    && state.workflow.workflow_side_tab == WorkflowSideTab::History
            }
            Self::AiCompact { connection } => {
                is_mounted(state)
                    && state.ai.ai_workflow_history.show_history
                    && state.connection.desktop_connection.as_ref() == Some(connection)
                    && state.desktop.supports_native_workflow_history_clear()
            }
        }
    }

    pub(crate) fn cleared_focus_target(&self, state: &AppState) -> Option<&'static str> {
        if !self.is_current(state) {
            return None;
        }
        match self {
            Self::Standalone
                if state.workflow.workflow_operation_error().is_none()
                    && state.workflow.workflow_history_items.is_empty() =>
            {
                Some("workflow-side-tab-history")
            }
            Self::AiCompact { .. }
                if state.ai.ai_workflow_history.error.is_none()
                    && state.ai.ai_workflow_history.items.is_empty() =>
            {
                Some(HISTORY_TAB)
            }
            _ => None,
        }
    }

    pub(crate) fn set_error(&self, state: &mut AppState, error: Option<String>) {
        match self {
            Self::Standalone => state.workflow.workflow_operation_notice = error.map(WorkflowOperationNotice::Operation),
            Self::AiCompact { .. } => state.ai.ai_workflow_history.error = error,
        }
    }
}

#[derive(Default)]
pub(crate) struct CompactHistory {
    connection: Option<String>,
    session_generation: Option<u32>,
    run: Option<run::CompactRun>,
    show_history: bool,
    items: Vec<HistoryListItem>,
    detail: Option<HistoryDetail>,
    error: Option<String>,
}

struct HistoryDetail {
    report: Arc<WorkflowExecutionResult>,
    steps: BTreeMap<usize, StepUi>,
    lease: Rc<()>,
}

impl HistoryDetail {
    fn new(report: Arc<WorkflowExecutionResult>) -> Self {
        Self { report, steps: BTreeMap::new(), lease: Rc::new(()) }
    }

    fn change(&mut self, lease: &Rc<()>, index: usize, action: super::StepUiChange) -> bool {
        if !Rc::ptr_eq(&self.lease, lease) || index >= self.report.steps.len() {
            return false;
        }
        self.steps.entry(index).or_default().apply(action);
        true
    }
}

#[cfg(test)]
#[path = "compact_history/tests.rs"]
mod tests;

impl CompactHistory {
    pub(crate) fn clear(&mut self) {
        self.items.clear();
        self.close_detail();
        self.error = None;
    }

    fn close_detail(&mut self) {
        self.detail = None;
    }
}

fn is_mounted(state: &AppState) -> bool {
    state.active == Section::Workspace
        && state.ai.ai_chat_open
        && state.compact_workflow_available()
        && state.ai.ai_chat_panel.header().tab() == AiChatTab::Workflows
        && state.connection.desktop_connection.is_some()
}

fn owns_workflow_list(state: &AppState, connection: &str) -> bool {
    is_mounted(state)
        && !state.ai.ai_workflow_history.show_history
        && state.connection.desktop_connection.as_deref() == Some(connection)
}

impl AppState {
    pub(crate) fn sync_compact_workflow_history(&mut self) -> bool {
        let retired = self
            .workflow.workflow_confirm_request
            .as_ref()
            .is_some_and(|request| match &request.kind {
                WorkflowConfirmKind::ClearHistory(surface) => !surface.is_current(self),
                WorkflowConfirmKind::DeleteCompactWorkflow { connection, .. } => {
                    !owns_workflow_list(self, connection)
                }
                _ => false,
            });
        if retired {
            self.workflow.workflow_confirm_request = None;
        }
        let connection = is_mounted(self)
            .then(|| self.connection.desktop_connection.clone())
            .flatten();
        let session_generation = connection
            .as_ref()
            .and(self.connection.navigator_value_search_session_generation);
        if self.ai.ai_workflow_history.connection == connection
            && self.ai.ai_workflow_history.session_generation == session_generation
        {
            return retired;
        }
        self.retire_compact_workflow();
        self.ai.ai_workflow_history = CompactHistory::default();
        if let Some(connection) = connection {
            self.ai.ai_workflow_history.connection = Some(connection);
            self.ai.ai_workflow_history.session_generation = session_generation;
            self.reload_compact_workflows();
        }
        true
    }

    fn select_compact_workflow_history(&mut self, history: bool) {
        if !is_mounted(self) {
            return;
        }
        self.sync_compact_workflow_history();
        let panel = &mut self.ai.ai_workflow_history;
        panel.show_history = history;
        panel.close_detail();
        panel.error = None;
        if history {
            let rows = self
                .connection.desktop_connection
                .as_deref()
                .ok_or_else(|| t("workflows.history.empty").to_owned())
                .and_then(|connection| self.desktop.check_native_ai_workflow_history(connection))
                .and_then(|()| self.desktop.list_native_workflow_history());
            match rows {
                Ok(rows) => panel.items = rows,
                Err(error) => {
                    panel.items.clear();
                    panel.error = Some(error);
                }
            }
        } else {
            self.reload_compact_workflows();
        }
    }

    fn reload_compact_workflows(&mut self) {
        self.workflow.workflow_list = match self.desktop.native_workflow_list() {
            Ok(rows) => rows.into_iter().map(WorkflowListItem::from_native).collect(),
            Err(error) if error == datazen_ui_api::DESKTOP_NOT_IMPLEMENTED => self
                .desktop
                .workflows()
                .unwrap_or_default()
                .iter()
                .map(WorkflowListItem::from_workflow)
                .collect(),
            Err(error) => {
                self.ai.ai_workflow_history.error = Some(error);
                Default::default()
            }
        };
        if self.ai.ai_workflow_history.run.as_ref().is_some_and(|run| {
            !self.workflow.workflow_list.iter().any(|row| row.saved_id.as_deref() == Some(run.workflow_id.as_str()))
        }) {
            self.retire_compact_workflow();
        }
    }

    fn check_compact_delete(&self, connection: &str, id: &str, name: &str) -> Result<(), String> {
        let unavailable = || t("workflow.deleteTargetUnavailable").to_owned();
        if !owns_workflow_list(self, connection) {
            return Err(unavailable());
        }
        self.desktop.check_native_ai_workflow_history(connection)?;
        let rows = self.desktop.native_workflow_list()?;
        let mut matches = rows.iter().filter(|row| row.id == id);
        if !matches.next().is_some_and(|row| row.name == name) || matches.next().is_some() {
            return Err(unavailable());
        }
        Ok(())
    }

    fn ask_compact_workflow_delete(&mut self, id: &str, name: &str) {
        if self.workflow.workflow_confirm_request.is_some() {
            return;
        }
        let Some(connection) = self.ai.ai_workflow_history.connection.clone() else {
            return;
        };
        match self.check_compact_delete(&connection, id, name) {
            Ok(()) => {
                self.ai.ai_workflow_history.error = None;
                self.ask_workflow_delete_kind(WorkflowConfirmKind::DeleteCompactWorkflow {
                    connection,
                    saved_id: id.to_owned(),
                    name: name.to_owned(),
                });
            }
            Err(error) => self.ai.ai_workflow_history.error = Some(error),
        }
    }

    pub(crate) fn delete_compact_workflow(&mut self, connection: &str, id: &str, name: &str) {
        if !owns_workflow_list(self, connection) {
            return;
        }
        let result = self
            .check_compact_delete(connection, id, name)
            .and_then(|()| self.desktop.delete_visible_workflow_by_id(id));
        self.ai.ai_workflow_history.error = result.err();
        if self.ai.ai_workflow_history.error.is_none() {
            self.workflow_deleted(id);
            self.reload_compact_workflows();
        }
    }

    fn ask_compact_workflow_history_clear(&mut self) {
        if let Some(connection) = self.ai.ai_workflow_history.connection.clone() {
            self.ask_workflow_history_clear_from(HistorySurface::AiCompact { connection });
        }
    }

    fn open_compact_workflow_history_detail(&mut self, id: String) {
        if !is_mounted(self) || !self.ai.ai_workflow_history.show_history {
            return;
        }
        let panel = &mut self.ai.ai_workflow_history;
        panel.close_detail();
        let record = self
            .connection.desktop_connection
            .as_deref()
            .ok_or_else(|| t("workflows.history.empty").to_owned())
            .and_then(|connection| self.desktop.check_native_ai_workflow_history(connection))
            .and_then(|()| self.desktop.get_native_workflow_history(&id));
        match record {
            Ok(Some(run)) if run.id == id => {
                panel.error = None;
                panel.detail = Some(HistoryDetail::new(run.result));
            }
            Ok(_) => panel.error = Some(t("workflows.history.empty").to_owned()),
            Err(error) => panel.error = Some(error),
        }
    }
}

pub(crate) fn mount(state: &AppState, dark: bool, layer: &mut Vec<El>) -> Option<El> {
    if !is_mounted(state) {
        return None;
    }
    let panel = &state.ai.ai_workflow_history;
    let k = kit(dark);
    let tab = |history: bool, key: &'static str, label: &str| {
        let mut button = crate::ui::button::small(
            label,
            if history == panel.show_history {
                ButtonVariant::Neutral
            } else {
                ButtonVariant::Ghost
            },
        );
        if history {
            button = button.icon(&ICON_HISTORY);
        }
        focused_enter(
            button
                .on_press(move |state: &mut AppState| {
                    state.select_compact_workflow_history(history)
                })
                .build_keyed(k, key)
                .role("tab")
                .focus_selected(history == panel.show_history),
            key.to_owned(),
            move |state: &mut AppState, _| state.select_compact_workflow_history(history),
        )
    };
    let heading = row()
        .w_full()
        .center_y()
        .justify_between()
        .gap(4.0)
        .child(
            row()
                .center_y()
                .gap(4.0)
                .child(
                    icon(&ICON_WAND_SPARKLES, 16.0)
                        .color(k.c.text_base)
                        .a11y_hidden(),
                )
                .child(crate::ui::typography::strong_caption(k, t("workflows.title")).truncate()),
        )
        .child(
            row()
                .center_y()
                .gap(4.0)
                .child(tab(false, WORKFLOWS_TAB, t("workflows.title")))
                .child(tab(true, HISTORY_TAB, t("workflows.history.title"))),
        );
    let surface = crate::ui::layout::stack("ai-workflow-panel-content", 12.0)
        .child(heading)
        .children(panel.error.as_ref().map(|error| {
            text(t("workflows.operationFailed").replace("{error}", error))
                .key("ai-workflow-history-error")
                .role("status")
                .font(k.ty.text_xsmall)
                .color(k.c.danger.fg)
                .wrap()
        }));
    if !panel.show_history {
        return Some(run::mount_runs(surface, state, k, dark, layer));
    }
    let detail = panel.detail.as_ref().map(|detail| {
        let lease = Rc::clone(&detail.lease);
        let slots = StepUiSlots {
            read: |state: &AppState, index| state.ai.ai_workflow_history.detail.as_ref()?.steps.get(&index),
            change: Rc::new(move |state: &mut AppState, index, action| {
                let panel = &state.ai.ai_workflow_history;
                if !is_mounted(state)
                    || !panel.show_history
                    || panel.connection != state.connection.desktop_connection
                {
                    return false;
                }
                state
                    .ai.ai_workflow_history
                    .detail
                    .as_mut()
                    .is_some_and(|detail| detail.change(&lease, index, action))
            }),
        };
        (detail.report.as_ref(), slots)
    });
    Some(surface.child(
        WorkflowHistoryTab::new(
            &panel.items,
            detail,
            HistoryTabSlots {
                view: AppState::open_compact_workflow_history_detail,
                clear: AppState::ask_compact_workflow_history_clear,
                close_detail: |state| state.ai.ai_workflow_history.close_detail(),
            },
        )
        .show_clear(state.desktop.supports_native_workflow_history_clear())
        .build(state, dark, layer),
    ))
}
