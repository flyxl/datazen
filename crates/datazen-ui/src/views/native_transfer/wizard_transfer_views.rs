mod output;
pub(super) use output::{preview, result};

use datazen_ui_api::native_transfer::{TransferChoice, TransferSide};
use rune::{El, TextEdit, TextStyle, Tx, col, row, text, tok::Family};
use rune_kit::{Button, ButtonVariant, ControlSize};

use crate::{
    i18n::t,
    native_transfer_mapping::RETRY_MAPPING_CATALOG,
    state_def::AppState,
    ui::{
        copyable::CopyableError, dialog::focused_enter, field::TextField, kit::kit, select::Select,
        theme::colors, toggle::Checkbox,
    },
    views::data_transfer::column_mapping_editor::ColumnMappingEditor,
};

use super::{wizard, wizard_chrome::nav_button, worker_error};

pub(super) fn object_selected(state: &AppState) -> bool {
    let draft = &state.native_transfer;
    if draft.sql_file.active {
        return draft.source.catalog.as_ref().is_some_and(|catalog| {
            catalog
                .tables
                .iter()
                .any(|name| draft.sql_file.table_selected(name))
        });
    }
    !draft.transfer_object_skipped
        && draft
            .source
            .catalog
            .as_ref()
            .is_some_and(|catalog| catalog.choice.table.is_some())
        && (draft.sql_file.active
            || draft
                .target
                .catalog
                .as_ref()
                .is_some_and(|catalog| catalog.choice.table.is_some()))
}

pub(super) fn objects(state: &AppState, dark: bool) -> El {
    let draft = &state.native_transfer;
    let c = colors(dark);
    let contents = col().key("data-transfer-objects").w_full().min_w(0.0);
    if draft.source.loading || draft.target.loading {
        return contents.child(muted(t("common.loading"), dark).role("status"));
    }
    let Some(source) = draft
        .source
        .catalog
        .as_ref()
        .filter(|catalog| !catalog.tables.is_empty())
    else {
        let retry = draft.source.active.is_some();
        return contents.child(
            wizard::card(dark)
                .key("data-transfer-objects-empty")
                .py(32.0)
                .items_center()
                .child(caption(t("transfer.objects.noTablesFound"), dark))
                .child(muted(t("transfer.objects.noTablesHint"), dark))
                .children(
                    draft
                        .source
                        .error
                        .as_deref()
                        .or(draft.target.error.as_deref())
                        .map(|message| {
                            CopyableError::new("data-transfer-inspect-error", message)
                                .build::<AppState>(kit(dark))
                        }),
                )
                .child(nav_button(
                    "data-transfer-reinspect",
                    t("transfer.objects.reInspect"),
                    None,
                    true,
                    dark,
                    retry.then_some(|state: &mut AppState, _: &mut Tx| {
                        for side in [TransferSide::Source, TransferSide::Target] {
                            if side == TransferSide::Source
                                || !state.native_transfer.sql_file.active
                            {
                                if let Some(choice) =
                                    state.native_transfer.side(side).active.clone()
                                {
                                    state.choose_transfer(side, choice);
                                }
                            }
                        }
                    }),
                )),
        );
    };
    let file = draft.sql_file.active;
    let selected = source.choice.table.as_deref();
    let target = draft.target.catalog.as_ref();
    let list = col()
        .key("data-transfer-table-list")
        .w_full()
        .radius(12.0)
        .fill(c.surface_alt)
        .border(1.0, c.edge)
        .border_layout()
        .children(source.tables.iter().enumerate().map(|(index, table)| {
            let active = selected == Some(table.as_str());
            let checked = if file {
                draft.sql_file.table_selected(table)
            } else {
                active && !draft.transfer_object_skipped
            };
            let file_name = file.then(|| draft.sql_file.target_for(selected, table));
            let target_table = if file {
                file_name.as_deref()
            } else {
                target.and_then(|catalog| {
                    if active {
                        catalog.choice.table.as_deref()
                    } else {
                        catalog
                            .tables
                            .iter()
                            .find(|name| *name == table)
                            .map(String::as_str)
                    }
                })
            };
            let status = if file {
                "CREATE_NEW"
            } else if target_table.is_some() {
                "MATCHED"
            } else {
                "UNMAPPED_TARGET"
            };
            let choice = TransferChoice {
                connection_id: source.choice.connection_id.clone(),
                table: Some(table.clone()),
            };
            let next_target = if active || file {
                None
            } else {
                target.zip(target_table).and_then(|(catalog, name)| {
                    (catalog.choice.table.as_deref() != Some(name)).then(|| TransferChoice {
                        connection_id: catalog.choice.connection_id.clone(),
                        table: Some(name.to_owned()),
                    })
                })
            };
            let mut entry = row()
                .key(format!("data-transfer-table-row-{index}"))
                .w_full()
                .min_h(36.0)
                .px(12.0)
                .py(7.0)
                .gap(8.0)
                .center_y()
                .child(
                    Checkbox::new(format!("data-transfer-table-check-{index}"), checked)
                        .on_toggle(move |state: &mut AppState| {
                            if file {
                                let draft = &mut state.native_transfer;
                                if let (Some(catalog), Some(table)) =
                                    (&draft.source.catalog, &choice.table)
                                {
                                    if catalog.choice.connection_id == choice.connection_id {
                                        draft.sql_file.toggle_table(&catalog.tables, table);
                                    }
                                }
                            } else if active {
                                let draft = &mut state.native_transfer;
                                draft.transfer_object_skipped = !draft.transfer_object_skipped;
                            } else {
                                state.choose_transfer(TransferSide::Source, choice.clone());
                                if let Some(target) = &next_target {
                                    state.choose_transfer(TransferSide::Target, target.clone());
                                }
                            }
                        })
                        .build(kit(dark))
                        .label(table.clone()),
                )
                .child(mono(table, dark).w(0.0).min_w(0.0).grow(1.0).truncate())
                .child(muted(format!("→ {}", target_table.unwrap_or("—")), dark).truncate())
                .child(
                    text(status)
                        .font(TextStyle::new(11.0, 500.0).lh(16.0))
                        .color(c.fg_muted),
                );
            if index + 1 < source.tables.len() {
                entry = entry.border_sides([0.0, 0.0, 1.0, 0.0], c.edge);
            }
            entry
        }));
    contents
        .child(list)
        .children(draft.target.error.as_deref().map(|message| {
            CopyableError::new("data-transfer-inspect-error", message).build::<AppState>(kit(dark))
        }))
}

pub(super) fn mapping(state: &AppState, dark: bool, width: f32, layer: &mut Vec<El>) -> El {
    let draft = &state.native_transfer;
    let c = colors(dark);
    let Some(source) = draft.source.catalog.as_ref() else {
        return mapping_pending(state, dark);
    };
    let Some(source_table) = source.choice.table.as_deref() else {
        return muted(t("transfer.mapping.noTables"), dark).key("data-transfer-mapping-empty");
    };
    if !draft.sql_file.active && !draft.mapping.open {
        return mapping_pending(state, dark);
    }

    let worker_error = worker_error::mount(state, dark, layer);
    let (target_table, editor) = if draft.sql_file.active {
        let target_table = file_target(state, source_table);
        (
            target_table,
            file_mapping(state, source_table, &source.columns, dark),
        )
    } else {
        let target_table = draft.mapping.editor.table.target_table.as_str();
        (
            target_table,
            database_mapping(state, dark, layer, worker_error),
        )
    };
    let rail = col()
        .key("data-transfer-mapping-sidebar")
        .w(if width >= 608.0 { 224.0 } else { 120.0 })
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
                .child(header(t("transfer.mapping.tables"), dark)),
        )
        .children(if draft.sql_file.active {
            source
                .tables
                .iter()
                .filter(|name| draft.sql_file.table_selected(name))
                .map(|name| {
                    let target = draft.sql_file.target_for(Some(source_table), name);
                    let active = name == source_table;
                    let table_name = name.clone();
                    let key = format!("data-transfer-mapping-table-item-{name}");
                    let entry = col()
                        .key(&key)
                        .w_full()
                        .px(12.0)
                        .py(9.0)
                        .fill(if active { c.surface_alt } else { c.surface })
                        .child(
                            mono(name, dark)
                                .color(if active { c.accent } else { c.fg })
                                .truncate(),
                        )
                        .child(muted(format!("→ {target}"), dark).truncate());
                    if active {
                        entry
                    } else {
                        let pick = move |state: &mut AppState, _: &mut Tx| {
                            state.choose_sql_file_mapping_table(&table_name)
                        };
                        focused_enter(
                            entry
                                .focusable(true)
                                .role("button")
                                .label(name)
                                .on_press_tx(pick.clone()),
                            key,
                            pick,
                        )
                    }
                })
                .collect::<Vec<_>>()
        } else {
            vec![
                col()
                    .key(format!("data-transfer-mapping-table-item-{source_table}"))
                    .w_full()
                    .px(12.0)
                    .py(9.0)
                    .fill(c.surface_alt)
                    .child(mono(source_table, dark).color(c.accent).truncate())
                    .child(muted(format!("→ {target_table}"), dark).truncate()),
            ]
        });
    let editor = col()
        .w(0.0)
        .min_w(0.0)
        .grow(1.0)
        .gap(12.0)
        .child(editor)
        .child(super::wizard_transfer_source::view(
            state,
            source_table,
            source,
            dark,
            layer,
        ));
    row()
        .key("data-transfer-mapping-step")
        .w_full()
        .min_w(0.0)
        .gap(16.0)
        .child(rail)
        .child(editor)
}

fn mapping_pending(state: &AppState, dark: bool) -> El {
    let draft = &state.native_transfer;
    let loading = draft.source.loading || draft.target.loading;
    let failure = draft
        .source
        .error
        .as_deref()
        .or(draft.target.error.as_deref());
    let retry = failure.is_some() && !loading;
    col()
        .key("data-transfer-mapping-step")
        .w_full()
        .gap(8.0)
        .children(loading.then(|| muted(t("common.loading"), dark).role("status")))
        .children(failure.map(|message| {
            CopyableError::new("data-transfer-mapping-error", message).build::<AppState>(kit(dark))
        }))
        .children(retry.then(|| {
            nav_button(
                RETRY_MAPPING_CATALOG,
                t("transfer.objects.reInspect"),
                None,
                true,
                dark,
                Some(|state, tx| {
                    let side = if state.native_transfer.source.error.is_some() {
                        TransferSide::Source
                    } else {
                        TransferSide::Target
                    };
                    if let Some(choice) = state.native_transfer.side(side).active.clone() {
                        state.choose_transfer(side, choice);
                        state.native_transfer.transfer_mapping_focus = Some(tx.by_keys());
                    }
                }),
            )
        }))
}

fn database_mapping(state: &AppState, dark: bool, layer: &mut Vec<El>, error_is_modal: bool) -> El {
    let draft = &state.native_transfer;
    let editor = &draft.mapping.editor;
    let target = draft.target.catalog.as_ref();
    let names = target.map_or(&[][..], |catalog| catalog.tables.as_slice());
    let target_picker = Select::new("data-transfer-target-table", names)
        .label(t("transfer.mapping.targetTable"))
        .current(target.and_then(|catalog| catalog.choice.table.as_deref()))
        .disabled(target.is_none() || draft.busy())
        .open(draft.standalone_target_picker)
        .on_toggle(|state: &mut AppState| {
            let draft = &mut state.native_transfer;
            draft.standalone_target_picker = !draft.standalone_target_picker;
        })
        .on_close(|state: &mut AppState| state.native_transfer.standalone_target_picker = false)
        .on_choose(|state: &mut AppState, name, tx| {
            state.native_transfer.standalone_target_picker = false;
            if let Some(catalog) = state.native_transfer.target.catalog.as_ref() {
                if catalog.choice.table.as_deref() != Some(name) {
                    let choice = TransferChoice {
                        connection_id: catalog.choice.connection_id.clone(),
                        table: Some(name.to_owned()),
                    };
                    state.choose_transfer(TransferSide::Target, choice);
                    state.native_transfer.transfer_mapping_focus = Some(tx.by_keys());
                }
            }
        })
        .build(kit(dark), layer)
        .h(40.0);
    col()
        .w_full()
        .gap(4.0)
        .child(muted(t("transfer.mapping.targetTable"), dark))
        .child(target_picker)
        .child(
            col()
                .h(80.0 + 49.0 * editor.rows.len().min(10) as f32)
                .child(
                    ColumnMappingEditor::new(editor)
                        .existing_table_only()
                        .editor_mut(|s: &mut AppState| &mut s.native_transfer.mapping.editor)
                        .on_change(|s, patch| s.native_transfer.change_editor_mappings(patch))
                        .build(dark, layer),
                ),
        )
        .children(
            draft
                .error
                .as_deref()
                .filter(|_| !error_is_modal)
                .map(|message| {
                    CopyableError::new("native-transfer-error", message)
                        .build::<AppState>(kit(dark))
                }),
        )
}

fn file_mapping(state: &AppState, table: &str, columns: &[String], dark: bool) -> El {
    let draft = &state.native_transfer.sql_file;
    let c = colors(dark);
    let table_field = TextField::new("data-transfer-file-target-table", &draft.target_table)
        .height(40.0)
        .pad_x(12.0)
        .radius(9.0)
        .text_style(mono_style())
        .placeholder(table)
        .label(t("transfer.mapping.targetTable"))
        .on_edit(|s: &mut AppState| &mut s.native_transfer.sql_file.target_table)
        .build(dark);
    let toolbar = row()
        .w_full()
        .gap(8.0)
        .center_y()
        .flex_wrap()
        .child(mapping_button(
            "data-transfer-auto-match",
            "transfer.mapping.autoMatch",
            dark,
            |s| {
                let form = &mut s.native_transfer.sql_file;
                form.columns.clear();
                form.skipped_columns.clear();
            },
        ))
        .child(mapping_button(
            "data-transfer-clear-unmapped",
            "transfer.mapping.clearUnmapped",
            dark,
            |s| {
                let form = &mut s.native_transfer.sql_file;
                form.skipped_columns.extend(
                    form.columns
                        .iter()
                        .filter(|(_, edit)| edit.text.trim().is_empty())
                        .map(|(name, _)| name.clone()),
                );
            },
        ));
    let column_width = |child: El| child.w(0.0).min_w(0.0).grow(1.0);
    let grid = col()
        .key("data-transfer-column-table")
        .w_full()
        .radius(12.0)
        .border(1.0, c.edge)
        .border_layout()
        .child(
            row()
                .w_full()
                .h(30.0)
                .px(12.0)
                .gap(12.0)
                .center_y()
                .fill(c.surface_alt)
                .border_sides([0.0, 0.0, 1.0, 0.0], c.edge)
                .child(column_width(header(
                    t("transfer.mapping.sourceColumn"),
                    dark,
                )))
                .child(column_width(header(
                    t("transfer.mapping.targetColumn"),
                    dark,
                )))
                .child(
                    row()
                        .w(64.0)
                        .center()
                        .child(header(t("transfer.mapping.skip"), dark)),
                ),
        )
        .children(columns.iter().enumerate().map(|(index, name)| {
            let fallback = TextEdit::new(name);
            let current = draft.columns.get(name).unwrap_or(&fallback);
            let edited = name.clone();
            let skipped = draft.skipped_columns.contains(name) || current.text.trim().is_empty();
            let toggle = name.clone();
            let mut column = row()
                .key(format!("data-transfer-column-row-{name}"))
                .w_full()
                .h(53.0)
                .px(12.0)
                .gap(12.0)
                .center_y()
                .child(column_width(mono(name, dark).truncate()))
                .child(column_width(
                    TextField::new(format!("data-transfer-file-column-{index}"), current)
                        .height(40.0)
                        .pad_x(12.0)
                        .radius(9.0)
                        .text_style(mono_style())
                        .label(name.clone())
                        .on_edit(move |s: &mut AppState| {
                            let form = &mut s.native_transfer.sql_file;
                            form.skipped_columns.remove(&edited);
                            form.columns
                                .entry(edited.clone())
                                .or_insert_with(|| TextEdit::new(&edited))
                        })
                        .build(dark),
                ))
                .child(
                    row().w(64.0).center().child(
                        Checkbox::new(format!("data-transfer-skip-{name}"), skipped)
                            .on_toggle(move |s: &mut AppState| {
                                let form = &mut s.native_transfer.sql_file;
                                if skipped {
                                    form.skipped_columns.remove(&toggle);
                                    let edit = form.columns.entry(toggle.clone()).or_default();
                                    if edit.text.trim().is_empty() {
                                        *edit = TextEdit::new(&toggle);
                                    }
                                } else {
                                    form.skipped_columns.insert(toggle.clone());
                                }
                            })
                            .build(kit(dark))
                            .label(format!("{} {name}", t("transfer.mapping.skip"))),
                    ),
                );
            if index + 1 < columns.len() {
                column = column.border_sides([0.0, 0.0, 1.0, 0.0], c.edge);
            }
            column
        }));
    let mut editor = col()
        .w_full()
        .gap(12.0)
        .child(
            col()
                .gap(4.0)
                .w_full()
                .child(muted(t("transfer.mapping.targetTable"), dark))
                .child(table_field),
        )
        .child(toolbar)
        .child(grid);
    if let Some(error) = super::wizard_sql_file::error(state, dark) {
        editor = editor.child(error);
    }
    editor
}

fn mapping_button(key: &'static str, label: &str, dark: bool, action: fn(&mut AppState)) -> El {
    focused_enter(
        Button::new(t(label))
            .variant(ButtonVariant::Ghost)
            .control_size(ControlSize::Small)
            .on_press(action)
            .build(kit(dark))
            .key(key),
        key.to_owned(),
        move |state: &mut AppState, _: &mut Tx| action(state),
    )
}

fn file_target<'a>(state: &'a AppState, source_table: &'a str) -> &'a str {
    let target = state.native_transfer.sql_file.target_table.text.trim();
    if target.is_empty() {
        source_table
    } else {
        target
    }
}

fn caption(message: impl Into<String>, dark: bool) -> El {
    text(message.into())
        .font(TextStyle::new(14.0, 400.0).lh(20.0))
        .color(colors(dark).fg)
        .wrap()
}

fn muted(message: impl Into<String>, dark: bool) -> El {
    text(message.into())
        .font(TextStyle::new(13.0, 400.0).lh(20.0))
        .color(colors(dark).fg_muted)
        .wrap()
}

fn header(message: &str, dark: bool) -> El {
    text(message.to_uppercase())
        .font(TextStyle::new(11.0, 600.0).lh(16.0).tracking(0.55))
        .color(colors(dark).fg_muted)
        .truncate()
}

fn mono_style() -> TextStyle {
    TextStyle::new(12.0, 400.0).lh(16.0).family(Family::Mono)
}

fn mono(message: &str, dark: bool) -> El {
    text(message).font(mono_style()).color(colors(dark).fg)
}
