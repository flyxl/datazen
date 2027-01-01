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
struct SourceFilterPayload {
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

    fn payload(&self) -> Result<SourceFilterPayload, TransferError> {
        serde_json::from_value(self.0.clone())
            .map_err(|error| TransferError::validation(format!("invalid source filter: {error}")))
    }

    pub fn validate(&self, schema: &TableSchema) -> Result<(), TransferError> {
        TRANSFER
            .validate(&self.payload()?.filters, schema)
            .map_err(TransferError::validation)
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
            self.build_predicate(quote, start_index, column_type, placeholder, false)?;
        Ok((predicate.map(|sql| format!("WHERE {sql}")), params))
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
        let payload = self.payload()?;
        if payload.filters.is_empty() {
            return Ok((None, Vec::new()));
        }
        let (parts, params, _) = TRANSFER.build_parts(
            &payload.filters,
            quote,
            start_index,
            &column_type,
            &mut placeholder,
            TransferError::validation,
        )?;
        let predicate = parts.join(joiner(payload.logic));
        let predicate = if group_disjunction && payload.logic == FilterLogic::Or && parts.len() > 1
        {
            format!("({predicate})")
        } else {
            predicate
        };
        Ok((Some(predicate), params))
    }

    /// Human-readable preview with anonymous placeholders. Values remain
    /// private to the server and are never interpolated into preview SQL.
    pub fn preview_where(&self, quote: char) -> Result<Option<String>, TransferError> {
        self.build_where(quote, 1, |_, _| Ok("?".into()))
            .map(|(sql, _)| sql)
    }
}

pub fn json_to_value(value: &serde_json::Value) -> Result<Value, TransferError> {
    TRANSFER
        .json_to_value(value)
        .map_err(TransferError::validation)
}

#[cfg(test)]
mod tests {
    use super::*;
    use datazen_driver_api::{filters::FilterOperator, ColumnSchema};

    fn schema() -> TableSchema {
        TableSchema {
            table_name: "users".into(),
            columns: vec![
                ColumnSchema {
                    name: "id".into(),
                    data_type: "INTEGER".into(),
                    nullable: false,
                    default_value: None,
                    comment: None,
                    is_primary_key: true,
                    is_auto_increment: false,
                },
                ColumnSchema {
                    name: "status".into(),
                    data_type: "TEXT".into(),
                    nullable: false,
                    default_value: None,
                    comment: None,
                    is_primary_key: false,
                    is_auto_increment: false,
                },
            ],
            primary_keys: vec!["id".into()],
            indexes: vec![],
            foreign_keys: vec![],
            check_constraints: vec![],
            table_options: Default::default(),
        }
    }

    fn condition(column: &str, operator: FilterOperator, value: Value) -> FilterCondition {
        FilterCondition {
            column: column.into(),
            operator,
            value,
            connector: None,
        }
    }

    #[test]
    fn builds_parameterized_and_filter_without_interpolating_values() {
        let filter = SourceFilter::new(
            vec![
                condition(
                    "status",
                    FilterOperator::Eq,
                    Value::String("active'".into()),
                ),
                condition("id", FilterOperator::Gt, Value::Integer(2)),
            ],
            FilterLogic::And,
        )
        .unwrap();
        filter.validate(&schema()).unwrap();
        let (where_sql, params) = filter
            .build_where('"', 1, |i, _| Ok(format!("${i}")))
            .unwrap();
        assert_eq!(
            where_sql.as_deref(),
            Some("WHERE (\"status\" = $1) AND (\"id\" > $2)")
        );
        assert_eq!(params.len(), 2);
        assert!(matches!(params[0], Value::String(ref value) if value == "active'"));
    }

    #[test]
    fn rejects_unknown_columns_and_empty_values() {
        let unknown = SourceFilter::new(
            vec![condition("secret", FilterOperator::Eq, Value::Integer(1))],
            FilterLogic::And,
        )
        .unwrap();
        assert!(unknown.validate(&schema()).is_err());
        let empty = SourceFilter::new(
            vec![condition(
                "id",
                FilterOperator::Eq,
                Value::String(String::new()),
            )],
            FilterLogic::And,
        )
        .unwrap();
        assert!(empty.validate(&schema()).is_err());
    }

    #[test]
    fn in_values_are_bounded_and_parameterized() {
        let filter = SourceFilter::new(
            vec![condition(
                "id",
                FilterOperator::In,
                Value::Json(serde_json::json!([1, 2, 3])),
            )],
            FilterLogic::Or,
        )
        .unwrap();
        let (where_sql, params) = filter
            .build_where('`', 3, |i, _| Ok(format!("?{i}")))
            .unwrap();
        assert_eq!(where_sql.as_deref(), Some("WHERE (`id` IN (?3, ?4, ?5))"));
        assert_eq!(params.len(), 3);
    }

    #[test]
    fn accepts_frontend_json_arrays_without_untagged_value_coercion() {
        let filter: SourceFilter = serde_json::from_value(serde_json::json!({
            "filters": [{"column": "id", "operator": "in", "value": [1, 2, 3]}],
            "logic": "and"
        }))
        .unwrap();
        let (_, params) = filter
            .build_where('"', 1, |i, _| Ok(format!("${i}")))
            .unwrap();
        assert!(matches!(
            params.as_slice(),
            [Value::Integer(1), Value::Integer(2), Value::Integer(3)]
        ));
    }

    #[test]
    fn preserves_binary_filter_values_with_an_explicit_marker() {
        let filter = SourceFilter::new(
            vec![condition(
                "status",
                FilterOperator::Eq,
                Value::Bytes(vec![0, 255]),
            )],
            FilterLogic::And,
        )
        .unwrap();
        let (_, params) = filter
            .build_where('"', 1, |i, _| Ok(format!("${i}")))
            .unwrap();
        assert!(matches!(params.as_slice(), [Value::Bytes(value)] if value == &[0, 255]));
    }

    #[test]
    fn passes_source_type_to_placeholder_formatter() {
        let filter = SourceFilter::new(
            vec![condition(
                "id",
                FilterOperator::Gt,
                Value::String("2".into()),
            )],
            FilterLogic::And,
        )
        .unwrap();
        let (sql, params) = filter
            .build_where_typed(
                '"',
                1,
                |column| (column == "id").then_some("integer".into()),
                |index, data_type| Ok(format!("${index}::{}", data_type.unwrap_or("none"))),
            )
            .unwrap();
        assert_eq!(sql.as_deref(), Some("WHERE (\"id\" > $1::integer)"));
        assert!(matches!(params.as_slice(), [Value::String(value)] if value == "2"));
    }
}
