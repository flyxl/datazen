//! View functions for the DataZen Rune UI.

use super::*;
use crate::i18n::t;
use crate::ui::layout;
use crate::ui::typography;
use crate::ui::typography::styled_text;

use crate::state_def::AppState;
use crate::ui::field::TextField;
use datazen_ui_api::WorkspaceApi;
use rune::tok;
use rune::{col, row, El};

use crate::ui::palette;

pub fn value_search_tool(state: &AppState, theme: tok::Theme, dark: bool) -> El {
    layout::stack("value-search-tool", 8.0)
        .child(typography::title(theme, "Value search"))
        .child(value_search_content(state, theme, dark))
}

fn value_search_content(state: &AppState, theme: tok::Theme, dark: bool) -> El {
    let control = |key: &str| crate::ui::toolbar::compact_action(key, theme);
    let field = TextField::new("value-search-input", &state.value_search_value)
        .height(24.0)
        .width(220.0)
        .on_edit(|state: &mut AppState| &mut state.value_search_value);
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
    if state.value_search_loading.is_some() {
        section = section.child(
            layout::full_row("value-search-loading")
                .h(20.0)
                .center_y()
                .child(typography::secondary_label(
                    theme,
                    t("valueSearch.status.running"),
                )),
        );
    }
    if let Some(error) = &state.value_search_error {
        section = section.child(
            control("value-search-error")
                .w_full()
                .child(typography::secondary_label(theme, error.clone())),
        );
    }
    if !state.value_search_hits.is_empty() {
        let mut list = layout::stack("value-search-hits", 4.0);
        for (index, hit) in state.value_search_hits.iter().enumerate() {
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
    } else if state.value_search_loading.is_none() && state.value_search_error.is_none() {
        section = section.child(
            control("value-search-empty")
                .w_full()
                .child(typography::secondary_label(theme, "No hits yet")),
        );
    }
    section
}

/// The transfer tool: pair the two tables' columns; unmapped columns are
/// listed explicitly.
pub fn transfer_tool(state: &AppState, theme: tok::Theme) -> El {
    let mut section = layout::stack("transfer-tool", 6.0)
        .child(
            layout::full_row("transfer-tables")
                .h(28.0)
                .gap(8.0)
                .center_y()
                .child(
                    crate::ui::toolbar::compact_action("transfer-left-table", theme)
                        .child(typography::label(
                            theme,
                            format!("left: {}", state.transfer_left),
                        ))
                        .on_press(|state: &mut AppState| state.cycle_transfer_table(true)),
                )
                .child(
                    crate::ui::toolbar::compact_action("transfer-right-table", theme)
                        .child(typography::label(
                            theme,
                            format!("right: {}", state.transfer_right),
                        ))
                        .on_press(|state: &mut AppState| state.cycle_transfer_table(false)),
                ),
        )
        .child(
            layout::full_row("transfer-pair-controls")
                .h(28.0)
                .gap(8.0)
                .center_y()
                .child(
                    crate::ui::toolbar::compact_action("transfer-left-col", theme)
                        .child(typography::label(
                            theme,
                            format!("col: {}", state.transfer_pair_left),
                        ))
                        .on_press(|state: &mut AppState| state.cycle_transfer_pair_column(true)),
                )
                .child(
                    crate::ui::toolbar::compact_action("transfer-right-col", theme)
                        .child(typography::label(
                            theme,
                            format!("col: {}", state.transfer_pair_right),
                        ))
                        .on_press(|state: &mut AppState| state.cycle_transfer_pair_column(false)),
                )
                .child(
                    crate::ui::toolbar::compact_action("transfer-pair", theme)
                        .child(typography::label(theme, "Pair"))
                        .on_press(|state: &mut AppState| state.pair_transfer_columns()),
                ),
        );
    for (index, (left, right)) in state.transfer_pairs.iter().enumerate() {
        section = section.child(
            layout::full_row(format!("transfer-pair-row-{index}"))
                .h(24.0)
                .px(8.0)
                .center_y()
                .radius(6.0)
                .fill(theme.control_off)
                .child(typography::label(theme, format!("{left} → {right}"))),
        );
    }
    for (side, key) in [
        (true, "transfer-unmapped-left"),
        (false, "transfer-unmapped-right"),
    ] {
        let label = if side { "left" } else { "right" };
        let unmapped = state.transfer_unmapped(side);
        let mut block = layout::stack(key, 2.0)
            .px(8.0)
            .py(4.0)
            .radius(6.0)
            .fill(theme.control_off)
            .child(typography::secondary_label(
                theme,
                format!("unmapped {label}: {}", unmapped.join(", ")),
            ));
        let _ = &mut block;
        section = section.child(block);
    }
    // D10: confirm before the port hands out a job; cancelling leaves none.
    if state.transfer_confirming {
        section = section.child(
            layout::full_row("transfer-confirm")
                .h(28.0)
                .gap(8.0)
                .center_y()
                .child(typography::label(theme, "Transfer now?".to_owned()))
                .child(
                    crate::ui::toolbar::compact_action("transfer-yes", theme)
                        .child(typography::label(theme, t("common.confirm").to_owned()))
                        .on_press(|state: &mut AppState| state.confirm_transfer()),
                )
                .child(
                    crate::ui::toolbar::compact_action("transfer-no", theme)
                        .child(typography::secondary_label(
                            theme,
                            t("common.cancel").to_owned(),
                        ))
                        .on_press(|state: &mut AppState| state.cancel_transfer()),
                ),
        );
    } else {
        section = section.child(
            crate::ui::toolbar::compact_action("transfer-start", theme)
                .w(140.0)
                .child(typography::label(theme, "Transfer".to_owned()))
                .on_press(|state: &mut AppState| state.begin_transfer_confirm()),
        );
    }
    if let Some(error) = &state.transfer_error {
        section = section.child(
            layout::full_row("transfer-error")
                .h(24.0)
                .px(8.0)
                .center_y()
                .radius(6.0)
                .fill(theme.control_off)
                .child(typography::secondary_label(theme, error.clone())),
        );
    }
    if let Some(job) = state.transfer_job {
        section = section.child(
            layout::full_row("transfer-job")
                .h(24.0)
                .px(8.0)
                .center_y()
                .radius(6.0)
                .fill(theme.control_off)
                .child(typography::secondary_label(theme, format!("job #{job}")))
                .child(
                    row()
                        .key("transfer-refresh")
                        .h(20.0)
                        .px(6.0)
                        .center_y()
                        .radius(crate::ui::BUTTON_RADIUS)
                        .fill(theme.control_off)
                        .hover(theme.press)
                        .child(typography::label(theme, "Refresh"))
                        .on_press(|state: &mut AppState| state.refresh_transfer_progress()),
                ),
        );
    }
    if let Some(snapshot) = &state.transfer_snapshot {
        section = section.child(progress_panel(snapshot, "transfer", theme));
    }
    section
}

/// The structure comparison. Step 1: the objects, same names marked.
pub fn compare_tool(state: &AppState, theme: tok::Theme) -> El {
    let objects = state
        .workspace
        .compare_objects(&state.compare_source, &state.compare_target)
        .unwrap_or_default();
    let mut section = layout::stack("compare-tool", 6.0).child(
        layout::full_row("compare-endpoints")
            .h(28.0)
            .gap(8.0)
            .center_y()
            .child(
                crate::ui::toolbar::compact_action("compare-source", theme)
                    .child(typography::label(
                        theme,
                        format!("source: {}", state.compare_source),
                    ))
                    .on_press(|state: &mut AppState| state.cycle_compare_source()),
            )
            .child(
                crate::ui::toolbar::compact_action("compare-target", theme)
                    .child(typography::label(
                        theme,
                        format!("target: {}", state.compare_target),
                    ))
                    .on_press(|state: &mut AppState| state.cycle_compare_target()),
            ),
    );
    let mut list = layout::stack("compare-objects", 4.0);
    for object in &objects {
        let mark = if object.present_on_target {
            format!("compare-match-{}", object.name)
        } else {
            format!("compare-missing-{}", object.name)
        };
        let label = format!(
            "{} {}",
            object.name,
            if object.present_on_target {
                "= both ends"
            } else {
                "= source only"
            }
        );
        list = list.child(
            layout::full_row(format!("compare-object-{}", object.name))
                .h(24.0)
                .px(8.0)
                .center_y()
                .radius(6.0)
                .fill(theme.control_off)
                .child(typography::label(theme, label))
                .child(row().key(mark).w(10.0).h(10.0).radius(5.0).fill(
                    if object.present_on_target {
                        palette::status_ok(false)
                    } else {
                        palette::status_fail(false)
                    },
                )),
        );
    }
    // The plan text: the port's string verbatim; an empty plan has its own state.
    match state
        .workspace
        .compare_plan(&state.compare_source, &state.compare_target)
    {
        Ok(plan) if !plan.is_empty() => {
            let mut block = layout::stack("compare-plan", 2.0)
                .px(12.0)
                .py(8.0)
                .radius(8.0)
                .fill(theme.control_off);
            for line in plan.lines() {
                block = block.child(styled_text(
                    line.to_owned(),
                    crate::sql_editor::editor_font(),
                    theme.text,
                ));
            }
            section = section.child(block);
        }
        Ok(_) => {
            section = section.child(
                layout::full_row("compare-plan-empty")
                    .h(40.0)
                    .px(12.0)
                    .center_y()
                    .radius(8.0)
                    .fill(theme.control_off)
                    .child(typography::secondary_label(
                        theme,
                        "No differences".to_owned(),
                    )),
            )
        }
        Err(_) => {}
    }
    // D8: apply the plan; the progress reuses the snapshot panel.
    section = section.child(
        layout::full_row("compare-apply-controls")
            .h(28.0)
            .gap(8.0)
            .center_y()
            .child(
                crate::ui::toolbar::compact_action("compare-apply", theme)
                    .child(typography::label(theme, "Apply plan"))
                    .on_press(|state: &mut AppState| state.apply_compare_plan()),
            )
            .child(
                crate::ui::toolbar::compact_action("compare-refresh", theme)
                    .child(typography::label(theme, "Refresh"))
                    .on_press(|state: &mut AppState| state.refresh_compare_progress()),
            ),
    );
    if let Some(error) = &state.compare_error {
        section = section.child(
            layout::full_row("compare-error")
                .h(24.0)
                .px(8.0)
                .center_y()
                .radius(6.0)
                .fill(theme.control_off)
                .child(typography::secondary_label(theme, error.clone())),
        );
    }
    if let Some(snapshot) = &state.compare_snapshot {
        section = section.child(progress_panel(snapshot, "compare", theme));
    }
    section.child(list)
}
