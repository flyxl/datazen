use crate::ui::prelude::*;
use std::collections::HashMap;

use datazen_ui_api::native_schema_deploy::{DeployStatus, Risk};
use rune::{col, row, text, tok::Family, El, ScrollSpec, TextStyle, Tx};

use crate::{
    commands::schema_diff::wire::{
        PlanStatementVm, RollbackCompletenessVm, SchemaDiffPlanVm, StatementRiskVm,
    },
    components::schema::schema_diff_panel::{SchemaDiffPanel, TableSchemaDiffVm},
    i18n::t,
    icons::ICON_COPY,
    native_transfer_state::MigrationStep,
    state_def::AppState,
    ui::{
        field::TextField,
        kit::kit,
        select::Select,
        spinner::{Spinner, SpinnerSize},
        theme::colors,
        toggle::Checkbox,
    },
    views::schema_diff::{
        schema_diff_plan_panel::SchemaDiffPlanPanel,
        schema_diff_table_list_panel::SchemaDiffTableListPanel,
        schema_diff_table_names::TablePickOriginVm,
    },
};

use super::{
    wizard_chrome::{card, nav_button, outline_button},
    wizard_profiles::distinct_labels,
};

fn diff_group<T: Into<String>>(
    dark: bool,
    label: &str,
    ink: rune::Color,
    rows: impl ExactSizeIterator<Item = T>,
) -> Option<El> {
    if rows.len() == 0 {
        return None;
    }
    let style = TextStyle::new(11.0, 400.0).family(Family::Mono);
    let fg = colors(dark).fg;
    Some(
        col()
            .gap(4.0)
            .min_w(0.0)
            .child(note(t(label), dark).color(ink))
            .children(
                rows.map(|entry| crate::ui::typography::styled_text(entry, style, fg).wrap()),
            ),
    )
}

pub(super) fn compare(state: &AppState, dark: bool, height: f32, narrow: bool) -> El {
    let c = colors(dark);
    let native = &state.native_transfer;
    let table = native.schema_tables.active.as_deref();
    let picks = native.selected_schema_tables();
    let names: Vec<_> = picks.iter().map(|pick| pick.name.clone()).collect();
    let mut differences: HashMap<_, _> = picks
        .iter()
        .filter(|pick| pick.origin == TablePickOriginVm::TargetOnly)
        .map(|pick| (pick.name.clone(), true))
        .collect();
    for (name, diff) in &native.schema_tables.results {
        let different = super::has_schema_changes(diff) || !diff.unresolved.is_empty();
        differences.insert(name.clone(), different);
    }
    let table_list = SchemaDiffTableListPanel::<AppState>::new(&names, table)
        .table_has_diff(Some(&differences))
        .width(if narrow { 150.0 } else { 200.0 })
        .on_select(|state, name| state.native_transfer.schema_tables.active = Some(name))
        .build(dark);
    let active_diff = table.and_then(|name| native.schema_tables.results.get(name));
    let active_target_only = picks.iter().any(|pick| {
        Some(pick.name.as_str()) == table && pick.origin == TablePickOriginVm::TargetOnly
    });
    let copy = crate::ui::button::regular(t("schemaDiff.copySummary"), ButtonVariant::Outline)
        .icon(&ICON_COPY)
        .disabled(native.comparing_schema || picks.is_empty())
        .on_press(|s: &mut AppState, tx: &mut rune::Tx| {
            let native = &s.native_transfer;
            let summaries: Vec<_> =
                native
                    .selected_schema_tables()
                    .into_iter()
                    .filter_map(|pick| {
                        let mut lines = vec![format!("-- Schema diff: {}", pick.name)];
                        if pick.origin == TablePickOriginVm::TargetOnly {
                            lines.push(t("schemaDiff.targetOnlyDetail").to_owned());
                        } else {
                            let diff = native.schema_tables.results.get(&pick.name)?;
                            lines.extend(
                                diff.missing_on_target
                                    .iter()
                                    .map(|name| format!("+ {name}")),
                            );
                            lines.extend(
                                diff.extra_on_target.iter().map(|name| format!("- {name}")),
                            );
                            lines.extend(diff.changed.iter().map(|(name, aspects)| {
                                format!("~ {name}: {}", aspects.join(", "))
                            }));
                            if let Some(objects) = &diff.objects {
                                for section in [&objects.checks, &objects.indexes] {
                                    lines.extend(section.expected_on_target.iter().map(
                                        |(name, definition)| format!("+ {name}: {definition}"),
                                    ));
                                    lines.extend(section.unexpected_on_target.iter().map(
                                        |(name, definition)| format!("- {name}: {definition}"),
                                    ));
                                }
                            }
                            lines.extend(diff.unresolved.iter().cloned());
                            if lines.len() == 1 {
                                lines.push(format!("({})", t("schemaDiff.identical")));
                            }
                        }
                        Some(lines.join("\n"))
                    })
                    .collect();
            if !summaries.is_empty() {
                tx.copy(summaries.join("\n\n"));
            }
        })
        .build_keyed(kit(dark), "schema-diff-copy-summary")
        .h(28.0);
    let mut details = col()
        .key("schema-diff-detail-panel")
        .w(0.0)
        .flex_width()
        .gap(12.0)
        .padding(16.0)
        .scroll(ScrollSpec::default())
        .child(
            row()
                .w_full()
                .center_y()
                .justify_between()
                .gap(8.0)
                .child(
                    text(table.unwrap_or_default())
                        .font(TextStyle::new(14.0, 500.0).family(Family::Mono))
                        .color(c.fg)
                        .flex_width()
                        .truncate(),
                )
                .child(copy),
        );
    if active_target_only {
        details = details.child(
            SchemaDiffPanel::new(TableSchemaDiffVm {
                table: table.unwrap_or_default().to_owned(),
                target_only: true,
                ..Default::default()
            })
            .build(dark),
        );
    } else if let Some(diff) = active_diff {
        for (label, ink, rows) in [
            (
                "schemaDiff.missingOnTarget",
                c.success,
                &diff.missing_on_target,
            ),
            ("schemaDiff.extraOnTarget", c.danger, &diff.extra_on_target),
        ] {
            details = details.children(diff_group(dark, label, ink, rows.iter()));
        }
        let changed = diff
            .changed
            .iter()
            .map(|(name, aspects)| format!("{name} ({})", aspects.join(", ")));
        details = details.children(diff_group(
            dark,
            "schemaDiff.changedColumn",
            c.warning,
            changed,
        ));
        if let Some(objects) = &diff.objects {
            for (missing, extra, section) in [
                (
                    "schemaDiff.checkMissing",
                    "schemaDiff.checkExtra",
                    &objects.checks,
                ),
                (
                    "schemaDiff.indexMissing",
                    "schemaDiff.indexExtra",
                    &objects.indexes,
                ),
            ] {
                for (label, ink, entries) in [
                    (missing, c.success, &section.expected_on_target),
                    (extra, c.danger, &section.unexpected_on_target),
                ] {
                    let rows = entries
                        .iter()
                        .map(|(name, definition)| format!("{name} ({definition})"));
                    details = details.children(diff_group(dark, label, ink, rows));
                }
            }
        }
        details = details.children(
            diff.unresolved
                .iter()
                .map(|error| note(error, dark).color(c.warning)),
        );
        if !differences
            .get(table.unwrap_or_default())
            .copied()
            .unwrap_or(false)
        {
            details = details.child(
                note(t("schemaDiff.schemaIdentical"), dark)
                    .key("native-schema-equal")
                    .color(c.success),
            );
        }
    } else {
        details = details
            .children(
                native
                    .comparing_schema
                    .then(|| note(t("common.loading"), dark).role("status")),
            )
            .children(
                native
                    .schema_error
                    .as_deref()
                    .map(|error| note(error, dark).color(c.danger).role("status")),
            );
    }
    layout::flexible_row("schema-diff-compare-row")
        .h(height.max(170.0))
        .radius(12.0)
        .border(1.0, c.edge)
        .border_layout()
        .child(table_list)
        .child(col().key("schema-diff-table-list-resizer").w(4.0).h_full())
        .child(details)
}

pub(super) fn plan(state: &AppState, dark: bool, height: f32, layer: &mut Vec<El>) -> El {
    let native = &state.native_transfer;
    let form = &native.schema_deployment;
    let options = &native.profiles.schema_options;
    let plan = form
        .review
        .as_ref()
        .map(|review| reviewed_plan_vm(state, review));
    let actions = plan_actions(state, dark, height, layer);
    let k = kit(dark);
    let mut panels = layout::flexible_column("schema-diff-plan-step")
        .flex_height()
        .gap(12.0);
    if form.busy() && plan.is_none() {
        panels = panels.child(
            layout::control_group("schema-diff-plan-generating", 6.0)
                .child(
                    Spinner::new("schema-diff-plan-spinner")
                        .size(SpinnerSize::Lg)
                        .build(dark),
                )
                .child(
                    k.muted_text(
                        t("schemaDiff.generating").to_owned(),
                        TextStyle::new(10.5, 400.0),
                    )
                    .key("schema-diff-plan-generating-text"),
                ),
        );
    }
    // The wizard owns the step, so only the reviewed plan is rendered here.
    // Preserve the hidden-tab border line and exact scrolling inset.
    let review = plan.as_ref().map_or_else(
        || {
            layout::full_column("schema-diff-right-panel-empty")
                .min_h(96.0)
                .grow(1.0)
                .center()
                .child(
                    k.muted_text(
                        t("schemaDiff.generatePlan").to_owned(),
                        TextStyle::new(10.5, 400.0),
                    )
                    .key("schema-diff-right-panel-empty-text"),
                )
        },
        |plan| {
            SchemaDiffPlanPanel::<AppState>::new(
                plan,
                options.allow_destructive,
                options.include_indexes,
            )
            .regenerating(form.busy())
            .on_allow_destructive(|s| {
                let options = &mut s.native_transfer.profiles.schema_options;
                options.allow_destructive = !options.allow_destructive;
            })
            .on_include_indexes(|s| {
                let options = &mut s.native_transfer.profiles.schema_options;
                options.include_indexes = !options.include_indexes;
            })
            .on_regenerate(|s| s.prepare_schema_plan())
            .build(dark)
        },
    );
    panels = panels.child(actions).child(
        col()
            .key("schema-diff-right-panel")
            .min_w(0.0)
            .min_h(0.0)
            .grow(1.4)
            .fill(k.c.surface_base)
            .child(
                layout::full_row("schema-diff-right-panel-header")
                    .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base),
            )
            .child(
                layout::vertical_pane("schema-diff-right-panel-body")
                    .w_full()
                    .px(17.0)
                    .py(18.0)
                    .scroll(ScrollSpec::default())
                    .child(layout::full_column("schema-diff-plan-panel").child(review)),
            )
            .border(1.0, k.c.border_base),
    );
    layout::full_column("schema-diff-plan-root")
        .h((height - 279.0).max(0.0))
        .min_h(0.0)
        .child(panels)
        .children(error(state, dark))
}

fn reviewed_plan_vm(
    state: &AppState,
    review: &datazen_ui_api::native_schema_deploy::ReviewedPlan,
) -> SchemaDiffPlanVm {
    let native = &state.native_transfer;
    let engines = state.desktop.native_migration_engines();
    let dialect = |endpoint: &crate::native_transfer_state::EndpointState| {
        let scope = endpoint.catalog.as_ref().and_then(|c| c.sql_scope.as_ref());
        engines.engine(scope).to_owned()
    };
    let source_dialect = dialect(&native.source);
    let target_dialect = dialect(&native.target);
    let tables: Vec<_> = native
        .selected_schema_tables()
        .into_iter()
        .map(|pick| pick.name)
        .collect();
    let mut warnings = review.warnings.clone();
    // The native deploy adapter exposes requirements as messages. Preserve
    // them as warnings until it exposes the structured React requirement DTO.
    warnings.extend(review.requirements.iter().cloned());
    let missing_rollbacks: Vec<_> = review
        .statements
        .iter()
        .filter(|statement| statement.rollback_sql.is_none())
        .map(|statement| statement.summary.clone())
        .collect();
    let rollback_missing = if review.rollback_complete {
        Vec::new()
    } else if missing_rollbacks.is_empty() {
        vec![t("schemaDiff.rollback.none").to_owned()]
    } else {
        missing_rollbacks
    };

    SchemaDiffPlanVm {
        table: tables.first().cloned().unwrap_or_default(),
        tables,
        source_dialect: source_dialect.clone(),
        target_dialect: target_dialect.clone(),
        same_dialect: source_dialect == target_dialect,
        statements: review
            .statements
            .iter()
            .map(|statement| PlanStatementVm {
                sql: statement.sql.clone(),
                risk: match statement.risk {
                    Risk::Additive => StatementRiskVm::Additive,
                    Risk::Rewrite => StatementRiskVm::Rewrite,
                    Risk::Destructive => StatementRiskVm::Destructive,
                },
                rollback_sql: statement.rollback_sql.clone(),
                summary: statement.summary.clone(),
                requires_transaction: Some(statement.requires_transaction),
            })
            .collect(),
        warnings,
        rollback_completeness: RollbackCompletenessVm {
            complete: review.rollback_complete,
            missing: rollback_missing,
        },
        ..SchemaDiffPlanVm::default()
    }
}

fn plan_actions(state: &AppState, dark: bool, height: f32, layer: &mut Vec<El>) -> El {
    let native = &state.native_transfer;
    let ready = !native.profiles.busy() && !native.busy();
    let profiles = &native.profiles;
    let copied = crate::ui::button::extra_large(t("common.copySql"), ButtonVariant::Outline)
        .icon(&ICON_COPY)
        .disabled(native.schema_deployment.review.is_none())
        .on_press(|s: &mut AppState, tx: &mut rune::Tx| {
            if let Some(review) = &s.native_transfer.schema_deployment.review {
                tx.copy(
                    review
                        .statements
                        .iter()
                        .map(|statement| statement.sql.as_str())
                        .collect::<Vec<_>>()
                        .join(";\n"),
                );
            }
        })
        .build_keyed(kit(dark), "schema-diff-copy-sql")
        .h(36.0);
    let names = distinct_labels(
        profiles.rows.iter().map(|row| row.name.as_str()).collect(),
        None,
    );
    let ids: Vec<_> = profiles
        .rows
        .iter()
        .map(|row| row.revision.id.as_str())
        .collect();
    let selection = profiles
        .selected
        .as_ref()
        .and_then(|item| ids.iter().position(|id| *id == item.id));
    let select = Select::new("schema-diff-profile-select", &names)
        .values(&ids)
        .current(selection.map(|index| names[index].as_str()))
        .placeholder(t("schemaDiff.profileSelect"))
        .disabled(!ready || ids.is_empty())
        .open(profiles.picker)
        .on_toggle(|s: &mut AppState| {
            s.native_transfer.profiles.picker = !s.native_transfer.profiles.picker
        })
        .on_close(|s: &mut AppState| s.native_transfer.profiles.picker = false)
        .on_choose(|s: &mut AppState, id, _| {
            let form = &mut s.native_transfer.profiles;
            form.selected = form
                .rows
                .iter()
                .find(|row| row.revision.id == id)
                .map(|row| row.revision.clone());
            form.picker = false;
        })
        .build(kit(dark), layer)
        .w(144.0)
        .h(36.0);
    layout::stack("schema-diff-plan-actions", 8.0)
        .child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .flex_wrap()
                .children(native.schema_deployment.review.as_ref().map(|_| copied))
                .child(select)
                .children(native.schema_deployment.review.is_none().then(|| {
                    nav_button(
                        "schema-diff-generate-plan",
                        t("schemaDiff.generatePlan"),
                        None,
                        false,
                        dark,
                        ready.then_some(
                            (|s: &mut AppState, _: &mut Tx| s.prepare_schema_plan())
                                as fn(&mut AppState, &mut Tx),
                        ),
                    )
                }))
                .child(outline_button(
                    "schema-diff-profile-load",
                    t("schemaDiff.profileLoad"),
                    dark,
                    (ready && selection.is_some()).then_some(
                        (|s: &mut AppState, _: &mut Tx| s.load_migration_profile())
                            as fn(&mut AppState, &mut Tx),
                    ),
                ))
                .child(outline_button(
                    "schema-diff-profile-save",
                    t("schemaDiff.profileSave"),
                    dark,
                    ready.then_some(AppState::open_schema_profile as fn(&mut AppState, &mut Tx)),
                ))
                .child(nav_button(
                    "schema-diff-profile-delete",
                    t("schemaDiff.profileDelete"),
                    None,
                    false,
                    dark,
                    (ready && selection.is_some()).then_some(
                        AppState::delete_migration_profile as fn(&mut AppState, &mut Tx),
                    ),
                ))
                .children(super::wizard_schema_config::buttons(
                    state, dark, height, layer,
                )),
        )
        .children(super::wizard_schema_config::export_error(state, dark))
}

pub(super) fn deploy(state: &AppState, dark: bool, height: f32) -> El {
    let c = colors(dark);
    let native = &state.native_transfer;
    let form = &native.schema_deployment;
    let mut panel = schema_panel(dark)
        .key("schema-diff-deploy-panel")
        .max_w(624.0)
        .min_h((height - 278.0).max(180.0));
    if let Some(review) = &form.review {
        let tables: Vec<_> = native
            .selected_schema_tables()
            .into_iter()
            .map(|pick| pick.target_name.unwrap_or(pick.name))
            .collect();
        let tables = if tables.is_empty() {
            "—".into()
        } else {
            tables.join(", ")
        };
        let target = native
            .target
            .active
            .as_ref()
            .and_then(|choice| state.visible_profile(&choice.connection_id));
        if let Some(target) = target {
            let summary = format!(
                "{}: {} ({})\n{}: {tables}\n{}: {}",
                t("sync.target"),
                target.name,
                target.engine,
                t("schemaDiff.tables"),
                t("schemaDiff.statements"),
                review.statements.len(),
            );
            panel = panel.child(
                card(dark).radius(4.0).padding(12.0).child(
                    text(summary)
                        .font(crate::ui::typography::SMALL.family(Family::Mono))
                        .color(c.fg)
                        .wrap(),
                ),
            );
        }
        let required = review
            .statements
            .iter()
            .any(|statement| statement.requires_transaction);
        let label = if required {
            format!(
                "{} ({})",
                t("schemaDiff.useTransaction"),
                t("schemaDiff.transactionRequired")
            )
        } else if !review.transactional {
            format!(
                "{} ({})",
                t("schemaDiff.useTransaction"),
                t("schemaDiff.txUnsupported")
            )
        } else {
            t("schemaDiff.useTransaction").into()
        };
        panel = panel
            .child(
                Checkbox::new(
                    "schema-diff-use-transaction",
                    review.transactional && (required || !form.without_transaction),
                )
                .label(label)
                .disabled(required || !review.transactional || form.busy() || form.result.is_some())
                .on_toggle(|s: &mut AppState| {
                    let form = &mut s.native_transfer.schema_deployment;
                    form.without_transaction = !form.without_transaction;
                })
                .build(kit(dark)),
            )
            .child(
                Checkbox::new(
                    "schema-diff-require-rollback",
                    native.profiles.schema_options.require_rollback,
                )
                .label(t("schemaDiff.requireRollback"))
                .disabled(form.busy())
                .on_toggle(|s: &mut AppState| {
                    let options = &mut s.native_transfer.profiles.schema_options;
                    options.require_rollback = !options.require_rollback;
                })
                .build(kit(dark)),
            );
        if form.destructive() {
            panel = panel.child(
                TextField::standard("schema-diff-confirm-text", &form.confirmation)
                    .height(36.0)
                    .pad_x(10.0)
                    .label("DEPLOY")
                    .placeholder("DEPLOY")
                    .on_edit(|s: &mut AppState| {
                        &mut s.native_transfer.schema_deployment.confirmation
                    })
                    .build(dark),
            );
        }
    }
    if let Some(result) = &form.result {
        panel = panel.child(
            card(dark)
                .padding(12.0)
                .radius(4.0)
                .gap(2.0)
                .key("schema-diff-deploy-result")
                .role("status")
                .child(
                    note(
                        &format!(
                            "{}: {}",
                            t("schemaDiff.deployStatus"),
                            result_status(result.status)
                        ),
                        dark,
                    )
                    .color(c.fg),
                )
                .child(note(&result_count(result), dark))
                .children(
                    result
                        .error
                        .as_deref()
                        .map(|error| note(error, dark).color(c.danger)),
                ),
        );
    }
    col()
        .w_full()
        .items_center()
        .child(panel.children(error(state, dark)))
}

pub(super) fn job_status(state: &AppState, step: MigrationStep, dark: bool) -> Option<El> {
    let form = &state.native_transfer.schema_deployment;
    let c = colors(dark);
    let (label, status) = match step {
        MigrationStep::Plan | MigrationStep::Deploy if form.busy() => (
            if step == MigrationStep::Plan {
                "schemaDiff.prepareJob"
            } else {
                "schemaDiff.applyJob"
            },
            "schemaDiff.jobRunning",
        ),
        MigrationStep::Plan | MigrationStep::Deploy if form.result.is_some() => (
            "schemaDiff.applyJob",
            if form
                .result
                .as_ref()
                .is_some_and(|result| result.status == DeployStatus::Committed)
            {
                "schemaDiff.jobSucceeded"
            } else {
                "schemaDiff.jobFailed"
            },
        ),
        MigrationStep::Plan | MigrationStep::Deploy if form.review.is_some() => {
            ("schemaDiff.prepareJob", "schemaDiff.jobSucceeded")
        }
        _ => return None,
    };
    let stage = if label == "schemaDiff.prepareJob" {
        "prepare"
    } else {
        "apply"
    };
    Some(
        layout::full_column("schema-diff-job-status")
            .px(24.0)
            .fill(c.surface_alt)
            .border_sides([0.0, 0.0, 1.0, 0.0], c.edge)
            .border_layout()
            .child(
                row()
                    .min_h(40.0)
                    .center_y()
                    .gap(12.0)
                    .child(note(&format!("{}: {}", t(label), t(status)), dark).color(c.fg))
                    .child(
                        note(stage, dark)
                            .key("schema-diff-job-status-stage")
                            .color(c.fg_muted),
                    ),
            )
            .children(form.result.as_ref().map(|result| {
                row()
                    .min_h(34.0)
                    .center_y()
                    .gap(12.0)
                    .border_sides([1.0, 0.0, 0.0, 0.0], c.edge)
                    .child(
                        note(
                            &format!(
                                "{}: {}",
                                t("schemaDiff.lastApplyReport"),
                                result_status(result.status)
                            ),
                            dark,
                        )
                        .color(c.fg),
                    )
                    .child(note(&result_count(result), dark))
            })),
    )
}

fn schema_panel(dark: bool) -> El {
    let c = colors(dark);
    col()
        .fit_width()
        .gap(12.0)
        .padding(16.0)
        .border(1.0, c.edge)
        .border_layout()
        .fill(c.surface)
}

fn result_status(status: DeployStatus) -> &'static str {
    match status {
        DeployStatus::Committed => "committed",
        DeployStatus::RolledBack => "rolled_back",
        DeployStatus::Failed => "failed",
        DeployStatus::Unknown => "unknown",
    }
}

fn result_count(result: &datazen_ui_api::native_schema_deploy::DeployResult) -> String {
    format!(
        "{}/{} {}",
        result.executed_count,
        result.statement_count,
        t("schemaDiff.executed")
    )
}

fn error(state: &AppState, dark: bool) -> Option<El> {
    state
        .native_transfer
        .schema_deployment
        .error
        .as_deref()
        .map(|message| {
            note(message, dark)
                .key("schema-diff-plan-error")
                .color(colors(dark).danger)
                .role("status")
        })
}

fn note(message: &str, dark: bool) -> El {
    text(message)
        .font(crate::ui::typography::SMALL)
        .color(colors(dark).fg_muted)
        .wrap()
}
