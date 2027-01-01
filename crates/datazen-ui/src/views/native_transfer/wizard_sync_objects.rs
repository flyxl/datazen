//! The Sync Objects step projects the active native catalogs into the shared mapping panel.
use crate::ui::layout;
use crate::ui::layout::Flexible;
use crate::ui::typography::styled_text;
use std::collections::BTreeSet;

use datazen_ui_api::{
    native_data_sync::{MappingInspection, TablePair},
    native_transfer::{TransferChoice, TransferEndpoint, TransferSide},
};
use rune::{col, El, ScrollSpec, Tx};

use crate::{
    i18n::t,
    native_transfer_state::{EndpointState, MigrationStep, NativeTool},
    state_def::AppState,
    ui::theme::{app_theme, colors},
    views::data_sync::{
        data_sync_compare_step::DataSyncMappingStatus, data_sync_objects_step::DataSyncObjectsStep,
    },
};

use super::{sync_history_scope, wizard_sync_scope};

type PairNames<'a> = (&'a str, &'a str);

fn names(pair: &TablePair) -> PairNames<'_> {
    (&pair.source_table, &pair.target_table)
}

fn owned_pair((source, target): PairNames<'_>) -> TablePair {
    TablePair {
        source_table: source.to_owned(),
        target_table: target.to_owned(),
    }
}

pub(super) fn object_selected(state: &AppState) -> bool {
    selected_pair(state).is_some_and(|anchor| !selected_names(state, &anchor).is_empty())
}

pub(super) fn selected_tables(state: &AppState) -> Vec<TablePair> {
    selected_pair(state)
        .map(|anchor| {
            selected_names(state, &anchor)
                .into_iter()
                .map(owned_pair)
                .collect()
        })
        .unwrap_or_default()
}

fn selected_names<'a>(
    state: &'a AppState,
    anchor: &'a (TransferEndpoint, TransferEndpoint),
) -> Vec<PairNames<'a>> {
    let draft = &state.native_transfer;
    if draft.needs_sync_scope_review() {
        return Vec::new();
    }
    let mut mappings = mapping_names(state, anchor);
    if state.using_formal_sync() && draft.sync_recovery_scope.is_none() {
        let Some(rows) = inspected_mappings(state) else {
            return Vec::new();
        };
        mappings.retain(|&table| matched_mapping(rows, table));
    }
    mappings.retain(|(source, _)| !draft.sync_excluded_tables.contains(*source));
    mappings
}

fn inspected_mappings(state: &AppState) -> Option<&[MappingInspection]> {
    let draft = &state.native_transfer;
    if draft.formal_sync.mapping_includes_unmapped == draft.sync_profile_pairs.is_none() {
        draft.formal_sync.mapping_inspections.as_deref()
    } else {
        None
    }
}

fn matched_mapping(rows: &[MappingInspection], table: PairNames<'_>) -> bool {
    rows.iter().any(|row| {
        names(&row.table) == table
            && row.status == DataSyncMappingStatus::Matched
            && row.incompatible_reason.is_none()
    })
}

fn can_use_mapping(state: &AppState, table: PairNames<'_>) -> bool {
    !state.using_formal_sync()
        || state.native_transfer.sync_recovery_scope.is_some()
        || inspected_mappings(state).is_some_and(|rows| matched_mapping(rows, table))
}

pub(crate) fn sync_tables_for_profile(
    state: &AppState,
) -> Option<Vec<datazen_ui_api::native_migration_profiles::Table>> {
    let Some(anchor) = selected_pair(state) else {
        return Some(Vec::new());
    };
    mapping_names(state, &anchor)
        .into_iter()
        .map(|(source, target)| {
            let enabled = !state.native_transfer.sync_excluded_tables.contains(source);
            let source_selection = state.formal_sync_scope(source).ok()?;
            Some(datazen_ui_api::native_migration_profiles::Table {
                source_table: source.to_owned(),
                target_table: target.to_owned(),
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
fn mapping_names<'a>(
    state: &'a AppState,
    (source, target): &'a (TransferEndpoint, TransferEndpoint),
) -> Vec<PairNames<'a>> {
    let mut candidates: Vec<PairNames<'_>> = vec![(&source.table, &target.table)];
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
            .map(names)
            .collect();
    }
    let source_names = source_catalog.tables.iter().collect::<BTreeSet<_>>();
    let target_names = target_catalog.tables.iter().collect::<BTreeSet<_>>();
    candidates.extend(
        source_names
            .intersection(&target_names)
            .copied()
            .filter(|table| !table.is_empty() && *table != &source.table && *table != &target.table)
            .map(|table| (table.as_str(), table.as_str())),
    );
    candidates
}

pub(super) fn selected_mapping_candidates(state: &AppState) -> Vec<TablePair> {
    selected_pair(state)
        .map(|anchor| {
            mapping_names(state, &anchor)
                .into_iter()
                .map(owned_pair)
                .collect()
        })
        .unwrap_or_default()
}

/// Preserve the candidate order and the actual automatic single-side tail.
fn mapping_rows<'a>(
    inspections: Option<&'a [MappingInspection]>,
    candidates: &[PairNames<'_>],
    include_unmapped: bool,
) -> Vec<&'a MappingInspection> {
    let Some(inspections) = inspections else {
        return Vec::new();
    };
    let mut rows: Vec<_> = candidates
        .iter()
        .filter_map(|&table| inspections.iter().find(|row| names(&row.table) == table))
        .collect();
    if include_unmapped {
        rows.extend(inspections.iter().filter(|row| match row.status {
            DataSyncMappingStatus::UnmappedSource => {
                !row.table.source_table.is_empty() && row.table.target_table.is_empty()
            }
            DataSyncMappingStatus::UnmappedTarget => {
                row.table.source_table.is_empty() && !row.table.target_table.is_empty()
            }
            _ => false,
        }));
    }
    rows
}

pub(super) fn view(state: &AppState, dark: bool, layer: &mut Vec<El>) -> El {
    let draft = &state.native_transfer;
    let formal = state.using_formal_sync() && draft.sync_recovery_scope.is_none();
    let inspections = formal.then(|| inspected_mappings(state)).flatten();
    let mapping_inspecting =
        formal && (draft.formal_sync.inspecting_mappings() || inspections.is_none());
    let reading = draft.source.loading || draft.target.loading || mapping_inspecting;
    let pair = selected_pair(state);
    let candidates = pair
        .as_ref()
        .map(|anchor| mapping_names(state, anchor))
        .unwrap_or_default();
    // The nonformal/recovery path has only its explicitly selected anchor.
    // The formal path borrows the exact inspected verdicts in candidate order.
    let anchor_row = candidates
        .first()
        .copied()
        .filter(|_| !formal)
        .map(|table| MappingInspection {
            table: owned_pair(table),
            status: DataSyncMappingStatus::Matched,
            incompatible_reason: None,
        });
    let rows = if formal {
        mapping_rows(
            inspections,
            &candidates,
            pair.is_some() && draft.sync_profile_pairs.is_none(),
        )
    } else {
        anchor_row.iter().collect()
    };
    let toggle_pair = pair.clone();
    let mut step = DataSyncObjectsStep::<AppState>::new(
        reading,
        rows,
        &draft.sync_excluded_tables,
        |state, tx| open_migration_tool(state, tx, NativeTool::SchemaDiff),
        |state, tx| open_migration_tool(state, tx, NativeTool::Transfer),
    )
    .dark(dark)
    .on_toggle_disabled(move |state, table| {
        let Some(anchor) = toggle_pair.as_ref() else {
            return;
        };
        if state.native_transfer.step != MigrationStep::Objects
            || state.native_transfer.busy()
            || toggle_pair != selected_pair(state)
            || !mapping_names(state, anchor)
                .into_iter()
                .any(|row| row.0 == table && can_use_mapping(state, row))
        {
            return;
        }
        let excluded = &mut state.native_transfer.sync_excluded_tables;
        if !excluded.remove(&table) {
            excluded.insert(table);
        }
    });
    if state.using_formal_sync() && draft.sync_recovery_scope.is_none() {
        let editor = draft
            .formal_sync
            .scope_table
            .as_ref()
            .filter(|table| {
                candidates.contains(&names(table))
                    && matched_mapping(inspections.unwrap_or_default(), names(table))
                    && !draft.sync_excluded_tables.contains(&table.source_table)
            })
            .map(|table| {
                (
                    table.source_table.clone(),
                    wizard_sync_scope::view(state, table, dark, layer),
                )
            });
        let endpoints = pair;
        step = step.scope_editor(
            move |source| {
                editor
                    .as_ref()
                    .filter(|(table, _)| table == source)
                    .map(|(_, editor)| editor.clone())
            },
            move |state, table| {
                let Some(anchor) = endpoints.as_ref() else {
                    return;
                };
                if endpoints == selected_pair(state) {
                    if state.native_transfer.sync_excluded_tables.contains(&table) {
                        return;
                    }
                    if let Some(pair) = mapping_names(state, anchor)
                        .into_iter()
                        .find(|&pair| pair.0 == table && can_use_mapping(state, pair))
                        .map(owned_pair)
                    {
                        state.toggle_formal_sync_scope(pair);
                    }
                }
            },
        );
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
    // The mapping buttons are the same real navigation actions as the Tools menu.
    // A child uses the parent to keep its own inspected draft intact.
    let open = move |parent: &mut AppState, _parent_tx: &mut Tx| match tool {
        NativeTool::SchemaDiff => {
            #[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
            if crate::app::native_sync_window::open_schema_or_focus(parent, _parent_tx) {
                return;
            }
            crate::views::shell_menu::open_embedded_schema_diff(parent);
        }
        NativeTool::Transfer => {
            #[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
            if crate::app::native_sync_window::open_transfer_or_focus(parent, _parent_tx) {
                return;
            }
            crate::views::shell_menu::open_embedded_data_transfer(parent);
        }
        NativeTool::SyncPreview => {}
    };
    #[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
    if let Some(opener) = state
        .native_sync_child_lifetime
        .as_ref()
        .and_then(|lifetime| lifetime.opener.clone())
    {
        opener.update(open);
        return;
    }
    open(state, tx);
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
            .named_file_catalog_lease(NativeTool::SyncPreview, side)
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
