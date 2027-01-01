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
