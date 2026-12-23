use crate::{
    i18n::t,
    ui::{field::TextField, kit::kit},
    AppState,
};
use datazen_ui_api::{
    flatten_to_connectors, parse_filter_for_apply, FilterConnector, FilterExpressionLogic,
};
use rune::{row, text, El, Key};

const INPUT_KEY: &str = "table-quick-filter";

pub(super) enum Error {
    Expression(String),
    NestedLogic,
}

fn apply(state: &mut AppState, owner: (u32, u32)) {
    state.grid.quick_filter_pending_blur = None;
    if super::filter_sql::panel_owner(state) != Some(owner)
        || state.table_view != crate::types::TableView::Data
        || state.table_loading.is_some()
    {
        return;
    }
    let input = state.filter_editor.text.trim();
    state.grid.quick_filter_error = None;
    if input.is_empty() {
        super::filter_sql::apply_toolbar_conditions(state, Vec::new());
        return;
    }
    let columns = (0..state.grid.cols)
        .filter_map(|index| state.grid.column_name(index).map(str::to_owned))
        .collect::<Vec<_>>();
    let parsed = match parse_filter_for_apply(input, &columns) {
        Ok(parsed) => parsed,
        Err(error) => {
            state.grid.quick_filter_error = Some(Error::Expression(error.error));
            return;
        }
    };
    let Some(flattened) = flatten_to_connectors(&parsed.expression) else {
        state.grid.quick_filter_error = Some(Error::NestedLogic);
        return;
    };
    let conditions = parsed
        .conditions
        .into_iter()
        .zip(flattened)
        .map(|(mut condition, part)| {
            condition.connector = part.connector.map(|connector| match connector {
                FilterExpressionLogic::And => FilterConnector::And,
                FilterExpressionLogic::Or => FilterConnector::Or,
            });
            condition
        })
        .collect();
    super::filter_sql::apply_toolbar_conditions(state, conditions);
}

pub(crate) fn poll_blur(state: &mut AppState, tx: &rune::Tx) -> bool {
    if tx.focused() == Some(INPUT_KEY) || state.table_loading.is_some() {
        return false;
    }
    let Some(owner) = state.grid.quick_filter_pending_blur.take() else {
        return false;
    };
    if state.filter_editor.text.trim().is_empty() {
        return false;
    }
    apply(state, owner);
    true
}

pub(super) fn field(state: &AppState, owner: (u32, u32), dark: bool) -> El {
    let k = kit(dark);
    let border = if state.grid.quick_filter_error.is_some() {
        k.c.danger.fg
    } else {
        k.c.border_base
    };
    TextField::new(INPUT_KEY, &state.filter_editor)
        .text_style(super::view::label_style())
        .height(28.0)
        .grow()
        .pad_x(8.0)
        .radius(4.0)
        .fill(k.c.surface_base)
        .border(1.0, border)
        .placeholder(t("filter.quickPlaceholder"))
        .label(t("filter.quickPlaceholder"))
        .disabled(state.table_loading.is_some())
        .on_edit(|state: &mut AppState| &mut state.filter_editor)
        .on_change(move |state: &mut AppState, _| {
            state.grid.quick_filter_error = None;
            state.grid.quick_filter_pending_blur = Some(owner);
        })
        .on_submit(move |state: &mut AppState, _| apply(state, owner))
        .on_key(move |state: &mut AppState, event, _| {
            if event.key == Key::Tab
                && state.grid.quick_filter_pending_blur.is_some()
                && !event.mods.cmd
                && !event.mods.ctrl
                && !event.mods.alt
                && !state.filter_editor.text.trim().is_empty()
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
    let message = match state.grid.quick_filter_error.as_ref()? {
        Error::Expression(detail) => t("filter.invalidExpression").replace("{error}", detail),
        Error::NestedLogic => t("filter.nestedLogic").to_owned(),
    };
    Some(
        row()
            .key("table-quick-filter-error")
            .role("alert")
            .w_full()
            .min_w(0.0)
            .px(12.0)
            .py(4.0)
            .fill(k.c.danger.fg.alpha(0.10))
            .border_sides([0.0, 0.0, 1.0, 0.0], k.c.danger.fg.alpha(0.30))
            .child(
                text(message)
                    .font(k.ty.text_xsmall)
                    .color(k.c.danger.fg)
                    .wrap(),
            ),
    )
}
