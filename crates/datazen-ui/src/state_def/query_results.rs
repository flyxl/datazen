//! SQL result state owned by its editor, independently of the mounted view.

use rune::TextEdit;

use super::QueryResultTab;
use crate::{
    components::data_table::{data_export_dialog::DataExportVm, detail_panel::DetailPanelState},
    data_grid::{DataGrid, FindQuery},
    types::ResultView,
};

#[derive(Default)]
pub(crate) struct ResultFind {
    pub(crate) input: TextEdit,
    pub(crate) replacement: TextEdit,
    pub(crate) owner: Option<(u32, u32)>,
    pub(crate) query: FindQuery,
    pub(crate) column_open: bool,
    pub(crate) operator_open: bool,
}

#[derive(Default)]
pub(crate) struct QueryDetail {
    pub(crate) panel: DetailPanelState,
    pub(crate) detached_input: DetailPanelState,
    pub(crate) epoch: u64,
}

impl QueryDetail {
    pub(crate) fn reset(&mut self) {
        self.epoch = self.epoch.saturating_add(1);
        self.panel = DetailPanelState::default();
        self.detached_input = DetailPanelState::default();
    }
}

/// The same state is mounted for the active editor or retained for a parked
/// editor; the grid/edits and overlays are never mirrored in AppState.
#[derive(Default)]
pub struct QueryResultSession {
    pub tabs: Vec<QueryResultTab>,
    pub selected: Option<u32>,
    /// The selected statement's grid; other grids are on their result tabs.
    pub grid: Option<DataGrid>,
    pub view: ResultView,
    pub focused: bool,
    pub notice: Option<String>,
    pub(crate) find: ResultFind,
    pub(crate) export_dialog: Option<u32>,
    pub(crate) export_form: DataExportVm,
    pub(crate) edit_input: TextEdit,
    pub(crate) detail: QueryDetail,
}

impl QueryResultSession {
    pub(crate) fn selected(&self) -> Option<&QueryResultTab> {
        let id = self.selected?;
        self.tabs.iter().find(|tab| tab.id == id)
    }

    pub(crate) fn selected_mut(&mut self) -> Option<&mut QueryResultTab> {
        let id = self.selected?;
        self.tabs.iter_mut().find(|tab| tab.id == id)
    }

    pub(crate) fn reset_find(&mut self) {
        self.find = ResultFind::default();
        if let Some(grid) = &mut self.grid {
            if grid.result_row_filter().is_some() {
                grid.set_result_row_filter(&self.find.query);
            } else if !grid.find_needle().is_empty() {
                grid.set_find_needle("");
            }
        }
    }

    pub(crate) fn dismiss_overlays(&mut self) {
        self.reset_find();
        self.export_dialog = None;
        self.detail.reset();
    }

    pub(crate) fn park_selected_grid(&mut self) {
        self.dismiss_overlays();
        let grid = self.grid.take();
        if let Some(tab) = self.selected_mut() {
            tab.dismiss_overlays();
            tab.grid = grid;
        } else {
            self.grid = grid;
        }
    }

    pub(crate) fn restore_selected_grid(&mut self) {
        self.grid = self.selected_mut().and_then(|tab| tab.grid.take());
    }

    pub(crate) fn select(&mut self, id: u32) -> bool {
        if !self.tabs.iter().any(|tab| tab.id == id) {
            return false;
        }
        if self.selected != Some(id) {
            self.park_selected_grid();
            self.selected = Some(id);
            self.restore_selected_grid();
        }
        self.focused = false;
        true
    }
}
