use std::collections::{BTreeMap, BTreeSet};

use datazen_ui_api::{
    native_data_sync::{
        ApplyResult, Comparison, Operation, Page, Preview, Request, Response, TableEditorMetadata,
        TablePair, PAGE_SIZE,
    },
    native_transfer_scope::SourceSelection,
    AdapterJob, DataSyncExecutionOutcome,
};

use crate::{i18n::t, native_transfer_state::MigrationStep, state_def::AppState};
use rune::Tx;

#[derive(Default)]
pub(crate) struct FormalSync {
    pub comparison: Option<Comparison>,
    pub page: Option<Page>,
    pub preview: Option<Preview>,
    pub result: Option<ApplyResult>,
    pub selected: BTreeSet<usize>,
    pub table: Option<String>,
    pub filter: Option<Operation>,
    pub sql_filter: Option<Operation>,
    pub table_search: rune::TextEdit,
    pub operation_error: Option<OperationError>,
    pub scope_table: Option<TablePair>,
    pub scope_metadata: Option<TableEditorMetadata>,
    pub conflict_open: bool,
    pub enable_delete_open: bool,
    delete_review: Option<String>,
    pub cancel_requested: bool,
    focus_result: bool,
    epoch: u64,
    pending: Option<RequestKind>,
}

pub(crate) struct OperationError {
    pub epoch: u64,
    pub message: String,
    focus: String,
}

enum RequestKind {
    Inspect(TablePair),
    Compare,
    Page {
        table: String,
        filter: Option<Operation>,
    },
    Preview,
    Apply,
    Discard,
}

impl FormalSync {
    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }

    pub fn applying(&self) -> bool {
        matches!(self.pending, Some(RequestKind::Apply))
    }

    pub fn awaiting_delete_approval(&self) -> bool {
        self.delete_review.is_some()
    }

    fn current_page(&self) -> Option<&Page> {
        let page = self.page.as_ref()?;
        let comparison = self.comparison.as_ref()?;
        (page.plan == comparison.plan && Some(&page.table) == self.table.as_ref()).then_some(page)
    }

    fn invalidate_preview(&mut self) {
        self.preview = None;
        self.delete_review = None;
    }

    fn show_error(&mut self, message: String, focus: impl Into<String>) {
        self.operation_error = Some(OperationError {
            epoch: self.epoch,
            message,
            focus: focus.into(),
        });
    }

    fn retire_comparison(&mut self) {
        self.comparison = None;
        self.page = None;
        self.selected.clear();
        self.invalidate_preview();
    }
}

impl AppState {
    pub(crate) fn using_formal_sync(&self) -> bool {
        self.desktop.supports_native_data_sync()
            && self
                .native_transfer
                .source
                .catalog
                .as_ref()
                .zip(self.native_transfer.target.catalog.as_ref())
                .is_some_and(|(source, target)| {
                    source.sql_scope.is_some() == target.sql_scope.is_some()
                })
    }

    pub(crate) fn formal_sync_ready(&self) -> bool {
        self.using_formal_sync()
            && self
                .native_transfer
                .source
                .endpoint()
                .zip(self.native_transfer.target.endpoint())
                .is_some_and(|(source, target)| {
                    source.identity != target.identity
                        || source
                            .sql_scope
                            .as_ref()
                            .and_then(|scope| scope.schema.as_deref())
                            != target
                                .sql_scope
                                .as_ref()
                                .and_then(|scope| scope.schema.as_deref())
                })
    }

    pub(crate) fn reset_formal_sync(&mut self) {
        let form = &mut self.native_transfer.formal_sync;
        *form = FormalSync {
            epoch: form.epoch.wrapping_add(1),
            ..FormalSync::default()
        };
        self.desktop.cancel_native_data_sync();
    }

    pub(crate) fn toggle_formal_sync_scope(&mut self, table: TablePair) {
        let native = &mut self.native_transfer;
        let form = &mut native.formal_sync;
        if form.busy() || native.step != MigrationStep::Objects {
            return;
        }
        if form.scope_table.as_ref() == Some(&table) {
            form.scope_table = None;
            form.operation_error = None;
            return;
        }
        let Some((source, target)) = native.source.endpoint().zip(native.target.endpoint()) else {
            return;
        };
        form.scope_table = Some(table.clone());
        form.operation_error = None;
        if form
            .scope_metadata
            .as_ref()
            .is_some_and(|metadata| metadata.table == table)
        {
            return;
        }
        form.scope_metadata = None;
        self.request_formal_sync(Request::InspectTable {
            source,
            target,
            table,
        });
    }

    pub(crate) fn formal_sync_scope(&self, table: &str) -> Result<SourceSelection, &'static str> {
        let native = &self.native_transfer;
        if let Some(draft) = native.source_selections.get(table) {
            let (_, invalid) = crate::views::data_sync::recordset_editor::set_limit(
                None,
                &draft.range.limit_edit.text,
            );
            if draft.recordset.is_some() && invalid {
                return Err(crate::i18n::t("sync.recordsetLimitInvalid"));
            }
        }
        native.source_selection(table)
    }

    pub(crate) fn compare_formal_sync(&mut self, tables: Vec<TablePair>) {
        if !self.using_formal_sync() {
            self.preview_native_sync();
            return;
        }
        let native = &self.native_transfer;
        let (Some(source), Some(target)) = (native.source.endpoint(), native.target.endpoint())
        else {
            return;
        };
        let options = native.profiles.sync_options.clone();
        let scopes = tables
            .iter()
            .filter_map(|table| match self.formal_sync_scope(&table.source_table) {
                Ok(scope) if scope.has_selection() => Some(Ok((table.source_table.clone(), scope))),
                Ok(_) => None,
                Err(error) => Some(Err(error)),
            })
            .collect::<Result<BTreeMap<_, _>, _>>();
        self.reset_formal_sync();
        let scopes = match scopes {
            Ok(scopes) => scopes,
            Err(error) => {
                self.native_transfer.step = MigrationStep::Objects;
                self.native_transfer
                    .formal_sync
                    .show_error(error.into(), "native-sync-compare");
                return;
            }
        };
        self.request_formal_sync(Request::Compare {
            source,
            target,
            tables,
            scopes,
            options,
        });
    }

    pub(crate) fn page_formal_sync(
        &mut self,
        table: String,
        offset: usize,
        filter: Option<Operation>,
    ) {
        let form = &mut self.native_transfer.formal_sync;
        let Some(comparison) = &form.comparison else {
            return;
        };
        if form.busy() {
            return;
        }
        let plan = comparison.plan.clone();
        self.request_formal_sync(Request::Page {
            plan,
            table,
            offset,
            filter,
        });
    }

    pub(crate) fn step_formal_sync_page(&mut self, forward: bool) {
        let form = &self.native_transfer.formal_sync;
        let Some(page) = &form.page else { return };
        let offset = if forward {
            let offset = page.offset.saturating_add(PAGE_SIZE);
            if offset >= page.total {
                return;
            }
            offset
        } else {
            page.offset.saturating_sub(PAGE_SIZE)
        };
        self.page_formal_sync(page.table.clone(), offset, form.filter);
    }

    pub(crate) fn formal_sync_operation_enabled(&self, operation: Operation) -> bool {
        let options = &self.native_transfer.profiles.sync_options;
        match operation {
            Operation::Insert => options.insert,
            Operation::Update => options.update,
            Operation::Delete => options.delete,
            Operation::Unchanged => false,
        }
    }

    pub(crate) fn toggle_formal_sync_row(
        &mut self,
        plan: &str,
        table: &str,
        id: usize,
        operation: Operation,
    ) {
        if !self.formal_sync_operation_enabled(operation) {
            return;
        }
        let native = &mut self.native_transfer;
        let form = &mut native.formal_sync;
        if native.step != MigrationStep::Compare
            || form.busy()
            || !form.current_page().is_some_and(|page| {
                page.plan == plan
                    && page.table == table
                    && page
                        .rows
                        .iter()
                        .any(|row| row.id == id && row.change.operation == operation)
            })
        {
            return;
        }
        if !form.selected.remove(&id) {
            form.selected.insert(id);
        }
        form.invalidate_preview();
    }

    pub(crate) fn toggle_formal_sync_page_selection(&mut self, operation: Operation) {
        if !self.formal_sync_operation_enabled(operation) {
            return;
        }
        let native = &mut self.native_transfer;
        let form = &mut native.formal_sync;
        if native.step != MigrationStep::Compare || form.busy() {
            return;
        }
        let Some(page) = form.current_page() else {
            return;
        };
        let ids = page
            .rows
            .iter()
            .filter(|row| row.change.operation == operation)
            .map(|row| row.id)
            .collect::<Vec<_>>();
        if ids.iter().all(|id| form.selected.contains(id)) {
            for id in ids {
                form.selected.remove(&id);
            }
        } else {
            form.selected.extend(ids);
        }
        form.invalidate_preview();
    }

    pub(crate) fn preview_formal_sync(&mut self) {
        let form = &mut self.native_transfer.formal_sync;
        let Some(comparison) = &form.comparison else {
            return;
        };
        if form.busy() || form.selected.is_empty() {
            return;
        }
        let request = Request::Preview {
            plan: comparison.plan.clone(),
            rows: form.selected.iter().copied().collect(),
        };
        form.delete_review = None;
        form.sql_filter = None;
        self.request_formal_sync(request);
    }

    pub(crate) fn start_formal_sync_execution(&mut self) {
        let native = &mut self.native_transfer;
        let form = &mut native.formal_sync;
        if native.step != MigrationStep::Preview || form.busy() || form.awaiting_delete_approval() {
            return;
        }
        let Some(preview) = &form.preview else { return };
        if preview.apply_unavailable.is_some() {
            return;
        }
        if preview.deletes > 0 {
            form.delete_review = Some(preview.review.clone());
        } else {
            let request = Request::Apply {
                review: preview.review.clone(),
                confirm_delete: false,
            };
            self.request_formal_sync(request);
        }
    }

    pub(crate) fn dismiss_formal_sync_delete_review(&mut self, tx: &mut Tx) {
        if self
            .native_transfer
            .formal_sync
            .delete_review
            .take()
            .is_some()
        {
            tx.focus("data-sync-execute", true);
        }
    }

    pub(crate) fn confirm_formal_sync_delete_review(&mut self, review: &str, tx: &mut Tx) {
        let native = &self.native_transfer;
        let form = &native.formal_sync;
        if native.step != MigrationStep::Preview
            || form.busy()
            || form.delete_review.as_deref() != Some(review)
            || !form.preview.as_ref().is_some_and(|preview| {
                preview.review == review
                    && preview.deletes > 0
                    && preview.apply_unavailable.is_none()
            })
        {
            return;
        }
        self.dismiss_formal_sync_delete_review(tx);
        self.request_formal_sync(Request::Apply {
            review: review.to_owned(),
            confirm_delete: true,
        });
    }

    pub(crate) fn formal_sync_delete_review(&self) -> Option<&str> {
        self.native_transfer.formal_sync.delete_review.as_deref()
    }

    pub(crate) fn restore_formal_sync_focus(&mut self, tx: &mut Tx) {
        let native = &mut self.native_transfer;
        if std::mem::take(&mut native.formal_sync.focus_result)
            && native.step == MigrationStep::Result
        {
            tx.focus("data-sync-recompare", true);
        }
    }

    pub(crate) fn dismiss_formal_sync_error(&mut self, epoch: u64, tx: &mut Tx) {
        let error = &mut self.native_transfer.formal_sync.operation_error;
        if error.as_ref().is_some_and(|error| error.epoch == epoch) {
            if let Some(error) = error.take() {
                tx.focus(error.focus, true);
            }
        }
    }

    pub(crate) fn cancel_formal_sync_execution(&mut self) {
        let form = &mut self.native_transfer.formal_sync;
        if form.applying() && !form.cancel_requested {
            form.cancel_requested = true;
            self.desktop.cancel_native_data_sync();
        }
    }

    fn request_formal_sync(&mut self, request: Request) {
        let form = &mut self.native_transfer.formal_sync;
        if form.busy() {
            return;
        }
        form.epoch = form.epoch.wrapping_add(1);
        let epoch = form.epoch;
        form.cancel_requested = false;
        form.operation_error = None;
        form.pending = Some(match &request {
            Request::InspectTable { table, .. } => RequestKind::Inspect(table.clone()),
            Request::Compare { .. } => RequestKind::Compare,
            Request::Page { table, filter, .. } => RequestKind::Page {
                table: table.clone(),
                filter: *filter,
            },
            Request::Preview { .. } => {
                form.preview = None;
                RequestKind::Preview
            }
            Request::Apply { .. } => RequestKind::Apply,
            Request::Discard => RequestKind::Discard,
        });
        if !self
            .desktop
            .begin_job(AdapterJob::NativeDataSync { epoch, request })
        {
            self.finish_formal_sync(epoch, Err(t("sync.executionNotStarted").to_owned()));
        }
    }

    pub(crate) fn finish_formal_sync(&mut self, epoch: u64, result: Result<Response, String>) {
        let native = &mut self.native_transfer;
        let form = &mut native.formal_sync;
        if form.epoch != epoch {
            return;
        }
        let Some(request) = form.pending.take() else {
            return;
        };
        form.cancel_requested = false;
        match result {
            Ok(Response::Inspected(metadata)) => {
                if form.scope_table.as_ref() == Some(&metadata.table) {
                    form.scope_metadata = Some(metadata);
                }
            }
            Ok(Response::Compared(comparison)) => {
                form.selected = comparison.default_rows.iter().copied().collect();
                let table = comparison
                    .tables
                    .first()
                    .map(|summary| summary.table.source_table.clone());
                form.comparison = Some(comparison);
                if let Some(table) = table {
                    self.page_formal_sync(table, 0, None);
                }
            }
            Ok(Response::Page(page)) => {
                if let RequestKind::Page { filter, .. } = request {
                    form.filter = filter;
                }
                form.table = Some(page.table.clone());
                form.page = Some(page);
            }
            Ok(Response::Preview(preview)) => form.preview = Some(preview),
            Ok(Response::Applied(result)) => {
                match result.outcome {
                    DataSyncExecutionOutcome::NotStarted => {
                        native.step = MigrationStep::Objects;
                        form.retire_comparison();
                        form.show_error(
                            result
                                .message
                                .clone()
                                .unwrap_or_else(|| t("sync.executionNotStarted").to_owned()),
                            "native-sync-compare",
                        );
                    }
                    DataSyncExecutionOutcome::Unknown => {
                        let mut message = t("sync.executionUnknown").to_owned();
                        if let Some(detail) = &result.message {
                            message.push(' ');
                            message.push_str(detail);
                        }
                        native.step = MigrationStep::Result;
                        form.show_error(message, "data-sync-recompare");
                    }
                    _ => {
                        native.step = MigrationStep::Result;
                        form.focus_result = true;
                    }
                }
                form.result = Some(result);
            }
            Ok(Response::Discarded) => {}
            Err(error) => {
                let focus = match request {
                    RequestKind::Inspect(table) => {
                        form.scope_table = None;
                        format!(
                            "data-sync-mapping-row-{}->{}-data-sync-source-filter",
                            table.source_table, table.target_table
                        )
                    }
                    RequestKind::Compare => {
                        native.step = MigrationStep::Objects;
                        "native-sync-compare".to_owned()
                    }
                    RequestKind::Page { table, .. } => format!("data-sync-compare-table-{table}"),
                    RequestKind::Preview => {
                        native.step = MigrationStep::Compare;
                        "data-sync-next".to_owned()
                    }
                    RequestKind::Apply => {
                        native.step = MigrationStep::Objects;
                        form.retire_comparison();
                        "native-sync-compare".to_owned()
                    }
                    RequestKind::Discard => "data-sync-back".to_owned(),
                };
                form.show_error(error, focus);
            }
        }
    }
}
