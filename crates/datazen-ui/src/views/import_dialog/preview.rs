//! Result surfaces of the import wizard (React `ImportDialog.tsx` lines
//! 756–926): the first-rows preview table, the live progress line and the
//! finished-run report (completed / stopped / cancelled, per-row failures and
//! the refresh-failed notice).

use rune::{col, rich, row, text, El, Span};

use super::{ImportDialogVm, ImportRunResult, RunStatus, PREVIEW_ROWS, ROOT};
use crate::i18n::t;
use crate::icons::ICON_X;
use crate::ui::copyable::CopyableError;
use crate::ui::kit::kit;

/// React `parsed.rows.length > 0` preview section. NULL cells are italic and
/// muted; object/array cells keep React's `JSON.stringify` text (the host
/// stores it as [`super::CellValue::Json`]).
pub fn build_preview(vm: &ImportDialogVm, dark: bool) -> El {
    let Some(parsed) = vm.parsed.as_ref() else {
        return row().key(format!("{ROOT}-no-preview"));
    };
    if parsed.rows.is_empty() {
        return row().key(format!("{ROOT}-no-preview"));
    }
    let k = kit(dark);
    let count = PREVIEW_ROWS.min(parsed.rows.len());
    let label = t("import.previewFirstRows")
        .replace("{count}", &count.to_string())
        .replace("{total}", &vm.row_count().to_string());

    let width = rune::memo::layout_size("import-preview").map_or(728.0, |[width, _]| width);
    let body_font = k.ty.text_xsmall.mono();
    let widths: Vec<_> = parsed
        .columns
        .iter()
        .enumerate()
        .map(|(index, name)| {
            let heading = rune::text::measure(name, &[], k.ty.text_xsmall_medium, None).0;
            let cells = parsed
                .rows
                .iter()
                .take(count)
                .filter_map(|row| row.get(index))
                .map(|cell| {
                    rune::text::measure(&cell.display(), &[], body_font, None)
                        .0
                        .min(192.0)
                })
                .fold(0.0, f32::max);
            // The preview stretches to the container and gives wider cells a
            // larger share, like the React table's intrinsic column sizing.
            (heading.max(cells) + 17.0).max(32.0)
        })
        .collect();
    let mut table = col().w(width.max(widths.iter().sum()));
    let mut header = row()
        .key(format!("{ROOT}-preview-header"))
        .w_full()
        .h(28.0)
        .fill(k.c.layer_02)
        .sticky_top(0.0);
    for (column, &width) in parsed.columns.iter().zip(&widths) {
        header = header.child(
            row()
                .grow(width)
                .min_w(0.0)
                .px(8.0)
                .center_y()
                .border_sides([0.0, 1.0, 1.0, 0.0], k.c.border_muted)
                .child(
                    text(column.clone())
                        .w_full()
                        .truncate()
                        .font(k.ty.text_xsmall_medium)
                        .color(k.c.text_weak),
                ),
        );
    }
    table = table.child(header);
    for (r, values) in parsed.rows.iter().take(PREVIEW_ROWS).enumerate() {
        let mut body = row()
            .key(format!("{ROOT}-preview-row-{r}"))
            .w_full()
            .h(24.0)
            .fill(if r % 2 == 0 {
                k.c.surface_base
            } else {
                k.c.surface_weak
            });
        for (c, &width) in widths.iter().enumerate() {
            let cell = values.get(c).cloned().unwrap_or(super::CellValue::Null);
            let content = if cell.is_null() {
                rich("NULL", vec![Span::new(0, 4).italic()])
            } else {
                text(cell.display())
            }
            .key(format!("{ROOT}-preview-cell-{r}-{c}"))
            .w_full()
            .truncate()
            .font(body_font)
            .color(if cell.is_null() {
                k.c.text_faint
            } else {
                k.c.text_weak
            });
            body = body.child(
                row()
                    .grow(width)
                    .min_w(0.0)
                    .px(8.0)
                    .center_y()
                    .border_sides([0.0, 1.0, 1.0, 0.0], k.c.border_muted)
                    .child(content),
            );
        }
        table = table.child(body);
    }
    col()
        .key(format!("{ROOT}-preview-section"))
        .w_full()
        .min_w(0.0)
        .gap(6.0)
        .child(
            text(label)
                .font(k.ty.text_xsmall_medium)
                .color(k.c.text_weak)
                .wrap(),
        )
        .child(
            col()
                .key("import-preview")
                .w_full()
                .min_w(0.0)
                .max_h(176.0)
                .border(1.0, k.c.border_muted)
                .radius(6.0)
                .scroll_xy()
                .child(table),
        )
}

/// React `busy && progress` — shown only while running.
pub fn build_progress(vm: &ImportDialogVm, dark: bool) -> Option<El> {
    if vm.phase != super::WizardPhase::Running {
        return None;
    }
    let progress = vm.progress.as_ref()?;
    let k = kit(dark);
    let message = t("import.progress")
        .replace("{processed}", &progress.processed_rows.to_string())
        .replace("{committed}", &progress.committed_rows.to_string())
        .replace("{failed}", &progress.failed_rows.to_string());
    Some(
        col()
            .key("import-progress")
            .w_full()
            .min_w(0.0)
            .border(1.0, k.c.border_muted)
            .radius(6.0)
            .child(
                text(message)
                    .key(format!("{ROOT}-progress-text"))
                    .color(k.c.text_base)
                    .wrap(),
            ),
    )
}

/// React `phase === 'done' && result` — the honest run report.
pub fn build_result<S: 'static>(vm: &ImportDialogVm, dark: bool) -> Option<El> {
    if vm.phase != super::WizardPhase::Done {
        return None;
    }
    let result = vm.result.as_ref()?;
    let k = kit(dark);
    let mut section = col()
        .key("import-result")
        .w_full()
        .min_w(0.0)
        .gap(8.0)
        .child(status_banner::<S>(result, dark));

    if !result.failed_rows.is_empty() {
        let label =
            t("import.result.failedRows").replace("{count}", &result.failed_rows.len().to_string());
        let mut table = col()
            .key(format!("{ROOT}-failed-rows"))
            .w_full()
            .min_w(0.0)
            .border(1.0, k.c.border_muted)
            .radius(6.0)
            .child(
                row()
                    .w_full()
                    .gap(8.0)
                    .child(text("#").w(32.0).color(k.c.text_weak))
                    .child(text(t("import.sourceLine")).w(96.0).color(k.c.text_weak))
                    .child(text("Error").grow(1.0).min_w(0.0).color(k.c.text_weak)),
            );
        for failure in &result.failed_rows {
            table = table.child(
                row()
                    .key(format!("{ROOT}-failure-{}", failure.row_index))
                    .w_full()
                    .gap(8.0)
                    .child(text((failure.row_index + 1).to_string()).w(32.0))
                    .child(
                        text(
                            failure
                                .source_line
                                .map_or_else(|| "—".to_owned(), |line| line.to_string()),
                        )
                        .w(96.0),
                    )
                    .child(
                        text(failure.message.clone())
                            .grow(1.0)
                            .min_w(0.0)
                            .color(k.c.danger.fg),
                    ),
            );
        }
        section = section
            .child(text(label).color(k.c.text_weak).wrap())
            .child(table);
    }

    if vm.refresh_failed {
        section = section.child(warning(t("import.refreshFailed").to_owned(), dark));
    }
    Some(section)
}

fn status_banner<S: 'static>(result: &ImportRunResult, dark: bool) -> El {
    let k = kit(dark);
    match result.status {
        RunStatus::Completed => tinted(
            format!("{ROOT}-result-completed"),
            t("import.result.completed").replace("{committed}", &result.committed_rows.to_string()),
            k.c.success.fg,
        ),
        RunStatus::Cancelled => tinted(
            format!("{ROOT}-result-cancelled"),
            t("import.result.cancelled").replace("{committed}", &result.committed_rows.to_string()),
            k.c.warning.fg,
        ),
        RunStatus::Stopped => {
            let message = t("import.result.stopped")
                .replace("{committed}", &result.committed_rows.to_string())
                .replace(
                    "{line}",
                    &result
                        .stopped_by
                        .as_ref()
                        .and_then(|stop| stop.source_line)
                        .map_or_else(|| "—".to_owned(), |line| line.to_string()),
                )
                .replace(
                    "{message}",
                    &result
                        .stopped_by
                        .as_ref()
                        .map_or_else(String::new, |stop| stop.message.clone()),
                );
            CopyableError::new(format!("{ROOT}-result-stopped"), message).build::<S>(&k)
        }
    }
}

fn tinted(key: String, message: String, ink: rune::Color) -> El {
    col()
        .key(key.clone())
        .w_full()
        .min_w(0.0)
        .child(text(message).key(format!("{key}-text")).color(ink).wrap())
}

/// React's amber refresh / ragged notice. The upstream AlertTriangle glyph is
/// not in the registry; a registry X stands in until the icon task adds it.
fn warning(message: String, dark: bool) -> El {
    let k = kit(dark);
    row()
        .key(format!("{ROOT}-refresh-failed"))
        .w_full()
        .gap(8.0)
        .center_y()
        .border(1.0, k.c.warning.border)
        .radius(6.0)
        .child(rune::icon(&ICON_X, 14.0).color(k.c.warning.icon))
        .child(
            text(message)
                .key(format!("{ROOT}-refresh-failed-text"))
                .color(k.c.warning.fg)
                .wrap(),
        )
}
