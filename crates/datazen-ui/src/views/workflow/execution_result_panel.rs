
use crate::ui::prelude::*;
use std::rc::Rc;

use rune::{el, ScrollSpec, Transition};

use super::step_result_utils::{
    js_string, reported_step_type, step_rows, step_status_mark, StepExecutionResult, StepRows,
    WorkflowExecutionResult, WorkflowStepStatus,
};
use crate::icons::{
    ICON_BAR_CHART_3, ICON_CHEVRON_DOWN, ICON_CHEVRON_RIGHT, ICON_TABLE,
};

mod chart;
pub use chart::{StepUi, StepUiChange};

const PREVIEW_ROWS: usize = 20;

type StepUiWrite<S> = Rc<dyn Fn(&mut S, usize, StepUiChange) -> bool>;

pub struct StepUiSlots<S: 'static> {
    pub read: fn(&S, usize) -> Option<&StepUi>,
    pub change: StepUiWrite<S>,
}

pub struct WorkflowExecutionResultPanel<'a, S: 'static> {
    key: String,
    result: &'a WorkflowExecutionResult,
    slots: StepUiSlots<S>,
}

impl<'a, S: 'static> WorkflowExecutionResultPanel<'a, S> {
    pub fn new(result: &'a WorkflowExecutionResult, slots: StepUiSlots<S>) -> Self {
        Self {
            key: "workflow-execution-result".to_owned(),
            result,
            slots,
        }
    }

    pub fn build(self, s: &S, dark: bool, layer: &mut Vec<El>) -> El {
        let k = kit(dark);
        let ctx = RenderCtx {
            k,
            dark,
            prefix: &self.key,
            f10: TextStyle {
                size: 10.0,
                line_height: 13.0,
                ..k.ty.text_xsmall
            },
            f11: TextStyle {
                size: 11.0,
                line_height: 14.0,
                ..k.ty.text_xsmall
            },
            mono11: TextStyle {
                size: 11.0,
                line_height: 14.0,
                ..k.ty.mono
            },
        };
        let result = self.result;
        let last = result.steps.len().saturating_sub(1);
        let mut panel = layout::full_column(self.key.clone())
            .shrink()
            .framed(k, k.radius.md, k.c.bg_base)
            .instant_changes()
            .clip_soft(0.0)
            .child(head(result, &ctx));
        for (index, step) in result.steps.iter().enumerate() {
            panel = panel.child(step_row(step, index, index == last, s, &self.slots, &ctx, layer));
        }
        panel.push_some(result.error.as_ref(), |error| workflow_error(error, &ctx));
        if !result.final_output.is_empty() {
            panel = panel.child(final_output(&result.final_output, &ctx));
        }
        panel
    }
}

struct RenderCtx<'a> {
    k: &'a Kit,
    dark: bool,
    prefix: &'a str,
    f10: TextStyle,
    f11: TextStyle,
    mono11: TextStyle,
}

impl RenderCtx<'_> {
    fn base(&self, suffix: &str) -> String {
        format!("{}{suffix}", self.prefix)
    }
    fn step(&self, index: usize, suffix: &str) -> String {
        format!("{}-step-{index}{suffix}", self.prefix)
    }
}

fn head(result: &WorkflowExecutionResult, ctx: &RenderCtx) -> El {
    let k = ctx.k;
    let (mark, label, ink, tint) = if result.success {
        (
            "✓",
            t("workflows.result"),
            k.c.success.fg,
            k.alpha(k.c.success.fg, 0.05),
        )
    } else {
        (
            "✗",
            t("common.executionFailed"),
            k.c.danger.fg,
            k.alpha(k.c.danger.fg, 0.05),
        )
    };
    layout::full_row(ctx.base("-head"))
        .shrink()
        .px(12.0)
        .py(8.0)
        .items_center()
        .justify_between()
        .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
        .fill(tint)
        .child(
            text(format!("{mark} {label}"))
                .key(ctx.base("-status"))
                .font(k.ty.text_xsmall_medium)
                .color(ink)
                .shrink(),
        )
        .child(
            typography::faint_caption(k, format!("{}ms", result.total_time_ms))
                .key(ctx.base("-total-time"))
                .shrink(),
        )
}

fn workflow_error(error: &str, ctx: &RenderCtx) -> El {
    let k = ctx.k;
    layout::full_row(ctx.base("-error"))
        .shrink()
        .px(12.0)
        .py(8.0)
        .border_sides([1.0, 0.0, 0.0, 0.0], k.c.border_base)
        .fill(k.alpha(k.c.danger.fg, 0.05))
        .child(
            typography::error_caption(k, error.to_owned())
                .key(ctx.base("-error-text"))
                .fit_width()
                .wrap_anywhere()
                .selectable(true),
        )
}

fn final_output(value: &str, ctx: &RenderCtx) -> El {
    let k = ctx.k;
    layout::full_column(ctx.base("-final-output"))
        .shrink()
        .px(12.0)
        .py(8.0)
        .gap(4.0)
        .border_sides([1.0, 0.0, 0.0, 0.0], k.c.border_base)
        .child(
            text(t("workflows.finalOutput").to_owned())
                .key(ctx.base("-final-output-label"))
                .font(ctx.f10)
                .color(k.c.text_faint),
        )
        .child(
            typography::caption(k, value.to_owned())
                .key(ctx.base("-final-output-text"))
                .fit_width()
                .max_h(160.0)
                .wrap_anywhere()
                .selectable(true),
        )
}

fn step_row<S: 'static>(
    step: &StepExecutionResult,
    index: usize,
    last: bool,
    s: &S,
    slots: &StepUiSlots<S>,
    ctx: &RenderCtx,
    layer: &mut Vec<El>,
) -> El {
    let k = ctx.k;
    let step_ui = (slots.read)(s, index);
    let expanded = step_ui.is_some_and(|ui| ui.expanded);
    let (glyph, glyph_key) = if expanded {
        (&ICON_CHEVRON_DOWN, ctx.step(index, "-glyph-down"))
    } else {
        (&ICON_CHEVRON_RIGHT, ctx.step(index, "-glyph-right"))
    };
    let status_suffix = match step.status {
        WorkflowStepStatus::Skipped => "-status-skip",
        WorkflowStepStatus::TimedOut => "-status-clock",
        _ => "-status",
    };
    let status = step_status_mark(step.status, ctx.step(index, status_suffix), k);

    let mut row_el = layout::full_row(ctx.step(index, "-row"))
        .shrink()
        .px(12.0)
        .py(6.0)
        .items_center()
        .gap(8.0)
        .hover(k.alpha(k.c.layer_02, 0.5))
        .transition(Transition::none())
        .focusable(true)
        .expanded(expanded)
        .child(
            el().key(ctx.step(index, "-chevron"))
                .size(12.0, 12.0)
                .shrink()
                .child(icon(glyph, 12.0).key(glyph_key).color(k.c.text_faint)),
        )
        .child(status)
        .child(
            typography::strong_caption(k, step.step_id.clone())
                .key(ctx.step(index, "-id"))
                .shrink()
                .min_w(0.0)
                .truncate(),
        );
    row_el.push_some(reported_step_type(step), |step_type| {
        typography::faint_caption(k, format!("[{step_type}]"))
            .key(ctx.step(index, "-type"))
            .shrink()
    });
    row_el.push_some(step.connection_name.as_ref(), |connection| {
        text(connection.clone())
            .key(ctx.step(index, "-connection"))
            .font(ctx.f10)
            .color(k.c.text_accent)
            .shrink()
    });
    let change = Rc::clone(&slots.change);
    row_el = row_el
        .child(el().key(ctx.step(index, "-spacer")).grow(1.0))
        .child(
            typography::faint_caption(k, format!("{}ms", step.execution_time_ms))
                .key(ctx.step(index, "-time"))
                .shrink(),
        )
        .on_press(move |s: &mut S| {
            change(s, index, StepUiChange::ToggleStep);
        });

    let mut wrapper = layout::full_column(ctx.step(index, ""))
        .shrink()
        .border_sides(
            if last {
                [0.0, 0.0, 0.0, 0.0]
            } else {
                [0.0, 0.0, 1.0, 0.0]
            },
            k.c.border_base,
        )
        .child(row_el);
    wrapper.push_some(step_ui.filter(|ui| ui.expanded), |ui| {
        step_body(step, index, ui, slots, ctx, layer)
    });
    wrapper
}

fn step_body<S: 'static>(
    step: &StepExecutionResult,
    index: usize,
    ui: &StepUi,
    slots: &StepUiSlots<S>,
    ctx: &RenderCtx,
    layer: &mut Vec<El>,
) -> El {
    let k = ctx.k;
    let mut body = layout::full_column(ctx.step(index, "-body"))
        .shrink()
        .px(12.0)
        .pb(8.0)
        .gap(4.0)
        .transition(Transition::none());

    if let Some(sql) = &step.sql_executed {
        body = body.child(
            layout::full_column(ctx.step(index, "-sql"))
                .shrink()
                .gap(4.0)
                .child(
                    text("SQL".to_owned())
                        .key(ctx.step(index, "-sql-label"))
                        .font(ctx.f10)
                        .color(k.c.text_faint),
                )
                .child(
                    text(sql.clone())
                        .key(ctx.step(index, "-sql-text"))
                        .font(ctx.mono11)
                        .color(k.c.text_muted)
                        .fit_width()
                        .max_h(96.0)
                        .wrap_anywhere()
                        .radius(k.radius.sm)
                        .fill(k.alpha(k.c.layer_01, 0.5))
                        .padding(6.0)
                        .selectable(true),
                ),
        );
    }

    body.push_some(step.error.as_ref(), |error| {
        text(error.clone())
            .key(ctx.step(index, "-error"))
            .font(ctx.f11)
            .color(k.c.danger.fg)
            .fit_width()
            .wrap_anywhere()
            .selectable(true)
    });

    if let Some(preview) = step_rows(step).filter(|preview| !preview.is_empty()) {
        body = body.child(data_section(index, &preview, ui, slots, ctx, layer));
    }

    if step.step_type == "ai" {
        if let Some(ai) = step
            .result
            .as_ref()
            .and_then(|result| result.get("result"))
            .filter(|value| !value.is_null())
        {
            body = body.child(
                text(js_string(ai))
                    .key(ctx.step(index, "-ai-result"))
                    .font(ctx.f11)
                    .color(k.c.text_muted)
                    .fit_width()
                    .max_h(160.0)
                    .wrap_anywhere()
                    .selectable(true),
            );
        }
    }

    body
}

fn data_section<S: 'static>(
    index: usize,
    preview: &StepRows<'_>,
    ui: &StepUi,
    slots: &StepUiSlots<S>,
    ctx: &RenderCtx,
    layer: &mut Vec<El>,
) -> El {
    let k = ctx.k;
    let chartable = preview.is_chartable();
    let chart_mode = chartable && ui.chart_mode;

    let mut head = layout::full_row(ctx.step(index, "-data"))
        .shrink()
        .items_center()
        .gap(8.0)
        .transition(Transition::none())
        .child(
            text(format!("{} row(s)", preview.rows_count()))
                .key(ctx.step(index, "-rows-count"))
                .font(ctx.f10)
                .color(k.c.text_faint)
                .shrink(),
        );
    if chartable {
        head = head
            .child(el().key(ctx.step(index, "-data-spacer")).grow(1.0))
            .child(view_toggle(index, !chart_mode, slots, ctx));
    }
    let view = if chart_mode {
        chart::frame(index, preview, ui, slots, ctx, layer)
    } else {
        table_preview(index, preview, ctx)
    };
    layout::full_column(ctx.step(index, "-data-body"))
        .shrink()
        .gap(4.0)
        .transition(Transition::none())
        .child(head)
        .child(view)
}

fn view_toggle<S: 'static>(
    index: usize,
    table_active: bool,
    slots: &StepUiSlots<S>,
    ctx: &RenderCtx,
) -> El {
    let k = ctx.k;
    let entry =
        |key: String, label: &str, glyph: &'static rune::Icon, active: bool, chart: bool| -> El {
            let ink = if active {
                k.c.text_accent
            } else {
                k.c.text_faint
            };
            let mut entry = row()
                .key(key.clone())
                .shrink()
                .px(6.0)
                .py(2.0)
                .gap(2.0)
                .center_y()
                .radius(k.radius.sm)
                .transition(Transition::none())
                .focusable(true)
                .child(icon(glyph, 10.0).key(format!("{key}-icon")).color(ink))
                .child(styled_text(label.to_owned(), ctx.f10, ink).key(format!("{key}-label")));
            if active {
                entry = entry.fill(k.alpha(k.c.bg_accent, 0.2));
            } else {
                entry = entry.hover(k.c.hover);
            }
            let change = Rc::clone(&slots.change);
            entry.on_press(move |s: &mut S| {
                change(s, index, StepUiChange::ShowChart(chart));
            })
        };
    row()
        .key(ctx.step(index, "-view-toggle"))
        .shrink()
        .transition(Transition::none())
        .radius(k.radius.md)
        .fill(k.c.bg_base)
        .padding(2.0)
        .gap(2.0)
        .child(entry(
            ctx.step(index, "-view-table"),
            t("workflows.viewTable"),
            &ICON_TABLE,
            table_active,
            false,
        ))
        .child(entry(
            ctx.step(index, "-view-chart"),
            t("workflows.viewChart"),
            &ICON_BAR_CHART_3,
            !table_active,
            true,
        ))
}

fn table_preview(index: usize, preview: &StepRows<'_>, ctx: &RenderCtx) -> El {
    let k = ctx.k;
    let cell_width = |e: El| e.w(0.0).grow(1.0).shrink().min_w(0.0);

    let mut head = layout::full_row(ctx.step(index, "-table-head"))
        .shrink()
        .fill(k.c.layer_01)
        .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base);
    for (j, column) in preview.columns.iter().enumerate() {
        let title = typography::strong_caption(k, column.name)
            .key(ctx.step(index, &format!("-table-col-{j}-title")))
            .shrink()
            .min_w(0.0)
            .truncate();
        head = head.child(cell_width(
            row()
                .key(ctx.step(index, &format!("-table-col-{j}")))
                .role("columnheader")
                .label(column.name)
                .shrink()
                .px(8.0)
                .py(4.0)
                .child(title),
        ));
    }

    let mut table = layout::full_column(ctx.step(index, "-table"))
        .shrink()
        .mt(2.0)
        .outlined(k, k.radius.sm)
        .max_h(160.0)
        .transition(Transition::none())
        .scroll(ScrollSpec::default())
        .child(head);

    let body_rows = preview.len().min(PREVIEW_ROWS);
    for r in 0..body_rows {
        let last_body_row = r + 1 == body_rows;
        let mut row_el = layout::full_row(ctx.step(index, &format!("-table-row-{r}")))
            .shrink()
            .hover(k.alpha(k.c.layer_02, 0.3))
            .border_sides(
                if last_body_row {
                    [0.0, 0.0, 0.0, 0.0]
                } else {
                    [0.0, 0.0, 1.0, 0.0]
                },
                k.c.border_base,
            );
        for (j, cell) in preview.row(r).enumerate() {
            let value = match cell {
                None => k.faint_text("null".to_owned(), ctx.f11.italic()),
                Some(value) => k.muted_text(js_string(value), ctx.f11),
            };
            row_el = row_el.child(cell_width(
                row()
                    .shrink()
                    .min_w(0.0)
                    .px(8.0)
                    .py(2.0)
                    .child(
                        value
                            .key(ctx.step(index, &format!("-table-cell-{r}-{j}")))
                            .truncate()
                            .shrink()
                            .min_w(0.0),
                    ),
            ));
        }
        table = table.child(row_el);
    }

    if preview.len() > PREVIEW_ROWS {
        table = table.child(
            layout::full_row(ctx.step(index, "-table-more"))
                .shrink()
                .py(2.0)
                .child(
                    text(format!("... {} more", preview.len() - PREVIEW_ROWS))
                        .key(ctx.step(index, "-table-more-text"))
                        .font(ctx.f11)
                        .color(k.c.text_faint)
                        .w_full()
                        .align(rune::Align::Center),
                ),
        );
    }
    table
}
