use datazen_ui_api::{NativeInstalledLanguagePacksError as Error, NativeLanguagePackPreview};
use std::rc::Rc;
use rune::{col, text, El, FileDialogOptions, Tx};
use rune::tok::{self, type_};

use crate::{i18n::t, AppState};

pub(super) fn view(state: &AppState, theme: tok::Theme, dark: bool) -> El {
    let mut body = col();
    let Some(result) = state.installed_language_packs.as_ref() else { return body; };
    if matches!(result, Err(Error::Unsupported)) { return body; }
    let note = |key: &str, msg: &str| text(t(msg).to_owned()).key(key.to_owned())
        .role("status").font(type_::LABEL).color(theme.text_secondary).w_full().wrap();
    body = body.key("settings-installed-language-packs").w_full().gap(8.0)
        .child(super::section_title(t("settings.languagePacks.title"), theme));
    match result {
        Ok(rows) => {
            body = body.child(note("settings-installed-languages-readonly", "settings.nativeInstalledLanguagePacksReadOnly"));
            if rows.is_empty() {
                body = body.child(note("settings-installed-languages-empty", "settings.languagePacks.emptyHint"));
            }
            for pack in rows {
                body = body.child(text(pack.label.clone())
                    .key(format!("settings-installed-language-{}", pack.code))
                    .font(type_::LABEL).color(theme.text).w_full().wrap());
            }
        }
        Err(Error::InvalidInstalledPack) => {
            body = body.child(note("settings-installed-languages-error", "settings.nativeInstalledLanguagePacksInvalid"));
        }
        Err(Error::UnreadableDirectory) => {
            body = body.child(note("settings-installed-languages-error", "settings.nativeInstalledLanguagePacksUnreadable"));
        }
        Err(Error::Unsupported) => {}
    }
    if state.desktop.supports_native_language_pack_preview() {
        body = body.child(preview_panel(state, dark));
    }
    body
}

#[derive(Default)]
pub(crate) struct PreviewState {
    pending: Option<Rc<()>>,
    result: Option<Result<NativeLanguagePackPreview, ()>>,
}

fn general_is_active(state: &AppState) -> bool {
    state.active == crate::types::Section::Settings && state.settings_section() == "general"
}

fn open_preview(state: &mut AppState, tx: &mut Tx) {
    if !general_is_active(state) || !state.desktop.supports_native_language_pack_preview()
        || state.language_pack_preview.pending.is_some()
    {
        return;
    }
    let generation = Rc::new(());
    state.language_pack_preview = PreviewState { pending: Some(generation.clone()), result: None };
    let title = t("settings.nativeLanguagePackPreview").to_owned();
    let options = FileDialogOptions { title, ..Default::default() }.filter("ZIP", &["zip"]);
    tx.open_file(options, move |state: &mut AppState, picked, _| {
        if !general_is_active(state) || !state.language_pack_preview.pending.as_ref()
            .is_some_and(|current| Rc::ptr_eq(current, &generation))
        {
            return;
        }
        state.language_pack_preview.pending = None;
        state.language_pack_preview.result = match picked {
            Ok(None) => None,
            Ok(Some(path)) => Some(state.desktop.preview_native_language_pack(&path).map_err(|_| ())),
            Err(_) => Some(Err(())),
        };
    });
}

fn preview_panel(state: &AppState, dark: bool) -> El {
    let preview = &state.language_pack_preview;
    let mut body = col().key("native-language-pack-preview").w_full().gap(6.0);
    if preview.pending.is_some() {
        return body.child(text(t("settings.nativeLanguagePackPreviewWaiting").to_owned())
            .key("native-language-pack-preview-waiting").role("status"));
    }
    body = body.child(rune_kit::Button::new(t("settings.nativeLanguagePackPreview").to_owned())
        .variant(rune_kit::ButtonVariant::Neutral)
        .on_press_tx(open_preview)
        .build(&crate::ui::kit::kit(dark))
        .key("native-language-pack-preview-pick"));
    match preview.result.as_ref() {
        Some(Ok(review)) => body
            .child(text(t("settings.nativeLanguagePackPreviewChecked").to_owned())
                .key("native-language-pack-preview-verified").role("status"))
            .child(text(review.label.clone()).key("native-language-pack-preview-label").w_full().wrap())
            .child(text(format!("{} · {}", review.code, review.version))
                .key("native-language-pack-preview-version").w_full().wrap()),
        Some(Err(())) => body.child(text(t("settings.nativeLanguagePackPreviewBad").to_owned())
            .key("native-language-pack-preview-error").role("status").w_full().wrap()),
        None => body,
    }
}
