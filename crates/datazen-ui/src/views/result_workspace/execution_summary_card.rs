
use crate::ui::prelude::*;
use std::rc::Rc;

use crate::icons::{ICON_CHECK, ICON_CLOCK, ICON_COPY, ICON_TABLE};

const ROOT_KEY: &str = "execution-summary-card";
pub const TITLE_KEY: &str = "execution-summary-title";
pub const ROWS_KEY: &str = "execution-summary-rows";
pub const ELAPSED_KEY: &str = "execution-summary-elapsed";
pub const SQL_KEY: &str = "execution-summary-sql";
pub const COPY_KEY: &str = "execution-summary-copy";
pub const STATUS_KEY: &str = "execution-summary-status";

pub const COPIED_FEEDBACK_MS: u64 = 2000;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SummaryResultVm {
    pub sql: String,
    pub rows_affected: Option<u64>,
    pub execution_time_ms: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExecutionSummaryCardVm {
    pub result: SummaryResultVm,
    pub copied: bool,
}

impl ExecutionSummaryCardVm {
    pub fn rows_affected_text(&self) -> Option<String> {
        self.result
            .rows_affected
            .map(|count| t("query.rowsAffectedCount").replace("{count}", &count.to_string()))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SummaryAction {
    CopySql { sql: String },
}

type ActionFn<S> = Rc<dyn Fn(&mut S, SummaryAction) + 'static>;

pub fn build<S: 'static>(
    vm: &ExecutionSummaryCardVm,
    status_bar: Option<El>,
    on_action: Option<ActionFn<S>>,
    dark: bool,
) -> El {
    let k = kit(dark);
    let mut card = layout::flexible_stack("execution-summary-inner", 12.0)
        .center()
        .child(icon(&ICON_CHECK, 24.0).color(k.c.text_accent));
    card = card.child(typography::body(k, t("query.executionSuccess")).key(TITLE_KEY));

    let mut pills = layout::full_row("execution-summary-pills")
        .center()
        .gap(8.0);
    if let Some(rows) = vm.rows_affected_text() {
        pills = pills.child(
            row()
                .key(ROWS_KEY)
                .h(24.0)
                .gap(6.0)
                .px(10.0)
                .center_y()
                .framed(k, 12.0, k.c.surface_base)
                .child(icon(&ICON_TABLE, 14.0).color(k.c.text_accent))
                .child(typography::body(k, rows)),
        );
    }
    let elapsed = format!("{} ms", vm.result.execution_time_ms);
    pills = pills.child(
        row()
            .key(ELAPSED_KEY)
            .h(24.0)
            .gap(6.0)
            .px(10.0)
            .center_y()
            .framed(k, 12.0, k.c.surface_base)
            .child(icon(&ICON_CLOCK, 14.0).color(k.c.text_muted))
            .child(typography::secondary(k, elapsed)),
    );
    card = card.child(pills);

    if !vm.result.sql.is_empty() {
        let sql = vm.result.sql.clone();
        let mut copy = row()
            .key(COPY_KEY)
            .framed(k, crate::ui::BUTTON_RADIUS, k.c.surface_weak)
            .h(20.0)
            .gap(4.0)
            .px(6.0)
            .center_y()
            .focusable(true)
            .help("复制 SQL")
            .child(
                icon(if vm.copied { &ICON_CHECK } else { &ICON_COPY }, 12.0).color(if vm.copied {
                    k.c.text_accent
                } else {
                    k.c.text_muted
                }),
            )
            .child(
                text(if vm.copied { "已复制" } else { "复制" }.to_owned())
                    .font(k.ty.text_xsmall)
                    .color(if vm.copied {
                        k.c.text_accent
                    } else {
                        k.c.text_muted
                    }),
            );
        if let Some(on_action) = on_action.clone() {
            copy = copy.on_press(move |s: &mut S| {
                if !sql.is_empty() {
                    on_action(s, SummaryAction::CopySql { sql: sql.clone() });
                }
            });
        }
        card = card.child(
            layout::flexible_stack("execution-summary-sql-wrap", 0.0)
                .child(
                    typography::code(k, vm.result.sql.clone())
                        .key(SQL_KEY)
                        .max_h(112.0)
                        .clip_soft(0.0)
                        .wrap_anywhere(),
                )
                .child(copy),
        );
    }

    let mut root = layout::full_column(ROOT_KEY).h_full().gap(0.0).child(
        layout::full_row("execution-summary-body")
            .flex_height()
            .center()
            .child(card),
    );
    root.push_some(status_bar, |status| {
        layout::full_row(STATUS_KEY).child(status)
    });
    root
}
