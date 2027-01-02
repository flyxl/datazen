use super::*;
use datazen_driver_api::resource::ResultChunk;
use datazen_driver_api::Value as Cell;

fn header(statement: usize, columns: &[(&str, Option<&str>)]) -> Value {
    let columns: Vec<_> = columns
        .iter()
        .map(|(name, data_type)| serde_json::json!({ "name": name, "dataType": data_type }))
        .collect();
    serde_json::json!({
        "kind": "statementMetadata", "statementIndex": statement, "columns": columns,
    })
}

fn chunk(statement: usize, rows: Vec<Vec<Option<Cell>>>) -> Value {
    serde_json::to_value(ResultChunk {
        statement_index: statement,
        rows,
        sql: "SELECT 1".into(),
        rows_affected: None,
    })
    .unwrap()
}

fn same_text() -> Vec<Option<Cell>> {
    let raw = "2024-02-29T16:34:56.000001+00:00".to_owned();
    vec![Some(Cell::String(raw.clone())), Some(Cell::String(raw))]
}

#[test]
fn query_metadata_is_ordinal_and_survives_appended_chunks_and_duplicate_headers() {
    let mut collector = ResultPages::new(2, true, None, false);
    collector.push(chunk(0, vec![same_text()])).unwrap();
    collector
        .push(header(
            0,
            &[
                ("duplicate", Some("TIMESTAMPTZ")),
                ("duplicate", Some("TEXT")),
            ],
        ))
        .unwrap();
    collector
        .push(chunk(1, vec![vec![Some(Cell::String("unknown".into()))]]))
        .unwrap();
    collector.push(header(1, &[("unknown", None)])).unwrap();
    collector.push(chunk(0, vec![same_text()])).unwrap();
    collector
        .push(header(
            0,
            &[
                ("duplicate", Some("TIMESTAMPTZ")),
                ("duplicate", Some("TEXT")),
            ],
        ))
        .unwrap();

    let pages = collector.finish().unwrap();
    assert_eq!(pages[0].page.column_types, ["TIMESTAMPTZ", "TEXT"]);
    assert_eq!(pages[0].page.page.columns, ["duplicate", "duplicate"]);
    assert_eq!(pages[0].page.page.rows.len(), 2);
    for row in &pages[0].page.page.rows {
        assert_eq!(
            row.iter().map(String::as_str).collect::<Vec<_>>(),
            ["2024-02-29T16:34:56.000001+00:00"; 2]
        );
    }
    assert_eq!(pages[1].page.column_types, [""]);
    assert_eq!(pages[1].page.page.rows.len(), 1);
    assert_eq!(pages[1].page.page.rows[0], ["unknown"]);
}

#[test]
fn query_metadata_fails_closed_for_missing_conflicting_or_misaligned_receipts() {
    let good = header(0, &[("clock", Some("TIMESTAMPTZ")), ("note", Some("TEXT"))]);
    let conflict = header(0, &[("clock", Some("TEXT")), ("note", Some("TEXT"))]);
    let unordered = header(0, &[("note", Some("TEXT")), ("clock", Some("TIMESTAMPTZ"))]);
    let mut unindexed = good.clone();
    unindexed.as_object_mut().unwrap().remove("statementIndex");
    let mut malformed = good.clone();
    malformed["columns"][0]["dataType"] = serde_json::json!(123);
    for headers in [
        vec![],
        vec![unindexed],
        vec![malformed],
        vec![good.clone(), conflict, good.clone()],
        vec![good.clone(), unordered],
    ] {
        let mut collector = ResultPages::new(1, false, None, false);
        collector.push(chunk(0, vec![same_text()])).unwrap();
        for receipt in headers {
            collector.push(receipt).unwrap();
        }
        let pages = collector.finish().unwrap();
        assert!(pages[0].page.column_types.is_empty());
        assert_eq!(
            pages[0].page.page.rows[0],
            ["2024-02-29T16:34:56.000001+00:00"; 2]
        );
    }

    let mut collector = ResultPages::new(1, false, None, false);
    collector.push(good).unwrap();
    collector
        .push(chunk(0, vec![vec![Some(Cell::String("short row".into()))]]))
        .unwrap();
    let pages = collector.finish().unwrap();
    assert!(pages[0].page.column_types.is_empty());
    assert_eq!(pages[0].page.page.rows[0], ["short row"]);
}

#[test]
fn repeated_metadata_retains_the_only_owned_names_and_ordinal_types() {
    let names = ["重复.列", "重复.列", "", "null"];
    let good = header(
        0,
        &[
            (names[0], Some("INT8")),
            (names[1], Some("TEXT")),
            (names[2], None),
            (names[3], None),
        ],
    );
    let mut equivalent = good.clone();
    equivalent["columns"][2]
        .as_object_mut()
        .unwrap()
        .remove("dataType");
    equivalent["columns"][3]["dataType"] = serde_json::json!("");
    let mut collector = ResultPages::new(1, false, None, false);
    collector.push(good.clone()).unwrap();
    let pointers = |page: &Page| {
        let ColumnTypes::Aligned(types) = &page.column_types else {
            panic!("expected aligned types");
        };
        (
            page.columns.as_ptr(),
            types.as_ptr(),
            page.columns
                .iter()
                .map(|name| name.as_ptr())
                .collect::<Vec<_>>(),
            types.iter().map(|ty| ty.as_ptr()).collect::<Vec<_>>(),
        )
    };
    let first = pointers(&collector.pages[0]);
    for receipt in [good, equivalent] {
        collector.push(receipt).unwrap();
        assert_eq!(first, pointers(&collector.pages[0]));
    }
    collector
        .push(chunk(
            0,
            vec![vec![
                Some(Cell::Integer(9_007_199_254_740_993)),
                Some(Cell::String("009".into())),
                Some(Cell::Null),
                None,
            ]],
        ))
        .unwrap();
    let pages = collector.finish().unwrap();
    assert_eq!(
        pages[0].page,
        NativeQueryPage {
            page: TablePage {
                table: "result".into(),
                columns: names.map(str::to_owned).into(),
                rows: vec![vec![
                    "9007199254740993".into(),
                    "009".into(),
                    "".into(),
                    "".into()
                ]],
                page: 0,
                page_size: 1,
                total_rows: 1,
                sort: None,
                filter: None,
                primary_key: Vec::new(),
                read_only: Some("query result".into()),
            },
            column_types: vec!["INT8".into(), "TEXT".into(), "".into(), "".into()],
            null_cells: vec![vec![false, false, true, true]],
        }
    );
    assert_eq!(pages[0].page.page.columns.as_ptr(), first.0);
    assert_eq!(pages[0].page.column_types.as_ptr(), first.1);
}

#[test]
fn non_script_metadata_keeps_display_names_but_never_recovers_rejected_types() {
    let good = header(0, &[("one", Some("INT8")), ("two", Some("TEXT"))]);
    let mut unindexed = good.clone();
    unindexed.as_object_mut().unwrap().remove("statementIndex");
    let mut malformed_name = good.clone();
    malformed_name["columns"][1]["name"] = serde_json::json!(7);
    let mut malformed_type = good.clone();
    malformed_type["columns"][0]["dataType"] = serde_json::json!([1]);
    let mut invalid_filtered_name = good.clone();
    invalid_filtered_name["columns"]
        .as_array_mut()
        .unwrap()
        .insert(1, serde_json::json!({"dataType":"TEXT"}));
    let changed = header(0, &[("two", Some("TEXT")), ("one", Some("INT8"))]);
    let missing = serde_json::json!({"kind":"statementMetadata","statementIndex":0});
    for (invalid, displayed) in [
        (unindexed.clone(), vec!["one", "two"]),
        (malformed_name.clone(), vec!["one"]),
        (malformed_type.clone(), vec!["one", "two"]),
        (invalid_filtered_name.clone(), vec!["one", "two"]),
        (changed, vec!["two", "one"]),
        (missing.clone(), vec!["one", "two"]),
    ] {
        let mut collector = ResultPages::new(1, false, None, false);
        collector.push(good.clone()).unwrap();
        collector.push(invalid).unwrap();
        assert_eq!(collector.pages[0].columns, displayed);
        assert!(matches!(
            collector.pages[0].column_types,
            ColumnTypes::Rejected
        ));
        collector
            .push(header(9, &[("ignored", Some("TEXT"))]))
            .unwrap();
        assert_eq!(collector.pages[0].columns, displayed);
        collector.push(good.clone()).unwrap();
        let pages = collector.finish().unwrap();
        assert_eq!(pages[0].page.page.columns, ["one", "two"]);
        assert!(pages[0].page.column_types.is_empty());
    }

    for first in [
        unindexed,
        malformed_name,
        malformed_type,
        invalid_filtered_name,
        missing,
    ] {
        let mut initial = ResultPages::new(1, false, None, false);
        initial.push(first).unwrap();
        initial.push(good.clone()).unwrap();
        let pages = initial.finish().unwrap();
        assert_eq!(pages[0].page.page.columns, ["one", "two"]);
        assert!(pages[0].page.column_types.is_empty());
    }
}

#[test]
fn script_header_errors_keep_original_precedence_and_do_not_poison_valid_metadata() {
    let good = header(0, &[("one", Some("INT8")), ("two", Some("TEXT"))]);
    let mut collector = ResultPages::new(2, true, None, false);
    collector.push(good.clone()).unwrap();
    for (receipt, expected) in [
        (
            serde_json::json!({"kind":"statementMetadata","statementIndex":"0","columns":0}),
            "Statement metadata has no valid index.",
        ),
        (
            serde_json::json!({"kind":"statementMetadata","statementIndex":9,"columns":0}),
            "Unexpected statement metadata index.",
        ),
        (
            serde_json::json!({"kind":"statementMetadata","statementIndex":0,"columns":[{"name":"changed"},{"name":7}]}),
            "Statement metadata has an invalid column name.",
        ),
        (
            serde_json::json!({"kind":"statementMetadata","statementIndex":0,"columns":[{"name":"changed","dataType":7},{"name":"two"}]}),
            "Conflicting statement metadata.",
        ),
        (
            serde_json::json!({"kind":"statementMetadata","statementIndex":0,"columns":0}),
            "Statement metadata has no column list.",
        ),
    ] {
        assert_eq!(collector.push(receipt), Err(expected.into()));
        assert_eq!(collector.pages[0].columns, ["one", "two"]);
        let ColumnTypes::Aligned(types) = &collector.pages[0].column_types else {
            panic!("prior receipt must remain valid on a rejected push");
        };
        assert_eq!(types, &["INT8", "TEXT"]);
    }
    collector
        .push(header(0, &[("one", Some("TEXT")), ("two", Some("TEXT"))]))
        .unwrap();
    collector.push(good).unwrap();
    collector.push(chunk(0, vec![same_text()])).unwrap();
    collector
        .push(header(1, &[("other", Some("INT8"))]))
        .unwrap();
    collector
        .push(chunk(1, vec![vec![Some(Cell::Integer(7))]]))
        .unwrap();
    let pages = collector.finish().unwrap();
    assert!(pages[0].page.column_types.is_empty());
    assert_eq!(pages[1].page.column_types, ["INT8"]);
    assert_eq!(pages[0].observed_sql.as_deref(), Some("SELECT 1"));
}

#[test]
fn empty_summary_and_truncated_display_rows_keep_the_existing_read_only_contract() {
    let mut empty = ResultPages::new(1, false, None, false);
    empty.push(header(0, &[])).unwrap();
    empty.push(serde_json::json!({"kind":"statementSummary","statementIndex":0,"sql":"UPDATE t SET x=2","rowsAffected":7})).unwrap();
    let pages = empty.finish().unwrap();
    assert_eq!(pages[0].affected_rows, Some(7));
    assert_eq!(pages[0].page.page.page_size, 1);
    assert_eq!(pages[0].page.page.total_rows, 0);
    assert_eq!(
        pages[0].page.page.read_only.as_deref(),
        Some("query result")
    );
    assert!(!pages[0].chartable_values);

    let mut limited = ResultPages::new(1, false, Some(1), true);
    limited
        .push(header(0, &[("number", Some("INT8"))]))
        .unwrap();
    limited
        .push(chunk(
            0,
            vec![
                vec![Some(Cell::Integer(9))],
                vec![Some(Cell::Integer(8)), Some(Cell::Integer(7))],
            ],
        ))
        .unwrap();
    let pages = limited.finish().unwrap();
    assert_eq!(pages[0].truncated_to, Some(1));
    assert_eq!(pages[0].page.column_types, ["INT8"]);
    assert_eq!(pages[0].page.page.rows, [["9"]]);
    assert!(!pages[0].chartable_values);
}
