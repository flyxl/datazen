//! Shared selection-scope DTOs for Transfer and Sync.
//!
//! Validation and SQL remain domain-specific. Bounds retain exact JSON numbers
//! and strings at the IPC/profile boundary until source column types are known.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RecordsetBound {
    pub value: serde_json::Value,
    #[serde(default = "default_true")]
    pub inclusive: bool,
}

/// A bounded source selection, never a resumable checkpoint.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Recordset {
    /// Legacy scalar source column; each engine validates defaults and eligibility.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order_by: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<RecordsetBound>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<RecordsetBound>,
    /// Complete composite primary-key range; omitted on legacy scalar profiles.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tuple_range: Option<RecordsetTupleRange>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RecordsetTupleRange {
    /// Must match the complete source primary key in declared order.
    pub columns: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<RecordsetTupleBound>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<RecordsetTupleBound>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RecordsetTupleBound {
    pub values: Vec<serde_json::Value>,
    #[serde(default = "default_true")]
    pub inclusive: bool,
}

fn default_true() -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCALAR: &str =
        r#"{"orderBy":"id","start":{"value":9007199254740993,"inclusive":false},"limit":10}"#;
    const TUPLE: &str = r#"{"tupleRange":{"columns":["tenant","id"],"start":{"values":["0001",9007199254740993],"inclusive":true}}}"#;

    #[test]
    fn scalar_and_tuple_profiles_keep_wire_order_and_exact_numbers() {
        for json in [SCALAR, TUPLE, r#"{"limit":18446744073709551615}"#] {
            let decoded: Recordset = serde_json::from_str(json).unwrap();
            assert_eq!(serde_json::to_string(&decoded).unwrap(), json);
        }
    }

    #[test]
    fn optional_fields_and_inclusive_defaults_keep_legacy_behavior() {
        let scalar: Recordset = serde_json::from_str(
            r#"{"orderBy":null,"start":{"value":"001"},"end":null,"tupleRange":null,"limit":null}"#,
        )
        .unwrap();
        assert_eq!(
            serde_json::to_string(&scalar).unwrap(),
            r#"{"start":{"value":"001","inclusive":true}}"#
        );
        let tuple: Recordset = serde_json::from_str(
            r#"{"tupleRange":{"columns":["a","b"],"start":null,"end":{"values":[1,2]}}}"#,
        )
        .unwrap();
        assert_eq!(
            serde_json::to_string(&tuple).unwrap(),
            r#"{"tupleRange":{"columns":["a","b"],"end":{"values":[1,2],"inclusive":true}}}"#
        );
    }

    #[test]
    fn unknown_fields_remain_rejected_at_each_level() {
        for json in [
            r#"{"unknown":true}"#,
            r#"{"start":{"value":1,"unknown":true}}"#,
            r#"{"tupleRange":{"columns":["a","b"],"unknown":true}}"#,
            r#"{"tupleRange":{"columns":["a","b"],"start":{"values":[1,2],"unknown":true}}}"#,
        ] {
            assert!(serde_json::from_str::<Recordset>(json).is_err(), "{json}");
        }
    }

    #[cfg(all(feature = "data_sync", feature = "data_transfer"))]
    #[tokio::test]
    async fn both_engines_bind_the_same_legacy_range_against_real_rows() {
        use crate::migration::{
            data_sync::SyncSourceFilter, data_transfer::recordset::build_source_scope_for_driver,
        };
        use datazen_driver_api::{ConnectionConfig, DatabaseDriver, Value};
        use datazen_driver_sqlite::SqliteDriver;

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("scope.sqlite");
        std::fs::File::create(&path).unwrap();
        let config: ConnectionConfig = serde_json::from_value(serde_json::json!({
            "id": "common-recordset-test",
            "name": "common recordset fixture",
            "databaseType": "sqlite",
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
                "INSERT INTO fixture VALUES (9007199254740992, 'below'), (9007199254740993, 'selected'), (9007199254740994, 'above')",
            )
            .await
            .unwrap();
        let schema = driver
            .get_table_schema(&handle, "fixture", "main", None)
            .await
            .unwrap();
        let recordset: Recordset = serde_json::from_str(
            r#"{"orderBy":"id","start":{"value":9007199254740993},"end":{"value":9007199254740994,"inclusive":false},"limit":1}"#,
        )
        .unwrap();
        let scope =
            build_source_scope_for_driver(&schema, None, Some(&recordset), &driver).unwrap();
        let mut transfer_sql = "SELECT id, note FROM fixture".to_owned();
        scope.append_to(&mut transfer_sql);
        let transfer_rows = driver
            .query_with_params(&handle, &transfer_sql, &scope.params)
            .await
            .unwrap()
            .rows;

        let filter = SyncSourceFilter(serde_json::json!({"recordset": recordset}));
        filter.validate(&schema).unwrap();
        let (predicate, mut params) = filter
            .build_where_typed(
                driver.quote_char(),
                1,
                |column| {
                    schema
                        .columns
                        .iter()
                        .find(|candidate| candidate.name == column)
                        .map(|candidate| candidate.data_type.clone())
                },
                |_, _| Ok("?".into()),
            )
            .unwrap();
        let limit = filter.recordset_limit(&schema).unwrap().unwrap();
        params.push(Value::Integer(i64::try_from(limit).unwrap()));
        let sync_sql = format!(
            "SELECT id, note FROM fixture {} ORDER BY id ASC LIMIT ?",
            predicate.unwrap()
        );
        let sync_rows = driver
            .query_with_params(&handle, &sync_sql, &params)
            .await
            .unwrap()
            .rows;
        let expected = vec![vec![
            Some(Value::Integer(9_007_199_254_740_993)),
            Some(Value::String("selected".into())),
        ]];
        assert_eq!(transfer_rows, expected);
        assert_eq!(sync_rows, expected);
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

    #[cfg(all(feature = "data_sync", feature = "data_transfer"))]
    #[test]
    fn historical_public_names_are_interchangeable_without_conversion() {
        use crate::migration::{data_sync as sync, data_transfer as transfer};

        let scalar: transfer::TransferRecordset = serde_json::from_str(SCALAR).unwrap();
        let scalar: sync::SyncRecordset = scalar;
        assert_eq!(serde_json::to_string(&scalar).unwrap(), SCALAR);
        let bound: transfer::TransferRecordsetBound = scalar.start.unwrap();
        assert_eq!(bound.value.as_u64(), Some(9_007_199_254_740_993));

        let tuple: sync::SyncRecordset = serde_json::from_str(TUPLE).unwrap();
        let tuple: transfer::TransferRecordset = tuple;
        assert_eq!(serde_json::to_string(&tuple).unwrap(), TUPLE);
        let range: sync::SyncRecordsetTupleRange = tuple.tuple_range.unwrap();
        let start: transfer::TransferRecordsetTupleBound = range.start.unwrap();
        let start: sync::SyncRecordsetTupleBound = start;
        assert_eq!(start.values[1].as_u64(), Some(9_007_199_254_740_993));
        let _: transfer::TransferRecordsetTupleRange = RecordsetTupleRange {
            columns: range.columns,
            start: Some(start),
            end: range.end,
        };
    }
}
