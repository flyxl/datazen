use super::*;
use datazen_ui_api::{
    AdapterJob, Catalog, ColumnFilter, ColumnSort, ConnectionProfile, DatabaseNode, DesktopAdapter,
    SchemaNode, TablePage,
};
use rune::{Env, Runtime};

struct ReadOnly;
datazen_ui_api::default_desktop_ports!(ReadOnly, except SchemaPort);

impl datazen_ui_api::ports::ConnectionPort for ReadOnly {
    fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
        Ok(vec![])
    }

    fn native_navigator_objects_attachment(
        &self,
    ) -> Option<datazen_ui_api::native_navigator_objects::Attachment> {
        Some(owner())
    }
}

impl datazen_ui_api::ports::SchemaPort for ReadOnly {
    fn native_er_table_target(
        &self,
        attachment: &datazen_ui_api::native_navigator_objects::Attachment,
        db: &str,
        display: &str,
        id: &datazen_ui_api::native_er_catalog::Identity,
    ) -> Option<NativeStructureTarget> {
        if *attachment != owner()
            || db != "fixture"
            || display != "shown"
            || id.database != "fixture"
            || id.schema.as_deref() != Some("physical")
            || id.table != " shared.name "
        {
            return None;
        }
        Some(NativeStructureTarget {
            connection: "fixture".into(),
            session: 7,
            database: db.into(),
            schema: display.into(),
            table: id.table.clone(),
        })
    }
}

impl datazen_ui_api::ports::TablePort for ReadOnly {
    fn read_table_page(
        &mut self,
        _: &str,
        _: u32,
        _: u32,
        _: Option<&ColumnSort>,
        _: Option<&ColumnFilter>,
    ) -> Result<TablePage, String> {
        panic!("bare page")
    }

    fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
        panic!("write")
    }
}

impl DesktopAdapter for ReadOnly {
    fn begin_job(&mut self, job: AdapterJob) -> bool {
        assert!(matches!(
            job,
            AdapterJob::ReadBoundTable { .. } | AdapterJob::ReadBoundStructure { .. }
        ));
        true
    }
}
fn owner() -> datazen_ui_api::native_navigator_objects::Attachment {
    datazen_ui_api::native_navigator_objects::Attachment {
        connection: "fixture".into(),
        generation: 7,
        attachment_token: "test".into(),
        engine: "test".into(),
        quote_char: '"',
        default_database: Some("fixture".into()),
        object_kinds: vec![],
        object_databases: vec![],
        database_counts: false,
        relation_reads: true,
        batch_export: false,
        file_csv_import: false,
        server_status: false,
        process_list: false,
        terminate_process: false,
        privileges: false,
        grant_options: Vec::new(),
        revoke_table_privilege: false,
        drop_privilege_role: false,
        document_reads: false,
        document_writes: false,
    }
}

#[test]
fn mounted_er_secondary_click_opens_the_bound_read_only_tab() {
    let mut s = AppState::default();
    s.desktop = Box::new(ReadOnly);
    s.active = Section::Workspace;
    s.connection.desktop_connection = Some("fixture".into());
    s.connection.navigator_value_search_session_generation = Some(7);
    s.connection.desktop_connections = Some(vec![ConnectionProfile {
        id: "fixture".into(),
        name: "Fixture".into(),
        engine: "test".into(),
        host: None,
    }]);
    s.connection.desktop_catalog = Some(Catalog {
        databases: vec![DatabaseNode {
            name: "fixture".into(),
            schemas: vec![SchemaNode {
                name: "shown".into(),
                tables: vec![" shared.name ".into()],
                views: vec![],
            }],
        }],
    });
    s.schema.er_schema = Some(("fixture".into(), "shown".into()));
    use datazen_ui_api::native_er_catalog::{Column, Identity, Request, Table};
    s.schema.er_metadata = crate::views::er::metadata::State::Ready(
        Request {
            attachment: owner(),
            epoch: s.schema.er_graph_epoch,
            database: "fixture".into(),
            display_schema: "shown".into(),
            tables: vec![" shared.name ".into()],
        },
        [(
            " shared.name ".into(),
            Table {
                prediction: datazen_ui_api::native_er_catalog::PredictionMetadata::Unsupported,
                relation: Identity {
                    database: "fixture".into(),
                    schema: Some("physical".into()),
                    table: " shared.name ".into(),
                },
                columns: vec![Column {
                    name: "id".into(),
                    sql_type: "INTEGER".into(),
                }],
                primary_keys: vec!["id".into()],
                foreign_keys: vec![],
            },
        )]
        .into_iter()
        .collect(),
        Default::default(),
    );
    let mut rt = Runtime::new(
        s,
        crate::app::view,
        (1440.0, 900.0),
        Env {
            system_dark: false,
            scale: 1.0,
        },
    );
    rt.frame(0.0);
    rt.settle_all();
    let (x, y) = rt.find("er-title- shared.name ").expect("mounted ER node");
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    rt.frame(0.0);
    rt.settle_all();
    let (x, y) = rt
        .find("er-open-table-item0")
        .expect("stock ER context menu");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    rt.settle_all();
    assert_eq!(
        rt.state.selected_bound_table().unwrap().table,
        " shared.name "
    );
    assert_eq!(rt.state.selected_bound_table().unwrap().session, 7);
    assert!(rt.state.schema.er_schema.is_none());
    for key in [
        "view-fks",
        "view-ddl",
        "view-indexes",
        "commit-staged",
        "content-toolbar",
    ] {
        assert!(
            rt.find(key).is_none(),
            "{key} is unsupported for the scoped read-only tab"
        );
    }
    assert!(rt.find("view-data").is_some());
    assert!(rt.find("view-columns").is_some());

    use crate::types::TableView;
    let tab = rt.state.tabs.selected().map(|t| t.id);
    let owner = rt.state.selected_bound_table().unwrap().clone();
    assert_eq!(rt.state.selected_table().as_deref(), Some(" shared.name "));
    assert!(rt.state.table.table_read_error.is_none());
    let (read, data_target, _) = rt.state.table.active.bound_table.as_ref().expect("bound data read");
    assert_eq!(data_target, &owner);
    let read = *read;
    let (structure, structure_target, _) = rt
        .state
        .schema.bound_structure
        .as_ref()
        .expect("bound structure read");
    assert_eq!(structure_target, &owner);
    let structure = *structure;
    rt.state.reload_table_page();
    let (reload, reloaded_target, _) = rt.state.table.active.bound_table.as_ref().expect("bound reload");
    assert_ne!(*reload, read);
    assert_eq!(reloaded_target, &owner);

    let mut stale = owner.clone();
    stale.session = 6;
    rt.state
        .set_mounted_table_view(tab, Some(&stale), TableView::Columns);
    rt.state
        .set_mounted_table_view(None, Some(&owner), TableView::Columns);
    rt.state
        .set_mounted_table_view(tab, None, TableView::Columns);
    rt.state.set_table_view(TableView::ForeignKeys);
    assert_eq!(
        rt.state.table.table_view,
        TableView::Data,
        "obsolete or unsupported views do not change owner"
    );
    assert_eq!(rt.state.schema.bound_structure.as_ref().unwrap().0, structure);
    rt.state
        .set_mounted_table_view(tab, Some(&owner), TableView::Columns);
    assert_eq!(rt.state.table.table_view, TableView::Columns);
    let (refresh, refreshed_target, _) = rt.state.schema.bound_structure.as_ref().unwrap();
    assert_ne!(*refresh, structure);
    assert_eq!(refreshed_target, &owner);
}

#[test]
fn legacy_single_target_adapter_keeps_batch_order_and_missing_items() {
    use datazen_ui_api::ports::SchemaPort;

    let allowed = Identity {
        database: "fixture".into(),
        schema: Some("physical".into()),
        table: " shared.name ".into(),
    };
    let missing = Identity {
        table: "unknown".into(),
        ..allowed.clone()
    };
    let adapter = ReadOnly;
    let result = adapter
        .native_er_table_targets(&owner(), "fixture", "shown", &[&missing, &allowed])
        .expect("the compatibility path returns one entry per input");
    assert_eq!(result.len(), 2);
    assert!(result[0].is_none());
    assert_eq!(
        result[1],
        adapter.native_er_table_target(&owner(), "fixture", "shown", &allowed)
    );
}

#[test]
fn batch_render_hints_refuse_length_mismatch_and_wrong_owners() {
    let identity = Identity {
        database: "fixture".into(),
        schema: Some("physical".into()),
        table: " shared.name ".into(),
    };
    let second = Identity {
        table: "other".into(),
        ..identity.clone()
    };
    let request = Request {
        attachment: owner(),
        epoch: 6,
        database: "fixture".into(),
        display_schema: "shown".into(),
        tables: vec![identity.table.clone(), second.table.clone()],
    };
    let bound = NativeStructureTarget {
        connection: request.attachment.connection.clone(),
        session: request.attachment.generation,
        database: request.database.clone(),
        schema: request.display_schema.clone(),
        table: identity.table.clone(),
    };
    let wanted = || {
        vec![
            (identity.table.as_str(), &identity),
            (second.table.as_str(), &second),
        ]
    };
    assert!(authorized_targets(&request, wanted(), vec![Some(bound.clone())]).is_empty());
    assert!(
        authorized_targets(&request, wanted(), vec![Some(bound.clone()), None, None]).is_empty()
    );
    assert!(valid_table_name(" shared.name "));
    assert!(!valid_table_name(""));
    assert!(!valid_table_name("bad\0name"));
    let actual = authorized_targets(&request, wanted(), vec![Some(bound.clone()), None]);
    assert_eq!(actual.len(), 1);
    assert_eq!(actual.get(&identity.table), Some(&bound));
    let swapped = authorized_targets(&request, wanted(), vec![None, Some(bound.clone())]);
    assert!(swapped.is_empty());
    for wrong in [
        NativeStructureTarget {
            connection: "other".into(),
            ..bound.clone()
        },
        NativeStructureTarget {
            session: 6,
            ..bound.clone()
        },
        NativeStructureTarget {
            database: "other".into(),
            ..bound.clone()
        },
        NativeStructureTarget {
            schema: "other".into(),
            ..bound.clone()
        },
        NativeStructureTarget {
            table: "other".into(),
            ..bound.clone()
        },
    ] {
        assert!(authorized_targets(&request, wanted(), vec![Some(wrong), None]).is_empty());
    }
}
