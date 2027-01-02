//! Guarded edits for one exact saved report.
use super::native_overlay;
use crate::ui::field::FieldFrame;
use crate::ui::prelude::*;
use datazen_ui_api::{
    native_dashboard_widget_edit::{
        validate_title, EditorDetails, Error, LeaseId, Outcome, PendingTarget, Source, Target,
    },
    NativeDashboardWidgetIdentity, NativeDashboardWidgetSource,
};
use rune::{Key, Mods, TextEdit};
use rune_kit::TextArea;

use crate::{
    i18n::t,
    state_def::AppState,
    types::Section,
    ui::{dialog::focused_enter, field::TextField},
};

const INPUT: &str = "dashboard-widget-title-input";
const SAVE: &str = "dashboard-widget-title-save";
const CANCEL: &str = "dashboard-widget-title-cancel";

#[path = "native_widget_edit/controls.rs"]
mod controls;
mod create_form;
use create_form::create_overlay;
mod manual_report;
mod pending_query;
mod title_lifecycle;
mod title_submit;
mod view;
pub(super) use manual_report::add_report;
use manual_report::{CreateDraft, CREATE_INPUT};
pub(super) use pending_query::pending_button;
use pending_query::{PendingDraft, pending_overlay};
use title_submit::error_key;
pub(crate) use view::{button, notice, overlay};
#[cfg(test)]
use pending_query::{pending_input, pending_can_save};
#[cfg(test)]
use view::uses_shared_title_drawer;
#[cfg(test)]
#[path = "native_widget_edit/input_tests.rs"]
mod input_tests;

#[derive(Default)]
pub(super) struct WidgetEdit {
    serial: u64,
    draft: Option<Draft>,
    creation: Option<CreateDraft>,
    pending: Option<PendingDraft>,
    feedback: Option<(String, &'static str)>,
}

struct Draft {
    target: Target,
    lease: LeaseId,
    original_title: String,
    title: TextEdit,
    ring: bool,
    invalid: bool,
    failure: Option<&'static str>,
    details: Option<EditorDetails>,
    presentation: Option<PresentationDraft>,
    settings: Option<report_settings::Settings>,
}

use datazen_ui_api::native_dashboard_workflow_widget::ProjectionDisplay as Display;

struct PresentationDraft {
    chart: std::sync::Arc<datazen_ui_api::NativeDashboardQueryChart>,
    config: datazen_ui_api::ChartConfig,
    display: Display,
    generation: u64,
    y_axes: TextEdit,
    open: Option<edit_drawer::SelectField>,
}

impl Draft {
    fn can_save(&self) -> bool {
        self.title.preedit().is_none()
            && valid_title(&self.title.text)
            && !self.invalid
            && self
                .presentation
                .as_ref()
                .is_none_or(|p| p.y_axes.preedit().is_none() && p.can_save())
    }
}

impl PresentationDraft {
    fn can_save(&self) -> bool {
        if self.config == self.chart.config {
            return true;
        }
        let available = super::query_result_chart::fields(&self.chart);
        let mut ys = std::collections::HashSet::new();
        self.config
            .x_axis
            .iter()
            .chain(self.config.group_by.iter())
            .chain(self.config.y_axes.iter())
            .all(|name| {
                self.chart
                    .table
                    .columns
                    .iter()
                    .any(|column| column.name == *name)
            })
            && self.config.y_axes.iter().all(|name| ys.insert(name))
            && !available.is_empty()
    }
}

#[path = "native_widget_edit_drawer.rs"]
mod edit_drawer;
#[path = "native_report_settings.rs"]
mod report_settings;

impl WidgetEdit {
    pub(super) fn is_open(&self) -> bool {
        self.draft.is_some() || self.creation.is_some() || self.pending.is_some()
    }
}

/// Input events can arrive after a drawer has closed or been replaced. A
/// lookup is allowed to clear validation only for the session that rendered it.
fn widget_input(
    serial: u64,
    project: impl Fn(&mut WidgetEdit) -> Option<&mut TextEdit> + 'static,
) -> impl Fn(&mut AppState) -> &mut TextEdit {
    move |state| {
        let edit = &mut state.native_dashboard_selection.widget_edit;
        (edit.serial == serial)
            .then_some(edit)
            .and_then(&project)
            .unwrap_or(&mut state.detached_input)
    }
}

fn opener(widget_id: &str) -> String {
    format!("dashboard-widget-title-edit-{widget_id}")
}

fn valid_title(raw: &str) -> bool {
    validate_title(raw).is_ok()
}

fn matches_target(widget: &NativeDashboardWidgetIdentity, target: &Target) -> bool {
    widget.id == target.widget_id
        && widget.workflow_id == target.workflow_id
        && match &target.source {
            Source::LegacyReport | Source::SavedSqlReport => {
                matches!(
                    widget.source,
                    NativeDashboardWidgetSource::LegacyDefaultChart { .. }
                ) && widget.captured_run_id.is_none()
            }
            Source::Projection { .. } => {
                widget.source == NativeDashboardWidgetSource::SavedWorkflowTable
                    && widget.captured_run_id.is_none()
            }
            Source::QueryChart { .. } => {
                widget.source == NativeDashboardWidgetSource::RetainedQueryChart
            }
            Source::WorkflowTable { run_id } => {
                widget.source == NativeDashboardWidgetSource::SavedWorkflowTable
                    && widget.captured_run_id.as_ref() == Some(run_id)
            }
        }
}

impl AppState {
    pub(crate) fn dashboard_widget_editor_active(&self) -> bool {
        self.active == Section::Dashboards
            && (self.native_dashboard_selection.widget_edit.draft.is_some()
                || self.dashboard_sql_add.is_some())
    }

    fn report_board_is_current(&self, board: &str) -> bool {
        if self.active != Section::Dashboards || self.dashboard_report_open {
            return false;
        }
        self.owns_dashboard(board)
    }

    fn current_widget_title(&self, target: &Target) -> Option<String> {
        if self.active != Section::Dashboards || self.dashboard_report_open {
            return None;
        }
        self.owned_dashboard_widget(&target.board_id, |widget| matches_target(widget, target))
            .map(|widget| widget.title)
    }

    fn widget_edit_is_current(&self, draft: &Draft) -> bool {
        if self.current_widget_title(&draft.target).as_ref() != Some(&draft.original_title) {
            return false;
        }
        match &draft.target.source {
            Source::LegacyReport => self.desktop.supports_native_legacy_dashboard_report(),
            Source::SavedSqlReport => self.desktop.supports_native_dashboard_sql_add(),
            Source::Projection { ticket } => {
                self.desktop.native_dashboard_workflow_widget_scope(
                    &datazen_ui_api::native_dashboard_workflow_widget::Target {
                        board: draft.target.board_id.clone(),
                        widget: draft.target.widget_id.clone(),
                        workflow: draft.target.workflow_id.clone(),
                    },
                ) == Some(*ticket)
            }
            Source::QueryChart { expected } => self
                .desktop
                .read_native_dashboard_query_chart(
                    &draft.target.board_id,
                    &draft.target.widget_id,
                    &draft.target.workflow_id,
                )
                .is_ok_and(|chart| chart.config_revision.as_ref() == Some(expected)),
            Source::WorkflowTable { run_id } => self
                .desktop
                .read_native_dashboard_capture(
                    &draft.target.board_id,
                    &draft.target.widget_id,
                    &draft.target.workflow_id,
                    run_id,
                )
                .is_ok(),
        }
    }

    pub(super) fn retire_widget_title_edit(&mut self) {
        if let Some(draft) = self.native_dashboard_selection.widget_edit.pending.take() {
            self.desktop
                .release_native_dashboard_pending_query(draft.lease);
        }
        if let Some(draft) = self.native_dashboard_selection.widget_edit.creation.take() {
            if draft.captured {
                self.desktop
                    .release_native_dashboard_captured_query_add(draft.lease);
            } else {
                self.desktop.release_native_dashboard_report(draft.lease);
            }
        }
        let edit = &mut self.native_dashboard_selection.widget_edit;
        edit.feedback = None;
        if let Some(draft) = edit.draft.take() {
            self.desktop
                .release_native_dashboard_widget_title(draft.lease);
        }
    }

    pub(super) fn retire_invalid_widget_title_edit(&mut self) -> bool {
        let edit = &self.native_dashboard_selection.widget_edit;
        let Some(draft) = edit.draft.as_ref() else {
            return false;
        };
        if self.current_widget_title(&draft.target).as_ref() == Some(&draft.original_title) {
            return false;
        }
        let edit = &mut self.native_dashboard_selection.widget_edit;
        let Some(draft) = edit.draft.take() else {
            return false;
        };
        self.desktop
            .release_native_dashboard_widget_title(draft.lease);
        edit.feedback = Some((draft.target.board_id, "dashboard.nativeWidgetTitleStale"));
        true
    }
}

#[cfg(test)]
mod tests;
