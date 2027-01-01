//! Live driver-backed keyset page source for Data Sync compare.
//!
//! B2 sync 域刀（commands-layer-review §3.5）自桌面
//! `commands/sync/keyset_source.rs` 整体下沉：本文件只依赖 `datazen_driver_api`
//! 与 data_sync 自身类型（分页子句/占位符经 `SqlDialect` 契约由
//! `LegacySqlDialect` 逐条转发），桌面宿主与未来的 Web 宿主共用同一份。

use std::collections::HashMap;
use std::sync::Arc;

use async_trait::async_trait;
use datazen_driver_api::SyncKeyContract;
use datazen_driver_api::SyncKeyValue;
use datazen_driver_api::SyncSourceAdapter;
use datazen_driver_api::Value;

use super::{
    keyset_seek_parameter_count,
    compare::extract_key, quote_ident_sql, sql::qualify_relation_sql, DataSyncError, Row,
    RowPageSource, SyncSourceFilter,
};
use datazen_driver_api::{
    ConnectionHandle, DatabaseDriver, LegacySqlDialect, SqlDialect, SqlTarget,
};
use super::keyset::build_keyset_select_sql_with_typed_seek;
use super::filter::SyncSyncSourceFilterPayload;

pub struct DriverKeysetSource {
    driver: Arc<dyn DatabaseDriver>,
    handle: ConnectionHandle,
    table: String,
    database: Option<String>,
    schema: Option<String>,
    columns: Vec<String>,
    pk_columns: Vec<String>,
    quote: char,
    family: String,
    key_adapter: Arc<dyn SyncSourceAdapter>,
    key_contracts: Vec<SyncKeyContract>,
    key_order_expressions: Vec<String>,
    sync_filter: Option<Result<SyncSyncSourceFilterPayload, DataSyncError>>,
    column_types: HashMap<String, String>,
    recordset_remaining: Option<u64>,
}

impl DriverKeysetSource {
    pub fn new(
        driver: Arc<dyn DatabaseDriver>,
        handle: ConnectionHandle,
        table: String,
        database: Option<String>,
        schema: Option<String>,
        columns: Vec<String>,
        pk_columns: Vec<String>,
        quote: char,
        family: &str,
        key_adapter: Arc<dyn SyncSourceAdapter>,
        key_contracts: Vec<SyncKeyContract>,
        sync_filter: Option<SyncSourceFilter>,
        column_types: HashMap<String, String>,
        recordset_limit: Option<u64>,
    ) -> Result<Self, DataSyncError> {
        if key_contracts.len() != pk_columns.len() {
            return Err(DataSyncError::validation(
                "normalized key contract count does not match primary key columns",
            ));
        }
        // 分页子句与占位符来自 SqlDialect 契约，旧驱动 API 逐条转发。
        let dialect = LegacySqlDialect::new(driver.as_ref());
        let pagination = dialect.pagination_syntax(1, 0);
        if pagination.clause.trim().is_empty() {
            return Err(DataSyncError::validation(
                "driver does not provide a Data Sync keyset pagination clause",
            ));
        }
        dialect
            .parameter_placeholder(1, None)
            .map_err(|error| DataSyncError::validation(error.to_string()))?;
        let key_order_expressions = pk_columns
            .iter()
            .zip(&key_contracts)
            .map(|(column, contract)| {
                let quoted = quote_ident_sql(column, quote);
                key_adapter.sync_key_order_expression(&quoted, contract)
            })
            .collect();
        Ok(Self {
            driver,
            handle,
            table,
            database,
            schema,
            columns,
            pk_columns,
            quote,
            family: family.to_string(),
            key_adapter,
            key_contracts,
            key_order_expressions,
            // Retain the typed payload once for all pages, not its JSON input.
            // Defer parse errors to the first non-exhausted page request.
            sync_filter: sync_filter.map(|filter| filter.payload()),
            column_types,
            recordset_remaining: recordset_limit,
        })
    }
    fn seek_values(&self, key: &[Value]) -> Result<Vec<Value>, DataSyncError> {
        if key.len() != self.key_contracts.len() {
            return Err(DataSyncError::validation(
                "key value count does not match normalized key contract",
            ));
        }
        key.iter()
            .zip(&self.key_contracts)
            .map(|(value, contract)| {
                self.key_adapter
                    .sync_key_seek_value(value, contract)
                    .map_err(DataSyncError::validation)
            })
            .collect()
    }

    /// Verified source column metadata supplies the existing driver's typed
    /// placeholder contract; older callers without types retain its default.
    fn seek_column_type(&self, key_index: usize) -> Option<&str> {
        self.pk_columns
            .get(key_index)
            .and_then(|column| self.column_types.get(column))
            .map(String::as_str)
    }

    /// Read the exact key in the current snapshot, without applying its row filter.
    /// The key comparison uses the same expressions and bound values as paging.
    pub async fn read_key(&self, key: &[Value]) -> Result<Option<Row>, DataSyncError> {
        let params = self.seek_values(key)?;
        if self.pk_columns.is_empty() {
            return Err(DataSyncError::validation("Data Sync lookup requires a primary key"));
        }
        let dialect = LegacySqlDialect::new(self.driver.as_ref());
        let predicate = self.key_order_expressions.iter().enumerate().map(|(index, expression)| {
            dialect
                .parameter_placeholder(index + 1, self.seek_column_type(index))
                .map(|placeholder| format!("{expression} = {placeholder}"))
                .map_err(|error| DataSyncError::validation(error.to_string()))
        }).collect::<Result<Vec<_>, _>>()?.join(" AND ");
        let projection = self.columns.iter().map(|column| quote_ident_sql(column, self.quote))
            .collect::<Vec<_>>().join(", ");
        let relation = qualify_relation_sql(
            &self.family, self.database.as_deref(), self.schema.as_deref(), &self.table, self.quote,
        );
        let sql = format!("SELECT {projection} FROM {relation} WHERE {predicate}");
        let mut rows = self.driver.query_with_params_at(
            &self.handle,
            &sql,
            &params,
            SqlTarget::new(self.database.as_deref(), self.schema.as_deref()),
        ).await.map_err(|error| DataSyncError::validation(error.to_string()))?.rows;
        let Some(row) = rows.pop() else { return Ok(None) };
        if !rows.is_empty() || row.len() != self.columns.len() {
            return Err(DataSyncError::validation("Data Sync key lookup returned an ambiguous row"));
        }
        let indexes = self.pk_columns.iter().map(|key| self.columns.iter().position(|column| column == key))
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| DataSyncError::validation("key missing from projection"))?;
        let actual = extract_key(&row, &indexes)?;
        if self.normalize_key(&actual)? != self.normalize_key(key)? {
            return Err(DataSyncError::validation("Data Sync lookup returned a different key"));
        }
        Ok(Some(row))
    }

}

#[async_trait]
impl RowPageSource for DriverKeysetSource {
    async fn next_page(
        &mut self,
        after_key: Option<&[Value]>,
        limit: u32,
    ) -> Result<Vec<Row>, DataSyncError> {
        if self.recordset_remaining == Some(0) {
            return Ok(Vec::new());
        }
        // 分页子句与占位符来自 SqlDialect 契约，旧驱动 API 逐条转发。
        let dialect = LegacySqlDialect::new(self.driver.as_ref());
        let page_limit = self
            .recordset_remaining
            .map(|remaining| remaining.min(u64::from(limit)).max(1) as u32)
            .unwrap_or(limit);
        let family = self.family.clone();
        let quote = self.quote;
        let seek_key = after_key.map(|key| self.seek_values(key)).transpose()?;
        let (filter_sql, filter_params) = match self.sync_filter.as_ref() {
            Some(Ok(filter)) => filter
                .build_where_typed_with_key_order(
                    quote,
                    keyset_seek_parameter_count(self.pk_columns.len(), after_key.is_some()) + 1,
                    (self.pk_columns.len() == 1).then(|| self.pk_columns[0].as_str()),
                    Some((&self.pk_columns, &self.key_order_expressions)),
                    |column, value| {
                        let index = self
                            .pk_columns
                            .iter()
                            .position(|candidate| candidate == column)
                            .ok_or_else(|| {
                                DataSyncError::validation(format!(
                                    "recordset key '{column}' has no verified key contract"
                                ))
                            })?;
                        self.key_adapter
                            .sync_key_seek_value(value, &self.key_contracts[index])
                            .map_err(DataSyncError::validation)
                    },
                    |column| self.column_types.get(column).cloned(),
                    |index, data_type| {
                        dialect
                            .parameter_placeholder(index, data_type)
                            .map_err(|error| DataSyncError::validation(error.to_string()))
                    },
                )
                .map_err(|error| DataSyncError::validation(error.to_string()))?,
            Some(Err(error)) => return Err(DataSyncError::validation(error.to_string())),
            None => (None, Vec::new()),
        };
        // Pagination syntax belongs to the driver (for example SQL Server
        // requires OFFSET/FETCH while PostgreSQL and MySQL use LIMIT).
        let pagination_clause = dialect
            .pagination_syntax(u64::from(page_limit.max(1)), 0)
            .clause;
        if pagination_clause.trim().is_empty() {
            return Err(DataSyncError::validation(
                "driver does not provide a Data Sync keyset pagination clause",
            ));
        }
        let (sql, params) = build_keyset_select_sql_with_typed_seek(
            &self.table,
            self.database.as_deref(),
            self.schema.as_deref(),
            &family,
            &self.columns,
            &self.pk_columns,
            &self.key_order_expressions,
            seek_key.as_deref(),
            &pagination_clause,
            quote,
            |i, key_index| {
                dialect
                    .parameter_placeholder(i, self.seek_column_type(key_index))
                    .map_err(|error| DataSyncError::validation(error.to_string()))
            },
            filter_sql
                .as_deref()
                .map(|sql| (sql, filter_params.as_slice())),
        )?;
        // The keyset SQL is already fully qualified for MySQL-family drivers,
        // but PostgreSQL cannot cross databases in one statement: the target is
        // what selects the pool the read must run on.
        let result = self
            .driver
            .query_with_params_at(
                &self.handle,
                &sql,
                &params,
                SqlTarget::new(self.database.as_deref(), self.schema.as_deref()),
            )
            .await
            .map_err(|e| DataSyncError::validation(e.to_string()))?;
        for row in &result.rows {
            for pk in &self.pk_columns {
                let idx = self
                    .columns
                    .iter()
                    .position(|c| c == pk)
                    .ok_or_else(|| DataSyncError::validation("key missing from projection"))?;
                let value = row
                    .get(idx)
                    .ok_or_else(|| DataSyncError::validation("key missing from row"))?;
                let key_index = self
                    .pk_columns
                    .iter()
                    .position(|column| column == pk)
                    .ok_or_else(|| DataSyncError::validation("key missing from projection"))?;
                self.key_adapter
                    .normalize_sync_key(value, &self.key_contracts[key_index])
                    .map_err(DataSyncError::validation)?;
            }
        }
        if let Some(remaining) = &mut self.recordset_remaining {
            *remaining = remaining.saturating_sub(result.rows.len() as u64);
        }
        Ok(result.rows)
    }

    fn normalize_key(&self, key: &[Value]) -> Result<Vec<SyncKeyValue>, DataSyncError> {
        if key.len() != self.key_contracts.len() {
            return Err(DataSyncError::validation(
                "key value count does not match normalized key contract",
            ));
        }
        key.iter()
            .zip(&self.key_contracts)
            .map(|(value, contract)| {
                self.key_adapter
                    .normalize_sync_key(&Some(value.clone()), contract)
                    .map_err(DataSyncError::validation)
            })
            .collect()
    }
}

#[cfg(test)]
#[path = "keyset_source/typed_seek_tests.rs"]
mod typed_seek_tests;

#[cfg(test)]
mod tests;
