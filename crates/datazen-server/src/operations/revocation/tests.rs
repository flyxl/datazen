use super::*;
use crate::policy::PolicyService;

/// 同事务性（验收核心）：mutation 失败 → 版本不递增（回滚把 bump 也丢了）。
#[test]
fn a_failed_mutation_rolls_back_the_version_bump() {
    let store = Arc::new(AdminStore::open_in_memory().expect("store"));
    store.migrate().expect("migrate");
    let events = Arc::new(RecordingEvents::default());
    let service = RevocationService::new(store.clone(), events.clone(), Arc::new(NullAudit));
    let broken = |_: &Transaction<'_>, _: &str| -> Result<u64, StorageError> {
        Err(StorageError::Query("boom".into()))
    };
    let error = service
        .propagate_sync("org-a", broken)
        .expect_err("mutation must fail");
    assert!(error.to_string().contains("boom"));
    let policy =
        PolicyService::new(store, b"test-server-secret-32-bytes-min!!".to_vec()).expect("policy");
    assert_eq!(policy.permission_version("org-a").expect("version"), 1);
    assert!(
        events.calls.lock().expect("lock").is_empty(),
        "无提交则无事件"
    );
}

/// 成功提交：版本首建为 2，且跨组织互不干扰。
#[test]
fn a_committed_mutation_bumps_monotonically() {
    let store = Arc::new(AdminStore::open_in_memory().expect("store"));
    store.migrate().expect("migrate");
    let events = Arc::new(RecordingEvents::default());
    let service = RevocationService::new(store.clone(), events.clone(), Arc::new(NullAudit));
    let noop = |_: &Transaction<'_>, _: &str| Ok::<u64, StorageError>(0);
    assert_eq!(
        service
            .propagate_sync("org-a", noop)
            .expect("commit")
            .permission_version,
        2
    );
    let noop = |_: &Transaction<'_>, _: &str| Ok::<u64, StorageError>(0);
    assert_eq!(
        service
            .propagate_sync("org-a", noop)
            .expect("commit")
            .permission_version,
        3
    );
    assert_eq!(
        service.current_permission_version("org-a").expect("read"),
        3
    );
    assert_eq!(
        service.current_permission_version("org-b").expect("read"),
        1
    );
}

// ── 测试替身 ──

#[derive(Default)]
struct RecordingEvents {
    calls: std::sync::Mutex<Vec<(String, i64)>>,
}

#[async_trait]
impl RevocationEventSink for RecordingEvents {
    async fn publish_permission_revoked(
        &self,
        organization_id: &OrganizationId,
        _principal_id: Option<&str>,
        permission_version: i64,
    ) -> Result<Option<EventSequence>, PortError> {
        self.calls
            .lock()
            .expect("lock")
            .push((organization_id.as_str().to_string(), permission_version));
        Ok(Some(EventSequence::new(1)))
    }
}

struct NullAudit;

impl AuditSink for NullAudit {
    fn record(&self, _event: AuditEvent) -> Result<(), PortError> {
        Ok(())
    }
}
