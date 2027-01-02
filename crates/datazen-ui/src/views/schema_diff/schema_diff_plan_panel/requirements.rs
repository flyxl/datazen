
use crate::ui::prelude::*;
use rune::Color;

use crate::commands::schema_diff::wire::{
    PlanRequirementKindVm, PlanRequirementVm, StatementRiskVm,
};
use crate::icons::{ICON_ALERT_TRIANGLE, ICON_X};

pub(super) fn requirement_target(req: &PlanRequirementVm) -> String {
    if req.column.is_empty() {
        req.table.clone()
    } else {
        format!("{}.{}", req.table, req.column)
    }
}

pub(super) fn risk_color(risk: StatementRiskVm, dark: bool) -> Color {
    let k = kit(dark);
    match risk {
        StatementRiskVm::Additive => k.c.success.fg,
        StatementRiskVm::Destructive => k.c.danger.fg,
        StatementRiskVm::Rewrite => k.c.warning.fg,
    }
}

pub(super) fn plan_requirements(requirements: &[PlanRequirementVm], dark: bool) -> Option<El> {
    if requirements.is_empty() {
        return None;
    }
    let k = kit(dark);
    let mut section = layout::stack("schema-diff-plan-requirements", 6.0);
    for req in requirements {
        let target = requirement_target(req);
        if req.kind == PlanRequirementKindVm::Backfill {
            section = section.child(
                layout::stack(format!("backfill-{target}-{}", req.reason), 2.0)
                    .padding(6.0)
                    .radius(3.0)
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
                        .mt(3.0),
                    ),
            );
        } else {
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

pub(super) fn type_sm_medium() -> TextStyle {
    TextStyle::new(10.5, 500.0)
}

pub(super) fn type_xs() -> TextStyle {
    TextStyle::new(9.0, 400.0)
}
