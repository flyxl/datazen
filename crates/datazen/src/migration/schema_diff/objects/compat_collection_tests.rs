use super::*;
use std::collections::BTreeSet;

type Pair<'a> = (
    Option<&'a SchemaObjectSnapshot>,
    Option<&'a SchemaObjectSnapshot>,
);
type Bucket = (Vec<String>, Vec<MigrationOperation>, Vec<String>);

// Frozen before-side collection loops from the original compatibility planners.
// Only the pair iterator and return adapter differ; the ordered operation/error
// branches are retained as a test oracle, never a second product path.
fn legacy_routine_trigger(
    pairs: Vec<Pair<'_>>,
    allow_destructive: bool,
    requirements: &mut Vec<PlanRequirement>,
) -> Bucket {
    let mut warnings = Vec::new();
    let mut tables = Vec::new();
    let mut operations = Vec::new();
    for (source_object, target_object) in pairs.into_iter() {
        let Some(object) = source_object.or(target_object) else {
            continue;
        };
        let label = object_label(object);
        tables.push(label);
        match (source_object, target_object) {
            (Some(desired), None) => match desired.kind {
                ObjectKind::Trigger => match desired.as_migration_trigger() {
                    Ok(trigger) => operations.push(MigrationOperation::CreateTrigger { trigger }),
                    Err(reason) => requirements.push(PlanRequirement::Unsupported {
                        operation: desired.name.clone(),
                        reason,
                    }),
                },
                ObjectKind::Function | ObjectKind::Procedure => {
                    match desired.as_migration_routine() {
                        Ok(routine) => {
                            operations.push(MigrationOperation::CreateRoutine { routine })
                        }
                        Err(reason) => requirements.push(PlanRequirement::Unsupported {
                            operation: desired.name.clone(),
                            reason,
                        }),
                    }
                }
                _ => requirements.push(PlanRequirement::Unsupported {
                    operation: desired.name.clone(),
                    reason: "Only functions, procedures, and triggers are supported".into(),
                }),
            },
            (Some(desired), Some(current))
                if desired.definition.trim() != current.definition.trim() =>
            {
                match desired.kind {
                    ObjectKind::Trigger => match (
                        current.as_migration_trigger(),
                        desired.as_migration_trigger(),
                    ) {
                        (Ok(current), Ok(desired)) => {
                            operations.push(MigrationOperation::ReplaceTrigger { current, desired })
                        }
                        (Err(reason), _) | (_, Err(reason)) => {
                            requirements.push(PlanRequirement::Unsupported {
                                operation: desired.name.clone(),
                                reason,
                            })
                        }
                    },
                    ObjectKind::Function | ObjectKind::Procedure => match (
                        current.as_migration_routine(),
                        desired.as_migration_routine(),
                    ) {
                        (Ok(current), Ok(desired)) => {
                            operations.push(MigrationOperation::ReplaceRoutine { current, desired })
                        }
                        (Err(reason), _) | (_, Err(reason)) => {
                            requirements.push(PlanRequirement::Unsupported {
                                operation: desired.name.clone(),
                                reason,
                            })
                        }
                    },
                    _ => requirements.push(PlanRequirement::Unsupported {
                        operation: desired.name.clone(),
                        reason: "Only functions, procedures, and triggers are supported".into(),
                    }),
                }
            }
            (None, Some(current)) => {
                let operation = match current.kind {
                    ObjectKind::Trigger => current
                        .as_migration_trigger()
                        .map(|trigger| MigrationOperation::DropTrigger { trigger }),
                    ObjectKind::Function | ObjectKind::Procedure => current
                        .as_migration_routine()
                        .map(|routine| MigrationOperation::DropRoutine { routine }),
                    _ => Err("Only functions, procedures, and triggers are supported".into()),
                };
                match operation {
                    Ok(operation) if allow_destructive => operations.push(operation),
                    Ok(operation) => {
                        warnings.push(format!("Skipped destructive operation {}", operation.key()))
                    }
                    Err(reason) => requirements.push(PlanRequirement::Unsupported {
                        operation: current.name.clone(),
                        reason,
                    }),
                }
            }
            _ => {}
        }
    }

    (tables, operations, warnings)
}

fn legacy_sequences(
    pairs: Vec<Pair<'_>>,
    allow_destructive: bool,
    requirements: &mut Vec<PlanRequirement>,
) -> Bucket {
    let mut warnings = Vec::new();
    let mut tables = BTreeSet::new();
    let mut operations = Vec::new();
    for (source_object, target_object) in pairs.into_iter() {
        let Some(object) = source_object.or(target_object) else {
            continue;
        };
        tables.insert(object_label(object));
        match (source_object, target_object) {
            (Some(desired), None) => match desired.as_migration_sequence() {
                Ok(sequence) => operations.push(MigrationOperation::CreateSequence { sequence }),
                Err(reason) => requirements.push(PlanRequirement::Unsupported {
                    operation: desired.name.clone(),
                    reason,
                }),
            },
            (Some(desired), Some(current))
                if desired.definition.trim() != current.definition.trim() =>
            {
                match (
                    current.as_migration_sequence(),
                    desired.as_migration_sequence(),
                ) {
                    (Ok(current), Ok(desired)) => {
                        operations.push(MigrationOperation::ReplaceSequence { current, desired })
                    }
                    (Err(reason), _) | (_, Err(reason)) => {
                        requirements.push(PlanRequirement::Unsupported {
                            operation: desired.name.clone(),
                            reason,
                        })
                    }
                }
            }
            (None, Some(current)) => match current.as_migration_sequence() {
                Ok(sequence) => {
                    let operation = MigrationOperation::DropSequence { sequence };
                    if allow_destructive {
                        operations.push(operation);
                    } else {
                        warnings.push(format!("Skipped destructive operation {}", operation.key()));
                    }
                }
                Err(reason) => requirements.push(PlanRequirement::Unsupported {
                    operation: current.name.clone(),
                    reason,
                }),
            },
            _ => {}
        }
    }

    (tables.into_iter().collect(), operations, warnings)
}

fn legacy_user_types(
    pairs: Vec<Pair<'_>>,
    allow_destructive: bool,
    requirements: &mut Vec<PlanRequirement>,
) -> Bucket {
    let mut warnings = Vec::new();
    let mut tables = BTreeSet::new();
    let mut operations = Vec::new();
    for (source_object, target_object) in pairs.into_iter() {
        let Some(object) = source_object.or(target_object) else {
            continue;
        };
        tables.insert(object_label(object));
        match (source_object, target_object) {
            (Some(desired), None) => match desired.as_migration_type() {
                Ok(type_definition) => {
                    operations.push(MigrationOperation::CreateType { type_definition })
                }
                Err(reason) => requirements.push(PlanRequirement::Unsupported {
                    operation: desired.name.clone(),
                    reason,
                }),
            },
            (Some(desired), Some(current))
                if desired.definition.trim() != current.definition.trim() =>
            {
                match (current.as_migration_type(), desired.as_migration_type()) {
                    (Ok(current), Ok(desired)) => {
                        operations.push(MigrationOperation::ReplaceType { current, desired })
                    }
                    (Err(reason), _) | (_, Err(reason)) => {
                        requirements.push(PlanRequirement::Unsupported {
                            operation: desired.name.clone(),
                            reason,
                        })
                    }
                }
            }
            (None, Some(current)) => match current.as_migration_type() {
                Ok(type_definition) => {
                    let operation = MigrationOperation::DropType { type_definition };
                    if allow_destructive {
                        operations.push(operation);
                    } else {
                        warnings.push(format!("Skipped destructive operation {}", operation.key()));
                    }
                }
                Err(reason) => requirements.push(PlanRequirement::Unsupported {
                    operation: current.name.clone(),
                    reason,
                }),
            },
            _ => {}
        }
    }

    (tables.into_iter().collect(), operations, warnings)
}

fn snapshot(kind: ObjectKind, name: &str, definition: &str) -> SchemaObjectSnapshot {
    match kind {
        ObjectKind::Function | ObjectKind::Procedure => {
            SchemaObjectSnapshot::routine(kind, Some("scope"), name, Some("int"), definition)
        }
        ObjectKind::Trigger => SchemaObjectSnapshot::trigger(
            Some("scope"),
            name,
            Some("scope"),
            "owner_table",
            definition,
        ),
        ObjectKind::Sequence => SchemaObjectSnapshot::sequence(Some("scope"), name, definition),
        ObjectKind::Type => SchemaObjectSnapshot::type_definition(Some("scope"), name, definition),
        _ => panic!("not a compatibility collection fixture kind"),
    }
}

#[test]
fn shared_collection_matches_prior_typed_operations_order_warnings_and_errors() {
    for kind in [
        ObjectKind::Function,
        ObjectKind::Procedure,
        ObjectKind::Trigger,
        ObjectKind::Sequence,
        ObjectKind::Type,
    ] {
        let created = snapshot(kind, "z:new", "new definition");
        let changed_old = snapshot(kind, "a_change", "previous definition");
        let changed_new = snapshot(kind, "a_change", "desired definition");
        let equal_old = snapshot(kind, "m_equal", "same ");
        let equal_new = snapshot(kind, "m_equal", " same");
        let removed = snapshot(kind, "b_retired", "old definition");
        // Duplicate labels can be distinct selected identities. Do not sort
        // the routine planner's Vec; seq/type preserve their previous set.
        let mut distinct = snapshot(kind, "new", "other definition");
        distinct.schema = Some("scope:z".into());
        assert_ne!(created.identity(), distinct.identity());
        assert_eq!(object_label(&created), object_label(&distinct));
        let mut rejected_current = snapshot(kind, "f_bad", "old");
        let mut rejected_desired = snapshot(kind, "f_bad", "changed");
        // The compatibility wrapper validators reject malformed trigger
        // targets before this collector. Keep its lower-level fallible
        // conversion precedence exact too.
        rejected_current.target_name = None;
        rejected_desired.target_name = None;
        let mut pairs = vec![
            (Some(&created), None),
            (Some(&changed_new), Some(&changed_old)),
            (Some(&equal_new), Some(&equal_old)),
            (None, Some(&removed)),
            (Some(&distinct), None),
            (None, None),
        ];
        if kind == ObjectKind::Trigger {
            pairs.push((Some(&rejected_desired), Some(&rejected_current)));
        }
        for destructive in [false, true] {
            let mut old_requirements = vec![PlanRequirement::Unsupported {
                operation: "earlier".into(),
                reason: "earlier validation reason".into(),
            }];
            let mut new_requirements = old_requirements.clone();
            let old = match kind {
                ObjectKind::Sequence => {
                    legacy_sequences(pairs.clone(), destructive, &mut old_requirements)
                }
                ObjectKind::Type => {
                    legacy_user_types(pairs.clone(), destructive, &mut old_requirements)
                }
                _ => legacy_routine_trigger(pairs.clone(), destructive, &mut old_requirements),
            };
            let mut current =
                collect_compat_object_operations(pairs.clone(), destructive, &mut new_requirements);
            if matches!(kind, ObjectKind::Sequence | ObjectKind::Type) {
                current.0.sort_unstable();
                current.0.dedup();
            }
            assert_eq!(current, old, "{kind:?}, destructive={destructive}");
            assert_eq!(new_requirements, old_requirements);
            assert_eq!(current.1.len(), if destructive { 4 } else { 3 });
            assert_eq!(current.2.len(), if destructive { 0 } else { 1 });
            assert_eq!(
                current.0.len(),
                match kind {
                    ObjectKind::Sequence | ObjectKind::Type => 4,
                    ObjectKind::Trigger => 6,
                    _ => 5,
                }
            );
            if kind == ObjectKind::Trigger {
                assert_eq!(
                    new_requirements.last(),
                    Some(&PlanRequirement::Unsupported {
                        operation: "f_bad".into(),
                        reason: "trigger target relation is missing".into(),
                    })
                );
            }
        }
    }
}

#[tokio::test]
async fn real_sqlite_catalog_snapshots_use_unified_typed_view_preview_without_writes() {
    use crate::migration::schema_diff::{api, unified_objects::diff_schema_objects_to_operations};
    use datazen_driver_api::{
        ConnectionConfig, DatabaseDriver, LegacySchemaMigration, MigrationRisk, SchemaMigration,
        Value,
    };
    use datazen_driver_sqlite::SqliteDriver;
    use std::path::Path;

    fn config(path: &Path, name: &str, read_only: bool) -> ConnectionConfig {
        serde_json::from_value(serde_json::json!({
            "id": name, "name": name, "databaseType": "sqlite", "database": path,
            "readOnly": read_only,
        }))
        .unwrap()
    }
    async fn seed(path: &Path, name: &str, id: i64) {
        std::fs::File::create(path).unwrap();
        let driver = SqliteDriver::new();
        let handle = driver.connect(&config(path, name, false)).await.unwrap();
        driver
            .execute(
                &handle,
                "CREATE TABLE sample (id INTEGER PRIMARY KEY, label TEXT NOT NULL)",
            )
            .await
            .unwrap();
        driver
            .execute(
                &handle,
                &format!("INSERT INTO sample VALUES ({id}, 'unchanged')"),
            )
            .await
            .unwrap();
        driver
            .execute(
                &handle,
                &format!("CREATE VIEW {name} AS SELECT id, label FROM sample"),
            )
            .await
            .unwrap();
        driver.disconnect(handle).await.unwrap();
    }
    type Rows = Vec<Vec<Option<Value>>>;
    async fn independent_readback(path: &Path, name: &str) -> (Rows, Rows, Rows) {
        let driver = SqliteDriver::new();
        let handle = driver.connect(&config(path, name, true)).await.unwrap();
        let rows = driver
            .query(&handle, "SELECT id, label FROM sample ORDER BY id")
            .await
            .unwrap()
            .rows;
        let view = driver
            .query(
                &handle,
                &format!("SELECT id, label FROM {name} ORDER BY id"),
            )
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

    let temp = tempfile::tempdir().unwrap();
    let source_path = temp.path().join("source.sqlite");
    let target_path = temp.path().join("target.sqlite");
    seed(&source_path, "source_report", 1).await;
    seed(&target_path, "target_report", 2).await;
    let source_before = independent_readback(&source_path, "source_report").await;
    let target_before = independent_readback(&target_path, "target_report").await;
    assert_eq!(
        source_before.0,
        vec![vec![
            Some(Value::Integer(1)),
            Some(Value::String("unchanged".into()))
        ]]
    );
    assert_eq!(
        target_before.0,
        vec![vec![
            Some(Value::Integer(2)),
            Some(Value::String("unchanged".into()))
        ]]
    );
    assert_eq!(source_before.0, source_before.1);
    assert_eq!(target_before.0, target_before.1);
    let source_bytes = std::fs::read(&source_path).unwrap();
    let target_bytes = std::fs::read(&target_path).unwrap();

    let driver = SqliteDriver::new();
    let source_handle = driver
        .connect(&config(&source_path, "source_read", true))
        .await
        .unwrap();
    let target_handle = driver
        .connect(&config(&target_path, "target_read", true))
        .await
        .unwrap();
    let source_catalog = api::list_schema_objects(&driver, &source_handle, ObjectKind::View)
        .await
        .unwrap();
    let target_catalog = api::list_schema_objects(&driver, &target_handle, ObjectKind::View)
        .await
        .unwrap();
    assert_eq!(source_catalog.len(), 1);
    assert_eq!(target_catalog.len(), 1);
    assert_eq!(source_catalog[0].name, "source_report");
    assert_eq!(target_catalog[0].name, "target_report");
    let source = api::fetch_object_snapshot(&driver, &source_handle, &source_catalog[0])
        .await
        .unwrap();
    let target = api::fetch_object_snapshot(&driver, &target_handle, &target_catalog[0])
        .await
        .unwrap();
    let batch = diff_schema_objects_to_operations(
        std::slice::from_ref(&source),
        std::slice::from_ref(&target),
        "sqlite",
        "sqlite",
        false,
    );
    assert!(batch.requirements.is_empty(), "{:?}", batch.requirements);
    assert_eq!(
        batch.operations,
        vec![MigrationOperation::CreateView {
            view: source.as_migration_view()
        }]
    );
    let skipped = format!(
        "Skipped destructive operation {}",
        MigrationOperation::DropView {
            view: target.as_migration_view()
        }
        .key()
    );
    assert_eq!(batch.warnings, vec![skipped]);
    assert_eq!(batch.transitions.len(), 1);
    // Real driver renderer and capability. This tests the actual unified
    // typed operation creation and rendering boundary, not deployment.
    // The source/target database handles remain read-only throughout.
    let migration = LegacySchemaMigration::new(&driver);
    let renderer = migration.migration_renderer().unwrap();
    let capabilities = migration.migration_capabilities().unwrap();
    let driver_operation = batch.operations[0].to_driver_api();
    assert!(capabilities.supports(&driver_operation));
    let preview = renderer.render(&driver_operation).unwrap();
    assert_eq!(preview.risk, MigrationRisk::Additive);
    assert!(preview.sql.starts_with("CREATE VIEW "));
    assert!(preview.sql.contains("source_report"));
    assert!(preview.sql.ends_with(source.definition.trim()));
    assert!(preview
        .rollback_sql
        .as_deref()
        .is_some_and(|sql| sql.starts_with("DROP VIEW ") && sql.contains("source_report")));
    drop(renderer);
    drop(capabilities);
    drop(migration);
    driver.disconnect(source_handle).await.unwrap();
    driver.disconnect(target_handle).await.unwrap();
    // A new independent read-only driver/connection per file, no execution
    // of any generated preview, target-only operation or rollback SQL.
    assert_eq!(
        independent_readback(&source_path, "source_report").await,
        source_before
    );
    assert_eq!(
        independent_readback(&target_path, "target_report").await,
        target_before
    );
    assert_eq!(std::fs::read(&source_path).unwrap(), source_bytes);
    assert_eq!(std::fs::read(&target_path).unwrap(), target_bytes);
}
