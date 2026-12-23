//! Host-owned persistence for the explicit AI plugin and workflow allowlists.

use datazen_ui_api::{
    native_ai_profiles::NativeAiToolBridgeSettings,
    types::wapp::{WappPermission, WappSummary},
};
use serde_json::Value;

use super::LiveAdapter;

const FAILURE: &str = "Could not update the AI tool selection.";

pub(super) fn read(adapter: &LiveAdapter) -> Result<NativeAiToolBridgeSettings, String> {
    let document = adapter
        .settings_document
        .lock()
        .map_err(|_| FAILURE.to_owned())?
        .clone();
    let plugins = read_plugins(adapter)?;
    Ok(settings(&document, plugins))
}

pub(super) fn set(
    adapter: &mut LiveAdapter,
    workflow_id: &str,
    enabled: bool,
) -> Result<NativeAiToolBridgeSettings, String> {
    let id = validate_id(workflow_id)?;
    let scope = crate::dashboards::host_scope();
    let visible = futures_executor::block_on(adapter.workflows.list_definitions(&scope));
    if !visible.iter().any(|workflow| workflow.id == id) {
        return Err(FAILURE.to_owned());
    }
    update_selection(adapter, "aiWorkflowToolIds", id, enabled)
}

pub(super) fn set_plugin(
    adapter: &mut LiveAdapter,
    plugin_id: &str,
    enabled: bool,
) -> Result<NativeAiToolBridgeSettings, String> {
    let id = validate_id(plugin_id)?;
    let plugins = read_plugins(adapter)?;
    let declared = plugins.iter().any(|wapp| {
        wapp.id == id
            && wapp.enabled
            && wapp.permissions.contains(&WappPermission::CommandInvoke)
            && wapp
                .ai_tools
                .as_ref()
                .is_some_and(|tools| !tools.is_empty())
    });
    if !declared {
        return Err(FAILURE.to_owned());
    }
    update_selection(adapter, "aiPluginToolIds", id, enabled)
}

fn update_selection(
    adapter: &mut LiveAdapter,
    key: &str,
    id: &str,
    enabled: bool,
) -> Result<NativeAiToolBridgeSettings, String> {
    let mut cache = adapter
        .settings_document
        .lock()
        .map_err(|_| FAILURE.to_owned())?;
    let repository = crate::settings::FileSettingsRepository::open(
        &crate::settings::settings_path(&adapter.data_dir),
    );
    let stored = repository
        .update_strict(|object| {
            let mut ids = selection_ids(&Value::Object(object.clone()), key);
            ids.retain(|existing| existing != id);
            if enabled {
                ids.push(id.to_owned());
            }
            object.insert(
                key.to_owned(),
                serde_json::to_value(ids).map_err(|_| FAILURE)?,
            );
            Ok(())
        })
        .map_err(|_| FAILURE.to_owned())?;
    let plugins = read_plugins(adapter)?;
    let next = settings(&stored, plugins);
    *cache = stored;
    Ok(next)
}

fn read_plugins(adapter: &LiveAdapter) -> Result<Vec<WappSummary>, String> {
    crate::wapp_listing::read_list(&adapter.data_dir).map_err(|_| FAILURE.to_owned())
}

fn validate_id(id: &str) -> Result<&str, String> {
    let id = id.trim();
    if id.is_empty() || id.len() > 128 || id.chars().any(char::is_control) {
        Err(FAILURE.to_owned())
    } else {
        Ok(id)
    }
}

fn settings(document: &Value, plugins: Vec<WappSummary>) -> NativeAiToolBridgeSettings {
    NativeAiToolBridgeSettings {
        plugin_ids: selection_ids(document, "aiPluginToolIds"),
        plugins,
        workflow_ids: selection_ids(document, "aiWorkflowToolIds"),
    }
}

fn selection_ids(document: &Value, key: &str) -> Vec<String> {
    let Some(rows) = document
        .as_object()
        .and_then(|object| object.get(key))
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };
    let mut ids = Vec::new();
    for id in rows.iter().filter_map(Value::as_str) {
        if !id.trim().is_empty() && !ids.iter().any(|seen| seen == id) {
            ids.push(id.to_owned());
        }
    }
    ids
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_unique_plugin_and_workflow_ids_without_inventing_rows() {
        let document = serde_json::json!({
            "aiPluginToolIds": ["acme.demo", "", "acme.demo", 7],
            "aiWorkflowToolIds": ["daily", "daily", "cleanup"]
        });
        let bridge_settings = settings(&document, Vec::new());
        assert_eq!(bridge_settings.plugin_ids, vec!["acme.demo"]);
        assert_eq!(bridge_settings.workflow_ids, vec!["daily", "cleanup"]);
        assert!(bridge_settings.plugins.is_empty());
        let empty = serde_json::json!({});
        assert!(settings(&empty, Vec::new()).plugin_ids.is_empty());
    }
}

#[cfg(test)]
#[path = "native_ai_workflow_tool_settings_tests.rs"]
mod persistence_tests;
