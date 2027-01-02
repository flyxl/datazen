use super::{invalid, Receipt, Source, TableTarget};
use datazen::export::{
    format_verified_loaded_update, ExportError, ExportSource, TableDataSource, TableExportInput,
    VerifiedLoadedUpdate,
};
use datazen::jobs::CancelToken;
use datazen::table_browsing::api::{
    verified_loaded_page_sql, NativeRowProvenance, TableReadRequest,
};
use datazen_driver_api::SqlTarget;

pub(super) async fn format(
    source: &Source,
    receipt: &Receipt,
    target: &TableTarget,
    columns: &[String],
    rows: &[usize],
    cancel: &CancelToken,
) -> Result<Vec<u8>, ExportError> {
    let stale = || {
        invalid("The displayed page changed or could not be verified. Refresh the table and retry SQL UPDATE export.")
    };
    let original_order = receipt.loaded_export_order.as_ref().ok_or_else(stale)?;
    if receipt.provenance != NativeRowProvenance::DriverTyped || !receipt.schema_matches_page {
        return Err(stale());
    }
    let target = SqlTarget::new(Some(&target.database), target.schema.as_deref());
    let table = TableExportInput {
        table_name: receipt.owner.table.clone(),
        schema: None,
        columns: columns.to_vec(),
        ddl: None,
        primary_key: None,
        source: TableDataSource::Table,
    };
    let verified = source
        .verified_sql_update_source(&source.live_handle()?.id, &table, target)
        .await?;
    if !verified
        .schema
        .columns
        .iter()
        .map(|column| &column.name)
        .eq(receipt.headers.iter())
        || !verified
            .schema
            .columns
            .iter()
            .map(|column| &column.data_type)
            .eq(receipt.declarations.iter())
    {
        return Err(stale());
    }
    let request = TableReadRequest {
        manual_handle: None,
        context: receipt.context.clone(),
        page: receipt.page,
        page_size: receipt.page_size,
        filters: receipt.filters.clone(),
        sorts: receipt.sorts.clone(),
        skip_count: Some(true),
        filter_logic: None,
        raw_where: None,
        count_strategy: None,
        default_order_columns: None,
        after_key: None,
        require_keyset: None,
        cursor_depth: None,
    };
    let sql = verified_loaded_page_sql(
        source.driver.as_ref(),
        &verified.schema,
        &request,
        receipt.order,
        original_order,
    )
    .map_err(|_| stale())?;
    format_verified_loaded_update(
        source,
        &source.live_handle()?.id,
        VerifiedLoadedUpdate {
            target,
            schema: &verified.schema,
            sql: &sql,
            requested_columns: columns,
            selected_ordinals: rows,
            retained_rows: &receipt.rows,
            page_size: receipt.page_size as usize,
        },
        cancel,
    )
    .await
}
