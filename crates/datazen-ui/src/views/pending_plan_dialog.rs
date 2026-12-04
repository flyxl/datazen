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

use std::rc::Rc;

use rune::{col, text, El, TextStyle, Tx};
use rune_kit::{Button, ButtonVariant, ControlSize};

use crate::i18n::t;
use crate::ui::dialog::{focused_enter, Dialog};
use crate::ui::kit::kit;

pub const DIALOG_KEY: &str = "pending-plan-dialog";
pub const CLOSE_KEY: &str = "pending-plan-close";

/// React `PlannedStatement`, reduced to the two fields the preview reads.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PlannedStatement {
    pub sql_template: String,
    pub parameter_summary: Vec<String>,
}

/// React `ChangeWarning`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChangeWarning {
    pub code: String,
    pub message: String,
}

/// The `RowChangePlan` fields `PendingPlanDialog` reads.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RowChangePlanVm {
    pub plan_id: String,
    pub fingerprint: String,
    /// `plan.table.table`.
    pub table: String,
    pub inserts: Vec<PlannedStatement>,
    pub updates: Vec<PlannedStatement>,
    pub deletes: Vec<PlannedStatement>,
    pub warnings: Vec<ChangeWarning>,
}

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
    let text_xs = TextStyle::new(12.0, 400.0).lh(16.0);
    let label_xs = TextStyle::new(12.0, 500.0).lh(16.0);
    let mono_xs = TextStyle {
        size: 12.0,
        ..k.ty.mono
    }
    .lh(16.0);

    // ── Body: fingerprint, statement list and warnings ───────────────
    let fingerprint = col()
        .key("pending-plan-fingerprint-block")
        .w_full()
        .gap(4.0)
        .child(
            text(t("tableData.previewFingerprint"))
                .key("pending-plan-fingerprint-label")
                .font(label_xs)
                .color(k.c.text_base),
        )
        .child(
            text(plan.fingerprint.clone())
                .key("pending-plan-fingerprint")
                .font(mono_xs)
                .color(k.c.text_muted)
                .w_full()
                .px(8.0)
                .py(4.0)
                .radius(4.0)
                .fill(k.c.page)
                .wrap_anywhere(),
        );

    let statements = plan.statements();
    let mut sql_list = col().key("pending-plan-sql-list").w_full().gap(8.0);
    if statements.is_empty() {
        sql_list = sql_list.child(
            text(t("tableData.noPendingChanges"))
                .key("pending-plan-no-changes")
                .font(text_xs)
                .color(k.c.text_muted),
        );
    }
    for (at, statement) in statements.iter().enumerate() {
        let mut card = col()
            .key(format!("pending-plan-statement-{at}"))
            .w_full()
            .min_w(0.0)
            .padding(8.0)
            .radius(4.0)
            .fill(k.c.page)
            .gap(4.0)
            .border(1.0, k.c.border_base)
            .child(
                text(statement.sql_template.clone())
                    .key(format!("pending-plan-statement-sql-{at}"))
                    .font(mono_xs)
                    .color(k.c.text_muted)
                    .wrap_anywhere()
                    .min_w(0.0),
            );
        if !statement.parameter_summary.is_empty() {
            card = card.child(
                text(format!(
                    "{}: {}",
                    t("tableData.previewParameters"),
                    statement.parameter_summary.join(", ")
                ))
                .key(format!("pending-plan-statement-params-{at}"))
                .font(text_xs)
                .color(k.c.text_muted)
                .wrap_anywhere()
                .min_w(0.0),
            );
        }
        sql_list = sql_list.child(card);
    }
    let sql_block = col()
        .key("pending-plan-sql-block")
        .w_full()
        .gap(4.0)
        .child(
            text(t("tableData.previewSql"))
                .key("pending-plan-sql-label")
                .font(label_xs)
                .color(k.c.text_base),
        )
        .child(sql_list);

    let mut body = col()
        .key("pending-plan-body-content")
        .w_full()
        .gap(12.0)
        .child(fingerprint)
        .child(sql_block);
    if !plan.warnings.is_empty() {
        let mut warnings = col()
            .key("pending-plan-warnings")
            .w_full()
            .gap(4.0)
            .padding(8.0)
            .radius(6.0)
            .fill(k.alpha(k.c.warning.fg, 0.10))
            .border(1.0, k.alpha(k.c.warning.fg, 0.30))
            .child(
                text(t("tableData.previewWarnings"))
                    .key("pending-plan-warnings-label")
                    .font(label_xs)
                    .color(k.c.warning.fg),
            );
        for (at, warning) in plan.warnings.iter().enumerate() {
            warnings = warnings.child(
                text(warning.message.clone())
                    .key(format!("pending-plan-warning-{at}"))
                    .font(label_xs)
                    .color(k.c.warning.fg)
                    .wrap_anywhere()
                    .min_w(0.0),
            );
        }
        body = body.child(warnings);
    }

    let footer_close = focused_enter(
        Button::new(t("common.close"))
            .variant(ButtonVariant::Outline)
            .control_size(ControlSize::Small)
            .build(k)
            .key(CLOSE_KEY)
            .h(28.0)
            .radius(9.0)
            .on_press_tx(close.clone()),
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
