//! Validated, parameterized sync filters for Data Synchronization.
//!
//! Filters are represented as structured conditions.  The client never sends
//! a replacement SELECT or a raw WHERE fragment.  This module validates every
//! referenced column against the source schema and emits SQL plus bound
//! values for the driver's parameterized query API.

use super::recordset::{
    build_predicate, comparison_columns as recordset_comparison_columns, recordset_limit,
    validate_recordset, validate_tuple_range_order,
};
pub use super::recordset::{SyncRecordset, SyncRecordsetBound};
use crate::migration::common::source_filter::{joiner, Condition, SYNC};
use crate::migration::data_sync::DataSyncError;
use datazen_driver_api::filters::{FilterCondition, FilterOperator};
use datazen_driver_api::{TableSchema, Value};
use serde::{Deserialize, Serialize};

pub use datazen_driver_api::filters::FilterConnector as SyncFilterLogic;

/// JSON-backed to preserve the existing TransferJob equality contract while
/// keeping the public IPC shape `{ filters, logic }` easy for the UI to edit.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(transparent)]
pub struct SyncSourceFilter(pub serde_json::Value);

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct SyncSyncSourceFilterPayload {
    #[serde(default)]
    filters: Vec<Condition>,
    #[serde(default)]
    logic: SyncFilterLogic,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    recordset: Option<SyncRecordset>,
}

impl SyncSourceFilter {
    pub fn new(
        filters: Vec<FilterCondition>,
        logic: SyncFilterLogic,
    ) -> Result<Self, DataSyncError> {
        let filters = SYNC.encode(filters).map_err(DataSyncError::validation)?;
        serde_json::to_value(SyncSyncSourceFilterPayload {
            filters,
            logic,
            recordset: None,
        })
        .map(Self)
        .map_err(|error| DataSyncError::validation(format!("invalid sync filter: {error}")))
    }

    pub(super) fn payload(&self) -> Result<SyncSyncSourceFilterPayload, DataSyncError> {
        SyncSyncSourceFilterPayload::deserialize(&self.0)
            .map_err(|error| DataSyncError::validation(format!("invalid sync filter: {error}")))
    }

    pub fn validate(&self, schema: &TableSchema) -> Result<(), DataSyncError> {
        let payload = self.payload()?;
        SYNC.validate(&payload.filters, schema)
            .map_err(DataSyncError::validation)?;
        if let Some(recordset) = payload.recordset.as_ref() {
            validate_recordset(recordset, schema)?;
        }
        Ok(())
    }

    /// Validate tuple endpoints with the driver's own key normalizer before a
    /// comparison plan is issued.
    pub fn validate_tuple_range_order<F>(&self, normalize: F) -> Result<(), DataSyncError>
    where
        F: FnMut(&str, &Value) -> Result<datazen_driver_api::SyncKeyValue, String>,
    {
        let Some(recordset) = self.payload()?.recordset else {
            return Ok(());
        };
        validate_tuple_range_order(&recordset, normalize)
    }

    /// Return the validated recordset limit for the live keyset source.
    pub fn recordset_limit(&self, schema: &TableSchema) -> Result<Option<u64>, DataSyncError> {
        self.payload()?
            .recordset
            .as_ref()
            .map(|recordset| recordset_limit(recordset, schema))
            .transpose()
            .map(|limit| limit.flatten())
    }

    pub fn is_empty(&self) -> Result<bool, DataSyncError> {
        let payload = self.payload()?;
        Ok(payload.filters.is_empty() && payload.recordset.is_none())
    }

    pub fn has_tuple_range(&self) -> Result<bool, DataSyncError> {
        Ok(self
            .payload()?
            .recordset
            .is_some_and(|recordset| recordset.tuple_range.is_some()))
    }

    /// Columns whose filter predicates compare values or define a range.
    /// Null checks and limit-only recordsets do not depend on collation.
    pub fn comparison_columns(&self, schema: &TableSchema) -> Result<Vec<String>, DataSyncError> {
        let payload = self.payload()?;
        let mut columns = Vec::new();
        for condition in payload.filters {
            if !matches!(
                condition.operator,
                FilterOperator::IsNull | FilterOperator::IsNotNull
            ) {
                columns.push(condition.column);
            }
        }
        if let Some(recordset) = payload.recordset {
            columns.extend(recordset_comparison_columns(&recordset, schema)?);
        }
        let mut seen = std::collections::HashSet::new();
        columns.retain(|column| seen.insert(column.clone()));
        Ok(columns)
    }

    /// Build a `WHERE ...` fragment and the values bound to its placeholders.
    pub fn build_where<P>(
        &self,
        quote: char,
        start_index: usize,
        placeholder: P,
    ) -> Result<(Option<String>, Vec<Value>), DataSyncError>
    where
        P: FnMut(usize, Option<&str>) -> Result<String, DataSyncError>,
    {
        self.build_where_typed(quote, start_index, |_| None, placeholder)
    }

    /// Build a source predicate while passing the source column type to the
    /// driver's placeholder formatter. This lets PostgreSQL cast UI-entered
    /// text such as `2` to the inspected integer/numeric type without losing
    /// large-value precision in the browser.
    pub fn build_where_typed<P, F>(
        &self,
        quote: char,
        start_index: usize,
        column_type: F,
        placeholder: P,
    ) -> Result<(Option<String>, Vec<Value>), DataSyncError>
    where
        P: FnMut(usize, Option<&str>) -> Result<String, DataSyncError>,
        F: Fn(&str) -> Option<String>,
    {
        self.build_where_typed_with_default_order(
            quote,
            start_index,
            None,
            column_type,
            placeholder,
        )
    }

    /// Build the same predicate while allowing the live keyset source to
    /// supply the one effective primary-key column used by an omitted
    /// `recordset.orderBy`.
    pub fn build_where_typed_with_default_order<P, F>(
        &self,
        quote: char,
        start_index: usize,
        default_order: Option<&str>,
        column_type: F,
        placeholder: P,
    ) -> Result<(Option<String>, Vec<Value>), DataSyncError>
    where
        P: FnMut(usize, Option<&str>) -> Result<String, DataSyncError>,
        F: Fn(&str) -> Option<String>,
    {
        self.build_where_typed_with_key_order(
            quote,
            start_index,
            default_order,
            None,
            |_, value| Ok(value.clone()),
            column_type,
            placeholder,
        )
    }

    /// Build the recordset predicate using the driver's exact key ordering
    /// expressions. The supplied expression list must follow `key_columns`;
    /// key values are transformed with the same adapter used by keyset seek.
    pub fn build_where_typed_with_key_order<P, F, N>(
        &self,
        quote: char,
        start_index: usize,
        default_order: Option<&str>,
        key_order: Option<(&[String], &[String])>,
        normalize_key_value: N,
        column_type: F,
        placeholder: P,
    ) -> Result<(Option<String>, Vec<Value>), DataSyncError>
    where
        P: FnMut(usize, Option<&str>) -> Result<String, DataSyncError>,
        F: Fn(&str) -> Option<String>,
        N: Fn(&str, &Value) -> Result<Value, DataSyncError>,
    {
        self.payload()?.build_where_typed_with_key_order(
            quote,
            start_index,
            default_order,
            key_order,
            normalize_key_value,
            column_type,
            placeholder,
        )
    }

    /// Human-readable preview with anonymous placeholders. Values remain
    /// private to the server and are never interpolated into preview SQL.
    pub fn preview_where(&self, quote: char) -> Result<Option<String>, DataSyncError> {
        self.build_where(quote, 1, |_, _| Ok("?".into()))
            .map(|(sql, _)| sql)
    }
}

impl SyncSyncSourceFilterPayload {
    pub(super) fn build_where_typed_with_key_order<P, F, N>(
        &self,
        quote: char,
        start_index: usize,
        default_order: Option<&str>,
        key_order: Option<(&[String], &[String])>,
        normalize_key_value: N,
        column_type: F,
        mut placeholder: P,
    ) -> Result<(Option<String>, Vec<Value>), DataSyncError>
    where
        P: FnMut(usize, Option<&str>) -> Result<String, DataSyncError>,
        F: Fn(&str) -> Option<String>,
        N: Fn(&str, &Value) -> Result<Value, DataSyncError>,
    {
        if self.filters.is_empty() && self.recordset.is_none() {
            return Ok((None, Vec::new()));
        }
        let (mut parts, mut params, next) = SYNC.build_parts(
            &self.filters,
            quote,
            start_index,
            &column_type,
            &mut placeholder,
            DataSyncError::validation,
        )?;

        if let Some(recordset) = self.recordset.as_ref() {
            let (recordset_parts, recordset_params) = build_predicate(
                recordset,
                quote,
                next,
                default_order,
                key_order,
                &normalize_key_value,
                &column_type,
                &mut placeholder,
            )?;
            parts.extend(recordset_parts);
            params.extend(recordset_params);
        }

        if parts.is_empty() {
            return Ok((None, params));
        }

        if self.recordset.is_some() && !self.filters.is_empty() {
            let filter_count = self.filters.len();
            let filter_joiner = joiner(self.logic);
            let filter_sql = parts[..filter_count].join(filter_joiner);
            let recordset_sql = parts[filter_count..].join(" AND ");
            return Ok((
                Some(format!("WHERE ({filter_sql}) AND {recordset_sql}")),
                params,
            ));
        }
        let joiner = joiner(self.logic);
        Ok((Some(format!("WHERE {}", parts.join(joiner))), params))
    }
}

#[cfg(test)]
#[path = "filter_tests.rs"]
mod tests;
