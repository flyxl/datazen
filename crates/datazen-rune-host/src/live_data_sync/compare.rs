use datazen_driver_bundle::file as local_db;
use std::{
    collections::{BTreeMap, HashSet},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};

use datazen::{
    connection::application::ConnectionService,
    execution::runtime::driver_registry::DriverRegistry,
    migration::{
        data_sync::{
            check_table_gate,
            compare::diff_changed_columns,
            compare_table_pages_to_sink,
            filter_validation::{
                resolve_key_contracts, validate_filter_endpoints, validate_filter_schemas,
            },
            keyset_source::DriverKeysetSource,
            mapping::{unmapped_tables, UnmappedTable},
            require_data_sync_family, ChangeOperation, DataSyncError, Row, RowChange,
            RowChangeSink, RowPageSource, SyncOptions, SyncSourceFilter,
        },
        data_transfer::transfer::adapter_registry::SyncAdapterRegistry,
    },
    schema::application::scope::metadata_schema,
};
use datazen_driver_api::{
    ConnectionConfig, DatabaseDriver, SyncKeyValue, SyncSourceAdapter, TableSchema, Value,
};
use datazen_ui_api::{
    native_data_sync::{MappingInspection, TableEditorMetadata, TableMappingStatus, TablePair},
    native_transfer::{
        NativeSqlScope, TransferCatalog, TransferChoice, TransferEndpoint, NATIVE_SYNC_ROW_LIMIT,
    },
    native_transfer_scope::SourceSelection,
};

use super::{
    read_side::{
        comparison_family, distinct_endpoints, require_table_pair, table_keys, table_schemas,
        ReadSide,
    },
    scope, ComparedTable, Plan,
};

const MAX_TABLES: usize = 128;
const MAX_REVIEW_ROWS: usize = 10_000;

pub(in super::super) fn supported_engine(engine: &str) -> bool {
    local_db::supports(engine) || require_data_sync_family(engine, engine).is_ok()
}

pub(in super::super) async fn catalog(
    service: &ConnectionService,
    registry: &DriverRegistry,
    choice: TransferChoice,
) -> Result<TransferCatalog, String> {
    let config =
        super::super::transfer_support::read_profile(service, &choice.connection_id).await?;
    let engine = &config.database_type;
    if local_db::supports(engine) || !supported_engine(engine) {
        return Err("The selected server driver does not support Data Sync.".into());
    }
    let driver = registry
        .get(engine)
        .await
        .ok_or("The Data Sync driver is unavailable.")?;
    crate::live_tunnels::require_direct_native_connection(&config)?;
    let scope = match &choice.requested_scope {
        Some(requested) => {
            super::super::live_sql_transfer::scope_for_selection(&config, requested)?
        }
        None => server_scope(driver.as_ref(), &config)?,
    };
    super::super::live_sql_transfer::catalog_in_scope(registry, config, choice, scope, true).await
}

pub(super) fn server_scope(
    driver: &dyn DatabaseDriver,
    config: &ConnectionConfig,
) -> Result<NativeSqlScope, String> {
    let database = config
        .database
        .as_ref()
        .filter(|database| !database.trim().is_empty())
        .cloned()
        .ok_or("Save an explicit database in the connection profile.")?;
    let schema = metadata_schema(driver, None, None, config.schema.as_deref());
    if driver.has_schema_level() && schema.is_none() {
        return Err("Save an explicit schema in the connection profile.".into());
    }
    Ok(NativeSqlScope {
        engine: config.database_type.clone(),
        database,
        schema,
    })
}

pub(super) fn reviewed_server_scope(
    driver: &dyn DatabaseDriver,
    config: &ConnectionConfig,
    reviewed: &NativeSqlScope,
    explicit_scope: bool,
) -> Result<NativeSqlScope, String> {
    let current = if explicit_scope {
        super::super::live_sql_transfer::scope_for_selection(config, reviewed)?
    } else {
        server_scope(driver, config)?
    };
    if current != *reviewed {
        return Err("The selected connection scope changed. Select it again.".into());
    }
    Ok(current)
}

pub(super) async fn inspect_table(
    service: &ConnectionService,
    registry: &DriverRegistry,
    source_endpoint: &TransferEndpoint,
    target_endpoint: &TransferEndpoint,
    table: TablePair,
) -> Result<TableEditorMetadata, String> {
    distinct_endpoints(source_endpoint, target_endpoint)?;
    let source = ReadSide::open(service, registry, source_endpoint).await?;
    let result = match ReadSide::open(service, registry, target_endpoint).await {
        Ok(target) => {
            let result = async {
                let family = comparison_family(&source, &target)?;
                let (source_schema, target_schema) =
                    table_schemas(&source, &target, &table).await?;
                let primary_keys = table_keys(&family, &source_schema, &target_schema)?;
                let columns = source_schema
                    .columns
                    .into_iter()
                    .map(|column| column.name)
                    .collect();
                Ok(TableEditorMetadata {
                    table,
                    columns,
                    primary_keys,
                })
            }
            .await;
            target.close().await;
            result
        }
        Err(error) => Err(error),
    };
    source.close().await;
    result
}

pub(super) async fn inspect_mappings(
    service: &ConnectionService,
    registry: &DriverRegistry,
    source_endpoint: &TransferEndpoint,
    target_endpoint: &TransferEndpoint,
    tables: Vec<TablePair>,
    include_unmapped: bool,
) -> Result<Vec<MappingInspection>, String> {
    let mut sources = HashSet::new();
    let mut targets = HashSet::new();
    if tables.is_empty()
        || tables.len() > MAX_TABLES
        || tables.iter().any(|table| {
            table.source_table.is_empty()
                || table.target_table.is_empty()
                || !sources.insert(&table.source_table)
                || !targets.insert(&table.target_table)
        })
    {
        return Err(format!(
            "Select between 1 and {MAX_TABLES} distinct table pairs."
        ));
    }
    distinct_endpoints(source_endpoint, target_endpoint)?;
    let source = ReadSide::open(service, registry, source_endpoint).await?;
    let result = match ReadSide::open(service, registry, target_endpoint).await {
        Ok(target) => {
            let result = async {
                let family = comparison_family(&source, &target)?;
                let source_names = source.table_names().await?;
                let target_names = target.table_names().await?;
                let mut inspections = Vec::with_capacity(tables.len());
                for table in tables {
                    require_table_pair(&source_names, &target_names, &table)?;
                    let source_schema = source.table_schema(&table.source_table).await?;
                    let target_schema = target.table_schema(&table.target_table).await?;
                    let incompatible_reason =
                        check_table_gate(&family, &source_schema, &target_schema)
                            .into_incompatible_reason();
                    inspections.push(MappingInspection {
                        table,
                        status: if incompatible_reason.is_some() {
                            TableMappingStatus::Incompatible
                        } else {
                            TableMappingStatus::Matched
                        },
                        incompatible_reason,
                    });
                }
                if include_unmapped {
                    fn sorted(names: &HashSet<String>) -> Vec<&str> {
                        let mut names = names.iter().map(String::as_str).collect::<Vec<_>>();
                        names.sort_unstable();
                        names
                    }
                    let unmatched = unmapped_tables(
                        sorted(&source_names),
                        sorted(&target_names),
                        inspections.iter().map(|row| {
                            (
                                row.table.source_table.as_str(),
                                row.table.target_table.as_str(),
                            )
                        }),
                    )
                    .collect::<Vec<_>>();
                    inspections.extend(unmatched.into_iter().map(|name| {
                        let (source, target, status) = match name {
                            UnmappedTable::Source(name) => {
                                (name, "", TableMappingStatus::UnmappedSource)
                            }
                            UnmappedTable::Target(name) => {
                                ("", name, TableMappingStatus::UnmappedTarget)
                            }
                        };
                        MappingInspection {
                            table: TablePair {
                                source_table: source.to_owned(),
                                target_table: target.to_owned(),
                            },
                            status,
                            incompatible_reason: None,
                        }
                    }));
                }
                Ok(inspections)
            }
            .await;
            target.close().await;
            result
        }
        Err(error) => Err(error),
    };
    source.close().await;
    result
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn run(
    service: &ConnectionService,
    registry: &DriverRegistry,
    source_endpoint: TransferEndpoint,
    target_endpoint: TransferEndpoint,
    tables: Vec<TablePair>,
    scopes: BTreeMap<String, SourceSelection>,
    options: SyncOptions,
    cancel: Arc<AtomicBool>,
) -> Result<Plan, String> {
    options.validate().map_err(|error| error.to_string())?;
    let mut sources = HashSet::new();
    let mut targets = HashSet::new();
    if tables.is_empty()
        || tables.len() > MAX_TABLES
        || tables.iter().any(|table| {
            table.source_table.is_empty()
                || table.target_table.is_empty()
                || !sources.insert(&table.source_table)
                || !targets.insert(&table.target_table)
        })
    {
        return Err(format!(
            "Select between 1 and {MAX_TABLES} distinct table pairs."
        ));
    }
    if scopes.keys().any(|table| !sources.contains(table)) {
        return Err("A Data Sync filter refers to a table outside this comparison.".into());
    }
    distinct_endpoints(&source_endpoint, &target_endpoint)?;
    let source = ReadSide::open(service, registry, &source_endpoint).await?;
    let comparison = match ReadSide::open(service, registry, &target_endpoint).await {
        Ok(target) => {
            let comparison = compare_pair(
                &source,
                &target,
                source_endpoint,
                target_endpoint,
                tables,
                scopes,
                options,
                cancel,
            )
            .await;
            target.close().await;
            comparison
        }
        Err(error) => Err(error),
    };
    source.close().await;
    comparison
}

async fn compare_pair(
    source: &ReadSide,
    target: &ReadSide,
    source_endpoint: TransferEndpoint,
    target_endpoint: TransferEndpoint,
    tables: Vec<TablePair>,
    mut scopes: BTreeMap<String, SourceSelection>,
    options: SyncOptions,
    cancel: Arc<AtomicBool>,
) -> Result<Plan, String> {
    let family = comparison_family(source, target)?;
    let single_read = local_db::supports(&family);
    let adapters = SyncAdapterRegistry::new();
    adapters
        .ensure_pair(&source.engine, &target.engine)
        .map_err(|_| "The selected Data Sync driver adapters are unavailable.")?;
    let read_adapter = |engine| {
        adapters
            .get_source(engine)
            .ok_or("Data Sync row reading is unavailable.")
    };
    let source_reader = read_adapter(&source.engine)?;
    let target_reader = read_adapter(&target.engine)?;
    let target_writer = adapters
        .get_target(&target.engine)
        .ok_or("Data Sync SQL preview is unavailable.")?;
    // File sources use one exhaustive bounded query per table. A predicate can
    // additionally look up an exact counterpart, so pin its detached singleton
    // read connection for that comparison too. Other engines use their
    // dedicated stable snapshot port for keyset pages and exact lookups.
    let mut snapshots = Vec::new();
    let compare = async {
        let needs_lookup = scopes.values().any(has_predicate);
        if !single_read || needs_lookup {
            for side in [source, target] {
                let snapshot = if single_read {
                    side.driver.begin_transaction(&side.handle).await
                } else {
                    side.driver.begin_read_snapshot(&side.handle).await
                }
                .map_err(|_| "Could not establish a stable Data Sync read snapshot.")?;
                snapshots.push((side, snapshot));
            }
        }
        let source_names = source.table_names().await?;
        let target_names = target.table_names().await?;
        let mut offset = 0;
        let mut bytes = 0;
        let mut compared = Vec::with_capacity(tables.len());
        let mut incompatible = Vec::new();
        for table in tables {
            if cancel.load(Ordering::Acquire) {
                return Err("Data Sync comparison cancelled.".into());
            }
            require_table_pair(&source_names, &target_names, &table)?;
            let scope = scopes.remove(&table.source_table);
            let needs_lookup = scope.as_ref().is_some_and(has_predicate);
            let filter = scope
                .as_ref()
                .map(scope::to_core)
                .transpose()
                .map_err(|_| FILTER_INVALID)?
                .flatten();
            let source_schema = source.table_schema(&table.source_table).await?;
            let target_schema = target.table_schema(&table.target_table).await?;
            if table_keys(&family, &source_schema, &target_schema).is_err() {
                incompatible.push((table, scope));
                continue;
            }
            if !single_read
                && [
                    source_schema.table_options.supports_consistent_snapshot,
                    target_schema.table_options.supports_consistent_snapshot,
                ]
                .into_iter()
                .any(|supported| supported != Some(true))
            {
                return Err(
                    "A selected table cannot provide a consistent snapshot for Data Sync.".into(),
                );
            }
            let mut sink = ReviewSink {
                rows: Vec::new(),
                remaining: MAX_REVIEW_ROWS - offset,
                bytes,
            };
            let mut result = compare_table(
                source,
                target,
                &family,
                &table,
                &source_schema,
                &target_schema,
                Arc::clone(&source_reader),
                Arc::clone(&target_reader),
                &options,
                filter.as_ref(),
                needs_lookup,
                Arc::clone(&cancel),
                &mut sink,
            )
            .await?;
            result.rows = sink.rows;
            result.column_types = source_schema
                .columns
                .iter()
                .map(|column| column.data_type.clone())
                .collect();
            let next = offset + result.rows.len();
            compared.push(ComparedTable {
                scope: filter,
                selection: scope,
                result,
                source_schema,
                target_schema,
                offset,
            });
            offset = next;
            bytes = sink.bytes;
        }
        Ok::<_, String>((compared, incompatible))
    }
    .await;
    for (side, snapshot) in snapshots {
        let _ = side.driver.rollback(snapshot).await;
    }
    let (tables, incompatible) = compare?;
    let reason = if single_read {
        Some(local_db::SYNC_READ_ONLY)
    } else if target.read_only {
        Some("The selected target connection is read-only.")
    } else {
        None
    };
    Ok(Plan::new(
        source_endpoint,
        target_endpoint,
        family,
        target.database.clone(),
        target.schema.clone(),
        Arc::clone(&target.driver),
        target_reader,
        target_writer,
        options,
        tables,
        incompatible,
        reason,
    ))
}

fn has_predicate(selection: &SourceSelection) -> bool {
    selection
        .predicate
        .as_ref()
        .is_some_and(|predicate| !predicate.filters.is_empty())
}

#[allow(clippy::too_many_arguments)]
async fn compare_table(
    source: &ReadSide,
    target: &ReadSide,
    family: &str,
    table: &TablePair,
    source_schema: &TableSchema,
    target_schema: &TableSchema,
    source_adapter: Arc<dyn SyncSourceAdapter>,
    target_adapter: Arc<dyn SyncSourceAdapter>,
    options: &SyncOptions,
    filter: Option<&SyncSourceFilter>,
    needs_lookup: bool,
    cancel: Arc<AtomicBool>,
    sink: &mut ReviewSink,
) -> Result<datazen::migration::data_sync::TableResult, String> {
    let keys = table_keys(family, source_schema, target_schema)?;
    let columns: Vec<_> = source_schema
        .columns
        .iter()
        .map(|column| column.name.clone())
        .collect();
    let indexes = keys
        .iter()
        .map(|key| columns.iter().position(|name| name == key))
        .collect::<Option<Vec<_>>>()
        .ok_or("The primary key is missing from the compared columns.")?;
    let (source_keys, target_keys) = resolve_key_contracts(
        &keys,
        source_adapter.as_ref(),
        target_adapter.as_ref(),
        source_schema,
        target_schema,
        &table.source_table,
        &table.target_table,
    )
    .map_err(|_| "A selected primary key is not supported for Data Sync.")?;
    let limit = if let Some(filter) = filter {
        validate_filter_schemas(
            filter,
            source_schema,
            target_schema,
            &table.source_table,
            &table.target_table,
        )
        .map_err(|_| FILTER_INVALID)?;
        validate_filter_endpoints(
            filter,
            &keys,
            source.driver.as_ref(),
            target.driver.as_ref(),
            source_adapter.as_ref(),
            target_adapter.as_ref(),
            source_schema,
            target_schema,
            &source_keys,
            &target_keys,
            &table.source_table,
        )
        .map_err(|_| FILTER_INVALID)?;
        filter
            .recordset_limit(source_schema)
            .map_err(|_| FILTER_INVALID)?
    } else {
        None
    };
    let open = |side: &ReadSide,
                name: &str,
                adapter,
                key_contracts,
                schema: &TableSchema,
                filter: Option<&SyncSourceFilter>| {
        let types = schema
            .columns
            .iter()
            .map(|column| (column.name.clone(), column.data_type.clone()))
            .collect();
        DriverKeysetSource::new(
            Arc::clone(&side.driver),
            side.handle.clone(),
            name.into(),
            Some(side.database.clone()),
            side.schema.clone(),
            columns.clone(),
            keys.clone(),
            side.driver.quote_char(),
            family,
            adapter,
            key_contracts,
            filter.cloned(),
            types,
            None,
        )
        .map_err(|_| "Could not construct the Data Sync keyset reader.")
    };
    let (source_lookup, target_lookup) = if needs_lookup {
        let source_lookup = open(
            source,
            &table.source_table,
            Arc::clone(&source_adapter),
            source_keys.clone(),
            source_schema,
            None,
        )?;
        let target_lookup = open(
            target,
            &table.target_table,
            Arc::clone(&target_adapter),
            target_keys.clone(),
            target_schema,
            None,
        )?;
        (Some(source_lookup), Some(target_lookup))
    } else {
        (None, None)
    };
    let reader = |reader| ComparisonReader {
        reader,
        single_read: local_db::supports(&family),
        key_limit: limit,
    };
    let mut source = reader(open(
        source,
        &table.source_table,
        source_adapter,
        source_keys,
        source_schema,
        filter,
    )?);
    let mut target = reader(open(
        target,
        &table.target_table,
        target_adapter,
        target_keys,
        target_schema,
        filter,
    )?);
    let mut scoped_sink = ScopedReviewSink {
        sink,
        source_lookup,
        target_lookup,
        options,
        indexes: &indexes,
        columns: &columns,
        unchanged: 0,
    };
    let mut result = compare_table_pages_to_sink(
        &table.source_table,
        &table.target_table,
        &indexes,
        &columns,
        options,
        &mut source,
        &mut target,
        Some(Arc::clone(&cancel)),
        &mut scoped_sink,
    )
    .await
    .map_err(|error| safe_compare_error(error, &cancel))?;
    result.unchanged_count += scoped_sink.unchanged;
    result.columns = columns;
    result.primary_keys = keys;
    Ok(result)
}

const FILTER_INVALID: &str =
    "A Data Sync filter or row range is invalid for the selected source and target.";
const REVIEW_BOUND: &str =
    "Data Sync comparison exceeds its review limit. Select fewer tables or rows.";
const SINGLE_READ_BOUND: &str = "Data Sync input exceeds its single-read row limit.";

fn safe_compare_error(error: DataSyncError, cancel: &AtomicBool) -> String {
    let message = error.to_string();
    if cancel.load(Ordering::Acquire) {
        "Data Sync comparison cancelled.".into()
    } else if message.contains(REVIEW_BOUND) {
        REVIEW_BOUND.into()
    } else if message.contains(SINGLE_READ_BOUND) {
        local_db::sync_row_limit_message(NATIVE_SYNC_ROW_LIMIT)
    } else {
        "Could not read the selected Data Sync rows.".into()
    }
}

struct ComparisonReader {
    reader: DriverKeysetSource,
    single_read: bool,
    key_limit: Option<u64>,
}

#[async_trait::async_trait]
impl RowPageSource for ComparisonReader {
    fn comparison_key_limit(&self) -> Option<u64> {
        self.key_limit
    }

    async fn next_page(
        &mut self,
        after: Option<&[Value]>,
        limit: u32,
    ) -> Result<Vec<Row>, DataSyncError> {
        if !self.single_read {
            return self.reader.next_page(after, limit).await;
        }
        if after.is_some() {
            return Ok(Vec::new());
        }
        let max = NATIVE_SYNC_ROW_LIMIT + 1;
        let read_limit = self
            .key_limit
            .map_or(max, |limit| limit.min(u64::from(max)) as u32);
        let rows = self.reader.next_page(None, read_limit).await?;
        if rows.len() > NATIVE_SYNC_ROW_LIMIT as usize {
            return Err(DataSyncError::validation(SINGLE_READ_BOUND));
        }
        Ok(rows)
    }

    fn normalize_key(&self, key: &[Value]) -> Result<Vec<SyncKeyValue>, DataSyncError> {
        self.reader.normalize_key(key)
    }
}

struct ScopedReviewSink<'a> {
    sink: &'a mut ReviewSink,
    source_lookup: Option<DriverKeysetSource>,
    target_lookup: Option<DriverKeysetSource>,
    options: &'a SyncOptions,
    indexes: &'a [usize],
    columns: &'a [String],
    unchanged: usize,
}

#[async_trait::async_trait]
impl RowChangeSink for ScopedReviewSink<'_> {
    async fn push(&mut self, mut change: RowChange) -> Result<(), DataSyncError> {
        match (change.operation, &self.source_lookup, &self.target_lookup) {
            (ChangeOperation::Delete, Some(source), _) => {
                // The target predicate bounds deletion candidates. A row
                // omitted by the source predicate is not evidence of absence.
                if source.read_key(&change.key).await?.is_some() {
                    return Ok(());
                }
            }
            (ChangeOperation::Insert, _, Some(target)) => {
                if let Some(target_row) = target.read_key(&change.key).await? {
                    let source_row = change.source_row.take().ok_or_else(|| {
                        DataSyncError::validation("Data Sync source row is missing")
                    })?;
                    let columns =
                        diff_changed_columns(&source_row, &target_row, self.columns, self.indexes);
                    if columns.is_empty() {
                        self.unchanged += 1;
                        return Ok(());
                    }
                    change = RowChange::update(
                        change.key,
                        source_row,
                        target_row,
                        columns,
                        self.options,
                    );
                }
            }
            _ => {}
        }
        self.sink.push(change).await
    }

    async fn unchanged(&mut self) -> Result<(), DataSyncError> {
        self.sink.unchanged().await
    }
}

struct ReviewSink {
    rows: Vec<RowChange>,
    remaining: usize,
    bytes: usize,
}

#[async_trait::async_trait]
impl RowChangeSink for ReviewSink {
    async fn push(&mut self, change: RowChange) -> Result<(), DataSyncError> {
        let bytes = serde_json::to_vec(&change)
            .map_err(|_| DataSyncError::validation(REVIEW_BOUND))?
            .len();
        self.bytes = self.bytes.saturating_add(bytes);
        if self.remaining == 0 || self.bytes > 8 * 1024 * 1024 {
            return Err(DataSyncError::validation(REVIEW_BOUND));
        }
        self.remaining -= 1;
        self.rows.push(change);
        Ok(())
    }

    async fn unchanged(&mut self) -> Result<(), DataSyncError> {
        Ok(())
    }
}
