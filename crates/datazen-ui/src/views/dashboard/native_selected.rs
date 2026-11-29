//! Exact board readback, separate from the singleton hidden-SQL bar flow.
//! Entering this route or clicking a board must never execute a workflow.
use datazen_ui_api::dashboard_types::NativeWorkflowDashboardTable;
use datazen_ui_api::{
    NativeDashboardCaptureError, NativeDashboardWidgetIdentity, NativeDashboardWidgetSource,
};
use rune::{col, row, text, El, ScrollSpec, tok};
use rune_kit::{Button, ButtonVariant, Kit};

use crate::{i18n::t, state_def::AppState, types::Section, ui::kit::kit};

#[derive(Default)]
pub(crate) struct Selection {
    board: Option<String>,
}

impl AppState {
    pub(crate) fn uses_exact_dashboard_route(&self) -> bool {
        if self.native_dashboard_selection.board.is_some() {
            return true;
        }
        let Ok(board) = self.desktop.native_dashboard_board() else {
            return self.desktop.list_native_dashboard_boards().is_ok();
        };
        let Some(board) = board else { return false };
        // Keep the established singleton route exactly as it was for the
        // old SQL chart/default and empty-board paths. A visible workflow
        // must never reach the old first-SQL-step auto-refresh pipeline.
        match self.desktop.read_native_dashboard(&board.id) {
            Ok(Some(readback)) => readback.widgets.iter().any(|widget| {
                !matches!(widget.source, NativeDashboardWidgetSource::LegacyDefaultChart { .. })
            }),
            Ok(None) => true,
            Err(_) => self.desktop.list_native_dashboard_boards().is_ok(),
        }
    }

    pub(crate) fn select_exact_dashboard(&mut self, id: &str) {
        self.native_dashboard_selection.board = Some(id.to_owned());
        self.select(Section::Dashboards);
    }

    fn refresh_exact_legacy_chart(&mut self, board: &str, widget_id: &str, chart_id: u64) {
        if self.active != Section::Dashboards {
            return;
        }
        let current = self.native_dashboard_selection.board.clone()
            .or_else(|| self.desktop.list_native_dashboard_boards().ok()?.into_iter().next().map(|entry| entry.id));
        if current.as_deref() != Some(board) {
            return;
        }
        let Ok(Some(readback)) = self.desktop.read_native_dashboard(board) else { return };
        if readback.board.id != board || !readback.widgets.iter().any(|entry| {
            entry.id == widget_id && entry.source == (NativeDashboardWidgetSource::LegacyDefaultChart { native_id: chart_id })
        }) {
            return;
        }
        self.begin_widget_bars_read(chart_id);
    }


}

pub(in crate::views) fn page(state: &AppState, theme: tok::Theme, dark: bool) -> El {
    let k = kit(dark);
    let mut page = col().key("dashboards-page").w_full().grow(1.0).min_h(0.0).fill(k.c.page);
    let boards = match state.desktop.list_native_dashboard_boards() {
        Ok(boards) => boards,
        Err(_) => return page.child(notice(k, "dashboard-exact-list-error", "dashboard.nativeCatalogError", true)),
    };
    let selected_id = state.native_dashboard_selection.board.as_deref()
        .or_else(|| boards.first().map(|board| board.id.as_str()));
    let mut tabs = row().key("dashboard-exact-tabs").w_full().shrink().flex_wrap()
        .gap(4.0).px(12.0).py(4.0).fill(k.c.layer_02);
    for board in &boards {
        let id = board.id.clone();
        let selected = selected_id == Some(id.as_str());
        tabs = tabs.child(
            Button::new(board.name.clone())
                .variant(if selected { ButtonVariant::Contrast } else { ButtonVariant::Ghost })
                .on_press({ let id = id.clone(); move |state: &mut AppState| state.select_exact_dashboard(&id) })
                .build(k).key(format!("dashboard-exact-board-{id}")),
        );
    }
    page = page.child(tabs);
    let Some(id) = selected_id else {
        return page.child(notice(k, "dashboard-exact-no-boards", "dashboard.emptyBoards", false));
    };
    let readback = match state.desktop.read_native_dashboard(id) {
        Ok(Some(readback)) if readback.board.id == id => readback,
        Ok(_) => return page.child(notice(k, "dashboard-exact-board-missing", "dashboard.nativeBoardMissing", true)),
        Err(_) => return page.child(notice(k, "dashboard-exact-board-error", "dashboard.nativeCatalogError", true)),
    };
    let mut report = col().key("dashboard-exact-selected").w_full().grow(1.0)
        .min_h(0.0).gap(12.0).padding(16.0).scroll(ScrollSpec { stick_bottom: false });
    if readback.widgets.is_empty() {
        report = report.child(notice(k, "dashboard-exact-empty", "dashboard.nativeNoWidget", false));
    }
    for widget in &readback.widgets {
        report = report.child(tile(state, id, widget, theme, k));
    }
    page.child(report)
}

fn tile(state: &AppState, board: &str, widget: &NativeDashboardWidgetIdentity, theme: tok::Theme, k: &Kit) -> El {
    let mut tile = col().key(format!("dashboard-exact-widget-{}", widget.id))
        .w_full().gap(6.0).padding(8.0).radius(k.radius.md).fill(k.c.bg_base)
        .border(1.0, k.c.border_base)
        .child(text(widget.title.clone()).font(k.ty.body).color(k.c.text_base).truncate());
    match widget.source {
        NativeDashboardWidgetSource::SavedWorkflowTable => {
            let Some(run_id) = widget.captured_run_id.as_deref() else {
                return tile.child(notice(k, "dashboard-exact-output-not-run", "dashboard.nativeWorkflowNotRun", false));
            };
            let capture = state.desktop.read_native_dashboard_capture(board, &widget.id, &widget.workflow_id, run_id);
            tile = match capture {
                Ok(data) => tile.child(captured_table(&data, k)),
                Err(NativeDashboardCaptureError::NoLongerRetained) => tile.child(notice(
                    k, "dashboard-exact-output-no-longer-retained", "dashboard.nativeWorkflowCaptureRemoved", false,
                )),
                Err(NativeDashboardCaptureError::NotTabular) => tile.child(notice(
                    k, "dashboard-exact-output-error", "dashboard.nativeWorkflowOutputError", true,
                )),
                Err(_) => tile.child(notice(
                    k, "dashboard-exact-capture-read-error", "dashboard.nativeWorkflowCaptureError", true,
                )),
            };
        }
        NativeDashboardWidgetSource::LegacyDefaultChart { native_id } => {
            // Preserve the old bars if already cached. An explicit request
            // only touches this exact legacy hidden-SQL widget; route entry
            // and Workflow attachment never issue any such request.
            let board = board.to_owned();
            let widget_id = widget.id.clone();
            tile = tile.child(
                Button::new(t("dashboard.refreshWidget")).variant(ButtonVariant::Ghost)
                    .on_press(move |state: &mut AppState| state.refresh_exact_legacy_chart(&board, &widget_id, native_id))
                    .build(k).key(format!("dashboard-exact-chart-refresh-{native_id}")),
            ).child(super::super::dashboards_workflows::bar_chart(state, native_id, theme));
        }
        NativeDashboardWidgetSource::MissingWorkflow => {
            tile = tile.child(notice(k, "dashboard-exact-workflow-missing", "dashboard.nativeWorkflowMissing", true));
        }
        NativeDashboardWidgetSource::UnsupportedWidget => {
            tile = tile.child(notice(k, "dashboard-exact-widget-unsupported", "dashboard.nativeWorkflowUnsupported", true));
        }
    }
    tile
}

fn notice(k: &Kit, key: &str, message: &str, error: bool) -> El {
    text(t(message)).key(key).role("status").font(k.ty.body).wrap()
        .color(if error { k.c.danger.fg } else { k.c.text_muted })
}

fn captured_table(data: &NativeWorkflowDashboardTable, k: &Kit) -> El {
    let mut content = col().key("dashboard-exact-workflow-table").w_full().gap(4.0)
        .child(notice(k, "dashboard-exact-output-captured", "dashboard.nativeWorkflowCaptured", false));
    let width = data.columns.len() as f32 * 128.0 - 8.0;
    let mut grid = col().key("dashboard-exact-data-grid").w(width).min_w(width);
    let mut headers = row().key("dashboard-exact-data-headers").gap(8.0);
    for (index, column) in data.columns.iter().enumerate() {
        headers = headers.child(
            col().key(format!("dashboard-exact-column-{index}")).w(120.0)
                .child(text(column.name.clone()).font(k.ty.text_xsmall_medium).color(k.c.text_base).truncate())
                .child(text(column.data_type.clone()).font(k.ty.text_xsmall).color(k.c.text_muted).truncate()),
        );
    }
    grid = grid.child(headers);
    for (index, values) in data.rows.iter().enumerate() {
        let mut cells = row().key(format!("dashboard-exact-value-row-{index}")).gap(8.0);
        for (ordinal, value) in values.iter().enumerate() {
            let value = match value {
                serde_json::Value::Null => "NULL".to_owned(),
                serde_json::Value::String(value) => value.clone(),
                value => value.to_string(),
            };
            cells = cells.child(text(value).key(format!("dashboard-exact-cell-{index}-{ordinal}"))
                .w(120.0).font(k.ty.text_xsmall).color(k.c.text_base).selectable(true).truncate());
        }
        grid = grid.child(cells);
    }
    content = content.child(row().key("dashboard-exact-table-scroll").w_full().scroll_x().child(grid));
    if data.rows.is_empty() {
        content = content.child(notice(k, "dashboard-exact-no-rows", "dashboard.nativeWorkflowNoRows", false));
    }
    if data.truncated {
        content = content.child(notice(k, "dashboard-exact-truncated", "dashboard.nativeWorkflowTruncated", false));
    }
    content
}
