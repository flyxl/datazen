use super::*;
use datazen_ui_api::{McpServerConfig, McpServerTransport, NativeMcpClientInventoryError};

fn config(id: &str) -> McpServerConfig {
    McpServerConfig {
        id: id.into(),
        name: "Isolated test server".into(),
        transport: McpServerTransport::Stdio,
        command: Some("/usr/bin/python3".into()),
        args: Some(vec!["-u".into()]),
        env: Some(Default::default()),
        enabled: false,
        enabled_for_ai: Some(true),
    }
}

#[test]
fn mcp_client_configs_save_atomically_and_read_back_after_reopen() {
    let root = tempfile::tempdir().unwrap();
    let path = settings_path(root.path());
    std::fs::write(&path, r#"{"unrelated":{"keep":true}}"#).unwrap();

    save_native_mcp_client_configs(root.path(), vec![config("fixture")]).unwrap();
    let reopened = FileSettingsRepository::open(&path)
        .strict_document()
        .unwrap();
    assert_eq!(reopened["unrelated"]["keep"], true);
    let saved = read_native_mcp_client_configs(root.path()).unwrap();
    assert_eq!(saved, vec![config("fixture")]);
}

#[test]
fn mcp_client_config_save_rejects_duplicate_ids_and_unapproved_commands() {
    let root = tempfile::tempdir().unwrap();
    assert_eq!(
        save_native_mcp_client_configs(
            root.path(),
            vec![config("duplicate"), config("duplicate")],
        ),
        Err(NativeMcpClientInventoryError::InvalidInventory)
    );
    let mut invalid = config("fixture");
    invalid.command = Some("/tmp/unapproved-mcp-client".into());
    assert_eq!(
        save_native_mcp_client_configs(root.path(), vec![invalid]),
        Err(NativeMcpClientInventoryError::InvalidInventory)
    );
    assert!(!settings_path(root.path()).exists());
}
