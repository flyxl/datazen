use super::*;
use datazen_driver_api::{ColumnInfo, ColumnSchema};

fn with_cells(rows: Vec<Vec<Option<Cell>>>) -> (TableSchema, QueryResult) {
    let columns: Vec<_> = [("exact.Name", "DATETIME"), ("otherName", "TEXT")]
        .into_iter()
        .map(|(name, decl)| ColumnSchema {
            name: name.into(),
            data_type: decl.into(),
            nullable: true,
            default_value: None,
            comment: None,
            is_primary_key: false,
            is_auto_increment: false,
        })
        .collect();
    let headers = columns
        .iter()
        .map(|column| ColumnInfo {
            name: column.name.clone(),
            data_type: column.data_type.clone(),
            nullable: column.nullable,
        })
        .collect();
    let schema = TableSchema {
        table_name: "time_test".into(),
        columns,
        primary_keys: Vec::new(),
        indexes: Vec::new(),
        foreign_keys: Vec::new(),
        check_constraints: Vec::new(),
        table_options: Default::default(),
    };
    let page = QueryResult {
        columns: headers,
        rows,
        rows_affected: None,
        execution_time_ms: 0,
    };
    (schema, page)
}

fn datetime(row: usize, column: usize) -> SqliteRetainedTemporalCell {
    SqliteRetainedTemporalCell {
        row,
        column,
        declaration: Declaration::DateTime,
    }
}

#[test]
fn retained_evidence_binds_true_text_and_nulls_to_exact_raw_coordinates() {
    let raw = "2025-02-03T04:05:06.123456789+02:00";
    let (schema, original) = with_cells(vec![
        vec![
            Some(Cell::String(raw.into())),
            Some(Cell::String(raw.into())),
        ],
        vec![Some(Cell::Null), None],
        vec![Some(Cell::Integer(123)), Some(Cell::Bytes(vec![0xff]))],
        vec![None, Some(Cell::String(raw.into()))], // unsupported legacy TEXT codec slot
    ]);
    let bits = [
        vec![false, false],
        vec![true, false],
        vec![false, false],
        vec![false, false],
    ];
    let markers = [datetime(0, 0), datetime(3, 0)];
    let evidence = check_evidence(&schema, &original, &bits, &markers).unwrap();
    assert_eq!(
        evidence,
        vec![CellEvidence {
            row: 0,
            ordinal: 0,
            raw_name: "exact.Name".into(),
            declaration: Declaration::DateTime,
            raw_text: raw.into(),
        }]
    );
    assert!(matches!(&original.rows[1][0], Some(Cell::Null)));
    assert!(original.rows[1][1].is_none());
    assert_eq!(original.rows[0][1], Some(Cell::String(raw.into())));

    for forged in [
        vec![datetime(0, 1)],
        vec![datetime(1, 0)],
        vec![datetime(4, 0)],
        vec![datetime(0, 0), datetime(0, 0)],
    ] {
        assert_eq!(
            check_evidence(&schema, &original, &bits, &forged),
            Err(Refusal::InvalidResult)
        );
    }
    // Missing decode output can never be accepted as true storage NULL.
    let mut bad_bits = bits.clone();
    bad_bits[1][1] = true;
    assert_eq!(
        check_evidence(&schema, &original, &bad_bits, &[]),
        Err(Refusal::InvalidResult)
    );
    let mut wrong_headers = original;
    wrong_headers.columns[0].name = "Exact.Name".into();
    assert_eq!(
        check_evidence(&schema, &wrong_headers, &bits, &[]),
        Err(Refusal::InvalidResult)
    );
}

#[test]
fn retained_evidence_budget_does_not_change_raw_page() {
    let raw = "2025-02-03T04:05:06Z";
    let long = "a".repeat(MAX_TEXT_BYTES + 1);
    let mut rows = vec![vec![Some(Cell::String(long.clone())), None]];
    rows.extend((0..=MAX_EVIDENCE_CELLS).map(|_| vec![Some(Cell::String(raw.into())), None]));
    let len = rows.len();
    let (schema, page) = with_cells(rows);
    let markers: Vec<_> = (0..len).map(|row| datetime(row, 0)).collect();
    let bits = vec![vec![false, false]; len];
    let result = check_evidence(&schema, &page, &bits, &markers).unwrap();
    assert_eq!(result.len(), MAX_EVIDENCE_CELLS);
    assert_eq!(result[0].row, 1);
    assert_eq!(page.rows.len(), len);
    assert_eq!(page.rows[0][0], Some(Cell::String(long)));
}
