//! Live SQLite transfer, schema diff and sync preview, separate from demo tools.
use super::{data_transfer::column_mapping_editor::ColumnMappingEditor, settings::backup_section};
use crate::i18n::t;
use crate::{native_transfer_state::NativeTool, state_def::AppState};
use datazen_ui_api::native_transfer::{TransferChoice, TransferSide, NATIVE_SYNC_ROW_LIMIT};
use rune::tok::{self, type_};
use rune::{col, row, text, El, ScrollSpec, Tx};

mod endpoint_pair;
mod history;
pub(crate) mod limitations;
mod named_compare_tables;
mod schema_diff_endpoints;
mod sqlite_transfer_tables;
mod sync_history_scope;
pub(crate) mod wizard;
mod wizard_chrome;
mod wizard_database;
mod wizard_database_result;
mod wizard_endpoints;
mod wizard_profiles;
mod wizard_schema;
mod wizard_schema_config;
mod wizard_schema_objects;
mod wizard_sync;
mod wizard_sync_objects;
mod wizard_sync_scope;
mod wizard_transfer_ddl;
mod wizard_transfer_dialogs;
mod wizard_transfer_source;
mod wizard_transfer_views;
pub(crate) use wizard_sync_objects::sync_tables_for_profile;
mod wizard_sql_file;
mod worker_error;

fn available_profiles(state: &AppState) -> Vec<datazen_ui_api::ConnectionProfile> {
    state
        .visible_connections()
        .into_iter()
        .filter(|profile| {
            profile.engine == "sqlite"
                || ((state.native_transfer.tool == NativeTool::Transfer
                    || (state.native_transfer.tool == NativeTool::SchemaDiff
                        && state.desktop.supports_native_schema_deploy())
                    || (state.native_transfer.tool == NativeTool::SyncPreview
                        && state.desktop.supports_native_data_sync()))
                    && matches!(profile.engine.as_str(), "postgresql" | "mysql"))
        })
        .collect()
}

#[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
pub(crate) fn supports_sync_source(state: &AppState, id: &str) -> bool {
    crate::components::menu_bar::product_feature_enabled("dataSync")
        && state.desktop.supports_native_transfer()
        && state.desktop_connections.as_ref().is_some_and(|profiles| {
            profiles.iter().any(|profile| {
                profile.id == id
                    && matches!(profile.engine.as_str(), "sqlite" | "postgresql" | "mysql")
            })
        })
}

pub(super) fn button(
    key: impl Into<String>,
    label: impl Into<String>,
    theme: tok::Theme,
    on_press: impl Fn(&mut AppState) + 'static,
) -> El {
    let label = label.into();
    row()
        .key(key.into())
        .h(24.0)
        .px(8.0)
        .center_y()
        .radius(crate::ui::BUTTON_RADIUS)
        .fill(theme.control_off)
        .hover(theme.hover)
        .role("button")
        .focusable(true)
        .label(label.clone())
        .child(text(label).font(type_::LABEL).color(theme.text))
        .on_press(on_press)
}

/// The Tools tool button with a Tx-aware press, for the actions that
/// open another window (the detached Backup window's opener).
pub(super) fn button_tx(
    key: impl Into<String>,
    label: impl Into<String>,
    theme: tok::Theme,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    let label = label.into();
    row()
        .key(key.into())
        .h(24.0)
        .px(8.0)
        .center_y()
        .radius(crate::ui::BUTTON_RADIUS)
        .fill(theme.control_off)
        .hover(theme.hover)
        .role("button")
        .focusable(true)
        .label(label.clone())
        .child(text(label).font(type_::LABEL).color(theme.text))
        .on_press_tx(on_press)
}

pub(super) fn label(key: &str, value: impl Into<String>, theme: tok::Theme) -> El {
    text(value.into())
        .key(key)
        .font(type_::LABEL)
        .w_full()
        .color(theme.text)
}

fn endpoint(state: &AppState, side: TransferSide, theme: tok::Theme) -> El {
    let prefix = side.key();
    let endpoint = state.native_transfer.side(side);
    let mut panel = col()
        .key(format!("native-transfer-{prefix}"))
        .w_full()
        .gap(5.0);
    panel = panel.child(label(
        "native-transfer-side",
        if side == TransferSide::Source {
            "Source"
        } else {
            "Target"
        },
        theme,
    ));
    let mut list = row().w_full().gap(5.0).flex_wrap();
    for profile in available_profiles(state) {
        let connection_id = profile.id.clone();
        let selected = endpoint
            .active
            .as_ref()
            .is_some_and(|choice| choice.connection_id == connection_id);
        let caption = if selected {
            format!("✓ {}", profile.name)
        } else {
            profile.name.clone()
        };
        list = list.child(button(
            format!("native-transfer-{prefix}-profile-{connection_id}"),
            caption,
            theme,
            move |state| {
                state.choose_transfer(
                    side,
                    TransferChoice {
                        requested_scope: None,
                        connection_id: connection_id.clone(),
                        table: None,
                    },
                );
            },
        ));
    }
    endpoint_details(panel.child(list), state, side, theme, true)
}

fn endpoint_details(
    mut panel: El,
    state: &AppState,
    side: TransferSide,
    theme: tok::Theme,
    quick: bool,
) -> El {
    let prefix = side.key();
    let endpoint = state.native_transfer.side(side);
    if endpoint.loading {
        return panel.child(label("native-transfer-loading", "Reading catalog…", theme));
    }
    if let Some(error) = &endpoint.error {
        let panel = panel.child(label(
            "native-transfer-endpoint-error",
            error.clone(),
            theme,
        ));
        return panel.children(schema_diff_endpoints::retry_action(state, side, theme));
    }
    let Some(catalog) = &endpoint.catalog else {
        return panel;
    };
    if let Some(scope) = &catalog.sql_scope {
        let namespace = scope.schema.as_ref().map_or_else(
            || scope.database.clone(),
            |schema| format!("{} / {schema}", scope.database),
        );
        panel = panel.child(label("native-transfer-selected-scope", namespace, theme));
    }
    let current = catalog
        .choice
        .table
        .as_deref()
        .unwrap_or_else(|| t("schemaTree.noTables"));
    panel = panel.child(label("native-transfer-selected-table", current, theme));
    if state.native_transfer.tool != NativeTool::Transfer {
        panel = panel.children(named_compare_tables::mount(state, side, theme));
    } else if catalog.sql_scope.is_some() {
        let mut list = row().w_full().gap(5.0).flex_wrap();
        for table in &catalog.tables {
            let choice = TransferChoice {
                table: Some(table.clone()),
                ..catalog.choice.clone()
            };
            list = list.child(button(
                format!("native-transfer-{prefix}-pick-table-{table}"),
                table.clone(),
                theme,
                move |state| state.choose_transfer(side, choice.clone()),
            ));
        }
        panel = panel.child(list);
    } else if !catalog.tables.is_empty() {
        panel = panel.children(sqlite_transfer_tables::mount(state, side, theme));
        let next = catalog
            .tables
            .iter()
            .position(|t| t == current)
            .map_or(0, |i| (i + 1) % catalog.tables.len());
        let choice = TransferChoice {
            table: Some(catalog.tables[next].clone()),
            ..catalog.choice.clone()
        };
        if quick {
            panel = panel.child(button(
                format!("native-transfer-{prefix}-table"),
                "Next table",
                theme,
                move |state| state.choose_transfer(side, choice.clone()),
            ));
        }
    }
    if let Some(column) = endpoint.selected_column().filter(|_| {
        quick
            && state.native_transfer.tool == NativeTool::Transfer
            && !state.native_transfer.mapping.open
    }) {
        panel = panel.child(button(
            format!("native-transfer-{prefix}-column"),
            format!("Column: {column}"),
            theme,
            move |state| {
                state.native_transfer.step_column(side);
            },
        ));
    }
    if side == TransferSide::Target
        && catalog.read_only
        && state.native_transfer.tool == NativeTool::Transfer
    {
        panel = panel.child(label(
            "native-transfer-read-only",
            "Target is read-only",
            theme,
        ));
    }
    panel
}

pub(super) fn view(
    state: &AppState,
    theme: tok::Theme,
    dark: bool,
    root_layer: &mut Vec<El>,
) -> El {
    let transfer = &state.native_transfer;
    let mut tools = row()
        .gap(8.0)
        .child(button(
            "native-tool-transfer",
            "Data Transfer",
            theme,
            |s| {
                s.show_native_transfer_tool(NativeTool::Transfer);
            },
        ))
        .child(button(
            "native-tool-schema-diff",
            "Schema Diff",
            theme,
            |s| {
                s.show_native_transfer_tool(NativeTool::SchemaDiff);
            },
        ))
        .child(button("native-tool-data-sync", "Data Sync", theme, |s| {
            s.show_native_transfer_tool(NativeTool::SyncPreview);
        }));
    if state.supports_tools_backup() {
        tools = tools.child(button_tx(
            "native-tool-backup",
            t("common.backupDatabase"),
            theme,
            |state: &mut AppState, tx: &mut Tx| {
                #[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
                if crate::app::native_backup_window::open_backup_or_focus(state, tx) {
                    return;
                }
                state.open_native_backup_tool();
            },
        ));
    }
    let page = col()
        .key("native-transfer")
        .w_full()
        .h_full()
        .min_h(0.0)
        .gap(9.0)
        .padding(10.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .child(tools);
    if state.native_tools_backup_open && state.supports_tools_backup() {
        return page.child(backup_section(state, theme));
    }
    let title = match transfer.tool {
        NativeTool::SchemaDiff => "common.schemaDiff",
        NativeTool::SyncPreview => "common.dataSyncTitle",
        NativeTool::Transfer => "common.dataTransfer",
    };
    let (title, history_layer) = history::header(state, theme, dark, t(title), None);
    root_layer.extend(history_layer);
    limitations::mount(state, dark, root_layer);
    let page = page.child(title);
    match transfer.tool {
        NativeTool::SchemaDiff => schema_diff_content(page, state, theme, dark, true),
        NativeTool::SyncPreview => sync_preview_content(page, state, theme, dark, true),
        NativeTool::Transfer => {
            let (page, layer) = transfer_content(page, state, theme, dark, true);
            rune_kit::root(page, layer)
        }
    }
}

fn transfer_content(
    page: El,
    state: &AppState,
    theme: tok::Theme,
    dark: bool,
    embedded: bool,
) -> (El, Vec<El>) {
    let transfer = &state.native_transfer;
    let mut layer = Vec::new();
    let mut page = page.child(label(
        "native-transfer-scope",
        "Insert into an existing table. No schema changes or overwrites.",
        theme,
    ));
    if let Some(approved) = &transfer.confirming {
        let caption = |id: &str| {
            state
                .visible_connections()
                .into_iter()
                .find(|p| p.id == id)
                .map_or_else(|| id.to_owned(), |p| p.name)
        };
        let reviewed_table = |endpoint: &datazen_ui_api::native_transfer::TransferEndpoint| {
            match &endpoint.sql_scope {
                Some(scope) => match &scope.schema {
                    Some(schema) => format!("{} / {schema} / {}", scope.database, endpoint.table),
                    None => format!("{} / {}", scope.database, endpoint.table),
                },
                None => endpoint.table.clone(),
            }
        };
        let reviewed = format!(
            "From {} / {} to {} / {}",
            caption(&approved.source.connection_id),
            reviewed_table(&approved.source),
            caption(&approved.target.connection_id),
            reviewed_table(&approved.target)
        );
        page = page.child(label("native-transfer-confirm", reviewed, theme));
        for (index, (left, right)) in approved.columns.iter().enumerate() {
            page = page.child(label(
                &format!("native-transfer-confirm-pair-{index}"),
                format!("{left} → {right}"),
                theme,
            ));
        }
        return (
            page.child(
                row()
                    .gap(8.0)
                    .child(button("native-transfer-yes", "Insert rows", theme, |s| {
                        s.start_transfer()
                    }))
                    .child(button(
                        "native-transfer-no",
                        "Cancel",
                        theme,
                        AppState::cancel_transfer_confirmation,
                    )),
            ),
            layer,
        );
    }
    if transfer.reviewing.is_some() {
        return (
            page.child(label(
                "native-transfer-reviewing",
                "Checking column compatibility…",
                theme,
            )),
            layer,
        );
    }
    if transfer.running {
        return (
            page.child(label(
                "native-transfer-running",
                "Transferring rows…",
                theme,
            )),
            layer,
        );
    }
    if embedded {
        page = page.child(endpoint_pair::view(state, theme, dark));
    }
    if embedded
        && [TransferSide::Source, TransferSide::Target]
            .into_iter()
            .all(|side| {
                transfer
                    .side(side)
                    .catalog
                    .as_ref()
                    .is_some_and(|c| c.choice.table.is_some())
            })
    {
        page = page.child(button(
            "native-transfer-toggle-column-editor",
            if transfer.mapping.open {
                "Use quick mapping"
            } else {
                "Edit column mappings"
            },
            theme,
            |s| s.native_transfer.toggle_mapping_editor(),
        ));
    }
    if transfer.mapping.open {
        page = page.child(
            col()
                .key("native-transfer-editor-pane")
                .w_full()
                .h(240.0)
                .shrink()
                .child(
                    ColumnMappingEditor::new(&transfer.mapping.editor)
                        .existing_table_only()
                        .editor_mut(|s: &mut AppState| &mut s.native_transfer.mapping.editor)
                        .on_change(|s, patch| s.native_transfer.change_editor_mappings(patch))
                        .build(dark, &mut layer),
                ),
        );
    } else {
        page = page.child(button(
            "native-transfer-map",
            "Map selected columns",
            theme,
            |s| s.native_transfer.add_pair(),
        ));
        for (index, (left, right)) in transfer.pairs.iter().enumerate() {
            page = page.child(
                row()
                    .gap(6.0)
                    .child(
                        text(format!("{left} → {right}"))
                            .key(format!("native-transfer-pair-{index}"))
                            .grow(1.0)
                            .min_w(0.0)
                            .font(type_::LABEL)
                            .color(theme.text),
                    )
                    .child(button(
                        format!("native-transfer-remove-{index}"),
                        "Remove",
                        theme,
                        move |s| s.native_transfer.remove_pair(index),
                    )),
            );
        }
    }
    if embedded {
        page = page.child(button(
            "native-transfer-review",
            "Review transfer",
            theme,
            AppState::review_native_transfer,
        ));
    }
    if !worker_error::mount(state, dark, &mut layer) {
        if let Some(error) = &transfer.error {
            page = page.child(label("native-transfer-error", error.clone(), theme));
        }
    }
    if let Some(rows) = transfer.inserted {
        page = page.child(label(
            "native-transfer-success",
            format!("Inserted {rows} rows."),
            theme,
        ));
    }
    (page, layer)
}

/// A successful read-only result is scoped to the exact catalog pair that
/// produced it. The endpoint controller retires the result on either change.
fn compared_tables(state: &AppState, key: &str, theme: tok::Theme) -> Option<El> {
    let profiles = state.visible_connections();
    let name = |side: TransferSide, fallback: &str| {
        let choice = &state.native_transfer.side(side).catalog.as_ref()?.choice;
        let profile = profiles
            .iter()
            .find(|profile| profile.id == choice.connection_id)
            .map_or(fallback, |profile| profile.name.as_str());
        Some(format!("{profile} / {}", choice.table.as_deref()?))
    };
    let source = name(TransferSide::Source, t("sync.source"))?;
    let target = name(TransferSide::Target, t("sync.target"))?;
    Some(label(key, format!("{source} → {target}"), theme))
}

fn schema_diff_content(
    page: El,
    state: &AppState,
    theme: tok::Theme,
    dark: bool,
    embedded: bool,
) -> El {
    let comparison = &state.native_transfer;
    let mut page = page
        .child(label(
            "native-schema-scope",
            "Read-only comparison of columns, named CHECK constraints and ordinary secondary indexes. No SQL is applied.",
            theme,
        ));
    if embedded {
        page = page.child(endpoint_pair::view(state, theme, dark));
    }
    if comparison.comparing_schema {
        return page.child(label(
            "native-schema-running",
            "Comparing table definitions…",
            theme,
        ));
    }
    if embedded {
        page = page.child(button(
            "native-schema-compare",
            "Compare table definitions",
            theme,
            AppState::compare_embedded_native_schema,
        ));
    }
    if let Some(error) = &comparison.schema_error {
        return page.child(label("native-schema-error", error.clone(), theme));
    }
    let Some(diff) = &comparison.schema_diff else {
        return page;
    };
    let page = page.children(compared_tables(
        state,
        "native-schema-comparison-tables",
        theme,
    ));
    if diff.missing_on_target.is_empty()
        && diff.extra_on_target.is_empty()
        && diff.changed.is_empty()
        && diff.objects.as_ref().is_some_and(|objects| {
            [&objects.checks, &objects.indexes]
                .into_iter()
                .all(|section| {
                    section.expected_on_target.is_empty() && section.unexpected_on_target.is_empty()
                })
        })
    {
        return page.child(label(
            "native-schema-equal",
            "No differences in the compared columns, named CHECK constraints or ordinary secondary indexes.",
            theme,
        ));
    }
    let mut results = col().key("native-schema-results").w_full().gap(4.0);
    for (key, heading, columns) in [
        ("missing", "Missing on target", &diff.missing_on_target),
        ("extra", "Extra on target", &diff.extra_on_target),
    ] {
        for (index, column) in columns.iter().enumerate() {
            results = results.child(label(
                &format!("native-schema-{key}-{index}"),
                format!("{heading}: {column}"),
                theme,
            ));
        }
    }
    for (index, (column, aspects)) in diff.changed.iter().enumerate() {
        results = results.child(label(
            &format!("native-schema-changed-{index}"),
            format!("Changed on target: {column} ({})", aspects.join(", ")),
            theme,
        ));
    }
    if let Some(objects) = &diff.objects {
        for (key, object, changes) in [
            ("check", "CHECK", &objects.checks),
            ("index", "Index", &objects.indexes),
        ] {
            for (side, heading, definitions) in [
                (
                    "expected",
                    "Expected on target",
                    &changes.expected_on_target,
                ),
                (
                    "unexpected",
                    "Unexpected on target",
                    &changes.unexpected_on_target,
                ),
            ] {
                for (index, (name, definition)) in definitions.iter().enumerate() {
                    results = results.child(label(
                        &format!("native-schema-{key}-{side}-{index}"),
                        format!("{heading}: {object} {name} ({definition})"),
                        theme,
                    ));
                }
            }
        }
    } else {
        results = results.child(label(
            "native-schema-unresolved",
            "Comparison incomplete: CHECK constraints and indexes were not compared.",
            theme,
        ));
        for (index, reason) in diff.unresolved.iter().enumerate() {
            results = results.child(label(
                &format!("native-schema-unresolved-{index}"),
                reason.clone(),
                theme,
            ));
        }
    }
    page.child(results)
}

fn sync_preview_content(
    page: El,
    state: &AppState,
    theme: tok::Theme,
    dark: bool,
    embedded: bool,
) -> El {
    let sync = &state.native_transfer;
    let mut page = page
        .child(label(
            "native-sync-scope",
            format!("Read-only preview. Matching columns and primary keys required; up to {NATIVE_SYNC_ROW_LIMIT} rows per table."),
            theme,
        ));
    if embedded {
        page = page.child(endpoint_pair::view(state, theme, dark));
    }
    if sync.previewing_sync {
        return page.child(label("native-sync-running", "Comparing rows…", theme));
    }
    if embedded {
        page = page.children(sync_history_scope::view(state, theme, dark));
        page = page.child(sync_history_scope::comparison_button(state, theme, dark));
    }
    if let Some(error) = &sync.sync_error {
        return page.child(label("native-sync-error", error.clone(), theme));
    }
    let Some(preview) = &sync.sync_preview else {
        return page;
    };
    let mut results = col()
        .key("native-sync-results")
        .w_full()
        .gap(4.0)
        .children(compared_tables(
            state,
            "native-sync-comparison-tables",
            theme,
        ));
    for (key, caption, count) in [
        ("native-sync-insert", "Would insert", preview.source_only),
        ("native-sync-update", "Would update", preview.changed),
        ("native-sync-unchanged", "Unchanged", preview.unchanged),
        (
            "native-sync-target-only",
            "Target-only (kept)",
            preview.target_only,
        ),
    ] {
        results = results.child(label(key, format!("{caption}: {count}"), theme));
    }
    if !preview.changed_columns.is_empty() || preview.omitted_changed_columns != 0 {
        let mut detail = col()
            .key("native-sync-updated-columns")
            .w_full()
            .gap(4.0)
            .child(label(
                "native-sync-updated-columns-heading",
                "Updated rows by changed column",
                theme,
            ));
        for (index, (name, count)) in preview.changed_columns.iter().enumerate() {
            detail = detail.child(label(
                &format!("native-sync-updated-column-{index}"),
                format!("{name}: {count}"),
                theme,
            ));
        }
        if preview.omitted_changed_columns > 0 {
            detail = detail.child(label(
                "native-sync-updated-columns-omitted",
                format!(
                    "Additional changed columns not shown: {}",
                    preview.omitted_changed_columns
                ),
                theme,
            ));
        }
        results = results.child(detail);
    }
    page.child(results)
}
