//! View functions for the DataZen Rune UI.

use super::*;
use crate::i18n::t;
use crate::ui::layout;
use crate::ui::typography;

use crate::state_def::AppState;
use crate::types::Tool;
use datazen_ui_api::WorkspaceApi;
use rune::tok;
use rune::{row, El};

pub fn tools_page(state: &AppState, theme: tok::Theme, dark: bool, layer: &mut Vec<El>) -> El {
    if state.desktop.supports_native_transfer() {
        return super::native_transfer::view(state, theme, dark, layer);
    }
    if let Some(operation) = state.desktop.rune_web_tool_target() {
        return super::rune_web_tool_page::view(state, theme, operation);
    }
    let entry = |key: &str, label: &str, tool: Tool, active: bool| {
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
            .child(typography::label(theme, label))
            .on_press(move |state: &mut AppState| state.set_tool(tool))
    };
    layout::stack("tools-page", 8.0)
        .child(
            layout::full_row("tool-switcher")
                .h(28.0)
                .gap(6.0)
                .center_y()
                .child(typography::title(theme, "Data tools".to_owned()))
                .child(entry(
                    "tool-sync",
                    "Sync",
                    Tool::Sync,
                    state.tool == Tool::Sync,
                ))
                .child(entry(
                    "tool-compare",
                    t("sync.compare"),
                    Tool::Compare,
                    state.tool == Tool::Compare,
                ))
                .child(entry(
                    "tool-transfer",
                    "Transfer",
                    Tool::Transfer,
                    state.tool == Tool::Transfer,
                ))
                .child(entry(
                    "tool-search",
                    "Search values",
                    Tool::ValueSearch,
                    state.tool == Tool::ValueSearch,
                )),
        )
        .child(match state.tool {
            Tool::Sync => sync_tool(state, theme, dark),
            Tool::Compare => compare_tool(state, theme),
            Tool::Transfer => transfer_tool(state, theme),
            Tool::ValueSearch => value_search_tool(state, theme, dark),
        })
}
pub fn sync_tool(state: &AppState, theme: tok::Theme, dark: bool) -> El {
    let mut section = layout::stack("sync-tool", 6.0);
    match state.sync_step {
        0 => {
            section = section.child(
                layout::full_row("sync-step-1")
                    .h(28.0)
                    .gap(8.0)
                    .center_y()
                    .child(
                        crate::ui::toolbar::compact_action("sync-source", theme)
                            .child(typography::label(
                                theme,
                                format!("source: {}", state.sync_source),
                            ))
                            .on_press(|state: &mut AppState| state.cycle_sync_source()),
                    )
                    .child(
                        crate::ui::toolbar::compact_action("sync-target", theme)
                            .child(typography::label(
                                theme,
                                format!("target: {}", state.sync_target),
                            ))
                            .on_press(|state: &mut AppState| state.cycle_sync_target()),
                    )
                    .child(
                        crate::ui::toolbar::compact_action("sync-endpoints-next", theme)
                            .child(typography::label(theme, t("sync.next")))
                            .on_press(|state: &mut AppState| state.sync_next_endpoints()),
                    ),
            )
        }
        1 => {
            section = section.child(
                layout::full_row("sync-step-1-done")
                    .h(24.0)
                    .center_y()
                    .child(typography::secondary_label(
                        theme,
                        format!("{} → {}", state.sync_source, state.sync_target),
                    )),
            );
            let mut tables = layout::stack("sync-step-2", 4.0);
            for table in state.workspace.connection_tables(&state.sync_source) {
                let selected = state.sync_tables.contains(&table);
                tables = tables.child(
                    row()
                        .key(format!("sync-table-{table}"))
                        .w(220.0)
                        .h(24.0)
                        .px(8.0)
                        .center_y()
                        .radius(crate::ui::BUTTON_RADIUS)
                        .fill(if selected {
                            crate::ui::theme::accent(true)
                        } else {
                            theme.control_off
                        })
                        .child(typography::label(theme, table.clone()))
                        .on_press(move |state: &mut AppState| state.toggle_sync_table(&table)),
                );
            }
            section = section.child(tables).child(
                layout::full_row("sync-table-controls")
                    .h(28.0)
                    .gap(8.0)
                    .center_y()
                    .child(
                        crate::ui::toolbar::compact_action("sync-select-all", theme)
                            .child(typography::label(theme, t("common.selectAll")))
                            .on_press(|state: &mut AppState| state.sync_select_all()),
                    )
                    .child(
                        crate::ui::toolbar::compact_action("sync-clear", theme)
                            .child(typography::label(theme, t("filter.clear")))
                            .on_press(|state: &mut AppState| state.sync_clear_tables()),
                    )
                    .child(
                        crate::ui::toolbar::compact_action("sync-tables-next", theme)
                            .child(typography::label(theme, t("sync.next")))
                            .on_press(|state: &mut AppState| state.sync_next_tables()),
                    ),
            );
        }
        2 => {
            section = section.child(
                layout::full_row("sync-step-1-done")
                    .h(24.0)
                    .center_y()
                    .child(typography::secondary_label(
                        theme,
                        format!("{} → {}", state.sync_source, state.sync_target),
                    )),
            );
            let mut options = layout::stack("sync-step-3", 4.0);
            for (index, label) in AppState::SYNC_OPTION_LABELS.iter().enumerate() {
                let on = state.sync_options[index];
                options = options.child(
                    row()
                        .key(format!("sync-option-{index}"))
                        .w(260.0)
                        .h(24.0)
                        .px(8.0)
                        .center_y()
                        .radius(crate::ui::BUTTON_RADIUS)
                        .fill(if on {
                            crate::ui::theme::accent(true)
                        } else {
                            theme.control_off
                        })
                        .child(typography::label(
                            theme,
                            format!("{}: {}", if on { "on" } else { "off" }, label),
                        ))
                        .on_press(move |state: &mut AppState| state.toggle_sync_option(index)),
                );
            }
            section = section.child(options).child(
                crate::ui::toolbar::compact_action("sync-preview-next", theme)
                    .w(120.0)
                    .child(typography::label(theme, t("common.preview")))
                    .on_press(|state: &mut AppState| state.sync_show_preview()),
            );
        }
        3 => {
            section = section.child(
                layout::full_row("sync-step-1-done")
                    .h(24.0)
                    .center_y()
                    .child(typography::secondary_label(
                        theme,
                        format!("{} → {}", state.sync_source, state.sync_target),
                    )),
            );
            if let Some(grid) = &state.sync_preview_grid {
                section = section.child(crate::data_grid::result_panel(
                    state,
                    grid,
                    crate::data_grid::GridSlot::SyncPreview,
                    theme.text,
                    theme.text_secondary,
                    theme.control_off,
                    dark,
                ));
            }
            section = section.child(
                layout::full_row("sync-run-controls")
                    .h(28.0)
                    .gap(8.0)
                    .center_y()
                    .child(
                        crate::ui::toolbar::compact_action("sync-run", theme)
                            .child(typography::label(theme, "Run sync"))
                            .on_press(|state: &mut AppState| state.sync_run()),
                    )
                    .child(
                        crate::ui::toolbar::compact_action("sync-refresh", theme)
                            .child(typography::label(theme, "Refresh"))
                            .on_press(|state: &mut AppState| state.refresh_sync_progress()),
                    ),
            );
            if let Some(snapshot) = &state.sync_snapshot {
                section = section.child(progress_panel(snapshot, "sync", theme));
            }
        }
        _ => {
            section = section.child(
                layout::full_row("sync-step-1-done")
                    .h(24.0)
                    .center_y()
                    .child(typography::secondary_label(
                        theme,
                        format!("{} → {}", state.sync_source, state.sync_target),
                    )),
            )
        }
    }
    if let Some(error) = &state.sync_error {
        section = section.child(
            layout::full_row("sync-error")
                .h(24.0)
                .px(8.0)
                .center_y()
                .radius(6.0)
                .fill(theme.control_off)
                .child(typography::secondary_label(theme, error.clone())),
        );
    }
    section
}
