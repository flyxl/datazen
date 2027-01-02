use super::*;

fn collect_query_chunks(
    chunks: impl IntoIterator<Item = Result<Vec<u8>, String>>,
    limit: u32,
    truncated: bool,
) -> Result<CollectedQuery, String> {
    let mut accumulator = QueryAccumulator::new(limit);
    for bytes in chunks {
        accumulator.push(&bytes?)?;
    }
    accumulator.finish(truncated)
}

fn wire(output: &str) -> Result<Vec<u8>, String> {
    Ok(format!(r#"{{"output":{output}}}"#).into_bytes())
}

#[test]
fn early_and_terminal_headers_preserve_ordinals_and_raw_i64() {
    let header = r#"{"statementIndex":0,"columns":[{"name":"","dataType":"BIGINT"},{"name":"repeated","dataType":"TEXT"},{"name":"repeated","dataType":"TEXT"}]}"#;
    let batch = r#"{"statementIndex":0,"rows":[[9223372036854775807,"a","b"]]}"#;
    let (columns, rows, truncated) =
        collect_query_chunks([wire(header), wire(batch), wire(header)], 10, false).unwrap();
    assert_eq!(
        columns
            .iter()
            .map(|column| column.name.as_str())
            .collect::<Vec<_>>(),
        ["", "repeated", "repeated"]
    );
    assert_eq!(columns[0].data_type, "BIGINT");
    assert_eq!(rows[0][0].as_i64(), Some(i64::MAX));
    assert!(!truncated);
}

#[test]
fn completion_metadata_is_valid_for_late_header_and_zero_rows() {
    let header = r#"{"statementIndex":0,"columns":[{"name":"","dataType":"TEXT"}]}"#;
    let (columns, rows, _) = collect_query_chunks(
        [
            wire(r#"{"statementIndex":0,"rows":[["actual"]]}"#),
            wire(header),
        ],
        10,
        false,
    )
    .unwrap();
    assert_eq!(columns[0].name, "");
    assert_eq!(rows[0][0], "actual");
    let (columns, rows, _) = collect_query_chunks([wire(header)], 10, false).unwrap();
    assert_eq!(columns.len(), 1);
    assert!(rows.is_empty());
    assert!(
        collect_query_chunks([wire(r#"{"statementIndex":0,"columns":[]}"#)], 10, false).is_ok()
    );
}

#[test]
fn missing_metadata_is_not_an_invented_header_even_for_zero_rows() {
    for output in [
        r#"{"statementIndex":0,"rows":[[1]]}"#,
        r#"{"statementIndex":0,"rows":[]}"#,
    ] {
        assert_eq!(
            collect_query_chunks([wire(output)], 10, false).unwrap_err(),
            MISSING_COLUMNS
        );
    }
}

#[test]
fn contradictory_same_statement_header_and_malformed_tail_fail_closed() {
    let one = r#"{"statementIndex":0,"columns":[{"name":"same","dataType":"TEXT"}]}"#;
    let another = r#"{"statementIndex":0,"columns":[{"name":"changed","dataType":"TEXT"}]}"#;
    assert_eq!(
        collect_query_chunks([wire(one), wire(another)], 10, false).unwrap_err(),
        CHANGED_COLUMNS
    );
    assert_eq!(
        collect_query_chunks(
            [
                wire(one),
                wire(r#"{"statementIndex":0,"rows":[[1],[2,3]]}"#)
            ],
            1,
            false
        )
        .unwrap_err(),
        INVALID_RESULT
    );
    assert!(collect_query_chunks(
        [wire(one), wire(r#"{"statementIndex":1,"rows":[[1]]}"#)],
        10,
        false
    )
    .is_err());
}

#[test]
fn valid_rows_over_the_cap_keep_the_header_and_truncation_fact() {
    let header = r#"{"statementIndex":0,"columns":[{"name":"x","dataType":"BIGINT"}]}"#;
    let (columns, rows, truncated) = collect_query_chunks(
        [
            wire(header),
            wire(r#"{"statementIndex":0,"rows":[[1],[2]]}"#),
        ],
        1,
        false,
    )
    .unwrap();
    assert_eq!(columns[0].name, "x");
    assert_eq!(rows[0][0], 1);
    assert_eq!(rows.len(), 1);
    assert!(truncated);
}

#[test]
fn incremental_capture_keeps_late_header_exact_integers_and_cap_without_second_matrix() {
    let mut capture = QueryCapture::default();
    assert!(!capture.has_chunks());
    capture.accept(Some(1), || {
        wire(r#"{"statementIndex":0,"rows":[[9223372036854775807,-9223372036854775808],[1,2]]}"#)
    });
    capture.accept(Some(1), || wire(r#"{"statementIndex":0,"columns":[{"name":"same","dataType":"BIGINT"},{"name":"same","dataType":"BIGINT"}]}"#));
    assert!(capture.has_chunks());
    let (columns, rows, truncated) = capture.finish(1, false).unwrap();
    assert_eq!(
        columns.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(),
        ["same", "same"]
    );
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0][0].as_i64(), Some(i64::MAX));
    assert_eq!(rows[0][1].as_i64(), Some(i64::MIN));
    assert!(truncated);
}

#[test]
fn incremental_capture_latches_first_error_and_discards_retained_rows_without_copying_later_bytes()
{
    let mut capture = QueryCapture::default();
    capture.accept(Some(1), || {
        wire(r#"{"statementIndex":0,"columns":[{"name":"a","dataType":"BIGINT"}],"rows":[[1]]}"#)
    });
    capture.accept(Some(1), || {
        wire(r#"{"statementIndex":0,"columns":[{"name":"changed","dataType":"BIGINT"}]}"#)
    });
    capture.accept(Some(1), || {
        panic!("must not copy/decode a subsequent chunk after the first failure")
    });
    assert_eq!(capture.finish(1, false).unwrap_err(), CHANGED_COLUMNS);
    let mut capture = QueryCapture::default();
    capture.accept(Some(1), || {
        wire(r#"{"statementIndex":0,"columns":[{"name":"a","dataType":"BIGINT"}],"rows":[[1]]}"#)
    });
    capture.accept(Some(1), || Ok(vec![0xff]));
    assert_eq!(capture.finish(1, false).unwrap_err(), INVALID_RESULT);
}

#[test]
fn incremental_capture_preserves_no_result_and_rejects_invalid_or_changed_cap() {
    assert_eq!(
        QueryCapture::default().finish(1, false).unwrap_err(),
        NO_RESULT
    );
    let mut invalid = QueryCapture::default();
    invalid.accept(None, || panic!("invalid cap must not copy"));
    assert_eq!(invalid.finish(1, false).unwrap_err(), INVALID_RESULT);
    let mut changed = QueryCapture::default();
    changed.accept(Some(1), || wire(r#"{"statementIndex":0,"columns":[]}"#));
    changed.accept(Some(2), || panic!("changed cap must not copy"));
    assert_eq!(changed.finish(1, false).unwrap_err(), INVALID_RESULT);
    let mut final_changed = QueryCapture::default();
    final_changed.accept(Some(1), || wire(r#"{"statementIndex":0,"columns":[]}"#));
    assert_eq!(final_changed.finish(2, false).unwrap_err(), INVALID_RESULT);
}

#[test]
fn incremental_capture_checks_all_validly_delivered_tail_shapes_after_the_cap() {
    let first = r#"{"statementIndex":0,"columns":[{"name":"a","dataType":"BIGINT"}],"rows":[[1]]}"#;
    for tail in [
        r#"{"statementIndex":0,"rows":[[2,3]]}"#,
        r#"{"statementIndex":1,"rows":[[2]]}"#,
    ] {
        let mut capture = QueryCapture::default();
        capture.accept(Some(1), || wire(first));
        capture.accept(Some(1), || wire(tail));
        assert!(capture.finish(1, false).is_err());
    }
    let mut complete = QueryCapture::default();
    complete.accept(Some(1), || wire(first));
    complete.accept(Some(1), || wire(r#"{"statementIndex":0,"rows":[[2]]}"#));
    let (_, rows, truncated) = complete.finish(1, false).unwrap();
    assert_eq!(rows, vec![vec![Value::from(1)]]);
    assert!(truncated);
    let mut server_truncated = QueryCapture::default();
    server_truncated.accept(Some(1), || wire(r#"{"statementIndex":0,"columns":[]}"#));
    assert!(server_truncated.finish(1, true).unwrap().2);
}
