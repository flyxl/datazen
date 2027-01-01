//! Detached Data Sync comparison, review and durable application.
#[path = "live_data_sync/apply.rs"]
mod apply;
pub(super) use apply::recent_apply_jobs;
#[path = "live_data_sync/compare.rs"]
mod compare;
#[path = "live_data_sync/prepare.rs"]
mod prepare;
#[path = "live_data_sync/read_side.rs"]
mod read_side;
#[path = "live_data_sync/recovery.rs"]
mod recovery;
#[path = "live_data_sync/scope.rs"]
pub(super) mod scope;

use std::{
    collections::HashSet,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
use datazen::{
    connection::application::ConnectionService,
    execution::{
        application::orchestration::RuntimeConnectionUseCases,
        runtime::driver_registry::DriverRegistry,
    },
    history::HistoryService,
    jobs::JobHost,
    migration::data_sync::{
        api::{append_bounded_preview_statement, generate_write_sql_for_table, WriteSqlContext},
        job::artifact::{
            structure_fingerprint, ChangeBlock, ChangeSetArtifact, ColumnMeta, RelationIdentity,
            TableMeta,
        },
        ChangeOperation, ConflictPolicy, Endpoint, LargeValueMode, RowChange, SyncOptions,
        SyncSourceFilter, TableChangeSet, TableMapping, TableResult,
    },
};
use datazen_driver_api::{
    DatabaseDriver, LegacySqlDialect, SyncSourceAdapter, SyncTargetAdapter, TableSchema, Value,
};
use datazen_ui_api::{
    native_data_sync::{
        Comparison, Operation, Page, Preview, Request, Response, ReviewRow, TablePair,
        TableSummary, PAGE_SIZE,
    },
    native_migration_profiles as profile,
    native_transfer::TransferEndpoint,
    native_transfer_scope::SourceSelection,
    DataSyncRowChange,
};

pub(super) use apply::{jobs_host, jobs_lock};
pub(super) use compare::{catalog, supported_engine};

const EXPIRED: &str = "This Data Sync comparison has expired. Compare the tables again.";
const JOBS_UNAVAILABLE: &str = "The local Data Sync job store is unavailable.";
const CANCELLED: &str = "Data Sync comparison cancelled.";
const TTL: Duration = Duration::from_secs(300);

pub(super) struct ExecutionPorts<'a> {
    pub runtime: &'a Arc<RuntimeConnectionUseCases>,
    pub connections: &'a Arc<ConnectionService>,
    pub jobs: Option<&'a JobHost>,
    pub history: &'a HistoryService,
}

#[derive(Default)]
pub(super) struct Session {
    state: Mutex<Selection>,
}

#[derive(Default)]
struct Selection {
    plan: Option<Plan>,
    cancelled: Arc<AtomicBool>,
    applying: Option<Arc<AtomicBool>>,
}

impl Session {
    pub(super) fn discard(&self) {
        if let Ok(mut state) = self.state.lock() {
            state.discard();
        }
    }

    pub(super) fn cancel(&self) {
        if let Ok(mut state) = self.state.lock() {
            if let Some(applying) = &state.applying {
                applying.store(true, Ordering::Release);
            } else {
                state.discard();
            }
        }
    }

    pub(super) fn queue(&self, request: &Request) -> Option<Arc<AtomicBool>> {
        let mut state = self.state.lock().ok()?;
        if matches!(request, Request::Compare { .. } | Request::Discard) {
            state.discard();
        }
        if matches!(request, Request::VerifyRecovery { .. }) && state.applying.is_some() {
            return None;
        }
        if matches!(request, Request::Apply { .. }) {
            if state.applying.is_some() {
                return None;
            }
            let cancelled = Arc::new(AtomicBool::new(false));
            state.applying = Some(Arc::clone(&cancelled));
            Some(cancelled)
        } else {
            Some(Arc::clone(&state.cancelled))
        }
    }

    pub(super) fn queue_failed(&self) {
        if let Ok(mut state) = self.state.lock() {
            state.discard();
            state.applying = None;
        }
    }

    pub(super) async fn run(
        &self,
        registry: &Arc<DriverRegistry>,
        ports: &ExecutionPorts<'_>,
        request: Request,
        cancelled: Arc<AtomicBool>,
        progress: &(dyn Fn(datazen_ui_api::native_data_sync::ApplyJobReceipt) + Sync),
    ) -> Result<Response, String> {
        match request {
            Request::InspectMappings {
                source,
                target,
                tables,
            } => {
                let mappings = compare::inspect_mappings(
                    ports.connections,
                    registry,
                    &source,
                    &target,
                    tables,
                )
                .await?;
                if cancelled.load(Ordering::Acquire) {
                    return Err(CANCELLED.into());
                }
                Ok(Response::InspectedMappings(mappings))
            }
            Request::InspectTable {
                source,
                target,
                table,
            } => {
                let metadata =
                    compare::inspect_table(ports.connections, registry, &source, &target, table)
                        .await?;
                if cancelled.load(Ordering::Acquire) {
                    return Err(CANCELLED.into());
                }
                Ok(Response::Inspected(metadata))
            }
            Request::Compare {
                source,
                target,
                tables,
                scopes,
                options,
            } => {
                if cancelled.load(Ordering::Acquire) {
                    return Err(CANCELLED.into());
                }
                let options = core_options(options);
                let mut plan = if let Some(jobs) = ports.jobs {
                    prepare::run(
                        jobs,
                        ports.connections,
                        registry,
                        prepare::Input {
                            source,
                            target,
                            tables,
                            scopes,
                            options,
                        },
                        &cancelled,
                        progress,
                    )
                    .await?
                } else {
                    compare::run(
                        ports.connections,
                        registry,
                        source,
                        target,
                        tables,
                        scopes,
                        options,
                        Arc::clone(&cancelled),
                    )
                    .await?
                };
                if plan.apply_unavailable.is_none() && ports.jobs.is_none() {
                    plan.apply_unavailable = Some(JOBS_UNAVAILABLE);
                }
                let comparison = plan.comparison();
                let mut state = self.state.lock().map_err(|_| EXPIRED)?;
                if cancelled.load(Ordering::Acquire) || !Arc::ptr_eq(&state.cancelled, &cancelled) {
                    return Err(CANCELLED.into());
                }
                state.plan = Some(plan);
                Ok(Response::Compared(comparison))
            }
            Request::VerifyRecovery {
                job_id,
                state_version,
                source,
                target,
            } => {
                if cancelled.load(Ordering::Acquire) {
                    return Err(CANCELLED.into());
                }
                let jobs = ports.jobs.ok_or(JOBS_UNAVAILABLE)?;
                let details = recovery::verify(
                    jobs,
                    ports.connections,
                    registry,
                    datazen::shared::id::JobId::new(job_id),
                    datazen::shared::id::JobStateVersion::new(state_version),
                    &source,
                    &target,
                )
                .await?;
                // An old review is not authority after recovery verification.
                // Never let a subsequent Apply re-use it.
                self.discard();
                apply::terminal_receipt(&details)
                    .map(Response::RecoveryVerified)
                    .ok_or_else(|| JOBS_UNAVAILABLE.to_owned())
            }
            Request::Discard => Ok(Response::Discarded),
            Request::Apply {
                review,
                confirm_delete,
            } => {
                let result = self
                    .apply(
                        registry,
                        ports,
                        &review,
                        confirm_delete,
                        &cancelled,
                        progress,
                    )
                    .await;
                if let Ok(mut state) = self.state.lock() {
                    state.applying = None;
                }
                result.map(Response::Applied)
            }
            request => {
                let mut state = self.state.lock().map_err(|_| EXPIRED)?;
                if !Arc::ptr_eq(&state.cancelled, &cancelled) {
                    return Err(EXPIRED.into());
                }
                state.review(request)
            }
        }
    }
    async fn apply(
        &self,
        registry: &Arc<DriverRegistry>,
        ports: &ExecutionPorts<'_>,
        review: &str,
        confirm_delete: bool,
        cancelled: &Arc<AtomicBool>,
        progress: &(dyn Fn(datazen_ui_api::native_data_sync::ApplyJobReceipt) + Sync),
    ) -> Result<datazen_ui_api::native_data_sync::ApplyResult, String> {
        let (reviewed, tables, scopes) = {
            let mut state = self.state.lock().map_err(|_| EXPIRED)?;
            if !state
                .applying
                .as_ref()
                .is_some_and(|active| Arc::ptr_eq(active, cancelled))
            {
                return Err(EXPIRED.into());
            }
            let plan = state.active()?;
            let reviewed = plan.reviewed_apply(review, confirm_delete)?;
            // Match React's post-apply compare: keep only matched table pairs
            // represented by the reviewed changes. `ComparedTable.selection`
            // is a source-filter scope, so the reviewed blocks are the source
            // of truth for which tables the user actually selected.
            let selected_tables: HashSet<_> =
                apply::selected_blocks(&reviewed.artifact, &reviewed.selected_indices)
                    .ok_or(EXPIRED)?
                    .map(|block| (block.source_table.as_str(), block.relation.table.as_str()))
                    .collect();
            let mut scopes = std::collections::BTreeMap::new();
            let tables = plan
                .tables
                .iter()
                .filter_map(|table| {
                    if !selected_tables.contains(&(
                        table.result.source_table.as_str(),
                        table.result.target_table.as_str(),
                    )) {
                        return None;
                    }
                    let source_table = table.result.source_table.clone();
                    if let Some(scope) = table.selection.clone() {
                        scopes.insert(source_table.clone(), scope);
                    }
                    Some(TablePair {
                        source_table,
                        target_table: table.result.target_table.clone(),
                    })
                })
                .collect();
            drop(selected_tables);
            state.plan = None;
            (reviewed, tables, scopes)
        };
        if cancelled.load(Ordering::Acquire) {
            return Err("Data Sync Apply cancelled before starting.".into());
        }
        let jobs = ports.jobs.ok_or(JOBS_UNAVAILABLE)?;
        let source = reviewed.source.clone();
        let target = reviewed.target.clone();
        let options = reviewed.options.clone();
        let mut result = apply::run(
            ports.connections,
            ports.runtime,
            jobs,
            ports.history,
            reviewed,
            cancelled,
            progress,
        )
        .await?;
        if let Some(job) = &result.job {
            progress(job.clone());
        }
        if matches!(
            result.outcome,
            datazen_ui_api::DataSyncExecutionOutcome::Committed
                | datazen_ui_api::DataSyncExecutionOutcome::RolledBack
                | datazen_ui_api::DataSyncExecutionOutcome::PartiallyApplied
        ) {
            // The React flow performs a read-only compare after every
            // definitive apply outcome, including a cancelled apply. The
            // apply token has served its purpose here; use a fresh token so
            // cancellation does not suppress the result summary.
            let recompare_cancelled = AtomicBool::new(false);
            result.remaining = prepare::run(
                jobs,
                ports.connections,
                registry,
                prepare::Input {
                    source,
                    target,
                    tables,
                    scopes,
                    options,
                },
                &recompare_cancelled,
                progress,
            )
            .await
            .ok()
            .map(|plan| plan.comparison());
        }
        Ok(result)
    }
}

impl Selection {
    fn discard(&mut self) {
        self.cancelled.store(true, Ordering::Release);
        self.cancelled = Arc::default();
        self.plan = None;
    }

    fn active(&mut self) -> Result<&mut Plan, String> {
        if self
            .plan
            .as_ref()
            .is_some_and(|plan| plan.expires <= Instant::now())
        {
            self.plan = None;
        }
        self.plan.as_mut().ok_or_else(|| EXPIRED.into())
    }

    fn review(&mut self, request: Request) -> Result<Response, String> {
        let active = self.active()?;
        match request {
            Request::Page {
                plan,
                table,
                offset,
                filter,
            } if plan == active.id => active.page(table, offset, filter).map(Response::Page),
            Request::Preview { plan, rows } if plan == active.id => {
                active.preview(rows).map(Response::Preview)
            }
            _ => Err(EXPIRED.into()),
        }
    }
}

struct ComparedTable {
    scope: Option<SyncSourceFilter>,
    selection: Option<SourceSelection>,
    result: TableResult,
    source_schema: TableSchema,
    target_schema: TableSchema,
    offset: usize,
}

struct Plan {
    id: String,
    expires: Instant,
    source: TransferEndpoint,
    target: TransferEndpoint,
    family: String,
    database: String,
    schema: Option<String>,
    driver: Arc<dyn DatabaseDriver>,
    target_reader: Arc<dyn SyncSourceAdapter>,
    target_writer: Arc<dyn SyncTargetAdapter>,
    options: SyncOptions,
    tables: Vec<ComparedTable>,
    incompatible: Vec<(TablePair, Option<SourceSelection>)>,
    apply_unavailable: Option<&'static str>,
    review: Option<Review>,
}

struct Review {
    id: String,
    selection: HashSet<usize>,
    deletes: usize,
}

impl Plan {
    #[allow(clippy::too_many_arguments)]
    fn new(
        source: TransferEndpoint,
        target: TransferEndpoint,
        family: String,
        database: String,
        schema: Option<String>,
        driver: Arc<dyn DatabaseDriver>,
        target_reader: Arc<dyn SyncSourceAdapter>,
        target_writer: Arc<dyn SyncTargetAdapter>,
        options: SyncOptions,
        tables: Vec<ComparedTable>,
        incompatible: Vec<(TablePair, Option<SourceSelection>)>,
        apply_unavailable: Option<&'static str>,
    ) -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            expires: Instant::now() + TTL,
            source,
            target,
            family,
            database,
            schema,
            driver,
            target_reader,
            target_writer,
            options,
            tables,
            incompatible,
            apply_unavailable,
            review: None,
        }
    }

    fn comparison(&self) -> Comparison {
        let tables = self
            .tables
            .iter()
            .map(|table| TableSummary {
                table: TablePair {
                    source_table: table.result.source_table.clone(),
                    target_table: table.result.target_table.clone(),
                },
                columns: table.result.columns.clone(),
                inserts: table.result.insert_count(),
                updates: table.result.update_count(),
                deletes: table.result.delete_count(),
                unchanged: table.result.unchanged_row_count(),
            })
            .collect();
        let default_rows = self
            .tables
            .iter()
            .flat_map(|table| {
                table
                    .result
                    .rows
                    .iter()
                    .enumerate()
                    .filter(|(_, row)| row.selected)
                    .map(|(index, _)| table.offset + index)
            })
            .collect();
        Comparison {
            plan: self.id.clone(),
            tables,
            incompatible: self
                .incompatible
                .iter()
                .map(|(table, _)| table.clone())
                .collect(),
            default_rows,
            apply_unavailable: self.apply_unavailable.map(str::to_owned),
        }
    }

    fn page(
        &self,
        table: String,
        offset: usize,
        filter: Option<Operation>,
    ) -> Result<Page, String> {
        let compared = self
            .tables
            .iter()
            .find(|entry| entry.result.source_table == table)
            .ok_or("That table is outside the Data Sync comparison.")?;
        let rows = || {
            compared.result.rows.iter().enumerate().filter(|(_, row)| {
                filter.is_none_or(|operation| operation == ui_operation(row.operation))
            })
        };
        let total = rows().count();
        let rows = rows()
            .skip(offset)
            .take(PAGE_SIZE)
            .map(|(index, row)| ReviewRow {
                id: compared.offset + index,
                change: ui_row(row),
            })
            .collect();
        Ok(Page {
            plan: self.id.clone(),
            table,
            offset,
            total,
            rows,
        })
    }

    fn preview(&mut self, ids: Vec<usize>) -> Result<Preview, String> {
        self.review = None;
        let selected: HashSet<_> = ids.iter().copied().collect();
        if selected.is_empty() || selected.len() != ids.len() {
            return Err("Select Data Sync rows to preview.".into());
        }
        let mut statements = Vec::new();
        let mut bytes = 2;
        let mut inserts = 0;
        let mut updates = 0;
        let mut deletes = 0;
        let dialect = LegacySqlDialect::new(self.driver.as_ref());
        for table in &self.tables {
            let mut changes = Vec::new();
            for (index, row) in table.result.rows.iter().enumerate() {
                if !selected.contains(&(table.offset + index)) {
                    continue;
                }
                if !self.options.allows(row.operation) {
                    return Err(
                        "A selected row is outside the allowed Data Sync operations.".into(),
                    );
                }
                match row.operation {
                    ChangeOperation::Insert => inserts += 1,
                    ChangeOperation::Update => updates += 1,
                    ChangeOperation::Delete => deletes += 1,
                    ChangeOperation::Unchanged => {
                        return Err("That row has no Data Sync changes.".into());
                    }
                }
                changes.push(RowChange {
                    selected: true,
                    ..row.clone()
                });
            }
            if changes.is_empty() {
                continue;
            }
            let context = WriteSqlContext {
                family: &self.family,
                database: &self.database,
                schema: self.schema.as_deref(),
                schema_obj: &table.target_schema,
                preview_source: self.target_reader.as_ref(),
                preview_target: self.target_writer.as_ref(),
                dialect: &dialect,
                identity_insert_requires_session_toggle: self
                    .driver
                    .explicit_identity_insert_requires_session_toggle(),
            };
            let change_set = TableChangeSet {
                source_table: table.result.source_table.clone(),
                target_table: table.result.target_table.clone(),
                changes,
            };
            for statement in generate_write_sql_for_table(
                &context,
                &change_set,
                &table.result.columns,
                &table.result.column_types,
                &table.result.primary_keys,
                self.options.conflict_policy,
            )
            .map_err(|_| "Could not render SQL for the selected Data Sync changes.")?
            {
                append_bounded_preview_statement(&mut statements, &mut bytes, statement).map_err(
                    |_| "Data Sync SQL preview exceeds its size limit. Select fewer rows.",
                )?;
            }
        }
        if inserts + updates + deletes != selected.len() {
            return Err("A selected row is outside this Data Sync comparison.".into());
        }
        let review = uuid::Uuid::new_v4().to_string();
        self.review = Some(Review {
            id: review.clone(),
            selection: selected,
            deletes,
        });
        Ok(Preview {
            review,
            statements: statements
                .into_iter()
                .map(|statement| statement.preview_sql)
                .collect(),
            inserts,
            updates,
            deletes,
            apply_unavailable: self.apply_unavailable.map(str::to_owned),
        })
    }
    fn reviewed_apply(
        &self,
        review_id: &str,
        confirm_delete: bool,
    ) -> Result<apply::ReviewedApply, String> {
        let review = self
            .review
            .as_ref()
            .filter(|review| review.id == review_id)
            .ok_or(EXPIRED)?;
        if let Some(reason) = self.apply_unavailable {
            return Err(reason.into());
        }
        if review.deletes > 0 && !confirm_delete {
            return Err("Confirm the reviewed Data Sync deletions before applying.".into());
        }
        let endpoint = |side: &TransferEndpoint| {
            let scope = side
                .sql_scope
                .as_ref()
                .ok_or(datazen_driver_bundle::file::SYNC_READ_ONLY)?;
            // The persisted job body does not include these process-local
            // endpoint bindings. The runtime supplies freshly verified sessions.
            Ok::<_, String>(Endpoint::new(
                String::new(),
                &scope.database,
                scope.schema.clone(),
            ))
        };
        let source = endpoint(&self.source)?;
        let target = endpoint(&self.target)?;
        let mut blocks = Vec::new();
        let mut selected_indices = Vec::with_capacity(review.selection.len());
        let mut mappings = Vec::with_capacity(self.tables.len());
        let mut table_meta = Vec::with_capacity(self.tables.len());
        for table in &self.tables {
            let result = &table.result;
            let relation = RelationIdentity {
                database: target.database.clone(),
                schema: target.schema.clone(),
                table: result.target_table.clone(),
            };
            table_meta.push(TableMeta {
                relation: relation.clone(),
                columns: result
                    .columns
                    .iter()
                    .zip(&result.column_types)
                    .map(|(name, data_type)| ColumnMeta {
                        name: name.clone(),
                        data_type: data_type.clone(),
                    })
                    .collect(),
                pk_columns: result.primary_keys.clone(),
                unchanged_count: result.unchanged_row_count(),
                source_filter: table.scope.clone(),
            });
            let mut mapping = TableMapping::mapped(&result.source_table, &result.target_table);
            mapping.source_filter = table.scope.clone();
            mappings.push(mapping);
            for (index, row) in result.rows.iter().enumerate() {
                let block = ChangeBlock {
                    relation: relation.clone(),
                    operation: row.operation,
                    key: row.key.clone(),
                    before: row.target_row.clone(),
                    after: row.source_row.clone(),
                    column_names: result.columns.clone(),
                    pk_columns: result.primary_keys.clone(),
                    changed_columns: row.changed_columns.clone(),
                    source_table: result.source_table.clone(),
                };
                if review.selection.contains(&(table.offset + index)) {
                    selected_indices.push(blocks.len());
                }
                blocks.push(block);
            }
        }
        if selected_indices.len() != review.selection.len() {
            return Err(EXPIRED.into());
        }
        let artifact = ChangeSetArtifact {
            plan_id: self.id.clone(),
            digest: String::new(),
            source,
            target,
            family: self.family.clone(),
            mappings,
            blocks,
            table_meta,
            structure_fingerprint: structure_fingerprint(
                self.tables
                    .iter()
                    .flat_map(|table| [&table.source_schema, &table.target_schema]),
            ),
            created_at: chrono::Utc::now().to_rfc3339(),
        };
        Ok(apply::ReviewedApply {
            source: self.source.clone(),
            target: self.target.clone(),
            artifact,
            selected_indices,
            options: self.options.clone(),
            destructive_confirmed: confirm_delete,
        })
    }
}

fn core_options(options: profile::SyncOptions) -> SyncOptions {
    SyncOptions {
        insert: options.insert,
        update: options.update,
        delete: options.delete,
        batch_size: options.batch_size,
        large_value_mode: match options.large_value_mode {
            profile::SyncLargeValueMode::Full => LargeValueMode::Full,
            profile::SyncLargeValueMode::Hash => LargeValueMode::Hash,
        },
        conflict_policy: match options.conflict_policy {
            profile::SyncConflictPolicy::Abort => ConflictPolicy::Abort,
            profile::SyncConflictPolicy::Skip => ConflictPolicy::Skip,
            profile::SyncConflictPolicy::Force => ConflictPolicy::Force,
        },
        ..SyncOptions::default()
    }
}

fn ui_operation(operation: ChangeOperation) -> Operation {
    match operation {
        ChangeOperation::Insert => Operation::Insert,
        ChangeOperation::Update => Operation::Update,
        ChangeOperation::Delete => Operation::Delete,
        ChangeOperation::Unchanged => Operation::Unchanged,
    }
}

fn ui_row(row: &RowChange) -> DataSyncRowChange {
    let row_values = |values: &Vec<Option<Value>>| {
        values
            .iter()
            .map(|value| value.as_ref().map(ui_value))
            .collect()
    };
    DataSyncRowChange {
        operation: ui_operation(row.operation),
        key: row.key.iter().map(ui_value).collect(),
        source_row: row.source_row.as_ref().map(row_values),
        target_row: row.target_row.as_ref().map(row_values),
        changed_columns: row.changed_columns.clone(),
        selected: row.selected,
    }
}

fn ui_value(value: &Value) -> serde_json::Value {
    match value {
        Value::Null => serde_json::Value::Null,
        Value::Bool(value) => (*value).into(),
        Value::Integer(value) => (*value).into(),
        Value::Float(value) if value.is_finite() => (*value).into(),
        Value::Float(value) => value.to_string().into(),
        Value::String(value) | Value::Timestamp(value) => value.clone().into(),
        Value::Bytes(value) => BASE64.encode(value).into(),
        Value::Json(value) => value.clone(),
    }
}

#[cfg(test)]
#[path = "live_data_sync/tests.rs"]
mod tests;
