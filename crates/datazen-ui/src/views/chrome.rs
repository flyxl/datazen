//! View functions for the DataZen Rune UI.
#![allow(unused_imports)]

use super::*;
use crate::i18n::t;

use crate::components::theme_toggle::{theme_icon_resolver, ThemeToggle};
use crate::constants::*;
use crate::icons::{
    self, section_icon, ICON_ARROW_LEFT, ICON_PANEL_LEFT_CLOSE, ICON_PANEL_LEFT_OPEN,
};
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
    let key = format!("rail-{}", section.key());
    let item = row()
        .key(key.clone())
        .w_full()
        .h(RAIL_ITEM_HEIGHT)
        .px(if expanded { 9.0 } else { 0.0 })
        .center_y()
        .gap(if expanded { 8.0 } else { 0.0 })
        .radius(0.0)
        .role("tab")
        .focus_selected(selected)
        .label(label)
        .focus_ring(2.0, -2.0, crate::ui::kit::kit(dark).c.border_focus)
        .on_hover_change(move |state: &mut AppState, inside, _| {
            state.shell_feedback.rail_hover(&key, inside)
        });
    let item = if expanded { item.help(label) } else { item };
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

pub fn rail_view(state: &AppState, dark: bool, hints: &mut Vec<El>) -> El {
    let colors = crate::ui::theme::colors(dark);
    let expanded = state.sidebar_expanded();
    let width = state.sidebar_rail_width() as f32;
    // Work surfaces above, installation and preferences below.
    let mut items = col().w_full();
    let mut entry = |section| {
        crate::shell_feedback::rail_hint(
            state,
            &format!("rail-{}", Section::key(section)),
            Section::label(section),
            rail_item(state, section, expanded, dark),
            dark,
            hints,
        )
    };
    for section in [
        Section::Home,
        Section::Connections,
        Section::SqlLibrary,
        Section::Workflows,
        Section::Dashboards,
        Section::WorkspacePages,
    ] {
        items = items.child(entry(section));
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
        .focusable(true)
        .focus_ring(2.0, -2.0, crate::ui::kit::kit(dark).c.border_focus)
        .on_hover_change(|state: &mut AppState, inside, _| {
            state.shell_feedback.rail_hover("rail-toggle", inside)
        })
        .on_press(AppState::toggle_sidebar_expanded);
    let toggle = if expanded {
        toggle.help(toggle_label)
    } else {
        toggle
    };
    let toggle = crate::ui::dialog::focused_enter(
        toggle,
        "rail-toggle".to_owned(),
        |state: &mut AppState, _| {
            state.toggle_sidebar_expanded();
        },
    );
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
    let extensions = entry(Section::Wapps);
    let settings = entry(Section::Settings);
    let toggle =
        crate::shell_feedback::rail_hint(state, "rail-toggle", toggle_label, toggle, dark, hints);
    let bottom = col()
        .key("rail-bottom")
        .w_full()
        .child(extensions)
        .child(settings)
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
pub fn content_toolbar(state: &AppState, theme: tok::Theme, dark: bool) -> El {
    // The two lookups stay here because the T0-03 i18n sweep pins this key's
    // call count in views/chrome.rs; the controlled builder consumes them.
    let new_query_label = t("common.newQuery").to_owned();
    let new_query_aria = t("common.newQuery").to_owned();
    let show_new_query = state.active == Section::Workspace;
    let vm = ContentToolbarVm {
        catalog_view_dark: state.selected_bound_view().then_some(dark),
        show_new_query,
        show_objects: show_new_query && super::navigator::native_objects::browser::available(state),
        show_new_table: show_new_query && crate::native_create_table::available(state),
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
        detail_panel_applicable: crate::data_grid::detail::available(state)
            || crate::views::content_view::query_detail_applicable(state),
        detail_open: if crate::data_grid::detail::available(state) {
            crate::data_grid::detail::is_open(state)
        } else {
            crate::views::content_view::query_detail_applicable(state) && state.query_detail_open
        },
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
        .on_create_table(crate::native_create_table::open)
        .on_objects(super::navigator::native_objects::browser::open)
        .on_er_diagram(AppState::open_er)
        .on_batch_export_tx(super::navigator::native_batch_export::open_toolbar);
    if show_new_query && super::navigator::native_objects::privileges::available(state) {
        toolbar = toolbar.on_privileges(super::navigator::native_objects::privileges::open);
    }
    if let Some(toggle) = crate::data_grid::detail::toggle_for(state) {
        toolbar = toolbar.on_detail_tx(toggle);
    } else if crate::views::content_view::query_detail_applicable(state) {
        toolbar = toolbar.on_detail(|state: &mut AppState| {
            state.query_detail_open = !state.query_detail_open;
        });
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
    tab_strip_internal(state, theme, false, None)
}

pub(super) fn tab_strip_with_context(
    state: &AppState,
    theme: tok::Theme,
    dark: bool,
    layer: &mut Vec<El>,
) -> El {
    tab_context::mount(state, dark, layer);
    tab_strip_internal(state, theme, true, Some(dark))
}

mod tab_context;

const TAB_STRIP: &str = "tab-strip";

fn tab_strip_internal(
    state: &AppState,
    theme: tok::Theme,
    context: bool,
    dark: Option<bool>,
) -> El {
    use rune::{Key, KeyEvent, Mods, ScrollPos};
    use std::{cell::Cell, rc::Rc};

    let position = Rc::new(Cell::new(ScrollPos::default()));
    let watch = position.clone();
    let mut strip = row()
        .key(TAB_STRIP)
        .role("tablist")
        .label(t("panel.tabListLabel"))
        .w_full()
        .min_w(0.0)
        .h(48.0)
        .shrink()
        .center_y()
        .fill(theme.bg)
        .scroll_x()
        .on_scroll_offset(move |at| watch.set(at))
        .on_wheel(move |_: &mut AppState, wheel, tx| {
            let at = position.get();
            if at.max[0] <= 0.0 || wheel.dy.abs() <= wheel.dx.abs() {
                return false;
            }
            tx.live_only();
            tx.scroll_to_x(TAB_STRIP, at.offset[0] - wheel.dy);
            true
        });
    let er_id = state.database_er_tab_id();
    let er = er_id.and_then(|id| state.database_er_tab_lease(id).map(|lease| (id, lease)));
    for tab in state.tabs.tabs() {
        let id = tab.id;
        let er_lease = er
            .as_ref()
            .filter(|(er, _)| *er == id)
            .map(|(_, lease)| lease.clone());
        if er_id == Some(id) && er_lease.is_none() {
            continue;
        }
        let selected = state.tabs.selected().is_some_and(|open| open.id == id);
        let view = state
            .bound_table_tabs
            .get(&id)
            .zip(state.desktop_catalog.as_ref())
            .filter(|(target, catalog)| target.is_view_in(catalog))
            .map(|(target, _)| target);
        let context_label = state.resource_context(tab);
        let name = state.resource_name(tab);
        let title = view
            .and_then(|target| {
                let profile = state
                    .desktop_connections
                    .as_ref()?
                    .iter()
                    .find(|profile| profile.id == target.connection)?;
                Some(format!(
                    "{} · {} · {}",
                    profile.name, target.database, target.table
                ))
            })
            .unwrap_or_else(|| {
                if context_label.is_empty() {
                    name.clone()
                } else {
                    format!("{name} · {context_label}")
                }
            });
        let modified = state.tab_modified(tab);
        let view_palette = dark
            .filter(|_| view.is_some())
            .map(crate::ui::theme::colors);
        let underline = if selected {
            state
                .resource_owner(tab)
                .map(|id| super::hub::connection_ink(id, dark.unwrap_or(false)))
                .unwrap_or_else(|| crate::ui::theme::accent(dark.unwrap_or(false)))
        } else {
            Color::TRANSPARENT
        };
        let close_key = format!("tab-close-{id}");
        let close_lease = er_lease.clone();
        let close = move |state: &mut AppState, tx: &mut Tx| {
            if let Some(lease) = &close_lease {
                state.close_database_er_tab_with_focus(id, lease, tx);
            } else if !state.maybe_confirm_tab_close(id, Some(format!("tab-close-{id}")))
                && state.close_tab_now(id)
            {
                focus_after_tab_close(state, tx, tx.by_keys());
            }
        };
        let close_button = row()
            .key(close_key.clone())
            .w(20.0)
            .h(20.0)
            .center()
            .radius(crate::ui::BUTTON_RADIUS)
            .label(t("panel.closeTab").replace("{title}", &title))
            .role("button")
            .focusable(true)
            .child(text("×").font(type_::LABEL).color(theme.text_secondary))
            .on_press_tx(close.clone());
        let close_button = crate::ui::dialog::focused_enter(close_button, close_key, close);
        let press_er = er.clone();
        let key_er = er.clone();
        let tab_key = format!("tab-{id}");
        let tab_item = row()
            .key(tab_key.clone())
            .role("tab")
            .label(title.clone())
            .focusable(true)
            .tab_index(if selected { 0 } else { -1 })
            .focus_selected(selected)
            .help(title.clone())
            .h(48.0)
            .px(12.0)
            .gap(8.0)
            .center_y()
            .fill(if selected {
                view_palette.map_or(theme.control_off, |p| p.surface)
            } else {
                view_palette.map_or(theme.bg, |p| p.surface_alt)
            })
            .on_press_tx(move |state: &mut AppState, tx| {
                activate_tab(state, id, press_er.as_ref(), tx);
            })
            .on_key(move |state: &mut AppState, event: &KeyEvent, tx| {
                if event.mods != Mods::default() || tx.focused() != Some(tab_key.as_str()) {
                    return false;
                }
                if event.key == Key::Enter {
                    if !tx.key_repeat() {
                        activate_tab(state, id, key_er.as_ref(), tx);
                    }
                    return true;
                }
                let ids = state.tabs.tabs();
                let Some(index) = ids.iter().position(|tab| tab.id == id) else {
                    return false;
                };
                let next = match event.key {
                    Key::Right => (index + 1) % ids.len(),
                    Key::Left => (index + ids.len() - 1) % ids.len(),
                    Key::Home => 0,
                    Key::End => ids.len() - 1,
                    _ => return false,
                };
                let next_id = ids[next].id;
                activate_tab(state, next_id, key_er.as_ref(), tx);
                true
            })
            .children(view.map(|_| {
                rune::icon(&icons::ICON_EYE, 14.0)
                    .key(format!("tab-view-icon-{id}"))
                    .color(rune::color::hex("#c084fc").unwrap_or(theme.text_secondary))
                    .a11y_hidden()
            }))
            .children(super::navigator::native_monitor::tab_icon(state, id))
            .children(modified.then(|| {
                col()
                    .key(format!("tab-dirty-{id}"))
                    .size(7., 7.)
                    .radius(4.)
                    .fill(crate::ui::theme::colors(dark.unwrap_or(false)).warning)
                    .help(t("hub.unsaved"))
            }))
            .child(if context_label.is_empty() || view.is_some() {
                text(title)
                    .font(type_::LABEL)
                    .color(theme.text)
                    .max_w(200.)
                    .truncate()
            } else {
                col()
                    .gap(1.)
                    .max_w(210.)
                    .child(
                        text(name)
                            .font(type_::LABEL)
                            .color(theme.text)
                            .max_w(210.)
                            .truncate(),
                    )
                    .child(
                        text(context_label)
                            .key(format!("tab-source-{id}"))
                            .font(rune::TextStyle::new(11., 450.).lh(14.))
                            .color(theme.text_secondary)
                            .max_w(210.)
                            .truncate(),
                    )
            })
            .child(close_button)
            .child(
                col()
                    .key(format!("tab-underline-{id}"))
                    .absolute(0.0, 46.0)
                    .w_full()
                    .h(2.0)
                    .fill(underline),
            );
        let tab_item = if let Some(palette) = view_palette {
            tab_item
                .w(266.0)
                .min_w(266.0)
                .border_sides([0.0, 1.0, 0.0, 0.0], palette.edge)
        } else {
            tab_item.max_w(278.0)
        };
        strip = strip.child(if context && er_id != Some(id) {
            tab_context::trigger(tab_item, state, id)
        } else {
            tab_item
        });
    }
    // A single scroll child otherwise expands to the viewport width in Rune.
    if state.tabs.tabs().len() == 1 {
        strip = strip.child(col().w(1.0).h(1.0).a11y_hidden());
    }
    if !context
        || state.tabs.tabs().is_empty()
        || !super::connection_workspace_home::connected_sql_home_available(state)
    {
        return strip;
    }

    let home_label = t("connWin.home.backToHome");
    let home_active = state.tabs.selected().is_none();
    let press = |state: &mut AppState| {
        state.show_connected_home();
    };
    let key_press = press;
    let home_button = row()
        .key("connected-home-button")
        .w(36.0)
        .h(36.0)
        .mx(6.0)
        .center()
        .radius(crate::ui::BUTTON_RADIUS)
        .role("button")
        .label(home_label)
        .help(home_label)
        .focusable(true)
        .focus_selected(home_active)
        .focus_ring(2.0, 0.0, crate::ui::theme::accent(dark.unwrap_or(false)))
        .fill(if home_active {
            theme.control_off
        } else {
            theme.bg
        })
        .hover(theme.control_off)
        .on_press(move |state: &mut AppState| press(state))
        .on_key(move |state: &mut AppState, event: &KeyEvent, tx: &mut Tx| {
            let activates =
                event.key == Key::Enter || matches!(&event.key, Key::Text(value) if value == " ");
            if !activates || event.mods != Mods::default() {
                return false;
            }
            if !tx.key_repeat() {
                key_press(state);
            }
            true
        })
        .child(rune::icon(&ICON_ARROW_LEFT, 16.0).color(theme.text_secondary));

    row()
        .key("tab-strip-shell")
        .w_full()
        .min_w(0.0)
        .h(48.0)
        .shrink()
        .center_y()
        .fill(theme.bg)
        .child(home_button)
        .child(strip)
}

fn activate_tab(state: &mut AppState, id: u32, er: Option<&(u32, std::rc::Rc<()>)>, tx: &mut Tx) {
    let activated = if let Some((_, lease)) = er.filter(|(owner, _)| *owner == id) {
        state.activate_database_er_tab(id, lease)
    } else {
        state.database_er_tab_id() != Some(id)
            && (state.tabs.selected().is_some_and(|tab| tab.id == id) || state.select_tab(id))
    };
    if activated {
        let ring = tx.by_keys();
        focus_tab(id, tx, ring);
    }
}

fn focus_tab(id: u32, tx: &mut Tx, ring: bool) {
    let key = format!("tab-{id}");
    tx.scroll_into_view_in(TAB_STRIP, &key);
    tx.focus(key, ring);
}

pub(crate) fn focus_after_tab_close(state: &AppState, tx: &mut Tx, ring: bool) {
    if let Some(tab) = state.tabs.selected() {
        focus_tab(tab.id, tx, ring);
    } else if super::connection_workspace_home::empty_connected_sql_home(state) {
        tx.focus("home-quick-new-query", ring);
    } else {
        tx.focus("conn-toolbar-new-query", ring);
    }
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
    let close = state.can_hint_query_close_when_focused()
        || crate::data_grid::can_hint_table_close_when_focused(state);
    let details = crate::data_grid::detail::can_hint_space_when_focused(state)
        || crate::views::content_view::query_detail_applicable(state);
    let canonical = vm.shortcuts_text_for_capabilities(new_query.as_deref(), true, true);
    vm.shortcuts_override =
        Some(vm.shortcuts_text_for_capabilities(new_query.as_deref(), close, details));
    if let Some(status) = super::native_kv::workbench_status(state) {
        let database_label = status.database_label();
        let projection = status.projection(&database_label);
        crate::views::content_status_bar::build_with_shortcut_lane(
            &vm,
            dark,
            live_table_data,
            Some(&projection),
            Some(&canonical),
        )
    } else {
        crate::views::content_status_bar::build_with_shortcut_lane(
            &vm,
            dark,
            live_table_data,
            None,
            Some(&canonical),
        )
    }
}
