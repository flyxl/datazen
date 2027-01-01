use super::*;
use datazen_ui_api::{NativeMcpClientInventoryError as Error, NativeMcpRuntimeSupport};
use serde_json::json;

#[test]
fn reads_real_document_without_writes_or_exposing_transport_material() {
    let root = tempfile::tempdir().unwrap();
    let path = settings_path(root.path());
    let fixture = json!({"mcpClientServers": [
        {"id":"native-check","name":"检查","enabled":true,
         "transport":"stdio","command":"/never/expose","args":["never-expose-arg"],
         "env":{"SECRET":"never-expose-secret"},"url":"https://never.expose.invalid"},
        {"id":"other","name":"Other","enabled":false}
    ]});
    let bytes = serde_json::to_vec(&fixture).unwrap();
    std::fs::write(&path, &bytes).unwrap();
    let inventory = read_mcp_client_inventory(root.path()).unwrap();
    assert_eq!(inventory.runtime, NativeMcpRuntimeSupport::Unsupported);
    assert_eq!(inventory.saved[0].id, "native-check");
    assert_eq!(inventory.saved[0].display_name, "检查");
    assert_eq!(inventory.saved.len(), 2);
    let safe = format!("{inventory:?}");
    assert!(!safe.contains("expose") && !safe.contains("SECRET"));
    assert_eq!(std::fs::read(path).unwrap(), bytes);
}

#[test]
fn rejects_ambiguous_settings_without_rewriting_transport_fields() {
    let root = tempfile::tempdir().unwrap();
    let path = settings_path(root.path());
    for bytes in [
        br#"{"mcpClientServers":[],"mcpClientServers":[{"id":"x","name":"Name"}]}"#.as_slice(),
        br#"{"mcpClientServers":[{"id":"old","id":"x","name":"Name"}]}"#.as_slice(),
        br#"{"mcpClientServers":[{"id":"x","name":"Old","name":"Name"}]}"#.as_slice(),
        br#"{"mcpClientServers":[["x","Name"]]}"#.as_slice(),
    ] {
        std::fs::write(&path, bytes).unwrap();
        assert_eq!(
            read_mcp_client_inventory(root.path()),
            Err(Error::InvalidInventory)
        );
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
    }
}

#[test]
fn distinguishes_fresh_missing_key_unreadable_and_invalid_inventory() {
    let root = tempfile::tempdir().unwrap();
    let path = settings_path(root.path());
    assert!(read_mcp_client_inventory(root.path())
        .unwrap()
        .saved
        .is_empty());
    assert!(!path.exists());
    std::fs::write(&path, br#"{"other":1}"#).unwrap();
    assert!(read_mcp_client_inventory(root.path())
        .unwrap()
        .saved
        .is_empty());
    for bytes in [b"".as_slice(), b"invalid".as_slice()] {
        std::fs::write(&path, bytes).unwrap();
        assert_eq!(
            read_mcp_client_inventory(root.path()),
            Err(Error::UnreadableSettings)
        );
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
    }
    for bad in [
        json!([]),
        json!({"mcpClientServers": null}),
        json!({"mcpClientServers": [{"id":"a","name":"One"},{"id":"a","name":"Two"}]}),
        json!({"mcpClientServers": [{"id":" ","name":"One"}]}),
        json!({"mcpClientServers": [{"id":"one","name":"https://endpoint.invalid"}]}),
        json!({"mcpClientServers": [{"id":"one","name":"\u{0000}"}]}),
        json!({"mcpClientServers": [{"id":"one"}]}),
    ] {
        let bytes = serde_json::to_vec(&bad).unwrap();
        std::fs::write(&path, &bytes).unwrap();
        assert_eq!(
            read_mcp_client_inventory(root.path()),
            Err(Error::InvalidInventory)
        );
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
    }
}
