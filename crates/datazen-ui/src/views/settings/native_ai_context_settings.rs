
use super::super::ai_settings_section::{AiSettingsSection, CONTEXT_DIR_SAVED_WINDOW};
use super::{owns_model_settings, AppState};
use crate::views::settings::ai::ai_context_settings::AiContextSettings;
use datazen_ui_api::Setting;
use rune::{El, FileDialogOptions, FileDialogResult, TextEdit};
use std::time::Duration;

pub(super) fn refresh(state: &mut AppState) -> bool {
    if !owns_model_settings(state) {
        return false;
    }

    let saved = state
        .desktop
        .read_ui_settings()
        .ok()
        .and_then(|settings| {
            settings.into_iter().find_map(|setting| match setting {
                Setting::ContextDir { path } => Some(path),
                _ => None,
            })
        })
        .unwrap_or_default();
    let default_dir = state.desktop.native_context_directory().ok();
    let ui = &mut state.ai.native_ai_profiles.view;
    let changed = ui.resynced_context_dir != saved || ui.default_context_dir != default_dir;
    ui.reset_context_dir_draft(&saved);
    ui.note_default_context_dir(default_dir);
    changed
}

pub(super) fn retire_picker(state: &mut AppState) -> bool {
    let ui = &mut state.ai.native_ai_profiles;
    let was_pending = ui.context_dir_picker_pending;
    ui.context_dir_picker_pending = false;
    ui.context_dir_picker_generation = ui.context_dir_picker_generation.wrapping_add(1);
    was_pending
}

pub(super) fn expire_saved_feedback(state: &mut AppState, now: f64) -> bool {
    let ui = &mut state.ai.native_ai_profiles.view;
    if ui
        .context_dir_saved_until
        .is_some_and(|deadline| now >= deadline)
    {
        ui.context_dir_saved_until = None;
        true
    } else {
        false
    }
}

pub(super) fn wire<'a>(
    section: AiSettingsSection<'a, AppState>,
) -> AiSettingsSection<'a, AppState> {
    section
        .context_dir_edit(|state| &mut state.ai.native_ai_profiles.view.context_dir_draft)
        .on_save_context_dir(|state, tx| {
            if !owns_model_settings(state) {
                return;
            }
            let path = state.ai.native_ai_profiles.view.context_dir_draft.text.clone();
            match state
                .desktop
                .write_ui_setting(Setting::ContextDir { path: path.clone() })
            {
                Ok(()) => {
                    let view = &mut state.ai.native_ai_profiles.view;
                    view.begin_save_context_dir(tx.clock());
                    view.resync_context_dir(&path);
                    state.settings.settings_error = None;
                    tx.wake_after(Duration::from_secs_f64(CONTEXT_DIR_SAVED_WINDOW));
                }
                Err(error) => state.settings.settings_error = Some(error),
            }
        })
        .on_browse_context_dir(|state, tx| {
            if !owns_model_settings(state) || state.ai.native_ai_profiles.context_dir_picker_pending {
                return;
            }
            let Some(generation) = state
                .ai.native_ai_profiles
                .context_dir_picker_generation
                .checked_add(1)
            else {
                return;
            };
            state.ai.native_ai_profiles.context_dir_picker_generation = generation;
            state.ai.native_ai_profiles.context_dir_picker_pending = true;
            tx.open_folder(
                FileDialogOptions {
                    title: crate::i18n::t("common.browse").to_owned(),
                    ..Default::default()
                },
                move |state: &mut AppState, result: FileDialogResult, _| {
                    if state.ai.native_ai_profiles.context_dir_picker_generation != generation {
                        return;
                    }
                    state.ai.native_ai_profiles.context_dir_picker_pending = false;
                    if !owns_model_settings(state) {
                        return;
                    }
                    match result {
                        Ok(Some(path)) => {
                            state.ai.native_ai_profiles.view.context_dir_draft =
                                TextEdit::new(path.to_string_lossy().into_owned());
                            state.settings.settings_error = None;
                        }
                        Ok(None) => {}
                        Err(_) => {
                            state.settings.settings_error =
                                Some("The context directory could not be selected.".to_owned());
                        }
                    }
                },
            );
        })
        .on_open_context_dir(|state| {
            if owns_model_settings(state) {
                state.settings.settings_error = state.desktop.open_native_context_directory().err();
            }
        })
}

pub(super) fn view(state: &AppState, dark: bool, layer: &mut Vec<El>) -> El {
    AiContextSettings::new(
        "settings-native-ai-context",
        &state.ai.native_ai_profiles.context,
    )
    .instructions_edit(|state: &mut AppState| &mut state.ai.native_ai_profiles.context.instructions)
    .on_begin_create(|state| {
        let context = &mut state.ai.native_ai_profiles.context;
        let mut next = context.templates.len();
        while context
            .templates
            .iter()
            .any(|template| template.id == format!("native-template-{next}"))
        {
            next += 1;
        }
        context.begin_create(format!("native-template-{next}"));
    })
    .on_begin_edit(|state, id| state.ai.native_ai_profiles.context.begin_edit(&id))
    .on_remove_template(|state, id| state.ai.native_ai_profiles.context.remove_template(&id))
    .on_apply_editor(|state| {
        state.ai.native_ai_profiles.context.apply_editor();
    })
    .on_cancel_editor(|state| state.ai.native_ai_profiles.context.cancel_editor())
    .on_toggle_default(|state| state.ai.native_ai_profiles.context.toggle_default())
    .editor_name(|state| {
        let ui = &mut state.ai.native_ai_profiles;
        match ui.context.editing.as_mut() {
            Some(editor) => &mut editor.name,
            None => ui
                .unmounted_context_field
                .get_or_insert_with(|| TextEdit::new(String::new())),
        }
    })
    .editor_types(|state| {
        let ui = &mut state.ai.native_ai_profiles;
        match ui.context.editing.as_mut() {
            Some(editor) => &mut editor.types,
            None => ui
                .unmounted_context_field
                .get_or_insert_with(|| TextEdit::new(String::new())),
        }
    })
    .editor_content(|state| {
        let ui = &mut state.ai.native_ai_profiles;
        match ui.context.editing.as_mut() {
            Some(editor) => &mut editor.content,
            None => ui
                .unmounted_context_field
                .get_or_insert_with(|| TextEdit::new(String::new())),
        }
    })
    .on_save(|state, _| super::save_context(state))
    .build(dark, layer)
}
