//! `SchemaDiffPlanPanel`'s requirements section (T178, the React file's
//! `PlanRequirements` internal component).
//!
//! Backfill requirements render as the yellow advisory card (⚠ title, mono
//! target, hint); unsupported ones as the boxed error banner (❌ title,
//! `target: reason`). An empty list renders nothing, like React's `null`.
//!
//! ## Keys
//!
//! React keys are `backfill-{target}-{reason}` / `unsupported-{target}-{reason}`
//! with `target = table.column` (or the bare table when the column is
//! empty — [`requirement_target`]); those stay verbatim. The section root
//! keeps React's `data-testid` `schema-diff-plan-requirements`.
//!
//! Deltas: the ⚠ / ❌ emoji become registry icons
//! ([`ICON_ALERT_TRIANGLE`] / [`ICON_X`]) in the matching tone — the
//! error-boundary precedent; the unsupported banner reproduces the kit
//! `ErrorBanner` Boxed chrome by hand (the banner atom is message-shaped,
//! the React banner carries two styled rows); pixel classes → points
//! (×0.75).

use crate::ui::layout;
use crate::ui::typography::KitText;
use rune::{icon, Color, El, TextStyle};

use crate::commands::schema_diff::wire::{
    PlanRequirementKindVm, PlanRequirementVm, StatementRiskVm,
};
use crate::i18n::t;
use crate::icons::{ICON_ALERT_TRIANGLE, ICON_X};
use crate::ui::kit::kit;

/// React `requirementTarget`: `table.column` when the column is non-empty,
/// else the bare table.
pub(super) fn requirement_target(req: &PlanRequirementVm) -> String {
    if req.column.is_empty() {
        req.table.clone()
    } else {
        format!("{}.{}", req.table, req.column)
    }
}

/// React `riskClass`: additive → success, destructive → danger,
/// rewrite → warning.
pub(super) fn risk_color(risk: StatementRiskVm, dark: bool) -> Color {
    let k = kit(dark);
    match risk {
        StatementRiskVm::Additive => k.c.success.fg,
        StatementRiskVm::Destructive => k.c.danger.fg,
        StatementRiskVm::Rewrite => k.c.warning.fg,
    }
}

/// The requirements section (React's `PlanRequirements`): `None` when the
/// list is empty, the section element otherwise.
pub(super) fn plan_requirements(requirements: &[PlanRequirementVm], dark: bool) -> Option<El> {
    if requirements.is_empty() {
        return None;
    }
    let k = kit(dark);
    let mut section = layout::stack("schema-diff-plan-requirements", 6.0); // React space-y-2
    for req in requirements {
        let target = requirement_target(req);
        if req.kind == PlanRequirementKindVm::Backfill {
            // The yellow advisory card: ⚠ title, mono target, hint.
            section = section.child(
                layout::stack(format!("backfill-{target}-{}", req.reason), 2.0)
                    .padding(6.0) // React p-2
                    .radius(3.0) // React rounded
                    // border-yellow-500/30 + bg-yellow-500/10 + text-yellow-400
                    .border(0.75, k.alpha(k.c.warning.fg, 0.30))
                    .fill(k.alpha(k.c.warning.fg, 0.10))
                    .child(
                        layout::control_group(format!("backfill-{target}-title"), 4.0)
                            .child(icon(&ICON_ALERT_TRIANGLE, 9.0).color(k.c.warning.fg))
                            .child(k.warning_text(
                                t("schemaDiff.requirement.backfillTitle").to_owned(),
                                type_sm_medium(),
                            )),
                    )
                    .child(
                        k.warning_text(target.clone(), type_xs().mono())
                            .key(format!("backfill-{target}-name")),
                    )
                    .child(
                        k.warning_text(
                            t("schemaDiff.requirement.backfillHint").to_owned(),
                            type_xs(),
                        )
                        .key(format!("backfill-{target}-hint"))
                        .mt(3.0), // React mt-1
                    ),
            );
        } else {
            // The boxed ErrorBanner with its two styled rows (the kit
            // banner is message-shaped, so the Boxed chrome is reproduced:
            // radius/fill/border/padding from `BannerVariant::Boxed`).
            section = section.child(
                layout::full_column(format!("unsupported-{target}-{}", req.reason))
                    .role("alert")
                    .radius(k.radius.md)
                    .fill(k.c.danger.bg)
                    .border(1.0, k.c.danger.border)
                    .padding(8.0)
                    .child(
                        layout::control_group(format!("unsupported-{target}-title"), 4.0)
                            .child(icon(&ICON_X, 9.0).color(k.c.danger.fg))
                            .child(k.error_text(
                                t("schemaDiff.requirement.unsupportedTitle").to_owned(),
                                type_sm_medium(),
                            )),
                    )
                    .child(
                        k.error_text(format!("{target}: {}", req.reason), type_xs())
                            .key(format!("unsupported-{target}-detail")),
                    ),
            );
        }
    }
    Some(section)
}

/// React `text-sm font-medium` (10.5pt, weight 500).
pub(super) fn type_sm_medium() -> TextStyle {
    TextStyle::new(10.5, 500.0)
}

/// React `text-xs` (12px → 9pt).
pub(super) fn type_xs() -> TextStyle {
    TextStyle::new(9.0, 400.0)
}
