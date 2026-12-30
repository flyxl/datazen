use super::super::{
    live_transfer_scope,
    transfer_insert::{insert_job, Plan},
    transfer_support::{fingerprint, with_connection},
};
use super::NAME;
use super::{driver, identity, profile, tables, TransferObservation, FILE_ENGINE, MAIN};
use datazen::connection::application::ConnectionService;
use datazen::execution::runtime::driver_registry::DriverRegistry;
use datazen::migration::data_transfer::{
    build_preview, enforce_transfer_pairing, inspect_tables,
    model::{Endpoint, TableMappingStatus, TransferOptions},
    plan_store::fingerprint_schemas,
};
use datazen_driver_api::{ConnectionConfig, ConnectionHandle, DatabaseDriver};
use datazen_ui_api::native_transfer::{NativeTransferRequest, NativeTransferReview};
use std::collections::HashMap;
use std::sync::Arc;

struct Files {
    driver: Arc<dyn DatabaseDriver>,
    source: ConnectionConfig,
    target: ConnectionConfig,
    options: TransferOptions,
}

impl Files {
    async fn load(
        service: &ConnectionService,
        registry: &DriverRegistry,
        request: &NativeTransferRequest,
    ) -> Result<Self, String> {
        super::require_distinct_files(&request.source, &request.target)?;
        let options = super::super::live_sql_transfer::database_options(request.options)?;
        let mut target = profile(service, &request.target.connection_id).await?;
        if target.read_only {
            return Err("The target is read-only.".into());
        }
        target.read_only = true;
        let mut source = profile(service, &request.source.connection_id).await?;
        source.read_only = true;
        let driver = driver(registry).await?;

        Ok(Self {
            driver,
            source,
            target,
            options,
        })
    }
}

async fn verify_pair(
    driver: &dyn DatabaseDriver,
    source: &ConnectionHandle,
    target: &ConnectionHandle,
    request: &NativeTransferRequest,
) -> Result<(), String> {
    if identity(driver, source).await? != request.source.identity
        || identity(driver, target).await? != request.target.identity
    {
        return Err(format!(
            "The selected {NAME} file changed. Review the transfer again."
        ));
    }

    Ok(())
}

pub(super) async fn review(
    service: &ConnectionService,
    registry: &DriverRegistry,
    request: &NativeTransferRequest,
) -> Result<NativeTransferReview, String> {
    let files = Files::load(service, registry, request).await?;
    let driver = files.driver.as_ref();
    with_connection(
        driver,
        &files.source,
        "Could not open the source for review.".into(),
        async |source| {
            with_connection(
                driver,
                &files.target,
                "Could not open the target for review.".into(),
                async |target| {
                    verify_pair(driver, source, target, request).await?;
                    let plan =
                        prepare(driver, source, target, request, files.options, None).await?;
                    plan.review().await
                },
            )
            .await
        },
    )
    .await
}

pub(super) async fn run(
    service: &ConnectionService,
    registry: &DriverRegistry,
    request: &NativeTransferRequest,
    observation: &mut TransferObservation,
) -> Result<u64, String> {
    let Files {
        driver,
        source,
        mut target,
        options,
    } = Files::load(service, registry, request).await?;
    let driver = driver.as_ref();
    let expected = request.reviewed_schema.as_deref();
    with_connection(
        driver,
        &source,
        format!("Could not reopen the source {NAME} file."),
        async |source| {
            // Close the read-only target before opening it for writes. A stale review
            // must leave both the selected file and its journal untouched.
            with_connection(
                driver,
                &target,
                format!("Could not reopen the target {NAME} file."),
                async |preview| {
                    verify_pair(driver, source, preview, request).await?;
                    if expected.is_some() || request.source_selection.has_selection() {
                        let fingerprint =
                            expected.ok_or("Review the source selection before executing.")?;
                        prepare(
                            driver,
                            source,
                            preview,
                            request,
                            options.clone(),
                            Some(fingerprint),
                        )
                        .await?;
                    }
                    Ok(())
                },
            )
            .await?;

            target.read_only = false;
            with_connection(
                driver,
                &target,
                format!("Could not open the target {NAME} file for writes."),
                async |target| {
                    if identity(driver, target).await? != request.target.identity {
                        return Err(format!(
                            "The target {NAME} file changed. Review the transfer again."
                        ));
                    }
                    let plan = prepare(driver, source, target, request, options, expected).await?;
                    plan.execute(observation).await
                },
            )
            .await
        },
    )
    .await
}

async fn prepare<'a>(
    driver: &'a dyn DatabaseDriver,
    source: &'a ConnectionHandle,
    target: &'a ConnectionHandle,
    request: &NativeTransferRequest,
    options: TransferOptions,
    expected: Option<&str>,
) -> Result<Plan<'a>, String> {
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
    let endpoint = |handle: &ConnectionHandle| Endpoint {
        db_session_id: handle.id.clone(),
        database: MAIN.into(),
        schema: None,
    };
    let job = insert_job(
        request,
        endpoint(source),
        endpoint(target),
        &source_schema,
        &target_schema,
        options,
    )?;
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
    let pairing = enforce_transfer_pairing(FILE_ENGINE, FILE_ENGINE)
        .map_err(|_| format!("The {NAME} transfer pairing is unavailable."))?;
    let plan = build_preview(&job, &inspected, &pairing, &source_schemas, true, None)
        .map_err(|_| format!("Could not validate the {NAME} transfer plan."))?;
    if !plan.can_execute
        || !inspected
            .iter()
            .any(|table| table.enabled && table.status == TableMappingStatus::Matched)
    {
        return Err(format!("The selected {NAME} transfer plan cannot execute."));
    }
    if expected.is_some_and(|reviewed| reviewed != fingerprint) {
        return Err(
            "The selected table structure or source selection changed. Review it again.".into(),
        );
    }
    Ok(Plan {
        source: (driver, source),
        target: (driver, target),
        failed: super::local_db::TRANSFER_FAILED,
        job,
        fingerprint,
        source_schemas,
        inspected,
        scope,
        adapters: None,
    })
}
