//! Explicit, opt-in run controls for one qualified saved Workflow table.
use datazen_ui_api::{NativeDashboardWidgetIdentity, NativeDashboardWidgetSource,
    native_dashboard_workflow_widget::{Operation, Outcome, ProjectionTable, RunSummary, Target, Ticket}};
use rune::{col, el, row, text, Color, El, ScrollSpec, Tx};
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
    output: Option<CurrentProjection>,
    history: Option<Vec<RunSummary>>,
    detail: Option<ProjectionTable>,
    drawer_open: bool,
    drawer_ring: bool,
    selected_run: Option<String>,
    expansion: Option<Expansion>,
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
        self.state.as_ref().is_some_and(|view| view.drawer_open || view.expansion.is_some())
    }

    pub(super) fn close_presentations(&mut self) {
        if let Some(view) = self.state.as_mut() {
            view.close_drawer();
            view.expansion = None;
        }
    }
}

impl View {
    fn close_drawer(&mut self) {
        self.drawer_open = false;
        self.history = None;
        self.detail = None;
        self.selected_run = None;
    }

    fn revoke(&mut self, static_scope_still_matches: bool, tx: &mut Tx) {
        if (self.drawer_open || self.expansion.is_some()) && static_scope_still_matches {
            // Physical invalidation leaves Check as the safe successor,
            // never restore focus to a stale History action.
            tx.return_focus(widget_key(&self.target.widget, "check"),
                self.expansion.as_ref().map_or(self.drawer_ring, |opened| opened.opener_ring)
                    || tx.by_keys() || tx.focus_visible());
        }
        self.qualified = false;
        self.failed = true;
        self.output = None;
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
                drawer_open: false, drawer_ring: false, selected_run: None, expansion: None,
            });
        }
        let Some(view) = feature.state.as_mut() else { return };
        if view.expansion.is_some() { return; }
        match &operation {
            Operation::Detail(_, id) if view.drawer_open
                && view.history.as_ref().is_some_and(|list| list.iter().any(|run| &run.execution == id)) => {}
            Operation::Detail(..) => return,
            _ if view.drawer_open => return,
            _ => {}
        }
        feature.pending = self.desktop.begin_native_dashboard_workflow_widget(target, operation.clone());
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

    fn open_native_workflow_widget_expansion(&mut self, target: &Target, ticket: Ticket,
        execution: &str, tx: &mut Tx) {
        if self.active != Section::Dashboards || self.dashboard_report_open
            || !self.native_dashboard_selection.admits_workflow_widget()
        { return; }
        let Ok(boards) = self.desktop.list_native_dashboard_boards() else { return };
        let selected = self.native_dashboard_selection.board.as_deref()
            .or_else(|| boards.first().map(|board| board.id.as_str()));
        if selected != Some(target.board.as_str()) || self.desktop.native_dashboard_workflow_widget_scope(target) != Some(ticket)
            || !self.desktop.native_dashboard_workflow_widget_qualified(ticket)
        { return; }
        let projection = &mut self.native_dashboard_selection.workflow_widget;
        if projection.pending { return; }
        let Some(view) = projection.state.as_mut().filter(|view| view.target == *target
            && view.scope == ticket && view.qualified && !view.drawer_open && view.expansion.is_none()
            && view.output.as_ref().is_some_and(|out| out.execution == execution))
        else { return; };
        let opener_ring = tx.by_keys() || tx.focus_visible();
        view.expansion = Some(Expansion { execution: execution.to_owned(), opener_ring });
        tx.focus(EXPAND_CLOSE, opener_ring);
    }

    fn close_native_workflow_widget_expansion(&mut self, tx: &mut Tx) {
        let Some(view) = self.native_dashboard_selection.workflow_widget.state.as_mut()
            else { return; };
        let Some(expanded) = view.expansion.take() else { return; };
        let same_output = view.output.as_ref().is_some_and(|out| out.execution == expanded.execution);
        if same_output && self.desktop.native_dashboard_workflow_widget_scope(&view.target) == Some(view.scope)
            && self.desktop.native_dashboard_workflow_widget_qualified(view.scope)
        {
            tx.return_focus(widget_key(&view.target.widget, "expand"),
                expanded.opener_ring || tx.by_keys() || tx.focus_visible());
        }
    }

    fn close_native_workflow_widget_drawer(&mut self, tx: &mut Tx) {
        let Some(view) = self.native_dashboard_selection.workflow_widget.state.as_mut()
            .filter(|view| view.drawer_open) else { return; };
        let valid = self.desktop.native_dashboard_workflow_widget_scope(&view.target) == Some(view.scope)
            && self.desktop.native_dashboard_workflow_widget_qualified(view.scope);
        view.close_drawer();
        if valid {
            tx.return_focus(widget_key(&view.target.widget, "history"),
                view.drawer_ring || tx.by_keys() || tx.focus_visible());
        }
    }

    pub(crate) fn poll_native_workflow_widget(&mut self, tx: &mut rune::Tx) -> bool {
        let feature = &mut self.native_dashboard_selection.workflow_widget;
        if !feature.pending {
            if self.active != Section::Dashboards { return false; }
            let Some(view) = feature.state.as_mut().filter(|view| view.qualified) else { return false };
            let scope_matches = self.desktop.native_dashboard_workflow_widget_scope(&view.target) == Some(view.scope);
            if !scope_matches || !self.desktop.native_dashboard_workflow_widget_qualified(view.scope) {
                view.revoke(scope_matches, tx);
                return true;
            }
            tx.wake_after(std::time::Duration::from_millis(250));
            return false;
        }
        let Some((target, operation, outcome)) = self.desktop.poll_native_dashboard_workflow_widget() else {
            tx.wake_after(std::time::Duration::from_millis(40));
            return false;
        };
        feature.pending = false;
        let Some(view) = feature.state.as_mut().filter(|state| state.target == target) else { return true };
        let scope_matches = self.desktop.native_dashboard_workflow_widget_scope(&target) == Some(view.scope);
        if !scope_matches || !self.desktop.native_dashboard_workflow_widget_qualified(view.scope) {
            view.revoke(scope_matches && self.active == Section::Dashboards, tx);
            return true;
        }
        tx.wake_after(std::time::Duration::from_millis(250));
        let auto_select = match outcome {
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
            Outcome::Detail { execution, table } if view.drawer_open
                && view.selected_run.as_deref() == Some(execution.as_str()) => {
                view.detail = Some(table);
                None
            }
            Outcome::Unavailable if !matches!(operation, Operation::History(_) | Operation::Detail(..))
                || view.drawer_open => {
                view.failed = true;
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
    let button = Button::new(label).variant(ButtonVariant::Ghost)
        .on_press_tx(press.clone()).build(k).key(key.clone());
    focused_enter(button, key, press)
}

pub(super) fn has_current_output(state: &AppState, target: &Target) -> bool {
    let view = state.native_dashboard_selection.workflow_widget.state.as_ref();
    view.is_some_and(|view| view.target == *target && view.output.is_some()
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
    let key = |suffix: &str| widget_key(&target.widget, suffix);
    let mut panel = col().key(key("panel")).w_full().gap(4.0);
    let mut controls = row().gap(4.0);
    if feature.pending && !view.is_some_and(|view| view.drawer_open) {
        controls = controls.child(text(t("dashboard.workflowProjectionPending")).role("status").color(k.c.text_muted));
    } else if available {
        controls = controls.child(control(target, Operation::Run(scope), t("dashboard.workflowProjectionRun"), key("run"), k))
            .child(control(target, Operation::History(scope), t("dashboard.history"), key("history"), k));
        if let Some(current) = view.and_then(|view| view.output.as_ref()) {
            let target = target.clone();
            let execution = current.execution.clone();
            let expand_key = key("expand");
            let invoke = move |state: &mut AppState, tx: &mut Tx| {
                state.open_native_workflow_widget_expansion(&target, scope, &execution, tx);
            };
            let expand = Button::new(t("dashboard.expand")).variant(ButtonVariant::Ghost)
                .on_press_tx(invoke.clone()).build(k).key(expand_key.clone());
            controls = controls.child(focused_enter(expand, expand_key, invoke));
        }
    } else {
        controls = controls.child(control(target, Operation::Check, t("dashboard.workflowProjectionCheck"), key("check"), k));
    }
    panel = panel.child(controls);
    if let Some(view) = view {
        if view.failed || (view.qualified && !available) {
            panel = panel.child(text(t("dashboard.workflowProjectionUnavailable")).role("status").color(k.c.danger.fg));
        }
        if !available { return Some(panel); }
        if let Some(current) = view.output.as_ref() {
            panel = panel.grow(1.0).min_h(0.0)
                .child(output(&current.table, key("current"), t("dashboard.workflowProjectionOutput"), k));
        }
    }
    Some(panel)
}

pub(super) fn overlay(state: &AppState, board: &str, widgets: &[NativeDashboardWidgetIdentity], k: &Kit) -> Option<El> {
    use super::run_history_drawer::{DRAWER_MAX_W, LIST_W, SCRIM_ALPHA};
    let feature = &state.native_dashboard_selection.workflow_widget;
    let view = feature.state.as_ref().filter(|view| view.qualified && (view.drawer_open || view.expansion.is_some()))?;
    if !state.native_dashboard_selection.admits_workflow_widget() || state.dashboard_report_open { return None; }
    if view.target.board != board
        || state.desktop.native_dashboard_workflow_widget_scope(&view.target) != Some(view.scope)
        || !state.desktop.native_dashboard_workflow_widget_qualified(view.scope)
    { return None; }
    let mut candidates = widgets.iter().filter(|widget| widget.id == view.target.widget
        && widget.workflow_id == view.target.workflow && widget.source == NativeDashboardWidgetSource::SavedWorkflowTable);
    let widget = candidates.next()?;
    if candidates.next().is_some() { return None; }
    let key = |suffix: &str| widget_key(&widget.id, suffix);
    if let Some(expanded) = view.expansion.as_ref() {
        let current = view.output.as_ref().filter(|out| out.execution == expanded.execution)?;
        return Some(expanded_table(widget, &current.table, k));
    }
    let close = |state: &mut AppState, tx: &mut Tx| state.close_native_workflow_widget_drawer(tx);
    let button = Button::new(t("common.close")).variant(ButtonVariant::Ghost)
        .on_press_tx(close).build(k).key(CLOSE);
    let header = row().w_full().shrink().gap(8.0).px(16.0).py(8.0).center_y()
        .border(1.0, k.c.border_base)
        .child(col().grow(1.0).min_w(0.0)
            .child(text(t("dashboard.runHistory")).font(k.ty.body).color(k.c.text_base))
            .child(text(widget.title.clone()).font(k.ty.text_xsmall).color(k.c.text_muted).truncate()))
        .child(focused_enter(button, CLOSE.to_owned(), close));
    let mut list = col().key(key("history-list")).w(LIST_W).min_h(0.0)
        .border_sides([0.0, 1.0, 0.0, 0.0], k.c.border_base)
        .scroll(ScrollSpec { stick_bottom: false });
    if let Some(history) = view.history.as_ref() {
        if history.is_empty() {
            list = list.child(text(t("dashboard.workflowProjectionHistoryEmpty")).role("status").color(k.c.text_muted));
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
                control(&view.target, Operation::Detail(view.scope, item.execution.clone()), &label, entry_key, k)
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
        detail = detail.child(text(t("dashboard.workflowProjectionPending")).role("status").color(k.c.text_muted));
    }
    if view.failed {
        detail = detail.child(text(t("dashboard.workflowProjectionUnavailable")).role("status").color(k.c.danger.fg));
    }
    if let Some(table) = view.detail.as_ref() {
        detail = detail.child(output(table, key("archive"), t("dashboard.workflowProjectionHistoryOutput"), k));
    }
    let aside = col().key(key("history-drawer")).role("dialog").label(t("dashboard.runHistory"))
        .w_full().h_full().max_w(DRAWER_MAX_W).min_h(0.0).fill(k.c.bg_base)
        .modal_tx(false, close).child(header)
        .child(row().w_full().grow(1.0).min_h(0.0).child(list).child(detail));
    Some(row().key(key("history-overlay")).absolute(0.0, 0.0).w_full().h_full().justify_end()
        .child(el().absolute(0.0, 0.0).w_full().h_full().a11y_hidden().fill(Color::BLACK.alpha(SCRIM_ALPHA)))
        .child(k.elevate(aside, &k.elevation.overlay)))
}

fn expanded_table(widget: &NativeDashboardWidgetIdentity, table: &ProjectionTable, k: &Kit) -> El {
    let close = |state: &mut AppState, tx: &mut Tx| state.close_native_workflow_widget_expansion(tx);
    let button = Button::new(t("dashboard.collapse")).variant(ButtonVariant::Ghost)
        .on_press_tx(close).build(k).key(EXPAND_CLOSE);
    let title = row().w_full().shrink().gap(8.0).px(16.0).py(8.0).center_y()
        .border(1.0, k.c.border_base)
        .child(text(widget.title.clone()).font(k.ty.body).color(k.c.text_base)
            .grow(1.0).min_w(0.0).truncate())
        .child(focused_enter(button, EXPAND_CLOSE.to_owned(), close));
    // Actual checked result, held in the same projection View. Expansion
    // is purely presentation: it cannot read an archive or enter the FIFO.
    col().key(widget_key(&widget.id, "expanded")).absolute(0.0, 0.0).w_full().h_full()
        .min_h(0.0).min_w(0.0).fill(k.c.bg_base)
        .role("dialog").label(widget.title.clone()).modal_tx(false, close)
        .child(title)
        .child(output(table, widget_key(&widget.id, "expanded-result"),
            t("dashboard.workflowProjectionOutput"), k))
}

fn output(table: &ProjectionTable, key: String, label: &str, k: &Kit) -> El {
    let viewport_key = format!("{key}-viewport");
    // A horizontal Rune scroller measures its child's intrinsic width,
    // so a percent-width table inside it collapses to its minimum. Use
    // the committed viewport width; preserve horizontal scrolling for
    // long authentic column names instead of forcing a wider drawer.
    let viewport_width = rune::memo::layout_with(&viewport_key, |rect| rect[2])
        .filter(|width| width.is_finite() && *width > 0.0).unwrap_or(160.0);
    let content_width = (72.0 + table.column.len() as f32 * 8.0).max(160.0);
    let grid_width = viewport_width.max(content_width);
    let mut grid = col().key("actual-projection-table").role("table").w(grid_width).min_w(grid_width)
        .border(1.0, k.c.border_base);
    let header = row().key("actual-projection-header").role("row").w_full().h(38.0)
        .fill(k.c.layer_02).border(1.0, k.c.border_base).center_y().sticky_top(0.0).shrink()
        .child(text("#").role("columnheader").w(40.0).px(8.0).font(k.ty.text_xsmall).color(k.c.text_muted))
        .child(col().role("columnheader").grow(1.0).min_w(0.0).px(8.0)
            .child(text(table.column.clone()).key("actual-projection-column").font(k.ty.text_xsmall_medium)
                .color(k.c.text_base).selectable(true).truncate())
            .child(text("integer").font(k.ty.text_xsmall).color(k.c.text_muted)));
    grid = grid.child(header);
    for (index, value) in table.rows.iter().enumerate() {
        let stripe = if index % 2 == 0 { k.c.bg_base } else { k.c.layer_02 };
        grid = grid.child(row().key(format!("projection-row-{index}")).role("row").w_full()
            .h(27.0).shrink().center_y().fill(stripe)
            .child(text((index + 1).to_string()).role("rowheader").w(40.0).px(8.0)
                .font(k.ty.text_xsmall).color(k.c.text_muted))
            .child(text(value.to_string()).key(format!("projection-value-{index}")).role("cell")
                .grow(1.0).min_w(0.0).px(8.0).font(k.ty.text_xsmall)
                .color(k.c.text_base).selectable(true).truncate()));
    }
    if table.rows.is_empty() {
        grid = grid.child(text(t("dashboard.workflowProjectionOutputEmpty")).role("status").px(8.0).color(k.c.text_muted));
    }
    col().key(key).w_full().grow(1.0).min_w(0.0).min_h(0.0).gap(4.0)
        .child(text(label).font(k.ty.text_xsmall).color(k.c.text_muted))
        .child(col().key(viewport_key).w_full().grow(1.0).min_h(0.0).min_w(0.0).scroll_xy().child(grid))
}
