use super::{react_key, t, AppState};
use crate::icons::ICON_CLOCK;
use rune::tok::{self, type_};
use rune::{col, icon, row, text, El, TextCase, TextStyle};

/// Recent queries entry. Only the native host exposes the persisted dialog;
/// the non-data adapter retains its previous empty placeholder.
pub(in crate::views) fn recent_queries_card(state: &AppState, theme: tok::Theme) -> El {
    let available = state.desktop.supports_global_query_history();
    let mut view_all = row()
        .key("connections-recent-view-all")
        .child(react_key("view-all-history-button"))
        .h(20.0)
        .px(4.0)
        .center_y()
        .child(
            text(t("connWin.home.viewAll"))
                .key("home-recent-view-all-i18n")
                .font(type_::LABEL)
                .color(crate::ui::theme::accent(true)),
        );
    if available {
        let connected = state.connected_global_history_owner();
        view_all = view_all
            .role("button")
            .label(t("connWin.home.viewAll"))
            .focusable(true)
            .focus_ring(2.0, 0.0, crate::ui::theme::accent(true))
            .on_press(move |state: &mut AppState| {
                if let Some(owner) = connected.as_ref() {
                    state.open_connected_global_query_history(owner);
                } else {
                    state.open_global_query_history();
                }
            });
    }
    let card = col()
        .key("connections-recent-queries")
        .child(react_key("home-recent-queries-section"))
        .w_full()
        .gap(8.0)
        .child(
            row()
                .w_full()
                .h(20.0)
                .center_y()
                .child(
                    text("Recent queries")
                        .key("connections-recent-title")
                        .font(TextStyle::new(11.5, 600.0).tracking(0.7))
                        .color(theme.text_secondary)
                        .text_case(TextCase::Uppercase)
                        .grow(1.0),
                )
                .child(
                    text(t("connWin.home.recentQueries"))
                        .key("home-recent-title-i18n")
                        .font(type_::LABEL)
                        .color(theme.text_secondary),
                )
                .child(view_all),
        );
    if available {
        // This slice wires persisted history in the dialog, not Home previews.
        return card;
    }
    card.child(
        col()
            .key("connections-recent-card")
            .w_full()
            .radius(12.0)
            .fill(theme.card)
            .border(1.0, theme.card_border)
            .px(16.0)
            .py(14.0)
            .child(
                row()
                    .key("connections-recent-empty")
                    .w_full()
                    .h(40.0)
                    .gap(8.0)
                    .center()
                    .child(icon(&ICON_CLOCK, 18.0).color(theme.text_secondary))
                    .child(
                        text("No recent queries")
                            .font(type_::LABEL)
                            .color(theme.text_secondary),
                    )
                    .child(
                        text(t("connWin.home.noRecentQueries"))
                            .key("home-recent-empty-i18n")
                            .font(type_::LABEL)
                            .color(theme.text_secondary),
                    ),
            ),
    )
}
