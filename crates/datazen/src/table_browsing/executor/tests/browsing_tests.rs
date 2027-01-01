//! The browsing half of the query executor's tests: the default order of a
//! read, and the row count it reports.
//!
//! They live in their own file because the statement builder's own tests
//! already fill their module, and because the two subjects are separate: one
//! is about **which columns** a read is ordered by, the other about **how
//! many rows** it says there are.

use super::*;

/// The order of a read whose table has a primary key.
///
/// The host used to find the key by filtering the columns for the flag. The
/// key now comes from the normalised list the cache holds, and the two can
/// disagree — that disagreement is the one behaviour change this contract
/// brings, so it gets its own test.
mod default_order_sources {
    use super::*;

    #[test]
    fn default_order_uses_primary_keys_when_column_flags_disagree() {
        // The columns carry no flag at all, and the key is not even among
        // them: the old code found no key and ordered by the first column.
        let columns = vec![make_column("col_a", false), make_column("col_b", false)];
        let primary_keys = vec!["id".to_string()];
        let default_order = host_default_order(&columns, &primary_keys);
        assert_eq!(default_order, vec!["id".to_string()]);

        let sql = QueryExecutor::build_select_sql(
            "orders",
            &columns,
            None,
            None,
            &default_order,
            &DEFAULT,
            50,
            0,
            None,
            None,
        )
        .unwrap();
        assert!(
            sql.contains("ORDER BY \"id\" ASC"),
            "the read must order by the real primary key, got: {sql}"
        );
        assert!(
            !sql.contains("ORDER BY \"col_a\" ASC"),
            "the first column must not take the place of the key, got: {sql}"
        );
    }

    #[test]
    fn default_order_falls_back_to_the_first_column_without_a_primary_key() {
        // The other direction: the columns carry the flag, the normalised
        // list is empty. The key is then unknown, and the first column is
        // the documented fallback.
        let columns = vec![make_column("col_a", true), make_column("col_b", false)];
        let default_order = host_default_order(&columns, &[]);
        assert_eq!(default_order, vec!["col_a".to_string()]);

        let sql = QueryExecutor::build_select_sql(
            "orders",
            &columns,
            None,
            None,
            &default_order,
            &DEFAULT,
            50,
            0,
            None,
            None,
        )
        .unwrap();
        assert!(
            sql.contains("ORDER BY \"col_a\" ASC"),
            "the first column is the documented fallback, got: {sql}"
        );
    }

    #[test]
    fn pk_source_disagreement_is_reported() {
        let columns = vec![make_column("col_a", false)];
        assert!(browsing::pk_sources_disagree(&columns, &["id".to_string()]));
        assert!(!browsing::pk_sources_disagree(&columns, &[]));
        let flagged = vec![make_column("id", true)];
        assert!(!browsing::pk_sources_disagree(
            &flagged,
            &["id".to_string()]
        ));
    }

    #[test]
    fn default_order_is_empty_when_columns_are_empty() {
        let default_order = host_default_order(&[], &[]);
        let sql = QueryExecutor::build_select_sql(
            "events",
            &[],
            None,
            None,
            &default_order,
            &DEFAULT,
            50,
            0,
            None,
            None,
        )
        .unwrap();
        assert!(
            !sql.contains("ORDER BY"),
            "a table without columns has nothing to order by, got: {sql}"
        );

        // A dialect that needs an order still gets its neutral one.
        let sql = QueryExecutor::build_select_sql(
            "events",
            &[],
            None,
            None,
            &default_order,
            &TSQL,
            50,
            0,
            None,
            None,
        )
        .unwrap();
        assert!(
            sql.contains("ORDER BY (SELECT NULL)"),
            "the dialect fallback still applies, got: {sql}"
        );
    }

    #[test]
    fn default_order_override_empty_array_emits_no_order_by() {
        let columns = vec![make_column("id", true)];
        let default_order = browsing::resolve_default_order(
            mock_driver().as_ref(),
            &columns,
            &["id".to_string()],
            Some(&[]),
        );
        assert!(default_order.is_empty());
        let sql = QueryExecutor::build_select_sql(
            "orders",
            &columns,
            None,
            None,
            &default_order,
            &DEFAULT,
            50,
            0,
            None,
            None,
        )
        .unwrap();
        assert!(!sql.contains("ORDER BY"), "got: {sql}");
    }

    #[test]
    fn default_order_override_columns_are_emitted_ascending() {
        let columns = vec![make_column("id", true), make_column("name", false)];
        let default_order = browsing::resolve_default_order(
            mock_driver().as_ref(),
            &columns,
            &["id".to_string()],
            Some(&["a".to_string(), "b".to_string()]),
        );
        let sql = QueryExecutor::build_select_sql(
            "orders",
            &columns,
            None,
            None,
            &default_order,
            &DEFAULT,
            50,
            0,
            None,
            None,
        )
        .unwrap();
        assert!(sql.contains("ORDER BY \"a\" ASC, \"b\" ASC"), "got: {sql}");
    }
}

mod count_strategy_execution;
