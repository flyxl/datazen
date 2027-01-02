use super::*;
use crate::store::FileConnectionRepository;
use datazen_ui_api::{
    native_migration_profiles::{
        Endpoint, Options, SyncOptions, Table, TransferDestination, TransferOptions,
        TransferWriteMode,
    },
    native_transfer::{NativeSqlFileCompression, NativeSqlFileEncoding, NativeSqlFileMode},
    AdapterDelivery, AdapterJob, DesktopAdapter,
};
use std::sync::Arc;

fn endpoint(id: &str) -> Endpoint {
    Endpoint {
        connection_id: id.to_owned(),
        database: Some("main".into()),
        schema: None,
    }
}

fn draft(kind: Kind) -> Draft {
    Draft {
        name: "Weekly fixture".into(),
        source: endpoint("source"),
        target: Some(endpoint("target")),
        tables: vec![Table {
            source_table: "selected table".into(),
            target_table: "same scope".into(),
            enabled: true,
            create_new: false,
            target_type_overrides: Vec::new(),
            ddl_override: None,
            columns: Vec::new(),
            source_selection: Default::default(),
        }],
        options: match kind {
            Kind::Sync => Options::Sync(SyncOptions::default()),
            Kind::Transfer => Options::Transfer(TransferOptions::default()),
            Kind::Schema => {
                Options::Schema(datazen_ui_api::native_migration_profiles::SchemaOptions::default())
            }
        },
    }
}

fn saved(reply: Reply) -> Summary {
    match reply {
        Reply::Saved { profile, .. } => profile,
        other => panic!("unexpected reply {other:?}"),
    }
}

fn service(dir: &Path) -> ConnectionService {
    let file = dir.join("connections.json");
    fs::write(&file, serde_json::json!({
        "connections": [
            {"id":"source", "name":"Source", "databaseType":"sqlite", "database":"source.sqlite"},
            {"id":"target", "name":"Target", "databaseType":"sqlite", "database":"target.sqlite"}
        ]
    }).to_string()).unwrap();
    ConnectionService::new(Arc::new(FileConnectionRepository::open(&file).unwrap()))
}

#[test]
fn durable_sync_profile_adheres_to_current_scope_and_stable_revision() {
    let directory = tempfile::tempdir().unwrap();
    let store_path = directory.path();
    let service = service(store_path);
    let run_request =
        |request| futures_executor::block_on(run(store_path, &service, None, Kind::Sync, request));
    assert_eq!(run_request(Request::List), Ok(Reply::List(Vec::new())));
    use datazen_ui_api::{
        native_transfer_scope::{Bound, Condition, Predicate, Recordset, SourceSelection},
        FilterConnector, FilterOperator,
    };

    let mut draft = draft(Kind::Sync);
    draft.tables[0].source_selection = SourceSelection {
        predicate: Some(Predicate {
            logic: FilterConnector::Or,
            filters: vec![Condition {
                column: "active".into(),
                operator: FilterOperator::Eq,
                value: serde_json::json!(true),
            }],
        }),
        recordset: Some(Recordset {
            order_by: Some("key".into()),
            start: Some(Bound {
                value: serde_json::json!(9_007_199_254_740_993_u64),
                inclusive: false,
            }),
            limit: Some(20),
            ..Default::default()
        }),
    };
    let before = saved(
        run_request(Request::Save {
            expected: None,
            draft: draft.clone(),
        })
        .unwrap(),
    );
    assert_eq!(
        run_request(Request::Load(before.revision.clone())),
        Ok(Reply::Loaded {
            profile: before.clone(),
            draft: draft.clone()
        })
    );
    let profile = read_sync_profile(store_path, &before.revision.id).unwrap();
    assert_eq!(profile.tables[0].source_table, "selected table");
    let filter = &profile.tables[0].source_filter.as_ref().unwrap().0;
    assert_eq!(filter["filters"][0]["value"], true);
    assert_eq!(
        filter["recordset"]["start"]["value"],
        9_007_199_254_740_993_u64
    );
    assert_eq!(filter["recordset"]["start"]["inclusive"], false);
    assert_eq!(profile.source_connection_id, "source");
    let mut renamed = draft.clone();
    renamed.name = "Edited fixture".into();
    let latest = saved(
        run_request(Request::Save {
            expected: Some(before.revision.clone()),
            draft: renamed.clone(),
        })
        .unwrap(),
    );
    assert_eq!(before.revision.id, latest.revision.id);
    assert_ne!(before.revision.updated_at, latest.revision.updated_at);
    assert_eq!(
        read_sync_profile(store_path, &before.revision.id)
            .unwrap()
            .created_at,
        profile.created_at
    );
    let path = store_path.join("sync_profiles.json");
    let bytes = fs::read(&path).unwrap();
    for stale in [
        Request::Load(before.revision.clone()),
        Request::Delete(before.revision.clone()),
        Request::Save {
            expected: Some(before.revision),
            draft,
        },
    ] {
        assert_eq!(run_request(stale), Err(Error::Stale));
        assert_eq!(fs::read(&path).unwrap(), bytes);
    }
    assert_eq!(
        run_request(Request::Load(latest.revision.clone())),
        Ok(Reply::Loaded {
            profile: latest.clone(),
            draft: renamed
        })
    );
    assert_eq!(
        run_request(Request::Delete(latest.revision.clone())),
        Ok(Reply::Deleted(Vec::new()))
    );
    assert_eq!(read_sync_profile(store_path, &latest.revision.id), None);
}

#[test]
fn sync_profile_persists_namespaces_distinct_from_connection_defaults() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path();
    let file = path.join("connections.json");
    fs::write(
        &file,
        serde_json::json!({
            "connections": [
                {"id":"source", "name":"Source", "databaseType":"postgresql", "database":"default_read", "schema":"public"},
                {"id":"target", "name":"Target", "databaseType":"postgresql", "database":"default_write", "schema":"public"}
            ]
        })
        .to_string(),
    )
    .unwrap();
    let service = ConnectionService::new(Arc::new(FileConnectionRepository::open(&file).unwrap()));
    let run_request =
        |request| futures_executor::block_on(run(path, &service, None, Kind::Sync, request));

    let mut draft = draft(Kind::Sync);
    draft.source.database = Some("selected_read".into());
    draft.source.schema = Some("audit".into());
    draft.target = Some(Endpoint {
        connection_id: "target".into(),
        database: Some("selected_write".into()),
        schema: Some("staging".into()),
    });
    let profile = saved(
        run_request(Request::Save {
            expected: None,
            draft: draft.clone(),
        })
        .unwrap(),
    );
    let stored = read_sync_profile(path, &profile.revision.id).unwrap();
    assert_eq!(stored.source_database.as_deref(), Some("selected_read"));
    assert_eq!(stored.source_schema.as_deref(), Some("audit"));
    assert_eq!(stored.target_database.as_deref(), Some("selected_write"));
    assert_eq!(stored.target_schema.as_deref(), Some("staging"));
    assert_eq!(
        run_request(Request::Load(profile.revision.clone())),
        Ok(Reply::Loaded { profile, draft })
    );
}

#[test]
fn transfer_profile_persists_sql_options_but_no_path_or_consent() {
    let directory = tempfile::tempdir().unwrap();
    let service = service(directory.path());
    let run_request = |request| {
        futures_executor::block_on(run(
            directory.path(),
            &service,
            None,
            Kind::Transfer,
            request,
        ))
    };
    let mut draft = draft(Kind::Transfer);
    draft.target = None;
    draft.options = Options::Transfer(TransferOptions {
        destination: TransferDestination::SqlFile {
            dialect: Some("sqlite".into()),
            encoding: NativeSqlFileEncoding::Utf16Le,
            compression: NativeSqlFileCompression::Gzip,
            database: None,
            schema: None,
        },
        mode: NativeSqlFileMode::StructureAndData,
        batch_size: 32,
        confirmed_destructive: true,
        ..TransferOptions::default()
    });
    let profile = saved(
        run_request(Request::Save {
            expected: None,
            draft: draft.clone(),
        })
        .unwrap(),
    );
    let path = directory.path().join("transfer_profiles.json");
    let original = fs::read_to_string(&path).unwrap();
    let rows: Vec<Value> = serde_json::from_str(&original).unwrap();
    let stored = &rows[0];
    assert_eq!(stored["destinationMode"], "sqlFile");
    assert_eq!(stored["sqlFileEncoding"], "utf16Le");
    assert_eq!(stored["sqlFileCompression"], "gzip");
    assert_eq!(stored["options"]["confirmedDestructive"], false);
    assert!(
        stored.get("fileToken").is_none()
            && stored.get("path").is_none()
            && stored.get("connectionId").is_none()
    );
    if let Options::Transfer(options) = &mut draft.options {
        options.confirmed_destructive = false;
    }
    assert_eq!(
        run_request(Request::Load(profile.revision.clone())),
        Ok(Reply::Loaded {
            profile: profile.clone(),
            draft
        })
    );
    assert_eq!(
        run_request(Request::Delete(profile.revision)),
        Ok(Reply::Deleted(Vec::new()))
    );
}

#[test]
fn transfer_ddl_edit_round_trips_through_the_shared_profile() {
    let directory = tempfile::tempdir().unwrap();
    let store_path = directory.path();
    let service = service(store_path);
    let run_request = |request| {
        futures_executor::block_on(run(store_path, &service, None, Kind::Transfer, request))
    };
    let mut draft = draft(Kind::Transfer);
    draft.options = Options::Transfer(TransferOptions {
        mode: NativeSqlFileMode::StructureAndData,
        ..TransferOptions::default()
    });
    draft.tables[0].create_new = true;
    draft.tables[0].ddl_override =
        Some("CREATE TABLE \"same scope\" (memo TEXT DEFAULT 'reviewed'); DROP TABLE guard".into());
    assert_eq!(
        run_request(Request::Save {
            expected: None,
            draft: draft.clone()
        }),
        Err(Error::Invalid)
    );
    assert_eq!(run_request(Request::List), Ok(Reply::List(Vec::new())));
    draft.tables[0].ddl_override =
        Some("CREATE TABLE \"same scope\" (memo TEXT DEFAULT 'reviewed')".into());
    let profile = saved(
        run_request(Request::Save {
            expected: None,
            draft,
        })
        .unwrap(),
    );
    let Reply::Loaded { draft, .. } = run_request(Request::Load(profile.revision)).unwrap() else {
        panic!("expected saved transfer profile")
    };
    assert!(draft.tables[0]
        .ddl_override
        .as_deref()
        .unwrap()
        .contains("DEFAULT 'reviewed'"));
    let stored = fs::read_to_string(store_path.join("transfer_profiles.json")).unwrap();
    assert!(stored.contains("ddlOverride"));
}

#[test]
fn transfer_source_selection_round_trips_through_shared_profile_schema() {
    use datazen_ui_api::{
        native_transfer_scope::{Condition, Predicate, Recordset},
        FilterConnector, FilterOperator,
    };
    let directory = tempfile::tempdir().unwrap();
    let store = ProfileFile::new(directory.path(), Kind::Transfer);
    let mut config = draft(Kind::Transfer);
    config.tables[0].source_selection.predicate = Some(Predicate {
        logic: FilterConnector::And,
        filters: vec![Condition {
            column: "id".into(),
            operator: FilterOperator::Gt,
            value: serde_json::json!(7),
        }],
    });
    config.tables[0].source_selection.recordset = Some(Recordset {
        order_by: Some("id".into()),
        limit: Some(10),
        ..Default::default()
    });
    let stored = saved(store.save(None, config.clone()).unwrap());
    let rows = store.read().unwrap();
    assert_eq!(
        rows[0]["tables"][0]["sourceFilter"]["filters"][0]["value"],
        7
    );
    assert_eq!(rows[0]["tables"][0]["recordset"]["limit"], 10);
    assert_eq!(
        store
            .current(&rows, &stored.revision)
            .unwrap()
            .1
            .into_draft(),
        Ok(config)
    );
}

#[test]
fn profile_store_accepts_no_stale_or_unowned_connection_and_preserves_bad_bytes() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path();
    let service = service(path);
    let store = ProfileFile::new(path, Kind::Sync);
    let scoped = |request| {
        futures_executor::block_on(run(
            path,
            &service,
            Some(&["source".into()]),
            Kind::Sync,
            request,
        ))
    };
    let draft = draft(Kind::Sync);
    assert_eq!(
        scoped(Request::Save {
            expected: None,
            draft: draft.clone()
        }),
        Err(Error::MissingConnection)
    );
    let profile = saved(store.save(None, draft.clone()).unwrap());
    assert_eq!(
        scoped(Request::Load(profile.revision)),
        Err(Error::MissingConnection)
    );
    let store_path = path.join("sync_profiles.json");
    fs::write(&store_path, b"corrupt fixture").unwrap();
    assert_eq!(store.save(None, draft.clone()), Err(Error::Unreadable));
    assert_eq!(fs::read(&store_path).unwrap(), b"corrupt fixture");
    let workers = store.writer().unwrap();
    assert_eq!(store.save(None, draft), Err(Error::Unwritable));
    drop(workers);
}

#[test]
fn a_loaded_legacy_scope_cannot_lose_its_filter_or_overwrite_another_profile() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path();
    let service = service(path);
    let store = ProfileFile::new(path, Kind::Sync);
    let run_request =
        |request| futures_executor::block_on(run(path, &service, None, Kind::Sync, request));

    let profile = saved(store.save(None, draft(Kind::Sync)).unwrap());
    let mut other = draft(Kind::Sync);
    other.name = "Unrelated profile".into();
    let other = saved(store.save(None, other).unwrap());

    let mut rows = store.read().unwrap();
    rows[0]["tables"][0]["sourceFilter"] = serde_json::json!({
        "filters": [{ "column": "id", "operator": "gt", "value": 7 }],
        "recordset": { "limit": 1 },
    });
    let unrelated = rows[1].clone();
    store.persist(&rows).unwrap();
    let Reply::Loaded {
        draft: mut loaded, ..
    } = run_request(Request::Load(profile.revision.clone())).unwrap()
    else {
        panic!("expected a loaded legacy profile");
    };
    let selected = &loaded.tables[0].source_selection;
    assert_eq!(selected.predicate.as_ref().unwrap().filters[0].value, 7);
    assert_eq!(selected.recordset.as_ref().unwrap().limit, Some(1));

    loaded.name = "Updated profile".into();
    let updated = saved(
        run_request(Request::Save {
            expected: Some(profile.revision.clone()),
            draft: loaded.clone(),
        })
        .unwrap(),
    );
    assert_eq!(updated.revision.id, profile.revision.id);
    assert_eq!(
        run_request(Request::Load(updated.revision.clone())),
        Ok(Reply::Loaded {
            profile: updated,
            draft: loaded
        })
    );
    assert_eq!(
        store.save(Some(&profile.revision), draft(Kind::Sync)),
        Err(Error::Stale)
    );
    let persisted = store.read().unwrap();
    assert_eq!(persisted[1], unrelated);
    assert_eq!(persisted[1]["id"], other.revision.id);
    assert_eq!(
        persisted[0]["tables"][0]["sourceFilter"]["recordset"]["limit"],
        1
    );
}

#[test]
fn future_or_malformed_profile_rows_leave_valid_profiles_visible_and_survive_writes() {
    let directory = tempfile::tempdir().unwrap();
    let store = ProfileFile::new(directory.path(), Kind::Sync);
    let first = saved(store.save(None, draft(Kind::Sync)).unwrap());
    let mut rows = store.read().unwrap();
    let mut future = rows[0].clone();
    future["version"] = serde_json::json!(u32::MAX);
    future["id"] = serde_json::json!("newer-profile");
    let malformed = serde_json::json!({"unexpected": true});
    rows.extend([future.clone(), malformed.clone()]);
    store.persist(&rows).unwrap();

    assert_eq!(store.summaries(&store.read().unwrap()), vec![first.clone()]);
    let second = saved(store.save(None, draft(Kind::Sync)).unwrap());
    assert_eq!(
        store.delete(&first.revision).unwrap(),
        Reply::Deleted(vec![second]),
    );
    let rows = store.read().unwrap();
    assert_eq!(rows[0], future);
    assert_eq!(rows[1], malformed);
}

#[test]
fn a_desktop_database_transfer_profile_cannot_silently_change_its_mode_on_restore() {
    let directory = tempfile::tempdir().unwrap();
    let store = ProfileFile::new(directory.path(), Kind::Transfer);
    let supported = draft(Kind::Transfer);
    let profile = saved(store.save(None, supported.clone()).unwrap());
    let mut rows = store.read().unwrap();
    rows[0]["writeMode"] = serde_json::json!("truncateInsert");
    store.persist(&rows).unwrap();

    let (_, stored) = store.current(&rows, &profile.revision).unwrap();
    let loaded = stored.into_draft().unwrap();
    let Options::Transfer(options) = loaded.options else {
        panic!("expected transfer options");
    };
    assert_eq!(options.write_mode, TransferWriteMode::TruncateInsert);
    assert!(!options.confirmed_destructive);

    let mut structure = supported;
    let Options::Transfer(ref mut options) = structure.options else {
        panic!("expected transfer options");
    };
    options.mode = NativeSqlFileMode::Structure;
    structure.tables[0].create_new = true;
    structure.tables[0].columns = vec![("source".into(), "target".into())];
    structure.tables[0].target_type_overrides = vec![
        datazen_ui_api::native_database_transfer::TargetTypeOverride {
            source_column: "source".into(),
            native_type: "VARCHAR(42)".into(),
        },
    ];
    let profile = saved(store.save(None, structure.clone()).unwrap());
    let rows = store.read().unwrap();
    let (_, stored) = store.current(&rows, &profile.revision).unwrap();
    assert_eq!(stored.into_draft().unwrap(), structure);
}

#[test]
fn detached_profile_requests_cannot_read_another_tool_or_reply_to_another_window() {
    use super::super::{
        live_sync_child::{Port, Tool},
        HostJob,
    };
    let data_dir = tempfile::tempdir().unwrap();
    let (worker, mut jobs) = tokio::sync::mpsc::unbounded_channel();
    let mut transfer = Port::new(
        worker.clone(),
        Vec::new(),
        Vec::new(),
        data_dir.path().to_path_buf(),
        Tool::Transfer,
    );
    let mut sync = Port::new(
        worker.clone(),
        Vec::new(),
        Vec::new(),
        data_dir.path().to_path_buf(),
        Tool::Sync,
    );
    let mut schema = Port::new(
        worker,
        Vec::new(),
        Vec::new(),
        data_dir.path().to_path_buf(),
        Tool::Schema,
    );
    let list = |kind| AdapterJob::NativeMigrationProfiles {
        epoch: 7,
        kind,
        request: Request::List,
    };
    assert!(!schema.begin_job(list(Kind::Transfer)));
    assert!(!transfer.begin_job(list(Kind::Sync)));
    assert!(!sync.begin_job(list(Kind::Transfer)));
    assert!(jobs.try_recv().is_err());
    assert!(transfer.begin_job(list(Kind::Transfer)));
    let HostJob::DetachedSync(job) = jobs.try_recv().unwrap() else {
        panic!("wrong work queue")
    };
    job.unavailable();
    assert!(sync.poll_jobs().is_empty());
    assert!(schema.poll_jobs().is_empty());
    assert_eq!(
        transfer.poll_jobs(),
        vec![AdapterDelivery::NativeMigrationProfiles {
            epoch: 7,
            kind: Kind::Transfer,
            result: Err(Error::Unavailable)
        }]
    );
}

#[test]
fn schema_setups_are_encrypted_and_reject_unrepresentable_table_renames() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path();
    let mut store = ProfileFile::new(path, Kind::Schema);
    store.key_backend = KeyBackend::File;
    let mut configuration = draft(Kind::Schema);
    assert_eq!(
        store.save(None, configuration.clone()),
        Err(Error::UnsupportedScope)
    );
    configuration.tables[0].target_table = configuration.tables[0].source_table.clone();
    let profile = saved(store.save(None, configuration.clone()).unwrap());
    let encrypted_path = path.join("schema_diff_profiles.enc");
    let encrypted = fs::read_to_string(&encrypted_path).unwrap();
    assert!(!encrypted.contains("Weekly fixture"));
    assert!(!encrypted.contains("selected table"));
    assert!(!path.join("schema_diff_profiles.json").exists());
    let (_, reopened) = store
        .current(&store.read().unwrap(), &profile.revision)
        .unwrap();
    assert_eq!(reopened.into_draft().unwrap(), configuration);
    fs::remove_file(path.join(".key")).unwrap();
    assert_eq!(store.delete(&profile.revision), Err(Error::Unreadable));
    assert_eq!(fs::read_to_string(encrypted_path).unwrap(), encrypted);
}

#[test]
fn schema_profile_preserves_routine_signature_and_trigger_relation() {
    use datazen_ui_api::native_schema_deploy::SchemaObject;
    let mut selection = draft(Kind::Schema);
    selection.tables.clear();
    let Options::Schema(options) = &mut selection.options else {
        panic!("wrong profile type")
    };
    options.source_objects.push(SchemaObject {
        kind: "function".into(),
        schema: Some("sales".into()),
        name: "refresh".into(),
        signature: Some("integer".into()),
        target_schema: None,
        target_name: None,
    });
    options.target_objects.push(SchemaObject {
        kind: "trigger".into(),
        schema: Some("sales".into()),
        name: "reprice".into(),
        signature: None,
        target_schema: Some("sales".into()),
        target_name: Some("orders".into()),
    });
    let directory = tempfile::tempdir().unwrap();
    let mut store = ProfileFile::new(directory.path(), Kind::Schema);
    store.key_backend = KeyBackend::File;
    let summary = saved(store.save(None, selection.clone()).unwrap());
    let (_, stored) = store
        .current(&store.read().unwrap(), &summary.revision)
        .unwrap();
    assert_eq!(stored.into_draft().unwrap(), selection);
}

#[test]
fn schema_profile_round_trips_multiple_tables_and_a_target_only_table() {
    let directory = tempfile::tempdir().unwrap();
    let mut store = ProfileFile::new(directory.path(), Kind::Schema);
    store.key_backend = KeyBackend::File;
    let mut selection = draft(Kind::Schema);
    selection.tables[0].source_table = "entries".into();
    selection.tables[0].target_table = "entries".into();
    selection.tables.push(Table {
        source_table: "items".into(),
        target_table: "items".into(),
        ..selection.tables[0].clone()
    });
    let Options::Schema(options) = &mut selection.options else {
        panic!("expected schema options");
    };
    options.target_only_tables = vec!["archive".into()];
    let summary = saved(store.save(None, selection.clone()).unwrap());
    let (_, stored) = store
        .current(&store.read().unwrap(), &summary.revision)
        .unwrap();
    assert_eq!(stored.into_draft().unwrap(), selection);
}

#[test]
fn shared_sync_option_enums_keep_the_frozen_wire_validation_and_profile_round_trip() {
    use datazen::migration::data_sync::{
        ConflictPolicy, DataSyncError, LargeValueMode, MatchingStrategy, SyncOptions as CoreOptions,
    };
    use datazen_ui_api::native_migration_profiles::{
        SyncConflictPolicy, SyncLargeValueMode, SyncMatchingStrategy,
    };
    use serde_json::json;

    let matching: MatchingStrategy = SyncMatchingStrategy::PrimaryKey;
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path();
    let service = service(path);
    let run_request =
        |request| futures_executor::block_on(run(path, &service, None, Kind::Sync, request));

    // Core's original persisted serde contract, including defaults and bounds.
    let default = CoreOptions::default();
    assert_eq!(
        super::super::live_data_sync::core_options(SyncOptions::default()),
        default
    );
    let mut old = json!({
        "insert": true, "update": true, "delete": false,
        "matchingStrategy": "primaryKey", "batchSize": 1000, "largeValueMode": "full"
    });
    assert_eq!(
        serde_json::from_value::<CoreOptions>(old.clone()).unwrap(),
        default
    );
    old["conflictPolicy"] = json!("abort");
    assert_eq!(serde_json::to_value(&default).unwrap(), old);
    for (field, bad) in [
        ("matchingStrategy", json!("primary_key")),
        ("largeValueMode", json!("Hash")),
        ("conflictPolicy", json!(null)),
        ("conflictPolicy", json!("unknown")),
        ("unexpected", json!(true)),
    ] {
        let mut invalid = old.clone();
        invalid[field] = bad;
        assert!(serde_json::from_value::<CoreOptions>(invalid).is_err());
    }
    for batch_size in [0, 1, 1000, 1001] {
        let options = CoreOptions {
            batch_size,
            ..CoreOptions::default()
        };
        let checked: Result<(), DataSyncError> = options.validate();
        assert_eq!(
            checked,
            if (1..=1000).contains(&batch_size) {
                Ok(())
            } else {
                Err(DataSyncError::Validation(
                    "batchSize must be between 1 and 1000".into(),
                ))
            }
        );
    }

    for (large_value_mode, mode) in [
        (SyncLargeValueMode::Full, "full"),
        (SyncLargeValueMode::Hash, "hash"),
    ] {
        for (conflict_policy, policy) in [
            (SyncConflictPolicy::Abort, "abort"),
            (SyncConflictPolicy::Skip, "skip"),
            (SyncConflictPolicy::Force, "force"),
        ] {
            let canonical_mode: LargeValueMode = large_value_mode;
            let canonical_policy: ConflictPolicy = conflict_policy;
            let ui = SyncOptions {
                insert: false,
                update: true,
                delete: true,
                matching_strategy: matching,
                batch_size: 17,
                large_value_mode: canonical_mode,
                conflict_policy: canonical_policy,
            };
            let golden = json!({
                "insert": false, "update": true, "delete": true,
                "matchingStrategy": "primaryKey", "batchSize": 17,
                "largeValueMode": mode, "conflictPolicy": policy
            });
            let core: CoreOptions = serde_json::from_value(golden.clone()).unwrap();
            assert_eq!(super::super::live_data_sync::core_options(ui.clone()), core);
            assert_eq!(serde_json::to_value(&core).unwrap(), golden);

            let mut draft = draft(Kind::Sync);
            draft.options = Options::Sync(ui);
            let saved = saved(
                run_request(Request::Save {
                    expected: None,
                    draft: draft.clone(),
                })
                .unwrap(),
            );
            let persisted = read_sync_profile(path, &saved.revision.id).unwrap();
            assert_eq!(serde_json::to_value(&persisted.options).unwrap(), golden);
            assert_eq!(
                run_request(Request::Load(saved.revision.clone())),
                Ok(Reply::Loaded {
                    profile: saved,
                    draft
                })
            );
        }
    }
}
