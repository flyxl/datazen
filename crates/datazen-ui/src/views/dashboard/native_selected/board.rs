//! Selection is a preference. Commands requiring a unique catalog entry
//! must check it before consulting the underlying report or workflow.
use super::{t, AppState, NativeDashboardBoard, NativeDashboardWidgetIdentity, Selection};
use datazen_ui_api::{NativeDashboardCatalogError, NativeDashboardReadback, NativeDashboardWidgetSource};
use crate::types::Section;

pub(in crate::views) enum DashboardRoute {
    Exact(Option<NativeDashboardReadback>),
    FirstBoard,
    DefaultReport(NativeDashboardReadback),
    EarlierAdapter(Option<NativeDashboardBoard>),
    Error(String),
}

impl Selection {
    /// Only a missing preference defaults to the first listed board. An
    /// explicit but stale ID must not redirect an operation to another board.
    pub(in crate::views::dashboard) fn selected_id<'a>(
        &'a self,
        boards: &'a [NativeDashboardBoard],
    ) -> Option<&'a str> {
        self.board
            .as_deref()
            .or_else(|| boards.first().map(|board| board.id.as_str()))
    }

    pub(in crate::views::dashboard) fn unique_board<'a>(
        &self,
        boards: &'a [NativeDashboardBoard],
    ) -> Option<&'a NativeDashboardBoard> {
        let id = self.selected_id(boards)?;
        let mut matches = boards.iter().filter(|board| board.id == id);
        let board = matches.next()?;
        matches.next().is_none().then_some(board)
    }

    pub(in crate::views::dashboard) fn owns_board(
        &self,
        boards: &[NativeDashboardBoard],
        id: &str,
    ) -> bool {
        self.unique_board(boards)
            .is_some_and(|board| board.id == id)
    }
}

impl AppState {
    pub(crate) fn uses_exact_dashboard_route(&self) -> bool {
        !self.desktop.dashboard_read_only()
            && matches!(self.dashboard_route(), DashboardRoute::Exact(_))
    }

    pub(in crate::views) fn dashboard_route(&self) -> DashboardRoute {
        use DashboardRoute::*;
        if self.native_dashboard_selection.board.is_some() {
            return Exact(None);
        }
        let board = match self.desktop.native_dashboard_board() {
            Ok(Some(board)) => board,
            Ok(None) => return FirstBoard,
            Err(_) if self.desktop.list_native_dashboard_boards().is_ok() => return Exact(None),
            Err(error) if error == datazen_ui_api::DESKTOP_NOT_IMPLEMENTED => {
                return EarlierAdapter(None)
            }
            Err(error) => return Error(error),
        };
        // Keep the singleton layout for the default's old SQL charts, but
        // draw it from the very snapshot that qualifies this route.
        match self.desktop.read_native_dashboard(&board.id) {
            Ok(Some(readback)) if readback.board.id == board.id => {
                if readback.widgets.iter().all(|widget| {
                    matches!(widget.source, NativeDashboardWidgetSource::LegacyDefaultChart { .. })
                }) {
                    DefaultReport(readback)
                } else {
                    Exact(Some(readback))
                }
            }
            Ok(_) => Exact(None),
            Err(_) if self.desktop.list_native_dashboard_boards().is_ok() => Exact(None),
            Err(NativeDashboardCatalogError::Unsupported) => EarlierAdapter(Some(board)),
            Err(_) => Error(t("dashboard.nativeCatalogError").to_owned()),
        }
    }

    /// A saved preference can be shown without reloading the catalog. It
    /// never grants authority to edit a widget or reuse its saved result.
    pub(in crate::views::dashboard) fn preferred_dashboard_id(&self) -> Option<String> {
        self.native_dashboard_selection.board.clone().or_else(|| {
            Some(
                self.desktop
                    .list_native_dashboard_boards()
                    .ok()?
                    .into_iter()
                    .next()?
                    .id,
            )
        })
    }

    /// Check selection only. The caller must still verify its own scope or ticket.
    pub(in crate::views::dashboard) fn dashboard_selected(&self, id: &str) -> bool {
        self.desktop
            .list_native_dashboard_boards()
            .is_ok_and(|boards| self.native_dashboard_selection.selected_id(&boards) == Some(id))
    }

    pub(in crate::views::dashboard) fn owns_dashboard(&self, id: &str) -> bool {
        self.desktop
            .list_native_dashboard_boards()
            .is_ok_and(|boards| self.native_dashboard_selection.owns_board(&boards, id))
    }

    fn dashboard_snapshot(&self, id: &str) -> Option<NativeDashboardReadback> {
        self.desktop
            .read_native_dashboard(id)
            .ok()?
            .filter(|report| report.board.id == id)
    }

    /// Legacy display and refresh need membership as well as selection.
    pub(in crate::views::dashboard) fn listed_dashboard(
        &self,
        id: &str,
    ) -> Option<NativeDashboardReadback> {
        let boards = self.desktop.list_native_dashboard_boards().ok()?;
        if self.native_dashboard_selection.selected_id(&boards) != Some(id)
            || !boards.iter().any(|b| b.id == id)
        {
            return None;
        }
        self.dashboard_snapshot(id)
    }

    /// Edits and saved results require an unambiguous board and exactly
    /// one matching widget. Each caller defines the full identity it owns.
    pub(in crate::views::dashboard) fn owned_dashboard_widget(
        &self,
        id: &str,
        matches: impl Fn(&NativeDashboardWidgetIdentity) -> bool,
    ) -> Option<NativeDashboardWidgetIdentity> {
        if !self.owns_dashboard(id) {
            return None;
        }
        let mut widgets = self
            .dashboard_snapshot(id)?
            .widgets
            .into_iter()
            .filter(matches);
        let widget = widgets.next()?;
        widgets.next().is_none().then_some(widget)
    }
}

impl AppState {
    pub(crate) fn select_exact_dashboard(&mut self, id: &str) {
        self.retire_dashboard_sql_drawer();
        if !self.native_dashboard_selection.rename.owns(id) {
            self.retire_native_dashboard_rename();
        }
        self.retire_native_dashboard_delete();
        self.retire_exact_dashboard_chart();
        self.native_dashboard_selection.new_board_notice = None;
        self.native_legacy_report_runs.retire();
        self.native_dashboard_selection.board = Some(id.to_owned());
        self.select(Section::Dashboards);
    }

    pub(super) fn activate_elected_dashboard_tab(&mut self, id: &str) {
        if self.active != Section::Dashboards {
            return;
        }
        let Ok(boards) = self.desktop.list_native_dashboard_boards() else {
            return;
        };
        let mut matching = boards.iter().filter(|board| board.id == id);
        if matching.next().is_some() && matching.next().is_none() {
            self.select_exact_dashboard(id);
        }
    }

    pub(in crate::views::dashboard) fn native_dashboard_rename_available(&self) -> bool {
        let selection = &self.native_dashboard_selection;
        self.active == Section::Dashboards
            && !self.dashboard_report_open
            && !selection.widget_edit.is_open()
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
            && !super::super::native_attach::active(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selection_does_not_grant_ownership_of_missing_or_duplicate_boards() {
        let mut selection = Selection::default();
        let boards = ["first", "second", "second"].map(|id| NativeDashboardBoard {
            id: id.into(),
            name: id.into(),
        });
        assert!(selection.selected_id(&[]).is_none());
        assert!(selection.owns_board(&boards, "first"));
        assert!(!selection.owns_board(&boards, "second"));
        selection.board = Some("second".into());
        assert_eq!(selection.selected_id(&boards), Some("second"));
        assert!(!selection.owns_board(&boards, "second"));
        assert!(selection.owns_board(&boards[..2], "second"));
        assert_eq!(selection.selected_id(&boards[..1]), Some("second"));
        assert!(selection.unique_board(&boards[..1]).is_none());
        assert!(!selection.owns_board(&boards[..1], "first"));
        selection.board = None;
        assert_eq!(selection.selected_id(&boards[1..]), Some("second"));
        assert!(selection.unique_board(&boards[1..]).is_none());
    }
}
