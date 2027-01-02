
use crate::ui::prelude::*;
use rune::{Align, Color};

use super::execution_result_panel::{StepUiSlots, WorkflowExecutionResultPanel};
use super::step_result_utils::WorkflowExecutionResult;
use crate::icons::{ICON_CLOCK, ICON_X};
use crate::support::formatters::parse_zoned_instant;

pub use datazen_ui_api::WorkflowRunListItem as HistoryListItem;

pub fn locale_string(created_at: &str) -> String {
    match parse_zoned_instant(created_at) {
        Some(millis) => match chrono::DateTime::from_timestamp_millis(millis) {
            Some(instant) => instant
                .with_timezone(&chrono::Local)
                .format("%Y-%m-%d %H:%M:%S")
                .to_string(),
            None => created_at.to_owned(),
        },
        None => created_at.to_owned(),
    }
}

pub fn locale_string_with_offset(created_at: &str, offset_seconds: i32) -> String {
    match (
        parse_zoned_instant(created_at).and_then(chrono::DateTime::from_timestamp_millis),
        chrono::FixedOffset::east_opt(offset_seconds),
    ) {
        (Some(instant), Some(zone)) => instant
            .with_timezone(&zone)
            .format("%Y-%m-%d %H:%M:%S")
            .to_string(),
        _ => created_at.to_owned(),
    }
}

pub struct HistoryListSlots<S: 'static> {
    pub view: fn(&mut S, String, String),
    pub clear: fn(&mut S),
}

pub struct HistoryTabSlots<S: 'static> {
    pub view: fn(&mut S, String),
    pub clear: fn(&mut S),
    pub close_detail: fn(&mut S),
}

pub struct WorkflowHistoryList<'a, S: 'static> {
    items: &'a [HistoryListItem],
    slots: HistoryListSlots<S>,
    show_clear: bool,
}

impl<'a, S: 'static> WorkflowHistoryList<'a, S> {
    pub fn new(items: &'a [HistoryListItem], slots: HistoryListSlots<S>) -> Self {
        Self { items, slots, show_clear: true }
    }

    pub fn show_clear(mut self, show: bool) -> Self {
        self.show_clear = show;
        self
    }

    pub fn build(self, dark: bool) -> El {
        let ctx = RenderCtx::new(kit(dark));
        let mut list = layout::full_column("workflow-history-list")
            .shrink()
            .padding(6.0);
        list.push_if(self.show_clear && !self.items.is_empty(), || clear_bar(self.slots.clear, &ctx));
        for item in self.items {
            list = list.child(list_item(item, &self.slots, &ctx));
        }
        if self.items.is_empty() {
            list = list.child(empty_sentence(&ctx, "workflow-history-list", 24.0));
        }
        list
    }
}

pub struct WorkflowHistoryTab<'a, S: 'static> {
    items: &'a [HistoryListItem],
    detail: Option<(&'a WorkflowExecutionResult, StepUiSlots<S>)>,
    slots: HistoryTabSlots<S>,
    show_clear: bool,
}

impl<'a, S: 'static> WorkflowHistoryTab<'a, S> {
    pub fn new(
        items: &'a [HistoryListItem],
        detail: Option<(&'a WorkflowExecutionResult, StepUiSlots<S>)>,
        slots: HistoryTabSlots<S>,
    ) -> Self {
        Self {
            items,
            detail,
            slots,
            show_clear: true,
        }
    }

    crate::ui::setters! {
        pub(crate) show_clear: bool;
    }

    pub fn build(self, s: &S, dark: bool, layer: &mut Vec<El>) -> El {
        let ctx = RenderCtx::new(kit(dark));
        if let Some((report, slots)) = self.detail {
            return layout::full_column("workflow-history-tab")
                .shrink()
                .child(back_link(&self.slots, &ctx))
                .child(
                    WorkflowExecutionResultPanel::<S>::new(report, slots).build(s, dark, layer),
                );
        }
        let mut tab = layout::full_column("workflow-history-tab")
            .shrink()
            .gap(8.0);
        tab.push_if(self.show_clear && !self.items.is_empty(), || {
            clear_link(
                "workflow-history-tab-clear",
                ctx.k.c.danger.fg,
                ctx.f11,
                self.slots.clear,
                &ctx,
            )
        });
        if self.items.is_empty() {
            tab = tab.child(empty_sentence(&ctx, "workflow-history-tab", 16.0));
        } else {
            for item in self.items {
                tab = tab.child(tab_item(item, &self.slots, &ctx));
            }
        }
        tab
    }
}

struct RenderCtx {
    k: &'static Kit,
    f10: TextStyle,
    f11: TextStyle,
    f11_medium: TextStyle,
}

impl RenderCtx {
    fn new(k: &'static Kit) -> Self {
        Self {
            k,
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
            f11_medium: TextStyle {
                size: 11.0,
                line_height: 14.0,
                ..k.ty.text_xsmall_medium
            },
        }
    }
}

fn clear_link<S: 'static>(
    key: &str,
    ink: Color,
    font: TextStyle,
    clear: fn(&mut S),
    ctx: &RenderCtx,
) -> El {
    let label = t("workflows.history.clear");
    let button = crate::ui::button::action(key.to_owned(), label.to_owned())
        .radius(crate::ui::BUTTON_RADIUS)
        .hover(ctx.k.c.hover)
        .on_press(move |s: &mut S| clear(s))
        .child(styled_text(label.to_owned(), font, ink).key(format!("{key}-text")));
    crate::ui::dialog::focused_enter(button, key.to_owned(), move |state: &mut S, _| clear(state))
}

fn clear_bar<S: 'static>(clear: fn(&mut S), ctx: &RenderCtx) -> El {
    layout::full_row("workflow-history-list-clear-bar")
        .shrink()
        .justify_end()
        .mb(4.0)
        .child(clear_link(
            "workflow-history-list-clear",
            ctx.k.c.text_faint,
            ctx.f10,
            clear,
            ctx,
        ))
}

fn list_item<S: 'static>(
    item: &HistoryListItem,
    slots: &HistoryListSlots<S>,
    ctx: &RenderCtx,
) -> El {
    let k = ctx.k;
    let view = slots.view;
    let (id, name) = (item.id.clone(), item.workflow_name.clone());
    layout::full_row(format!("workflow-history-list-item-{}", item.id))
        .shrink()
        .items_center()
        .gap(8.0)
        .radius(k.radius.md)
        .px(12.0)
        .py(8.0)
        .hover(k.alpha(k.c.layer_02, 0.5))
        .focusable(true)
        .role("button")
        .label(item.workflow_name.clone())
        .on_press(move |s: &mut S| view(s, id.clone(), name.clone()))
        .child(
            icon(&ICON_CLOCK, 14.0)
                .key(format!("workflow-history-list-item-{}-clock", item.id))
                .color(k.c.text_faint)
                .shrink(),
        )
        .child(
            layout::split_column(format!("workflow-history-list-item-{}-body", item.id))
                .shrink()
                .child(
                    typography::strong_caption(k, item.workflow_name.clone())
                        .key(format!("workflow-history-list-item-{}-name", item.id))
                        .fit_width()
                        .shrink()
                        .truncate(),
                )
                .child(
                    k.faint_text(locale_string(&item.created_at), ctx.f10)
                        .key(format!("workflow-history-list-item-{}-created", item.id))
                        .shrink(),
                ),
        )
        .child(status_mark(item, "workflow-history-list", ctx.f10, ctx))
}

fn tab_item<S: 'static>(item: &HistoryListItem, slots: &HistoryTabSlots<S>, ctx: &RenderCtx) -> El {
    let k = ctx.k;
    let view = slots.view;
    let id = item.id.clone();
    layout::full_row(format!("workflow-history-tab-item-{}", item.id))
        .shrink()
        .items_center()
        .justify_between()
        .px(12.0)
        .py(8.0)
        .radius(k.radius.md)
        .hover(k.c.layer_02)
        .focusable(true)
        .role("button")
        .label(item.workflow_name.clone())
        .on_press(move |s: &mut S| view(s, id.clone()))
        .child(
            layout::split_column(format!("workflow-history-tab-item-{}-body", item.id))
                .shrink()
                .child(
                    typography::strong_caption(k, item.workflow_name.clone())
                        .key(format!("workflow-history-tab-item-{}-name", item.id))
                        .fit_width()
                        .shrink()
                        .truncate(),
                )
                .child(
                    layout::control_group(
                        format!("workflow-history-tab-item-{}-meta", item.id),
                        8.0,
                    )
                    .mt(2.0)
                    .child(
                        icon(&ICON_CLOCK, 12.0)
                            .key(format!("workflow-history-tab-item-{}-clock", item.id))
                            .color(k.c.text_faint)
                            .shrink(),
                    )
                    .child(
                        k.faint_text(locale_string(&item.created_at), ctx.f10)
                            .key(format!("workflow-history-tab-item-{}-created", item.id))
                            .shrink(),
                    )
                    .child(
                        k.faint_text(format!("{}ms", item.total_time_ms), ctx.f10)
                            .key(format!("workflow-history-tab-item-{}-time", item.id))
                            .shrink(),
                    ),
                ),
        )
        .child(
            status_mark(item, "workflow-history-tab", ctx.f11_medium, ctx).ml(8.0),
        )
}

fn status_mark(item: &HistoryListItem, prefix: &str, font: TextStyle, ctx: &RenderCtx) -> El {
    let k = ctx.k;
    let (mark, ink) = if item.success {
        ("✓", k.c.success.fg)
    } else {
        ("✗", k.c.danger.fg)
    };
    styled_text(mark.to_owned(), font, ink)
        .key(format!("{prefix}-item-{}-status", item.id))
        .shrink()
}

fn back_link<S: 'static>(slots: &HistoryTabSlots<S>, ctx: &RenderCtx) -> El {
    let k = ctx.k;
    let label = t("workflows.history.back");
    let close = slots.close_detail;
    crate::ui::button::action("workflow-history-tab-back", label.to_owned())
        .mb(8.0)
        .gap(4.0)
        .items_center()
        .radius(crate::ui::BUTTON_RADIUS)
        .hover(k.c.hover)
        .on_press(move |s: &mut S| close(s))
        .child(
            icon(&ICON_X, 12.0)
                .key("workflow-history-tab-back-icon")
                .color(k.c.text_accent),
        )
        .child(
            typography::accent_caption(k, label.to_owned()).key("workflow-history-tab-back-text"),
        )
}

fn empty_sentence(ctx: &RenderCtx, prefix: &str, py: f32) -> El {
    layout::full_column(format!("{prefix}-empty"))
        .shrink()
        .py(py)
        .child(
            styled_text(
                t("workflows.history.empty").to_owned(),
                ctx.k.ty.text_xsmall,
                ctx.k.c.text_faint,
            )
            .key(format!("{prefix}-empty-text"))
            .w_full()
            .align(Align::Center),
        )
}
