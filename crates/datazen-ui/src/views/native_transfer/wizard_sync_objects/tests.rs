use super::*;
use datazen_ui_api::{
    native_transfer::{NativeSqlScope, NativeSyncHistoryReview, TransferCatalog, TransferChoice},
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
    state.native_transfer.formal_sync.mapping_includes_unmapped = true;
    state.native_transfer.formal_sync.mapping_inspections = Some(
        mapping_names(&state, &anchor)
            .into_iter()
            .map(owned_pair)
            .map(
                |table| datazen_ui_api::native_data_sync::MappingInspection {
                    table,
                    status: DataSyncMappingStatus::Matched,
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
    let incompatible = state
        .native_transfer
        .formal_sync
        .mapping_inspections
        .as_mut()
        .unwrap()
        .last_mut()
        .unwrap();
    incompatible.status = DataSyncMappingStatus::Incompatible;
    incompatible.incompatible_reason = Some("fixture incompatible".to_owned());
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

        // The actual SourceDraft-bound predicate belongs to the same table,
        // not the lightweight mapping verdict or the other expanded table.
        focus_tab(&mut rt, "data-transfer-source-filter-add");
        press(&mut rt, Key::Enter);
        focus_tab(&mut rt, "data-transfer-source-filter-row-0-value");
        press(&mut rt, Key::Text(value.into()));
        press(&mut rt, Key::Enter);
        let scope = rt.state.formal_sync_scope(&mapping.source_table).unwrap();
        let predicate = scope.predicate.unwrap();
        assert_eq!(predicate.filters.len(), 1);
        assert_eq!(predicate.filters[0].column, column);
        assert_eq!(
            predicate.filters[0].value,
            serde_json::Value::String(value.into())
        );
        assert_eq!(
            scope.recordset.unwrap().start.unwrap().value,
            serde_json::Value::String(value.into())
        );
    }
    for (table, column, value) in [
        ("source_table", "source_pk", "9007199254740993"),
        ("people", "people_pk", "9007199254740995"),
    ] {
        let predicate = rt
            .state
            .formal_sync_scope(table)
            .unwrap()
            .predicate
            .unwrap();
        assert_eq!(predicate.filters[0].column, column);
        assert_eq!(
            predicate.filters[0].value,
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

struct DestinationPort {
    web: bool,
    popup_allowed: Rc<Cell<bool>>,
    opened: Rc<RefCell<Vec<datazen_ui_api::native_transfer::MigrationOperation>>>,
}

datazen_ui_api::default_desktop_ports!(DestinationPort, except ApplicationPort, TransferPort);

impl datazen_ui_api::ports::ConnectionPort for DestinationPort {
    fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
        Ok(Vec::new())
    }
}

impl datazen_ui_api::ports::TablePort for DestinationPort {
    fn read_table_page(
        &mut self,
        _: &str,
        _: u32,
        _: u32,
        _: Option<&ColumnSort>,
        _: Option<&ColumnFilter>,
    ) -> Result<TablePage, String> {
        panic!("navigation must not read data")
    }

    fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
        panic!("navigation must not write data")
    }
}

impl datazen_ui_api::ports::ApplicationPort for DestinationPort {
    fn supports_rune_web_tool_tabs(&self) -> bool {
        self.web
    }

    fn open_rune_web_tool_tab(
        &mut self,
        operation: datazen_ui_api::native_transfer::MigrationOperation,
    ) -> bool {
        self.opened.borrow_mut().push(operation);
        self.popup_allowed.get()
    }
}

impl datazen_ui_api::ports::TransferPort for DestinationPort {
    fn supports_native_transfer(&self) -> bool {
        !self.web
    }
}

impl DesktopAdapter for DestinationPort {}

#[test]
fn mapping_navigation_reuses_web_tool_tab_and_popup_failure_contract() {
    use datazen_ui_api::native_transfer::MigrationOperation;

    let popup_allowed = Rc::new(Cell::new(false));
    let opened = Rc::new(RefCell::new(Vec::new()));
    let mut state = draft();
    state.desktop = Box::new(DestinationPort {
        web: true,
        popup_allowed: popup_allowed.clone(),
        opened: opened.clone(),
    });
    let mut tx = Tx::default();
    open_migration_tool(&mut state, &mut tx, NativeTool::SchemaDiff);
    assert_eq!(
        state.desktop_error.as_deref(),
        Some(t("common.runeWebPopupBlocked")),
    );
    popup_allowed.set(true);
    open_migration_tool(&mut state, &mut tx, NativeTool::Transfer);
    assert!(state.desktop_error.is_none());
    assert_eq!(
        opened.borrow().as_slice(),
        &[
            MigrationOperation::SchemaDiff,
            MigrationOperation::DataTransfer
        ]
    );
    assert!(state.native_transfer.step == MigrationStep::Objects);
    assert!(state.native_transfer.tool == NativeTool::SyncPreview);
}

#[test]
fn mapping_navigation_uses_existing_embedded_route_without_detached_port() {
    let mut state = draft();
    let opened = Rc::new(RefCell::new(Vec::new()));
    state.desktop = Box::new(DestinationPort {
        web: false,
        popup_allowed: Rc::new(Cell::new(false)),
        opened: opened.clone(),
    });
    let mut tx = Tx::default();
    open_migration_tool(&mut state, &mut tx, NativeTool::SchemaDiff);
    assert_eq!(state.active, crate::types::Section::Tools);
    assert!(state.native_transfer.tool == NativeTool::SchemaDiff);
    open_migration_tool(&mut state, &mut tx, NativeTool::Transfer);
    assert!(state.native_transfer.tool == NativeTool::Transfer);
    assert!(opened.borrow().is_empty());
}

#[test]
fn automatic_mapping_displays_authoritative_single_sides_but_never_selects_them() {
    use datazen_ui_api::native_data_sync::{Request, Response};

    let jobs = Rc::new(RefCell::new(Vec::new()));
    let mut state = multiple_tables();
    state.desktop = Box::new(CaptureAdapter(jobs.clone(), Rc::default()));
    let mappings = state
        .native_transfer
        .formal_sync
        .mapping_inspections
        .as_mut()
        .unwrap();
    mappings[2].status = DataSyncMappingStatus::Incompatible;
    mappings[2].incompatible_reason = Some("fixture incompatible".into());
    mappings.extend([
        MappingInspection {
            table: pair("source_only", ""),
            status: DataSyncMappingStatus::UnmappedSource,
            incompatible_reason: None,
        },
        MappingInspection {
            table: pair("", "target_only"),
            status: DataSyncMappingStatus::UnmappedTarget,
            incompatible_reason: None,
        },
    ]);
    let candidates = selected_mapping_candidates(&state);
    state.inspect_formal_sync_mappings(candidates.clone());
    assert!(
        jobs.borrow().is_empty(),
        "one-sided findings do not invalidate the inspected complete pairs"
    );

    let mut rt = Runtime::new(state, mounted, (960.0, 640.0), Env::new(false, 1.0));
    rt.frame(0.0);
    for (key, label) in [
        (
            "data-sync-mapping-row-source_only->",
            "sync.mappingUnmappedSource",
        ),
        (
            "data-sync-mapping-row-->target_only",
            "sync.mappingUnmappedTarget",
        ),
    ] {
        assert!(rt.find(key).is_some());
        let status_key = format!("{key}-status");
        assert!(
            rt.elements().iter().any(|element| !element.exiting
                && element.key.as_deref() == Some(status_key.as_str())
                && element.text.as_deref() == Some(t(label))),
            "classified row {key}"
        );
        for suffix in [
            "data-sync-source-filter",
            "data-sync-recordset",
            "schema-diff",
            "data-sync-open-transfer",
        ] {
            assert!(rt.find(&format!("{key}-{suffix}")).is_none());
        }
    }
    assert_eq!(
        selected_tables(&rt.state),
        vec![
            pair("source_table", "target_table"),
            pair("people", "people")
        ]
    );
    press(&mut rt, Key::Tab);
    press(&mut rt, Key::Text(" ".into()));
    rt.frame(0.0);
    assert_eq!(selected_tables(&rt.state), vec![pair("people", "people")]);
    assert!(rt.find(&format!("{ROW}-data-sync-recordset")).is_none());
    let status_key = format!("{ROW}-status");
    assert!(rt.elements().iter().any(|element| !element.exiting
        && element.key.as_deref() == Some(status_key.as_str())
        && element.text.as_deref() == Some(t("sync.mappingDisabled"))));
    press(&mut rt, Key::Text(" ".into()));
    rt.frame(0.0);
    assert_eq!(
        selected_tables(&rt.state),
        vec![
            pair("source_table", "target_table"),
            pair("people", "people")
        ]
    );
    assert!(
        jobs.borrow().is_empty(),
        "display and selection never dispatch a data read"
    );

    // Same pair list, explicit mode must request a new inspection.
    rt.state.native_transfer.sync_profile_pairs = Some(candidates.clone());
    rt.state.inspect_formal_sync_mappings(candidates);
    let epoch = match jobs.borrow().last().unwrap() {
        AdapterJob::NativeDataSync {
            epoch,
            request:
                Request::InspectMappings {
                    tables,
                    include_unmapped: false,
                    ..
                },
        } => {
            assert_eq!(tables.len(), 3);
            *epoch
        }
        _ => panic!("expected explicit inspection"),
    };
    let selected = [
        (
            pair("source_table", "target_table"),
            DataSyncMappingStatus::Matched,
            None,
        ),
        (
            pair("people", "people"),
            DataSyncMappingStatus::Matched,
            None,
        ),
        (
            pair("purchases", "purchases"),
            DataSyncMappingStatus::Incompatible,
            Some("fixture incompatible".into()),
        ),
    ]
    .into_iter()
    .map(|(table, status, incompatible_reason)| MappingInspection {
        table,
        status,
        incompatible_reason,
    })
    .collect();
    rt.state
        .finish_formal_sync(epoch, Ok(Response::InspectedMappings(selected)));
    rt.invalidate();
    rt.frame(0.0);
    assert!(rt.find("data-sync-mapping-row-source_only->").is_none());
    assert!(rt.find("data-sync-mapping-row-->target_only").is_none());
    rt.state.native_transfer.sync_recovery_scope = Some(SyncRecoveryScope::Reviewed);
    rt.invalidate();
    rt.frame(0.0);
    assert_eq!(
        selected_tables(&rt.state),
        vec![pair("source_table", "target_table")]
    );
    assert!(rt.find("data-sync-mapping-row-source_only->").is_none());
}

#[test]
fn borrowed_mapping_projection_keeps_exact_receipt_identity_order_and_mode() {
    let rows = [
        MappingInspection {
            table: pair("both", "both"),
            status: DataSyncMappingStatus::Matched,
            incompatible_reason: None,
        },
        MappingInspection {
            table: pair("left", ""),
            status: DataSyncMappingStatus::UnmappedSource,
            incompatible_reason: None,
        },
        MappingInspection {
            table: pair("changed", "renamed"),
            status: DataSyncMappingStatus::Incompatible,
            incompatible_reason: Some("不兼容".into()),
        },
        MappingInspection {
            table: pair("", "right"),
            status: DataSyncMappingStatus::UnmappedTarget,
            incompatible_reason: None,
        },
        MappingInspection {
            table: pair("bad", "shape"),
            status: DataSyncMappingStatus::UnmappedSource,
            incompatible_reason: None,
        },
        MappingInspection {
            table: pair("other", "other"),
            status: DataSyncMappingStatus::Matched,
            incompatible_reason: None,
        },
    ];
    let candidates = [
        ("changed", "renamed"),
        ("missing", "missing"),
        ("both", "both"),
    ];
    for (automatic, expected) in [(false, &[2, 0][..]), (true, &[2, 0, 1, 3][..])] {
        let view = mapping_rows(Some(&rows), &candidates, automatic);
        assert_eq!(view.len(), expected.len());
        assert!(view
            .iter()
            .zip(expected)
            .all(|(&row, &index)| std::ptr::eq(row, &rows[index])));
    }
    assert!(mapping_rows(None, &candidates, true).is_empty());
    assert!(!matched_mapping(&rows, ("left", "")));
    assert!(!matched_mapping(&rows, ("", "right")));
    assert!(!matched_mapping(&rows, ("changed", "renamed")));
}
