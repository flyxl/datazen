//! The connections home (A1), aligned with the React ConnectionWorkspaceHome:
//! a centered content column, a hero with live counts and engine badges, a
//! header row with filter / import / new-connection actions, the bordered
//! card list with status pills and connect buttons, show-all paging, a recent
//! queries section, an MCP promo bar and shortcut hints. Zero connections
//! renders the centered empty state. Import and the connection form ride the
//! root modal layer (`views/modals.rs`); interaction keys/tests are preserved.

mod cards;
mod landing;
mod recent;
use super::*;
use crate::components::db_type_badge::{canonical_db_type, driver_badge};
use crate::i18n::t;
use landing::landing;
pub(super) use recent::recent_queries_card;

use crate::icons::{ICON_CONNECTIONS, ICON_DOWNLOAD, ICON_PLUS};
use crate::state_def::AppState;
use crate::ui::dialog::focused_enter;
use datazen_ui_api::ConnectionProfile;
use rune::tok::{self, type_};
use rune::{col, icon, rich, row, text, Align, Color, El, Span, TextStyle};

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
        if connections.is_empty() {
            empty_page(state, theme, dark)
        } else {
            landing(state, theme, dark, connections)
        }
    };

    super::connection_open_view::compose_home(state, dark, body)
}

/// The honest banners the connections page shows over either body: the
/// desktop adapter's failure sentence and an open job in flight.
pub(super) fn banners(state: &AppState, theme: tok::Theme, dark: bool) -> Vec<El> {
    let mut found = Vec::new();
    if state.failed_connection_open.is_none() {
        if let Some(message) = &state.desktop_error {
            found.push(
                row()
                    .key("desktop-adapter-banner")
                    .w_full()
                    .min_h(30.0)
                    .px(12.0)
                    .py(6.0)
                    .gap(8.0)
                    .center_y()
                    .radius(8.0)
                    .fill(palette::warning_banner_fill(false))
                    .child(
                        text(message.clone())
                            .key("desktop-adapter-message")
                            .font(type_::LABEL)
                            .color(theme.text)
                            .w_full(),
                    ),
            );
        }
    }
    if state.connect_loading.is_some() && !super::connection_open_view::shows_connecting_open(state)
    {
        found.push(
            row()
                .key("connect-loading-row")
                .w_full()
                .h(30.0)
                .px(12.0)
                .center_y()
                .radius(8.0)
                .fill(theme.control_track)
                .child(
                    text(t("conn.connecting"))
                        .key("connect-loading")
                        .font(type_::LABEL)
                        .color(theme.text_secondary),
                ),
        );
    }
    found
}

/// React State 1: center exactly one localized empty-state message and its
/// two real connection actions in the available client area.
fn empty_page(state: &AppState, theme: tok::Theme, dark: bool) -> El {
    let colors = crate::ui::theme::colors(dark);
    let import_label = t("common.importConnections");
    let create_label = t("main.createFirst");
    let button_font = TextStyle::new(13.0, 600.0).lh(19.5);
    let focus = colors.accent.alpha(0.60);
    let mut page = col()
        .key("connection-list")
        .grow(1.0)
        .min_h(0.0)
        .w_full()
        .px(24.0)
        .center();
    for banner in banners(state, theme, dark) {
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
                text(t("main.noConnections"))
                    .key("home-empty-title-i18n")
                    .font(TextStyle::new(14.0, 500.0).lh(20.0))
                    .color(colors.fg),
            )
            .child(react_key("connections-empty-hint"))
            .child(
                text(t("connWin.home.emptyNoConnectionsHint"))
                    .key("home-empty-hint-i18n")
                    .font(TextStyle::new(12.0, 400.0).lh(16.0))
                    .color(colors.fg_muted)
                    .mt(6.0)
                    .w_full()
                    .wrap()
                    .align(Align::Center),
            )
            // Legacy React probe aliases do not occupy a gap inside buttons.
            .child(react_key("import-connections-button"))
            .child(react_key("new-connection-button"))
            .child(
                row()
                    .key("connections-empty-actions")
                    .w_full()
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
                            .radius(9.0)
                            .hover(colors.surface_raised)
                            .child(icon(&ICON_DOWNLOAD, 16.0).color(colors.fg_secondary))
                            .child(
                                text(import_label)
                                    .font(button_font)
                                    .color(colors.fg_secondary),
                            ),
                    ))
                    .child(
                        row()
                            .key("connections-create-first")
                            .role("button")
                            .label(create_label)
                            .focusable(true)
                            .focus_ring(2.0, 0.0, focus)
                            .h(36.0)
                            .px(18.0)
                            .gap(8.0)
                            .center()
                            .radius(9.0)
                            .fill(colors.accent)
                            .hover(colors.accent_hover)
                            .shadow(1.0, 2.0, Color::BLACK.alpha(0.10))
                            .child(icon(&ICON_PLUS, 16.0).color(colors.on_accent))
                            .child(
                                text(create_label)
                                    .key("home-create-first-i18n")
                                    .font(button_font)
                                    .color(colors.on_accent),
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
    let engine_count = engines.len();
    let connection_count = connections.len();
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
    let (count_text, count_spans) =
        counts_line(connection_count, group_count, engine_count, theme.text);

    let mut hero = row()
        .key("connections-home-hero")
        .w_full()
        .items_end()
        .gap(16.0)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(4.0)
                .child(
                    text(t("connWin.home.selectConnectionTitle"))
                        .key("connections-home-title")
                        .font(if parity_layout {
                            TextStyle::new(20.0, 700.0).lh(28.0)
                        } else {
                            TextStyle::new(20.0, 700.0)
                        })
                        .color(theme.text),
                )
                .child(
                    rich(count_text, count_spans)
                        .key("connections-home-subtitle")
                        .font(if parity_layout {
                            TextStyle::new(13.0, 400.0).lh(20.0)
                        } else {
                            TextStyle::new(13.0, 400.0)
                        })
                        .color(theme.text_secondary),
                )
                .child(react_key("home-hero-subtitle")),
        );
    if !engines.is_empty() {
        hero = hero.child(badge_cluster(theme, dark, &engines));
    }
    hero
}

/// "N connections · M groups · K engine types" with the numbers bold.
fn counts_line(
    connection_count: usize,
    group_count: usize,
    engine_count: usize,
    strong: Color,
) -> (String, Vec<Span>) {
    let connection_word = t("connWin.home.hero.subtitleConnections");
    let group_word = t("connWin.home.hero.subtitleGroups");
    let engine_word = t("connWin.home.hero.subtitleTypes");
    let line = format!(
        "{connection_count} {connection_word} · {group_count} {group_word} · {engine_count} {engine_word}"
    );
    let mut spans = Vec::new();
    let sep = " · ";
    let mut cursor = 0usize;
    for (i, segment) in line.split(sep).enumerate() {
        if i > 0 {
            cursor += sep.len();
        }
        if let Some(space) = segment.find(' ') {
            spans.push(Span::new(cursor, cursor + space).bold().color(strong));
        }
        cursor += segment.len();
    }
    (line, spans)
}

/// Up to four overlapping engine badges (React's cluster).
fn badge_cluster(theme: tok::Theme, dark: bool, engines: &[String]) -> El {
    let mut cluster = row()
        .key("connections-badge-cluster")
        .items_center()
        .pb(4.0);
    for (index, engine) in engines.iter().take(4).enumerate() {
        let badge = row()
            .size(26.0, 26.0)
            .center()
            .radius(13.0)
            .fill(theme.bg)
            .ml(if index == 0 { 0.0 } else { -6.0 })
            .help(engine_label(engine))
            .child(driver_badge(
                engine,
                format!("conn-badge-{engine}"),
                22.0,
                dark,
            ));
        cluster = cluster.child(badge);
    }
    cluster
}

/// Display label for an engine id ("postgres" → "PostgreSQL").
pub fn engine_label(engine: &str) -> String {
    match engine.to_lowercase().as_str() {
        "postgres" | "postgresql" | "pg" => "PostgreSQL".into(),
        "sqlite" | "sqlite3" => "SQLite".into(),
        "mysql" => "MySQL".into(),
        "mariadb" => "MariaDB".into(),
        "mongodb" | "mongo" => "MongoDB".into(),
        "redis" => "Redis".into(),
        "sqlserver" | "mssql" => "SQL Server".into(),
        "clickhouse" => "ClickHouse".into(),
        "duckdb" => "DuckDB".into(),
        other => {
            let mut chars = other.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            }
        }
    }
}

#[cfg(test)]
mod tests;
