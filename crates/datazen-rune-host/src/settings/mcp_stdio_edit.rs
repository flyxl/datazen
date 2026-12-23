use super::{settings_path, FileSettingsRepository};
use crate::store::{open_delete_store_file, tunnel_dependencies::read_unique_inspection_json};
use datazen::mcp::domain::client_config::{is_valid_mcp_server_id, validate_mcp_spawn_command};
use datazen_ui_api::{
    McpServerConfig, McpServerTransport, NativeMcpClientInventoryError as Error,
    NativeMcpStdioEdit as Edit, NativeMcpStdioReview as Review,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{collections::HashSet, fs, io::ErrorKind, path::Path};

fn valid_name(name: &str) -> bool {
    !name.trim().is_empty()
        && name.len() <= 512
        && !name.contains("://")
        && !name.chars().any(char::is_control)
}

fn document(path: &Path) -> Result<Value, Error> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(json!({})),
        Err(_) => return Err(Error::UnreadableSettings),
        Ok(_) => (),
    }
    let file = open_delete_store_file(path)
        .map_err(|_| Error::UnreadableSettings)?
        .ok_or(Error::UnreadableSettings)?;
    let value = read_unique_inspection_json(file).ok_or(Error::InvalidInventory)?;
    if !value.is_object() {
        return Err(Error::InvalidInventory);
    }
    if let Some(rows) = value.get("mcpClientServers") {
        let rows = rows.as_array().ok_or(Error::InvalidInventory)?;
        if rows.len() > 1024 {
            return Err(Error::InvalidInventory);
        }
        let mut ids = HashSet::new();
        for row in rows {
            let id = row["id"].as_str().ok_or(Error::InvalidInventory)?;
            if !is_valid_mcp_server_id(id)
                || id.len() > 128
                || !ids.insert(id)
                || !row["name"].as_str().is_some_and(valid_name)
            {
                return Err(Error::InvalidInventory);
            }
        }
    }
    Ok(value)
}

fn reviewed(row: &Value) -> Result<Review, Error> {
    if row["transport"] != "stdio"
        || !row["command"]
            .as_str()
            .is_some_and(|cmd| !cmd.trim().is_empty())
    {
        return Err(Error::InvalidInventory);
    }
    let digest = Sha256::digest(serde_json::to_vec(row).map_err(|_| Error::InvalidInventory)?);
    Ok(Review {
        id: row["id"].as_str().ok_or(Error::InvalidInventory)?.into(),
        name: row["name"].as_str().ok_or(Error::InvalidInventory)?.into(),
        revision: digest.into(),
    })
}

pub(crate) fn review(root: &Path, id: &str) -> Result<Review, Error> {
    let doc = document(&settings_path(root))?;
    let row = doc["mcpClientServers"]
        .as_array()
        .and_then(|rows| rows.iter().find(|r| r["id"] == id))
        .ok_or(Error::InvalidInventory)?;
    reviewed(row)
}

pub(crate) fn apply(root: &Path, edit: Edit) -> Result<(), Error> {
    let _writer = FileSettingsRepository::lock_writes().map_err(|_| Error::UnreadableSettings)?;
    fs::create_dir_all(root).map_err(|_| Error::UnreadableSettings)?;
    let profile = fs::File::open(root).map_err(|_| Error::UnreadableSettings)?;
    profile.try_lock().map_err(|_| Error::UnreadableSettings)?;
    let path = settings_path(root);
    match fs::symlink_metadata(&path) {
        Ok(meta) if !meta.is_file() || meta.permissions().readonly() => {
            return Err(Error::UnreadableSettings);
        }
        Err(error) if error.kind() != ErrorKind::NotFound => return Err(Error::UnreadableSettings),
        _ => (),
    }
    let original = document(&path)?;
    let mut next = original.clone();
    let rows = next
        .as_object_mut()
        .ok_or(Error::InvalidInventory)?
        .entry("mcpClientServers")
        .or_insert_with(|| json!([]))
        .as_array_mut()
        .ok_or(Error::InvalidInventory)?;
    match edit {
        Edit::Create { id, name, command } => {
            if !is_valid_mcp_server_id(&id)
                || id.len() > 128
                || !valid_name(&name)
                || rows.len() >= 1024
                || rows.iter().any(|row| row["id"] == id)
                || command.is_empty()
                || command.len() > 4096
                || command.chars().any(char::is_control)
                || validate_mcp_spawn_command(&command).is_err()
            {
                return Err(Error::InvalidInventory);
            }
            let config = McpServerConfig {
                id,
                name,
                transport: McpServerTransport::Stdio,
                command: Some(command),
                args: Some(vec![]),
                env: Some(Default::default()),
                enabled: false,
                enabled_for_ai: Some(false),
            };
            rows.push(serde_json::to_value(config).map_err(|_| Error::InvalidInventory)?);
        }
        Edit::Rename {
            reviewed: expected,
            name,
        } => {
            if !valid_name(&name) {
                return Err(Error::InvalidInventory);
            }
            let row = rows
                .iter_mut()
                .find(|row| row["id"] == expected.id)
                .ok_or(Error::InvalidInventory)?;
            if reviewed(row)?.revision != expected.revision {
                return Err(Error::InvalidInventory);
            }
            if row["name"] == name {
                return Ok(());
            }
            row["name"] = name.into();
        }
    }
    let mut temp = tempfile::NamedTempFile::new_in(root).map_err(|_| Error::UnreadableSettings)?;
    serde_json::to_writer_pretty(temp.as_file_mut(), &next)
        .map_err(|_| Error::UnreadableSettings)?;
    temp.as_file()
        .sync_all()
        .map_err(|_| Error::UnreadableSettings)?;
    if document(&path)? != original {
        return Err(Error::InvalidInventory);
    }
    temp.persist(path).map_err(|_| Error::UnreadableSettings)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stdio_edit_preserves_private_fields_and_rejects_changed_or_unsupported_rows() {
        let root = tempfile::tempdir().unwrap();
        let path = settings_path(root.path());
        let original = json!({"other":{"keep":true},"mcpClientServers":[
            {"id":"fixture","name":"First","command":"/nonexistent-fixture/node","transport":"stdio",
             "env":{"FIXTURE":"synthetic-only"},"args":["fixture"],"enabled":false,"future":{"keep":1}},
            {"id":"else","name":"Second","transport":"other"}]});
        fs::write(&path, serde_json::to_vec(&original).unwrap()).unwrap();
        assert!(review(root.path(), "else").is_err());
        let expected = review(root.path(), "fixture").unwrap();
        apply(
            root.path(),
            Edit::Rename {
                reviewed: expected.clone(),
                name: "Renamed".into(),
            },
        )
        .unwrap();
        let mut wanted = original;
        wanted["mcpClientServers"][0]["name"] = "Renamed".into();
        assert_eq!(document(&path).unwrap(), wanted);
        let before = fs::read(&path).unwrap();
        assert!(apply(
            root.path(),
            Edit::Rename {
                reviewed: expected,
                name: "Stale".into()
            }
        )
        .is_err());
        assert!(apply(
            root.path(),
            Edit::Create {
                id: "fixture".into(),
                name: "Conflict".into(),
                command: "/nonexistent-fixture/node".into()
            }
        )
        .is_err());
        assert_eq!(fs::read(&path).unwrap(), before);
        let ambiguous = br#"{"mcpClientServers":[],"mcpClientServers":[]}"#;
        fs::write(&path, ambiguous).unwrap();
        assert!(apply(
            root.path(),
            Edit::Create {
                id: "new".into(),
                name: "New".into(),
                command: "/nonexistent-fixture/node".into()
            }
        )
        .is_err());
        assert_eq!(fs::read(path).unwrap(), ambiguous);
    }
}
