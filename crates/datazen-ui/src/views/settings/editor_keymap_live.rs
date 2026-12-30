//! Live Editor keymap controls backed by the desktop settings document.
//!
//! The editable rows reuse the keymap definitions and card primitives from
//! the React SettingsContent port. This module only binds that migrated UI to
//! the Native settings store and its six runtime actions.

use crate::ui::button::{self, KeyedButton};
use crate::ui::typography::KitText;
use datazen_ui_api::{
    format_shortcut_for_display, get_action_shortcut, normalize_shortcut_input, KeymapAction,
    KeymapPreset, KEYMAP_ACTIONS,
};
use rune::{col, row, El, TextStyle};
use rune_kit::{ButtonVariant, Kit};

use super::{
    editor_syntax_live::{editor_select, stock_select_trigger},
    settings_content::{shortcut_card, shortcut_card_heading, shortcut_card_rows},
    settings_content_state::SettingsSelect,
    settings_ui::{keymap_select, plain_row},
};
use crate::{i18n::t, state_def::AppState, ui::field::TextField};

const KEYMAP_INPUT_TEXT: TextStyle = TextStyle::new(11.0, 400.0).mono();
const KEYMAP_CHIP_TEXT: TextStyle = TextStyle::new(10.0, 400.0).mono();

pub(super) fn view(state: &AppState, kit: &Kit, overlays: &mut Vec<El>) -> Option<El> {
    let settings = state.desktop.native_keymap_settings()?;
    let field = keymap_select(settings.preset.as_str()).label(t("settings.keymap.preset"));
    let select = editor_select(state, SettingsSelect::KeymapPreset, field).on_choose(
        |state: &mut AppState, value: &str, _tx: &mut rune::Tx| {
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
        },
    );
    let select = stock_select_trigger(select, kit, overlays);
    let preset = plain_row(
        kit,
        "settings-keymap-preset-row",
        t("settings.keymap.preset"),
        select,
    );

    let mut heading = shortcut_card_heading(kit);
    if !settings.custom.is_empty() && state.desktop.can_reset_native_custom_shortcuts() {
        heading = heading.child(
            button::small(t("settings.keymap.resetCustom"), ButtonVariant::Ghost)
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
                .build_keyed(kit, "settings-keymap-reset"),
        );
    }

    let mut rows = shortcut_card_rows();
    for (action, label_key) in KEYMAP_ACTIONS {
        let current = get_action_shortcut(action, settings.preset.as_str(), &settings.custom);
        let display = format_shortcut_for_display(&current, cfg!(target_os = "macos"));
        let label = t(label_key);
        let edit = state.settings_content.keymap_edit(action.as_str());
        let action_id = action.as_str();
        let field = TextField::new(format!("settings-keymap-input-{action_id}"), edit)
            .label(label)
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
            .child(kit.muted_text(display, KEYMAP_CHIP_TEXT));
        rows = rows.child(
            crate::ui::layout::full_row(format!("settings-keymap-row-{action_id}"))
                .gap(16.0)
                .justify_between()
                .center_y()
                .child(kit.muted_text(label, TextStyle::new(12.0, 400.0)))
                .child(
                    crate::ui::layout::control_group(
                        format!("settings-keymap-controls-{action_id}"),
                        8.0,
                    )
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

fn action_default(action: KeymapAction) -> &'static str {
    action.preset_binding(KeymapPreset::Default.as_str())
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
