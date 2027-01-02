use crate::migration::schema_diff::{
    api::read_target_object_catalog,
    object_identity::{SchemaObjectDependencySnapshot, SchemaObjectIdentity},
    object_selection::{
        object_identity, resolve_object_selectors, unique_object_selectors, ObjectSelectionError,
    },
};
use datazen_driver_api::{ConnectionConfig, DatabaseDriver, DatabaseObject, ObjectKind, Value};
use datazen_driver_sqlite::SqliteDriver;
use std::path::Path;

fn object(
    kind: &str,
    schema: Option<&str>,
    name: &str,
    signature: Option<&str>,
    target_schema: Option<&str>,
    target_name: Option<&str>,
) -> DatabaseObject {
    DatabaseObject {
        kind: kind.into(),
        schema: schema.map(str::to_owned),
        name: name.into(),
        signature: signature.map(str::to_owned),
        target_schema: target_schema.map(str::to_owned),
        target_name: target_name.map(str::to_owned),
    }
}

// Exact prior Core raw identity projections and typed selection loop, frozen only
// as the before-side oracle. Strict decoding and the legacy fallback differ.
fn legacy_identity(object: &DatabaseObject) -> SchemaObjectIdentity {
    SchemaObjectIdentity {
        kind: ObjectKind::parse(&object.kind).unwrap_or(ObjectKind::Table),
        schema: object.schema.clone(),
        name: object.name.clone(),
        signature: object.signature.clone(),
        target_schema: object.target_schema.clone(),
        target_name: object.target_name.clone(),
    }
}

fn legacy_strict_identity(object: &DatabaseObject) -> Option<SchemaObjectIdentity> {
    Some(SchemaObjectIdentity {
        kind: ObjectKind::parse(&object.kind)?,
        schema: object.schema.clone(),
        name: object.name.clone(),
        signature: object.signature.clone(),
        target_schema: object.target_schema.clone(),
        target_name: object.target_name.clone(),
    })
}

fn legacy_resolve(
    selectors: &[DatabaseObject],
    catalog: &[DatabaseObject],
    side: &str,
) -> Result<Vec<DatabaseObject>, ObjectSelectionError> {
    let mut selected = Vec::with_capacity(selectors.len());
    for selector in selectors {
        let wanted = legacy_identity(selector);
        let matches = catalog
            .iter()
            .filter(|candidate| legacy_identity(candidate) == wanted)
            .collect::<Vec<_>>();
        if matches.len() != 1 {
            return Err(ObjectSelectionError::MissingOrAmbiguous {
                side: side.to_string(),
                identity: wanted.display_key(),
            });
        }
        selected.push(matches[0].clone());
    }
    Ok(selected)
}

#[test]
fn typed_identity_projection_and_selector_index_match_legacy_paths() {
    let view = object("VIEW", None, "Vü", None, None, None);
    let empty_schema = object("view", Some(""), "Vü", None, None, None);
    let literal_case = object("view", None, "vü", None, None, None);
    let routine = object("function", Some("public"), "f", Some("integer"), None, None);
    let other_overload = object("function", Some("public"), "f", Some("text"), None, None);
    let empty_signature = object("function", Some("public"), "f", Some(""), None, None);
    let absent_signature = object("function", Some("public"), "f", None, None, None);
    let procedure = object(
        "procedure",
        Some("public"),
        "f",
        Some("integer"),
        None,
        None,
    );
    let trigger = object(
        "trigger",
        Some("public"),
        "audit",
        None,
        Some("public"),
        Some("orders"),
    );
    let other_trigger = object(
        "trigger",
        Some("public"),
        "audit",
        None,
        Some("public"),
        Some("invoices"),
    );
    let other_target_scope = object(
        "trigger",
        Some("public"),
        "audit",
        None,
        Some("archive"),
        Some("orders"),
    );
    let no_target_scope = object(
        "trigger",
        Some("public"),
        "audit",
        None,
        None,
        Some("orders"),
    );
    let table = object("table", Some("public"), "t", None, None, None);
    let unknown = object("unknown", Some("public"), "t", None, None, None);
    let spaced_kind = object(" view", Some("public"), "t", None, None, None);
    let sequence = object("sequence", Some("public"), "s", None, None, None);
    let custom_type = object("type", Some("public"), "enum", None, None, None);
    let catalog = vec![
        view.clone(),
        empty_schema.clone(),
        literal_case.clone(),
        routine.clone(),
        other_overload.clone(),
        empty_signature.clone(),
        absent_signature.clone(),
        procedure.clone(),
        trigger.clone(),
        other_trigger.clone(),
        other_target_scope.clone(),
        no_target_scope.clone(),
        table.clone(),
        sequence.clone(),
        custom_type.clone(),
    ];
    for raw in catalog.iter().chain([&unknown, &spaced_kind]) {
        assert_eq!(object_identity(raw), legacy_identity(raw));
        assert_eq!(
            SchemaObjectIdentity::from_database_object(raw),
            legacy_strict_identity(raw)
        );
    }
    assert!(SchemaObjectIdentity::from_database_object(&unknown).is_none());
    assert!(SchemaObjectIdentity::from_database_object(&spaced_kind).is_none());
    assert_eq!(object_identity(&unknown), object_identity(&table));
    assert_eq!(object_identity(&spaced_kind), object_identity(&table));
    assert_ne!(object_identity(&view), object_identity(&empty_schema));
    assert_ne!(object_identity(&routine), object_identity(&procedure));
    assert_ne!(
        object_identity(&empty_signature),
        object_identity(&absent_signature)
    );
    assert_ne!(
        object_identity(&trigger),
        object_identity(&other_target_scope)
    );
    assert_ne!(object_identity(&trigger), object_identity(&other_trigger));

    let missing = object("sequence", Some("missing"), "not_found", None, None, None);
    let mut duplicate_catalog = catalog.clone();
    let mut alternate_kind = routine.clone();
    alternate_kind.kind = "FUNCTION".into();
    duplicate_catalog.extend([alternate_kind.clone(), routine.clone()]);
    let mut unknown_catalog = catalog.clone();
    unknown_catalog.push(unknown.clone());
    let requests = vec![
        vec![],
        vec![custom_type.clone(), sequence.clone(), view.clone()],
        vec![
            other_trigger.clone(),
            routine.clone(),
            other_overload.clone(),
            other_trigger.clone(),
        ],
        vec![
            empty_schema.clone(),
            literal_case,
            empty_signature,
            absent_signature,
        ],
        vec![trigger.clone(), other_target_scope, no_target_scope],
        vec![unknown.clone()],
        vec![spaced_kind.clone()],
        vec![table.clone()],
        vec![alternate_kind.clone()],
        vec![missing.clone(), routine.clone()],
        vec![routine.clone(), missing],
    ];
    let empty_catalog = Vec::new();
    for side in ["source", "target"] {
        for current in [
            &catalog,
            &duplicate_catalog,
            &unknown_catalog,
            &empty_catalog,
        ] {
            for request in &requests {
                let expected = legacy_resolve(request, current, side);
                assert_eq!(
                    resolve_object_selectors(request, current, side),
                    expected,
                    "side={side}, request={request:?}, catalog size={}",
                    current.len()
                );
            }
        }
    }
    assert_eq!(
        resolve_object_selectors(&[unknown.clone()], &catalog, "source").unwrap(),
        vec![table]
    );
    assert!(matches!(
        unique_object_selectors(&[unknown], "source"),
        Err(ObjectSelectionError::UnsupportedKind { .. })
    ));
    assert!(matches!(
        unique_object_selectors(&[routine.clone(), alternate_kind], "source"),
        Err(ObjectSelectionError::DuplicateIdentity { .. })
    ));
    assert!(matches!(
        resolve_object_selectors(&[routine], &duplicate_catalog, "target"),
        Err(ObjectSelectionError::MissingOrAmbiguous { .. })
    ));
}

fn config(path: &Path, read_only: bool) -> ConnectionConfig {
    serde_json::from_value(serde_json::json!({
        "id": "catalog-owner-test", "name": "catalog-owner-test",
        "databaseType": "sqlite", "database": path, "readOnly": read_only,
    }))
    .unwrap()
}

type Rows = Vec<Vec<Option<Value>>>;

async fn independent_readback(path: &Path) -> (Rows, Rows, Rows) {
    let driver = SqliteDriver::new();
    let handle = driver.connect(&config(path, true)).await.unwrap();
    let rows = driver
        .query(&handle, "SELECT id, label FROM sample ORDER BY id")
        .await
        .unwrap()
        .rows;
    let view = driver
        .query(&handle, "SELECT id, label FROM report ORDER BY id")
        .await
        .unwrap()
        .rows;
    let schema = driver
        .query(
            &handle,
            "SELECT type, name, tbl_name, sql FROM sqlite_master ORDER BY type, name",
        )
        .await
        .unwrap()
        .rows;
    driver.disconnect(handle).await.unwrap();
    (rows, view, schema)
}

#[tokio::test]
async fn real_sqlite_target_catalog_keeps_object_then_table_order_and_opaque_dependencies() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("catalog.sqlite");
    std::fs::File::create(&path).unwrap();
    let driver = SqliteDriver::new();
    let handle = driver.connect(&config(&path, false)).await.unwrap();
    for sql in [
        "CREATE TABLE sample (id INTEGER PRIMARY KEY, label TEXT NOT NULL)",
        "INSERT INTO sample VALUES (1, 'unchanged')",
        "CREATE VIEW report AS SELECT id, label FROM sample",
        "CREATE TRIGGER sample_audit AFTER INSERT ON sample BEGIN SELECT NEW.id; END",
    ] {
        driver.execute(&handle, sql).await.unwrap();
    }
    driver.disconnect(handle).await.unwrap();
    let before = independent_readback(&path).await;
    assert_eq!(
        before.0,
        vec![vec![
            Some(Value::Integer(1)),
            Some(Value::String("unchanged".into()))
        ]]
    );
    assert_eq!(before.0, before.1);
    assert_eq!(before.2.len(), 3);
    let bytes = std::fs::read(&path).unwrap();

    let driver = SqliteDriver::new();
    let handle = driver.connect(&config(&path, true)).await.unwrap();
    let mut complete = true;
    let (objects, snapshots) = read_target_object_catalog(
        &driver,
        &handle,
        path.to_str().unwrap(),
        "sqlite",
        None,
        &mut complete,
    )
    .await;
    let expected_objects = vec![
        object("view", None, "report", None, None, None),
        object("trigger", None, "sample_audit", None, None, Some("sample")),
    ];
    assert_eq!(objects, expected_objects);
    // Old catalog completeness means enumeration succeeded, not that an opaque
    // driver supplied complete dependency evidence. Preserve both facts.
    assert!(complete);
    let mut identities = expected_objects
        .iter()
        .map(legacy_identity)
        .collect::<Vec<_>>();
    identities.push(legacy_identity(&object(
        "table",
        Some("main"),
        "sample",
        None,
        None,
        None,
    )));
    let expected_snapshots = identities
        .into_iter()
        .map(|identity| SchemaObjectDependencySnapshot {
            identity,
            dependencies: None,
            type_dependency_usages: None,
            sequence_dependency_usages: None,
        })
        .collect::<Vec<_>>();
    assert_eq!(snapshots, expected_snapshots);
    let reversed_and_repeated = vec![objects[1].clone(), objects[0].clone(), objects[1].clone()];
    assert_eq!(
        resolve_object_selectors(&reversed_and_repeated, &objects, "target").unwrap(),
        reversed_and_repeated
    );
    let wrong_target = object("trigger", None, "sample_audit", None, None, Some("other"));
    assert_eq!(
        resolve_object_selectors(&[wrong_target.clone()], &objects, "target"),
        legacy_resolve(&[wrong_target], &objects, "target")
    );
    let mut prior_incomplete = false;
    let again = read_target_object_catalog(
        &driver,
        &handle,
        path.to_str().unwrap(),
        "sqlite",
        None,
        &mut prior_incomplete,
    )
    .await;
    assert!(!prior_incomplete);
    assert_eq!(again, (objects, snapshots));
    driver.disconnect(handle).await.unwrap();
    // Only fixture setup executed SQL with effects; both catalog passes and
    // selector matching remained read-only; verify independent file and rows.
    assert_eq!(independent_readback(&path).await, before);
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
}
