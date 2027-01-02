use crate::ui::prelude::*;
use std::rc::Rc;

use datazen_ui_api::{NativeLanguagePackInstallError, NativeLanguagePackInstallReview};
use rune::FileDialogOptions;

use super::general_is_active;
use crate::ui::{dialog::focused_enter, kit::kit};
use crate::views::settings::install_language_pack_dialog::{
    InstallLanguagePackDialog, InstallLanguagePackDialogState, LanguagePackDomainStat,
    LanguagePackManifest, LanguagePackPreview,
};
use crate::AppState;

const ENTRY: &str = "native-language-pack-preview-pick";
const PICK: &str = "language-pack-install-pick";
const BACK: &str = "language-pack-install-back";

#[derive(Default)]
pub(super) struct Slot {
    owner: Option<Rc<()>>,
    form: InstallLanguagePackDialogState,
}

impl Slot {
    pub(super) fn is_open(&self) -> bool {
        self.owner.is_some()
    }
}

fn owned(state: &AppState, owner: &Rc<()>) -> bool {
    general_is_active(state)
        && state.desktop.supports_native_language_pack_install()
        && state
            .settings.language_pack_preview
            .install
            .owner
            .as_ref()
            .is_some_and(|current| Rc::ptr_eq(current, owner))
}

pub(super) fn entry(dark: bool) -> El {
    let k = kit(dark);
    let control = crate::ui::button::regular(
        t("settings.languagePacks.install.button"),
        ButtonVariant::Submit,
    )
    .on_press(open)
    .build_keyed(k, ENTRY);
    focused_enter(control, ENTRY.to_owned(), |state, _| open(state))
}

fn open(state: &mut AppState) {
    let flow = &mut state.settings.language_pack_preview;
    if flow.install.owner.is_some() || flow.removal.pending.is_some() {
        return;
    }
    flow.install = Slot {
        owner: Some(Rc::new(())),
        form: Default::default(),
    };
}

pub(super) fn retire(state: &mut AppState) {
    let slot = std::mem::take(&mut state.settings.language_pack_preview.install);
    if let Some(token) = slot.form.pick_token {
        state.desktop.cancel_native_language_pack_install(&token);
    }
}

fn close(state: &mut AppState, owner: &Rc<()>, tx: &mut Tx) {
    if owned(state, owner) && !state.settings.language_pack_preview.install.form.installing {
        retire(state);
        tx.focus(ENTRY, tx.by_keys() || tx.focus_visible());
    }
}

fn preview(review: NativeLanguagePackInstallReview, package_label: String) -> LanguagePackPreview {
    let data = review.preview;
    LanguagePackPreview {
        pick_token: review.token,
        package_label,
        manifest: LanguagePackManifest {
            code: data.code,
            label: data.label,
            version: data.version,
            author: data.author,
        },
        message_count: u32::try_from(data.messages).unwrap_or(u32::MAX),
        domains: data
            .domains
            .into_iter()
            .map(|(domain, count)| LanguagePackDomainStat {
                domain,
                message_count: u32::try_from(count).unwrap_or(u32::MAX),
            })
            .collect(),
    }
}

fn choose(state: &mut AppState, owner: &Rc<()>, tx: &mut Tx) {
    if !owned(state, owner) {
        return;
    }
    let form = &mut state.settings.language_pack_preview.install.form;
    if form.pick_token.is_some() || !form.begin_pick() {
        return;
    }
    let owner = owner.clone();
    let options = FileDialogOptions {
        title: crate::i18n::with_language(state.builtin_language(), || {
            t("settings.languagePacks.install.pick").to_owned()
        }),
        ..Default::default()
    }
    .filter("ZIP", &["zip"]);
    tx.open_file(options, move |state: &mut AppState, answer, tx| {
        if !owned(state, &owner) || !state.settings.language_pack_preview.install.form.inspecting {
            return;
        }
        let result = match answer {
            Ok(None) => Ok(None),
            Ok(Some(path)) => {
                let label = path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default();
                state
                    .desktop
                    .review_native_language_pack_install(&path)
                    .map(|review| Some(preview(review, label)))
            }
            Err(_) => Err(NativeLanguagePackInstallError::Unreadable),
        };
        let focus = if matches!(&result, Ok(Some(_))) {
            BACK
        } else {
            PICK
        };
        let language = state.builtin_language();
        let form = &mut state.settings.language_pack_preview.install.form;
        match result {
            Ok(picked) => form.note_pick(picked),
            Err(_) => form.note_pick_error(crate::i18n::with_language(language, || {
                t("settings.nativeLanguagePackPreviewBad").to_owned()
            })),
        }
        tx.focus(focus, tx.by_keys() || tx.focus_visible());
    });
}

fn back(state: &mut AppState, owner: &Rc<()>, token: &str, tx: &mut Tx) {
    if !owned(state, owner) {
        return;
    }
    let form = &mut state.settings.language_pack_preview.install.form;
    if !form.installing && form.pick_token.as_deref() == Some(token) {
        form.back_to_select();
        state.desktop.cancel_native_language_pack_install(token);
        tx.focus(PICK, tx.by_keys() || tx.focus_visible());
    }
}

fn confirm(state: &mut AppState, owner: &Rc<()>, token: &str, tx: &mut Tx) {
    if !owned(state, owner) {
        return;
    }
    let form = &mut state.settings.language_pack_preview.install.form;
    if form.pick_token.as_deref() != Some(token) || !form.begin_install() {
        return;
    }
    match state.desktop.confirm_native_language_pack_install(token) {
        Ok(_) => {
            state.settings.language_pack_preview.install = Slot::default();
            state.settings.installed_language_packs =
                Some(state.desktop.read_native_installed_language_packs());
            tx.focus(ENTRY, tx.by_keys() || tx.focus_visible());
        }
        Err(error) => {
            let message = match error {
                NativeLanguagePackInstallError::AlreadyInstalled => {
                    "settings.nativeLanguagePackAlreadyInstalled"
                }
                _ => "settings.nativeLanguagePackInstallFailed",
            };
            state.desktop.cancel_native_language_pack_install(token);
            let error =
                crate::i18n::with_language(state.builtin_language(), || t(message).to_owned());
            state
                .settings.language_pack_preview
                .install
                .form
                .note_install_error(error);
            tx.focus(PICK, tx.by_keys() || tx.focus_visible());
        }
    }
}

pub(super) fn mount(
    state: &AppState,
    dark: bool,
    layer: &mut Vec<El>,
    #[cfg(all(target_os = "linux", feature = "native-settings-locale-render-witness"))]
    witness: super::super::view_locale::ViewLocale<'_>,
) {
    let slot = &state.settings.language_pack_preview.install;
    let Some(owner) = slot.owner.as_ref().filter(|owner| owned(state, owner)) else {
        return;
    };
    let for_close = owner.clone();
    let for_pick = owner.clone();
    let mut dialog = InstallLanguagePackDialog::new(&slot.form, true)
        .on_close_tx(move |state, tx| close(state, &for_close, tx))
        .on_pick_tx(move |state, tx| choose(state, &for_pick, tx));
    if let Some(token) = &slot.form.pick_token {
        let for_back = owner.clone();
        let for_install = owner.clone();
        let back_token = token.clone();
        let install_token = token.clone();
        dialog = dialog
            .on_back_tx(move |state, tx| back(state, &for_back, &back_token, tx))
            .on_install_tx(move |state, tx| confirm(state, &for_install, &install_token, tx));
    }
    #[cfg(all(target_os = "linux", feature = "native-settings-locale-render-witness"))]
    let dialog = dialog.with_locale_witness(witness);
    dialog.build(dark, layer);
}
