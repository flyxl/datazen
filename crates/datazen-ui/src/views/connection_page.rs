//! The React `windows/connection/ConnectionPage.tsx` port: the connection
//! window's root container.
//!
//! React's `ConnectionPage` is the whole desktop window: a `WindowChromeSlot`
//! title bar (menu bar + optional back + theme toggle), a workspace-mode
//! sidebar, a resizable navigator + content column (toolbar, tab strip, page
//! body, status bar) and a set of dialog hosts. Rune's root view is exactly
//! that window, so this module is the 1:1 home for the glue that belongs to
//! `ConnectionPage` itself; every visible piece is *composed* from the existing
//! views rather than re-implemented:
//!
//! * `views::rail_view` — React's `WorkspaceModeSidebar`.
//! * `views::navigator_panel` + `splitter::splitter_handle` — the navigator
//!   aside and its resize handle (React `useResizable`).
//! * `views::content_toolbar` / `tab_strip` / `page_body` /
//!   `content_status_bar` — the content workspace (React `ContentView` plus
//!   its toolbar / tabs / status bar).
//! * `views::modal_layer` — the confirm / result dialog hosts.
//!
//! Adaptations forced by the host contract (recorded as leftovers, not silent
//! drops):
//!
//! * React's `WindowChromeSlot` maps to Rune's self-drawn 40pt band. The
//!   titlebar menu uses only actions the native host can perform, and the theme toggle
//!   is the React `ThemeToggle` port under the existing `datazen-theme-toggle`
//!   key. Removal stage: when a Rune menu-bar base lands, replace the empty
//!   host with it (no key changes needed).
//! * The host's `Section` enum combines React's workspace modes and Settings.
//!   Settings still occupies the entire body, with no mode rail or
//!   database chrome. Entering it records the previous Section, so Back
//!   restores that mode and its existing state.
//! * React's per-tab connection state machine (`connecting` / `connected` /
//!   `error`), panel store and cross-window bus are not modelled in Rune's
//!   `AppState`; the connecting spinner and the error/retry overlay are
//!   therefore not drawn. The session state the host does expose is
//!   `session_open()`, which the navigator and status bar already consume.
//!   Removal stage: when tab connection status and the panel store are ported,
//!   render those two overlays in `connection_content` with React's
//!   `common.retry` / `common.close` actions.
//!
//! No new colours: every surface and ink comes from `rune::tok::theme`. Icons
//! come from the registry (`crate::icons`).

use super::*;

use crate::constants::*;
use crate::i18n::t;
use crate::splitter;
use crate::state_def::AppState;
use crate::types::Section;
use crate::views::appearance_section::ThemeMode;
use datazen_ui_api::WorkspaceApi;
use rune::tok::{self, type_};
use rune::{col, row, text, Cx, El, Tx};

/// The connection page: Rune's root view. See the module docs for the compose
/// map and the honest host-contract adaptations.
pub fn connection_page(state: &AppState, cx: &mut Cx<AppState>) -> El {
    let system_dark = cx.system_dark();
    state.system_dark.set(system_dark);
    let dark = match state.theme_mode() {
        ThemeMode::Light => false,
        ThemeMode::Dark => true,
        ThemeMode::System => system_dark,
    };
    let theme = crate::ui::theme::app_theme(dark);
    let chrome = cx.chrome_insets();

    // One window-level overlay layer: dialogs, select listboxes and the
    // theme toggle's popover mount here (page_body takes the same vec).
    let mut layer = modal_layer(state, theme, dark);
    crate::app::native_workspace_sql_file::mount(state, dark, &mut layer);
    crate::app::dropped_sql::mount(state, dark, &mut layer);
    crate::workspace_state::query_error_retry::mount(state, dark, &mut layer);
    let mut rail_hints = Vec::new();

    let titlebar = connection_titlebar(state, dark, chrome, &mut layer);
    // Only Dashboard Expand spans the whole body below the title bar.
    // Keep general dialogs, Settings and all other modes on their old layers.
    let mut dashboard_body_overlays = Vec::new();

    let body = row()
        .key("datazen-body")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .min_w(0.0);

    // One layer serves either body (declared above, before the titlebar).
    let body = if state.active == Section::Settings {
        body.child(settings_page(state, theme, dark, &mut layer).h_full())
    } else {
        // React mounts ConnectionNavigatorTree in its database workspace only;
        // Rune splits that workspace between the landing and the live tabs.
        let mut body = body.child(rail_view(state, dark, &mut rail_hints));
        if matches!(state.active, Section::Connections | Section::Workspace) {
            if state.navigator_hidden {
                body = body.child(crate::ui::nav::nav_toolbar_button(
                    "navigator-show-sidebar",
                    &crate::icons::ICON_PANEL_LEFT_OPEN,
                    crate::i18n::t("connWin.expandSidebar"),
                    theme,
                    |state| state.navigator_hidden = false,
                ));
            } else {
                body = body.child(navigator_panel(state, theme, dark)).child(
                    splitter::splitter_handle(
                        state,
                        NAVIGATOR_WIDTH_KEY,
                        splitter::SplitAxis::Vertical,
                        NAVIGATOR_WIDTH_MIN,
                        NAVIGATOR_WIDTH_MAX,
                        NAVIGATOR_WIDTH_DEFAULT,
                    ),
                );
            }
        }
        // These React modes mount their page directly, outside the database
        // ContentView. Each existing Rune page owns its own controls and
        // any padding, with no generic database title or status footer.
        let embedded = match state.active {
            Section::Dashboards => {
                Some(page_body(state, theme, dark, &mut dashboard_body_overlays))
            }
            Section::Home
            | Section::SqlLibrary
            | Section::Workflows
            | Section::WorkspacePages
            | Section::Wapps
            | Section::Tools => Some(page_body(state, theme, dark, &mut layer)),
            _ => None,
        };
        if let Some(page) = embedded {
            body.child(
                col()
                    .key("datazen-page")
                    .grow(1.0)
                    .min_w(0.0)
                    .min_h(0.0)
                    .h_full()
                    .child(page.h_full()),
            )
        } else {
            body.child(connection_content(state, theme, dark, &mut layer))
        }
    };

    col()
        .key("datazen-root")
        .w_full()
        .h_full()
        .fill(theme.bg)
        .on_key_preview(crate::views::content_view::query_detail_key_preview)
        .on_paste(|state: &mut AppState, text, _| {
            // Same routing as the React page's focused editor/grid: an OS paste
            // lands here when no platform text field owns the focus.
            // A focused ER text field receives its own paste before
            // this window fallback. Never lend that fallback to a hidden tab.
            if state.workflow_yaml_focused() && state.workflow_yaml.focused() {
                state.workflow_yaml.insert(text);
            } else if state.active == Section::Workspace
                && !state.database_row_er_foreground()
                && !query_selected(state)
                && state.grid.has_page()
                && state.grid.is_editable()
            {
                state.grid.paste_tsv(text);
            }
        })
        .child(
            col()
                .key("rune-connection-page")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .min_w(0.0)
                .child(titlebar)
                .child(
                    row()
                        .key("menu-dismiss-scope")
                        .w_full()
                        .grow(1.0)
                        .min_h(0.0)
                        .min_w(0.0)
                        .child(body.children(dashboard_body_overlays)),
                ),
        )
        .children(crate::sql_editor::completion_overlay(
            state, cx, theme.text, dark,
        ))
        .children(crate::views::navigator::order_live::ghost(state, dark))
        .children(rail_hints)
        .children(layer)
}

/// The content workspace: toolbar, tab strip (Workspace only), page body and
/// status bar. Composed from the existing chrome/view functions so the keys
/// existing tests pin (`content-toolbar`, `tab-strip`, `content-status-bar` and
/// `page_body`'s per-section keys) do not move.
fn connection_content(state: &AppState, theme: tok::Theme, dark: bool, layer: &mut Vec<El>) -> El {
    // T199 (ContentView port): the componentized view owns the toolbar / tab
    // strip / body / status-bar composition and the VM's conditional gates.
    let vm = crate::views::content_view::ContentViewVm::from_host(state);
    connection_content_with_vm(state, theme, dark, &vm, layer)
}

fn plain_content_view(vm: &crate::views::content_view::ContentViewVm) -> bool {
    !vm.show_drawers()
        && !vm.split_secondary
        && vm.object_vm.is_none()
        && vm.document_vm.is_none()
        && vm.dialogs_vm.is_none()
}

/// React’s populated disconnected landing occupies the full content lane.
pub(super) fn plain_connections_home(
    state: &AppState,
    vm: &crate::views::content_view::ContentViewVm,
) -> bool {
    state.active == Section::Connections
        && state.home_slot.is_none()
        && state.desktop_connections.is_some()
        && !state.visible_connections().is_empty()
        && (state.connect_loading.is_none()
            || super::connection_open_view::shows_connecting_open(state))
        && plain_content_view(vm)
}

/// A live connected landing with no visible panel uses its own sole inset.
pub(super) fn plain_connected_sql_home(
    state: &AppState,
    vm: &crate::views::content_view::ContentViewVm,
) -> bool {
    !vm.has_active_panel
        && plain_content_view(vm)
        && super::connection_workspace_home::empty_connected_sql_home(state)
}

/// React's plain table pane starts immediately below its toolbar and tabs.
pub(super) fn plain_live_sqlite_table(
    state: &AppState,
    vm: &crate::views::content_view::ContentViewVm,
) -> bool {
    super::workspace::live_sqlite_table_page(state) && plain_content_view(vm)
}

/// The original selected Query panel fills its database content lane.
fn plain_query_workspace(state: &AppState, vm: &crate::views::content_view::ContentViewVm) -> bool {
    state.active == Section::Workspace
        && state.native_kv.is_none()
        && !state.ai_chat_open
        && super::workspace::query_selected(state)
        && plain_content_view(vm)
}

/// The same content column with an explicit view model, so a host that owns an
/// object selection can compose the real `DatabaseObjectView` into the slot.
#[allow(dead_code)] // composition entry point; remove when the host owns object selection.
pub fn connection_content_with_vm(
    state: &AppState,
    theme: tok::Theme,
    dark: bool,
    vm: &crate::views::content_view::ContentViewVm,
    layer: &mut Vec<El>,
) -> El {
    let mut slot = row().key("db-object-host").w_full().min_w(0.0);
    if let Some(object) = vm.object_vm.as_ref() {
        let mut layer = Vec::new();
        crate::views::database_object_view::build::<AppState>(
            &object.identity,
            &object.state,
            None,
            dark,
            &mut layer,
        );
        slot = slot.grow(1.0).min_h(0.0).children(layer);
    } else {
        slot = slot.size(0.0, 0.0);
    }
    let plain_query = plain_query_workspace(state, vm);
    let plain_table = plain_live_sqlite_table(state, vm);
    let plain_home = plain_connections_home(state, vm);
    let connected_home = plain_connected_sql_home(state, vm);
    // A live database panel owns the complete content lane, including its
    // footer. Side drawers squeeze the panel row only; they do not inset the
    // status bar or the outer ContentView shell.
    let flush_panel = state.active == Section::Workspace && vm.has_active_panel;
    let page_inset = if plain_query || plain_table || plain_home || connected_home || flush_panel {
        0.0
    } else {
        24.0
    };
    let sibling_gap = if plain_query || plain_home || connected_home || flush_panel {
        0.0
    } else {
        16.0
    };
    col()
        .key("datazen-page")
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .px(page_inset)
        .py(page_inset)
        .gap(sibling_gap)
        .fill(theme.bg)
        // Thread the single overlay layer through the ContentView port down to
        // `page_body`, so workspace select listboxes mount into the same layer
        // `connection_page` mounts once at the root (no second scrim).
        .child(crate::views::content_view::build(
            state, theme, dark, vm, layer,
        ))
        // seg1's object/document view slots. Their local `Vec<El>`s are output
        // containers for the views' root elements (each builder pushes one
        // `root`), not modal layers — no scrim is mounted from them. The one
        // real overlay remains `connection_page`'s `modal_layer`, mounted once
        // at the root.
        .child(slot)
        // T337: the document browser composes here when a host supplies its VM.
        .child({
            let mut doc_slot = row().key("doc-view-host").w_full().min_w(0.0);
            if let Some(document) = vm.document_vm.as_ref() {
                let mut doc_layer = Vec::new();
                crate::views::document_connection_view::build::<AppState>(
                    document,
                    None,
                    dark,
                    &mut doc_layer,
                );
                doc_slot = doc_slot.grow(1.0).min_h(0.0).children(doc_layer);
            } else {
                doc_slot = doc_slot.size(0.0, 0.0);
            }
            doc_slot
        })
}

/// Native database panes use the current session. A pending or failed open is
/// the explicit selected connection, so its saved profile supplies the title.
fn connection_caption(state: &AppState) -> String {
    match state.active {
        Section::Settings => t("win.settings").to_owned(),
        Section::Workflows => t("win.workflow").to_owned(),
        Section::Dashboards => state
            .desktop
            .native_dashboard_board()
            .ok()
            .flatten()
            .map(|board| format!("{} - DataZen", board.name))
            .unwrap_or_else(|| t("win.dashboard").to_owned()),
        Section::Home
        | Section::SqlLibrary
        | Section::WorkspacePages
        | Section::Wapps
        | Section::Tools => state.active.label().to_owned(),
        Section::Connections | Section::Workspace => {
            let connection_id = if state.active == Section::Workspace && state.session_open() {
                state.desktop_connection.as_deref().or_else(|| {
                    state
                        .workspace
                        .session()
                        .map(|session| session.connection_id.as_str())
                })
            } else if state.active == Section::Connections {
                state
                    .failed_connection_open
                    .as_ref()
                    .map(|(id, _)| id.as_str())
                    .or(state.connecting_connection_id.as_deref())
            } else {
                None
            };
            connection_id
                .and_then(|id| {
                    let profiles = state
                        .desktop_connections
                        .as_deref()
                        .unwrap_or_else(|| state.workspace.connections());
                    profiles.iter().find(|profile| profile.id == id)
                })
                .map(|profile| {
                    let driver_label = crate::views::backup::db_label(&profile.engine);
                    format!("{} - {driver_label} - DataZen", profile.name)
                })
                .unwrap_or_else(|| t("win.connections").to_owned())
        }
    }
}

/// The title band: React's `titleBarLeft` (back + menu bar), the centred title,
/// and the theme toggle. All chrome keys existing tests pin are kept verbatim.
fn connection_titlebar(
    state: &AppState,
    dark: bool,
    chrome: rune::ChromeInsets,
    layer: &mut Vec<El>,
) -> El {
    let c = crate::ui::theme::colors(dark);
    const BACK_WIDTH: f32 = 28.0;
    const CONTROL_GAP: f32 = 4.0;
    let mut left = row().key("rune-titlebar-left").gap(CONTROL_GAP).center_y();
    let mut left_width = 0.0;

    // React shows the back arrow only on the settings view. Rune's settings is
    // a Section, so the same control appears when that Section is active.
    if state.active == Section::Settings {
        left_width += BACK_WIDTH + CONTROL_GAP;
        let back = |state: &mut AppState, tx: &mut Tx| {
            state.leave_settings();
            tx.focus("rail-settings", tx.by_keys() || tx.focus_visible());
        };
        left = left.child(crate::ui::dialog::focused_enter(
            row()
                .key("settings-back")
                .h(28.0)
                .w(BACK_WIDTH)
                .center()
                .radius(crate::ui::BUTTON_RADIUS)
                .hover(c.surface_raised)
                .hover_group()
                .role("button")
                .label(t("common.back"))
                .focusable(true)
                .on_press_tx(back)
                .child(
                    rune::icon(&crate::icons::ICON_ARROW_LEFT, 16.0)
                        .key("settings-back-icon")
                        .color(c.fg_secondary)
                        .group_color(c.fg),
                ),
            "settings-back".to_owned(),
            back,
        ));
    }
    let (menu, menu_width) = super::shell_menu::titlebar_menu(state, dark, layer);
    super::shell_menu::titlebar_frame(
        chrome,
        TITLEBAR_HEIGHT,
        c.titlebar,
        (left.child(menu), left_width + menu_width),
        super::shell_menu::titlebar_label(connection_caption(state), c.titlebar_fg),
        theme_toggle_slot(state, dark, layer),
        true,
    )
}
