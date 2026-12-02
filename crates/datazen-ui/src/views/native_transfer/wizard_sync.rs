use datazen_ui_api::DataSyncExecutionOutcome;
mod compare;
mod explanation;
pub(super) use compare::compare;
pub(super) use explanation::mount_explanation;

use datazen_ui_api::native_data_sync::Operation;
use datazen_ui_api::native_migration_profiles::{SyncConflictPolicy, SyncOptions};
use rune::{El, TextStyle, Tx, col, row, text, tok::Family};
use rune_kit::{Button, ButtonVariant, ControlSize};

use crate::{
    i18n::t,
    state_def::AppState,
    ui::{dialog::Dialog, kit::kit, select::Select, theme::colors, toggle::Checkbox},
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
    fn close(s: &mut AppState, tx: &mut Tx) {
        s.native_transfer.formal_sync.enable_delete_open = false;
        tx.focus("data-sync-delete", true);
    }
    Dialog::new(
        "data-sync-enable-delete-dialog",
        t("sync.deleteConfirmTitle"),
    )
    .open(state.native_transfer.formal_sync.enable_delete_open)
    .fit()
    .child(label(t("sync.deleteConfirmBody"), dark))
    .footer(nav_button(
        "data-sync-enable-delete-cancel",
        t("common.cancel"),
        None,
        false,
        dark,
        Some(close),
    ))
    .footer(nav_button(
        "data-sync-enable-delete-confirm",
        t("sync.enableDelete"),
        None,
        true,
        dark,
        Some(|s, tx| {
            s.native_transfer.profiles.sync_options.delete = true;
            close(s, tx);
        }),
    ))
    .on_close_tx_with_focused_enter(close)
    .build(kit(dark), layer);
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

pub(super) fn execute(state: &mut AppState, _: &mut Tx) {
    let form = &mut state.native_transfer.formal_sync;
    let Some(preview) = &form.preview else { return };
    if preview.apply_unavailable.is_some() {
        return;
    }
    if preview.deletes > 0 {
        form.confirm_execute_open = true;
    } else {
        state.apply_formal_sync();
    }
}

pub(super) fn action_bar(state: &AppState, dark: bool) -> El {
    let form = &state.native_transfer.formal_sync;
    let c = colors(dark);
    let apply = !form.busy()
        && form
            .preview
            .as_ref()
            .is_some_and(|review| review.apply_unavailable.is_none());
    row()
        .key("data-sync-preview-actions")
        .w_full()
        .min_h(48.0)
        .px(24.0)
        .gap(8.0)
        .center_y()
        .border_sides([1.0, 0.0, 0.0, 0.0], c.edge)
        .child(
            label(count("sync.selectedRows", form.selected.len()), dark)
                .w(0.0)
                .grow(1.0)
                .truncate(),
        )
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
            .h((height - 342.0).max(104.0))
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
        fn close(state: &mut AppState, tx: &mut Tx) {
            state.native_transfer.formal_sync.confirm_execute_open = false;
            tx.focus("data-sync-execute", true);
        }
        Dialog::new(
            "data-sync-execute-delete-dialog",
            t("sync.executeDeleteTitle"),
        )
        .open(form.confirm_execute_open)
        .fit()
        .child(label(t("sync.executeDeleteBody"), dark))
        .footer(nav_button(
            "data-sync-execute-delete-cancel",
            t("common.cancel"),
            None,
            false,
            dark,
            Some(close),
        ))
        .footer(super::wizard_chrome::execute_button(
            "data-sync-execute-delete-confirm",
            t("sync.execute"),
            Some(&crate::icons::ICON_PLAY),
            dark,
            Some(|state, tx| {
                close(state, tx);
                state.native_transfer.formal_sync.confirm_delete = true;
                state.apply_formal_sync();
            }),
        ))
        .on_close_tx_with_focused_enter(close)
        .build(kit(dark), layer);
    }
    panel.children(error(state, dark))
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

pub(super) fn result(state: &AppState, dark: bool) -> El {
    let c = colors(dark);
    let mut panel = col()
        .gap(12.0)
        .w_full()
        .key("data-sync-execution-result")
        .children(error(state, dark));
    if let Some(result) = &state.native_transfer.formal_sync.result {
        let key = result_label(result.outcome);
        let ink = match result.outcome {
            DataSyncExecutionOutcome::Committed => c.success,
            DataSyncExecutionOutcome::PartiallyApplied | DataSyncExecutionOutcome::RolledBack => {
                c.warning
            }
            DataSyncExecutionOutcome::Unknown | DataSyncExecutionOutcome::NotStarted => c.danger,
        };
        let verdict = row()
            .center_y()
            .justify_between()
            .flex_wrap()
            .gap(8.0)
            .child(label(t(key), dark).color(ink).role("status"))
            .child(nav_button(
                "data-sync-recompare",
                t("sync.reCompare"),
                None,
                false,
                dark,
                Some(|s, tx| {
                    s.native_transfer.step = crate::native_transfer_state::MigrationStep::Objects;
                    s.reset_formal_sync();
                    tx.focus("native-sync-compare", true);
                }),
            ));
        panel = panel
            .child(verdict)
            .children(result.message.as_deref().map(|detail| label(detail, dark)))
            .child(
                card(dark).child(
                    row()
                        .gap(12.0)
                        .center_y()
                        .flex_wrap()
                        .child(
                            label(t("sync.compareSummaryTitle").to_uppercase(), dark).color(c.fg),
                        )
                        .child(
                            label(count("sync.summaryInserts", result.inserted), dark)
                                .color(c.success),
                        )
                        .child(
                            label(count("sync.summaryUpdates", result.updated), dark)
                                .color(c.accent),
                        )
                        .child(
                            label(count("sync.summaryDeletes", result.deleted), dark)
                                .color(c.danger),
                        )
                        .child(nav_button(
                            "data-sync-copy-result",
                            t("sync.copyReport"),
                            None,
                            false,
                            dark,
                            Some(copy_result),
                        ))
                        .child(explanation::button(state, dark)),
                ),
            );
    }
    panel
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
        tx.copy(
            [
                t(key).to_owned(),
                count("sync.summaryInserts", result.inserted),
                count("sync.summaryUpdates", result.updated),
                count("sync.summaryDeletes", result.deleted),
            ]
            .join("\n"),
        );
    }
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

fn error(state: &AppState, dark: bool) -> Option<El> {
    state
        .native_transfer
        .formal_sync
        .error
        .as_deref()
        .map(|error| {
            label(error, dark)
                .color(colors(dark).danger)
                .key("data-sync-port-error")
                .role("status")
        })
}
