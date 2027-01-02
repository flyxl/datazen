use super::*;
use datazen_driver_api::Value;
use sql_update::{SqlUpdateProjection, SqlUpdateStream};

pub struct VerifiedLoadedUpdate<'a> {
    pub target: SqlTarget<'a>,
    pub schema: &'a TableSchema,
    pub sql: &'a str,
    pub requested_columns: &'a [String],
    pub selected_ordinals: &'a [usize],
    pub retained_rows: &'a [Vec<Option<Value>>],
    pub page_size: usize,
}

fn stale() -> ExportError {
    ExportError::Validation("The displayed page changed or could not be verified. Refresh the table and retry SQL UPDATE export.".into())
}

struct ObservedPage {
    rows: Vec<Vec<Option<Value>>>,
    witness: SqlUpdateStream,
    columns: Mutex<Vec<String>>,
    error: Mutex<Option<String>>,
}

pub async fn format_verified_loaded_update(
    source: &dyn ExportSource,
    session_id: &str,
    input: VerifiedLoadedUpdate<'_>,
    cancel: &CancelToken,
) -> Result<Vec<u8>, ExportError> {
    if input.page_size == 0
        || input.page_size > 10000
        || input.retained_rows.len() > input.page_size
        || input.requested_columns.is_empty()
        || input.selected_ordinals.is_empty()
        || input
            .selected_ordinals
            .windows(2)
            .any(|pair| pair[0] >= pair[1])
        || input
            .selected_ordinals
            .last()
            .is_none_or(|last| *last >= input.retained_rows.len())
    {
        return Err(stale());
    }
    let (driver, _, _) = source.resolve_source(session_id).await?;
    let dialect = LegacySqlDialect::new(driver.as_ref());
    let projection = Arc::new(SqlUpdateProjection::from_schema(
        &input.schema.table_name,
        input.schema,
        input.requested_columns,
        None,
        &dialect,
    )?);
    let full_columns = input
        .schema
        .columns
        .iter()
        .map(|column| column.name.clone())
        .collect::<Vec<_>>();
    let indices = projection
        .columns()
        .iter()
        .map(|name| {
            full_columns
                .iter()
                .position(|full| full == name)
                .ok_or_else(stale)
        })
        .collect::<Result<Vec<_>, _>>()?;
    let observed = Arc::new(Mutex::new(ObservedPage {
        rows: Vec::with_capacity(input.retained_rows.len()),
        witness: SqlUpdateStream::default(),
        columns: Mutex::new(full_columns.clone()),
        error: Mutex::new(None),
    }));
    let page = Arc::clone(&observed);
    let limit = input.page_size;
    let callback: QueryStreamCallback = Arc::new(move |event| {
        let mut page = lock_export_stream(&page);
        let ObservedPage {
            rows,
            witness,
            columns,
            error,
        } = &mut *page;
        let Some(_event) = witness.admit_event(&event, columns, error) else {
            return;
        };
        if let QueryStreamEvent::Rows { rows: current, .. } = event {
            if current.len() > limit.saturating_sub(rows.len()) {
                *lock_export_stream(error) =
                    Some("The displayed page no longer fits its verified bounds.".into());
            } else {
                rows.extend(current);
            }
        }
    });
    let cancelled = cancel.flag();
    fetcher::stream_verified_table_read(
        source,
        session_id,
        VerifiedTableRead {
            target: input.target,
            sql: input.sql,
            projected_columns: &full_columns,
            expected_schema: input.schema,
            cancelled: &cancelled,
            require_complete_key_domain: true,
        },
        &callback,
    )
    .await?;
    if cancel.is_cancelled() {
        return Err(ExportError::Cancelled);
    }
    drop(callback);
    let page = Arc::try_unwrap(observed)
        .map_err(|_| stale())?
        .into_inner()
        .map_err(|_| stale())?;
    if page.error.into_inner().map_err(|_| stale())?.is_some()
        || !page.witness.complete()
        || page.rows.len() != input.retained_rows.len()
        || page
            .rows
            .iter()
            .any(|row| row.len() != full_columns.len() || row.iter().any(Option::is_none))
        || page.rows.as_slice() != input.retained_rows
    {
        return Err(stale());
    }
    let rows = page
        .rows
        .into_iter()
        .enumerate()
        .filter(|(index, _)| input.selected_ordinals.binary_search(index).is_ok())
        .map(|(_, mut row)| indices.iter().map(|&index| row[index].take()).collect())
        .collect::<Vec<Vec<Option<Value>>>>();
    let mut formatter = StreamFormatter::new(
        DataFormat::SqlUpdate,
        input.schema.table_name.clone(),
        Some(driver.driver_type()),
        driver,
    )
    .with_update_projection(Some(projection));
    let mut body = formatter.header(input.requested_columns);
    body.push_str(&formatter.rows(&rows, input.requested_columns)?);
    body.push_str(&formatter.tail(input.requested_columns)?);
    if cancel.is_cancelled() {
        return Err(ExportError::Cancelled);
    }
    Ok(body.into_bytes())
}
