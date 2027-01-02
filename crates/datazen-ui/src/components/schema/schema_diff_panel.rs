
use crate::ui::prelude::*;
use rune::Color;


pub use datazen_ui_api::{
    ChangedColumnDiff as ChangedColumnDiffVm, CheckConstraintDiffEntry as CheckConstraintDiffVm,
    ColumnDiffEntry as ColumnDiffVm, TableOptionsDiff as TableOptionsDiffVm,
    TableOptionsSnapshot as TableOptionsSnapshotVm, TableSchemaDiff as TableSchemaDiffVm,
};

fn option_value<'a>(snapshot: &'a TableOptionsSnapshotVm, change: &str) -> &'a str {
    match change {
        "comment" => snapshot.comment.as_deref(),
        "engine" => snapshot.engine.as_deref(),
        "charset" => snapshot.charset.as_deref(),
        _ => None,
    }
    .unwrap_or("")
}

fn column_suffix(col: &ColumnDiffVm) -> String {
    let mut suffix = String::new();
    if !col.nullable {
        suffix.push_str(", NOT NULL");
    }
    if col.is_primary_key {
        suffix.push_str(", PK");
    }
    suffix
}

fn mono_row(k: &rune_kit::Kit, key: &str, content: String) -> El {
    typography::muted_code(k, content)
        .key(key)
        .fit_width()
        .wrap_anywhere()
}

fn section(
    k: &rune_kit::Kit,
    id: &str,
    label: &str,
    color: Color,
    rows: impl IntoIterator<Item = El>,
) -> El {
    let header = styled_text(t(label), k.ty.text_xsmall_medium, color)
        .key(format!("schema-diff-header-{id}"))
        .fit_width()
        .wrap_anywhere();
    layout::flexible_stack(format!("schema-diff-section-{id}"), 2.0)
        .child(header)
        .children(rows)
}

fn check_text(sign: &str, constraint: &CheckConstraintDiffVm) -> String {
    format!(
        "{sign} {}: CHECK ({})",
        constraint.name, constraint.expression
    )
}


pub fn format_schema_diff_text(diff: &TableSchemaDiffVm) -> String {
    let mut lines: Vec<String> = vec![format!("-- Schema diff: {}", diff.table)];

    for col in diff.missing() {
        let not_null = if col.nullable { "" } else { " NOT NULL" };
        lines.push(format!("+ {} {}{}", col.name, col.data_type, not_null));
    }
    for col in diff.extra() {
        lines.push(format!("- {} {}", col.name, col.data_type));
    }
    for col in &diff.changed {
        lines.push(format!(
            "~ {}: {} -> {} ({})",
            col.name,
            col.target.data_type,
            col.source.data_type,
            col.changes.join(", ")
        ));
    }
    for (sign, checks) in [("+", diff.missing_checks()), ("-", diff.extra_checks())] {
        lines.extend(checks.iter().map(|check| check_text(sign, check)));
    }
    if let Some(options) = &diff.table_options {
        for change in &options.changes {
            lines.push(format!(
                "~ table {}: {} -> {}",
                change,
                option_value(&options.target, change),
                option_value(&options.source, change)
            ));
        }
    }
    if lines.len() == 1 {
        lines.push("(identical)".to_string());
    }
    lines.join("\n")
}

#[allow(non_snake_case, dead_code)]
pub fn formatSchemaDiffText(diff: &TableSchemaDiffVm) -> String {
    format_schema_diff_text(diff)
}


pub struct SchemaDiffPanel {
    diff: TableSchemaDiffVm,
}

impl SchemaDiffPanel {
    pub fn new(diff: TableSchemaDiffVm) -> Self {
        Self { diff }
    }

    pub fn build(self, dark: bool) -> El {
        let k = kit(dark);
        let diff = self.diff;
        let mut root = layout::flexible_stack("schema-diff-panel", 16.0);

        if diff.target_only == Some(true) {
            root = root.child(
                typography::error_caption(k, t("schemaDiff.targetOnlyDetail"))
                    .key("schema-diff-target-only-detail")
                    .fit_width()
                    .wrap_anywhere()
                    .radius(4.0)
                    .border(1.0, k.alpha(k.c.danger.fg, 0.3))
                    .fill(k.alpha(k.c.danger.fg, 0.1))
                    .padding(12.0),
            );
        }

        for (columns, id, label, sign, color) in [
            (
                diff.missing(),
                "missing",
                "schemaDiff.missingOnTarget",
                "+",
                k.c.success.fg,
            ),
            (
                diff.extra(),
                "extra",
                "schemaDiff.extraOnTarget",
                "-",
                k.c.danger.fg,
            ),
        ] {
            if columns.is_empty() {
                continue;
            }
            let rows = columns.iter().map(|col| {
                mono_row(
                    k,
                    &format!("schema-diff-{id}-row-{}", col.name),
                    format!(
                        "{sign} {} ({}{})",
                        col.name,
                        col.data_type,
                        column_suffix(col)
                    ),
                )
            });
            root = root.child(section(k, id, label, color, rows));
        }

        if !diff.changed.is_empty() {
            let cards = diff
                .changed
                .iter()
                .map(|col| col_block(k, &format!("schema-diff-changed-{}", col.name), col));
            root = root.child(section(
                k,
                "changed",
                "schemaDiff.colChanged",
                k.c.warning.fg,
                cards,
            ));
        }

        for (checks, id, label, sign, color) in [
            (
                diff.missing_checks(),
                "check-missing",
                "schemaDiff.checkMissing",
                "+",
                k.c.success.fg,
            ),
            (
                diff.extra_checks(),
                "check-extra",
                "schemaDiff.checkExtra",
                "-",
                k.c.danger.fg,
            ),
        ] {
            if checks.is_empty() {
                continue;
            }
            let rows = checks.iter().map(|c| {
                mono_row(
                    k,
                    &format!("schema-diff-{id}-row-{}", c.name),
                    check_text(sign, c),
                )
            });
            root = root.child(section(k, id, label, color, rows));
        }

        if let Some(options) = &diff.table_options {
            let rows = options.changes.iter().map(|change| {
                mono_row(
                    k,
                    &format!("schema-diff-option-row-{change}"),
                    format!(
                        "~ {}: {} -> {}",
                        change,
                        option_value(&options.target, change),
                        option_value(&options.source, change)
                    ),
                )
            });
            root = root.child(section(
                k,
                "table-options",
                "schemaDiff.tableOptions",
                k.c.warning.fg,
                rows,
            ));
        }

        root.push_if(diff.is_identical(), || {
            typography::faint_caption(k, t("schemaDiff.schemaIdentical"))
                .key("schema-diff-identical")
                .fit_width()
                .wrap_anywhere()
        });

        root
    }
}

fn col_block(k: &rune_kit::Kit, base: &str, change: &ChangedColumnDiffVm) -> El {
    let name = k
        .base_text(&change.name, k.ty.text_small_medium)
        .key(format!("{base}-name"))
        .fit_width()
        .wrap_anywhere();

    let source = typography::muted_code(
        k,
        format!(
            "{}: {}{}",
            t("schemaDiff.source"),
            change.source.data_type,
            column_suffix(&change.source)
        ),
    )
    .key(format!("{base}-source"))
    .fit_width()
    .wrap_anywhere();

    let target = typography::muted_code(
        k,
        format!(
            "{}: {}{}",
            t("schemaDiff.target"),
            change.target.data_type,
            column_suffix(&change.target)
        ),
    )
    .key(format!("{base}-target"))
    .fit_width()
    .wrap_anywhere();

    let changes = k
        .faint_text(change.changes.join(", "), k.ty.mono)
        .key(format!("{base}-changes"))
        .fit_width()
        .wrap_anywhere();

    layout::flexible_stack(base, 4.0)
        .framed(k, 4.0, k.c.layer_01)
        .padding(8.0)
        .child(name)
        .child(source)
        .child(target)
        .child(changes)
}
