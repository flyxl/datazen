use crate::native_schema_config::{EXPORT_ACTION, IMPORT_ACTION};
use crate::state_def::AppState;
use crate::ui::prelude::*;
use crate::ui::{copyable::CopyableError, kit::kit};
use crate::views::schema_diff::schema_diff_saved_setup_dialogs::{
    SavedSetupDialogsVm, SchemaDiffSavedSetupDialogs,
};

pub(super) fn buttons(state: &AppState, dark: bool, height: f32, layer: &mut Vec<El>) -> [El; 2] {
    let native = &state.tools.native_transfer;
    let config = &native.schema_config;
    let ready = state.desktop.supports_native_schema_deploy()
        && !native.busy()
        && !native.profiles.busy()
        && !config.exporting();
    SchemaDiffSavedSetupDialogs::<AppState>::over(SavedSetupDialogsVm {
        import_config_open: config.import_open,
        import_config_text: &config.text,
        import_config_error: config.import_error.as_deref().map(t),
        profile_dialog_open: native.schema_deployment.saving_profile,
        profile_name: &native.profiles.name,
        profile_error: native.profiles.error.as_deref().map(t),
    })
    .viewport_height(height)
    .resizable_import(config.text_height, AppState::resize_schema_config_text)
    .pending(config.importing(), native.profiles.sending)
    .on_close_profile_tx(AppState::close_schema_profile)
    .on_profile_name_edit(AppState::edit_schema_profile)
    .on_save_profile(AppState::save_schema_profile)
    .on_close_import_tx(AppState::close_schema_config_import)
    .on_import_text_edit(AppState::schema_config_text)
    .on_apply_import(AppState::apply_schema_config_import)
    .build(dark, layer);

    let export_caption = if config.exported {
        t("schemaDiff.configExported")
    } else {
        t("schemaDiff.exportConfig")
    };
    [
        action(
            EXPORT_ACTION,
            export_caption,
            dark,
            ready,
            AppState::export_schema_config,
        ),
        action(
            IMPORT_ACTION,
            t("schemaDiff.importConfig"),
            dark,
            ready,
            |state, _| {
                state.begin_schema_config_import();
            },
        ),
    ]
}

fn action(
    key: &str,
    caption: &str,
    dark: bool,
    ready: bool,
    press: fn(&mut AppState, &mut Tx),
) -> El {
    let button = button::extra_large(caption, ButtonVariant::Ghost);
    super::wizard_chrome::action_button(button, kit(dark), key, ready.then_some(press)).h(36.0)
}

pub(super) fn export_error(state: &AppState, dark: bool) -> Option<El> {
    state
        .tools.native_transfer
        .schema_config
        .export_error
        .as_deref()
        .map(|error| {
            CopyableError::new("schema-diff-export-config-error", error)
                .build::<AppState>(kit(dark))
        })
}
