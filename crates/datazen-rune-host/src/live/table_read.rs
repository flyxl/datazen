//! Native data-page and filter SQL preview wiring over the Core table-read API.

use std::sync::{Arc, Mutex};

use datazen::execution::application::orchestration::RuntimeConnectionUseCases;
use datazen::execution::target::ExecutionTarget;
use datazen::shared::id::{ConnectionId, Counter};
use datazen::table_browsing::api::{
    read_native_table_page_with_plan, NativeTableDefaultOrder, TableReadRequest, TargetBinding,
    TargetCommandRunner,
};
use datazen::table_editing::change_set::RowChangeTableContext;
use datazen_driver_api::filters::SortCondition;
use datazen_driver_bundle::file as local_db;
use datazen_ui_api::{ColumnFilter, ColumnSort, NativeTablePage, NativeTableRowCount, TablePage};

use super::{
    bound_structure, grid_export, live_table_transaction, native_cell_presentation,
    navigator_values, table_cell_text, table_command_runner::SessionRunner,
    table_filters::structured_conditions, table_schema_receipt, LiveSession, QueuedSqlAdmission,
};

/// Fresh preview only for the current ordinary file-backed table.
#[allow(clippy::too_many_arguments)]
pub(super) async fn preview_live_table(
    session: &Arc<Mutex<LiveSession>>,
    table: &str,
    page: u32,
    page_size: u32,
    default_order: NativeTableDefaultOrder,
    count_strategy: Option<datazen_driver_api::CountStrategy>,
    sort: Option<ColumnSort>,
    filter: Option<ColumnFilter>,
    structured: Vec<datazen_ui_api::FilterCondition>,
    raw_preview: Option<String>,
) -> Result<datazen_ui_api::NativeAppliedTablePlan, String> {
    let (driver, handle, target, connection) = {
        let s = session
            .lock()
            .map_err(|_| "The table session is unavailable.")?;
        let driver = s.driver.clone().ok_or("The table session is closed.")?;
        if !s.is_open() || !local_db::supports(&driver.driver_type()) {
            return Err(format!(
                "The {} table session is unavailable.",
                local_db::NAME
            ));
        }
        (
            driver,
            s.handle.clone().ok_or("The table session is closed.")?,
            s.table_targets.resolve(table)?,
            s.connection.clone().ok_or("Missing connection.")?,
        )
    };
    let runner = SessionRunner {
        pinned: Some((Arc::clone(&driver), handle)),
        session: Arc::clone(session),
        inline: None,
    };
    if let Some(fragment) = raw_preview.as_deref() {
        if !driver.supports_raw_where_filter() || filter.is_some() || !structured.is_empty() {
            return Err(
                "The raw preview is unavailable for this table or filter combination.".into(),
            );
        }
        datazen::table_browsing::executor::raw_where::validate_native_preview_predicate(
            driver.as_ref(),
            fragment,
        )?;
    }
    let request = datazen::table_browsing::api::TableReadPreviewRequest {
        manual_handle: None,
        context: RowChangeTableContext {
            connection_id: connection,
            db_session_id: "datazen-native".into(),
            driver_type: driver.driver_type(),
            database: Some(target.database.clone()),
            schema: target.schema.clone(),
            table: table.into(),
        },
        page,
        page_size,
        sorts: sort.map(|s| {
            vec![SortCondition {
                column: s.column,
                descending: s.descending,
            }]
        }),
        filters: structured_conditions(filter, structured)?,
        filter_logic: None,
        raw_where: raw_preview,
        count_strategy,
        default_order_columns: None,
        after_key: None,
        require_keyset: None,
        cursor_depth: None,
        unbounded: None,
    };
    let plan = datazen::table_browsing::api::preview_table_read_with_order(
        driver.as_ref(),
        request,
        Counter::new(1),
        crate::host_request_context().clone(),
        &runner,
        default_order,
    )
    .await
    .map_err(|e| e.to_string())?;
    let sql_target = datazen_driver_api::sql_target::SqlTarget::new(
        Some(target.database.as_str()),
        target.schema.as_deref(),
    );
    let qualified = |sql: &str| driver.qualified_sql(sql, sql_target);
    Ok(datazen_ui_api::NativeAppliedTablePlan {
        data_sql: qualified(&plan.data_sql),
        count_sql: plan.count_sql.as_deref().map(qualified),
        exact_count_sql: qualified(&plan.exact_count_sql),
        count_kind: match plan.count_kind {
            datazen_driver_api::CountStrategy::Exact => datazen_ui_api::NativeTablePlanCount::Exact,
            datazen_driver_api::CountStrategy::Estimated => {
                datazen_ui_api::NativeTablePlanCount::Estimated
            }
            datazen_driver_api::CountStrategy::Unsupported => {
                datazen_ui_api::NativeTablePlanCount::Unsupported
            }
        },
    })
}

/// One page of a table through the existing read use case, over the live
/// session (N4). The paging, sorting and filtering are served by the SQL the
/// use case assembles — nothing here re-implements a read. The `Contains`
/// filter and the single sort arrive in the UI's vocabulary and map to the
/// use case's own conditions.
#[allow(clippy::too_many_arguments)]
pub(super) async fn read_table(
    runtime: &Arc<RuntimeConnectionUseCases>,
    session: &Arc<Mutex<LiveSession>>,
    schemas: &Arc<Mutex<std::collections::HashMap<String, datazen_driver_api::TableSchema>>>,
    export_receipt: &mut Option<grid_export::Receipt>,
    generation: u32,
    admission: QueuedSqlAdmission,
    table: &str,
    bound: Option<&datazen_ui_api::NativeStructureTarget>,
    page: u32,
    page_size: u32,
    default_order: NativeTableDefaultOrder,
    count_strategy: Option<datazen_driver_api::CountStrategy>,
    sort: Option<ColumnSort>,
    filter: Option<ColumnFilter>,
    structured: Vec<datazen_ui_api::FilterCondition>,
    value_search: Option<datazen_ui_api::native_navigator_objects::ValuePredicate>,
    #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
    observed_schema: Option<&mut Option<datazen_driver_api::TableSchema>>,
) -> Result<NativeTablePage, String> {
    let (driver, handle, target, connection, read_only, session_generation) = {
        let session = session.lock().expect("the live session lock");
        if !session.is_open() {
            return Err("the live session is not open".into());
        }
        (
            session.driver.clone().expect("checked"),
            session.handle.clone().expect("checked"),
            if let Some(owner) = bound {
                bound_structure::resolve(owner, &session).ok_or(bound_structure::STALE)?
            } else {
                session.table_targets.resolve(table)?
            },
            session.connection.clone().unwrap_or_default(),
            session.read_only,
            session.generation,
        )
    };
    let driver_type = driver.driver_type();
    let file_source = local_db::supports(&driver_type);
    let server_source = datazen_driver_api::driver_server_profile(&driver_type).is_some();
    let manual = bound
        .is_none()
        .then(|| {
            live_table_transaction::manual_for_read(
                session,
                table,
                &target.database,
                target.schema.as_deref(),
            )
        })
        .flatten();
    let session_runner = SessionRunner {
        pinned: bound.map(|_| (Arc::clone(&driver), handle.clone())),
        session: Arc::clone(session),
        inline: bound.is_none().then_some((driver.as_ref(), &handle)),
    };
    let runtime_runner = manual.as_ref().map(|manual| {
        live_table_transaction::RuntimeRunner::new(Arc::clone(runtime), manual.clone())
    });
    let runner: &dyn TargetCommandRunner = runtime_runner
        .as_ref()
        .map_or(&session_runner, |runner| runner);
    let context = crate::host_request_context().clone();
    let binding = TargetBinding {
        target: ExecutionTarget::new(
            ConnectionId::new(connection),
            datazen::connection::domain::NamespaceTarget::new(
                Some(target.database.clone()),
                None,
                target.schema.clone(),
                Vec::new(),
            ),
        ),
        // The host opened the session itself and holds it; no second writer
        // can race the revision, so one stable value serves every read.
        revision: Counter::new(1),
        manual_handle: manual.as_ref().map(|manual| manual.handle.clone()),
    };
    let sorts = sort.clone().map(|sort| {
        vec![SortCondition {
            column: sort.column,
            descending: sort.descending,
        }]
    });
    // The filter editor previews the accepted page, including its initial unfiltered read.
    // A Navigator value search is a distinct owner and must never supply that preview.
    let retain_applied_plan = bound.is_none() && value_search.is_none() && file_source;
    // Original binary bytes are available under the same ownership constraints.
    let allow_binary_preview = retain_applied_plan;
    let keep_cell_types = bound.is_none() || server_source;
    let filters = if let Some(search) = value_search {
        Some(navigator_values::filters(search))
    } else {
        if !structured.is_empty() {
            let exact_key = server_source
                && structured.iter().all(|condition| {
                    condition.operator == datazen_ui_api::FilterOperator::Eq
                        && condition.connector != Some(datazen_ui_api::FilterConnector::Or)
                        && condition.value.as_ref().is_some_and(|value| {
                            value.is_string() || value.is_number() || value.is_boolean()
                        })
                });
            let allowed = if exact_key {
                true
            } else if let Some(owner) = bound {
                let current = session.lock().map_err(|_| bound_structure::STALE)?;
                bound_structure::is_view(owner, &current)
            } else {
                file_source
            };
            if !allowed {
                return Err("Structured filters are unavailable for this relation.".into());
            }
        }
        structured_conditions(filter.clone(), structured)?
    };
    let request = TableReadRequest {
        manual_handle: manual.as_ref().map(|manual| manual.handle.clone()),
        context: RowChangeTableContext {
            connection_id: binding.target.connection_id.to_string(),
            db_session_id: "datazen-native".into(),
            driver_type,
            database: Some(target.database.clone()),
            schema: target.schema.clone(),
            table: table.to_owned(),
        },
        page,
        page_size,
        filters,
        sorts,
        skip_count: None,
        filter_logic: None,
        raw_where: None,
        count_strategy,
        default_order_columns: None,
        after_key: None,
        require_keyset: None,
        cursor_depth: None,
    };
    let read = read_native_table_page_with_plan(
        driver.as_ref(),
        &request,
        binding.revision,
        context,
        runner,
        default_order,
        retain_applied_plan,
    )
    .await
    .map_err(|error| error.to_string())?;
    let reuse_schema = bound.is_none() && read.schema_matches_page;
    // Retained time-display uses an independent catalog observation after
    // the read as part of the stock seed, not merely a warm UI cache.
    #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
    let reuse_schema = reuse_schema && observed_schema.is_none();
    let row_count = native_table_row_count(read.total_rows, read.total_rows_kind);
    // Native never sends a cursor. The core labels a seek-capable first
    // page "Keyset", but that initial query has no predicate and offset 0.
    // Its next request is still an offset request with the same page size.
    let bounded_offset = read.paging.as_ref().is_none_or(|info| {
        info.mode == datazen_driver_api::keyset::PagingMode::Offset || read.page == 0
    }) && driver.supports_offset()
        && !driver
            .pagination_syntax(u64::from(read.page_size), u64::from(read.page_size))
            .clause
            .is_empty();
    // The driver's primary-key answer (N6): edits are addressed by name.
    let primary_key = read
        .schema
        .columns
        .iter()
        .filter(|column| column.is_primary_key)
        .map(|column| column.name.clone())
        .collect::<Vec<_>>();
    let owner = datazen_ui_api::native_grid_export::Page {
        connection: request.context.connection_id.clone(),
        session: session_generation,
        generation,
        table: table.to_owned(),
        bound: bound.cloned(),
    };
    let (columns, column_types): (Vec<_>, Vec<_>) = if reuse_schema {
        let names = read.schema.columns.iter()
            .map(|column| (column.name.clone(), column.data_type.clone()))
            .unzip();
        table_schema_receipt::warm(session, schemas, &admission, &owner, &target, read.schema)?;
        names
    } else {
        if let Some(owner) = bound {
            let session = session.lock().map_err(|_| bound_structure::STALE)?;
            if bound_structure::resolve(owner, &session).as_ref() != Some(&target) {
                return Err(bound_structure::STALE.into());
            }
        } else if let Ok(schema) = driver
            .get_table_schema(&handle, table, &target.database, target.schema.as_deref())
            .await
        {
            #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
            if let Some(observed) = observed_schema {
                *observed = Some(schema.clone());
            }
            schemas.lock().expect("the schema lock").insert(table.to_owned(), schema);
        }
        read.schema.columns.into_iter()
            .map(|column| (column.name, column.data_type))
            .unzip()
    };
    // Keep source type provenance before the existing UI text conversion.
    let cell_copy_kinds = if keep_cell_types {
        native_cell_presentation(&read.rows, allow_binary_preview)
    } else {
        Vec::new()
    };
    let rows = read.rows.iter()
        .map(|row| row.iter().map(|cell| table_cell_text(cell.as_ref())).collect())
        .collect();
    *export_receipt = Some(grid_export::Receipt {
        owner,
        admission,
        context: request.context,
        filters: request.filters,
        sorts: request.sorts,
        order: default_order,
        headers: columns.clone(),
        primary_key: primary_key.first().cloned(),
        provenance: read.provenance,
        rows: read.rows,
    });
    Ok(NativeTablePage {
        applied_plan: read.applied_plan.map(|plan| datazen_ui_api::NativeAppliedTablePlan {
            data_sql: plan.data_sql,
            count_sql: plan.count_sql,
            exact_count_sql: plan.exact_count_sql,
            count_kind: match plan.count_kind {
                datazen_driver_api::CountStrategy::Exact => {
                    datazen_ui_api::NativeTablePlanCount::Exact
                }
                datazen_driver_api::CountStrategy::Estimated => {
                    datazen_ui_api::NativeTablePlanCount::Estimated
                }
                datazen_driver_api::CountStrategy::Unsupported => {
                    datazen_ui_api::NativeTablePlanCount::Unsupported
                }
            },
        }),
        cell_copy_kinds,
        column_types,
        page: TablePage {
            table: table.to_owned(),
            columns,
            rows,
            page: read.page,
            page_size: read.page_size,
            // The native consumer uses row_count above. Keep the legacy
            // exact field for consumers that can only read a TablePage.
            total_rows: match row_count {
                NativeTableRowCount::Exact(total) => u32::try_from(total).unwrap_or(u32::MAX),
                _ => 0,
            },
            sort,
            filter,
            primary_key,
            read_only: if read_only {
                Some("Connection is read only.".to_owned())
            } else {
                bound.map(|_| "This qualified table is open for read-only inspection.".to_owned())
            },
        },
        row_count,
        bounded_offset,
    })
}

pub(super) fn native_table_row_count(
    value: Option<i64>,
    kind: Option<datazen_driver_api::CountStrategy>,
) -> NativeTableRowCount {
    use datazen_driver_api::CountStrategy;
    match (kind, value.and_then(|total| u64::try_from(total).ok())) {
        (Some(CountStrategy::Exact), Some(total)) => NativeTableRowCount::Exact(total),
        (Some(CountStrategy::Estimated), Some(total)) => NativeTableRowCount::Estimated(total),
        // Native reads don't request reuse and have no cached count. Missing
        // or contradictory metadata is not evidence of an exact total.
        _ => NativeTableRowCount::Unknown,
    }
}
