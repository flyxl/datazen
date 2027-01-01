//! Bind the shared advanced accordion to the saved-connection draft.

use crate::components::connection::{
    connection_advanced_settings::{
        AdvancedAction, AdvancedSettingsVm, ConnectionAdvancedSettings,
    },
    connection_defaults::db_meta,
};
use crate::{i18n::t, state_def::AppState, ui::kit::kit};
use datazen_ui_api::SslMode;
use rune::El;

pub(super) fn view(state: &AppState, dark: bool, overlays: &mut Vec<El>) -> Option<El> {
    let edit = state.connection_edit.as_ref()?;
    let meta = db_meta(state.connection_engine.text.trim());
    let mut groups = vec![(String::new(), t("main.ungrouped").to_owned())];
    if let Some(inventory) = &state.native_folders.view {
        groups.extend(
            inventory
                .names
                .iter()
                .map(|group| (group.clone(), group.clone())),
        );
    }
    if let Some(current) = &edit.options.group {
        if !groups.iter().any(|(value, _)| value == current) {
            groups.push((current.clone(), current.clone()));
        }
    }
    let mut vm = AdvancedSettingsVm {
        show_advanced: edit.advanced_open,
        is_window: true,
        open: edit.open_select,
        supports_ssl: meta.is_some_and(|meta| meta.supports_ssl),
        ssl_mode: edit.options.ssl_mode.as_str().to_owned(),
        driver_read_only: meta.is_some_and(|meta| meta.read_only),
        read_only: edit.options.read_only,
        color_tag: edit.options.color_tag.clone().unwrap_or_default(),
        group_options: Some(groups),
        group: edit.options.group.clone().unwrap_or_default(),
        ..AdvancedSettingsVm::default()
    };
    vm.ssl_options.extend([
        (
            SslMode::VerifyCa.as_str().to_owned(),
            "Verify CA".to_owned(),
        ),
        (
            SslMode::VerifyFull.as_str().to_owned(),
            "Verify Full".to_owned(),
        ),
    ]);
    Some(
        ConnectionAdvancedSettings::new(&vm)
            .key("connection")
            .on_action(apply)
            .build_advanced(kit(dark), overlays),
    )
}

fn apply(state: &mut AppState, action: AdvancedAction) {
    let Some(edit) = state.connection_edit.as_mut() else {
        return;
    };
    match action {
        AdvancedAction::ToggleAdvanced => {
            edit.advanced_open = !edit.advanced_open;
            edit.open_select = None;
        }
        AdvancedAction::OpenSelect(select) => edit.open_select = select,
        AdvancedAction::SslMode(value) => {
            let mode = match value.as_str() {
                "disable" => SslMode::Disable,
                "prefer" => SslMode::Prefer,
                "require" => SslMode::Require,
                "verifyCa" => SslMode::VerifyCa,
                "verifyFull" => SslMode::VerifyFull,
                _ => return,
            };
            edit.options.ssl_mode = mode;
            state.invalidate_connection_probe();
        }
        AdvancedAction::ReadOnly(enabled) => {
            edit.options.read_only = enabled;
            state.invalidate_connection_probe();
        }
        AdvancedAction::ColorTag(color) => edit.options.color_tag = Some(color),
        AdvancedAction::Group(group) => edit.options.group = (!group.is_empty()).then_some(group),
        _ => {}
    }
}
