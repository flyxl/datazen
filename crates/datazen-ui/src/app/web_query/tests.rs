use super::*;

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
    // An observed no-column statement is not an absent header.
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
