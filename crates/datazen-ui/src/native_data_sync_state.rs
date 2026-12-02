use std::collections::{BTreeMap, BTreeSet};

use datazen_ui_api::{
    AdapterJob,
    native_data_sync::{
        ApplyResult, Comparison, Operation, PAGE_SIZE, Page, Preview, Request, Response, TableEditorMetadata, TablePair,
    },
    native_transfer_scope::SourceSelection,
};

use crate::{native_transfer_state::MigrationStep, state_def::AppState};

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
    pub error: Option<String>,
    pub scope_table: Option<TablePair>,
    pub scope_metadata: Option<TableEditorMetadata>,
    pub conflict_open: bool,
    pub enable_delete_open: bool,
    pub confirm_execute_open: bool,
    pub cancel_requested: bool,
    pub confirm_delete: bool,
    epoch: u64,
    pending: bool,
    applying: bool,
}

impl FormalSync {
    pub fn busy(&self) -> bool {
        self.pending
    }

    pub fn applying(&self) -> bool {
        self.pending && self.applying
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
                        || source.sql_scope.as_ref().and_then(|scope| scope.schema.as_deref())
                            != target.sql_scope.as_ref().and_then(|scope| scope.schema.as_deref())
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
        if form.pending || native.step != MigrationStep::Objects {
            return;
        }
        if form.scope_table.as_ref() == Some(&table) {
            form.scope_table = None;
            form.error = None;
            return;
        }
        let Some((source, target)) = native.source.endpoint().zip(native.target.endpoint()) else {
            return;
        };
        form.scope_table = Some(table.clone());
        form.error = None;
        if form.scope_metadata.as_ref().is_some_and(|metadata| metadata.table == table) {
            return;
        }
        form.scope_metadata = None;
        self.request_formal_sync(Request::InspectTable { source, target, table });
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
        let scopes = tables.iter().filter_map(|table| match self.formal_sync_scope(&table.source_table) {
            Ok(scope) if scope.has_selection() => Some(Ok((table.source_table.clone(), scope))),
            Ok(_) => None,
            Err(error) => Some(Err(error)),
        }).collect::<Result<BTreeMap<_, _>, _>>();
        self.reset_formal_sync();
        let scopes = match scopes {
            Ok(scopes) => scopes,
            Err(error) => {
                self.native_transfer.formal_sync.error = Some(error.into());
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
        if form.pending {
            return;
        }
        form.table = Some(table.clone());
        form.filter = filter;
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

    pub(crate) fn toggle_formal_sync_page_selection(&mut self, operation: Operation) {
        let form = &mut self.native_transfer.formal_sync;
        let Some(page) = &form.page else { return };
        let ids = || {
            page.rows
                .iter()
                .filter(|row| row.change.operation == operation)
                .map(|row| row.id)
        };
        let all_selected = ids().all(|id| form.selected.contains(&id));
        if all_selected {
            for id in ids() {
                form.selected.remove(&id);
            }
        } else {
            form.selected.extend(ids());
        }
    }

    pub(crate) fn preview_formal_sync(&mut self) {
        let form = &mut self.native_transfer.formal_sync;
        let Some(comparison) = &form.comparison else {
            return;
        };
        if form.selected.is_empty() {
            return;
        }
        form.preview = None;
        form.sql_filter = None;
        form.confirm_delete = false;
        let request = Request::Preview {
            plan: comparison.plan.clone(),
            rows: form.selected.iter().copied().collect(),
        };
        self.request_formal_sync(request);
    }

    pub(crate) fn apply_formal_sync(&mut self) {
        let form = &self.native_transfer.formal_sync;
        let Some(preview) = &form.preview else { return };
        if preview.apply_unavailable.is_some() || (preview.deletes > 0 && !form.confirm_delete) {
            return;
        }
        self.request_formal_sync(Request::Apply {
            review: preview.review.clone(),
            confirm_delete: form.confirm_delete,
        });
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
        if form.pending {
            return;
        }
        form.epoch = form.epoch.wrapping_add(1);
        form.applying = matches!(request, Request::Apply { .. });
        form.cancel_requested = false;
        form.pending = self.desktop.begin_job(AdapterJob::NativeDataSync {
            epoch: form.epoch,
            request,
        });
        form.error = (!form.pending).then(|| "Could not start the data sync request.".into());
    }

    pub(crate) fn finish_formal_sync(&mut self, epoch: u64, result: Result<Response, String>) {
        let form = &mut self.native_transfer.formal_sync;
        if !form.pending || form.epoch != epoch {
            return;
        }
        form.pending = false;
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
            Ok(Response::Page(page)) => form.page = Some(page),
            Ok(Response::Preview(preview)) => form.preview = Some(preview),
            Ok(Response::Applied(result)) => {
                form.result = Some(result);
                self.native_transfer.step = MigrationStep::Result;
            }
            Ok(Response::Discarded) => {}
            Err(error) => {
                if form.applying {
                    if let Some(preview) = &mut form.preview {
                        preview.apply_unavailable =
                            Some(crate::i18n::t("sync.nativeRereview").to_owned());
                    }
                }
                form.error = Some(error);
            }
        }
    }
}
