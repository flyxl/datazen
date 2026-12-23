//! Rune's opt-in Streamable HTTP MCP endpoint and its local approval lifecycle.

mod writes;

use std::future::IntoFuture;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread::JoinHandle;

use axum::{
    body::{to_bytes, Body},
    extract::{Request, State},
    http::{header, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    Router,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use datazen::connection::application::ConnectionService;
use datazen::execution::domain::permission::McpPermissionMode;
use datazen::execution::runtime::driver_registry::DriverRegistry;
use datazen::mcp::policy::McpToolPolicy;
use rmcp::transport::streamable_http_server::{
    session::local::LocalSessionManager, StreamableHttpServerConfig, StreamableHttpService,
};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;

use crate::native_approval_bridge::ApprovalBridge;

const MAX_CALL_BYTES: usize = 64 * 1024;
const MAX_PARALLEL_REQUESTS: usize = 16;

#[derive(Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
struct Settings {
    mcp_http_enabled: bool,
    mcp_http_port: u16,
    mcp_permission_mode: McpPermissionMode,
    mcp_disabled_tools: std::collections::HashSet<String>,
    mcp_allowed_connection_ids: Vec<String>,
    mcp_allowed_databases: Vec<String>,
    mcp_allowed_namespaces: Vec<String>,
    safe_mode: Option<bool>,
}

impl Settings {
    fn read(data_dir: &Path) -> Result<Self, &'static str> {
        let document =
            crate::FileSettingsRepository::open(&crate::settings::settings_path(data_dir))
                .strict_document()
                .map_err(|_| "Could not read MCP settings.")?;
        serde_json::from_value(document).map_err(|_| "MCP settings are invalid.")
    }

    fn policy(&self) -> McpToolPolicy {
        McpToolPolicy {
            permission_mode: self.mcp_permission_mode,
            disabled_tools: self.mcp_disabled_tools.clone(),
            allowed_connection_ids: self.mcp_allowed_connection_ids.clone(),
            allowed_databases: self.mcp_allowed_databases.clone(),
            allowed_namespaces: self.mcp_allowed_namespaces.clone(),
        }
    }
}

/// The server/thread lifetime follows the application lifetime.
pub struct Listener {
    cancel: CancellationToken,
    thread: Option<JoinHandle<()>>,
    pub(crate) port: u16,
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.cancel.cancel();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

pub(crate) fn start(
    data_dir: PathBuf,
    connections: Arc<ConnectionService>,
    registry: Arc<DriverRegistry>,
    approvals: ApprovalBridge,
) -> Result<Option<Listener>, &'static str> {
    let settings = Settings::read(&data_dir)?;
    if !settings.mcp_http_enabled {
        return Ok(None);
    }
    let hash = read_token_hash(&data_dir)?;
    let listener =
        std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, settings.mcp_http_port))
            .map_err(|_| "Could not bind the MCP loopback port.")?;
    let port = listener
        .local_addr()
        .map_err(|_| "Could not read the MCP loopback port.")?
        .port();
    listener
        .set_nonblocking(true)
        .map_err(|_| "Could not configure the MCP listener.")?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| "Could not start the MCP worker.")?;
    let cancel = CancellationToken::new();
    let writes = writes::WriteTool::new(data_dir, connections, registry, approvals, cancel.clone());
    let app = router(writes, hash, port, cancel.child_token());
    let shutdown = cancel.clone();
    let thread = std::thread::Builder::new()
        .name("rune-mcp-http".into())
        .spawn(move || {
            runtime.block_on(async move {
                if let Ok(listener) = tokio::net::TcpListener::from_std(listener) {
                    tracing::info!(target: "datazen_native_host", port, "Native MCP HTTP listening on 127.0.0.1");
                    let serving = axum::serve(listener, app);
                    tokio::select! {
                        result = serving.into_future() => {
                            if result.is_err() {
                                tracing::warn!(target: "datazen_native_host", "Native MCP HTTP listener stopped unexpectedly");
                            }
                        }
                        () = shutdown.cancelled() => {}
                    }
                }
            });
        })
        .map_err(|_| "Could not start the MCP listener thread.")?;
    Ok(Some(Listener {
        cancel,
        thread: Some(thread),
        port,
    }))
}

const TOKEN_FILE: &str = "mcp-http-token.json";

/// Rotate and save the bearer hash, returning the new plaintext once to the CLI.
pub fn generate_token(data_dir: &Path) -> Result<String, &'static str> {
    use rand::RngCore as _;
    use std::io::Write as _;

    let mut random = [0; 32];
    rand::rngs::OsRng
        .try_fill_bytes(&mut random)
        .map_err(|_| "Could not generate a secure MCP token.")?;
    let token = URL_SAFE_NO_PAD.encode(random);
    let hash = format!("{:x}", Sha256::digest(token.as_bytes()));
    let error = "Could not write the MCP token hash.";
    std::fs::create_dir_all(data_dir).map_err(|_| error)?;
    let mut file = tempfile::NamedTempFile::new_in(data_dir).map_err(|_| error)?;
    let last4 = token.get(token.len().saturating_sub(4)..).ok_or(error)?;
    serde_json::to_writer(
        &mut file,
        &serde_json::json!({"hash": hash, "last4": last4}),
    )
    .map_err(|_| error)?;
    file.flush().map_err(|_| error)?;
    file.as_file().sync_all().map_err(|_| error)?;
    file.persist(data_dir.join(TOKEN_FILE)).map_err(|_| error)?;
    Ok(token)
}

pub(crate) fn token_file_snapshot(data_dir: &Path) -> Result<Vec<u8>, &'static str> {
    std::fs::read(data_dir.join(TOKEN_FILE)).map_err(|_| "Could not read the MCP token file.")
}

pub(crate) fn restore_token_file(data_dir: &Path, contents: &[u8]) -> Result<(), &'static str> {
    use std::io::Write as _;

    let error = "Could not restore the MCP token file.";
    std::fs::create_dir_all(data_dir).map_err(|_| error)?;
    let mut file = tempfile::NamedTempFile::new_in(data_dir).map_err(|_| error)?;
    file.write_all(contents).map_err(|_| error)?;
    file.flush().map_err(|_| error)?;
    file.as_file().sync_all().map_err(|_| error)?;
    file.persist(data_dir.join(TOKEN_FILE)).map_err(|_| error)?;
    Ok(())
}

fn read_token_hash(data_dir: &Path) -> Result<[u8; 32], &'static str> {
    #[derive(Deserialize)]
    struct StoredToken {
        hash: String,
    }

    let path = data_dir.join(TOKEN_FILE);
    let error = "Could not read a valid MCP token hash.";
    let bytes = std::fs::read(path).map_err(|_| error)?;
    let stored: StoredToken = serde_json::from_slice(&bytes).map_err(|_| error)?;
    if stored.hash.len() != 64 || !stored.hash.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(error);
    }
    let mut hash = [0; 32];
    for (index, byte) in hash.iter_mut().enumerate() {
        let start = index * 2;
        let pair = stored.hash.get(start..start + 2).ok_or(error)?;
        *byte = u8::from_str_radix(pair, 16).map_err(|_| error)?;
    }
    Ok(hash)
}

pub(crate) fn token_configured(data_dir: &Path) -> bool {
    read_token_hash(data_dir).is_ok()
}

pub(crate) fn token_last4(data_dir: &Path) -> Option<String> {
    #[derive(Deserialize)]
    struct StoredToken {
        last4: String,
    }

    let token: StoredToken =
        serde_json::from_slice(&std::fs::read(data_dir.join(TOKEN_FILE)).ok()?).ok()?;
    (token.last4.len() == 4 && token.last4.is_ascii()).then_some(token.last4)
}

fn token_hash(token: &str) -> Option<[u8; 32]> {
    if token.len() != 43 || URL_SAFE_NO_PAD.decode(token).ok()?.len() != 32 {
        return None;
    }
    Some(Sha256::digest(token.as_bytes()).into())
}

#[derive(Clone)]
struct RequestLifetime(CancellationToken);

#[derive(Clone)]
struct TransportGate {
    token: [u8; 32],
    requests: Arc<Semaphore>,
}

fn router(
    writes: writes::WriteTool,
    token: [u8; 32],
    port: u16,
    cancel: CancellationToken,
) -> Router {
    // The tool has no client-side database session. Stateless mode avoids
    // retaining abandoned MCP sessions and uses the MCP JSON response mode.
    let mut config = StreamableHttpServerConfig::default();
    config.stateful_mode = false;
    config.json_response = true;
    config.allowed_hosts = vec![format!("127.0.0.1:{port}"), format!("localhost:{port}")];
    config.cancellation_token = cancel;
    let transport = StreamableHttpService::new(
        move || Ok(writes.clone()),
        Arc::new(LocalSessionManager::default()),
        config,
    );
    let gate = TransportGate {
        token,
        requests: Arc::new(Semaphore::new(MAX_PARALLEL_REQUESTS)),
    };
    Router::new()
        .route_service("/mcp", transport)
        .layer(middleware::from_fn_with_state(gate, authenticate))
}

async fn authenticate(State(gate): State<TransportGate>, request: Request, next: Next) -> Response {
    let matches = request
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split_once(' '))
        .filter(|(scheme, _)| scheme.eq_ignore_ascii_case("Bearer"))
        .and_then(|(_, token)| token_hash(token))
        .is_some_and(|hash| bool::from(hash.ct_eq(&gate.token)));
    if !matches {
        return (
            StatusCode::UNAUTHORIZED,
            [(header::WWW_AUTHENTICATE, "Bearer")],
        )
            .into_response();
    }
    // Native clients carry no Origin. Refuse browser-initiated traffic.
    if request.headers().contains_key(header::ORIGIN) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Ok(_slot) = gate.requests.try_acquire() else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let (mut parts, body) = request.into_parts();
    parts.headers.remove(header::AUTHORIZATION);
    let request_cancel = CancellationToken::new();
    let _cancel_on_disconnect = request_cancel.clone().drop_guard();
    parts.extensions.insert(RequestLifetime(request_cancel));
    let Ok(Ok(body)) = tokio::time::timeout(
        std::time::Duration::from_secs(10),
        to_bytes(body, MAX_CALL_BYTES),
    )
    .await
    else {
        return StatusCode::PAYLOAD_TOO_LARGE.into_response();
    };
    next.run(Request::from_parts(parts, Body::from(body))).await
}

/// Report an explicit saved MCP allowlist reference, including when HTTP is
/// disabled today: enabling it later must not silently retarget that grant.
/// Runtime approvals and authorization in other stores are not covered.
#[cfg(target_os = "linux")]
pub(crate) fn collect_connection_impact(
    data_dir: &Path,
    connection_id: &str,
    impact: &mut datazen::connection::impact::ConnectionImpact,
) {
    use datazen::connection::impact::{ReferenceCoverage, ReferenceKind, ReferencePoint};
    use std::{io::Read, os::unix::fs::OpenOptionsExt};

    fn read_allowlist(data_dir: &Path) -> Option<Vec<String>> {
        const MAX_SETTINGS: u64 = 4 * 1024 * 1024;
        let file = match std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(crate::settings::settings_path(data_dir))
        {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Some(Vec::new()),
            Err(_) => return None,
        };
        if !file.metadata().ok()?.is_file() {
            return None;
        }
        let mut bytes = Vec::new();
        file.take(MAX_SETTINGS + 1).read_to_end(&mut bytes).ok()?;
        if bytes.len() as u64 > MAX_SETTINGS {
            return None;
        }
        // Direct typed parsing rejects duplicate recognized properties,
        // unlike deserializing into a generic JSON object first.
        Some(
            serde_json::from_slice::<Settings>(&bytes)
                .ok()?
                .mcp_allowed_connection_ids,
        )
    }

    let coverage = match read_allowlist(data_dir) {
        Some(ids) if !connection_id.is_empty() => {
            if ids.iter().any(|id| id == connection_id) {
                impact.references.push(ReferencePoint {
                    kind: ReferenceKind::McpPermission,
                    id: "mcpAllowedConnectionIds".into(),
                    parent_id: None,
                    label: "MCP connection allowlist".into(),
                    role: "allowedConnection".into(),
                });
            }
            ReferenceCoverage::Inspected
        }
        _ => ReferenceCoverage::Unavailable,
    };
    impact
        .coverage
        .insert(ReferenceKind::McpPermission, coverage);
    impact.sort_and_dedup();
}
