use super::*;
use crate::table_browsing::{
    executor::table_read_sql::paged_select_sql_for_relation, paging::OrderSpec,
};

pub(super) fn complete_key_order(schema: &TableSchema, order: &OrderSpec) -> bool {
    !schema.primary_keys.is_empty()
        && schema.primary_keys == order.unique_key
        && schema
            .primary_keys
            .iter()
            .all(|key| order.columns.iter().any(|column| &column.column == key))
}

pub fn verified_loaded_page_sql(
    driver: &dyn DatabaseDriver,
    schema: &TableSchema,
    request: &TableReadRequest,
    native_default_order: NativeTableDefaultOrder,
    original_order: &OrderSpec,
) -> Result<String, TableReadError> {
    let unavailable = || {
        TableReadError::Validation("The displayed page is no longer verifiable. Refresh the table or choose a streaming export.".into())
    };
    validate_read_context(&request.context)?;
    if request.page_size == 0
        || request.page_size > 10000
        || request.manual_handle.is_some()
        || request.raw_where.is_some()
        || request.after_key.is_some()
        || request.require_keyset.unwrap_or(false)
        || schema.table_name != request.context.table
    {
        return Err(unavailable());
    }
    validate_filters(
        driver.supported_filter_operators(),
        request.filters.as_deref().unwrap_or_default(),
    )?;
    let database = request
        .context
        .database
        .as_deref()
        .ok_or_else(unavailable)?;
    let target = SqlTarget::new(Some(database), request.context.schema.as_deref());
    let relation = driver
        .exact_table_read_relation(&schema.table_name, target)
        .map_err(|_| unavailable())?;
    let dialect = LegacySqlDialect::new(driver);
    let shape = ReadQueryShape::for_page(request, native_default_order, None);
    let plan = resolve_read_paging(driver, &dialect, schema, &shape)?;
    if (plan.mode != PagingMode::Offset
        && !(request.page == 0 && request.after_key.is_none() && plan.predicate.is_none()))
        || &plan.order != original_order
        || !complete_key_order(schema, &plan.order)
    {
        return Err(unavailable());
    }
    Ok(paged_select_sql_for_relation(
        &relation,
        &schema.columns,
        request.filters.as_deref(),
        &plan.order,
        plan.mode,
        plan.predicate.as_deref(),
        &dialect,
        u64::from(request.page_size),
        u64::from(request.page).saturating_mul(u64::from(request.page_size)),
        request.filter_logic.as_deref(),
        None,
    )?
    .sql)
}
