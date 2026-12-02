//! Workflow history in the mounted AI sidebar shares the host's local run
//! history while keeping its navigation and detail separate from the page.
use std::collections::BTreeSet;

use rune::{col, icon, row, text, El};
use rune_kit::{Button, ButtonVariant, ControlSize};

use crate::components::ai::AiChatTab;
use crate::i18n::t;
use crate::icons::{ICON_HISTORY, ICON_WAND_SPARKLES};
use crate::ui::{dialog::focused_enter, kit::kit};
use crate::{AppState, Section};

use super::execution_result_panel::StepUiSlots;
use super::history_section::{HistoryListItem, HistoryTabSlots, WorkflowHistoryTab};
use super::workflow_page::{WorkflowConfirmKind, WorkflowSideTab};
use super::WorkflowExecutionResult;

const HISTORY_TAB: &str = "ai-workflow-history-tab";
const WORKFLOWS_TAB: &str = "ai-workflow-list-tab";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HistorySurface {
    Standalone,
    AiCompact { connection: String },
}

impl HistorySurface {
    pub(crate) fn is_current(&self, state: &AppState) -> bool {
        match self {
            Self::Standalone => {
                state.active == Section::Workflows
                    && state.workflow_side_tab == WorkflowSideTab::History
            }
            Self::AiCompact { connection } => {
                is_mounted(state)
                    && state.ai_workflow_history.show_history
                    && state.desktop_connection.as_ref() == Some(connection)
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
                if state.workflow_operation_error.is_none()
                    && state.workflow_history_items.is_empty() =>
            {
                Some("workflow-side-tab-history")
            }
            Self::AiCompact { .. }
                if state.ai_workflow_history.error.is_none()
                    && state.ai_workflow_history.items.is_empty() =>
            {
                Some(HISTORY_TAB)
            }
            _ => None,
        }
    }

    pub(crate) fn set_error(&self, state: &mut AppState, error: Option<String>) {
        match self {
            Self::Standalone => state.workflow_operation_error = error,
            Self::AiCompact { .. } => state.ai_workflow_history.error = error,
        }
    }
}

#[derive(Default)]
pub(crate) struct CompactHistory {
    connection: Option<String>,
    workflows: Vec<String>,
    show_history: bool,
    items: Vec<HistoryListItem>,
    detail: Option<WorkflowExecutionResult>,
    error: Option<String>,
    expanded: BTreeSet<String>,
    charts: BTreeSet<String>,
}

impl CompactHistory {
    pub(crate) fn clear(&mut self) {
        self.items.clear();
        self.close_detail();
        self.error = None;
    }

    fn close_detail(&mut self) {
        self.detail = None;
        self.expanded.clear();
        self.charts.clear();
    }
}

fn is_mounted(state: &AppState) -> bool {
    state.active == Section::Workspace
        && state.ai_chat_open
        && state.compact_workflow_available()
        && state.ai_chat_panel.header().tab() == AiChatTab::Workflows
        && state.desktop_connection.is_some()
}

impl AppState {
    pub(crate) fn sync_compact_workflow_history(&mut self) -> bool {
        let retired = self.workflow_confirm_request.as_ref().is_some_and(|request| {
            matches!(
                &request.kind,
                WorkflowConfirmKind::ClearHistory(surface) if !surface.is_current(self)
            )
        });
        if retired {
            self.workflow_confirm_request = None;
        }
        let connection = is_mounted(self)
            .then(|| self.desktop_connection.clone())
            .flatten();
        if self.ai_workflow_history.connection == connection {
            return retired;
        }
        self.ai_workflow_history = CompactHistory::default();
        if let Some(connection) = connection {
            self.ai_workflow_history.connection = Some(connection);
            if let Ok(workflows) = self.desktop.workflows() {
                self.ai_workflow_history.workflows = workflows
                    .into_iter()
                    .map(|workflow| workflow.name)
                    .collect();
            }
        }
        true
    }

    fn select_compact_workflow_history(&mut self, history: bool) {
        if !is_mounted(self) {
            return;
        }
        self.sync_compact_workflow_history();
        let panel = &mut self.ai_workflow_history;
        panel.show_history = history;
        panel.close_detail();
        panel.error = None;
        if history {
            let rows = self.desktop_connection.as_deref()
                .ok_or_else(|| t("workflows.history.empty").to_owned())
                .and_then(|connection| self.desktop.check_native_ai_workflow_history(connection))
                .and_then(|()| self.desktop.list_native_workflow_history());
            match rows {
                Ok(rows) => panel.items = rows.into_iter().map(HistoryListItem::from).collect(),
                Err(error) => {
                    panel.items.clear();
                    panel.error = Some(error);
                }
            }
        }
    }

    fn ask_compact_workflow_history_clear(&mut self) {
        if let Some(connection) = self.ai_workflow_history.connection.clone() {
            self.ask_workflow_history_clear_from(HistorySurface::AiCompact { connection });
        }
    }

    fn open_compact_workflow_history_detail(&mut self, id: String) {
        if !is_mounted(self) || !self.ai_workflow_history.show_history {
            return;
        }
        let panel = &mut self.ai_workflow_history;
        panel.close_detail();
        let record = self.desktop_connection.as_deref()
            .ok_or_else(|| t("workflows.history.empty").to_owned())
            .and_then(|connection| self.desktop.check_native_ai_workflow_history(connection))
            .and_then(|()| self.desktop.get_native_workflow_history(&id));
        match record {
            Ok(Some(run)) => {
                panel.error = None;
                panel.detail = Some(WorkflowExecutionResult::from_native_report(run.result));
            }
            Ok(None) => panel.error = Some(t("workflows.history.empty").to_owned()),
            Err(error) => panel.error = Some(error),
        }
    }
}

pub(crate) fn mount(state: &AppState, dark: bool) -> Option<El> {
    if !is_mounted(state) {
        return None;
    }
    let panel = &state.ai_workflow_history;
    let k = kit(dark);
    let tab = |history: bool, key: &'static str, label: &str| {
        let mut button = Button::new(label)
            .variant(if history == panel.show_history {
                ButtonVariant::Neutral
            } else {
                ButtonVariant::Ghost
            })
            .control_size(ControlSize::Small);
        if history {
            button = button.icon(&ICON_HISTORY);
        }
        focused_enter(
            button
                .on_press(move |state: &mut AppState| {
                    state.select_compact_workflow_history(history)
                })
                .build(k)
                .key(key)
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
                .child(
                    text(t("workflows.title"))
                        .font(k.ty.text_xsmall_medium)
                        .color(k.c.text_base)
                        .truncate(),
                ),
        )
        .child(
            row()
                .center_y()
                .gap(4.0)
                .child(tab(false, WORKFLOWS_TAB, t("workflows.title")))
                .child(tab(true, HISTORY_TAB, t("workflows.history.title"))),
        );
    let surface = col()
        .key("ai-workflow-panel-content")
        .w_full()
        .gap(12.0)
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
        return Some(
            surface.children(
                panel
                    .workflows
                    .iter()
                    .map(|name| {
                        text(name.clone())
                            .font(k.ty.text_small)
                            .color(k.c.text_base)
                            .truncate()
                    })
                    .collect::<Vec<_>>(),
            ),
        );
    }
    Some(
        surface.child(
            WorkflowHistoryTab::new(
                &panel.items,
                panel.detail.as_ref(),
                HistoryTabSlots {
                    view: AppState::open_compact_workflow_history_detail,
                    clear: AppState::ask_compact_workflow_history_clear,
                    close_detail: |state| state.ai_workflow_history.close_detail(),
                    panel: StepUiSlots {
                        expanded: |state| &state.ai_workflow_history.expanded,
                        toggle: |state, key| {
                            let expanded = &mut state.ai_workflow_history.expanded;
                            if !expanded.remove(&key) {
                                expanded.insert(key);
                            }
                        },
                        chart: |state| &state.ai_workflow_history.charts,
                        set_chart: |state, key, chart| {
                            let charts = &mut state.ai_workflow_history.charts;
                            if chart {
                                charts.insert(key);
                            } else {
                                charts.remove(&key);
                            }
                        },
                    },
                },
            )
            .show_clear(state.desktop.supports_native_workflow_history_clear())
            .build(state, dark),
        ),
    )
}
