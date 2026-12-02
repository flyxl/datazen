use std::collections::HashMap;

use datazen_ui_api::native_schema_deploy::{DeployStatus, Risk};
use rune::{El, ScrollSpec, TextStyle, Tx, col, row, text, tok::Family};
use rune_kit::{Button, ButtonVariant, ControlSize};

use crate::{
    components::schema::schema_diff_panel::{SchemaDiffPanel, TableSchemaDiffVm},
    i18n::t,
    icons::ICON_COPY,
    native_transfer_state::MigrationStep,
    state_def::AppState,
    ui::{
        dialog::Dialog, field::TextField, kit::kit, select::Select, theme::colors, toggle::Checkbox,
    },
    views::schema_diff::{
        schema_diff_table_list_panel::SchemaDiffTableListPanel,
        schema_diff_table_names::TablePickOriginVm,
    },
};

use super::{wizard::card, wizard_chrome::nav_button, wizard_profiles::distinct_labels};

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
        let different = !diff.missing_on_target.is_empty()
            || !diff.extra_on_target.is_empty()
            || !diff.changed.is_empty()
            || !diff.unresolved.is_empty()
            || diff.objects.as_ref().is_some_and(|objects| {
                [&objects.checks, &objects.indexes].iter().any(|section| {
                    !section.expected_on_target.is_empty()
                        || !section.unexpected_on_target.is_empty()
                })
            });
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
    let copy = Button::new(t("schemaDiff.copySummary"))
        .icon(&ICON_COPY)
        .variant(ButtonVariant::Outline)
        .control_size(ControlSize::Regular)
        .disabled(native.comparing_schema || picks.is_empty())
        .on_press_tx(|s: &mut AppState, tx| {
            let native = &s.native_transfer;
            let summaries: Vec<_> = native
                .selected_schema_tables()
                .into_iter()
                .filter_map(|pick| {
                    let mut lines = vec![format!("-- Schema diff: {}", pick.name)];
                    if pick.origin == TablePickOriginVm::TargetOnly {
                        lines.push(t("schemaDiff.targetOnlyDetail").to_owned());
                    } else {
                        let diff = native.schema_tables.results.get(&pick.name)?;
                        lines.extend(diff.missing_on_target.iter().map(|name| format!("+ {name}")));
                        lines.extend(diff.extra_on_target.iter().map(|name| format!("- {name}")));
                        lines.extend(diff.changed.iter().map(|(name, aspects)| {
                            format!("~ {name}: {}", aspects.join(", "))
                        }));
                        if let Some(objects) = &diff.objects {
                            for section in [&objects.checks, &objects.indexes] {
                                lines.extend(section.expected_on_target.iter().map(|(name, definition)| {
                                    format!("+ {name}: {definition}")
                                }));
                                lines.extend(section.unexpected_on_target.iter().map(|(name, definition)| {
                                    format!("- {name}: {definition}")
                                }));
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
        .build(kit(dark))
        .key("schema-diff-copy-summary")
        .h(28.0);
    let mut details = col()
        .key("schema-diff-detail-panel")
        .w(0.0)
        .grow(1.0)
        .min_w(0.0)
        .gap(12.0)
        .padding(16.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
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
                        .grow(1.0)
                        .min_w(0.0)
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
            }).build(dark),
        );
    } else if let Some(diff) = active_diff {
        let mut groups: Vec<(&str, rune::Color, Vec<String>)> = vec![
            (
                "schemaDiff.missingOnTarget",
                c.success,
                diff.missing_on_target.clone(),
            ),
            (
                "schemaDiff.extraOnTarget",
                c.danger,
                diff.extra_on_target.clone(),
            ),
            (
                "schemaDiff.changedColumn",
                c.warning,
                diff.changed
                    .iter()
                    .map(|(name, aspects)| format!("{name} ({})", aspects.join(", ")))
                    .collect(),
            ),
        ];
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
                let entries = |rows: &[(String, String)]| {
                    rows.iter()
                        .map(|(name, definition)| format!("{name} ({definition})"))
                        .collect()
                };
                groups.push((missing, c.success, entries(&section.expected_on_target)));
                groups.push((extra, c.danger, entries(&section.unexpected_on_target)));
            }
        }
        details = details.children(
            groups
                .into_iter()
                .filter(|(_, _, entries)| !entries.is_empty())
                .map(|(label, ink, entries)| {
                    col()
                        .gap(4.0)
                        .min_w(0.0)
                        .child(note(t(label), dark).color(ink))
                        .children(entries.into_iter().map(|entry| {
                            text(entry)
                                .font(TextStyle::new(11.0, 400.0).family(Family::Mono))
                                .color(c.fg)
                                .wrap()
                        }))
                }),
        );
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
    row()
        .key("schema-diff-compare-row")
        .w_full()
        .min_w(0.0)
        .h(height.max(170.0))
        .radius(12.0)
        .border(1.0, c.edge)
        .border_layout()
        .child(table_list)
        .child(details)
}

pub(super) fn plan(state: &AppState, dark: bool, layer: &mut Vec<El>) -> El {
    let c = colors(dark);
    let k = kit(dark);
    let native = &state.native_transfer;
    let form = &native.schema_deployment;
    let options = &native.profiles.schema_options;
    let ready =
        state.desktop.supports_native_schema_deploy() && !form.busy() && !native.profiles.busy();
    let toggles = row()
        .key("schema-diff-plan-options")
        .gap(16.0)
        .center_y()
        .flex_wrap()
        .child(
            Checkbox::new("schema-diff-allow-destructive", options.allow_destructive)
                .label(t("schemaDiff.allowDestructive"))
                .disabled(!ready)
                .on_toggle(|s: &mut AppState| {
                    s.native_transfer.profiles.schema_options.allow_destructive =
                        !s.native_transfer.profiles.schema_options.allow_destructive;
                    s.invalidate_schema_plan();
                })
                .build(k),
        )
        .child(
            Checkbox::new("schema-diff-include-indexes", options.include_indexes)
                .label(t("schemaDiff.includeIndexes"))
                .disabled(!ready)
                .on_toggle(|s: &mut AppState| {
                    s.native_transfer.profiles.schema_options.include_indexes =
                        !s.native_transfer.profiles.schema_options.include_indexes;
                    s.invalidate_schema_plan();
                })
                .build(k),
        )
        .child(nav_button(
            "schema-diff-generate-plan",
            t(if form.review.is_some() {
                "schemaDiff.regeneratePlan"
            } else {
                "schemaDiff.generatePlan"
            }),
            None,
            false,
            dark,
            ready.then_some(
                (|s: &mut AppState, _: &mut Tx| s.prepare_schema_plan())
                    as fn(&mut AppState, &mut Tx),
            ),
        ));
    let mut panel = schema_panel(dark).key("schema-diff-plan").child(toggles);
    if form.busy() {
        panel = panel.child(note(t("common.loading"), dark).role("status"));
    } else if let Some(review) = &form.review {
        let source = engine(&native.source);
        let target = engine(&native.target);
        panel = panel.child(note(
            &format!(
                "{source} → {target} · {} {}",
                review.statements.len(),
                t("schemaDiff.statements"),
            ),
            dark,
        ));
        for statement in &review.statements {
            let (risk, ink) = match statement.risk {
                Risk::Additive => ("ADDITIVE", c.success),
                Risk::Rewrite => ("REWRITE", c.warning),
                Risk::Destructive => ("DESTRUCTIVE", c.danger),
            };
            panel = panel.child(
                col()
                    .w_full()
                    .gap(4.0)
                    .padding(8.0)
                    .radius(4.0)
                    .border(1.0, c.edge)
                    .child(
                        row()
                            .gap(8.0)
                            .center_y()
                            .child(note(risk, dark).color(ink))
                            .child(note(&statement.summary, dark).color(c.fg)),
                    )
                    .child(
                        text(&statement.sql)
                            .font(TextStyle::new(11.0, 400.0).family(Family::Mono))
                            .color(c.fg_secondary)
                            .wrap(),
                    ),
            );
        }
        panel = panel
            .children(
                review
                    .warnings
                    .iter()
                    .chain(&review.requirements)
                    .map(|warning| note(warning, dark).color(c.warning).role("status")),
            )
            .child(
                note(
                    t(if review.rollback_complete {
                        "schemaDiff.rollback.available"
                    } else {
                        "schemaDiff.rollback.none"
                    }),
                    dark,
                )
                .color(if review.rollback_complete {
                    c.success
                } else {
                    c.warning
                }),
            );
    }
    col()
        .w_full()
        .gap(12.0)
        .child(plan_actions(state, dark, layer))
        .child(panel)
        .children(error(state, dark))
}

fn plan_actions(state: &AppState, dark: bool, layer: &mut Vec<El>) -> El {
    let native = &state.native_transfer;
    let ready = !native.profiles.busy() && !native.schema_deployment.busy();
    let profiles = &native.profiles;
    let copied = Button::new(t("common.copySql"))
        .icon(&ICON_COPY)
        .variant(ButtonVariant::Outline)
        .control_size(ControlSize::ExtraLarge)
        .disabled(native.schema_deployment.review.is_none())
        .on_press_tx(|s: &mut AppState, tx| {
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
        .build(kit(dark))
        .key("schema-diff-copy-sql")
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
    let close = |s: &mut AppState, tx: &mut Tx| {
        s.native_transfer.schema_deployment.saving_profile = false;
        tx.focus("schema-diff-profile-save", true);
    };
    let save: fn(&mut AppState, &mut Tx) = |s, tx| {
        s.native_transfer.schema_deployment.saving_profile = false;
        tx.focus("schema-diff-profile-save", true);
        s.save_migration_profile();
    };
    Dialog::new(
        "schema-diff-profile-dialog",
        t("schemaDiff.profileSaveTitle"),
    )
    .open(native.schema_deployment.saving_profile)
    .fit()
    .child(note(t("schemaDiff.profileSaveHint"), dark))
    .child(
        row()
            .key("schema-diff-profile-name")
            .w_full()
            .h(36.0)
            .px(10.0)
            .center_y()
            .radius(8.0)
            .fill(colors(dark).surface_inset)
            .border(1.0, colors(dark).edge)
            .border_layout()
            .child(
                rune::text_input(&profiles.name, TextStyle::new(13.0, 400.0).lh(18.0))
                    .key("input")
                    .w_full()
                    .single_line()
                    .color(colors(dark).fg)
                    .autofocus()
                    .label(t("schemaDiff.profileNamePlaceholder"))
                    .placeholder(
                        t("schemaDiff.profileNamePlaceholder"),
                        colors(dark).fg_muted,
                    )
                    .on_edit(|s: &mut AppState| &mut s.native_transfer.profiles.name),
            ),
    )
    .footer(nav_button(
        "schema-diff-profile-save-cancel",
        t("common.cancel"),
        None,
        false,
        dark,
        Some(close),
    ))
    .footer(nav_button(
        "schema-diff-profile-save-confirm",
        t("schemaDiff.profileSave"),
        None,
        true,
        dark,
        (!profiles.name.text.trim().is_empty()).then_some(save),
    ))
    .on_close_tx_with_focused_enter(close)
    .build(kit(dark), layer);
    col()
        .key("schema-diff-plan-actions")
        .w_full()
        .gap(8.0)
        .child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .flex_wrap()
                .children(native.schema_deployment.review.as_ref().map(|_| copied))
                .child(select)
                .child(nav_button(
                    "schema-diff-profile-load",
                    t("schemaDiff.profileLoad"),
                    None,
                    false,
                    dark,
                    (ready && selection.is_some()).then_some(
                        (|s: &mut AppState, _: &mut Tx| s.load_migration_profile())
                            as fn(&mut AppState, &mut Tx),
                    ),
                ))
                .child(nav_button(
                    "schema-diff-profile-save",
                    t("schemaDiff.profileSave"),
                    None,
                    false,
                    dark,
                    ready.then_some(
                        (|s: &mut AppState, tx: &mut Tx| {
                            s.native_transfer.schema_deployment.saving_profile = true;
                        }) as fn(&mut AppState, &mut Tx),
                    ),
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
                .children(super::wizard_schema_config::buttons(state, dark, layer)),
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
        let tables: Vec<_> = native.selected_schema_tables().into_iter()
            .map(|pick| pick.target_name.unwrap_or(pick.name)).collect();
        let tables = if tables.is_empty() { "—".into() } else { tables.join(", ") };
        let target = native.target.active.as_ref().and_then(|choice| {
            state
                .visible_connections()
                .into_iter()
                .find(|profile| profile.id == choice.connection_id)
        });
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
                        .font(TextStyle::new(12.0, 400.0).lh(16.0).family(Family::Mono))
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
                TextField::new("schema-diff-confirm-text", &form.confirmation)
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
    Some(
        col()
            .key("schema-diff-job-status")
            .w_full()
            .px(24.0)
            .fill(c.surface_alt)
            .border_sides([0.0, 0.0, 1.0, 0.0], c.edge)
            .border_layout()
            .child(
                row()
                    .min_h(40.0)
                    .center_y()
                    .gap(12.0)
                    .child(note(&format!("{}: {}", t(label), t(status)), dark).color(c.fg)),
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
        .w_full()
        .min_w(0.0)
        .gap(12.0)
        .padding(16.0)
        .border(1.0, c.edge)
        .border_layout()
        .fill(c.surface)
}

fn engine(endpoint: &crate::native_transfer_state::EndpointState) -> &str {
    endpoint
        .catalog
        .as_ref()
        .and_then(|catalog| catalog.sql_scope.as_ref())
        .map_or("sqlite", |scope| scope.engine.as_str())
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
        .font(TextStyle::new(12.0, 400.0).lh(16.0))
        .color(colors(dark).fg_muted)
        .wrap()
}
