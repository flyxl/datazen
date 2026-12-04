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

use rune::{col, el, row, text, El, Tx};
use rune_kit::{Button, ButtonVariant, ControlSize};

use crate::i18n::t;
use crate::icons::{ICON_CHECK, ICON_COPY};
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
    state.home_copied_until.is_some()
        && state.home_copied_id.as_deref() == Some(row_id)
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
pub fn kv_connection_home(
    state: &AppState,
    theme: rune::tok::Theme,
    _dark: bool,
) -> El {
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
                .child(kv_field("home-kv-connection-id", &slot.connection_id, theme))
                .child(kv_field("home-kv-db-session-id", &slot.db_session_id, theme))
                .child(kv_field("home-kv-connection-name", &slot.connection_name, theme))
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
        .child(
            text(value)
                .font(rune::tok::type_::LABEL)
                .color(theme.text),
        )
}

/// Only the live, empty SQL workspace may own these shortcuts.
fn connected_sql_home_active(state: &AppState) -> bool {
    state.has_query_shortcut_context()
        && state.connect_loading.is_none()
        && state.tabs.selected().is_none()
        && state.visible_er_schema().is_none()
        && state.home_slot.is_none()
        && !state.ai_chat_open
        && state.desktop_catalog.is_some()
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
        catalog.databases.first().is_some_and(|db| !db.schemas.is_empty())
    })
}

pub(super) fn connected_sql_home(
    state: &AppState,
    theme: rune::tok::Theme,
    dark: bool,
) -> Option<El> {
    use rune::{ScrollSpec, TextCase, TextStyle, tok};
    use crate::components::db_type_badge::driver_badge;
    use crate::icons::{ICON_GIT_FORK, ICON_PLUS};

    if !connected_sql_home_active(state) {
        return None;
    }
    let id = state.desktop_connection.as_ref()?;
    let profile = state.desktop_connections.as_ref()?.iter().find(|p| &p.id == id)?;
    let k = kit(dark);
    let green = tok::accent(4, dark);
    let banner = row()
        .key("home-connected-banner")
        .w_full()
        .gap(16.0)
        .padding(20.0)
        .center_y()
        .radius(12.0)
        .border(1.0, theme.card_border)
        .fill(theme.card)
        .child(driver_badge(&profile.engine, "home-connected-badge", 48.0, dark))
        .child(
            col().grow(1.0).min_w(0.0).gap(4.0)
                .child(
                    row().w_full().gap(8.0).center_y()
                        .child(
                            text(&profile.name)
                                .key("home-connected-name")
                                .min_w(0.0)
                                .wrap()
                                .font(TextStyle::new(18.0, 700.0))
                                .color(theme.text),
                        )
                        .child(
                            row().key("home-connected-status").h(20.0).px(8.0).gap(4.0)
                                .center_y().radius(10.0)
                                .fill(crate::ui::palette::status_pill_connected_bg(dark))
                                .child(el().size(6.0, 6.0).radius(3.0).fill(green))
                                .child(text(t("connWin.home.status.connected"))
                                    .font(TextStyle::new(11.0, 500.0)).color(green)),
                        ),
                )
                .child(
                    text(format!("{} · {}", engine_label(&profile.engine), t("connWin.home.subtitle")))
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
        let new_query = Button::new(t("common.newQuery"))
            .icon(&ICON_PLUS)
            .on_press(move |state: &mut AppState| {
                if connected_sql_home_current(state, &query_id, generation) {
                    state.new_query_in_current_database();
                }
            })
            .build(k)
            .key("home-quick-new-query");
        let mut quick = row().w_full().center_y().gap(12.0).child(new_query);
        if connected_sql_home_er_available(state) {
            let er_id = id.clone();
            quick = quick.child(
                Button::new(t("common.erDiagram"))
                    .variant(ButtonVariant::Outline)
                    .icon(&ICON_GIT_FORK)
                    .on_press(move |state: &mut AppState| {
                        if connected_sql_home_current(state, &er_id, generation)
                            && connected_sql_home_er_available(state)
                        {
                            state.open_er();
                        }
                    })
                    .build(k)
                    .key("home-quick-er-diagram"),
            );
        }
        content = content.child(
            col().key("home-connected-actions").w_full().gap(12.0)
                .child(text(t("connWin.home.quickActions"))
                    .font(TextStyle::new(12.0, 600.0).tracking(0.7))
                    .color(theme.text_secondary).text_case(TextCase::Uppercase))
                .child(quick),
        );
    }
    if state.connected_global_history_owner().is_some() {
        content = content.child(super::connections_home::recent_queries_card(state, theme));
    }
    Some(
        col().key("connected-home-recent").grow(1.0).min_h(0.0).w_full()
            .scroll(ScrollSpec { stick_bottom: false })
            .child(col().key("connection-workspace-home").w_full().padding(24.0).child(content)),
    )
}
