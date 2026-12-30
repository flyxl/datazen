//! Port of `windows/connection/PendingPlanDialog.tsx`.
//!
//! React previews the plan a commit would execute: it joins the table name with
//! the three interpolated count phrases into the dialog description, then
//! lists the fingerprint and the SQL statements in execution order (inserts,
//! updates, deletes) with their parameter summaries and warnings. The SQL is a
//! preview only — the host rebuilds the bound statement before running it.
//! This port keeps that shape and routes the sole `onClose` action through an
//! injected host port; no fake IPC, timer or thread.
//!
//! ## Keys
//!
//! The React `testId` `pending-plan-dialog` is the dialog panel key. Body parts
//! carry Rune observation keys (`pending-plan-fingerprint`, `-statement-{i}`,
//! `-warning-{i}`, ...) named after their React elements; the dialog base adds
//! its own `-header` / `-body` / `-footer` keys.

use crate::ui::button::{self, KeyedButton};
use crate::ui::layout;
use crate::ui::typography::KitText;
use std::rc::Rc;

use rune::{El, TextStyle, Tx};
use rune_kit::ButtonVariant;

use crate::i18n::t;
use crate::ui::dialog::{on_activate, Dialog};
use crate::ui::kit::{kit, KitBorder};

pub const DIALOG_KEY: &str = "pending-plan-dialog";
pub const CLOSE_KEY: &str = "pending-plan-close";

pub use crate::state_def::result_edits::{ChangeWarning, PlannedStatement, RowChangePlanVm};

impl RowChangePlanVm {
    /// React's `inserts ?? []` is always a list on the wire; the mirror is too.
    pub fn statements(&self) -> Vec<&PlannedStatement> {
        self.inserts
            .iter()
            .chain(self.updates.iter())
            .chain(self.deletes.iter())
            .collect()
    }

    /// React's `description`: table then the three interpolated count phrases,
    /// joined with ` · `. The insert phrase is omitted for an empty list, and
    /// no raw count is prefixed — the wording already carries it.
    pub fn description(&self) -> String {
        let mut parts = vec![self.table.clone()];
        if !self.inserts.is_empty() {
            parts.push(
                t("tableData.pendingInserts").replace("{count}", &self.inserts.len().to_string()),
            );
        }
        parts.push(
            t("tableData.pendingUpdates").replace("{count}", &self.updates.len().to_string()),
        );
        parts.push(
            t("tableData.pendingDeletes").replace("{count}", &self.deletes.len().to_string()),
        );
        parts.join(" · ")
    }
}

/// The sole React callback (`onClose`), forwarded to the host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PendingPlanAction {
    Close,
}

pub type PendingPlanActionFn<S> = Rc<dyn Fn(&mut S, PendingPlanAction) + 'static>;

/// Render the preview dialog into `layer` when a plan is open.
pub fn build<S: 'static>(
    plan: Option<&RowChangePlanVm>,
    open: bool,
    on_action: &Option<PendingPlanActionFn<S>>,
    dark: bool,
    layer: &mut Vec<El>,
) {
    let Some(plan) = plan.filter(|_| open) else {
        return;
    };
    let on_action = on_action.clone();
    mount(plan, 0, dark, layer, move |state, _| {
        if let Some(callback) = &on_action {
            callback(state, PendingPlanAction::Close);
        }
    });
}

pub(crate) fn mount<S: 'static>(
    plan: &RowChangePlanVm,
    epoch: u64,
    dark: bool,
    layer: &mut Vec<El>,
    close: impl Fn(&mut S, &mut Tx) + Clone + 'static,
) {
    let mut dialog_kit = kit(dark).clone();
    dialog_kit.c.bg_base = dialog_kit.c.layer_02;
    let k = &dialog_kit;
    let text_xs = crate::ui::typography::SMALL;
    let label_xs = crate::ui::typography::SMALL_MEDIUM;
    let mono_xs = TextStyle {
        size: 12.0,
        ..k.ty.mono
    }
    .lh(16.0);

    // ── Body: fingerprint, statement list and warnings ───────────────
    let fingerprint = layout::stack("pending-plan-fingerprint-block", 4.0)
        .child(
            k.base_text(t("tableData.previewFingerprint"), label_xs)
                .key("pending-plan-fingerprint-label"),
        )
        .child(
            k.muted_text(plan.fingerprint.clone(), mono_xs)
                .key("pending-plan-fingerprint")
                .w_full()
                .px(8.0)
                .py(4.0)
                .radius(4.0)
                .fill(k.c.page)
                .wrap_anywhere(),
        );

    let statements = plan.statements();
    let mut sql_list = layout::stack("pending-plan-sql-list", 8.0);
    if statements.is_empty() {
        sql_list = sql_list.child(
            k.muted_text(t("tableData.noPendingChanges"), text_xs)
                .key("pending-plan-no-changes"),
        );
    }
    for (at, statement) in statements.iter().enumerate() {
        let mut card = layout::flexible_column(format!("pending-plan-statement-{at}"))
            .padding(8.0)
            .framed(k, 4.0, k.c.page)
            .gap(4.0)
            .child(
                k.muted_text(statement.sql_template.clone(), mono_xs)
                    .key(format!("pending-plan-statement-sql-{at}"))
                    .wrap_anywhere()
                    .min_w(0.0),
            );
        if !statement.parameter_summary.is_empty() {
            card = card.child(
                k.muted_text(
                    format!(
                        "{}: {}",
                        t("tableData.previewParameters"),
                        statement.parameter_summary.join(", ")
                    ),
                    text_xs,
                )
                .key(format!("pending-plan-statement-params-{at}"))
                .wrap_anywhere()
                .min_w(0.0),
            );
        }
        sql_list = sql_list.child(card);
    }
    let sql_block = layout::stack("pending-plan-sql-block", 4.0)
        .child(
            k.base_text(t("tableData.previewSql"), label_xs)
                .key("pending-plan-sql-label"),
        )
        .child(sql_list);

    let mut body = layout::stack("pending-plan-body-content", 12.0)
        .child(fingerprint)
        .child(sql_block);
    if !plan.warnings.is_empty() {
        let mut warnings = layout::stack("pending-plan-warnings", 4.0)
            .padding(8.0)
            .radius(6.0)
            .fill(k.alpha(k.c.warning.fg, 0.10))
            .border(1.0, k.alpha(k.c.warning.fg, 0.30))
            .child(
                k.warning_text(t("tableData.previewWarnings"), label_xs)
                    .key("pending-plan-warnings-label"),
            );
        for (at, warning) in plan.warnings.iter().enumerate() {
            warnings = warnings.child(
                k.warning_text(warning.message.clone(), label_xs)
                    .key(format!("pending-plan-warning-{at}"))
                    .wrap_anywhere()
                    .min_w(0.0),
            );
        }
        body = body.child(warnings);
    }

    let footer_close = on_activate(
        button::small(t("common.close"), ButtonVariant::Outline)
            .build_keyed(k, CLOSE_KEY)
            .h(28.0),
        CLOSE_KEY.into(),
        close.clone(),
    );
    let body_height = rune::memo::layout_with("datazen-root", |rect| {
        (rect[3] * 0.7).min(rect[3] - 190.0).max(96.0)
    })
    .unwrap_or(420.0);
    Dialog::new(DIALOG_KEY, t("tableData.previewTitle"))
        .open(true)
        .open_epoch(epoch)
        .description(plan.description())
        .fit()
        .body_max_height(body_height)
        .body_scrollbar::<S>("pending-plan-body-content")
        .footer_height(53.0)
        .child(body)
        .footer(footer_close)
        .on_close_tx_with_focused_enter(close)
        .build(k, layer);
}
