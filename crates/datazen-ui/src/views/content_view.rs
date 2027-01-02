
use crate::ui::layout::Flexible;
use rune::tok::{self};
use rune::{row, El, KeyEvent, Tx};

use crate::state_def::AppState;

pub fn query_detail_key_preview(state: &mut AppState, event: &KeyEvent, tx: &mut Tx) -> bool {
    if !matches!(&event.key, rune::Key::Text(value) if value == " ")
        || tx.key_repeat()
        || tx.text_focused()
        || !crate::data_grid::query_detail::applicable(state)
        || tx.focus_within("query-code-editor")
        || tx.focus_within("content-toolbar")
        || tx.focus_within("tab-strip")
        || tx.focus_within("content-view-drawers")
        || tx.focus_within("query-toolbar")
        || tx.focus_within("query-history-list")
        || tx.focus_within("query-error-actions")
        || tx.focus_within("query-explain-panel")
        || tx.focus_within("query-result-tabs")
    {
        return false;
    }
    crate::data_grid::query_detail::toggle(state, tx);
    true
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ContentViewVm {
    pub has_active_panel: bool,
    pub is_kv_panel: bool,
    pub detail_open: bool,
    pub detail_panel_applicable: bool,
    pub react_toolbar_gate: bool,
    pub react_status_gate: bool,
    pub document_vm: Option<super::document_connection_view::DocumentViewVm>,
}

impl ContentViewVm {
    pub fn show_toolbar(&self) -> bool {
        self.has_active_panel && !self.is_kv_panel
    }

    pub fn show_status_bar(&self) -> bool {
        self.has_active_panel
    }

    pub fn show_drawers(&self) -> bool {
        self.detail_open && self.detail_panel_applicable
    }

    pub fn from_host(state: &crate::state_def::AppState) -> Self {
        let has_active_panel = state.active == crate::types::Section::Workspace
            && state.connection.connect_loading.is_none()
            && (state.tabs.selected().is_some()
                || state.connection.native_kv.is_some()
                || state.schema.er_schema.is_some());
        Self {
            has_active_panel,
            is_kv_panel: false,
            detail_open: crate::data_grid::query_detail::applicable(state)
                && state.query.query_detail_open,
            detail_panel_applicable: has_active_panel,
            react_toolbar_gate: false,
            react_status_gate: true,
            document_vm: None,
        }
    }
}

pub fn build(
    state: &crate::state_def::AppState,
    theme: tok::Theme,
    dark: bool,
    vm: &ContentViewVm,
    layer: &mut Vec<El>,
) -> El {
    let mut root = crate::ui::layout::full_column("content-view").flex_pane();
    let plain_home = super::connection_page::plain_connections_home(state, vm);
    let connected_home = super::connection_page::plain_connected_sql_home(state, vm);
    let scoped_table_inspection = state.active == crate::types::Section::Workspace
        && state.selected_bound_table().is_some_and(|target| {
            !state.selected_bound_view() || !state.bound_structure_is_current(target)
        });
    if plain_home || connected_home || scoped_table_inspection {
        root = root.child(row().key("content-toolbar-absent").h(0.0));
    } else if state.connection.native_kv.is_some() && state.active == crate::types::Section::Workspace {
        root = root.child(row().key("content-toolbar-absent").h(0.0));
    } else if vm.react_toolbar_gate && vm.show_toolbar() {
        root = root.child(super::content_toolbar(state, theme, dark));
    } else if vm.react_toolbar_gate {
        root = root.child(row().key("content-toolbar-absent").h(0.0));
    } else {
        root = root.child(super::content_toolbar(state, theme, dark));
    }

    root = root
        .children(super::connection_open_view::failed_notice(state, dark))
        .children(state.query.sql_close_notice.as_ref().map(|notice| {
            crate::ui::typography::secondary_label(theme, notice.clone()).key("disconnect-notice")
        }))
        .children(super::navigation::saved_object_filter::status(state, theme));

    root = root.child(if state.active != crate::types::Section::Workspace {
        row().key("tab-strip-absent").h(0.0)
    } else if state.connection.native_kv.is_some() {
        super::native_kv::workbench_tab_strip(state, dark)
            .unwrap_or_else(|| row().key("tab-strip-absent").h(0.0))
    } else if state.tabs.tabs().is_empty() {
        row().key("tab-strip-absent").h(0.0)
    } else {
        super::chrome::tab_strip_with_context(state, theme, dark, layer)
    });

    let override_body = super::connection_open_view::workspace_connecting_pane(state, dark)
        .or_else(|| super::navigator::native_monitor::view(state, dark))
        .or_else(|| super::navigator::native_objects::view(state, dark));
    let show_live_ai = override_body.is_none()
        && state.active == crate::types::Section::Workspace
        && state.connection.native_kv.is_none()
        && state.ai.ai_chat_open;
    let panes = crate::ui::layout::full_column("content-view-panes")
        .flex_pane()
        .child(override_body.unwrap_or_else(|| super::page_body(state, theme, dark, layer)));

    let live_ai_aside = show_live_ai.then(|| super::ai_chat_aside(state, theme, dark, layer));
    let mut main = if show_live_ai {
        crate::ui::layout::full_row("workspace-with-ai-chat")
            .flex_pane()
            .child(
                crate::ui::layout::split_column("workspace-content")
                    .min_h(0.0)
                    .child(panes),
            )
    } else {
        crate::ui::layout::full_row("content-view-main")
            .flex_pane()
            .child(panes)
    };
    if let Some(detail) = crate::data_grid::detail::mount(state, dark, layer) {
        main = main.child(detail);
    }

    if vm.show_drawers()
        && crate::data_grid::query_detail::applicable(state)
        && state.query.query_detail_open
    {
        main = main.child(crate::data_grid::query_detail::mount(state, dark, layer));
    } else {
        main = main.child(row().key("content-view-drawers-absent").size(0.0, 0.0));
    }
    root = root.child(if let Some(aside) = live_ai_aside {
        crate::ui::layout::full_row("content-view-main")
            .flex_pane()
            .child(main.child(aside))
    } else {
        main
    });

    if !plain_home && (!vm.react_status_gate || vm.show_status_bar()) {
        let live_panel = state.active == crate::types::Section::Workspace && vm.has_active_panel;
        root = root.child(super::chrome::content_status_bar_with_live_table_paint(
            state, dark, live_panel,
        ));
    } else {
        root = root.child(row().key("content-status-bar-absent").h(0.0));
    }

    root
}
