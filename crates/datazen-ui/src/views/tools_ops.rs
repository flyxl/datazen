
use super::*;
use crate::ui::prelude::*;

use crate::state_def::AppState;
use rune::tok;

pub fn value_search_tool(state: &AppState, theme: tok::Theme, dark: bool) -> El {
    layout::stack("value-search-tool", 8.0)
        .child(typography::title(theme, "Value search"))
        .child(value_search_content(state, theme, dark))
}

fn value_search_content(state: &AppState, theme: tok::Theme, dark: bool) -> El {
    let control = |key: &str| crate::ui::toolbar::compact_action(key, theme);
    let field = TextField::standard("value-search-input", &state.connection.value_search_value)
        .height(24.0)
        .width(220.0)
        .on_edit(|state: &mut AppState| &mut state.connection.value_search_value);
    let form = layout::full_row("value-search-form")
        .min_h(28.0)
        .gap(8.0)
        .center_y()
        .child(field.build(dark))
        .child(
            control("value-search-mode")
                .role("button")
                .label(t("valueSearch.modeLabel"))
                .child(typography::label(
                    theme,
                    format!("mode: {}", state.value_search_mode()),
                ))
                .on_press(AppState::cycle_value_search_mode),
        )
        .child(
            control("value-search-start")
                .role("button")
                .label(t("valueSearch.start"))
                .child(typography::label(theme, t("valueSearch.start")))
                .on_press(AppState::begin_value_search),
        )
        .child(
            control("value-search-cancel")
                .child(typography::label(theme, t("common.cancel")))
                .on_press(AppState::cancel_value_search),
        );
    let mut section = col().w_full().gap(8.0).child(form);
    section.push_if(state.connection.value_search_loading.is_some(), || {
        layout::full_row("value-search-loading")
            .h(20.0)
            .center_y()
            .child(typography::secondary_label(
                theme,
                t("valueSearch.status.running"),
            ))
    });
    section.push_some(state.connection.value_search_error.as_ref(), |error| {
        control("value-search-error")
            .w_full()
            .child(typography::secondary_label(theme, error.clone()))
    });
    if !state.connection.value_search_hits.is_empty() {
        let mut list = layout::stack("value-search-hits", 4.0);
        for (index, hit) in state.connection.value_search_hits.iter().enumerate() {
            list = list.child(
                control(&format!("value-hit-{index}"))
                    .w_full()
                    .role("button")
                    .label(format!(
                        "{}: {} · {}",
                        t("valueSearch.locate"),
                        hit.table,
                        hit.column
                    ))
                    .child(typography::label(
                        theme,
                        format!("{} · {} · {} rows", hit.table, hit.column, hit.matches),
                    ))
                    .on_press(move |state: &mut AppState| state.locate_value_search_hit(index)),
            );
        }
        section = section.child(list);
    } else if state.connection.value_search_loading.is_none() && state.connection.value_search_error.is_none() {
        section = section.child(
            control("value-search-empty")
                .w_full()
                .child(typography::secondary_label(theme, "No hits yet")),
        );
    }
    section
}
