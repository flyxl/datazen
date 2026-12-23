//! Explicit, opt-in run controls for one qualified saved Workflow table.
use datazen_ui_api::{
    native_dashboard_workflow_widget::{
        Operation, Outcome, ProjectionDisplay, ProjectionPresentation as ProjectionPreference,
        ProjectionPresentationRevision, ProjectionPresentationSnapshot, ProjectionTable,
        RunSummary, Target, Ticket,
    },
    NativeDashboardWidgetIdentity, NativeDashboardWidgetSource,
};
use rune::{col, el, row, text, Color, El, ScrollSpec, Tx};
use rune_kit::{Button, ButtonVariant, Kit};

use super::native_projection_axes::{AxisEdit, AxisPicker, AxisPopup, AxisView};
use crate::{i18n::t, state_def::AppState, types::Section, ui::dialog::focused_enter};

#[derive(Default)]
pub(super) struct WorkflowWidget {
    pending: bool,
    state: Option<View>,
}

struct View {
    target: Target,
    scope: Ticket,
    qualified: bool,
    failed: bool,
    output: Option<CurrentProjection>,
    history: Option<Vec<RunSummary>>,
    detail: Option<ProjectionTable>,
    history_chart: bool,
    drawer_open: bool,
    drawer_ring: bool,
    selected_run: Option<String>,
    expansion: Option<Expansion>,
    chart: bool,
    pending_report: bool,
    preferences: Option<ProjectionPresentationSnapshot>,
    preference_failed: bool,
    axis_picker: Option<AxisPicker>,
}

struct CurrentProjection {
    execution: String,
    table: ProjectionTable,
}

struct Expansion {
    execution: String,
    opener_ring: bool,
}

const EXPAND_CLOSE: &str = "dashboard-workflow-projection-expand-close";
const CLOSE: &str = "dashboard-workflow-projection-history-close";

fn widget_key(widget: &str, suffix: &str) -> String {
    format!("dashboard-workflow-projection-{widget}-{suffix}")
}

impl WorkflowWidget {
    pub(super) fn presentation_is_open(&self) -> bool {
        self.state
            .as_ref()
            .is_some_and(|view| view.drawer_open || view.expansion.is_some())
    }

    pub(super) fn close_presentations(&mut self) {
        if let Some(view) = self.state.as_mut() {
            view.close_drawer();
            view.expansion = None;
            view.axis_picker = None;
        }
    }
}

impl View {
    fn effective_preferences(&self, table: &ProjectionTable) -> ProjectionPreference {
        self.preferences
            .as_ref()
            .and_then(|p| p.choices.clone())
            .unwrap_or_else(|| super::native_projection_series::defaults(table))
    }

    fn update_preferences(&mut self, value: Option<ProjectionPresentationSnapshot>) {
        self.chart = value
            .as_ref()
            .and_then(|p| p.choices.as_ref())
            .is_some_and(|p| p.display == ProjectionDisplay::Chart);
        self.preferences = value;
    }

    fn close_drawer(&mut self) {
        self.drawer_open = false;
        self.history = None;
        self.detail = None;
        self.selected_run = None;
        self.history_chart = false;
    }

    fn revoke(&mut self, static_scope_still_matches: bool, tx: &mut Tx) {
        if (self.drawer_open || self.expansion.is_some()) && static_scope_still_matches {
            // Physical invalidation leaves Check as the safe successor,
            // never restore focus to a stale History action.
            tx.return_focus(
                widget_key(&self.target.widget, "check"),
                self.expansion
                    .as_ref()
                    .map_or(self.drawer_ring, |opened| opened.opener_ring)
                    || tx.by_keys()
                    || tx.focus_visible(),
            );
        }
        self.qualified = false;
        self.failed = true;
        self.output = None;
        self.preferences = None;
        self.preference_failed = false;
        self.axis_picker = None;
        self.chart = false;
        self.close_drawer();
        self.expansion = None;
    }
}

impl AppState {
    fn begin_native_workflow_widget(&mut self, target: &Target, operation: Operation, tx: &mut Tx) {
        if self.active != Section::Dashboards
            || self.dashboard_report_open
            || !self.native_dashboard_selection.admits_workflow_widget()
        {
            return;
        }
        let Ok(boards) = self.desktop.list_native_dashboard_boards() else {
            return;
        };
        let selected = self
            .native_dashboard_selection
            .board
            .as_deref()
            .or_else(|| boards.first().map(|b| b.id.as_str()));
        if selected != Some(target.board.as_str()) {
            return;
        }
        let Some(scope) = self.desktop.native_dashboard_workflow_widget_scope(target) else {
            return;
        };
        let feature = &mut self.native_dashboard_selection.workflow_widget;
        if feature.pending {
            return;
        }
        if feature
            .state
            .as_ref()
            .is_none_or(|view| view.target != *target || view.scope != scope)
        {
            feature.state = Some(View {
                target: target.clone(),
                scope,
                qualified: false,
                failed: false,
                output: None,
                history: None,
                detail: None,
                history_chart: false,
                drawer_open: false,
                drawer_ring: false,
                selected_run: None,
                expansion: None,
                chart: false,
                pending_report: false,
                preferences: None,
                preference_failed: false,
                axis_picker: None,
            });
        }
        let Some(view) = feature.state.as_mut() else {
            return;
        };
        if view.expansion.is_some() {
            return;
        }
        match &operation {
            Operation::Detail(_, id)
                if view.drawer_open
                    && view
                        .history
                        .as_ref()
                        .is_some_and(|list| list.iter().any(|run| &run.execution == id)) => {}
            Operation::Detail(..) => return,
            _ if view.drawer_open => return,
            _ => {}
        }
        feature.pending = self
            .desktop
            .begin_native_dashboard_workflow_widget(target, operation.clone());
        view.failed = !feature.pending;
        if feature.pending {
            match operation {
                Operation::History(_) => {
                    view.drawer_open = true;
                    view.drawer_ring = tx.by_keys() || tx.focus_visible();
                    tx.focus(CLOSE, view.drawer_ring);
                }
                Operation::Detail(_, id) => {
                    view.selected_run = Some(id);
                    view.detail = None;
                }
                _ => {}
            }
        }
    }

    fn open_native_workflow_widget_expansion(
        &mut self,
        target: &Target,
        ticket: Ticket,
        execution: &str,
        tx: &mut Tx,
    ) {
        if self.active != Section::Dashboards
            || self.dashboard_report_open
            || !self.native_dashboard_selection.admits_workflow_widget()
        {
            return;
        }
        let Ok(boards) = self.desktop.list_native_dashboard_boards() else {
            return;
        };
        let selected = self
            .native_dashboard_selection
            .board
            .as_deref()
            .or_else(|| boards.first().map(|board| board.id.as_str()));
        if selected != Some(target.board.as_str())
            || self.desktop.native_dashboard_workflow_widget_scope(target) != Some(ticket)
            || !self
                .desktop
                .native_dashboard_workflow_widget_qualified(ticket)
        {
            return;
        }
        let projection = &mut self.native_dashboard_selection.workflow_widget;
        if projection.pending {
            return;
        }
        let Some(view) = projection.state.as_mut().filter(|view| {
            view.target == *target
                && view.scope == ticket
                && view.qualified
                && !view.drawer_open
                && view.expansion.is_none()
                && view
                    .output
                    .as_ref()
                    .is_some_and(|out| out.execution == execution)
        }) else {
            return;
        };
        let opener_ring = tx.by_keys() || tx.focus_visible();
        view.expansion = Some(Expansion {
            execution: execution.to_owned(),
            opener_ring,
        });
        view.axis_picker = None;
        tx.focus(EXPAND_CLOSE, opener_ring);
    }

    fn close_native_workflow_widget_expansion(&mut self, tx: &mut Tx) {
        let Some(view) = self
            .native_dashboard_selection
            .workflow_widget
            .state
            .as_mut()
        else {
            return;
        };
        view.axis_picker = None;
        let Some(expanded) = view.expansion.take() else {
            return;
        };
        let same_output = view
            .output
            .as_ref()
            .is_some_and(|out| out.execution == expanded.execution);
        if same_output
            && self
                .desktop
                .native_dashboard_workflow_widget_scope(&view.target)
                == Some(view.scope)
            && self
                .desktop
                .native_dashboard_workflow_widget_qualified(view.scope)
        {
            tx.return_focus(
                widget_key(&view.target.widget, "expand"),
                expanded.opener_ring || tx.by_keys() || tx.focus_visible(),
            );
        }
    }

    fn escape_projection_expansion(&mut self, tx: &mut Tx) {
        if let Some(view) = self
            .native_dashboard_selection
            .workflow_widget
            .state
            .as_mut()
        {
            if let Some(which) = view.axis_picker.take() {
                let suffix = match which {
                    AxisPicker::X => "axis-x".into(),
                    AxisPicker::Y(i) => format!("axis-y-{i}"),
                };
                tx.return_focus(widget_key(&view.target.widget, &suffix), true);
                return;
            }
        }
        self.close_native_workflow_widget_expansion(tx);
    }

    fn apply_projection_preference(
        &mut self,
        target: &Target,
        scope: Ticket,
        expected: &ProjectionPresentationRevision,
        expansion: Option<&str>,
        mode: Option<ProjectionDisplay>,
        axis: Option<AxisEdit>,
        tx: &mut Tx,
        focus: Option<&str>,
    ) {
        if self.active != Section::Dashboards
            || self.dashboard_report_open
            || !self.native_dashboard_selection.admits_workflow_widget()
            || self.desktop.native_dashboard_workflow_widget_scope(target) != Some(scope)
            || !self
                .desktop
                .native_dashboard_workflow_widget_qualified(scope)
        {
            return;
        }
        let feature = &mut self.native_dashboard_selection.workflow_widget;
        if feature.pending {
            return;
        }
        let Some(view) = feature.state.as_mut().filter(|v| {
            v.target == *target
                && v.scope == scope
                && v.pending_report
                && v.qualified
                && !v.drawer_open
                && v.expansion.as_ref().map(|e| e.execution.as_str()) == expansion
        }) else {
            return;
        };
        let Some(current) = view.output.as_ref() else {
            return;
        };
        if expansion.is_some_and(|execution| execution != current.execution.as_str()) {
            return;
        }
        if !view
            .preferences
            .as_ref()
            .is_some_and(|p| &p.revision == expected)
        {
            return;
        }
        let mut next = view.effective_preferences(&current.table);
        let fields = super::native_projection_series::fields(&current.table);
        if let Some(mode) = mode {
            if next.display == mode {
                if let Some(control) = focus {
                    tx.focus(control.to_owned(), tx.by_keys() || tx.focus_visible());
                }
                return;
            }
            next.display = mode;
        }
        let mut axis_focus = None;
        match axis {
            Some(AxisEdit::X(field)) if field.as_ref().is_none_or(|name| fields.contains(name)) => {
                next.x_axis = field;
                axis_focus = Some("axis-x".into());
            }
            Some(AxisEdit::ReplaceY {
                row,
                expected,
                field,
            }) if fields.contains(&field)
                && !next.y_axes.contains(&field)
                && next.y_axes.get(row) == Some(&expected) =>
            {
                next.y_axes[row] = field;
                axis_focus = Some(format!("axis-y-{row}"));
            }
            Some(AxisEdit::AddY(field))
                if fields.contains(&field) && !next.y_axes.contains(&field) =>
            {
                axis_focus = Some(format!("axis-y-{}", next.y_axes.len()));
                next.y_axes.push(field);
            }
            Some(AxisEdit::RemoveY { row, expected })
                if next.y_axes.len() > 1 && next.y_axes.get(row) == Some(&expected) =>
            {
                next.y_axes.remove(row);
                axis_focus = Some(format!("axis-y-{}", row.min(next.y_axes.len() - 1)));
            }
            Some(_) => return,
            None => {}
        }
        view.preference_failed = false;
        match self.desktop.save_native_dashboard_projection_presentation(
            target,
            scope,
            expected.clone(),
            next,
        ) {
            Ok(saved) => {
                view.axis_picker = None;
                view.update_preferences(Some(saved));
                if let Some(suffix) = axis_focus {
                    tx.focus(widget_key(&target.widget, &suffix), true);
                }
                if let Some(control) = focus {
                    tx.focus(control.to_owned(), tx.by_keys() || tx.focus_visible());
                }
            }
            Err(_) => {
                view.axis_picker = None;
                view.preference_failed = true;
                if let Some(actual) = self
                    .desktop
                    .read_native_dashboard_projection_presentation(target, scope)
                {
                    view.update_preferences(Some(actual));
                }
            }
        }
    }

    fn close_native_workflow_widget_drawer(&mut self, tx: &mut Tx) {
        let Some(view) = self
            .native_dashboard_selection
            .workflow_widget
            .state
            .as_mut()
            .filter(|view| view.drawer_open)
        else {
            return;
        };
        let valid = self
            .desktop
            .native_dashboard_workflow_widget_scope(&view.target)
            == Some(view.scope)
            && self
                .desktop
                .native_dashboard_workflow_widget_qualified(view.scope);
        view.close_drawer();
        if valid {
            tx.return_focus(
                widget_key(&view.target.widget, "history"),
                view.drawer_ring || tx.by_keys() || tx.focus_visible(),
            );
        }
    }

    pub(crate) fn poll_native_workflow_widget(&mut self, tx: &mut rune::Tx) -> bool {
        let feature = &mut self.native_dashboard_selection.workflow_widget;
        if !feature.pending {
            if self.active != Section::Dashboards {
                return false;
            }
            let Some(view) = feature.state.as_mut().filter(|view| view.qualified) else {
                return false;
            };
            let scope_matches = self
                .desktop
                .native_dashboard_workflow_widget_scope(&view.target)
                == Some(view.scope);
            if !scope_matches
                || !self
                    .desktop
                    .native_dashboard_workflow_widget_qualified(view.scope)
            {
                view.revoke(scope_matches, tx);
                return true;
            }
            tx.wake_after(std::time::Duration::from_millis(250));
            return false;
        }
        let Some((target, operation, outcome)) =
            self.desktop.poll_native_dashboard_workflow_widget()
        else {
            tx.wake_after(std::time::Duration::from_millis(40));
            return false;
        };
        feature.pending = false;
        let Some(view) = feature
            .state
            .as_mut()
            .filter(|state| state.target == target)
        else {
            return true;
        };
        let scope_matches =
            self.desktop.native_dashboard_workflow_widget_scope(&target) == Some(view.scope);
        if !scope_matches
            || !self
                .desktop
                .native_dashboard_workflow_widget_qualified(view.scope)
        {
            view.revoke(scope_matches && self.active == Section::Dashboards, tx);
            return true;
        }
        tx.wake_after(std::time::Duration::from_millis(250));
        let auto_select = match outcome {
            Outcome::QualifiedPending { ticket, latest } if ticket == view.scope => {
                view.qualified = true;
                view.pending_report = true;
                view.preference_failed = false;
                view.update_preferences(
                    self.desktop
                        .read_native_dashboard_projection_presentation(&target, ticket),
                );
                view.output =
                    latest.map(|(execution, table)| CurrentProjection { execution, table });
                None
            }
            Outcome::Qualified(ticket) if ticket == view.scope => {
                view.qualified = true;
                None
            }
            Outcome::Completed { execution, table } => {
                view.output = Some(CurrentProjection { execution, table });
                view.close_drawer();
                view.expansion = None;
                None
            }
            Outcome::History(rows) if view.drawer_open => {
                let first = rows.first().map(|r| r.execution.clone());
                view.history = Some(rows);
                view.detail = None;
                first.map(|id| (view.scope, id))
            }
            Outcome::Detail { execution, table }
                if view.drawer_open && view.selected_run.as_deref() == Some(execution.as_str()) =>
            {
                view.detail = Some(table);
                None
            }
            Outcome::Unavailable
                if !matches!(operation, Operation::History(_) | Operation::Detail(..))
                    || view.drawer_open =>
            {
                view.failed = true;
                if view.pending_report && matches!(operation, Operation::Run(_)) {
                    // A failed pending-Query Run cannot label an older success
                    // as the current terminal. History remains separately scoped.
                    view.output = None;
                }
                None
            }
            _ => None,
        };
        if let Some((scope, execution)) = auto_select {
            // Restore the newest saved detail only; this is a scoped read
            // and can never enter the Run FIFO.
            self.begin_native_workflow_widget(&target, Operation::Detail(scope, execution), tx);
        }
        true
    }
}

fn control(target: &Target, operation: Operation, label: &str, key: String, k: &Kit) -> El {
    let target = target.clone();
    let press = move |state: &mut AppState, tx: &mut rune::Tx| {
        state.begin_native_workflow_widget(&target, operation.clone(), tx);
        tx.wake_after(std::time::Duration::from_millis(40));
    };
    let button = Button::new(label)
        .variant(ButtonVariant::Ghost)
        .on_press_tx(press.clone())
        .build(k)
        .key(key.clone());
    focused_enter(button, key, press)
}

pub(super) fn has_current_output(state: &AppState, target: &Target) -> bool {
    let view = state
        .native_dashboard_selection
        .workflow_widget
        .state
        .as_ref();
    view.is_some_and(|view| {
        view.target == *target
            && view.output.is_some()
            && state.desktop.native_dashboard_workflow_widget_scope(target) == Some(view.scope)
            && state
                .desktop
                .native_dashboard_workflow_widget_qualified(view.scope)
    })
}

struct ProjectionPresentation {
    controls: Vec<El>,
    contents: Vec<El>,
    fills_output: bool,
}

pub(super) fn visible(
    state: &AppState,
    target: &Target,
    pending: bool,
    dark: bool,
    k: &Kit,
) -> Option<El> {
    let view = presentation(state, target, pending, dark, k)?;
    let panel = col()
        .key(widget_key(&target.widget, "panel"))
        .w_full()
        .gap(4.0)
        .child(row().gap(4.0).children(view.controls))
        .children(view.contents);
    Some(if view.fills_output {
        panel.grow(1.0).min_h(0.0)
    } else {
        panel
    })
}

/// Pending SQL reports put their already-qualified actions in the card's
/// header. Same buttons, scoped callbacks and focus keys; no live reads here.
pub(super) fn pending_chrome(
    state: &AppState,
    target: &Target,
    dark: bool,
    k: &Kit,
) -> Option<(Vec<El>, El)> {
    let view = presentation(state, target, true, dark, k)?;
    let body = col()
        .key(widget_key(&target.widget, "panel"))
        .w_full()
        .min_w(0.0)
        .min_h(0.0)
        .gap(4.0)
        .children(view.contents);
    Some((
        view.controls,
        if view.fills_output {
            body.grow(1.0)
        } else {
            body
        },
    ))
}

fn presentation(
    state: &AppState,
    target: &Target,
    pending: bool,
    dark: bool,
    k: &Kit,
) -> Option<ProjectionPresentation> {
    if !state.native_dashboard_selection.admits_workflow_widget() {
        return None;
    }
    let scope = state
        .desktop
        .native_dashboard_workflow_widget_scope(target)?;
    let feature = &state.native_dashboard_selection.workflow_widget;
    let view = feature
        .state
        .as_ref()
        .filter(|view| view.target == *target && view.scope == scope);
    let available = view.is_some_and(|view| view.qualified)
        && state
            .desktop
            .native_dashboard_workflow_widget_qualified(scope);
    let key = |suffix: &str| widget_key(&target.widget, suffix);
    let mut result = ProjectionPresentation {
        controls: Vec::new(),
        contents: Vec::new(),
        fills_output: false,
    };
    if feature.pending && !view.is_some_and(|view| view.drawer_open) {
        result.controls.push(
            text(t("dashboard.workflowProjectionPending"))
                .role("status")
                .color(k.c.text_muted),
        );
    } else if available {
        result.controls.push(control(
            target,
            Operation::Run(scope),
            t("dashboard.workflowProjectionRun"),
            key("run"),
            k,
        ));
        result.controls.push(control(
            target,
            Operation::History(scope),
            t("dashboard.history"),
            key("history"),
            k,
        ));
        if let Some(current) = view.and_then(|view| view.output.as_ref()) {
            let target = target.clone();
            let execution = current.execution.clone();
            let expand_key = key("expand");
            let invoke = move |state: &mut AppState, tx: &mut rune::Tx| {
                state.open_native_workflow_widget_expansion(&target, scope, &execution, tx);
            };
            let expand = Button::new(t("dashboard.expand"))
                .variant(ButtonVariant::Ghost)
                .on_press_tx(invoke.clone())
                .build(k)
                .key(expand_key.clone());
            result
                .controls
                .push(focused_enter(expand, expand_key, invoke));
        }
    } else {
        result.controls.push(control(
            target,
            Operation::Check,
            t("dashboard.workflowProjectionCheck"),
            key("check"),
            k,
        ));
    }
    if let Some(view) = view {
        if view.failed || (view.qualified && !available) {
            result.contents.push(
                text(t("dashboard.workflowProjectionUnavailable"))
                    .role("status")
                    .color(k.c.danger.fg),
            );
        }
        if view.preference_failed {
            result.contents.push(
                text(t("dashboard.projectionPresentationSaveFailed"))
                    .role("status")
                    .color(k.c.danger.fg),
            );
        }
        if !available {
            return Some(result);
        }
        if let Some(current) = view.output.as_ref() {
            result.fills_output = true;
            if let Some(preferences) = view.preferences.as_ref().filter(|_| pending) {
                result.controls.insert(
                    0,
                    projection_views(target, scope, &preferences.revision, view.chart, k),
                );
            }
            result.contents.push(if pending && view.chart {
                projection_chart(
                    &current.table,
                    key("chart-output"),
                    Some(&view.effective_preferences(&current.table)),
                    dark,
                    k,
                )
            } else {
                output(
                    &current.table,
                    key("current"),
                    (!pending).then(|| t("dashboard.workflowProjectionOutput")),
                    k,
                )
            });
        } else if pending && !view.failed {
            result.contents.push(
                text(t("dashboard.pendingQueryNotRun"))
                    .key(key("not-run"))
                    .role("status")
                    .color(k.c.text_muted),
            );
        }
    }
    Some(result)
}

pub(super) fn overlay(
    state: &AppState,
    board: &str,
    widgets: &[NativeDashboardWidgetIdentity],
    dark: bool,
    k: &Kit,
    body_overlays: &mut Vec<El>,
) -> Option<El> {
    use super::run_history_drawer::{DRAWER_MAX_W, LIST_W, SCRIM_ALPHA};
    let feature = &state.native_dashboard_selection.workflow_widget;
    let view = feature
        .state
        .as_ref()
        .filter(|view| view.qualified && (view.drawer_open || view.expansion.is_some()))?;
    if !state.native_dashboard_selection.admits_workflow_widget() || state.dashboard_report_open {
        return None;
    }
    if view.target.board != board
        || state
            .desktop
            .native_dashboard_workflow_widget_scope(&view.target)
            != Some(view.scope)
        || !state
            .desktop
            .native_dashboard_workflow_widget_qualified(view.scope)
    {
        return None;
    }
    let mut candidates = widgets.iter().filter(|widget| {
        widget.id == view.target.widget
            && widget.workflow_id == view.target.workflow
            && matches!(
                widget.source,
                NativeDashboardWidgetSource::SavedWorkflowTable
                    | NativeDashboardWidgetSource::PendingQueryReport
            )
    });
    let widget = candidates.next()?;
    if candidates.next().is_some() {
        return None;
    }
    let key = |suffix: &str| widget_key(&widget.id, suffix);
    if let Some(expanded) = view.expansion.as_ref() {
        let current = view
            .output
            .as_ref()
            .filter(|out| out.execution == expanded.execution)?;
        let pending = widget.source == NativeDashboardWidgetSource::PendingQueryReport;
        body_overlays.push(expanded_table(
            widget,
            &current.table,
            view,
            pending,
            dark,
            k,
        ));
        return None;
    }
    let close = |state: &mut AppState, tx: &mut Tx| state.close_native_workflow_widget_drawer(tx);
    let button = Button::new(t("common.close"))
        .variant(ButtonVariant::Ghost)
        .on_press_tx(close)
        .build(k)
        .key(CLOSE);
    let header = row()
        .w_full()
        .shrink()
        .gap(8.0)
        .px(16.0)
        .py(8.0)
        .center_y()
        .border(1.0, k.c.border_base)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .child(
                    text(t("dashboard.runHistory"))
                        .font(k.ty.body)
                        .color(k.c.text_base),
                )
                .child(
                    text(widget.title.clone())
                        .font(k.ty.text_xsmall)
                        .color(k.c.text_muted)
                        .truncate(),
                ),
        )
        .child(focused_enter(button, CLOSE.to_owned(), close));
    let mut list = col()
        .key(key("history-list"))
        .w(LIST_W)
        .min_h(0.0)
        .border_sides([0.0, 1.0, 0.0, 0.0], k.c.border_base)
        .scroll(ScrollSpec {
            stick_bottom: false,
        });
    if let Some(history) = view.history.as_ref() {
        if history.is_empty() {
            list = list.child(
                text(t("dashboard.workflowProjectionHistoryEmpty"))
                    .role("status")
                    .color(k.c.text_muted),
            );
        }
        for item in history {
            let stamp = chrono::DateTime::from_timestamp_millis(item.completed_at_ms as i64)
                .map(|date| date.format("%Y-%m-%d %H:%M:%S%.3f UTC").to_string())
                .unwrap_or_else(|| item.execution.clone());
            let label = format!("{stamp} · {}", item.row_count);
            let entry_key = key(&format!("event-{}", item.execution));
            let entry = if feature.pending {
                text(label).color(k.c.text_base)
            } else {
                control(
                    &view.target,
                    Operation::Detail(view.scope, item.execution.clone()),
                    &label,
                    entry_key,
                    k,
                )
            };
            if view.selected_run.as_deref() == Some(item.execution.as_str()) {
                list = list.child(col().w_full().fill(k.c.hover).child(entry));
            } else {
                list = list.child(entry);
            }
        }
    }
    let mut detail = col().w_full().min_w(0.0).min_h(0.0).grow(1.0);
    if feature.pending {
        detail = detail.child(
            text(t("dashboard.workflowProjectionPending"))
                .role("status")
                .color(k.c.text_muted),
        );
    }
    if view.failed {
        detail = detail.child(
            text(t("dashboard.workflowProjectionUnavailable"))
                .role("status")
                .color(k.c.danger.fg),
        );
    }
    if let Some(table) = view.detail.as_ref() {
        // Presentation belongs only to this loaded archival record. It
        // neither mutates the live widget preference nor uses its result.
        if view.pending_report && !view.failed && !feature.pending {
            if let Some(execution) = view.selected_run.as_ref() {
                detail = detail.child(history_views(
                    &view.target,
                    view.scope,
                    execution,
                    view.history_chart,
                    k,
                ));
            }
        }
        if view.pending_report && view.history_chart {
            let prefs = super::native_projection_series::defaults(table);
            detail = detail.child(projection_chart(
                table,
                key("archive-chart"),
                Some(&prefs),
                dark,
                k,
            ));
        } else {
            detail = detail.child(output(
                table,
                key("archive"),
                Some(t("dashboard.workflowProjectionHistoryOutput")),
                k,
            ));
        }
    }
    let aside = col()
        .key(key("history-drawer"))
        .role("dialog")
        .label(t("dashboard.runHistory"))
        .w_full()
        .h_full()
        .max_w(DRAWER_MAX_W)
        .min_h(0.0)
        .fill(k.c.bg_base)
        .modal_tx(false, close)
        .child(header)
        .child(
            row()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .child(list)
                .child(detail),
        );
    Some(
        row()
            .key(key("history-overlay"))
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .justify_end()
            .child(
                el().absolute(0.0, 0.0)
                    .w_full()
                    .h_full()
                    .a11y_hidden()
                    .fill(Color::BLACK.alpha(SCRIM_ALPHA)),
            )
            .child(k.elevate(aside, &k.elevation.overlay)),
    )
}

fn history_views(target: &Target, scope: Ticket, execution: &str, chart: bool, k: &Kit) -> El {
    row()
        .gap(4.0)
        .shrink()
        .children([true, false].into_iter().map(|mode| {
            let target = target.clone();
            let execution = execution.to_owned();
            let key = widget_key(
                &target.widget,
                if mode {
                    "history-show-chart"
                } else {
                    "history-show-table"
                },
            );
            let restore = key.clone();
            let press = move |state: &mut AppState, tx: &mut Tx| {
                if state.active != Section::Dashboards
                    || state.dashboard_report_open
                    || !state.native_dashboard_selection.admits_workflow_widget()
                    || state
                        .desktop
                        .native_dashboard_workflow_widget_scope(&target)
                        != Some(scope)
                    || !state
                        .desktop
                        .native_dashboard_workflow_widget_qualified(scope)
                {
                    return;
                }
                let feature = &mut state.native_dashboard_selection.workflow_widget;
                if feature.pending {
                    return;
                }
                let Some(view) = feature.state.as_mut().filter(|v| {
                    v.target == target
                        && v.scope == scope
                        && v.qualified
                        && v.pending_report
                        && v.drawer_open
                        && v.expansion.is_none()
                        && !v.failed
                        && v.detail.is_some()
                        && v.selected_run.as_deref() == Some(execution.as_str())
                }) else {
                    return;
                };
                view.history_chart = mode;
                tx.focus(restore.clone(), tx.by_keys() || tx.focus_visible());
            };
            let button = Button::new(t(if mode {
                "dashboard.viewChart"
            } else {
                "dashboard.viewTable"
            }))
            .variant(if mode == chart {
                ButtonVariant::Contrast
            } else {
                ButtonVariant::Ghost
            })
            .on_press_tx(press.clone())
            .build(k)
            .key(key.clone());
            focused_enter(button, key, press)
        }))
}

fn expanded_table(
    widget: &NativeDashboardWidgetIdentity,
    table: &ProjectionTable,
    view: &View,
    pending: bool,
    dark: bool,
    k: &Kit,
) -> El {
    let close =
        |state: &mut AppState, tx: &mut Tx| state.close_native_workflow_widget_expansion(tx);
    let button = Button::new(t("dashboard.collapse"))
        .variant(ButtonVariant::Ghost)
        .on_press_tx(close)
        .build(k)
        .key(EXPAND_CLOSE);
    let title = row()
        .w_full()
        .shrink()
        .gap(8.0)
        .px(16.0)
        .py(8.0)
        .center_y()
        .border(1.0, k.c.border_base)
        .child(
            text(widget.title.clone())
                .font(k.ty.body)
                .color(k.c.text_base)
                .grow(1.0)
                .min_w(0.0)
                .truncate(),
        )
        .child(focused_enter(button, EXPAND_CLOSE.to_owned(), close));
    let preferences = view.effective_preferences(table);
    let mut layers = Vec::new();
    let axis = if let Some(snapshot) = view.preferences.as_ref().filter(|_| pending && view.chart) {
        let fields = super::native_projection_series::fields(table);
        let scope = view.scope;
        let target = view.target.clone();
        let edit_target = target.clone();
        let execution = view
            .expansion
            .as_ref()
            .map(|e| e.execution.clone())
            .unwrap_or_default();
        let edit_execution = execution.clone();
        let shown_revision = snapshot.revision.clone();
        let edit_revision = shown_revision.clone();
        let prefix = widget_key(&widget.id, "");
        super::native_projection_axes::editor(
            AxisView {
                key_prefix: prefix.trim_end_matches('-'),
                fields: &fields,
                x_axis: preferences.x_axis.as_deref(),
                y_axes: &preferences.y_axes,
                open: view.axis_picker,
                busy: false,
            },
            move |state: &mut AppState, popup| {
                if state.active != Section::Dashboards
                    || state.dashboard_report_open
                    || state
                        .desktop
                        .native_dashboard_workflow_widget_scope(&target)
                        != Some(scope)
                    || !state
                        .desktop
                        .native_dashboard_workflow_widget_qualified(scope)
                {
                    return;
                }
                if let Some(view) = state
                    .native_dashboard_selection
                    .workflow_widget
                    .state
                    .as_mut()
                    .filter(|v| {
                        v.target == target
                            && v.scope == scope
                            && v.preferences
                                .as_ref()
                                .is_some_and(|p| p.revision == shown_revision)
                            && v.expansion
                                .as_ref()
                                .is_some_and(|e| e.execution == execution)
                    })
                {
                    match popup {
                        AxisPopup::Open(picker) => view.axis_picker = Some(picker),
                        AxisPopup::Close(picker) if view.axis_picker == Some(picker) => {
                            view.axis_picker = None
                        }
                        _ => {}
                    }
                }
            },
            move |state: &mut AppState, tx, edit| {
                state.apply_projection_preference(
                    &edit_target,
                    scope,
                    &edit_revision,
                    Some(&edit_execution),
                    None,
                    Some(edit),
                    tx,
                    None,
                );
            },
            k,
            &mut layers,
        )
    } else {
        None
    };
    let body = if pending && view.chart {
        projection_chart(
            table,
            widget_key(&widget.id, "expanded-chart"),
            Some(&preferences),
            dark,
            k,
        )
    } else {
        output(
            table,
            widget_key(&widget.id, "expanded-result"),
            (!pending).then(|| t("dashboard.workflowProjectionOutput")),
            k,
        )
    };
    let escape = |state: &mut AppState, tx: &mut Tx| state.escape_projection_expansion(tx);
    col()
        .key(widget_key(&widget.id, "expanded"))
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .min_h(0.0)
        .min_w(0.0)
        .fill(k.c.bg_base)
        .role("dialog")
        .label(widget.title.clone())
        .modal_tx(false, escape)
        .child(title)
        .children(view.preference_failed.then(|| {
            text(t("dashboard.projectionPresentationSaveFailed"))
                .role("status")
                .color(k.c.danger.fg)
        }))
        .child(
            row()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .min_w(0.0)
                .children(axis)
                .child(body),
        )
        .children(layers)
}

fn projection_views(
    target: &Target,
    scope: Ticket,
    revision: &ProjectionPresentationRevision,
    chart: bool,
    k: &Kit,
) -> El {
    row()
        .gap(4.0)
        .shrink()
        .children([true, false].into_iter().map(|mode| {
            let target = target.clone();
            let key = widget_key(
                &target.widget,
                if mode { "show-chart" } else { "show-table" },
            );
            let restore = key.clone();
            let revision = revision.clone();
            let on_press = move |state: &mut AppState, tx: &mut Tx| {
                state.apply_projection_preference(
                    &target,
                    scope,
                    &revision,
                    None,
                    Some(if mode {
                        ProjectionDisplay::Chart
                    } else {
                        ProjectionDisplay::Table
                    }),
                    None,
                    tx,
                    Some(&restore),
                );
            };
            let button = Button::new(t(if mode {
                "dashboard.viewChart"
            } else {
                "dashboard.viewTable"
            }))
            .variant(if mode == chart {
                ButtonVariant::Contrast
            } else {
                ButtonVariant::Ghost
            })
            .on_press_tx(on_press.clone())
            .build(k)
            .key(key.clone());
            focused_enter(button, key, on_press)
        }))
}

fn projection_chart(
    table: &ProjectionTable,
    key: String,
    choice: Option<&ProjectionPreference>,
    dark: bool,
    k: &Kit,
) -> El {
    let default;
    let choice = match choice {
        Some(value) => value,
        None => {
            default = super::native_projection_series::defaults(table);
            &default
        }
    };
    super::native_projection_series::chart(table, key, choice, dark, k)
}

fn output(table: &ProjectionTable, key: String, label: Option<&str>, k: &Kit) -> El {
    if !table.series.is_empty() {
        return super::native_projection_series::output(table, key, label, k);
    }
    let viewport_key = format!("{key}-viewport");
    // A horizontal Rune scroller measures its child's intrinsic width,
    // so a percent-width table inside it collapses to its minimum. Use
    // the committed viewport width; preserve horizontal scrolling for
    // long authentic column names instead of forcing a wider drawer.
    let viewport_width = rune::memo::layout_with(&viewport_key, |rect| rect[2])
        .filter(|width| width.is_finite() && *width > 0.0)
        .unwrap_or(160.0);
    let content_width = (72.0 + table.column.len() as f32 * 8.0).max(160.0);
    let grid_width = viewport_width.max(content_width);
    let mut grid = col()
        .key("actual-projection-table")
        .role("table")
        .w(grid_width)
        .min_w(grid_width)
        .border(1.0, k.c.border_base);
    let header = row()
        .key("actual-projection-header")
        .role("row")
        .w_full()
        .h(38.0)
        .fill(k.c.layer_02)
        .border(1.0, k.c.border_base)
        .center_y()
        .sticky_top(0.0)
        .shrink()
        .child(
            text("#")
                .role("columnheader")
                .w(40.0)
                .px(8.0)
                .font(k.ty.text_xsmall)
                .color(k.c.text_muted),
        )
        .child(
            col()
                .role("columnheader")
                .grow(1.0)
                .min_w(0.0)
                .px(8.0)
                .child(
                    text(table.column.clone())
                        .key("actual-projection-column")
                        .font(k.ty.text_xsmall_medium)
                        .color(k.c.text_base)
                        .selectable(true)
                        .truncate(),
                )
                .child(text("integer").font(k.ty.text_xsmall).color(k.c.text_muted)),
        );
    grid = grid.child(header);
    for (index, value) in table.rows.iter().enumerate() {
        let stripe = if index % 2 == 0 {
            k.c.bg_base
        } else {
            k.c.layer_02
        };
        grid = grid.child(
            row()
                .key(format!("projection-row-{index}"))
                .role("row")
                .w_full()
                .h(27.0)
                .shrink()
                .center_y()
                .fill(stripe)
                .child(
                    text((index + 1).to_string())
                        .role("rowheader")
                        .w(40.0)
                        .px(8.0)
                        .font(k.ty.text_xsmall)
                        .color(k.c.text_muted),
                )
                .child(
                    text(value.to_string())
                        .key(format!("projection-value-{index}"))
                        .role("cell")
                        .grow(1.0)
                        .min_w(0.0)
                        .px(8.0)
                        .font(k.ty.text_xsmall)
                        .color(k.c.text_base)
                        .selectable(true)
                        .truncate(),
                ),
        );
    }
    if table.rows.is_empty() {
        grid = grid.child(
            text(t("dashboard.workflowProjectionOutputEmpty"))
                .role("status")
                .px(8.0)
                .color(k.c.text_muted),
        );
    }
    col()
        .key(key)
        .w_full()
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .gap(4.0)
        .children(label.map(|label| text(label).font(k.ty.text_xsmall).color(k.c.text_muted)))
        .child(
            col()
                .key(viewport_key)
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .min_w(0.0)
                .scroll_xy()
                .child(grid),
        )
}
