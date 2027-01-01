//! `ServerProfiles` 行为钉子：与桌面 `DesktopProfiles` 同一用例语义的
//! 服务端腿（同一用例、两种绑定的第一组对齐断言）。
//!
//! 钉的语义：CM-05 越组织不可见、CAS 冲突取值、create 幂等重放、
//! disable 的版本递增、credential 版本独立递增、敏感公开选项拒绝。

use std::sync::Arc;

use datazen::connection::domain::{ProfileReader, ProfileRepository, ProfileScope};

// `get` / `list` 同时存在于两个 trait；统一走 `ProfileRepository::` 的全限定调用，
// `ProfileReader` 腿单独以全限定形式钉一次。
use datazen::connection::dto::ProfileDraft;
use datazen::shared::context::RequestContext;
use datazen::shared::error::PortError;
use datazen::shared::id::{
    ClientInstanceId, ConnectionId, IdempotencyKey, OrganizationId, PrincipalId, RequestId,
};

use super::profiles::ServerProfiles;
use super::AdminStore;

fn migrated_store() -> Arc<AdminStore> {
    let store = AdminStore::open_in_memory().expect("in-memory store");
    store.migrate().expect("migrations apply");
    Arc::new(store)
}

fn ctx(organization: &str, principal: &str) -> RequestContext {
    RequestContext {
        organization_id: OrganizationId::new(organization),
        principal_id: PrincipalId::new(principal),
        authentication_session_id: None,
        client_instance_id: ClientInstanceId::new("test-client"),
        request_id: RequestId::new("req-test"),
        delegation_id: None,
    }
}

fn draft(name: &str) -> ProfileDraft {
    ProfileDraft::new(name, "postgres")
}

#[tokio::test]
async fn create_persists_and_round_trips() {
    let store = migrated_store();
    let profiles = ServerProfiles::new(store);
    let context = ctx("org-a", "user-1");

    let record = profiles
        .create(&context, draft("primary"), &IdempotencyKey::new("idem-1"))
        .await
        .expect("create succeeds");

    assert_eq!(record.name, "primary");
    assert_eq!(record.driver_id, "postgres");
    assert_eq!(record.organization_id.as_str(), "org-a");
    assert_eq!(record.config_revision.counter().get(), 1);
    assert!(record.enabled);

    let loaded = ProfileRepository::get(&profiles, &context, record.connection_id.clone())
        .await
        .expect("get succeeds")
        .expect("record exists");
    assert_eq!(loaded.connection_id, record.connection_id);
    assert_eq!(loaded.name, "primary");
}

#[tokio::test]
async fn create_is_idempotent_per_key() {
    let store = migrated_store();
    let profiles = ServerProfiles::new(store);
    let context = ctx("org-a", "user-1");
    let idem = IdempotencyKey::new("idem-same");

    let first = profiles
        .create(&context, draft("one"), &idem)
        .await
        .expect("first create");
    let second = profiles
        .create(&context, draft("different payload"), &idem)
        .await
        .expect("replay succeeds (desktop semantics)");

    assert_eq!(
        first.connection_id, second.connection_id,
        "same key replays the original record"
    );
    assert_eq!(second.name, "one", "replay does not overwrite the payload");
}

#[tokio::test]
async fn cross_organization_access_is_invisible() {
    let store = migrated_store();
    let profiles = ServerProfiles::new(store);
    let org_a = ctx("org-a", "user-1");
    let org_b = ctx("org-b", "user-2");

    let record = profiles
        .create(&org_a, draft("a-only"), &IdempotencyKey::new("idem-a"))
        .await
        .expect("create in org-a");

    // CM-05：get 越组织 → None（不是 NotFound，不是错误）。
    assert!(
        ProfileRepository::get(&profiles, &org_b, record.connection_id.clone())
            .await
            .expect("get must not error")
            .is_none()
    );
    // CM-05：list 作用域越过请求组织 → 空。
    let scoped = ProfileRepository::list(
        &profiles,
        &org_b,
        ProfileScope::new(OrganizationId::new("org-a")),
    )
    .await
    .expect("list must not error");
    assert!(scoped.is_empty());
    // 越组织的 CAS / disable 报 NotFound（不可区分「不存在」与「无权」）。
    match profiles
        .compare_and_set(
            &org_b,
            record.connection_id.clone(),
            datazen::shared::id::ConfigRevision::new(1),
            Default::default(),
        )
        .await
    {
        Err(PortError::NotFound(_)) => {}
        other => panic!("expected NotFound for cross-org CAS, got {other:?}"),
    }
    match profiles.disable(&org_b, record.connection_id.clone()).await {
        Err(PortError::NotFound(_)) => {}
        other => panic!("expected NotFound for cross-org disable, got {other:?}"),
    }
}

#[tokio::test]
async fn compare_and_set_enforces_revision_and_advances() {
    let store = migrated_store();
    let profiles = ServerProfiles::new(store);
    let context = ctx("org-a", "user-1");

    let record = profiles
        .create(&context, draft("v1"), &IdempotencyKey::new("idem-cas"))
        .await
        .expect("create");

    let stale = profiles
        .compare_and_set(
            &context,
            record.connection_id.clone(),
            datazen::shared::id::ConfigRevision::new(99),
            Default::default(),
        )
        .await
        .expect_err("stale revision must conflict");
    assert!(matches!(stale, PortError::CasConflict { .. }), "{stale:?}");

    let updated = profiles
        .compare_and_set(
            &context,
            record.connection_id.clone(),
            record.config_revision,
            datazen::connection::dto::ProfilePatch {
                name: Some("v2".into()),
                ..Default::default()
            },
        )
        .await
        .expect("cas succeeds");
    assert_eq!(updated.name, "v2");
    assert_eq!(updated.config_revision.counter().get(), 2);
    assert_eq!(
        updated.credential_revision.counter().get(),
        1,
        "no credentials in patch → credential revision untouched"
    );
}

#[tokio::test]
async fn credential_patch_advances_credential_revision_only_via_secret_ref() {
    let store = migrated_store();
    let profiles = ServerProfiles::new(store);
    let context = ctx("org-a", "user-1");

    let record = profiles
        .create(&context, draft("creds"), &IdempotencyKey::new("idem-cred"))
        .await
        .expect("create");

    let mut patch = datazen::connection::dto::ProfilePatch::default();
    patch.credentials = Some([("password".to_string(), "never-stored".to_string())].into());

    let updated = profiles
        .compare_and_set(
            &context,
            record.connection_id.clone(),
            record.config_revision,
            patch,
        )
        .await
        .expect("cas with credentials");

    assert_eq!(
        updated.credential_revision.counter().get(),
        2,
        "credential patch bumps credential revision"
    );
    let secret = updated.secret_ref.expect("secret ref minted");
    assert!(
        secret.as_str().starts_with(&format!(
            "server-credential:{}:",
            record.connection_id.as_str()
        )),
        "secret ref is bound to the connection: {}",
        secret.as_str()
    );
}

#[tokio::test]
async fn disable_hides_from_list_and_bumps_config_revision() {
    let store = migrated_store();
    let profiles = ServerProfiles::new(store);
    let context = ctx("org-a", "user-1");

    let record = profiles
        .create(
            &context,
            draft("to-disable"),
            &IdempotencyKey::new("idem-off"),
        )
        .await
        .expect("create");
    assert_eq!(
        ProfileRepository::list(&profiles, &context, ProfileScope::from_context(&context))
            .await
            .expect("list")
            .len(),
        1
    );

    let disabled = profiles
        .disable(&context, record.connection_id.clone())
        .await
        .expect("disable");
    assert!(!disabled.enabled);
    assert_eq!(disabled.config_revision.counter().get(), 2);

    assert!(
        ProfileRepository::list(&profiles, &context, ProfileScope::from_context(&context))
            .await
            .expect("list")
            .is_empty(),
        "disabled profiles leave the default list"
    );
    // get 仍然可见（disable ≠ 删除）。
    assert!(
        ProfileRepository::get(&profiles, &context, record.connection_id.clone())
            .await
            .expect("get")
            .is_some()
    );
}

#[tokio::test]
async fn advance_credential_revision_touches_only_credential_version() {
    let store = migrated_store();
    let profiles = ServerProfiles::new(store);
    let context = ctx("org-a", "user-1");

    let record = profiles
        .create(&context, draft("rotate"), &IdempotencyKey::new("idem-rot"))
        .await
        .expect("create");

    let revision = profiles
        .advance_credential_revision(&context, record.connection_id.clone())
        .await
        .expect("advance");
    assert_eq!(revision.counter().get(), 2);

    let after = ProfileRepository::get(&profiles, &context, record.connection_id.clone())
        .await
        .expect("get")
        .expect("still there");
    assert_eq!(after.credential_revision.counter().get(), 2);
    assert_eq!(
        after.config_revision.counter().get(),
        1,
        "credential rotation does not bump config revision"
    );
}

#[tokio::test]
async fn sensitive_public_options_are_rejected() {
    let store = migrated_store();
    let profiles = ServerProfiles::new(store);
    let context = ctx("org-a", "user-1");

    let mut poisoned = draft("bad");
    poisoned
        .public_options
        .insert("password".into(), serde_json::json!("nope"));
    let error = profiles
        .create(&context, poisoned, &IdempotencyKey::new("idem-bad"))
        .await
        .expect_err("sensitive option must be rejected");
    assert!(
        matches!(error, PortError::BackendUnavailable(ref message) if message.contains("sensitive")),
        "{error:?}"
    );
    assert!(
        ProfileRepository::list(&profiles, &context, ProfileScope::from_context(&context))
            .await
            .expect("list")
            .is_empty(),
        "rejected create leaves no row"
    );
}

#[tokio::test]
async fn unknown_profile_reads_are_none_not_errors() {
    let store = migrated_store();
    let profiles = ServerProfiles::new(store);
    let context = ctx("org-a", "user-1");

    assert!(
        ProfileRepository::get(&profiles, &context, ConnectionId::new("does-not-exist"))
            .await
            .expect("get on missing id is Ok")
            .is_none()
    );
    match profiles
        .advance_credential_revision(&context, ConnectionId::new("does-not-exist"))
        .await
    {
        Err(PortError::NotFound(_)) => {}
        other => panic!("expected NotFound, got {other:?}"),
    }
}

fn production_profile_store(
    store: &Arc<AdminStore>,
) -> (ServerProfiles, Arc<super::ServerConnections>) {
    let vault = Arc::new(
        crate::execution::secret_provider::ServerSecretVault::new(
            store.clone(),
            b"local-profile-fixture-key".to_vec(),
        )
        .expect("vault"),
    );
    let catalog = Arc::new(super::ServerConnections::new(store.clone(), vault));
    (
        ServerProfiles::with_runtime_catalog(store.clone(), catalog.clone()),
        catalog,
    )
}

fn executable_draft() -> ProfileDraft {
    let mut input = ProfileDraft::new("Executable fixture", "postgresql")
        .with_initial_namespace(datazen::connection::NamespaceTarget::database("fixture"))
        .with_public_option("host", serde_json::json!("127.0.0.1"))
        .with_public_option("port", serde_json::json!(5432))
        .with_public_option("username", serde_json::json!("fixture"));
    input.credentials = Some([("password".into(), "synthetic-only".into())].into());
    input
}

#[tokio::test]
async fn provisioned_profile_and_catalog_share_one_id_secret_and_idempotent_receipt() {
    use datazen::connection::{
        ConnectionRepository as _, ConnectionScope, ProfilePatch, ProfileView,
    };
    use datazen::shared::id::ConfigRevision;
    let store = migrated_store();
    let (profiles, catalog) = production_profile_store(&store);
    let context = ctx("org-a", "user-1");
    let idem = IdempotencyKey::new("create-once");
    let profile = profiles
        .create(&context, executable_draft(), &idem)
        .await
        .expect("created");
    let replay = profiles
        .create(&context, executable_draft(), &idem)
        .await
        .expect("replayed");
    assert_eq!(replay.connection_id, profile.connection_id);
    assert!(profile.credential_configured());
    assert!(!serde_json::to_string(&ProfileView::from_record(&profile))
        .expect("public view")
        .contains("synthetic-only"));
    let scope = ConnectionScope::new("org-a");
    let id = profile.connection_id.as_str();
    let config = catalog
        .get(&scope, id)
        .await
        .expect("get")
        .expect("runtime catalog");
    assert_eq!(config.password.as_deref(), Some("synthetic-only"));
    assert_eq!(config.database.as_deref(), Some("fixture"));
    assert_eq!(config.port, Some(5432));
    assert!(catalog
        .get(&ConnectionScope::new("org-b"), id)
        .await
        .expect("scope")
        .is_none());
    {
        let conn = store.lock_for_adapter().expect("conn");
        let rows: (String, String, String, i64) = conn.query_row(
            "SELECT p.secret_ref,c.secret_ref,c.config_json,(SELECT COUNT(*) FROM stored_secret_version) FROM connection_profile p JOIN connection_catalog c ON p.organization_id=c.organization_id AND p.connection_id=c.connection_id WHERE p.connection_id=?1",
            [id], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?)),
        ).expect("one aggregate");
        assert_eq!(rows.0, rows.1);
        assert!(!rows.2.contains("synthetic-only"));
        assert_eq!(rows.3, 1, "replay must not rewrite vault");
    }
    let patch = ProfilePatch {
        name: Some("New name".into()),
        ..Default::default()
    };
    let renamed = profiles
        .compare_and_set(
            &context,
            profile.connection_id.clone(),
            profile.config_revision.clone(),
            patch.clone(),
        )
        .await
        .expect("rename");
    assert_eq!(renamed.config_revision.counter().get(), 2);
    assert_eq!(renamed.credential_revision, profile.credential_revision);
    assert!(profiles
        .compare_and_set(
            &context,
            profile.connection_id.clone(),
            ConfigRevision::new(1),
            patch
        )
        .await
        .is_err());
    let got = catalog
        .get(&scope, id)
        .await
        .expect("get")
        .expect("renamed runtime");
    assert_eq!(got.name, "New name");
    assert_eq!(got.password.as_deref(), Some("synthetic-only"));
}

#[tokio::test]
async fn rejection_of_profile_insert_does_not_leave_catalog_or_secret_rows() {
    let store = migrated_store();
    let (profiles, _catalog) = production_profile_store(&store);
    {
        let conn = store.lock_for_adapter().expect("conn");
        conn.execute_batch("CREATE TRIGGER reject_profile BEFORE INSERT ON connection_profile BEGIN SELECT RAISE(ABORT, 'fixture reject'); END;").expect("trigger");
    }
    assert!(profiles
        .create(
            &ctx("org-a", "user-1"),
            executable_draft(),
            &IdempotencyKey::new("failed-create")
        )
        .await
        .is_err());
    let conn = store.lock_for_adapter().expect("conn");
    for name in [
        "connection_profile",
        "connection_catalog",
        "stored_secret",
        "stored_secret_version",
    ] {
        let count: i64 = conn
            .query_row(&format!("SELECT COUNT(*) FROM {name}"), [], |r| r.get(0))
            .expect("count");
        assert_eq!(count, 0, "all aggregate writes must roll back");
    }
}
