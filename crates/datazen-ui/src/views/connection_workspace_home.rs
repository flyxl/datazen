//! T144 support for `windows/connection/ConnectionWorkspaceHome.tsx`.
//!
//! This module holds the three pieces the A1-era `connections_home.rs` did not
//! have yet, without moving any of its existing translation call sites (the
//! i18n sweep pins them per file):
//!
//! * [`home_copy_button`] — a copy affordance with the React 2000 ms feedback
//!   window. It copies through `Tx`, schedules a **real runtime wake** and
//!   records a deadline in `AppState`; the label reverts when the app poll's
//!   [`home_copy_tick`] sees the deadline pass. Not a never-expiring boolean.
//! * [`kv_connection_home`] — the driver-claimed connection home (React state
//!   3b / 屏 A). The host sets [`ConnectionHomeSlotVm`] only for a live session,
//!   and the whole landing surface yields to it while the root test id survives.
//! * [`react_key`] — a zero-size marker carrying a React `data-testid` that has
//!   no Rune counterpart yet. Markers are inert: they never change hit-testing.
//!
//! Removal stage: the AI chat panel / driver-slot host work that consumes these
//! bindings is not landed; delete this module when the host wires the real
//! `KvConnectionHomeBinding` and the shared copy-feedback component.

use std::time::Duration;

use rune::{col, el, icon, row, text, El, Key, KeyEvent, Tx};
use rune_kit::{Button, ButtonVariant, ControlSize};

use crate::i18n::t;
use crate::icons::{
    ICON_CHECK, ICON_CHEVRON_RIGHT, ICON_CONNECTIONS, ICON_COPY, ICON_TABLE, ICON_TERMINAL,
};
use crate::state_def::AppState;
use crate::ui::kit::kit;

use super::engine_label;

/// React `COPIED_FEEDBACK_MS` (both the home row and the MCP bar use 2000 ms).
#[allow(dead_code)] // consumed by home_copy_button; delete with the host wiring.
pub const HOME_COPY_FEEDBACK_MS: u64 = 2000;

/// Minimal Rust projection of `KvConnectionHomeBinding`'s props. The real
/// driver binding is a later task; removal stage: when it lands, carry that
/// type in `AppState` and delete this stand-in.
#[allow(dead_code)] // host binding; wired by the driver-slot task.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ConnectionHomeSlotVm {
    pub connection_id: String,
    pub db_session_id: String,
    pub connection_name: String,
    pub database_type: String,
    pub initial_database: String,
}

/// A zero-size, inert keyed marker for a React `data-testid` that has no Rune
/// element of its own. Keeps React's observable keys without disturbing the
/// existing A1 keys that other tests depend on.
#[allow(dead_code)] // key parity marker; delete with the A1 key migration.
pub fn react_key(key: &str) -> El {
    el().key(key).a11y_hidden()
}

/// Revert the feedback label once the real deadline passes. Called from the
/// app poll with the runtime clock (seconds). Returns `true` when visible state
/// changed, so the caller can ask for a redraw.
#[allow(dead_code)] // host poll hook; delete with the shared copy component.
pub fn home_copy_tick(state: &mut AppState, now: f64) -> bool {
    if state.home_copied_until.is_some_and(|until| now >= until) {
        state.home_copied_until = None;
        state.home_copied_id = None;
        true
    } else {
        false
    }
}

/// Whether `row_id` currently owns the per-row "copied" marker.
#[allow(dead_code)] // rendering helper; delete with the shared copy component.
pub fn home_row_copied(state: &AppState, row_id: &str) -> bool {
    state.home_copied_until.is_some() && state.home_copied_id.as_deref() == Some(row_id)
}

/// A kit button that copies `text`, arms a real 2000 ms wake and records the
/// deadline in `AppState`. The caller provides the translated idle label.
#[allow(dead_code)] // consumer: the connections home view (this wave).
pub fn home_copy_button(
    state: &AppState,
    key: &str,
    row_id: &str,
    text: &str,
    copy_label: &str,
    dark: bool,
) -> El {
    let k = kit(dark);
    let copied = home_row_copied(state, row_id);
    let label = if copied {
        t("connWin.home.aiIntegration.copied")
    } else {
        copy_label
    };
    let glyph = if copied { &ICON_CHECK } else { &ICON_COPY };

    let mut button = Button::new(label)
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Small)
        .icon(glyph);
    let text = text.to_owned();
    let row = row_id.to_owned();
    button = button.on_press_tx(move |state: &mut AppState, tx: &mut Tx| {
        copy_home_row(state, tx, &row, &text);
    });
    button.build(k).key(key)
}

pub(super) fn copy_home_row(state: &mut AppState, tx: &mut Tx, row_id: &str, text: &str) {
    tx.copy(text.to_owned());
    tx.wake_after(Duration::from_millis(HOME_COPY_FEEDBACK_MS));
    state.home_copied_until = Some(tx.clock() + HOME_COPY_FEEDBACK_MS as f64 / 1000.0);
    state.home_copied_id = Some(row_id.to_owned());
}

/// React state 3b: a driver-contributed connection home takes over the whole
/// landing surface. The host only sets `home_slot` for a live session, which is
/// what React's "no context → no takeover" case reduces to here.
#[allow(dead_code)] // consumer: the connections home view (this wave).
pub fn kv_connection_home(state: &AppState, theme: rune::tok::Theme, _dark: bool) -> El {
    let Some(slot) = state.home_slot.as_ref() else {
        return el().key("home-kv-connection-home-missing").a11y_hidden();
    };
    col()
        .key("connection-workspace-home")
        .grow(1.0)
        .min_h(0.0)
        .w_full()
        .child(
            col()
                .key("home-kv-connection-home")
                .label("kv-connection-home")
                .grow(1.0)
                .min_h(0.0)
                .w_full()
                .gap(6.0)
                .px(16.0)
                .py(12.0)
                .child(react_key("fixture-connection-home"))
                .child(kv_field(
                    "home-kv-connection-id",
                    &slot.connection_id,
                    theme,
                ))
                .child(kv_field(
                    "home-kv-db-session-id",
                    &slot.db_session_id,
                    theme,
                ))
                .child(kv_field(
                    "home-kv-connection-name",
                    &slot.connection_name,
                    theme,
                ))
                .child(kv_field(
                    "home-kv-database-type",
                    &engine_label(&slot.database_type),
                    theme,
                ))
                .child(kv_field(
                    "home-kv-initial-database",
                    &slot.initial_database,
                    theme,
                )),
        )
}

fn kv_field(key: &str, value: &str, theme: rune::tok::Theme) -> El {
    row()
        .key(key)
        .w_full()
        .gap(8.0)
        .center_y()
        .child(
            text(key.trim_start_matches("home-kv-"))
                .font(rune::tok::type_::LABEL)
                .color(theme.text_secondary),
        )
        .child(text(value).font(rune::tok::type_::LABEL).color(theme.text))
}

pub(super) fn connected_sql_home_available(state: &AppState) -> bool {
    state.has_query_shortcut_context()
        && state.connect_loading.is_none()
        && state.home_slot.is_none()
        && !state.ai_chat_open
        && state.desktop_catalog.is_some()
        && state
            .desktop_connection
            .as_ref()
            .zip(state.desktop_connections.as_ref())
            .is_some_and(|(id, profiles)| profiles.iter().any(|profile| &profile.id == id))
}

/// Only the live, unselected SQL workspace may show its connection home.
fn connected_sql_home_active(state: &AppState) -> bool {
    connected_sql_home_available(state)
        && state.tabs.selected().is_none()
        && state.visible_er_schema().is_none()
}

/// The empty, mounted SQL landing has no panel chrome. Require the exact
/// live profile that the home can paint, not just a retained session ID.
pub(super) fn empty_connected_sql_home(state: &AppState) -> bool {
    connected_sql_home_active(state)
}

impl AppState {
    pub(crate) fn show_connected_home(&mut self) -> bool {
        if !connected_sql_home_available(self) {
            return false;
        }
        if self.tabs.selected().is_none() {
            return true;
        }
        self.tabs.clear_selection();
        self.query_database_picker_tab = None;
        self.sync_query_tool_target();
        self.sync_grid_to_selected_tab();
        true
    }
}

pub(crate) fn connected_home_recent_owner(
    state: &AppState,
) -> Option<datazen_ui_api::native_navigator_objects::Attachment> {
    if !connected_sql_home_active(state) {
        return None;
    }
    let owner = state.connected_global_history_owner()?;
    state
        .desktop_connections
        .as_ref()?
        .iter()
        .any(|profile| profile.id == owner.connection)
        .then_some(owner)
}

/// Keep delayed clicks from crossing a disconnect/reconnect or panel switch.
fn connected_sql_home_current(state: &AppState, connection: &str, generation: u32) -> bool {
    connected_sql_home_active(state)
        && state.desktop_connection.as_deref() == Some(connection)
        && state.navigator_value_search_session_generation == Some(generation)
}

fn connected_sql_home_er_available(state: &AppState) -> bool {
    // AppState::open_er picks the first database's first schema on an empty Home.
    state.desktop_catalog.as_ref().is_some_and(|catalog| {
        catalog
            .databases
            .first()
            .is_some_and(|db| !db.schemas.is_empty())
    })
}

pub(super) fn connected_sql_home(
    state: &AppState,
    theme: rune::tok::Theme,
    dark: bool,
) -> Option<El> {
    use crate::components::db_type_badge::driver_badge;
    use crate::icons::{ICON_CODE, ICON_GIT_FORK, ICON_PLUS, ICON_TABLE};
    use rune::{tok, ScrollSpec, TextCase, TextStyle};

    if !connected_sql_home_active(state) {
        return None;
    }
    let id = state.desktop_connection.as_ref()?;
    let profile = state
        .desktop_connections
        .as_ref()?
        .iter()
        .find(|p| &p.id == id)?;
    let width = rune::memo::layout_size("connected-home-recent").map_or(0.0, |[width, _]| width);
    let (inset, columns) = if width >= 540.0 {
        (32.0, 4.0)
    } else if width >= 350.0 {
        (24.0, 2.0)
    } else {
        (16.0, 1.0)
    };
    let card_width = ((width - 2.0 * inset).clamp(0.0, 1024.0) - (columns - 1.0) * 12.0) / columns;
    let green = tok::accent(4, dark);
    let banner = row()
        .key("home-connected-banner")
        .w_full()
        .min_h(90.0)
        .gap(16.0)
        .padding(20.0)
        .center_y()
        .radius(12.0)
        .border(1.0, theme.card_border)
        .fill(theme.card)
        .child(driver_badge(
            &profile.engine,
            "home-connected-badge",
            48.0,
            dark,
        ))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(4.0)
                .child(
                    row()
                        .w_full()
                        .gap(8.0)
                        .center_y()
                        .child(
                            text(&profile.name)
                                .key("home-connected-name")
                                .shrink()
                                .truncate()
                                .font(TextStyle::new(18.0, 700.0))
                                .color(theme.text),
                        )
                        .child(
                            row()
                                .key("home-connected-status")
                                .h(20.0)
                                .px(8.0)
                                .gap(4.0)
                                .center_y()
                                .radius(10.0)
                                .fill(crate::ui::palette::status_pill_connected_bg(dark))
                                .child(el().size(6.0, 6.0).radius(3.0).fill(green))
                                .child(
                                    text(t("connWin.home.status.connected"))
                                        .font(TextStyle::new(11.0, 500.0))
                                        .color(green),
                                ),
                        ),
                )
                .child(
                    text(format!(
                        "{} · {}",
                        engine_label(&profile.engine),
                        t("connWin.home.subtitle")
                    ))
                    .font(TextStyle::new(12.0, 400.0))
                    .color(theme.text_secondary)
                    .wrap(),
                ),
        );
    let mut content = col()
        .w_full()
        .max_w(1024.0)
        .self_center()
        .gap(24.0)
        .child(banner);

    if let Some(generation) = state.navigator_value_search_session_generation {
        let query_id = id.clone();
        let new_query = connected_quick_action(
            "home-quick-new-query",
            t("common.newQuery"),
            &ICON_PLUS,
            card_width,
            true,
            theme,
            dark,
            move |state| {
                if connected_sql_home_current(state, &query_id, generation) {
                    state.new_query_in_current_database();
                }
            },
        );
        let mut cards = vec![new_query];
        if crate::native_create_table::available(state) {
            let table_id = id.clone();
            cards.push(connected_quick_action(
                "home-quick-new-table",
                t("common.newTable"),
                &ICON_TABLE,
                card_width,
                false,
                theme,
                dark,
                move |state| {
                    if connected_sql_home_current(state, &table_id, generation) {
                        crate::native_create_table::open(state);
                    }
                },
            ));
        }

        if connected_sql_home_er_available(state) {
            let er_id = id.clone();
            cards.push(connected_quick_action(
                "home-quick-er-diagram",
                t("common.erDiagram"),
                &ICON_GIT_FORK,
                card_width,
                false,
                theme,
                dark,
                move |state| {
                    if connected_sql_home_current(state, &er_id, generation)
                        && connected_sql_home_er_available(state)
                    {
                        state.open_er();
                    }
                },
            ));
        }
        if crate::views::navigator::native_objects::browser::available(state) {
            let objects_id = id.clone();
            cards.push(connected_quick_action(
                "home-quick-objects",
                t("objects.title"),
                &ICON_CODE,
                card_width,
                false,
                theme,
                dark,
                move |state| {
                    if connected_sql_home_current(state, &objects_id, generation)
                        && crate::views::navigator::native_objects::browser::available(state)
                    {
                        crate::views::navigator::native_objects::browser::open(state);
                    }
                },
            ));
        }
        let quick = if columns == 1.0 {
            col()
        } else {
            row().flex_wrap()
        }
        .key("home-connected-action-cards")
        .w_full()
        .gap(12.0)
        .children(cards);
        content = content.child(
            col()
                .key("home-connected-actions")
                .w_full()
                .gap(12.0)
                .child(
                    text(t("connWin.home.quickActions"))
                        .font(TextStyle::new(12.0, 600.0).lh(16.0).tracking(0.7))
                        .color(theme.text_secondary)
                        .text_case(TextCase::Uppercase),
                )
                .child(quick),
        );
    }
    if let Some(recent_panels) = connected_recent_panels(state, theme, dark) {
        content = content.child(recent_panels);
    }
    if state.connected_global_history_owner().is_some() {
        if let Some(rows) = connected_recent_rows(state, theme) {
            let card = super::connections_home::recent_queries_card(state, dark);
            content = content.child(card.child(rows));
        }
    }
    Some(
        col()
            .key("connected-home-recent")
            .grow(1.0)
            .min_h(0.0)
            .w_full()
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .child(
                col()
                    .key("connection-workspace-home")
                    .w_full()
                    .padding(inset)
                    .child(content),
            ),
    )
}

fn connected_recent_panels(state: &AppState, theme: rune::tok::Theme, dark: bool) -> Option<El> {
    use datazen_ui_api::TabKind;
    use rune::TextStyle;

    let connection = state.desktop_connection.as_deref()?;
    let generation = state.navigator_value_search_session_generation?;
    let tabs = state
        .tabs
        .tabs()
        .iter()
        .rev()
        .filter(|tab| {
            connected_recent_panel_owner(state, tab.id, tab.kind, &tab.title) == Some(connection)
        })
        .take(6)
        .map(|tab| (tab.id, tab.kind, tab.title.clone()))
        .collect::<Vec<_>>();
    if tabs.is_empty() {
        return None;
    }

    let mut rows = col()
        .key("connected-home-recent-panel-rows")
        .w_full()
        .radius(12.0)
        .border(1.0, theme.card_border)
        .fill(theme.card);
    for (index, (id, kind, title)) in tabs.into_iter().enumerate() {
        let owner = connection.to_owned();
        let title_for_action = title.clone();
        let action = std::rc::Rc::new(move |state: &mut AppState| {
            if connected_sql_home_current(state, &owner, generation)
                && state.tabs.tabs().iter().any(|tab| {
                    tab.id == id
                        && tab.kind == kind
                        && tab.title == title_for_action
                        && connected_recent_panel_owner(state, tab.id, tab.kind, &tab.title)
                            == Some(owner.as_str())
                })
            {
                state.select_tab(id);
            }
        });
        let press = action.clone();
        let keyboard = action;
        let glyph = match kind {
            TabKind::Table => &ICON_TABLE,
            TabKind::Query => &ICON_TERMINAL,
            TabKind::Object => &ICON_CONNECTIONS,
        };
        let mut row = row()
            .key(format!("connected-home-recent-panel-{id}"))
            .w_full()
            .min_w(0.0)
            .h(44.0)
            .px(16.0)
            .gap(12.0)
            .center_y()
            .role("button")
            .label(title.clone())
            .focusable(true)
            .focus_ring(2.0, 0.0, crate::ui::theme::accent(dark))
            .fill(theme.card)
            .hover(theme.control_off)
            .on_press(move |state: &mut AppState| press(state))
            .on_key(move |state: &mut AppState, event: &KeyEvent, tx: &mut Tx| {
                let activates = event.key == Key::Enter
                    || matches!(&event.key, Key::Text(value) if value == " ");
                if !activates || event.mods != rune::Mods::default() {
                    return false;
                }
                if !tx.key_repeat() {
                    keyboard(state);
                }
                true
            })
            .child(icon(glyph, 16.0).color(theme.text_secondary))
            .child(
                text(title)
                    .font(TextStyle::new(13.0, 400.0).lh(20.0))
                    .color(theme.text)
                    .min_w(0.0)
                    .grow(1.0)
                    .truncate(),
            )
            .child(icon(&ICON_CHEVRON_RIGHT, 14.0).color(theme.text_secondary));
        if index > 0 {
            row = row.border_sides([1.0, 0.0, 0.0, 0.0], theme.card_border);
        }
        rows = rows.child(row);
    }

    Some(
        col()
            .key("connected-home-recent-panels")
            .w_full()
            .gap(8.0)
            .child(
                text(t("connWin.home.recentPanels"))
                    .font(TextStyle::new(12.0, 600.0).lh(16.0).tracking(0.7))
                    .color(theme.text_secondary)
                    .text_case(rune::TextCase::Uppercase),
            )
            .child(rows),
    )
}

fn connected_recent_panel_owner<'a>(
    state: &'a AppState,
    id: u32,
    kind: datazen_ui_api::TabKind,
    title: &str,
) -> Option<&'a str> {
    use datazen_ui_api::TabKind;

    match kind {
        TabKind::Query => state.query_tab_connection(id),
        TabKind::Table => state
            .bound_table_tabs
            .get(&id)
            .map(|target| target.connection.as_str())
            .or_else(|| {
                let catalog = state.desktop_catalog.as_ref()?;
                let mut matches = catalog
                    .databases
                    .iter()
                    .flat_map(|database| &database.schemas)
                    .flat_map(|schema| schema.tables.iter().chain(&schema.views))
                    .filter(|name| name.as_str() == title);
                matches.next()?;
                matches
                    .next()
                    .is_none()
                    .then_some(state.desktop_connection.as_deref()?)
            }),
        TabKind::Object => state
            .database_er_tab_connection(id)
            .or_else(|| super::navigator::native_objects::tab_connection(state, id))
            .or_else(|| super::navigator::native_monitor::tab_connection(state, id))
            .or_else(|| crate::native_create_table::tab_connection(state, id)),
    }
}

fn connected_recent_rows(state: &AppState, theme: rune::tok::Theme) -> Option<El> {
    use crate::global_query_history_state::HomeRecentRows;
    use rune::tok::type_;
    let rows = match state.rendered_home_recent_queries()? {
        HomeRecentRows::Loaded(rows) if !rows.is_empty() => rows,
        HomeRecentRows::Failed => {
            return Some(
                text(t("query.historyLoadFailed"))
                    .key("home-recent-preview-error")
                    .color(theme.text_secondary)
                    .wrap(),
            );
        }
        _ => return None,
    };
    let mut list = col()
        .key("home-recent-preview-rows")
        .w_full()
        .min_w(0.0)
        .gap(8.0);
    for (index, entry) in rows.iter().enumerate() {
        let mut meta = row().w_full().min_w(0.0).gap(8.0).center_y();
        if let Some(database) = &entry.database {
            meta = meta.child(
                text(database)
                    .min_w(0.0)
                    .truncate()
                    .font(type_::LABEL)
                    .color(theme.text_secondary),
            );
        }
        meta = meta.child(
            text(format!("{} ms", entry.execution_time_ms))
                .font(type_::LABEL)
                .color(theme.text_secondary),
        );
        // No handlers: these summaries never open a query, copy, or execute.
        list = list.child(
            col()
                .key(format!("home-recent-preview-row-{index}"))
                .w_full()
                .min_w(0.0)
                .gap(4.0)
                .padding(12.0)
                .radius(12.0)
                .border(1.0, theme.card_border)
                .fill(theme.card)
                .child(meta)
                .child(
                    text(&entry.sql_preview)
                        .key(format!("home-recent-preview-sql-{index}"))
                        .min_w(0.0)
                        .truncate()
                        .font(type_::LABEL)
                        .color(theme.text),
                ),
        );
    }
    Some(list)
}

fn connected_quick_action(
    key: &str,
    label: &str,
    glyph: &'static rune::Icon,
    width: f32,
    primary: bool,
    theme: rune::tok::Theme,
    dark: bool,
    action: impl Fn(&mut AppState) + 'static,
) -> El {
    let accent = crate::ui::theme::accent(dark);
    let bg = if primary {
        accent.alpha(0.10)
    } else {
        theme.card
    };
    let hover = if primary {
        accent.alpha(0.15)
    } else {
        theme.control_off
    };
    let border = if primary {
        accent.alpha(0.30)
    } else {
        theme.card_border
    };
    let glyph_bg = if primary {
        accent.alpha(0.15)
    } else {
        theme.bg
    };
    let foreground = if primary {
        theme.text
    } else {
        theme.text_secondary
    };
    let action = std::rc::Rc::new(action);
    let keyboard = action.clone();
    let card = col()
        .key(key)
        .h(88.0)
        .min_w(0.0)
        .shrink()
        .padding(16.0)
        .justify_between()
        .radius(12.0)
        .fill(bg)
        .hover(hover)
        .border(1.0, border)
        .role("button")
        .label(label)
        .focusable(true)
        .focus_ring(2.0, 0.0, accent)
        .on_press(move |state| action(state))
        .on_key(move |state, key, tx| {
            let activate = matches!(key.key, rune::Key::Enter)
                || matches!(&key.key, rune::Key::Text(text) if text == " ");
            if !activate || key.mods != rune::Mods::default() {
                return false;
            }
            if !tx.key_repeat() {
                keyboard(state);
            }
            true
        })
        .child(
            row()
                .size(36.0, 36.0)
                .radius(6.0)
                .fill(glyph_bg)
                .center()
                .child(rune::icon(glyph, 20.0).color(if primary { accent } else { foreground })),
        )
        .child(
            text(label)
                .w_full()
                .min_w(0.0)
                .font(rune::TextStyle::new(14.0, 500.0).lh(20.0))
                .color(foreground)
                .truncate()
                .help(label),
        );
    if width > 0.0 {
        card.w(width)
    } else {
        card.w_full()
    }
}
