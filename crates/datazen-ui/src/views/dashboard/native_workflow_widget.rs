//! Explicit, opt-in run controls for one qualified saved Workflow table.
use datazen_ui_api::native_dashboard_workflow_widget::{Operation, Outcome, RunSummary, Target, Ticket};
use rune::{col, row, text, El};
use rune_kit::{Button, ButtonVariant, Kit};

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
    output: Option<Vec<i64>>,
    history: Option<Vec<RunSummary>>,
    detail: Option<Vec<i64>>,
}

impl View {
    fn revoke(&mut self) {
        self.qualified = false;
        self.failed = true;
        self.output = None;
        self.history = None;
        self.detail = None;
    }
}

impl AppState {
    fn begin_native_workflow_widget(&mut self, target: &Target, operation: Operation) {
        if self.active != Section::Dashboards
            || self.dashboard_report_open
            || !self.native_dashboard_selection.admits_workflow_widget()
        {
            return;
        }
        let Ok(boards) = self.desktop.list_native_dashboard_boards() else { return };
        let selected = self.native_dashboard_selection.board.as_deref()
            .or_else(|| boards.first().map(|b| b.id.as_str()));
        if selected != Some(target.board.as_str()) { return; }
        let Some(scope) = self.desktop.native_dashboard_workflow_widget_scope(target) else { return };
        let feature = &mut self.native_dashboard_selection.workflow_widget;
        if feature.pending { return; }
        if feature.state.as_ref().is_none_or(|view| view.target != *target || view.scope != scope) {
            feature.state = Some(View {
                target: target.clone(), scope, qualified: false, failed: false,
                output: None, history: None, detail: None,
            });
        }
        feature.pending = self.desktop.begin_native_dashboard_workflow_widget(target, operation);
        if let Some(view) = feature.state.as_mut() { view.failed = !feature.pending; }
    }

    pub(crate) fn poll_native_workflow_widget(&mut self, tx: &mut rune::Tx) -> bool {
        let feature = &mut self.native_dashboard_selection.workflow_widget;
        if !feature.pending {
            if self.active != Section::Dashboards { return false; }
            let Some(view) = feature.state.as_mut().filter(|view| view.qualified) else { return false };
            if self.desktop.native_dashboard_workflow_widget_scope(&view.target) != Some(view.scope)
                || !self.desktop.native_dashboard_workflow_widget_qualified(view.scope)
            {
                view.revoke();
                return true;
            }
            tx.wake_after(std::time::Duration::from_millis(250));
            return false;
        }
        let Some((target, _operation, outcome)) = self.desktop.poll_native_dashboard_workflow_widget() else {
            tx.wake_after(std::time::Duration::from_millis(40));
            return false;
        };
        feature.pending = false;
        let Some(view) = feature.state.as_mut().filter(|state| state.target == target) else { return true };
        if self.desktop.native_dashboard_workflow_widget_scope(&target) != Some(view.scope)
            || !self.desktop.native_dashboard_workflow_widget_qualified(view.scope)
        {
            view.revoke();
            return true;
        }
        tx.wake_after(std::time::Duration::from_millis(250));
        match outcome {
            Outcome::Qualified(ticket) if ticket == view.scope => view.qualified = true,
            Outcome::Completed { rows, .. } => {
                view.output = Some(rows);
                view.history = None;
                view.detail = None;
            }
            Outcome::History(rows) => {
                view.history = Some(rows);
                view.detail = None;
            }
            Outcome::Detail { rows, .. } => view.detail = Some(rows),
            _ => view.failed = true,
        }
        true
    }
}

fn control(target: &Target, operation: Operation, label: &str, key: String, k: &Kit) -> El {
    let target = target.clone();
    let press = move |state: &mut AppState, tx: &mut rune::Tx| {
        state.begin_native_workflow_widget(&target, operation.clone());
        tx.wake_after(std::time::Duration::from_millis(40));
    };
    let button = Button::new(label).variant(ButtonVariant::Ghost)
        .on_press_tx(press.clone()).build(k).key(key.clone());
    focused_enter(button, key, press)
}

pub(super) fn has_current_output(state: &AppState, target: &Target) -> bool {
    let view = state.native_dashboard_selection.workflow_widget.state.as_ref();
    view.is_some_and(|view| view.target == *target && (view.output.is_some() || view.detail.is_some())
        && state.desktop.native_dashboard_workflow_widget_scope(target) == Some(view.scope)
        && state.desktop.native_dashboard_workflow_widget_qualified(view.scope))
}

pub(super) fn visible(state: &AppState, target: &Target, k: &Kit) -> Option<El> {
    if !state.native_dashboard_selection.admits_workflow_widget() { return None; }
    let scope = state.desktop.native_dashboard_workflow_widget_scope(target)?;
    let feature = &state.native_dashboard_selection.workflow_widget;
    let view = feature.state.as_ref().filter(|view| view.target == *target && view.scope == scope);
    let available = view.is_some_and(|view| view.qualified)
        && state.desktop.native_dashboard_workflow_widget_qualified(scope);
    let key = |suffix: &str| format!("dashboard-workflow-projection-{}-{suffix}", target.widget);
    let mut panel = col().key(key("panel")).w_full().gap(4.0);
    let mut controls = row().gap(4.0);
    if feature.pending {
        controls = controls.child(text(t("dashboard.workflowProjectionPending")).role("status").color(k.c.text_muted));
    } else if available {
        controls = controls.child(control(target, Operation::Run(scope), t("dashboard.workflowProjectionRun"), key("run"), k))
            .child(control(target, Operation::History(scope), t("dashboard.history"), key("history"), k));
    } else {
        controls = controls.child(control(target, Operation::Check, t("dashboard.workflowProjectionCheck"), key("check"), k));
    }
    panel = panel.child(controls);
    if let Some(view) = view {
        if view.failed || (view.qualified && !available) {
            panel = panel.child(text(t("dashboard.workflowProjectionUnavailable")).role("status").color(k.c.danger.fg));
        }
        if !available { return Some(panel); }
        if let Some(rows) = view.output.as_ref() {
            panel = panel.child(output(rows, key("current"), t("dashboard.workflowProjectionOutput"), k));
        }
        if let Some(history) = view.history.as_ref() {
            let mut list = col().key(key("history-list")).w_full().max_h(140.0)
                .scroll(rune::ScrollSpec { stick_bottom: false });
            if history.is_empty() {
                list = list.child(text(t("dashboard.workflowProjectionHistoryEmpty")).role("status").color(k.c.text_muted));
            }
            for item in history {
                let stamp = chrono::DateTime::from_timestamp_millis(item.completed_at_ms as i64)
                    .map(|date| date.format("%Y-%m-%d %H:%M:%S%.3f UTC").to_string())
                    .unwrap_or_else(|| item.execution.clone());
                let label = format!("{stamp} · {}", item.row_count);
                let entry_key = key(&format!("event-{}", item.execution));
                list = if feature.pending {
                    list.child(text(label).color(k.c.text_base))
                } else {
                    list.child(control(target, Operation::Detail(scope, item.execution.clone()), &label, entry_key, k))
                };
            }
            panel = panel.child(list);
        }
        if let Some(rows) = view.detail.as_ref() {
            panel = panel.child(output(rows, key("archive"), t("dashboard.workflowProjectionHistoryOutput"), k));
        }
    }
    Some(panel)
}

fn output(rows: &[i64], key: String, label: &str, k: &Kit) -> El {
    let mut values = col().w_full().max_h(140.0).scroll(rune::ScrollSpec { stick_bottom: false });
    if rows.is_empty() {
        values = values.child(text(t("dashboard.workflowProjectionOutputEmpty")).color(k.c.text_muted));
    } else {
        for value in rows { values = values.child(text(value.to_string()).font(k.ty.body).color(k.c.text_base)); }
    }
    col().key(key).w_full().gap(4.0)
        .child(text(label).font(k.ty.body).color(k.c.text_base)).child(values)
}
