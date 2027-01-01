//! Read the selected query result through its own editor/result owner.
//! No Table write authority, JSON row projection, or database read is added.
use crate::{
    components::data_table::detail_panel::{DetailPanel, DetailPanelState, OwnedField},
    AppState,
};
use rune::{col, text, El, Tx};

pub(crate) fn applicable(state: &AppState) -> bool {
    state.active == crate::types::Section::Workspace && state.tabs.selected_query().is_some()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Owner {
    editor: u32,
    result: Option<(u32, Option<u32>)>,
    epoch: u64,
}

impl Owner {
    fn search_scope(self) -> String {
        let (id, generation) = self.result.unwrap_or_default();
        format!(
            "{}-{id}-{}-{}",
            self.editor,
            generation.unwrap_or_default(),
            self.epoch
        )
    }
}

fn owner(state: &AppState) -> Option<Owner> {
    if !state.query_detail_open || state.results.detail.epoch == u64::MAX || !applicable(state) {
        return None;
    }
    let editor = state.tabs.selected_query()?.id;
    let result = state.results.selected();
    if result
        .and_then(|tab| tab.owner_editor_tab)
        .is_some_and(|id| id != editor)
    {
        return None;
    }
    Some(Owner {
        editor,
        result: result.map(|tab| (tab.id, tab.generation)),
        epoch: state.results.detail.epoch,
    })
}

pub(crate) fn toggle(state: &mut AppState, tx: &mut Tx) {
    if !applicable(state) {
        return;
    }
    state.query_detail_open = !state.query_detail_open;
    state.results.detail.reset();
    if !state.query_detail_open && tx.focus_within("content-view-drawers") {
        tx.focus("content-toolbar-detail-toggle", tx.by_keys());
    }
}

fn clear_search(state: &mut AppState, current: Owner, tx: &mut Tx) {
    if owner(state) == Some(current) {
        state.results.detail.panel.query = rune::TextEdit::new(String::new());
        tx.focus(
            format!("query-detail-search-input-{}", current.search_scope()),
            tx.by_keys(),
        );
    }
}

fn panel_input(state: &mut AppState, current: Owner) -> &mut DetailPanelState {
    if owner(state) == Some(current) {
        &mut state.results.detail.panel
    } else {
        state.results.detail.detached_input = DetailPanelState::default();
        &mut state.results.detail.detached_input
    }
}

pub(crate) fn poll(state: &mut AppState, tx: &mut Tx) -> bool {
    let Some(focus) = tx
        .focused()
        .filter(|focus| focus.starts_with("query-detail-search-"))
    else {
        return false;
    };
    let live = owner(state).is_some_and(|current| {
        let scope = current.search_scope();
        focus == format!("query-detail-search-input-{scope}")
            || focus == format!("query-detail-search-clear-{scope}")
    });
    if !live {
        tx.blur();
    }
    !live
}

fn selected_row(state: &AppState, current: Owner) -> Option<(&super::DataGrid, usize)> {
    current.result?;
    let grid = state.results.grid.as_ref()?;
    let (row, _) = grid.detail_row_owner()?;
    matches!(
        state.effective_result_view(),
        crate::types::ResultView::Table
    )
    .then_some((grid, grid.original_row(row)))
}

/// One actual selected result owns the read-only explanation. Closed or
/// selectionless drawers leave the current grid's notice exactly as before.
pub(crate) fn owns_result_reason(state: &AppState) -> bool {
    owner(state)
        .and_then(|current| selected_row(state, current))
        .is_some()
}

fn reason_notice(state: &AppState, dark: bool) -> Option<El> {
    if !owns_result_reason(state) {
        return None;
    }
    let reason = crate::views::result_workspace::live_write::reason(state)?;
    let k = crate::ui::kit::kit(dark);
    Some(
        crate::ui::typography::styled_text(
            crate::i18n::t(reason),
            k.ty.text_xsmall,
            k.c.text_muted,
        )
        .key("result-grid-readonly-reason")
        .w_full()
        .min_w(0.0)
        .px(12.0)
        .py(6.0)
        .fill(k.c.layer_02)
        .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
        .wrap(),
    )
}

fn fields(state: &AppState, current: Owner) -> Option<Vec<OwnedField<'_>>> {
    let (grid, original) = selected_row(state, current)?;
    (0..grid.cols)
        .map(|raw| {
            Some(OwnedField {
                raw,
                name: grid.column_name(raw)?,
                declared_type: grid.query_column_type(raw),
                value: grid.query_detail_value(original, raw),
                quick_look: false,
                editable_text: false,
            })
        })
        .collect()
}

pub(crate) fn mount(state: &AppState, dark: bool, layer: &mut Vec<El>) -> El {
    let current = owner(state);
    let fields = current.and_then(|current| fields(state, current));
    let close = crate::ui::button::action("content-view-detail-close", "Close")
        .radius(crate::ui::BUTTON_RADIUS)
        .w(20.0)
        .h(20.0)
        .center()
        .child(text("×").wrap())
        .on_press(move |state: &mut AppState, tx: &mut Tx| {
            if current.is_some() && owner(state) == current {
                toggle(state, tx);
                tx.focus("content-toolbar-detail-toggle", tx.by_keys());
            }
        });
    let mut panel = DetailPanel::<AppState>::new(&state.results.detail.panel)
        .open(true)
        .header_action(Some(close))
        .above_header(reason_notice(state, dark))
        .owned_read_only(fields.as_deref(), state.results.detail.epoch);
    if let Some(current) = current {
        panel = panel
            .query_search_scope(current.search_scope())
            .host(move |state| panel_input(state, current))
            .on_owned_search(|_, _| {}, move |state, tx| clear_search(state, current, tx));
    }
    col()
        .key("content-view-drawers")
        .w(288.0)
        .min_w(0.0)
        .h_full()
        .child(
            col()
                .key("content-view-detail")
                .label(crate::i18n::t("detail.title"))
                .h_full()
                .children(panel.build(dark, layer)),
        )
}

#[cfg(test)]
mod tests;
