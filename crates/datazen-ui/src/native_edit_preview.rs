//! Read-only live plan preview and explicit confirmation for one staged cell batch.
use crate::{
    i18n::t,
    state_def::AppState,
    types::{Section, TableView},
    ui::confirm_dialog::ConfirmDialog,
    views::pending_plan_dialog::{ChangeWarning, PlannedStatement, RowChangePlanVm},
};
use datazen_ui_api::{AdapterJob, CellEditBatch, CellEditPreview, CellEditReview};
use rune::{El, Tx};

const COMMIT_BUTTON: &str = "commit-staged";
const COMMIT_DIALOG: &str = "table-commit-confirm";
const COMMIT_CLOSE: &str = "table-commit-confirm-close";

struct Request {
    nonce: u32,
    generation: u32,
    tab: Option<u32>,
    opener: &'static str,
    ring: bool,
    batch: CellEditBatch,
}

struct Ready {
    request: Request,
    review: CellEditReview,
    dialog: RowChangePlanVm,
    open: bool,
}

#[derive(Default)]
pub(crate) struct NativeEditPreview {
    nonce: u32,
    pending: Option<Request>,
    ready: Option<Ready>,
    confirmation: Option<Request>,
    committing: Option<u32>,
    auto_commit_after_preview: Option<u32>,
    pub(super) row_deletion: Option<crate::native_row_deletion::Deletion>,
    error: Option<(u32, String)>,
    refocus: Option<(u32, &'static str, bool)>,
}

impl NativeEditPreview {
    pub(crate) fn blocks_session_close(&self) -> bool {
        self.row_deletion.is_some()
            || self.pending.is_some()
            || self.confirmation.is_some()
            || self.ready.as_ref().is_some_and(|ready| ready.open)
            || self.committing.is_some()
    }
}

impl AppState {
    fn owns_edit_preview(&self, request: &Request) -> bool {
        self.active == Section::Workspace
            && self.table_view == TableView::Data
            && self.read_generation == request.generation
            && self.tabs.selected().map(|tab| tab.id) == request.tab
            && self.selected_table().as_deref() == Some(request.batch.table.as_str())
            && self.table_loading.is_none()
            && self.connect_loading.is_none()
            && self.grid.read_only_reason().is_none()
    }

    fn matches_edit_preview(&self, request: &Request) -> bool {
        self.owns_edit_preview(request)
            && !self.grid.is_editing()
            && self.grid.commit_batch().as_ref() == Some(&request.batch)
    }

    pub(crate) fn request_table_commit(&mut self, tx: &mut Tx) {
        self.request_table_commit_from(COMMIT_BUTTON, tx);
    }

    pub(crate) fn request_pending_table_commit(&mut self, tx: &mut Tx) {
        self.request_table_commit_from(
            crate::views::table_pending_changes_bar::PENDING_COMMIT_KEY,
            tx,
        );
    }

    fn request_table_commit_from(&mut self, opener: &'static str, tx: &mut Tx) {
        if self.edit_preview.confirmation.is_some()
            || self.commit_loading.is_some()
            || self.grid.dirty_cells() == 0
            || self.cell_preview_loading()
            || self.open_cell_preview().is_some()
        {
            return;
        }
        let Some(batch) = self.grid.commit_batch() else {
            return;
        };
        self.edit_preview.nonce = self.edit_preview.nonce.wrapping_add(1);
        let request = Request {
            nonce: self.edit_preview.nonce,
            generation: self.read_generation,
            tab: self.tabs.selected().map(|tab| tab.id),
            opener,
            ring: tx.by_keys() || tx.focus_visible(),
            batch,
        };
        if self.matches_edit_preview(&request) {
            self.edit_preview.confirmation = Some(request);
            tx.focus(COMMIT_CLOSE, tx.by_keys());
        }
    }

    pub(crate) fn table_commit_confirmation_active(&self) -> bool {
        self.edit_preview
            .confirmation
            .as_ref()
            .is_some_and(|request| self.matches_edit_preview(request))
    }

    pub(crate) fn mount_table_commit_confirmation(&self, dark: bool, layer: &mut Vec<El>) {
        let Some(request) = self
            .edit_preview
            .confirmation
            .as_ref()
            .filter(|request| self.matches_edit_preview(request))
        else {
            return;
        };
        let deletes = request
            .batch
            .rows
            .iter()
            .filter(|row| row.delete_originals.is_some())
            .count();
        let updates = request.batch.rows.len() - deletes;
        let message = t("tableData.confirmCommit")
            .replace("{updates}", &updates.to_string())
            .replace("{deletes}", &deletes.to_string());
        let title = t("tableData.commit");
        let nonce = request.nonce;
        ConfirmDialog::new(COMMIT_DIALOG, title, &message)
            .desktop_warning_style()
            .confirm_label(title)
            .on_cancel_tx(move |state: &mut Self, tx| state.answer_table_commit(nonce, false, tx))
            .on_confirm_tx(move |state: &mut Self, tx| state.answer_table_commit(nonce, true, tx))
            .build(dark, layer);
    }

    fn answer_table_commit(&mut self, nonce: u32, confirmed: bool, tx: &mut Tx) {
        if self
            .edit_preview
            .confirmation
            .as_ref()
            .map(|request| request.nonce)
            != Some(nonce)
        {
            return;
        }
        let Some(request) = self.edit_preview.confirmation.take() else {
            return;
        };
        if !self.matches_edit_preview(&request) {
            return;
        }
        if confirmed {
            if request
                .batch
                .rows
                .iter()
                .any(|row| row.delete_originals.is_some())
                && !self.edit_preview.ready.as_ref().is_some_and(|ready| {
                    !ready.open
                        && ready.request.batch == request.batch
                        && self.owns_edit_preview(&ready.request)
                })
            {
                self.start_cell_preview(request.opener, tx.by_keys() || tx.focus_visible());
                self.edit_preview.auto_commit_after_preview = self
                    .edit_preview
                    .pending
                    .as_ref()
                    .map(|pending| pending.nonce);
            } else {
                self.commit_staged_edits();
            }
        }
        tx.return_focus(
            request.opener,
            request.ring || tx.by_keys() || tx.focus_visible(),
        );
    }

    pub(crate) fn request_cell_preview(&mut self, tx: &mut rune::Tx) {
        self.start_cell_preview("pending-preview", tx.by_keys() || tx.focus_visible());
    }

    pub(crate) fn request_cell_preview_unfocused(&mut self) {
        self.start_cell_preview("pending-preview", false);
    }

    fn start_cell_preview(&mut self, opener: &'static str, ring: bool) {
        if self.commit_loading.is_some()
            || self.table_loading.is_some()
            || self.connect_loading.is_some()
            || self.grid.is_editing()
            || self.grid.read_only_reason().is_some()
            || !self.desktop.supports_native_cell_preview()
        {
            return;
        }
        let Some(batch) = self.grid.commit_batch() else {
            return;
        };
        if self
            .edit_preview
            .pending
            .as_ref()
            .is_some_and(|p| self.matches_edit_preview(p))
        {
            return;
        }
        self.edit_preview.nonce = self.edit_preview.nonce.wrapping_add(1);
        let request = Request {
            nonce: self.edit_preview.nonce,
            generation: self.read_generation,
            tab: self.tabs.selected().map(|tab| tab.id),
            opener,
            ring,
            batch,
        };
        self.edit_preview.ready = None;
        self.edit_preview.error = None;
        self.edit_preview.refocus = None;
        if self.desktop.begin_job(AdapterJob::PreviewCells {
            nonce: request.nonce,
            generation: request.generation,
            batch: request.batch.clone(),
        }) {
            self.edit_preview.pending = Some(request);
        } else {
            self.edit_preview.pending = None;
            self.edit_preview.error = Some((
                request.generation,
                "Could not start the edit preview.".into(),
            ));
        }
    }

    pub(crate) fn deliver_cell_preview(
        &mut self,
        nonce: u32,
        result: Result<CellEditPreview, String>,
    ) {
        let auto_commit = self.edit_preview.auto_commit_after_preview == Some(nonce);
        if auto_commit {
            self.edit_preview.auto_commit_after_preview = None;
        }
        if self
            .edit_preview
            .pending
            .as_ref()
            .is_none_or(|p| p.nonce != nonce)
        {
            return;
        }
        let Some(request) = self.edit_preview.pending.take() else {
            return;
        };
        if !self.matches_edit_preview(&request) || self.commit_loading.is_some() {
            return;
        }
        let preview = match result {
            Ok(preview) => preview,
            Err(error) => {
                self.edit_preview.error = Some((request.generation, error));
                self.edit_preview.refocus =
                    Some((request.generation, request.opener, request.ring));
                return;
            }
        };
        let dialog = RowChangePlanVm {
            fingerprint: preview.plan_fingerprint,
            table: request.batch.table.clone(),
            updates: preview
                .updates
                .into_iter()
                .map(|(sql_template, parameter_summary)| PlannedStatement {
                    sql_template,
                    parameter_summary,
                })
                .collect(),
            deletes: preview
                .deletes
                .into_iter()
                .map(|(sql_template, parameter_summary)| PlannedStatement {
                    sql_template,
                    parameter_summary,
                })
                .collect(),
            warnings: preview
                .warnings
                .into_iter()
                .map(|(code, message)| ChangeWarning { code, message })
                .collect(),
            ..Default::default()
        };
        self.edit_preview.ready = Some(Ready {
            request,
            review: preview.review,
            dialog,
            open: !auto_commit,
        });
        if auto_commit {
            self.try_commit_reviewed_cells();
        }
    }

    pub(crate) fn active_cell_preview(&self) -> Option<&RowChangePlanVm> {
        self.open_cell_preview().map(|ready| &ready.dialog)
    }

    fn open_cell_preview(&self) -> Option<&Ready> {
        let ready = self.edit_preview.ready.as_ref()?;
        (ready.open && self.commit_loading.is_none() && self.matches_edit_preview(&ready.request))
            .then_some(ready)
    }

    pub(crate) fn cell_preview_loading(&self) -> bool {
        self.edit_preview
            .pending
            .as_ref()
            .is_some_and(|request| self.matches_edit_preview(request))
    }

    pub(crate) fn active_cell_preview_error(&self) -> Option<&str> {
        self.edit_preview
            .error
            .as_ref()
            .and_then(|(generation, error)| {
                (*generation == self.read_generation).then_some(error.as_str())
            })
    }

    pub(crate) fn restore_pending_cell_preview_focus(&mut self, tx: &mut rune::Tx) {
        if self.edit_preview.confirmation.is_some() && !self.table_commit_confirmation_active() {
            self.edit_preview.confirmation = None;
        }
        if self
            .edit_preview
            .ready
            .as_ref()
            .is_some_and(|ready| !self.owns_edit_preview(&ready.request))
        {
            self.edit_preview.ready = None;
        }
        if self
            .edit_preview
            .pending
            .as_ref()
            .is_some_and(|request| !self.matches_edit_preview(request))
        {
            self.edit_preview.pending = None;
        }
        if let Some((generation, opener, ring)) = self.edit_preview.refocus.take() {
            if self.active == Section::Workspace
                && self.table_view == TableView::Data
                && self.read_generation == generation
                && tx.focused().is_none()
            {
                tx.return_focus(opener, ring);
            }
        }
    }

    pub(crate) fn mount_cell_preview(&self, dark: bool, layer: &mut Vec<rune::El>) {
        let Some(ready) = self.open_cell_preview() else {
            return;
        };
        let nonce = ready.request.nonce;
        let opener = ready.request.opener;
        let ring = ready.request.ring;
        crate::views::pending_plan_dialog::mount(
            &ready.dialog,
            nonce.into(),
            dark,
            layer,
            move |state: &mut AppState, tx| {
                if let Some(ready) = state
                    .edit_preview
                    .ready
                    .as_mut()
                    .filter(|ready| ready.open && ready.request.nonce == nonce)
                {
                    ready.open = false;
                    tx.return_focus(opener, ring || tx.by_keys() || tx.focus_visible());
                }
            },
        );
    }

    /// When a user chooses Commit after review, dispatch the exact reviewed
    /// batch. Cancellation only closes the preview and never starts a write.
    pub(crate) fn try_commit_reviewed_cells(&mut self) -> bool {
        if self.commit_loading.is_some()
            || self.cell_preview_loading()
            || self.open_cell_preview().is_some()
        {
            return true;
        }
        let Some(ready) = self.edit_preview.ready.take() else {
            return false;
        };
        if !self.owns_edit_preview(&ready.request) {
            return false;
        }
        let generation = ready.request.generation;
        if !self.matches_edit_preview(&ready.request)
            || (ready.dialog.updates.is_empty() && ready.dialog.deletes.is_empty())
        {
            self.edit_preview.ready = Some(ready);
            self.edit_preview.error = Some((
                generation,
                "The staged changes changed. Preview them again before saving.".into(),
            ));
            return true;
        }
        if self.desktop.begin_job(AdapterJob::CommitReviewedCells {
            generation,
            batch: ready.request.batch.clone(),
            review: ready.review.clone(),
        }) {
            self.edit_preview.error = None;
            self.commit_loading = Some(generation);
            self.edit_preview.committing = Some(generation);
        } else {
            self.edit_preview.ready = Some(ready);
            self.edit_preview.error =
                Some((generation, "Could not start the reviewed commit.".into()));
        }
        true
    }

    pub(crate) fn finish_reviewed_commit(&mut self, generation: u32, count: &Result<u32, String>) {
        if self.edit_preview.committing != Some(generation) {
            return;
        }
        self.edit_preview.committing = None;
        if let Err(error) = count {
            self.edit_preview.error = Some((generation, error.clone()));
        }
    }
}
