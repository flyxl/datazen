//! The Sync Objects step projects the active native catalogs into the shared mapping panel.
use std::collections::BTreeSet;

use datazen_ui_api::{
    native_data_sync::TablePair,
    native_transfer::{TransferEndpoint, TransferSide},
};
use rune::{col, text, El, TextStyle};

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
    mapping_candidates(state, &anchor)
        .into_iter()
        .filter(|pair| !draft.sync_excluded_tables.contains(&pair.source_table))
        .collect()
}

pub(crate) fn sync_tables_for_profile(state: &AppState) -> Option<Vec<datazen_ui_api::native_migration_profiles::Table>> {
    let Some(anchor) = selected_pair(state) else { return Some(Vec::new()) };
    mapping_candidates(state, &anchor).into_iter().map(|pair| {
        let enabled = !state.native_transfer.sync_excluded_tables.contains(&pair.source_table);
        let source_selection = state.formal_sync_scope(&pair.source_table).ok()?;
        Some(datazen_ui_api::native_migration_profiles::Table {
            source_table: pair.source_table, target_table: pair.target_table, enabled, create_new: false, target_type_overrides: Vec::new(), ddl_override: None,
            columns: Vec::new(),
            source_selection,
        })
    }).collect()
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
fn mapping_candidates(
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
        return saved.iter().filter(|pair| {
            source_catalog.tables.contains(&pair.source_table) && target_catalog.tables.contains(&pair.target_table)
        }).cloned().collect();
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

pub(super) fn view(state: &AppState, dark: bool, layer: &mut Vec<El>) -> El {
    let draft = &state.native_transfer;
    let reading = draft.source.loading || draft.target.loading;
    let pair = selected_pair(state);
    let candidates = pair
        .as_ref()
        .map(|anchor| mapping_candidates(state, anchor))
        .unwrap_or_default();
    let rows = candidates.iter().map(|mapping| DataSyncTableResult {
            source_table: mapping.source_table.clone(),
            target_table: mapping.target_table.clone(),
            status: DataSyncMappingStatus::Matched,
            ..Default::default()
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
    if state.using_formal_sync() && draft.sync_recovery_scope.is_none() {
        let editor = draft.formal_sync.scope_table.as_ref().filter(|table| candidates.contains(table))
            .map(|table| (table.source_table.clone(), wizard_sync_scope::view(state, table, dark, layer)));
        let endpoints = selected_pair(state);
        step = step.scope_editor(move |source| {
            editor.as_ref().filter(|(table, _)| table == source).map(|(_, editor)| editor.clone())
        }).on_toggle_filter_editor(move |state, table| {
            let Some(anchor) = endpoints.as_ref() else { return };
            if endpoints == selected_pair(state) {
                if let Some(pair) = mapping_candidates(state, anchor).into_iter().find(|pair| pair.source_table == table) {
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
    col()
        .key("data-sync-objects")
        .w_full()
        .min_w(0.0)
        .gap(12.0)
        .children(sync_history_scope::view(state, theme, dark))
        .child(step.build(dark))
        .children(choices)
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
            let panel = col().w_full().min_w(0.0).gap(8.0).child(
                text(t(label))
                    .font(TextStyle::new(12.0, 600.0).lh(16.0))
                    .color(colors(dark).fg_muted),
            );
            options.push(super::endpoint_details(panel, state, side, theme, false));
        }
    }
    (!options.is_empty()).then(|| col().w_full().gap(16.0).children(options))
}

#[cfg(test)]
mod tests {
    use super::*;
    use datazen_ui_api::{
        native_transfer::{NativeSyncHistoryReview, TransferCatalog, TransferChoice},
        ColumnFilter, ColumnSort, ConnectionProfile, DesktopAdapter, TablePage,
    };
    use rune::{Cx, Env, Key, KeyEvent, Mods, Runtime};

    use crate::native_transfer_state::SyncRecoveryScope;

    struct FormalAdapter;

    impl DesktopAdapter for FormalAdapter {
        fn supports_native_data_sync(&self) -> bool {
            true
        }
        fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
            Ok(Vec::new())
        }
        fn read_table_page(
            &mut self,
            _: &str,
            _: u32,
            _: u32,
            _: Option<&ColumnSort>,
            _: Option<&ColumnFilter>,
        ) -> Result<TablePage, String> {
            panic!("rendering the mapping should not read rows")
        }
        fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
            panic!("rendering the mapping should not write anything")
        }
    }

    const ROW: &str = "data-sync-mapping-row-source_table->target_table";
    const CHECKBOX: &str = "data-sync-mapping-row-source_table->target_table-include";

    fn endpoint(id: &str, table: &str, target: &mut EndpointState) {
        let choice = TransferChoice {
            connection_id: id.into(),
            table: Some(table.into()),
        };
        target.active = Some(choice.clone());
        target.catalog = Some(TransferCatalog {
            choice,
            tables: vec![table.into()],
            columns: vec!["id".into()], column_types: Vec::new(), primary_keys: vec!["id".into()],
            identity: id.into(),
            read_only: false,
            sql_scope: None,
        });
    }

    fn draft() -> AppState {
        let mut state = AppState::default();
        let native = &mut state.native_transfer;
        native.tool = NativeTool::SyncPreview;
        native.step = MigrationStep::Objects;
        endpoint("source", "source_table", &mut native.source);
        endpoint("target", "target_table", &mut native.target);
        state
    }

    fn multiple_tables() -> AppState {
        let mut state = draft();
        state.desktop = Box::new(FormalAdapter);
        let source = state.native_transfer.source.catalog.as_mut().unwrap();
        source.tables.extend(
            [
                "target_table",
                "people",
                "purchases",
                "CaseMatch",
                "source_only",
            ]
            .map(str::to_owned),
        );
        let target = state.native_transfer.target.catalog.as_mut().unwrap();
        target.tables.extend(
            [
                "source_table",
                "people",
                "purchases",
                "casematch",
                "target_only",
                "people",
            ]
            .map(str::to_owned),
        );
        state
    }

    fn pair(source_table: &str, target_table: &str) -> TablePair {
        TablePair {
            source_table: source_table.into(),
            target_table: target_table.into(),
        }
    }

    fn mounted(state: &AppState, cx: &mut Cx<AppState>) -> El {
        cx.web_focus();
        view(state, false, &mut Vec::new())
    }

    fn press(runtime: &mut Runtime<AppState>, key: Key) {
        runtime.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        runtime.frame(1.0 / 60.0);
    }

    #[test]
    fn sync_objects_keyboard_updates_the_exact_selected_pair() {
        let mut runtime = Runtime::new(draft(), mounted, (600.0, 480.0), Env::new(false, 1.0));
        runtime.frame(0.0);
        assert!(runtime.find(ROW).is_some());
        assert!(object_selected(&runtime.state));
        press(&mut runtime, Key::Tab);
        assert!(runtime
            .elements()
            .iter()
            .any(|element| { element.key.as_deref() == Some(CHECKBOX) && element.focused }));
        press(&mut runtime, Key::Text(" ".into()));
        assert!(!object_selected(&runtime.state));
        press(&mut runtime, Key::Text(" ".into()));
        assert!(object_selected(&runtime.state));
    }

    #[test]
    fn formal_catalogs_offer_only_unique_exact_matches_and_the_distinct_anchor() {
        let mut runtime = Runtime::new(
            multiple_tables(),
            mounted,
            (600.0, 480.0),
            Env::new(false, 1.0),
        );
        runtime.frame(0.0);
        let anchor = pair("source_table", "target_table");
        let people = pair("people", "people");
        let purchases = pair("purchases", "purchases");
        assert_eq!(
            selected_tables(&runtime.state),
            vec![anchor.clone(), people.clone(), purchases.clone()]
        );
        assert!(runtime
            .find("data-sync-mapping-row-purchases->purchases")
            .is_some());
        assert!(runtime
            .find("data-sync-mapping-row-people->people")
            .is_some());
        assert!(runtime
            .find("data-sync-mapping-row-CaseMatch->casematch")
            .is_none());
        assert!(runtime
            .find("data-sync-mapping-row-source_table->source_table")
            .is_none());
        assert!(runtime
            .find("data-sync-mapping-row-target_table->target_table")
            .is_none());

        for key in [
            CHECKBOX,
            "data-sync-mapping-row-source_table->target_table-data-sync-source-filter",
            "data-sync-mapping-row-source_table->target_table-data-sync-recordset",
            "data-sync-mapping-row-people->people-include",
        ] {
            press(&mut runtime, Key::Tab);
            assert!(runtime.elements().iter().any(|element| {
                element.key.as_deref() == Some(key) && element.focused
            }), "expected focus on {key}");
        }
        press(&mut runtime, Key::Text(" ".into()));
        assert_eq!(
            selected_tables(&runtime.state),
            vec![anchor.clone(), purchases.clone()]
        );
        press(&mut runtime, Key::Text(" ".into()));
        assert_eq!(
            selected_tables(&runtime.state),
            vec![anchor, people, purchases]
        );
    }

    #[test]
    fn recovered_history_keeps_its_single_anchor_and_requires_scope_confirmation() {
        let mut state = multiple_tables();
        state.native_transfer.sync_recovery_scope = Some(SyncRecoveryScope::Review(
            NativeSyncHistoryReview::UnavailableScope,
        ));
        assert!(selected_tables(&state).is_empty());
        state.native_transfer.sync_recovery_scope = Some(SyncRecoveryScope::Reviewed);
        assert_eq!(
            selected_tables(&state),
            vec![pair("source_table", "target_table")]
        );
    }

    #[test]
    fn sync_objects_rejects_a_loading_or_stale_catalog() {
        let mut state = draft();
        state.native_transfer.target.loading = true;
        assert!(!object_selected(&state));
        state.native_transfer.target.loading = false;
        state
            .native_transfer
            .target
            .catalog
            .as_mut()
            .unwrap()
            .tables
            .clear();
        assert!(!object_selected(&state));
    }
}
