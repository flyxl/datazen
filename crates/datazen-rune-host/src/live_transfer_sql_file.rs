//! Native SQL artifact export. The independent window owns the destination
//! capability and the worker only reads the reviewed source connection.

use datazen_driver_bundle::file as local_db;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use datazen::connection::application::ConnectionService;
use datazen::execution::runtime::driver_registry::DriverRegistry;
use datazen::history::{HistoryService, MigrationRunRecord};
use datazen::migration::data_transfer::model::{
    ColumnMapping, DdlPreviewItem, Endpoint, SqlFileCompression, SqlFileEncoding, SqlFileTarget,
    TransferOptions,
};
use datazen::migration::data_transfer::plan_store::fingerprint_schemas;
use datazen::migration::data_transfer::sql_file;
use datazen::migration::data_transfer::structure;
use datazen::migration::data_transfer::transfer::adapter_registry::SyncAdapterRegistry;
use datazen::migration::data_transfer::{
    inspect_tables, TableInspectResult, TableMapping, TransferJob, TransferMode, WriteMode,
};
use datazen_driver_api::{
    ConnectionHandle, DatabaseDriver, DriverCategory, SyncSourceAdapter, SyncTargetAdapter,
    TableInfo, TableSchema, TableType,
};
use datazen_ui_api::native_transfer::{
    NativeSqlFileCompression, NativeSqlFileDestination, NativeSqlFileEncoding, NativeSqlFileMode,
    NativeSqlFileReview, NativeSqlFileTableMapping, NativeSqlFileTableReview,
    NativeSqlFileTransferRequest, NativeSqlFileWriteMode, TransferEndpoint, TransferSide,
};
use sha2::{Digest, Sha256};

const PICK_ERROR: &str = "Choose a valid SQL output file (.sql or .sql.gz).";
const EXPIRED: &str = "Review this SQL file export again before running it.";
const CANCELLED: &str = "SQL file export was cancelled.";
const REVIEW_LIFETIME: Duration = Duration::from_secs(300);

pub(super) async fn dialects(registry: &DriverRegistry) -> Vec<String> {
    let mut supported = Vec::new();
    for id in registry.available_types() {
        if registry.get(&id).await.is_some_and(|driver| {
            driver.driver_type() == id
                && driver.driver_category() == DriverCategory::Sql
                && driver.sql_literal_dialect().is_some()
        }) {
            supported.push(id);
        }
    }
    supported
}

/// The destination is valid in one adapter, once selected by its save dialog.
/// An unsubmitted review and a published file have independent lifetimes.
#[derive(Default)]
pub(super) struct FileAuthorization {
    picked: Option<(NativeSqlFileDestination, PathBuf)>,
    review_pending: Option<(u32, NativeSqlFileTransferRequest)>,
    approval: Option<(NativeSqlFileTransferRequest, Instant)>,
    running: Option<(u32, Arc<AtomicBool>)>,
}

impl FileAuthorization {
    pub(super) fn pick(&mut self, path: PathBuf) -> Result<NativeSqlFileDestination, String> {
        if self.running.is_some() {
            return Err("Wait for the SQL file export to finish.".into());
        }
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or(PICK_ERROR)?
            .to_owned();
        let compression = if name.to_ascii_lowercase().ends_with(".sql.gz") {
            SqlFileCompression::Gzip
        } else {
            SqlFileCompression::None
        };
        sql_file::validate_output_path(&path, compression).map_err(|_| PICK_ERROR)?;
        let parent = path
            .parent()
            .and_then(|parent| parent.canonicalize().ok())
            .ok_or(PICK_ERROR)?;
        let path = parent.join(&name);
        destination_stamp(&path)?;
        let destination = NativeSqlFileDestination {
            token: uuid::Uuid::new_v4().to_string(),
            display_name: name,
        };
        self.discard_review();
        self.picked = Some((destination.clone(), path));
        Ok(destination)
    }

    pub(super) fn discard_review(&mut self) {
        self.review_pending = None;
        self.approval = None;
    }

    pub(super) fn prepare_review(
        &mut self,
        epoch: u32,
        request: &NativeSqlFileTransferRequest,
    ) -> Option<PathBuf> {
        if self.running.is_some() || request.reviewed_schema.is_some() {
            return None;
        }
        let path = self.path_for(request)?;
        self.discard_review();
        self.review_pending = Some((epoch, request.clone()));
        Some(path)
    }

    pub(super) fn review_completed(
        &mut self,
        epoch: u32,
        result: &Result<NativeSqlFileReview, String>,
    ) {
        if self
            .review_pending
            .as_ref()
            .is_none_or(|(current, _)| *current != epoch)
        {
            return;
        }
        if let (Some((_, mut request)), Ok(review)) = (self.review_pending.take(), result) {
            request.reviewed_schema = Some(review.fingerprint.clone());
            self.approval = Some((request, Instant::now()));
        }
    }

    pub(super) fn claim(
        &mut self,
        epoch: u32,
        request: &NativeSqlFileTransferRequest,
    ) -> Option<(PathBuf, Arc<AtomicBool>)> {
        if self.running.is_some()
            || self
                .approval
                .as_ref()
                .is_none_or(|(reviewed, approved_at)| {
                    reviewed != request || approved_at.elapsed() >= REVIEW_LIFETIME
                })
        {
            return None;
        }
        let path = self.path_for(request)?;
        self.discard_review();
        let cancelled = Arc::new(AtomicBool::new(false));
        self.running = Some((epoch, Arc::clone(&cancelled)));
        Some((path, cancelled))
    }

    pub(super) fn cancel(&mut self) -> bool {
        let Some((_, flag)) = &self.running else {
            return false;
        };
        flag.store(true, Ordering::Release);
        true
    }

    pub(super) fn completed(&mut self, epoch: u32) {
        if self
            .running
            .as_ref()
            .is_some_and(|(current, _)| *current == epoch)
        {
            self.running = None;
        }
    }

    pub(super) fn queue_failed(&mut self) {
        self.discard_review();
        self.running = None;
    }

    fn path_for(&self, request: &NativeSqlFileTransferRequest) -> Option<PathBuf> {
        let (destination, path) = self.picked.as_ref()?;
        (destination == &request.destination).then(|| path.clone())
    }
}

impl Drop for FileAuthorization {
    fn drop(&mut self) {
        self.cancel();
    }
}

fn destination_stamp(path: &Path) -> Result<Option<(u64, std::time::SystemTime)>, String> {
    match std::fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_file() => metadata
            .modified()
            .map(|modified| Some((metadata.len(), modified)))
            .map_err(|_| "Could not verify the selected output file.".into()),
        Ok(_) => Err("Choose a regular SQL output file.".into()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err("Could not verify the selected output file.".into()),
    }
}

struct Source {
    driver: Arc<dyn DatabaseDriver>,
    handle: ConnectionHandle,
    endpoint: Endpoint,
}

async fn open_source(
    service: &ConnectionService,
    registry: &DriverRegistry,
    picked: &TransferEndpoint,
    destination: &Path,
) -> Result<Source, String> {
    if picked.sql_scope.is_some() {
        let connection =
            super::live_sql_transfer::Side::load(service, registry, picked, TransferSide::Source)
                .await?;
        let handle = connection.open(picked, true).await?;
        return Ok(Source {
            driver: Arc::clone(&connection.driver),
            endpoint: connection.endpoint(&handle),
            handle,
        });
    }
    let mut config = super::live_transfer::profile(service, &picked.connection_id).await?;
    if datazen_driver_bundle::file::identity(destination)
        .is_ok_and(|identity| identity == picked.identity)
    {
        return Err("Select an output file different from the source database.".into());
    }
    config.read_only = true;
    let driver = super::transfer_support::file_driver(registry).await?;
    let handle = driver
        .connect(&config)
        .await
        .map_err(|_| "Could not open the source database.")?;
    if super::live_transfer::identity(driver.as_ref(), &handle)
        .await
        .as_deref()
        != Ok(picked.identity.as_str())
    {
        let _ = driver.disconnect(handle).await;
        return Err("The source database changed. Select the source table again.".into());
    }
    let endpoint = Endpoint {
        db_session_id: handle.id.clone(),
        database: local_db::CATALOG.to_owned(),
        schema: None,
    };
    Ok(Source {
        driver,
        handle,
        endpoint,
    })
}

type AdapterPair = (Arc<dyn SyncSourceAdapter>, Arc<dyn SyncTargetAdapter>);

struct Plan {
    job: TransferJob,
    inspected: Vec<TableInspectResult>,
    schemas: HashMap<String, TableSchema>,
    target: Arc<dyn DatabaseDriver>,
    adapters: Option<AdapterPair>,
    ddl: Vec<DdlPreviewItem>,
    review: NativeSqlFileReview,
}

fn target_spec(request: &NativeSqlFileTransferRequest) -> SqlFileTarget {
    use NativeSqlFileCompression as Compression;
    use NativeSqlFileEncoding as Encoding;
    SqlFileTarget {
        file_token: request.destination.token.clone(),
        database_type: request.dialect.clone(),
        database: request.database.clone(),
        schema: request.schema.clone(),
        encoding: Some(match request.encoding {
            Encoding::Utf8 => SqlFileEncoding::Utf8,
            Encoding::Utf8Bom => SqlFileEncoding::Utf8Bom,
            Encoding::Utf16Le => SqlFileEncoding::Utf16Le,
            Encoding::Utf16Be => SqlFileEncoding::Utf16Be,
        }),
        compression: Some(match request.compression {
            Compression::None => SqlFileCompression::None,
            Compression::Gzip => SqlFileCompression::Gzip,
        }),
    }
}

async fn prepare(
    registry: &DriverRegistry,
    source: &Source,
    request: &NativeSqlFileTransferRequest,
    destination: &Path,
) -> Result<Plan, String> {
    let mut target_spec = target_spec(request);
    target_spec
        .normalize_qualifiers()
        .map_err(|error| error.to_string())?;
    sql_file::validate_output_path(destination, target_spec.normalized_compression()).map_err(
        |_| match request.compression {
            NativeSqlFileCompression::None => "Select an available destination ending in .sql.",
            NativeSqlFileCompression::Gzip => "Select an available destination ending in .sql.gz.",
        },
    )?;
    let stamp = destination_stamp(destination)?;
    let explicit = target_spec.normalized_database_type();
    let target = if let Some(dialect) = explicit {
        registry
            .get(&dialect.to_owned())
            .await
            .filter(|driver| {
                driver.driver_type() == dialect && driver.driver_category() == DriverCategory::Sql
            })
            .ok_or("The selected SQL file dialect is unavailable.")?
    } else {
        Arc::clone(&source.driver)
    };
    sql_file::validate_target_scope_for_driver(target.as_ref(), &target_spec)
        .map_err(|error| error.to_string())?;
    let mode = match request.mode {
        NativeSqlFileMode::Structure => TransferMode::Structure,
        NativeSqlFileMode::Data => TransferMode::Data,
        NativeSqlFileMode::StructureAndData => TransferMode::StructureAndData,
    };
    let endpoint = &source.endpoint;
    let driver = source.driver.as_ref();
    let handle = &source.handle;
    let (tables, mappings, mut schemas) = selected_tables(source, &request.tables).await?;
    let write_mode = match request.options.write_mode {
        NativeSqlFileWriteMode::Insert => WriteMode::Insert,
        NativeSqlFileWriteMode::TruncateInsert => WriteMode::TruncateInsert,
        NativeSqlFileWriteMode::DropCreateInsert => WriteMode::DropCreateInsert,
    };
    let options = TransferOptions {
        batch_size: request.options.batch_size,
        stop_on_error: request.options.stop_on_error,
        confirmed_destructive: request.options.confirmed_destructive,
        use_target_default_collation: request.options.use_target_default_collation,
    };
    options.validate().map_err(|error| error.to_string())?;
    if write_mode.is_destructive() && !options.confirmed_destructive {
        return Err(
            "Confirm the destructive SQL file statements before reviewing the export.".into(),
        );
    }
    let job = TransferJob {
        source: endpoint.clone(),
        target: None,
        sql_file_target: Some(target_spec),
        mode,
        write_mode,
        tables: mappings,
        options,
    };
    sql_file::validate_target_dialect_job(&job).map_err(|error| error.to_string())?;
    for mapping in &job.tables {
        let schema = schemas
            .get(&mapping.source_table)
            .ok_or("Source table structure is unavailable.")?;
        super::live_transfer_scope::validate(mapping, schema, driver)?;
    }

    let source_type = driver.driver_type().to_owned();
    let target_type = target.driver_type().to_owned();
    let adapters = SyncAdapterRegistry::new();
    let pair = adapters
        .ensure_pair(&source_type, &target_type)
        .ok()
        .and_then(|()| {
            adapters
                .get_source(&source_type)
                .zip(adapters.get_target(&target_type))
        });
    let cross_dialect = source_type != target_type;
    if cross_dialect && pair.is_none() {
        return Err("The selected dialects do not support SQL file conversion.".into());
    }
    validate_target_table_names(
        &job.tables,
        pair.as_ref().map(|(_, target)| target.as_ref()),
    )?;
    if let Some((from, _)) = &pair {
        structure::enrich_source_types(from.as_ref(), driver, handle, endpoint, &mut schemas)
            .await
            .map_err(|_| "Could not verify the source column types.")?;
    }
    let mut inspected = inspect_tables(
        &tables,
        &[],
        &job.tables,
        &schemas,
        &HashMap::new(),
        mode,
        &HashMap::new(),
    );
    if let Some((from, to)) = &pair {
        structure::validate_transfer_source_columns(&job, &inspected, &schemas, from.as_ref())
            .map_err(|_| "The selected source columns cannot be exported.")?;
        structure::enrich_create_new_target_types(
            &mut inspected,
            &schemas,
            from.as_ref(),
            to.as_ref(),
        );
        structure::validate_transfer_column_types(
            &job,
            &inspected,
            &schemas,
            from.as_ref(),
            to.as_ref(),
        )
        .map_err(|_| "The selected dialect cannot represent the reviewed columns.")?;
    }
    if cross_dialect {
        if let Some((from, _)) = &pair {
            sql_file::validate_target_ir(
                from.as_ref(),
                driver,
                target.as_ref(),
                &schemas,
                &inspected,
            )
            .map_err(|_| "The selected dialect cannot represent the reviewed source types.")?;
        }
    }
    let ddl = if mode == TransferMode::Data {
        Vec::new()
    } else {
        if let Some((from, _)) = &pair {
            structure::validate_source_structure_metadata(
                from.as_ref(),
                driver,
                handle,
                endpoint,
                &schemas,
                &inspected,
            )
            .await
            .map_err(|_| {
                "The selected table contains structure that cannot be exported faithfully."
            })?;
        }
        sql_file::build_structure_plan(
            pair.as_ref().map(|(from, _)| from.as_ref()),
            pair.as_ref().map(|(_, to)| to.as_ref()),
            target.as_ref(),
            &job,
            &inspected,
            &schemas,
        )
        .map_err(|_| "Could not produce a valid SQL structure preview for the selected table.")?
    };
    let stamp = format!("{stamp:?}");
    let source_fingerprint = fingerprint_schemas(
        schemas
            .iter()
            .map(|(name, schema)| (name.clone(), Some(schema.clone()))),
    )
    .map_err(|_| "Could not verify the source structure.")?;
    let frozen = serde_json::to_vec(&(
        source_fingerprint,
        stamp,
        &ddl,
        &job.tables,
        &job.sql_file_target,
        mode,
        write_mode,
        &job.options,
    ))
    .map_err(|_| "Could not freeze the SQL file preview.")?;
    let review = NativeSqlFileReview {
        fingerprint: format!("{:x}", Sha256::digest(frozen)),
        statements: ddl.iter().map(|item| item.ddl.clone()).collect(),
        estimated_rows: None,
        tables: Vec::new(),
    };
    Ok(Plan {
        job,
        inspected,
        schemas,
        target,
        adapters: pair.filter(|_| cross_dialect),
        ddl,
        review,
    })
}

/// Resolve every selected name against the same verified catalog. Passing
/// only these rows to inspect_tables prevents implicit selection of other
/// relations in the schema.
async fn selected_tables(
    source: &Source,
    selections: &[NativeSqlFileTableMapping],
) -> Result<
    (
        Vec<TableInfo>,
        Vec<TableMapping>,
        HashMap<String, TableSchema>,
    ),
    String,
> {
    let mut selected = HashSet::new();
    if selections.is_empty()
        || selections
            .iter()
            .any(|table| !selected.insert(table.source_table.as_str()))
    {
        return Err("Select one or more distinct source tables to export.".into());
    }
    let endpoint = &source.endpoint;
    let mut catalog = HashMap::new();
    for table in source
        .driver
        .get_tables(
            &source.handle,
            &endpoint.database,
            endpoint.normalized_schema(),
        )
        .await
        .map_err(|_| "Could not read the source table catalog.")?
    {
        if matches!(table.table_type, TableType::Table)
            && selected.contains(table.name.as_str())
            && datazen::migration::data_transfer::metadata::table_in_endpoint_schema(
                endpoint, &table,
            )
            && catalog.insert(table.name.clone(), table).is_some()
        {
            return Err("A selected source table name is ambiguous in the source scope.".into());
        }
    }
    let mut tables = Vec::with_capacity(selections.len());
    let mut mappings = Vec::with_capacity(selections.len());
    let mut schemas = HashMap::with_capacity(selections.len());
    for selection in selections {
        let table = catalog
            .remove(&selection.source_table)
            .ok_or("A selected source base table is no longer available.")?;
        let schema = source
            .driver
            .get_table_schema(
                &source.handle,
                &table.name,
                &endpoint.database,
                endpoint.normalized_schema(),
            )
            .await
            .map_err(|_| "Could not read a selected source table structure.")?;
        mappings.push(mapping(selection, &schema)?);
        schemas.insert(table.name.clone(), schema);
        tables.push(table);
    }
    Ok((tables, mappings, schemas))
}

fn validate_target_table_names(
    mappings: &[TableMapping],
    adapter: Option<&dyn SyncTargetAdapter>,
) -> Result<(), String> {
    let case_sensitive = adapter.is_some_and(|adapter| adapter.object_names_are_case_sensitive());
    let mut names = HashSet::new();
    for mapping in mappings {
        let name = if case_sensitive {
            mapping.target_table.clone()
        } else {
            mapping.target_table.to_ascii_lowercase()
        };
        if !names.insert(name) {
            return Err("Each selected source table needs a different output table name.".into());
        }
    }
    Ok(())
}

fn mapping(
    request: &NativeSqlFileTableMapping,
    schema: &TableSchema,
) -> Result<TableMapping, String> {
    let target = request.target_table.trim();
    if target.is_empty() || target.chars().any(char::is_control) {
        return Err("Enter a valid SQL output table name.".into());
    }
    let columns = request.columns.clone().unwrap_or_else(|| {
        schema
            .columns
            .iter()
            .map(|column| (column.name.clone(), column.name.clone()))
            .collect()
    });
    let mut source_names = HashSet::new();
    let mut target_names = HashSet::new();
    if columns.is_empty()
        || columns.iter().any(|(from, to)| {
            !source_names.insert(from)
                || !target_names.insert(to)
                || to.trim().is_empty()
                || to.chars().any(char::is_control)
                || !schema.columns.iter().any(|column| &column.name == from)
        })
    {
        return Err("Review the source and output column mappings.".into());
    }
    let mut mapping = TableMapping::auto(request.source_table.clone());
    mapping.target_table = target.to_owned();
    mapping.create_new = true;
    mapping.column_mappings = columns
        .into_iter()
        .map(|(source_column, target_column)| ColumnMapping {
            source_column,
            target_column,
            skip: false,
            target_native_type: None,
        })
        .collect();
    super::live_transfer_scope::apply(&mut mapping, &request.source_selection)?;
    Ok(mapping)
}

pub(super) async fn review(
    service: &ConnectionService,
    registry: &DriverRegistry,
    request: NativeSqlFileTransferRequest,
    destination: PathBuf,
) -> Result<NativeSqlFileReview, String> {
    let source = open_source(service, registry, &request.source, &destination).await?;
    let result = async {
        let mut plan = prepare(registry, &source, &request, &destination).await?;
        if plan.job.mode != TransferMode::Structure {
            for mapping in &plan.job.tables {
                let schema = plan
                    .schemas
                    .get(&mapping.source_table)
                    .ok_or("Source table structure is unavailable.")?;
                let driver = source.driver.as_ref();
                let scope = super::live_transfer_scope::validate(mapping, schema, driver)?;
                let approximate = plan
                    .inspected
                    .iter()
                    .find(|table| table.source_table == mapping.source_table)
                    .and_then(|table| table.source_row_count);
                let source_selection = super::live_transfer_scope::summarize(
                    driver,
                    &source.handle,
                    &plan.job.source,
                    mapping,
                    scope,
                    approximate,
                )
                .await?;
                plan.review.tables.push(NativeSqlFileTableReview {
                    source_table: mapping.source_table.clone(),
                    target_table: mapping.target_table.clone(),
                    source_selection,
                });
            }
            plan.review.estimated_rows =
                plan.review.tables.iter().try_fold(0_u64, |total, table| {
                    total.checked_add(table.source_selection.estimated_rows?)
                });
        }
        Ok(plan.review)
    }
    .await;
    let _ = source.driver.disconnect(source.handle).await;
    result
}

async fn execute(
    service: &ConnectionService,
    registry: &DriverRegistry,
    request: &NativeSqlFileTransferRequest,
    destination: PathBuf,
    cancelled: Arc<AtomicBool>,
) -> Result<u64, String> {
    let fingerprint = request.reviewed_schema.as_deref().ok_or(EXPIRED)?;
    if cancelled.load(Ordering::Acquire) {
        return Err(CANCELLED.into());
    }
    let source = open_source(service, registry, &request.source, &destination).await?;
    let result = async {
        let plan = prepare(registry, &source, request, &destination).await?;
        if fingerprint != plan.review.fingerprint {
            return Err(
                "The source structure or output file changed. Review the export again.".into(),
            );
        }
        if cancelled.load(Ordering::Acquire) {
            return Err(CANCELLED.into());
        }
        let exported = sql_file::execute_with_target(
            source.driver.as_ref(),
            plan.target.as_ref(),
            plan.adapters.as_ref().map(|(from, _)| from.as_ref()),
            plan.adapters.as_ref().map(|(_, to)| to.as_ref()),
            &source.handle,
            &plan.job,
            &plan.inspected,
            &plan.schemas,
            destination,
            Some(cancelled),
            Some(&plan.ddl),
        )
        .await
        .map_err(|_| {
            "Could not generate or publish the SQL file. Check the destination and review again."
        })?;
        if exported.cancelled {
            return Err(CANCELLED.into());
        }
        if exported.partial {
            return Err("SQL generation was incomplete. The output file was not published.".into());
        }
        Ok(exported.rows_inserted)
    }
    .await;
    let _ = source.driver.disconnect(source.handle).await;
    result
}

pub(super) async fn run(
    service: &ConnectionService,
    registry: &DriverRegistry,
    history: &HistoryService,
    request: NativeSqlFileTransferRequest,
    destination: PathBuf,
    cancelled: Arc<AtomicBool>,
) -> Result<u64, String> {
    let started_at = chrono::Utc::now().to_rfc3339();
    let result = execute(service, registry, &request, destination, cancelled).await;
    let complete = result.is_ok();
    let selected_count = request.tables.len() as u64;
    let cancelled = result
        .as_ref()
        .err()
        .is_some_and(|error| error == CANCELLED);
    let status = if complete {
        "completed"
    } else if cancelled {
        "cancelled"
    } else {
        "failed"
    };
    let record = MigrationRunRecord {
        id: uuid::Uuid::new_v4().to_string(),
        operation: "dataTransfer".to_owned(),
        status: status.to_owned(),
        outcome: if complete { "success" } else { "not_started" }.to_owned(),
        phase: "finished".to_owned(),
        profile_id: None,
        profile_revision: None,
        source_connection_id: Some(request.source.connection_id),
        target_connection_id: None,
        started_at,
        finished_at: Some(chrono::Utc::now().to_rfc3339()),
        selected_count,
        committed_count: if complete { selected_count } else { 0 },
        failed_count: if !complete && !cancelled {
            selected_count
        } else {
            0
        },
        conflict_count: 0,
        cancelled,
        rollback_outcome: if complete {
            "notRequired"
        } else {
            "notStarted"
        }
        .to_owned(),
        error_summary: result.as_ref().err().cloned(),
        confirmed_data_rows: Vec::new(),
        recovery_target_digest: None,
        transfer_recovery_scope: None,
    };
    if history.save_migration_run(&record).await.is_err() {
        tracing::warn!(run_id = %record.id, "Could not save terminal SQL file transfer history");
    }
    result
}

#[cfg(test)]
#[path = "live_transfer_sql_file/tests.rs"]
mod tests;
