//! The Sync Objects step projects the active native catalogs into the shared mapping panel.
use crate::ui::layout;
use crate::ui::layout::Flexible;
use crate::ui::typography::styled_text;
use std::collections::BTreeSet;

use datazen_ui_api::{
    native_data_sync::TablePair,
    native_transfer::{TransferChoice, TransferEndpoint, TransferSide},
};
use rune::{col, El, ScrollSpec, Tx};

use crate::{
    i18n::t,
    native_transfer_state::{EndpointState, MigrationStep, NativeTool},
    state_def::AppState,
    ui::theme::{app_theme, colors},
    views::data_sync::{
        data_sync_compare_step::{DataSyncMappingStatus, DataSyncTableResult, SyncState},
        data_sync_objects_step::DataSyncObjectsStep,
    },
};

use super::{sync_history_scope, wizard_sync_scope};

pub(super) fn object_selected(state: &AppState) -> bool {
    !selected_tables(state).is_empty()
}

pub(super) fn selected_tables(state: &AppState) -> Vec<TablePair> {
    let draft = &state.native_transfer;
    if draft.needs_sync_scope_review() {
        return Vec::new();
    }
    let Some(anchor) = selected_pair(state) else {
        return Vec::new();
    };
    let mut mappings = mapping_candidates(state, &anchor);
    if state.using_formal_sync() && draft.sync_recovery_scope.is_none() {
        let Some(inspections) = draft.formal_sync.mapping_inspections.as_ref() else {
            return Vec::new();
        };
        mappings.retain(|table| {
            inspections.iter().any(|inspection| {
                inspection.table == *table && inspection.incompatible_reason.is_none()
            })
        });
    }
    mappings
        .into_iter()
        .filter(|pair| !draft.sync_excluded_tables.contains(&pair.source_table))
        .collect()
}

pub(crate) fn sync_tables_for_profile(
    state: &AppState,
) -> Option<Vec<datazen_ui_api::native_migration_profiles::Table>> {
    let Some(anchor) = selected_pair(state) else {
        return Some(Vec::new());
    };
    mapping_candidates(state, &anchor)
        .into_iter()
        .map(|pair| {
            let enabled = !state
                .native_transfer
                .sync_excluded_tables
                .contains(&pair.source_table);
            let source_selection = state.formal_sync_scope(&pair.source_table).ok()?;
            Some(datazen_ui_api::native_migration_profiles::Table {
                source_table: pair.source_table,
                target_table: pair.target_table,
                enabled,
                create_new: false,
                target_type_overrides: Vec::new(),
                ddl_override: None,
                columns: Vec::new(),
                source_selection,
            })
        })
        .collect()
}

fn selected_endpoint(endpoint: &EndpointState) -> Option<TransferEndpoint> {
    let catalog = endpoint.catalog.as_ref()?;
    if endpoint.loading
        || endpoint.error.is_some()
        || endpoint.active.as_ref() != Some(&catalog.choice)
        || catalog.identity.is_empty()
    {
        return None;
    }
    let selected = endpoint.endpoint()?;
    catalog.tables.contains(&selected.table).then_some(selected)
}

fn selected_pair(state: &AppState) -> Option<(TransferEndpoint, TransferEndpoint)> {
    let draft = &state.native_transfer;
    if draft.tool != NativeTool::SyncPreview
        || !(state.formal_sync_ready() || draft.comparison_request().is_ok())
    {
        return None;
    }
    selected_endpoint(&draft.source).zip(selected_endpoint(&draft.target))
}

/// Catalog table names are exact within their already resolved database and schema.
/// The explicitly selected anchor reserves both of its names for this mapping.
pub(super) fn mapping_candidates(
    state: &AppState,
    (source, target): &(TransferEndpoint, TransferEndpoint),
) -> Vec<TablePair> {
    let mut candidates = vec![TablePair {
        source_table: source.table.clone(),
        target_table: target.table.clone(),
    }];
    let draft = &state.native_transfer;
    if draft.sync_recovery_scope.is_some() || !state.using_formal_sync() {
        return candidates;
    }
    let (Some(source_catalog), Some(target_catalog)) =
        (&draft.source.catalog, &draft.target.catalog)
    else {
        return candidates;
    };
    if let Some(saved) = &draft.sync_profile_pairs {
        return saved
            .iter()
            .filter(|pair| {
                source_catalog.tables.contains(&pair.source_table)
                    && target_catalog.tables.contains(&pair.target_table)
            })
            .cloned()
            .collect();
    }
    let source_names = source_catalog.tables.iter().collect::<BTreeSet<_>>();
    let target_names = target_catalog.tables.iter().collect::<BTreeSet<_>>();
    candidates.extend(
        source_names
            .intersection(&target_names)
            .copied()
            .filter(|table| !table.is_empty() && *table != &source.table && *table != &target.table)
            .map(|table| TablePair {
                source_table: table.clone(),
                target_table: table.clone(),
            }),
    );
    candidates
}

pub(super) fn selected_mapping_candidates(state: &AppState) -> Vec<TablePair> {
    selected_pair(state)
        .map(|anchor| mapping_candidates(state, &anchor))
        .unwrap_or_default()
}

pub(super) fn view(state: &AppState, dark: bool, layer: &mut Vec<El>) -> El {
    let draft = &state.native_transfer;
    let mapping_inspecting = state.using_formal_sync()
        && draft.sync_recovery_scope.is_none()
        && (draft.formal_sync.inspecting_mappings()
            || draft.formal_sync.mapping_inspections.is_none());
    let reading = draft.source.loading || draft.target.loading || mapping_inspecting;
    let pair = selected_pair(state);
    let candidates = pair
        .as_ref()
        .map(|anchor| mapping_candidates(state, anchor))
        .unwrap_or_default();
    let rows = candidates
        .iter()
        .map(|mapping| {
            let inspected = (state.using_formal_sync() && draft.sync_recovery_scope.is_none())
                .then(|| draft.formal_sync.mapping_inspections.as_ref())
                .flatten()
                .and_then(|inspections| {
                    inspections
                        .iter()
                        .find(|inspection| inspection.table == *mapping)
                });
            DataSyncTableResult {
                source_table: mapping.source_table.clone(),
                target_table: mapping.target_table.clone(),
                status: if inspected.is_some_and(|row| row.incompatible_reason.is_some()) {
                    DataSyncMappingStatus::Incompatible
                } else {
                    DataSyncMappingStatus::Matched
                },
                incompatible_reason: inspected.and_then(|row| row.incompatible_reason.clone()),
                ..Default::default()
            }
        })
        .collect();
    let phase = if reading {
        SyncState::Inspecting
    } else {
        SyncState::Idle
    };
    let mut step =
        DataSyncObjectsStep::<AppState>::new(phase, rows, draft.sync_excluded_tables.clone())
            .dark(dark)
            .on_toggle_disabled(move |state, table| {
                let Some(anchor) = pair.as_ref() else { return };
                if state.native_transfer.step != MigrationStep::Objects
                    || state.native_transfer.busy()
                    || pair != selected_pair(state)
                    || !mapping_candidates(state, anchor)
                        .iter()
                        .any(|row| row.source_table == table)
                {
                    return;
                }
                let excluded = &mut state.native_transfer.sync_excluded_tables;
                if !excluded.remove(&table) {
                    excluded.insert(table);
                }
            });
    step = step
        .on_open_schema_diff_tx(|state, tx| {
            open_migration_tool(
                state,
                tx,
                crate::native_transfer_state::NativeTool::SchemaDiff,
            )
        })
        .on_open_data_transfer_tx(|state, tx| {
            open_migration_tool(
                state,
                tx,
                crate::native_transfer_state::NativeTool::Transfer,
            )
        });
    if state.using_formal_sync() && draft.sync_recovery_scope.is_none() {
        let editor = draft
            .formal_sync
            .scope_table
            .as_ref()
            .filter(|table| candidates.contains(table))
            .map(|table| {
                (
                    table.source_table.clone(),
                    wizard_sync_scope::view(state, table, dark, layer),
                )
            });
        let endpoints = selected_pair(state);
        step = step
            .scope_editor(move |source| {
                editor
                    .as_ref()
                    .filter(|(table, _)| table == source)
                    .map(|(_, editor)| editor.clone())
            })
            .on_toggle_filter_editor(move |state, table| {
                let Some(anchor) = endpoints.as_ref() else {
                    return;
                };
                if endpoints == selected_pair(state) {
                    if let Some(pair) = mapping_candidates(state, anchor)
                        .into_iter()
                        .find(|pair| pair.source_table == table)
                    {
                        state.toggle_formal_sync_scope(pair);
                    }
                }
            });
    }
    let theme = app_theme(dark);
    let choices = if reading {
        None
    } else {
        table_choices(state, dark)
    };
    layout::flexible_stack("data-sync-objects", 12.0)
        .children(sync_history_scope::view(state, theme, dark))
        .child(step.build(dark))
        // Formal Sync already exposes the full inspect mapping list here;
        // the endpoint table pickers duplicate that selection surface.
        .children(if state.using_formal_sync() {
            None
        } else {
            server_table_choices(state, dark)
        })
        .children(choices)
}

fn open_migration_tool(state: &mut AppState, tx: &mut Tx, tool: NativeTool) {
    #[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
    {
        let opener = state
            .native_sync_child_lifetime
            .as_ref()
            .and_then(|lifetime| lifetime.opener.clone());
        let open = move |parent: &mut AppState, parent_tx: &mut Tx| match tool {
            NativeTool::SchemaDiff => {
                crate::app::native_sync_window::open_schema_or_focus(parent, parent_tx);
            }
            NativeTool::Transfer => {
                crate::app::native_sync_window::open_transfer_or_focus(parent, parent_tx);
            }
            NativeTool::SyncPreview => {}
        };
        if let Some(opener) = opener {
            opener.update(open);
        } else {
            open(state, tx);
        }
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
    {
        let _ = (state, tx, tool);
    }
}

/// Server catalogs already carry the full table list. Let users choose the
/// Native Sync anchor directly, using the same table selection action as the
/// migration endpoint picker; SQLite keeps its identity-checked file picker.
fn server_table_choices(state: &AppState, dark: bool) -> Option<El> {
    let theme = app_theme(dark);
    let mut sections = Vec::new();
    for (side, caption) in [
        (TransferSide::Source, "sync.source"),
        (TransferSide::Target, "sync.target"),
    ] {
        let endpoint = state.native_transfer.side(side);
        let Some(catalog) = endpoint
            .catalog
            .as_ref()
            .filter(|catalog| catalog.sql_scope.is_some() && !catalog.tables.is_empty())
        else {
            continue;
        };
        if catalog.tables.len() <= 1 && catalog.choice.table.is_some() {
            continue;
        }
        let current = catalog.choice.table.as_deref();
        let identity = catalog.identity.clone();
        let scope = catalog.sql_scope.clone();
        let choices = catalog.tables.iter().fold(
            layout::full_column(format!("data-sync-{}-server-table-options", side.key()))
                .max_h(112.0)
                .gap(2.0)
                .scroll(ScrollSpec::default()),
            |options, table| {
                let selected = current == Some(table.as_str());
                let choice = TransferChoice {
                    table: Some(table.clone()),
                    ..catalog.choice.clone()
                };
                let expected_table = table.clone();
                let expected_identity = identity.clone();
                let expected_scope = scope.clone();
                options.child(
                    super::button(
                        format!("data-sync-{}-pick-table-{table}", side.key()),
                        if selected {
                            format!("✓ {table}")
                        } else {
                            table.clone()
                        },
                        theme,
                        move |state| {
                            let current = state.native_transfer.side(side).catalog.as_ref();
                            if current.is_some_and(|catalog| {
                                catalog.identity == expected_identity
                                    && catalog.sql_scope == expected_scope
                                    && catalog.tables.contains(&expected_table)
                            }) {
                                state.choose_transfer(side, choice.clone());
                            }
                        },
                    )
                    .w_full(),
                )
            },
        );
        sections.push(
            layout::stack(format!("data-sync-{}-server-tables", side.key()), 4.0)
                .child(styled_text(
                    t(caption),
                    crate::ui::typography::SMALL_SEMIBOLD,
                    colors(dark).fg_muted,
                ))
                .child(choices),
        );
    }
    (!sections.is_empty())
        .then(|| layout::stack("data-sync-server-table-choices", 8.0).children(sections))
}

/// Keep the existing picker for a recovered scope or catalogs with alternatives.
fn table_choices(state: &AppState, dark: bool) -> Option<El> {
    let native = &state.native_transfer;
    let has_options = |side: TransferSide| {
        native
            .named_sqlite_catalog_lease(NativeTool::SyncPreview, side)
            .is_some_and(|(_, catalog)| catalog.tables.len() > 1 || catalog.choice.table.is_none())
    };
    let theme = app_theme(dark);
    let mut options = Vec::new();
    for (side, label) in [
        (TransferSide::Source, "sync.source"),
        (TransferSide::Target, "sync.target"),
    ] {
        if has_options(side) || native.side(side).error.is_some() {
            let panel = col().fit_width().gap(8.0).child(styled_text(
                t(label),
                crate::ui::typography::SMALL_SEMIBOLD,
                colors(dark).fg_muted,
            ));
            options.push(super::endpoint_details(panel, state, side, theme, false));
        }
    }
    (!options.is_empty()).then(|| col().w_full().gap(16.0).children(options))
}

#[cfg(test)]
mod tests;
