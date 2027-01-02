
use crate::state_def::AppState;
use crate::ui::badge::Badge;
use crate::ui::copyable::CopyableError;
use crate::ui::dialog::Dialog;
use crate::ui::prelude::*;
use crate::views::wapps::permission_labels::wapp_permission_label;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum InstallWappStep {
    #[default]
    Select,
    Review,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WappPackageKind {
    Zip,
    Folder,
}

fn chooser_current(state: &AppState, epoch: u64) -> bool {
    state.wapp.install_wapp_open && state.wapp.install_wapp_epoch == epoch
}

pub fn install_wapp_dialog(state: &AppState, dark: bool) -> Dialog {
    let epoch = state.wapp.install_wapp_epoch;
    let k = kit(dark);
    let review =
        state.wapp.install_wapp_step == InstallWappStep::Review && state.wapp.install_wapp_preview.is_some();

    let mut dialog = Dialog::new(
        "install-wapp-dialog",
        t(if state.desktop.wapp_listing_is_read_only() {
            "extensions.native.review"
        } else {
            "extensions.install.title"
        }),
    )
    .open(true)
    .open_epoch(state.wapp.install_wapp_epoch)
    .description(t(if state.desktop.wapp_listing_is_read_only() {
        "extensions.native.reviewScope"
    } else {
        "extensions.install.description"
    }))
    .width(576.0)
    .fit()
    .body_max_height(448.0)
    .footer_height(60.0);

    if review {
        dialog = dialog.child(install_wapp_review_body(state, dark));
        dialog = dialog
            .footer(
                button::extra_large(t("extensions.install.back"), ButtonVariant::Ghost)
                    .disabled(state.wapp.install_wapp_installing)
                    .build_keyed(k, "extension-install-back")
                    .focus_highlight(k.c.hover)
                    .on_press(move |state: &mut AppState, tx: &mut Tx| {
                        if chooser_current(state, epoch)
                            && state.wapp.install_wapp_step == InstallWappStep::Review
                            && !state.wapp.install_wapp_installing
                        {
                            state.back_to_install_wapp_select();
                            tx.focus("extension-install-browse-zip", tx.by_keys());
                        }
                    }),
            )
            .footer(
                button::extra_large(
                    if state.wapp.install_wapp_installing {
                        t("extensions.install.installing")
                    } else {
                        t("extensions.install.confirm")
                    },
                    ButtonVariant::Contrast,
                )
                .disabled(
                    state
                        .wapp.install_wapp_preview
                        .as_ref()
                        .is_none_or(|p| p.pick_token.is_empty())
                        || state.wapp.install_wapp_installing,
                )
                .on_press(|state: &mut AppState| state.confirm_install_wapp())
                .build_keyed(k, "extension-install-confirm"),
            );
    } else {
        dialog = dialog.child(install_wapp_select_body(state, dark));
        dialog = dialog.footer(
            button::extra_large(t("common.cancel"), ButtonVariant::Ghost)
                .disabled(state.wapp.install_wapp_inspecting)
                .build_keyed(k, "extension-install-cancel")
                .focus_highlight(k.c.hover)
                .on_press(move |state: &mut AppState| {
                    if chooser_current(state, epoch)
                        && (state.wapp.install_wapp_step != InstallWappStep::Review
                            || state.wapp.install_wapp_preview.is_none())
                        && !state.wapp.install_wapp_inspecting
                    {
                        state.close_install_wapp_dialog();
                    }
                }),
        );
    }

    dialog.on_close(move |state: &mut AppState| {
        if chooser_current(state, epoch) {
            state.close_install_wapp_dialog();
        }
    })
}

fn install_wapp_select_body(state: &AppState, dark: bool) -> El {
    let epoch = state.wapp.install_wapp_epoch;
    let k = kit(dark);
    let mut body = layout::stack("extension-install-select", 12.0);
    body = body.child(
        text(t(if state.desktop.wapp_listing_is_read_only() {
            "extensions.native.pickZip"
        } else {
            "extensions.install.pickPrompt"
        }))
        .key("extension-install-prompt")
        .font(k.ty.text_xsmall)
        .color(k.c.text_muted)
        .wrap(),
    );
    let mut picks = layout::full_row("extension-install-picks")
        .gap(8.0)
        .flex_wrap();
    let busy = t("extensions.install.inspecting");
    picks = picks.child(
        button::extra_large(
            if state.wapp.install_wapp_inspecting {
                busy
            } else {
                t("extensions.install.browseZip")
            },
            ButtonVariant::Contrast,
        )
        .disabled(state.wapp.install_wapp_inspecting)
        .build_keyed(k, "extension-install-browse-zip")
        .focus_highlight(k.c.hover)
        .on_press(move |state: &mut AppState, tx: &mut Tx| {
            if chooser_current(state, epoch)
                && (state.wapp.install_wapp_step != InstallWappStep::Review
                    || state.wapp.install_wapp_preview.is_none())
            {
                state.begin_install_wapp_pick(WappPackageKind::Zip, tx);
            }
        }),
    );
    picks = picks.child(
        button::extra_large(
            if state.wapp.install_wapp_inspecting {
                busy
            } else {
                t("extensions.install.browseFolder")
            },
            ButtonVariant::Outline,
        )
        .disabled(state.wapp.install_wapp_inspecting || state.desktop.wapp_listing_is_read_only())
        .build_keyed(k, "extension-install-browse-folder")
        .focus_highlight(k.c.hover)
        .on_press(move |state: &mut AppState, tx: &mut Tx| {
            if chooser_current(state, epoch)
                && (state.wapp.install_wapp_step != InstallWappStep::Review
                    || state.wapp.install_wapp_preview.is_none())
            {
                state.begin_install_wapp_pick(WappPackageKind::Folder, tx);
            }
        }),
    );
    body = body.child(picks);
    body.push_some(state.wapp.install_wapp_error.clone(), |error| {
        CopyableError::new("extension-install-error", error)
            .copy_button(true)
            .build::<AppState>(k)
    });
    body
}

fn install_wapp_review_body(state: &AppState, dark: bool) -> El {
    let Some(preview) = state.wapp.install_wapp_preview.as_ref() else {
        return install_wapp_select_body(state, dark);
    };
    let k = kit(dark);
    let mut body = layout::stack("extension-install-review", 12.0);
    body = body.child(
        text(preview.label.clone())
            .key("extension-install-package-label")
            .font(k.ty.text_xsmall)
            .color(k.c.text_faint)
            .wrap(),
    );
    let version_author = match preview.author.as_deref() {
        Some(author) if !author.is_empty() => {
            format!("v{} · {}", preview.version, author)
        }
        _ => format!("v{}", preview.version),
    };
    body = body.child(
        layout::stack("extension-install-identity", 2.0)
            .child(
                text(preview.name.clone())
                    .key("extension-install-name")
                    .font(k.ty.body_medium)
                    .color(k.c.text_base)
                    .wrap(),
            )
            .child(
                text(version_author)
                    .key("extension-install-version")
                    .font(k.ty.text_xsmall)
                    .color(k.c.text_faint)
                    .wrap(),
            ),
    );
    if let Some(description) = preview.description.clone() {
        body = body.child(
            k.muted_text(description, k.ty.text_xsmall.lh(19.5))
                .key("extension-install-description")
                .wrap(),
        );
    }
    let mut permissions = layout::stack("extension-install-permissions-block", 6.0).child(
        text(t("extensions.install.permissions"))
            .key("extension-install-permissions-label")
            .font(k.ty.text_xsmall_medium)
            .color(k.c.text_muted),
    );
    let mut badges = layout::full_row("extension-install-permissions")
        .gap(4.0)
        .flex_wrap();
    if preview.permissions.is_empty() {
        badges = badges.child(
            text(t("extensions.install.noPermissions"))
                .key("extension-install-no-permissions")
                .font(k.ty.text_xsmall)
                .color(k.c.text_faint)
                .wrap(),
        );
    } else {
        for perm in &preview.permissions {
            badges = badges.child(
                Badge::new(format!("extension-install-permission-{perm}"), perm.clone())
                    .build(dark)
                    .help(wapp_permission_label(perm).unwrap_or(perm)),
            );
        }
    }
    permissions = permissions.child(badges);
    body = body.child(permissions);
    if let Some(error) = state.wapp.install_wapp_error.clone() {
        body = body.child(
            CopyableError::new("extension-install-error", error)
                .copy_button(true)
                .build::<AppState>(k),
        );
    }
    body
}
