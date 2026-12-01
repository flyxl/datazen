//! The connections home (A1), aligned with the React ConnectionWorkspaceHome:
//! a centered content column, a hero with live counts and engine badges, a
//! header row with filter / import / new-connection actions, the bordered
//! card list with status pills and connect buttons, show-all paging, a recent
//! queries section, an MCP promo bar and shortcut hints. Zero connections
//! renders the centered empty state. Import and the connection form ride the
//! root modal layer (`views/modals.rs`); interaction keys/tests are preserved.

use super::*;
use crate::i18n::t;

use crate::icons::{
    ICON_CLOCK, ICON_CONNECTIONS, ICON_DOWNLOAD, ICON_PLAY, ICON_PLUS, ICON_SEARCH,
    ICON_SPARKLES, ICON_TERMINAL,
};
use crate::state_def::AppState;
use crate::ui::field::TextField;
use datazen_ui_api::ConnectionProfile;
use rune::tok::{self, type_};
use rune::{
    col, icon, rich, row, text, Align, Color, El, ScrollSpec, Span,
    TextCase, TextStyle,
};

use crate::ui::palette;

/// How many cards render before the show-all row appears (React `COLLAPSED_COUNT`).
const COLLAPSED_COUNT: usize = 6;
/// The centered content column's width (React `max-w-5xl`).
const CONTENT_WIDTH: f32 = 1024.0;

/// The connections page body: banners, and the centered empty state or the
/// landing. The connection form and import dialogs ride the root modal layer
/// (`views/modals.rs`).
pub fn connections_home(state: &AppState, theme: tok::Theme, dark: bool) -> El {
    // React state 3b: a driver-claimed connection home takes the whole surface.
    // The host only sets the slot for a live session (React's "no context → no
    // takeover" case), so its presence is the context gate.
    if state.home_slot.is_some() {
        return kv_connection_home(state, theme, dark);
    }
    let connections = state.visible_connections();
    if connections.is_empty() {
        return empty_page(state, theme, dark);
    }
    landing(state, theme, dark, connections)
}

/// The honest banners the connections page shows over either body: the
/// desktop adapter's failure sentence and an open job in flight.
fn banners(state: &AppState, theme: tok::Theme) -> Vec<El> {
    let mut found = Vec::new();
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
    if state.connect_loading.is_some() {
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
    for banner in banners(state, theme) {
        page = page.child(banner.mb(12.0));
    }
    page.child(react_key("connection-workspace-home")).child(
        col()
            .key("connections-empty")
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
                    .child(
                        row()
                            .key("import-connections")
                            .role("button")
                            .label(import_label)
                            .focusable(true)
                            .focus_ring(2.0, 0.0, focus)
                            .h(36.0)
                            .px(18.0)
                            .gap(8.0)
                            .center()
                            .radius(9.0)
                            .hover(colors.surface_raised)
                            .child(icon(&ICON_DOWNLOAD, 16.0).color(colors.fg_secondary))
                            .child(text(import_label).font(button_font).color(colors.fg_secondary))
                            .on_press(AppState::open_import_dialog),
                    )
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

/// React State 3: the landing — hero, header row, card list, recent queries,
/// MCP promo and shortcut footer, inside a centered scroll column.
fn landing(
    state: &AppState,
    theme: tok::Theme,
    dark: bool,
    connections: Vec<ConnectionProfile>,
) -> El {
    let light_landing = !dark && state.desktop_connections.is_some() && state.connect_loading.is_none();
    let mut page = col()
        .key("connection-list")
        .grow(1.0)
        .min_h(0.0)
        .w_full()
        .px(if light_landing { 32.0 } else { 24.0 })
        .py(if light_landing { 32.0 } else { 20.0 })
        .scroll(ScrollSpec {
            stick_bottom: false,
        });
    for banner in banners(state, theme) {
        page = page.child(banner);
    }
    // The React root testid is carried by the empty and KV states only: the
    // landing already has `connection-list`, and a second `connection-*` key
    // there would be counted as a card by the legacy A1 paging probe.
    let mut content = col()
        .w_full()
        .max_w(CONTENT_WIDTH)
        .self_center()
        .gap(if light_landing { 24.0 } else { 22.0 })
        .child(home_hero(state, theme, dark, &connections, light_landing));
    let header = home_header(state, theme, dark, light_landing);
    let cards = connection_cards(state, theme, dark, &connections, light_landing);
    content = if light_landing {
        content.child(col().w_full().gap(10.0).child(header).child(cards))
    } else {
        content.child(header).child(cards)
    };
    let content = content.child(recent_queries_card(state, theme))
        .child(mcp_promo_bar(state, theme, dark))
        .children(super::home::shortcut_footer::resolved_shortcut_footer(
            dark, cfg!(target_os = "macos"), |action, _| match action {
                super::home::shortcut_footer::KeymapAction::FormatSql => state.desktop.native_format_shortcut()
                    .map(|binding| (binding, t("keymap.action.formatSql").to_owned())),
                // Never advertise the shell's New Connection chord as New Query,
                // or promise Save Query without a focused-editor command.
                _ => None,
            },
        ));
    page.child(content)
}

/// A1 hero: title, live counts and the engine badge cluster (React HomeHero).
fn home_hero(
    state: &AppState,
    theme: tok::Theme,
    dark: bool,
    connections: &[ConnectionProfile],
    light_landing: bool,
) -> El {
    let mut engines: Vec<String> = connections.iter().map(|c| c.engine.clone()).collect();
    engines.sort();
    engines.dedup();
    let engine_count = engines.len();
    let connection_count = connections.len();
    // Match React's distinct nonempty group labels among saved connections,
    // not the navigator's folder inventory (which can include empty folders).
    let group_count = state.native_folders.view.as_ref()
        // Never assign saved groups to fallback demo rows.
        .filter(|_| state.desktop_connections.is_some())
        .map_or(0, |view| {
            use std::collections::HashSet;
            let saved_ids: HashSet<_> = connections.iter().map(|profile| profile.id.as_str()).collect();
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
                        .font(if light_landing { TextStyle::new(20.0, 700.0).lh(28.0) } else { TextStyle::new(20.0, 700.0) })
                        .color(theme.text),
                )
                .child(
                    rich(count_text, count_spans)
                        .key("connections-home-subtitle")
                        .font(if light_landing { TextStyle::new(13.0, 400.0).lh(20.0) } else { TextStyle::new(13.0, 400.0) })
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
    let mut cluster = row().key("connections-badge-cluster").items_center().pb(2.0);
    for (index, engine) in engines.iter().take(4).enumerate() {
        let mut badge = engine_badge(engine, engine, theme, dark, 24.0);
        if index > 0 {
            badge = badge.ml(-6.0);
        }
        badge = badge.border(2.0, theme.bg);
        cluster = cluster.child(badge);
    }
    cluster
}

/// The header row: section label left, filter / import / new connection right.
fn home_header(state: &AppState, theme: tok::Theme, dark: bool, light_landing: bool) -> El {
    let accent = crate::ui::theme::accent(dark);
    let filter_active = !state.connection_search.text.is_empty();
    row()
        .key("connections-header")
        .w_full()
        .gap(8.0)
        .center_y()
        .flex_wrap()
        .child(
            text("Your connections")
                .key("connections-section-title")
                .font(TextStyle::new(11.5, 600.0).tracking(0.7))
                .color(theme.text_secondary)
                .text_case(TextCase::Uppercase)
                .grow(1.0),
        )
        .child({
            let field = TextField::new("home-connections-filter", &state.connection_search)
                .height(28.0)
                .placeholder(t("connWin.home.connections.filter"))
                .on_edit(|state: &mut AppState| &mut state.connection_search);
            let mut filter = if light_landing {
                row().w(224.0).h(28.0)
                    .child(field.w_full().pad_x(28.0).build(dark))
                    .child(icon(&ICON_SEARCH, 13.0).color(theme.text_secondary)
                        .absolute(9.0, 7.5).a11y_hidden())
            } else {
                row().w(220.0).h(28.0).px(9.0).gap(6.0).center_y().radius(7.0)
                    .fill(theme.card).border(1.0, theme.card_border)
                    .child(icon(&ICON_SEARCH, 13.0).color(theme.text_secondary))
                    .child(field.grow().build(dark))
            };
            if filter_active {
                let clear = row()
                    .key("home-connections-filter-clear")
                    .role("button")
                    .focusable(true)
                    .focus_ring(2.0, 0.0, accent)
                    .size(16.0, 16.0)
                    .center()
                    .label(t("connWin.home.connections.clearFilter"))
                    .on_press(|state: &mut AppState| state.connection_search.clear());
                filter = filter.child(if light_landing { clear.absolute(201.0, 6.0) } else { clear });
            }
            filter
        })
        .child(
            row()
                .key("import-connections")
                .h(28.0)
                .px(10.0)
                .gap(6.0)
                .center_y()
                .radius(7.0)
                .fill(theme.card)
                .border(1.0, theme.card_border)
                .hover(theme.hover)
                .label(t("common.importConnections"))
                // The dialog it opens must hand focus back here, so the trigger
                // has to take focus (it was pointer-only).
                .focusable(true)
                .child(icon(&ICON_DOWNLOAD, 13.0).color(theme.text_secondary))
                .child(text(t("common.importConnections")).font(type_::LABEL).color(theme.text))
                .on_press(|state: &mut AppState| state.open_import_dialog()),
        )
        .child(
            row()
                .key("connection-new")
                .h(28.0)
                .px(10.0)
                .gap(6.0)
                .center_y()
                .radius(7.0)
                .fill(accent)
                .label("New connection")
                // The dialog it opens must hand focus back here, so the trigger
                // has to take focus (it was pointer-only).
                .focusable(true)
                .child(icon(&ICON_PLUS, 13.0).color(on_accent()))
                .child(text("New connection").font(type_::LABEL).color(on_accent()))
                .on_press(|state: &mut AppState| state.open_connection_dialog()),
        )
}

/// The bordered card list: one row per connection, paged at six.
fn connection_cards(
    state: &AppState,
    theme: tok::Theme,
    dark: bool,
    connections: &[ConnectionProfile],
    light_landing: bool,
) -> El {
    let display_query = state.connection_search.display().0;
    let entered = display_query.trim();
    let needle = entered.to_lowercase();
    let matched: Vec<&ConnectionProfile> = connections
        .iter()
        .filter(|profile| {
            needle.is_empty()
                || profile.name.to_lowercase().contains(&needle)
                || profile.engine.to_lowercase().contains(&needle)
                || engine_label(&profile.engine).to_lowercase().contains(&needle)
                || profile.host.as_deref().is_some_and(|host| host.to_lowercase().contains(&needle))
                || profile.id.to_lowercase().contains(&needle)
        })
        .collect();
    let total = matched.len();
    let visible_count = if state.connections_show_all || total <= COLLAPSED_COUNT {
        total
    } else {
        COLLAPSED_COUNT
    };

    let mut section = col()
        .key("connections-cards-section")
        .w_full()
        .gap(if light_landing { 0.0 } else { 8.0 })
        .child(react_key("home-connections-section"));
    let mut cards = col()
        .key("connections-card-list")
        .w_full()
        .radius(12.0)
        .fill(theme.card)
        .border(1.0, theme.card_border)
        .clip_rounded(12.0)
        .px(if light_landing { 1.0 } else { 0.0 })
        .py(if light_landing { 1.0 } else { 0.0 });
    if total == 0 {
        cards = cards.child(no_match_state(theme, entered));
        return section.child(cards);
    }
    for (index, profile) in matched.iter().take(visible_count).enumerate() {
        let id = profile.id.clone();
        let rename_id = id.clone();
        let open = state.connection_is_open(&id);
        let mut card = row()
            .key(format!("connection-{id}"))
            .child(react_key(&format!("home-conn-card-{id}")))
            .w_full()
            .min_h(if light_landing { 64.0 } else { 62.0 })
            .px(14.0)
            .py(11.0)
            .gap(12.0)
            .center_y()
            .hover(theme.hover)
            .label(format!("Connect {}", profile.name))
            .child(engine_badge(&id, &profile.engine, theme, dark, 34.0))
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(4.0)
                    .child(
                        row()
                            .key(format!("conn-name-row-{id}"))
                            .gap(8.0)
                            .center_y()
                            .child(
                                text(profile.name.clone())
                                    .font(TextStyle::new(13.5, 600.0))
                                    .color(theme.text),
                            )
                            .child(engine_chip(&id, &profile.engine, theme)),
                    )
                    .child(
                        text(engine_label(&profile.engine))
                            .key(format!("conn-meta-{id}"))
                            .font(type_::MONO_CAPTION)
                            .color(theme.text_secondary),
                    ),
            )
            .child(status_pill(state, theme, dark, &id))
            .child(
                row()
                    .key(format!("conn-open-{id}"))
                    .child(react_key(&format!("home-conn-connect-{id}")))
                    .h(28.0)
                    .px(12.0)
                    .gap(6.0)
                    .center_y()
                    .radius(8.0)
                    .fill(if open {
                        theme.control_off
                    } else {
                        crate::ui::theme::accent(dark)
                    })
                    .border(
                        1.0,
                        if open {
                            theme.card_border
                        } else {
                            Color::TRANSPARENT
                        },
                    )
                    .child(if open {
                        col().w(0.0).h(0.0)
                    } else {
                        icon(&ICON_PLAY, 12.0).color(on_accent())
                    })
                    .child(
                        text(if open { t("connWin.home.connections.open") } else { t("connWin.home.connections.connect") })
                            .font(type_::LABEL)
                            .color(if open { theme.text } else { on_accent() }),
                    ),
            )
            .on_press(move |state: &mut AppState| state.open_connection(&id));
        if !open && state.connect_loading.is_none() && state.desktop.supports_connection_rename() {
            card = card.child(rune_kit::Button::new("Rename")
                .variant(rune_kit::ButtonVariant::Ghost)
                .on_press(move |state: &mut AppState| state.start_connection_rename(&rename_id))
                .build(crate::ui::kit::kit(dark))
                .key(format!("connection-rename-{}", profile.id)));
        }
        if index > 0 {
            card = card.border_sides([1.0, 0.0, 0.0, 0.0], theme.separator);
        }
        cards = cards.child(card);
    }
    section = section.child(cards);
    if total > COLLAPSED_COUNT || state.connections_show_all {
        section = section.child(paging_row(state, theme, visible_count, total, light_landing));
    }
    section
}

/// "Showing X of Y · Show all" (React's paging row).
fn paging_row(state: &AppState, theme: tok::Theme, visible_count: usize, total: usize, light_landing: bool) -> El {
    let show_all_label = if state.connections_show_all {
        t("connWin.home.connections.showLess").to_owned()
    } else {
        t("connWin.home.connections.showAll").replace("{count}", &total.to_string())
    };
    row()
        .key("connections-paging")
        .mt(if light_landing { 10.0 } else { 0.0 })
        .w_full()
        .px(2.0)
        .h(if light_landing { 16.0 } else { 24.0 })
        .gap(8.0)
        .center_y()
        .child(
            text(
                t("connWin.home.connections.showing")
                    .replace("{visible}", &visible_count.to_string())
                    .replace("{total}", &total.to_string()),
            )
                .key("connections-showing")
                .font(type_::LABEL)
                .color(theme.text_secondary),
        )
        .child(col().grow(1.0))
        .child(
            row()
                .key("connections-show-all")
                .role("button")
                .focusable(true)
                .focus_ring(2.0, 0.0, theme.text_secondary)
                .child(react_key("home-connections-show-all"))
                .h(if light_landing { 16.0 } else { 22.0 })
                .px(if light_landing { 0.0 } else { 8.0 })
                .center_y()
                .radius(6.0)
                .hover(theme.hover)
                .label(show_all_label.clone())
                .child(
                    text(show_all_label)
                        .font(type_::LABEL)
                        .color(crate::ui::theme::accent(true)),
                )
                .on_press(|state: &mut AppState| {
                    state.connections_show_all = !state.connections_show_all;
                }),
        )
}

/// The filter matched nothing: the card list shows the search's empty state.
fn no_match_state(theme: tok::Theme, needle: &str) -> El {
    col()
        .key("connections-no-match")
        .child(react_key("home-connections-no-match"))
        .w_full()
        .py(28.0)
        .gap(6.0)
        .center()
        .child(icon(&ICON_SEARCH, 20.0).color(theme.text_secondary))
        .child(
            text(t("connWin.home.connections.noMatch").replace("{query}", needle))
                .font(type_::LABEL)
                .color(theme.text_secondary),
        )
        .child(
            text(t("common.importConnections"))
                .font(type_::LABEL)
                .color(theme.text_secondary),
        )
}

/// Recent queries entry. Only the native host exposes the persisted dialog;
/// the non-data adapter retains its previous empty placeholder.
fn recent_queries_card(state: &AppState, theme: tok::Theme) -> El {
    let available = state.desktop.supports_global_query_history();
    let mut view_all = row()
        .key("connections-recent-view-all")
        .child(react_key("view-all-history-button"))
        .h(20.0)
        .px(4.0)
        .center_y()
        .child(text(t("connWin.home.viewAll")).key("home-recent-view-all-i18n")
            .font(type_::LABEL).color(crate::ui::theme::accent(true)));
    if available {
        view_all = view_all.role("button").label(t("connWin.home.viewAll"))
            .focusable(true).focus_ring(2.0, 0.0, crate::ui::theme::accent(true))
            .on_press(AppState::open_global_query_history);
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

/// MCP promo bar, layout-aligned with React's McpPromoBar.
fn mcp_promo_bar(state: &AppState, theme: tok::Theme, dark: bool) -> El {
    let accent = crate::ui::theme::accent(dark);
    // React's `formatMcpCliCommand` default is `datazen --mcp`.
    let command = "datazen --mcp";
    row()
        .key("home-mcp-promo-bar")
        .w_full()
        .gap(12.0)
        .center_y()
        .radius(12.0)
        .fill(theme.card)
        .border(1.0, theme.card_border)
        .px(14.0)
        .py(10.0)
        .child(
            row()
                .size(32.0, 32.0)
                .radius(8.0)
                .center()
                .fill(palette::accent_tint_fill(dark))
                .child(icon(&ICON_SPARKLES, 16.0).color(accent)),
        )
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text("DataZen MCP Server")
                        .font(TextStyle::new(13.0, 600.0))
                        .color(theme.text),
                )
                .child(
                    text("Connect AI agents to your local databases via MCP.")
                        .font(type_::LABEL)
                        .color(theme.text_secondary)
                        .wrap()
                        .max_lines(2),
                )
                .child(
                    text(t("connWin.home.mcp.shortDesc"))
                        .key("home-mcp-desc-i18n")
                        .font(type_::LABEL)
                        .color(theme.text_secondary)
                        .wrap()
                        .max_lines(2),
                ),
        )
        .child(
            row()
                .h(30.0)
                .max_w(360.0)
                .px(10.0)
                .gap(8.0)
                .center_y()
                .radius(8.0)
                .fill(theme.bg)
                .border(1.0, theme.card_border)
                .child(icon(&ICON_TERMINAL, 13.0).color(theme.text_secondary))
                .child(
                    text(command)
                        .font(type_::MONO_CAPTION)
                        .color(theme.text),
                ),
        )
        // React's McpPromoBar copy button: real 2s feedback with a wake-backed
        // deadline. The `t("common.copy")` call stays here (i18n sweep pin).
        .child(home_copy_button(
            state,
            "home-mcp-copy-button",
            "__mcp__",
            command,
            t("common.copy"),
            dark,
        ))
}

/// The per-connection status pill: connected (green), connecting (accent) or
/// offline (muted). A connect in flight names the row the last press opened.
fn status_pill(state: &AppState, theme: tok::Theme, dark: bool, id: &str) -> El {
    let open = state.connection_is_open(id);
    let connecting = state.connect_loading.is_some()
        && state
            .recent_connection_ids
            .first()
            .is_some_and(|first| first == id);
    let (bg, fg, dot, label) = if open {
        (
            palette::status_pill_connected_bg(dark),
            tok::accent(4, dark),
            tok::accent(4, dark),
            t("conn.connected"),
        )
    } else if connecting {
        (
            palette::status_pill_connecting_bg(dark),
            crate::ui::theme::accent(dark),
            crate::ui::theme::accent(dark),
            t("conn.connecting"),
        )
    } else {
        (
            theme.control_track,
            theme.text_secondary,
            theme.text_secondary,
            t("connWin.home.status.offline"),
        )
    };
    row()
        .key(format!("conn-status-{id}"))
        .h(20.0)
        .px(8.0)
        .gap(5.0)
        .center_y()
        .radius(10.0)
        .fill(bg)
        .child(
            col()
                .key(format!("conn-status-dot-{id}"))
                .size(6.0, 6.0)
                .radius(3.0)
                .fill(dot),
        )
        .child(text(label).font(TextStyle::new(10.5, 500.0)).color(fg))
}

/// A rounded engine monogram: stable hue per engine string, white initial.
fn engine_badge(id: &str, engine: &str, _theme: tok::Theme, dark: bool, size: f32) -> El {
    let hue = engine_hue(engine);
    let fill = palette::engine_badge_fill(dark, hue);
    let initial = engine
        .chars()
        .next()
        .unwrap_or('?')
        .to_uppercase()
        .to_string();
    row()
        .key(format!("conn-badge-{id}"))
        .size(size, size)
        .radius(size * 0.28)
        .center()
        .fill(fill)
        .child(
            text(initial)
                .font(TextStyle::new(size * 0.42, 700.0))
                .color(palette::badge_ink(dark)),
        )
}

/// The small bordered chip naming the engine (React's type chip).
fn engine_chip(id: &str, engine: &str, theme: tok::Theme) -> El {
    row()
        .key(format!("conn-chip-{id}"))
        .h(16.0)
        .px(6.0)
        .center_y()
        .radius(5.0)
        .fill(theme.bg)
        .border(1.0, theme.card_border)
        .child(
            text(engine_label(engine))
                .font(TextStyle::new(9.5, 500.0))
                .color(theme.text_secondary),
        )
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

/// Stable accent hue per engine: a few known hues, otherwise a string hash.
fn engine_hue(engine: &str) -> f32 {
    match engine.to_lowercase().as_str() {
        "postgres" | "postgresql" | "pg" => 256.0,
        "sqlite" | "sqlite3" => 152.0,
        "mysql" | "mariadb" => 58.0,
        "mongodb" | "mongo" => 152.0,
        "redis" => 25.0,
        "sqlserver" | "mssql" => 220.0,
        "clickhouse" => 300.0,
        "duckdb" => 80.0,
        _ => {
            let mut hash: u64 = 0xcbf29ce484222325;
            for byte in engine.as_bytes() {
                hash ^= u64::from(*byte);
                hash = hash.wrapping_mul(0x100000001b3);
            }
            (hash % 360) as f32
        }
    }
}

/// Text that stays readable on the accent fill in both appearances.
fn on_accent() -> Color {
    palette::on_accent(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use datazen_ui_api::native_connection_folders::NativeFolderView;
    use rune::{Cx, Env, Runtime};

    fn mounted_home(state: &AppState, _: &mut Cx<AppState>) -> El {
        connections_home(state, tok::theme(false), false)
    }

    #[test]
    fn mounted_home_counts_only_distinct_saved_group_memberships_before_filtering() {
        let profiles = [("one", "Alpha"), ("two", "Beta"), ("three", "Gamma")];
        let mut state = AppState::default();
        state.desktop_connections = Some(profiles.into_iter().map(|(id, name)| ConnectionProfile {
            id: id.into(),
            name: name.into(),
            engine: "sqlite".into(),
            host: None,
        }).collect());
        state.native_folders.view = Some(NativeFolderView {
            navigator: None,
            names: ["old", "Old", "empty-folder"].into_iter().map(str::to_owned).collect(),
            memberships: [("one", "old"), ("two", "old"), ("three", "Old"), ("gone", "stale")]
                .into_iter().map(|(id, label)| (id.into(), label.into())).collect(),
        });
        let mut rt = Runtime::new(state, mounted_home, (1440.0, 816.0), Env {
            system_dark: false,
            scale: 1.0,
        });
        let assert_groups = |rt: &Runtime<AppState>, groups| {
            let subtitle = rt.elements().into_iter()
                .find(|el| el.key.as_deref() == Some("connections-home-subtitle") && !el.exiting)
                .expect("mounted home subtitle");
            let expected = format!(
                "3 {} · {groups} {} · 1 {}",
                t("connWin.home.hero.subtitleConnections"),
                t("connWin.home.hero.subtitleGroups"),
                t("connWin.home.hero.subtitleTypes"),
            );
            assert_eq!(subtitle.text.as_deref(), Some(expected.as_str()));
        };
        rt.frame(0.0);
        assert_groups(&rt, 2);

        let (x, y) = rt.find("home-connections-filter").expect("mounted filter");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
        rt.paste("Alpha");
        rt.frame(0.0);
        assert_eq!(rt.state.connection_search.text, "Alpha");
        let cards = rt.elements();
        assert!(cards.iter().any(|el| el.key.as_deref() == Some("home-conn-card-one") && !el.exiting));
        assert!(!cards.iter().any(|el| el.key.as_deref() == Some("home-conn-card-two") && !el.exiting));
        assert_groups(&rt, 2);

        rt.state.native_folders.view.as_mut().unwrap().memberships[2].1.clear();
        rt.invalidate();
        rt.frame(0.0);
        assert_groups(&rt, 1);

        rt.state.native_folders.view = None;
        rt.invalidate();
        rt.frame(0.0);
        assert_groups(&rt, 0);
    }
}
