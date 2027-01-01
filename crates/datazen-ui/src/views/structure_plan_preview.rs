//! Port of `windows/connection/structure/StructurePlanPreview.tsx`.
//!
//! React previews a structure change plan: a header (`common.sqlPreview` +
//! close), an optional warnings block, the statement count and a scrollable
//! list of statements (risk label, summary, SQL). An empty plan shows
//! `structEditor.emptyPlan`. Risk maps to a semantic colour: additive ->
//! success, destructive -> danger, rewrite -> warning. This port keeps that
//! shape and routes the close action through an injected host port — no fake
//! IPC. A loading branch is a documented local stand-in (React's parent gates
//! mounting); it shows a spinner and `common.loading`.
//!
//! ## Keys
//!
//! `struct-plan-preview` is React's `testId`; the rest are named after its
//! elements (`struct-plan-header`, `struct-plan-warnings`, `struct-plan-statement-{i}`, ...).
//!
//! The connection-bound editor mounts this preview with the reviewed driver
//! plan. Presentation never rewrites the plan used for execution.

use crate::ui::prelude::*;
use std::rc::Rc;

use crate::structure_editor::{PlanStatement, StatementRisk, StructureChangePlan};
use crate::ui::spinner::{Spinner, SpinnerSize};

pub const ROOT_KEY: &str = "struct-plan-preview";

/// Borrow the driver plan. A create-table label is presentation only.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct StructurePlanPreviewVm<'a> {
    pub plan: Option<&'a StructureChangePlan>,
    pub loading: bool,
    pub summary_override: Option<&'a str>,
}

impl StructurePlanPreviewVm<'_> {
    pub fn statements(&self) -> &[PlanStatement] {
        self.plan.map_or(&[], |plan| plan.statements.as_slice())
    }

    fn warnings(&self) -> &[String] {
        self.plan.map_or(&[], |plan| plan.warnings.as_slice())
    }

    /// React's warnings block gate.
    pub fn has_warnings(&self) -> bool {
        !self.warnings().is_empty()
    }

    /// React's statement-count line: `"{count} {t('structEditor.statements')}"`.
    pub fn count_text(&self) -> String {
        format!(
            "{} {}",
            self.statements().len(),
            t("structEditor.statements")
        )
    }

    /// The semantic colour token for a risk (React `riskClass`).
    pub fn risk_is_destructive(risk: StatementRisk) -> bool {
        risk == StatementRisk::Destructive
    }
}

/// The sole React callback (`onClose`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StructurePlanAction {
    Close,
}

pub type StructurePlanActionFn<S> = Rc<dyn Fn(&mut S, StructurePlanAction) + 'static>;

/// Build the preview into `layer`.
pub fn build<S: 'static>(
    vm: &StructurePlanPreviewVm<'_>,
    on_action: &Option<StructurePlanActionFn<S>>,
    dark: bool,
    layer: &mut Vec<El>,
) {
    let k = kit(dark);
    let mut root = layout::flexible_column(ROOT_KEY).fill(k.c.layer_02);
    if vm.loading {
        root = root.child(
            layout::aligned_row("struct-plan-loading", 8.0)
                .px(16.0)
                .py(8.0)
                .child(
                    Spinner::new("struct-plan-spinner")
                        .size(SpinnerSize::Md)
                        .build(dark),
                )
                .child(
                    typography::secondary(k, t("common.loading")).key("struct-plan-loading-text"),
                ),
        );
        layer.push(root);
        return;
    }

    let mut close = text(t("common.close"))
        .key("struct-plan-close")
        .role("button")
        .focusable(true)
        .label(t("common.close"))
        .font(k.ty.text_small)
        .color(k.c.text_muted);
    if let Some(callback) = on_action.clone() {
        close = close.on_press(move |s: &mut S| callback(s, StructurePlanAction::Close));
    }
    root = root.child(
        layout::flexible_row("struct-plan-header")
            .center_y()
            .justify_between()
            .px(16.0)
            .py(8.0)
            .child(typography::secondary(k, t("common.sqlPreview")).key("struct-plan-title"))
            .child(close),
    );

    if vm.has_warnings() {
        let warnings = vm.warnings();
        let mut block = layout::flexible_stack("struct-plan-warnings", 4.0)
            .mb(8.0)
            .px(16.0)
            .py(8.0)
            .radius(6.0)
            .fill(k.alpha(k.c.warning.fg, 0.10))
            .child(
                k.warning_text(t("structEditor.warnings"), k.ty.text_small)
                    .key("struct-plan-warnings-title"),
            );
        for (at, warning) in warnings.iter().enumerate() {
            block = block.child(
                k.warning_text(warning.clone(), k.ty.text_small)
                    .key(format!("struct-plan-warning-{at}"))
                    .wrap_anywhere(),
            );
        }
        root = root.child(block);
    }

    root = root.child(
        layout::full_row("struct-plan-count")
            .px(16.0)
            .pb(4.0)
            .child(typography::secondary(k, vm.count_text()).key("struct-plan-count-text")),
    );

    let mut list = layout::flexible_stack("struct-plan-statements", 8.0)
        .px(16.0)
        .pb(12.0);
    list.push_if(vm.statements().is_empty(), || {
        k.muted_text(t("structEditor.emptyPlan"), k.ty.body)
            .key("struct-plan-empty")
    });
    for (at, stmt) in vm.statements().iter().enumerate() {
        list = list.child(statement_row(stmt, vm.summary_override, at, dark));
    }
    layer.push(root.child(list));
}

fn statement_row(
    stmt: &PlanStatement,
    summary_override: Option<&str>,
    at: usize,
    dark: bool,
) -> El {
    let k = kit(dark);
    let risk_color = match stmt.risk {
        StatementRisk::Additive => k.c.success.fg,
        StatementRisk::Destructive => k.c.danger.fg,
        StatementRisk::Rewrite => k.c.warning.fg,
    };
    layout::flexible_stack(format!("struct-plan-statement-{at}"), 4.0)
        .padding(8.0)
        .framed(k, 6.0, k.c.surface_base)
        .child(
            layout::aligned_row(format!("struct-plan-risk-{at}"), 8.0)
                .child(
                    styled_text(stmt.risk.as_str(), k.ty.text_xsmall, risk_color)
                        .key(format!("struct-plan-risk-text-{at}")),
                )
                .child(
                    typography::body(k, summary_override.unwrap_or(&stmt.summary).to_owned())
                        .key(format!("struct-plan-summary-{at}")),
                ),
        )
        .child(
            typography::muted_code(k, stmt.sql.clone())
                .key(format!("struct-plan-sql-{at}"))
                .wrap_anywhere()
                .min_w(0.0),
        )
}
