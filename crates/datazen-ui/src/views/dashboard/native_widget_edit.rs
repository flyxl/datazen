//! Guarded edits for one exact saved report.
use datazen_ui_api::{
    native_dashboard_widget_edit::{
        validate_title, EditorDetails, Error, LeaseId, Outcome, PendingTarget, Source, Target,
    },
    NativeDashboardWidgetIdentity, NativeDashboardWidgetSource,
};
use rune::{col, el, row, text, Color, El, Key, Mods, TextEdit, Tx};
use rune_kit::{Button, ButtonVariant, Kit, TextArea};

use crate::{
    i18n::t,
    state_def::AppState,
    types::Section,
    ui::{dialog::focused_enter, field::TextField},
};

const INPUT: &str = "dashboard-widget-title-input";
const SAVE: &str = "dashboard-widget-title-save";
const CANCEL: &str = "dashboard-widget-title-cancel";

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
        let Ok(boards) = self.desktop.list_native_dashboard_boards() else {
            return false;
        };
        self.native_dashboard_selection
            .board
            .as_deref()
            .or_else(|| boards.first().map(|b| b.id.as_str()))
            == Some(board)
            && boards.iter().filter(|b| b.id == board).count() == 1
    }

    fn current_widget_title(&self, target: &Target) -> Option<String> {
        if self.active != Section::Dashboards || self.dashboard_report_open {
            return None;
        }
        let boards = self.desktop.list_native_dashboard_boards().ok()?;
        let selected = self
            .native_dashboard_selection
            .board
            .as_deref()
            .or_else(|| boards.first().map(|board| board.id.as_str()));
        if selected != Some(target.board_id.as_str())
            || boards
                .iter()
                .filter(|board| board.id == target.board_id)
                .count()
                != 1
        {
            return None;
        }
        let report = self
            .desktop
            .read_native_dashboard(&target.board_id)
            .ok()
            .flatten()?;
        if report.board.id != target.board_id {
            return None;
        }
        let mut matches = report
            .widgets
            .into_iter()
            .filter(|widget| matches_target(widget, target));
        let widget = matches.next()?;
        matches.next().is_none().then_some(widget.title)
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
        if self
            .native_dashboard_selection
            .widget_edit
            .draft
            .as_ref()
            .is_none_or(|draft| {
                self.current_widget_title(&draft.target).as_ref() == Some(&draft.original_title)
            })
        {
            return false;
        }
        let draft = self
            .native_dashboard_selection
            .widget_edit
            .draft
            .take()
            .expect("checked draft");
        self.desktop
            .release_native_dashboard_widget_title(draft.lease);
        self.native_dashboard_selection.widget_edit.feedback =
            Some((draft.target.board_id, "dashboard.nativeWidgetTitleStale"));
        true
    }

    fn open_widget_title_edit(&mut self, target: &Target, rendered: &str, tx: &mut Tx) {
        if !self.native_dashboard_rename_available()
            || self.native_dashboard_selection.rename.is_active()
            || !self.native_dashboard_selection.admits_query_history()
        {
            return;
        }
        if self.current_widget_title(target).as_deref() != Some(rendered) {
            return;
        }
        let Some(serial) = self
            .native_dashboard_selection
            .widget_edit
            .serial
            .checked_add(1)
        else {
            return;
        };
        let prepared = match self
            .desktop
            .prepare_native_dashboard_widget_title(target.clone())
        {
            Ok(prepared) => prepared,
            Err(error) => {
                self.native_dashboard_selection.widget_edit.feedback =
                    Some((target.board_id.clone(), error_key(error)));
                return;
            }
        };
        if rendered != prepared.title {
            self.desktop
                .release_native_dashboard_widget_title(prepared.lease_id);
            self.native_dashboard_selection.widget_edit.feedback =
                Some((target.board_id.clone(), "dashboard.nativeWidgetTitleStale"));
            return;
        }
        let presentation = if let Source::QueryChart { expected } = &target.source {
            self.desktop
                .supports_retained_dashboard_presentation_edit()
                .then(|| {
                    self.desktop
                        .read_native_dashboard_query_chart(
                            &target.board_id,
                            &target.widget_id,
                            &target.workflow_id,
                        )
                        .ok()
                })
                .flatten()
                .filter(|chart| chart.config_revision.as_ref() == Some(expected))
                .map(|chart| PresentationDraft {
                    config: chart.config.clone(),
                    display: chart.preferred_display,
                    y_axes: TextEdit::new(chart.config.y_axes.join(", ")),
                    chart,
                    generation: 0,
                    open: None,
                })
        } else {
            None
        };
        let details = self.desktop.read_native_dashboard_editor_details(target);
        let settings = details.as_ref().and_then(|details| {
            matches!(
                target.source,
                Source::SavedSqlReport | Source::QueryChart { .. } | Source::WorkflowTable { .. }
            )
            .then(|| {
                report_settings::Settings::open(
                    self,
                    target,
                    &prepared.title,
                    details,
                    presentation.as_ref(),
                )
            })
        });
        self.native_dashboard_selection.widget_edit = WidgetEdit {
            serial,
            feedback: None,
            creation: None,
            pending: None,
            draft: Some(Draft {
                target: target.clone(),
                lease: prepared.lease_id,
                original_title: prepared.title.clone(),
                title: TextEdit::new(prepared.title),
                ring: tx.by_keys() || tx.focus_visible(),
                invalid: false,
                failure: None,
                details,
                presentation,
                settings,
            }),
        };
        tx.focus(INPUT, tx.by_keys());
    }

    fn return_title_focus(&self, draft: &Draft, tx: &mut Tx) {
        tx.return_focus(
            opener(&draft.target.widget_id),
            draft.ring || tx.by_keys() || tx.focus_visible(),
        );
    }

    fn cancel_widget_title_edit(&mut self, serial: u64, tx: &mut Tx) {
        let edit = &mut self.native_dashboard_selection.widget_edit;
        if edit.serial != serial {
            return;
        }
        let Some(draft) = edit.draft.take() else {
            return;
        };
        self.desktop
            .release_native_dashboard_widget_title(draft.lease.clone());
        if self.widget_edit_is_current(&draft) {
            self.return_title_focus(&draft, tx);
        }
    }

    fn save_widget_title_edit(&mut self, serial: u64, tx: &mut Tx) {
        let edit = &mut self.native_dashboard_selection.widget_edit;
        if edit.serial != serial {
            return;
        }
        let Some(mut draft) = edit.draft.take() else {
            return;
        };
        if draft.settings.as_ref().is_some_and(|settings| {
            settings
                .request(draft.lease.clone(), draft.presentation.is_some())
                .is_none()
        }) || (draft.settings.is_none() && !draft.can_save())
        {
            edit.draft = Some(draft);
            return;
        }
        if !self.widget_edit_is_current(&draft) {
            self.keep_failed_edit(draft, "dashboard.nativeWidgetTitleStale", tx);
            return;
        }
        if draft.failure.is_some() {
            self.desktop
                .release_native_dashboard_widget_title(draft.lease.clone());
            match self
                .desktop
                .prepare_native_dashboard_widget_title(draft.target.clone())
            {
                Ok(prepared) if prepared.title == draft.original_title => {
                    draft.lease = prepared.lease_id
                }
                Ok(prepared) => {
                    self.desktop
                        .release_native_dashboard_widget_title(prepared.lease_id);
                    self.keep_failed_edit(draft, "dashboard.nativeWidgetTitleStale", tx);
                    return;
                }
                Err(error) => {
                    self.keep_failed_edit(draft, error_key(error), tx);
                    return;
                }
            }
        }

        if let Some(request) = draft.settings.as_ref().and_then(|settings| {
            settings.request(draft.lease.clone(), draft.presentation.is_some())
        }) {
            let retained = draft.presentation.is_some();
            let execution_changed = request.sql != request.original_sql
                || draft
                    .settings
                    .as_ref()
                    .is_some_and(report_settings::Settings::execution_settings_changed);
            match self.desktop.commit_native_dashboard_report_edit(request) {
                Ok(saved) => {
                    self.return_title_focus(&draft, tx);
                    if saved.enabled && (!retained || execution_changed) {
                        self.refresh_edited_report(&draft.target, saved.workflow_id);
                    }
                }
                Err(Error::Refused) => {
                    self.keep_failed_edit(draft, "dashboard.widgetEditSaveFailed", tx)
                }
                Err(Error::Unavailable | Error::PersistFailed) => {
                    self.keep_failed_edit(draft, "dashboard.widgetEditSaveFailed", tx)
                }
                Err(error) => self.keep_failed_edit(draft, error_key(error), tx),
            }
            return;
        }
        let title = draft.title.text.trim();
        let failure = if let Some(p) = &draft.presentation {
            use datazen_ui_api::NativeDashboardQueryChartConfigOutcome as Saved;
            use datazen_ui_api::NativeDashboardQueryChartConfigUpdateError as SaveError;
            match self.desktop.commit_retained_dashboard_presentation(
                draft.lease.clone(),
                title,
                &p.config,
                p.display,
            ) {
                Ok(Saved::Updated { revision } | Saved::Unchanged { revision }) => {
                    let verified = self.current_widget_title(&draft.target).as_deref()
                        == Some(title)
                        && self
                            .desktop
                            .read_native_dashboard_query_chart(
                                &draft.target.board_id,
                                &draft.target.widget_id,
                                &draft.target.workflow_id,
                            )
                            .is_ok_and(|chart| {
                                chart.config_revision.as_ref() == Some(&revision)
                                    && chart.config == p.config
                                    && chart.preferred_display == p.display
                            });
                    (!verified).then_some("dashboard.nativeWidgetTitleUnverified")
                }
                Err(SaveError::Stale) => Some("dashboard.nativeWidgetTitleStale"),
                Err(SaveError::InvalidConfig) => Some("dashboard.displayInvalidAxes"),
                Err(_) => Some("dashboard.widgetEditSaveFailed"),
            }
        } else {
            match self
                .desktop
                .commit_native_dashboard_widget_title(draft.lease.clone(), title)
            {
                Ok(Outcome::Updated | Outcome::Unchanged) => {
                    (self.current_widget_title(&draft.target).as_deref() != Some(title))
                        .then_some("dashboard.nativeWidgetTitleUnverified")
                }
                Err(Error::InvalidTitle) => {
                    draft.invalid = true;
                    self.native_dashboard_selection.widget_edit.draft = Some(draft);
                    return;
                }
                Err(Error::Unavailable | Error::PersistFailed) => {
                    Some("dashboard.widgetEditSaveFailed")
                }
                Err(error) => Some(error_key(error)),
            }
        };
        if let Some(failure) = failure {
            self.keep_failed_edit(draft, failure, tx);
        } else {
            self.return_title_focus(&draft, tx);
        }
    }

    fn refresh_edited_report(&mut self, target: &Target, workflow_id: String) {
        if matches!(target.source, Source::QueryChart { .. }) {
            self.refresh_query_chart(datazen_ui_api::NativeDashboardQueryRefresh {
                epoch: 0,
                board_id: target.board_id.clone(),
                widget_id: target.widget_id.clone(),
                workflow_id,
            });
        } else if let Ok(Some(board)) = self.desktop.read_native_dashboard(&target.board_id) {
            if let Some(native_id) = board.widgets.iter().find_map(|widget| match widget.source {
                NativeDashboardWidgetSource::LegacyDefaultChart { native_id }
                    if widget.id == target.widget_id && widget.workflow_id == workflow_id =>
                {
                    Some(native_id)
                }
                _ => None,
            }) {
                self.refresh_saved_dashboard_sql(native_id);
            }
        }
    }

    fn keep_failed_edit(&mut self, mut draft: Draft, message: &'static str, tx: &mut Tx) {
        draft.failure = Some(message);
        if let Some(p) = draft.presentation.as_mut() {
            p.open = None;
        }
        self.native_dashboard_selection.widget_edit.draft = Some(draft);
        tx.focus(SAVE, tx.by_keys() || tx.focus_visible());
    }
}

fn error_key(error: Error) -> &'static str {
    match error {
        Error::Stale => "dashboard.nativeWidgetTitleStale",
        Error::InvalidTitle => "dashboard.nativeWidgetTitleInvalid",
        Error::Unsupported | Error::Refused => "dashboard.nativeWidgetTitleUnavailable",
        Error::Unavailable | Error::PersistFailed => "dashboard.nativeWidgetTitleUnverified",
    }
}

pub(crate) fn button(
    state: &AppState,
    board: &str,
    widget: &NativeDashboardWidgetIdentity,
    source: Source,
    k: &Kit,
) -> Option<El> {
    if !state.desktop.supports_native_dashboard_widget_title_edit() {
        return None;
    }
    let target = Target {
        board_id: board.to_owned(),
        widget_id: widget.id.clone(),
        workflow_id: widget.workflow_id.clone(),
        source,
    };
    let key = opener(&widget.id);
    let rendered = widget.title.clone();
    let shared_drawer = uses_shared_title_drawer(&target.source);
    let open = move |state: &mut AppState, tx: &mut Tx| {
        state.open_widget_title_edit(&target, &rendered, tx)
    };
    let button = if shared_drawer {
        super::chart_widget_tile::header_icon(
            k,
            &key,
            t("dashboard.editWidget"),
            &crate::icons::ICON_PENCIL,
        )
        .on_press_tx(open.clone())
    } else {
        Button::new(t(
            if matches!(
                &widget.source,
                NativeDashboardWidgetSource::LegacyDefaultChart { .. }
            ) {
                "dashboard.legacyReportRename"
            } else {
                "dashboard.nativeWidgetEditTitle"
            },
        ))
        .variant(ButtonVariant::Ghost)
        .on_press_tx(open.clone())
        .build(k)
        .key(key.clone())
    };
    Some(focused_enter(button, key, open))
}

pub(crate) fn notice(state: &AppState, board: &str, k: &Kit) -> Option<El> {
    let (id, key) = state
        .native_dashboard_selection
        .widget_edit
        .feedback
        .as_ref()?;
    (id == board).then(|| {
        text(t(key))
            .key("dashboard-widget-title-feedback")
            .role("status")
            .w_full()
            .shrink()
            .px(12.0)
            .py(6.0)
            .wrap()
            .color(k.c.danger.fg)
    })
}

pub(crate) fn overlay(
    state: &AppState,
    board: &str,
    dark: bool,
    k: &Kit,
    layer: &mut Vec<El>,
) -> Option<El> {
    let edit = &state.native_dashboard_selection.widget_edit;
    if let Some(draft) = edit.pending.as_ref() {
        return pending_overlay(state, board, draft, dark, k);
    }
    if let Some(draft) = edit.creation.as_ref() {
        return create_overlay(state, board, draft, dark, k);
    }
    let draft = edit.draft.as_ref()?;
    if board != draft.target.board_id {
        return None;
    }
    let serial = edit.serial;
    if draft.settings.is_some() {
        report_settings::overlay(state, draft, serial, dark, k, layer);
        return None;
    }
    let save = move |state: &mut AppState, tx: &mut Tx| state.save_widget_title_edit(serial, tx);
    let cancel =
        move |state: &mut AppState, tx: &mut Tx| state.cancel_widget_title_edit(serial, tx);
    let field = TextField::new(INPUT, &draft.title)
        .label(t("dashboard.widgetTitle"))
        .height(40.0)
        .text_style(rune::TextStyle::new(12.0, 500.0).mono())
        .fill(k.c.page)
        .radius(k.radius.md)
        .border(1.0, k.c.border_base)
        .on_edit(|state: &mut AppState| {
            let draft = state
                .native_dashboard_selection
                .widget_edit
                .draft
                .as_mut()
                .expect("mounted title field owns its draft");
            draft.invalid = false;
            &mut draft.title
        })
        .on_key(move |state: &mut AppState, event, tx| {
            if !tx.by_keys()
                || event.mods != Mods::default()
                || !matches!(event.key, Key::Enter | Key::Escape)
            {
                return false;
            }
            if state
                .native_dashboard_selection
                .widget_edit
                .draft
                .as_ref()
                .is_some_and(|draft| draft.title.preedit().is_some())
            {
                return false;
            }
            if !tx.key_repeat() {
                if event.key == Key::Enter {
                    save(state, tx);
                } else {
                    cancel(state, tx);
                }
            }
            true
        })
        .build(dark)
        .w_full();
    let can_save = draft.can_save();
    let save_button = Button::new(t("common.save"))
        .variant(ButtonVariant::Contrast)
        .control_size(rune_kit::ControlSize::Large)
        .disabled(!can_save)
        .on_press_tx(save)
        .build(k)
        .h(32.0)
        .key(SAVE);
    let save_button = if can_save {
        focused_enter(save_button, SAVE.into(), save)
    } else {
        save_button
    };
    let cancel_button = Button::new(t("common.cancel"))
        .variant(ButtonVariant::Ghost)
        .control_size(rune_kit::ControlSize::Large)
        .on_press_tx(cancel)
        .build(k)
        .h(32.0)
        .key(CANCEL);
    let source = match &draft.target.source {
        Source::LegacyReport | Source::SavedSqlReport => "dashboard.legacyReportDisplayTitleOnly",
        Source::Projection { .. } => "dashboard.nativeReportManualWorkflow",
        Source::QueryChart { .. } => "dashboard.nativeWidgetTitleQuerySource",
        Source::WorkflowTable { .. } => "dashboard.nativeWidgetTitleWorkflowSource",
    };
    let label = t(if uses_shared_title_drawer(&draft.target.source) {
        "dashboard.editWidget"
    } else if matches!(&draft.target.source, Source::LegacyReport) {
        "dashboard.legacyReportRename"
    } else {
        "dashboard.nativeWidgetEditTitle"
    });
    if uses_shared_title_drawer(&draft.target.source) {
        return Some(edit_drawer::view(
            state,
            draft,
            serial,
            field,
            cancel_button,
            save_button,
            dark,
            k,
        ));
    }
    let pane = col()
        .key("dashboard-widget-title-panel")
        .role("dialog")
        .label(label)
        .w_full()
        .max_w(420.0)
        .h_full()
        .min_h(0.0)
        .padding(16.0)
        .gap(12.0)
        .fill(k.c.bg_base)
        .modal_tx(false, cancel)
        .child(text(label).font(k.ty.body).color(k.c.text_base))
        .child(text(t(source)).color(k.c.text_muted).wrap())
        .children(draft.failure.map(|key| {
            text(t(key))
                .key("dashboard-widget-edit-error")
                .role("alert")
                .color(k.c.danger.fg)
                .wrap()
        }))
        .child(field)
        .children(draft.invalid.then(|| {
            text(t("dashboard.nativeWidgetTitleInvalid"))
                .role("status")
                .color(k.c.danger.fg)
                .wrap()
        }))
        .child(
            row()
                .w_full()
                .justify_end()
                .gap(8.0)
                .child(focused_enter(cancel_button, CANCEL.into(), cancel))
                .child(save_button),
        );
    Some(
        row()
            .key("dashboard-widget-title-drawer")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .justify_end()
            .child(
                el().absolute(0.0, 0.0)
                    .w_full()
                    .h_full()
                    .a11y_hidden()
                    .fill(Color::BLACK.alpha(0.4)),
            )
            .child(k.elevate(pane, &k.elevation.overlay)),
    )
}

fn uses_shared_title_drawer(source: &Source) -> bool {
    matches!(
        source,
        Source::SavedSqlReport | Source::QueryChart { .. } | Source::WorkflowTable { .. }
    )
}

const ADD: &str = "dashboard-exact-add-report";
const ADD_CAPTURE: &str = "dashboard-exact-add-captured-query-report";
const CREATE_INPUT: &str = "dashboard-report-create-title";
const CREATE_SAVE: &str = "dashboard-report-create-save";
const CREATE_CANCEL: &str = "dashboard-report-create-cancel";

struct CreateDraft {
    board: String,
    captured: bool,
    lease: LeaseId,
    choices: Vec<datazen_ui_api::native_dashboard_widget_edit::WorkflowChoice>,
    selected: Option<String>,
    title: TextEdit,
    ring: bool,
}

impl AppState {
    fn open_manual_report(&mut self, board: &str, captured: bool, tx: &mut Tx) {
        if !self.report_board_is_current(board)
            || !self.native_dashboard_selection.admits_query_history()
            || self.native_dashboard_selection.query_refresh.has_pending()
        {
            return;
        }
        let prepared = match if captured {
            self.desktop
                .prepare_native_dashboard_captured_query_add(board)
        } else {
            self.desktop.prepare_native_dashboard_report(board)
        } {
            Ok(p) => p,
            Err(_) => {
                let notice = if captured {
                    "dashboard.nativeCapturedReportUnavailable"
                } else {
                    "dashboard.nativeReportUnavailable"
                };
                self.native_dashboard_selection.widget_edit.feedback = Some((board.into(), notice));
                return;
            }
        };
        let widget_edit = &mut self.native_dashboard_selection.widget_edit;
        let Some(serial) = widget_edit.serial.checked_add(1) else {
            if captured {
                self.desktop
                    .release_native_dashboard_captured_query_add(prepared.lease_id);
            } else {
                self.desktop
                    .release_native_dashboard_report(prepared.lease_id);
            }
            return;
        };
        widget_edit.serial = serial;
        widget_edit.feedback = None;
        widget_edit.creation = Some(CreateDraft {
            board: board.into(),
            captured,
            lease: prepared.lease_id,
            choices: prepared.choices,
            selected: None,
            title: TextEdit::new(String::new()),
            ring: tx.by_keys() || tx.focus_visible(),
        });
        tx.focus(CREATE_INPUT, tx.by_keys());
    }

    fn finish_manual_report(&mut self, serial: u64, save: bool, tx: &mut Tx) {
        let editor = &self.native_dashboard_selection.widget_edit;
        if editor.serial != serial {
            return;
        }
        let Some(draft) = editor.creation.as_ref() else {
            return;
        };
        let selected_board = self.report_board_is_current(&draft.board);
        if save
            && (draft.selected.is_none()
                || draft.title.preedit().is_some()
                || !valid_title(&draft.title.text))
        {
            return;
        }
        let editor = &mut self.native_dashboard_selection.widget_edit;
        let Some(draft) = editor.creation.take() else {
            return;
        };
        if save && selected_board {
            let selected = draft.selected.as_deref().unwrap_or_default();
            let result = if draft.captured {
                self.desktop.commit_native_dashboard_captured_query_add(
                    draft.lease,
                    selected,
                    &draft.title.text,
                )
            } else {
                self.desktop.commit_native_dashboard_report(
                    draft.lease,
                    selected,
                    &draft.title.text,
                )
            };
            let notice = if draft.captured {
                "dashboard.nativeCapturedReportUnavailable"
            } else {
                "dashboard.nativeReportUnavailable"
            };
            if result.is_err() {
                editor.feedback = Some((draft.board, notice));
            }
        } else if draft.captured {
            self.desktop
                .release_native_dashboard_captured_query_add(draft.lease);
        } else {
            self.desktop.release_native_dashboard_report(draft.lease);
        }
        if selected_board {
            tx.return_focus(
                if draft.captured { ADD_CAPTURE } else { ADD },
                draft.ring || tx.by_keys() || tx.focus_visible(),
            );
        }
    }
}

pub(super) fn add_report(state: &AppState, board: &str, k: &Kit, stock: bool) -> Option<El> {
    let manual = state.desktop.supports_native_dashboard_report_create();
    let captured = state.desktop.supports_native_dashboard_captured_query_add();
    let pending = state.desktop.supports_native_dashboard_pending_query();
    if !(manual || captured || pending || stock) {
        return None;
    }
    let buttons = [
        (false, manual, ADD, "dashboard.nativeReportAdd"),
        (
            true,
            captured,
            ADD_CAPTURE,
            "dashboard.nativeCapturedReportAdd",
        ),
    ];
    let sql = stock.then(|| {
        let board = board.to_owned();
        let open = move |state: &mut AppState, _: &mut Tx| state.open_selected_sql_report(&board);
        let key = "dashboard-exact-add-sql";
        let button = Button::new(t("dashboard.newWidget"))
            .variant(ButtonVariant::Ghost)
            .on_press_tx(open.clone())
            .disabled(state.dashboard_report_open)
            .build(k)
            .key(key);
        focused_enter(button, key.into(), open)
    });
    Some(
        col()
            .w_full()
            .min_h(180.0)
            .center()
            .gap(8.0)
            .border(1.0, k.c.border_base)
            .children(sql)
            .children(
                buttons
                    .into_iter()
                    .filter_map(|(from_capture, available, key, label)| {
                        if !available {
                            return None;
                        }
                        let board = board.to_owned();
                        let activate = move |state: &mut AppState, tx: &mut Tx| {
                            state.open_manual_report(&board, from_capture, tx)
                        };
                        let button = Button::new(t(label))
                            .variant(ButtonVariant::Ghost)
                            .on_press_tx(activate.clone())
                            .build(k)
                            .key(key);
                        Some(focused_enter(button, key.into(), activate))
                    }),
            )
            .children(pending.then(|| pending_button(board, None, k))),
    )
}

fn create_overlay(
    state: &AppState,
    board: &str,
    draft: &CreateDraft,
    dark: bool,
    k: &Kit,
) -> Option<El> {
    if board != draft.board {
        return None;
    }
    let serial = state.native_dashboard_selection.widget_edit.serial;
    let cancel = move |s: &mut AppState, tx: &mut Tx| s.finish_manual_report(serial, false, tx);
    let save = move |s: &mut AppState, tx: &mut Tx| s.finish_manual_report(serial, true, tx);
    let can_save = draft.selected.is_some()
        && draft.title.preedit().is_none()
        && valid_title(&draft.title.text);
    let field = TextField::new(CREATE_INPUT, &draft.title)
        .label(t("dashboard.nativeWidgetTitleField"))
        .on_edit(|s: &mut AppState| {
            &mut s
                .native_dashboard_selection
                .widget_edit
                .creation
                .as_mut()
                .expect("mounted report title owns its draft")
                .title
        })
        .build(dark)
        .w_full();
    let list = col()
        .w_full()
        .min_h(0.0)
        .grow(1.0)
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        })
        .gap(4.0)
        .children(draft.choices.iter().map(|choice| {
            let chosen = draft.selected.as_ref() == Some(&choice.id);
            let id = choice.id.clone();
            let key = format!("dashboard-report-source-{id}");
            let activate = move |s: &mut AppState, _: &mut Tx| {
                let e = &mut s.native_dashboard_selection.widget_edit;
                if e.serial == serial {
                    if let Some(d) = e.creation.as_mut() {
                        d.selected = Some(id.clone());
                    }
                }
            };
            let label = format!("{} ({})", choice.name, choice.id);
            focused_enter(
                Button::new(label)
                    .variant(if chosen {
                        ButtonVariant::Contrast
                    } else {
                        ButtonVariant::Ghost
                    })
                    .on_press_tx(activate.clone())
                    .build(k)
                    .key(key.clone()),
                key,
                activate,
            )
        }));
    let save_button = Button::new(t("common.save"))
        .disabled(!can_save)
        .on_press_tx(save)
        .build(k)
        .key(CREATE_SAVE);
    let save_button = if can_save {
        focused_enter(save_button, CREATE_SAVE.into(), save)
    } else {
        save_button
    };
    let cancel_button = focused_enter(
        Button::new(t("common.cancel"))
            .variant(ButtonVariant::Ghost)
            .on_press_tx(cancel)
            .build(k)
            .key(CREATE_CANCEL),
        CREATE_CANCEL.into(),
        cancel,
    );
    let label = t(if draft.captured {
        "dashboard.nativeCapturedReportAdd"
    } else {
        "dashboard.nativeReportAdd"
    });
    let description = t(if draft.captured {
        "dashboard.nativeCapturedReportDescription"
    } else {
        "dashboard.nativeReportManualWorkflow"
    });
    let pane = col()
        .key("dashboard-report-create-panel")
        .role("dialog")
        .label(label)
        .modal_tx(false, cancel)
        .w_full()
        .max_w(448.0)
        .h_full()
        .min_h(0.0)
        .padding(16.0)
        .gap(12.0)
        .fill(k.c.bg_base)
        .child(text(label).font(k.ty.body).color(k.c.text_base))
        .child(text(description).wrap().color(k.c.text_muted))
        .child(field)
        .child(list)
        .child(
            row()
                .w_full()
                .justify_end()
                .gap(8.0)
                .child(cancel_button)
                .child(save_button),
        );
    Some(
        row()
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .justify_end()
            .child(
                el().absolute(0.0, 0.0)
                    .w_full()
                    .h_full()
                    .a11y_hidden()
                    .fill(Color::BLACK.alpha(0.4)),
            )
            .child(k.elevate(pane, &k.elevation.overlay)),
    )
}

const PENDING_TITLE: &str = "dashboard-pending-query-title";
const PENDING_SQL: &str = "dashboard-pending-query-sql";
const PENDING_SAVE: &str = "dashboard-pending-query-save";
const PENDING_CANCEL: &str = "dashboard-pending-query-cancel";

struct PendingDraft {
    target: PendingTarget,
    lease: LeaseId,
    title: TextEdit,
    sql: TextEdit,
    opener_ring: bool,
    invalid: bool,
}

fn pending_key(widget: Option<&str>) -> String {
    widget
        .map(|id| format!("dashboard-edit-pending-query-{id}"))
        .unwrap_or_else(|| "dashboard-add-pending-query".to_owned())
}

impl AppState {
    fn open_pending_query(&mut self, target: PendingTarget, tx: &mut Tx) {
        if !self.report_board_is_current(&target.board)
            || !self.native_dashboard_selection.admits_query_history()
            || self.native_dashboard_selection.query_refresh.has_pending()
        {
            return;
        }
        if let Some(id) = target.widget.as_deref() {
            let current = self
                .desktop
                .read_native_dashboard(&target.board)
                .ok()
                .flatten()
                .is_some_and(|r| {
                    r.widgets.iter().any(|w| {
                        w.id == id && w.source == NativeDashboardWidgetSource::PendingQueryReport
                    })
                });
            if !current {
                return;
            }
        }
        let prepared = match self
            .desktop
            .prepare_native_dashboard_pending_query(target.clone())
        {
            Ok(p) => p,
            Err(_) => {
                self.native_dashboard_selection.widget_edit.feedback =
                    Some((target.board, "dashboard.pendingQueryStale"));
                return;
            }
        };
        let e = &mut self.native_dashboard_selection.widget_edit;
        let Some(serial) = e.serial.checked_add(1) else {
            self.desktop
                .release_native_dashboard_pending_query(prepared.lease_id);
            return;
        };
        e.serial = serial;
        e.feedback = None;
        e.pending = Some(PendingDraft {
            target,
            lease: prepared.lease_id,
            title: TextEdit::new(prepared.title),
            sql: TextEdit::new(prepared.sql),
            opener_ring: tx.by_keys() || tx.focus_visible(),
            invalid: false,
        });
        tx.focus(PENDING_TITLE, tx.by_keys());
    }

    fn finish_pending_query(&mut self, serial: u64, save: bool, tx: &mut Tx) {
        let e = &self.native_dashboard_selection.widget_edit;
        if serial != e.serial {
            return;
        }
        let Some(draft) = e.pending.as_ref() else {
            return;
        };
        let active = self.report_board_is_current(&draft.target.board);
        if save && active {
            if !pending_can_save(draft) {
                return;
            }
            let outcome = self.desktop.commit_native_dashboard_pending_query(
                draft.lease.clone(),
                &draft.title.text,
                &draft.sql.text,
            );
            if matches!(outcome, Err(Error::Refused) | Err(Error::InvalidTitle)) {
                if let Some(d) = self.native_dashboard_selection.widget_edit.pending.as_mut() {
                    d.invalid = true;
                }
                return;
            }
            if outcome.is_err() {
                self.native_dashboard_selection.widget_edit.feedback =
                    Some((draft.target.board.clone(), "dashboard.pendingQueryStale"));
            }
        }
        let Some(draft) = self.native_dashboard_selection.widget_edit.pending.take() else {
            return;
        };
        self.desktop
            .release_native_dashboard_pending_query(draft.lease);
        if active {
            tx.return_focus(
                pending_key(draft.target.widget.as_deref()),
                draft.opener_ring || tx.by_keys() || tx.focus_visible(),
            );
        }
    }
}

fn pending_can_save(draft: &PendingDraft) -> bool {
    valid_title(&draft.title.text)
        && !draft.sql.text.trim().is_empty()
        && draft.sql.text.len() <= 4096
        && draft.title.preedit().is_none()
        && draft.sql.preedit().is_none()
        && !draft.invalid
}

pub(super) fn pending_button(board: &str, widget: Option<&str>, k: &Kit) -> El {
    let key = pending_key(widget);
    let label = t(if widget.is_some() {
        "dashboard.editPendingQuery"
    } else {
        "dashboard.addPendingQuery"
    });
    let target = PendingTarget {
        board: board.into(),
        widget: widget.map(str::to_owned),
    };
    let activate = move |s: &mut AppState, tx: &mut Tx| s.open_pending_query(target.clone(), tx);
    let button = Button::new(label)
        .variant(ButtonVariant::Ghost)
        .on_press_tx(activate.clone())
        .build(k)
        .key(key.clone());
    focused_enter(button, key, activate)
}

fn pending_overlay(
    state: &AppState,
    board: &str,
    draft: &PendingDraft,
    dark: bool,
    k: &Kit,
) -> Option<El> {
    if board != draft.target.board {
        return None;
    }
    let serial = state.native_dashboard_selection.widget_edit.serial;
    let cancel = move |s: &mut AppState, tx: &mut Tx| s.finish_pending_query(serial, false, tx);
    let save = move |s: &mut AppState, tx: &mut Tx| s.finish_pending_query(serial, true, tx);
    let title = TextField::new(PENDING_TITLE, &draft.title)
        .label(t("dashboard.nativeWidgetTitleField"))
        .on_edit(|s: &mut AppState| {
            let d = s
                .native_dashboard_selection
                .widget_edit
                .pending
                .as_mut()
                .expect("pending title mounted");
            d.invalid = false;
            &mut d.title
        })
        .build(dark)
        .w_full();
    let sql = TextArea::new(&draft.sql)
        .placeholder("SELECT ...")
        .rows(6)
        .on_edit(|s: &mut AppState| {
            let d = s
                .native_dashboard_selection
                .widget_edit
                .pending
                .as_mut()
                .expect("pending SQL mounted");
            d.invalid = false;
            &mut d.sql
        })
        .build(k)
        .key(PENDING_SQL)
        .w_full()
        .h(154.0);
    let enabled = pending_can_save(draft);
    let save_button = Button::new(t("common.save"))
        .disabled(!enabled)
        .on_press_tx(save)
        .build(k)
        .key(PENDING_SAVE);
    let save_button = if enabled {
        focused_enter(save_button, PENDING_SAVE.into(), save)
    } else {
        save_button
    };
    let cancel_button = focused_enter(
        Button::new(t("common.cancel"))
            .variant(ButtonVariant::Ghost)
            .on_press_tx(cancel)
            .build(k)
            .key(PENDING_CANCEL),
        PENDING_CANCEL.into(),
        cancel,
    );
    let label = t(if draft.target.widget.is_some() {
        "dashboard.editPendingQuery"
    } else {
        "dashboard.addPendingQuery"
    });
    let close_key = "dashboard-pending-query-close";
    let close = rune_kit::IconButton::new(&crate::icons::ICON_X)
        .variant(rune_kit::IconButtonVariant::Ghost)
        .control_size(rune_kit::ControlSize::Large)
        .label(t("common.close"))
        .on_press_tx(cancel)
        .build(k)
        .key(close_key);
    let header = row()
        .key("dashboard-pending-query-header")
        .w_full()
        .shrink()
        .px(16.0)
        .py(12.0)
        .gap(8.0)
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
        .child(
            text(label)
                .grow(1.0)
                .min_w(0.0)
                .truncate()
                .font(k.ty.body)
                .color(k.c.text_base),
        )
        .child(focused_enter(close, close_key.to_owned(), cancel));
    let body = col()
        .key("dashboard-pending-query-body")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .min_w(0.0)
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        })
        .child(
            col()
                .w_full()
                .min_w(0.0)
                .shrink()
                .padding(16.0)
                .gap(10.0)
                .child(
                    text(t("dashboard.pendingQueryScope"))
                        .color(k.c.text_muted)
                        .wrap(),
                )
                .child(title)
                .child(
                    text(t("dashboard.pendingQuerySql"))
                        .font(k.ty.text_xsmall)
                        .color(k.c.text_base),
                )
                .child(sql)
                .children(draft.invalid.then(|| {
                    text(t("dashboard.pendingQueryInvalid"))
                        .role("status")
                        .color(k.c.danger.fg)
                        .wrap()
                })),
        );
    let footer = row()
        .key("dashboard-pending-query-footer")
        .w_full()
        .shrink()
        .px(16.0)
        .py(12.0)
        .gap(8.0)
        .justify_end()
        .center_y()
        .border_sides([1.0, 0.0, 0.0, 0.0], k.c.border_base)
        .child(cancel_button)
        .child(save_button);
    let pane = col()
        .key("dashboard-pending-query-panel")
        .role("dialog")
        .label(label)
        .modal_tx(false, cancel)
        .w_full()
        .max_w(448.0)
        .h_full()
        .min_h(0.0)
        .min_w(0.0)
        .fill(k.c.bg_base)
        .border_sides([0.0, 0.0, 0.0, 1.0], k.c.border_base)
        .child(header)
        .child(body)
        .child(footer);
    Some(
        row()
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .justify_end()
            .child(
                el().absolute(0.0, 0.0)
                    .w_full()
                    .h_full()
                    .a11y_hidden()
                    .fill(Color::BLACK.alpha(0.4)),
            )
            .child(k.elevate(pane, &k.elevation.overlay)),
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    use datazen_ui_api::native_dashboard_widget_edit::MAX_TITLE_BYTES;

    #[test]
    fn title_draft_rejects_blank_controls_and_over_limit_bytes() {
        assert!(valid_title("  订单  "));
        assert!(!valid_title(" \t"));
        assert!(!valid_title("row\nnew"));
        assert!(valid_title(&"x".repeat(MAX_TITLE_BYTES)));
        assert!(!valid_title(&"é".repeat(MAX_TITLE_BYTES)));
    }

    #[test]
    fn captured_workflow_title_reuses_the_shared_drawer_without_legacy_sources() {
        assert!(uses_shared_title_drawer(&Source::WorkflowTable {
            run_id: "captured-run".into()
        }));
        assert!(!uses_shared_title_drawer(&Source::LegacyReport));
        assert!(!uses_shared_title_drawer(&Source::Projection {
            ticket: datazen_ui_api::native_dashboard_workflow_widget::Ticket([0; 32]),
        }));
    }

    #[test]
    fn same_name_never_owns_another_widget_or_old_workflow_capture() {
        let target = Target {
            board_id: "board".into(),
            widget_id: "widget".into(),
            workflow_id: "workflow".into(),
            source: Source::WorkflowTable {
                run_id: "old".into(),
            },
        };
        let mut widget = NativeDashboardWidgetIdentity {
            id: "widget".into(),
            title: "duplicate".into(),
            workflow_id: "workflow".into(),
            source: NativeDashboardWidgetSource::SavedWorkflowTable,
            captured_run_id: Some("old".into()),
            layout: Default::default(),
        };
        assert!(matches_target(&widget, &target));
        widget.captured_run_id = Some("new".into());
        assert!(!matches_target(&widget, &target));
        widget.captured_run_id = Some("old".into());
        widget.id = "neighbor".into();
        assert!(!matches_target(&widget, &target));
    }
}
