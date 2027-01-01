//! Real auth middleware, RBAC/ACL engine, Core policy, HMAC, and atomic
//! profile repository. Uses synthetic local profile configuration only;
//! no database connection or IdP request is allowed from this fixture.
use super::*;
use crate::{
    csrf::{self, CsrfSecret},
    execution::{
        budget::ServerBudgetCoordinator, budget_bridge::BudgetPortBridge,
        driver_exec::ServerDriverExecBackend, policy_adapter::ServerExecutionPolicy,
        secret_provider::ServerSecretVault, submission_token::ServerSubmissionTokenIssuer,
    },
    http::{
        domains::connections::{connections_router, ConnectionsState},
        middleware::auth::AuthenticatedSession,
    },
    policy::{Action, PolicyService, ResourceRef, ResourceType, Role, SubjectType},
    storage::{
        login_sessions::{LoginSessionMode, NewLoginSession},
        AdminStore, LoginSessions, ServerArtifacts, ServerAudit, ServerConnections, ServerJobs,
        ServerProfiles,
    },
    transfer::{AllowAllGate, DownloadService, SubmissionService, UploadService},
};
use axum::{
    body::{to_bytes, Body},
    http::{header, Request},
};
use datazen::{
    connection::domain::ConnectionScope,
    execution::{application::RuntimeConnectionUseCases, runtime::driver_registry::DriverRegistry},
    shared::clock::{Clock, SystemClock},
};
use std::{path::PathBuf, sync::Arc};
use tower::ServiceExt;

const SECRET: &[u8] = b"synthetic-profile-authz-fixture-only";
const ORG: &str = "fixture-profile-org";
struct Login {
    session: AuthenticatedSession,
    csrf: String,
}
impl Login {
    fn new(
        store: &Arc<AdminStore>,
        policy: &PolicyService,
        org: &str,
        principal: &str,
        role: Role,
    ) -> Self {
        policy
            .create_membership(org, principal, role, &format!("fixture:{principal}"))
            .unwrap();
        let now = chrono::Utc::now();
        let sid = uuid::Uuid::new_v4().to_string();
        let permission_version = policy.permission_version(org).unwrap();
        LoginSessions::new(store.clone())
            .create(NewLoginSession {
                organization_id: org.into(),
                session_id: sid.clone(),
                principal_id: principal.into(),
                auth_time: now.to_rfc3339(),
                issued_at: now.to_rfc3339(),
                absolute_expires_at: (now + chrono::Duration::hours(2)).to_rfc3339(),
                idle_expires_at: (now + chrono::Duration::hours(1)).to_rfc3339(),
                permission_version,
                client_binding: "isolated fixture".into(),
                mode: LoginSessionMode::Cookie,
                native_secret_hash: None,
            })
            .unwrap();
        let csrf = csrf::mint(&CsrfSecret::new(SECRET.to_vec()).unwrap(), &sid).unwrap();
        Self {
            session: AuthenticatedSession {
                organization_id: org.into(),
                principal_id: principal.into(),
                session_id: sid,
                permission_version,
                token_epoch: 0,
                auth_mode: LoginSessionMode::Cookie,
            },
            csrf,
        }
    }
    async fn call(
        &self,
        app: &Router,
        method: &str,
        path: &str,
        body: serde_json::Value,
    ) -> (StatusCode, serde_json::Value) {
        let request = Request::builder()
            .method(method)
            .uri(path)
            .header(
                header::COOKIE,
                format!(
                    "__Host-dz_session={}; __Host-dz_csrf={}",
                    self.session.session_id, self.csrf
                ),
            )
            .header(crate::csrf::CSRF_HEADER, &self.csrf)
            .header(header::CONTENT_TYPE, "application/json")
            .body(if method == "GET" { Body::empty() } else { Body::from(body.to_string()) })
            .unwrap();
        let response = app.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let wire =
            serde_json::from_slice(&to_bytes(response.into_body(), 1024 * 1024).await.unwrap())
                .unwrap();
        (status, wire)
    }
    async fn mint(
        &self,
        app: &Router,
        connection_id: Option<&str>,
    ) -> (StatusCode, serde_json::Value) {
        self.call(app,"POST","/api/v1/submission-tokens",serde_json::json!({"operation":"createProfile","handle":null,"connectionId":connection_id})).await
    }
    async fn create(
        &self,
        app: &Router,
        name: &str,
        token: serde_json::Value,
    ) -> (StatusCode, serde_json::Value) {
        self.call(app,"POST","/api/v1/connections",serde_json::json!({
            "name":name,"driverId":"postgresql","initialNamespace":{"database":"fixture","catalog":null,"schema":null,"path":[]},
            "publicOptions":{"host":"127.0.0.1","port":5432,"username":"fixture"},"credentials":{"password":"synthetic-only"},"submissionToken":token,
        })).await
    }
    async fn rename(
        &self,
        app: &Router,
        id: &str,
        revision: &serde_json::Value,
        name: &str,
        token: serde_json::Value,
    ) -> (StatusCode, serde_json::Value) {
        self.call(app,"PATCH",&format!("/api/v1/connections/{id}"),serde_json::json!({"expectedRevision":revision,"patch":{"name":name},"submissionToken":token})).await
    }
}
struct TempRoot(PathBuf);
impl Drop for TempRoot {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[tokio::test]
async fn profile_ticket_and_create_recheck_real_rbac_while_target_acl_can_rename() {
    let root = TempRoot(
        std::env::temp_dir().join(format!("datazen-profile-authz-{}", uuid::Uuid::new_v4())),
    );
    std::fs::create_dir(&root.0).unwrap();
    let store = Arc::new(AdminStore::open_in_memory().unwrap());
    store.migrate().unwrap();
    let engine = Arc::new(PolicyService::new(store.clone(), SECRET.to_vec()).unwrap());
    let admin = Login::new(&store, &engine, ORG, "fixture-admin", Role::OrgAdmin);
    let member = Login::new(&store, &engine, ORG, "fixture-member", Role::OrgMember);
    let owner = Login::new(&store, &engine, ORG, "fixture-owner", Role::ConnectionOwner);
    let viewer = Login::new(&store, &engine, ORG, "fixture-viewer", Role::ConnectionViewer);
    let auditor = Login::new(&store, &engine, ORG, "fixture-auditor", Role::Auditor);
    let operator = Login::new(&store, &engine, ORG, "fixture-operator", Role::JobOperator);
    let foreign = Login::new(
        &store,
        &engine,
        "other-fixture-org",
        "fixture-foreign",
        Role::OrgAdmin,
    );
    let vault = Arc::new(ServerSecretVault::new(store.clone(), SECRET.to_vec()).unwrap());
    let catalog = Arc::new(ServerConnections::new(store.clone(), vault));
    let profiles = Arc::new(ServerProfiles::with_runtime_catalog(
        store.clone(),
        catalog.clone(),
    ));
    let registry = Arc::new(DriverRegistry::new());
    let org = OrganizationId::new(ORG);
    let budget = Arc::new(BudgetPortBridge::new(
        Arc::new(ServerBudgetCoordinator::new(4, 4, org.clone())),
        org,
    ));
    let probe_egress_calls = Arc::new(std::sync::atomic::AtomicU32::new(0));
    let counted = probe_egress_calls.clone();
    let backend = Arc::new(ServerDriverExecBackend::new(
        registry.clone(),
        catalog,
        profiles.clone(),
        ConnectionScope::new(ORG),
        budget,
        Some(Arc::new(move |_| {
            counted.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            Err("physical access forbidden during profile authorization test".into())
        })),
    ));
    let policy = Arc::new(ServerExecutionPolicy::new(
        engine.clone(),
        store.clone(),
        Arc::new(SystemClock),
    ));
    let cases = Arc::new(RuntimeConnectionUseCases::new(
        profiles.clone(),
        policy,
        backend.clone(),
    ));
    let clock: Arc<dyn Clock> = Arc::new(SystemClock);
    let issuer =
        Arc::new(ServerSubmissionTokenIssuer::new(SECRET.to_vec(), clock.clone()).unwrap());
    let audit = Arc::new(ServerAudit::new(store.clone()));
    let jobs = Arc::new(ServerJobs::new(
        store.clone(),
        Arc::new(datazen::jobs::domain::time::PortJobClock::new(SystemClock)),
        900,
    ));
    let submission = Arc::new(SubmissionService::new(
        issuer.clone(),
        jobs.clone(),
        Arc::new(AllowAllGate),
        audit.clone(),
        clock.clone(),
    ));
    let artifacts = Arc::new(ServerArtifacts::open(store.clone(), &root.0).unwrap());
    let app = build_router_with_auth(AuthDeps {
        store: store.clone(),
        policy: engine.clone(),
        server_secret: SECRET.to_vec(),
        idle_ttl_seconds: 3600,
        rate_limit: None,
        sse: None,
        oidc: None,
        mcp: None,
        wapp_assets: None,
        domains: Some(DomainState {
            issuer: issuer.clone(),
            submission,
            uploads: Arc::new(UploadService::new(
                artifacts.clone(),
                audit.clone(),
                clock.clone(),
            )),
            downloads: Arc::new(DownloadService::new(artifacts, audit, clock)),
            tasks: Arc::new(crate::operations::TaskCenter::new(jobs, 50)),
            sessions: cases.clone(),
        }),
        domain_routers: Some(vec![connections_router(ConnectionsState {
            profiles,
            issuer: issuer.clone(),
            registry,
            sessions: cases,
            probe_backend: backend,
        })]),
    })
    .unwrap();
    // The same authorized provider admission drives the actual form catalog.
    let (status, drivers) = admin.call(&app, "GET", "/api/v1/connection-drivers", serde_json::Value::Null).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(drivers["postgresql"], 5432);
    assert!(drivers.get("sqlite").is_none(), "file-backed driver is not direct-network provisioning");
    assert!(drivers.get("redis").is_none(), "KV-specific form is not wired over the generic SQL port");
    assert!(drivers.get("unknown-fixture-driver").is_none());
    let (status, _) = member.call(&app, "GET", "/api/v1/connection-drivers", serde_json::Value::Null).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    // A test is not a saved profile, but still creates a real physical
    // connection. Require current collection Write before reaching egress.
    let probe = serde_json::json!({
        "name": "", "driverId":"postgresql",
        "initialNamespace":{"database":"fixture","schema":null,"catalog":null,"path":[]},
        "publicOptions":{"host":"127.0.0.1","port":1},
        "credentials":{"password":"synthetic-probe-never-echo"},
    });
    for login in [&member, &viewer, &auditor, &operator, &foreign] {
        let (status, reply) = login.call(&app, "POST", "/api/v1/connection-probes", probe.clone()).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert!(!reply.to_string().contains("synthetic-probe-never-echo"));
    }
    assert_eq!(probe_egress_calls.load(std::sync::atomic::Ordering::Relaxed), 0);
    let (status, reply) = admin.call(&app, "POST", "/api/v1/connection-probes", probe).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(reply["message"], "Connection endpoint is not allowed.");
    assert_eq!(probe_egress_calls.load(std::sync::atomic::Ordering::Relaxed), 1);
    {
        let conn = store.lock_for_adapter().unwrap();
        assert_eq!(conn.query_row("SELECT count(*) FROM connection_profile", [], |row| row.get::<_, i64>(0)).unwrap(), 0);
        assert_eq!(conn.query_row("SELECT count(*) FROM stored_secret", [], |row| row.get::<_, i64>(0)).unwrap(), 0);
    }
    // Previously signed valid HMAC is not equivalent to current collection permission.
    let prior = issuer
        .issue(
            &http_request_context(&member.session, None),
            IdempotentOperation::CreateProfile,
            None,
        )
        .await
        .unwrap();
    let (status, _) = member.mint(&app, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "member unscoped mint");
    let (status, _) = member
        .create(
            &app,
            "forbidden profile",
            serde_json::to_value(&prior).unwrap(),
        )
        .await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "valid signed old token must not bypass actual create policy"
    );
    let (status, token) = admin.mint(&app, None).await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, created) = admin.create(&app, "authorized profile", token).await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    assert!(!created.to_string().contains("synthetic-only"));
    assert_eq!(created["driverCategory"], "sql");
    let id = created["connectionId"].as_str().unwrap();
    // Read-only roles must keep their existing collection view. Replacing
    // collection Read with the runtime Connect action would break this case.
    for login in [&admin, &member, &owner, &viewer, &auditor, &operator] {
        let (status, listed) = login.call(&app, "GET", "/api/v1/connections", serde_json::Value::Null).await;
        assert_eq!(status, StatusCode::OK);
        let rows = listed.as_array().unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["connectionId"], id);
        assert_eq!(rows[0]["driverCategory"], "sql");
        assert!(!rows[0].to_string().contains("synthetic-only"));
        assert!(rows[0].get("secretRef").is_none());
        let (status, detail) = login.call(&app, "GET", &format!("/api/v1/connections/{id}"), serde_json::Value::Null).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(detail, rows[0], "exact authorized read uses the same redacted projection");
    }
    let (status, missing) = admin.call(&app, "GET", "/api/v1/connections/missing-fixture-profile", serde_json::Value::Null).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, hidden) = foreign.call(&app, "GET", &format!("/api/v1/connections/{id}"), serde_json::Value::Null).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(hidden["code"], missing["code"]);
    assert_eq!(hidden["message"], missing["message"]);
    let (status, listed) = foreign.call(&app, "GET", "/api/v1/connections", serde_json::Value::Null).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(listed, serde_json::json!([]));
    let (status, _) = foreign.mint(&app, Some(id)).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "cross-organization target");
    let (status, _) = member.mint(&app, Some(id)).await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "member lacks target write ACL"
    );
    // ConnectionOwner's old unscoped token contract remains valid for a write.
    let (status, owner_token) = owner.mint(&app, None).await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, renamed) = owner
        .rename(
            &app,
            id,
            &created["configRevision"],
            "owner rename",
            owner_token,
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{renamed}");
    assert_eq!(renamed["name"], "owner rename");
    assert_eq!(renamed["credentialRevision"], created["credentialRevision"]);
    engine
        .grant_acl(
            ORG,
            &ResourceRef {
                organization_id: ORG.into(),
                resource_type: ResourceType::Connection,
                resource_id: id.into(),
            },
            SubjectType::User,
            "fixture-member",
            Action::Write,
        )
        .unwrap();
    let (status, token) = member.mint(&app, Some(id)).await;
    assert_eq!(status, StatusCode::CREATED, "target ACL");
    let (status, _) = member
        .create(&app, "forbidden profile", token.clone())
        .await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "target-specific ticket cannot grant collection authority"
    );
    let (status, renamed_again) = member
        .rename(&app, id, &renamed["configRevision"], "ACL rename", token)
        .await;
    assert_eq!(status, StatusCode::OK, "{renamed_again}");
    assert_eq!(renamed_again["name"], "ACL rename");
    assert_eq!(renamed_again["driverCategory"], "sql");
    let (status, detail) = viewer.call(&app, "GET", &format!("/api/v1/connections/{id}"), serde_json::Value::Null).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(detail, renamed_again, "read returns current authorized revision after a rename");
    {
        // Synthetic persisted legacy metadata: an unlinked type is still a
        // visible saved profile, never an inferred SQL workspace.
        let conn = store.lock_for_adapter().unwrap();
        assert_eq!(conn.execute(
            "UPDATE connection_profile SET driver_id='unlinked-fixture-driver' WHERE organization_id=?1 AND connection_id=?2",
            rusqlite::params![ORG, id],
        ).unwrap(), 1);
    }
    let (status, listed) = viewer.call(&app, "GET", "/api/v1/connections", serde_json::Value::Null).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(listed[0]["driverId"], "unlinked-fixture-driver");
    assert!(listed[0].get("driverCategory").is_none());
    let (status, detail) = viewer.call(&app, "GET", &format!("/api/v1/connections/{id}"), serde_json::Value::Null).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(detail, listed[0], "unlinked saved profile remains visible but not assumed SQL");
    {
        let conn = store.lock_for_adapter().unwrap();
        assert_eq!(conn.execute(
            "UPDATE connection_profile SET enabled=0 WHERE organization_id=?1 AND connection_id=?2",
            rusqlite::params![ORG, id],
        ).unwrap(), 1);
    }
    for login in [&admin, &viewer, &auditor, &operator, &foreign] {
        let (status, listed) = login.call(&app, "GET", "/api/v1/connections", serde_json::Value::Null).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(listed, serde_json::json!([]));
        let (status, hidden) = login.call(&app, "GET", &format!("/api/v1/connections/{id}"), serde_json::Value::Null).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(hidden["code"], missing["code"]);
        assert_eq!(hidden["message"], missing["message"]);
    }
    let conn = store.lock_for_adapter().unwrap();
    assert_eq!(
        conn.query_row(
            "SELECT COUNT(*) FROM connection_profile WHERE organization_id=?1",
            [ORG],
            |row| row.get::<_, i64>(0)
        )
        .unwrap(),
        1
    );
    assert_eq!(
        conn.query_row("SELECT COUNT(*) FROM stored_secret_version", [], |row| row
            .get::<_, i64>(
            0
        ))
        .unwrap(),
        1
    );
}
