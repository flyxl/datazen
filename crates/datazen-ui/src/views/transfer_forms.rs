use crate::i18n::t;
use crate::state_def::AppState;
use crate::ui::layout;
use crate::ui::typography;
use crate::ui::{
    field::TextField,
    toolbar::{form_error, small_action},
};
use datazen_ui_api::ProgressSnapshot;
use rune::tok::{self};
use rune::{row, El};
use rune::{FileDialogOptions, TextEdit, Tx};

/// The backup page: start, stop, and the same progress panel as exports.
pub fn backup_section(state: &AppState, theme: tok::Theme) -> El {
    let start = row()
        .key("backup-start")
        .h(24.0)
        .px(8.0)
        .center_y()
        .radius(crate::ui::BUTTON_RADIUS)
        .fill(theme.control_off)
        .child(typography::label(theme, t("backup.startBackup")));
    let start = start.on_press_tx(|state: &mut AppState, tx: &mut Tx| state.begin_backup_form(tx));
    let mut section = layout::stack("backup-section", 6.0)
        .child(typography::title(theme, "Backup".to_owned()))
        .child(
            layout::full_row("backup-controls")
                .h(28.0)
                .gap(8.0)
                .center_y()
                .children(state.backup_start_available().then_some(start))
                .children(state.backup_job.is_some().then(|| {
                    crate::ui::toolbar::compact_action("backup-stop", theme)
                        .child(typography::label(theme, t("common.stop")))
                        .on_press(|state: &mut AppState| state.stop_backup())
                }))
                .children(state.backup_job.is_some().then(|| {
                    crate::ui::toolbar::compact_action("backup-refresh", theme)
                        .child(typography::label(theme, "Refresh"))
                        .on_press(|state: &mut AppState| state.refresh_backup_progress())
                })),
        );
    if state.current_backup_source().is_none() {
        section = section.child(
            typography::secondary_label(theme, t("backup.unsupportedType"))
                .key("backup-source-unavailable"),
        );
    }
    if let Some(error) = &state.backup_error {
        section = section.child(form_error("backup-error", error, theme));
    }
    if let Some(snapshot) = &state.backup_snapshot {
        section = section.child(progress_panel(snapshot, "backup", theme));
    }
    section
}

/// The import wizard's first two steps: source, then target table. No target,
/// no next step.
pub fn import_section(state: &AppState, theme: tok::Theme, dark: bool) -> El {
    if state.desktop.supports_native_transfer() && state.import_step != 0 {
        return super::native_csv_import::view(state, theme, dark);
    }
    let mut section = layout::stack("import-section", 6.0)
        .child(typography::title(theme, t("import.import").to_owned()));
    match state.import_step {
        0 => section = section.child(
            layout::full_row("import-step-1")
                .min_h(28.0)
                .gap(8.0)
                .center_y()
                .flex_wrap()
                .child(
                    typography::secondary_label(theme, "Step 1 · Source".to_owned()),
                )
                .child(
                    TextField::new("import-source-input", &state.import_source)
                        .height(24.0)
                        .width(240.0)
                        .on_edit(|state: &mut AppState| &mut state.import_source)
                        .build(dark),
                )
                .child(
                    crate::ui::toolbar::compact_action("import-browse", theme)
                        .child(typography::label(theme, "Browse…"))
                        .on_press_tx(|_state: &mut AppState, tx: &mut Tx| {
                            // T2: an Open dialog fills the source input; a
                            // dialog that cannot show says so honestly.
                            let options = FileDialogOptions {
                                title: "Choose an import source".into(),
                                ..Default::default()
                            };
                            tx.open_file(options, |state: &mut AppState, result, _| match result {
                                Ok(Some(path)) => {
                                    state.import_source = TextEdit::new(path.display().to_string());
                                    state.import_error = None;
                                }
                                Ok(None) => {}
                                Err(error) => {
                                    state.import_error = Some(format!(
                                        "the file picker is unavailable ({error}); type the path instead"
                                    ));
                                }
                            });
                        }),
                )
                .child(
                    crate::ui::toolbar::compact_action("import-next", theme)
                        .child(typography::label(theme, t("sync.next")))
                        .on_press(|state: &mut AppState| state.import_next()),
                ),
        ),
        1 => section = section
            .child(
                layout::full_row("import-step-2")
                    .h(28.0)
                    .gap(8.0)
                    .center_y()
                    .child(
                        typography::secondary_label(theme, "Step 2 · Target table".to_owned()),
                    )
                    .child(
                        TextField::new("import-target-input", &state.import_target)
                            .height(24.0)
                            .width(180.0)
                            .on_edit(|state: &mut AppState| &mut state.import_target)
                            .build(dark),
                    )
                    .child(
                        crate::ui::toolbar::compact_action("import-finish", theme)
                            .child(typography::label(theme, t("onboarding.common.finish")))
                            .on_press(|state: &mut AppState| state.import_finish()),
                    )
                    .child(
                        crate::ui::toolbar::compact_action("import-back", theme)
                            .child(typography::secondary_label(theme, t("common.back")))
                            .on_press(|state: &mut AppState| state.import_back()),
                    ),
            ),
        _ => section = section.child(
            layout::full_row("import-ready")
                .h(24.0)
                .px(8.0)
                .center_y()
                .radius(6.0)
                .fill(theme.control_off)
                .child(
                    typography::label(theme, format!(
                        "Import ready: {} into {}",
                        state.import_source.text.trim(),
                        state.import_target.text.trim()
                    )),
                ),
        ),
    }
    if let Some(error) = &state.import_error {
        section = section.child(form_error("import-error", error, theme));
    }
    section
}
pub fn export_section(state: &AppState, theme: tok::Theme, dark: bool) -> El {
    let mut section = layout::stack("export-section", 6.0)
        .child(typography::title(theme, t("export.export").to_owned()))
        .child(
            layout::full_row("export-form")
                .min_h(28.0)
                .gap(8.0)
                .center_y()
                .flex_wrap()
                .child(
                    crate::ui::toolbar::compact_action("export-format", theme)
                        .child(typography::label(
                            theme,
                            format!("format: {}", state.export_format()),
                        ))
                        .on_press(|state: &mut AppState| state.cycle_export_format()),
                )
                .child(
                    TextField::new("export-range-input", &state.export_range)
                        .height(24.0)
                        .width(220.0)
                        .on_edit(|state: &mut AppState| &mut state.export_range)
                        .build(dark),
                )
                .child(
                    crate::ui::toolbar::compact_action("export-start", theme)
                        .child(typography::label(theme, t("export.export")))
                        .on_press_tx(|state: &mut AppState, tx: &mut Tx| {
                            state.begin_export_form(tx)
                        }),
                ),
        );
    if let Some(error) = &state.export_error {
        section = section.child(form_error("export-error", error, theme));
    }
    if let Some(job) = state.export_job {
        section = section.child(
            layout::full_row("export-job")
                .h(24.0)
                .px(8.0)
                .center_y()
                .radius(6.0)
                .fill(theme.control_off)
                .child(typography::secondary_label(theme, format!("job #{job}")))
                .child(
                    small_action("export-refresh", theme)
                        .child(typography::label(theme, "Refresh"))
                        .on_press(|state: &mut AppState| state.refresh_export_progress()),
                ),
        );
    }
    if let Some(snapshot) = &state.export_snapshot {
        section = section.child(progress_panel(snapshot, "export", theme));
    }
    section
}

/// One job's progress drawn from a single snapshot: status, percent, the log.
/// Export and backup share this component.
pub fn progress_panel(snapshot: &ProgressSnapshot, prefix: &str, theme: tok::Theme) -> El {
    let mut panel = layout::stack(format!("{prefix}-progress"), 4.0)
        .px(8.0)
        .py(6.0)
        .radius(8.0)
        .fill(theme.control_off)
        .child(
            layout::full_row(format!("{prefix}-status"))
                .h(24.0)
                .center_y()
                .child(typography::label(
                    theme,
                    format!("{} · {}%", snapshot.status, snapshot.percent),
                )),
        );
    for (index, line) in snapshot.log.iter().enumerate() {
        panel = panel.child(
            layout::full_row(format!("{prefix}-log-{index}"))
                .h(18.0)
                .center_y()
                .child(typography::secondary_label(theme, line.clone())),
        );
    }
    panel
}
