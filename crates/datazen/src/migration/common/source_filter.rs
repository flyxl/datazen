//! Shared structured predicates for Sync and Transfer. Each domain still
//! owns its payload shape, recordset rules, errors and execution authorization.

use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
use datazen_driver_api::filters::{FilterCondition, FilterConnector, FilterOperator};
use datazen_driver_api::sql_identifiers::quote_ident_sql;
use datazen_driver_api::{TableSchema, Value};
use serde::{Deserialize, Serialize};

const MAX_CONDITIONS: usize = 32;

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Condition {
    pub column: String,
    pub operator: FilterOperator,
    #[serde(default)]
    pub value: serde_json::Value,
}

/// Error labels retain the two existing domain contracts, without coupling
/// this shared layer to either domain's error enum.
pub(crate) struct SourceFilterRules {
    prefix: &'static str,
    unsupported_prefix: &'static str,
}

pub(crate) const TRANSFER: SourceFilterRules = SourceFilterRules {
    prefix: "source filter",
    unsupported_prefix: "source filter",
};
pub(crate) const SYNC: SourceFilterRules = SourceFilterRules {
    prefix: "sync filter",
    unsupported_prefix: "sync source filter",
};

pub(crate) fn joiner(logic: FilterConnector) -> &'static str {
    match logic {
        FilterConnector::And => " AND ",
        FilterConnector::Or => " OR ",
    }
}

impl SourceFilterRules {
    fn error(&self, message: &str) -> String {
        format!("{} {message}", self.prefix)
    }

    pub(crate) fn encode(&self, filters: Vec<FilterCondition>) -> Result<Vec<Condition>, String> {
        filters
            .into_iter()
            .map(|condition| {
                Ok(Condition {
                    column: condition.column,
                    operator: condition.operator,
                    value: self.value_to_json(&condition.value)?,
                })
            })
            .collect()
    }

    pub(crate) fn validate(
        &self,
        conditions: &[Condition],
        schema: &TableSchema,
    ) -> Result<(), String> {
        if conditions.len() > MAX_CONDITIONS {
            return Err(self.error(&format!("supports at most {MAX_CONDITIONS} conditions")));
        }
        for condition in conditions {
            if condition.column.trim().is_empty() {
                return Err(self.error("column is required"));
            }
            if !schema
                .columns
                .iter()
                .any(|column| column.name == condition.column)
            {
                return Err(self.error(&format!(
                    "column '{}' is not present in the source table",
                    condition.column
                )));
            }
            self.validate_condition(condition)?;
        }
        Ok(())
    }

    fn validate_condition(&self, condition: &Condition) -> Result<(), String> {
        match condition.operator {
            FilterOperator::IsNull | FilterOperator::IsNotNull => Ok(()),
            FilterOperator::In => {
                if self.in_values(&condition.value)?.is_empty() {
                    Err(self.error("IN requires at least one value"))
                } else {
                    Ok(())
                }
            }
            _ => {
                if condition.value.is_null()
                    || matches!(&condition.value, serde_json::Value::String(value) if value.is_empty())
                {
                    return Err(self.error("condition requires a value"));
                }
                Ok(())
            }
        }
    }

    /// Render only the structured conditions. The caller composes its
    /// recordset and joins the parts. Placeholder errors remain the domain's
    /// original error type, while shared validation is mapped at this boundary.
    pub(crate) fn build_parts<E>(
        &self,
        conditions: &[Condition],
        quote: char,
        start_index: usize,
        column_type: &impl Fn(&str) -> Option<String>,
        placeholder: &mut impl FnMut(usize, Option<&str>) -> Result<String, E>,
        validation: impl Fn(String) -> E,
    ) -> Result<(Vec<String>, Vec<Value>, usize), E> {
        let mut params = Vec::new();
        let mut parts = Vec::with_capacity(conditions.len());
        let mut next = start_index;
        for condition in conditions {
            self.validate_condition(condition).map_err(&validation)?;
            let column = quote_ident_sql(&condition.column, quote);
            let data_type = column_type(&condition.column);
            let part = match condition.operator {
                FilterOperator::Eq
                | FilterOperator::Ne
                | FilterOperator::Gt
                | FilterOperator::Lt
                | FilterOperator::Gte
                | FilterOperator::Lte
                | FilterOperator::Like => {
                    let op = match condition.operator {
                        FilterOperator::Eq => "=",
                        FilterOperator::Ne => "!=",
                        FilterOperator::Gt => ">",
                        FilterOperator::Lt => "<",
                        FilterOperator::Gte => ">=",
                        FilterOperator::Lte => "<=",
                        FilterOperator::Like => "LIKE",
                        _ => unreachable!(),
                    };
                    let value = self.scalar_value(&condition.value).map_err(&validation)?;
                    let marker = placeholder(next, data_type.as_deref())?;
                    next += 1;
                    params.push(value);
                    format!("({column} {op} {marker})")
                }
                FilterOperator::In => {
                    let values = self.in_values(&condition.value).map_err(&validation)?;
                    let markers = values
                        .into_iter()
                        .map(|value| {
                            let marker = placeholder(next, data_type.as_deref())?;
                            next += 1;
                            params.push(value);
                            Ok(marker)
                        })
                        .collect::<Result<Vec<_>, E>>()?;
                    format!("({column} IN ({}))", markers.join(", "))
                }
                FilterOperator::IsNull => format!("({column} IS NULL)"),
                FilterOperator::IsNotNull => format!("({column} IS NOT NULL)"),
                operator => {
                    return Err(validation(format!(
                        "{} does not support the '{}' operator",
                        self.unsupported_prefix,
                        operator.as_str()
                    )));
                }
            };
            parts.push(part);
        }
        Ok((parts, params, next))
    }

    pub(crate) fn scalar_value(&self, value: &serde_json::Value) -> Result<Value, String> {
        if value.is_array() {
            return Err(self.error("comparison requires one scalar value"));
        }
        self.json_to_value(value)
    }

    pub(crate) fn in_values(&self, value: &serde_json::Value) -> Result<Vec<Value>, String> {
        match value {
            serde_json::Value::Array(values) => values
                .iter()
                .map(|value| self.json_to_value(value))
                .collect(),
            serde_json::Value::String(value) => Ok(value
                .split(',')
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(|value| Value::String(value.to_string()))
                .collect()),
            _ => Err(self.error("IN requires an array or comma-separated string")),
        }
    }

    pub(crate) fn value_to_json(&self, value: &Value) -> Result<serde_json::Value, String> {
        Ok(match value {
            Value::Null => serde_json::Value::Null,
            Value::Bool(value) => serde_json::Value::Bool(*value),
            Value::Integer(value) => serde_json::Value::Number((*value).into()),
            Value::Float(value) => serde_json::Number::from_f64(*value)
                .map(serde_json::Value::Number)
                .ok_or_else(|| self.error("float is not finite"))?,
            Value::String(value) | Value::Timestamp(value) => {
                serde_json::Value::String(value.clone())
            }
            Value::Bytes(value) => serde_json::json!({
                "$datazenType": "bytes",
                "encoding": "base64",
                "value": BASE64.encode(value),
            }),
            Value::Json(value) => value.clone(),
        })
    }

    pub(crate) fn json_to_value(&self, value: &serde_json::Value) -> Result<Value, String> {
        Ok(match value {
            serde_json::Value::Null => Value::Null,
            serde_json::Value::Bool(value) => Value::Bool(*value),
            serde_json::Value::Number(value) => value
                .as_i64()
                .map(Value::Integer)
                .or_else(|| value.as_f64().map(Value::Float))
                .ok_or_else(|| self.error("number is out of range"))?,
            serde_json::Value::String(value) => Value::String(value.clone()),
            serde_json::Value::Object(value)
                if value.get("$datazenType")
                    == Some(&serde_json::Value::String("bytes".into()))
                    && value.get("encoding")
                        == Some(&serde_json::Value::String("base64".into())) =>
            {
                let encoded = value
                    .get("value")
                    .and_then(serde_json::Value::as_str)
                    .ok_or_else(|| self.error("bytes value is required"))?;
                Value::Bytes(
                    BASE64
                        .decode(encoded)
                        .map_err(|_| self.error("bytes value is invalid base64"))?,
                )
            }
            _ => return Err(self.error("IN values must be scalar")),
        })
    }
}

#[cfg(all(test, feature = "data_sync", feature = "data_transfer"))]
mod tests {
    use super::*;
    use crate::migration::{
        data_sync::{DataSyncError, SyncFilterLogic, SyncSourceFilter},
        data_transfer::{FilterLogic, SourceFilter, TransferError},
    };
    use datazen_driver_api::{ConnectionConfig, DatabaseDriver};
    use datazen_driver_sqlite::SqliteDriver;

    fn fixture_filter() -> serde_json::Value {
        serde_json::json!({
            "filters": [
                {"column":"id","operator":"in","value":[9007199254740993_i64]},
                {"column":"note","operator":"eq","value":"O'Brien"}
            ],
            "logic": "or"
        })
    }

    #[test]
    fn domains_keep_legacy_payload_shapes_and_reject_unknown_fields() {
        let connector: FilterLogic = SyncFilterLogic::Or;
        let condition = FilterCondition {
            column: "payload".into(),
            operator: FilterOperator::Eq,
            value: Value::Bytes(vec![0, 255]),
            connector: None,
        };
        let expected = serde_json::json!({
            "filters":[{"column":"payload","operator":"eq","value":{
                "$datazenType":"bytes","encoding":"base64","value":"AP8="
            }}],
            "logic":"or"
        });
        assert_eq!(
            SourceFilter::new(vec![condition.clone()], connector)
                .unwrap()
                .0,
            expected
        );
        assert_eq!(
            SyncSourceFilter::new(vec![condition], connector).unwrap().0,
            expected
        );

        let unknown = serde_json::json!({"filters":[{"column":"id","operator":"eq","value":1,"unknown":true}]});
        assert!(SourceFilter(unknown.clone()).is_empty().is_err());
        assert!(SyncSourceFilter(unknown).is_empty().is_err());

        let scoped = serde_json::json!({"recordset":{"limit":3}});
        assert!(SourceFilter(scoped.clone()).is_empty().is_err());
        assert_eq!(SyncSourceFilter(scoped).is_empty(), Ok(false));
    }

    #[test]
    fn domains_keep_parameter_errors_and_unsupported_operator_contracts() {
        let condition = serde_json::json!({
            "filters":[{"column":"id","operator":"contains","value":"abc"}]
        });
        let transfer = SourceFilter(condition.clone())
            .build_where('"', 1, |_, _| panic!("unsupported operator must not bind"))
            .unwrap_err();
        let sync = SyncSourceFilter(condition)
            .build_where('"', 1, |_, _| panic!("unsupported operator must not bind"))
            .unwrap_err();
        assert_eq!(
            transfer.to_string(),
            "source filter does not support the 'contains' operator"
        );
        assert_eq!(
            sync,
            DataSyncError::Validation(
                "sync source filter does not support the 'contains' operator".into()
            )
        );

        let transfer = SourceFilter(fixture_filter())
            .build_where('"', 4, |_, _| {
                Err(TransferError::unsupported("placeholder failed"))
            })
            .unwrap_err();
        assert_eq!(transfer, TransferError::unsupported("placeholder failed"));
        let sync = SyncSourceFilter(fixture_filter())
            .build_where('"', 4, |_, _| {
                Err(DataSyncError::conflict("placeholder failed"))
            })
            .unwrap_err();
        assert_eq!(sync, DataSyncError::conflict("placeholder failed"));
    }

    #[tokio::test]
    async fn both_domains_bind_identical_filter_conditions_against_real_sqlite() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("filter.sqlite");
        std::fs::File::create(&path).unwrap();
        let config: ConnectionConfig = serde_json::from_value(serde_json::json!({
            "id":"shared-filter-fixture","name":"shared filter fixture","databaseType":"sqlite",
            "database": path,
        }))
        .unwrap();
        let driver = SqliteDriver::new();
        let handle = driver.connect(&config).await.unwrap();
        driver
            .execute(
                &handle,
                "CREATE TABLE fixture (id BIGINT PRIMARY KEY NOT NULL, note TEXT)",
            )
            .await
            .unwrap();
        driver
            .execute(
                &handle,
                "INSERT INTO fixture VALUES (9007199254740992,'skip'), (9007199254740993,'selected'), (9007199254740994,'O''Brien')",
            )
            .await
            .unwrap();
        let schema = driver
            .get_table_schema(&handle, "fixture", "main", None)
            .await
            .unwrap();
        let transfer = SourceFilter(fixture_filter());
        let sync = SyncSourceFilter(fixture_filter());
        transfer.validate(&schema).unwrap();
        sync.validate(&schema).unwrap();
        let column_type = |column: &str| {
            schema
                .columns
                .iter()
                .find(|c| c.name == column)
                .map(|c| c.data_type.clone())
        };
        let (transfer_sql, transfer_params) = transfer
            .build_where_typed('"', 1, column_type, |_, _| Ok("?".into()))
            .unwrap();
        let (sync_sql, sync_params) = sync
            .build_where_typed('"', 1, column_type, |_, _| Ok("?".into()))
            .unwrap();
        assert_eq!(transfer_sql, sync_sql);
        assert_eq!(
            transfer_sql.as_deref(),
            Some(r#"WHERE ("id" IN (?)) OR ("note" = ?)"#)
        );
        assert_eq!(transfer_params, sync_params);
        assert_eq!(
            sync_params,
            vec![
                Value::Integer(9_007_199_254_740_993),
                Value::String("O'Brien".into())
            ]
        );

        for (predicate, params) in [(transfer_sql, transfer_params), (sync_sql, sync_params)] {
            let query = format!("SELECT id FROM fixture {} ORDER BY id", predicate.unwrap());
            let rows = driver
                .query_with_params(&handle, &query, &params)
                .await
                .unwrap()
                .rows;
            assert_eq!(
                rows,
                vec![
                    vec![Some(Value::Integer(9_007_199_254_740_993))],
                    vec![Some(Value::Integer(9_007_199_254_740_994))],
                ],
            );
        }
        assert_eq!(
            driver
                .query(&handle, "SELECT id FROM fixture")
                .await
                .unwrap()
                .rows
                .len(),
            3
        );
        driver.disconnect(handle).await.unwrap();
    }

    /// Shared filter contract against either real server. All caller-supplied
    /// database names must first pass the disposable-fixture guard.
    async fn assert_remote_condition_roundtrip(
        driver: &dyn DatabaseDriver,
        handle: &datazen_driver_api::ConnectionHandle,
        database: &str,
        schema_name: Option<&str>,
        relation: &str,
    ) {
        // The table name is a fixed test identifier, never user input.
        driver
            .execute(
                handle,
                &format!(
                    "CREATE TABLE {relation} (id BIGINT PRIMARY KEY NOT NULL, note VARCHAR(64))"
                ),
            )
            .await
            .unwrap();
        driver.execute(handle, &format!(
            "INSERT INTO {relation} VALUES (9007199254740992,'skip'), (9007199254740993,'selected'), (9007199254740994,'O''Brien')"
        )).await.unwrap();
        let schema = driver
            .get_table_schema(handle, "dz_source_filter_fixture", database, schema_name)
            .await
            .unwrap();
        let transfer = SourceFilter(fixture_filter());
        let sync = SyncSourceFilter(fixture_filter());
        transfer.validate(&schema).unwrap();
        sync.validate(&schema).unwrap();
        let column_type = |column: &str| {
            schema
                .columns
                .iter()
                .find(|c| c.name == column)
                .map(|c| c.data_type.clone())
        };
        let (transfer_sql, transfer_params) = transfer
            .build_where_typed(driver.quote_char(), 1, column_type, |index, kind| {
                driver
                    .parameter_placeholder(index, kind)
                    .map_err(|e| TransferError::unsupported(e.to_string()))
            })
            .unwrap();
        let (sync_sql, sync_params) = sync
            .build_where_typed(driver.quote_char(), 1, column_type, |index, kind| {
                driver
                    .parameter_placeholder(index, kind)
                    .map_err(|e| DataSyncError::incompatible(e.to_string()))
            })
            .unwrap();
        assert_eq!(transfer_sql, sync_sql);
        assert_eq!(transfer_params, sync_params);
        assert_eq!(
            sync_params,
            vec![
                Value::Integer(9_007_199_254_740_993),
                Value::String("O'Brien".into())
            ]
        );
        for (predicate, params) in [(transfer_sql, transfer_params), (sync_sql, sync_params)] {
            let sql = predicate.unwrap();
            assert!(!sql.contains("O'Brien") && !sql.contains("9007199254740993"));
            let query = format!("SELECT id FROM {relation} {sql} ORDER BY id");
            let rows = driver
                .query_with_params(handle, &query, &params)
                .await
                .unwrap()
                .rows;
            assert_eq!(
                rows,
                vec![
                    // Both live server drivers deliberately preserve integers
                    // outside JS-safe range as their exact decimal string.
                    vec![Some(Value::String("9007199254740993".into()))],
                    vec![Some(Value::String("9007199254740994".into()))],
                ],
            );
        }
        assert_eq!(
            driver
                .query(handle, &format!("SELECT id FROM {relation}"))
                .await
                .unwrap()
                .rows
                .len(),
            3
        );
        driver
            .execute(handle, &format!("DROP TABLE {relation}"))
            .await
            .unwrap();
    }

    fn required(name: &str) -> String {
        std::env::var(name).unwrap_or_else(|_| panic!("disposable fixture requires {name}"))
    }

    #[tokio::test]
    #[ignore = "requires a fresh marker-verified loopback TEST_PG_* fixture"]
    async fn both_domains_bind_identical_filter_conditions_against_real_postgres() {
        use datazen_driver_postgres::PostgresDriver;
        let host = required("TEST_PG_HOST");
        let port: u16 = required("TEST_PG_PORT").parse().unwrap();
        let database = required("TEST_PG_DATABASE");
        assert_eq!(host, "127.0.0.1");
        assert_ne!(port, 0);
        assert!(database == "datazen_e2e" || database.starts_with("dz_fixture_"));
        let config: ConnectionConfig = serde_json::from_value(serde_json::json!({
            "id":"shared-pg-filter-fixture", "name":"disposable PostgreSQL filter fixture",
            "databaseType":"postgresql","host":host,"port":port,
            "username":required("TEST_PG_USER"),"password":required("TEST_PG_PASSWORD"),
            "database":database,"schema":"public","sslMode":"disable","connectionTimeout":5,"maxPoolSize":1
        })).unwrap();
        let driver = PostgresDriver::new();
        let handle = driver
            .connect(&config)
            .await
            .unwrap_or_else(|_| panic!("could not open disposable PostgreSQL fixture"));
        let marker = driver
            .query(&handle, "SELECT marker FROM public.rune_e2e_fixture")
            .await
            .unwrap_or_else(|_| panic!("missing disposable PostgreSQL marker"));
        assert_eq!(
            marker.rows,
            vec![vec![Some(Value::String("datazen-rune-disposable".into()))]]
        );
        assert_remote_condition_roundtrip(
            &driver,
            &handle,
            &database,
            Some("public"),
            "public.dz_source_filter_fixture",
        )
        .await;
        driver.disconnect(handle).await.unwrap();
    }

    #[tokio::test]
    #[ignore = "requires a fresh marker-verified loopback TEST_MYSQL_* Oracle MySQL fixture"]
    async fn both_domains_bind_identical_filter_conditions_against_real_mysql() {
        use datazen_driver_mysql::MysqlDriver;
        let host = required("TEST_MYSQL_HOST");
        let port: u16 = required("TEST_MYSQL_PORT").parse().unwrap();
        let database = required("TEST_MYSQL_DATABASE");
        assert_eq!(host, "127.0.0.1");
        assert_ne!(port, 0);
        assert!(database.starts_with("dz_fixture_mysql_"));
        let expected_marker = required("DATAZEN_MYSQL_E2E_MARKER");
        let config: ConnectionConfig = serde_json::from_value(serde_json::json!({
            "id":"shared-mysql-filter-fixture", "name":"disposable MySQL filter fixture",
            "databaseType":"mysql","host":host,"port":port,
            "username":required("TEST_MYSQL_USER"),"password":required("TEST_MYSQL_PASSWORD"),
            "database":database,"sslMode":"disable","connectionTimeout":5,"maxPoolSize":1
        }))
        .unwrap();
        let driver = MysqlDriver::new(false);
        let handle = driver
            .connect(&config)
            .await
            .unwrap_or_else(|_| panic!("could not open disposable MySQL fixture"));
        let marker = driver
            .query(
                &handle,
                "SELECT @@version_comment, marker FROM rune_e2e_fixture",
            )
            .await
            .unwrap_or_else(|_| panic!("missing disposable MySQL marker"));
        assert!(
            matches!(marker.rows.as_slice(), [row] if matches!(row.as_slice(), [Some(Value::String(version)), Some(Value::String(marker))] if version.contains("MySQL") && !version.contains("MariaDB") && marker == &expected_marker))
        );
        assert_remote_condition_roundtrip(
            &driver,
            &handle,
            &database,
            None,
            "dz_source_filter_fixture",
        )
        .await;
        driver.disconnect(handle).await.unwrap();
    }
}
