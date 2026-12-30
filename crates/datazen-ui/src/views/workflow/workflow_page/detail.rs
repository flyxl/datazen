use super::{result_csv, steps::step_status_mark};
use crate::i18n::t;
use crate::icons::{ICON_ALERT_TRIANGLE, ICON_BAR_CHART_3, ICON_TABLE_PROPERTIES};
use crate::state_def::AppState;
use crate::ui::kit::KitBorder;
use crate::ui::layout;
use crate::ui::typography;
use crate::views::workflow::page_model::WorkflowPanel;
use crate::views::workflow::step_result_utils::{
    extract_step_column_names, is_chartable_preview, js_string, step_to_statement_preview,
    step_to_statement_result, StatementResult, StepExecutionResult,
};
use rune::{col, icon, row, text, Color, El, ScrollSpec, TextStyle};
use rune_kit::Kit;

/// The chart's sampling threshold (React `rows.length > 1000`).
const SAMPLE_LIMIT: usize = 1000;

// ── the step detail view ─────────────────────────────────────────────────────

/// React's `StepDetailView` — the header (id, type, status, connection, time,
/// rows), the executed SQL, the step error, the AI step's result text, and the
/// table/chart body with its view-mode toggle (rendered only when the step's
/// result is chartable).
pub(super) fn step_detail_view(
    state: &AppState,
    step: &StepExecutionResult,
    k: &Kit,
    dark: bool,
    layer: &mut Vec<El>,
) -> El {
    let statement = step_to_statement_result(step);
    let preview = step_to_statement_preview(step);
    let chartable = preview.as_ref().is_some_and(is_chartable_preview);
    let has_data = statement
        .as_ref()
        .is_some_and(|result| !result.columns.is_empty() && !result.rows.is_empty());
    let rows_count = preview.as_ref().map_or(0, |preview| preview.rows_count);
    // An empty error string is not an error in the original step pane.
    // Use the same test for displaying an error and hiding the empty hint.
    let step_error = step.error.as_deref().filter(|error| !error.is_empty());
    let chart_mode = state.workflow_step_chart.contains(&step.step_id);

    let mut view = col().key("workflow-step-detail").grow(1.0).min_h(0.0);

    // The header row.
    let mut header = layout::full_row("workflow-step-detail-header")
        .shrink()
        .items_center()
        .gap(12.0)
        .px(12.0)
        .py(6.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
        .fill(k.c.layer_01)
        .child(
            typography::strong_caption(k, step.step_id.clone())
                .key("workflow-step-detail-id")
                .min_w(0.0)
                .shrink()
                .truncate(),
        );
    if let Some(step_type) = step.step_type.as_deref() {
        header = header.child(
            typography::faint_caption(k, format!("[{step_type}]"))
                .key("workflow-step-detail-type")
                .shrink(),
        );
    }
    header = header.child(step_status_mark(step, "workflow-step-detail-status", k));
    if let Some(connection) = step.connection_name.as_deref() {
        header = header.child(
            typography::accent_caption(k, connection.to_owned())
                .key("workflow-step-detail-connection")
                .min_w(0.0)
                .shrink()
                .truncate(),
        );
    }
    header = header.child(
        typography::faint_caption(k, format!("{}ms", step.execution_time_ms))
            .key("workflow-step-detail-time")
            .shrink(),
    );
    if rows_count > 0 {
        header = header.child(
            typography::caption(k, format!("{} {}", rows_count, t("common.rows")))
                .key("workflow-step-detail-rows")
                .shrink(),
        );
    }
    if has_data && chartable {
        header = header.child(view_toggle(state, step, chart_mode, k));
    }
    // Keep the genuine retained-result action with the table controls instead
    // of reserving a full-width row between the SQL preview and result grid.
    if has_data && !chart_mode {
        if let Some(export) = result_csv::button(state, k) {
            if !chartable {
                header = header.child(rune::el().grow(1.0).min_w(0.0));
            }
            header = header.child(export);
        }
    }
    view = view.child(header);

    // The executed SQL block.
    if let Some(sql) = step.sql_executed.as_deref().filter(|sql| !sql.is_empty()) {
        view = view.child(
            layout::full_column("workflow-step-sql")
                .shrink()
                .px(12.0)
                .py(8.0)
                .fill(k.c.bg_base)
                .child(
                    // Like the original max-h-20 overflow-auto <pre>, cap
                    // the viewport, not the document. Keep the remainder
                    // of a long statement reachable without moving results.
                    layout::full_column("workflow-step-sql-scroll")
                        .min_h(0.0)
                        .max_h(80.0)
                        .scroll(ScrollSpec {
                            stick_bottom: false,
                        })
                        .child(
                            text(sql.to_owned())
                                .key("workflow-step-sql-text")
                                .font(TextStyle {
                                    size: 11.0,
                                    line_height: 14.0,
                                    ..k.ty.mono
                                })
                                .color(k.c.text_muted)
                                .w_full()
                                .wrap_anywhere()
                                .selectable(true),
                        ),
                ),
        );
    }

    // The step error block.
    if let Some(error) = step_error {
        view = view.child(
            layout::full_column("workflow-step-error")
                .shrink()
                .px(12.0)
                .py(8.0)
                .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
                .fill(k.alpha(k.c.danger.fg, 0.05))
                .child(
                    typography::error_caption(k, error.to_owned())
                        .key("workflow-step-error-text")
                        .w_full()
                        .wrap_anywhere()
                        .selectable(true),
                ),
        );
    }

    // The AI step's result text.
    if step.step_type.as_deref() == Some("ai") {
        if let Some(result) = step
            .result
            .as_ref()
            .and_then(|result| result.get("result"))
            .filter(|value| !value.is_null())
        {
            view = view.child(
                layout::full_column("workflow-step-ai-result")
                    .shrink()
                    .px(12.0)
                    .py(8.0)
                    .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
                    .child(
                        // React caps its scroll viewport, not the retained result.
                        layout::full_column("workflow-step-ai-result-scroll")
                            .min_h(0.0)
                            .max_h(240.0)
                            .scroll(ScrollSpec {
                                stick_bottom: false,
                            })
                            .child(
                                typography::caption(k, js_string(result))
                                    .key("workflow-step-ai-result-text")
                                    .w_full()
                                    .wrap_anywhere()
                                    .selectable(true),
                            ),
                    ),
            );
        }
    }

    // The body: the chart view or the lean table (or the no-result sentence).
    if chart_mode {
        if let Some(statement) = statement.as_ref() {
            if statement.rows.len() > SAMPLE_LIMIT {
                let warning = t("workflows.sampledWarning").replace("{limit}", "1000");
                view = view.child(
                    layout::full_row("workflow-step-sampled-warning")
                        .shrink()
                        .items_center()
                        .gap(4.0)
                        .px(12.0)
                        .py(4.0)
                        .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
                        .fill(k.c.layer_01)
                        .child(
                            icon(&ICON_ALERT_TRIANGLE, 12.0)
                                .key("workflow-step-sampled-warning-icon")
                                .color(k.c.warning.fg),
                        )
                        .child(
                            text(warning)
                                .key("workflow-step-sampled-warning-text")
                                .font(TextStyle {
                                    size: 11.0,
                                    line_height: 14.0,
                                    ..k.ty.text_xsmall
                                })
                                .color(k.c.warning.fg)
                                .wrap()
                                .min_w(0.0)
                                .shrink(),
                        ),
                );
            }
            view = view.child(super::super::result_chart::mount(
                state, step, statement, dark, layer,
            ));
        }
    } else if let Some(statement) = statement.as_ref().filter(|_| has_data) {
        if let Some(status) = result_csv::status(state, k) {
            view = view.child(status);
        }
        view = view.child(step_table(step, statement, k));
    } else if step.step_type.as_deref() == Some("query") && step_error.is_none() {
        view = view.child(
            layout::vertical_pane("workflow-step-no-result")
                .center()
                .child(
                    typography::faint_caption(k, t("workflows.noQueryResult").to_owned())
                        .key("workflow-step-no-result-text"),
                ),
        );
    }
    view
}

/// The step's status mark (the steps bar's own ladder, in the header's ink).

/// The table/chart view toggle (React's `ml-auto` segmented pair, rendered
/// only when the result is chartable).
fn view_toggle(state: &AppState, step: &StepExecutionResult, chart_mode: bool, k: &Kit) -> El {
    let owner = (
        state.workflow_active_panel.clone(),
        state.workflow_active_step,
    );
    let step_id = step.step_id.clone();
    row()
        .key("workflow-step-view-toggle")
        .grow(1.0)
        .justify_end()
        .items_center()
        .gap(2.0)
        .radius(k.radius.md)
        .fill(k.c.bg_base)
        .padding(2.0)
        .child(view_toggle_entry(
            "workflow-view-table",
            t("workflows.viewTable"),
            &ICON_TABLE_PROPERTIES,
            !chart_mode,
            false,
            step_id.clone(),
            owner.clone(),
            k,
        ))
        .child(view_toggle_entry(
            "workflow-view-chart",
            t("workflows.viewChart"),
            &ICON_BAR_CHART_3,
            chart_mode,
            true,
            step_id,
            owner,
            k,
        ))
}

/// One view-toggle entry (React's segmented pair; the active one
/// accent-tinted). `chart` is the entry's target view mode.
fn view_toggle_entry(
    key: &'static str,
    label: &str,
    glyph: &'static rune::Icon,
    active: bool,
    chart: bool,
    step_id: String,
    owner: (Option<String>, Option<usize>),
    k: &Kit,
) -> El {
    let keyboard_step = step_id.clone();
    let ink = if active {
        k.c.text_accent
    } else {
        k.c.text_faint
    };
    crate::ui::button::action(key, label.to_owned())
        .shrink()
        .items_center()
        .gap(4.0)
        .px(8.0)
        .py(2.0)
        .radius(crate::ui::BUTTON_RADIUS)
        .fill(if active {
            k.alpha(k.c.bg_accent, 0.2)
        } else {
            Color::TRANSPARENT
        })
        .hover(if active {
            k.alpha(k.c.bg_accent, 0.2)
        } else {
            k.c.hover
        })
        .child(icon(glyph, 12.0).color(ink))
        .child(text(label.to_owned()).font(k.ty.text_xsmall).color(ink))
        .on_press(move |state: &mut AppState| {
            state.set_workflow_step_chart(&step_id, chart);
        })
        .on_key(move |state: &mut AppState, event, tx| {
            if event.key != rune::Key::Enter
                || event.mods != rune::Mods::default()
                || !tx.by_keys()
                || tx.focused() != Some(key)
                || state.active != crate::Section::Workflows
                || owner.0.is_none()
                || state.workflow_active_panel != owner.0
                || state.workflow_active_step != owner.1
                || !state
                    .active_workflow_panel()
                    .and_then(WorkflowPanel::execution_result)
                    .zip(owner.1)
                    .and_then(|(result, index)| result.steps.get(index))
                    .is_some_and(|step| step.step_id == keyboard_step)
            {
                return false;
            }
            if !tx.key_repeat() && state.workflow_step_chart.contains(&keyboard_step) != chart {
                state.set_workflow_step_chart(&keyboard_step, chart);
            }
            true
        })
}

/// The `ChartView` mount — the T102 container wired to the page state: the
/// config slot (`workflow_chart_configs`, keyed by step id), the split /
/// expand / export-open flags, the toolbar's change seam, and the data-point
/// click that flips back to the table view (React's `setViewMode('table')`).
/// Read-only preview of the real result, with the original DataTable's
/// 40pt index lane/header and the workflow's 32pt body rows. The grid does
/// not expose the unported export, virtualisation, or column-menu controls.
fn step_table(step: &StepExecutionResult, statement: &StatementResult, k: &Kit) -> El {
    // The statement converter supplies "text" for chart compatibility when
    // the source carries no type. Do not present that fallback as a declared
    // driver type or guess a type from one sampled value.
    let metadata = step
        .result
        .as_ref()
        .map(|result| {
            let view = result
                .get("rows")
                .filter(|rows| rows.is_object())
                .unwrap_or(result);
            extract_step_column_names(view)
        })
        .unwrap_or_default();
    use crate::hooks::use_column_resize::{compute_initial_column_widths, ColumnWidthInput};

    // The original read-only DataTable estimates from metadata and at most
    // its first 20 rows. Size headers and values from the same estimate;
    // display the actual type badge separately (never a guessed type).
    let columns: Vec<_> = statement
        .columns
        .iter()
        .map(|column| ColumnWidthInput::new(&column.name, Some(&column.data_type)))
        .collect();
    let widths = compute_initial_column_widths(&columns, &statement.rows);
    let column_width = 40.0 + widths.iter().sum::<f32>();
    let viewport_width =
        rune::memo::layout_size("workflow-step-table").map_or(0.0, |[width, _]| width - 6.0);
    let grid_width = column_width.max(viewport_width);
    let cell = |index: usize, element: El| element.w(widths[index]).min_w(widths[index]).shrink();
    let index_cell = |label: String, key: String, height: f32| {
        row()
            .w(40.0)
            .min_w(40.0)
            .h(height)
            .shrink()
            .center()
            .border_sides([0.0, 1.0, 0.0, 0.0], k.c.border_base)
            .child(typography::caption(k, label).key(key))
    };
    let mut head = layout::full_row("workflow-step-table-head")
        .h(40.0)
        .shrink()
        .items_center()
        .sticky_top(0.0)
        .fill(k.c.layer_01)
        .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
        .child(index_cell(
            "#".to_owned(),
            "workflow-step-table-index-header".to_owned(),
            40.0,
        ));
    for (column_index, column) in statement.columns.iter().enumerate() {
        let mut caption = col()
            .key(format!("workflow-step-table-col-slot-{column_index}"))
            .h(40.0)
            .px(12.0)
            .justify_center()
            .border_sides([0.0, 1.0, 0.0, 0.0], k.c.border_base)
            .child(
                typography::strong_caption(k, column.name.clone())
                    .key(format!("workflow-step-table-col-{column_index}"))
                    .shrink()
                    .truncate(),
            );
        if let Some(kind) = metadata
            .get(column_index)
            .filter(|field| field.name == column.name)
            .and_then(|field| field.data_type.as_deref())
            .filter(|kind| !kind.trim().is_empty())
        {
            caption = caption.child(
                typography::faint_caption(k, kind.to_owned())
                    .key(format!("workflow-step-table-col-type-{column_index}"))
                    .truncate(),
            );
        }
        head = head.child(cell(column_index, caption));
    }
    let mut content = layout::full_column("workflow-step-table-content")
        .min_w(grid_width)
        .shrink()
        .child(head);
    for (row_index, cells) in statement.rows.iter().enumerate() {
        let mut row_el = layout::full_row(format!("workflow-step-table-row-{row_index}"))
            .h(32.0)
            .shrink()
            .items_center()
            .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
            .child(index_cell(
                (row_index + 1).to_string(),
                format!("workflow-step-table-row-index-{row_index}"),
                32.0,
            ));
        for column_index in 0..widths.len() {
            let display = cells
                .get(column_index)
                .and_then(Option::as_ref)
                .map(js_string)
                .unwrap_or_default();
            row_el = row_el.child(cell(
                column_index,
                row()
                    .h(32.0)
                    .px(12.0)
                    .center_y()
                    .border_sides([0.0, 1.0, 0.0, 0.0], k.c.border_base)
                    .child(
                        typography::compact(k, display)
                            .key(format!(
                                "workflow-step-table-cell-{row_index}-{column_index}"
                            ))
                            .min_w(0.0)
                            .shrink()
                            .truncate(),
                    ),
            ));
        }
        content = content.child(row_el);
    }
    layout::pane("workflow-step-table")
        .min_w(0.0)
        .pr(4.0)
        .outlined(k, k.radius.md)
        .clip_rounded(k.radius.md)
        .scroll_xy()
        .child(content)
}
