//! Apply background responses to the workspace that requested them.
use super::{paired_fk_actions, query_error_display};
use datazen_ui_api::{AdapterDelivery, NativeTablePage, NativeTableRowCount};

use crate::state_def::{AppState, ProbeState};

impl AppState {
    /// A host job's answer arrived on the poll path. The loading marker of
    /// the finished request always clears; the state itself is written only
    /// when the delivery's generation is still the current one.
    pub fn deliver_host_job(&mut self, delivery: AdapterDelivery) {
        match delivery {
            AdapterDelivery::NativeMcpClient {
                epoch,
                action,
                result,
            } => {
                crate::views::settings::mcp_client_live::deliver(self, epoch, action, result);
            }
            AdapterDelivery::NativeDashboardScheduleUpdated => {}
            AdapterDelivery::NativeDashboardNotification { title, body } => {
                self.shell_feedback.dashboard_notification(title, body)
            }
            AdapterDelivery::ColumnStats { revision, result } => {
                crate::data_grid::native_column_stats::deliver(self, revision, result);
            }
            AdapterDelivery::QueryCompletionColumns {
                serial,
                target,
                result,
            } => self.finish_alias_columns(serial, target, result),
            AdapterDelivery::QueryCompletionRefreshed {
                serial,
                connection_id,
                result,
            } => {
                if serial != self.query_completion_refresh_serial
                    || self.desktop_connection.as_deref() != Some(connection_id.as_str())
                {
                    return;
                }
                match result {
                    Ok(catalog) => {
                        self.desktop_catalog = Some(catalog);
                        self.query_completion_refresh.apply_refresh(Ok(()));
                        self.refresh_native_from_completion();
                        if let Some(message) = self.query_completion_refresh.done_message.clone() {
                            self.results.notice = Some(message);
                        }
                    }
                    Err(error) => self.query_completion_refresh.apply_refresh(Err(error)),
                }
            }
            AdapterDelivery::NativePrompts { epoch, result } => {
                self.receive_native_prompts(epoch, result)
            }
            AdapterDelivery::FileSchemaCatalogRead {
                epoch,
                side,
                result,
            } => {
                self.native_transfer
                    .schema_catalog_read_completed(epoch, side, result);
                self.finish_migration_profile_load();
                self.finish_schema_config_import();
            }
            AdapterDelivery::NativeTransferRead {
                epoch,
                side,
                result,
            } => {
                crate::i18n::with_language(self.builtin_language(), || {
                    self.native_transfer.read_completed(epoch, side, result);
                });
                self.refresh_database_mapping();
                if side == datazen_ui_api::native_transfer::TransferSide::Source {
                    let transfer = &mut self.native_transfer;
                    if let Some(catalog) = &transfer.source.catalog {
                        transfer.sql_file.apply_loaded_columns(&catalog.columns);
                    }
                }
                self.finish_migration_profile_load();
                self.finish_schema_config_import();
            }
            AdapterDelivery::NativeTransferReviewed { epoch, result } => {
                self.native_transfer.review_completed(epoch, result);
            }
            AdapterDelivery::NativeMigrationHistoryRead {
                epoch,
                operation,
                result,
            } => {
                self.apply_native_migration_history(epoch, operation, result);
            }
            AdapterDelivery::NativeSyncHistoryRecovered { epoch, result } => {
                self.apply_native_sync_history_recovery(epoch, result);
            }
            AdapterDelivery::NativeTransferFinished { epoch, result } => {
                self.finish_native_transfer_worker(epoch, result);
            }
            AdapterDelivery::NativeDatabaseTransfer { epoch, result } => {
                self.finish_database_transfer(epoch, result);
            }
            AdapterDelivery::NativeTransferSqlFileReviewed { epoch, result } => {
                self.finish_transfer_sql_file_review(epoch, result);
            }
            AdapterDelivery::NativeTransferSqlFileFinished { epoch, result } => {
                self.finish_transfer_sql_file(epoch, result);
            }
            AdapterDelivery::NativeMigrationProfiles {
                epoch,
                kind,
                result,
            } => {
                self.migration_profile_reply(epoch, kind, result);
            }
            AdapterDelivery::NativeCsvReviewed { epoch, result } => {
                if crate::views::native_table_import::owns_delivery(self, epoch) {
                    crate::views::native_table_import::reviewed(self, result);
                } else {
                    self.csv_reviewed(epoch, result);
                }
            }
            AdapterDelivery::NativeCsvAppended { epoch, result } => {
                if crate::views::native_table_import::owns_delivery(self, epoch) {
                    crate::views::native_table_import::appended(self, result);
                } else {
                    self.csv_appended(epoch, result);
                }
            }
            AdapterDelivery::NativeSyncPreviewed { epoch, result } => {
                self.native_transfer.sync_completed(epoch, result);
            }
            AdapterDelivery::NativeDataSync { epoch, result } => {
                self.finish_formal_sync(epoch, result)
            }
            AdapterDelivery::NativeDataSyncJobProgress { epoch, job } => {
                self.update_formal_sync_job(epoch, job)
            }
            AdapterDelivery::NativeDataSyncJobsRead(result) => {
                let native = &mut self.native_transfer;
                match result {
                    Ok(jobs) => {
                        for job in jobs {
                            if !native.sync_jobs.iter().any(|known| known.id == job.id) {
                                native.sync_jobs.push(job);
                            }
                        }
                        native.sync_jobs.truncate(5);
                    }
                    Err(error) => native.sync_jobs_error = Some(error),
                }
            }
            AdapterDelivery::NativeDataSyncExplained { epoch, result } => {
                self.finish_data_sync_explanation(epoch, result)
            }
            AdapterDelivery::NativeSchemaConfigSaved { epoch, result } => {
                self.schema_config_saved(epoch, result);
            }
            AdapterDelivery::NativeSchemaObjectsRead { epoch, result } => {
                self.schema_objects_read(epoch, result);
            }
            AdapterDelivery::NativeSchemaPlanPrepared { epoch, result } => {
                self.schema_plan_prepared(epoch, result);
            }
            AdapterDelivery::NativeSchemaPlanDeployed { epoch, result } => {
                self.schema_plan_deployed(epoch, result);
            }
            AdapterDelivery::NativeSchemaCompared { epoch, result } => {
                if self.native_transfer.schema_tables.is_comparing() {
                    self.schema_table_compared(epoch, result);
                } else {
                    self.native_transfer.embedded_schema_compared(epoch, result);
                }
            }
            AdapterDelivery::ConnectionProbed { request_id, result } => {
                if self.connection_dialog_open
                    && self.connection_probe == ProbeState::Pending
                    && request_id == self.connection_probe_id
                {
                    self.connection_probe = ProbeState::Finished(result);
                }
            }
            AdapterDelivery::KvProbed { epoch, result } => {
                if self.connection_dialog_open && epoch == self.connection_dialog_epoch {
                    self.kv_draft.probe = ProbeState::Finished(result);
                }
            }
            AdapterDelivery::KvRead { request, result } => self.receive_kv(request, result),
            AdapterDelivery::ConnectionsListed(result) => self.apply_connection_list(result),
            AdapterDelivery::ConnectionOpened {
                generation,
                id,
                catalog,
            } => {
                self.complete_connection_open(generation, id, catalog);
            }
            AdapterDelivery::DatabaseCatalogLoaded {
                connection,
                generation,
                database,
                result,
            } => {
                if self.desktop_connection.as_deref() != Some(connection.as_str())
                    || self.navigator_value_search_session_generation != Some(generation)
                {
                    return;
                }
                match result {
                    Ok(node) if node.name == database => {
                        if let Some(previous) = self.desktop_catalog.as_mut().and_then(|catalog| {
                            catalog.databases.iter_mut().find(|db| db.name == database)
                        }) {
                            *previous = node;
                            self.rebind_deferred_catalog_tabs(&connection, generation, &database);
                            self.refresh_native_from_completion();
                        }
                    }
                    Err(error)
                        if self.selected_bound_table().is_some_and(|target| {
                            target.connection == connection
                                && target.database == database
                                && target.session != generation
                        }) =>
                    {
                        self.table_loading = None;
                        self.table_read_error = Some(error);
                    }
                    _ => {}
                }
            }
            AdapterDelivery::ValueSearched { generation, hits } => {
                if self.value_search_loading != Some(generation)
                    || generation != self.value_search_generation
                {
                    return;
                }
                self.value_search_loading = None;
                match hits {
                    Ok(hits) => {
                        self.value_search_hits = hits;
                        self.value_search_error = None;
                    }
                    Err(error) => {
                        self.value_search_hits.clear();
                        self.value_search_error = Some(error);
                    }
                }
            }
            AdapterDelivery::TableReadPreview { epoch, result } => {
                crate::data_grid::filter_sql::deliver(self, epoch, result);
            }
            AdapterDelivery::TablePage { generation, page } => {
                let page = page.map(|page| NativeTablePage {
                    applied_plan: None,
                    cell_copy_kinds: Vec::new(),
                    column_types: Vec::new(),
                    row_count: NativeTableRowCount::Exact(u64::from(page.total_rows)),
                    page,
                    bounded_offset: false,
                });
                if self.reject_untyped_time_display(generation) {
                    return;
                }
                if self.ignore_duplicate_time_display_read(generation) {
                    return;
                }
                self.deliver_table_page(generation, page);
            }
            AdapterDelivery::NativeTablePage { generation, page } => {
                if self.reject_untyped_time_display(generation) {
                    return;
                }
                if self.ignore_duplicate_time_display_read(generation) {
                    return;
                }
                // Only a newly accepted native raw page can seed the
                // dedicated button; stale/empty-probe outcomes are not seeds.
                self.install_table_page(generation, page, true);
            }
            AdapterDelivery::NativeTableTimeDisplay {
                generation,
                page,
                proof,
            } => {
                self.deliver_table_time_display(generation, page, proof);
            }
            AdapterDelivery::NativeTableTimeDisplayCommitted { ack, committed } => {
                self.commit_table_time_display(ack, committed);
            }
            AdapterDelivery::BoundTable {
                generation,
                target,
                result,
            } => {
                if !self.bound_structure_is_current(&target) {
                    return;
                }
                if let Some((waiting, owner, slot)) = &mut self.bound_table {
                    if *waiting == generation && *owner == target && slot.is_none() {
                        *slot = Some(());
                        self.deliver_table_page(generation, result);
                    }
                }
            }
            AdapterDelivery::BoundStructure {
                generation,
                target,
                result,
            } => {
                if crate::views::navigator::native_batch_export::single::receive_structure(
                    self, generation, &target, &result,
                ) {
                    return;
                }
                if !self.bound_structure_is_current(&target) {
                    return;
                }
                if let Some((waiting, owner, slot)) = &mut self.bound_structure {
                    if *waiting == generation && *owner == target && slot.is_none() {
                        *slot = Some(result);
                    }
                }
            }
            AdapterDelivery::StructureRead {
                generation,
                table,
                structure,
            } => {
                // E1: the answer lands only on the entry still waiting for
                // this generation — a newer read (a view switch, a reopen,
                // the DDL drafts' apply) replaced the entry and the late
                // answer drops on the floor.
                if !self
                    .structures
                    .get(&table)
                    .is_some_and(|entry| entry.generation == generation)
                {
                    return;
                }
                // Do not disturb the pending sidecar for a newer or other table.
                if let Some(mut pending) = self.connected_fk_actions.take_if(|pending| {
                    pending.request.generation == generation
                        && pending.request.target.table == table
                }) {
                    let actions = self
                        .desktop
                        .take_native_foreign_key_actions(&pending.request);
                    if self
                        .connected_fk_request(generation, &table)
                        .is_some_and(|(request, tab)| pending.matches(&request, tab))
                    {
                        if let (Ok(data), Some(actions)) = (&structure, actions) {
                            if paired_fk_actions(&data.foreign_keys, &actions) {
                                pending.rows = Some(actions);
                                self.connected_fk_actions = Some(pending);
                            }
                        }
                    }
                }
                let Some(entry) = self.structures.get_mut(&table) else {
                    return;
                };
                entry.loading = false;
                match structure {
                    Ok(data) => {
                        entry.data = Some(data);
                        entry.error = None;
                    }
                    Err(error) => {
                        entry.data = None;
                        entry.error = Some(error);
                    }
                }
            }
            AdapterDelivery::NativeDashboardQueryRefreshed { request, result } => {
                self.deliver_dashboard_query_refresh(request, result);
            }
            AdapterDelivery::NativeLegacyDashboardReportRan { request, result } => {
                crate::views::dashboard::native_legacy_report::deliver(self, request, result);
            }
            AdapterDelivery::WidgetBarsRead {
                generation,
                id,
                bars,
            } => {
                // E2: the answer lands only on the entry still waiting for
                // this generation — a newer request (a reopen, a save, the
                // refresh button) replaced the entry and the late answer
                // drops.
                let Some(entry) = self.widget_bars.get_mut(&id) else {
                    return;
                };
                if entry.generation != generation {
                    return;
                }
                entry.loading = false;
                match bars {
                    Ok(bars) => {
                        entry.bars = Some(bars);
                        entry.error = None;
                    }
                    Err(error) => {
                        entry.bars = None;
                        entry.error = Some(error);
                    }
                }
            }
            AdapterDelivery::InboundRefsRead {
                generation,
                table,
                refs,
            } => {
                // E3: the scan's answer lands on the current generation and
                // the loaded table only — a newer ask replaced the request,
                // and a table the grid has moved past keeps its list to
                // itself.
                if self.inbound_loading == Some(generation) {
                    self.inbound_loading = None;
                }
                if generation != self.inbound_generation || table != self.grid.table_label() {
                    return;
                }
                match refs {
                    Ok(refs) => {
                        self.inbound_refs = Some(refs);
                        self.fk_error = None;
                    }
                    Err(error) => {
                        self.inbound_refs = None;
                        self.fk_error = Some(error);
                    }
                }
            }
            AdapterDelivery::CellPreviewRead { nonce, result } => {
                self.deliver_cell_preview(nonce, result);
            }
            AdapterDelivery::NativeTableTransaction {
                generation,
                snapshot,
            } => {
                self.deliver_native_table_transaction(generation, snapshot);
            }
            AdapterDelivery::CommitCount { generation, count } => {
                self.finish_reviewed_commit(generation, &count);
                if self.commit_loading == Some(generation) {
                    self.commit_loading = None;
                }
                if self.settle_draft_commit(generation, &count) {
                    return;
                }
                if generation == self.read_generation {
                    self.table_commit_error = count.as_ref().err().cloned();
                }
                if generation != self.read_generation || count.is_err() {
                    if count.is_err()
                        && matches!(
                            self.native_table_transactions.state,
                            datazen_ui_api::native_table_transaction::State::Active
                                | datazen_ui_api::native_table_transaction::State::Aborted
                        )
                    {
                        if let Some(table) = self.tabs.selected_table().map(|tab| tab.title.clone())
                        {
                            self.request_native_table_transaction(
                                &table,
                                datazen_ui_api::native_table_transaction::Operation::Refresh,
                            );
                        }
                    }
                    return;
                }
                self.reload_settled_table();
            }
            AdapterDelivery::QueryHistoryRead { generation, result } => {
                if !self.uses_toolbar_history_search() {
                    self.query_history.deliver(generation, result);
                }
            }
            AdapterDelivery::ToolbarQueryHistorySearched { generation, result } => {
                self.deliver_toolbar_history_search(generation, result);
            }
            AdapterDelivery::ToolbarHistoryClear { epoch, result } => {
                self.deliver_toolbar_history_clear(epoch, result);
            }
            AdapterDelivery::ToolbarFavoritesRead { generation, result } => {
                crate::views::workspace::query_favorite_ui::deliver(self, generation, result);
            }
            AdapterDelivery::GlobalQueryHistoryRead { epoch, result } => {
                self.deliver_global_query_history(epoch, result);
            }
            AdapterDelivery::QueryTerminal { generation } => {
                self.finish_running_query(generation, true);
            }
            AdapterDelivery::QueryStopRejected { generation } => {
                self.note_query_stop_rejected(generation);
            }
            AdapterDelivery::QueryExplained { generation, result } => {
                self.finish_running_query(generation, false);
                if self.query_loading == Some(generation) {
                    self.query_loading = None;
                }
                if let Some(plan) = self.query_plan.as_mut().filter(|plan| {
                    plan.generation == generation && self.query_generation == generation
                }) {
                    plan.outcome =
                        Some(result.map_err(|_| "The query plan could not be prepared.".into()));
                }
            }
            AdapterDelivery::QueryScriptPages { generation, pages } => {
                self.deliver_query_script(generation, pages);
                self.refresh_query_history_if_open();
            }
            AdapterDelivery::HistoryRowDeleted { request, result } => {
                self.finish_history_row_delete(request, result)
            }
            AdapterDelivery::HistorySqlSaved { export_id, result } => {
                self.finish_global_history_export(export_id, result);
            }
            AdapterDelivery::WorkflowCsvSaved { export_id, result } => {
                self.finish_workflow_csv(export_id, result);
            }
            AdapterDelivery::NativeQueryEditsCommitted { result_id, outcome } => {
                self.finish_query_edits(result_id, outcome);
            }
            AdapterDelivery::NativeTunnelProbeFinished { epoch, result } => {
                self.finish_native_tunnel_probe(epoch, result);
            }
            AdapterDelivery::NativeChartSaved { owner, result } => {
                self.finish_chart_export(owner, result)
            }
            AdapterDelivery::PublishedQueryArtifactSaved { result_id, result } => {
                if let Some(tab) = self.retained_query_result_mut(result_id) {
                    tab.finish_published_export(result);
                }
            }
            AdapterDelivery::NativeQueryExportSaved { result_id, result } => {
                use crate::state_def::NativeQueryExportStatus as Export;
                self.finish_query_export(
                    result_id,
                    match result {
                        Ok(()) => Export::Saved,
                        Err(error) => Export::Failed(error),
                    },
                );
            }
            AdapterDelivery::QueryPage {
                generation,
                page,
                execution_stats,
                artifact,
                published,
                native_block_reason,
            } => {
                let aborted_transaction = page.as_ref().err().and_then(|error| {
                    let aborted_error =
                        datazen_ui_api::is_aborted_transaction_error(Some(error.as_str()));
                    let query = self
                        .native_query
                        .as_ref()
                        .filter(|query| query.generation == generation)?;
                    let editor_tab = query.editor_tab();
                    let target = self
                        .query_database_targets
                        .get(&editor_tab)
                        .cloned()
                        .or_else(|| {
                            self.desktop
                                .native_query_database_context()
                                .map(|context| context.current)
                        })?;
                    let transaction_open = self
                        .desktop
                        .native_query_transaction_open(editor_tab, &target);
                    if !aborted_error && !transaction_open {
                        return None;
                    }
                    Some((editor_tab, target, error.clone()))
                });
                self.finish_running_query(generation, false);
                if self.query_loading == Some(generation) {
                    self.query_loading = None;
                }
                // Never stage the modal inside generic parked-result dispatch.
                self.stage_query_read_only_receipt(
                    generation,
                    if page.is_err() {
                        native_block_reason
                    } else {
                        None
                    },
                );
                if self.query_generation == generation {
                    if let Some((slot, session, next_id)) = self
                        .query_result_delivery_slot(generation)
                        .and_then(|slot| {
                            let (session, next_id) = self
                                .query_editor_tabs
                                .result_slot(&mut self.results, slot)?;
                            Some((slot, session, next_id))
                        })
                    {
                        match page {
                            Ok(page) => {
                                let workspace = slot.is_current().then_some(&mut self.workspace);
                                if let Some(tab) = session.deliver_page(
                                    Some(generation),
                                    page,
                                    execution_stats,
                                    next_id,
                                    workspace,
                                    || self.desktop.read_native_auto_chart_on_query() == Ok(true),
                                ) {
                                    tab.artifact = artifact;
                                    tab.published_results = published;
                                }
                            }
                            Err(error) => {
                                if let Some(tab) = session.deliver_failure(generation, &error) {
                                    tab.published_results = published;
                                }
                            }
                        }
                    }
                }
                self.refresh_query_history_if_open();
                if self.query_generation == generation {
                    if let Some((editor_tab, target, detail)) = aborted_transaction {
                        let detail = query_error_display::detail_for_display(&detail).to_owned();
                        self.stage_native_aborted_transaction(editor_tab, target, detail);
                    }
                }
            }
            AdapterDelivery::NativeWorkflowRun {
                generation,
                results,
            } => {
                if self.workflow_loading == Some(generation) {
                    self.workflow_loading = None;
                }
                if generation != self.workflow_generation {
                    return;
                }
                match results {
                    Ok(result) => self.set_native_workflow_report(result),
                    Err(error) => {
                        self.clear_workflow_results();
                        self.workflow_operation_error = Some(error);
                    }
                }
            }
            AdapterDelivery::WorkflowRun {
                generation,
                results,
            } => {
                if self.workflow_loading == Some(generation) {
                    self.workflow_loading = None;
                }
                if generation != self.workflow_generation {
                    return;
                }
                // T019: the lite report and the execution-result panel's
                // projection of it land together.
                match results {
                    Ok(results) => self.set_workflow_results(results),
                    Err(_) => self.clear_workflow_results(),
                }
            }
        }
    }
}
