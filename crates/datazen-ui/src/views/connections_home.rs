//! The connections home (A1), aligned with the React ConnectionWorkspaceHome:
//! a centered content column, a hero with live counts and engine badges, a
//! header row with filter / import / new-connection actions, the bordered
//! card list with status pills and connect buttons, show-all paging, a recent
//! queries section, an MCP promo bar and shortcut hints. Zero connections
//! renders the centered empty state. Import and the connection form ride the
//! root modal layer (`views/modals.rs`); interaction keys/tests are preserved.

pub(super) mod cards;
mod landing;
mod recent;
use super::home::home_hero::{self, HomeHeroVm};
use super::*;
use crate::database_types::canonical_db_type;
use crate::i18n::t;
use crate::ui::layout;
use crate::ui::typography;
use crate::ui::typography::styled_text;
use landing::landing;
pub(super) use recent::recent_queries_card;

use crate::icons::{ICON_CONNECTIONS, ICON_DOWNLOAD, ICON_PLUS};
use crate::state_def::AppState;
use crate::ui::dialog::focused_enter;
use datazen_ui_api::ConnectionProfile;
use rune::tok;
use rune::{col, icon, row, Align, Color, El, TextStyle};

use crate::ui::palette;

fn import_control(el: El) -> El {
    focused_enter(
        el.key("import-connections")
            .role("button")
            .focusable(true)
            .on_press(AppState::open_import_dialog),
        "import-connections".to_owned(),
        |state: &mut AppState, _| state.open_import_dialog(),
    )
}

/// The connections page body: banners, and the centered empty state or the
/// landing. The connection form and import dialogs ride the root modal layer
/// (`views/modals.rs`).
pub fn connections_home(state: &AppState, theme: tok::Theme, dark: bool) -> El {
    // React state 3b: a driver-claimed connection home takes the whole surface.
    // The host only sets the slot for a live session (React's "no context → no
    // takeover" case), so its presence is the context gate.
    let body = if state.home_slot.is_some() {
        kv_connection_home(state, theme, dark)
    } else {
        let connections = state.visible_connections();
        if connections.is_empty() && state.tabs.tabs().is_empty() {
            empty_page(state, theme, dark)
        } else {
            landing(state, theme, dark, connections)
        }
    };

    super::connection_open_view::compose_home(state, dark, body)
}

/// The honest banners the connections page shows over either body: the
/// desktop adapter's failure sentence and an open job in flight.
pub(super) fn banners(state: &AppState, theme: tok::Theme) -> Vec<El> {
    let mut found = Vec::new();
    if state.failed_connection_open.is_none() {
        if let Some(message) = &state.desktop_error {
            found.push(
                layout::full_row("desktop-adapter-banner")
                    .min_h(30.0)
                    .px(12.0)
                    .py(6.0)
                    .gap(8.0)
                    .center_y()
                    .radius(8.0)
                    .fill(palette::warning_banner_fill(false))
                    .child(
                        typography::label(theme, message.clone())
                            .key("desktop-adapter-message")
                            .w_full(),
                    ),
            );
        }
    }
    if state.connect_loading.is_some() && !super::connection_open_view::shows_connecting_open(state)
    {
        found.push(
            layout::full_row("connect-loading-row")
                .h(30.0)
                .px(12.0)
                .center_y()
                .radius(8.0)
                .fill(theme.control_track)
                .child(
                    typography::secondary_label(theme, t("conn.connecting")).key("connect-loading"),
                ),
        );
    }
    found
}

/// React State 1: center exactly one localized empty-state message and its
/// two real connection actions in the available client area.
pub(super) fn empty_page(state: &AppState, theme: tok::Theme, dark: bool) -> El {
    let colors = crate::ui::theme::colors(dark);
    let import_label = t("common.importConnections");
    let create_label = t("main.createFirst");
    let button_font = TextStyle::new(13.0, 600.0).lh(19.5);
    let focus = colors.accent.alpha(0.60);
    let mut page = layout::pane("connection-list").px(24.0).center();
    for banner in banners(state, theme) {
        page = page.child(banner.mb(12.0));
    }
    page.child(react_key("connection-workspace-home")).child(
        col()
            .key("connections-empty")
            // Equal-viewport captures place the Native center 8pt below React.
            .offset(0.0, -8.0)
            .w_full()
            .max_w(384.0)
            .items_center()
            .child(
                row()
                    .key("connections-empty-icon")
                    .size(48.0, 48.0)
                    .radius(16.0)
                    .mb(16.0)
                    .center()
                    .fill(empty_icon_fill(dark, colors.accent))
                    .child(icon(&ICON_CONNECTIONS, 24.0).color(colors.accent)),
            )
            .child(react_key("connections-empty-title"))
            .child(
                styled_text(t("main.noConnections"), typography::BODY_MEDIUM, colors.fg)
                    .key("home-empty-title-i18n"),
            )
            .child(react_key("connections-empty-hint"))
            .child(
                styled_text(
                    t("connWin.home.emptyNoConnectionsHint"),
                    typography::SMALL,
                    colors.fg_muted,
                )
                .key("home-empty-hint-i18n")
                .mt(6.0)
                .w_full()
                .wrap()
                .align(Align::Center),
            )
            // Legacy React probe aliases do not occupy a gap inside buttons.
            .child(react_key("import-connections-button"))
            .child(react_key("new-connection-button"))
            .child(
                layout::full_row("connections-empty-actions")
                    .min_h(36.0)
                    .mt(16.0)
                    .gap(8.0)
                    .flex_wrap()
                    .justify_center()
                    .center_y()
                    .child(import_control(
                        row()
                            .label(import_label)
                            .focus_ring(2.0, 0.0, focus)
                            .h(36.0)
                            .px(18.0)
                            .gap(8.0)
                            .center()
                            .radius(crate::ui::BUTTON_RADIUS)
                            .hover(colors.surface_raised)
                            .child(icon(&ICON_DOWNLOAD, 16.0).color(colors.fg_secondary))
                            .child(styled_text(import_label, button_font, colors.fg_secondary)),
                    ))
                    .child(
                        crate::ui::button::action("connections-create-first", create_label)
                            .focus_ring(2.0, 0.0, focus)
                            .h(36.0)
                            .px(18.0)
                            .gap(8.0)
                            .center()
                            .radius(crate::ui::BUTTON_RADIUS)
                            .fill(colors.accent)
                            .hover(colors.accent_hover)
                            .shadow(1.0, 2.0, Color::BLACK.alpha(0.10))
                            .child(icon(&ICON_PLUS, 16.0).color(colors.on_accent))
                            .child(
                                styled_text(create_label, button_font, colors.on_accent)
                                    .key("home-create-first-i18n"),
                            )
                            .on_press(AppState::open_connection_dialog),
                    ),
            ),
    )
}

/// The original `bg-accent/10` composited on the fixed home surface.
/// Pin the painted flat colors because Blink and Rune quantize alpha differently.
fn empty_icon_fill(dark: bool, accent: Color) -> Color {
    let painted = if dark { "#11202a" } else { "#e5f2fa" };
    rune::color::hex(painted).unwrap_or(accent.alpha(0.10))
}

/// A1 hero: title, live counts and the engine badge cluster (React HomeHero).
pub(super) fn home_hero(
    state: &AppState,
    theme: tok::Theme,
    dark: bool,
    connections: &[ConnectionProfile],
    parity_layout: bool,
) -> El {
    let mut seen = std::collections::HashSet::new();
    let engines: Vec<String> = connections
        .iter()
        .map(|profile| canonical_db_type(&profile.engine))
        .filter(|engine| seen.insert(engine.clone()))
        .collect();
    // Match React's distinct nonempty group labels among saved connections,
    // not the navigator's folder inventory (which can include empty folders).
    let group_count = state
        .native_folders
        .view
        .as_ref()
        // Never assign saved groups to fallback demo rows.
        .filter(|_| state.desktop_connections.is_some())
        .map_or(0, |view| {
            use std::collections::HashSet;
            let saved_ids: HashSet<_> = connections
                .iter()
                .map(|profile| profile.id.as_str())
                .collect();
            view.memberships
                .iter()
                .filter(|(id, group)| saved_ids.contains(id.as_str()) && !group.is_empty())
                .map(|(_, group)| group.as_str())
                .collect::<HashSet<_>>()
                .len()
        });
    let vm = HomeHeroVm {
        connection_count: connections.len(),
        group_count,
        db_types: engines,
    };
    home_hero::render(&vm, theme, dark, parity_layout)
}

pub use crate::database_types::engine_label;

#[cfg(test)]
mod tests;
