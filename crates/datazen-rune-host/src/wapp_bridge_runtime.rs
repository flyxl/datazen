//! Native host for the shared Workspace App postMessage bridge.
//!
//! WKWebView callbacks are handed to this worker so bridge commands never
//! block Rune's UI loop. Replies are drained by the page host and posted back
//! into the matching sandbox frame on the AppKit thread.

use std::{
    collections::HashMap,
    sync::{
        mpsc::{self, Receiver, SyncSender, TrySendError},
        Arc, Mutex,
    },
    thread,
    time::Instant,
};

use datazen::{
    execution::application::{orchestration::RuntimeConnectionUseCases, ConnectionUseCases},
    execution::runtime::driver_registry::DriverRegistry,
    table_editing::ports::ArtifactChunkReader,
    workflow::{
        application::{
            resource_execution::PreparedExecution, resource_execution::ResourceExecutionHost,
        },
        domain::error::WorkflowError,
    },
};
use datazen::{
    shared::{context::RequestContext, error::ApiError, id::Counter},
    workspace_apps::{
        manager::WappManager,
        protocol::{route_datazen_request, DatazenOutcome, QueryMap},
        storage::{storage_get, storage_remove, storage_set},
        Permission,
    },
};
use datazen_driver_api::{ConnectionConfig, DatabaseDriver};
use datazen_ui_api::types::wapp::WappPermission;
use datazen_ui_api::{
    build_theme_snapshot, AttachBridgeOptions, BridgeEffect, ConnectionConfigLike, ThemeSnapshot,
    ThemeSnapshotInput, WappBridge, WappBridgeHost, THEME_TOKENS,
};
use serde_json::Value;

use crate::backend::{HostProfiles, HostSessionBackend};

#[path = "wapp_bridge_sessions.rs"]
mod sessions;
use sessions::{
    cancel_session_approvals, cancel_session_approvals_for_tab, respond_session_approval,
    NativeWappSessions,
};

const WORKER_QUEUE_CAPACITY: usize = 128;

#[derive(Clone)]
pub struct NativeWappBridgeDependencies {
    pub runtime: Arc<RuntimeConnectionUseCases>,
    pub profiles: Arc<HostProfiles>,
    pub backend: Arc<HostSessionBackend>,
    pub registry: Arc<DriverRegistry>,
    pub settings_document: Arc<Mutex<Value>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct NativeWappBridgeContext {
    pub active_connection_id: Option<String>,
    pub locale: String,
    pub dark: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct WappPageIdentity {
    pub tab_key: String,
    pub wapp_id: String,
    pub reload_nonce: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum NativeWappBridgeOutput {
    PostMessage {
        page: WappPageIdentity,
        message: Value,
    },
    Notification {
        title: String,
        body: Option<String>,
    },
    SessionApprovalRequired {
        request_id: String,
        page: WappPageIdentity,
        connection_id: String,
        database: String,
        schema: Option<String>,
    },
}

struct PendingSessionApproval {
    page: WappPageIdentity,
    response: SyncSender<bool>,
}

enum WorkerInput {
    Context(NativeWappBridgeContext),
    FrameLoaded(WappPageIdentity),
    Message {
        page: WappPageIdentity,
        message: Value,
    },
    Detach(WappPageIdentity),
}

struct BoundBridge {
    page: WappPageIdentity,
    bridge: WappBridge,
}

pub(crate) struct NativeWappBridgeRuntime {
    input: SyncSender<WorkerInput>,
    output: Receiver<NativeWappBridgeOutput>,
    approvals: Arc<Mutex<HashMap<String, PendingSessionApproval>>>,
}

impl NativeWappBridgeRuntime {
    pub(crate) fn start(
        manager: Arc<WappManager>,
        dependencies: NativeWappBridgeDependencies,
    ) -> Result<Self, String> {
        let (input, input_rx) = mpsc::sync_channel(WORKER_QUEUE_CAPACITY);
        let (output_tx, output) = mpsc::channel();
        let approvals = Arc::new(Mutex::new(HashMap::new()));
        let worker_approvals = Arc::clone(&approvals);
        thread::Builder::new()
            .name("native-wapp-bridge".to_owned())
            .spawn(move || {
                bridge_worker(manager, dependencies, input_rx, output_tx, worker_approvals);
            })
            .map_err(|error| format!("could not start the Workspace App bridge worker: {error}"))?;
        Ok(Self {
            input,
            output,
            approvals,
        })
    }

    pub(crate) fn update_context(&self, context: NativeWappBridgeContext) -> bool {
        self.try_send(WorkerInput::Context(context))
    }

    pub(crate) fn frame_loaded(&self, page: WappPageIdentity) {
        cancel_session_approvals_for_tab(&self.approvals, &page.tab_key);
        let _ = self.try_send(WorkerInput::FrameLoaded(page));
    }

    pub(crate) fn message(&self, page: WappPageIdentity, message: Value) {
        let _ = self.try_send(WorkerInput::Message { page, message });
    }

    pub(crate) fn detach(&self, page: WappPageIdentity) {
        self.cancel_approvals(&page);
        let _ = self.try_send(WorkerInput::Detach(page));
    }

    pub(crate) fn respond_session_approval(
        &self,
        request_id: &str,
        tab_key: &str,
        wapp_id: &str,
        reload_nonce: u32,
        approved: bool,
    ) -> bool {
        respond_session_approval(
            &self.approvals,
            request_id,
            tab_key,
            wapp_id,
            reload_nonce,
            approved,
        )
    }

    fn cancel_approvals(&self, page: &WappPageIdentity) {
        cancel_session_approvals(&self.approvals, page);
    }

    pub(crate) fn take_outputs(&self) -> Vec<NativeWappBridgeOutput> {
        self.output.try_iter().collect()
    }

    fn try_send(&self, input: WorkerInput) -> bool {
        match self.input.try_send(input) {
            Ok(()) => true,
            Err(TrySendError::Full(_)) => {
                tracing::warn!("native Workspace App bridge queue is full");
                false
            }
            Err(TrySendError::Disconnected(_)) => {
                tracing::warn!("native Workspace App bridge worker is unavailable");
                false
            }
        }
    }
}

fn bridge_worker(
    manager: Arc<WappManager>,
    dependencies: NativeWappBridgeDependencies,
    input: Receiver<WorkerInput>,
    output: mpsc::Sender<NativeWappBridgeOutput>,
    approvals: Arc<Mutex<HashMap<String, PendingSessionApproval>>>,
) {
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            tracing::error!(error = %error, "could not create the Workspace App bridge runtime");
            return;
        }
    };
    let sessions = NativeWappSessions::new(
        Arc::clone(&manager),
        dependencies.clone(),
        output.clone(),
        Arc::clone(&approvals),
    );
    let mut host = NativeWappBridgeHost {
        manager,
        dependencies,
        runtime,
        output,
        context: NativeWappBridgeContext {
            active_connection_id: None,
            locale: "en".to_owned(),
            dark: false,
        },
        started_at: Instant::now(),
        sessions,
        current_page: None,
    };
    let mut bridges = HashMap::<String, BoundBridge>::new();

    loop {
        let input = match input.recv_timeout(std::time::Duration::from_millis(100)) {
            Ok(input) => input,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                host.sessions.sweep(&host.runtime);
                continue;
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        };
        match input {
            WorkerInput::Context(context) => {
                let theme_changed = host.context.dark != context.dark;
                host.context = context;
                if theme_changed {
                    for bound in bridges.values() {
                        emit_effects(
                            &bound.page,
                            vec![bound.bridge.push_theme_snapshot(&host)],
                            &host.output,
                        );
                    }
                }
            }
            WorkerInput::FrameLoaded(page) => {
                tracing::debug!(target: "datazen_native_host", "Native Workspace App bridge attached to page");
                detach_by_key(&mut bridges, &page.tab_key, &mut host);
                let Some(wapp) = host.manager.get(&page.wapp_id) else {
                    continue;
                };
                if !wapp.enabled {
                    continue;
                }
                let permissions = wapp
                    .manifest
                    .permissions
                    .iter()
                    .filter_map(native_permission)
                    .collect();
                let mut bridge = WappBridge::new(
                    AttachBridgeOptions {
                        wapp_id: page.wapp_id.clone(),
                        permissions,
                        locale: host.context.locale.clone(),
                        ..AttachBridgeOptions::default()
                    },
                    host.new_nonce(),
                );
                let effects = bridge.on_frame_load(&mut host);
                emit_effects(&page, effects, &host.output);
                bridges.insert(page.tab_key.clone(), BoundBridge { page, bridge });
            }
            WorkerInput::Message { page, message } => {
                tracing::debug!(target: "datazen_native_host", "Native Workspace App bridge request received");
                host.current_page = Some(page.clone());
                let Some(bound) = bridges.get_mut(&page.tab_key) else {
                    continue;
                };
                if bound.page != page {
                    continue;
                }
                let effects = bound.bridge.on_message(&mut host, true, &message);
                emit_effects(&page, effects, &host.output);
            }
            WorkerInput::Detach(page) => {
                if bridges
                    .get(&page.tab_key)
                    .is_some_and(|bound| bound.page == page)
                {
                    detach_by_key(&mut bridges, &page.tab_key, &mut host);
                }
            }
        }
        host.sessions.sweep(&host.runtime);
    }

    let keys = bridges.keys().cloned().collect::<Vec<_>>();
    for key in keys {
        detach_by_key(&mut bridges, &key, &mut host);
    }
}

fn detach_by_key(
    bridges: &mut HashMap<String, BoundBridge>,
    key: &str,
    host: &mut NativeWappBridgeHost,
) {
    if let Some(mut bound) = bridges.remove(key) {
        let _ = bound.bridge.detach(host);
    }
}

fn emit_effects(
    page: &WappPageIdentity,
    effects: Vec<BridgeEffect>,
    output: &mpsc::Sender<NativeWappBridgeOutput>,
) {
    for effect in effects {
        if let BridgeEffect::PostMessage(message) = effect {
            if output
                .send(NativeWappBridgeOutput::PostMessage {
                    page: page.clone(),
                    message,
                })
                .is_err()
            {
                tracing::warn!(tab = %page.tab_key, "native Workspace App bridge response was dropped");
            }
        }
    }
}

struct NativeWappBridgeHost {
    manager: Arc<WappManager>,
    dependencies: NativeWappBridgeDependencies,
    runtime: tokio::runtime::Runtime,
    output: mpsc::Sender<NativeWappBridgeOutput>,
    context: NativeWappBridgeContext,
    started_at: Instant,
    sessions: NativeWappSessions,
    current_page: Option<WappPageIdentity>,
}

impl WappBridgeHost for NativeWappBridgeHost {
    fn now_ms(&mut self) -> i64 {
        self.started_at.elapsed().as_millis().min(i64::MAX as u128) as i64
    }

    fn new_nonce(&mut self) -> String {
        uuid::Uuid::new_v4().simple().to_string()
    }

    fn theme_snapshot(&self) -> ThemeSnapshot {
        native_theme_snapshot(self.context.dark)
    }

    fn load_connections(&self) -> Result<Vec<ConnectionConfigLike>, String> {
        let context = crate::host_request_context().clone();
        self.runtime
            .block_on(self.dependencies.runtime.list_connections(&context))
            .map(|connections| {
                connections
                    .into_iter()
                    .map(|connection| ConnectionConfigLike {
                        id: connection.connection_id.as_str().to_owned(),
                        name: connection.name,
                        database_type: connection.driver_id,
                    })
                    .collect()
            })
            .map_err(|_| "connection list unavailable".to_owned())
    }

    fn active_connection_id(&self) -> Option<String> {
        self.context.active_connection_id.clone()
    }

    fn storage_get(&self, wapp_id: &str, key: &str) -> Result<Option<Value>, String> {
        storage_get(self.manager.wapps_dir(), wapp_id, key)
    }

    fn storage_set(&mut self, wapp_id: &str, key: &str, value: Value) -> Result<(), String> {
        storage_set(self.manager.wapps_dir(), wapp_id, key, value)
    }

    fn storage_remove(&mut self, wapp_id: &str, key: &str) -> Result<(), String> {
        storage_remove(self.manager.wapps_dir(), wapp_id, key).map(|_| ())
    }

    fn execute_driver_command(
        &self,
        wapp_id: &str,
        connection_id: &str,
        command: &str,
        args: Value,
    ) -> Result<Value, String> {
        let wapp = self
            .manager
            .get(wapp_id)
            .filter(|wapp| wapp.enabled)
            .ok_or_else(|| "Workspace App is unavailable".to_owned())?;
        if !wapp
            .manifest
            .permissions
            .contains(&Permission::CommandInvoke)
        {
            return Err("Workspace App is missing command permission".into());
        }
        let source = NativeWappResourceExecutionHost {
            runtime: Arc::clone(&self.dependencies.runtime),
            profiles: Arc::clone(&self.dependencies.profiles),
            backend: Arc::clone(&self.dependencies.backend),
            registry: Arc::clone(&self.dependencies.registry),
            settings_document: Arc::clone(&self.dependencies.settings_document),
        };
        self.runtime
            .block_on(datazen::workflow::runtime_reads::read_target_command(
                &source,
                connection_id,
                command,
                args,
            ))
    }

    fn audit_log(&self, wapp_id: &str, api: &str, detail: &str) {
        tracing::info!(target: "extension_audit", wapp_id, api, detail, "Workspace App bridge call");
    }

    fn show_notification(&self, title: &str, body: Option<&str>) -> Result<(), String> {
        self.output
            .send(NativeWappBridgeOutput::Notification {
                title: title.to_owned(),
                body: body.map(str::to_owned),
            })
            .map_err(|_| "Workspace App notification channel is unavailable".to_owned())
    }

    fn resolve_string(&self, wapp_id: &str, key: &str, locale: &str) -> Option<String> {
        if !valid_i18n_key(key) || !valid_locale(locale) || !self.manager.is_enabled(wapp_id) {
            return None;
        }
        let base_locale = locale.split('-').next().unwrap_or(locale);
        let candidates = [locale, base_locale, "en"];
        for candidate in candidates {
            let path = format!("locales/{candidate}.json");
            let result = route_datazen_request(&self.manager, wapp_id, &path, &QueryMap::default());
            let Ok(DatazenOutcome::Asset { bytes, .. }) = result else {
                continue;
            };
            let Ok(Value::Object(dictionary)) = serde_json::from_slice::<Value>(&bytes) else {
                continue;
            };
            if let Some(value) = dictionary.get(key).and_then(Value::as_str) {
                return Some(value.to_owned());
            }
        }
        None
    }

    fn session_register(&mut self, wapp_id: &str) -> Result<String, String> {
        self.sessions.register(wapp_id)
    }

    fn session_invoke(&self, request: &Value) -> Result<Value, String> {
        self.sessions
            .invoke(&self.runtime, self.current_page.as_ref(), request)
    }

    fn session_end(&self, instance_id: &str) {
        self.sessions.end(&self.runtime, instance_id);
    }
}

struct NativeWappResourceExecutionHost {
    runtime: Arc<RuntimeConnectionUseCases>,
    profiles: Arc<HostProfiles>,
    backend: Arc<HostSessionBackend>,
    registry: Arc<DriverRegistry>,
    settings_document: Arc<Mutex<Value>>,
}

#[async_trait::async_trait]
impl ResourceExecutionHost for NativeWappResourceExecutionHost {
    async fn profile(&self, id: &str) -> Result<(ConnectionConfig, u64, bool), WorkflowError> {
        let config =
            self.backend
                .profile_config(id)
                .await
                .map_err(|_| WorkflowError::ConnectionFailed {
                    connection_id: id.to_owned(),
                    message: "Connection profile unavailable".into(),
                })?;
        Ok((config, self.profiles.revision_of(id), true))
    }

    async fn driver(
        &self,
        config: &ConnectionConfig,
    ) -> Result<Arc<dyn DatabaseDriver>, WorkflowError> {
        self.registry
            .get(&config.database_type)
            .await
            .ok_or_else(|| WorkflowError::Driver("Driver unavailable".into()))
    }

    async fn safe_mode(&self) -> bool {
        self.settings_document.lock().map_or(true, |settings| {
            settings
                .get("safeMode")
                .and_then(Value::as_bool)
                .unwrap_or(true)
        })
    }

    async fn prepare(
        &self,
        _connection_id: &str,
        _revision: u64,
        _command: &str,
        target: datazen::execution::target::ExecutionTarget,
    ) -> Result<PreparedExecution, WorkflowError> {
        let use_cases: Arc<dyn ConnectionUseCases> = self.runtime.clone();
        Ok(PreparedExecution {
            use_cases,
            artifacts: Arc::new(NativeRuntimeChunks {
                runtime: Arc::clone(&self.runtime),
            }),
            context: crate::host_request_context().clone(),
            target,
        })
    }
}

struct NativeRuntimeChunks {
    runtime: Arc<RuntimeConnectionUseCases>,
}

#[async_trait::async_trait]
impl ArtifactChunkReader for NativeRuntimeChunks {
    async fn read_chunk(
        &self,
        context: &RequestContext,
        artifact: &datazen::shared::id::ArtifactId,
        index: Counter,
    ) -> Result<datazen::execution::ResultChunk, ApiError> {
        self.runtime
            .read_artifact_chunk(context, artifact.clone(), index)
            .await
    }
}

fn native_permission(permission: &Permission) -> Option<WappPermission> {
    match permission {
        Permission::ContextConnections => Some(WappPermission::ContextConnections),
        Permission::CommandInvoke => Some(WappPermission::CommandInvoke),
        Permission::SessionStateful => Some(WappPermission::SessionStateful),
        Permission::StorageLocal => Some(WappPermission::StorageLocal),
        Permission::UiNotify => Some(WappPermission::UiNotify),
    }
}

fn native_theme_snapshot(dark: bool) -> ThemeSnapshot {
    let css = include_str!("../../../packages/frontend/src/styles/themes.css");
    let selector = if dark { ".dark {" } else { ":root {" };
    let style = css
        .split_once(selector)
        .and_then(|(_, content)| content.split_once('}').map(|(block, _)| block))
        .map(|block| {
            block
                .lines()
                .filter_map(|line| {
                    let (name, value) = line.trim().strip_prefix("--")?.split_once(':')?;
                    Some((
                        format!("--{name}"),
                        value.trim().trim_end_matches(';').to_owned(),
                    ))
                })
                .filter(|(name, _)| THEME_TOKENS.contains(&name.as_str()))
                .collect()
        })
        .unwrap_or_default();
    build_theme_snapshot(&ThemeSnapshotInput { dark, style })
}

fn valid_i18n_key(key: &str) -> bool {
    let mut chars = key.chars();
    chars
        .next()
        .is_some_and(|first| first.is_ascii_alphanumeric())
        && key.len() <= 128
        && chars.all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '.' | '_' | '-')
        })
}

fn valid_locale(locale: &str) -> bool {
    let mut parts = locale.split('-');
    let Some(language) = parts.next() else {
        return false;
    };
    (2..=3).contains(&language.len())
        && language
            .chars()
            .all(|character| character.is_ascii_alphabetic())
        && parts.next().is_none_or(|region| {
            (1..=8).contains(&region.len())
                && region
                    .chars()
                    .all(|character| character.is_ascii_alphanumeric())
        })
        && parts.next().is_none()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, time::Duration};

    fn install_wapp(root: &std::path::Path) -> Arc<WappManager> {
        let wapps_dir = root.join("wapps");
        let wapp_dir = wapps_dir.join("acme.test");
        fs::create_dir_all(&wapp_dir).expect("create isolated Wapp directory");
        fs::write(
            wapp_dir.join("manifest.json"),
            br#"{"id":"acme.test","name":"Test App","version":"1.0.0","apiVersion":2,"entry":"index.html","permissions":["context:connections","storage:local"],"contributes":{"pages":[{"id":"main","title":"Main"}],"themes":[]}}"#,
        )
        .expect("write isolated Wapp manifest");
        fs::write(
            wapp_dir.join("index.html"),
            b"<!doctype html><title>test</title>",
        )
        .expect("write isolated Wapp entry");
        fs::write(wapp_dir.join(".enabled"), b"1\n").expect("enable isolated Wapp");

        let manager = Arc::new(WappManager::new(wapps_dir));
        assert_eq!(manager.load_from_disk(), 1);
        manager
    }

    fn isolated_dependencies(root: &std::path::Path) -> NativeWappBridgeDependencies {
        let repository = Arc::new(crate::FileConnectionRepository::for_startup(
            &root.join("connections.json"),
        ));
        crate::LiveAdapter::with_data_dir(repository, root).wapp_bridge_dependencies()
    }

    fn page(reload_nonce: u32) -> WappPageIdentity {
        WappPageIdentity {
            tab_key: "acme.test:main".to_owned(),
            wapp_id: "acme.test".to_owned(),
            reload_nonce,
        }
    }

    fn envelope(kind: &str, req_id: Option<&str>, payload: Option<Value>) -> Value {
        let mut value = serde_json::json!({
            "ch": datazen_ui_api::BRIDGE_CHANNEL,
            "type": kind,
            "target": "host",
        });
        if let Some(req_id) = req_id {
            value["reqId"] = Value::String(req_id.to_owned());
        }
        if let Some(payload) = payload {
            value["payload"] = payload;
        }
        value
    }

    fn receive_post(runtime: &NativeWappBridgeRuntime, expected_type: &str) -> Value {
        loop {
            match runtime
                .output
                .recv_timeout(Duration::from_secs(2))
                .expect("bridge worker should answer within two seconds")
            {
                NativeWappBridgeOutput::PostMessage { message, .. }
                    if message["type"] == expected_type =>
                {
                    return message;
                }
                NativeWappBridgeOutput::PostMessage { .. }
                | NativeWappBridgeOutput::Notification { .. }
                | NativeWappBridgeOutput::SessionApprovalRequired { .. } => {}
            }
        }
    }

    #[test]
    fn worker_routes_storage_and_pushes_live_theme_updates() {
        let root = tempfile::tempdir().expect("isolated bridge data directory");
        let manager = install_wapp(root.path());
        let dependencies = isolated_dependencies(root.path());
        let runtime = NativeWappBridgeRuntime::start(manager, dependencies)
            .expect("start isolated bridge worker");
        let first_page = page(1);
        assert!(runtime.update_context(NativeWappBridgeContext {
            active_connection_id: None,
            locale: "en".to_owned(),
            dark: false,
        }));
        runtime.frame_loaded(first_page.clone());
        runtime.message(first_page.clone(), envelope("wapp.ready", None, None));
        let ready = receive_post(&runtime, "host.ready");
        assert_eq!(ready["payload"]["locale"], "en");
        assert_eq!(ready["payload"]["dark"], false);
        assert!(!ready["payload"]["tokens"]
            .as_object()
            .is_none_or(|tokens| tokens.is_empty()));

        runtime.message(
            first_page.clone(),
            envelope(
                "storage.set",
                Some("set-1"),
                Some(serde_json::json!({"key":"probe","value":{"count":7}})),
            ),
        );
        let stored = receive_post(&runtime, "storage.set.ok");
        assert_eq!(stored["reqId"], "set-1");
        assert_eq!(
            fs::read_to_string(root.path().join("wapps/acme.test/.storage.json"))
                .expect("read isolated Wapp storage"),
            "{\n  \"probe\": {\n    \"count\": 7\n  }\n}"
        );

        assert!(runtime.update_context(NativeWappBridgeContext {
            active_connection_id: None,
            locale: "en".to_owned(),
            dark: true,
        }));
        let theme = receive_post(&runtime, "theme.apply");
        assert_eq!(theme["payload"]["dark"], true);
    }

    #[test]
    fn worker_ignores_messages_from_a_previous_page_generation() {
        let root = tempfile::tempdir().expect("isolated bridge data directory");
        let manager = install_wapp(root.path());
        let dependencies = isolated_dependencies(root.path());
        let runtime = NativeWappBridgeRuntime::start(manager, dependencies)
            .expect("start isolated bridge worker");
        assert!(runtime.update_context(NativeWappBridgeContext {
            active_connection_id: None,
            locale: "en".to_owned(),
            dark: false,
        }));
        let old_page = page(1);
        let new_page = page(2);
        runtime.frame_loaded(old_page.clone());
        runtime.frame_loaded(new_page.clone());
        runtime.message(old_page, envelope("wapp.ready", None, None));
        runtime.message(new_page.clone(), envelope("wapp.ready", None, None));

        let ready = receive_post(&runtime, "host.ready");
        assert_eq!(ready["payload"]["apiVersion"], 2);
        assert!(runtime.take_outputs().is_empty());

        runtime.detach(new_page.clone());
        runtime.message(new_page, envelope("wapp.ready", None, None));
        std::thread::sleep(Duration::from_millis(25));
        assert!(runtime.take_outputs().is_empty());
    }
}

#[cfg(test)]
#[path = "wapp_bridge_runtime_session_tests.rs"]
mod session_integration_tests;
