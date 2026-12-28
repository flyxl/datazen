//! Explicit refresh for an attached query chart and its saved target.
use std::collections::BTreeMap;

use datazen_ui_api::{
    AdapterJob, NativeDashboardCaptureError as Error, NativeDashboardQueryRefresh,
    NativeDashboardWidgetIdentity, NativeDashboardWidgetSource,
};
use rune::{icon, row, text, El};
use rune_kit::Kit;

use crate::{
    i18n::t,
    icons::ICON_REFRESH,
    state_def::AppState,
    types::Section,
    ui::{
        dialog::focused_enter,
        spinner::{Spinner, SpinnerSize},
    },
};

enum TileState {
    Pending(u64),
    Failed(Error),
}

#[derive(Default)]
pub(super) struct RefreshState {
    epoch: u64,
    widgets: BTreeMap<String, TileState>,
}

impl RefreshState {
    pub(super) fn has_pending(&self) -> bool {
        self.widgets
            .values()
            .any(|state| matches!(state, TileState::Pending(_)))
    }
}

impl AppState {
    pub(super) fn refresh_query_chart(&mut self, mut request: NativeDashboardQueryRefresh) {
        if self.active != Section::Dashboards
            || self.native_dashboard_selection.widget_edit.is_open()
            || self
                .native_dashboard_selection
                .query_refresh
                .widgets
                .get(&request.widget_id)
                .is_some_and(|state| matches!(state, TileState::Pending(_)))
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
        if selected != Some(request.board_id.as_str())
            || !boards.iter().any(|board| board.id == request.board_id)
        {
            return;
        }
        let Ok(Some(board)) = self.desktop.read_native_dashboard(&request.board_id) else {
            return;
        };
        if board.board.id != request.board_id
            || !board.widgets.iter().any(|widget| {
                widget.id == request.widget_id
                    && widget.workflow_id == request.workflow_id
                    && widget.source == NativeDashboardWidgetSource::RetainedQueryChart
            })
        {
            return;
        }

        let state = &mut self.native_dashboard_selection.query_refresh;
        let Some(epoch) = state.epoch.checked_add(1) else {
            return;
        };
        state.epoch = epoch;
        request.epoch = epoch;
        let widget = request.widget_id.clone();
        let queued = self
            .desktop
            .begin_job(AdapterJob::RefreshNativeDashboardQuery(request));
        let status = if queued {
            TileState::Pending(epoch)
        } else {
            TileState::Failed(Error::Unavailable)
        };
        state.widgets.insert(widget, status);
    }

    pub(crate) fn deliver_dashboard_query_refresh(
        &mut self,
        request: NativeDashboardQueryRefresh,
        result: Result<(), Error>,
    ) {
        let widgets = &mut self.native_dashboard_selection.query_refresh.widgets;
        if !matches!(widgets.get(&request.widget_id), Some(TileState::Pending(epoch)) if *epoch == request.epoch)
        {
            return;
        }
        if let Err(error) = result {
            widgets.insert(request.widget_id, TileState::Failed(error));
        } else {
            widgets.remove(&request.widget_id);
        }
    }

    pub(crate) fn dashboard_query_refresh_pending(&self) -> bool {
        self.native_dashboard_selection
            .query_refresh
            .widgets
            .values()
            .any(|state| matches!(state, TileState::Pending(_)))
    }
}

pub(super) fn button(
    state: &AppState,
    board: &str,
    widget: &NativeDashboardWidgetIdentity,
    dark: bool,
    k: &Kit,
) -> El {
    let label = t("dashboard.refreshWidget");
    let key = format!("dashboard-exact-query-refresh-{}", widget.id);
    let button = row()
        .key(key.clone())
        .role("button")
        .label(label)
        .help(label)
        .size(24.0, 24.0)
        .center()
        .radius(crate::ui::BUTTON_RADIUS)
        .focusable(true)
        .focus_ring(2.0, 2.0, k.c.border_focus);
    if matches!(
        state
            .native_dashboard_selection
            .query_refresh
            .widgets
            .get(&widget.id),
        Some(TileState::Pending(_))
    ) {
        return button.child(
            Spinner::new(format!("{key}-spinner"))
                .size(SpinnerSize::Md)
                .build(dark),
        );
    }
    let request = NativeDashboardQueryRefresh {
        epoch: 0,
        board_id: board.to_owned(),
        widget_id: widget.id.clone(),
        workflow_id: widget.workflow_id.clone(),
    };
    let press = move |state: &mut AppState| state.refresh_query_chart(request.clone());
    focused_enter(
        button
            .hover(k.c.hover)
            .child(icon(&ICON_REFRESH, 14.0).color(k.c.text_muted))
            .on_press(press.clone()),
        key,
        move |state: &mut AppState, _| press(state),
    )
}

pub(super) fn failure(state: &AppState, widget: &str, k: &Kit) -> Option<El> {
    let TileState::Failed(error) = state
        .native_dashboard_selection
        .query_refresh
        .widgets
        .get(widget)?
    else {
        return None;
    };
    let message = if *error == Error::PermissionDenied {
        "dashboard.nativeQueryRefreshDenied"
    } else {
        "dashboard.nativeQueryRefreshFailed"
    };
    Some(
        text(t(message))
            .key(format!("dashboard-exact-query-refresh-error-{widget}"))
            .role("status")
            .font(k.ty.body)
            .wrap()
            .color(k.c.danger.fg),
    )
}
