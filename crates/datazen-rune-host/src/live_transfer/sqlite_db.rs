use super::super::live_transfer_scope;
use super::{driver, fingerprint, identity, profile, tables, TransferObservation, MAIN, SQLITE};
use datazen::connection::application::ConnectionService;
use datazen::execution::runtime::driver_registry::DriverRegistry;
use datazen::migration::data_transfer::{
    build_preview, enforce_transfer_pairing, execute_transfer_data_with_write_observer,
    inspect_tables,
    model::{ColumnMapping, Endpoint, TableInspectResult, TableMappingStatus, TransferOptions},
    plan_store::fingerprint_schemas,
    recordset::SourceScope,
    TableMapping, TransferJob, TransferMode, ValueFormatter, WriteMode,
};
use datazen_driver_api::{ConnectionHandle, DatabaseDriver, TableSchema};
use datazen_ui_api::native_transfer::{NativeTransferRequest, NativeTransferReview};
use std::collections::{HashMap, HashSet};

struct Plan {
    job: TransferJob,
    fingerprint: String,
    source_schemas: HashMap<String, TableSchema>,
    inspected: Vec<TableInspectResult>,
    scope: SourceScope,
}

pub(super) async fn review(
    service: &ConnectionService,
    registry: &DriverRegistry,
    request: &NativeTransferRequest,
) -> Result<NativeTransferReview, String> {
    if request.source.connection_id == request.target.connection_id
        || request.source.identity == request.target.identity
    {
        return Err("Select two different SQLite files.".into());
    }
    let options = super::super::live_sql_transfer::database_options(request.options)?;
    let mut target = profile(service, &request.target.connection_id).await?;
    if target.read_only {
        return Err("The target is read-only.".into());
    }
    target.read_only = true;
    let mut source = profile(service, &request.source.connection_id).await?;
    source.read_only = true;
    let driver = driver(registry).await?;
    let sh = driver
        .connect(&source)
        .await
        .map_err(|_| "Could not open the source for review.")?;
    let result = async {
        let th = driver
            .connect(&target)
            .await
            .map_err(|_| "Could not open the target for review.")?;
        let result = async {
            if identity(driver.as_ref(), &sh).await? != request.source.identity
                || identity(driver.as_ref(), &th).await? != request.target.identity
            {
                return Err("The selected SQLite file changed. Review the transfer again.".into());
            }
            let plan = prepare(driver.as_ref(), &sh, &th, request, options).await?;
            let source_selection = live_transfer_scope::summarize(
                driver.as_ref(),
                &sh,
                &plan.job.source,
                &plan.job.tables[0],
                plan.scope,
                plan.inspected
                    .first()
                    .and_then(|table| table.source_row_count),
            )
            .await?;
            Ok(NativeTransferReview {
                fingerprint: plan.fingerprint,
                source_selection,
            })
        }
        .await;
        let _ = driver.disconnect(th).await;
        result
    }
    .await;
    let _ = driver.disconnect(sh).await;
    result
}

pub(super) async fn verify(
    driver: &dyn DatabaseDriver,
    source: &ConnectionHandle,
    target: &ConnectionHandle,
    request: &NativeTransferRequest,
    options: TransferOptions,
) -> Result<(), String> {
    let expected = request
        .reviewed_schema
        .as_deref()
        .ok_or("Review the source selection before executing.")?;
    let plan = prepare(driver, source, target, request, options).await?;
    if plan.fingerprint != expected {
        return Err(
            "The selected table structure or source selection changed. Review it again.".into(),
        );
    }
    Ok(())
}

async fn prepare(
    driver: &dyn DatabaseDriver,
    source: &ConnectionHandle,
    target: &ConnectionHandle,
    request: &NativeTransferRequest,
    options: TransferOptions,
) -> Result<Plan, String> {
    let source_tables = tables(driver, source).await?;
    let target_tables = tables(driver, target).await?;
    if !source_tables
        .iter()
        .any(|table| table.name == request.source.table)
        || !target_tables
            .iter()
            .any(|table| table.name == request.target.table)
    {
        return Err("Both selected tables must still exist.".into());
    }
    let source_schema = driver
        .get_table_schema(source, &request.source.table, MAIN, None)
        .await
        .map_err(|_| "Could not read the source table structure.")?;
    let target_schema = driver
        .get_table_schema(target, &request.target.table, MAIN, None)
        .await
        .map_err(|_| "Could not read the target table structure.")?;
    let mut seen_source = HashSet::new();
    let mut seen_target = HashSet::new();
    if request.columns.is_empty()
        || request.columns.iter().any(|(left, right)| {
            !seen_source.insert(left)
                || !seen_target.insert(right)
                || !source_schema
                    .columns
                    .iter()
                    .any(|column| &column.name == left)
                || !target_schema
                    .columns
                    .iter()
                    .any(|column| &column.name == right)
        })
    {
        return Err("Review the column mappings before transfer.".into());
    }

    let mut mapping = TableMapping::auto(request.source.table.clone());
    mapping.target_table = request.target.table.clone();
    mapping.column_mappings = request
        .columns
        .iter()
        .map(|(source_column, target_column)| ColumnMapping {
            source_column: source_column.clone(),
            target_column: target_column.clone(),
            skip: false,
            target_native_type: None,
        })
        .collect();
    live_transfer_scope::apply(&mut mapping, &request.source_selection)?;
    let job = TransferJob {
        source: Endpoint {
            db_session_id: source.id.clone(),
            database: MAIN.into(),
            schema: None,
        },
        target: Some(Endpoint {
            db_session_id: target.id.clone(),
            database: MAIN.into(),
            schema: None,
        }),
        sql_file_target: None,
        mode: TransferMode::Data,
        write_mode: WriteMode::Insert,
        tables: vec![mapping],
        options,
    };
    let scope = live_transfer_scope::validate(&job.tables[0], &source_schema, driver)?;
    let fingerprint = fingerprint(&(
        fingerprint_schemas([
            ("source".into(), Some(source_schema.clone())),
            ("target".into(), Some(target_schema.clone())),
        ])
        .map_err(|_| "Could not identify the reviewed table structures.")?,
        &job.tables,
        &job.options,
    ))?;
    let source_schemas = HashMap::from([(request.source.table.clone(), source_schema)]);
    let target_schemas = HashMap::from([(request.target.table.clone(), target_schema)]);
    let inspected = inspect_tables(
        &source_tables,
        &target_tables,
        &job.tables,
        &source_schemas,
        &target_schemas,
        job.mode,
        &HashMap::new(),
    );
    let pairing = enforce_transfer_pairing(SQLITE, SQLITE)
        .map_err(|_| "The SQLite transfer pairing is unavailable.")?;
    let plan = build_preview(&job, &inspected, &pairing, &source_schemas, true, None)
        .map_err(|_| "Could not validate the SQLite transfer plan.")?;
    if !plan.can_execute
        || !inspected
            .iter()
            .any(|table| table.enabled && table.status == TableMappingStatus::Matched)
    {
        return Err("The selected SQLite transfer plan cannot execute.".into());
    }
    Ok(Plan {
        job,
        fingerprint,
        source_schemas,
        inspected,
        scope,
    })
}

pub(super) async fn execute(
    driver: &dyn DatabaseDriver,
    source: &ConnectionHandle,
    target: &ConnectionHandle,
    request: NativeTransferRequest,
    options: TransferOptions,
    observation: &mut TransferObservation,
) -> Result<u64, String> {
    let plan = prepare(driver, source, target, &request, options).await?;
    if request
        .reviewed_schema
        .as_ref()
        .is_some_and(|expected| expected != &plan.fingerprint)
    {
        return Err(
            "The selected table structure or source selection changed. Review it again.".into(),
        );
    }
    let result = execute_transfer_data_with_write_observer(
        driver,
        source,
        driver,
        target,
        &plan.job,
        &plan.inspected,
        &plan.source_schemas,
        &ValueFormatter::SameFamily,
        None,
        false,
        None,
        None,
        Some(observation.write_observer()),
    )
    .await
    .map_err(|_| "SQLite Data Transfer failed before reporting a commit.")?;
    observation.observe(result)
}
