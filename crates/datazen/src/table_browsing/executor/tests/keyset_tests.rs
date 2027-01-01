//! The paging half of the query executor's tests: what a page is read by,
//! and what the statement looks like when it is read by seek.
//!
//! Two things are pinned here, and they are the two that can silently break
//! a product:
//!
//! * **the offset statement does not move.** Every table read that has no
//!   boundary sends the statement it has always sent, byte for byte. A
//!   driver that never opted into keyset paging must not see a different
//!   query.
//! * **the seek statement is the driver's.** The host places the condition
//!   the driver gave; it never writes a comparison of its own.

use super::keyset_refusal;
use super::*;
use datazen_driver_api::keyset::{CursorValue, KeysetUnavailableReason, OrderColumn, PagingMode};

/// A column that is not nullable — the shape a key column has.
fn key_column(name: &str) -> ColumnSchema {
    ColumnSchema {
        nullable: false,
        ..make_column(name, true)
    }
}

fn plain_column(name: &str, nullable: bool) -> ColumnSchema {
    ColumnSchema {
        nullable,
        ..make_column(name, false)
    }
}

/// The order a read uses, as the paging decision sees it.
fn order_spec(columns: Vec<(String, bool)>, unique_key: Vec<String>) -> OrderSpec {
    OrderSpec {
        columns: columns
            .into_iter()
            .map(|(column, descending)| OrderColumn { column, descending })
            .collect(),
        source: crate::table_browsing::paging::OrderSource::ExplicitSort,
        unique_key,
    }
}

/// The golden statements of the offset path.
///
/// These are the statements the product sent before keyset paging existed.
/// They are compared **as whole strings**: a change in one of them is a
/// change in every query the product sends.
mod offset_statement_is_unchanged {
    use super::*;

    #[test]
    fn offset_path_sql_is_byte_identical_to_pre_keyset_golden() {
        let columns = vec![key_column("id"), plain_column("name", true)];

        // 1. The plain PostgreSQL shape.
        assert_eq!(
            QueryExecutor::build_select_sql(
                "users",
                &columns,
                None,
                None,
                &[],
                &DEFAULT,
                50,
                0,
                None,
                None
            )
            .unwrap(),
            "SELECT \"id\", \"name\" FROM \"users\" LIMIT 50 OFFSET 0"
        );

        // 2. A page that is not the first one.
        assert_eq!(
            QueryExecutor::build_select_sql(
                "users",
                &columns,
                None,
                None,
                &[],
                &DEFAULT,
                50,
                150,
                None,
                None
            )
            .unwrap(),
            "SELECT \"id\", \"name\" FROM \"users\" LIMIT 50 OFFSET 150"
        );

        // 3. The T-SQL shape.
        assert_eq!(
            QueryExecutor::build_select_sql("users", &columns, None, None, &[], &TSQL, 25, 50, None, None)
                .unwrap(),
            "SELECT \"id\", \"name\" FROM \"users\" ORDER BY (SELECT NULL) OFFSET 50 ROWS FETCH NEXT 25 ROWS ONLY"
        );

        // 4. A dialect without OFFSET.
        assert_eq!(
            QueryExecutor::build_select_sql(
                "users",
                &columns,
                None,
                None,
                &[],
                &LIMIT_ONLY,
                50,
                0,
                None,
                None
            )
            .unwrap(),
            "SELECT \"id\", \"name\" FROM \"users\" LIMIT 50"
        );

        // 5. An explicit sort, and the default order beside it.
        let explicit = QueryExecutor::build_select_sql(
            "users",
            &columns,
            None,
            Some(vec![OrderBy {
                column: "name".to_string(),
                descending: true,
            }]),
            &[],
            &DEFAULT,
            50,
            0,
            None,
            None,
        )
        .unwrap();
        assert_eq!(
            explicit,
            "SELECT \"id\", \"name\" FROM \"users\" ORDER BY \"name\" DESC LIMIT 50 OFFSET 0"
        );
        let defaulted = QueryExecutor::build_select_sql(
            "users",
            &columns,
            None,
            None,
            &["id".to_string()],
            &DEFAULT,
            50,
            0,
            None,
            None,
        )
        .unwrap();
        assert_eq!(
            defaulted,
            "SELECT \"id\", \"name\" FROM \"users\" ORDER BY \"id\" ASC LIMIT 50 OFFSET 0"
        );
    }

    #[test]
    fn offset_path_keeps_the_filters_ungrouped() {
        // The filters are grouped only when a seek condition is placed next
        // to them. Without one there is nothing to bind.
        let columns = vec![key_column("id")];
        let filters = vec![FilterCondition {
            column: "id".into(),
            operator: FilterOperator::Eq,
            value: Value::Integer(1),
            connector: None,
        }];
        let sql = QueryExecutor::build_select_sql(
            "users",
            &columns,
            Some(filters),
            None,
            &[],
            &DEFAULT,
            50,
            0,
            Some("or"),
            None,
        )
        .unwrap();
        assert_eq!(
            sql,
            "SELECT \"id\" FROM \"users\" WHERE \"id\" = 1 LIMIT 50 OFFSET 0"
        );
    }
}

/// The statement of a page that is read by seek.
mod seek_statement {
    use super::*;

    #[test]
    fn keyset_predicate_is_joined_with_and_after_user_filters() {
        let columns = vec![key_column("id")];
        let filters = vec![
            FilterCondition {
                column: "id".into(),
                operator: FilterOperator::Eq,
                value: Value::Integer(1),
                connector: None,
            },
            FilterCondition {
                column: "name".into(),
                operator: FilterOperator::Eq,
                value: Value::String("alice".into()),
                connector: None,
            },
        ];
        let order = order_spec(vec![("id".to_string(), false)], vec!["id".to_string()]);
        let paged = table_read_sql::build_paged_select_sql(
            "users",
            &columns,
            Some(filters),
            &order,
            PagingMode::Keyset,
            Some("(\"id\" > 1)"),
            &DEFAULT,
            50,
            0,
            Some("or"),
            // The raw filter channel (DBR-04) has no part in these fixtures.
            None,
        )
        .unwrap();
        assert_eq!(
            paged.sql,
            "SELECT \"id\" FROM \"users\" WHERE (\"id\" = 1 OR \"name\" = 'alice') AND ((\"id\" > 1)) ORDER BY \"id\" ASC LIMIT 50 OFFSET 0",
            "the seek condition must be joined with AND, never with OR"
        );
    }

    #[test]
    fn keyset_always_orders_by_appended_primary_key() {
        let columns = vec![key_column("id"), plain_column("name", false)];
        let order = order_spec(vec![("name".to_string(), false)], vec!["id".to_string()]);
        let decision = crate::table_browsing::paging::keyset_decision(order, &columns);
        let crate::table_browsing::paging::KeysetSeek::Eligible { order } = decision.seek else {
            panic!("the key makes the order total");
        };
        assert_eq!(
            order.columns.len(),
            2,
            "the boundary has one value per column"
        );

        let paged = table_read_sql::build_paged_select_sql(
            "users",
            &columns,
            None,
            &order,
            PagingMode::Keyset,
            Some("(\"name\" > 'a')"),
            &DEFAULT,
            50,
            0,
            None,
            // The raw filter channel (DBR-04) has no part in these fixtures.
            None,
        )
        .unwrap();
        assert!(
            paged.sql.contains("ORDER BY \"name\" ASC, \"id\" ASC"),
            "the key column must be part of the order, got: {}",
            paged.sql
        );
    }

    #[test]
    fn keyset_uses_pagination_clause_with_zero_offset() {
        let columns = vec![key_column("id")];
        let order = order_spec(vec![("id".to_string(), false)], vec!["id".to_string()]);
        let paged = table_read_sql::build_paged_select_sql(
            "users",
            &columns,
            None,
            &order,
            PagingMode::Keyset,
            Some("(\"id\" > 1)"),
            &DEFAULT,
            50,
            1500,
            None,
            // The raw filter channel (DBR-04) has no part in these fixtures.
            None,
        )
        .unwrap();
        assert!(
            paged.sql.ends_with("LIMIT 50 OFFSET 0"),
            "a seek skips nothing, got: {}",
            paged.sql
        );
    }

    #[test]
    fn tsql_keyset_never_emits_select_null_fallback() {
        let columns = vec![key_column("id")];
        let order = order_spec(vec![("id".to_string(), false)], vec!["id".to_string()]);
        let paged = table_read_sql::build_paged_select_sql(
            "users",
            &columns,
            None,
            &order,
            PagingMode::Keyset,
            Some("(\"id\" > 1)"),
            &TSQL,
            50,
            0,
            None,
            // The raw filter channel (DBR-04) has no part in these fixtures.
            None,
        )
        .unwrap();
        assert!(
            !paged.sql.contains("(SELECT NULL)"),
            "a seek always has an order, got: {}",
            paged.sql
        );
        assert!(
            paged.sql.ends_with("OFFSET 0 ROWS FETCH NEXT 50 ROWS ONLY"),
            "the dialect's own clause is used, got: {}",
            paged.sql
        );
        assert!(!paged.sql.contains("LIMIT"), "got: {}", paged.sql);
    }
}

mod executor_paging;

/// The three refusals the paging contract has.
///
/// They exist for a caller that **insists** on keyset paging: a caller that
/// does not insist gets a page read by offset and a reason in the answer.
/// A degradation is not an error — an error would be a page the user cannot
/// read at all.
mod refusals {
    use super::*;

    fn plan(reason: Option<KeysetUnavailableReason>, predicate: Option<&str>) -> PagingPlan {
        PagingPlan {
            mode: PagingMode::Offset,
            order: order_spec(vec![("id".to_string(), false)], vec!["id".to_string()]),
            seek_order: None,
            predicate: predicate.map(str::to_string),
            unavailable_reason: reason,
        }
    }

    #[test]
    fn a_caller_that_does_not_insist_is_never_refused() {
        let plan = plan(Some(KeysetUnavailableReason::DriverUnsupported), None);
        assert_eq!(
            keyset_refusal(&plan, false, 0),
            None,
            "degrading is the normal path; an error would be a page the user cannot read"
        );
    }

    #[test]
    fn keyset_unavailable_is_refused_when_the_caller_insists() {
        let plan = plan(Some(KeysetUnavailableReason::NoStableOrder), None);
        let message = keyset_refusal(&plan, true, 0).expect("the refusal");
        assert!(
            message.starts_with("grid.paging.keysetUnavailable: "),
            "the prefix is part of the contract, got: {message}"
        );
        assert!(
            message.contains("no key"),
            "the reason has to say why, got: {message}"
        );
    }

    /// The cursor is the **client's** mistake, and it is a different
    /// failure from "this page cannot be read by seek".
    ///
    /// The plan here is a **real** one: a boundary of one value sent for an
    /// order of two columns. A hand-made plan would prove nothing — it
    /// would only prove that the refusal function reads the field it is
    /// given.
    #[test]
    fn a_stale_cursor_is_refused_as_an_invalidated_cursor() {
        let columns = vec![key_column("id"), plain_column("name", false)];
        let order = order_spec(vec![("name".to_string(), false)], vec!["id".to_string()]);
        let decision = crate::table_browsing::paging::keyset_decision(order, &columns);
        let stale = vec![CursorValue::Integer(2)];
        let driver = MockDriver::new(
            "postgres",
            MockDriverOptions {
                supports_keyset_pagination: true,
                ..Default::default()
            },
        );
        let plan = resolve_paging(
            driver.as_ref(),
            &decision,
            Some(&stale),
            1,
            &crate::table_browsing::executor::tests::DEFAULT,
            50,
        );
        assert_eq!(
            plan.unavailable_reason,
            Some(KeysetUnavailableReason::StaleCursor),
            "the boundary does not fit the order: that is a stale cursor"
        );
        let message = keyset_refusal(&plan, true, 0).expect("the refusal");
        assert!(
            message.starts_with("grid.paging.cursorInvalidated: "),
            "the prefix is part of the contract, got: {message}"
        );
    }

    #[test]
    fn cursor_too_deep_is_refused_past_the_chain_limit() {
        let plan = plan(None, Some("(\"id\" > 1)"));
        let message = keyset_refusal(&plan, true, 100_000).expect("the refusal");
        assert!(
            message.starts_with("grid.paging.cursorTooDeep: "),
            "the prefix is part of the contract, got: {message}"
        );
    }

    #[test]
    fn a_shallow_chain_is_not_refused() {
        let plan = plan(None, Some("(\"id\" > 1)"));
        assert_eq!(keyset_refusal(&plan, true, 3), None);
    }
}
