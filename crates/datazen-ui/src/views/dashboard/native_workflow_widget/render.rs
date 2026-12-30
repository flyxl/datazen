//! Controls, run history, and fullscreen presentation for a workflow tile.
use super::super::{
    native_overlay,
    native_projection_axes::{self, AxisPopup, AxisView},
    native_projection_series::{self, output},
};
use super::{qualified, widget_key, View, CLOSE, EXPAND_CLOSE};
use crate::ui::prelude::*;
use crate::{i18n::t, state_def::AppState, types::Section};
use datazen_ui_api::{
    native_dashboard_workflow_widget::{
        Operation, ProjectionDisplay, ProjectionPresentation as ProjectionPreference,
        ProjectionPresentationRevision, ProjectionTable, Target, Ticket,
    },
    NativeDashboardWidgetIdentity, NativeDashboardWidgetSource,
};

fn control(target: &Target, operation: Operation, label: &str, key: String, k: &Kit) -> El {
    let target = target.clone();
    let press = move |state: &mut AppState, tx: &mut rune::Tx| {
        state.begin_native_workflow_widget(&target, operation.clone(), tx);
        tx.wake_after(std::time::Duration::from_millis(40));
    };
    let button = button::regular(label, ButtonVariant::Ghost);
    button::activated(button, k, key, press)
}

pub(in crate::views::dashboard) fn has_current_output(state: &AppState, target: &Target) -> bool {
    let view = state
        .native_dashboard_selection
        .workflow_widget
        .state
        .as_ref();
    view.is_some_and(|view| {
        view.target == *target
            && view.output.is_some()
            && qualified(state.desktop.as_ref(), target, view.scope)
    })
}

struct ProjectionPresentation {
    controls: Vec<El>,
    contents: Vec<El>,
    fills_output: bool,
}

pub(in crate::views::dashboard) fn visible(
    state: &AppState,
    target: &Target,
    pending: bool,
    dark: bool,
    k: &Kit,
) -> Option<El> {
    let view = presentation(state, target, pending, dark, k)?;
    let panel = layout::stack(widget_key(&target.widget, "panel"), 4.0)
        .child(row().gap(4.0).children(view.controls))
        .children(view.contents);
    Some(if view.fills_output {
        panel.flex_height()
    } else {
        panel
    })
}

/// Pending SQL reports put their already-qualified actions in the card's
/// header. Same buttons, scoped callbacks and focus keys; no live reads here.
pub(in crate::views::dashboard) fn pending_chrome(
    state: &AppState,
    target: &Target,
    dark: bool,
    k: &Kit,
) -> Option<(Vec<El>, El)> {
    let view = presentation(state, target, true, dark, k)?;
    let body = layout::flexible_column(widget_key(&target.widget, "panel"))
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
            let expand = button::regular(t("dashboard.expand"), ButtonVariant::Ghost);
            result
                .controls
                .push(button::activated(expand, k, expand_key, invoke));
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

pub(in crate::views::dashboard) fn overlay(
    state: &AppState,
    board: &str,
    widgets: &[NativeDashboardWidgetIdentity],
    dark: bool,
    k: &Kit,
    body_overlays: &mut Vec<El>,
) -> Option<El> {
    let feature = &state.native_dashboard_selection.workflow_widget;
    let view = feature
        .state
        .as_ref()
        .filter(|view| view.qualified && (view.drawer_open || view.expansion.is_some()))?;
    if !state.native_dashboard_selection.admits_workflow_widget() || state.dashboard_report_open {
        return None;
    }
    if view.target.board != board || !qualified(state.desktop.as_ref(), &view.target, view.scope) {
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
    let button = button::regular(t("common.close"), ButtonVariant::Ghost);
    let mut list = native_overlay::run_list(key("history-list"), k);
    if let Some(history) = view.history.as_ref() {
        list.push_if(history.is_empty(), || {
            text(t("dashboard.workflowProjectionHistoryEmpty"))
                .role("status")
                .color(k.c.text_muted)
        });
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
    let mut detail = col().fit_width().flex_height();
    detail.push_if(feature.pending, || {
        text(t("dashboard.workflowProjectionPending"))
            .role("status")
            .color(k.c.text_muted)
    });
    detail.push_if(view.failed, || {
        text(t("dashboard.workflowProjectionUnavailable"))
            .role("status")
            .color(k.c.danger.fg)
    });
    if let Some(table) = view.detail.as_ref() {
        // Presentation belongs only to this loaded archival record. It
        // neither mutates the live widget preference nor uses its result.
        if view.pending_report && !view.failed && !feature.pending {
            detail.push_some(view.selected_run.as_ref(), |execution| {
                history_views(&view.target, view.scope, execution, view.history_chart, k)
            });
        }
        if view.pending_report && view.history_chart {
            let prefs = native_projection_series::defaults(table);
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
    Some(native_overlay::history(
        k,
        (key("history-overlay"), key("history-drawer")),
        &widget.title,
        button::activated(button, k, CLOSE, close),
        close,
        list,
        detail,
    ))
}

fn history_views(target: &Target, scope: Ticket, execution: &str, chart: bool, k: &Kit) -> El {
    let prefix = widget_key(&target.widget, "history-show");
    let target = target.clone();
    let execution = execution.to_owned();
    let buttons = native_overlay::view_buttons(k, chart, &prefix, move |state, tx, mode, key| {
        if state.active != Section::Dashboards
            || state.dashboard_report_open
            || !state.native_dashboard_selection.admits_workflow_widget()
            || !qualified(state.desktop.as_ref(), &target, scope)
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
        tx.focus(key.to_owned(), tx.by_keys() || tx.focus_visible());
    });
    row().gap(4.0).shrink().children(buttons)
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
    let title = native_overlay::collapse_header(k, &widget.title, EXPAND_CLOSE, close);
    let preferences = view.effective_preferences(table);
    let mut layers = Vec::new();
    let axis = if let Some(snapshot) = view.preferences.as_ref().filter(|_| pending && view.chart) {
        let fields = native_projection_series::fields(table);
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
        native_projection_axes::editor(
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
                    || !qualified(state.desktop.as_ref(), &target, scope)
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
        .cover_parent()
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
                .flex_height()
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
    let prefix = widget_key(&target.widget, "show");
    let target = target.clone();
    let revision = revision.clone();
    let buttons = native_overlay::view_buttons(k, chart, &prefix, move |state, tx, mode, key| {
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
            Some(key),
        );
    });
    row().gap(4.0).shrink().children(buttons)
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
            default = native_projection_series::defaults(table);
            &default
        }
    };
    native_projection_series::chart(table, key, choice, dark, k)
}
