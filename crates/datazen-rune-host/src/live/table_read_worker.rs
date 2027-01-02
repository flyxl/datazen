//! Worker entry points delivering ordinary and exact-bound table pages.
use super::*;

pub(super) fn ordinary_delivery(
    runtime: &tokio::runtime::Runtime,
    worker_runtime: &Arc<RuntimeConnectionUseCases>,
    worker_session: &Arc<Mutex<LiveSession>>,
    worker_schemas: &Arc<Mutex<std::collections::HashMap<String, datazen_driver_api::TableSchema>>>,
    latest_table_page: &mut Option<table_page_receipt::Receipt>,
    #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
    retained_time_read: &mut retained_time_display::Worker,
    #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
    worker_time_display: &Arc<retained_time_display::Port>,
    #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
    opened_profile: &Option<(datazen_ui_api::native_sql_close::Owner, Arc<crate::store::saved_delete::SavedDeleteTicket>)>,
    generation: u32,
    table: String,
    session: QueuedSqlAdmission,
    page: u32,
    page_size: u32,
    default_order: NativeTableDefaultOrder,
    count_strategy: Option<datazen_driver_api::CountStrategy>,
    sort: Option<ColumnSort>,
    filter: Option<ColumnFilter>,
    structured: Vec<datazen_ui_api::FilterCondition>,
) -> HostAnswer {
    #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
    let mut observed_schema = None;
    #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
    let qualify_stock = page == 0
        && sort.is_none()
        && filter.is_none()
        && structured.is_empty()
        && opened_profile.is_some()
        && worker_time_display.authority().is_some();
    let page_result = if session.allows(worker_session) {
        runtime.block_on(read_table(
            worker_runtime,
            worker_session,
            worker_schemas,
            latest_table_page,
            generation,
            session,
            &table,
            None,
            page,
            page_size,
            default_order,
            count_strategy,
            sort,
            filter,
            structured,
            None,
            #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
            qualify_stock.then_some(&mut observed_schema),
        ))
    } else {
        Err(
            "The SQL connection changed before this read started. Reopen the table and try again."
                .into(),
        )
    };
    #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
    retained_time_read.note_stock(
        opened_profile.as_ref(),
        observed_schema,
        page_result.as_ref().ok(),
        generation,
        (default_order, count_strategy),
    );
    Deliver(AdapterDelivery::NativeTablePage {
        generation,
        page: page_result,
    })
}

pub(super) fn bound_delivery(
    runtime: &tokio::runtime::Runtime,
    worker_runtime: &Arc<RuntimeConnectionUseCases>,
    worker_session: &Arc<Mutex<LiveSession>>,
    worker_schemas: &Arc<Mutex<std::collections::HashMap<String, datazen_driver_api::TableSchema>>>,
    latest_table_page: &mut Option<table_page_receipt::Receipt>,
    #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
    retained_time_read: &mut retained_time_display::Worker,
    generation: u32,
    session: QueuedSqlAdmission,
    target: datazen_ui_api::NativeStructureTarget,
    page: u32,
    page_size: u32,
    sort: Option<ColumnSort>,
    filter: Option<ColumnFilter>,
    structured: Vec<datazen_ui_api::FilterCondition>,
    value_search: Option<datazen_ui_api::native_navigator_objects::ValuePredicate>,
) -> HostAnswer {
    #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
    retained_time_read.clear();
    let result = if session.allows(worker_session) {
        runtime.block_on(read_table(
            worker_runtime,
            worker_session,
            worker_schemas,
            latest_table_page,
            generation,
            session,
            &target.table,
            Some(&target),
            page,
            page_size,
            NativeTableDefaultOrder::default(),
            None,
            sort,
            filter,
            structured,
            value_search,
            #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
            None,
        ))
    } else {
        Err(
            "The SQL connection changed before this read started. Reopen the table and try again."
                .into(),
        )
    };
    Deliver(AdapterDelivery::BoundTable {
        generation,
        target,
        result,
    })
}
