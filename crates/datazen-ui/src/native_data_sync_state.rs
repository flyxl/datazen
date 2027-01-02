use std::collections::{BTreeMap, BTreeSet};

use datazen_ui_api::{
    native_data_sync::{
        ApplyJobReceipt, ApplyResult, Comparison, MappingInspection, Operation, Page, Preview,
        Request, Response, TableEditorMetadata, TableMappingStatus, TablePair, PAGE_SIZE,
    },
    native_transfer_scope::SourceSelection,
    AdapterJob, DataSyncExecutionOutcome,
};

use crate::{
    i18n::t, native_transfer_state::MigrationStep, state_def::AppState,
    views::data_sync::TableDiffFilter,
};
use rune::Tx;

mod recovery;

#[derive(Default)]
pub(crate) struct FormalSync {
    pub comparison: Option<Comparison>,
    pub mapping_inspections: Option<Vec<MappingInspection>>,
    pub(crate) mapping_includes_unmapped: bool,
    pub page: Option<Page>,
    pub preview: Option<Preview>,
    pub result: Option<ApplyResult>,
    pub active_job: Option<ApplyJobReceipt>,
    pub selected: BTreeSet<usize>,
    pub table: Option<String>,
    pub filter: Option<Operation>,
    pub sql_filter: Option<Operation>,
    pub table_search: rune::TextEdit,
    pub table_filter: TableDiffFilter,
    pub operation_error: Option<OperationError>,
    pub scope_table: Option<TablePair>,
    pub scope_metadata: Option<TableEditorMetadata>,
    pub conflict_open: bool,
    pub enable_delete_open: bool,
    delete_review: Option<String>,
    pub cancel_requested: bool,
    pub recovery_notice: bool,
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
    InspectMappings,
    Inspect(TablePair),
    Compare,
    Page {
        table: String,
        filter: Option<Operation>,
    },
    Preview,
    Apply,
    VerifyRecovery {
        job_id: String,
        state_version: u64,
    },
    Discard,
}

impl FormalSync {
    pub fn comparing(&self) -> bool {
        matches!(self.pending, Some(RequestKind::Compare))
    }

    pub fn inspecting_mappings(&self) -> bool {
        matches!(self.pending, Some(RequestKind::InspectMappings))
    }

    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }

    pub fn applying(&self) -> bool {
        matches!(self.pending, Some(RequestKind::Apply))
    }

    pub fn recomparing(&self) -> bool {
        self.applying()
            && self
                .active_job
                .as_ref()
                .is_some_and(|job| job.kind == "dataSyncPrepare" || !job.state.is_active())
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
    pub(crate) fn native_sync_target_supported(&self, target_id: &str) -> bool {
        let Some(source) = self.tools.native_transfer.source.active.as_ref() else {
            return true;
        };
        let Some(source) = self.visible_profile(&source.connection_id) else {
            return true;
        };
        self.visible_profile(target_id).is_some_and(|target| {
            self.desktop
                .supports_native_data_sync_pair(&source.engine, &target.engine)
        })
    }

    fn native_sync_catalogs(
        &self,
    ) -> Option<(
        &datazen_ui_api::native_transfer::TransferCatalog,
        &datazen_ui_api::native_transfer::TransferCatalog,
    )> {
        let engines = self.desktop.native_migration_engines();
        let native = &self.tools.native_transfer;
        native
            .source
            .catalog
            .as_ref()
            .zip(native.target.catalog.as_ref())
            .filter(|(source, target)| {
                self.desktop.supports_native_data_sync_pair(
                    engines.engine(source.sql_scope.as_ref()),
                    engines.engine(target.sql_scope.as_ref()),
                )
            })
    }

    pub(crate) fn using_formal_sync(&self) -> bool {
        self.desktop.supports_native_data_sync() && self.native_sync_catalogs().is_some()
    }

    pub(crate) fn native_sync_endpoints_ready(&self) -> bool {
        self.native_sync_catalogs().is_some_and(|(source, target)| {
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

    pub(crate) fn formal_sync_ready(&self) -> bool {
        self.desktop.supports_native_data_sync()
            && self.native_sync_endpoints_ready()
            && self.tools.native_transfer.source.endpoint().is_some()
            && self.tools.native_transfer.target.endpoint().is_some()
    }

    pub(crate) fn reset_formal_sync(&mut self) {
        let form = &mut self.tools.native_transfer.formal_sync;
        *form = FormalSync {
            epoch: form.epoch.wrapping_add(1),
            ..FormalSync::default()
        };
        self.desktop.cancel_native_data_sync();
    }

    pub(crate) fn inspect_formal_sync_mappings(&mut self, tables: Vec<TablePair>) {
        if !self.using_formal_sync()
            || self.tools.native_transfer.sync_recovery_scope.is_some()
            || self.tools.native_transfer.formal_sync.busy()
        {
            return;
        }
        let include_unmapped = self.tools.native_transfer.sync_profile_pairs.is_none();
        let form = &self.tools.native_transfer.formal_sync;
        if form.mapping_includes_unmapped == include_unmapped
            && form.mapping_inspections.as_ref().is_some_and(|mappings| {
                mappings
                    .iter()
                    .filter(|row| {
                        !matches!(
                            row.status,
                            TableMappingStatus::UnmappedSource | TableMappingStatus::UnmappedTarget
                        )
                    })
                    .map(|mapping| &mapping.table)
                    .eq(&tables)
            })
        {
            return;
        }
        let Some((source, target)) = self
            .tools.native_transfer
            .source
            .endpoint()
            .zip(self.tools.native_transfer.target.endpoint())
        else {
            return;
        };
        self.tools.native_transfer.formal_sync.mapping_inspections = None;
        self.tools.native_transfer.formal_sync.mapping_includes_unmapped = include_unmapped;
        self.request_formal_sync(Request::InspectMappings {
            source,
            target,
            tables,
            include_unmapped,
        });
    }

    pub(crate) fn toggle_formal_sync_scope(&mut self, table: TablePair) {
        let native = &mut self.tools.native_transfer;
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
        let native = &self.tools.native_transfer;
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
        let native = &self.tools.native_transfer;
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
        let mapping_inspections = self.tools.native_transfer.formal_sync.mapping_inspections.take();
        let mapping_includes_unmapped = self.tools.native_transfer.formal_sync.mapping_includes_unmapped;
        self.reset_formal_sync();
        self.tools.native_transfer.formal_sync.mapping_inspections = mapping_inspections;
        self.tools.native_transfer.formal_sync.mapping_includes_unmapped = mapping_includes_unmapped;
        let scopes = match scopes {
            Ok(scopes) => scopes,
            Err(error) => {
                self.tools.native_transfer.step = MigrationStep::Objects;
                self.tools.native_transfer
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
        let form = &mut self.tools.native_transfer.formal_sync;
        let Some(comparison) = &form.comparison else {
            return;
        };
        if form.busy() {
            return;
        }
        if comparison
            .incompatible
            .iter()
            .any(|pair| pair.source_table == table)
        {
            form.table = Some(table);
            form.page = None;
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
        let form = &self.tools.native_transfer.formal_sync;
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
        let options = &self.tools.native_transfer.profiles.sync_options;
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
        let native = &mut self.tools.native_transfer;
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
        let native = &mut self.tools.native_transfer;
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
        let form = &mut self.tools.native_transfer.formal_sync;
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
        let native = &mut self.tools.native_transfer;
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
            .tools.native_transfer
            .formal_sync
            .delete_review
            .take()
            .is_some()
        {
            tx.focus("data-sync-execute", true);
        }
    }

    pub(crate) fn confirm_formal_sync_delete_review(&mut self, review: &str, tx: &mut Tx) {
        let native = &self.tools.native_transfer;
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
        self.tools.native_transfer.formal_sync.delete_review.as_deref()
    }

    pub(crate) fn restore_formal_sync_focus(&mut self, tx: &mut Tx) {
        let native = &mut self.tools.native_transfer;
        if std::mem::take(&mut native.formal_sync.focus_result)
            && native.step == MigrationStep::Result
        {
            tx.focus("data-sync-recompare", true);
        }
    }

    pub(crate) fn dismiss_formal_sync_error(&mut self, epoch: u64, tx: &mut Tx) {
        let error = &mut self.tools.native_transfer.formal_sync.operation_error;
        if error.as_ref().is_some_and(|error| error.epoch == epoch) {
            if let Some(error) = error.take() {
                tx.focus(error.focus, true);
            }
        }
    }

    pub(crate) fn cancel_formal_sync_execution(&mut self) {
        let form = &mut self.tools.native_transfer.formal_sync;
        if form.applying() && !form.cancel_requested {
            form.cancel_requested = true;
            self.desktop.cancel_native_data_sync();
        }
    }

    pub(crate) fn cancel_formal_sync_comparison(&mut self, tx: &mut Tx) {
        if self.tools.native_transfer.formal_sync.comparing() {
            self.reset_formal_sync();
            self.tools.native_transfer.step = MigrationStep::Objects;
            self.desktop.begin_job(AdapterJob::ReadNativeDataSyncJobs);
            tx.focus("native-sync-compare", true);
        }
    }

    fn request_formal_sync(&mut self, request: Request) {
        let form = &mut self.tools.native_transfer.formal_sync;
        if form.busy() {
            return;
        }
        form.epoch = form.epoch.wrapping_add(1);
        let epoch = form.epoch;
        form.cancel_requested = false;
        form.operation_error = None;
        form.recovery_notice = false;
        form.pending = Some(match &request {
            Request::InspectMappings { .. } => RequestKind::InspectMappings,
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
            Request::VerifyRecovery {
                job_id,
                state_version,
                ..
            } => RequestKind::VerifyRecovery {
                job_id: job_id.clone(),
                state_version: *state_version,
            },
            Request::Discard => RequestKind::Discard,
        });
        if !self
            .desktop
            .begin_job(AdapterJob::NativeDataSync { epoch, request })
        {
            self.finish_formal_sync(epoch, Err(t("sync.executionNotStarted").to_owned()));
        }
    }

    pub(crate) fn update_formal_sync_job(&mut self, epoch: u64, job: ApplyJobReceipt) {
        let native = &mut self.tools.native_transfer;
        let form = &mut native.formal_sync;
        if form.epoch != epoch || !(form.applying() || form.comparing()) {
            return;
        }
        if !job.state.is_active() {
            record_terminal_job(&mut native.sync_jobs, &job);
        }
        if form.comparing() && !job.state.is_active() {
            form.active_job = None;
        } else {
            form.active_job = Some(job);
        }
    }

    pub(crate) fn finish_formal_sync(&mut self, epoch: u64, result: Result<Response, String>) {
        let native = &mut self.tools.native_transfer;
        let form = &mut native.formal_sync;
        if form.epoch != epoch {
            return;
        }
        let Some(request) = form.pending.take() else {
            return;
        };
        form.cancel_requested = false;
        form.active_job = None;
        if let RequestKind::VerifyRecovery { job_id, .. } = &request {
            if !matches!(&result, Err(_) | Ok(Response::RecoveryVerified(_))) {
                form.show_error(
                    "Unexpected Data Sync recovery response.".into(),
                    format!("data-sync-verify-recovery-{job_id}"),
                );
                return;
            }
        }
        match result {
            Ok(Response::InspectedMappings(mappings)) => {
                form.mapping_inspections = Some(mappings);
            }
            Ok(Response::Inspected(metadata)) => {
                if form.scope_table.as_ref() == Some(&metadata.table) {
                    form.scope_metadata = Some(metadata);
                }
            }
            Ok(Response::Compared(comparison)) => {
                form.table_filter = TableDiffFilter::All;
                form.selected = comparison.default_rows.iter().copied().collect();
                let mut comparison = comparison;
                if let Some(inspections) = &form.mapping_inspections {
                    for inspection in inspections.iter().filter(|row| {
                        row.status == TableMappingStatus::Incompatible
                            && !row.table.source_table.is_empty()
                            && !row.table.target_table.is_empty()
                    }) {
                        if !comparison.incompatible.contains(&inspection.table) {
                            comparison.incompatible.push(inspection.table.clone());
                        }
                    }
                }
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
                if let Some(job) = &result.job {
                    record_terminal_job(&mut native.sync_jobs, job);
                }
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
            Ok(Response::RecoveryVerified(job)) => {
                recovery::finish(form, &mut native.sync_jobs, &mut native.step, job, request);
            }
            Ok(Response::Discarded) => {}
            Err(error) => {
                let focus = match request {
                    RequestKind::InspectMappings => {
                        native.step = MigrationStep::Setup;
                        "data-sync-next".to_owned()
                    }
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
                    RequestKind::VerifyRecovery { job_id, .. } => {
                        format!("data-sync-verify-recovery-{job_id}")
                    }
                    RequestKind::Discard => "data-sync-back".to_owned(),
                };
                form.show_error(error, focus);
            }
        }
    }
}

fn record_terminal_job(jobs: &mut Vec<ApplyJobReceipt>, job: &ApplyJobReceipt) {
    if let Some(existing) = jobs.iter_mut().find(|known| known.id == job.id) {
        if job.state_version >= existing.state_version {
            *existing = job.clone();
        }
    } else {
        jobs.insert(0, job.clone());
        jobs.truncate(5);
    }
}
