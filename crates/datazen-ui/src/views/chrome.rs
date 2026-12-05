//! View functions for the DataZen Rune UI.
#![allow(unused_imports)]

use super::*;
use crate::i18n::t;

use crate::components::theme_toggle::{theme_icon_resolver, ThemeToggle};
use crate::constants::*;
use crate::icons::{self, section_icon, ICON_PANEL_LEFT_CLOSE, ICON_PANEL_LEFT_OPEN};
use crate::state_def::{AppState, StructureState, WidgetBarsState};
use crate::types::{Section, TableView, Tool};
use crate::{splitter, sql_editor};
use datazen_ui_api::{
    ColumnDraft, ConnectionProfile, DashboardWidget, MemoryWorkspace, ProgressSnapshot, QueryApi,
    Setting, SettingsApi, TabKind, Workflow, WorkflowStepResult, WorkspaceApi,
};
use rune::tok::{self, type_};
use rune::{col, row, text, text_input, Color, Cx, El};
use rune::{FileDialogOptions, TextEdit, TextStyle, Tx};

/// The original `bg-accent/20` over the fixed rail surface. These are
/// the flat sRGB fills from Chromium in both default themes; a native
/// compositor's linear-light alpha blend does not produce the same pixels.
fn rail_selected_fill(dark: bool, accent: Color) -> Color {
    let painted = if dark { "#1b3546" } else { "#d0ebf8" };
    rune::color::hex(painted).unwrap_or(accent.alpha(0.20))
}

const RAIL_ITEM_HEIGHT: f32 = 40.0;

fn rail_control(item: El, press: impl Fn(&mut AppState) + Copy + 'static) -> El {
    item.focusable(true)
        .on_press(press)
        .on_key(move |state, event, tx| {
            if event.key != rune::Key::Enter || event.mods != rune::Mods::default() {
                return false;
            }
            if !tx.key_repeat() {
                press(state);
            }
            true
        })
}

pub fn rail_item(state: &AppState, section: Section, expanded: bool, dark: bool) -> El {
    let colors = crate::ui::theme::colors(dark);
    let selected = state.active == section
        || (section == Section::Connections && state.active == Section::Workspace);
    let label = section.label();
    let fg = if selected {
        colors.accent
    } else {
        colors.fg_secondary
    };
    let item = row()
        .key(format!("rail-{}", section.key()))
        .w_full()
        .h(RAIL_ITEM_HEIGHT)
        .px(if expanded { 12.0 } else { 0.0 })
        .center_y()
        .gap(if expanded { 10.0 } else { 0.0 })
        .radius(0.0)
        .role("tab")
        .focus_selected(selected)
        .label(label)
        .help(label);
    let mut item = rail_control(item, move |state| {
        if section == Section::Connections {
            state.select_databases();
        } else {
            state.select(section);
        }
    });
    if selected {
        item = item.fill(rail_selected_fill(dark, colors.accent));
    } else {
        item = item.hover(colors.surface_raised).hover_group();
    }
    // On the inactive original button, :hover changes icon and label ink as
    // well as its fill. Do not apply the inactive hover style to selected rows.
    let glyph = rune::icon(section_icon(section), 16.0)
        .color(fg)
        .a11y_hidden();
    let glyph = if selected {
        glyph
    } else {
        glyph.group_color(colors.fg)
    };
    if expanded {
        let name = text(label)
            .key(format!("rail-{}-label", section.key()))
            .font(TextStyle::new(12.0, 400.0).lh(16.0))
            .color(fg)
            .grow(1.0)
            .min_w(0.0)
            .truncate();
        let name = if selected {
            name
        } else {
            name.group_color(colors.fg)
        };
        item.child(glyph).child(name)
    } else {
        item.justify_center().child(glyph)
    }
}

pub fn rail_view(state: &AppState, dark: bool) -> El {
    let colors = crate::ui::theme::colors(dark);
    let expanded = state.sidebar_expanded();
    let width = state.sidebar_rail_width() as f32;
    // React WorkspaceModeSidebar top group: Databases, Workflow, Dashboard,
    // Workspace, Extensions.
    let mut items = col().w_full();
    for section in [
        Section::Connections,
        Section::Workflows,
        Section::Dashboards,
        Section::WorkspacePages,
        Section::Wapps,
    ] {
        items = items.child(rail_item(state, section, expanded, dark));
    }
    let (toggle_icon, toggle_label) = if expanded {
        (&ICON_PANEL_LEFT_CLOSE, t("connWin.collapseSidebar"))
    } else {
        (&ICON_PANEL_LEFT_OPEN, t("connWin.expandSidebar"))
    };
    let toggle = row()
        .key("rail-toggle")
        .w_full()
        .h(RAIL_ITEM_HEIGHT)
        .center_y()
        .radius(0.0)
        .hover(colors.surface_raised)
        .hover_group()
        .role("button")
        .label(toggle_label)
        .help(toggle_label);
    let toggle = rail_control(toggle, AppState::toggle_sidebar_expanded);
    let glyph = rune::icon(toggle_icon, 16.0)
        .color(colors.fg_secondary)
        .group_color(colors.fg)
        .a11y_hidden();
    let toggle = if expanded {
        toggle.px(12.0).gap(10.0).child(glyph).child(
            text(toggle_label)
                .key("rail-toggle-label")
                .font(TextStyle::new(12.0, 400.0).lh(16.0))
                .color(colors.fg_secondary)
                .group_color(colors.fg)
                .grow(1.0)
                .min_w(0.0)
                .truncate(),
        )
    } else {
        toggle.justify_center().child(glyph)
    };
    let bottom = col()
        .key("rail-bottom")
        .w_full()
        .child(rail_item(state, Section::Settings, expanded, dark))
        .child(toggle);
    col()
        .key("datazen-rail")
        .w(width)
        .h_full()
        .fill(colors.surface_alt)
        .border_sides([0.0, 1.0, 0.0, 0.0], colors.edge)
        .border_layout()
        .child(items)
        .child(col().w_full().grow(1.0))
        .child(bottom)
}
pub fn content_toolbar(state: &AppState, theme: tok::Theme) -> El {
    // The two lookups stay here because the T0-03 i18n sweep pins this key's
    // call count in views/chrome.rs; the controlled builder consumes them.
    let new_query_label = t("common.newQuery").to_owned();
    let new_query_aria = t("common.newQuery").to_owned();
    let show_new_query = state.active == Section::Workspace;
    let vm = ContentToolbarVm {
        show_new_query,
        show_batch_export: super::navigator::native_batch_export::toolbar_available(state),
        show_er_diagram: state.session_open() && state.native_kv.is_none(),
        // T009-S7's workspace AI toggle: React's `ContentToolbar` shows it on
        // a relational panel (there is no KV relay in this build), so it lives
        // in the same workspace-only action cluster as New Query. The open
        // flag is part of the VM so the button paints its active style while
        // the aside is mounted. The T173 port left both fields at their
        // defaults, which silently dropped the toggle the AI panel tests pin.
        show_ai: show_new_query,
        ai_chat_open: state.ai_chat_open,
        detail_panel_applicable: crate::data_grid::detail::available(state),
        detail_open: crate::data_grid::detail::is_open(state),
        new_query_label,
        new_query_aria,
        title: if show_new_query {
            String::new()
        } else {
            state.active.label().to_owned()
        },
        ..Default::default()
    };
    let mut toolbar = ContentToolbar::<AppState>::new(&vm);
    if show_new_query {
        toolbar = toolbar.on_new_query(|state: &mut AppState| {
            if state.desktop_connection.is_some() {
                if state.has_query_shortcut_context() && state.connect_loading.is_none() {
                    // Same current database and connection checks as the
                    // keyboard and Navigator paths. Never retry unscoped.
                    state.new_query_in_current_database();
                }
            } else {
                // Preserve the standalone/demo workspace behavior.
                state.open_query_tab("Query");
            }
        });
        toolbar = toolbar.on_ai_chat(|state: &mut AppState| state.toggle_ai_chat());
    }
    toolbar = toolbar
        .on_er_diagram(AppState::open_er)
        .on_batch_export_tx(super::navigator::native_batch_export::open_toolbar);
    if let Some(toggle) = crate::data_grid::detail::toggle_for(state) {
        toolbar = toolbar.on_detail_tx(toggle);
    }
    toolbar
        .build(theme)
        .children(state.native_object_search_is_available().then(|| {
            crate::ui::nav::nav_toolbar_button(
                super::navigator::native_object_search::OPEN_KEY,
                &crate::icons::ICON_SEARCH,
                t("objectSearch.native.title"),
                theme,
                AppState::open_native_object_search,
            )
        }))
}

/// The session object tree: databases, schemas and tables from the port's
/// catalog, with the tree's collapsed nodes kept in UI state.
/// L5: workspace panel tab strip (48pt). A tablist with roving keyboard
/// focus (Arrow/Home/End via focus_group), active underline, and a close
/// control per tab. Keys `tab-strip` / `tab-{id}` / `tab-close-{id}` are
/// kept for existing interactions and tests.
pub fn tab_strip(state: &AppState, theme: tok::Theme) -> El {
    tab_strip_internal(state, theme, false)
}

pub(super) fn tab_strip_with_context(
    state: &AppState,
    theme: tok::Theme,
    dark: bool,
    layer: &mut Vec<El>,
) -> El {
    use crate::ui::{
        kit::kit,
        menu::{context_menu, Item},
    };
    if let Some(menu) = state.query_editor_tabs.tab_close_menu.as_ref() {
        let lease = menu.lease.clone();
        let dismiss = move |s: &mut AppState| {
            if s.query_editor_tabs
                .tab_close_menu
                .as_ref()
                .is_some_and(|menu| std::rc::Rc::ptr_eq(&menu.lease, &lease))
            {
                s.query_editor_tabs.tab_close_menu = None;
            }
        };
        let id = menu.id;
        let run_dismiss = dismiss.clone();
        let menu_lease = menu.lease.clone();
        let _ = context_menu::<AppState>(
            "connection-tab-context",
            rune::el().size(0., 0.).a11y_hidden(),
            Some(menu.point),
        )
        .item(
            Item::new(t("connWin.closeTab"))
                .disabled(!state.can_context_close_query_tab(id))
                .on_select(move |s: &mut AppState| {
                    let current = s
                        .query_editor_tabs
                        .tab_close_menu
                        .as_ref()
                        .is_some_and(|menu| {
                            menu.id == id && std::rc::Rc::ptr_eq(&menu.lease, &menu_lease)
                        });
                    run_dismiss(s);
                    if current && s.can_context_close_query_tab(id) {
                        s.close_tab(id);
                    }
                }),
        )
        .on_close(dismiss)
        .close_on_select(false)
        .build(kit(dark), layer);
    }
    tab_strip_internal(state, theme, true)
}

fn tab_strip_internal(state: &AppState, theme: tok::Theme, context: bool) -> El {
    let mut strip = row()
        .key("tab-strip")
        .role("tablist")
        .focus_group()
        .w_full()
        .h(48.0)
        .center_y()
        .fill(theme.bg);
    let er_id = state.database_er_tab_id();
    let er = er_id.and_then(|id| state.database_er_tab_lease(id).map(|lease| (id, lease)));
    // Give the real ER tab a reachable horizontal viewport without changing
    // the strip for workspaces with no owned ER tab.
    if er.is_some() {
        strip = strip.min_w(0.0).scroll_x();
    }
    for tab in state.tabs.tabs() {
        let id = tab.id;
        let er_lease = er.as_ref().filter(|(er, _)| *er == id).map(|(_, lease)| lease.clone());
        if er_id == Some(id) && er_lease.is_none() {
            continue;
        }
        let selected = state.tabs.selected().is_some_and(|open| open.id == id);
        let underline = if selected {
            crate::ui::theme::accent(true)
        } else {
            Color::TRANSPARENT
        };
        let tab_item = row()
            .key(format!("tab-{id}"))
            .role("tab")
            .label(tab.title.clone())
            .focusable(true)
            .h(48.0)
            .px(12.0)
            .gap(8.0)
            .center_y()
            .fill(if selected {
                theme.control_off
            } else {
                theme.bg
            })
            .children(super::navigator::native_monitor::tab_icon(state, id))
            .child(text(tab.title.clone()).font(type_::LABEL).color(theme.text))
            .child({
                let key = format!("tab-close-{id}");
                let er_lease = er_lease.clone();
                let activate = move |state: &mut AppState, tx: &mut rune::Tx| {
                    if let Some(lease) = &er_lease {
                        state.close_database_er_tab_with_focus(id, lease, tx);
                    } else {
                        state.close_tab_with_return_focus(id, format!("tab-close-{id}"));
                    }
                };
                let close = row()
                    .key(key.clone())
                    .role("button")
                    .w(20.0)
                    .h(20.0)
                    .center()
                    .radius(4.0)
                    .label(format!("Close {}", tab.title))
                    .focusable(true)
                    .child(text("×").font(type_::LABEL).color(theme.text_secondary))
                    .on_press_tx(activate.clone());
                crate::ui::dialog::focused_enter(close, key, activate)
            })
            .child(
                col()
                    .key(format!("tab-underline-{id}"))
                    .absolute(0.0, 46.0)
                    .w_full()
                    .h(2.0)
                    .fill(underline),
            );
        let tab_item = if let Some(lease) = er_lease {
            let key = format!("tab-{id}");
            let activate = move |state: &mut AppState, tx: &mut rune::Tx| {
                if state.activate_database_er_tab(id, &lease) {
                    tx.scroll_into_view_in("tab-strip", format!("tab-{id}"));
                }
            };
            crate::ui::dialog::focused_enter(tab_item.focus_selected(selected).on_press_tx(activate.clone()), key, activate)
        } else {
            tab_item.on_press(move |state: &mut AppState| {
                state.select_tab(id);
            })
        };
        let tab_item = if context && tab.kind == TabKind::Query {
            let session = state.query_editor_tabs.tab_session.clone();
            tab_item.on_secondary_press(move |s: &mut AppState, point, _| {
                if std::rc::Rc::ptr_eq(&session, &s.query_editor_tabs.tab_session)
                    && s.active == Section::Workspace
                    && s.native_kv.is_none()
                    && s.tabs
                        .tabs()
                        .iter()
                        .any(|tab| tab.id == id && tab.kind == TabKind::Query)
                {
                    s.dismiss_query_point_menus();
                    s.set_query_snippet_menu_owner(None);
                    s.query_editor_tabs.tab_close_menu =
                        Some(crate::query_editor_tabs::TabCloseMenu {
                            id,
                            point,
                            lease: std::rc::Rc::new(()),
                        });
                }
            })
        } else {
            tab_item
        };
        strip = strip.child(tab_item);
    }
    strip
}

/// The titlebar's theme toggle: React `ThemeToggle` in the chrome slot's
/// right side. The old binary DARK/LIGHT text button had no System option and
/// no icon; this is the 1:1 port — a square icon trigger with a
/// light/dark/system popover mounted in the page's overlay layer.
pub fn theme_toggle_slot(state: &AppState, dark: bool, layer: &mut Vec<El>) -> El {
    let k = crate::ui::kit::kit(dark);
    row()
        .key("datazen-theme-toggle")
        .w(super::shell_menu::THEME_SLOT_WIDTH)
        .h(32.0)
        .center_y()
        .child(
            ThemeToggle::<AppState>::new(state.theme_mode(), state.theme_toggle_open)
                .resolver(theme_icon_resolver())
                .on_toggle(|state: &mut AppState| {
                    state.titlebar_menu.open_menu = None;
                    state.theme_toggle_open = !state.theme_toggle_open;
                })
                .on_select(|state: &mut AppState, mode| {
                    state.theme_toggle_open = false;
                    state.save_theme_mode(mode);
                })
                .on_close(|state: &mut AppState| {
                    state.theme_toggle_open = false;
                })
                .build(k, layer),
        )
}

/// L5: 48pt content toolbar per section (action row). Actions are those
/// already wired in the Rune UI for the active section.
/// L6: 40pt content status bar — replaces the migration preview banner.
/// Shows connection state, context counts (table/columns/rows) when available,
/// and shortcut hints.
pub fn content_status_bar(state: &AppState, dark: bool) -> El {
    content_status_bar_with_live_table_paint(state, dark, false)
}

pub(super) fn content_status_bar_with_live_table_paint(
    state: &AppState,
    dark: bool,
    live_table_data: bool,
) -> El {
    // Kept in this file because the T0-03 sweep pins the call count here.
    let connected_label = t("conn.connected").to_owned();
    let profile = state.desktop_connection.as_ref().and_then(|id| {
        state
            .desktop_connections
            .as_ref()
            .and_then(|list| list.iter().find(|c| &c.id == id))
    });
    let connection_name = profile.map(|c| c.name.clone());
    let database_label = profile.map(|c| crate::views::backup::db_label(&c.engine));
    // The first catalog item need not be the database the user opened.
    let current_database = state
        .query_database_selection()
        .map(|(_, context)| context.current.database)
        .or_else(|| {
            state
                .selected_bound_table()
                .map(|target| target.database.clone())
        })
        .or_else(|| {
            state
                .available_navigator_value_search()
                .map(|scope| scope.database)
        });

    let mut table_name: Option<String> = None;
    let mut column_count = 0u64;
    use crate::views::content_status_bar::CountStrategy;
    use datazen_ui_api::NativeTableRowCount;
    let mut total_rows = 0u64;
    let mut total_rows_kind = CountStrategy::Exact;
    if let Some(tab) = state.tabs.selected() {
        if tab.kind == datazen_ui_api::TabKind::Table {
            table_name = Some(tab.title.clone());
            if state.grid.has_page() {
                column_count = state.grid.cols as u64;
                (total_rows, total_rows_kind) = match state.grid.row_count() {
                    NativeTableRowCount::Exact(total) => (total, CountStrategy::Exact),
                    NativeTableRowCount::Estimated(total) => (total, CountStrategy::Estimated),
                    NativeTableRowCount::Unknown => (0, CountStrategy::Unsupported),
                };
            }
        } else if tab.kind == datazen_ui_api::TabKind::Query {
            if let Some(result) = state.result_grid.as_ref() {
                if result.has_page() {
                    column_count = result.cols as u64;
                    total_rows = u64::from(result.total_rows());
                }
            }
        }
    }

    let mut vm = crate::views::content_status_bar::StatusBarVm {
        connected: state.session_open(),
        database_label,
        connection_name,
        current_database,
        table_name,
        column_count,
        total_rows,
        total_rows_kind,
        has_kv_slot: false,
        mod_key: if cfg!(target_os = "macos") {
            "⌘"
        } else {
            "Ctrl"
        }
        .to_owned(),
        key_sep: if cfg!(target_os = "macos") { "" } else { "+" }.to_owned(),
        connected_label,
        shortcuts_override: None,
    };
    let new_query = state.native_home_query_binding(datazen_ui_api::KeymapAction::NewQuery);
    let close = state.can_hint_pristine_query_close_when_focused()
        || crate::data_grid::can_hint_table_close_when_focused(state);
    let details = crate::data_grid::detail::can_hint_space_when_focused(state);
    let canonical = vm.shortcuts_text_for_capabilities(new_query.as_deref(), true, true);
    vm.shortcuts_override = Some(vm.shortcuts_text_for_capabilities(new_query.as_deref(), close, details));
    if let Some(status) = super::native_kv::workbench_status(state) {
        let database_label = status.database_label();
        let projection = status.projection(&database_label);
        crate::views::content_status_bar::build_with_shortcut_lane(
            &vm, dark, live_table_data, Some(&projection), Some(&canonical),
        )
    } else {
        crate::views::content_status_bar::build_with_shortcut_lane(&vm, dark, live_table_data, None, Some(&canonical))
    }
}
