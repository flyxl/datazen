use super::*;
use crate::history::migration_run_support::READ_ERROR;
use datazen_ui_api::ports::{TablePort, TransferPort};

#[test]
fn detached_sync_ports_only_admit_owned_reads_and_never_share_replies() {
    let data_dir = tempfile::tempdir().unwrap();
    let (worker, mut queue) = tokio::sync::mpsc::unbounded_channel();
    let fixtures = || {
        vec![ConnectionProfile {
            id: "owned".into(),
            name: "Fixture".into(),
            engine: "sqlite".into(),
            host: None,
        }]
    };
    let mut first = Port::new(
        worker.clone(),
        fixtures(),
        Vec::new(),
        data_dir.path().to_path_buf(),
        Tool::Sync,
    );
    let mut second = Port::new(
        worker,
        fixtures(),
        Vec::new(),
        data_dir.path().to_path_buf(),
        Tool::Sync,
    );
    let table = |id: &str| AdapterJob::ReadNamedFileTransferTable {
        epoch: 7,
        side: TransferSide::Source,
        choice: TransferChoice {
            requested_scope: None,
            connection_id: id.into(),
            table: Some("sample".into()),
        },
        expected_identity: "original-file".into(),
    };
    assert!(!first.begin_job(table("outside")));
    assert!(!first.begin_job(AdapterJob::ReadNativeTransfer {
        epoch: 1,
        side: TransferSide::Source,
        allow_sql: true,
        choice: TransferChoice {
            requested_scope: None,
            connection_id: "owned".into(),
            table: None
        },
    }));
    assert!(first.commit_cells("sample", &[]).is_err());
    assert!(first.begin_job(table("owned")));
    assert!(second.begin_job(table("owned")));
    let HostJob::DetachedSync(old) = queue.try_recv().unwrap() else {
        panic!("wrong job lane")
    };
    let HostJob::DetachedSync(current) = queue.try_recv().unwrap() else {
        panic!("wrong job lane")
    };
    assert!(
        matches!(&old.request, Request::Table { expected_identity, .. } if expected_identity == "original-file")
    );
    assert!(queue.try_recv().is_err());
    drop(first);
    assert!(!old.alive.load(Ordering::Acquire));
    old.unavailable();
    assert!(second.poll_jobs().is_empty());
    current.unavailable();
    assert!(matches!(
        second.poll_jobs().as_slice(),
        [AdapterDelivery::NativeTransferRead {
            epoch: 7,
            result: Err(_),
            ..
        }]
    ));
}

#[test]
fn detached_migration_history_accepts_only_its_own_operation_and_returns_only_to_origin() {
    let data_dir = tempfile::tempdir().unwrap();
    let (worker, mut queue) = tokio::sync::mpsc::unbounded_channel();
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
    let read = |operation| AdapterJob::ReadNativeMigrationHistory {
        epoch: 3,
        operation,
    };
    assert!(!sync.begin_job(read(MigrationOperation::SchemaDiff)));
    assert!(!schema.begin_job(read(MigrationOperation::DataTransfer)));
    assert!(schema.begin_job(read(MigrationOperation::SchemaDiff)));
    assert!(sync.begin_job(read(MigrationOperation::DataSync)));
    let HostJob::DetachedSync(schema_read) = queue.try_recv().unwrap() else {
        panic!("wrong job lane")
    };
    let HostJob::DetachedSync(sync_read) = queue.try_recv().unwrap() else {
        panic!("wrong job lane")
    };
    schema_read.unavailable();
    assert!(sync.poll_jobs().is_empty());
    sync_read.unavailable();
    for (port, operation) in [
        (&mut schema, MigrationOperation::SchemaDiff),
        (&mut sync, MigrationOperation::DataSync),
    ] {
        assert!(matches!(
            port.poll_jobs().as_slice(),
            [AdapterDelivery::NativeMigrationHistoryRead { epoch: 3, operation: delivered, result: Err(error) }]
                if *delivered == operation && error == READ_ERROR
        ));
    }
}

#[test]
fn detached_sync_recovery_owns_its_snapshot_and_reply_lane() {
    let data_dir = tempfile::tempdir().unwrap();
    let run = NativeMigrationHistoryRow {
        id: "scoped-run".into(),
        status: "interrupted".into(),
        outcome: "unknown".into(),
        phase: "interrupted".into(),
        profile_id: None,
        profile_revision: None,
        started_at: "2026-11-29T10:00:00Z".into(),
        selected_count: 1,
        committed_count: 0,
        failed_count: 1,
        conflict_count: 0,
        rollback_outcome: "unknown".into(),
        error_summary: None,
        confirmed_data_rows: Vec::new(),
        recovery_revision: Some([42; 32]),
    };
    let (worker, mut queue) = tokio::sync::mpsc::unbounded_channel();
    let profiles = vec![
        ConnectionProfile {
            id: "owned-sqlite".into(),
            name: "SQLite fixture".into(),
            engine: "sqlite".into(),
            host: None,
        },
        ConnectionProfile {
            id: "outside-tool".into(),
            name: "Other fixture".into(),
            engine: "postgres".into(),
            host: None,
        },
    ];
    let mut schema = Port::new(
        worker.clone(),
        profiles.clone(),
        Vec::new(),
        data_dir.path().to_path_buf(),
        Tool::Schema,
    );
    let mut previous = Port::new(
        worker.clone(),
        profiles.clone(),
        Vec::new(),
        data_dir.path().to_path_buf(),
        Tool::Sync,
    );
    let mut current = Port::new(
        worker,
        profiles,
        Vec::new(),
        data_dir.path().to_path_buf(),
        Tool::Sync,
    );
    let recovery = |epoch| AdapterJob::RecoverNativeSyncHistory {
        epoch,
        run: run.clone(),
    };
    assert!(!schema.begin_job(recovery(3)));
    assert!(previous.begin_job(recovery(3)));
    assert!(current.begin_job(recovery(4)));
    let HostJob::DetachedSync(old) = queue.try_recv().unwrap() else {
        panic!("wrong job lane")
    };
    let HostJob::DetachedSync(active) = queue.try_recv().unwrap() else {
        panic!("wrong job lane")
    };
    assert!(
        matches!(&active.request, Request::RecoverHistory { epoch: 4, run: selected, allowed }
        if selected == &run && allowed.as_slice() == ["owned-sqlite"])
    );
    drop(previous);
    old.unavailable();
    assert!(current.poll_jobs().is_empty());
    active.unavailable();
    assert!(schema.poll_jobs().is_empty());
    assert!(matches!(
        current.poll_jobs().as_slice(),
        [AdapterDelivery::NativeSyncHistoryRecovered {
            epoch: 4,
            result: Err(NativeSyncHistoryError::Unavailable),
        }]
    ));
}

#[test]
fn detached_transfer_requires_one_exact_confirmation_and_owns_history_replies() {
    use datazen_ui_api::native_transfer::TransferEndpoint;
    let data_dir = tempfile::tempdir().unwrap();

    let (worker, mut queue) = tokio::sync::mpsc::unbounded_channel();
    let profiles = ["source", "target"]
        .into_iter()
        .map(|id| ConnectionProfile {
            id: id.into(),
            name: id.into(),
            engine: "sqlite".into(),
            host: None,
        })
        .collect::<Vec<_>>();
    let mut transfer = Port::new(
        worker.clone(),
        profiles.clone(),
        Vec::new(),
        data_dir.path().to_path_buf(),
        Tool::Transfer,
    );
    let mut sync = Port::new(
        worker,
        profiles,
        Vec::new(),
        data_dir.path().to_path_buf(),
        Tool::Sync,
    );
    let endpoint = |id: &str| TransferEndpoint {
        explicit_scope: false,
        connection_id: id.into(),
        table: "sample".into(),
        identity: id.into(),
        sql_scope: None,
    };
    let approved = NativeTransferRequest {
        source: endpoint("source"),
        target: endpoint("target"),
        columns: vec![("id".into(), "id".into())],
        options: Default::default(),
        source_selection: Default::default(),
        reviewed_schema: None,
    };
    let execute = |request| AdapterJob::RunNativeTransfer { epoch: 3, request };
    let mut changed = approved.clone();
    changed.target.table = "unreviewed".into();
    let mut changed_options = approved.clone();
    changed_options.options.stop_on_error = false;
    let mut outside = approved.clone();
    outside.target.connection_id = "outside".into();
    assert!(!sync.retain_native_transfer_confirmation(&approved));
    assert!(!transfer.retain_native_transfer_confirmation(&outside));
    assert!(!transfer.begin_job(execute(approved.clone())));
    assert!(transfer.retain_native_transfer_confirmation(&approved));
    transfer.discard_native_transfer_confirmation();
    assert!(!transfer.begin_job(execute(approved.clone())));
    assert!(transfer.retain_native_transfer_confirmation(&approved));
    assert!(!transfer.begin_job(execute(changed)));
    assert!(!transfer.begin_job(execute(changed_options)));
    assert!(transfer.begin_job(execute(approved.clone())));
    assert!(!transfer.begin_job(execute(approved.clone())));
    assert!(!sync.begin_job(execute(approved)));
    assert!(!transfer.begin_job(AdapterJob::ReadNativeMigrationHistory {
        epoch: 4,
        operation: MigrationOperation::DataSync,
    }));
    assert!(transfer.begin_job(AdapterJob::ReadNativeMigrationHistory {
        epoch: 4,
        operation: MigrationOperation::DataTransfer,
    }));
    let HostJob::DetachedSync(run) = queue.try_recv().unwrap() else {
        panic!("wrong job lane")
    };
    let HostJob::DetachedSync(history) = queue.try_recv().unwrap() else {
        panic!("wrong job lane")
    };
    run.unavailable();
    history.unavailable();
    assert!(sync.poll_jobs().is_empty());
    assert!(matches!(
        transfer.poll_jobs().as_slice(),
        [
            AdapterDelivery::NativeTransferFinished {
                epoch: 3,
                result: Err(_)
            },
            AdapterDelivery::NativeMigrationHistoryRead {
                epoch: 4,
                operation: MigrationOperation::DataTransfer,
                result: Err(_)
            },
        ]
    ));
}

#[test]
fn detached_schema_and_sync_have_disjoint_read_capabilities() {
    use datazen_ui_api::native_transfer::TransferEndpoint;
    let data_dir = tempfile::tempdir().unwrap();
    let (worker, mut queue) = tokio::sync::mpsc::unbounded_channel();
    let profiles = || {
        vec![ConnectionProfile {
            id: "owned".into(),
            name: "Fixture".into(),
            engine: "sqlite".into(),
            host: None,
        }]
    };
    let mut schema = Port::new(
        worker.clone(),
        profiles(),
        Vec::new(),
        data_dir.path().to_path_buf(),
        Tool::Schema,
    );
    let mut sync = Port::new(
        worker,
        profiles(),
        Vec::new(),
        data_dir.path().to_path_buf(),
        Tool::Sync,
    );
    let catalog = || AdapterJob::ReadFileSchemaCatalog {
        epoch: 3,
        side: TransferSide::Source,
        choice: TransferChoice {
            requested_scope: None,
            connection_id: "owned".into(),
            table: None,
        },
        expected_file: Some("same-fixture-file".into()),
    };
    let pair = || {
        let endpoint = || TransferEndpoint {
            explicit_scope: false,
            connection_id: "owned".into(),
            table: "fixture".into(),
            identity: "same-fixture-file".into(),
            sql_scope: None,
        };
        FileReadComparison {
            source: endpoint(),
            target: endpoint(),
        }
    };
    assert!(!sync.begin_job(catalog()));
    assert!(!sync.begin_job(AdapterJob::CompareNativeSchema {
        epoch: 3,
        request: pair()
    }));
    assert!(!schema.begin_job(AdapterJob::PreviewNativeSync {
        epoch: 3,
        request: pair()
    }));
    assert!(!schema.begin_job(AdapterJob::ReadNativeTransfer {
        epoch: 3,
        side: TransferSide::Source,
        allow_sql: false,
        choice: TransferChoice {
            requested_scope: None,
            connection_id: "owned".into(),
            table: None
        },
    }));
    assert!(schema.begin_job(catalog()));
    assert!(schema.begin_job(AdapterJob::CompareNativeSchema {
        epoch: 3,
        request: pair()
    }));
    let HostJob::DetachedSync(catalog) = queue.try_recv().unwrap() else {
        panic!("wrong job lane")
    };
    assert!(
        matches!(&catalog.request, Request::SchemaCatalog { expected_file: Some(file), .. } if file == "same-fixture-file")
    );
    let HostJob::DetachedSync(compare) = queue.try_recv().unwrap() else {
        panic!("wrong job lane")
    };
    assert!(matches!(&compare.request, Request::Compare { .. }));
    catalog.unavailable();
    compare.unavailable();
    assert!(sync.poll_jobs().is_empty());
    assert!(matches!(
        schema.poll_jobs().as_slice(),
        [
            AdapterDelivery::FileSchemaCatalogRead {
                epoch: 3,
                result: Err(_),
                ..
            },
            AdapterDelivery::NativeSchemaCompared {
                epoch: 3,
                result: Err(_)
            },
        ]
    ));
}
