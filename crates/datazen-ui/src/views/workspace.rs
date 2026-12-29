//! View functions for the DataZen Rune UI.
#![allow(unused_imports)]

use super::*;
use crate::i18n::t;

use crate::constants::*;
use crate::icons::{self, section_icon};
use crate::state_def::{AppState, StructureState, WidgetBarsState};
use crate::types::{ResultView, Section, TableView, Tool};
use crate::{splitter, sql_editor};
use datazen_ui_api::{
    ColumnDraft, ConnectionProfile, DashboardWidget, MemoryWorkspace, ProgressSnapshot, QueryApi,
    Setting, SettingsApi, TabKind, Workflow, WorkflowStepResult, WorkspaceApi,
};
use rune::tok::{self, type_};
use rune::{col, row, text, Color, Cx, El};

use crate::ui::palette;
use rune::{FileDialogOptions, TextEdit, Tx};

// The windows/workspace subtree ports. One mod line per ported React file;
// the workspace/ directory mirrors the React layout (WappIcon.tsx is its
// first port — the manifest-icon-or-puzzle glyph the wapp page shell,
// default cards, navigator and tab bar reuse).
mod native_explain;
pub(crate) mod native_query_export;
mod pages_route;
pub(crate) mod published_query_export;
mod query_context_menu;
mod query_error;
pub(crate) mod query_favorite_ui;
mod query_history;
mod query_history_clear;
mod query_library;
mod query_result_layout;
mod query_results;
mod query_snippets_menu;
mod query_toolbar;
pub mod wapp_icon;
// T067: the host-side shell around a sandboxed wapp page — the lazy entry
// resolve with its per-wapp cache, the 10s load watchdog, the reload/retry
// recovery and the loading/missing/ready body branches.
pub mod wapp_page_shell;
// Native page-host seam for an isolated contributed page surface.
pub mod wapp_page_host;
// T111: the workspace mode's default right-hand view — the wapp-page card
// grid (icon well, title, description, version byline) and the empty
// state's jump-to-extensions shortcut.
pub mod workspace_default_cards;
// T145: the workspace mode's left rail — one item per page contributed by
// an enabled wapp (icon, title, description) with the active tab tinted,
// and the empty state's jump-to-extensions escape hatch.
pub mod workspace_navigator;
// T174: the workspace tab strip — one entry per open wapp page tab (icon,
// truncated title, hover-revealed close) with the active tab's accent
// underline; renders nothing while no tab is open.
pub mod workspace_tab_bar;
// T200: the workspace mode's capstone layout — the navigator rail, the
// resize seam, the tab strip over the default card grid or the stacked
// preserved shells, plus the three host effects (the initial wapp load,
// the external-refresh diff-close, the `wapps:open-page` deep link).
pub mod workspace_view;
// T224: the workspace pages derivation — the flattened enabled-wapp ×
// contributed-page rows (install order, per-page title fallback) plus the
// `wapps:open-page` event name/payload, the tab key builder and the
// resolve-then-open `openWappPage` the navigator, cards and deep link share.
pub mod workspace_pages;

pub(crate) fn poll_workspace_pages(state: &mut AppState, tx: &mut Tx) -> bool {
    pages_route::poll(state, tx)
}

pub fn page_body(state: &AppState, theme: tok::Theme, dark: bool, layer: &mut Vec<El>) -> El {
    match state.active {
        Section::Connections => connection_list(state, theme, dark),
        Section::Workspace => workspace_body(state, theme, dark, layer),
        Section::WorkspacePages => pages_route::view(state, dark),
        Section::Settings => settings_page(state, theme, dark, layer),
        Section::Tools => tools_page(state, theme, dark, layer),
        Section::Dashboards => dashboards_page(state, theme, dark, layer),
        // T145: the workflow window's page port — the lite editor that stood
        // here until this port swapped the whole section.
        Section::Workflows => workflow_page(state, theme, dark, layer),
        Section::Wapps => wapp_management_page(state, theme, dark),
    }
}

/// The areas the migration has not reached. Each says so, and says where
/// the product still serves it: the React interface, which stays.
/// The workspace is driven by the tabs: a query tab shows the SQL editor above the
/// results, a loaded table page shows the grid, and anything else is an empty state.
/// The old standalone editor and demo-grid sections are no longer product pages.
pub fn workspace_body(state: &AppState, theme: tok::Theme, dark: bool, layer: &mut Vec<El>) -> El {
    if let Some(workbench) = &state.native_kv {
        return super::native_kv::workbench_view(state, workbench, theme, dark);
    }
    crate::data_grid::freeze::mount_menu(state, dark, layer);
    crate::data_grid::date_picker::mount(state, dark, layer);
    crate::data_grid::binary_load::mount(state, dark, layer);
    crate::data_grid::native_column_stats::mount(state, dark, layer);
    crate::data_grid::native_column_presentation::mount(state, dark, layer);
    let table_selected = state
        .tabs
        .selected()
        .is_some_and(|tab| tab.kind == TabKind::Table);
    let content = if let Some((database, schema)) = state.visible_er_schema() {
        super::er::open_table::mount(state, dark, layer);
        er_view(state, database, schema, theme, dark)
    } else if let Some(editor) = crate::native_create_table::view(state, dark) {
        editor
    } else if query_selected(state) {
        query_workspace(state, theme, dark, layer)
    } else if let Some(error) = state
        .table_read_error
        .as_ref()
        .filter(|_| table_selected && !state.selected_bound_view())
    {
        col()
            .key("table-read-error")
            .w_full()
            .padding(16.0)
            .gap(8.0)
            .child(
                text(error.clone())
                    .font(type_::LABEL)
                    .color(theme.text)
                    .w_full(),
            )
            .children(state.table_page_size_retry_owner().map(|(owner, read)| {
                rune_kit::Button::new(t("common.retry"))
                    .on_press(move |state: &mut AppState| state.retry_table_page_size(&owner, read))
                    .build(crate::ui::kit::kit(dark))
                    .key("table-page-size-retry")
            }))
    } else if let Some(owner) = state.selected_bound_table() {
        if state.bound_structure_is_current(owner) {
            table_workspace(state, theme, dark, layer)
        } else {
            super::notice_row("bound-table-stale", t("ddl.loadFailed"), theme)
        }
    } else if table_selected && state.grid.has_page() {
        // A retained table page is not active after its last tab is closed.
        table_workspace(state, theme, dark, layer)
    } else if let Some(home) =
        super::connection_workspace_home::connected_sql_home(state, theme, dark)
    {
        home
    } else if state.connected_global_history_owner().is_some() {
        col()
            .key("connected-home-recent")
            .w_full()
            .padding(20.0)
            .child(super::connections_home::recent_queries_card(state, dark))
    } else {
        workspace_empty(theme)
    };
    let content = if let Some(notice) = super::navigator_saved_delete::workspace_notice(state) {
        col()
            .key("workspace-saved-delete-feedback")
            .w_full()
            .h_full()
            .child(super::notice_row(
                "workspace-saved-delete-notice",
                notice,
                theme,
            ))
            .child(col().grow(1.0).min_h(0.0).w_full().child(content))
    } else {
        content
    };
    if !state.ai_chat_open {
        return content;
    }
    // T009-S7: the AI assistant aside (React `ContentViewDrawers`'s
    // right-hand `<aside>`) rides beside the workspace content; the
    // content takes the leftover width and the panel's header selects
    // push their listboxes into the root-level `layer`.
    row()
        .key("workspace-with-ai-chat")
        .w_full()
        .h_full()
        .child(
            col()
                .key("workspace-content")
                .grow(1.0)
                .min_w(0.0)
                .min_h(0.0)
                .child(content),
        )
        .child(ai_chat_aside(state, theme, dark, layer))
}

/// The ER page: one box per table of the open schema. Wide tables (more than 12
/// columns) draw collapsed, showing the column count. Boxes drag; their
/// positions live in UI state.
pub fn workspace_empty(theme: tok::Theme) -> El {
    col()
        .key("workspace-empty")
        .w_full()
        .h(220.0)
        .px(20.0)
        .py(20.0)
        .gap(12.0)
        .radius(12.0)
        .fill(theme.control_off)
        .child(text("No tab open").font(type_::TITLE).color(theme.text))
        .child(
            text(
                "Open a table from the session object tree, or start a new query from the sidebar.",
            )
            .font(type_::LABEL)
            .color(theme.text_secondary)
            .w_full(),
        )
}
/// The stock SQLite table route, not a stale page, query result, or drawer.
pub(super) fn live_sqlite_table_page(state: &AppState) -> bool {
    state.live_native_table_page()
        && state.desktop_connection.as_ref().is_some_and(|id| {
            state.desktop_connections.as_ref().is_some_and(|profiles| {
                profiles
                    .iter()
                    .any(|profile| &profile.id == id && profile.engine == "sqlite")
            })
        })
}

pub fn table_workspace(state: &AppState, theme: tok::Theme, dark: bool, layer: &mut Vec<El>) -> El {
    let title = state
        .tabs
        .selected()
        .map(|tab| tab.title.clone())
        .unwrap_or_default();
    let bound = state.selected_bound_table().is_some();
    let body = match state.table_view {
        TableView::Columns if state.selected_bound_view() => {
            super::structure_view::bound_view(state, &title, dark)
        }
        TableView::Columns if bound => super::bound_columns_view(state, theme),
        TableView::Data if state.selected_bound_view() && state.table_read_error.is_some() => {
            let error = state.table_read_error.as_deref().unwrap_or_default();
            col()
                .key("table-read-error")
                .w_full()
                .grow(1.0)
                .center()
                .padding(16.0)
                .child(
                    crate::ui::copyable::CopyableError::new("view-data-error", error)
                        .build::<AppState>(crate::ui::kit::kit(dark)),
                )
        }
        TableView::Data => {
            // React's DataTable scroll area inherits the parent bg-surface.
            // Give this table canvas that role without changing the status
            // wells, cells, or any query/result-preview surface.
            let table_chrome = live_sqlite_table_page(state) || state.selected_bound_view();
            let live_table = state.live_native_table_page();
            crate::data_grid::filter_sql::mount(state, dark, layer);
            let viewport = if table_chrome {
                crate::ui::theme::colors(dark).surface
            } else {
                theme.control_off
            };
            crate::data_grid::panel(
                state,
                theme.text,
                theme.text_secondary,
                theme.control_off,
                viewport,
                dark,
                table_chrome,
                live_table,
                if bound && !state.selected_bound_view() {
                    None
                } else {
                    crate::data_grid::field_filter::mount(state, dark, layer)
                },
                layer,
            )
        }
        TableView::Ddl => super::ddl_view::table::view(state, &title, dark, layer),
        TableView::Columns => columns_view(state, &title, theme, dark),
        TableView::Indexes => {
            crate::views::native_indexes::mount(state, dark, layer);
            indexes_view(state, &title, theme, dark)
        }
        TableView::ForeignKeys => foreign_keys_view(state, &title, theme),
    };
    let workspace = col().key("table-workspace").w_full();
    let workspace = if matches!(
        state.table_view,
        TableView::Data | TableView::Ddl | TableView::Columns | TableView::Indexes
    ) || state.selected_bound_view()
    {
        // Give each scrolling pane the remaining workspace height.
        workspace.grow(1.0).min_h(0.0)
    } else {
        workspace
    };
    workspace.child(view_switcher(state, dark)).child(body)
}
pub fn view_switcher(state: &AppState, dark: bool) -> El {
    let k = crate::ui::kit::kit(dark);
    let tabs = [
        ("view-data", t("connWin.data"), TableView::Data),
        ("view-columns", t("connWin.structure"), TableView::Columns),
        ("view-indexes", t("connWin.indexes"), TableView::Indexes),
        ("view-fks", t("connWin.foreignKeys"), TableView::ForeignKeys),
        ("view-ddl", t("objectSearch.ddl"), TableView::Ddl),
    ];
    // The original SubTabBar joins the data/structure panel with a square
    // surface-alt strip. Each real action takes its own label width + 20pt
    // insets; the focusable pressed control uses a 2pt bottom indicator
    // instead of tinting the whole selected tab.
    let mut strip = row()
        .key("table-view-switcher")
        .w_full()
        .h(37.0)
        .shrink()
        .fill(k.c.layer_02)
        .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base);
    let selected = state.tabs.selected().map(|tab| tab.id);
    let bound = state.selected_bound_table();
    let is_view = state.selected_bound_view();
    for (key, label, view) in tabs {
        if bound.is_some() && !view.supported_by_bound_table(is_view) {
            continue;
        }
        let mounted_owner = bound.cloned();
        let active = state.table_view == view;
        let activate = move |state: &mut AppState, _: &mut Tx| {
            state.set_mounted_table_view(selected, mounted_owner.as_ref(), view);
        };
        let mut tab = row()
            .key(key)
            .h(36.0)
            .px(20.0)
            .shrink()
            .center_y()
            .role("button")
            .label(label)
            .checked(active)
            .focusable(true)
            .focus_ring(2.0, 2.5, k.c.border_focus)
            .child(
                text(label)
                    .key(format!("{key}-label"))
                    .font(rune::TextStyle::new(
                        13.0,
                        if active { 500.0 } else { 400.0 },
                    ))
                    .color(if active {
                        k.c.text_base
                    } else {
                        k.c.text_muted
                    })
                    .a11y_hidden(),
            )
            .on_press_tx(activate.clone());
        if view == TableView::Ddl || is_view {
            tab = crate::ui::dialog::focused_enter(tab, key.to_owned(), activate);
        }
        if active {
            tab = tab.fill(k.c.page).child(
                row()
                    .key(format!("{key}-active-indicator"))
                    .pin(Some(0.0), None, Some(0.0), Some(0.0))
                    .h(2.0)
                    .fill(k.c.bg_accent)
                    .a11y_hidden(),
            );
        } else {
            tab = tab.hover(k.c.surface_raised);
        }
        strip = strip.child(tab);
    }
    if let Some(target) = bound.filter(|_| is_view) {
        let name = state
            .desktop_connections
            .as_deref()
            .unwrap_or_default()
            .iter()
            .find(|profile| profile.id == target.connection)
            .map_or(target.connection.as_str(), |profile| profile.name.as_str());
        let context_path = super::panel_content_renderer::format_context_path(
            name,
            Some(&target.database),
            Some(&target.schema),
        );
        strip = strip.child(row().grow(1.0)).child(
            row().h(36.0).shrink().px(16.0).center_y().child(
                text(context_path)
                    .key("panel-context-path")
                    .truncate()
                    .font(k.ty.text_xsmall)
                    .color(k.c.text_faint),
            ),
        );
    }
    strip
}

/// E1: the honest state of one table's structure read — a read in flight,
/// its failure sentence, or the "not loaded" hint for an entry that never
/// landed. None when the four segments are there to draw.
pub fn query_workspace(state: &AppState, theme: tok::Theme, dark: bool, layer: &mut Vec<El>) -> El {
    let saved_editor_h =
        splitter::splitter_size(state, QUERY_EDITOR_HEIGHT_KEY, QUERY_EDITOR_HEIGHT_DEFAULT) as f32;
    let explicit_split = state.layout_size(QUERY_EDITOR_HEIGHT_KEY).is_some()
        || state
            .splitter_preview
            .as_ref()
            .is_some_and(|(region, _)| region == QUERY_EDITOR_HEIGHT_KEY);
    let running = state.query_loading_for_editor() || state.native_query_selected();

    let notice = state.query_notice.as_ref().map(|msg| {
        row().key("query-notice").w_full().h(20.0).center_y().child(
            text(msg.clone())
                .font(type_::LABEL)
                .color(theme.text_secondary),
        )
    });

    let selected_result = state
        .selected_query_result
        .and_then(|id| state.query_result_tabs.iter().find(|tab| tab.id == id));
    let execution_stats = selected_result.and_then(|tab| tab.execution_stats);
    let selected_error = selected_result.and_then(|tab| {
        tab.error_key.map(|key| {
            (
                tab.id,
                key,
                tab.error_copied_until.is_some(),
                tab.error_message.as_deref(),
            )
        })
    });
    let elapsed_ms = execution_stats.map(|stats| stats.elapsed_ms);
    let command_stats = execution_stats
        .and_then(|stats| stats.affected_rows.map(|count| (count, stats.elapsed_ms)));
    let explain_owner = native_explain::selected_owner(state);
    let explain = native_explain::panel(state, theme, dark);
    let tab_strip_height = if state.query_result_tabs.len() > 1 {
        29.0
    } else {
        0.0
    };
    let automatic_state_height = if running {
        Some(query_result_layout::QUERY_RUNNING_RESULT_HEIGHT + tab_strip_height)
    } else if selected_error.is_some() || command_stats.is_some() || explain_owner.is_some() {
        Some(query_result_layout::QUERY_STATE_RESULT_HEIGHT + tab_strip_height)
    } else {
        None
    };
    let editor_h = if explicit_split {
        saved_editor_h
    } else {
        automatic_state_height
            .and_then(query_result_layout::automatic_editor_height)
            .unwrap_or(saved_editor_h)
    };
    let uses_table_result = selected_error.is_none()
        && command_stats.is_none()
        && explain.is_none()
        && state.effective_result_view() == ResultView::Table
        && state.result_grid.is_some();
    let uses_chart_result = selected_error.is_none()
        && command_stats.is_none()
        && explain.is_none()
        && state.effective_result_view() == ResultView::Chart
        && state.result_grid.is_some();
    let live_table =
        uses_table_result && selected_result.is_some() && state.desktop_connection.is_some();
    let adaptive_table = live_table || (uses_table_result && explicit_split);
    let auto_table = live_table && !explicit_split;
    let result_body = if running {
        Some(query_result_layout::running_host(!explicit_split, dark))
    } else {
        match (
            explain_owner.is_some(),
            selected_error,
            command_stats,
            &state.result_grid,
        ) {
            (true, ..) => None,
            (false, Some((tab, key, copied, message)), _, _) => {
                Some(query_error::view(state, tab, key, copied, message, dark))
            }
            (false, None, Some((affected_rows, execution_time_ms)), _) => {
                use crate::views::result_workspace::execution_summary_card::{
                    build, ExecutionSummaryCardVm, SummaryResultVm,
                };
                let summary = ExecutionSummaryCardVm {
                    result: SummaryResultVm {
                        rows_affected: Some(affected_rows),
                        execution_time_ms,
                        ..SummaryResultVm::default()
                    },
                    copied: false,
                };
                Some(
                    col()
                        .key("result-workspace")
                        .w_full()
                        .child(build::<AppState>(&summary, None, None, dark)),
                )
            }
            (false, None, None, Some(grid)) => Some(query_results::mount(
                state,
                grid,
                theme,
                dark,
                elapsed_ms,
                execution_stats.and_then(|stats| stats.truncated_to),
                adaptive_table,
                layer,
            )),
            (false, None, None, None) => None,
        }
    };

    let result_body = if !running
        && explain_owner.is_none()
        && (state.result_grid.is_none() || selected_error.is_some() || command_stats.is_some())
    {
        if let Some(export) = published_query_export::mount(state, dark) {
            Some(
                col()
                    .w_full()
                    .min_h(0.0)
                    .child(export)
                    .children(result_body),
            )
        } else {
            result_body
        }
    } else {
        result_body
    };

    // A saved/user-adjusted split only applies when something actually owns
    // the space below it. The idle view has a single shortcut footer.
    let split = running
        || state.native_query_selected()
        || !state.query_result_tabs.is_empty()
        || explain.is_some()
        || result_body.is_some();
    let editor = col()
        .key("query-editor-pane")
        .w_full()
        .min_w(0.0)
        .min_h(QUERY_EDITOR_HEIGHT_MIN as f32)
        .border_sides([0.0, 0.0, 1.0, 0.0], theme.separator)
        .child(
            state
                .query_tool_view(theme, dark)
                .unwrap_or_else(|| crate::sql_editor::query_panel(state, theme.text, dark)),
        );
    let bottom_history = state.query_sidebar_shows(crate::types::QuerySidebarPanel::History)
        && !state.query_sidebar_shows(crate::types::QuerySidebarPanel::Favorites);
    let editor = if bottom_history {
        editor.grow(1.)
    } else if uses_chart_result && explicit_split {
        editor
            .h(editor_h.min(query_result_layout::chart_editor_max().unwrap_or(editor_h)))
            .shrink()
    } else if split && !auto_table && !uses_chart_result {
        editor.h(editor_h).shrink()
    } else {
        editor.grow(1.0)
    };

    query_context_menu::mount(state, dark, layer);
    query_history::mount_menu(state, dark, layer);
    query_history_clear::mount(state, dark, layer);
    query_favorite_ui::mount(state, dark, layer);
    query_snippets_menu::mount(state, dark, layer);
    native_query_export::dialog(state, dark, layer);
    published_query_export::dialog(state, dark, layer);
    crate::query_database_switch::mount(state, dark, layer);
    crate::native_query_transactions::mount(state, dark, layer);
    crate::query_editor_tabs::execution_ask::mount(state, dark, layer);
    crate::query_editor_tabs::execution_review::mount(state, dark, layer);
    super::result_workspace::live_write::preview(state, dark, layer);
    let mut main = col()
        .key("query-main")
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .h_full()
        .child(query_toolbar::view(state, theme, dark, layer))
        .child(editor)
        .children(notice);

    if bottom_history {
        // History temporarily occupies the results area. Keep result tabs and their split untouched.
        let key = crate::constants::QUERY_HISTORY_HEIGHT_KEY;
        let max = rune::memo::layout_with("query-main", |rect| {
            (rect[3] as u32).saturating_sub(QUERY_EDITOR_HEIGHT_MIN + 60)
        })
        .unwrap_or(420)
        .clamp(120, 520);
        let height = splitter::splitter_size(state, key, 240).clamp(120, max);
        main = main
            .child(splitter::splitter_handle_reversed(
                state,
                key,
                splitter::SplitAxis::Horizontal,
                120,
                max,
                240.min(max),
            ))
            .child(
                col()
                    .key("query-history-dock")
                    .w_full()
                    .h(height as f32)
                    .child(
                        col()
                            .key("query-sidebar-pane")
                            .w_full()
                            .h_full()
                            .child(query_sidebar(
                                state,
                                theme,
                                dark,
                                crate::types::QuerySidebarPanel::History,
                                false,
                            )),
                    ),
            );
    } else if split {
        let rendered_editor = (uses_table_result || uses_chart_result)
            .then(|| rune::memo::layout_with("query-editor-pane", |rect| rect[3].round() as u32))
            .flatten()
            .filter(|height| *height >= QUERY_EDITOR_HEIGHT_MIN);
        let axis = splitter::SplitAxis::Horizontal;
        let editor_split = if let Some(height) = rendered_editor {
            splitter::splitter_handle_at_layout(
                state,
                QUERY_EDITOR_HEIGHT_KEY,
                axis,
                QUERY_EDITOR_HEIGHT_MIN,
                QUERY_EDITOR_HEIGHT_MAX,
                QUERY_EDITOR_HEIGHT_DEFAULT,
                height,
            )
        } else {
            splitter::splitter_handle(
                state,
                QUERY_EDITOR_HEIGHT_KEY,
                axis,
                QUERY_EDITOR_HEIGHT_MIN,
                QUERY_EDITOR_HEIGHT_MAX,
                QUERY_EDITOR_HEIGHT_DEFAULT,
            )
        };
        main = main.child(editor_split.h(6.0).fill(theme.separator.alpha(0.25)));
        let tabs = query_results::tabs(state, dark, explain_owner);
        if uses_chart_result {
            main = main.child(query_result_layout::chart_host(
                !explicit_split,
                tabs,
                result_body,
            ));
        } else if let Some(grid) = state.result_grid.as_ref().filter(|_| adaptive_table) {
            main = main.child(query_result_layout::table_host(
                state,
                grid,
                dark,
                auto_table,
                tabs,
                result_body,
            ));
        } else {
            main = main.children(tabs).children(explain).children(result_body);
        }
    } else {
        main = main.child(
            row()
                .key("query-results")
                .w_full()
                .h(30.0)
                .center_y()
                .justify_center()
                .child(
                    text(query_idle_execute_hint(
                        state.uses_alternate_execute_shortcut(),
                    ))
                    .key("query-idle-hint")
                    .color(crate::ui::kit::kit(dark).c.text_muted)
                    .font(rune::TextStyle::new(12.0, 400.0)),
                ),
        );
    }

    let workspace = row().key("query-tab").w_full().h_full().gap(0.0);
    let lanes = row().key("query-dual-layout").h_full().gap(0.0);
    use crate::types::QuerySidebarPanel::{Favorites, History, Snippets};
    let favorites = state.query_sidebar_shows(Favorites);
    let history = state.query_sidebar_shows(History);
    let pane = |panel, width, dual| {
        let key = match panel {
            Favorites => "query-favorites-dock",
            History => "query-history-dock",
            Snippets => "query-saved-snippets-dock",
        };
        col().key(key).w(width as f32).shrink().h_full().child(
            col()
                .key("query-sidebar-pane")
                .w_full()
                .h_full()
                .child(query_sidebar(state, theme, dark, panel, dual)),
        )
    };
    if favorites && history {
        let preferred = splitter::splitter_size(state, QUERY_SIDEBAR_WIDTH_KEY, 256);
        let sizes = query_library::content_width()
            .and_then(|width| query_library::dual_widths(width, preferred, preferred).ok());
        let (left, right) = sizes.map_or(
            (query_library::DUAL_PANE_MIN, query_library::DUAL_PANE_MIN),
            |sizes| (sizes.left, sizes.right),
        );
        let gutter = |key| {
            col()
                .key(key)
                .w(1.0)
                .h_full()
                .shrink()
                .fill(theme.separator)
        };
        let pair = lanes
            .child(main.min_w(query_library::DUAL_EDITOR_MIN as f32))
            .child(gutter("query-favorites-dock-gutter"))
            .child(pane(Favorites, left, true))
            .child(gutter("query-history-dock-gutter"))
            .child(pane(History, right, true));
        return workspace.child(query_library::dock_viewport(
            if sizes.is_some() {
                pair.w_full().min_w(0.0)
            } else {
                pair.w(query_library::DUAL_CONTENT_MIN as f32)
            },
            sizes.is_none(),
        ));
    }
    let panel = if favorites {
        Favorites
    } else if state.query_sidebar_shows(Snippets) {
        Snippets
    } else {
        return workspace.child(query_library::dock_viewport(
            lanes.w_full().child(main),
            false,
        ));
    };
    let default_width = match panel {
        Favorites | History => 256,
        Snippets => QUERY_SIDEBAR_WIDTH_DEFAULT,
    };
    let width = splitter::splitter_size(state, QUERY_SIDEBAR_WIDTH_KEY, default_width);
    let pane = pane(panel, width, false);
    // A standalone history panel already occupies the results area.
    // The existing inner Snippets tab remains a saved-only pane.
    let lanes = match panel {
        Favorites | History => lanes
            .child(main)
            .child(splitter::splitter_handle_reversed(
                state,
                QUERY_SIDEBAR_WIDTH_KEY,
                splitter::SplitAxis::Vertical,
                QUERY_SIDEBAR_WIDTH_MIN,
                QUERY_SIDEBAR_WIDTH_MAX,
                default_width,
            ))
            .child(pane),
        Snippets => lanes
            .child(pane)
            .child(splitter::splitter_handle(
                state,
                QUERY_SIDEBAR_WIDTH_KEY,
                splitter::SplitAxis::Vertical,
                QUERY_SIDEBAR_WIDTH_MIN,
                QUERY_SIDEBAR_WIDTH_MAX,
                default_width,
            ))
            .child(main),
    };
    workspace.child(query_library::dock_viewport(
        lanes.w_full().min_w(0.0),
        false,
    ))
}

#[cfg(target_os = "linux")]
fn query_idle_execute_hint(alternate: bool) -> String {
    use rune::{Chord, ChordKey, ChordMod};

    let key = if alternate {
        ChordKey::Char('r')
    } else {
        ChordKey::Enter
    };
    let shortcut = Chord::new(key).with(ChordMod::Primary).label();
    t("query.nativeExecuteShortcut.idleLinux").replace("{shortcut}", &shortcut)
}

#[cfg(not(target_os = "linux"))]
fn query_idle_execute_hint(alternate: bool) -> String {
    t(if alternate {
        "query.nativeExecuteShortcut.idleModR"
    } else {
        "query.shortcutHint"
    })
    .to_owned()
}

fn query_sidebar(
    state: &AppState,
    theme: tok::Theme,
    dark: bool,
    dock_panel: crate::types::QuerySidebarPanel,
    dual: bool,
) -> El {
    let mut tabs = row()
        .key("query-sidebar-tabs")
        .w_full()
        .h(28.0)
        .gap(4.0)
        .center_y();
    for panel in crate::types::QuerySidebarPanel::ALL {
        let active = dock_panel == panel;
        tabs = tabs.child(
            row()
                .key(format!(
                    "query-sidebar-tab-{}",
                    panel.label().to_lowercase()
                ))
                .h(22.0)
                .px(8.0)
                .center_y()
                .radius(6.0)
                .fill(if active {
                    theme.card
                } else {
                    theme.control_off
                })
                .child(
                    text(t(query_library::label_key(panel)).to_owned())
                        .font(type_::LABEL)
                        .color(theme.text),
                )
                .on_press(move |s: &mut AppState| s.select_query_sidebar(panel)),
        );
    }

    use crate::types::QuerySidebarPanel::{Favorites, History, Snippets};
    // The original right asides are surface-alt, not a raised control.
    let drawer_background = crate::ui::kit::kit(dark).c.layer_02;
    let (content, background) = match dock_panel {
        Favorites => (query_favorites_panel(state, theme, dark), drawer_background),
        History => (query_history::panel(state, theme, dark), drawer_background),
        Snippets => (query_snippets_panel(state, theme), theme.control_off),
    };

    let content = if dock_panel == Favorites {
        col()
            .key("query-favorites-dock-scroll")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll(rune::ScrollSpec {
                stick_bottom: false,
            })
            .child(content)
    } else {
        content
    };
    let sidebar = col()
        .key("query-sidebar")
        .w_full()
        .h_full()
        .gap(6.0)
        .py(9.0)
        .fill(background);
    let sidebar = if dock_panel == History {
        sidebar.pl(0.0).pr(10.0).scroll(rune::ScrollSpec {
            stick_bottom: false,
        })
    } else {
        sidebar.px(8.0)
    };
    let history_clear = if dock_panel == History {
        query_history_clear::header_controls(state, dark)
    } else {
        None
    };
    let header = query_library::header(state, dock_panel, dual, theme, history_clear);
    let header = if dock_panel == History {
        header.pl(12.0).pr(12.0)
    } else {
        header
    };
    sidebar
        .child(header)
        .children(matches!(dock_panel, Snippets).then_some(tabs))
        .child(content)
}

fn query_favorites_panel(state: &AppState, theme: tok::Theme, dark: bool) -> El {
    use crate::views::query::query_sidebar_section::{
        favorites::{favorite_row, root_hint},
        FavoriteVm, QuerySidebarAction, QuerySidebarActionFn,
    };
    use query_favorite_ui::{FavoriteRow, Rows};
    let rows = match query_favorite_ui::rows(state) {
        Rows::Legacy(rows) => rows
            .into_iter()
            .map(|favorite| {
                let vm = FavoriteVm {
                    id: favorite.id.clone(),
                    title: favorite.title.clone(),
                    sql: favorite.sql.clone(),
                };
                (
                    format!("query-favorite-{}", favorite.id),
                    vm,
                    FavoriteRow::Legacy(favorite),
                )
            })
            .collect::<Vec<_>>(),
        Rows::Scoped {
            generation,
            root,
            rows,
        } => rows
            .into_iter()
            .map(|(favorite, artifact, version)| {
                use std::fmt::Write as _;
                let mut key = "query-favorite-artifact-".to_owned();
                for byte in artifact {
                    let _ = write!(&mut key, "{byte:02x}");
                }
                (
                    key,
                    FavoriteVm {
                        id: favorite.id,
                        title: favorite.title,
                        sql: favorite.sql,
                    },
                    FavoriteRow::Scoped {
                        generation,
                        root,
                        artifact,
                        version,
                    },
                )
            })
            .collect(),
        status @ (Rows::Pending | Rows::Unavailable) => {
            let pending = matches!(status, Rows::Pending);
            return col().key("query-favorites-panel").w_full().gap(4.0).child(
                text(if pending {
                    t("common.loading")
                } else {
                    t("common.error")
                })
                .key(if pending {
                    "query-favorites-loading"
                } else {
                    "query-favorites-error"
                })
                .font(type_::LABEL)
                .color(theme.text_secondary),
            );
        }
    };
    let mut panel = col().key("query-favorites-panel").w_full().gap(4.0);
    if let Some(root) = state.desktop.favorites_root() {
        panel = panel.child(root_hint(&root, dark));
    }
    if rows.is_empty() {
        panel = panel.child(
            text(t("query.noFavorites"))
                .key("query-favorites-empty")
                .font(type_::LABEL)
                .color(theme.text_secondary),
        );
        return panel;
    }
    let owner = state.query_editor_viewport();
    for (at, (key, favorite_vm, favorite)) in rows.into_iter().enumerate() {
        let owner = owner.clone();
        let activate_owner = owner.clone();
        let activate_favorite = favorite.clone();
        let activate = move |state: &mut AppState, tx: &mut rune::Tx| {
            if state.query_sidebar_shows(crate::types::QuerySidebarPanel::Favorites)
                && activate_owner
                    .as_ref()
                    .is_some_and(|owner| owner.owns_current_query(state))
                && state.sql.composition().is_none()
            {
                activate_favorite.open(state, tx);
            }
        };
        let action_favorite = favorite.clone();
        let action_owner = owner.clone();
        let action_favorite_id = favorite_vm.id.clone();
        let on_action: Option<QuerySidebarActionFn<AppState>> =
            Some(std::rc::Rc::new(move |state, action| match action {
                QuerySidebarAction::DeleteFavorite(id) if id == action_favorite_id => {
                    action_favorite.delete(state);
                }
                QuerySidebarAction::FavoriteContextMenu { press, .. } => {
                    if let Some((owner, connection)) =
                        &action_owner.clone().zip(state.desktop_connection.clone())
                    {
                        query_favorite_ui::open_menu(
                            state,
                            owner,
                            connection,
                            &action_favorite,
                            press,
                        );
                    }
                }
                _ => {}
            }));
        let row_view = favorite_row(
            &favorite_vm,
            at,
            &key,
            &on_action,
            Some(std::rc::Rc::new(activate)),
            !matches!(favorite, FavoriteRow::Scoped { .. }),
            dark,
        );
        panel = panel.child(row_view);
    }
    panel
}

/// Open an already verified Favorite. A new editor parks the originating draft;
/// this never applies or runs SQL.
fn open_toolbar_favorite(
    state: &mut AppState,
    tx: &mut rune::Tx,
    favorite: datazen_ui_api::FavoriteSpec,
) {
    let Some(id) = state.open_query_tab(&favorite.title) else {
        return;
    };
    if state.tabs.selected().map(|tab| tab.id) != Some(id) {
        return;
    }
    state.sql = crate::sql_editor::SqlEditor::from_doc(favorite.sql);
    state.result_focused = false;
    state.sql.focus();
    tx.focus("sql-editor-scroll", tx.by_keys());
}

fn query_snippets_panel(state: &AppState, theme: tok::Theme) -> El {
    let snippets = state.host_snippets();
    let mut panel = col().key("query-snippets-panel").w_full().gap(4.0);
    if snippets.is_empty() {
        panel = panel.child(
            text("No snippets yet")
                .key("query-snippets-empty")
                .font(type_::LABEL)
                .color(theme.text_secondary),
        );
        return panel;
    }
    for (index, snippet) in snippets.iter().enumerate() {
        let sql = snippet.sql.clone();
        let name = snippet.name.clone();
        panel = panel.child(
            row()
                .key(format!("query-snippet-{index}"))
                .w_full()
                .h(24.0)
                .px(6.0)
                .center_y()
                .radius(6.0)
                .fill(theme.bg)
                .child(text(name).font(type_::LABEL).color(theme.text))
                .on_press(move |s: &mut AppState| s.insert_snippet_sql(&sql)),
        );
    }
    panel
}

/// A5: the result workspace — table/chart toggle, find bar, status and body.
pub fn query_selected(state: &AppState) -> bool {
    state
        .tabs
        .selected()
        .is_some_and(|tab| tab.kind == TabKind::Query)
}
