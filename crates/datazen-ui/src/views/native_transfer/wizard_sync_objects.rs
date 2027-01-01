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
mod tests {
    use super::*;
    use datazen_ui_api::{
        native_transfer::{
            NativeSqlScope, NativeSyncHistoryReview, TransferCatalog, TransferChoice,
        },
        AdapterJob, ColumnFilter, ColumnSort, ConnectionProfile, DesktopAdapter, TablePage,
    };
    use rune::{Cx, Env, Key, KeyEvent, Mods, Runtime};
    use std::{
        cell::{Cell, RefCell},
        rc::Rc,
    };

    use crate::native_transfer_state::SyncRecoveryScope;

    struct FormalAdapter;

    datazen_ui_api::default_desktop_ports!(FormalAdapter, except TransferPort);

    impl datazen_ui_api::ports::ConnectionPort for FormalAdapter {
        fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
            Ok(Vec::new())
        }
    }

    impl datazen_ui_api::ports::TablePort for FormalAdapter {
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

    impl datazen_ui_api::ports::TransferPort for FormalAdapter {
        fn native_migration_engines(&self) -> datazen_ui_api::native_transfer::MigrationEngines {
            crate::native_transfer_state::engines::test_engines()
        }

        fn supports_native_data_sync(&self) -> bool {
            true
        }
    }

    impl DesktopAdapter for FormalAdapter {}

    struct CaptureAdapter(Rc<RefCell<Vec<AdapterJob>>>, Rc<Cell<usize>>);

    datazen_ui_api::default_desktop_ports!(CaptureAdapter, except TransferPort);

    impl datazen_ui_api::ports::ConnectionPort for CaptureAdapter {
        fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
            Ok(Vec::new())
        }
    }

    impl datazen_ui_api::ports::TablePort for CaptureAdapter {
        fn read_table_page(
            &mut self,
            _: &str,
            _: u32,
            _: u32,
            _: Option<&ColumnSort>,
            _: Option<&ColumnFilter>,
        ) -> Result<TablePage, String> {
            panic!("rendering a server table choice should not read rows")
        }

        fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
            panic!("rendering a server table choice should not write rows")
        }
    }

    impl datazen_ui_api::ports::TransferPort for CaptureAdapter {
        fn native_migration_engines(&self) -> datazen_ui_api::native_transfer::MigrationEngines {
            crate::native_transfer_state::engines::test_engines()
        }

        fn supports_native_data_sync(&self) -> bool {
            true
        }

        fn cancel_native_data_sync(&mut self) {
            self.1.set(self.1.get() + 1);
        }
    }

    impl DesktopAdapter for CaptureAdapter {
        fn begin_job(&mut self, job: AdapterJob) -> bool {
            self.0.borrow_mut().push(job);
            true
        }
    }

    const ROW: &str = "data-sync-mapping-row-source_table->target_table";
    const CHECKBOX: &str = "data-sync-mapping-row-source_table->target_table-include";

    fn endpoint(id: &str, table: &str, target: &mut EndpointState) {
        let choice = TransferChoice {
            requested_scope: None,
            connection_id: id.into(),
            table: Some(table.into()),
        };
        target.active = Some(choice.clone());
        target.catalog = Some(TransferCatalog {
            scope_databases: Vec::new(),
            scope_schemas: Vec::new(),
            choice,
            tables: vec![table.into()],
            columns: vec!["id".into()],
            column_types: Vec::new(),
            primary_keys: vec!["id".into()],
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
        let anchor = selected_pair(&state).expect("formal test fixture has a selected pair");
        state.native_transfer.formal_sync.mapping_inspections = Some(
            mapping_candidates(&state, &anchor)
                .into_iter()
                .map(
                    |table| datazen_ui_api::native_data_sync::MappingInspection {
                        table,
                        incompatible_reason: None,
                    },
                )
                .collect(),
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

    fn server_catalog(id: &str, database: &str, read_only: bool) -> TransferCatalog {
        let scope = NativeSqlScope {
            engine: "postgresql".into(),
            database: database.into(),
            schema: Some("public".into()),
        };
        TransferCatalog {
            scope_databases: vec![database.into()],
            scope_schemas: vec!["public".into()],
            choice: TransferChoice {
                requested_scope: Some(scope.clone()),
                connection_id: id.into(),
                table: None,
            },
            tables: vec!["alpha".into(), "beta".into()],
            columns: Vec::new(),
            column_types: Vec::new(),
            primary_keys: Vec::new(),
            identity: format!("identity-{id}"),
            read_only,
            sql_scope: Some(scope),
        }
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

        for _ in 0..10 {
            runtime.frame(1.0 / 60.0);
        }
        let status = runtime.presented(&format!("{ROW}-status")).unwrap().0;
        let filter = runtime
            .presented(&format!("{ROW}-data-sync-source-filter"))
            .unwrap()
            .0;
        let range = runtime
            .presented(&format!("{ROW}-data-sync-recordset"))
            .unwrap()
            .0;
        assert!(
            status[0] + status[2] < filter[0],
            "{status:?} overlaps {filter:?}"
        );
        assert!(
            filter[0] + filter[2] < range[0],
            "{filter:?} overlaps {range:?}"
        );

        for key in [
            CHECKBOX,
            "data-sync-mapping-row-source_table->target_table-data-sync-source-filter",
            "data-sync-mapping-row-source_table->target_table-data-sync-recordset",
            "data-sync-mapping-row-people->people-include",
        ] {
            press(&mut runtime, Key::Tab);
            assert!(
                runtime
                    .elements()
                    .iter()
                    .any(|element| { element.key.as_deref() == Some(key) && element.focused }),
                "expected focus on {key}"
            );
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

    #[test]
    fn comparison_moves_inspections_across_reset_error_and_reopen() {
        use crate::views::{TransferRecordset, TransferRecordsetBound};
        use datazen_ui_api::native_data_sync::{Request, Response};

        let jobs = Rc::new(RefCell::new(Vec::new()));
        let cancels = Rc::new(Cell::new(0));
        let mut state = multiple_tables();
        state.desktop = Box::new(CaptureAdapter(jobs.clone(), cancels.clone()));
        let tables = selected_tables(&state);
        let cache_ptr = |s: &AppState| {
            s.native_transfer
                .formal_sync
                .mapping_inspections
                .as_ref()
                .unwrap()
                .as_ptr()
        };
        let pointer = cache_ptr(&state);
        let cached = state
            .native_transfer
            .formal_sync
            .mapping_inspections
            .clone()
            .unwrap();
        let table = &tables[0].source_table;
        let range = state
            .native_transfer
            .source_selections
            .entry(table.clone())
            .or_default();
        range.set_recordset(
            Some(TransferRecordset {
                order_by: Some("id".into()),
                start: Some(TransferRecordsetBound {
                    value: "9007199254740993".into(),
                    inclusive: true,
                }),
                limit: Some(3.0),
                ..Default::default()
            }),
            &["id".into()],
        );
        let expected = state.formal_sync_scope(table).unwrap();
        state.inspect_formal_sync_mappings(tables.clone());
        assert!(
            jobs.borrow().is_empty(),
            "equal ordered mappings reuse the inspection"
        );

        state.compare_formal_sync(tables.clone());
        assert_eq!(cancels.get(), 1);
        assert_eq!(cache_ptr(&state), pointer);
        assert!(state.native_transfer.formal_sync.comparing());
        let epoch = match jobs.borrow().as_slice() {
            [AdapterJob::NativeDataSync {
                epoch,
                request:
                    Request::Compare {
                        tables: sent,
                        scopes,
                        ..
                    },
            }] => {
                assert_eq!(sent, &tables);
                assert_eq!(scopes.get(table), Some(&expected));
                *epoch
            }
            _ => panic!("expected the exact comparison request"),
        };
        state.finish_formal_sync(
            epoch.wrapping_sub(1),
            Ok(Response::InspectedMappings(Vec::new())),
        );
        assert_eq!(
            cache_ptr(&state),
            pointer,
            "late inspection cannot replace the cache"
        );
        state.finish_formal_sync(epoch, Err("comparison failed".to_owned()));
        assert!(state.native_transfer.step == MigrationStep::Objects);
        assert_eq!(cache_ptr(&state), pointer);
        assert_eq!(
            state
                .native_transfer
                .formal_sync
                .operation_error
                .as_ref()
                .unwrap()
                .message,
            "comparison failed"
        );
        state.inspect_formal_sync_mappings(tables.clone());
        assert_eq!(jobs.borrow().len(), 1);

        let range = state
            .native_transfer
            .source_selections
            .get_mut(table)
            .unwrap();
        range.range.limit_edit.replace_text("bad");
        state.compare_formal_sync(tables.clone());
        assert_eq!(cancels.get(), 2);
        assert_eq!(
            cache_ptr(&state),
            pointer,
            "invalid draft retains inspected rows"
        );
        assert!(state.native_transfer.step == MigrationStep::Objects);
        assert_eq!(
            state
                .native_transfer
                .formal_sync
                .operation_error
                .as_ref()
                .unwrap()
                .message,
            t("sync.recordsetLimitInvalid")
        );
        assert_eq!(
            jobs.borrow().len(),
            1,
            "invalid range never requests comparison"
        );
        assert_eq!(
            state.native_transfer.source_selections[table]
                .range
                .limit_edit
                .text,
            "bad"
        );
        assert_eq!(
            state
                .native_transfer
                .formal_sync
                .mapping_inspections
                .as_ref(),
            Some(&cached)
        );

        // Normal cancellation/reset still retires the old owner and a
        // changed-order request really inspects again.
        state.reset_formal_sync();
        assert_eq!(cancels.get(), 3);
        assert!(state
            .native_transfer
            .formal_sync
            .mapping_inspections
            .is_none());
        state.inspect_formal_sync_mappings(tables.clone());
        let new_epoch = match jobs.borrow().last().unwrap() {
            AdapterJob::NativeDataSync {
                epoch,
                request: Request::InspectMappings { tables: sent, .. },
            } => {
                assert_eq!(sent, &tables);
                *epoch
            }
            _ => panic!("expected a fresh inspection"),
        };
        state.finish_formal_sync(new_epoch, Ok(Response::InspectedMappings(cached)));
        let mut reordered = tables;
        reordered.reverse();
        state.inspect_formal_sync_mappings(reordered.clone());
        assert!(state
            .native_transfer
            .formal_sync
            .mapping_inspections
            .is_none());
        assert!(matches!(jobs.borrow().last().unwrap(),
            AdapterJob::NativeDataSync { request: Request::InspectMappings { tables: sent, .. }, .. }
            if sent == &reordered
        ));
    }

    #[test]
    fn mounted_scope_uses_the_selected_table_metadata_not_the_mapping_verdict() {
        use datazen_ui_api::native_data_sync::{Request, Response, TableEditorMetadata};

        fn render(s: &AppState, cx: &mut Cx<AppState>) -> El {
            cx.web_focus();
            let mut layer = Vec::new();
            let body = view(s, false, &mut layer);
            rune_kit::root(body, layer)
        }
        fn focus_tab(rt: &mut Runtime<AppState>, key: &str) {
            for _ in 0..64 {
                if rt.elements().iter().any(|el| {
                    el.focused
                        && (el.key.as_deref() == Some(key) || el.path.contains(&format!("/{key}/")))
                }) {
                    return;
                }
                press(rt, Key::Tab);
            }
            panic!("no keyboard focus for {key}");
        }
        let jobs = Rc::new(RefCell::new(Vec::new()));
        let mut state = multiple_tables();
        state.desktop = Box::new(CaptureAdapter(jobs.clone(), Rc::default()));
        state
            .native_transfer
            .formal_sync
            .mapping_inspections
            .as_mut()
            .unwrap()
            .last_mut()
            .unwrap()
            .incompatible_reason = Some("fixture incompatible".to_owned());
        let mut rt = Runtime::new(state, render, (960.0, 640.0), Env::new(false, 1.0));
        rt.frame(0.0);
        assert_eq!(
            selected_tables(&rt.state),
            vec![
                pair("source_table", "target_table"),
                pair("people", "people"),
            ]
        );
        assert!(rt
            .find("data-sync-mapping-row-purchases->purchases-data-sync-recordset")
            .is_none());

        for (mapping, column, value, previous) in [
            (
                pair("source_table", "target_table"),
                "source_pk",
                "9007199254740993",
                None,
            ),
            (
                pair("people", "people"),
                "people_pk",
                "9007199254740995",
                Some("source_table"),
            ),
        ] {
            let action = format!(
                "data-sync-mapping-row-{}->{}-data-sync-recordset",
                mapping.source_table, mapping.target_table
            );
            focus_tab(&mut rt, &action);
            press(&mut rt, Key::Enter);
            let epoch = match jobs.borrow().last().unwrap() {
                AdapterJob::NativeDataSync {
                    epoch,
                    request: Request::InspectTable { table, .. },
                } => {
                    assert_eq!(table, &mapping);
                    *epoch
                }
                _ => panic!("expected the selected table metadata request"),
            };
            rt.state.finish_formal_sync(
                epoch,
                Ok(Response::Inspected(TableEditorMetadata {
                    table: mapping.clone(),
                    columns: vec![column.into(), "note".into()],
                    primary_keys: vec![column.into()],
                })),
            );
            assert_eq!(
                rt.state.native_transfer.formal_sync.scope_table.as_ref(),
                Some(&mapping)
            );
            assert_eq!(
                rt.state
                    .native_transfer
                    .formal_sync
                    .scope_metadata
                    .as_ref()
                    .map(|metadata| &metadata.table),
                Some(&mapping)
            );
            // Emulate the actual host-delivery repaint after this direct
            // state mutation rather than expecting an idle frame to rebuild.
            rt.invalidate();
            for _ in 0..10 {
                rt.frame(1.0 / 60.0);
            }
            assert!(rt
                .find(&format!("data-sync-table-scope-{}", mapping.source_table))
                .is_some());
            if let Some(previous) = previous {
                assert!(rt
                    .find(&format!("data-sync-table-scope-{previous}"))
                    .is_none());
            }
            focus_tab(&mut rt, "data-sync-recordset-toggle");
            press(&mut rt, Key::Enter);
            focus_tab(&mut rt, "data-sync-recordset-start");
            press(&mut rt, Key::Text(value.into()));
            press(&mut rt, Key::Enter);
            let scope = rt.state.formal_sync_scope(&mapping.source_table).unwrap();
            let range = scope.recordset.unwrap();
            assert_eq!(range.order_by.as_deref(), Some(column));
            assert_eq!(
                range.start.unwrap().value,
                serde_json::Value::String(value.into())
            );
        }
        assert_eq!(
            rt.state.native_transfer.source_selections["source_table"]
                .range
                .start_edit
                .text,
            "9007199254740993"
        );
        assert_eq!(
            rt.state.native_transfer.source_selections["people"]
                .range
                .start_edit
                .text,
            "9007199254740995"
        );
        assert!(!rt
            .state
            .native_transfer
            .source_selections
            .contains_key("purchases"));
    }

    #[test]
    fn server_catalog_table_choice_requests_the_exact_current_scope() {
        let jobs = Rc::new(RefCell::new(Vec::new()));
        let mut state = AppState::default();
        state.native_transfer.tool = NativeTool::SyncPreview;
        state.native_transfer.step = MigrationStep::Objects;
        state.desktop = Box::new(CaptureAdapter(jobs.clone(), Rc::default()));
        for (side, id, database, read_only) in [
            (TransferSide::Source, "source", "source_db", true),
            (TransferSide::Target, "target", "target_db", false),
        ] {
            let catalog = server_catalog(id, database, read_only);
            let endpoint = match side {
                TransferSide::Source => &mut state.native_transfer.source,
                TransferSide::Target => &mut state.native_transfer.target,
            };
            endpoint.active = Some(catalog.choice.clone());
            endpoint.catalog = Some(catalog);
        }
        let mut runtime = Runtime::new(state, mounted, (900.0, 640.0), Env::new(false, 1.0));
        runtime.frame(0.0);
        assert!(runtime.find("data-sync-server-table-choices").is_some());
        let (x, y) = runtime
            .find("data-sync-source-pick-table-alpha")
            .expect("server table choice is visible");
        runtime.pointer_down(x, y);
        runtime.pointer_up(x, y);
        runtime.frame(1.0 / 60.0);
        let jobs = jobs.borrow();
        assert!(matches!(
            jobs.as_slice(),
            [AdapterJob::ReadNativeTransfer {
                side: TransferSide::Source,
                choice: TransferChoice {
                    connection_id,
                    requested_scope: Some(NativeSqlScope {
                        database,
                        schema: Some(schema),
                        ..
                    }),
                    table: Some(table),
                },
                ..
            }] if connection_id == "source"
                && database == "source_db"
                && schema == "public"
                && table == "alpha"
        ));
    }
}
