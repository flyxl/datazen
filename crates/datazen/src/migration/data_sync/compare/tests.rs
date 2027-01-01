use super::*;
use crate::migration::data_sync::model::ChangeOperation;

fn i(n: i64) -> Option<Value> {
    Some(Value::Integer(n))
}
fn s(v: &str) -> Option<Value> {
    Some(Value::String(v.into()))
}

fn cols() -> Vec<String> {
    vec!["id".into(), "name".into(), "age".into()]
}

#[test]
fn merge_insert_update_delete_unchanged() {
    let opts = SyncOptions::default();
    let source = vec![
        vec![i(1), s("a"), i(10)],
        vec![i(2), s("b"), i(20)],
        vec![i(4), s("d"), i(40)],
    ];
    let target = vec![
        vec![i(1), s("a"), i(10)],
        vec![i(2), s("b"), i(99)],
        vec![i(3), s("c"), i(30)],
    ];
    let changes = compare_sorted_rows(&source, &target, &[0], &cols(), &opts).unwrap();
    assert_eq!(changes.len(), 4);
    assert_eq!(changes[0].operation, ChangeOperation::Unchanged);
    assert_eq!(changes[1].operation, ChangeOperation::Update);
    assert_eq!(changes[1].changed_columns, vec!["age".to_string()]);
    assert_eq!(changes[2].operation, ChangeOperation::Delete);
    assert!(!changes[2].selected);
    assert_eq!(changes[3].operation, ChangeOperation::Insert);
    assert!(changes[3].selected);
}

#[test]
fn composite_pk_and_type_strictness() {
    let opts = SyncOptions::default();
    let source = vec![vec![i(1), s("east"), i(0)], vec![i(1), s("west"), i(1)]];
    let target = vec![vec![i(1), s("east"), i(0)], vec![i(1), s("west"), s("1")]];
    let cols = vec!["tenant".into(), "region".into(), "n".into()];
    let changes = compare_sorted_rows(&source, &target, &[0, 1], &cols, &opts).unwrap();
    assert_eq!(changes[0].operation, ChangeOperation::Unchanged);
    assert_eq!(changes[1].operation, ChangeOperation::Update);
    assert_eq!(changes[1].changed_columns, vec!["n".to_string()]);
}

#[test]
fn null_not_equal_empty_string() {
    let opts = SyncOptions::default();
    let source = vec![vec![i(1), None]];
    let target = vec![vec![i(1), s("")]];
    let cols = vec!["id".into(), "note".into()];
    let changes = compare_sorted_rows(&source, &target, &[0], &cols, &opts).unwrap();
    assert_eq!(changes[0].operation, ChangeOperation::Update);
}

#[test]
fn cmp_values_orders_and_cross_type_rank() {
    assert_eq!(cmp_values(&Value::Null, &Value::Integer(1)), Ordering::Less);
    assert_eq!(
        cmp_values(&Value::Integer(1), &Value::Integer(2)),
        Ordering::Less
    );
    assert_eq!(
        cmp_values(&Value::String("a".into()), &Value::String("b".into())),
        Ordering::Less
    );
    assert_eq!(
        cmp_keys(
            &[Value::Integer(1)],
            &[Value::Integer(1), Value::Integer(2)]
        ),
        Ordering::Less
    );
    assert_eq!(
        cmp_values(&Value::Bool(false), &Value::Bool(true)),
        Ordering::Less
    );
    assert_eq!(
        cmp_values(&Value::Float(1.0), &Value::Float(2.0)),
        Ordering::Less
    );
    assert_eq!(
        cmp_values(&Value::Bytes(vec![1]), &Value::Bytes(vec![2])),
        Ordering::Less
    );
    assert_eq!(
        cmp_values(&Value::Timestamp("a".into()), &Value::Timestamp("b".into())),
        Ordering::Less
    );
    assert_ne!(
        cmp_values(
            &Value::Json(serde_json::json!({"a": 1})),
            &Value::Json(serde_json::json!({"b": 2}))
        ),
        Ordering::Equal
    );
    assert_eq!(
        cmp_values(&Value::Integer(1), &Value::String("1".into())),
        Ordering::Less
    );
}

#[tokio::test]
async fn paged_source_matches_full_merge() {
    let opts = SyncOptions {
        batch_size: 2,
        ..SyncOptions::default()
    };
    let source_data = vec![
        vec![i(1), s("a")],
        vec![i(2), s("b")],
        vec![i(3), s("c")],
        vec![i(5), s("e")],
    ];
    let target_data = vec![vec![i(1), s("a")], vec![i(2), s("B")], vec![i(4), s("d")]];
    let cols = vec!["id".into(), "name".into()];
    let mut src = SliceRowSource::new(source_data.clone(), vec![0]).unwrap();
    let mut tgt = SliceRowSource::new(target_data.clone(), vec![0]).unwrap();
    let table = compare_table_pages(
        "users",
        "clients",
        &[0],
        &cols,
        &opts,
        &mut src,
        &mut tgt,
        None,
    )
    .await
    .unwrap();
    assert_eq!(table.source_table, "users");
    assert_eq!(table.target_table, "clients");
    assert_eq!(table.insert_count(), 2); // 3 and 5
    assert_eq!(table.update_count(), 1);
    assert_eq!(table.delete_count(), 1);
    assert_eq!(table.unchanged_row_count(), 1);
}

#[tokio::test]
async fn cancel_stops_compare() {
    let opts = SyncOptions::default();
    let mut src = SliceRowSource::new(vec![vec![i(1), s("a")]], vec![0]).unwrap();
    let mut tgt = SliceRowSource::new(vec![vec![i(1), s("a")]], vec![0]).unwrap();
    let flag = Arc::new(AtomicBool::new(true));
    let err = compare_table_pages(
        "t",
        "t",
        &[0],
        &["id".into(), "n".into()],
        &opts,
        &mut src,
        &mut tgt,
        Some(flag),
    )
    .await
    .unwrap_err();
    assert!(matches!(err, DataSyncError::Cancelled(_)));
}

#[test]
fn pk_index_out_of_bounds() {
    let opts = SyncOptions::default();
    let err = compare_sorted_rows(&[vec![i(1)]], &[vec![i(1)]], &[3], &["id".into()], &opts)
        .unwrap_err();
    assert!(err.to_string().contains("out of row bounds"));
}

#[tokio::test]
async fn empty_tables_are_matched_with_no_rows() {
    let opts = SyncOptions::default();
    let mut src = SliceRowSource::new(vec![], vec![0]).unwrap();
    let mut tgt = SliceRowSource::new(vec![], vec![0]).unwrap();
    let table = compare_table_pages(
        "t",
        "t",
        &[0],
        &["id".into()],
        &opts,
        &mut src,
        &mut tgt,
        None,
    )
    .await
    .unwrap();
    assert!(!table.has_row_differences());
    assert!(table.rows.is_empty());
}
#[tokio::test]
async fn unchanged_rows_are_counted_without_retaining_values() {
    let rows = (0..5000)
        .map(|n| vec![i(n), s("unchanged")])
        .collect::<Vec<_>>();
    let mut src = SliceRowSource::new(rows.clone(), vec![0]).unwrap();
    let mut tgt = SliceRowSource::new(rows, vec![0]).unwrap();
    let table = compare_table_pages(
        "t",
        "t",
        &[0],
        &["id".into(), "name".into()],
        &SyncOptions::default(),
        &mut src,
        &mut tgt,
        None,
    )
    .await
    .unwrap();
    assert_eq!(table.unchanged_row_count(), 5000);
    assert!(table.rows.is_empty());
    assert_eq!(table.columns, vec!["id", "name"]);
}

#[tokio::test]
async fn difference_limit_returns_error_instead_of_partial_approval() {
    let rows = (0..=MAX_DIFF_ROWS as i64).map(|n| vec![i(n)]).collect();
    let mut src = SliceRowSource::new(rows, vec![0]).unwrap();
    let mut tgt = SliceRowSource::new(vec![], vec![0]).unwrap();
    let err = compare_table_pages(
        "t",
        "t",
        &[0],
        &["id".into()],
        &SyncOptions::default(),
        &mut src,
        &mut tgt,
        None,
    )
    .await
    .unwrap_err();
    assert!(err.to_string().contains("review limit"));
}

#[test]
fn malformed_and_non_monotone_pages_are_rejected() {
    let columns = vec!["id".into()];
    assert!(validate_page(&[vec![i(1), i(2)]], &[0], &columns, None).is_err());
    assert!(validate_page(&[vec![None]], &[0], &columns, None).is_err());
    assert!(validate_page(&[vec![i(1)], vec![i(1)]], &[0], &columns, None).is_err());
    assert!(validate_page(&[vec![i(2)], vec![i(1)]], &[0], &columns, None).is_err());
    assert!(validate_page(
        &[vec![s("B")]],
        &[0],
        &columns,
        Some(&[Value::String("a".into())])
    )
    .is_err());
}

struct RepeatedPage;
#[async_trait]
impl RowPageSource for RepeatedPage {
    async fn next_page(
        &mut self,
        _: Option<&[Value]>,
        _: u32,
    ) -> Result<Vec<Row>, DataSyncError> {
        Ok(vec![vec![i(1)]])
    }

    fn normalize_key(&self, key: &[Value]) -> Result<Vec<SyncKeyValue>, DataSyncError> {
        key.iter()
            .map(|value| SyncKeyValue::from_value(value).map_err(DataSyncError::validation))
            .collect()
    }
}

struct ContractRows {
    rows: Vec<Row>,
    contracts: Vec<datazen_driver_api::SyncKeyContract>,
    served: bool,
}

#[async_trait]
impl RowPageSource for ContractRows {
    async fn next_page(
        &mut self,
        _: Option<&[Value]>,
        _: u32,
    ) -> Result<Vec<Row>, DataSyncError> {
        if self.served {
            Ok(Vec::new())
        } else {
            self.served = true;
            Ok(self.rows.clone())
        }
    }

    fn normalize_key(&self, key: &[Value]) -> Result<Vec<SyncKeyValue>, DataSyncError> {
        if key.len() != self.contracts.len() {
            return Err(DataSyncError::validation("test key arity mismatch"));
        }
        key.iter()
            .zip(&self.contracts)
            .map(|(value, contract)| {
                contract
                    .normalize(&Some(value.clone()))
                    .map_err(DataSyncError::validation)
            })
            .collect()
    }
}

fn contract_rows(
    rows: Vec<Row>,
    contracts: Vec<datazen_driver_api::SyncKeyContract>,
) -> ContractRows {
    ContractRows {
        rows,
        contracts,
        served: false,
    }
}

#[tokio::test]
async fn normalized_text_decimal_timestamp_and_composite_keys_compare() {
    use datazen_driver_api::{SyncKeyCollation, SyncKeyContract, SyncKeyKind};
    let contracts = vec![
        SyncKeyContract::reject_nulls(SyncKeyKind::Text {
            collation: SyncKeyCollation::Binary,
        }),
        SyncKeyContract::reject_nulls(SyncKeyKind::Decimal { scale: None }),
        SyncKeyContract::reject_nulls(SyncKeyKind::Timestamp {
            with_timezone: true,
            precision: 6,
        }),
    ];
    let source_row = vec![
        s("tenant"),
        Some(Value::String("1.20".into())),
        Some(Value::String("2026-01-01T00:00:00+08:00".into())),
        s("source"),
    ];
    let target_row = vec![
        s("tenant"),
        Some(Value::String("1.2".into())),
        Some(Value::String("2025-12-31T16:00:00Z".into())),
        s("target"),
    ];
    let mut source = contract_rows(vec![source_row], contracts.clone());
    let mut target = contract_rows(vec![target_row], contracts);
    let result = compare_table_pages(
        "source",
        "target",
        &[0, 1, 2],
        &[
            "tenant".into(),
            "amount".into(),
            "created".into(),
            "value".into(),
        ],
        &SyncOptions::default(),
        &mut source,
        &mut target,
        None,
    )
    .await
    .unwrap();
    assert_eq!(result.rows.len(), 1);
    assert_eq!(result.rows[0].operation, ChangeOperation::Update);
    assert!(matches!(
        result.rows[0].key[0],
        Value::String(ref value) if value == "tenant"
    ));
}

#[tokio::test]
async fn duplicate_normalized_keys_fail_closed_before_changes() {
    use datazen_driver_api::{SyncKeyCollation, SyncKeyContract, SyncKeyKind};
    let contract = SyncKeyContract::reject_nulls(SyncKeyKind::Text {
        collation: SyncKeyCollation::Binary,
    });
    let mut source = contract_rows(
        vec![vec![s("a"), s("one")], vec![s("a"), s("two")]],
        vec![contract.clone()],
    );
    let mut target = contract_rows(Vec::new(), vec![contract]);
    let err = compare_table_pages(
        "source",
        "target",
        &[0],
        &["id".into(), "value".into()],
        &SyncOptions::default(),
        &mut source,
        &mut target,
        None,
    )
    .await
    .unwrap_err();
    assert!(err.to_string().contains("strictly increasing"));
}

#[tokio::test]
async fn source_and_target_key_domains_cannot_be_coerced() {
    use datazen_driver_api::{SyncKeyContract, SyncKeyKind};
    let integer = SyncKeyContract::reject_nulls(SyncKeyKind::Integer { unsigned: false });
    let text = SyncKeyContract::reject_nulls(SyncKeyKind::Text {
        collation: datazen_driver_api::SyncKeyCollation::Binary,
    });
    let mut source = contract_rows(vec![vec![i(1)]], vec![integer]);
    let mut target = contract_rows(vec![vec![s("1")]], vec![text]);
    let err = compare_table_pages(
        "source",
        "target",
        &[0],
        &["id".into()],
        &SyncOptions::default(),
        &mut source,
        &mut target,
        None,
    )
    .await
    .unwrap_err();
    assert!(err.to_string().contains("contracts differ"));
}

#[tokio::test]
async fn repeated_page_is_not_silently_treated_as_eof() {
    let mut src = RepeatedPage;
    let mut tgt = SliceRowSource::new(vec![], vec![0]).unwrap();
    let err = compare_table_pages(
        "t",
        "t",
        &[0],
        &["id".into()],
        &SyncOptions::default(),
        &mut src,
        &mut tgt,
        None,
    )
    .await
    .unwrap_err();
    assert!(err.to_string().contains("not strictly increasing"));
}
#[tokio::test]
async fn test_tester_composite_integer_keys_across_single_row_pages() {
    let rows = vec![
        vec![i(-1), i(99), s("a")],
        vec![i(0), i(-1), s("b")],
        vec![i(0), i(0), s("c")],
    ];
    let mut source = SliceRowSource::new(rows.clone(), vec![0, 1]).unwrap();
    let mut target =
        SliceRowSource::new(vec![rows[0].clone(), rows[2].clone()], vec![0, 1]).unwrap();
    let options = SyncOptions {
        batch_size: 1,
        ..SyncOptions::default()
    };
    let result = compare_table_pages(
        "source",
        "target",
        &[0, 1],
        &["k1".into(), "k2".into(), "value".into()],
        &options,
        &mut source,
        &mut target,
        None,
    )
    .await
    .unwrap();
    assert_eq!(result.unchanged_count, 2);
    assert_eq!(result.rows.len(), 1);
    assert_eq!(
        serde_json::to_value(&result.rows[0].key).unwrap(),
        serde_json::json!([0, -1])
    );
    assert_eq!(result.primary_keys, vec!["k1", "k2"]);
}

#[tokio::test]
async fn sink_path_accepts_large_change_sets_without_review_buffer_limit() {
    #[derive(Default)]
    struct CountingSink {
        changes: usize,
    }

    #[async_trait::async_trait]
    impl RowChangeSink for CountingSink {
        async fn push(&mut self, _change: RowChange) -> Result<(), DataSyncError> {
            self.changes += 1;
            Ok(())
        }

        async fn unchanged(&mut self) -> Result<(), DataSyncError> {
            Ok(())
        }
    }

    let rows = (0..10_001)
        .map(|key| vec![Some(Value::Integer(key))])
        .collect();
    let mut source = SliceRowSource::new(rows, vec![0]).unwrap();
    let mut target = SliceRowSource::new(Vec::new(), vec![0]).unwrap();
    let mut sink = CountingSink::default();
    let result = compare_table_pages_to_sink(
        "users",
        "users",
        &[0],
        &["id".into()],
        &SyncOptions::default(),
        &mut source,
        &mut target,
        None,
        &mut sink,
    )
    .await
    .unwrap();
    assert_eq!(sink.changes, 10_001);
    assert_eq!(result.unchanged_count, 0);
    assert!(result.rows.is_empty());
}

#[test]
fn test_tester_review_page_byte_limit_and_explicit_null_are_rejected() {
    let columns = vec!["id".into(), "payload".into()];
    let oversized = vec![vec![i(1), Some(Value::String("x".repeat(8 * 1024 * 1024)))]];
    assert!(validate_page(&oversized, &[0], &columns, None)
        .unwrap_err()
        .to_string()
        .contains("8 MiB"));
    assert!(
        validate_page(&[vec![Some(Value::Null), s("v")]], &[0], &columns, None)
            .unwrap_err()
            .to_string()
            .contains("non-null")
    );
    assert!(
        validate_page(&vec![vec![i(1), s("v")]; 1001], &[0], &columns, None)
            .unwrap_err()
            .to_string()
            .contains("1000 rows")
    );
}
