use crate::ui::layout::Flexible;
use crate::ui::typography::KitText;
use rune::{col, icon, row, text, tok, El, Key, Mods};

use crate::views::result_workspace::{live_chart, result_table_view, result_workspace};
use crate::{
    data_grid::DataGrid,
    i18n::t,
    icons::{ICON_PIN, ICON_PIN_OFF, ICON_X},
    types::ResultView,
    AppState,
};

use super::{native_explain, native_query_export};

pub(super) fn tabs(
    state: &AppState,
    dark: bool,
    explain_owner: Option<native_explain::PlanOwner>,
) -> Option<El> {
    if state.connection.desktop_connection.is_some() && state.query.active_editor.results.tabs.len() < 2 && explain_owner.is_none()
    {
        return None;
    }
    let kit = crate::ui::kit::kit(dark);
    let mut items = row().key("query-result-tab-items").h(27.0).center_y();
    for (index, tab) in state.query.active_editor.results.tabs.iter().enumerate() {
        let id = tab.id;
        let selected = state.query.active_editor.results.selected == Some(id);
        let active = explain_owner.is_none() && selected;
        let grid = if selected {
            state.query.active_editor.results.grid.as_ref()
        } else {
            tab.grid.as_ref()
        };
        let label = format!("{} {}", t("query.result"), index + 1);
        let detail = grid.map(|grid| match tab.execution_stats {
            Some(stats) => format!(
                "({} {}, {}ms)",
                grid.rows,
                t("common.rows"),
                stats.elapsed_ms
            ),
            None => format!("({} {})", grid.rows, t("common.rows")),
        });
        let select = move |state: &mut AppState| {
            if explain_owner == native_explain::selected_owner(state)
                && state.select_query_result_tab(id)
            {
                if let Some(owner) = explain_owner {
                    owner.close(state);
                }
            }
        };
        items = items.child(press(
            row()
                .key(format!("query-result-tab-{id}"))
                .h(27.0)
                .shrink()
                .px(10.0)
                .gap(6.0)
                .role("tab")
                .label(label.clone())
                .focus_selected(active)
                .center_y()
                .hover(kit.c.surface_raised)
                .child(
                    text(label)
                        .key(format!("query-result-label-{id}"))
                        .font(rune::TextStyle::new(
                            12.0,
                            if active { 500.0 } else { 400.0 },
                        ))
                        .color(if active {
                            kit.c.text_base
                        } else {
                            kit.c.text_muted
                        }),
                )
                .children(
                    detail.map(|detail| kit.muted_text(detail, rune::TextStyle::new(10.0, 400.0))),
                )
                .children(active.then(|| {
                    row()
                        .pin(Some(0.0), None, Some(0.0), Some(0.0))
                        .h(2.0)
                        .fill(kit.c.bg_accent)
                        .a11y_hidden()
                }))
                .child(press(
                    row()
                        .key(format!("query-result-pin-{id}"))
                        .size(18.0, 18.0)
                        .center()
                        .role("button")
                        .radius(crate::ui::BUTTON_RADIUS)
                        .label(t(if tab.pinned {
                            "query.unpinTab"
                        } else {
                            "query.pinTab"
                        }))
                        .checked(tab.pinned)
                        .hover(kit.c.surface_raised)
                        .child(
                            icon(if tab.pinned { &ICON_PIN_OFF } else { &ICON_PIN }, 12.0).color(
                                if tab.pinned {
                                    kit.c.text_accent
                                } else {
                                    kit.c.text_muted
                                },
                            ),
                        ),
                    move |state| state.toggle_pin_query_result_tab(id),
                ))
                .child(press(
                    row()
                        .key(format!("query-result-close-{id}"))
                        .size(18.0, 18.0)
                        .center()
                        .role("button")
                        .radius(crate::ui::BUTTON_RADIUS)
                        .label(t("connWin.closeTab"))
                        .hover(kit.c.surface_raised)
                        .child(icon(&ICON_X, 12.0).color(kit.c.text_muted)),
                    move |state| {
                        state.close_query_result_tab(id);
                    },
                )),
            select,
        ));
    }
    Some(
        crate::ui::layout::full_row("query-result-tabs")
            .h(28.0)
            .shrink()
            .min_w(0.0)
            .px(4.0)
            .fill(kit.c.layer_01)
            .border_sides([0.0, 0.0, 1.0, 0.0], kit.c.border_base)
            .scroll_x()
            .child(items),
    )
}

fn press(control: El, action: impl Fn(&mut AppState) + Copy + 'static) -> El {
    control
        .focusable(true)
        .on_press(action)
        .on_key(move |state, key, tx| {
            if key.key != Key::Enter || key.mods != Mods::default() {
                return false;
            }
            if !tx.key_repeat() {
                action(state);
            }
            true
        })
}

pub(super) fn mount(
    state: &AppState,
    grid: &DataGrid,
    theme: tok::Theme,
    dark: bool,
    elapsed_ms: Option<u64>,
    truncated_to: Option<u32>,
    adaptive_table: bool,
    layer: &mut Vec<El>,
) -> El {
    let view = state.effective_result_view();
    let id = state.query.active_editor.results.selected;
    let set_view = move |state: &mut AppState, view| {
        if state.active == crate::Section::Workspace
            && super::query_selected(state)
            && state.query.active_editor.results.selected == id
        {
            state.set_result_view(view);
        }
    };
    let (surface, actions) = if view == ResultView::Chart {
        live_chart::build(state, grid, dark, layer)
    } else {
        (
            result_table_view::mount(
                state,
                grid,
                theme,
                dark,
                elapsed_ms,
                truncated_to,
                adaptive_table,
                layer,
            ),
            native_query_export::trigger(state, dark),
        )
    };
    let content = col()
        .w_full()
        .flex_height()
        .children(native_query_export::status(state, theme))
        .child(surface);
    let results = result_workspace::mount(
        view,
        crate::state_def::ChartState::available(grid),
        grid.total_rows() == 0,
        set_view,
        actions,
        content,
        dark,
    );
    if let Some(export) = super::published_query_export::mount(state, dark) {
        col().w_full().flex_height().child(export).child(results)
    } else {
        results
    }
}
