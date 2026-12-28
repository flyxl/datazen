//! Live Editor keymap controls backed by the desktop settings document.
//!
//! The editable rows reuse the keymap definitions and card primitives from
//! the React SettingsContent port. This module only binds that migrated UI to
//! the Native settings store and its six runtime actions.

use datazen_ui_api::{
    format_shortcut_for_display, get_action_shortcut, normalize_shortcut_input, KeymapAction,
    KeymapPreset,
};
use rune::{col, row, text, El, TextStyle};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit};

use super::{
    editor_syntax_live::stock_select_trigger,
    settings_content::{shortcut_card, shortcut_card_heading, shortcut_card_rows},
    settings_content_state::{SettingsSelect, KEYMAP_ACTIONS, KEYMAP_PRESET_OPTIONS},
    settings_ui::setting_row,
};
use crate::{i18n::t, state_def::AppState, ui::field::TextField, ui::select::Select};

const KEYMAP_INPUT_TEXT: TextStyle = TextStyle::new(11.0, 400.0).mono();
const KEYMAP_CHIP_TEXT: TextStyle = TextStyle::new(10.0, 400.0).mono();

pub(super) fn view(state: &AppState, kit: &Kit, overlays: &mut Vec<El>) -> Option<El> {
    let settings = state.desktop.native_keymap_settings()?;
    let current_editor = |state: &AppState| {
        state.active == crate::types::Section::Settings && state.settings_section() == "editor"
    };
    let preset_labels = KEYMAP_PRESET_OPTIONS.map(|(_, label_key)| t(label_key).to_owned());
    let preset_values = KEYMAP_PRESET_OPTIONS.map(|(value, _)| value);
    let preset_label = KEYMAP_PRESET_OPTIONS
        .iter()
        .find(|(value, _)| *value == settings.preset.as_str())
        .map(|(_, label_key)| t(label_key))
        .unwrap_or_else(|| t("settings.keymap.preset.default"));
    let select = Select::new("settings-keymap-preset", &preset_labels)
        .values(&preset_values)
        .current(Some(preset_label))
        .label(t("settings.keymap.preset"))
        .open(state.settings_content.open_select == Some(SettingsSelect::KeymapPreset))
        .on_toggle(move |state: &mut AppState| {
            if current_editor(state) {
                state
                    .settings_content
                    .toggle_select(SettingsSelect::KeymapPreset);
            }
        })
        .on_close(|state: &mut AppState| {
            if state.settings_content.open_select == Some(SettingsSelect::KeymapPreset) {
                state.settings_content.close_select();
            }
        })
        .on_choose(|state: &mut AppState, value: &str, _tx: &mut rune::Tx| {
            if state.active != crate::types::Section::Settings
                || state.settings_section() != "editor"
                || state.settings_content.open_select != Some(SettingsSelect::KeymapPreset)
            {
                return;
            }
            state.settings_content.close_select();
            let Some(preset) = KeymapPreset::parse(value) else {
                return;
            };
            let result = state.desktop.write_native_keymap_preset(preset);
            state.settings_error = result.err();
            if state.settings_error.is_none() {
                state.settings_content.mirror.keymap_preset = preset.as_str().to_owned();
                state
                    .settings_content
                    .sync_edits_from_mirror(cfg!(target_os = "macos"));
            }
        });
    let select = stock_select_trigger(select, kit, overlays);
    let preset = setting_row(
        kit,
        overlays,
        "settings-keymap-preset-row".to_owned(),
        t("settings.keymap.preset"),
        None,
        select,
    );

    let mut heading = shortcut_card_heading(kit);
    if !settings.custom.is_empty() && state.desktop.can_reset_native_custom_shortcuts() {
        heading = heading.child(
            Button::new(t("settings.keymap.resetCustom"))
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::Small)
                .on_press(|state: &mut AppState| {
                    if state.active != crate::types::Section::Settings
                        || state.settings_section() != "editor"
                        || state.settings_content.open_select.is_some()
                    {
                        return;
                    }
                    state.settings_error = state.desktop.reset_native_custom_shortcuts().err();
                    if state.settings_error.is_none() {
                        state.settings_content.mirror.custom_keymap.clear();
                        state
                            .settings_content
                            .sync_edits_from_mirror(cfg!(target_os = "macos"));
                    }
                })
                .build(kit)
                .key("settings-keymap-reset"),
        );
    }

    let mut rows = shortcut_card_rows();
    for (action, label_key) in KEYMAP_ACTIONS {
        let action = keymap_action(action);
        let current = get_action_shortcut(action, settings.preset.as_str(), &settings.custom);
        let display = format_shortcut_for_display(&current, cfg!(target_os = "macos"));
        let label = t(label_key);
        let edit = state.settings_content.keymap_edit(action.as_str());
        let action_id = action.as_str();
        let field = TextField::new(format!("settings-keymap-input-{action_id}"), edit)
            .label(label)
            .height(28.0)
            .width(128.0)
            .text_style(KEYMAP_INPUT_TEXT)
            .placeholder("e.g. Mod-Enter")
            .on_edit::<AppState>(move |state| state.settings_content.keymap_edit_mut(action_id))
            .on_key::<AppState>(move |state, event, _tx| {
                if event.key != rune::Key::Escape {
                    return false;
                }
                let current = state
                    .desktop
                    .native_keymap_binding(action)
                    .unwrap_or_else(|| action_default(action).to_owned());
                *state.settings_content.keymap_edit_mut(action_id) = rune::TextEdit::new(
                    format_shortcut_for_display(&current, cfg!(target_os = "macos")),
                );
                state.settings_error = None;
                true
            })
            .on_submit::<AppState>(move |state, _tx| {
                if state.active != crate::types::Section::Settings
                    || state.settings_section() != "editor"
                {
                    return;
                }
                let input = state.settings_content.keymap_edit(action_id).text.clone();
                let normalized = normalize_shortcut_input(&input);
                let current = state
                    .desktop
                    .native_keymap_binding(action)
                    .unwrap_or_else(|| action_default(action).to_owned());
                if normalized == normalize_shortcut_input(&current) {
                    *state.settings_content.keymap_edit_mut(action_id) = rune::TextEdit::new(
                        format_shortcut_for_display(&current, cfg!(target_os = "macos")),
                    );
                    state.settings_error = None;
                    return;
                }
                let value = (!normalized.is_empty()).then_some(normalized.as_str());
                state.settings_error = state
                    .desktop
                    .write_native_keymap_override(action, value)
                    .err();
                if state.settings_error.is_none() {
                    state
                        .settings_content
                        .mirror
                        .custom_keymap
                        .retain(|(id, _)| id != action_id);
                    if let Some(value) = value {
                        state
                            .settings_content
                            .mirror
                            .custom_keymap
                            .push((action_id.to_owned(), value.to_owned()));
                    }
                    state
                        .settings_content
                        .sync_edits_from_mirror(cfg!(target_os = "macos"));
                }
            })
            .build(kit.dark);
        let chip = row()
            .key(format!("settings-keymap-kbd-{action_id}"))
            .min_w(40.0)
            .px(6.0)
            .py(2.0)
            .radius(4.0)
            .fill(kit.c.surface_raised)
            .border(1.0, kit.c.border_muted)
            .center()
            .child(text(display).font(KEYMAP_CHIP_TEXT).color(kit.c.text_muted));
        rows = rows.child(
            row()
                .key(format!("settings-keymap-row-{action_id}"))
                .w_full()
                .gap(16.0)
                .justify_between()
                .center_y()
                .child(
                    text(label)
                        .font(TextStyle::new(12.0, 400.0))
                        .color(kit.c.text_muted),
                )
                .child(
                    row()
                        .key(format!("settings-keymap-controls-{action_id}"))
                        .gap(8.0)
                        .center_y()
                        .child(field)
                        .child(chip),
                ),
        );
    }

    Some(
        col()
            .w_full()
            .gap(20.0)
            .child(preset)
            .child(shortcut_card(kit, heading, rows)),
    )
}

fn keymap_action(action: &str) -> KeymapAction {
    match action {
        "execute" => KeymapAction::Execute,
        "executeAll" => KeymapAction::ExecuteAll,
        "newQuery" => KeymapAction::NewQuery,
        "closeTab" => KeymapAction::CloseTab,
        "saveQuery" => KeymapAction::SaveQuery,
        "formatSql" => KeymapAction::FormatSql,
        _ => KeymapAction::Execute,
    }
}

fn action_default(action: KeymapAction) -> &'static str {
    match action {
        KeymapAction::Execute => "Mod-Enter",
        KeymapAction::ExecuteAll => "Mod-Shift-Enter",
        KeymapAction::NewQuery => "Mod-n",
        KeymapAction::CloseTab => "Mod-w",
        KeymapAction::SaveQuery => "Mod-s",
        KeymapAction::FormatSql => "Mod-Shift-f",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use datazen_ui_api::to_code_mirror_key_format;

    #[test]
    fn format_settings_uses_the_live_formatter_chord_and_empty_inherits() {
        for (input, expected) in [
            ("Cmd + Option + F8", "Mod-Alt-F8"),
            ("Ctrl+Shift+F", "Ctrl-Shift-f"),
        ] {
            let chord = to_code_mirror_key_format(&normalize_shortcut_input(input));
            assert_eq!(chord, expected);
            assert!(crate::native_format_shortcut_is_recognized(&chord));
        }
        assert!(normalize_shortcut_input("").is_empty());
        let settings = datazen_ui_api::NativeKeymapSettings::default();
        assert_eq!(
            settings.binding(KeymapAction::FormatSql),
            action_default(KeymapAction::FormatSql)
        );
        for invalid in ["Mod+", "Mod+NotAKey", "Mod+F8\n", &"a".repeat(65)] {
            assert!(
                invalid.len() > 64
                    || invalid.chars().any(char::is_control)
                    || !crate::native_format_shortcut_is_recognized(invalid),
                "{invalid:?}"
            );
        }
    }
}
