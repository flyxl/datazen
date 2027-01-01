use super::*;

fn scope(birth: u8, limit: u16) -> ScalarTableHistory {
    ScalarTableHistory::from_verified(
        [birth; 32],
        [2; 32],
        [3; 32],
        [4; 32],
        &ScalarReportProjection {
            table: "sales".into(),
            primary_key: "id".into(),
            additional: vec!["value".into()],
            limit,
        },
    )
    .unwrap()
}
fn table(values: impl IntoIterator<Item = ReportScalar>) -> ScalarReportTable {
    ScalarReportTable {
        columns: vec!["id".into(), "value".into()],
        rows: values
            .into_iter()
            .enumerate()
            .map(|(i, v)| vec![ReportScalar::Integer(i as i64), v])
            .collect(),
    }
}

#[test]
fn reopen_offline_preserves_scalar_types_bits_and_exact_owner() {
    use ReportScalar::*;
    let d = tempfile::tempdir().unwrap();
    let root = File::open(d.path()).unwrap();
    let s = scope(1, 256);
    let values = || {
        [
            Null,
            Integer(i64::MIN),
            Integer(i64::MAX),
            Real(-0.0),
            Real(f64::from_bits(1)),
            Text("文字\0\n".into()),
            Text("".into()),
        ]
    };
    let id = Uuid::new_v4();
    s.publish(&root, id, table(values()), || true).unwrap();
    let empty = Uuid::new_v4();
    s.publish(&root, empty, table([]), || true).unwrap();
    drop(root);
    let root = File::open(d.path()).unwrap();
    assert_eq!(s.list(&root, || true).unwrap().len(), 2);
    assert!(s.publish(&root, id, table([]), || true).is_none());
    let result = s.read(&root, id, || true).unwrap();
    assert_eq!(result.columns, table([]).columns);
    assert_eq!(result.rows, table(values()).rows);
    assert!(matches!(&result.rows[3][1], Real(n) if n.to_bits()==(-0.0_f64).to_bits()));
    assert!(s.read(&root, empty, || true).unwrap().rows.is_empty());
    assert!(scope(9, 256).read(&root, id, || true).is_none());
    assert!(scope(1, 12).list(&root, || true).unwrap().is_empty());
    let calls = std::cell::Cell::new(0);
    assert!(s
        .publish(&root, Uuid::new_v4(), table([]), || {
            calls.set(calls.get() + 1);
            calls.get() < 3
        })
        .is_none());
    assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 2);
}
#[test]
fn malformed_shape_budget_and_nonfinite_are_refused_on_both_boundaries() {
    use ReportScalar::*;
    let d = tempfile::tempdir().unwrap();
    let root = File::open(d.path()).unwrap();
    let s = scope(1, 256);
    for input in [
        table([Real(f64::INFINITY)]),
        table([Text("x".repeat(4097))]),
        table((0..16).map(|_| Text("x".repeat(4096)))),
        table((0..257).map(|_| Null)),
        ScalarReportTable {
            columns: table([]).columns,
            rows: vec![vec![Null, Null]],
        },
    ] {
        assert!(s.publish(&root, Uuid::new_v4(), input, || true).is_none());
    }
    assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 0);
    let id = Uuid::new_v4();
    s.publish(&root, id, table([Integer(42)]), || true).unwrap();
    let path = d.path().join(event_name(&s.key, id));
    let good: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    for bad in [
        serde_json::json!([[{"Integer":0},{"RealBits":f64::NAN.to_bits()}]]),
        serde_json::json!([[{"Integer":0},{"Text":"x".repeat(4097)}]]),
        serde_json::json!([[{"Integer":0},{"Blob":"a"}]]),
        serde_json::json!([[{"Integer":0}]]),
        serde_json::Value::Array(
            (0..16)
                .map(|i| serde_json::json!([{"Integer":i},{"Text":"x".repeat(4096)}]))
                .collect(),
        ),
    ] {
        let mut doc = good.clone();
        doc["scalar"]["rows"] = bad;
        std::fs::write(&path, serde_json::to_vec(&doc).unwrap()).unwrap();
        assert!(s.read(&root, id, || true).is_none());
        assert!(s.list(&root, || true).is_none());
    }
}
