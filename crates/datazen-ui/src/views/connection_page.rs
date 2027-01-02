
use super::*;
use crate::ui::prelude::*;

use crate::constants::*;
use crate::splitter;
use crate::state_def::AppState;
use crate::types::Section;
use datazen_ui_api::WorkspaceApi;
use rune::tok;
use rune::Cx;

pub fn connection_page(state: &AppState, cx: &mut Cx<AppState>) -> El {
    state.shell.system_dark.set(cx.system_dark());
    let dark = state.dark_theme();
    let theme = crate::ui::theme::app_theme(dark);
    let chrome = cx.chrome_insets();

    let mut layer = modal_layer(state, theme, dark);
    crate::app::native_workspace_sql_file::mount(state, dark, &mut layer);
    crate::app::dropped_sql::mount(state, dark, &mut layer);
    crate::workspace_state::query_error_retry::mount(state, dark, &mut layer);
    let mut rail_hints = Vec::new();

    let titlebar = connection_titlebar(state, dark, chrome, &mut layer);
    let mut dashboard_body_overlays = Vec::new();

    let body = layout::full_row("datazen-body").flex_height().min_w(0.0);

    let body = if state.active == Section::Settings {
        body.child(settings_page(state, theme, dark, &mut layer).h_full())
    } else {
        let mut body = body.child(rail_view(state, dark, &mut rail_hints));
        if matches!(state.active, Section::Connections | Section::Workspace) {
            if state.connection.navigator_hidden {
                body = body.child(crate::ui::nav::nav_toolbar_button(
                    "navigator-show-sidebar",
                    &crate::icons::ICON_PANEL_LEFT_OPEN,
                    crate::i18n::t("connWin.expandSidebar"),
                    theme,
                    |state: &mut AppState| state.connection.navigator_hidden = false,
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
        let embedded = match state.active {
            Section::Dashboards => {
                Some(page_body(state, theme, dark, &mut dashboard_body_overlays))
            }
            Section::Workflows | Section::WorkspacePages | Section::Wapps | Section::Tools => {
                Some(page_body(state, theme, dark, &mut layer))
            }
            _ => None,
        };
        if let Some(page) = embedded {
            body.child(
                layout::split_column("datazen-page")
                    .fit_height()
                    .child(page.h_full()),
            )
        } else {
            body.child(connection_content(state, theme, dark, &mut layer))
        }
    };

    layout::full_column("datazen-root")
        .h_full()
        .fill(theme.bg)
        .on_key_preview(crate::views::content_view::query_detail_key_preview)
        .on_paste(|state: &mut AppState, text, _| {
            if let Some(yaml) = state.focused_workflow_yaml_mut().filter(|yaml| yaml.focused()) {
                yaml.insert(text);
            } else if state.active == Section::Workspace
                && !state.database_row_er_foreground()
                && !query_selected(state)
                && state.table.active.grid.has_page()
                && state.table.active.grid.is_editable()
            {
                state.table.active.grid.paste_tsv(text);
            }
        })
        .child(
            layout::pane("rune-connection-page")
                .min_w(0.0)
                .child(titlebar)
                .child(
                    layout::full_row("menu-dismiss-scope")
                        .flex_height()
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

fn connection_content(state: &AppState, theme: tok::Theme, dark: bool, layer: &mut Vec<El>) -> El {
    let vm = crate::views::content_view::ContentViewVm::from_host(state);
    connection_content_with_vm(state, theme, dark, &vm, layer)
}

fn plain_content_view(vm: &crate::views::content_view::ContentViewVm) -> bool {
    !vm.show_drawers() && vm.document_vm.is_none()
}

pub(super) fn plain_connections_home(
    state: &AppState,
    vm: &crate::views::content_view::ContentViewVm,
) -> bool {
    state.active == Section::Connections
        && state.connection.desktop_connections.is_some()
        && !state.visible_profiles().is_empty()
        && (state.connection.connect_loading.is_none()
            || super::connection_open_view::shows_connecting_open(state))
        && plain_content_view(vm)
}

pub(super) fn plain_connected_sql_home(
    state: &AppState,
    vm: &crate::views::content_view::ContentViewVm,
) -> bool {
    !vm.has_active_panel
        && plain_content_view(vm)
        && super::connection_workspace_home::empty_connected_sql_home(state)
}

pub(super) fn plain_live_file_table(
    state: &AppState,
    vm: &crate::views::content_view::ContentViewVm,
) -> bool {
    super::workspace::live_file_table_page(state) && plain_content_view(vm)
}

fn plain_query_workspace(state: &AppState, vm: &crate::views::content_view::ContentViewVm) -> bool {
    state.active == Section::Workspace
        && state.connection.native_kv.is_none()
        && !state.ai.ai_chat_open
        && super::workspace::query_selected(state)
        && plain_content_view(vm)
}

pub fn connection_content_with_vm(
    state: &AppState,
    theme: tok::Theme,
    dark: bool,
    vm: &crate::views::content_view::ContentViewVm,
    layer: &mut Vec<El>,
) -> El {
    let plain_query = plain_query_workspace(state, vm);
    let plain_table = plain_live_file_table(state, vm);
    let plain_home = plain_connections_home(state, vm);
    let connected_home = plain_connected_sql_home(state, vm);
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
    layout::split_column("datazen-page")
        .h_full()
        .px(page_inset)
        .py(page_inset)
        .gap(sibling_gap)
        .fill(theme.bg)
        .child(crate::views::content_view::build(
            state, theme, dark, vm, layer,
        ))
        .child({
            let mut doc_slot = layout::flexible_row("doc-view-host");
            if let Some(document) = vm.document_vm.as_ref() {
                let mut doc_layer = Vec::new();
                crate::views::document_connection_view::build::<AppState>(
                    document,
                    None,
                    dark,
                    &mut doc_layer,
                );
                doc_slot = doc_slot.flex_height().children(doc_layer);
            } else {
                doc_slot = doc_slot.size(0.0, 0.0);
            }
            doc_slot
        })
}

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
        Section::WorkspacePages | Section::Wapps | Section::Tools => {
            state.active.label().to_owned()
        }
        Section::Connections | Section::Workspace => {
            let connection_id = if state.active == Section::Workspace && state.session_open() {
                state.connection.desktop_connection.as_deref().or_else(|| {
                    state
                        .workspace
                        .session()
                        .map(|session| session.connection_id.as_str())
                })
            } else if state.active == Section::Connections {
                state
                    .connection.failed_connection_open
                    .as_ref()
                    .map(|(id, _)| id.as_str())
                    .or(state.connection.connecting_connection_id.as_deref())
            } else {
                None
            };
            connection_id
                .and_then(|id| state.visible_profile(id))
                .map(|profile| {
                    let driver_label = crate::database_types::db_label(&profile.engine);
                    format!("{} - {driver_label} - DataZen", profile.name)
                })
                .unwrap_or_else(|| t("win.connections").to_owned())
        }
    }
}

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

    if state.active == Section::Settings {
        left_width += BACK_WIDTH + CONTROL_GAP;
        let back = |state: &mut AppState, tx: &mut Tx| {
            state.leave_settings();
            tx.focus("rail-settings", tx.by_keys() || tx.focus_visible());
        };
        left = left.child(crate::ui::dialog::focused_enter(
            crate::ui::button::action("settings-back", t("common.back"))
                .h(28.0)
                .w(BACK_WIDTH)
                .center()
                .radius(crate::ui::BUTTON_RADIUS)
                .hover(c.surface_raised)
                .hover_group()
                .on_press(back)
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
