//! Native host wiring for the shared AI workflow-tool settings section.

use datazen_ui_api::{native_ai_profiles::NativeAiToolBridgeSettings, types::wapp::WappSummary};

use super::super::ai_tool_bridge_section::{
    AiToolBridgeSection, AiToolBridgeSectionState, BridgeAiToolVm, BridgeWappVm, BridgeWorkflowVm,
};
use crate::AppState;

#[derive(Default)]
pub(super) struct Panel {
    section: AiToolBridgeSectionState,
    settings: NativeAiToolBridgeSettings,
    wapps: Vec<BridgeWappVm>,
}

fn bridge_wapps(plugins: &[WappSummary]) -> Vec<BridgeWappVm> {
    plugins
        .iter()
        .map(|wapp| BridgeWappVm {
            id: wapp.id.clone(),
            name: wapp.name.clone(),
            enabled: wapp.enabled,
            ai_tools: wapp
                .ai_tools
                .as_deref()
                .unwrap_or_default()
                .iter()
                .map(|tool| BridgeAiToolVm {
                    name: tool.name.clone(),
                    read_only: tool.read_only,
                })
                .collect(),
        })
        .collect()
}

pub(super) fn refresh(state: &mut AppState) -> bool {
    if !state.desktop.supports_native_ai_tool_bridge() {
        return false;
    }
    let settings = state.desktop.read_native_ai_tool_bridge_settings();
    let workflows = state.desktop.native_workflow_list();
    let error = settings
        .as_ref()
        .err()
        .cloned()
        .or_else(|| workflows.as_ref().err().cloned());
    let panel = &mut state.native_ai_profiles.tool_bridge;
    let mut changed = false;

    if let Ok(settings) = &settings {
        if panel.settings != *settings {
            panel.settings = settings.clone();
            changed = true;
        }
        let wapps = bridge_wapps(&settings.plugins);
        if panel.wapps != wapps {
            panel.wapps = wapps;
            changed = true;
        }
    }

    if let Ok(workflows) = workflows {
        let rows: Vec<_> = workflows
            .into_iter()
            .map(|workflow| BridgeWorkflowVm {
                id: workflow.id,
                name: workflow.name,
                description: workflow.description,
            })
            .collect();
        if panel.section.workflows() != rows || panel.section.workflow_error().is_some() {
            panel.section.note_workflow_rows(Some(rows));
            changed = true;
        }
    }

    if let Some(message) = error {
        if panel.section.workflow_error() != Some(message.as_str()) {
            panel.section.note_workflow_error(message);
            changed = true;
        }
    }
    changed
}

pub(super) fn view(state: &AppState, dark: bool, layer: &mut Vec<rune::El>) -> Option<rune::El> {
    if !state.desktop.supports_native_ai_tool_bridge() {
        return None;
    }
    let panel = &state.native_ai_profiles.tool_bridge;
    let section = AiToolBridgeSection::new(
        &panel.section,
        &panel.wapps,
        &panel.settings.plugin_ids,
        &panel.settings.workflow_ids,
    )
    .on_toggle_plugin(|state: &mut AppState, id, enabled| {
        if !super::owns_model_settings(state) {
            return;
        }
        match state.desktop.set_native_ai_plugin_tool(&id, enabled) {
            Ok(settings) => {
                state.native_ai_profiles.tool_bridge.wapps = bridge_wapps(&settings.plugins);
                state.native_ai_profiles.tool_bridge.settings = settings;
            }
            Err(error) => {
                state.settings_error = Some(error.clone());
                state
                    .native_ai_profiles
                    .tool_bridge
                    .section
                    .note_workflow_error(error.clone());
            }
        }
    })
    .on_toggle_workflow(|state: &mut AppState, id, enabled| {
        if !super::owns_model_settings(state) {
            return;
        }
        match state.desktop.set_native_ai_workflow_tool(&id, enabled) {
            Ok(settings) => {
                state.native_ai_profiles.tool_bridge.wapps = bridge_wapps(&settings.plugins);
                state.native_ai_profiles.tool_bridge.settings = settings;
                let rows = state
                    .native_ai_profiles
                    .tool_bridge
                    .section
                    .workflows()
                    .to_vec();
                state
                    .native_ai_profiles
                    .tool_bridge
                    .section
                    .note_workflow_rows(Some(rows));
            }
            Err(error) => {
                state.settings_error = Some(error.clone());
                state
                    .native_ai_profiles
                    .tool_bridge
                    .section
                    .note_workflow_error(error.clone());
            }
        }
    })
    .build(dark, layer);
    Some(section)
}
