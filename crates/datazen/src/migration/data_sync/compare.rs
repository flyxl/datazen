//! Streaming PK merge-compare. Host orchestration; no dialect SQL here.

use std::cmp::Ordering;
use std::sync::atomic::{AtomicBool, Ordering as AtomicOrdering};
use std::sync::Arc;

use async_trait::async_trait;
use datazen_driver_api::{SyncKeyValue, Value};

use super::error::DataSyncError;
use super::model::{optional_values_equal, Row, RowChange, SyncOptions, TableResult};

#[async_trait]
pub trait RowPageSource: Send {
    /// Limit the shared merge to this many distinct ordered keys. A per-side
    /// row cap alone cannot distinguish absence from an unread counterpart.
    fn comparison_key_limit(&self) -> Option<u64> {
        None
    }

    async fn next_page(
        &mut self,
        after_key: Option<&[Value]>,
        limit: u32,
    ) -> Result<Vec<Row>, DataSyncError>;

    /// Normalize a raw primary-key tuple using the driver's equality/order
    /// contract.  The raw tuple remains available for seek parameters and
    /// writes; only comparison uses this canonical representation.
    fn normalize_key(&self, key: &[Value]) -> Result<Vec<SyncKeyValue>, DataSyncError>;
}

/// Receives only the rows that differ while the two keyset streams are
/// merged.  Implementations may persist each change immediately, keeping the
/// merge state bounded to the two driver pages and the current row.
#[async_trait]
pub trait RowChangeSink: Send {
    async fn push(&mut self, change: RowChange) -> Result<(), DataSyncError>;

    async fn unchanged(&mut self) -> Result<(), DataSyncError>;
}

pub fn cmp_values(left: &Value, right: &Value) -> Ordering {
    match (left, right) {
        (Value::Null, Value::Null) => Ordering::Equal,
        (Value::Null, _) => Ordering::Less,
        (_, Value::Null) => Ordering::Greater,
        (Value::Bool(a), Value::Bool(b)) => a.cmp(b),
        (Value::Integer(a), Value::Integer(b)) => a.cmp(b),
        (Value::Float(a), Value::Float(b)) => a.total_cmp(b),
        (Value::String(a), Value::String(b)) => a.cmp(b),
        (Value::Bytes(a), Value::Bytes(b)) => a.cmp(b),
        (Value::Timestamp(a), Value::Timestamp(b)) => a.cmp(b),
        (Value::Json(a), Value::Json(b)) => a.to_string().cmp(&b.to_string()),
        (a, b) => value_rank(a)
            .cmp(&value_rank(b))
            .then_with(|| format!("{a:?}").cmp(&format!("{b:?}"))),
    }
}

fn value_rank(value: &Value) -> u8 {
    match value {
        Value::Null => 0,
        Value::Bool(_) => 1,
        Value::Integer(_) => 2,
        Value::Float(_) => 3,
        Value::String(_) => 4,
        Value::Bytes(_) => 5,
        Value::Timestamp(_) => 6,
        Value::Json(_) => 7,
    }
}

pub fn cmp_keys(left: &[Value], right: &[Value]) -> Ordering {
    for (a, b) in left.iter().zip(right.iter()) {
        let ord = cmp_values(a, b);
        if ord != Ordering::Equal {
            return ord;
        }
    }
    left.len().cmp(&right.len())
}

pub fn extract_key(
    row: &[Option<Value>],
    pk_indexes: &[usize],
) -> Result<Vec<Value>, DataSyncError> {
    let mut key = Vec::with_capacity(pk_indexes.len());
    for &idx in pk_indexes {
        let cell = row.get(idx).ok_or_else(|| {
            DataSyncError::validation(format!("primary key index {idx} out of row bounds"))
        })?;
        key.push(cell.clone().unwrap_or(Value::Null));
    }
    Ok(key)
}

pub fn diff_changed_columns(
    source: &[Option<Value>],
    target: &[Option<Value>],
    column_names: &[String],
    pk_indexes: &[usize],
) -> Vec<String> {
    let mut changed = Vec::new();
    let len = column_names.len().min(source.len()).min(target.len());
    for i in 0..len {
        if pk_indexes.contains(&i) {
            continue;
        }
        if !optional_values_equal(&source[i], &target[i]) {
            changed.push(column_names[i].clone());
        }
    }
    changed
}

pub fn compare_sorted_rows(
    source_rows: &[Row],
    target_rows: &[Row],
    pk_indexes: &[usize],
    column_names: &[String],
    options: &SyncOptions,
) -> Result<Vec<RowChange>, DataSyncError> {
    let mut changes = Vec::new();
    let mut i = 0;
    let mut j = 0;
    while i < source_rows.len() || j < target_rows.len() {
        if i >= source_rows.len() {
            let key = extract_key(&target_rows[j], pk_indexes)?;
            changes.push(RowChange::delete(key, target_rows[j].clone(), options));
            j += 1;
            continue;
        }
        if j >= target_rows.len() {
            let key = extract_key(&source_rows[i], pk_indexes)?;
            changes.push(RowChange::insert(key, source_rows[i].clone(), options));
            i += 1;
            continue;
        }
        let src_key = extract_key(&source_rows[i], pk_indexes)?;
        let tgt_key = extract_key(&target_rows[j], pk_indexes)?;
        match cmp_keys(&src_key, &tgt_key) {
            Ordering::Less => {
                changes.push(RowChange::insert(src_key, source_rows[i].clone(), options));
                i += 1;
            }
            Ordering::Greater => {
                changes.push(RowChange::delete(tgt_key, target_rows[j].clone(), options));
                j += 1;
            }
            Ordering::Equal => {
                let changed_columns = diff_changed_columns(
                    &source_rows[i],
                    &target_rows[j],
                    column_names,
                    pk_indexes,
                );
                if changed_columns.is_empty() {
                    changes.push(RowChange::unchanged(
                        src_key,
                        source_rows[i].clone(),
                        target_rows[j].clone(),
                    ));
                } else {
                    changes.push(RowChange::update(
                        src_key,
                        source_rows[i].clone(),
                        target_rows[j].clone(),
                        changed_columns,
                        options,
                    ));
                }
                i += 1;
                j += 1;
            }
        }
    }
    Ok(changes)
}

// Fail closed before exposing partial comparisons. Driver ordering must match the merge order.
fn validate_page_with_source<S: RowPageSource>(
    source: &S,
    page: &[Row],
    pk_indexes: &[usize],
    columns: &[String],
    after: Option<&[Value]>,
) -> Result<(), DataSyncError> {
    if page.len() > 1000
        || serde_json::to_vec(page)
            .map_err(|e| DataSyncError::validation(e.to_string()))?
            .len()
            > 8 * 1024 * 1024
    {
        return Err(DataSyncError::validation(
            "comparison page exceeds 1000 rows / 8 MiB; reduce batch size or large column values",
        ));
    }
    let mut previous = after.map(|raw| source.normalize_key(raw)).transpose()?;
    for row in page {
        if row.len() != columns.len() {
            return Err(DataSyncError::validation("row width differs from canonical projection; compare again after checking the driver"));
        }
        let raw_key = extract_key(row, pk_indexes)?;
        if raw_key.is_empty() {
            return Err(DataSyncError::validation(
                "comparison requires primary key columns",
            ));
        }
        if raw_key.iter().any(|value| matches!(value, Value::Null)) {
            return Err(DataSyncError::validation(
                "comparison requires non-null primary keys",
            ));
        }
        let key = source.normalize_key(&raw_key)?;
        if previous
            .as_ref()
            .is_some_and(|p| key.cmp(p) != Ordering::Greater)
        {
            return Err(DataSyncError::validation("normalized primary key stream is not strictly increasing; check key collation, duplicate keys and driver ordering, then compare again"));
        }
        previous = Some(key);
    }
    Ok(())
}

// Test-only source used by the `validate_page` unit tests; production code
// calls `validate_page_with_source` with a real page source directly.
#[cfg(test)]
struct RawPageSource;

#[cfg(test)]
#[async_trait]
impl RowPageSource for RawPageSource {
    async fn next_page(&mut self, _: Option<&[Value]>, _: u32) -> Result<Vec<Row>, DataSyncError> {
        Err(DataSyncError::validation(
            "raw page source cannot fetch pages",
        ))
    }

    fn normalize_key(&self, key: &[Value]) -> Result<Vec<SyncKeyValue>, DataSyncError> {
        key.iter()
            .map(|value| SyncKeyValue::from_value(value).map_err(DataSyncError::validation))
            .collect()
    }
}

#[cfg(test)]
fn validate_page(
    page: &[Row],
    pk_indexes: &[usize],
    columns: &[String],
    after: Option<&[Value]>,
) -> Result<(), DataSyncError> {
    validate_page_with_source(&RawPageSource, page, pk_indexes, columns, after)
}

const MAX_DIFF_ROWS: usize = 10_000;
const MAX_RESULT_BYTES: usize = 32 * 1024 * 1024;

struct VecRowChangeSink {
    rows: Vec<RowChange>,
}

#[async_trait]
impl RowChangeSink for VecRowChangeSink {
    async fn push(&mut self, change: RowChange) -> Result<(), DataSyncError> {
        self.rows.push(change);
        Ok(())
    }

    async fn unchanged(&mut self) -> Result<(), DataSyncError> {
        Ok(())
    }
}

pub async fn compare_table_pages<S, T>(
    source_table: &str,
    target_table: &str,
    pk_indexes: &[usize],
    column_names: &[String],
    options: &SyncOptions,
    source: &mut S,
    target: &mut T,
    cancelled: Option<Arc<AtomicBool>>,
) -> Result<TableResult, DataSyncError>
where
    S: RowPageSource,
    T: RowPageSource,
{
    let mut sink = VecRowChangeSink { rows: Vec::new() };
    let mut result = compare_table_pages_into(
        source_table,
        target_table,
        pk_indexes,
        column_names,
        options,
        source,
        target,
        cancelled,
        &mut sink,
        Some((MAX_DIFF_ROWS, MAX_RESULT_BYTES)),
    )
    .await?;
    result.rows = sink.rows;
    Ok(result)
}

/// Compare two ordered keyset streams and send each difference to `sink` as
/// soon as it is found.  The sink path deliberately has no aggregate result
/// limit: the durable comparison index owns the change rows and only the two
/// bounded driver pages remain in memory.
pub async fn compare_table_pages_to_sink<S, T, K>(
    source_table: &str,
    target_table: &str,
    pk_indexes: &[usize],
    column_names: &[String],
    options: &SyncOptions,
    source: &mut S,
    target: &mut T,
    cancelled: Option<Arc<AtomicBool>>,
    sink: &mut K,
) -> Result<TableResult, DataSyncError>
where
    S: RowPageSource,
    T: RowPageSource,
    K: RowChangeSink,
{
    compare_table_pages_into(
        source_table,
        target_table,
        pk_indexes,
        column_names,
        options,
        source,
        target,
        cancelled,
        sink,
        None,
    )
    .await
}

async fn compare_table_pages_into<S, T, K>(
    source_table: &str,
    target_table: &str,
    pk_indexes: &[usize],
    column_names: &[String],
    options: &SyncOptions,
    source: &mut S,
    target: &mut T,
    cancelled: Option<Arc<AtomicBool>>,
    sink: &mut K,
    result_limits: Option<(usize, usize)>,
) -> Result<TableResult, DataSyncError>
where
    S: RowPageSource,
    T: RowPageSource,
    K: RowChangeSink,
{
    options.validate()?;
    let mut keys_remaining = source
        .comparison_key_limit()
        .into_iter()
        .chain(target.comparison_key_limit())
        .min();
    let batch_size = keys_remaining
        .map_or(options.batch_size, |limit| limit.min(u64::from(options.batch_size)) as u32);
    let mut src_page = source.next_page(None, batch_size).await?;
    let mut tgt_page = target.next_page(None, batch_size).await?;
    validate_page_with_source(source, &src_page, pk_indexes, column_names, None)?;
    validate_page_with_source(target, &tgt_page, pk_indexes, column_names, None)?;
    let mut unchanged_count = 0;
    let mut result_bytes = 0;
    let mut i = 0usize;
    let mut j = 0usize;
    let mut change_count = 0usize;

    loop {
        if let Some((max_rows, max_bytes)) = result_limits {
            if change_count > max_rows || result_bytes > max_bytes {
                return Err(DataSyncError::validation("comparison exceeds the current 10,000 difference / 32 MiB review limit; select fewer tables or a smaller dataset"));
            }
        }
        if cancelled
            .as_ref()
            .is_some_and(|c| c.load(AtomicOrdering::SeqCst))
        {
            return Err(DataSyncError::cancelled("compare cancelled"));
        }
        if keys_remaining == Some(0) {
            break;
        }
        if i >= src_page.len() && !src_page.is_empty() {
            let after = extract_key(&src_page[src_page.len() - 1], pk_indexes)?;
            src_page = source.next_page(Some(&after), batch_size).await?;
            validate_page_with_source(source, &src_page, pk_indexes, column_names, Some(&after))?;
            i = 0;
        }
        if j >= tgt_page.len() && !tgt_page.is_empty() {
            let after = extract_key(&tgt_page[tgt_page.len() - 1], pk_indexes)?;
            tgt_page = target.next_page(Some(&after), batch_size).await?;
            validate_page_with_source(target, &tgt_page, pk_indexes, column_names, Some(&after))?;
            j = 0;
        }
        if src_page.is_empty() && tgt_page.is_empty() {
            break;
        }
        if let Some(remaining) = &mut keys_remaining {
            *remaining -= 1;
        }
        if src_page.is_empty() {
            let key = extract_key(&tgt_page[j], pk_indexes)?;
            let change = RowChange::delete(key, tgt_page[j].clone(), options);
            result_bytes = result_bytes.saturating_add(
                serde_json::to_vec(&change)
                    .map_err(|e| DataSyncError::validation(e.to_string()))?
                    .len(),
            );
            change_count = change_count
                .checked_add(1)
                .ok_or_else(|| DataSyncError::validation("comparison change count overflowed"))?;
            sink.push(change).await?;
            j += 1;
            continue;
        }
        if tgt_page.is_empty() {
            let key = extract_key(&src_page[i], pk_indexes)?;
            let change = RowChange::insert(key, src_page[i].clone(), options);
            result_bytes = result_bytes.saturating_add(
                serde_json::to_vec(&change)
                    .map_err(|e| DataSyncError::validation(e.to_string()))?
                    .len(),
            );
            change_count = change_count
                .checked_add(1)
                .ok_or_else(|| DataSyncError::validation("comparison change count overflowed"))?;
            sink.push(change).await?;
            i += 1;
            continue;
        }
        let src_raw_key = extract_key(&src_page[i], pk_indexes)?;
        let tgt_raw_key = extract_key(&tgt_page[j], pk_indexes)?;
        let src_key = source.normalize_key(&src_raw_key)?;
        let tgt_key = target.normalize_key(&tgt_raw_key)?;
        if src_key.len() != tgt_key.len()
            || src_key
                .iter()
                .zip(&tgt_key)
                .any(|(left, right)| std::mem::discriminant(left) != std::mem::discriminant(right))
        {
            return Err(DataSyncError::validation(
                "source and target normalized key contracts differ; compare again after checking driver capabilities and key types",
            ));
        }
        match src_key.cmp(&tgt_key) {
            Ordering::Less => {
                let change = RowChange::insert(src_raw_key, src_page[i].clone(), options);
                result_bytes = result_bytes.saturating_add(
                    serde_json::to_vec(&change)
                        .map_err(|e| DataSyncError::validation(e.to_string()))?
                        .len(),
                );
                change_count = change_count.checked_add(1).ok_or_else(|| {
                    DataSyncError::validation("comparison change count overflowed")
                })?;
                sink.push(change).await?;
                i += 1;
            }
            Ordering::Greater => {
                let change = RowChange::delete(tgt_raw_key, tgt_page[j].clone(), options);
                result_bytes = result_bytes.saturating_add(
                    serde_json::to_vec(&change)
                        .map_err(|e| DataSyncError::validation(e.to_string()))?
                        .len(),
                );
                change_count = change_count.checked_add(1).ok_or_else(|| {
                    DataSyncError::validation("comparison change count overflowed")
                })?;
                sink.push(change).await?;
                j += 1;
            }
            Ordering::Equal => {
                let changed_columns =
                    diff_changed_columns(&src_page[i], &tgt_page[j], column_names, pk_indexes);
                if changed_columns.is_empty() {
                    unchanged_count += 1;
                    sink.unchanged().await?;
                } else {
                    let change = RowChange::update(
                        src_raw_key,
                        src_page[i].clone(),
                        tgt_page[j].clone(),
                        changed_columns,
                        options,
                    );
                    result_bytes = result_bytes.saturating_add(
                        serde_json::to_vec(&change)
                            .map_err(|e| DataSyncError::validation(e.to_string()))?
                            .len(),
                    );
                    change_count = change_count.checked_add(1).ok_or_else(|| {
                        DataSyncError::validation("comparison change count overflowed")
                    })?;
                    sink.push(change).await?;
                }
                i += 1;
                j += 1;
            }
        }
    }

    let mut result = TableResult::matched(source_table, target_table, Vec::new());
    result.columns = column_names.to_vec();
    result.primary_keys = pk_indexes
        .iter()
        .map(|&i| column_names[i].clone())
        .collect();
    result.unchanged_count = unchanged_count;
    Ok(result)
}

/// In-memory sorted page source for tests and small fixtures.
pub struct SliceRowSource {
    rows: Vec<Row>,
    pk_indexes: Vec<usize>,
}

impl SliceRowSource {
    pub fn new(mut rows: Vec<Row>, pk_indexes: Vec<usize>) -> Result<Self, DataSyncError> {
        rows.sort_by(|a, b| {
            let ka = extract_key(a, &pk_indexes).unwrap_or_default();
            let kb = extract_key(b, &pk_indexes).unwrap_or_default();
            cmp_keys(&ka, &kb)
        });
        Ok(Self { rows, pk_indexes })
    }
}

#[async_trait]
impl RowPageSource for SliceRowSource {
    async fn next_page(
        &mut self,
        after_key: Option<&[Value]>,
        limit: u32,
    ) -> Result<Vec<Row>, DataSyncError> {
        let limit = limit.max(1) as usize;
        let start = match after_key {
            None => 0,
            Some(after) => {
                let mut idx = 0;
                while idx < self.rows.len() {
                    let key = extract_key(&self.rows[idx], &self.pk_indexes)?;
                    if cmp_keys(&key, after) == Ordering::Greater {
                        break;
                    }
                    idx += 1;
                }
                idx
            }
        };
        let end = (start + limit).min(self.rows.len());
        Ok(self.rows[start..end].to_vec())
    }

    fn normalize_key(&self, key: &[Value]) -> Result<Vec<SyncKeyValue>, DataSyncError> {
        key.iter()
            .map(|value| SyncKeyValue::from_value(value).map_err(DataSyncError::validation))
            .collect()
    }
}

#[cfg(test)]
mod tests;
