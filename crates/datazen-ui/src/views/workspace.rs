//! View functions for the DataZen Rune UI.
#![allow(unused_imports)]

use super::*;
use crate::i18n::t;

use crate::constants::*;
use crate::icons::{self, section_icon};
use crate::state_def::{AppState, StructureState, WidgetBarsState};
use crate::types::{ResultView, Section, TableView, Tool};
use crate::views::result_workspace::native_result_find;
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
mod native_query_export;
mod query_result_layout;
mod query_history;
mod query_library;
mod query_snippets_menu;
mod query_context_menu;
pub mod wapp_icon;
// T067: the host-side shell around a sandboxed wapp page — the lazy entry
// resolve with its per-wapp cache, the 10s load watchdog, the reload/retry
// recovery and the loading/missing/ready body branches.
pub mod wapp_page_shell;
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

pub fn page_body(
    state: &AppState,
    theme: tok::Theme,
    dark: bool,
    layer: &mut Vec<El>,
) -> El {
    match state.active {
        Section::Connections => connection_list(state, theme, dark),
        Section::Workspace => workspace_body(state, theme, dark, layer),
        Section::Settings => settings_page(state, theme, dark, layer),
        Section::Tools => tools_page(state, theme, dark),
        Section::Dashboards => dashboards_page(state, theme, dark),
        // T145: the workflow window's page port — the lite editor that stood
        // here until this port swapped the whole section.
        Section::Workflows => workflow_page(state, theme, dark),
        Section::Wapps => wapp_management_page(state, theme, dark),
    }
}

/// The areas the migration has not reached. Each says so, and says where
/// the product still serves it: the React interface, which stays.
/// The workspace is driven by the tabs: a query tab shows the SQL editor above the
/// results, a loaded table page shows the grid, and anything else is an empty state.
/// The old standalone editor and demo-grid sections are no longer product pages.
pub fn workspace_body(
    state: &AppState,
    theme: tok::Theme,
    dark: bool,
    layer: &mut Vec<El>,
) -> El {
    if let Some(workbench) = &state.native_kv {
        return super::native_kv::workbench_view(workbench, theme, dark);
    }
    let table_selected = state.tabs.selected().is_some_and(|tab| tab.kind == TabKind::Table);
    let content = if query_selected(state) {
        query_workspace(state, theme, dark, layer)
    } else if let Some((database, schema)) = &state.er_schema {
        super::er::open_table::mount(state, dark, layer);
        er_view(state, database, schema, theme, dark)
    } else if let Some(error) = state.table_read_error.as_ref().filter(|_| table_selected) {
        col().key("table-read-error").w_full().padding(16.0).child(
            text(error.clone()).font(type_::LABEL).color(theme.text).w_full(),
        )
    } else if let Some(owner) = state.selected_bound_table() {
        if state.bound_structure_is_current(owner) {
            table_workspace(state, theme, dark, layer)
        } else {
            super::notice_row("bound-table-stale", t("ddl.loadFailed"), theme)
        }
    } else if table_selected && state.grid.has_page() {
        // A retained table page is not active after its last tab is closed.
        crate::data_grid::freeze::mount_menu(state, dark, layer);
        table_workspace(state, theme, dark, layer)
    } else {
        workspace_empty(theme)
    };
    let content = if let Some(notice) = super::navigator_saved_delete::workspace_notice(state) {
        col().key("workspace-saved-delete-feedback").w_full().h_full()
            .child(super::notice_row("workspace-saved-delete-notice", notice, theme))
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
    if state.active != Section::Workspace
        || state.selected_bound_table().is_some()
        || state.native_kv.is_some()
        || state.er_schema.is_some()
        || state.table_read_error.is_some()
        || state.ai_chat_open
    {
        return false;
    }
    let Some(tab) = state.tabs.selected() else { return false };
    if tab.kind != TabKind::Table
        || !state.grid.has_page()
        || state.grid.table_label() != tab.title.as_str()
        || state.desktop_catalog.is_none()
    {
        return false;
    }
    state.desktop_connection.as_ref().is_some_and(|id| {
        state.desktop_connections.as_ref().is_some_and(|profiles| {
            profiles.iter().any(|profile| &profile.id == id && profile.engine == "sqlite")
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
        TableView::Columns | TableView::Indexes | TableView::ForeignKeys | TableView::Ddl if bound => {
            super::bound_columns_view(state, theme)
        }
        TableView::Data => {
            // React's DataTable scroll area inherits the parent bg-surface.
            // Give this table canvas that role without changing the status
            // wells, cells, or any query/result-preview surface.
            let live_sqlite = live_sqlite_table_page(state);
            crate::data_grid::filter_sql::mount(state, dark, layer);
            let viewport = if live_sqlite {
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
                live_sqlite,
                if bound { None } else { crate::data_grid::field_filter::mount(state, dark, layer) },
            )
        }
        TableView::Ddl => ddl_view(state, &title, theme),
        TableView::Columns => columns_view(state, &title, theme, dark),
        TableView::Indexes => indexes_view(state, &title, theme),
        TableView::ForeignKeys => foreign_keys_view(state, &title, theme),
    };
    let workspace = col().key("table-workspace").w_full();
    let workspace = if state.table_view == TableView::Data {
        // Only Table Data has a scroll viewport to consume the remaining
        // workspace height. Structure and DDL keep their own layout.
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
    let mut strip = row().key("table-view-switcher").w_full().h(37.0).shrink()
        .fill(k.c.layer_02)
        .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base);
    for (key, label, view) in tabs {
        if state.selected_bound_table().is_some() && !matches!(view, TableView::Data | TableView::Columns) {
            continue;
        }
        let active = state.table_view == view;
        let mut tab = row().key(key).h(36.0).px(20.0).shrink().center_y()
            .role("button").label(label).checked(active).focusable(true)
            .focus_ring(2.0, 2.5, k.c.border_focus)
            .child(
                text(label).key(format!("{key}-label"))
                    .font(rune::TextStyle::new(13.0, if active { 500.0 } else { 400.0 }))
                    .color(if active { k.c.text_base } else { k.c.text_muted })
                    .a11y_hidden(),
            )
            .on_press(move |state: &mut AppState| state.set_table_view(view));
        if active {
            tab = tab.fill(k.c.page).child(
                row().key(format!("{key}-active-indicator"))
                    .pin(Some(0.0), None, Some(0.0), Some(0.0))
                    .h(2.0).fill(k.c.bg_accent).a11y_hidden(),
            );
        } else {
            tab = tab.hover(k.c.surface_raised);
        }
        strip = strip.child(tab);
    }
    strip
}

/// E1: the honest state of one table's structure read — a read in flight,
/// its failure sentence, or the "not loaded" hint for an entry that never
/// landed. None when the four segments are there to draw.
pub fn query_workspace(
    state: &AppState, theme: tok::Theme, dark: bool, layer: &mut Vec<El>,
) -> El {
    let editor_h =
        splitter::splitter_size(state, QUERY_EDITOR_HEIGHT_KEY, QUERY_EDITOR_HEIGHT_DEFAULT) as f32;

    let loading = state.query_loading.is_some().then(|| {
        row()
            .key("query-loading")
            .w_full()
            .h(20.0)
            .center_y()
            .child(
                text(t("query.running").to_owned())
                    .font(type_::LABEL)
                    .color(theme.text_secondary),
            )
    });

    let notice = state.query_notice.as_ref().map(|msg| {
        row().key("query-notice").w_full().h(20.0).center_y().child(
            text(msg.clone())
                .font(type_::LABEL)
                .color(theme.text_secondary),
        )
    });

    let selected_result = state.selected_query_result.and_then(|id| {
        state.query_result_tabs.iter().find(|tab| tab.id == id)
    });
    let execution_stats = selected_result.and_then(|tab| tab.execution_stats);
    let selected_error = selected_result.and_then(|tab| {
        tab.error_key.map(|key| (tab.id, key, tab.error_copied_until.is_some()))
    });
    let elapsed_ms = execution_stats.map(|stats| stats.elapsed_ms);
    let command_stats = execution_stats.and_then(|stats| {
        stats.affected_rows.map(|count| (count, stats.elapsed_ms))
    });
    let explain_owner = native_explain::selected_owner(state);
    let explain = native_explain::panel(state, theme, dark);
    let uses_table_result = selected_error.is_none()
        && command_stats.is_none() && explain.is_none()
        && state.effective_result_view() == ResultView::Table && state.result_grid.is_some();
    let explicit_split = state.layout_size(QUERY_EDITOR_HEIGHT_KEY).is_some()
        || state.splitter_preview.as_ref().is_some_and(|(region, _)| region == QUERY_EDITOR_HEIGHT_KEY);
    let live_table = uses_table_result && selected_result.is_some() && state.desktop_connection.is_some();
    let adaptive_table = live_table || (uses_table_result && explicit_split);
    let auto_table = live_table && !explicit_split;
    let result_body = match (explain_owner.is_some(), selected_error, command_stats, &state.result_grid) {
        (true, ..) => None,
        (false, Some((tab, key, copied)), _, _) => {
            use crate::ui::{copyable::CopyableError, kit::kit};
            Some(col().key("result-workspace").w_full().px(8.0).py(6.0).child(
                CopyableError::new("query-error-message", t(key))
                    .copy_button(true)
                    .copied(copied)
                    .on_copy_tx(move |s: &mut AppState, tx| {
                        s.mark_query_error_copied(tab, tx.clock());
                    })
                    .build::<AppState>(kit(dark)),
            ))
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
            Some(col().key("result-workspace").w_full()
                .child(build::<AppState>(&summary, None, None, dark)))
        }
        (false, None, None, Some(grid)) => Some(result_workspace(
            state, grid, theme, dark, elapsed_ms,
            execution_stats.and_then(|stats| stats.truncated_to),
            adaptive_table,
        )),
        (false, None, None, None) => None,
    };

    // A saved/user-adjusted split only applies when something actually owns
    // the space below it. The idle view has a single shortcut footer.
    let split = loading.is_some()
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
        .child(crate::sql_editor::panel_with_completion_scope(
            &state.sql,
            theme.text,
            theme.text_secondary,
            dark,
            state.catalog_completion_current(),
            state.query_editor_viewport(),
            state.desktop.supports_native_query_regex(),
            state.editor_font_size(),
            state.editor_font_family(),
            state.sql_syntax_theme(),
        ));
    let editor = if split && !auto_table { editor.h(editor_h).shrink() } else { editor.grow(1.0) };

    query_context_menu::mount(state, dark, layer);
    query_history::mount_menu(state, dark, layer);
    query_snippets_menu::mount(state, dark, layer);
    native_query_export::dialog(state, dark, layer);
    let mut main = col()
        .key("query-main")
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .h_full()
        .child(query_toolbar(state, theme, dark, build_query_database_picker(state, theme, dark, layer)))
        .child(editor)
        .children(notice);

    if split {
        let rendered_editor = uses_table_result.then(|| {
            rune::memo::layout_with("query-editor-pane", |rect| rect[3].round() as u32)
        }).flatten().filter(|height| *height >= QUERY_EDITOR_HEIGHT_MIN);
        let axis = splitter::SplitAxis::Horizontal;
        let editor_split = if let Some(height) = rendered_editor {
            splitter::splitter_handle_at_layout(
                state, QUERY_EDITOR_HEIGHT_KEY, axis, QUERY_EDITOR_HEIGHT_MIN,
                QUERY_EDITOR_HEIGHT_MAX, QUERY_EDITOR_HEIGHT_DEFAULT, height,
            )
        } else {
            splitter::splitter_handle(
                state, QUERY_EDITOR_HEIGHT_KEY, axis, QUERY_EDITOR_HEIGHT_MIN,
                QUERY_EDITOR_HEIGHT_MAX, QUERY_EDITOR_HEIGHT_DEFAULT,
            )
        };
        main = main
            .child(editor_split.h(6.0).fill(theme.separator.alpha(0.25)))
            .children(loading);
        let tabs = query_result_tabs_bar(state, theme, explain_owner);
        if let Some(grid) = state.result_grid.as_ref().filter(|_| adaptive_table) {
            main = main.child(query_result_layout::table_host(
                state, grid, dark, auto_table, tabs, result_body,
            ));
        } else {
            main = main.child(tabs).children(explain).children(result_body);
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
                    text(query_idle_execute_hint(state.uses_alternate_execute_shortcut()))
                        .key("query-idle-hint")
                        .color(crate::ui::kit::kit(dark).c.text_muted)
                        .font(rune::TextStyle::new(12.0, 400.0)),
                ),
        );
    }

    let workspace = row().key("query-tab").w_full().h_full().gap(0.0);
    if !state.query_sidebar_open {
        return workspace.child(main);
    }

    let width = splitter::splitter_size(
        state, QUERY_SIDEBAR_WIDTH_KEY, QUERY_SIDEBAR_WIDTH_DEFAULT,
    );
    let pane = col().key("query-sidebar-pane").w(width as f32).h_full()
        .child(query_sidebar(state, theme, dark));
    // History and Favorites are right drawers in the original Query tab.
    // The existing inner Snippets tab remains a saved-only pane.
    use crate::types::QuerySidebarPanel::{Favorites, History, Snippets};
    match state.query_sidebar_panel {
        Favorites | History => workspace.child(main)
            .child(splitter::splitter_handle_reversed(
                state, QUERY_SIDEBAR_WIDTH_KEY, splitter::SplitAxis::Vertical,
                QUERY_SIDEBAR_WIDTH_MIN, QUERY_SIDEBAR_WIDTH_MAX, QUERY_SIDEBAR_WIDTH_DEFAULT,
            )).child(pane),
        Snippets => workspace.child(pane)
            .child(splitter::splitter_handle(
                state, QUERY_SIDEBAR_WIDTH_KEY, splitter::SplitAxis::Vertical,
                QUERY_SIDEBAR_WIDTH_MIN, QUERY_SIDEBAR_WIDTH_MAX, QUERY_SIDEBAR_WIDTH_DEFAULT,
            )).child(main),
    }
}

#[cfg(target_os = "linux")]
fn query_idle_execute_hint(alternate: bool) -> String {
    use rune::{Chord, ChordKey, ChordMod};

    let key = if alternate { ChordKey::Char('r') } else { ChordKey::Enter };
    let shortcut = Chord::new(key).with(ChordMod::Primary).label();
    t("query.nativeExecuteShortcut.idleLinux").replace("{shortcut}", &shortcut)
}

#[cfg(not(target_os = "linux"))]
fn query_idle_execute_hint(alternate: bool) -> String {
    t(if alternate { "query.nativeExecuteShortcut.idleModR" } else { "query.shortcutHint" }).to_owned()
}

fn toolbar_button(key: &'static str, label: &str, theme: tok::Theme) -> El {
    row()
        .key(key)
        .h(24.0)
        .px(8.0)
        .center_y()
        .radius(6.0)
        .fill(theme.control_off)
        .child(text(label.to_owned()).font(type_::LABEL).color(theme.text))
}

fn build_query_database_picker(
    state: &AppState, theme: tok::Theme, dark: bool, layer: &mut Vec<El>,
) -> Option<El> {
    use crate::ui::kit::kit;
    use rune_kit::Select;

    let (tab, context) = state.query_database_selection()?;
    if state.native_query.is_some() || state.query_loading.is_some() {
        // Preserve the current value and toolbar geometry while a query owns the target.
        return Some(toolbar_button("query-context-database-current", &context.current.database,
                                   theme));
    }
    let select = Select::new("query-context-database", &context.choices)
        .current(Some(context.current.database.as_str()))
        .width(158.0)
        .open(state.query_database_picker_tab == Some(tab))
        .on_toggle(move |state: &mut AppState| {
            state.query_database_picker_tab =
                (state.query_database_picker_tab != Some(tab)).then_some(tab);
        })
        .on_close(|state: &mut AppState| state.query_database_picker_tab = None)
        .on_choose(move |state: &mut AppState, value: &str, _tx: &mut Tx| {
            state.choose_query_database(tab, value);
        });
    Some(select.build(kit(dark), layer))
}

/// The toolbar owns a command press, not the format operation. Keep the
/// same editor owner and dispatch path as a pointer/context Format action.
fn query_format_toolbar_button(state: &AppState, theme: tok::Theme, dark: bool) -> El {
    const KEY: &str = "sql-format";

    fn ready(state: &AppState) -> bool {
        state.query_loading.is_none()
            && !state.native_query_selected()
            && state.sql.composition().is_none()
            && !state.sql.doc().trim().is_empty()
    }

    let label = t("query.format");
    let owner = state
        .query_editor_viewport()
        .filter(|owner| owner.owns_current_query(state) && ready(state));
    // Only show a valid current native binding. The existing collision policy
    // already excludes keys owned by New Query / Save Query.
    let hint = owner.as_ref().and_then(|_| {
        let live = state.desktop.native_sql_format_context()?.shortcut?;
        let binding = state.native_home_query_binding(datazen_ui_api::KeymapAction::FormatSql)?;
        if live != binding {
            return None;
        }
        let chord = crate::native_query_format::parse_format_chord(&live)?;
        // The focused editor takes Enter for editing or execution before
        // Format dispatch. When active, the alternate Execute chord takes
        // priority as well; do not advertise either as a Format binding.
        let alternate_execute = rune::Chord::new(rune::ChordKey::Char('r'))
            .with(rune::ChordMod::Primary);
        if chord.key() == rune::ChordKey::Enter
            || (state.uses_alternate_execute_shortcut()
                && chord.same_keys(&alternate_execute, rune::KeyPlatform::current()))
        {
            return None;
        }
        Some(format!("{label} ({})", chord.label()))
    });

    let button = toolbar_button(KEY, label, theme)
        .role("button")
        .label(label)
        .help(hint.as_deref().unwrap_or(label));
    let Some(owner) = owner else {
        return button.disabled(true).layer_opacity(0.5);
    };
    let pointer_owner = owner.clone();
    button
        .focusable(true)
        .focus_ring(2.0, 0.0, crate::ui::theme::accent(dark))
        .on_press_tx(move |s: &mut AppState, tx| {
            if pointer_owner.owns_current_query(s) && ready(s) {
                s.format_query(tx);
            }
        })
        .on_key(move |s: &mut AppState, event, tx| {
            // Rune already routes Space to the focused button's press. Only
            // add Enter here; returning true also stops the editor's newline.
            if event.key != rune::Key::Enter
                || event.mods != rune::Mods::default()
                || tx.focused() != Some(KEY)
            {
                return false;
            }
            if !tx.key_repeat() && owner.owns_current_query(s) && ready(s) {
                s.format_query(tx);
            }
            true
        })
}

fn query_toolbar(state: &AppState, theme: tok::Theme, dark: bool, database_picker: Option<El>) -> El {
    let mut bar = row()
        .key("query-toolbar-content")
        .h_full()
        .gap(8.0)
        .px(12.0)
        .center_y()
        .child(toolbar_button("sql-run", t("query.run"), theme).on_press(|s: &mut AppState| s.run_query()));
    if state.desktop.supports_native_query_script() {
        bar = bar.child(
            toolbar_button("sql-run-script", t("query.runSelectScript"), theme)
                .on_press(|s: &mut AppState| s.run_query_script()),
        );
    }
    if !state.desktop.supports_native_query_stop() || state.native_query_selected() {
        bar = bar.child(
            toolbar_button("sql-cancel", t("common.cancel"), theme)
                .on_press(|s: &mut AppState| s.cancel_query()),
        );
    }
    bar = bar.children(database_picker)
        .child(query_format_toolbar_button(state, theme, dark))
        // React's query error panel has a separate AI action,
        // t("query.explainError"); the toolbar's Explain is explain.title.
        .child(
            toolbar_button("sql-explain", t("explain.title"), theme)
                .role("button")
                .label(t("explain.title"))
                .focusable(true)
                .focus_ring(2.0, 0.0, crate::ui::theme::accent(dark))
                .on_press(|s: &mut AppState| {
                    s.explain_query();
                    if native_explain::selected_owner(s).is_some() {
                        // The retained grid is not the visible output while Explain is active.
                        s.result_focused = false;
                    }
                }),
        )
        .child(
            toolbar_button("sql-tx-begin", t("query.beginTx"), theme)
                .on_press(|s: &mut AppState| s.query_transaction("Begin transaction")),
        )
        .child(
            toolbar_button("sql-tx-commit", t("query.commitTx"), theme)
                .on_press(|s: &mut AppState| s.query_transaction("Commit")),
        )
        .child(
            toolbar_button("sql-tx-rollback", t("query.rollbackTx"), theme)
                .on_press(|s: &mut AppState| s.query_transaction("Rollback")),
        );
    // CodeMirror finds from its editor shortcut. Keep the same shortcut
    // reachable from the Native toolbar for users who discover actions by eye.
    let find_label = t("query.nativeFind.open");
    let chord = if cfg!(target_os = "macos") { "⌘F" } else { "Ctrl+F" };
    bar = bar.child(
        row().key("sql-find-open").role("button").focusable(true).label(find_label)
            .help(format!("{find_label} ({chord})"))
            .w(26.0).h(24.0).center().radius(4.0)
            .child(rune::icon(&icons::ICON_SEARCH, 14.0).color(theme.text_secondary))
            .on_press_tx(crate::sql_editor::find_dock::open),
    );
    if state.native_query_selected() || state.query_loading.is_some() {
        bar = bar.child(
            text(if state.uses_alternate_execute_shortcut() {
                t("query.nativeExecuteShortcut.runningModR")
            } else {
                "Command+Enter runs the statement at the cursor"
            })
                .key("query-running-shortcut-hint")
                .font(type_::LABEL)
                .color(theme.text_secondary),
        );
    }
    // Keep every existing action reachable on narrow panes instead of
    // clipping trailing controls (same geometry/overflow rule as React).
    row()
        .key("query-toolbar")
        .role("toolbar")
        .w_full()
        .min_w(0.0)
        .h(36.0)
        .fill(theme.control_track)
        .border_sides([0.0, 0.0, 1.0, 0.0], theme.separator)
        .child(row().key("query-toolbar-scroll").grow(1.0).min_w(0.0).h_full()
            .scroll_x().child(bar))
        .child(query_library::controls(state, theme, dark))
}

fn query_result_tabs_bar(
    state: &AppState, theme: tok::Theme, explain_owner: Option<native_explain::PlanOwner>,
) -> El {
    let mut bar = row()
        .key("query-result-tabs")
        .w_full()
        .h(28.0)
        .gap(4.0)
        .center_y()
        .px(4.0);
    if state.query_result_tabs.is_empty() {
        bar = bar.child(
            text("Results")
                .key("query-result-tabs-empty")
                .font(type_::LABEL)
                .color(theme.text_secondary),
        );
        return bar;
    }
    for tab in &state.query_result_tabs {
        let id = tab.id;
        let selected = explain_owner.is_none() && state.selected_query_result == Some(id);
        let label = if tab.pinned {
            format!("📌 {}", tab.label)
        } else {
            tab.label.clone()
        };
        bar = bar.child(
            row()
                .key(format!("query-result-tab-{id}"))
                .h(22.0)
                .px(8.0)
                .gap(6.0)
                .center_y()
                .radius(6.0)
                .fill(if selected {
                    theme.card
                } else {
                    theme.control_off
                })
                .child(text(label).key(format!("query-result-label-{id}")).font(type_::LABEL).color(theme.text))
                .child(
                    text(if tab.pinned { "Unpin" } else { "Pin" })
                        .key(format!("query-result-pin-{id}"))
                        .font(type_::LABEL)
                        .color(theme.text_secondary)
                        .on_press(move |s: &mut AppState| s.toggle_pin_query_result_tab(id)),
                )
                .child(
                    text("×")
                        .key(format!("query-result-close-{id}"))
                        .font(type_::LABEL)
                        .color(theme.text_secondary)
                        .on_press(move |s: &mut AppState| {
                            let _ = s.close_query_result_tab(id);
                        }),
                )
                .on_press(move |s: &mut AppState| {
                    if explain_owner != native_explain::selected_owner(s) {
                        return;
                    }
                    if s.select_query_result_tab(id) {
                        if let Some(owner) = explain_owner {
                            owner.close(s);
                        }
                    }
                }),
        );
    }
    bar
}

fn query_sidebar(state: &AppState, theme: tok::Theme, dark: bool) -> El {
    let mut tabs = row()
        .key("query-sidebar-tabs")
        .w_full()
        .h(28.0)
        .gap(4.0)
        .center_y();
    for panel in crate::types::QuerySidebarPanel::ALL {
        let active = state.query_sidebar_panel == panel;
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
    let (content, background) = match state.query_sidebar_panel {
        Favorites => (query_favorites_panel(state, theme), drawer_background),
        History => (query_history::panel(state, theme, dark), drawer_background),
        Snippets => (query_snippets_panel(state, theme), theme.control_off),
    };

    col()
        .key("query-sidebar")
        .w_full()
        .h_full()
        .gap(6.0)
        .px(8.0)
        .py(8.0)
        .fill(background)
        .child(query_library::header(state, theme))
        .child(tabs)
        .child(content)
}

fn query_favorites_panel(state: &AppState, theme: tok::Theme) -> El {
    let favorites = state.host_favorites();
    let mut panel = col().key("query-favorites-panel").w_full().gap(4.0);
    if favorites.is_empty() {
        panel = panel.child(
            text(t("query.noFavorites"))
                .key("query-favorites-empty")
                .font(type_::LABEL)
                .color(theme.text_secondary),
        );
        return panel;
    }
    for (index, favorite) in favorites.iter().enumerate() {
        let title = favorite.title.clone();
        panel = panel.child(
            row()
                .key(format!("query-favorite-{index}"))
                .w_full()
                .h(24.0)
                .px(6.0)
                .center_y()
                .radius(6.0)
                .fill(theme.bg)
                .child(text(title).font(type_::LABEL).color(theme.text))
                .on_press(move |s: &mut AppState| s.open_favorite(index)),
        );
    }
    panel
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
fn result_workspace(
    state: &AppState,
    grid: &crate::data_grid::DataGrid,
    theme: tok::Theme,
    dark: bool,
    elapsed_ms: Option<u64>,
    truncated_to: Option<u32>,
    adaptive_table: bool,
) -> El {
    let toggle = result_view_toggle(state, theme);
    let find_bar = native_result_find::panel(state, grid, dark);
    let status = result_status_bar(state, grid, theme, dark, elapsed_ms);
    let body = match state.effective_result_view() {
        ResultView::Table if adaptive_table => crate::data_grid::flexible_query_result_panel(
            state, grid, theme.text, theme.text_secondary, theme.control_off, dark,
        ),
        ResultView::Table => crate::data_grid::result_panel(
            state,
            grid,
            crate::data_grid::GridSlot::Result,
            theme.text,
            theme.text_secondary,
            theme.control_off,
            dark,
        ),
        ResultView::Chart => result_chart_view(grid, theme),
    };
    let workspace = col().key("result-workspace").w_full().gap(6.0);
    let workspace = if adaptive_table { workspace.grow(1.0).min_h(0.0) } else { workspace };
    workspace
        .child(toggle)
        .children(native_query_export::status(state, theme))
        .children(find_bar)
        .child(status)
        .children(truncated_to.map(|limit| {
            let message = t("query.resultTruncated").replace("{limit}", &limit.to_string());
            text(message).key("result-truncated").role("status").font(type_::LABEL)
                .color(crate::ui::kit::kit(dark).c.warning.fg)
        }))
        .child(body)
}

fn result_view_toggle(state: &AppState, theme: tok::Theme) -> El {
    let entry = |key: &str, label: &str, view: ResultView, active: bool| {
        row()
            .key(key)
            .h(24.0)
            .px(10.0)
            .center_y()
            .radius(6.0)
            .fill(if active {
                crate::ui::theme::accent(true)
            } else {
                theme.control_off
            })
            .child(text(label).font(type_::LABEL).color(theme.text))
            .on_press(move |state: &mut AppState| state.set_result_view(view))
    };
    row()
        .key("result-view-toggle")
        .w_full()
        .h(28.0)
        .gap(6.0)
        .center_y()
        .child(entry(
            "result-view-table",
            t("chart.viewTable"),
            ResultView::Table,
            state.effective_result_view() == ResultView::Table,
        ))
        .child(entry(
            "result-view-chart",
            t("chart.viewChart"),
            ResultView::Chart,
            state.effective_result_view() == ResultView::Chart,
        ))
        .children(native_query_export::trigger(state, theme))
}

fn result_duration(key: &'static str, elapsed_ms: u64, theme: tok::Theme) -> El {
    text(format!("{elapsed_ms} ms")).key(key).font(type_::LABEL).color(theme.text_secondary)
}

/// A5: status bar for the result workspace (rows/cols/state/selection).
fn result_status_bar(
    state: &AppState,
    grid: &crate::data_grid::DataGrid,
    theme: tok::Theme,
    dark: bool,
    elapsed_ms: Option<u64>,
) -> El {
    let exec = if state.query_loading.is_some() {
        t("query.running").to_owned()
    } else {
        t("main.ready").to_owned()
    };
    let (r0, r1, c0, c1) = grid.rect();
    let selection = if !grid.has_selection() {
        "none".to_owned()
    } else if grid.focus() == (0, 0)
        && grid.anchor == (0, 0)
        && r0 == 0
        && r1 == 0
        && c0 == 0
        && c1 == 0
    {
        // no explicit multi-selection info beyond focus; show focus cell
        let (fr, fc) = grid.focus();
        format!("r{fr}c{fc}")
    } else {
        format!("r{r0}c{c0}..r{r1}c{c1}")
    };
    let line = format!(
        "{} · {} rows × {} cols · selection {selection}",
        exec, grid.rows, grid.cols
    );
    row()
        .key("result-status-bar")
        .w_full()
        .h(24.0)
        .px(8.0)
        .gap(12.0)
        .center_y()
        .radius(6.0)
        .fill(theme.control_off)
        // Like the original result table, keep Find at the end of the
        // status row, separate from the Table/Chart controls above.
        .child(
            row()
                .grow(1.0)
                .min_w(0.0)
                .gap(12.0)
                .center_y()
                .child(
                    text(line)
                        .key("result-status-text")
                        .font(type_::LABEL)
                        .color(theme.text_secondary)
                        .truncate(),
                )
                .children(elapsed_ms.map(|ms| result_duration("query-result-duration", ms, theme))),
        )
        .children(native_result_find::toggle(state, dark))
}

/// A5: derive chart bars from a result grid (label, numeric value).
fn result_chart_bars(grid: &crate::data_grid::DataGrid) -> Option<Vec<(String, u32)>> {
    if grid.rows == 0 || grid.cols == 0 {
        return None;
    }
    // Value column: first column with any parseable numeric value.
    let mut value_col: Option<u32> = None;
    for c in 0..grid.cols {
        let has_num = (0..grid.rows).any(|r| grid.cell(r, c).trim().parse::<f64>().is_ok());
        if has_num {
            value_col = Some(c);
            break;
        }
    }
    let value_col = value_col?;
    // Label column: first column different from value, else row index.
    let label_col = if grid.cols > 1 {
        (0..grid.cols).find(|&c| c != value_col).unwrap_or(0)
    } else {
        value_col
    };
    let mut bars = Vec::new();
    for r in 0..grid.rows {
        let label = if label_col == value_col {
            format!("r{r}")
        } else {
            let v = grid.cell(r, label_col);
            if v.is_empty() {
                format!("r{r}")
            } else {
                v
            }
        };
        let value = grid
            .cell(r, value_col)
            .trim()
            .parse::<f64>()
            .unwrap_or(0.0)
            .abs()
            .round() as u32;
        bars.push((label, value));
    }
    Some(bars)
}

/// A5: chart view of the result grid, using the same bar-chart primitive style.
fn result_chart_view(grid: &crate::data_grid::DataGrid, theme: tok::Theme) -> El {
    let Some(bars) = result_chart_bars(grid) else {
        return col()
            .key("result-chart")
            .w_full()
            .h(220.0)
            .px(12.0)
            .py(10.0)
            .radius(8.0)
            .fill(theme.control_off)
            .child(
                text("Chart unavailable: no numeric data".to_owned())
                    .font(type_::LABEL)
                    .color(theme.text_secondary),
            );
    };
    let max = bars
        .iter()
        .map(|(_, value)| *value)
        .max()
        .unwrap_or(1)
        .max(1);
    let mut chart = row()
        .key("result-chart")
        .w_full()
        .h(220.0)
        .gap(10.0)
        .px(8.0)
        .py(8.0)
        .radius(8.0)
        .fill(theme.control_off);
    for (index, (label, value)) in bars.iter().enumerate() {
        let height = if *value == 0 {
            2.0
        } else {
            12.0 + (*value as f32 / max as f32) * 160.0
        };
        let short_label = if label.chars().count() > 8 {
            let mut s: String = label.chars().take(7).collect();
            s.push('…');
            s
        } else {
            label.clone()
        };
        chart = chart.child(
            col()
                .key(format!("result-bar-{index}"))
                .w(56.0)
                .gap(4.0)
                .child(
                    row()
                        .key(format!("result-block-{index}"))
                        .w(34.0)
                        .h(height)
                        .radius(3.0)
                        .fill(palette::chart_bar_accent(false)),
                )
                .child(
                    text(format!("{short_label} {value}"))
                        .font(type_::LABEL)
                        .color(theme.text_secondary),
                ),
        );
    }
    chart
}

pub fn query_selected(state: &AppState) -> bool {
    state
        .tabs
        .selected()
        .is_some_and(|tab| tab.kind == TabKind::Query)
}
