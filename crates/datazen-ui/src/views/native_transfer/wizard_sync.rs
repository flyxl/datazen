use datazen_ui_api::DataSyncExecutionOutcome;
mod compare;
mod dialogs;
mod explanation;
pub(super) use compare::compare;
pub(super) use dialogs::mount_dialogs;

use datazen_ui_api::native_data_sync::Operation;
use datazen_ui_api::native_migration_profiles::{SyncConflictPolicy, SyncOptions};
use rune::{col, row, text, tok::Family, El, TextStyle, Tx};
use rune_kit::{Button, ButtonVariant, ControlSize};

use crate::{
    i18n::t,
    state_def::AppState,
    ui::{kit::kit, select::Select, theme::colors, toggle::Checkbox},
};

use super::{wizard::card, wizard_chrome::nav_button};

pub(super) fn setup(state: &AppState, dark: bool, layer: &mut Vec<El>) -> El {
    let options = &state.native_transfer.profiles.sync_options;
    let choices: [(&str, &str, bool, fn(&mut SyncOptions)); 2] = [
        (
            "data-sync-insert",
            "sync.optionInsert",
            options.insert,
            |o| o.insert = !o.insert,
        ),
        (
            "data-sync-update",
            "sync.optionUpdate",
            options.update,
            |o| o.update = !o.update,
        ),
    ];
    let controls = row()
        .gap(12.0)
        .center_y()
        .flex_wrap()
        .children(choices.into_iter().map(|(key, label, checked, update)| {
            Checkbox::new(key, checked)
                .label(t(label))
                .on_toggle(move |s: &mut AppState| {
                    update(&mut s.native_transfer.profiles.sync_options)
                })
                .build(kit(dark))
        }))
        .child(
            Checkbox::new("data-sync-delete", options.delete)
                .label(t("sync.optionDelete"))
                .on_toggle(|s: &mut AppState| {
                    if s.native_transfer.profiles.sync_options.delete {
                        s.native_transfer.profiles.sync_options.delete = false;
                    } else {
                        s.native_transfer.formal_sync.enable_delete_open = true;
                    }
                })
                .build(kit(dark)),
        );
    let names = [
        t("sync.conflictPolicyAbort"),
        t("sync.conflictPolicySkip"),
        t("sync.conflictPolicyForce"),
    ];
    let (selected, warning) = match options.conflict_policy {
        SyncConflictPolicy::Abort => (0, None),
        SyncConflictPolicy::Skip => (1, Some("sync.conflictPolicySkipWarning")),
        SyncConflictPolicy::Force => (2, Some("sync.conflictPolicyForceWarning")),
    };
    let dropdown = Select::new("data-sync-conflict-policy", &names)
        .label(t("sync.conflictPolicyLabel"))
        .current(Some(names[selected]))
        .values(&["abort", "skip", "force"])
        .open(state.native_transfer.formal_sync.conflict_open)
        .on_toggle(|s: &mut AppState| {
            s.native_transfer.formal_sync.conflict_open =
                !s.native_transfer.formal_sync.conflict_open;
        })
        .on_close(|s: &mut AppState| s.native_transfer.formal_sync.conflict_open = false)
        .on_choose(|s: &mut AppState, value, _| {
            s.native_transfer.formal_sync.conflict_open = false;
            s.native_transfer.profiles.sync_options.conflict_policy = match value {
                "skip" => SyncConflictPolicy::Skip,
                "force" => SyncConflictPolicy::Force,
                _ => SyncConflictPolicy::Abort,
            };
        })
        .build(kit(dark), layer)
        .h(36.0);
    dialogs::mount_enable_delete(state, dark, layer);
    card(dark)
        .key("data-sync-setup")
        .child(label(t("sync.optionsTitle"), dark).color(colors(dark).fg))
        .child(label(t("sync.optionsHint"), dark))
        .child(
            col()
                .gap(12.0)
                .padding(12.0)
                .border(1.0, colors(dark).edge)
                .radius(9.0)
                .child(
                    row()
                        .gap(12.0)
                        .center_y()
                        .flex_wrap()
                        .child(label(t("sync.optionsTitle").to_uppercase(), dark))
                        .child(controls),
                )
                .child(
                    row()
                        .gap(12.0)
                        .center_y()
                        .flex_wrap()
                        .child(label(t("sync.conflictPolicyLabel"), dark).w(84.0))
                        .child(dropdown.w(220.0)),
                )
                .child(label(t("sync.optionsHint"), dark)),
        )
        .children(warning.map(|warning| label(t(warning), dark).color(colors(dark).warning)))
}

const FILTERS: [(Option<Operation>, &str); 4] = [
    (None, "sync.filter.all"),
    (Some(Operation::Insert), "sync.filter.insert"),
    (Some(Operation::Update), "sync.filter.update"),
    (Some(Operation::Delete), "sync.filter.delete"),
];

fn execute(state: &mut AppState, _: &mut Tx) {
    state.start_formal_sync_execution();
}

pub(super) fn action_bar(state: &AppState, dark: bool) -> El {
    let native = &state.native_transfer;
    let form = &native.formal_sync;
    let read_only = native
        .target
        .catalog
        .as_ref()
        .is_some_and(|target| target.read_only);
    let c = colors(dark);
    let apply = !read_only
        && !form.busy()
        && form
            .preview
            .as_ref()
            .is_some_and(|review| review.apply_unavailable.is_none());
    row()
        .key("data-sync-preview-actions")
        .w_full()
        .min_h(60.0)
        .px(24.0)
        .gap(12.0)
        .center_y()
        .border_sides([1.0, 0.0, 0.0, 0.0], c.edge)
        .child(label(count("sync.selectedRows", form.selected.len()), dark))
        .children(if read_only {
            Some(label(t("sync.targetReadOnly"), dark).color(c.warning))
        } else if form
            .preview
            .as_ref()
            .is_some_and(|review| review.deletes > 0)
        {
            Some(label(t("sync.deleteWillApply"), dark).color(c.danger))
        } else {
            None
        })
        .child(row().grow(1.0))
        .children(form.applying().then(|| {
            nav_button(
                "data-sync-cancel-execution",
                t("common.cancel"),
                None,
                false,
                dark,
                (!form.cancel_requested).then_some(|state: &mut AppState, _: &mut Tx| {
                    state.cancel_formal_sync_execution()
                }),
            )
        }))
        .child(super::wizard_chrome::execute_button(
            "data-sync-execute",
            t("sync.execute"),
            Some(&crate::icons::ICON_PLAY),
            dark,
            apply.then_some(execute as fn(&mut AppState, &mut Tx)),
        ))
}

pub(super) fn preview(state: &AppState, dark: bool, height: f32, layer: &mut Vec<El>) -> El {
    let form = &state.native_transfer.formal_sync;
    let c = colors(dark);
    let mut panel = col()
        .key("data-sync-sql-preview")
        .w_full()
        .gap(12.0)
        .children(form.busy().then(|| {
            label(
                t(if form.cancel_requested {
                    "sync.cancellingExecution"
                } else if form.recomparing() {
                    "sync.recomparing"
                } else if form.applying() {
                    "sync.executing"
                } else {
                    "common.loading"
                }),
                dark,
            )
            .role("status")
        }));
    if let Some(preview) = &form.preview {
        let filter = form.sql_filter;
        let shows = |sql: &&String| matches_preview_filter(sql, filter);
        let copy_key = "data-sync-copy-sql";
        let copy = Button::new(t("common.copy"))
            .icon(&crate::icons::ICON_COPY)
            .variant(ButtonVariant::Outline)
            .control_size(ControlSize::Regular)
            .disabled(!preview.statements.iter().any(|sql| shows(&sql)))
            .on_press_tx(copy_preview_sql)
            .build(kit(dark))
            .key(copy_key)
            .h(30.0);
        let copy = crate::ui::dialog::focused_enter(copy, copy_key.to_owned(), copy_preview_sql);
        let actions = row()
            .gap(4.0)
            .w_full()
            .center_y()
            .flex_wrap()
            .child(label(t("sync.nativeSqlPreview"), dark).color(c.fg))
            .children(
                FILTERS
                    .into_iter()
                    .enumerate()
                    .map(|(index, (operation, caption))| {
                        Button::new(t(caption).to_uppercase())
                            .variant(if filter == operation {
                                ButtonVariant::Neutral
                            } else {
                                ButtonVariant::GhostMuted
                            })
                            .control_size(ControlSize::Regular)
                            .on_press(move |s: &mut AppState| {
                                s.native_transfer.formal_sync.sql_filter = operation
                            })
                            .build(kit(dark))
                            .key(format!("data-sync-sql-filter-{index}"))
                    }),
            )
            .child(row().grow(1.0))
            .child(nav_button(
                "data-sync-refresh-sql",
                t("sync.refreshPreview"),
                None,
                false,
                dark,
                (!form.busy()).then_some(|s: &mut AppState, _: &mut Tx| s.preview_formal_sync()),
            ))
            .child(copy);
        let statements = col()
            .key("data-sync-sql-preview-content")
            .w_full()
            .padding(12.0)
            .gap(6.0)
            .children(preview.statements.iter().filter(shows).map(|statement| {
                text(statement)
                    .font(TextStyle::new(12.0, 400.0).family(Family::Mono))
                    .color(c.fg)
                    .wrap()
            }));
        let scroll = col()
            .key("data-sync-sql-preview-scroll")
            .w_full()
            .h((height - 376.0).max(104.0))
            .scroll(rune::ScrollSpec {
                stick_bottom: false,
            })
            .child(statements);
        panel = panel
            .child(
                col()
                    .w_full()
                    .border(1.0, c.edge)
                    .border_layout()
                    .radius(8.0)
                    .child(actions)
                    .child(crate::data_grid::scrollbars::vertical_panel::<AppState>(
                        scroll,
                        "data-sync-sql-preview-scroll",
                        "data-sync-sql-preview-content",
                        kit(dark),
                    )),
            )
            .children(
                preview
                    .apply_unavailable
                    .as_deref()
                    .map(|reason| label(reason, dark).color(c.warning)),
            );
    }
    dialogs::mount_execute_delete(state, dark, layer);
    panel
}

fn matches_preview_filter(sql: &str, filter: Option<Operation>) -> bool {
    filter.is_none_or(|operation| {
        sql.split_ascii_whitespace()
            .next()
            .is_some_and(|verb| verb.eq_ignore_ascii_case(operation.as_str()))
    })
}

fn copy_preview_sql(state: &mut AppState, tx: &mut Tx) {
    let form = &state.native_transfer.formal_sync;
    if let Some(preview) = &form.preview {
        let statements = preview
            .statements
            .iter()
            .filter(|sql| matches_preview_filter(sql, form.sql_filter))
            .map(String::as_str)
            .collect::<Vec<_>>();
        tx.copy(statements.join(";\n"));
    }
}

pub(super) fn apply_job_status(state: &AppState, dark: bool) -> Option<El> {
    use crate::views::{
        data_sync::{
            DataSyncJobDetailsVm, DataSyncJobStatusPanel, DataSyncJobStatusPanelVm, DurableJobView,
        },
        JobCounter, JobProgress, JobState,
    };
    let native = &state.native_transfer;
    if native.tool != super::NativeTool::SyncPreview {
        return None;
    }
    let form = &native.formal_sync;
    if native.sync_jobs.is_empty() && native.sync_jobs_error.is_none() && form.active_job.is_none()
    {
        return None;
    }
    let durable_jobs = form
        .active_job
        .iter()
        .filter(|job| job.state.is_active())
        .chain(&native.sync_jobs)
        .filter_map(|receipt| {
            Some(DataSyncJobDetailsVm {
                job: DurableJobView {
                    job_id: receipt.id.clone(),
                    kind: receipt.kind.clone(),
                    state: JobState::from_str(receipt.state.as_str())?,
                    cancel_requested: receipt.cancel_requested,
                    progress: JobProgress {
                        committed: Some(JobCounter::Text(receipt.committed.to_string())),
                        ..Default::default()
                    },
                },
                recovery_verdict: None,
                domain_counters: Vec::new(),
            })
        })
        .collect();
    Some(
        DataSyncJobStatusPanel::<AppState>::new(DataSyncJobStatusPanelVm {
            durable_jobs,
            hydration_error: native.sync_jobs_error.clone(),
            cancelling_durable_job: form
                .active_job
                .as_ref()
                .filter(|_| form.cancel_requested)
                .map(|job| job.id.clone()),
            ..Default::default()
        })
        .on_cancel_job_tx(|state, id, tx| {
            if state
                .native_transfer
                .formal_sync
                .active_job
                .as_ref()
                .is_some_and(|job| job.id == id)
            {
                if state.native_transfer.formal_sync.comparing() {
                    state.cancel_formal_sync_comparison(tx);
                } else {
                    state.cancel_formal_sync_execution();
                }
            }
        })
        .build(dark),
    )
}

pub(super) fn result(state: &AppState, dark: bool) -> El {
    use crate::views::data_sync::{
        data_sync_result_step::{
            DataSyncExecutionOutcome as ResultOutcome, DataSyncExecutionResult, DataSyncResultStep,
        },
        mapping_view::CompareSummaryStats,
    };
    let result = state.native_transfer.formal_sync.result.as_ref();
    let initially_incompatible = state
        .native_transfer
        .formal_sync
        .comparison
        .as_ref()
        .map_or(&[][..], |comparison| comparison.incompatible.as_slice());
    let stats = result.map_or_else(
        || CompareSummaryStats {
            incompatible: initially_incompatible.len(),
            ..Default::default()
        },
        |result| result_summary_stats(result, initially_incompatible),
    );
    let execution = result.map(|result| {
        let outcome = match result.outcome {
            DataSyncExecutionOutcome::NotStarted => ResultOutcome::NotStarted,
            DataSyncExecutionOutcome::Committed => ResultOutcome::Committed,
            DataSyncExecutionOutcome::PartiallyApplied => ResultOutcome::PartiallyApplied,
            DataSyncExecutionOutcome::RolledBack => ResultOutcome::RolledBack,
            DataSyncExecutionOutcome::Unknown => ResultOutcome::Unknown,
        };
        let applied = usize::try_from(
            result
                .inserted
                .saturating_add(result.updated)
                .saturating_add(result.deleted),
        )
        .unwrap_or(usize::MAX);
        let rollback_reason = (result.outcome == DataSyncExecutionOutcome::RolledBack
            && result
                .job
                .as_ref()
                .is_some_and(|job| job.state.as_str() == "cancelled"))
        .then(|| "Data Sync apply job was cancelled.".to_owned());
        DataSyncExecutionResult {
            applied,
            rolled_back: result.outcome == DataSyncExecutionOutcome::RolledBack,
            rollback_reason,
            affected_rows: Some(applied),
            skipped: None,
            outcome: Some(outcome),
        }
    });

    row().w_full().justify_center().child(
        DataSyncResultStep::<AppState>::new(execution, stats)
            .explain_loading(state.native_transfer.sync_explanation.pending())
            .on_copy_report_tx(copy_result)
            .on_explain_diff(explanation::open)
            .on_re_compare_tx(|state, tx| {
                state.native_transfer.step = crate::native_transfer_state::MigrationStep::Objects;
                state.reset_formal_sync();
                tx.focus("native-sync-compare", true);
            })
            .build(dark)
            .max_w(624.0),
    )
}

fn result_label(outcome: DataSyncExecutionOutcome) -> &'static str {
    match outcome {
        DataSyncExecutionOutcome::Committed => "sync.executeDone",
        DataSyncExecutionOutcome::PartiallyApplied => "migration.verdict.partial",
        DataSyncExecutionOutcome::RolledBack => "sync.rolledBack",
        DataSyncExecutionOutcome::Unknown => "migration.verdict.uncertain",
        DataSyncExecutionOutcome::NotStarted => "migration.verdict.notExecuted",
    }
}

fn copy_result(state: &mut AppState, tx: &mut Tx) {
    if let Some(result) = &state.native_transfer.formal_sync.result {
        let key = result_label(result.outcome);
        let mut lines = vec![t(key).to_owned()];
        let initially_incompatible = state
            .native_transfer
            .formal_sync
            .comparison
            .as_ref()
            .map_or(&[][..], |comparison| comparison.incompatible.as_slice());
        lines.extend(result_counts(result, initially_incompatible));
        tx.copy(lines.join("\n"));
    }
}

fn result_counts(
    result: &datazen_ui_api::native_data_sync::ApplyResult,
    initially_incompatible: &[datazen_ui_api::native_data_sync::TablePair],
) -> Vec<String> {
    if result.remaining.is_none() {
        let committed = result
            .job
            .as_ref()
            .map_or(result.inserted + result.updated + result.deleted, |job| {
                job.committed
            });
        return vec![format!(
            "{}: {committed}",
            t("migration.verdict.committedRows")
        )];
    }
    let stats = result_summary_stats(result, initially_incompatible);
    let mut counts = vec![
        t("sync.compareSummaryTitle").to_uppercase(),
        count("sync.summaryInserts", stats.inserts),
        count("sync.summaryUpdates", stats.updates),
        count("sync.summaryDeletes", stats.deletes),
        count("sync.summaryUnchanged", stats.unchanged_tables),
    ];
    if stats.incompatible > 0 {
        counts.push(count("sync.summaryIncompatible", stats.incompatible));
    }
    counts
}

fn result_summary_stats(
    result: &datazen_ui_api::native_data_sync::ApplyResult,
    initially_incompatible: &[datazen_ui_api::native_data_sync::TablePair],
) -> crate::views::data_sync::mapping_view::CompareSummaryStats {
    use crate::views::data_sync::mapping_view::CompareSummaryStats;

    let mut incompatible = initially_incompatible.to_vec();
    let Some(remaining) = &result.remaining else {
        return CompareSummaryStats {
            incompatible: incompatible.len(),
            ..Default::default()
        };
    };
    let mut stats = CompareSummaryStats::default();
    for pair in &remaining.incompatible {
        if !incompatible.contains(pair) {
            incompatible.push(pair.clone());
        }
    }
    stats.incompatible = incompatible.len();
    for table in &remaining.tables {
        stats.inserts += table.inserts;
        stats.updates += table.updates;
        stats.deletes += table.deletes;
        if table.inserts == 0 && table.updates == 0 && table.deletes == 0 {
            stats.unchanged_tables += 1;
        }
    }
    stats
}

fn count(key: &str, value: impl ToString) -> String {
    t(key).replace("{count}", &value.to_string())
}

fn label(message: impl Into<String>, dark: bool) -> El {
    text(message.into())
        .font(TextStyle::new(12.0, 400.0).lh(16.0))
        .color(colors(dark).fg_muted)
        .wrap()
}
