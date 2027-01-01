use super::*;

#[test]
fn strip_noise_masks_semicolons_in_literals_and_comments() {
    assert_eq!(
        strip_sql_noise("select ';' from t -- ;\n"),
        crate::mask_semicolons_in_literals("select ';' from t -- ;\n")
    );
    assert!(!strip_sql_noise("select 'a;b'").contains("a;b"));
}

#[test]
fn splitting_reuses_the_shared_statement_splitter() {
    let sql = "select 1; select 'a;b'; select 2";
    assert_eq!(
        crate::split_sql_statements(sql),
        vec!["select 1", "select 'a b'", "select 2"]
    );
}

#[test]
fn begin_and_end_keywords_drive_the_depth() {
    let analysis =
        analyze_transaction_sql("BEGIN; INSERT INTO t VALUES (1); COMMIT; START TRANSACTION; END;");
    assert_eq!(analysis.begin_count, 2);
    assert_eq!(analysis.end_count, 2);
    assert_eq!(analysis.depth, 0);
    assert!(!analysis.has_unclosed_begin);
}

#[test]
fn unclosed_begin_is_detected() {
    let analysis = analyze_transaction_sql("begin; insert into t values (1);");
    assert_eq!(analysis.begin_count, 1);
    assert_eq!(analysis.end_count, 0);
    assert_eq!(analysis.depth, 1);
    assert!(analysis.has_unclosed_begin);
}

#[test]
fn rollback_to_savepoint_is_not_an_end_and_extra_ends_do_not_underflow() {
    let analysis = analyze_transaction_sql("BEGIN; ROLLBACK TO SAVEPOINT s; COMMIT; ROLLBACK;");
    assert_eq!(analysis.begin_count, 1);
    assert_eq!(analysis.end_count, 2);
    assert_eq!(analysis.depth, 0);

    let extra = analyze_transaction_sql("COMMIT; ROLLBACK;");
    assert_eq!(extra.end_count, 2);
    assert_eq!(extra.depth, 0);
}

#[test]
fn statement_heads_ignore_case_and_extra_whitespace() {
    let analysis = analyze_transaction_sql("  begin   transaction ;\n end  ;");
    assert_eq!(analysis.begin_count, 1);
    assert_eq!(analysis.end_count, 1);
}

#[test]
fn aborted_transaction_error_matches_all_four_families() {
    assert!(is_aborted_transaction_error(Some(
        "ERROR: current transaction is aborted"
    )));
    assert!(is_aborted_transaction_error(Some(
        "CURRENT TRANSACTION IS IN ERROR"
    )));
    assert!(is_aborted_transaction_error(Some(
        "commands ignored until end of transaction block"
    )));
    assert!(is_aborted_transaction_error(Some("SQLSTATE 25P02")));
    assert!(is_aborted_transaction_error(Some("当前事务已中止")));
    assert!(is_aborted_transaction_error(Some("事务已经中止")));
    assert!(is_aborted_transaction_error(Some("直到事务块结束")));
}

#[test]
fn aborted_transaction_error_rejects_empty_and_unrelated_text() {
    assert!(!is_aborted_transaction_error(None));
    assert!(!is_aborted_transaction_error(Some("")));
    assert!(!is_aborted_transaction_error(Some(
        "syntax error at or near"
    )));
    assert!(!is_aborted_transaction_error(Some("中止事务")));
    assert!(!is_aborted_transaction_error(Some("ROLLBACK TO SAVEPOINT")));
}
