use super::*;

#[test]
fn native_unordered_cannot_be_resorted_by_keyset_or_a_reused_cursor() {
    let driver = MockDriver::new(
        "postgres",
        MockDriverOptions {
            supports_keyset_pagination: true,
            ..MockDriverOptions::default()
        },
    );
    let dialect = LegacySqlDialect::new(driver.as_ref());
    let schema = schema();
    let prepare = |shape| {
        assemble_statements(
            driver.as_ref(),
            &dialect,
            &schema,
            "app",
            None,
            "users",
            shape,
        )
    };
    let none = NativeTableDefaultOrder::Unordered;
    let legacy = prepare(ReadQueryShape {
        default_order_columns: Some(&[]),
        ..shape()
    })
    .expect("legacy transport stays byte-compatible, even for its empty override");
    assert!(legacy.select.contains("ORDER BY"), "{}", legacy.select);

    for page in [0, 2] {
        let read = prepare(ReadQueryShape {
            native_default_order: none,
            page,
            ..shape()
        })
        .expect("the native page is readable without an order");
        assert!(!read.select.contains("ORDER BY"), "{}", read.select);
        assert_eq!(
            read.plan.mode,
            datazen_driver_api::keyset::PagingMode::Offset
        );
        assert!(read.plan.seek_order.is_none());
        assert!(read.plan.predicate.is_none());
    }
    assert!(matches!(
        prepare(ReadQueryShape {
            native_default_order: none,
            after_key: Some(&[]),
            ..shape()
        }),
        Err(TableReadError::Validation(_)),
    ));
    assert!(matches!(
        prepare(ReadQueryShape {
            native_default_order: none,
            require_keyset: true,
            ..shape()
        }),
        Err(TableReadError::Validation(_)),
    ));
}

#[test]
fn native_default_at_assembly_prefers_authoritative_single_pk_only_after_manual_sort() {
    let driver = driver();
    let dialect = LegacySqlDialect::new(driver.as_ref());
    let prepare = |schema: &TableSchema, shape| {
        assemble_statements(
            driver.as_ref(),
            &dialect,
            schema,
            "app",
            None,
            "users",
            shape,
        )
        .expect("assembly")
    };
    let desc = NativeTableDefaultOrder::SinglePrimaryKeyDescending;
    let mut target = schema();
    target.columns[0].is_primary_key = false;
    // A stale column flag must not override the normalized scoped key.
    let pk = prepare(
        &target,
        ReadQueryShape {
            native_default_order: desc,
            ..shape()
        },
    );
    assert_eq!(pk.plan.order.columns.len(), 1);
    assert_eq!(pk.plan.order.columns[0].column, "id");
    assert!(pk.plan.order.columns[0].descending);

    let user = [SortCondition {
        column: "name".into(),
        descending: false,
    }];
    let manual = prepare(
        &target,
        ReadQueryShape {
            sorts: Some(&user),
            ..shape()
        },
    );
    for policy in [desc, NativeTableDefaultOrder::Unordered] {
        let combined = prepare(
            &target,
            ReadQueryShape {
                native_default_order: policy,
                sorts: Some(&user),
                ..shape()
            },
        );
        assert_eq!(manual.select, combined.select);
    }

    target.primary_keys.push("name".into());
    let composite_default = prepare(&target, shape());
    let composite_desc = prepare(
        &target,
        ReadQueryShape {
            native_default_order: desc,
            ..shape()
        },
    );
    assert_eq!(composite_default.select, composite_desc.select);

    target.primary_keys.clear();
    let keyless_default = prepare(&target, shape());
    let keyless_desc = prepare(
        &target,
        ReadQueryShape {
            native_default_order: desc,
            ..shape()
        },
    );
    assert_eq!(keyless_default.select, keyless_desc.select);
}

#[test]
fn exact_plan_carries_the_count_built_for_it() {
    let driver = driver();
    let dialect = LegacySqlDialect::new(driver.as_ref());
    let schema = schema();
    let assembled = assemble_statements(
        driver.as_ref(),
        &dialect,
        &schema,
        "app",
        None,
        "users",
        shape(),
    )
    .expect("assembly");
    // The exact plan runs the same COUNT(*) the fallback would run —
    // one statement, one place (DB-15).
    assert_eq!(assembled.count_plan, CountPlan::Exact);
    assert_eq!(
        assembled.count_statement.as_deref(),
        Some(assembled.exact_count_statement.as_str())
    );
    assert!(assembled.select.to_uppercase().contains("SELECT"));
}

#[test]
fn an_estimate_plan_runs_the_drivers_estimate_statement() {
    let driver = MockDriver::new(
        "postgres",
        MockDriverOptions {
            count_estimate_rows: Some(5),
            count_strategy: Some(CountStrategy::Estimated),
            ..MockDriverOptions::default()
        },
    );
    let dialect = LegacySqlDialect::new(driver.as_ref());
    let schema = schema();
    let assembled = assemble_statements(
        driver.as_ref(),
        &dialect,
        &schema,
        "app",
        None,
        "users",
        shape(),
    )
    .expect("assembly");
    assert_eq!(assembled.count_plan, CountPlan::Estimated);
    let estimate = assembled.count_statement.expect("estimate statement");
    assert_ne!(estimate, assembled.exact_count_statement);
    // The exact COUNT(*) still exists for the fallback and the preview.
    assert!(!assembled.exact_count_statement.is_empty());
}

#[test]
fn skip_count_reuses_and_runs_no_count_statement() {
    let driver = driver();
    let dialect = LegacySqlDialect::new(driver.as_ref());
    let schema = schema();
    let shape = ReadQueryShape {
        skip_count: true,
        ..shape()
    };
    let assembled = assemble_statements(
        driver.as_ref(),
        &dialect,
        &schema,
        "app",
        None,
        "users",
        shape,
    )
    .expect("assembly");
    assert_eq!(assembled.count_plan, CountPlan::Reuse);
    assert!(assembled.count_statement.is_none());
    // The exact count still exists for the preview to show.
    assert!(!assembled.exact_count_statement.is_empty());
}

#[tokio::test]
async fn malformed_legacy_estimate_artifact_cannot_trigger_a_second_read() {
    let driver = MockDriver::new(
        "postgres",
        MockDriverOptions {
            count_estimate_rows: Some(5),
            count_strategy: Some(CountStrategy::Estimated),
            ..MockDriverOptions::default()
        },
    );
    let runner = CapturingRunner {
        outputs: vec![
            schema_output(),
            json!({"kind": "rows", "statementIndex": 0, "rows": ["not a row"]}),
        ],
        queries: std::sync::Mutex::new(Vec::new()),
    };
    let error = read_table_page(
        driver.as_ref(), read_request(), Counter::ZERO, context(), &runner,
    ).await.unwrap_err();
    assert!(matches!(error, TableReadError::Validation(_)));
    assert_eq!(error.to_string(), "Invalid table result rows");
    assert_eq!(runner.queries.lock().unwrap().len(), 1);
}
