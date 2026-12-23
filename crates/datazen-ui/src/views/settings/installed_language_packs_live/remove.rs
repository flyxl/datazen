use std::rc::Rc;

use datazen_ui_api::{NativeInstalledLanguagePack, NativeLanguagePackRemovalError as Error};
use rune::{El, Tx};
use rune_kit::{Button, ButtonVariant, ControlSize};

use super::general_is_active;
use crate::{
    hooks::use_i18n::UseI18n,
    i18n::t,
    icons::ICON_TRASH,
    ui::{
        copyable::CopyableError,
        dialog::{focused_enter, Dialog},
        kit::{kit, solid_danger},
    },
    views::settings::setting_hint::SettingHint,
    AppState,
};

const CANCEL: &str = "language-pack-remove-cancel";
const CONFIRM: &str = "language-pack-remove-confirm";
const HINT_MARK: &str = "language-pack-remove-hint-mark";
const CLOSE: &str = "language-pack-remove-dialog-close";
const EMPTY_LIST_FOCUS: &str = "native-language-pack-preview-pick";

#[derive(Clone)]
pub(super) struct PendingRemoval {
    pack: NativeInstalledLanguagePack,
    was_active: bool,
    generation: Rc<()>,
}

#[derive(Default)]
pub(super) struct RemovalState {
    pub(super) pending: Option<PendingRemoval>,
    pub(super) error: Option<Error>,
    focused_hint: Option<bool>,
}

pub(crate) fn poll_removal_hint(state: &mut AppState, tx: &Tx) -> bool {
    let active = general_is_active(state);
    let removal = &mut state.language_pack_preview.removal;
    if active && removal.pending.is_some() && tx.focused() == Some(HINT_MARK) {
        if removal.focused_hint.is_none() {
            removal.focused_hint = Some(true);
            return true;
        }
        return false;
    }
    removal.focused_hint.take() == Some(true)
}

fn row_action_key(code: &str) -> String {
    format!("language-pack-remove-{code}")
}

pub(super) fn row_action(pack: &NativeInstalledLanguagePack, active: bool, dark: bool) -> El {
    let key = row_action_key(&pack.code);
    let pack = pack.clone();
    let open = move |state: &mut AppState, tx: &mut Tx| {
        let preview = &mut state.language_pack_preview;
        if preview.pending.is_some()
            || preview.install.is_open()
            || preview.removal.pending.is_some()
        {
            return;
        }
        let current = state
            .installed_language_packs
            .as_ref()
            .and_then(|rows| rows.as_ref().ok());
        if !general_is_active(state) || !current.is_some_and(|rows| rows.contains(&pack)) {
            return;
        }
        state.language_pack_preview.removal = RemovalState {
            pending: Some(PendingRemoval {
                pack: pack.clone(),
                was_active: active,
                generation: Rc::new(()),
            }),
            error: None,
            focused_hint: None,
        };
        tx.focus(CLOSE, tx.by_keys());
    };
    focused_enter(
        Button::new(t("settings.languagePacks.remove"))
            .icon(&ICON_TRASH)
            .variant(ButtonVariant::Ghost)
            .control_size(ControlSize::Small)
            .on_press_tx(open.clone())
            .build(&kit(dark))
            .key(key.clone()),
        key,
        open,
    )
}

fn close(state: &mut AppState, tx: &mut Tx, generation: &Rc<()>) {
    if !general_is_active(state) {
        return;
    }
    let removal = &mut state.language_pack_preview.removal;
    let Some(pending) = removal.pending.as_ref() else {
        return;
    };
    if !Rc::ptr_eq(generation, &pending.generation) {
        return;
    }
    let code = pending.pack.code.clone();
    removal.pending = None;
    let mut target = EMPTY_LIST_FOCUS.to_owned();
    if let Some(Ok(rows)) = state.installed_language_packs.as_ref() {
        if let Some(neighbor) = rows
            .iter()
            .find(|row| row.removal_revision.is_some() && row.code >= code)
            .or_else(|| rows.iter().rev().find(|row| row.removal_revision.is_some()))
        {
            target = row_action_key(&neighbor.code);
        }
    }
    tx.focus(target, tx.by_keys() || tx.focus_visible());
}

fn confirm(state: &mut AppState, tx: &mut Tx, generation: &Rc<()>) {
    if !general_is_active(state) {
        return;
    }
    let removal = &state.language_pack_preview.removal;
    let Some(pending) = removal.pending.as_ref() else {
        return;
    };
    if !Rc::ptr_eq(generation, &pending.generation) || removal.error == Some(Error::StaleReview) {
        return;
    }
    let pending = pending.clone();
    let result = state
        .desktop
        .remove_native_language_pack(&pending.pack, pending.was_active);
    state.installed_language_packs = Some(state.desktop.read_native_installed_language_packs());
    state.language_pack_preview.removal.error = result.err();
    if result.is_ok() {
        if state
            .language_pack_preview
            .installed_sample
            .as_ref()
            .is_some_and(|result| {
                result
                    .as_ref()
                    .is_ok_and(|sample| sample.code == pending.pack.code)
            })
        {
            state.language_pack_preview.installed_sample = None;
        }
        close(state, tx, generation);
    } else if result == Err(Error::StaleReview) {
        tx.focus(CANCEL, tx.by_keys() || tx.focus_visible());
    } else if pending.was_active && state.desktop.native_active_custom_language().is_none() {
        // The fallback may have committed before removal failed. A retry
        // no longer needs to update the built-in language preference.
        if let Some(current) = state.language_pack_preview.removal.pending.as_mut() {
            current.was_active = false;
        }
    }
}

pub(super) fn error_notice(key: &str, error: Error, dark: bool) -> El {
    let message = match error {
        Error::StaleReview => "settings.nativeLanguagePackRemoveStale",
        Error::SettingsUnavailable => "settings.nativeLanguagePackRemoveSettings",
        _ => "settings.nativeLanguagePackRemoveFailed",
    };
    CopyableError::new(key, t(message))
        .copy_button(true)
        .build::<AppState>(&kit(dark))
}

pub(super) fn mount(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    if !general_is_active(state) {
        return;
    }
    let removal = &state.language_pack_preview.removal;
    let Some(pending) = removal.pending.as_ref() else {
        return;
    };
    let mut panel_kit = kit(dark).clone();
    panel_kit.c.bg_base = crate::ui::theme::colors(dark).surface_alt;
    let k = &panel_kit;
    let generation = pending.generation.clone();
    let cancel = move |state: &mut AppState, tx: &mut Tx| close(state, tx, &generation);
    let generation = pending.generation.clone();
    let remove = move |state: &mut AppState, tx: &mut Tx| confirm(state, tx, &generation);
    let description = if pending.was_active {
        "settings.languagePacks.removeActiveDescription"
    } else {
        "settings.languagePacks.removeDescription"
    };
    let title = t("settings.languagePacks.removeTitle");
    let hint = t("settings.languagePacks.removeHint");
    let hint_open = removal.focused_hint == Some(true);
    let mut hint_layer = Vec::new();
    let mut dialog = Dialog::new("language-pack-remove-dialog", title)
        .open(true)
        .fit()
        .footer_height(60.0)
        .body_max_height(232.0)
        .description(UseI18n::new().t_with_params(description, &[("label", &pending.pack.label)]))
        .child(
            SettingHint::new("language-pack-remove-hint", title, hint)
                .open(hint_open)
                .build_with_trigger(k, &mut hint_layer, |mark| {
                    let mark = mark
                        .focusable(true)
                        .role("button")
                        .label(title)
                        .description(hint)
                        .on_key(|state: &mut AppState, event, tx| {
                            if event.key == rune::Key::Escape
                                && tx.focused() == Some(HINT_MARK)
                                && state.language_pack_preview.removal.focused_hint == Some(true)
                            {
                                state.language_pack_preview.removal.focused_hint = Some(false);
                                return true;
                            }
                            false
                        });
                    if hint_open {
                        mark
                    } else {
                        mark.help(hint).help_above()
                    }
                }),
        )
        .footer(focused_enter(
            Button::new(t("common.cancel"))
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::ExtraLarge)
                .on_press_tx(cancel.clone())
                .build(k)
                .key(CANCEL),
            CANCEL.to_owned(),
            cancel.clone(),
        ))
        .footer(focused_enter(
            Button::new(t("settings.languagePacks.remove"))
                .variant(ButtonVariant::Danger)
                .control_size(ControlSize::ExtraLarge)
                .disabled(removal.error == Some(Error::StaleReview))
                .on_press_tx(remove.clone())
                .build(&solid_danger(k))
                .key(CONFIRM),
            CONFIRM.to_owned(),
            remove,
        ))
        .on_close_tx_with_focused_enter(cancel);
    if let Some(error) = removal.error {
        dialog = dialog.child(error_notice("language-pack-remove-error", error, dark));
    }
    dialog.build(k, layer);
    layer.extend(hint_layer);
}
