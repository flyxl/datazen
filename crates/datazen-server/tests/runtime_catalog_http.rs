//! The actual server binary, runtime lease, catalog artifact and login/CSRF chain.
//! `cargo test -p datazen-server --features driver-sqlite --test runtime_catalog_http`
#![cfg(feature = "driver-sqlite")]

use std::{
    fs,
    net::TcpListener,
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::Arc,
    time::Duration,
};

use datazen::connection::domain::{
    ConnectionRepository, ConnectionScope, NamespaceTarget, ProfileDraft, ProfileRepository,
};
use datazen::shared::{
    context::RequestContext,
    id::{ClientInstanceId, IdempotencyKey, OrganizationId, PrincipalId, RequestId},
};
use datazen_driver_api::ConnectionConfig;
use datazen_server::{
    config::DEV_DEFAULT_SERVER_SECRET,
    csrf::{mint, CsrfSecret},
    execution::secret_provider::ServerSecretVault,
    policy::{PolicyService, Role},
    storage::{
        login_sessions::{LoginSessionMode, NewLoginSession},
        AdminStore, LoginSessions, ServerConnections, ServerProfiles,
    },
};
use reqwest::{Client, Method, Response, StatusCode};
use serde_json::{json, Value};

const ORG: &str = "catalog-fixture-org";
const PRINCIPAL: &str = "catalog-fixture-admin";

struct TestServer {
    dir: PathBuf,
    child: Option<Child>,
    client: Client,
    origin: String,
    cookie: String,
    csrf: String,
    connection_id: String,
}

impl Drop for TestServer {
    fn drop(&mut self) {
        if let Some(child) = self.child.as_mut() {
            let _ = child.kill();
            let _ = child.wait();
        }
        let _ = fs::remove_dir_all(&self.dir);
    }
}

impl TestServer {
    async fn start() -> Self {
        let dir = std::env::temp_dir().join(format!("dz-http-catalog-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&dir).expect("fresh fixture directory");
        // Bind only loopback. The actual server process uses the same address.
        let listener = TcpListener::bind("127.0.0.1:0").expect("loopback listener");
        let address = listener.local_addr().expect("loopback address");
        let mut fixture = Self {
            dir,
            child: None,
            client: Client::new(),
            origin: format!("http://{address}"),
            cookie: String::new(),
            csrf: String::new(),
            connection_id: String::new(),
        };
        let admin = fixture.dir.join("admin.sqlite");
        let data = fixture.dir.join("data.sqlite");
        rusqlite::Connection::open(&data)
            .expect("fixture data database")
            .execute_batch(
                r#"
                CREATE TABLE "with.dot" (id INTEGER PRIMARY KEY);
                INSERT INTO "with.dot" VALUES (9223372036854775807);
                CREATE VIEW same_data AS SELECT id FROM "with.dot";
            "#,
            )
            .expect("seed fixture data");
        let store = Arc::new(AdminStore::open(&admin).expect("fixture admin database"));
        store.migrate().expect("fixture migrations");
        let secret = DEV_DEFAULT_SERVER_SECRET.as_bytes().to_vec();
        PolicyService::new(store.clone(), secret.clone())
            .expect("fixture policy")
            .create_membership(ORG, PRINCIPAL, Role::OrgAdmin, "catalog-fixture-sub")
            .expect("fixture membership");
        let sid = uuid::Uuid::new_v4().to_string();
        let now = chrono::Utc::now();
        let at = |secs| (now + chrono::Duration::seconds(secs)).to_rfc3339();
        LoginSessions::new(store.clone())
            .create(NewLoginSession {
                organization_id: ORG.into(),
                session_id: sid.clone(),
                principal_id: PRINCIPAL.into(),
                auth_time: at(0),
                issued_at: at(0),
                absolute_expires_at: at(600),
                idle_expires_at: at(600),
                permission_version: 1,
                client_binding: "catalog-fixture".into(),
                mode: LoginSessionMode::Cookie,
                native_secret_hash: None,
            })
            .expect("fixture login session");
        fixture.csrf = mint(
            &CsrfSecret::new(secret.clone()).expect("fixture secret"),
            &sid,
        )
        .expect("fixture CSRF");
        fixture.cookie = format!("__Host-dz_session={sid}; __Host-dz_csrf={}", fixture.csrf);
        let ctx = RequestContext::new(
            OrganizationId::new(ORG),
            PrincipalId::new(PRINCIPAL),
            None,
            ClientInstanceId::new("catalog-fixture"),
            RequestId::new("catalog-fixture"),
            None,
        );
        let profile = ServerProfiles::new(store.clone())
            .create(
                &ctx,
                ProfileDraft::new("Catalog fixture", "sqlite")
                    .with_initial_namespace(NamespaceTarget::database("main")),
                &IdempotencyKey::new("catalog-fixture-profile"),
            )
            .await
            .expect("fixture profile");
        fixture.connection_id = profile.connection_id.as_str().into();
        let config: ConnectionConfig = serde_json::from_value(json!({
            "id": fixture.connection_id, "name": "Catalog fixture", "databaseType": "sqlite", "database": data, "readOnly": true,
        })).expect("fixture connection");
        let vault = Arc::new(ServerSecretVault::new(store.clone(), secret).expect("fixture vault"));
        ServerConnections::new(store, vault)
            .save(&ConnectionScope::new(ORG), config)
            .await
            .expect("fixture credential-free config");
        drop(listener);
        fixture.child = Some(
            Command::new(env!("CARGO_BIN_EXE_datazen-server"))
                .arg("serve")
                .env_clear()
                .env("DATAZEN_SERVER_DB", admin)
                .env("DATAZEN_SERVER_ORGANIZATION_ID", ORG)
                .env("DATAZEN_SERVER_LISTEN", address.to_string())
                .env(
                    "DATAZEN_SERVER_ARTIFACT_ROOT",
                    fixture.dir.join("artifacts"),
                )
                .env("DATAZEN_SERVER_WAPPS_DIR", fixture.dir.join("wapps"))
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .expect("start datazen-server"),
        );
        for _ in 0..100 {
            if fixture
                .client
                .get(format!("{}/readyz", fixture.origin))
                .send()
                .await
                .is_ok_and(|r| r.status().is_success())
            {
                return fixture;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("isolated datazen-server did not become ready");
    }

    async fn send(
        &self,
        method: Method,
        path: &str,
        body: Option<&Value>,
        login: bool,
        csrf: bool,
    ) -> Response {
        let mut req = self
            .client
            .request(method, format!("{}/api/v1{path}", self.origin));
        if login {
            req = req.header("cookie", &self.cookie);
        }
        if csrf {
            req = req.header("x-dz-csrf-token", &self.csrf);
        }
        if let Some(body) = body {
            req = req.json(body);
        }
        req.send().await.expect("loopback HTTP")
    }

    async fn submit(&self, input_database: &str, revision: &str) -> Response {
        let token: Value = self
            .send(
                Method::POST,
                "/submission-tokens",
                Some(&json!({"operation":"executeAtTarget","handle":null})),
                true,
                true,
            )
            .await
            .error_for_status()
            .expect("issue authenticated execution token")
            .json()
            .await
            .expect("token body");
        self.send(Method::POST, "/executions", Some(&json!({
            "target":{"connectionId":self.connection_id,"namespace":{"database":"main","schema":null,"catalog":null,"path":[]},"object":null},
            "expectedConfigRevision":revision,
            "call":{"command":"list_catalog","input":{"database":input_database,"schema":null}},
            "idempotencyKey":token["idempotencyKey"],"submissionToken":token,
        })), true, true).await
    }

    async fn terminal(&self, response: Response) -> Value {
        assert_eq!(response.status(), StatusCode::ACCEPTED);
        let receipt: Value = response.json().await.expect("execution receipt");
        let id = receipt["executionId"].as_str().expect("execution ID");
        for _ in 0..100 {
            let value: Value = self
                .send(Method::GET, &format!("/executions/{id}"), None, true, false)
                .await
                .error_for_status()
                .expect("read execution")
                .json()
                .await
                .expect("execution view");
            if matches!(
                value["state"].as_str(),
                Some("succeeded" | "failed" | "cancelled")
            ) {
                return value;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("catalog execution did not reach a terminal state");
    }
}

#[tokio::test]
async fn real_catalog_artifact_remains_bound_to_the_authorized_target() {
    let app = TestServer::start().await;
    let request = json!({"operation":"executeAtTarget","handle":null});
    assert_eq!(
        app.send(
            Method::POST,
            "/submission-tokens",
            Some(&request),
            false,
            false
        )
        .await
        .status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        app.send(
            Method::POST,
            "/submission-tokens",
            Some(&request),
            true,
            false
        )
        .await
        .status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(app.submit("main", "0").await.status(), StatusCode::CONFLICT);
    let view = app.terminal(app.submit("main", "1").await).await;
    assert_eq!(view["state"], "succeeded");
    let id = view["artifactIds"][0]
        .as_str()
        .expect("retained catalog artifact");
    let path = format!("/artifacts/{id}?chunkIndex=0");
    assert_eq!(
        app.send(Method::GET, &path, None, false, false)
            .await
            .status(),
        StatusCode::UNAUTHORIZED
    );
    let artifact: Value = app
        .send(Method::GET, &path, None, true, false)
        .await
        .error_for_status()
        .expect("read scoped catalog")
        .json()
        .await
        .expect("artifact bytes are JSON");
    let result = &artifact["output"]["data"];
    assert_eq!(result["database"], "main");
    assert_eq!(
        result["relations"].as_array().expect("two relations").len(),
        2
    );
    assert_eq!(
        result["relations"][0]["ref"],
        json!({"database":"main","schema":null,"name":"same_data"})
    );
    assert_eq!(result["relations"][0]["kind"], "view");
    assert_eq!(result["relations"][1]["ref"]["name"], "with.dot");
    let mismatch = app.terminal(app.submit("different", "1").await).await;
    assert_eq!(mismatch["state"], "failed");
    for id in mismatch["artifactIds"].as_array().expect("artifact index") {
        let path = format!(
            "/artifacts/{}?chunkIndex=0",
            id.as_str().expect("artifact id")
        );
        let artifact: Value = app
            .send(Method::GET, &path, None, true, false)
            .await
            .error_for_status()
            .expect("read failure artifact")
            .json()
            .await
            .expect("error artifact");
        assert_ne!(artifact["output"]["kind"], "commandResult");
    }
}
