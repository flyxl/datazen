use super::*;
use crate::export::{run_zip_export, StreamFormatter, VerifiedSqlUpdateSource};
use datazen_driver_api::{ColumnSchema, SqlTarget, TableSchema};

const DATABASE: &str = "fixture-db";
const SCHEMA: &str = "authorized-schema";
const FILTERED_SQL: &str =
    "SELECT \"id\", \"name\" FROM \"authorized-schema\".\"users\" WHERE id = 1";

fn table_schema(name: &str, columns: &[ColumnInfo], keys: &[&str]) -> TableSchema {
    TableSchema {
        table_name: name.to_owned(),
        columns: columns
            .iter()
            .map(|col| ColumnSchema {
                name: col.name.clone(),
                data_type: col.data_type.clone(),
                nullable: col.nullable,
                default_value: None,
                comment: None,
                is_primary_key: keys.contains(&col.name.as_str()),
                is_auto_increment: false,
            })
            .collect(),
        primary_keys: keys.iter().map(|key| (*key).to_owned()).collect(),
        indexes: vec![],
        foreign_keys: vec![],
        check_constraints: vec![],
        table_options: Default::default(),
    }
}

struct VerifiedUpdateSource {
    stream: StubSource,
    schemas: Vec<TableSchema>,
    filtered: Option<&'static str>,
    after_stream: Option<TableSchema>,
}

impl VerifiedUpdateSource {
    fn new(name: &str, schema_columns: &[ColumnInfo], keys: &[&str], stream: StubSource) -> Self {
        Self {
            stream,
            schemas: vec![table_schema(name, schema_columns, keys)],
            filtered: None,
            after_stream: None,
        }
    }
}

#[async_trait::async_trait]
impl ExportSource for VerifiedUpdateSource {
    async fn resolve_source(
        &self,
        session_id: &str,
    ) -> Result<(Arc<dyn DatabaseDriver>, bool, bool), ExportError> {
        self.stream.resolve_source(session_id).await
    }

    async fn verified_sql_update_source(
        &self,
        session_id: &str,
        table: &TableExportInput,
        target: SqlTarget<'_>,
    ) -> Result<VerifiedSqlUpdateSource, ExportError> {
        let source_verified = match &table.source {
            TableDataSource::Table => true,
            TableDataSource::Sql { sql } => self.filtered == Some(sql.as_str()),
        };
        if session_id != "s"
            || target.database != Some(DATABASE)
            || target.schema != Some(SCHEMA)
            || !source_verified
        {
            return Err(ExportError::Validation(
                "Unverified fixture export target.".into(),
            ));
        }
        let relation_sql = format!(
            "{}.{}",
            self.stream.driver.quote_ident(SCHEMA),
            self.stream.driver.quote_ident(&table.table_name)
        );
        if let Some(after) = &self.after_stream {
            if after.table_name == table.table_name
                && self.stream.stream_calls.load(Ordering::Relaxed) > 0
            {
                return Ok(VerifiedSqlUpdateSource {
                    schema: after.clone(),
                    relation_sql,
                });
            }
        }
        self.schemas
            .iter()
            .find(|schema| schema.table_name == table.table_name)
            .cloned()
            .map(|schema| VerifiedSqlUpdateSource {
                schema,
                relation_sql,
            })
            .ok_or_else(|| ExportError::Validation("Unverified fixture table.".into()))
    }

    async fn stream_verified_table_read(
        &self,
        session_id: &str,
        read: datazen_driver_api::verified_table_read::VerifiedTableRead<'_>,
        callback: QueryStreamCallback,
    ) -> Result<(), ExportError> {
        self.stream
            .stream_query(session_id, read.sql, read.target, callback)
            .await
    }

    async fn stream_query(
        &self,
        session_id: &str,
        sql: &str,
        target: SqlTarget<'_>,
        callback: QueryStreamCallback,
    ) -> Result<(), ExportError> {
        self.stream
            .stream_query(session_id, sql, target, callback)
            .await
    }
}

fn verified_request(items: Vec<TableExportInput>) -> ExportTablesRequest {
    let mut req = request(ExportMode::DataOnly, DataFormat::SqlUpdate, items);
    req.database = Some(DATABASE.into());
    req.schema = Some(SCHEMA.into());
    req
}

async fn write_update(
    source: &dyn ExportSource,
    req: &ExportTablesRequest,
    path: &std::path::Path,
) -> Result<u64, ExportError> {
    write_data_file(
        &NoopEvents,
        source,
        req,
        &req.tables[0],
        DataFormat::SqlUpdate,
        None,
        path,
        &CancelToken::new(),
    )
    .await
}

fn verified_single_key() -> VerifiedUpdateSource {
    VerifiedUpdateSource::new(
        "users",
        &two_cols(),
        &["id"],
        StubSource::new(false, false, two_cols(), two_rows()),
    )
}

#[tokio::test]
async fn write_data_file_sql_update_uses_primary_key() {
    let item: TableExportInput =
        serde_json::from_value(serde_json::json!({"tableName":"users","primaryKey":"id"})).unwrap();
    assert_eq!(item.primary_key.as_deref(), Some("id"));
    let req = verified_request(vec![item]);
    let source = verified_single_key();
    let dest = temp_file("out.sql");
    assert_eq!(write_update(&source, &req, &dest).await.unwrap(), 2);
    assert_eq!(std::fs::read_to_string(&dest).unwrap(),
        "BEGIN;\nUPDATE \"users\" SET \"name\" = CAST(X'61' AS TEXT) WHERE \"id\" = 1;\nUPDATE \"users\" SET \"name\" = NULL WHERE \"id\" = 2;\nCOMMIT;\n");
    assert_eq!(
        *source.stream.streamed_sql.lock().unwrap(),
        vec!["SELECT \"id\", \"name\" FROM \"authorized-schema\".\"users\"".to_owned()]
    );
    assert_eq!(
        *source.stream.streamed_targets.lock().unwrap(),
        vec![(Some(DATABASE.into()), Some(SCHEMA.into()))]
    );
    let _ = std::fs::remove_dir_all(dest.parent().unwrap());
}

#[tokio::test]
async fn write_data_file_sql_update_refuses_unverified_first_column_fallback() {
    for hint in [None, Some("id".to_owned())] {
        let mut item = table_item(
            "users",
            TableDataSource::Sql {
                sql: "SELECT 1".into(),
            },
        );
        item.primary_key = hint;
        let req = verified_request(vec![item]);
        let source = StubSource::new(false, false, two_cols(), two_rows());
        let dest = temp_file("out.sql");
        let err = write_update(&source, &req, &dest).await.unwrap_err();
        assert!(
            matches!(err, ExportError::Validation(ref text) if text.contains("verified primary-key metadata"))
        );
        assert_eq!(source.stream_calls.load(Ordering::Relaxed), 0);
        assert!(!dest.exists());
        let _ = std::fs::remove_dir_all(dest.parent().unwrap());
    }
}

#[tokio::test]
async fn write_data_file_sql_update_single_column_is_rejected() {
    let req = verified_request(vec![table_item("only_id", TableDataSource::Table)]);
    let source = VerifiedUpdateSource::new(
        "only_id",
        &[col("id", "int4")],
        &["id"],
        StubSource::new(
            false,
            false,
            vec![col("id", "int4")],
            vec![vec![Some(Value::Integer(1))]],
        ),
    );
    let dest = temp_file("out.sql");
    let err = write_update(&source, &req, &dest).await.unwrap_err();
    assert!(matches!(err, ExportError::Validation(ref text) if text.contains("non-key column")));
    assert_eq!(source.stream.stream_calls.load(Ordering::Relaxed), 0);
    assert!(!dest.exists());
    let _ = std::fs::remove_dir_all(dest.parent().unwrap());
}

#[tokio::test]
async fn write_data_file_sql_update_sqlserver_transaction_header() {
    let mut item = table_item("users", TableDataSource::Table);
    item.primary_key = Some("id".into());
    let mut req = verified_request(vec![item]);
    req.database_type = Some("sqlserver".into());
    let source = verified_single_key();
    let dest = temp_file("out.sql");
    write_update(&source, &req, &dest).await.unwrap();
    let text = std::fs::read_to_string(&dest).unwrap();
    assert!(text.starts_with("BEGIN TRANSACTION;\n"), "{text}");
    assert!(text.ends_with("COMMIT;\n"), "{text}");
    let _ = std::fs::remove_dir_all(dest.parent().unwrap());
}

fn compound_columns() -> Vec<ColumnInfo> {
    vec![
        col("payload", "text"),
        col("tenant", "int4"),
        col("item", "text"),
    ]
}

#[tokio::test]
async fn full_compound_key_is_always_in_where_not_set_in_projected_order() {
    let mut item = table_item("compound", TableDataSource::Table);
    item.primary_key = Some("tenant".into()); // old hint must not truncate the key
    item.columns = vec!["payload".into(), "item".into(), "tenant".into()];
    let req = verified_request(vec![item]);
    let source = VerifiedUpdateSource::new(
        "compound",
        &compound_columns(),
        &["tenant", "item"],
        StubSource::new(
            false,
            false,
            vec![
                col("payload", "text"),
                col("item", "text"),
                col("tenant", "int4"),
            ],
            vec![
                vec![
                    Some(Value::String("p".into())),
                    Some(Value::String("x".into())),
                    Some(Value::Integer(1)),
                ],
                vec![
                    Some(Value::Null),
                    Some(Value::String("y".into())),
                    Some(Value::Integer(1)),
                ],
            ],
        ),
    );
    let dest = temp_file("out.sql");
    assert_eq!(write_update(&source, &req, &dest).await.unwrap(), 2);
    assert_eq!(std::fs::read_to_string(&dest).unwrap(),
        "BEGIN;\nUPDATE \"compound\" SET \"payload\" = CAST(X'70' AS TEXT) WHERE \"tenant\" = 1 AND \"item\" = CAST(X'78' AS TEXT);\nUPDATE \"compound\" SET \"payload\" = NULL WHERE \"tenant\" = 1 AND \"item\" = CAST(X'79' AS TEXT);\nCOMMIT;\n");
    let _ = std::fs::remove_dir_all(dest.parent().unwrap());
}

#[tokio::test]
async fn partial_duplicate_unknown_and_missing_keys_refuse_before_output() {
    let cases: &[(&[&str], &[&str], Option<&str>, &str)] = &[
        (
            &["tenant", "item"],
            &["payload", "tenant"],
            None,
            "every primary-key",
        ),
        (
            &["tenant", "item"],
            &["payload", "item"],
            None,
            "every primary-key",
        ),
        (&["tenant", "item"], &["tenant", "item"], None, "non-key"),
        (
            &["tenant", "item"],
            &["payload", "tenant", "item", "payload"],
            None,
            "unambiguous selected",
        ),
        (
            &["tenant", "item"],
            &["payload", "tenant", "unknown"],
            None,
            "unambiguous selected",
        ),
        (
            &["tenant", "item"],
            &[],
            Some("payload"),
            "key no longer matches",
        ),
        (&[], &[], None, "verified primary key"),
        (
            &["tenant", "missing"],
            &[],
            None,
            "primary-key metadata disagrees",
        ),
        (&["tenant", "tenant"], &[], None, "unambiguous primary key"),
    ];
    for (keys, selected, hint, reason) in cases {
        let mut item = table_item("compound", TableDataSource::Table);
        item.columns = selected.iter().map(|name| (*name).to_owned()).collect();
        item.primary_key = hint.map(str::to_owned);
        let req = verified_request(vec![item]);
        let source = VerifiedUpdateSource::new(
            "compound",
            &compound_columns(),
            keys,
            StubSource::new(false, false, compound_columns(), vec![]),
        );
        let dest = temp_file("out.sql");
        let error = write_update(&source, &req, &dest).await.unwrap_err();
        assert!(
            matches!(error, ExportError::Validation(ref message) if message.contains(*reason)),
            "{error:?}"
        );
        assert_eq!(source.stream.stream_calls.load(Ordering::Relaxed), 0);
        assert!(!dest.exists());
        let _ = std::fs::remove_dir_all(dest.parent().unwrap());
    }
}

#[tokio::test]
async fn exact_filtered_source_can_use_verified_key_arbitrary_sql_cannot() {
    let mut source = verified_single_key();
    source.filtered = Some(FILTERED_SQL);
    let req = verified_request(vec![table_item(
        "users",
        TableDataSource::Sql {
            sql: FILTERED_SQL.into(),
        },
    )]);
    let dest = temp_file("out.sql");
    write_update(&source, &req, &dest).await.unwrap();
    assert_eq!(
        *source.stream.streamed_sql.lock().unwrap(),
        vec![FILTERED_SQL.to_owned()]
    );
    let _ = std::fs::remove_dir_all(dest.parent().unwrap());
    let req = verified_request(vec![table_item(
        "users",
        TableDataSource::Sql {
            sql: "SELECT id, name FROM decoy".into(),
        },
    )]);
    let dest = temp_file("out.sql");
    assert!(write_update(&source, &req, &dest).await.is_err());
    assert_eq!(source.stream.stream_calls.load(Ordering::Relaxed), 1);
    assert!(!dest.exists());
    let _ = std::fs::remove_dir_all(dest.parent().unwrap());
    for bad in [
        "SELECT id,name FROM users",
        "SELECT \"id\",\"name\" FROM \"authorized-schema\".users",
        "SELECT id AS \"id\",\"name\" FROM \"authorized-schema\".\"users\"",
        "SELECT id,name FROM \"decoy-schema\".\"users\"",
        "SELECT name AS id,name FROM \"authorized-schema\".\"users\"",
        "SELECT id,name FROM \"authorized-schema\".\"users\"()",
        "WITH users AS (SELECT id,name FROM decoy) SELECT id,name FROM \"authorized-schema\".\"users\"",
        "SELECT id,name INTO replacement FROM \"authorized-schema\".\"users\"",
        "SELECT id,name FROM \"authorized-schema\".\"users\" WHERE EXISTS (SELECT 1 FROM decoy)",
        "SELECT id,name FROM \"authorized-schema\".\"users\" WHERE side_effect()",
    ] {
        source.filtered = Some(bad);
        let req = verified_request(vec![table_item(
            "users",
            TableDataSource::Sql { sql: bad.into() },
        )]);
        let dest = temp_file("out.sql");
        let error = write_update(&source, &req, &dest).await.unwrap_err();
        assert!(
            matches!(error, ExportError::Validation(ref msg) if msg.contains("verified qualified table"))
        );
        assert_eq!(source.stream.stream_calls.load(Ordering::Relaxed), 1);
        assert!(!dest.exists());
        let _ = std::fs::remove_dir_all(dest.parent().unwrap());
    }
}

#[tokio::test]
async fn mismatched_or_absent_stream_header_and_unsafe_rows_refuse() {
    let req = verified_request(vec![table_item("users", TableDataSource::Table)]);
    let mut missing_header = StubSource::new(false, false, two_cols(), two_rows());
    missing_header.emit_start = false;
    let cases = [
        (
            StubSource::new(
                false,
                false,
                vec![col("name", "text"), col("id", "int4")],
                two_rows(),
            ),
            "statement columns",
        ),
        (missing_header, "without verified statement columns"),
        (
            StubSource::new(
                false,
                false,
                two_cols(),
                vec![vec![Some(Value::Integer(1))]],
            ),
            "missing verified columns",
        ),
        (
            StubSource::new(
                false,
                false,
                two_cols(),
                vec![vec![None, Some(Value::String("a".into()))]],
            ),
            "non-NULL primary-key",
        ),
        (
            StubSource::new(
                false,
                false,
                two_cols(),
                vec![vec![Some(Value::Null), Some(Value::String("a".into()))]],
            ),
            "non-NULL primary-key",
        ),
        (
            StubSource::new(
                false,
                false,
                two_cols(),
                vec![vec![Some(Value::Integer(1)), None]],
            ),
            "every selected cell",
        ),
    ];
    for (stream, reason) in cases {
        let source = VerifiedUpdateSource::new("users", &two_cols(), &["id"], stream);
        let staging = temp_file("unpublished.sql");
        let error = write_update(&source, &req, &staging).await.unwrap_err();
        assert!(
            matches!(error, ExportError::Validation(ref msg) if msg.contains(reason)),
            "{error:?}"
        );
        assert!(
            !staging.exists(),
            "failed verified output must not be published"
        );
        std::fs::write(&staging, b"existing destination").unwrap();
        assert!(write_update(&source, &req, &staging).await.is_err());
        assert_eq!(std::fs::read(&staging).unwrap(), b"existing destination");
        let _ = std::fs::remove_dir_all(staging.parent().unwrap());
    }
}

#[tokio::test]
async fn verified_empty_table_has_complete_transaction_and_no_update() {
    let req = verified_request(vec![table_item("users", TableDataSource::Table)]);
    let source = VerifiedUpdateSource::new(
        "users",
        &two_cols(),
        &["id"],
        StubSource::new(false, false, two_cols(), vec![]),
    );
    let dest = temp_file("out.sql");
    assert_eq!(write_update(&source, &req, &dest).await.unwrap(), 0);
    assert_eq!(std::fs::read_to_string(&dest).unwrap(), "BEGIN;\nCOMMIT;\n");
    let _ = std::fs::remove_dir_all(dest.parent().unwrap());
}

#[tokio::test]
async fn batch_with_a_table_without_primary_key_never_assembles_a_zip() {
    let mut req = verified_request(vec![
        table_item("users", TableDataSource::Table),
        table_item("no_key", TableDataSource::Table),
    ]);
    req.output_mode = OutputMode::Zip;
    let mut source = verified_single_key();
    source
        .schemas
        .push(table_schema("no_key", &two_cols(), &[]));
    let (plans, zipped) = prepare_export(&req).unwrap();
    assert!(zipped);
    let dest = temp_file("out.zip");
    let result = run_zip_export(
        &NoopEvents,
        &source,
        &req,
        &plans,
        &dest,
        &CancelToken::new(),
    )
    .await;
    assert!(
        matches!(result, Err(ExportError::Validation(ref msg)) if msg.contains("verified primary key"))
    );
    assert_eq!(source.stream.stream_calls.load(Ordering::Relaxed), 1);
    assert!(!dest.exists());
    let _ = std::fs::remove_dir_all(dest.parent().unwrap());
}

#[test]
fn direct_sql_update_formatter_without_verified_projection_refuses() {
    let mut formatter =
        StreamFormatter::new(DataFormat::SqlUpdate, "users".into(), None, test_driver());
    let names = vec!["id".into(), "name".into()];
    assert!(formatter.rows(&two_rows(), &names).is_err());
}

#[test]
fn strict_stream_rejects_repeated_truncated_or_late_events() {
    use crate::export::sql_update::SqlUpdateStream;
    let columns = std::sync::Mutex::new(vec!["id".to_owned(), "name".to_owned()]);
    let start = || QueryStreamEvent::StatementStart {
        index: 0,
        sql: "SELECT id,name FROM users".into(),
        columns: two_cols(),
    };
    let end = |truncated| QueryStreamEvent::StatementEnd {
        index: 0,
        rows_affected: Some(0),
        execution_time_ms: 0,
        truncated,
    };
    let done = || QueryStreamEvent::Done { total_time_ms: 0 };
    let rows = || QueryStreamEvent::Rows {
        index: 0,
        rows: two_rows(),
    };
    for events in [
        vec![start(), start()],
        vec![start(), end(true)],
        vec![start(), end(false), rows()],
        vec![start(), rows(), done()],
        vec![start(), end(false), done(), rows()],
    ] {
        let witness = SqlUpdateStream::default();
        let error = std::sync::Mutex::new(None);
        let mut refused = false;
        for event in events {
            if witness.admit_event(&event, &columns, &error).is_none() {
                refused = true;
            }
        }
        assert!(refused);
        assert!(error.lock().unwrap().is_some());
    }
    let witness = SqlUpdateStream::default();
    let error = std::sync::Mutex::new(None);
    assert!(witness.admit_event(&start(), &columns, &error).is_some());
    assert!(!witness.complete());
    assert!(witness.admit_event(&rows(), &columns, &error).is_some());
    assert!(witness.admit_event(&end(false), &columns, &error).is_some());
    assert!(witness.complete());
    assert!(witness.admit_event(&done(), &columns, &error).is_some());
    assert!(witness.admit_event(&done(), &columns, &error).is_some());
    assert!(error.lock().unwrap().is_none());
}

#[tokio::test]
async fn inconsistent_primary_key_flags_refuse_before_any_stream_or_output() {
    let req = verified_request(vec![table_item("compound", TableDataSource::Table)]);
    let mut source = VerifiedUpdateSource::new(
        "compound",
        &compound_columns(),
        &["tenant", "item"],
        StubSource::new(false, false, compound_columns(), vec![]),
    );
    source.schemas[0].primary_keys.pop(); // real column flags still report the complete compound key
    let dest = temp_file("out.sql");
    let error = write_update(&source, &req, &dest).await.unwrap_err();
    assert!(
        matches!(error, ExportError::Validation(ref msg) if msg.contains("primary-key metadata disagrees"))
    );
    assert_eq!(source.stream.stream_calls.load(Ordering::Relaxed), 0);
    assert!(!dest.exists());
    let _ = std::fs::remove_dir_all(dest.parent().unwrap());
}

#[tokio::test]
async fn changed_key_or_same_name_column_type_after_stream_never_assembles_output() {
    let mut req = verified_request(vec![table_item("users", TableDataSource::Table)]);
    req.output_mode = OutputMode::Zip;
    let (plans, zipped) = prepare_export(&req).unwrap();
    assert!(zipped);
    for after in [
        table_schema("users", &two_cols(), &["name"]),
        table_schema("users", &[col("id", "text"), col("name", "text")], &["id"]),
    ] {
        let mut source = verified_single_key();
        source.after_stream = Some(after);
        let dest = temp_file("out.zip");
        let result = run_zip_export(
            &NoopEvents,
            &source,
            &req,
            &plans,
            &dest,
            &CancelToken::new(),
        )
        .await;
        assert!(
            matches!(result, Err(ExportError::Validation(ref msg)) if msg.contains("schema changed during export"))
        );
        assert_eq!(source.stream.stream_calls.load(Ordering::Relaxed), 1);
        assert!(!dest.exists());
        let _ = std::fs::remove_dir_all(dest.parent().unwrap());
    }
}

#[test]
fn portable_sql_update_batch_refuses_same_table_name_across_schemas_only() {
    let mut left = table_item("users", TableDataSource::Table);
    left.schema = Some("left".into());
    let mut right = table_item("users", TableDataSource::Table);
    right.schema = Some("right".into());
    let mut req = verified_request(vec![left, right]);
    req.output_mode = OutputMode::Single;
    assert!(!crate::export::export_uses_zip(&req));
    assert!(
        matches!(prepare_export(&req), Err(ExportError::Validation(ref msg)) if msg.contains("distinct table names"))
    );
    req.tables[1].table_name = "Users".into();
    assert!(
        matches!(prepare_export(&req), Err(ExportError::Validation(ref msg)) if msg.contains("distinct table names"))
    );
    req.tables[1].table_name = "different".into();
    assert!(!prepare_export(&req).unwrap().1);
    req.output_mode = OutputMode::Zip;
    req.tables[1].table_name = "users".into();
    let (separate, zipped) = prepare_export(&req).unwrap();
    assert!(zipped);
    assert_eq!(
        separate.iter().map(|plan| plan.filename()).collect::<Vec<_>>(),
        ["users.sql", "users.1.sql"]
    );
    req.tables[1].table_name = "Users".into();
    assert!(prepare_export(&req).unwrap().1);
    req.data_format = DataFormat::Csv;
    assert!(prepare_export(&req).is_ok());
}

#[tokio::test]
async fn explicitly_unstable_relation_does_not_authorize_sql_update_from_parent_key() {
    let req = verified_request(vec![table_item("users", TableDataSource::Table)]);
    let mut source = verified_single_key();
    source.schemas[0].table_options.supports_consistent_snapshot = Some(false);
    let dest = temp_file("out.sql");
    let error = write_update(&source, &req, &dest).await.unwrap_err();
    assert!(
        matches!(error, ExportError::Validation(ref msg) if msg.contains("verified stable table"))
    );
    assert_eq!(source.stream.stream_calls.load(Ordering::Relaxed), 0);
    assert!(!dest.exists());
    let _ = std::fs::remove_dir_all(dest.parent().unwrap());
}
