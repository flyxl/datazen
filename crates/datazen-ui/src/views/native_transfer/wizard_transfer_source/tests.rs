use super::*;
use datazen_ui_api::{
    native_data_sync::{TableEditorMetadata, TablePair},
    native_transfer::TransferChoice,
};
use rune::{Cx, Env, Key, KeyEvent, Runtime};

const ADD: &str = "data-transfer-source-filter-add";
const VALUE: &str = "data-transfer-source-filter-row-0-value";
const COLUMN: &str = "data-transfer-source-filter-row-0-column-trigger";
const REMOVE: &str = "data-transfer-source-filter-row-0-remove";

fn fixture(busy: bool) -> AppState {
    let mut state = AppState::default();
    state
        .tools.native_transfer
        .source
        .install_import_catalog(Some(TransferCatalog {
            choice: TransferChoice {
                requested_scope: None,
                connection_id: "fixture".into(),
                table: Some("transfer_table".into()),
            },
            tables: vec!["transfer_table".into(), "sync_table".into()],
            columns: vec!["id".into(), "note".into()],
            primary_keys: vec!["id".into()],
            column_types: Vec::new(),
            identity: "fixture".into(),
            read_only: false,
            sql_scope: None,
            scope_databases: Vec::new(),
            scope_schemas: Vec::new(),
        }));
    state.tools.native_transfer.formal_sync.scope_metadata = Some(TableEditorMetadata {
        table: TablePair {
            source_table: "sync_table".into(),
            target_table: "target_table".into(),
        },
        columns: vec!["id".into(), "note".into()],
        primary_keys: vec!["id".into()],
    });
    state.tools.native_transfer.running = busy;
    state
}

fn transfer(state: &AppState, _: &mut Cx<AppState>) -> El {
    let catalog = state.tools.native_transfer.source.catalog.as_ref().unwrap();
    let mut layer = Vec::new();
    let root = view(
        state,
        catalog.choice.table.as_deref().unwrap(),
        catalog,
        false,
        &mut layer,
    );
    rune_kit::root(root, layer)
}

fn sync(state: &AppState, _: &mut Cx<AppState>) -> El {
    let metadata = state
        .tools.native_transfer
        .formal_sync
        .scope_metadata
        .as_ref()
        .unwrap();
    let mut layer = Vec::new();
    let root = super::super::wizard_sync_scope::view(state, &metadata.table, false, &mut layer);
    rune_kit::root(root, layer)
}

fn frame(rt: &mut Runtime<AppState>) {
    for _ in 0..20 {
        rt.frame(1.0 / 60.0);
    }
}

fn click(rt: &mut Runtime<AppState>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| {
        let keys: Vec<_> = rt
            .elements()
            .into_iter()
            .filter_map(|e| e.key)
            .filter(|key| key.contains("source-filter"))
            .collect();
        panic!("missing {key}; filter keys {keys:?}")
    });
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    frame(rt);
}

#[test]
fn mounted_scope_filter_edits_only_the_transfer_or_sync_table_owner() {
    for (render, owner, other) in [
        (
            transfer as fn(&AppState, &mut Cx<AppState>) -> El,
            "transfer_table",
            "sync_table",
        ),
        (sync, "sync_table", "transfer_table"),
    ] {
        let mut rt = Runtime::new(
            fixture(false),
            render,
            (1280.0, 800.0),
            Env::new(false, 1.0),
        );
        frame(&mut rt);
        click(&mut rt, ADD);
        let draft = &rt.state.tools.native_transfer.source_selections[owner];
        assert_eq!(draft.filter_edits.len(), 1);
        assert_eq!(draft.filter_snapshot().unwrap().filters[0].column, "id");

        click(&mut rt, COLUMN);
        assert!(rt.state.tools.native_transfer.source_selections[owner]
            .filter_select
            .is_some());
        rt.key(KeyEvent::from(Key::Escape));
        frame(&mut rt);
        assert!(rt.state.tools.native_transfer.source_selections[owner]
            .filter_select
            .is_none());

        click(&mut rt, VALUE);
        rt.key(KeyEvent::from(Key::Text("9007199254740993".into())));
        frame(&mut rt);
        assert_eq!(
            rt.state.tools.native_transfer.source_selections[owner].filter_edits[0].text,
            "9007199254740993"
        );
        rt.key(KeyEvent::from(Key::Enter));
        frame(&mut rt);
        assert_eq!(
            rt.state.tools.native_transfer.source_selections[owner]
                .filter_snapshot()
                .unwrap()
                .filters[0]
                .value,
            Some(serde_json::json!("9007199254740993"))
        );
        assert!(!rt
            .state
            .tools.native_transfer
            .source_selections
            .contains_key(other));
        click(&mut rt, REMOVE);
        assert!(rt.state.tools.native_transfer.source_selections[owner]
            .filter
            .is_none());
        assert!(rt.state.tools.native_transfer.source_selections[owner]
            .filter_edits
            .is_empty());
        assert!(!rt
            .state
            .tools.native_transfer
            .source_selections
            .contains_key(other));
    }
}

#[test]
fn mounted_transfer_filter_stays_disabled_while_busy() {
    let mut rt = Runtime::new(
        fixture(true),
        transfer,
        (1280.0, 800.0),
        Env::new(false, 1.0),
    );
    frame(&mut rt);
    click(&mut rt, ADD);
    assert!(rt.state.tools.native_transfer.source_selections.is_empty());
}

#[test]
fn actual_transfer_source_recordset_preserves_exact_scalar_and_composite_values_then_clears() {
    for tuple in [false, true] {
        let mut state = fixture(false);
        let owner = "transfer_table";
        if tuple {
            state
                .tools.native_transfer
                .source
                .catalog
                .as_mut()
                .unwrap()
                .primary_keys = vec!["id".into(), "note".into()];
        }
        let other = state
            .tools.native_transfer
            .source_selections
            .entry("sync_table".into())
            .or_default();
        other.set_recordset(
            Some(crate::views::TransferRecordset {
                order_by: Some("id".into()),
                limit: Some(7.0),
                ..Default::default()
            }),
            &["id".into()],
        );
        let other_before = other.request().unwrap();

        let mut rt = Runtime::new(state, transfer, (1280.0, 800.0), Env::new(false, 1.0));
        frame(&mut rt);
        click(&mut rt, "data-transfer-recordset-enable");
        for key in [
            "kit-root",
            "data-transfer-recordset",
            "data-transfer-recordset-editor",
            "data-transfer-recordset-enable",
            "data-transfer-recordset-limit",
        ] {
            assert_eq!(
                rt.elements()
                    .iter()
                    .filter(|element| !element.exiting && element.key.as_deref() == Some(key))
                    .count(),
                1,
                "one mounted {key}"
            );
        }
        let fields: &[(&str, &str)] = if tuple {
            &[
                ("data-transfer-recordset-tuple-start-0", "9007199254740993"),
                ("data-transfer-recordset-tuple-start-1", "明细"),
            ]
        } else {
            &[("data-transfer-recordset-start", "9007199254740993")]
        };
        for (key, value) in fields {
            click(&mut rt, key);
            rt.key(KeyEvent::from(Key::Text((*value).into())));
            frame(&mut rt);
            rt.key(KeyEvent::from(Key::Enter));
            frame(&mut rt);
        }
        click(&mut rt, "data-transfer-recordset-limit");
        rt.key(KeyEvent::from(Key::Text("11".into())));
        frame(&mut rt);
        rt.key(KeyEvent::from(Key::Enter));
        frame(&mut rt);
        let recordset = rt.state.tools.native_transfer.source_selections[owner]
            .request()
            .unwrap()
            .recordset
            .unwrap();
        assert_eq!(recordset.limit, Some(11));
        if tuple {
            let range = recordset.tuple_range.unwrap();
            assert_eq!(range.columns, ["id", "note"]);
            assert_eq!(
                range.start.unwrap().values,
                [
                    serde_json::json!("9007199254740993"),
                    serde_json::json!("明细")
                ]
            );
        } else {
            assert_eq!(recordset.order_by.as_deref(), Some("id"));
            assert_eq!(
                recordset.start.unwrap().value,
                serde_json::json!("9007199254740993")
            );
        }
        assert_eq!(
            rt.state.tools.native_transfer.source_selections["sync_table"]
                .request()
                .unwrap(),
            other_before
        );
        click(&mut rt, "data-transfer-recordset-enable");
        let draft = &rt.state.tools.native_transfer.source_selections[owner];
        assert!(draft.recordset.is_none());
        assert!(draft.request().unwrap().recordset.is_none());
        assert!(draft.range.start_edit.text.is_empty());
        assert!(draft.range.limit_edit.text.is_empty());
        assert!(draft
            .range
            .tuple_start_edits
            .iter()
            .all(|edit| edit.text.is_empty()));
        assert_eq!(
            rt.state.tools.native_transfer.source_selections["sync_table"]
                .request()
                .unwrap(),
            other_before
        );
    }
}
