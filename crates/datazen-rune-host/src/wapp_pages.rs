//! Sandboxed Workspace App pages for the macOS Rune host.
//!
//! Each Rune workspace tab owns a separate child `WKWebView`. The WebView
//! contains only a trusted wrapper document; contributed content is loaded
//! into an iframe with `sandbox="allow-scripts"`, matching the React shell.

use crate::wapp_bridge_runtime::{
    NativeWappBridgeContext, NativeWappBridgeDependencies, NativeWappBridgeOutput,
    NativeWappBridgeRuntime, WappPageIdentity,
};
use datazen::workspace_apps::{
    manager::WappManager,
    protocol::{parse_datazen_uri, route_datazen_request, DatazenOutcome, RouteStatus, ASSET_CSP},
};
use datazen_ui::views::{
    wapp_page_host::{WappPageSurfaceEvent, WappPageSurfaceHost},
    wapp_page_shell::WorkspaceTabVm,
};
use rune::{raw_window_handle::RawWindowHandle, WindowHandle};
use serde_json::Value;
use std::{
    borrow::Cow,
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender},
        Arc,
    },
    time::{Duration, Instant},
};
use wry::{
    dpi::{LogicalPosition, LogicalSize},
    http::{header, HeaderValue, Request, Response, StatusCode},
    raw_window_handle::{HandleError, HasWindowHandle},
    Rect, WebView, WebViewBuilder,
};

#[derive(Clone)]
struct PageSurface {
    src: String,
    reload_nonce: u32,
    active: bool,
    webview: Rc<WebView>,
}

struct SurfaceState {
    pages: BTreeMap<String, PageSurface>,
    pending_focus: Option<PendingFocus>,
}

struct PendingFocus {
    tab_key: String,
    reload_nonce: u32,
    not_before: Instant,
}

/// Native child WebView host. Its window handle is Rune's owned handle, never
/// a retained AppKit pointer; Wry borrows a raw handle only while building a
/// child view on the Rune UI thread.
pub struct NativeWappPageHost {
    manager: Arc<WappManager>,
    window: Rc<RefCell<Option<WindowHandle>>>,
    state: Rc<RefCell<SurfaceState>>,
    event_tx: Sender<WappPageSurfaceEvent>,
    event_rx: RefCell<Receiver<WappPageSurfaceEvent>>,
    bridge_runtime: Option<NativeWappBridgeRuntime>,
    bridge_context: RefCell<Option<NativeWappBridgeContext>>,
}

impl NativeWappPageHost {
    pub fn new(wapps_dir: impl Into<std::path::PathBuf>) -> Self {
        let manager = Arc::new(WappManager::new(wapps_dir.into()));
        manager.load_from_disk();
        Self::from_manager(manager, None)
    }

    pub fn with_bridge(
        wapps_dir: impl Into<std::path::PathBuf>,
        dependencies: NativeWappBridgeDependencies,
    ) -> Result<Self, String> {
        let manager = Arc::new(WappManager::new(wapps_dir.into()));
        manager.load_from_disk();
        let bridge_runtime = NativeWappBridgeRuntime::start(Arc::clone(&manager), dependencies)?;
        Ok(Self::from_manager(manager, Some(bridge_runtime)))
    }

    fn from_manager(
        manager: Arc<WappManager>,
        bridge_runtime: Option<NativeWappBridgeRuntime>,
    ) -> Self {
        let (event_tx, event_rx) = mpsc::channel();
        Self {
            manager,
            window: Rc::new(RefCell::new(None)),
            state: Rc::new(RefCell::new(SurfaceState {
                pages: BTreeMap::new(),
                pending_focus: None,
            })),
            event_tx,
            event_rx: RefCell::new(event_rx),
            bridge_runtime,
            bridge_context: RefCell::new(None),
        }
    }

    /// Bind child views to the live main window. Dropping children before the
    /// parent closes keeps WKWebView teardown on the AppKit thread.
    pub fn attach_window(&self, window: WindowHandle) {
        *self.window.borrow_mut() = Some(window);
    }

    pub fn release_window(&self) {
        if let Some(bridge) = &self.bridge_runtime {
            for (tab_key, page) in &self.state.borrow().pages {
                if let Some((wapp_id, _, _)) = parse_datazen_uri(&page.src).ok() {
                    bridge.detach(WappPageIdentity {
                        tab_key: tab_key.clone(),
                        wapp_id,
                        reload_nonce: page.reload_nonce,
                    });
                }
            }
        }
        let mut state = self.state.borrow_mut();
        state.pages.clear();
        state.pending_focus = None;
        *self.window.borrow_mut() = None;
    }

    fn ensure_page(
        &self,
        tab: &WorkspaceTabVm,
        src: &str,
        active: bool,
        reload_nonce: u32,
    ) -> bool {
        let needs_build = self
            .state
            .borrow()
            .pages
            .get(&tab.key)
            .is_none_or(|page| page.src != src || page.reload_nonce != reload_nonce);
        if !needs_build {
            let state = self.state.borrow();
            if let Some(page) = state.pages.get(&tab.key) {
                if page.active != active {
                    if let Err(error) = page.webview.set_visible(active) {
                        tracing::warn!(error = %error, "could not update workspace app page visibility");
                    }
                    if active {
                        if let Err(error) = page.webview.focus() {
                            tracing::warn!(error = %error, "could not restore workspace app page focus");
                        }
                    }
                    drop(state);
                    if let Some(page) = self.state.borrow_mut().pages.get_mut(&tab.key) {
                        page.active = active;
                    }
                }
            }
            return true;
        }

        let Some(window) = self.window.borrow().clone() else {
            return false;
        };
        let Some((wapp_id, entry_path, _query)) = parse_datazen_uri(src).ok() else {
            tracing::warn!(tab = %tab.key, "workspace app page URL did not match the asset scheme");
            return false;
        };
        let manager = Arc::clone(&self.manager);
        let event_tx = self.event_tx.clone();
        let tab_key = tab.key.clone();
        let failed_entry = Arc::new(AtomicBool::new(false));
        let protocol_failed_entry = Arc::clone(&failed_entry);
        let protocol_tx = event_tx.clone();
        let protocol_tab_key = tab_key.clone();
        let protocol_entry = entry_path.clone();
        let protocol_wapp_id = wapp_id.clone();
        let ipc_tx = event_tx;
        let ipc_wapp_id = wapp_id.clone();
        let shell = shell_html(src, &tab.title);
        let builder = WebViewBuilder::new()
            .with_visible(active)
            .with_bounds(surface_bounds([0.0, 0.0, 1.0, 1.0]))
            .with_custom_protocol("datazen".to_owned(), move |_id, request| {
                route_request(
                    &manager,
                    request,
                    &protocol_tx,
                    &protocol_tab_key,
                    reload_nonce,
                    &protocol_wapp_id,
                    &protocol_entry,
                    &protocol_failed_entry,
                )
            })
            .with_ipc_handler(move |request| {
                let message = request.body().as_str();
                if message == "loaded" {
                    tracing::debug!(target: "datazen_native_host", "Native Workspace App document loaded");
                    if !failed_entry.load(Ordering::Acquire) {
                        let _ = ipc_tx.send(WappPageSurfaceEvent::Loaded {
                            tab_key: tab_key.clone(),
                            wapp_id: ipc_wapp_id.clone(),
                            reload_nonce,
                        });
                    }
                } else if message == "failed" {
                    tracing::debug!(target: "datazen_native_host", "Native Workspace App document load failed");
                    let _ = ipc_tx.send(WappPageSurfaceEvent::Failed {
                        tab_key: tab_key.clone(),
                        reload_nonce,
                    });
                } else if let Ok(envelope) = serde_json::from_str::<Value>(message) {
                    if envelope.get("type").and_then(Value::as_str) == Some("bridge") {
                        if let Some(message) = envelope.get("data") {
                            tracing::debug!(target: "datazen_native_host", "Native Workspace App bridge envelope received");
                            let _ = ipc_tx.send(WappPageSurfaceEvent::BridgeMessage {
                                tab_key: tab_key.clone(),
                                wapp_id: ipc_wapp_id.clone(),
                                reload_nonce,
                                message: message.clone(),
                            });
                        }
                    }
                }
            })
            .with_html(shell);

        let built = window.with_raw_handle(|handle| {
            let parent = BorrowedWindowHandle(handle.as_raw());
            builder.build_as_child(&parent)
        });
        let webview = match built {
            Ok(Ok(webview)) => Rc::new(webview),
            Ok(Err(error)) => {
                tracing::warn!(tab = %tab.key, error = %error, "could not create workspace app WebView");
                let _ = self.event_tx.send(WappPageSurfaceEvent::Failed {
                    tab_key: tab.key.clone(),
                    reload_nonce,
                });
                return false;
            }
            Err(error) => {
                tracing::warn!(tab = %tab.key, error = %error, "workspace app parent window is unavailable");
                return false;
            }
        };

        let previous = self.state.borrow_mut().pages.insert(
            tab.key.clone(),
            PageSurface {
                src: src.to_owned(),
                reload_nonce,
                active,
                webview,
            },
        );
        if let (Some(bridge), Some(previous)) = (&self.bridge_runtime, previous) {
            if let Some((wapp_id, _, _)) = parse_datazen_uri(&previous.src).ok() {
                bridge.detach(WappPageIdentity {
                    tab_key: tab.key.clone(),
                    wapp_id,
                    reload_nonce: previous.reload_nonce,
                });
            }
        }
        true
    }
}

impl WappPageSurfaceHost for NativeWappPageHost {
    fn attach_window(&self, window: WindowHandle) {
        NativeWappPageHost::attach_window(self, window);
    }

    fn release_window(&self) {
        NativeWappPageHost::release_window(self);
    }

    fn resolve_entry(&self, wapp_id: &str) -> Option<(String, String)> {
        // Wapp install, enable and remove operations use the same on-disk
        // registry but may have completed since this host was constructed.
        self.manager.load_from_disk();
        let loaded = self.manager.get(wapp_id)?;
        if !loaded.enabled || loaded.manifest.contributes.pages.is_empty() {
            return None;
        }
        Some((loaded.manifest.version, loaded.manifest.entry?))
    }

    fn reconcile(&self, tabs: &[WorkspaceTabVm], active_key: Option<&str>) {
        let retained = tabs
            .iter()
            .map(|tab| tab.key.as_str())
            .collect::<BTreeSet<_>>();
        if let Some(bridge) = &self.bridge_runtime {
            for (key, page) in &self.state.borrow().pages {
                if !retained.contains(key.as_str()) {
                    if let Some((wapp_id, _, _)) = parse_datazen_uri(&page.src).ok() {
                        bridge.detach(WappPageIdentity {
                            tab_key: key.clone(),
                            wapp_id,
                            reload_nonce: page.reload_nonce,
                        });
                    }
                }
            }
        }
        let mut state = self.state.borrow_mut();
        state.pages.retain(|key, page| {
            let visible = active_key == Some(key.as_str()) && retained.contains(key.as_str());
            if page.active != visible {
                if let Err(error) = page.webview.set_visible(visible) {
                    tracing::warn!(tab = %key, error = %error, "could not update workspace app page visibility");
                }
                if visible {
                    if let Err(error) = page.webview.focus() {
                        tracing::warn!(tab = %key, error = %error, "could not restore workspace app page focus");
                    }
                }
                page.active = visible;
            }
            retained.contains(key.as_str())
        });
    }

    fn surface(
        &self,
        tab: &WorkspaceTabVm,
        src: &str,
        active: bool,
        reload_nonce: u32,
    ) -> Option<rune::El> {
        if !self.ensure_page(tab, src, active, reload_nonce) {
            return None;
        }
        let host_state = Rc::clone(&self.state);
        let tab_key = tab.key.clone();
        Some(
            rune::el()
                .key(format!("wapp-native-surface-{}", tab.key))
                .w_full()
                .h_full()
                .on_layout_any(move |bounds, _tx| {
                    let state = host_state.borrow();
                    let Some(page) = state.pages.get(&tab_key) else {
                        return;
                    };
                    if let Err(error) = page.webview.set_bounds(surface_bounds(bounds)) {
                        tracing::warn!(tab = %tab_key, error = %error, "could not resize workspace app WebView");
                    }
                }),
        )
    }

    fn focus_modal_parent(&self, tab_key: &str, reload_nonce: u32) {
        let state = self.state.borrow();
        let Some(page) = state.pages.get(tab_key) else {
            return;
        };
        if page.reload_nonce != reload_nonce {
            return;
        }
        if let Err(error) = page.webview.focus_parent() {
            tracing::warn!(tab = %tab_key, error = %error, "could not focus the workspace app parent for a modal");
        }
    }

    fn take_events(&self) -> Vec<WappPageSurfaceEvent> {
        let mut events = self.event_rx.borrow().try_iter().collect::<Vec<_>>();
        if let Some(bridge) = &self.bridge_runtime {
            for event in &events {
                match event {
                    WappPageSurfaceEvent::Loaded {
                        tab_key,
                        wapp_id,
                        reload_nonce,
                    } => bridge.frame_loaded(WappPageIdentity {
                        tab_key: tab_key.clone(),
                        wapp_id: wapp_id.clone(),
                        reload_nonce: *reload_nonce,
                    }),
                    WappPageSurfaceEvent::BridgeMessage {
                        tab_key,
                        wapp_id,
                        reload_nonce,
                        message,
                    } => bridge.message(
                        WappPageIdentity {
                            tab_key: tab_key.clone(),
                            wapp_id: wapp_id.clone(),
                            reload_nonce: *reload_nonce,
                        },
                        message.clone(),
                    ),
                    WappPageSurfaceEvent::Failed {
                        tab_key,
                        reload_nonce,
                    } => self.detach_page(bridge, tab_key, *reload_nonce),
                    _ => {}
                }
            }
            events.extend(
                bridge
                    .take_outputs()
                    .into_iter()
                    .map(|output| match output {
                        NativeWappBridgeOutput::PostMessage { page, message } => {
                            WappPageSurfaceEvent::BridgeResponse {
                                tab_key: page.tab_key,
                                reload_nonce: page.reload_nonce,
                                message,
                            }
                        }
                        NativeWappBridgeOutput::Notification { title, body } => {
                            WappPageSurfaceEvent::BridgeNotification { title, body }
                        }
                        NativeWappBridgeOutput::SessionApprovalRequired {
                            request_id,
                            page,
                            connection_id,
                            database,
                            schema,
                        } => WappPageSurfaceEvent::SessionApprovalRequired {
                            request_id,
                            tab_key: page.tab_key,
                            wapp_id: page.wapp_id,
                            reload_nonce: page.reload_nonce,
                            connection_id,
                            database,
                            schema,
                        },
                    }),
            );
        }
        events
    }

    fn respond_session_approval(
        &self,
        request_id: &str,
        tab_key: &str,
        wapp_id: &str,
        reload_nonce: u32,
        approved: bool,
    ) -> bool {
        let responded = self.bridge_runtime.as_ref().is_some_and(|bridge| {
            bridge.respond_session_approval(request_id, tab_key, wapp_id, reload_nonce, approved)
        });
        if responded {
            self.state.borrow_mut().pending_focus = Some(PendingFocus {
                tab_key: tab_key.to_owned(),
                reload_nonce,
                not_before: Instant::now() + Duration::from_millis(120),
            });
        }
        responded
    }

    fn restore_pending_page_focus(&self) -> bool {
        let pending = {
            let mut state = self.state.borrow_mut();
            match state.pending_focus.as_ref() {
                Some(pending) if Instant::now() < pending.not_before => return true,
                Some(_) => state.pending_focus.take(),
                None => None,
            }
        };
        let Some(pending) = pending else {
            return false;
        };
        let state = self.state.borrow();
        let Some(page) = state.pages.get(&pending.tab_key) else {
            return false;
        };
        if page.reload_nonce != pending.reload_nonce || !page.active {
            return false;
        }
        if let Err(error) = page.webview.set_visible(true) {
            tracing::warn!(tab = %pending.tab_key, error = %error, "could not show workspace app page after approval");
        }
        if let Err(error) = page.webview.focus() {
            tracing::warn!(tab = %pending.tab_key, error = %error, "could not restore workspace app focus after approval");
        }
        false
    }

    fn post_message(&self, tab_key: &str, reload_nonce: u32, message: &Value) {
        let webview =
            self.state.borrow().pages.get(tab_key).and_then(|page| {
                (page.reload_nonce == reload_nonce).then(|| Rc::clone(&page.webview))
            });
        let Some(webview) = webview else {
            return;
        };
        let Some(script) = post_message_script(message) else {
            return;
        };
        tracing::debug!(target: "datazen_native_host", "Native Workspace App bridge response posted");
        if let Err(error) = webview.evaluate_script(&script) {
            tracing::warn!(tab = %tab_key, error = %error, "could not post a message to workspace app page");
        }
    }

    fn update_bridge_context(
        &self,
        active_connection_id: Option<String>,
        locale: String,
        dark: bool,
    ) {
        let next = NativeWappBridgeContext {
            active_connection_id,
            locale,
            dark,
        };
        let mut current = self.bridge_context.borrow_mut();
        if current.as_ref() == Some(&next) {
            return;
        }
        if self
            .bridge_runtime
            .as_ref()
            .is_some_and(|bridge| bridge.update_context(next.clone()))
        {
            *current = Some(next);
        }
    }
}

impl NativeWappPageHost {
    fn detach_page(&self, bridge: &NativeWappBridgeRuntime, tab_key: &str, reload_nonce: u32) {
        let page = self.state.borrow().pages.get(tab_key).cloned();
        let Some(page) = page.filter(|page| page.reload_nonce == reload_nonce) else {
            return;
        };
        let Some((wapp_id, _, _)) = parse_datazen_uri(&page.src).ok() else {
            return;
        };
        bridge.detach(WappPageIdentity {
            tab_key: tab_key.to_owned(),
            wapp_id,
            reload_nonce,
        });
    }
}

/// This wrapper exists only for one synchronous `build_as_child` call made
/// inside `WindowHandle::with_raw_handle`. Rune guarantees that handle is live
/// for the callback; no raw pointer or borrowed wrapper is retained by this
/// module after Wry creates the child view.
struct BorrowedWindowHandle(RawWindowHandle);

impl HasWindowHandle for BorrowedWindowHandle {
    fn window_handle(&self) -> Result<wry::raw_window_handle::WindowHandle<'_>, HandleError> {
        // SAFETY: `BorrowedWindowHandle` is constructed and consumed only
        // within Rune's live-window callback. Its raw NSWindow stays valid for
        // the complete synchronous Wry build call, and this borrow cannot
        // outlive `self`.
        Ok(unsafe { wry::raw_window_handle::WindowHandle::borrow_raw(self.0) })
    }
}

fn route_request(
    manager: &WappManager,
    request: Request<Vec<u8>>,
    events: &Sender<WappPageSurfaceEvent>,
    tab_key: &str,
    reload_nonce: u32,
    expected_wapp_id: &str,
    expected_entry: &str,
    failed_entry: &AtomicBool,
) -> Response<Cow<'static, [u8]>> {
    let parsed = parse_datazen_uri(&request.uri().to_string());
    let Ok((wapp_id, path, query)) = parsed else {
        return asset_response(
            StatusCode::NOT_FOUND,
            "text/plain; charset=utf-8",
            Vec::new(),
        );
    };
    match route_datazen_request(manager, &wapp_id, &path, &query) {
        Ok(DatazenOutcome::Asset {
            content_type,
            bytes,
        }) => asset_response(StatusCode::OK, content_type, bytes),
        Ok(DatazenOutcome::OpenPage {
            wapp_id, page_id, ..
        }) => {
            let _ = events.send(WappPageSurfaceEvent::OpenPage { wapp_id, page_id });
            asset_response(StatusCode::OK, "text/plain; charset=utf-8", Vec::new())
        }
        Err(status) => {
            if wapp_id == expected_wapp_id && path == expected_entry {
                failed_entry.store(true, Ordering::Release);
                let _ = events.send(WappPageSurfaceEvent::Failed {
                    tab_key: tab_key.to_owned(),
                    reload_nonce,
                });
            }
            let status = match status {
                RouteStatus::NotFound => StatusCode::NOT_FOUND,
                RouteStatus::Forbidden => StatusCode::FORBIDDEN,
            };
            asset_response(status, "text/plain; charset=utf-8", Vec::new())
        }
    }
}

fn asset_response(
    status: StatusCode,
    content_type: &'static str,
    bytes: Vec<u8>,
) -> Response<Cow<'static, [u8]>> {
    let mut response = Response::new(Cow::Owned(bytes));
    *response.status_mut() = status;
    response
        .headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
    response.headers_mut().insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(ASSET_CSP),
    );
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

fn surface_bounds(bounds: [f32; 4]) -> Rect {
    let [x, y, width, height] = bounds;
    Rect {
        position: LogicalPosition::new(x.max(0.0) as f64, y.max(0.0) as f64).into(),
        size: LogicalSize::new(width.max(1.0) as f64, height.max(1.0) as f64).into(),
    }
}

fn shell_html(src: &str, title: &str) -> String {
    format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; frame-src datazen:\"><meta name=\"referrer\" content=\"no-referrer\"><style>html,body,iframe{{width:100%;height:100%;margin:0;border:0;overflow:hidden;background:transparent}}iframe{{display:block}}</style></head><body><iframe id=\"wapp\" title=\"{}\" sandbox=\"allow-scripts\" referrerpolicy=\"no-referrer\" src=\"{}\"></iframe><script>const frame=document.getElementById('wapp');frame.addEventListener('load',()=>window.ipc.postMessage('loaded'));frame.addEventListener('error',()=>window.ipc.postMessage('failed'));window.addEventListener('message',event=>{{if(event.source!==frame.contentWindow)return;const data=event.data;if(!data||typeof data!=='object'||!['datazen-wapp','datazen-extension'].includes(data.ch)||data.target!=='host'||typeof data.type!=='string')return;window.ipc.postMessage(JSON.stringify({{type:'bridge',data}}));}});</script></body></html>",
        escape_html_attribute(title),
        escape_html_attribute(src)
    )
}

fn post_message_script(message: &Value) -> Option<String> {
    let serialized = serde_json::to_string(message).ok()?;
    let javascript_string = serde_json::to_string(&serialized).ok()?;
    Some(format!(
        "(()=>{{const frame=document.getElementById('wapp');if(frame&&frame.contentWindow)frame.contentWindow.postMessage(JSON.parse({javascript_string}),'*');}})();"
    ))
}

fn escape_html_attribute(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#39;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            _ => escaped.push(character),
        }
    }
    escaped
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn installed_manager() -> (tempfile::TempDir, WappManager) {
        let root = tempfile::tempdir().expect("temporary Wapp registry");
        let wapp_dir = root.path().join("acme.audit");
        fs::create_dir_all(&wapp_dir).expect("Wapp package directory");
        fs::write(
            wapp_dir.join("manifest.json"),
            br#"{"id":"acme.audit","name":"Audit","version":"1.0.0","apiVersion":2,"entry":"index.html","permissions":[],"contributes":{"pages":[{"id":"overview","title":"Overview"}],"themes":[]}}"#,
        )
        .expect("Wapp manifest");
        fs::write(wapp_dir.join("index.html"), b"<html>ready</html>").expect("Wapp entry");
        fs::write(wapp_dir.join(".enabled"), b"1\n").expect("enabled marker");
        let manager = WappManager::new(root.path().to_owned());
        assert_eq!(manager.load_from_disk(), 1);
        (root, manager)
    }

    fn request(uri: &str) -> Request<Vec<u8>> {
        Request::builder()
            .uri(uri)
            .body(Vec::new())
            .expect("valid fixture request")
    }

    #[test]
    fn wrapper_keeps_the_contributed_page_in_a_scripts_only_iframe() {
        let html = shell_html("datazen://acme.audit/index.html?v=1.0.0", "Audit \"page\"");
        assert!(html.contains("sandbox=\"allow-scripts\""));
        assert!(html.contains("referrerpolicy=\"no-referrer\""));
        assert!(html.contains("title=\"Audit &quot;page&quot;\""));
        assert!(html.contains("src=\"datazen://acme.audit/index.html?v=1.0.0\""));
        assert!(!html.contains("allow-same-origin"));
        assert!(html.contains("event.source!==frame.contentWindow"));
        assert!(html.contains("type:'bridge'"));
    }

    #[test]
    fn wrapper_escapes_markup_in_attribute_values() {
        let html = shell_html("datazen://acme.audit/index.html", "<script>&'");
        assert!(html.contains("title=\"&lt;script&gt;&amp;&#39;\""));
        assert!(!html.contains("title=\"<script>"));
    }

    #[test]
    fn bridge_post_script_preserves_json_without_executing_page_text() {
        let message = serde_json::json!({
            "ch": "datazen-wapp",
            "type": "context.getConnections.ok",
            "target": "host",
            "payload": { "name": "x');globalThis.pwned=true;//" }
        });
        let script = post_message_script(&message).expect("serializable JSON bridge message");
        let serialized = serde_json::to_string(&message).expect("JSON message");
        let javascript_string = serde_json::to_string(&serialized).expect("escaped JS string");
        assert!(script.starts_with("(()=>{"));
        assert!(script.contains(&format!("JSON.parse({javascript_string})")));
        assert!(script.ends_with("})();"));
    }

    #[test]
    fn protocol_serves_validated_assets_and_routes_page_links() {
        let (_root, manager) = installed_manager();
        let (events, received) = mpsc::channel();
        let failed_entry = AtomicBool::new(false);
        let response = route_request(
            &manager,
            request("datazen://acme.audit/index.html?v=1.0.0"),
            &events,
            "acme.audit:overview",
            0,
            "acme.audit",
            "index.html",
            &failed_entry,
        );
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.body().as_ref(), b"<html>ready</html>");
        assert_eq!(
            response
                .headers()
                .get(header::CONTENT_SECURITY_POLICY)
                .and_then(|value| value.to_str().ok()),
            Some(ASSET_CSP)
        );
        assert!(received.try_recv().is_err());

        let response = route_request(
            &manager,
            request("datazen://acme.audit/open?page=overview"),
            &events,
            "acme.audit:overview",
            0,
            "acme.audit",
            "index.html",
            &failed_entry,
        );
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            received.try_recv().expect("page navigation event"),
            WappPageSurfaceEvent::OpenPage {
                wapp_id: "acme.audit".into(),
                page_id: "overview".into(),
            }
        );
    }

    #[test]
    fn missing_page_entry_reports_failure_to_its_shell() {
        let (root, manager) = installed_manager();
        fs::remove_file(root.path().join("acme.audit/index.html")).expect("remove entry");
        let (events, received) = mpsc::channel();
        let failed_entry = AtomicBool::new(false);
        let response = route_request(
            &manager,
            request("datazen://acme.audit/index.html?v=1.0.0"),
            &events,
            "acme.audit:overview",
            2,
            "acme.audit",
            "index.html",
            &failed_entry,
        );
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert!(failed_entry.load(Ordering::Acquire));
        assert_eq!(
            received.try_recv().expect("failed entry event"),
            WappPageSurfaceEvent::Failed {
                tab_key: "acme.audit:overview".into(),
                reload_nonce: 2,
            }
        );
    }

    #[test]
    fn native_host_resolves_only_an_enabled_manifest_page_entry() {
        let root = tempfile::tempdir().expect("temporary Wapp registry");
        let wapp_dir = root.path().join("acme.audit");
        fs::create_dir_all(&wapp_dir).expect("Wapp package directory");
        fs::write(
            wapp_dir.join("manifest.json"),
            br#"{"id":"acme.audit","name":"Audit","version":"1.0.0","apiVersion":2,"entry":"./index.html","permissions":[],"contributes":{"pages":[{"id":"overview","title":"Overview"}],"themes":[]}}"#,
        )
        .expect("Wapp manifest");
        fs::write(wapp_dir.join("index.html"), b"<html>ready</html>").expect("Wapp entry");
        fs::write(wapp_dir.join(".enabled"), b"1\n").expect("enabled marker");

        let host = NativeWappPageHost::new(root.path().to_owned());
        assert_eq!(
            host.resolve_entry("acme.audit"),
            Some(("1.0.0".into(), "./index.html".into()))
        );
        assert_eq!(host.resolve_entry("acme.missing"), None);

        fs::remove_file(wapp_dir.join(".enabled")).expect("disable Wapp");
        assert_eq!(host.resolve_entry("acme.audit"), None);
    }
}
