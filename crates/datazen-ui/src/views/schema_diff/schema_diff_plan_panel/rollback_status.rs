
use crate::ui::prelude::*;

use crate::commands::schema_diff::rollback_completeness_counts;
use crate::commands::schema_diff::wire::SchemaDiffPlanVm;
use crate::icons::{ICON_ALERT_TRIANGLE, ICON_CHECK, ICON_X};

pub(super) fn plan_rollback_status(plan: &SchemaDiffPlanVm, dark: bool) -> Option<El> {
    let total = plan.statements.len();
    if total == 0 {
        return None;
    }
    let k = kit(dark);
    let counts = rollback_completeness_counts(plan);

    let (icon_el, label, color, alert) = if counts.missing == 0 {
        (
            icon(&ICON_CHECK, 10.5).color(k.c.success.fg),
            t("schemaDiff.rollback.available").to_owned(),
            k.c.success.fg,
            false,
        )
    } else if counts.complete == 0 {
        (
            icon(&ICON_X, 10.5).color(k.c.danger.fg),
            t("schemaDiff.rollback.none").to_owned(),
            k.c.danger.fg,
            true,
        )
    } else {
        (
            icon(&ICON_ALERT_TRIANGLE, 10.5).color(k.c.warning.fg),
            t("schemaDiff.rollback.partial").replace("{count}", &counts.missing.to_string()),
            k.c.warning.fg,
            false,
        )
    };

    let root = if alert { col() } else { row() };
    let mut line = root
        .key("schema-diff-rollback-status")
        .w_full()
        .gap(4.0)
        .center_y()
        .font(type_sm());
    if alert {
        line = line.role("alert");
    }
    Some(
        line.child(icon_el)
            .child(styled_text(label, type_sm(), color).key("schema-diff-rollback-status-text")),
    )
}

fn type_sm() -> TextStyle {
    TextStyle::new(13.6, 400.0).lh(20.0)
}
