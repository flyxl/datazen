use super::*;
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
    // PG can deliver row batches before statementMetadata, and the host
    // can subsequently emit the identical metadata from the final receipt.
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
