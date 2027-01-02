//! Real cookie-authenticated Settings router fixture shared by narrow leaf
//! tests. No identity extension is injected and no external IdP is contacted.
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
use tower::ServiceExt;

const SECRET: &[u8] = b"isolated-language-settings-fixture";
pub(super) const ORG: &str = "language-org";
pub(super) const OTHER: &str = "language-peer-org";

pub(super) struct Login {
    pub(super) organization: &'static str,
    pub(super) principal: &'static str,
    pub(super) session: String,
    pub(super) csrf: String,
}

pub(super) struct Fixture {
    pub(super) store: Arc<AdminStore>,
    policy: Arc<PolicyService>,
    pub(super) app: Router,
}

impl Fixture {
    pub(super) fn new() -> Self {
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
            domain_routers: Some(vec![super::settings_router(SettingsState {
                store: store.clone(),
            })]),
        })
        .unwrap();
        Self { store, policy, app }
    }

    pub(super) fn login(&self, organization: &'static str, principal: &'static str) -> Login {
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

    pub(super) fn sections(&self, organization: &str) -> Vec<(String, String, String, String)> {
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
    pub(super) async fn call(
        &self,
        app: &Router,
        method: &str,
        path: &str,
        body: Value,
    ) -> (StatusCode, Value) {
        self.with_header(app, method, path, body, &self.csrf).await
    }

    pub(super) async fn with_header(
        &self,
        app: &Router,
        method: &str,
        path: &str,
        body: Value,
        csrf_header: &str,
    ) -> (StatusCode, Value) {
        let response = self
            .request(app, method, path, body, Some(csrf_header))
            .await;
        let status = response.status();
        let wire =
            serde_json::from_slice(&to_bytes(response.into_body(), 1024 * 1024).await.unwrap())
                .unwrap();
        (status, wire)
    }

    pub(super) async fn request(
        &self,
        app: &Router,
        method: &str,
        path: &str,
        body: Value,
        proof: Option<&str>,
    ) -> Response {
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
            .header(header::CONTENT_TYPE, "application/json");
        let request = if let Some(proof) = proof {
            request.header(crate::csrf::CSRF_HEADER, proof)
        } else {
            request
        };
        let request = request
            .body(if matches!(method, "GET" | "HEAD") {
                Body::empty()
            } else {
                Body::from(body.to_string())
            })
            .unwrap();
        app.clone().oneshot(request).await.unwrap()
    }
}
