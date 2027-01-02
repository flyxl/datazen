//! The actual Native privilege tree, with driver-declared typed mutation
//! capabilities. Its grant form and review confirmations mount separately
//! through the selected Navigator owner; no arbitrary inline SQL surrogate.

use crate::icons::{ICON_PLUS, ICON_REFRESH};
use crate::ui::prelude::*;

mod grant_dialog;
mod grants;
mod model;

pub use grant_dialog::{grant_dialog, GrantDialogVm};
pub use model::{
    build_object_tree, build_user_tree, PrivilegeAction, PrivilegeGrantVm, PrivilegeHostPort,
    PrivilegeNode, PrivilegeVm, ViewMode,
};

use grants::privilege_tree;

/// Build the whole privilege panel.
pub fn privilege_view<S: 'static>(
    vm: &PrivilegeVm,
    privilege_options: &[datazen_ui_api::native_navigator_objects::PrivilegeGroup],
    dark: bool,
    host: &PrivilegeHostPort<S>,
) -> El {
    let k = kit(dark);
    let mut root = layout::full_column("privilege-view-root").h_full().gap(0.0);

    // Header: title, view-mode switch, grant and refresh actions.
    let by_user_active = vm.view_mode == ViewMode::ByUser;
    let mut by_user = row()
        .key("priv-mode-by-user")
        .label(t("privileges.byUser"))
        .h(24.0)
        .px(8.0)
        .center_y()
        .focusable(true)
        .fill(if by_user_active {
            k.c.text_accent
        } else {
            k.c.surface_weak
        })
        .child(
            text(t("privileges.byUser"))
                .font(k.ty.text_xsmall)
                .color(if by_user_active {
                    k.c.text_inverse
                } else {
                    k.c.text_muted
                }),
        );
    let mut by_object =
        row()
            .key("priv-mode-by-object")
            .label(t("privileges.byObject"))
            .h(24.0)
            .px(8.0)
            .center_y()
            .focusable(true)
            .fill(if by_user_active {
                k.c.surface_weak
            } else {
                k.c.text_accent
            })
            .child(text(t("privileges.byObject")).font(k.ty.text_xsmall).color(
                if by_user_active {
                    k.c.text_muted
                } else {
                    k.c.text_inverse
                },
            ));
    if let Some(on_action) = host.on_action.clone() {
        let by_user_action = on_action.clone();
        by_user = by_user.on_press(move |s: &mut S| {
            by_user_action(s, PrivilegeAction::SetViewMode(ViewMode::ByUser))
        });
        by_object = by_object.on_press(move |s: &mut S| {
            on_action(s, PrivilegeAction::SetViewMode(ViewMode::ByObject))
        });
    }
    let mut grant_button = icon(&ICON_PLUS, 14.0)
        .color(k.c.text_muted)
        .key("priv-grant-open")
        .role("button")
        .label(t("common.grantPrivileges"))
        .focusable(true);
    let mut refresh_button = icon(&ICON_REFRESH, 14.0)
        .color(k.c.text_muted)
        .key("priv-refresh")
        .role("button")
        .label(t("common.retry"))
        .focusable(true);
    if let Some(on_action) = host.on_action.clone() {
        let grant_action = on_action.clone();
        let open = move |s: &mut S, tx: &mut rune::Tx| {
            grant_action(s, PrivilegeAction::OpenGrantDialog(None));
            tx.focus("priv-grant-user", tx.by_keys());
        };
        grant_button = crate::ui::dialog::on_activate(grant_button, "priv-grant-open".into(), open);
        refresh_button =
            refresh_button.on_press(move |s: &mut S| on_action(s, PrivilegeAction::Load));
    }
    root = root.child(
        layout::full_row("priv-header")
            .h(36.0)
            .gap(8.0)
            .center_y()
            .child(typography::body(k, t("privileges.title")))
            .child(row().grow(1.0))
            .child(
                row()
                    .key("priv-mode-switch")
                    .gap(2.0)
                    .child(by_user)
                    .child(by_object),
            )
            .children((!privilege_options.is_empty()).then_some(grant_button))
            .child(refresh_button),
    );

    root.push_if(vm.loading, || {
        layout::full_row("priv-loading")
            .gap(6.0)
            .child(typography::caption(k, t("common.loading")))
    });
    if let Some(error) = &vm.error {
        root = root.child(typography::error_caption(k, error.clone()).key("priv-error"));
    }

    if !vm.loading && vm.error.is_none() {
        root = root.child(privilege_tree(vm, dark, host, vm.tree()));
    }

    root
}
