
use crate::ui::prelude::*;
use std::rc::Rc;

use crate::ui::badge::Badge;
use crate::ui::copyable::CopyableError;
use crate::ui::dialog::{focused_enter, Dialog};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InstallStep {
    Select,
    Review,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LanguagePackManifest {
    pub code: String,
    pub label: String,
    pub version: String,
    pub author: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LanguagePackDomainStat {
    pub domain: String,
    pub message_count: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LanguagePackPreview {
    pub pick_token: String,
    pub package_label: String,
    pub manifest: LanguagePackManifest,
    pub message_count: u32,
    pub domains: Vec<LanguagePackDomainStat>,
}

#[derive(Clone, Default)]
pub struct InstallLanguagePackDialogState {
    pub step: InstallStep,
    pub pick_token: Option<String>,
    pub package_label: String,
    pub preview: Option<LanguagePackPreview>,
    pub inspecting: bool,
    pub installing: bool,
    pub error: Option<String>,
}

impl Default for InstallStep {
    fn default() -> Self {
        Self::Select
    }
}

impl InstallLanguagePackDialogState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn back_to_select(&mut self) {
        self.step = InstallStep::Select;
        self.pick_token = None;
        self.package_label.clear();
        self.preview = None;
        self.error = None;
    }

    pub fn begin_pick(&mut self) -> bool {
        if self.inspecting || self.installing {
            return false;
        }
        self.inspecting = true;
        self.error = None;
        true
    }

    pub fn note_pick(&mut self, picked: Option<LanguagePackPreview>) {
        self.inspecting = false;
        let Some(picked) = picked else { return };
        self.pick_token = Some(picked.pick_token.clone());
        self.package_label = picked.package_label.clone();
        self.preview = Some(picked);
        self.step = InstallStep::Review;
    }

    pub fn note_pick_error(&mut self, message: String) {
        self.inspecting = false;
        self.pick_token = None;
        self.package_label.clear();
        self.preview = None;
        self.error = Some(message);
    }

    pub fn begin_install(&mut self) -> bool {
        if self.pick_token.is_none() || self.preview.is_none() || self.installing {
            return false;
        }
        self.installing = true;
        self.error = None;
        true
    }

    pub fn note_install_ok(&mut self) {
        self.installing = false;
        self.back_to_select();
    }

    pub fn note_install_error(&mut self, message: String) {
        self.installing = false;
        self.back_to_select();
        self.error = Some(message);
    }
}

pub struct InstallLanguagePackDialog<'a, S: 'static> {
    state: &'a InstallLanguagePackDialogState,
    open: bool,
    #[cfg(any(
        test,
        all(target_os = "linux", feature = "native-settings-locale-render-witness")
    ))]
    locale_witness: Option<super::view_locale::ViewLocale<'a>>,
    on_close: Option<Action<S>>,
    on_pick: Option<Action<S>>,
    on_back: Option<Action<S>>,
    on_install: Option<Action<S>>,
}

type Action<S> = Rc<dyn Fn(&mut S, &mut Tx)>;

fn control<S: 'static>(
    k: &Kit,
    key: &str,
    label: &str,
    variant: ButtonVariant,
    disabled: bool,
    action: Option<Action<S>>,
) -> El {
    let label_text = label.to_owned();
    let mut button = button::large(label, variant)
        .disabled(disabled)
        .label_with(move |_, ink| {
            styled_text(label_text, TextStyle::new(13.0, 600.0).lh(20.0), ink)
        })
        .build_keyed(k, key)
        .h(36.0)
        .px(18.0);
    if let Some(action) = action.filter(|_| !disabled) {
        let press = action.clone();
        button = focused_enter(
            button.on_press(move |s: &mut _, tx: &mut rune::Tx| press(s, tx)),
            key.to_owned(),
            move |s, tx| action(s, tx),
        );
    }
    button
}

impl<'a, S: 'static> InstallLanguagePackDialog<'a, S> {
    pub fn new(state: &'a InstallLanguagePackDialogState, open: bool) -> Self {
        Self {
            state,
            open,
            on_close: None,
            on_pick: None,
            on_back: None,
            on_install: None,
            #[cfg(any(
                test,
                all(target_os = "linux", feature = "native-settings-locale-render-witness")
            ))]
            locale_witness: None,
        }
    }

    #[cfg(any(
        test,
        all(target_os = "linux", feature = "native-settings-locale-render-witness")
    ))]
    pub(super) fn with_locale_witness(
        mut self,
        locale: super::view_locale::ViewLocale<'a>,
    ) -> Self {
        self.locale_witness = Some(locale);
        self
    }

    crate::ui::tx_callbacks! {
        on_close()
        pub(crate) on_close_tx;

        on_pick()
        pub(crate) on_pick_tx;

        on_back()
        pub(crate) on_back_tx;

        on_install()
        pub(crate) on_install_tx;
    }

    pub fn build(self, dark: bool, layer: &mut Vec<El>) {
        if !self.open {
            return;
        }
        let appearance = crate::ui::kit::dialog_kit(dark);
        let k = &appearance;
        let state = self.state;

        let mut dialog = Dialog::new(
            "install-language-pack-dialog",
            t("settings.languagePacks.install.title"),
        )
        .open(true)
        .fit_body(400.0)
        .header_pad((21.0, 18.0))
        .body_pad((21.0, 17.0))
        .footer_pad((21.0, 12.0))
        .footer_height(61.0)
        .description(t("settings.languagePacks.install.description"));
        let caption = crate::ui::typography::SMALL;

        if let Some(preview) = state
            .preview
            .as_ref()
            .filter(|_| state.step == InstallStep::Review)
        {
            let mut review = crate::ui::layout::stack("language-pack-review", 12.0);
            review = review.child(
                crate::ui::layout::control_group("language-pack-review-head", 8.0)
                    .flex_wrap()
                    .child(
                        k.base_text(
                            preview.manifest.label.clone(),
                            crate::ui::typography::BODY_MEDIUM,
                        )
                        .key("language-pack-review-name")
                        .wrap(),
                    )
                    .child(
                        Badge::new("language-pack-review-code", &preview.manifest.code).build(dark),
                    )
                    .child(
                        Badge::new(
                            "language-pack-review-version",
                            format!("v{}", preview.manifest.version),
                        )
                        .build(dark),
                    )
                    .child(
                        k.muted_text(
                            t("settings.languagePacks.install.messages")
                                .replace("{count}", &preview.message_count.to_string()),
                            caption,
                        ),
                    ),
            );
            review.push_some(preview.manifest.author.as_ref(), |author| {
                k.muted_text(
                    t("settings.languagePacks.install.author").replace("{author}", author),
                    caption,
                )
                .wrap()
            });
            let mut domains = col().key("language-pack-review-domains").gap(6.0);
            domains = domains.child(k.muted_text(
                t("settings.languagePacks.install.domains").to_owned(),
                crate::ui::typography::SMALL_MEDIUM,
            ));
            let mut badges = row()
                .key("language-pack-review-domain-list")
                .gap(6.0)
                .flex_wrap();
            for stat in &preview.domains {
                badges = badges.child(
                    Badge::new(
                        format!("language-pack-domain-{}", stat.domain),
                        format!("{} · {}", stat.domain, stat.message_count),
                    )
                    .build(dark),
                );
            }
            domains = domains.child(badges);
            review = review.child(domains);
            review = review.child(
                k.muted_text(state.package_label.clone(), caption)
                    .wrap()
                    .key("language-pack-review-file"),
            );
            dialog = dialog.child(review);
        } else {
            let label = if state.inspecting {
                t("settings.languagePacks.install.inspecting")
            } else {
                t("settings.languagePacks.install.pick")
            };
            let mut select = col().w_full().gap(8.0).child(row().w_full().child(control(
                k,
                "language-pack-install-pick",
                label,
                ButtonVariant::Submit,
                state.inspecting || state.installing,
                self.on_pick,
            )));
            select.push_some(state.error.as_ref(), |error| {
                CopyableError::new("language-pack-install-error", error)
                    .copy_button(true)
                    .text_style(crate::ui::typography::BODY)
                    .build::<S>(k)
            });
            dialog = dialog.child(select);
        }

        if state.step == InstallStep::Review {
            dialog = dialog.footer(control(
                k,
                "language-pack-install-back",
                t("settings.languagePacks.install.back"),
                ButtonVariant::GhostMuted,
                state.installing,
                self.on_back,
            ));
            let can_install =
                state.preview.is_some() && state.pick_token.is_some() && !state.installing;
            let label = if state.installing {
                t("settings.languagePacks.install.installing")
            } else {
                t("settings.languagePacks.install.confirm")
            };
            dialog = dialog.footer(control(
                k,
                "language-pack-install-confirm",
                label,
                ButtonVariant::Submit,
                !can_install,
                self.on_install,
            ));
        } else {
            let cancel_label = t("common.cancel");
            #[cfg(any(
                test,
                all(target_os = "linux", feature = "native-settings-locale-render-witness")
            ))]
            let cancel_label = self
                .locale_witness
                .as_ref()
                .map_or(cancel_label, |locale| locale.label("common.cancel"));
            dialog = dialog.footer(control(
                k,
                "install-language-pack-cancel",
                cancel_label,
                ButtonVariant::GhostMuted,
                state.inspecting,
                self.on_close.clone(),
            ));
        }

        if let Some(on_close) = &self.on_close {
            let on_close = Rc::clone(on_close);
            dialog = dialog.on_close_tx_with_focused_enter(move |s: &mut S, tx| on_close(s, tx));
        }
        dialog.build(k, layer);
    }
}
