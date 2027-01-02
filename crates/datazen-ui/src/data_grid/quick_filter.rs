use crate::ui::layout::Flexible;
use crate::{
    i18n::t,
    ui::{field::TextField, kit::kit},
    AppState,
};
use datazen_ui_api::{parse_filter_for_apply, FilterApplicationError};
use rune::{row, El, Key};

const INPUT_KEY: &str = "table-quick-filter";

pub(super) enum Error {
    Expression(String),
    NestedLogic,
}

fn apply(state: &mut AppState, owner: (u32, u32)) {
    state.table.active.grid.quick_filter_pending_blur = None;
    if super::filter_sql::panel_owner(state) != Some(owner)
        || state.table.table_view != crate::types::TableView::Data
        || state.table.table_loading.is_some()
    {
        return;
    }
    let input = state.table.active.filter_editor.text.trim();
    state.table.active.grid.quick_filter_error = None;
    if input.is_empty() {
        super::filter_sql::apply_toolbar_conditions(state, Vec::new());
        return;
    }
    let columns = (0..state.table.active.grid.cols)
        .filter_map(|index| state.table.active.grid.column_name(index).map(str::to_owned))
        .collect::<Vec<_>>();
    let conditions = match parse_filter_for_apply(input, &columns) {
        Ok(conditions) => conditions,
        Err(FilterApplicationError::Parse(error)) => {
            state.table.active.grid.quick_filter_error = Some(Error::Expression(error.error));
            return;
        }
        Err(FilterApplicationError::NestedLogic) => {
            state.table.active.grid.quick_filter_error = Some(Error::NestedLogic);
            return;
        }
    };
    super::filter_sql::apply_toolbar_conditions(state, conditions);
}

pub(crate) fn poll_blur(state: &mut AppState, tx: &rune::Tx) -> bool {
    if tx.focus_within(INPUT_KEY) || state.table.table_loading.is_some() {
        return false;
    }
    let Some(owner) = state.table.active.grid.quick_filter_pending_blur.take() else {
        return false;
    };
    if state.table.active.filter_editor.text.trim().is_empty() {
        return false;
    }
    apply(state, owner);
    true
}

pub(super) fn field(state: &AppState, owner: (u32, u32), dark: bool) -> El {
    TextField::standard(INPUT_KEY, &state.table.active.filter_editor)
        .text_style(super::view::label_style())
        .grow()
        .pad_x(8.0)
        .invalid(
            state.table.active.grid.quick_filter_error.is_some(),
            kit(dark).c.danger.fg,
        )
        .placeholder(t("filter.quickPlaceholder"))
        .label(t("filter.quickPlaceholder"))
        .disabled(state.table.table_loading.is_some())
        .on_edit(|state: &mut AppState| &mut state.table.active.filter_editor)
        .on_change(move |state: &mut AppState, _| {
            state.table.active.grid.quick_filter_error = None;
            state.table.active.grid.quick_filter_pending_blur = Some(owner);
        })
        .on_submit(move |state: &mut AppState, _| apply(state, owner))
        .on_key(move |state: &mut AppState, event, _| {
            if event.key == Key::Tab
                && state.table.active.grid.quick_filter_pending_blur.is_some()
                && !event.mods.cmd
                && !event.mods.ctrl
                && !event.mods.alt
                && !state.table.active.filter_editor.text.trim().is_empty()
            {
                apply(state, owner);
            }
            false
        })
        .build(dark)
        .min_w(0.0)
}

pub(super) fn error(state: &AppState, dark: bool) -> Option<El> {
    let k = kit(dark);
    let message = match state.table.active.grid.quick_filter_error.as_ref()? {
        Error::Expression(detail) => t("filter.invalidExpression").replace("{error}", detail),
        Error::NestedLogic => t("filter.nestedLogic").to_owned(),
    };
    Some(
        row()
            .key("table-quick-filter-error")
            .role("alert")
            .fit_width()
            .px(12.0)
            .py(4.0)
            .fill(k.c.danger.fg.alpha(0.10))
            .border_sides([0.0, 0.0, 1.0, 0.0], k.c.danger.fg.alpha(0.30))
            .child(crate::ui::typography::error_caption(k, message).wrap()),
    )
}
