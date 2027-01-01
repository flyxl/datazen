use super::*;

// --- write_data_file end to end ----------------------------------------

#[tokio::test]
async fn write_data_file_sql_source_writes_csv() {
    let req = request(
        ExportMode::DataOnly,
        DataFormat::Csv,
        vec![table_item(
            "filtered",
            TableDataSource::Sql {
                sql: "SELECT id, name FROM users WHERE id > 1".into(),
            },
        )],
    );
    let source = StubSource::new(false, false, two_cols(), two_rows());
    let dest = temp_file("out.csv");
    let n = write_data_file(
        &NoopEvents,
        &source,
        &req,
        &req.tables[0],
        DataFormat::Csv,
        None,
        &dest,
        &CancelToken::new(),
    )
    .await
    .unwrap();
    assert_eq!(n, 2);
    assert_eq!(
        *source.streamed_sql.lock().unwrap(),
        vec!["SELECT id, name FROM users WHERE id > 1".to_string()]
    );
    assert_eq!(
        std::fs::read_to_string(&dest).unwrap(),
        "id,name\n1,a\n2,\n"
    );
    let _ = std::fs::remove_dir_all(dest.parent().unwrap());
}

// --- CSV formula-injection guard parity (issue 2) ----------------------
//
// Shared fixture with the JS parity tests
// (`packages/frontend/src/lib/__tests__/exportFormat.test.ts` and
// `packages/frontend/src/platform/__tests__/blobTablesExporter.test.ts`):
// the same rows must produce byte-identical CSV in all three paths
// (modulo the in-memory formatter's missing trailing newline — see
// the JS test). Desktop CSV bytes change on purpose here: cells
// starting with `=`, `+`, `-` or `@` are now quoted (security fix,
// not a regression).

fn formula_guard_cols() -> Vec<ColumnInfo> {
    vec![col("v", "text")]
}

fn formula_guard_rows() -> Vec<Vec<Option<Value>>> {
    vec![
        vec![Some(Value::String("=SUM(A1:B2)".into()))],
        vec![Some(Value::String("+2+2".into()))],
        vec![Some(Value::String("-x".into()))],
        vec![Some(Value::String("@user".into()))],
        vec![Some(Value::Integer(-5))],
        vec![Some(Value::String("=a,b".into()))],
        vec![Some(Value::String("say \"hi\"".into()))],
        vec![Some(Value::String("line1\nline2".into()))],
        vec![Some(Value::String("plain".into()))],
        vec![Some(Value::Integer(5))],
    ]
}

const FORMULA_GUARD_CSV: &str = "v\n\"=SUM(A1:B2)\"\n\"+2+2\"\n\"-x\"\n\"@user\"\n\"-5\"\n\"=a,b\"\n\"say \"\"hi\"\"\"\n\"line1\nline2\"\nplain\n5\n";

#[test]
fn apply_csv_formula_guard_quotes_formula_prefixes_only() {
    let guard = crate::export::apply_csv_formula_guard;
    assert_eq!(guard("=SUM(A1)"), "\"=SUM(A1)\"");
    assert_eq!(guard("+2+2"), "\"+2+2\"");
    assert_eq!(guard("-x"), "\"-x\"");
    assert_eq!(guard("@user"), "\"@user\"");
    // Negative numbers keep the quoting the rule gives them
    // (deliberate, matching the web exporter byte for byte).
    assert_eq!(guard("-5"), "\"-5\"");
    // Already-quoted values (delimiter / quote / line break inside)
    // start with `"` and are left alone — no double wrap.
    assert_eq!(guard("\"=a,b\""), "\"=a,b\"");
    assert_eq!(guard("\"say \"\"hi\"\"\""), "\"say \"\"hi\"\"\"");
    assert_eq!(guard("\"line1\nline2\""), "\"line1\nline2\"");
    // Plain text, plain numbers and empty cells are untouched.
    assert_eq!(guard("plain"), "plain");
    assert_eq!(guard("5"), "5");
    assert_eq!(guard(""), "");
}

#[test]
fn stream_formatter_csv_applies_formula_guard() {
    let mut formatter =
        crate::export::StreamFormatter::new(DataFormat::Csv, "t".into(), None, test_driver());
    let columns = vec!["v".to_string()];
    let mut out = formatter.header(&columns);
    out.push_str(&formatter.rows(&formula_guard_rows(), &columns).unwrap());
    assert_eq!(out, FORMULA_GUARD_CSV);
    // The header branch guards too: a column name starting with `=`
    // is quoted instead of reaching the spreadsheet as a formula.
    let mut formatter =
        crate::export::StreamFormatter::new(DataFormat::Csv, "t".into(), None, test_driver());
    assert_eq!(formatter.header(&["=note".to_string()]), "\"=note\"\n");
}

#[tokio::test]
async fn write_data_file_sql_source_applies_csv_formula_guard() {
    let req = request(
        ExportMode::DataOnly,
        DataFormat::Csv,
        vec![table_item(
            "filtered",
            TableDataSource::Sql {
                sql: "SELECT v FROM t".into(),
            },
        )],
    );
    let source = StubSource::new(false, false, formula_guard_cols(), formula_guard_rows());
    let dest = temp_file("out.csv");
    let n = write_data_file(
        &NoopEvents,
        &source,
        &req,
        &req.tables[0],
        DataFormat::Csv,
        None,
        &dest,
        &CancelToken::new(),
    )
    .await
    .unwrap();
    assert_eq!(n, 10);
    assert_eq!(std::fs::read_to_string(&dest).unwrap(), FORMULA_GUARD_CSV);
    let _ = std::fs::remove_dir_all(dest.parent().unwrap());
}

#[tokio::test]
async fn write_data_file_sql_source_writes_json() {
    // The JSON write path used to be covered by a provided-source
    // test; the same rows now come from the stub backend over SQL.
    let req = request(
        ExportMode::DataOnly,
        DataFormat::Json,
        vec![table_item(
            "filtered",
            TableDataSource::Sql {
                sql: "SELECT id, name FROM users WHERE id > 1".into(),
            },
        )],
    );
    let source = StubSource::new(false, false, two_cols(), two_rows());
    let dest = temp_file("out.json");
    let n = write_data_file(
        &NoopEvents,
        &source,
        &req,
        &req.tables[0],
        DataFormat::Json,
        None,
        &dest,
        &CancelToken::new(),
    )
    .await
    .unwrap();
    assert_eq!(n, 2);
    assert_eq!(
        *source.streamed_sql.lock().unwrap(),
        vec!["SELECT id, name FROM users WHERE id > 1".to_string()]
    );
    let parsed: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&dest).unwrap()).unwrap();
    assert_eq!(
        parsed,
        serde_json::json!([{ "id": 1, "name": "a" }, { "id": 2, "name": null }])
    );
    let _ = std::fs::remove_dir_all(dest.parent().unwrap());
}

#[tokio::test]
async fn write_data_file_sql_insert_batches_rows() {
    // SqlInsert had no write-path test: header BEGIN, one INSERT
    // batch per flush, tail COMMIT.
    let req = request(
        ExportMode::DataOnly,
        DataFormat::SqlInsert,
        vec![table_item(
            "users",
            TableDataSource::Sql {
                sql: "SELECT 1".into(),
            },
        )],
    );
    let source = StubSource::new(false, false, two_cols(), two_rows());
    let dest = temp_file("out.sql");
    let n = write_data_file(
        &NoopEvents,
        &source,
        &req,
        &req.tables[0],
        DataFormat::SqlInsert,
        None,
        &dest,
        &CancelToken::new(),
    )
    .await
    .unwrap();
    assert_eq!(n, 2);
    assert_eq!(
        std::fs::read_to_string(&dest).unwrap(),
        "BEGIN;\nINSERT INTO \"users\" (\"id\", \"name\") VALUES\n  (1, CAST(X'61' AS TEXT)),\n  (2, NULL);\nCOMMIT;\n"
    );
    let _ = std::fs::remove_dir_all(dest.parent().unwrap());
}

#[tokio::test]
async fn write_data_file_empty_json_without_columns_is_a_valid_array() {
    let source = StubSource::new(true, true, Vec::new(), Vec::new());
    let request = request(
        ExportMode::DataOnly,
        DataFormat::Json,
        vec![table_item("users", TableDataSource::Table)],
    );
    let staging = tempfile::tempdir().unwrap();
    let path = staging.path().join("empty.json");
    let (plans, _) = prepare_export(&request).unwrap();
    let count = crate::export::run_single_export(
        &NoopEvents,
        &source,
        &request,
        &plans,
        &path,
        &CancelToken::new(),
    )
    .await
    .unwrap();
    assert_eq!(count, 0);
    assert_eq!(std::fs::read(path).unwrap(), b"[]");
}

#[tokio::test]
async fn write_data_file_json_renders_all_value_kinds() {
    // Every json_value arm: bool / float / bytes marker / timestamp /
    // bytes-typed JSON marker / plain JSON, plus a null row.
    let columns = vec![
        col("n", "int4"),
        col("f", "float8"),
        col("b", "bool"),
        col("s", "text"),
        col("by", "bytea"),
        col("ts", "timestamptz"),
        col("j", "jsonb"),
        col("p", "jsonb"),
    ];
    let marker = serde_json::json!({
        "$datazenType": "bytes",
        "encoding": "hex",
        "value": "00",
    });
    let req = request(
        ExportMode::DataOnly,
        DataFormat::Json,
        vec![table_item(
            "t",
            TableDataSource::Sql {
                sql: "SELECT 1".into(),
            },
        )],
    );
    let source = StubSource::new(
        false,
        false,
        columns,
        vec![
            vec![
                Some(Value::Integer(7)),
                Some(Value::Float(1.5)),
                Some(Value::Bool(true)),
                Some(Value::String("x".into())),
                Some(Value::Bytes(vec![0xde, 0xad])),
                Some(Value::Timestamp("2026-11-09T16:00:00Z".into())),
                Some(Value::Json(marker.clone())),
                Some(Value::Json(serde_json::json!({"k": 1}))),
            ],
            vec![None, None, None, None, None, None, None, None],
        ],
    );
    let dest = temp_file("out.json");
    let n = write_data_file(
        &NoopEvents,
        &source,
        &req,
        &req.tables[0],
        DataFormat::Json,
        None,
        &dest,
        &CancelToken::new(),
    )
    .await
    .unwrap();
    assert_eq!(n, 2);
    let parsed: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&dest).unwrap()).unwrap();
    assert_eq!(
        parsed,
        serde_json::json!([
            {
                "n": 7,
                "f": 1.5,
                "b": true,
                "s": "x",
                "by": { "$datazenType": "bytes", "encoding": "hex", "value": "dead" },
                "ts": "2026-11-09T16:00:00Z",
                "j": { "$datazenType": "json", "value": marker },
                "p": { "k": 1 },
            },
            {
                "n": null,
                "f": null,
                "b": null,
                "s": null,
                "by": null,
                "ts": null,
                "j": null,
                "p": null,
            },
        ])
    );
    let _ = std::fs::remove_dir_all(dest.parent().unwrap());
}

#[tokio::test]
async fn write_data_file_csv_renders_all_value_kinds() {
    // Every value_as_string arm plus the quoting branch and the
    // reserved-prefix branch (a timestamp that already starts with
    // the marker prefix is re-prefixed, never mistaken for bytes).
    let columns = vec![
        col("b", "bool"),
        col("f", "float8"),
        col("s", "text"),
        col("by", "bytea"),
        col("ts", "text"),
        col("j", "jsonb"),
    ];
    let req = request(
        ExportMode::DataOnly,
        DataFormat::Csv,
        vec![table_item(
            "t",
            TableDataSource::Sql {
                sql: "SELECT 1".into(),
            },
        )],
    );
    let source = StubSource::new(
        false,
        false,
        columns,
        vec![vec![
            Some(Value::Bool(true)),
            Some(Value::Float(1.5)),
            Some(Value::String("a,\"b\"".into())),
            Some(Value::Bytes(vec![0xde, 0xad])),
            Some(Value::Timestamp("datazen:text:hi".into())),
            Some(Value::Json(serde_json::json!({"k": 1}))),
        ]],
    );
    let dest = temp_file("out.csv");
    let n = write_data_file(
        &NoopEvents,
        &source,
        &req,
        &req.tables[0],
        DataFormat::Csv,
        None,
        &dest,
        &CancelToken::new(),
    )
    .await
    .unwrap();
    assert_eq!(n, 1);
    assert_eq!(
        std::fs::read_to_string(&dest).unwrap(),
        "b,f,s,by,ts,j\ntrue,1.5,\"a,\"\"b\"\"\",datazen:bytes:hex:dead,datazen:text:datazen:text:hi,\"{\"\"k\"\":1}\"\n"
    );
    let _ = std::fs::remove_dir_all(dest.parent().unwrap());
}

#[tokio::test]
async fn write_data_file_table_source_regression() {
    let req = request(
        ExportMode::DataOnly,
        DataFormat::Csv,
        vec![table_item("users", TableDataSource::Table)],
    );
    let source = StubSource::new(false, false, two_cols(), two_rows());
    let dest = temp_file("out.csv");
    let n = write_data_file(
        &NoopEvents,
        &source,
        &req,
        &req.tables[0],
        DataFormat::Csv,
        None,
        &dest,
        &CancelToken::new(),
    )
    .await
    .unwrap();
    assert_eq!(n, 2);
    assert_eq!(
        *source.streamed_sql.lock().unwrap(),
        vec!["SELECT * FROM \"users\"".to_string()]
    );
    assert_eq!(
        std::fs::read_to_string(&dest).unwrap(),
        "id,name\n1,a\n2,\n"
    );
    let _ = std::fs::remove_dir_all(dest.parent().unwrap());
}

#[tokio::test]
async fn write_data_file_illegal_sql_is_rejected() {
    let req = request(
        ExportMode::DataOnly,
        DataFormat::Csv,
        vec![table_item(
            "q",
            TableDataSource::Sql {
                sql: "DROP TABLE users".into(),
            },
        )],
    );
    let source = StubSource::new(true, true, two_cols(), two_rows());
    let dest = temp_file("out.csv");
    let err = write_data_file(
        &NoopEvents,
        &source,
        &req,
        &req.tables[0],
        DataFormat::Csv,
        None,
        &dest,
        &CancelToken::new(),
    )
    .await
    .unwrap_err();
    assert!(
        matches!(err, ExportError::Validation(_)),
        "unexpected error: {err:?}"
    );
    assert_eq!(source.stream_calls.load(Ordering::Relaxed), 0);
    let _ = std::fs::remove_dir_all(dest.parent().unwrap());
}

// --- Item 3a: new text formats (TSV / Markdown / SQL UPDATE) ---------
// These used to carry their rows as a provided source; the rows now
// come from the stub backend over a SQL source, so the formatter
// behaviour they pin is unchanged.

#[tokio::test]
async fn write_data_file_tsv_flattens_tabs_and_newlines() {
    let req = request(
        ExportMode::DataOnly,
        DataFormat::Tsv,
        vec![table_item(
            "t",
            TableDataSource::Sql {
                sql: "SELECT 1".into(),
            },
        )],
    );
    let source = StubSource::new(
        false,
        false,
        two_cols(),
        vec![
            vec![
                Some(Value::Integer(1)),
                Some(Value::String("a\tb\nc".into())),
            ],
            vec![Some(Value::Integer(2)), Some(Value::Null)],
        ],
    );
    let dest = temp_file("out.tsv");
    let n = write_data_file(
        &NoopEvents,
        &source,
        &req,
        &req.tables[0],
        DataFormat::Tsv,
        None,
        &dest,
        &CancelToken::new(),
    )
    .await
    .unwrap();
    assert_eq!(n, 2);
    assert_eq!(
        std::fs::read_to_string(&dest).unwrap(),
        "id\tname\n1\ta b c\n2\t\n"
    );
    let _ = std::fs::remove_dir_all(dest.parent().unwrap());
}

#[tokio::test]
async fn write_data_file_markdown_escapes_pipes_and_breaks() {
    let req = request(
        ExportMode::DataOnly,
        DataFormat::Markdown,
        vec![table_item(
            "t",
            TableDataSource::Sql {
                sql: "SELECT 1".into(),
            },
        )],
    );
    let source = StubSource::new(
        false,
        false,
        two_cols(),
        vec![vec![
            Some(Value::Integer(1)),
            Some(Value::String("a|b\nc\\d".into())),
        ]],
    );
    let dest = temp_file("out.md");
    write_data_file(
        &NoopEvents,
        &source,
        &req,
        &req.tables[0],
        DataFormat::Markdown,
        None,
        &dest,
        &CancelToken::new(),
    )
    .await
    .unwrap();
    assert_eq!(
        std::fs::read_to_string(&dest).unwrap(),
        "| id | name |\n| --- | --- |\n| 1 | a\\|b<br>c\\\\d |\n"
    );
    let _ = std::fs::remove_dir_all(dest.parent().unwrap());
}

#[tokio::test]
async fn write_data_file_sql_update_uses_primary_key() {
    let mut item = table_item(
        "users",
        TableDataSource::Sql {
            sql: "SELECT 1".into(),
        },
    );
    item.primary_key = Some("id".into());
    let req = request(ExportMode::DataOnly, DataFormat::SqlUpdate, vec![item]);
    let source = StubSource::new(false, false, two_cols(), two_rows());
    let dest = temp_file("out.sql");
    write_data_file(
        &NoopEvents,
        &source,
        &req,
        &req.tables[0],
        DataFormat::SqlUpdate,
        None,
        &dest,
        &CancelToken::new(),
    )
    .await
    .unwrap();
    assert_eq!(
        std::fs::read_to_string(&dest).unwrap(),
        // The sqlite mock driver renders string literals as CAST(X'…'
        // AS TEXT); the UPDATE shape (SET … WHERE pk = …) is what this
        // test pins, not the dialect's literal style.
        "BEGIN;\nUPDATE \"users\" SET \"name\" = CAST(X'61' AS TEXT) WHERE \"id\" = 1;\nUPDATE \"users\" SET \"name\" = NULL WHERE \"id\" = 2;\nCOMMIT;\n"
    );
    let _ = std::fs::remove_dir_all(dest.parent().unwrap());
}

#[tokio::test]
async fn write_data_file_sql_update_falls_back_to_first_column() {
    // No primary_key supplied: the first column is the key, as in the
    // frontend sql_update branch.
    let req = request(
        ExportMode::DataOnly,
        DataFormat::SqlUpdate,
        vec![table_item(
            "users",
            TableDataSource::Sql {
                sql: "SELECT 1".into(),
            },
        )],
    );
    let source = StubSource::new(false, false, two_cols(), two_rows());
    let dest = temp_file("out.sql");
    write_data_file(
        &NoopEvents,
        &source,
        &req,
        &req.tables[0],
        DataFormat::SqlUpdate,
        None,
        &dest,
        &CancelToken::new(),
    )
    .await
    .unwrap();
    assert!(
        std::fs::read_to_string(&dest)
            .unwrap()
            .contains("WHERE \"id\" = 1;"),
        "first column is the fallback key"
    );
    let _ = std::fs::remove_dir_all(dest.parent().unwrap());
}

#[tokio::test]
async fn write_data_file_sql_update_single_column_is_rejected() {
    let req = request(
        ExportMode::DataOnly,
        DataFormat::SqlUpdate,
        vec![table_item(
            "only_id",
            TableDataSource::Sql {
                sql: "SELECT 1".into(),
            },
        )],
    );
    let source = StubSource::new(
        false,
        false,
        vec![col("id", "int4")],
        vec![vec![Some(Value::Integer(1))]],
    );
    let dest = temp_file("out.sql");
    let err = write_data_file(
        &NoopEvents,
        &source,
        &req,
        &req.tables[0],
        DataFormat::SqlUpdate,
        None,
        &dest,
        &CancelToken::new(),
    )
    .await
    .unwrap_err();
    assert!(
        matches!(err, ExportError::Validation(ref m) if m.contains("non-key column")),
        "unexpected error: {err:?}"
    );
    let _ = std::fs::remove_dir_all(dest.parent().unwrap());
}

// --- Item 3a coverage: dispatch, fallbacks, defensive arms -----------

#[tokio::test]
async fn write_data_file_sql_update_sqlserver_transaction_header() {
    // The SqlInsert/SqlUpdate header shares the sqlserver branch.
    let mut item = table_item(
        "users",
        TableDataSource::Sql {
            sql: "SELECT 1".into(),
        },
    );
    item.primary_key = Some("id".into());
    let mut req = request(ExportMode::DataOnly, DataFormat::SqlUpdate, vec![item]);
    req.database_type = Some("sqlserver".into());
    let source = StubSource::new(false, false, two_cols(), two_rows());
    let dest = temp_file("out.sql");
    write_data_file(
        &NoopEvents,
        &source,
        &req,
        &req.tables[0],
        DataFormat::SqlUpdate,
        None,
        &dest,
        &CancelToken::new(),
    )
    .await
    .unwrap();
    let text = std::fs::read_to_string(&dest).unwrap();
    assert!(text.starts_with("BEGIN TRANSACTION;\n"), "{text}");
    assert!(text.ends_with("COMMIT;\n"), "{text}");
    let _ = std::fs::remove_dir_all(dest.parent().unwrap());
}
