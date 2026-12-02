use crate::{
    i18n::t,
    state_def::AppState,
    ui::{
        copyable::CopyableError, dialog::focused_enter, field::TextField, kit::kit, select::Select,
        theme::colors, toggle::Checkbox,
    },
    views::data_transfer::column_mapping_editor::ColumnMappingEditor,
};
use datazen_ui_api::{
    native_database_transfer::Outcome,
    native_migration_profiles::TransferWriteMode,
    native_transfer::NativeSqlFileMode as Mode,
};
use rune::{El, TextStyle, Tx, col, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize};

use super::{wizard, wizard_chrome::nav_button, wizard_transfer_ddl, wizard_transfer_source};

pub(super) fn object_selected(state: &AppState) -> bool {
    let draft = &state.native_transfer;
    draft
        .source
        .catalog
        .as_ref()
        .zip(draft.target.catalog.as_ref())
        .is_some_and(|(source, target)| {
            draft
                .database_transfer
                .selected(source, target, draft.profiles.transfer_options.mode)
                .next()
                .is_some()
        })
}

pub(super) fn objects(state: &AppState, dark: bool) -> El {
    let draft = &state.native_transfer;
    let (Some(source), Some(target)) = (&draft.source.catalog, &draft.target.catalog) else {
        return super::wizard_transfer_views::objects(state, dark);
    };
    if source.tables.is_empty() || draft.source.loading || draft.target.loading {
        return super::wizard_transfer_views::objects(state, dark);
    }
    let c = colors(dark);
    let form = &draft.database_transfer;
    let mode = draft.profiles.transfer_options.mode;
    let targets = col()
        .key("data-transfer-table-list")
        .w_full()
        .radius(12.0)
        .fill(c.surface_alt)
        .border(1.0, c.edge)
        .border_layout()
        .children(source.tables.iter().enumerate().map(|(index, name)| {
            let table = name.clone();
            let (destination, create) = form.target_for(name, target, mode);
            let status = if create {
                t("common.newTable")
            } else if destination.is_empty() {
                t("sync.mappingUnmappedTarget")
            } else {
                t("sync.mappingMatched")
            };
            let mut item = row()
                .key(format!("data-transfer-table-row-{index}"))
                .w_full()
                .min_h(36.0)
                .px(12.0)
                .py(7.0)
                .gap(8.0)
                .center_y()
                .child(
                    Checkbox::new(
                        format!("data-transfer-table-check-{index}"),
                        form.enabled(name, target, mode),
                    )
                    .on_toggle(move |s: &mut AppState| {
                        let draft = &mut s.native_transfer;
                        if let Some(target) = &draft.target.catalog {
                            draft.database_transfer.toggle(
                                &table,
                                target,
                                draft.profiles.transfer_options.mode,
                            );
                        }
                    })
                    .build(kit(dark))
                    .label(name.clone()),
                )
                .child(label(name, dark).w(0.0).grow(1.0).min_w(0.0).truncate())
                .child(
                    muted(
                        format!(
                            "→ {}",
                            if destination.is_empty() {
                                "—"
                            } else {
                                &destination
                            }
                        ),
                        dark,
                    )
                    .truncate(),
                )
                .child(muted(status, dark));
            if index + 1 < source.tables.len() {
                item = item.border_sides([0.0, 0.0, 1.0, 0.0], c.edge);
            }
            item
        }));
    let selected = form.selected(source, target, mode).count();
    col()
        .key("data-transfer-objects")
        .w_full()
        .min_w(0.0)
        .gap(8.0)
        .child(targets)
        .child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .justify_end()
                .child(selection_button(
                    "data-transfer-select-all",
                    t("common.selectAll"),
                    true,
                    selected != source.tables.len(),
                    dark,
                ))
                .child(selection_button(
                    "data-transfer-deselect-all",
                    t("common.deselectAll"),
                    false,
                    selected != 0,
                    dark,
                )),
        )
}

fn selection_button(key: &'static str, label: &str, select: bool, enabled: bool, dark: bool) -> El {
    let apply = move |s: &mut AppState, _: &mut Tx| {
        let state = &mut s.native_transfer;
        if let (Some(source), Some(target)) = (&state.source.catalog, &state.target.catalog) {
            state.database_transfer.set_selected(
                &source.tables,
                target,
                state.profiles.transfer_options.mode,
                select,
            );
        }
    };
    let button = Button::new(label)
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Small)
        .disabled(!enabled)
        .build(kit(dark))
        .key(key);
    if enabled {
        focused_enter(button.on_press_tx(apply), key.to_owned(), apply)
    } else {
        button
    }
}

pub(super) fn enter_mapping(state: &mut AppState) {
    let draft = &state.native_transfer;
    let active = draft
        .source
        .catalog
        .as_ref()
        .zip(draft.target.catalog.as_ref())
        .and_then(|(source, target)| {
            let form = &draft.database_transfer;
            let mode = draft.profiles.transfer_options.mode;
            let mut selected = form.selected(source, target, mode);
            selected
                .find(|table| form.active.as_ref() == Some(*table))
                .or_else(|| form.selected(source, target, mode).next())
                .cloned()
        });
    if let Some(active) = active {
        state.select_database_mapping(&active);
    }
}

pub(super) fn mapping(state: &AppState, dark: bool, width: f32, layer: &mut Vec<El>) -> El {
    let draft = &state.native_transfer;
    let form = &draft.database_transfer;
    let c = colors(dark);
    let content = row()
        .key("data-transfer-mapping-step")
        .w_full()
        .min_w(0.0)
        .gap(16.0);
    let (Some(source), Some(target), Some(active)) = (
        &draft.source.catalog,
        &draft.target.catalog,
        form.active.as_deref(),
    ) else {
        let status = if draft.source.loading || draft.target.loading {
            muted(t("common.loading"), dark).role("status")
        } else {
            error(
                draft
                    .source
                    .error
                    .as_deref()
                    .or(draft.target.error.as_deref())
                    .unwrap_or(t("transfer.mapping.noTables")),
                dark,
            )
        };
        return content.child(status);
    };
    let mode = draft.profiles.transfer_options.mode;
    let rail = col()
        .key("data-transfer-mapping-sidebar")
        .w(
            if width >= 760.0 || (width >= 608.0 && !form.editor.table.create_new) {
                224.0
            } else {
                120.0
            },
        )
        .radius(12.0)
        .border(1.0, c.edge)
        .border_layout()
        .child(
            row()
                .h(30.0)
                .w_full()
                .px(12.0)
                .center_y()
                .border_sides([0.0, 0.0, 1.0, 0.0], c.edge)
                .child(muted(t("transfer.mapping.tables").to_uppercase(), dark)),
        )
        .children(form.selected(source, target, mode).map(|name| {
            let (target_name, _) = form.target_for(name, target, mode);
            let selected = name == active;
            let key = format!("data-transfer-mapping-table-item-{name}");
            let entry = col()
                .key(&key)
                .w_full()
                .px(12.0)
                .py(9.0)
                .fill(if selected { c.surface_alt } else { c.surface })
                .child(
                    label(name, dark)
                        .color(if selected { c.accent } else { c.fg })
                        .truncate(),
                )
                .child(
                    muted(
                        format!(
                            "→ {}",
                            if target_name.is_empty() {
                                "—"
                            } else {
                                &target_name
                            }
                        ),
                        dark,
                    )
                    .truncate(),
                );
            let title = name.clone();
            let pick =
                move |s: &mut AppState, tx: &mut Tx| s.pick_database_mapping(&title, tx.by_keys());
            focused_enter(
                entry
                    .focusable(true)
                    .focus_selected(selected)
                    .role("button")
                    .label(name)
                    .on_press_tx(pick.clone()),
                key,
                pick,
            )
        }));
    let mut editor = col()
        .key(format!("data-transfer-mapping-editor-{active}"))
        .w(0.0)
        .min_w(0.0)
        .grow(1.0)
        .gap(12.0)
        .child(target_field(state, dark, layer))
        .child(
            col()
                .h(80.0 + 49.0 * form.editor.rows.len().min(10) as f32)
                .child(
                    ColumnMappingEditor::new(&form.editor)
                        .columns_only()
                        .editor_mut(|s: &mut AppState| {
                            &mut s.native_transfer.database_transfer.editor
                        })
                        .on_change(|s, patch| s.change_database_columns(patch))
                        .build(dark, layer),
                ),
        );
    if mode != Mode::Structure {
        editor = editor.child(wizard_transfer_source::view(
            state, active, source, dark, layer,
        ));
    }
    if let Err(message) = state.database_transfer_request() {
        editor = editor.child(
            muted(message, dark)
                .key("data-transfer-mapping-gate")
                .wrap(),
        );
    }
    content.child(rail).child(editor)
}

fn target_field(state: &AppState, dark: bool, layer: &mut Vec<El>) -> El {
    let draft = &state.native_transfer;
    let form = &draft.database_transfer;
    let (Some(target), Some(active)) = (&draft.target.catalog, form.active.as_deref()) else {
        return col();
    };
    let Some(table) = form.tables.get(active) else {
        return col();
    };
    let mode = draft.profiles.transfer_options.mode;
    let (target_name, create) = form.target_for(active, target, mode);
    let c = colors(dark);
    let pick = if create {
        let name = active.to_owned();
        TextField::new("data-transfer-new-target-table", &table.target)
            .height(38.0)
            .pad_x(10.0)
            .radius(7.0)
            .fill(c.surface)
            .border(1.0, c.edge)
            .label(t("transfer.mapping.targetTable"))
            .on_edit(move |s: &mut AppState| {
                &mut s
                    .native_transfer
                    .database_transfer
                    .tables
                    .entry(name.clone())
                    .or_default()
                    .target
            })
            .build(dark)
    } else {
        Select::new("data-transfer-target-table", &target.tables)
            .label(t("transfer.mapping.targetTable"))
            .current((!target_name.is_empty()).then_some(target_name.as_str()))
            .open(form.target_open)
            .on_toggle(|s: &mut AppState| {
                let form = &mut s.native_transfer.database_transfer;
                form.target_open = !form.target_open;
            })
            .on_close(|s: &mut AppState| s.native_transfer.database_transfer.target_open = false)
            .on_choose(|s: &mut AppState, target, tx| {
                s.set_database_target(target, false, tx.by_keys())
            })
            .build(kit(dark), layer)
            .h(38.0)
    };
    let toggle = mode == Mode::StructureAndData
        && draft.profiles.transfer_options.write_mode != TransferWriteMode::TruncateInsert;
    row()
        .w_full()
        .min_w(0.0)
        .gap(12.0)
        .items_end()
        .flex_wrap()
        .child(
            col()
                .w(0.0)
                .min_w(192.0)
                .grow(1.0)
                .gap(5.0)
                .child(muted(t("transfer.mapping.targetTable"), dark))
                .child(pick),
        )
        .children(toggle.then(|| {
            Checkbox::new("data-transfer-create-new", create)
                .label(t("transfer.mapping.createNew"))
                .on_toggle(move |s: &mut AppState| s.set_database_target("", !create, true))
                .build(kit(dark))
                .mb(5.0)
        }))
}

pub(super) fn preview(state: &AppState, dark: bool, layer: &mut Vec<El>) -> El {
    let form = &state.native_transfer.database_transfer;
    let mut pane = col().key("data-transfer-preview").w_full().gap(12.0);
    if form.reviewing {
        pane = pane.child(muted(t("common.loading"), dark).role("status"));
    }
    if let Some(review) = &form.review {
        if review.destructive {
            let title = review
                .tables
                .iter()
                .map(|table| format!("{} → {}", table.source, table.target))
                .collect::<Vec<_>>()
                .join(" · ");
            wizard::transfer_confirmation(
                state,
                dark,
                layer,
                title,
                AppState::run_database_transfer,
            );
        }
        pane = pane.children(
            review
                .statements
                .iter()
                .enumerate()
                .map(|(index, statement)| wizard_transfer_ddl::statement_card(state, statement, index, dark)),
        );
        let mode = match state.native_transfer.profiles.transfer_options.write_mode {
            TransferWriteMode::Insert => "insert",
            TransferWriteMode::TruncateInsert => "truncateInsert",
            TransferWriteMode::DropCreateInsert => "dropCreateInsert",
        };
        pane = pane.children(review.tables.iter().map(|table| {
            let estimated = table
                .estimated_rows
                .map_or_else(|| "—".to_owned(), |count| count.to_string());
            wizard::card(dark)
                .padding(12.0)
                .gap(4.0)
                .child(label(
                    format!("{} → {} ({mode})", table.source, table.target),
                    dark,
                ))
                .child(muted(
                    format!("{}: {estimated}", t("transfer.estimatedRows")),
                    dark,
                ))
                .children(table.source_filter.as_ref().map(|value| {
                    muted(
                        format!("{}: {value}", t("transfer.sourceFilterPreview")),
                        dark,
                    )
                    .wrap()
                }))
                .children(table.recordset.as_ref().map(|value| {
                    muted(format!("{}: {value}", t("transfer.recordsetPreview")), dark).wrap()
                }))
        }));
        pane = pane.children(
            review
                .warnings
                .iter()
                .map(|warning| muted(warning, dark).wrap()),
        );
    }
    if let Some(message) = form.error.as_ref().filter(|_| form.ddl.rejected_source.is_none()) {
        let mut status = wizard::card(dark).child(error(message, dark));
        if form.review.is_none() {
            status = status.child(nav_button(
                "data-transfer-preview-retry",
                t("transfer.preview.retry"),
                None,
                true,
                dark,
                Some(AppState::review_database_transfer),
            ));
        }
        return pane.child(status);
    }
    pane
}

pub(super) fn result(state: &AppState, dark: bool) -> El {
    let form = &state.native_transfer.database_transfer;
    let c = colors(dark);
    let mut panel = wizard::card(dark).key("data-transfer-result").padding(24.0);
    if form.running {
        return panel.child(
            muted(
                if form.cancellation_requested {
                    t("sync.cancellingExecution")
                } else {
                    t("transfer.executing")
                },
                dark,
            )
            .role("status"),
        );
    }
    if let Some(message) = &form.error {
        panel = panel.child(error(message, dark));
    }
    if let Some(result) = &form.applied {
        let unknown = result
            .tables
            .iter()
            .any(|table| table.outcome == Outcome::Unknown);
        let completed = result
            .tables
            .iter()
            .all(|table| table.outcome == Outcome::Committed);
        let (verdict, tone) = if unknown {
            ("transfer.runUnknownOutcome", c.danger)
        } else if completed {
            ("migration.verdict.ok", c.success)
        } else if result.cancelled {
            ("transfer.runCancelled", c.fg_muted)
        } else {
            ("transfer.runPartial", c.danger)
        };
        panel = panel
            .child(
                text(t(verdict))
                    .font(TextStyle::new(16.0, 600.0).lh(24.0))
                    .color(tone)
                    .role("status"),
            )
            .child(muted(
                t(if result.cancelled {
                    "transfer.runCancelled"
                } else {
                    "migration.cancel.none"
                }),
                dark,
            ))
            .child(
                label(
                    format!(
                        "{}: {}",
                        t("migration.verdict.committedRows"),
                        result.rows_inserted
                    ),
                    dark,
                )
                .key("native-transfer-success"),
            )
            .children(result.tables.iter().map(|table| {
                let (outcome, color) = match table.outcome {
                    Outcome::Committed => ("transfer.tableOutcome.committed", c.success),
                    Outcome::RolledBack => ("transfer.tableOutcome.rolledBack", c.danger),
                    Outcome::PartiallyApplied => {
                        ("transfer.tableOutcome.partiallyApplied", c.danger)
                    }
                    Outcome::NotStarted => ("transfer.tableOutcome.notStarted", c.fg_muted),
                    Outcome::Unknown => ("transfer.tableOutcome.unknown", c.danger),
                };
                row()
                    .w_full()
                    .min_w(0.0)
                    .min_h(34.0)
                    .px(8.0)
                    .gap(8.0)
                    .center_y()
                    .justify_between()
                    .fill(c.surface)
                    .radius(4.0)
                    .border(1.0, c.edge)
                    .border_layout()
                    .child(
                        muted(format!("{} → {}", table.source, table.target), dark)
                            .w(0.0)
                            .grow(1.0)
                            .min_w(0.0)
                            .truncate(),
                    )
                    .child(muted(t(outcome), dark).color(color))
            }))
            .children(unknown.then(|| muted(t("transfer.unknownOutcomeExplanation"), dark).wrap()))
            .children((!result.history_saved).then(|| {
                error(
                    "The transfer finished, but its outcome could not be saved to history.",
                    dark,
                )
            }));
    }
    panel
}

fn error(message: &str, dark: bool) -> El {
    CopyableError::new("data-transfer-database-error", message).build::<AppState>(kit(dark))
}

fn label(value: impl AsRef<str>, dark: bool) -> El {
    text(value.as_ref().to_owned())
        .font(TextStyle::new(13.0, 500.0))
        .color(colors(dark).fg)
}

fn muted(value: impl AsRef<str>, dark: bool) -> El {
    text(value.as_ref().to_owned())
        .font(TextStyle::new(12.0, 400.0))
        .color(colors(dark).fg_muted)
}
