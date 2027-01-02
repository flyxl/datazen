use super::*;

#[test]
fn the_integer_snapshot_moves_the_host_column_and_row_allocations_intact() {
    let submitted = IntegerTable {
        columns: vec!["quantity".into(), "missing".into()],
        rows: vec![vec![Some(i64::MAX), None], vec![Some(i64::MIN), Some(2)]],
    };
    let columns = submitted.columns.as_ptr();
    let rows = submitted.rows.as_ptr();
    let row = submitted.rows[0].as_ptr();
    let Some(Capture::Integer(shown)) = Capture::from_detail(Outcome::Detail(submitted)) else {
        panic!("a valid integer report is shown in its original shape")
    };
    assert_eq!(shown.columns.as_ptr(), columns);
    assert_eq!(shown.rows.as_ptr(), rows);
    assert_eq!(shown.rows[0].as_ptr(), row);
    assert_eq!(
        shown.rows,
        [vec![Some(i64::MAX), None], vec![Some(i64::MIN), Some(2)]]
    );
}

#[test]
fn the_scalar_snapshot_keeps_exact_bits_and_utf8_until_glyph_rendering() {
    let submitted = ScalarTable {
        columns: vec![
            "label".into(),
            "amount".into(),
            "ratio".into(),
            "missing".into(),
        ],
        rows: vec![vec![
            ReportScalar::Text("原始记录".into()),
            ReportScalar::Integer(i64::MAX),
            ReportScalar::Real(-0.0),
            ReportScalar::Null,
        ]],
    };
    let cols = submitted.columns.as_ptr();
    let rows = submitted.rows.as_ptr();
    let cells = submitted.rows[0].as_ptr();
    let ReportScalar::Text(label) = &submitted.rows[0][0] else {
        panic!("a label")
    };
    let utf8 = label.as_ptr();
    let Some(Capture::Scalar(shown)) = Capture::from_detail(Outcome::ScalarDetail(submitted))
    else {
        panic!("a valid scalar report is shown in its original shape")
    };
    assert_eq!(shown.columns.as_ptr(), cols);
    assert_eq!(shown.rows.as_ptr(), rows);
    assert_eq!(shown.rows[0].as_ptr(), cells);
    let ReportScalar::Text(label) = &shown.rows[0][0] else {
        panic!("an original label")
    };
    assert_eq!(label.as_ptr(), utf8);
    assert_eq!(
        shown.rows[0][2],
        ReportScalar::Real(-0.0),
        "bitwise scalar equality"
    );
    assert_eq!(
        shown.rows[0].iter().map(scalar_glyph).collect::<Vec<_>>(),
        ["原始记录", "9223372036854775807", "-0.0", "NULL"]
    );
}

#[test]
fn empty_rectangular_results_remain_valid_but_ragged_and_nonfinite_replies_do_not() {
    assert!(Capture::from_detail(Outcome::Detail(IntegerTable {
        columns: vec!["amount".into()],
        rows: vec![],
    }))
    .is_some());
    assert!(Capture::from_detail(Outcome::Detail(IntegerTable {
        columns: vec!["amount".into()],
        rows: vec![vec![None, Some(41)]],
    }))
    .is_none());
    assert!(Capture::from_detail(Outcome::ScalarDetail(ScalarTable {
        columns: vec![],
        rows: vec![],
    }))
    .is_none());
    for n in [f64::INFINITY, f64::NEG_INFINITY, f64::NAN] {
        assert!(Capture::from_detail(Outcome::ScalarDetail(ScalarTable {
            columns: vec!["amount".into()],
            rows: vec![vec![ReportScalar::Real(n)]],
        }))
        .is_none());
    }
}
