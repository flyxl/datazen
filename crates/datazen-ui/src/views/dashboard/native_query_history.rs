//! Exact, read-only retained Query tile history; never consults the live tile
//! result or the global query/workflow history.
use datazen_ui_api::native_dashboard_workflow_widget::ProjectionDisplay;
use datazen_ui_api::{
    NativeDashboardCaptureError, NativeDashboardQueryRunDetail, NativeDashboardQueryRunScope,
    NativeDashboardQueryRunStatus, NativeDashboardQueryRunSummary, NativeDashboardWidgetIdentity,
    NativeDashboardWidgetSource,
};
use rune::{col, el, row, text, Color, El, ScrollSpec, Tx};
use rune_kit::{Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Kit};

use crate::{i18n::t, state_def::AppState, types::Section, ui::dialog::focused_enter};

use super::run_history_drawer::{DRAWER_MAX_W, LIST_W, SCRIM_ALPHA};

const CLOSE: &str = "dashboard-query-history-close";
type Index = Result<Vec<NativeDashboardQueryRunSummary>, NativeDashboardCaptureError>;
type Detail = Result<NativeDashboardQueryRunDetail, NativeDashboardCaptureError>;

#[derive(Default)]
pub(super) struct History {
    serial: u64,
    open: Option<Open>,
}

struct Open {
    board: String,
    widget: NativeDashboardWidgetIdentity,
    scope: NativeDashboardQueryRunScope,
    ring: bool,
    index: Index,
    detail: Option<(String, Detail)>,
    chart_preference: Option<bool>,
}

fn opener(widget: &str) -> String {
    format!("dashboard-query-history-open-{widget}")
}

impl AppState {
    pub(crate) fn retained_dashboard_history_active(&self) -> bool {
        self.active == Section::Dashboards && self.native_dashboard_selection.history.is_open()
    }

    fn current_query_history_scope(
        &self,
        board: &str,
        widget: &NativeDashboardWidgetIdentity,
    ) -> Option<NativeDashboardQueryRunScope> {
        if self.active != Section::Dashboards
            || self.dashboard_report_open
            || !matches!(
                widget.source,
                NativeDashboardWidgetSource::RetainedQueryChart
                    | NativeDashboardWidgetSource::LegacyDefaultChart { .. }
            )
        {
            return None;
        }
        let boards = self.desktop.list_native_dashboard_boards().ok()?;
        let selected = self
            .native_dashboard_selection
            .board
            .as_deref()
            .or_else(|| boards.first().map(|entry| entry.id.as_str()));
        if selected != Some(board) || boards.iter().filter(|entry| entry.id == board).count() != 1 {
            return None;
        }
        self.desktop
            .native_dashboard_query_run_scope(board, &widget.id, &widget.workflow_id)
    }

    fn open_query_history(
        &mut self,
        board: &str,
        widget: &NativeDashboardWidgetIdentity,
        tx: &mut Tx,
    ) {
        if !self.native_dashboard_selection.admits_query_history() {
            return;
        }
        let Some(scope) = self.current_query_history_scope(board, widget) else {
            return;
        };
        let history = &mut self.native_dashboard_selection.history;
        let Some(serial) = history.serial.checked_add(1) else {
            return;
        };
        history.serial = serial;
        // This desktop boundary is synchronous. Index and detail are separate
        // host operations; no detail is fetched for an empty or failed index.
        let index = self.desktop.read_native_dashboard_query_run_index(&scope);
        let first = index
            .as_ref()
            .ok()
            .and_then(|rows| rows.first())
            .map(|entry| entry.run_id.clone());
        self.native_dashboard_selection.history.open = Some(Open {
            board: board.to_owned(),
            widget: widget.clone(),
            scope,
            ring: tx.by_keys() || tx.focus_visible(),
            index,
            detail: None,
            chart_preference: None,
        });
        if let Some(run) = first {
            self.select_query_history_run(serial, &run);
        }
        tx.focus(CLOSE, tx.by_keys());
    }

    fn select_query_history_run(&mut self, serial: u64, id: &str) {
        let history = &self.native_dashboard_selection.history;
        let Some(open) = history.open.as_ref().filter(|_| history.serial == serial) else {
            return;
        };
        if open
            .detail
            .as_ref()
            .is_some_and(|(current, _)| current == id)
            || !open
                .index
                .as_ref()
                .is_ok_and(|rows| rows.iter().any(|row| row.run_id == id))
        {
            return;
        }
        if self
            .current_query_history_scope(&open.board, &open.widget)
            .as_ref()
            != Some(&open.scope)
        {
            self.native_dashboard_selection.history.close();
            return;
        }
        let result = self
            .desktop
            .read_native_dashboard_query_run_detail(&open.scope, id);
        if let Some(open) = self.native_dashboard_selection.history.open.as_mut() {
            open.detail = Some((id.to_owned(), result));
        }
    }

    fn show_query_history_chart(&mut self, serial: u64, id: &str, chart: bool) {
        let history = &self.native_dashboard_selection.history;
        let Some(open) = history.open.as_ref().filter(|o| {
            history.serial == serial && o.detail.as_ref().is_some_and(|(run, _)| run == id)
        }) else {
            return;
        };
        if self
            .current_query_history_scope(&open.board, &open.widget)
            .as_ref()
            != Some(&open.scope)
        {
            self.native_dashboard_selection.history.close();
            return;
        }
        // Re-observe exact run and its current card settings when the user
        // requests Chart. Never call the live tile read or queue a query.
        let fresh = chart.then(|| {
            self.desktop
                .read_native_dashboard_query_run_detail(&open.scope, id)
        });
        if let Some(open) = self.native_dashboard_selection.history.open.as_mut() {
            if let Some(result) = fresh {
                open.detail = Some((id.to_owned(), result));
            }
            open.chart_preference = Some(chart);
        }
    }

    fn close_query_history(&mut self, serial: u64, tx: &mut Tx) {
        let history = &mut self.native_dashboard_selection.history;
        if serial != history.serial {
            return;
        }
        let Some(open) = history.open.take() else {
            return;
        };
        if self
            .current_query_history_scope(&open.board, &open.widget)
            .as_ref()
            == Some(&open.scope)
        {
            let ring = open.ring || tx.by_keys() || tx.focus_visible();
            tx.return_focus(opener(&open.widget.id), ring);
        }
    }

    pub(super) fn retire_invalid_query_history(&mut self) -> bool {
        let Some(open) = self.native_dashboard_selection.history.open.as_ref() else {
            return false;
        };
        if self
            .current_query_history_scope(&open.board, &open.widget)
            .as_ref()
            == Some(&open.scope)
        {
            return false;
        }
        self.native_dashboard_selection.history.close();
        true
    }
}

impl History {
    pub(super) fn is_open(&self) -> bool {
        self.open.is_some()
    }
    pub(super) fn close(&mut self) {
        self.open = None;
    }
}

pub(crate) fn button(board: &str, widget: &NativeDashboardWidgetIdentity, k: &Kit) -> El {
    let board = board.to_owned();
    let widget = widget.clone();
    let key = opener(&widget.id);
    let press =
        move |state: &mut AppState, tx: &mut Tx| state.open_query_history(&board, &widget, tx);
    let button = super::chart_widget_tile::header_icon(
        k,
        &key,
        t("dashboard.history"),
        &crate::icons::ICON_HISTORY,
    )
    .on_press_tx(press.clone());
    focused_enter(button, key, press)
}

pub(crate) fn overlay(
    state: &AppState,
    board: &str,
    widgets: &[NativeDashboardWidgetIdentity],
    dark: bool,
    k: &Kit,
) -> Option<El> {
    let history = &state.native_dashboard_selection.history;
    let open = history.open.as_ref()?;
    if board != open.board
        || widgets
            .iter()
            .filter(|widget| {
                widget.id == open.widget.id
                    && widget.workflow_id == open.widget.workflow_id
                    && widget.source == open.widget.source
            })
            .count()
            != 1
        || state
            .current_query_history_scope(board, &open.widget)
            .as_ref()
            != Some(&open.scope)
    {
        return None;
    }
    let serial = history.serial;
    let close = move |state: &mut AppState, tx: &mut Tx| state.close_query_history(serial, tx);
    let close_button = IconButton::new(&crate::icons::ICON_X)
        .variant(IconButtonVariant::Ghost)
        .control_size(ControlSize::Large)
        .label(t("common.close"))
        .on_press_tx(close)
        .build(k)
        .key(CLOSE);
    let bar = row()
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
                    text(open.widget.title.clone())
                        .font(k.ty.text_xsmall)
                        .color(k.c.text_muted)
                        .truncate(),
                ),
        )
        .child(focused_enter(close_button, CLOSE.to_owned(), close));
    let aside = col()
        .key("dashboard-query-history-panel")
        .role("dialog")
        .label(t("dashboard.runHistory"))
        .w_full()
        .h_full()
        .max_w(DRAWER_MAX_W)
        .min_h(0.0)
        .fill(k.c.bg_base)
        .modal_tx(false, close)
        .child(bar)
        .child(
            row()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .child(index_view(open, serial, k))
                .child(detail_view(open, serial, dark, k)),
        );
    Some(
        row()
            .key("dashboard-query-history")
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

fn index_view(open: &Open, serial: u64, k: &Kit) -> El {
    let viewport = col()
        .key("dashboard-query-history-index")
        .w(LIST_W)
        .min_h(0.0)
        .border_sides([0.0, 1.0, 0.0, 0.0], k.c.border_base)
        .scroll(ScrollSpec {
            stick_bottom: false,
        });
    let index = match &open.index {
        Ok(rows) if rows.is_empty() => {
            return viewport.child(message(k, "empty", "dashboard.noHistory", false))
        }
        Ok(rows) => rows,
        Err(error) => return viewport.child(read_error(k, "index-error", *error)),
    };
    viewport.children(index.iter().map(|entry| {
        let id = entry.run_id.clone();
        let (status, color) = match entry.status {
            NativeDashboardQueryRunStatus::Succeeded => ("common.success", k.c.success.fg),
            NativeDashboardQueryRunStatus::SqlError => ("dashboard.runError", k.c.danger.fg),
            NativeDashboardQueryRunStatus::Timeout => ("dashboard.runTimeout", k.c.warning.fg),
        };
        let stamp = chrono::DateTime::from_timestamp_millis(entry.observed_at_ms)
            .map(|instant| {
                crate::support::formatters::format_last_connected(Some(&instant.to_rfc3339()))
            })
            .unwrap_or_else(|| entry.observed_at_ms.to_string());
        let status = t(status);
        let selected = open
            .detail
            .as_ref()
            .is_some_and(|(selected, _)| selected == &id);
        let key = format!("dashboard-query-history-entry-{id}");
        let press =
            move |state: &mut AppState, _: &mut Tx| state.select_query_history_run(serial, &id);
        let button = col()
            .key(key.clone())
            .role("button")
            .label(format!("{stamp} {status}"))
            .focusable(true)
            .focus_ring(2.0, 2.0, k.c.border_focus)
            .w_full()
            .min_w(0.0)
            .shrink()
            .gap(4.0)
            .px(12.0)
            .py(8.0)
            .fill(if selected {
                k.c.surface_raised
            } else {
                k.c.bg_base
            })
            .hover(k.c.surface_raised)
            .child(text(stamp).font(k.ty.body).color(k.c.text_base).truncate())
            .child(text(status).font(k.ty.text_xsmall).color(color).wrap())
            .on_press_tx(press.clone());
        focused_enter(button, key, press)
    }))
}

fn detail_view(open: &Open, serial: u64, dark: bool, k: &Kit) -> El {
    let content = col()
        .key("dashboard-query-history-detail")
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0);
    let content = if open.detail.as_ref().is_some_and(|(_, r)| {
        matches!(
            r,
            Ok(NativeDashboardQueryRunDetail::Table(_)
                | NativeDashboardQueryRunDetail::Chartable { .. })
        )
    }) {
        content
    } else {
        content.padding(12.0)
    };
    let Some((id, detail)) = open.detail.as_ref() else {
        return content;
    };
    content.child(match detail {
        Ok(NativeDashboardQueryRunDetail::Table(table)) => {
            super::native_selected::query_history_table(table, k)
        }
        Ok(NativeDashboardQueryRunDetail::Chartable {
            table,
            current_config,
            preferred_display,
        }) => match super::query_result_chart::history_chart_model(table, current_config) {
            None => super::native_selected::query_history_table(table, k),
            Some(model) => {
                let show_chart = open
                    .chart_preference
                    .unwrap_or(*preferred_display == ProjectionDisplay::Chart);
                let toggle = |chart| {
                    let (key, label) = if chart {
                        ("dashboard-query-history-show-chart", "dashboard.viewChart")
                    } else {
                        ("dashboard-query-history-show-table", "dashboard.viewTable")
                    };
                    let id = id.clone();
                    let press = move |s: &mut AppState, _: &mut Tx| {
                        s.show_query_history_chart(serial, &id, chart)
                    };
                    let control = Button::new(t(label))
                        .variant(if chart == show_chart {
                            ButtonVariant::Contrast
                        } else {
                            ButtonVariant::Ghost
                        })
                        .on_press_tx(press.clone())
                        .build(k)
                        .key(key);
                    focused_enter(control, key.into(), press)
                };
                let display = if show_chart {
                    col()
                        .key("dashboard-query-history-chart")
                        .w_full()
                        .grow(1.0)
                        .min_h(0.0)
                        .description(t("dashboard.historyUsesCurrentChartSettings"))
                        .child(super::query_result_chart::mount_retained(
                            &model, dark, None,
                        ))
                } else {
                    super::native_selected::query_history_table(table, k)
                };
                col()
                    .w_full()
                    .grow(1.0)
                    .min_h(0.0)
                    .child(
                        row()
                            .key("dashboard-history-view-toggle")
                            .w_full()
                            .shrink()
                            .justify_end()
                            .px(12.0)
                            .py(6.0)
                            .gap(4.0)
                            .border(1.0, k.c.border_base)
                            .child(toggle(true))
                            .child(toggle(false)),
                    )
                    .child(display)
            }
        },
        Ok(NativeDashboardQueryRunDetail::SqlError) => {
            message(k, "sql-error", "dashboard.runError", true)
        }
        Ok(NativeDashboardQueryRunDetail::Timeout) => {
            message(k, "timeout", "dashboard.runTimeout", true)
        }
        Err(error) => read_error(k, "detail-error", *error),
    })
}

fn read_error(k: &Kit, key: &str, error: NativeDashboardCaptureError) -> El {
    let label = match error {
        NativeDashboardCaptureError::NoLongerRetained => "dashboard.nativeQueryCaptureRemoved",
        NativeDashboardCaptureError::PermissionDenied => "common.error",
        _ => "dashboard.nativeCatalogError",
    };
    message(k, key, label, true)
}

fn message(k: &Kit, key: &str, label: &str, is_error: bool) -> El {
    text(t(label))
        .key(format!("dashboard-query-history-{key}"))
        .role("status")
        .font(k.ty.body)
        .color(if is_error {
            k.c.danger.fg
        } else {
            k.c.text_muted
        })
        .wrap()
}
