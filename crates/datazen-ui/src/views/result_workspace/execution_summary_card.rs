//! Port of `windows/connection/result-workspace/ExecutionSummaryCard.tsx`.
//!
//! React shows one success card: a check badge, `query.executionSuccess`, a
//! rows-affected pill (`query.rowsAffectedCount` with `{count}`), an elapsed
//! pill (`{ms} ms`), the executed SQL and a copy button whose label flips to
//! the literal `已复制` for 2s. The Rune port keeps the same keys and copy
//! contract: [`SummaryAction::CopySql`] carries the SQL to the injected host,
//! which owns the clipboard write and the timed feedback (`vm.copied`).
//! No clipboard call, timer or promise lives in the view.
//!
//! The lucide `CheckCircle2` / `Rows` glyphs are not in the registry; the
//! registered `ICON_CHECK` and `ICON_TABLE` stand in for them.
//!
//! ## Consumer / removal stage
//!
//! The native workspace mounts this card for authoritative command totals.
//! When the owner supplies SQL and handles copy, it also clears `copied`
//! after 2000ms. The compact native totals don't mount that optional block.

use crate::ui::layout;
use crate::ui::typography;
use std::rc::Rc;

use rune::{icon, row, text, El};

use crate::i18n::t;
use crate::icons::{ICON_CHECK, ICON_CLOCK, ICON_COPY, ICON_TABLE};
use crate::ui::kit::{kit, KitBorder};

const ROOT_KEY: &str = "execution-summary-card";
pub const TITLE_KEY: &str = "execution-summary-title";
pub const ROWS_KEY: &str = "execution-summary-rows";
pub const ELAPSED_KEY: &str = "execution-summary-elapsed";
pub const SQL_KEY: &str = "execution-summary-sql";
pub const COPY_KEY: &str = "execution-summary-copy";
pub const STATUS_KEY: &str = "execution-summary-status";

/// How long React keeps the `已复制` feedback before reverting to `复制`.
pub const COPIED_FEEDBACK_MS: u64 = 2000;

/// React `StatementResult`, reduced to the four fields the card reads.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SummaryResultVm {
    pub sql: String,
    pub rows_affected: Option<u64>,
    pub execution_time_ms: u64,
}

/// Host-owned copy feedback state.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExecutionSummaryCardVm {
    pub result: SummaryResultVm,
    /// React `useCopyFeedback`'s `copied` flag (host clears after 2s).
    pub copied: bool,
}

impl ExecutionSummaryCardVm {
    /// React's `rowsAffectedText`: null when the count is absent, else
    /// `t('query.rowsAffectedCount', { count })`.
    // pure helper; pinned by the card tests.
    pub fn rows_affected_text(&self) -> Option<String> {
        self.result
            .rows_affected
            .map(|count| t("query.rowsAffectedCount").replace("{count}", &count.to_string()))
    }
}

/// The single host intent the card emits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SummaryAction {
    CopySql { sql: String },
}

type ActionFn<S> = Rc<dyn Fn(&mut S, SummaryAction) + 'static>;

/// Build the card. `status_bar` is React's optional `statusBar` node slot.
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
            .grow(1.0)
            .min_h(0.0)
            .center()
            .child(card),
    );
    if let Some(status) = status_bar {
        root = root.child(layout::full_row(STATUS_KEY).child(status));
    }
    root
}
