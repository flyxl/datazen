//! The recent-history header shared by Connections and connected Home.
//! Connected preview rows are owned by the scoped real history receipt in
//! `connection_workspace_home`; no empty synthetic page or copy/rerun state.

use super::AppState;
use crate::icons::{ICON_CHEVRON_RIGHT, ICON_CLOCK};
use crate::ui::prelude::*;
use rune::icon as rune_icon;

/// Preserve the actual landing header, View All scope and unsupported empty
/// card. The connected Home adds its own real bounded preview beneath this.
pub(in crate::views) fn recent_queries_card(state: &AppState, dark: bool) -> El {
    let k = kit(dark);
    let owner = state.connected_global_history_owner();
    let supported = state.desktop.supports_global_query_history();
    let empty = owner.is_none() && !supported;
    let mut view_all =
        super::super::home::link_button("connections-recent-view-all", 4.0, k.c.text_accent)
            .gap(4.0)
            .center_y()
            .child(k.accent_text(t("connWin.home.viewAll"), k.ty.text_small))
            .child(rune_icon(&ICON_CHEVRON_RIGHT, 12.0).color(k.c.text_accent))
            .child(
                row()
                    .key("view-all-history-button")
                    .size(0.0, 0.0)
                    .a11y_hidden(),
            );
    if supported {
        view_all = view_all
            .role("button")
            .label(t("connWin.home.viewAll"))
            .focusable(true)
            .focus_ring(2.0, 0.0, crate::ui::theme::accent(dark))
            .on_press(move |state: &mut AppState| {
                if let Some(owner) = &owner {
                    state.open_connected_global_query_history(owner);
                } else {
                    state.open_global_query_history();
                }
            });
    }
    let mut section = layout::stack("connections-recent-queries", 10.0).child(
        layout::full_row("home-recent-queries-section")
            .h(20.0)
            .center_y()
            .child(
                k.muted_text(t("connWin.home.recentQueries"), k.ty.small_medium)
                    .key("connections-recent-title")
                    .grow(1.0),
            )
            .child(view_all),
    );
    section.push_if(empty, || {
        layout::full_column("connections-recent-card")
            .framed(k, 12.0, k.c.layer_02)
            .padding(16.0)
            .child(
                layout::stack("connections-recent-empty", 8.0)
                    .center()
                    .child(
                        rune_icon(&ICON_CLOCK, 24.0)
                            .color(k.c.text_muted)
                            .opacity(0.4),
                    )
                    .child(
                        typography::secondary(k, t("connWin.home.noRecentQueries"))
                            .key("home-recent-empty-i18n"),
                    ),
            )
    });
    section
}
