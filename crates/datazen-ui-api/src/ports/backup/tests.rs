use super::*;

#[test]
fn backup_port_root_contracts_keep_the_same_profile_session_and_job_types() {
    let connection = ConnectionProfile {
        id: "fixture".into(),
        name: "Fixture".into(),
        engine: "sqlite".into(),
        host: None,
    };
    let mut adapter = DemoAdapter::with_connections(vec![connection.clone()]);
    let profiles: Vec<crate::BackupWindowProfile> = adapter.list_backup_window_profiles().unwrap();
    assert_eq!(
        profiles,
        vec![BackupWindowProfile {
            connection,
            database: None,
            group: None,
            pinned: false,
        }]
    );
    let source: crate::NativeBackupSource = NativeBackupSource {
        connection_id: "fixture".into(),
        database: "main".into(),
        session_generation: 7,
    };
    let session: crate::BackupWindowSession = BackupWindowSession {
        connection_id: source.connection_id,
        connection_name: "Fixture".into(),
        databases: vec![source.database.clone()],
        database: source.database,
        identity: "fixture-identity".into(),
    };
    assert_eq!(session.databases, [session.database.as_str()]);

    let progress: crate::BackupProgress = crate::backup_progress::BackupProgressValues {
        current: 1_u64 << 63,
        total: u64::MAX,
        object_name: "Fixture".into(),
        phase: crate::BackupProgressPhase::Writing,
    };
    let snapshot: crate::ProgressSnapshot = crate::job_state::ProgressSnapshot {
        job: 7,
        status: "running".into(),
        percent: 50,
        log: vec!["Fixture".into()],
        backup_progress: Some(progress),
    };
    assert_eq!(
        snapshot.backup_progress.unwrap().phase,
        crate::BackupDumpPhase::Writing
    );
}
