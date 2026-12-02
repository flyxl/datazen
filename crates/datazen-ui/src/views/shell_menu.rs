//! Live Windows/Linux titlebar menus and the macOS system Tools menu.

use rune::{row, text, ChromeInsets, El, Key, KeyEvent, TextStyle, Tx};

use crate::components::menu_bar::{
    build_menus, next_menu_id, route_menu_action, MenuBar, MenuBarAction, MenuBarItem,
    MenuBarMenu, MenuBarTheme,
};
use crate::native_transfer_state::NativeTool;
use crate::state_def::AppState;
use crate::types::Section;
use crate::views::appearance_section::ThemeMode;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub(crate) use macos::install_tools;

const REPORT_ISSUE: &str = "https://github.com/flyxl/datazen/issues/new";

const TITLEBAR_HEIGHT: f32 = 40.0;
const TITLEBAR_LEFT: &str = "rune-titlebar-left";

/// Keep both control groups at their native edges. The caption gets a
/// symmetric lane bounded by the larger of the two occupied edges.
pub(super) fn titlebar(
    state: &AppState,
    dark: bool,
    insets: ChromeInsets,
    label: String,
    leading_control: Option<El>,
    layer: &mut Vec<El>,
) -> El {
    let colors = crate::ui::theme::colors(dark);
    let left_pad = insets.leading + 12.0;
    let right_pad = if insets.trailing > 0.0 {
        insets.trailing + 2.0
    } else if cfg!(target_os = "macos") {
        14.0
    } else {
        12.0
    };
    let left = row()
        .key(TITLEBAR_LEFT)
        .center_y()
        .gap(4.0)
        .children(leading_control)
        .child(titlebar_menu(state, dark, layer));
    let toggle = super::theme_toggle_slot(state, dark, layer);

    // Layout reads invalidate this view when the locale or Back button
    // changes the measured controls. Reserve room for the menu on the
    // initial frame before its intrinsic size has been measured.
    let left_width = rune::memo::layout_with(TITLEBAR_LEFT, |rect| rect[2])
        .unwrap_or(if in_window_menu() { 320.0 } else { 32.0 });
    let right_width =
        rune::memo::layout_with("datazen-theme-toggle", |rect| rect[2]).unwrap_or(32.0);
    let safe_inset = (left_pad + left_width).max(right_pad + right_width);
    let title = row()
        .key("datazen-titlebar-title")
        .pin(Some(safe_inset), Some(0.0), Some(safe_inset), Some(0.0))
        .min_w(0.0)
        .center()
        .child(
            text(label)
                .key("datazen-titlebar-label")
                .font(TextStyle::new(12.0, 500.0).lh(18.0))
                .min_w(0.0)
                .shrink()
                .truncate()
                .color(colors.titlebar_fg),
        );

    row()
        .key("datazen-titlebar")
        .window_drag()
        .w_full()
        .h(TITLEBAR_HEIGHT)
        .center_y()
        .justify_between()
        .pl(left_pad)
        .pr(right_pad)
        .fill(colors.titlebar)
        .child(title)
        .child(left)
        .child(toggle)
}

pub(super) fn in_window_menu() -> bool {
    cfg!(any(target_os = "linux", target_os = "windows"))
}

fn theme(state: &AppState) -> MenuBarTheme {
    match state.theme_mode() {
        ThemeMode::Light => MenuBarTheme::Light,
        ThemeMode::Dark => MenuBarTheme::Dark,
        ThemeMode::System => MenuBarTheme::System,
    }
}

fn menus(state: &AppState) -> Vec<MenuBarMenu> {
    supported_menus(
        theme(state),
        state.desktop.supports_native_transfer(),
        state.supports_tools_backup(),
        state.has_query_shortcut_context(),
        state.desktop.supports_native_app_archive(),
    )
}

fn supported_menus(
    theme: MenuBarTheme,
    native_tools: bool,
    backup: bool,
    query_shortcuts: bool,
    profile_archive: bool,
) -> Vec<MenuBarMenu> {
    let keep = |id: &str| match id {
        "new-connection" | "open-settings" | "theme-light" | "theme-dark" | "theme-system"
        | "workflow" | "dashboard" | "fullscreen" | "help-docs" | "help-report" => true,
        "schema-diff" | "data-sync" | "data-transfer" => native_tools,
        "import-connections" => true,
        "export-config" | "import-config" => profile_archive,
        "backup" => backup,
        _ => false,
    };
    let mut menus = build_menus(theme);
    for menu in &mut menus {
        // Keep the original group boundaries without orphaned or doubled
        // separators when the intervening unsupported actions are hidden.
        let mut items = Vec::new();
        let mut separator: Option<MenuBarItem> = None;
        for mut item in std::mem::take(&mut menu.items) {
            if item.separator && !items.is_empty() {
                separator = Some(item);
            } else if keep(&item.id) {
                if item.id == "import-connections" {
                    // Only file import has a mounted native dialog and a live parse/confirm port.
                    item.children.retain(|child| child.id == "import-connections-file");
                    if item.children.is_empty() {
                        continue;
                    }
                }
                items.extend(separator.take());
                if item.id == "new-connection" && query_shortcuts {
                    // File still offers the explicit action, but Ctrl+N now
                    // belongs to the connected SQL workspace.
                    item.shortcut = None;
                }
                items.push(item);
            }
        }
        menu.items = items;
    }
    menus
}

fn open(state: &mut AppState, id: &str) {
    state.theme_toggle_open = false;
    if state.titlebar_menu.open_menu.as_deref() != Some(id) {
        state.titlebar_menu.open_submenu = None;
    }
    state.titlebar_menu.open_menu = Some(id.to_owned());
}

pub(super) fn titlebar_menu(state: &AppState, dark: bool, layer: &mut Vec<El>) -> El {
    let host = row().key("menu-bar-host").h(28.0).center_y().min_w(0.0);
    if !in_window_menu() {
        return host;
    }
    let entries = menus(state);
    host.child(
        MenuBar::new(&entries, state.titlebar_menu.open_menu.as_deref())
            .controlled_submenu(state.titlebar_menu.open_submenu.as_deref(), |state: &mut AppState, id, open| {
                if open {
                    state.titlebar_menu.open_submenu = Some(id.to_owned());
                } else if state.titlebar_menu.open_submenu.as_deref() == Some(id) {
                    state.titlebar_menu.open_submenu = None;
                }
            })
            .on_open(open)
            .on_hover(open)
            .on_close(|state: &mut AppState| {
                state.titlebar_menu.open_menu = None;
                state.titlebar_menu.open_submenu = None;
            })
            .on_select_action(dispatch)
            .on_navigate(|state: &mut AppState, id, forward| {
                if let Some(next) = next_menu_id(&menus(state), id, forward) {
                    open(state, &next);
                }
            })
            .build(state, dark, layer),
    )
}

// File pointer actions and their shortcuts must respect the same
// foreground connection draft before opening another dialog.
fn can_open_file_dialog(state: &AppState) -> bool {
    !crate::native_app_archive::active(state)
        && state.connection_rename.is_none()
        && !state.connection_dialog_open
        && !state.import_dialog_open
        && !state.native_object_search_is_current()
}

fn dispatch(state: &mut AppState, id: &str, tx: &mut Tx) {
    match route_menu_action(id) {
        MenuBarAction::SetTheme(mode) => state.save_theme_mode(match mode {
            MenuBarTheme::Light => ThemeMode::Light,
            MenuBarTheme::Dark => ThemeMode::Dark,
            MenuBarTheme::System => ThemeMode::System,
        }),
        MenuBarAction::OpenSchemaDiff => {
            #[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
            if crate::app::native_sync_window::open_schema_or_focus(state, tx) {
                return;
            }
            open_embedded_schema_diff(state);
        }
        MenuBarAction::OpenDataSync => {
            #[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
            if crate::app::native_sync_window::open_or_focus(state, tx) {
                return;
            }
            open_embedded_data_sync(state);
        }
        MenuBarAction::OpenDataTransfer => {
            #[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
            if crate::app::native_sync_window::open_transfer_or_focus(state, tx) {
                return;
            }
            open_embedded_data_transfer(state);
        }
        MenuBarAction::OpenBackup { restore: false } => state.open_native_backup_tool(),
        MenuBarAction::ToggleFullscreen => tx.toggle_full_screen(),
        MenuBarAction::OpenDocs => {
            let url = datazen_ui_api::build_docs_url(state.builtin_language().code(), None);
            let _ = tx.open_url(&url);
        }
        MenuBarAction::OpenReportIssue => {
            // Fixed public destination, handled by Rune's URL policy.
            let _ = tx.open_url(REPORT_ISSUE);
        }
        MenuBarAction::EmitMenuAction(id) => match id.as_str() {
            "new-connection" if can_open_file_dialog(state) => state.open_connection_dialog(),
            "import-connections-file" if can_open_file_dialog(state) => state.open_import_dialog(),
            "export-config" if can_open_file_dialog(state) => {
                crate::native_app_archive::choose(state, crate::native_app_archive::Intent::Export, tx);
            }
            "import-config" if can_open_file_dialog(state) => {
                crate::native_app_archive::choose(state, crate::native_app_archive::Intent::Import, tx);
            }
            "open-settings" => state.open_settings(None),
            "workflow" => state.select(Section::Workflows),
            "dashboard" => state.select(Section::Dashboards),
            _ => {}
        },
        _ => {}
    }
}

pub(crate) fn open_embedded_schema_diff(state: &mut AppState) {
    native_tool(state, NativeTool::SchemaDiff);
}

pub(crate) fn open_embedded_data_sync(state: &mut AppState) {
    native_tool(state, NativeTool::SyncPreview);
}

pub(crate) fn open_embedded_data_transfer(state: &mut AppState) {
    native_tool(state, NativeTool::Transfer);
}

fn native_tool(state: &mut AppState, tool: NativeTool) {
    if !state.desktop.supports_native_transfer() {
        return;
    }
    state.select(Section::Tools);
    if state.active == Section::Tools {
        state.show_native_transfer_tool(tool);
    }
}

/// Same actions as the visible File items, via Rune's normalized Ctrl chords.
/// Do not reset an already open connection draft.
pub(crate) fn shortcut(state: &mut AppState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if !in_window_menu()
        || !can_open_file_dialog(state)
        || !ev.mods.cmd
        || ev.mods.alt
        || ev.mods.shift
        || ev.mods.logo
    {
        return false;
    }
    let id = match ev.key {
        Key::Command('n') => "new-connection",
        Key::Command(',') => "open-settings",
        _ => return false,
    };
    if tx.key_repeat() {
        return true;
    }
    state.titlebar_menu.open_menu = None;
    state.theme_toggle_open = false;
    dispatch(state, id, tx);
    true
}
