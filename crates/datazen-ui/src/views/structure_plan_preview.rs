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
//! ## Local stand-ins (removal stage)
//!
//! No production host mounts this preview yet; the structure editor owns the
//! plan. Every reusable item carries a per-item `#[allow(dead_code)]` with
//! removal stage "drop when the structure editor host wires this preview".

use crate::ui::layout;
use crate::ui::typography;
use crate::ui::typography::styled_text;
use crate::ui::typography::KitText;
use std::rc::Rc;

use rune::{text, El};

use crate::i18n::t;
use crate::structure_editor::{PlanStatement, StatementRisk, StructureChangePlan};
use crate::ui::kit::{kit, KitBorder};
use crate::ui::spinner::{Spinner, SpinnerSize};

pub const ROOT_KEY: &str = "struct-plan-preview";

/// A host-owned projection: the plan plus a loading flag the React parent
/// controls by mounting or not mounting this component.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StructurePlanPreviewVm {
    pub plan: StructureChangePlan,
    pub loading: bool,
}

impl Default for StructurePlanPreviewVm {
    fn default() -> Self {
        Self {
            plan: StructureChangePlan {
                statements: Vec::new(),
                warnings: None,
            },
            loading: false,
        }
    }
}

impl StructurePlanPreviewVm {
    /// React's warnings block gate.
    pub fn has_warnings(&self) -> bool {
        self.plan
            .warnings
            .as_ref()
            .is_some_and(|warnings| !warnings.is_empty())
    }

    /// React's statement-count line: `"{count} {t('structEditor.statements')}"`.
    pub fn count_text(&self) -> String {
        format!(
            "{} {}",
            self.plan.statements.len(),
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
    vm: &StructurePlanPreviewVm,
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
        let warnings = vm.plan.warnings.as_ref().map_or(&[][..], |w| w.as_slice());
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
    if vm.plan.statements.is_empty() {
        list = list.child(
            k.muted_text(t("structEditor.emptyPlan"), k.ty.body)
                .key("struct-plan-empty"),
        );
    }
    for (at, stmt) in vm.plan.statements.iter().enumerate() {
        list = list.child(statement_row(stmt, at, dark));
    }
    layer.push(root.child(list));
}

fn statement_row(stmt: &PlanStatement, at: usize, dark: bool) -> El {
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
                    typography::body(k, stmt.summary.clone())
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
