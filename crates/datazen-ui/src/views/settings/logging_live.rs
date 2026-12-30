//! Native logging controls. Keep the read and write paths under the same route guards.
use super::settings_content_state::{SettingsField, SettingsSelect};
use super::{settings_shell, startup_diagnostics_live};
use crate::ui::typography::styled_text;
use crate::{i18n::t, state_def::AppState, types::Section};
use rune::tok::{self, type_};
use rune::El;

pub(super) fn view(
    state: &AppState,
    theme: tok::Theme,
    dark: bool,
    layer: &mut Vec<El>,
) -> Option<El> {
    let content = &state.settings_content;
    let diagnostics = startup_diagnostics_live::view(state, theme, dark, layer);
    if diagnostics.is_none() && content.native_logging_route.is_none() {
        return None;
    }

    let shell = settings_shell(content, dark)
        .log_path_edit(|state| &mut state.settings_content.log_path_edit)
        .native_startup_diagnostics(diagnostics);
    let level = match content.native_logging_route {
        Some(Ok(level)) => level,
        Some(Err(())) => return Some(shell.native_logging_unavailable().build()),
        None => return Some(shell.build()),
    };

    let status = |message: &'static str, key: &'static str| {
        styled_text(t(message).to_owned(), type_::LABEL, theme.text_secondary)
            .key(key)
            .role("status")
            .wrap()
    };
    let mut shell = shell.native_log_level(
        level,
        content.native_log_level_error.as_ref().map(|_| {
            status(
                "settings.nativeLogLevelSaveFailed",
                "settings-log-level-error",
            )
        }),
    );
    if matches!(content.native_log_path_route, Some(Ok(_))) {
        let path_error = content.native_log_path_error.map(|_| {
            status(
                "settings.nativeLogPathSaveFailed",
                "settings-log-path-error",
            )
        });
        let directory_error = content.native_log_directory_error.map(|_| {
            status(
                "settings.nativeLogDirectoryOpenFailed",
                "settings-log-directory-error",
            )
        });
        shell = shell
            .native_log_path(path_error, directory_error)
            .on_browse_log_path_tx(browse_native_log_path);
        if state.desktop.supports_native_log_directory() {
            shell = shell.on_open_log_dir(open_native_log_directory);
        }
    }
    Some(
        shell
            .on_select_toggle(toggle_native_log_level_select)
            .on_select_close(close_native_log_level_select)
            .on_update_field(save_native_logging_field)
            .build(),
    )
}

fn owns_native_log_level(state: &AppState) -> bool {
    state.active == Section::Settings
        && state.settings_section() == "logging"
        && matches!(state.settings_content.native_logging_route, Some(Ok(_)))
}

fn toggle_native_log_level_select(state: &mut AppState, which: SettingsSelect) {
    if owns_native_log_level(state)
        && which == SettingsSelect::LogLevel
        && state
            .settings_content
            .open_select
            .is_none_or(|open| open == SettingsSelect::LogLevel)
    {
        state.settings_content.toggle_select(which);
    }
}

fn close_native_log_level_select(state: &mut AppState) {
    if owns_native_log_level(state)
        && state.settings_content.open_select == Some(SettingsSelect::LogLevel)
    {
        state.settings_content.close_select();
    }
}

fn save_native_log_path(state: &mut AppState, value: String) {
    if !owns_native_log_level(state)
        || !matches!(state.settings_content.native_log_path_route, Some(Ok(_)))
    {
        return;
    }
    let error = state.desktop.set_native_log_path(&value).err();
    state.settings_content.native_log_path_error = error.as_ref().map(|_| ());
    if error.is_none() {
        state.settings_content.mirror.log_path = value.clone();
        if let Some(Ok(path)) = state.settings_content.native_log_path_route.as_mut() {
            path.configured = value;
        }
    }
}

fn save_native_logging_field(state: &mut AppState, field: SettingsField) {
    match field {
        SettingsField::LogPath(value) => save_native_log_path(state, value),
        SettingsField::LogLevel(value) => {
            if !owns_native_log_level(state)
                || state.settings_content.open_select != Some(SettingsSelect::LogLevel)
            {
                return;
            }
            state.settings_content.close_select();
            if let Some(level) = datazen_ui_api::types::LogLevel::from_wire(&value) {
                state.settings_content.native_log_level_error =
                    state.desktop.set_native_log_level(level).err();
                if state.settings_content.native_log_level_error.is_none() {
                    state.settings_content.native_logging_route = Some(Ok(level));
                }
            }
        }
        _ => {}
    }
}

fn open_native_log_directory(state: &mut AppState) {
    if !owns_native_log_level(state) {
        return;
    }
    state.settings_content.native_log_directory_error =
        state.desktop.open_native_log_directory().err().map(|_| ());
}

fn browse_native_log_path(state: &mut AppState, tx: &mut rune::Tx) {
    if !owns_native_log_level(state)
        || !matches!(state.settings_content.native_log_path_route, Some(Ok(_)))
    {
        return;
    }
    let initial = state
        .settings_content
        .native_log_path_route
        .as_ref()
        .and_then(|route| route.as_ref().ok())
        .map(|path| {
            if path.configured.is_empty() {
                path.default.clone()
            } else {
                path.configured.clone()
            }
        });
    tx.open_folder(
        rune::FileDialogOptions {
            title: t("settings.logPath").to_owned(),
            directory: initial.map(std::path::PathBuf::from),
            ..Default::default()
        },
        move |state: &mut AppState, result, tx| {
            if owns_native_log_level(state)
                && matches!(state.settings_content.native_log_path_route, Some(Ok(_)))
            {
                match result {
                    Ok(Some(path)) => match path.into_os_string().into_string() {
                        Ok(value) => {
                            save_native_log_path(state, value.clone());
                            if state.settings_content.native_log_path_error.is_none() {
                                state.settings_content.log_path_edit = rune::TextEdit::new(value);
                            }
                        }
                        Err(_) => state.settings_content.native_log_path_error = Some(()),
                    },
                    Ok(None) => {}
                    Err(_) => state.settings_content.native_log_path_error = Some(()),
                }
            }
            tx.return_focus(
                "settings-log-path-browse",
                tx.by_keys() || tx.focus_visible(),
            );
        },
    );
}
