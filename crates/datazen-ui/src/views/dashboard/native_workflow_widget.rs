//! State transitions and ownership checks for a saved workflow tile.
mod render;
pub(super) use render::{has_current_output, overlay, pending_chrome, visible};

use super::native_projection_axes::{AxisEdit, AxisPicker};
use crate::{state_def::AppState, types::Section};
use datazen_ui_api::{
    native_dashboard_workflow_widget::{
        Operation, Outcome, ProjectionDisplay, ProjectionPresentation as ProjectionPreference,
        ProjectionPresentationRevision, ProjectionPresentationSnapshot, ProjectionTable,
        RunSummary, Target, Ticket,
    },
    DesktopAdapter,
};
use rune::Tx;

/// Recheck the exact ticket before asking the adapter to authorize the operation.
/// Polling keeps these checks separate because a changed scope revokes the view differently.
fn qualified(desktop: &dyn DesktopAdapter, target: &Target, ticket: Ticket) -> bool {
    desktop.native_dashboard_workflow_widget_scope(target) == Some(ticket)
        && desktop.native_dashboard_workflow_widget_qualified(ticket)
}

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
        if !self.dashboard_selected(&target.board) {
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
        if !self.dashboard_selected(&target.board)
            || !qualified(self.desktop.as_ref(), target, ticket)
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
        if same_output && qualified(self.desktop.as_ref(), &view.target, view.scope) {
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
            || !qualified(self.desktop.as_ref(), target, scope)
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
        let valid = qualified(self.desktop.as_ref(), &view.target, view.scope);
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
