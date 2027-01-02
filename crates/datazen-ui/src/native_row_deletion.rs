use crate::ui::typography::styled_text;
use crate::{i18n::t, ui::confirm_dialog::ConfirmDialog, AppState};
use datazen_ui_api::RowEdit;
use rune::{Color, El, TextStyle, Tx};

const ACTION: &str = "table-delete-row";
const DIALOG: &str = "table-delete-row-confirm";

pub(super) struct Deletion {
    generation: u32,
    tab: u32,
    rows: Vec<RowEdit>,
    opener: &'static str,
    ring: bool,
}

impl AppState {
    fn row_deletion_tab(&self) -> Option<u32> {
        if self.active != crate::types::Section::Workspace
            || self.table.table_view != crate::types::TableView::Data
            || self.selected_bound_table().is_some()
            || self.table.table_loading.is_some()
            || self.connection.connect_loading.is_some()
            || self.table.commit_loading.is_some()
            || self.table_commit_confirmation_active()
            || self.cell_preview_loading()
            || self.active_cell_preview().is_some()
            || !self.desktop.supports_native_cell_preview()
            || self.selected_table().as_deref() != Some(self.table.active.grid.table_label())
        {
            return None;
        }
        self.tabs.selected().map(|tab| tab.id)
    }

    fn owns_row_deletion(&self, deletion: &Deletion) -> bool {
        self.table.read_generation == deletion.generation
            && self.row_deletion_tab() == Some(deletion.tab)
            && self.table.active.grid.matches_row_deletion(&deletion.rows)
    }

    pub(crate) fn request_native_row_deletion(
        &mut self,
        opener: &'static str,
        tx: &mut Tx,
    ) -> bool {
        let Some(tab) = self.row_deletion_tab() else {
            return false;
        };
        let Some(candidates) = self.table.active.grid.deletion_candidates() else {
            return false;
        };
        if self.table.edit_preview.row_deletion.is_some() {
            return false;
        }
        if self.desktop.read_native_confirm_row_delete() == Ok(false) {
            return self.table.active.grid.stage_row_deletions(candidates);
        }
        self.table.edit_preview.row_deletion = Some(Deletion {
            generation: self.table.read_generation,
            tab,
            rows: candidates,
            opener,
            ring: tx.by_keys() || tx.focus_visible(),
        });
        tx.focus("table-delete-row-confirm-close", tx.by_keys());
        true
    }

    pub(crate) fn native_row_deletion_active(&self) -> bool {
        self.table.edit_preview
            .row_deletion
            .as_ref()
            .is_some_and(|ask| self.owns_row_deletion(ask))
    }

    pub(crate) fn mount_native_row_deletion(&self, dark: bool, layer: &mut Vec<El>) -> bool {
        let Some(ask) = self
            .table.edit_preview
            .row_deletion
            .as_ref()
            .filter(|ask| self.owns_row_deletion(ask))
        else {
            return false;
        };
        let message =
            t("dataTable.confirmDeleteRows").replace("{count}", &ask.rows.len().to_string());
        ConfirmDialog::new(DIALOG, t("dataTable.deleteRow"), &message)
            .desktop_warning_style()
            .on_cancel_tx(|state: &mut Self, tx| state.answer_row_deletion(false, tx))
            .on_confirm_tx(|state: &mut Self, tx| state.answer_row_deletion(true, tx))
            .build(dark, layer);
        true
    }

    pub(crate) fn retire_stale_row_deletion(&mut self) {
        if !self.native_row_deletion_active() {
            self.table.edit_preview.row_deletion = None;
        }
    }

    fn answer_row_deletion(&mut self, confirmed: bool, tx: &mut Tx) {
        let Some(ask) = self.table.edit_preview.row_deletion.take() else {
            return;
        };
        if !self.owns_row_deletion(&ask) {
            return;
        }
        if confirmed {
            self.table.active.grid.stage_row_deletions(ask.rows);
        }
        tx.return_focus(ask.opener, ask.ring);
    }

    fn toggle_row_deletion(&mut self, tx: &mut Tx) {
        if self.row_deletion_tab().is_some() {
            if let Some(rows) = self.table.active.grid.selected_row_indices() {
                if !rows.is_empty()
                    && rows
                        .iter()
                        .all(|&row| self.table.active.grid.has_staged_row_deletion(row))
                {
                    for row in rows {
                        self.table.active.grid.unstage_row_deletion(row);
                    }
                    return;
                }
            } else if let Some(row) = self.table.active.grid.selected_row() {
                if self.table.active.grid.has_staged_row_deletion(row) {
                    self.table.active.grid.unstage_row_deletion(row);
                    return;
                }
            }
        }
        self.request_native_row_deletion(ACTION, tx);
    }
}

pub(crate) fn button(state: &AppState, ink: Color) -> Option<El> {
    state.row_deletion_tab()?;
    let all_selected_deleted = state.table.active.grid.selected_row_indices().is_some_and(|rows| {
        !rows.is_empty()
            && rows
                .iter()
                .all(|&row| state.table.active.grid.has_staged_row_deletion(row))
    });
    let selected_deleted = state
        .table.active.grid
        .selected_row()
        .is_some_and(|row| state.table.active.grid.has_staged_row_deletion(row));
    let label = if all_selected_deleted || selected_deleted {
        t("tableData.restoreRow")
    } else {
        if !state.table.active.grid.can_delete_selection() {
            return None;
        }
        t("dataTable.deleteRow")
    };
    let button = crate::ui::button::action(ACTION, label)
        .radius(crate::ui::BUTTON_RADIUS)
        .h(24.0)
        .px(8.0)
        .center_y()
        .child(styled_text(label, TextStyle::new(12.0, 400.0), ink))
        .on_press(AppState::toggle_row_deletion);
    Some(crate::ui::dialog::focused_enter(
        button,
        ACTION.into(),
        AppState::toggle_row_deletion,
    ))
}
