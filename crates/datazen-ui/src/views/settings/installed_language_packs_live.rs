use datazen_ui_api::{NativeInstalledLanguagePacksError as Error, NativeLanguagePackPreview};
use rune::tok::{self, type_};
use rune::{col, row, text, El, FileDialogOptions, Tx};
use std::{rc::Rc, sync::Arc};

use crate::{
    hooks::use_i18n::UseI18n,
    i18n::t,
    ui::badge::{Badge, BadgeTone},
    AppState,
};

mod install;
mod remove;
pub(crate) use remove::poll_removal_hint;

pub(super) fn view(state: &AppState, theme: tok::Theme, dark: bool, layer: &mut Vec<El>) -> El {
    let mut body = col();
    let Some(result) = state.installed_language_packs.as_ref() else {
        return body;
    };
    if matches!(result, Err(Error::Unsupported)) {
        return body;
    }
    let note = |key: &str, msg: &str| {
        text(t(msg).to_owned())
            .key(key.to_owned())
            .role("status")
            .font(type_::LABEL)
            .color(theme.text_secondary)
            .w_full()
            .wrap()
    };
    let k = crate::ui::kit::kit(dark);
    let can_install = state.desktop.supports_native_language_pack_install();
    body = body
        .key("settings-installed-language-packs")
        .w_full()
        .gap(16.0)
        .child(
            super::settings_ui::section_title(
                k,
                layer,
                "settings-language-packs-title".to_owned(),
                t("settings.languagePacks.title"),
                Some(t("settings.languagePacks.subtitle")),
            )
            .help(t("settings.languagePacks.subtitle")),
        );

    // The real Install button must stay above the list even when many packs are
    // installed (or the list is unreadable). Never fabricate it for other hosts.
    if can_install {
        let empty = matches!(result, Ok(rows) if rows.is_empty());
        let hint = empty.then(|| t("settings.languagePacks.emptyHint"));
        let install_scope = t("settings.nativeLanguagePackInstallScope");
        let action = row().w_full().child(
            install::entry(dark)
                .description(install_scope)
                .help(install_scope),
        );
        let installed = super::settings_ui::setting_row(
            k,
            layer,
            "settings-language-packs-installed".to_owned(),
            t("settings.languagePacks.installed"),
            hint,
            action,
        );
        body = body.child(if let Some(hint) = hint {
            installed.help(hint)
        } else {
            installed
        });
    }
    match result {
        Ok(rows) => {
            if !can_install {
                body = body.child(note(
                    "settings-installed-languages-readonly",
                    "settings.nativeInstalledLanguagePacksReadOnly",
                ));
                if rows.is_empty() {
                    body = body.child(note(
                        "settings-installed-languages-empty",
                        "settings.languagePacks.emptyHint",
                    ));
                }
            }
            let supported = state.desktop.supports_native_installed_language_samples();
            let i18n = UseI18n::new();
            let active = state.desktop.native_active_custom_language();
            let mut list = col()
                .key("language-pack-list")
                .w_full()
                .radius(k.radius.md)
                .border(1.0, k.c.border_base);
            for (index, pack) in rows.iter().enumerate() {
                let code = pack.code.clone();
                let label = pack.label.clone();
                let count = i18n.t_with_params(
                    "settings.languagePacks.messageCount",
                    &[("count", &pack.message_count.to_string())],
                );
                let detail = match &pack.author {
                    Some(author) => format!("{count} · {author}"),
                    None => count,
                };
                let is_active = active
                    .as_ref()
                    .is_some_and(|active| active.code == pack.code);
                let mut head = row()
                    .gap(8.0)
                    .flex_wrap()
                    .center_y()
                    .child(
                        text(pack.label.clone())
                            .key(format!("settings-installed-language-{}", pack.code))
                            .font(type_::LABEL)
                            .color(theme.text)
                            .wrap(),
                    )
                    .child(
                        Badge::new(
                            format!("language-pack-code-{}", pack.code),
                            pack.code.clone(),
                        )
                        .build(dark),
                    )
                    .child(
                        Badge::new(
                            format!("language-pack-version-{}", pack.code),
                            format!("v{}", pack.version),
                        )
                        .build(dark),
                    );
                if is_active {
                    head = head.child(
                        Badge::new(
                            format!("language-pack-active-{}", pack.code),
                            t("settings.languagePacks.inUse"),
                        )
                        .tone(BadgeTone::Accent)
                        .build(dark),
                    );
                }
                let meta = col().gap(2.0).grow(1.0).min_w(0.0).child(head).child(
                    text(detail)
                        .key(format!("settings-installed-language-details-{}", pack.code))
                        .font(rune::TextStyle::new(12.0, 400.0))
                        .color(theme.text_secondary)
                        .wrap(),
                );
                let mut item = row()
                    .key(format!("language-pack-row-{}", pack.code))
                    .w_full()
                    .gap(12.0)
                    .px(12.0)
                    .py(8.0)
                    .center_y()
                    .flex_wrap()
                    .child(meta);
                if index > 0 {
                    item = item.border_sides([1.0, 0.0, 0.0, 0.0], k.c.border_base);
                }
                if supported {
                    item = item.child(
                        rune_kit::Button::new(t("settings.nativeLanguageSample"))
                            .variant(rune_kit::ButtonVariant::Neutral)
                            .on_press(move |s: &mut AppState| sample(s, &code, &label))
                            .build(crate::ui::kit::kit(dark))
                            .label(format!(
                                "{}: {}",
                                t("settings.nativeLanguageSample"),
                                pack.label
                            ))
                            .key(format!("native-language-sample-{}", pack.code)),
                    );
                }
                if pack.removal_revision.is_some() {
                    item = item.child(remove::row_action(pack, is_active, dark));
                }
                list = list.child(item);
            }
            if !rows.is_empty() {
                body = body.child(list);
            }
            if let Some(result) = &state.language_pack_preview.installed_sample {
                body = body.child(match result {
                    Ok(pack) => {
                        let fallback = state.builtin_language();
                        let mut panel = col()
                            .key("native-language-sample-result")
                            .w_full()
                            .gap(6.0)
                            .child(note(
                                "native-language-sample-only",
                                "settings.nativeLanguageSampleOnly",
                            ))
                            .child(
                                text(pack.label.clone())
                                    .font(type_::LABEL)
                                    .color(theme.text)
                                    .wrap(),
                            );
                        for (key, id) in [("common.cancel", "cancel"), ("common.save", "save")] {
                            panel = panel.child(
                                text(
                                    crate::i18n::translate_for_view(
                                        Some(pack.as_ref()),
                                        fallback,
                                        key,
                                    )
                                    .to_owned(),
                                )
                                .key(format!("native-language-sample-text-{id}"))
                                .font(type_::LABEL)
                                .color(theme.text)
                                .wrap(),
                            );
                        }
                        panel
                    }
                    Err(()) => note(
                        "native-language-sample-error",
                        "settings.nativeLanguageSampleError",
                    ),
                });
            }
        }
        Err(Error::InvalidInstalledPack) => {
            body = body.child(note(
                "settings-installed-languages-error",
                "settings.nativeInstalledLanguagePacksInvalid",
            ));
        }
        Err(Error::UnreadableDirectory) => {
            body = body.child(note(
                "settings-installed-languages-error",
                "settings.nativeInstalledLanguagePacksUnreadable",
            ));
        }
        Err(Error::Unsupported) => {}
    }
    if !can_install && state.desktop.supports_native_language_pack_preview() {
        body = body.child(preview_panel(state, dark));
    }
    if state.language_pack_preview.removal.pending.is_none() {
        if let Some(error) = state.language_pack_preview.removal.error {
            body = body.child(remove::error_notice(
                "language-pack-card-error",
                error,
                dark,
            ));
        }
    }
    body
}

#[derive(Default)]
pub(crate) struct PreviewState {
    installed_sample: Option<Result<Arc<datazen_ui_api::LanguagePackMessages>, ()>>,
    pending: Option<Rc<()>>,
    result: Option<Result<NativeLanguagePackPreview, ()>>,
    install: install::Slot,
    removal: remove::RemovalState,
}

fn general_is_active(state: &AppState) -> bool {
    state.active == crate::types::Section::Settings && state.settings_section() == "general"
}

fn sample(state: &mut AppState, code: &str, label: &str) {
    if !general_is_active(state)
        || !state.desktop.supports_native_installed_language_samples()
        || !state.installed_language_packs.as_ref().is_some_and(|rows| {
            rows.as_ref()
                .is_ok_and(|rows| rows.iter().any(|p| p.code == code && p.label == label))
        })
    {
        return;
    }
    // Revalidate against this exact row. If it equals the already restored
    // snapshot, keep the immutable Arc rather than a separate renderer copy.
    state.language_pack_preview.installed_sample = Some(
        state
            .desktop
            .read_native_language_pack_messages(code)
            .ok()
            .filter(|pack| pack.code == code && pack.label == label)
            .map(|current| {
                state
                    .desktop
                    .native_active_custom_language()
                    .filter(|active| active.as_ref() == &current)
                    .unwrap_or_else(|| Arc::new(current))
            })
            .ok_or(()),
    );
}

pub(crate) fn retire_preview(state: &mut AppState) {
    install::retire(state);
    state.language_pack_preview = Default::default();
}

pub(super) fn mount_reviews(
    state: &AppState,
    dark: bool,
    layer: &mut Vec<El>,
    #[cfg(all(target_os = "linux", feature = "native-settings-locale-render-witness"))]
    witness: super::view_locale::ViewLocale<'_>,
) {
    remove::mount(state, dark, layer);
    #[cfg(all(target_os = "linux", feature = "native-settings-locale-render-witness"))]
    install::mount(state, dark, layer, witness);
    #[cfg(not(all(target_os = "linux", feature = "native-settings-locale-render-witness")))]
    install::mount(state, dark, layer);
}

fn open_preview(state: &mut AppState, tx: &mut Tx) {
    if !general_is_active(state)
        || !state.desktop.supports_native_language_pack_preview()
        || state.language_pack_preview.pending.is_some()
        || state.language_pack_preview.removal.pending.is_some()
    {
        return;
    }
    let generation = Rc::new(());
    state.language_pack_preview = PreviewState {
        pending: Some(generation.clone()),
        ..Default::default()
    };
    let title = t("settings.nativeLanguagePackPreview").to_owned();
    let options = FileDialogOptions {
        title,
        ..Default::default()
    }
    .filter("ZIP", &["zip"]);
    tx.open_file(options, move |state: &mut AppState, picked, _| {
        if !general_is_active(state)
            || !state
                .language_pack_preview
                .pending
                .as_ref()
                .is_some_and(|current| Rc::ptr_eq(current, &generation))
        {
            return;
        }
        state.language_pack_preview.pending = None;
        state.language_pack_preview.result = match picked {
            Ok(None) => None,
            Ok(Some(path)) => Some(
                state
                    .desktop
                    .preview_native_language_pack(&path)
                    .map_err(|_| ()),
            ),
            Err(_) => Some(Err(())),
        };
    });
}

fn preview_panel(state: &AppState, dark: bool) -> El {
    let preview = &state.language_pack_preview;
    let mut body = col().key("native-language-pack-preview").w_full().gap(6.0);
    if preview.pending.is_some() {
        return body.child(
            text(t("settings.nativeLanguagePackPreviewWaiting").to_owned())
                .key("native-language-pack-preview-waiting")
                .role("status"),
        );
    }
    body = body.child(
        rune_kit::Button::new(t("settings.nativeLanguagePackPreview").to_owned())
            .variant(rune_kit::ButtonVariant::Neutral)
            .on_press_tx(open_preview)
            .build(&crate::ui::kit::kit(dark))
            .key("native-language-pack-preview-pick"),
    );
    match preview.result.as_ref() {
        Some(Ok(review)) => body
            .child(
                text(t("settings.nativeLanguagePackPreviewChecked").to_owned())
                    .key("native-language-pack-preview-verified")
                    .role("status"),
            )
            .child(
                text(review.label.clone())
                    .key("native-language-pack-preview-label")
                    .w_full()
                    .wrap(),
            )
            .child(
                text(format!("{} · {}", review.code, review.version))
                    .key("native-language-pack-preview-version")
                    .w_full()
                    .wrap(),
            ),
        Some(Err(())) => body.child(
            text(t("settings.nativeLanguagePackPreviewBad").to_owned())
                .key("native-language-pack-preview-error")
                .role("status")
                .w_full()
                .wrap(),
        ),
        None => body,
    }
}
