use crate::ui::prelude::*;
use datazen_ui_api::native_dashboard_board_create::Request as NewBoardRequest;
use datazen_ui_api::NativeDashboardBoard;

use crate::{i18n::t, state_def::AppState, types::Section};

#[derive(Clone, Copy)]
pub(super) enum NewBoardNotice {
    Unverified,
    CreatedNotOpened,
}

impl NewBoardNotice {
    pub(super) fn message(self) -> &'static str {
        match self {
            Self::Unverified => "dashboard.nativeNewPanelUnverified",
            Self::CreatedNotOpened => "dashboard.nativeNewPanelNotOpened",
        }
    }
}

impl AppState {
    fn current_new_board_origin(
        &self,
        boards: &[NativeDashboardBoard],
    ) -> Option<NativeDashboardBoard> {
        let selection = &self.dashboard.native_dashboard_selection;
        if self.active != Section::Dashboards
            || boards.is_empty()
            || !self.desktop.supports_native_dashboard_board_create()
            || self.dashboard.dashboard_report_open
            || selection.new_board_notice.is_some()
            || selection.widget_edit.is_open()
            || selection.rename.is_active()
            || selection.expanded.is_some()
            || selection.deletion.has_prompt()
            || selection.query_refresh.has_pending()
            || self.dashboard.widget_bars.values().any(|bars| bars.loading)
            || self.connection.connection_dialog_open
            || self.connection.connection_rename.is_some()
            || self.connection.import_dialog_open
            || self.wapp.install_wapp_open
            || self.wapp.wapp_remove_request.is_some()
            || self.workflow.workflow_confirm_request.is_some()
            || self.global_query_history_active()
            || super::super::native_attach::active(self)
        {
            return None;
        }
        let active = selection
            .board
            .as_deref()
            .or_else(|| boards.first().map(|board| board.id.as_str()))?;
        let mut matching = boards.iter().filter(|board| board.id == active);
        let current = matching.next()?;
        if matching.next().is_some() {
            return None;
        }
        self.desktop
            .read_native_dashboard(active)
            .ok()
            .flatten()
            .filter(|report| &report.board == current)
            .map(|report| report.board)
    }

    fn create_elected_dashboard_board(
        &mut self,
        expected: &NativeDashboardBoard,
        name: &str,
        tx: &mut Tx,
    ) {
        let Ok(before) = self.desktop.list_native_dashboard_boards() else {
            return;
        };
        if self.current_new_board_origin(&before).as_ref() != Some(expected) {
            return;
        }
        let created = match self.desktop.create_native_dashboard_board(NewBoardRequest {
            expected: expected.clone(),
            name: name.to_owned(),
        }) {
            Ok(board) => board,
            Err(_) => {
                self.dashboard.native_dashboard_selection.new_board_notice = Some(NewBoardNotice::Unverified);
                return;
            }
        };
        let verified = !before.iter().any(|board| board.id == created.id)
            && self
                .desktop
                .list_native_dashboard_boards()
                .ok()
                .is_some_and(|boards| {
                    let mut matching = boards.iter().filter(|board| board.id == created.id);
                    matching.next() == Some(&created) && matching.next().is_none()
                })
            && self
                .desktop
                .read_native_dashboard(&created.id)
                .ok()
                .flatten()
                .is_some_and(|report| report.board == created && report.widgets.is_empty());
        if !verified {
            self.dashboard.native_dashboard_selection.new_board_notice =
                Some(NewBoardNotice::CreatedNotOpened);
            return;
        }
        let key = format!("dashboard-exact-board-{}", created.id);
        self.dashboard.native_dashboard_selection.history.close();
        self.dashboard.native_dashboard_selection
            .workflow_widget
            .close_presentations();
        self.dashboard.native_dashboard_selection.board = Some(created.id);
        tx.scroll_into_view_in(super::super::native_selected::TAB_STRIP, key.clone());
        if tx.by_keys() && tx.focused() == Some(super::super::native_selected::NEW_BOARD) {
            tx.focus(key, true);
        }
    }
}

pub(in crate::views) fn new_board_action(
    state: &AppState,
    k: &Kit,
    boards: &[NativeDashboardBoard],
) -> Option<El> {
    let expected = state.current_new_board_origin(boards)?;
    let name = t("dashboard.newPanel").to_owned();
    Some(
        crate::ui::button::regular(name.clone(), ButtonVariant::Ghost)
            .icon(&crate::icons::ICON_PLUS)
            .on_press(move |state: &mut AppState, tx: &mut rune::Tx| {
                state.create_elected_dashboard_board(&expected, &name, tx)
            })
            .build_keyed(k, super::super::native_selected::NEW_BOARD),
    )
}
