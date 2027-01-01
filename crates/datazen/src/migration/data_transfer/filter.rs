//! Validated, parameterized source filters for Data Transfer.
//!
//! Filters are represented as structured conditions.  The client never sends
//! a replacement SELECT or a raw WHERE fragment.  This module validates every
//! referenced column against the source schema and emits SQL plus bound
//! values for the driver's parameterized query API.

use crate::migration::common::source_filter::{joiner, Condition, TRANSFER};
use crate::migration::data_transfer::error::TransferError;
use datazen_driver_api::filters::FilterCondition;
pub use datazen_driver_api::filters::FilterConnector as FilterLogic;
use datazen_driver_api::{TableSchema, Value};
use serde::{Deserialize, Serialize};

/// JSON-backed to preserve the existing TransferJob equality contract while
/// keeping the public IPC shape `{ filters, logic }` easy for the UI to edit.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(transparent)]
pub struct SourceFilter(pub serde_json::Value);

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct SourceFilterPayload {
    #[serde(default)]
    filters: Vec<Condition>,
    #[serde(default)]
    logic: FilterLogic,
}

impl SourceFilter {
    pub fn new(filters: Vec<FilterCondition>, logic: FilterLogic) -> Result<Self, TransferError> {
        let filters = TRANSFER
            .encode(filters)
            .map_err(TransferError::validation)?;
        serde_json::to_value(SourceFilterPayload { filters, logic })
            .map(Self)
            .map_err(|error| TransferError::validation(format!("invalid source filter: {error}")))
    }

    pub(super) fn payload(&self) -> Result<SourceFilterPayload, TransferError> {
        SourceFilterPayload::deserialize(&self.0)
            .map_err(|error| TransferError::validation(format!("invalid source filter: {error}")))
    }

    pub fn validate(&self, schema: &TableSchema) -> Result<(), TransferError> {
        self.payload()?.validate(schema)
    }

    pub fn is_empty(&self) -> Result<bool, TransferError> {
        Ok(self.payload()?.filters.is_empty())
    }

    /// Build a `WHERE ...` fragment and the values bound to its placeholders.
    pub fn build_where<P>(
        &self,
        quote: char,
        start_index: usize,
        placeholder: P,
    ) -> Result<(Option<String>, Vec<Value>), TransferError>
    where
        P: FnMut(usize, Option<&str>) -> Result<String, TransferError>,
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
    ) -> Result<(Option<String>, Vec<Value>), TransferError>
    where
        P: FnMut(usize, Option<&str>) -> Result<String, TransferError>,
        F: Fn(&str) -> Option<String>,
    {
        let (predicate, params) =
            self.payload()?
                .build_predicate(quote, start_index, column_type, placeholder, false)?;
        Ok((predicate.map(|sql| format!("WHERE {sql}")), params))
    }

    /// Human-readable preview with anonymous placeholders. Values remain
    /// private to the server and are never interpolated into preview SQL.
    pub fn preview_where(&self, quote: char) -> Result<Option<String>, TransferError> {
        self.build_where(quote, 1, |_, _| Ok("?".into()))
            .map(|(sql, _)| sql)
    }
}

impl SourceFilterPayload {
    pub(super) fn validate(&self, schema: &TableSchema) -> Result<(), TransferError> {
        TRANSFER
            .validate(&self.filters, schema)
            .map_err(TransferError::validation)
    }

    /// A prefix-free predicate for composition with a recordset. Group
    /// disjunctions before attaching range bounds with AND.
    pub(super) fn build_predicate<P, F>(
        &self,
        quote: char,
        start_index: usize,
        column_type: F,
        mut placeholder: P,
        group_disjunction: bool,
    ) -> Result<(Option<String>, Vec<Value>), TransferError>
    where
        P: FnMut(usize, Option<&str>) -> Result<String, TransferError>,
        F: Fn(&str) -> Option<String>,
    {
        if self.filters.is_empty() {
            return Ok((None, Vec::new()));
        }
        let (parts, params, _) = TRANSFER.build_parts(
            &self.filters,
            quote,
            start_index,
            &column_type,
            &mut placeholder,
            TransferError::validation,
        )?;
        let predicate = parts.join(joiner(self.logic));
        let predicate = if group_disjunction && self.logic == FilterLogic::Or && parts.len() > 1 {
            format!("({predicate})")
        } else {
            predicate
        };
        Ok((Some(predicate), params))
    }
}

pub fn json_to_value(value: &serde_json::Value) -> Result<Value, TransferError> {
    TRANSFER
        .json_to_value(value)
        .map_err(TransferError::validation)
}

#[cfg(test)]
mod tests;
