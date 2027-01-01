//! Exercise the actual authenticated router and SQLite settings table. No
//! identity extension is injected and no request reaches an external IdP.
use super::*;
use crate::{
    csrf::{self, CsrfSecret},
    http::router::{build_router_with_auth, AuthDeps},
    policy::{PolicyService, Role},
    storage::{
        login_sessions::{LoginSessionMode, NewLoginSession},
        AdminStore, LoginSessions,
    },
};
use axum::{
    body::{to_bytes, Body},
    http::{header, Request},
};
use serde_json::{json, Value};
use tower::ServiceExt;

const SECRET: &[u8] = b"isolated-language-settings-fixture";
const ORG: &str = "language-org";
const OTHER: &str = "language-peer-org";
const PATH: &str = "/api/v1/settings/language";

struct Login {
    organization: &'static str,
    principal: &'static str,
    session: String,
    csrf: String,
}

struct Fixture {
    store: Arc<AdminStore>,
    policy: Arc<PolicyService>,
    app: Router,
}

impl Fixture {
    fn new() -> Self {
        let store = Arc::new(AdminStore::open_in_memory().unwrap());
        store.migrate().unwrap();
        let policy = Arc::new(PolicyService::new(store.clone(), SECRET.to_vec()).unwrap());
        for (organization, principal, role) in [
            (ORG, "first", Role::OrgAdmin),
            (ORG, "peer", Role::OrgMember),
            (OTHER, "foreign", Role::OrgAdmin),
        ] {
            policy
                .create_membership(organization, principal, role, "isolated seed")
                .unwrap();
        }
        let app = build_router_with_auth(AuthDeps {
            store: store.clone(),
            policy: policy.clone(),
            server_secret: SECRET.to_vec(),
            idle_ttl_seconds: 3600,
            rate_limit: None,
            sse: None,
            oidc: None,
            domains: None,
            mcp: None,
            wapp_assets: None,
            domain_routers: Some(vec![super::super::settings_router(SettingsState {
                store: store.clone(),
            })]),
        })
        .unwrap();
        Self { store, policy, app }
    }

    fn login(&self, organization: &'static str, principal: &'static str) -> Login {
        let now = chrono::Utc::now();
        let session = uuid::Uuid::new_v4().to_string();
        let permission_version = self.policy.permission_version(organization).unwrap();
        LoginSessions::new(self.store.clone())
            .create(NewLoginSession {
                organization_id: organization.into(),
                session_id: session.clone(),
                principal_id: principal.into(),
                auth_time: now.to_rfc3339(),
                issued_at: now.to_rfc3339(),
                absolute_expires_at: (now + chrono::Duration::hours(2)).to_rfc3339(),
                idle_expires_at: (now + chrono::Duration::hours(1)).to_rfc3339(),
                permission_version,
                client_binding: "isolated language settings".into(),
                mode: LoginSessionMode::Cookie,
                native_secret_hash: None,
            })
            .unwrap();
        let csrf = csrf::mint(&CsrfSecret::new(SECRET.to_vec()).unwrap(), &session).unwrap();
        Login {
            organization,
            principal,
            session,
            csrf,
        }
    }

    fn sections(&self, organization: &str) -> Vec<(String, String, String, String)> {
        let conn = self.store.lock_for_adapter().unwrap();
        let mut statement = conn
            .prepare(
                "SELECT section, settings_json, created_at, updated_at FROM server_settings
             WHERE organization_id = ?1 ORDER BY section",
            )
            .unwrap();
        statement
            .query_map([organization], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
            })
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap()
    }
}

impl Login {
    fn update(&self, expected: &str, language: &str) -> Value {
        json!({
            "organizationId": self.organization,
            "principalId": self.principal,
            "expected": expected,
            "language": language
        })
    }

    async fn call(
        &self,
        app: &Router,
        method: &str,
        path: &str,
        body: Value,
    ) -> (StatusCode, Value) {
        self.with_header(app, method, path, body, &self.csrf).await
    }

    async fn with_header(
        &self,
        app: &Router,
        method: &str,
        path: &str,
        body: Value,
        csrf_header: &str,
    ) -> (StatusCode, Value) {
        let request = Request::builder()
            .method(method)
            .uri(path)
            .header(
                header::COOKIE,
                format!(
                    "__Host-dz_session={}; __Host-dz_csrf={}",
                    self.session, self.csrf
                ),
            )
            .header(crate::csrf::CSRF_HEADER, csrf_header)
            .header(header::CONTENT_TYPE, "application/json")
            .body(if method == "GET" {
                Body::empty()
            } else {
                Body::from(body.to_string())
            })
            .unwrap();
        let response = app.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let wire =
            serde_json::from_slice(&to_bytes(response.into_body(), 1024 * 1024).await.unwrap())
                .unwrap();
        (status, wire)
    }
}

#[tokio::test]
async fn first_read_and_noop_do_not_materialize_preference_rows() {
    let f = Fixture::new();
    let login = f.login(ORG, "first");
    let (status, read) = login.call(&f.app, "GET", PATH, Value::Null).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        read,
        json!({"organizationId":ORG,"principalId":"first","language":"en"})
    );
    assert!(f.sections(ORG).is_empty());

    let (status, same) = login
        .call(&f.app, "PATCH", PATH, login.update("en", "en"))
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(same, read);
    assert!(f.sections(ORG).is_empty());

    let (status, changed) = login
        .call(&f.app, "PATCH", PATH, login.update("en", "zh-CN"))
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(changed["language"], "zh-CN");
    assert_eq!(f.sections(ORG).len(), 1);
    assert_eq!(f.sections(ORG)[0].0, "preferences");
    let (status, full) = login
        .call(&f.app, "GET", "/api/v1/settings", Value::Null)
        .await;
    assert_eq!(status, StatusCode::OK);
    let mut expected = serde_json::to_value(crate::storage::default_shared_settings()).unwrap();
    expected["preferences"]["language"] = json!("zh-CN");
    assert_eq!(full, expected); // legacy whole-document reader unchanged
}

#[tokio::test]
async fn stale_language_rejects_and_unrelated_peer_write_is_preserved() {
    let f = Fixture::new();
    let login = f.login(ORG, "first");
    let peer = f.login(ORG, "peer");
    let (_, raw) = login.call(&f.app, "GET", PATH, Value::Null).await;
    assert_eq!(raw["language"], "en");

    // A different principal with the existing organization-level settings
    // authority writes a genuine legacy document after that read.
    let (status, mut document) = peer
        .call(&f.app, "GET", "/api/v1/settings", Value::Null)
        .await;
    assert_eq!(status, StatusCode::OK);
    document["preferences"]["editorFontSize"] = json!(17);
    document["preferences"]["wappSettings"] = json!({"opaque":{"keep":[1,"peer"]}});
    let (status, saved) = peer
        .call(
            &f.app,
            "PUT",
            "/api/v1/settings",
            json!({"settings":document}),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(saved, document);
    let before = f.sections(ORG);

    let (status, changed) = login
        .call(&f.app, "PATCH", PATH, login.update("en", "zh-CN"))
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(changed["language"], "zh-CN");
    let after = f.sections(ORG);
    assert_eq!(before.len(), after.len());
    for (old, new) in before.iter().zip(&after) {
        if old.0 == "preferences" {
            let mut expected: Value = serde_json::from_str(&old.1).unwrap();
            expected["language"] = json!("zh-CN");
            assert_eq!(serde_json::from_str::<Value>(&new.1).unwrap(), expected);
            assert_eq!(old.2, new.2);
        } else {
            assert_eq!(old, new);
        }
    }

    let (status, conflict) = peer
        .call(&f.app, "PATCH", PATH, peer.update("en", "en"))
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(conflict["code"], "contextConflict");
    assert_eq!(f.sections(ORG), after);
    let (status, observed) = peer.call(&f.app, "GET", PATH, Value::Null).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        observed,
        json!({"organizationId":ORG,"principalId":"peer","language":"zh-CN"})
    );
    assert_eq!(f.sections(ORG), after);
}

#[tokio::test]
async fn identity_and_real_login_csrf_binding_refuse_stale_or_foreign_writes() {
    let f = Fixture::new();
    let login = f.login(ORG, "first");
    let peer = f.login(ORG, "peer");
    let foreign = f.login(OTHER, "foreign");
    let replacement = f.login(ORG, "first"); // same principal, different real cookie login
    let response = f
        .app
        .clone()
        .oneshot(Request::get(PATH).body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

    for (actor, arguments) in [
        (&foreign, login.update("en", "zh-CN")),
        (&peer, login.update("en", "zh-CN")),
    ] {
        let (status, _) = actor.call(&f.app, "PATCH", PATH, arguments).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
    }
    let (status, _) = replacement
        .with_header(
            &f.app,
            "PATCH",
            PATH,
            login.update("en", "zh-CN"),
            &login.csrf,
        )
        .await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "old CSRF cannot authorize a newly logged-in session"
    );
    assert!(f.sections(ORG).is_empty());
    assert!(f.sections(OTHER).is_empty());

    let (status, _) = replacement
        .call(&f.app, "PATCH", PATH, replacement.update("en", "zh-CN"))
        .await;
    assert_eq!(status, StatusCode::OK);
    let (status, independent) = foreign.call(&f.app, "GET", PATH, Value::Null).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        independent,
        json!({"organizationId":OTHER,"principalId":"foreign","language":"en"})
    );
    assert!(f.sections(OTHER).is_empty());
}

#[tokio::test]
async fn custom_and_forward_fields_survive_and_invalid_leaf_never_writes() {
    use rusqlite::params;
    let f = Fixture::new();
    let login = f.login(ORG, "first");
    let mut preferences =
        serde_json::to_value(crate::storage::default_shared_settings().preferences).unwrap();
    preferences["language"] = json!("custom:fixture");
    preferences["unknownFuture"] = json!({"nested":[true,{"μ":"opaque"}]});
    let raw = serde_json::to_string(&preferences).unwrap();
    f.store.lock_for_adapter().unwrap().execute(
        "INSERT INTO server_settings (organization_id, section, settings_json, created_at, updated_at)
         VALUES (?1, 'preferences', ?2, 'seed', 'seed')",
        params![ORG, raw],
    ).unwrap();
    let before = f.sections(ORG);
    let (status, receipt) = login.call(&f.app, "GET", PATH, Value::Null).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(receipt["language"], "custom:fixture");
    assert_eq!(f.sections(ORG), before);
    let (status, _) = login
        .call(
            &f.app,
            "PATCH",
            PATH,
            login.update("custom:fixture", "unknown"),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = login
        .call(&f.app, "PATCH", PATH, login.update("en", "zh-CN"))
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(f.sections(ORG), before);
    let (status, saved) = login
        .call(&f.app, "PATCH", PATH, login.update("custom:fixture", "en"))
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(saved["language"], "en");
    let updated = f.sections(ORG);
    preferences["language"] = json!("en");
    assert_eq!(
        serde_json::from_str::<Value>(&updated[0].1).unwrap(),
        preferences
    );
    assert_eq!(updated[0].2, "seed");

    // Ambiguous duplicated field is corruption, not an opportunity to guess.
    f.store
        .lock_for_adapter()
        .unwrap()
        .execute(
            "UPDATE server_settings SET settings_json = ?2
         WHERE organization_id = ?1 AND section = 'preferences'",
            params![ORG, r#"{"language":"en","language":"zh-CN"}"#],
        )
        .unwrap();
    let corrupt = f.sections(ORG);
    assert_eq!(
        login.call(&f.app, "GET", PATH, Value::Null).await.0,
        StatusCode::SERVICE_UNAVAILABLE
    );
    assert_eq!(
        login
            .call(&f.app, "PATCH", PATH, login.update("en", "zh-CN"))
            .await
            .0,
        StatusCode::SERVICE_UNAVAILABLE
    );
    assert_eq!(f.sections(ORG), corrupt);
}
