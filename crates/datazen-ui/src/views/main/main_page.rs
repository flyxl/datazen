//! Port of `packages/frontend/src/windows/main/MainPage.tsx` (T020).
//!
//! The React main window's composition root: the window chrome slot, the
//! connection page, the two connection dialog hosts and the connection
//! store's first load. The window is created by the Rust host **after** the
//! onboarding wizard has finished (or immediately on an upgrade/normal
//! launch) and never renders the wizard — that lives in a separate window.
//! The zero-connection empty state is owned by the connections home
//! (`views/connections_home.rs`, React `ConnectionWorkspaceHome` state 1), so
//! a user who skips the wizard or deletes every connection lands straight in
//! the workspace with create/import actions.
//!
//! ## Branches (`MainPage.tsx:110-142`)
//!
//! | React | Rune |
//! |---|---|
//! | `if (!connectionsLoaded) return null` | degenerate: the bootstrap consults the adapter before the first frame (`app.rs`'s `init_state` / `app_with_adapter` both run `sync_desktop_connections` at init), so no frame exists with the first load still in flight. The never-synced state keeps the memory port's list, exactly as `AppState::default()` always has. |
//! | `connections.length === 0 && loadError` → the `main-load-error` screen with `main-load-retry` | [`main_load_failed`]: the store's list fetch failed with a real error ([`AppState::connections_load_error`], written by `sync_desktop_connections`) and the store's list is empty. The store keeps its previous list when a fetch fails — React's zustand `connectionStore` writes only the error on failure — so an empty list means the list never answered. |
//! | `<ConnectionPage />` + the two dialog hosts + `RunningExecutionCloseHost` | [`connection_page`] composes the window shell (titlebar, rail, navigator, page body) and mounts the dialog layer at its root; this module appends [`running_execution_close_host`] beside it — React's three siblings (`MainPage.tsx:135-142`). The failure branch mounts only the two dialog hosts — React's early return (`MainPage.tsx:112-133`) has no `RunningExecutionCloseHost`. |
//!
//! The failure branch keeps the same chrome slot and the same two dialog
//! hosts as React (`MainPage.tsx:115-131`): the titlebar names the app
//! (`t('menu.appName')`) instead of the section, and the dialog layer still
//! mounts over the failure screen.
//!
//! ## Honest seams (dependencies this port does not include; each belongs to
//! its own later task in the migration ledger)
//!
//! - `MenuBar` — the chrome slot's left content uses the available native
//!   actions on Windows/Linux. A macOS app-menu port and unwired actions are
//!   still separate capabilities.
//! - `ThemeToggle` — the chrome slot's right content
//!   (`components/ThemeToggle.tsx` is T284), now wired into the titlebar with
//!   the light/dark/system popover and the icon face.
//! - the `listenCrossWindow` effect family (`datazen:connections-changed`
//!   refresh, `menu:new-connection`, `menu:export-connections` and the
//!   import-connections sources) — `lib/crossWindowBus.ts` is T437; the share
//!   dialog the menu events open lives in `lib/connectionShare.ts` (T412).
//!   Rune is a single window for now, so no second window can signal it.
//! - `startUpdateReminderSchedule()` — `lib/updateReminderSchedule.ts` is
//!   T639.
//! - `hideSplash(...)` — `lib/splash.ts` is T603; the Rune process owns no
//!   splash layer to hide.
//! - The two dialog hosts are the existing root modal layer (`views/modals.rs`;
//!   the React `NewConnectionDialog` is T239 and `ConnectionShareDialogHost`
//!   is T167). `ConnectionPage` itself is now ported (`T110`) in
//!   `views/connection_page.rs` and mounted here, exactly where React renders
//!   `<ConnectionPage />`; it is a sub-page, not the app root.
//!
//! ## Keys
//!
//! | part | key |
//!|---|---|
//! | shell root | `datazen-root` |
//! | titlebar band / label / toggle | `datazen-titlebar`, `datazen-titlebar-label`, `datazen-theme-toggle` |
//! | shell body row / page column | `datazen-body`, `datazen-page` |
//! | failure screen / sentence / retry | `main-load-error`, `main-load-error-message`, `main-load-retry` |

use crate::constants::*;
use crate::i18n::t;
use crate::state_def::AppState;
use crate::types::Section;
use crate::ui::kit::kit;
use crate::ui::palette;
use crate::views::appearance_section::ThemeMode;
use crate::views::{connection_page, modal_layer, query_selected, running_execution_close_host};
use rune::tok::type_;
use rune::{col, row, text, Align, Cx, El};
use rune_kit::{Button, ButtonVariant, ControlSize};

/// The main window's root view: the React `MainPage` composition, branch by
/// branch, over the chrome and dialog layer the shell already owns.
pub fn main_page(state: &AppState, cx: &mut Cx<AppState>) -> El {
    let system_dark = cx.system_dark();
    state.system_dark.set(system_dark);
    let dark = match state.theme_mode() {
        ThemeMode::Light => false,
        ThemeMode::Dark => true,
        ThemeMode::System => system_dark,
    };
    let theme = crate::ui::theme::app_theme(dark);
    cx.caption_color(crate::ui::theme::colors(dark).titlebar_fg_muted);

    // React `MainPage.tsx:112-133`: the early return renders the chrome, the
    // centered failure screen and the two connection dialog hosts — no
    // `ConnectionPage` and no `RunningExecutionCloseHost`. The gate belongs to
    // MainPage, not to the page it replaces, so it stays here.
    if main_load_failed(state) {
        let mut layer = modal_layer(state, theme, dark);
        crate::native_result_message::mount(state, dark, &mut layer);
        crate::native_app_archive::mount(state, dark, &mut layer);
        crate::query_editor_tabs::unsaved::mount(state, dark, &mut layer);
        return col()
            .key("datazen-root")
            .w_full()
            .h_full()
            .fill(theme.bg)
            .on_paste(|state: &mut AppState, text, _| {
                if state.active == Section::Workspace
                    && !query_selected(state)
                    && state.grid.has_page()
                    && state.grid.is_editable()
                {
                    state.grid.paste_tsv(text);
                } else if query_selected(state)
                    && !state.query_tool_mounted()
                    && state.sql.focused()
                {
                    state.sql.insert(text);
                }
            })
            .child(main_titlebar(
                state,
                dark,
                cx,
                t("menu.appName").to_owned(),
                &mut layer,
            ))
            .child(
                col()
                    .key("menu-dismiss-scope")
                    .w_full()
                    .grow(1.0)
                    .min_h(0.0)
                    .child(main_load_error_body(state, dark)),
            )
            .children(layer);
    }

    // React `MainPage.tsx:135-142`: `<ConnectionPage />` followed by the two
    // connection dialog hosts and `RunningExecutionCloseHost`. Rune's T110
    // `ConnectionPage` port composes the window shell and mounts the dialog
    // layer at its own root; appending the close host there keeps a single
    // `datazen-root` (no nested second window) and mounts that host exactly
    // once, beside the dialogs — React's sibling order.
    let page = connection_page(state, cx);
    let mut notices = Vec::new();
    crate::native_result_message::mount(state, dark, &mut notices);
    crate::native_app_archive::mount(state, dark, &mut notices);
    crate::views::hub::rename_dialog(state, dark, &mut notices);
    crate::query_editor_tabs::unsaved::mount(state, dark, &mut notices);
    page.children(notices)
        .children(running_execution_close_host(state, dark))
}

/// React's load-failure gate (`MainPage.tsx:112`): an empty store list plus
/// the list fetch's own error. The store's list is the desktop adapter's
/// answer ([`AppState::desktop_connections`]); a failed fetch keeps the
/// previous list in React, so this reads the list fetch's error
/// ([`AppState::connections_load_error`]), not the shared adapter-notice
/// slot an open-job failure also lands in — a failed open keeps the
/// connections page and its banner, exactly as before.
fn main_load_failed(state: &AppState) -> bool {
    state.connections_load_error.is_some()
        && state
            .desktop_connections
            .as_ref()
            .map_or(true, |list| list.is_empty())
}

/// The self-drawn 40pt titlebar (L3): the chrome slot's Rune equivalent. The
/// band moves the window; the leading inset keeps clear of the platform's
/// window controls (macOS traffic lights). The theme toggle is a hit target
/// inside the drag band and keeps its press. The label is the title the
/// calling branch chose (the section title, or the app name on the failure
/// screen).
fn main_titlebar(
    state: &AppState,
    dark: bool,
    cx: &mut Cx<AppState>,
    label: String,
    layer: &mut Vec<El>,
) -> El {
    let c = crate::ui::theme::colors(dark);
    let controls = crate::views::shell_menu::titlebar_menu(state, dark, layer);
    crate::views::shell_menu::titlebar_frame(
        cx.chrome_insets(),
        TITLEBAR_HEIGHT,
        c.titlebar,
        controls,
        crate::views::shell_menu::titlebar_label(label, c.titlebar_fg),
        crate::views::theme_toggle_slot(state, dark, layer),
        false,
    )
}

/// React's `main-load-error` (`MainPage.tsx:120-128`): the centered danger
/// sentence and its retry, over the same chrome and the same dialog hosts
/// (the root modal layer, which mounts nothing while both dialogs are
/// closed).
fn main_load_error_body(state: &AppState, dark: bool) -> El {
    let sentence = state.connections_load_error.clone().unwrap_or_default();
    let retry = |state: &mut AppState, _: &mut rune::Tx| state.sync_desktop_connections();
    col()
        .key("main-load-error")
        // React: `flex flex-1 flex-col items-center justify-center gap-4 px-6`.
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .center()
        .gap(16.0)
        .px(24.0)
        .child(
            // React: `select-text text-center text-sm text-danger` — one
            // wrapped, centered paragraph in the danger ink. The nearest
            // built-in type is BODY (13pt/400) for React's 14px/400.
            text(sentence)
                .key("main-load-error-message")
                .role("alert")
                .selectable(true)
                .w_full()
                .wrap()
                .align(Align::Center)
                .font(type_::BODY)
                .color(palette::danger_text(dark)),
        )
        .child(
            // React's `Button` defaults to the primary variant (accent
            // surface + on-accent ink) at md size (`h-9` = 36pt) — the kit's
            // Contrast skin and ExtraLarge control, the mapping the ported
            // dialog footers already use.
            crate::ui::dialog::focused_enter(
                Button::new(t("common.retry"))
                    .variant(ButtonVariant::Contrast)
                    .control_size(ControlSize::ExtraLarge)
                    .build(kit(dark))
                    .key("main-load-retry")
                    .on_press_tx(retry),
                "main-load-retry".to_owned(),
                retry,
            ),
        )
}
