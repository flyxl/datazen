use datazen_ui_api::{
    NativeInstalledLanguagePacksError as Error, NativeLanguagePackInstallError as InstallError,
    NativeLanguagePackInstallReview, NativeLanguagePackPreview,
};
use std::{rc::Rc, sync::Arc};
use rune::{col, row, text, El, FileDialogOptions, Tx};
use rune::tok::{self, type_};

use crate::{hooks::use_i18n::UseI18n, i18n::t, ui::badge::{Badge, BadgeTone}, AppState};

mod remove;
pub(crate) use remove::poll_removal_hint;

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
            body = body.child(note("settings-installed-languages-readonly",
                if state.desktop.supports_native_language_pack_install() {
                    "settings.nativeLanguagePackInstallScope"
                } else {
                    "settings.nativeInstalledLanguagePacksReadOnly"
                }));
            if rows.is_empty() {
                body = body.child(note("settings-installed-languages-empty", "settings.languagePacks.emptyHint"));
            }
            let supported = state.desktop.supports_native_installed_language_samples();
            let i18n = UseI18n::new();
            let active = state.desktop.native_active_custom_language();
            for pack in rows {
                let code = pack.code.clone();
                let label = pack.label.clone();
                let count = i18n.t_with_params("settings.languagePacks.messageCount",
                    &[("count", &pack.message_count.to_string())]);
                let detail = match &pack.author {
                    Some(author) => format!("{count} · {author}"),
                    None => count,
                };
                let is_active = active.as_ref().is_some_and(|active| active.code == pack.code);
                let mut head = row().gap(8.0).flex_wrap().center_y()
                        .child(text(pack.label.clone())
                            .key(format!("settings-installed-language-{}", pack.code))
                            .font(type_::LABEL).color(theme.text).wrap())
                        .child(Badge::new(format!("language-pack-code-{}", pack.code),
                            pack.code.clone()).build(dark))
                        .child(Badge::new(format!("language-pack-version-{}", pack.code),
                            format!("v{}", pack.version)).build(dark));
                if is_active {
                    head = head.child(Badge::new(format!("language-pack-active-{}", pack.code),
                        t("settings.languagePacks.inUse")).tone(BadgeTone::Accent).build(dark));
                }
                let meta = col().gap(2.0).grow(1.0).min_w(0.0).child(head)
                    .child(text(detail).key(format!("settings-installed-language-details-{}", pack.code))
                        .font(rune::TextStyle::new(12.0, 400.0)).color(theme.text_secondary).wrap());
                let mut item = row().key(format!("language-pack-row-{}", pack.code))
                    .w_full().gap(12.0).center_y().flex_wrap().child(meta);
                if supported {
                    item = item.child(rune_kit::Button::new(t("settings.nativeLanguageSample"))
                        .variant(rune_kit::ButtonVariant::Neutral)
                        .on_press(move |s: &mut AppState| sample(s, &code, &label))
                        .build(crate::ui::kit::kit(dark))
                        .label(format!("{}: {}", t("settings.nativeLanguageSample"), pack.label))
                        .key(format!("native-language-sample-{}", pack.code)));
                }
                if pack.removal_revision.is_some() {
                    item = item.child(remove::row_action(pack, is_active, dark));
                }
                body = body.child(item);
            }
            if let Some(result) = &state.language_pack_preview.installed_sample {
                body = body.child(match result {
                    Ok(pack) => {
                        let fallback = state.builtin_language();
                        let mut panel = col().key("native-language-sample-result").w_full().gap(6.0)
                            .child(note("native-language-sample-only", "settings.nativeLanguageSampleOnly"))
                            .child(text(pack.label.clone()).font(type_::LABEL).wrap());
                        for (key, id) in [("common.cancel", "cancel"), ("common.save", "save")] {
                            panel = panel.child(text(crate::i18n::translate_for_view(Some(pack.as_ref()), fallback, key).to_owned())
                                .key(format!("native-language-sample-text-{id}"))
                                .font(type_::LABEL).color(theme.text).wrap());
                        }
                        panel
                    }
                    Err(()) => note("native-language-sample-error", "settings.nativeLanguageSampleError"),
                });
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
    if state.language_pack_preview.removal.pending.is_none() {
        if let Some(error) = state.language_pack_preview.removal.error {
            body = body.child(remove::error_notice("language-pack-card-error", error, dark));
        }
    }
    body
}

#[derive(Default)]
pub(crate) struct PreviewState {
    installed_sample: Option<Result<Arc<datazen_ui_api::LanguagePackMessages>, ()>>,
    pending: Option<Rc<()>>,
    result: Option<Result<NativeLanguagePackPreview, ()>>,
    review: Option<NativeLanguagePackInstallReview>,
    install_outcome: Option<Result<(), InstallError>>,
    removal: remove::RemovalState,
}

fn general_is_active(state: &AppState) -> bool {
    state.active == crate::types::Section::Settings && state.settings_section() == "general"
}

fn sample(state: &mut AppState, code: &str, label: &str) {
    if !general_is_active(state) || !state.desktop.supports_native_installed_language_samples()
        || !state.installed_language_packs.as_ref().is_some_and(|rows| {
            rows.as_ref().is_ok_and(|rows| rows.iter().any(|p| p.code == code && p.label == label))
        })
    {
        return;
    }
    // Revalidate against this exact row. If it equals the already restored
    // snapshot, keep the immutable Arc rather than a separate renderer copy.
    state.language_pack_preview.installed_sample = Some(
        state.desktop.read_native_language_pack_messages(code).ok()
            .filter(|pack| pack.code == code && pack.label == label)
            .map(|current| state.desktop.native_active_custom_language()
                .filter(|active| active.as_ref() == &current)
                .unwrap_or_else(|| Arc::new(current)))
            .ok_or(()),
    );
}

pub(crate) fn retire_preview(state: &mut AppState) {
    if let Some(review) = state.language_pack_preview.review.take() {
        state.desktop.cancel_native_language_pack_install(&review.token);
    }
    state.language_pack_preview = Default::default();
}

fn answer_review(state: &mut AppState, token: &str, install: bool) {
    if !general_is_active(state) || !state.desktop.supports_native_language_pack_install()
        || !state.language_pack_preview.review.as_ref().is_some_and(|current| current.token == token)
    {
        return;
    }
    // Consume before performing any host action. A stale button cannot take
    // a different modal's ticket or turn a dismissal into an install.
    let Some(review) = state.language_pack_preview.review.take() else { return };
    state.language_pack_preview.result = None;
    if !install {
        state.desktop.cancel_native_language_pack_install(&review.token);
        return;
    }
    state.language_pack_preview.install_outcome = Some(
        state.desktop.confirm_native_language_pack_install(&review.token).map(|_| ()),
    );
    state.installed_language_packs = Some(state.desktop.read_native_installed_language_packs());
}

pub(super) fn mount_reviews(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    remove::mount(state, dark, layer);
    if !general_is_active(state) || !state.desktop.supports_native_language_pack_install() {
        return;
    }
    let Some(review) = state.language_pack_preview.review.as_ref() else { return };
    let cancel = review.token.clone();
    let escape = cancel.clone();
    let confirm = cancel.clone();
    let k = crate::ui::kit::kit(dark);
    crate::ui::dialog::Dialog::new("native-language-pack-install-review", t("settings.nativeLanguagePackInstallReady"))
        .open(true).fit().width(480.0).body_max_height(260.0)
        .child(col().gap(8.0).w_full()
            .child(text(review.preview.label.clone()).key("native-language-pack-review-name").wrap())
            .child(text(format!("{} · {}", review.preview.code, review.preview.version)).wrap())
            .child(text(t("settings.nativeLanguagePackInstallScope")).wrap()))
        .footer(rune_kit::Button::new(t("common.cancel"))
            .on_press(move |state: &mut AppState| answer_review(state, &cancel, false))
            .build(k).key("native-language-pack-install-cancel"))
        .footer(rune_kit::Button::new(t("settings.languagePacks.install.confirm"))
            .variant(rune_kit::ButtonVariant::Submit)
            .on_press(move |state: &mut AppState| answer_review(state, &confirm, true))
            .build(k).key("native-language-pack-install-confirm"))
        .on_close(move |state: &mut AppState| answer_review(state, &escape, false))
        .build(k, layer);
}

fn open_preview(state: &mut AppState, tx: &mut Tx) {
    if !general_is_active(state) || !state.desktop.supports_native_language_pack_preview()
        || state.language_pack_preview.pending.is_some()
        || state.language_pack_preview.review.is_some()
        || state.language_pack_preview.removal.pending.is_some()
    {
        return;
    }
    let generation = Rc::new(());
    state.language_pack_preview = PreviewState { pending: Some(generation.clone()), ..Default::default() };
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
            Ok(Some(path)) if state.desktop.supports_native_language_pack_install() => {
                match state.desktop.review_native_language_pack_install(&path) {
                    Ok(review) => {
                        let preview = review.preview.clone();
                        state.language_pack_preview.review = Some(review);
                        Some(Ok(preview))
                    }
                    Err(_) => Some(Err(())),
                }
            }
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
    if let Some(outcome) = &preview.install_outcome {
        let message = match outcome {
            Ok(()) => "settings.nativeLanguagePackInstallSuccess",
            Err(InstallError::AlreadyInstalled) => "settings.nativeLanguagePackAlreadyInstalled",
            Err(_) => "settings.nativeLanguagePackInstallFailed",
        };
        body = body.child(text(t(message)).key("native-language-pack-install-outcome").role("status").wrap());
    }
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
