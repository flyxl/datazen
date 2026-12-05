//! Exact board readback, separate from the singleton hidden-SQL bar flow.
//! Entering this route or clicking a board must never execute a workflow.
use datazen_ui_api::dashboard_types::NativeWorkflowDashboardTable;
use datazen_ui_api::native_dashboard_board_create::Request as NewBoardRequest;
use datazen_ui_api::{
    NativeDashboardBoard, NativeDashboardCaptureError, NativeDashboardWidgetIdentity,
    NativeDashboardWidgetSource,
};
use rune::{col, row, text, El, Mods, ScrollPos, ScrollSpec, Tx, tok};
use rune_kit::{Button, ButtonVariant, Kit};

use crate::{i18n::t, state_def::AppState, types::Section, ui::kit::kit};

#[derive(Default)]
pub(crate) struct Selection {
    pub(super) board: Option<String>,
    pub(super) deletion: super::native_delete::DeleteState,
    pub(super) query_refresh: super::query_refresh::RefreshState,
    pub(super) rename: super::native_rename::RenameState,
    expanded: Option<ExpandedChart>,
    expand_serial: u64,
    new_board_notice: Option<NewBoardNotice>,
}

#[derive(Clone, PartialEq, Eq)]
struct ExpandedChart {
    board: String,
    widget: String,
    workflow: String,
    native_id: u64,
    generation: u32,
    serial: u64,
    opener_ring: bool,
}

#[derive(Clone, Copy)]
enum NewBoardNotice {
    Unverified,
    CreatedNotOpened,
}

impl NewBoardNotice {
    fn message(self) -> &'static str {
        match self {
            Self::Unverified => "dashboard.nativeNewPanelUnverified",
            Self::CreatedNotOpened => "dashboard.nativeNewPanelNotOpened",
        }
    }
}

const NEW_BOARD: &str = "dashboard-exact-new-panel";
const TAB_STRIP: &str = "dashboard-exact-tabs";
const CHART_COLLAPSE: &str = "dashboard-exact-chart-collapse";

impl ExpandedChart {
    fn matches_widget(&self, board: &str, widget: &NativeDashboardWidgetIdentity) -> bool {
        self.board == board && self.widget == widget.id && self.workflow == widget.workflow_id
            && widget.source == (NativeDashboardWidgetSource::LegacyDefaultChart { native_id: self.native_id })
    }

    fn has_current_bars(&self, state: &AppState) -> bool {
        ready_generation(state, self.native_id) == Some(self.generation)
    }
}

fn ready_generation(state: &AppState, id: u64) -> Option<u32> {
    let cache = state.widget_bars.get(&id)?;
    if cache.loading || cache.error.is_some() || cache.bars.is_none() {
        return None;
    }
    Some(cache.generation)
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
        if !self.native_dashboard_selection.rename.owns(id) {
            self.retire_native_dashboard_rename();
        }
        self.retire_native_dashboard_delete();
        self.retire_exact_dashboard_chart();
        self.native_dashboard_selection.new_board_notice = None;
        self.native_dashboard_selection.board = Some(id.to_owned());
        self.select(Section::Dashboards);
    }

    fn current_new_board_origin(&self, boards: &[NativeDashboardBoard]) -> Option<NativeDashboardBoard> {
        let selection = &self.native_dashboard_selection;
        if self.active != Section::Dashboards
            || boards.len() < 2
            || !self.desktop.supports_native_dashboard_board_create()
            || self.dashboard_report_open
            || selection.new_board_notice.is_some()
            || selection.rename.is_active()
            || selection.expanded.is_some()
            || selection.deletion.has_prompt()
            || selection.query_refresh.has_pending()
            || self.widget_bars.values().any(|bars| bars.loading)
            || self.connection_dialog_open
            || self.connection_rename.is_some()
            || self.import_dialog_open
            || self.install_wapp_open
            || self.wapp_remove_request.is_some()
            || self.workflow_confirm_request.is_some()
            || self.global_query_history_active()
            || super::native_attach::active(self)
        {
            return None;
        }
        let active = selection.board.as_deref().or_else(|| boards.first().map(|b| b.id.as_str()))?;
        let mut matching = boards.iter().filter(|b| b.id == active);
        let current = matching.next()?;
        if matching.next().is_some() {
            return None;
        }
        self.desktop.read_native_dashboard(active).ok().flatten()
            .filter(|report| &report.board == current)
            .map(|report| report.board)
    }

    fn create_elected_dashboard_board(&mut self, expected: &NativeDashboardBoard, name: &str, tx: &mut Tx) {
        // Rune routes active-modal input away from underlying controls; also
        // re-check the domain owners and live catalog for any stale callback.
        let Ok(before) = self.desktop.list_native_dashboard_boards() else { return };
        if self.current_new_board_origin(&before).as_ref() != Some(expected) {
            return;
        }
        let created = match self.desktop.create_native_dashboard_board(
            NewBoardRequest { expected: expected.clone(), name: name.to_owned() },
        ) {
            Ok(board) => board,
            Err(_) => {
                self.native_dashboard_selection.new_board_notice = Some(NewBoardNotice::Unverified);
                return;
            }
        };
        let verified = !before.iter().any(|b| b.id == created.id)
            && self.desktop.list_native_dashboard_boards().ok().is_some_and(|boards| {
                let mut matching = boards.iter().filter(|board| board.id == created.id);
                matching.next() == Some(&created) && matching.next().is_none()
            })
            && self.desktop.read_native_dashboard(&created.id).ok().flatten()
                .is_some_and(|report| report.board == created && report.widgets.is_empty());
        if !verified {
            self.native_dashboard_selection.new_board_notice = Some(NewBoardNotice::CreatedNotOpened);
            return;
        }
        // The new board was proved empty and owned by the elected route. No
        // generic select(), widget refresh, registration or execution.
        let key = format!("dashboard-exact-board-{}", created.id);
        self.native_dashboard_selection.board = Some(created.id);
        tx.scroll_into_view_in(TAB_STRIP, key.clone());
        if tx.by_keys() && tx.focused() == Some(NEW_BOARD) {
            tx.focus(key, true);
        }
    }

    fn activate_elected_dashboard_tab(&mut self, id: &str) {
        if self.active != Section::Dashboards {
            return;
        }
        let Ok(boards) = self.desktop.list_native_dashboard_boards() else { return };
        let mut matching = boards.iter().filter(|board| board.id == id);
        if matching.next().is_some() && matching.next().is_none() {
            self.select_exact_dashboard(id);
        }
    }

    pub(super) fn native_dashboard_rename_available(&self) -> bool {
        let selection = &self.native_dashboard_selection;
        self.active == Section::Dashboards
            && !self.dashboard_report_open
            && !selection.deletion.has_prompt()
            && !selection.query_refresh.has_pending()
            && selection.expanded.is_none()
            && !self.widget_bars.values().any(|bars| bars.loading)
            && !self.connection_dialog_open
            && self.connection_rename.is_none()
            && !self.import_dialog_open
            && !self.install_wapp_open
            && self.wapp_remove_request.is_none()
            && self.workflow_confirm_request.is_none()
            && !self.global_query_history_active()
            && !super::native_attach::active(self)
    }

    pub(crate) fn retire_exact_dashboard_chart(&mut self) {
        let selection = &mut self.native_dashboard_selection;
        selection.expanded = None;
        selection.expand_serial = selection.expand_serial.saturating_add(1);
    }

    fn exact_dashboard_chart_is_current(&self, request: &ExpandedChart) -> bool {
        if self.active != Section::Dashboards || !request.has_current_bars(self) {
            return false;
        }
        // Mirror the actual page's list admission as well as exact readback;
        // a list failure hides the entire board even if an old ID still resolves.
        let Ok(boards) = self.desktop.list_native_dashboard_boards() else { return false };
        let current = self.native_dashboard_selection.board.as_deref()
            .or_else(|| boards.first().map(|board| board.id.as_str()));
        if current != Some(request.board.as_str()) || !boards.iter().any(|b| b.id == request.board) {
            return false;
        }
        let Ok(Some(readback)) = self.desktop.read_native_dashboard(&request.board) else { return false };
        readback.board.id == request.board
            && readback.widgets.iter().any(|widget| request.matches_widget(&readback.board.id, widget))
    }

    // No new wake source. This cheap early return is the entire cost when
    // collapsed; the stock adapter's readback uses live in-memory snapshots.
    pub(crate) fn retire_invalid_exact_dashboard_chart(&mut self) -> bool {
        let Some(chart) = &self.native_dashboard_selection.expanded else { return false };
        if self.exact_dashboard_chart_is_current(chart) { return false; }
        self.retire_exact_dashboard_chart();
        true
    }

    fn expand_exact_dashboard_chart(&mut self, mut request: ExpandedChart, tx: &mut Tx) {
        if self.native_dashboard_selection.expand_serial != request.serial
            || !self.exact_dashboard_chart_is_current(&request)
        {
            return;
        }
        let Some(serial) = request.serial.checked_add(1) else { return };
        request.serial = serial;
        request.opener_ring = tx.by_keys() || tx.focus_visible();
        self.native_dashboard_selection.expand_serial = serial;
        self.native_dashboard_selection.expanded = Some(request);
    }

    fn collapse_exact_dashboard_chart(&mut self, serial: u64, tx: &mut Tx) {
        if self.active != Section::Dashboards { return; }
        let Some(chart) = self.native_dashboard_selection.expanded.as_ref()
            .filter(|chart| chart.serial == serial) else { return };
        let opener = format!("dashboard-exact-chart-expand-{}", chart.native_id);
        let focus = tx.focused().is_none_or(|key| key == CHART_COLLAPSE || key == opener.as_str())
            && self.exact_dashboard_chart_is_current(chart);
        let ring = chart.opener_ring || tx.by_keys() || tx.focus_visible();
        self.retire_exact_dashboard_chart();
        if focus {
            // Requests only this canonical opener if it is still shown and
            // focusable in the post-close frame; no neighboring tile fallback.
            tx.focus(opener, ring);
        }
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
    let scroll = std::rc::Rc::new(std::cell::Cell::new(ScrollPos::default()));
    let watch = scroll.clone();
    let mut tabs = row().key(TAB_STRIP).grow(1.0).min_w(0.0).shrink().scroll_x()
        .on_scroll_offset(move |position| watch.set(position))
        .on_wheel(move |_: &mut AppState, wheel, tx| {
            // The board tabs are the only target of the React-style vertical
            // wheel redirect. Leave native horizontal gestures and Shift+wheel
            // to Rune's normal scroll path.
            if wheel.mods != Mods::default() || !wheel.dy.is_finite()
                || wheel.dy == 0.0 || wheel.dy.abs() <= wheel.dx.abs()
            {
                return false;
            }
            let position = scroll.get();
            let delta = if position.direction.is_rtl() { wheel.dy } else { -wheel.dy };
            let next = (position.offset[0] + delta).clamp(0.0, position.max[0]);
            if next == position.offset[0] {
                return false;
            }
            tx.live_only();
            tx.scroll_to_x(TAB_STRIP, next);
            true
        })
        .gap(4.0).px(12.0).py(4.0);
    for board in &boards {
        let id = board.id.clone();
        let selected = selected_id == Some(id.as_str());
        let key = format!("dashboard-exact-board-{id}");
        let button = Button::new(board.name.clone())
            .variant(if selected { ButtonVariant::Contrast } else { ButtonVariant::Ghost })
            .on_press({ let id = id.clone(); move |state: &mut AppState| state.activate_elected_dashboard_tab(&id) })
            .build(k).key(key.clone());
        tabs = tabs.child(crate::ui::dialog::focused_enter(
            button, key, move |state: &mut AppState, _| state.activate_elected_dashboard_tab(&id),
        ));
    }
    let new_action = state.current_new_board_origin(&boards).map(|expected| {
        // Event callbacks run outside the render language scope.
        let name = t("dashboard.newPanel").to_owned();
        Button::new(name.clone())
            .variant(ButtonVariant::Ghost)
            .icon(&crate::icons::ICON_PLUS)
            .on_press_tx(move |state: &mut AppState, tx| state.create_elected_dashboard_board(&expected, &name, tx))
            .build(k).key(NEW_BOARD)
    });
    page = page.child(
        row().key("dashboard-exact-tab-row").w_full().shrink().center_y().fill(k.c.layer_02)
            .child(tabs).children(new_action),
    ).children(super::native_delete::notice(state, k))
        .children(state.native_dashboard_selection.new_board_notice.map(|feedback| {
            notice(k, "dashboard-exact-new-panel-feedback", feedback.message(), true)
                .w_full().shrink().px(12.0).py(6.0)
        }));
    let Some(id) = selected_id else {
        return page.child(notice(k, "dashboard-exact-no-boards", "dashboard.emptyBoards", false));
    };
    let readback = match state.desktop.read_native_dashboard(id) {
        Ok(Some(readback)) if readback.board.id == id => readback,
        Ok(_) => return page.child(notice(k, "dashboard-exact-board-missing", "dashboard.nativeBoardMissing", true)),
        Err(_) => return page.child(notice(k, "dashboard-exact-board-error", "dashboard.nativeCatalogError", true)),
    };
    page = page.child(super::super::dashboards_workflows::report_toolbar(
        state, &readback.board, readback.widgets.len(), k, dark,
    ).children(super::native_delete::action(state, k, &readback.board, None)))
        .children(super::native_rename::notice(state, &readback.board, k));
    let mut report = col().key("dashboard-exact-selected").w_full().grow(1.0)
        .min_h(0.0).gap(12.0).padding(16.0).scroll(ScrollSpec { stick_bottom: false });
    if readback.widgets.is_empty() {
        report = report.child(notice(k, "dashboard-exact-empty", "dashboard.nativeNoWidget", false));
    }
    if !readback.widgets.is_empty() {
        // React's Dashboard uses auto-fill tracks with a 420pt goal and
        // a 12pt gap. Use the grid's committed width inside the report
        // padding, not the window width or sidebar width.
        const GRID: &str = "dashboard-exact-grid";
        const GAP: f32 = 12.0;
        const MIN: f32 = 420.0;
        let available = rune::memo::layout_with(GRID, |rect| rect[2])
            .filter(|width| width.is_finite() && *width > 0.0)
            .unwrap_or(MIN);
        let columns = (((available + GAP) / (MIN + GAP)).floor() as usize).max(1);
        report = report.child(
            col().key(GRID).w_full().min_w(0.0).gap(GAP).equal_columns(columns)
                .children(readback.widgets.iter().map(|widget| tile(state, &readback.board, widget, theme, dark, k).min_w(0.0))),
        );
    }
    let page = page.child(report);
    let overlay = state.native_dashboard_selection.expanded.as_ref().and_then(|chart| {
        if !chart.has_current_bars(state) { return None; }
        let widget = readback.widgets.iter().find(|widget| chart.matches_widget(id, widget))?;
        Some(expanded_chart(state, chart, &widget.title, theme, k))
    });
    page.children(overlay)
}

fn expanded_chart(state: &AppState, chart: &ExpandedChart, title: &str, theme: tok::Theme, k: &Kit) -> El {
    let serial = chart.serial;
    let label = t("dashboard.collapse");
    let body = if state.widget_bars.get(&chart.native_id).and_then(|cache| cache.bars.as_ref())
        .is_some_and(Vec::is_empty)
    {
        text(t("dashboard.emptyResult")).font(k.ty.body).color(k.c.text_muted)
    } else {
        super::super::dashboards_workflows::bar_chart_sized(state, chart.native_id, theme, 400.0)
    };
    col().key(format!("dashboard-exact-chart-expanded-{serial}"))
        .absolute(0.0, 0.0).w_full().h_full().min_h(0.0)
        .fill(k.c.page).role("dialog").label(title.to_owned())
        .modal_tx(false, move |s: &mut AppState, tx| s.collapse_exact_dashboard_chart(serial, tx))
        .child(row().w_full().shrink().gap(8.0).px(16.0).py(8.0).center_y().justify_between()
            .border(1.0, k.c.border_base)
            .child(text(title.to_owned()).font(k.ty.body).color(k.c.text_base).truncate())
            .child(Button::new(label).variant(ButtonVariant::Ghost)
                .on_press_tx(move |s: &mut AppState, tx| s.collapse_exact_dashboard_chart(serial, tx))
                .build(k).key(CHART_COLLAPSE)))
        .child(col().key("dashboard-exact-chart-expanded-content").w_full().grow(1.0)
            .min_h(0.0).padding(16.0).scroll(ScrollSpec { stick_bottom: false })
            .child(body))
}

fn tile(state: &AppState, selected: &NativeDashboardBoard, widget: &NativeDashboardWidgetIdentity, theme: tok::Theme, dark: bool, k: &Kit) -> El {
    let board = selected.id.as_str();
    let mut tile = col().key(format!("dashboard-exact-widget-{}", widget.id))
        .w_full().gap(6.0).padding(8.0).radius(k.radius.md).fill(k.c.bg_base)
        .border(1.0, k.c.border_base);
    let mut header = row().w_full().center_y().gap(4.0).min_h(24.0).child(
        text(widget.title.clone()).font(k.ty.text_xsmall_medium).color(k.c.text_base)
            .grow(1.0).min_w(0.0).truncate(),
    );
    if widget.source == NativeDashboardWidgetSource::RetainedQueryChart {
        header = header.child(super::query_refresh::button(state, board, widget, dark, k));
    }
    tile = tile.child(header.children(super::native_delete::action(state, k, selected, Some(widget))));
    match widget.source {
        NativeDashboardWidgetSource::SavedWorkflowTable => {
            let Some(run_id) = widget.captured_run_id.as_deref() else {
                return tile.child(notice(k, "dashboard-exact-output-not-run", "dashboard.nativeWorkflowNotRun", false));
            };
            let capture = state.desktop.read_native_dashboard_capture(board, &widget.id, &widget.workflow_id, run_id);
            tile = match capture {
                Ok(data) => {
                    if !data.rows.is_empty() {
                        // The React populated table lives inside a 320pt tile,
                        // not a vertically unbounded report list.
                        tile.h(320.0).child(captured_table(&data, k))
                    } else {
                        tile.child(captured_table(&data, k))
                    }
                }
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
        NativeDashboardWidgetSource::RetainedQueryChart => {
            tile = tile.children(super::query_refresh::failure(state, &widget.id, k)).child(match state.desktop.read_native_dashboard_query_chart(board, &widget.id, &widget.workflow_id) {
                Ok(chart) => super::query_result_chart::mount(&chart, dark),
                Err(NativeDashboardCaptureError::NoLongerRetained) => notice(
                    k, "dashboard-exact-query-result-expired", "dashboard.nativeQueryCaptureRemoved", false,
                ),
                Err(NativeDashboardCaptureError::PermissionDenied) => notice(
                    k, "dashboard-exact-query-result-denied", "dashboard.nativeQueryRefreshDenied", true,
                ),
                Err(_) => notice(
                    k, "dashboard-exact-query-result-error", "dashboard.nativeAttachStaleQuery", true,
                ),
            });
        }
        NativeDashboardWidgetSource::LegacyDefaultChart { native_id } => {
            // Preserve the old bars if already cached. An explicit request
            // only touches this exact legacy hidden-SQL widget; route entry
            // and Workflow attachment never issue any such request.
            let refresh_board = board.to_owned();
            let widget_id = widget.id.clone();
            let mut actions = row().key(format!("dashboard-exact-chart-actions-{native_id}")).gap(8.0)
                .child(Button::new(t("dashboard.refreshWidget")).variant(ButtonVariant::Ghost)
                    .on_press(move |state: &mut AppState| state.refresh_exact_legacy_chart(&refresh_board, &widget_id, native_id))
                    .build(k).key(format!("dashboard-exact-chart-refresh-{native_id}")));
            if let Some(generation) = ready_generation(state, native_id) {
                let request = ExpandedChart {
                    board: board.to_owned(), widget: widget.id.clone(), workflow: widget.workflow_id.clone(),
                    native_id, generation, serial: state.native_dashboard_selection.expand_serial,
                    opener_ring: false,
                };
                actions = actions.child(Button::new(t("dashboard.expand")).variant(ButtonVariant::Ghost)
                    .on_press_tx(move |s: &mut AppState, tx| s.expand_exact_dashboard_chart(request.clone(), tx))
                    .build(k).key(format!("dashboard-exact-chart-expand-{native_id}")));
            }
            tile = tile.child(actions).child(super::super::dashboards_workflows::bar_chart(state, native_id, theme));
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
    let populated = !data.rows.is_empty();
    if populated {
        content = content.grow(1.0).min_h(0.0);
    }
    let width = data.columns.len() as f32 * 128.0 - 8.0;
    let mut grid = col().key("dashboard-exact-data-grid").w(width).min_w(width);
    let mut headers = row().key("dashboard-exact-data-headers").gap(8.0);
    if populated {
        headers = headers.sticky_top(0.0).shrink().fill(k.c.layer_02);
    }
    for (index, column) in data.columns.iter().enumerate() {
        headers = headers.child(
            col().key(format!("dashboard-exact-column-{index}")).w(120.0)
                .child(text(column.name.clone()).font(k.ty.text_xsmall_medium).color(k.c.text_base).truncate())
                .child(text(column.data_type.clone()).font(k.ty.text_xsmall).color(k.c.text_muted).truncate()),
        );
    }
    grid = grid.child(headers);
    for (index, values) in data.rows.iter().enumerate() {
        let mut cells = row().key(format!("dashboard-exact-value-row-{index}"))
            .h(28.0).shrink().center_y().gap(8.0);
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
    let viewport = col().key("dashboard-exact-table-scroll").w_full().min_w(0.0);
    content = content.child(if populated {
        viewport.grow(1.0).min_h(0.0).scroll_xy().child(grid)
    } else {
        viewport.scroll_x().child(grid)
    });
    if data.rows.is_empty() {
        content = content.child(notice(k, "dashboard-exact-no-rows", "dashboard.nativeWorkflowNoRows", false));
    }
    if data.truncated {
        content = content.child(notice(k, "dashboard-exact-truncated", "dashboard.nativeWorkflowTruncated", false));
    }
    content
}
