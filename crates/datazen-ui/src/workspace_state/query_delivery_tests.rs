use super::*;

#[test]
fn background_query_completion_is_delivered_once_to_its_editor() {
    let mut state = AppState::default();
    let owner = state.open_query_tab("Background query").unwrap();
    let generation = state.next_query_generation();
    state.ensure_query_result_tab_for_generation(generation);
    state.bind_query_result_delivery(generation);
    state.query_loading = Some(generation);
    let visible = state.open_query_tab("Unloaded query").unwrap();
    assert!(!state.query_loading_for_editor());
    assert!(state.result_grid.is_none());

    let success = || AdapterDelivery::QueryPage {
        generation,
        page: Ok(TablePage {
            table: "result".into(),
            columns: vec!["value".into()],
            rows: vec![vec!["only on owner".into()]],
            page: 0,
            page_size: 25,
            total_rows: 1,
            sort: None,
            filter: None,
            primary_key: Vec::new(),
            read_only: None,
        }
        .into()),
        execution_stats: None,
        artifact: None,
        published: None,
        native_block_reason: None,
    };
    state.deliver_host_job(success());
    state.deliver_host_job(success());
    assert_eq!(state.tabs.selected().unwrap().id, visible);
    assert!(state.result_grid.is_none());
    assert!(state.query_result_tabs.is_empty());
    assert!(state.select_tab(owner));
    assert_eq!(
        state.result_grid.as_ref().unwrap().cell(0, 0),
        "only on owner"
    );

    let failed = state.next_query_generation();
    state.ensure_query_result_tab_for_generation(failed);
    state.bind_query_result_delivery(failed);
    assert!(state.select_tab(visible));
    state.deliver_host_job(AdapterDelivery::QueryPage {
        generation: failed,
        page: Err(
            "the statement failed: SqlError\n\n[DataZen safe diagnostic]\nrelation missing".into(),
        ),
        execution_stats: None,
        artifact: None,
        published: None,
        native_block_reason: None,
    });
    assert!(state.query_result_tabs.is_empty());
    assert!(state.select_tab(owner));
    assert!(state.query_result_tabs.iter().any(|result| {
        result.generation == Some(failed)
            && result.error_key == Some("query.nativeStatementRejected")
            && result.error_message.as_deref() == Some("relation missing")
    }));
    assert!(state.close_tab(owner));
    state.deliver_host_job(success());
    assert_eq!(state.tabs.selected().unwrap().id, visible);
    assert!(state.result_grid.is_none());
}

#[test]
fn refreshed_completion_catalog_preserves_the_active_editor_and_results() {
    let mut state = AppState::default();
    state.active = Section::Workspace;
    state.desktop_connection = Some("live-sql".into());
    state.desktop_catalog = Some(Catalog {
        databases: vec![datazen_ui_api::DatabaseNode {
            name: "app".into(),
            schemas: vec![datazen_ui_api::SchemaNode {
                name: "public".into(),
                tables: vec!["existing".into()],
                views: Vec::new(),
            }],
        }],
    });
    let tab = state.open_query_tab("Active query").unwrap();
    state.sql = crate::sql_editor::SqlEditor::from_doc("SELECT * FROM existing");
    let generation = state.next_query_generation();
    state.ensure_query_result_tab_for_generation(generation);
    state.query_loading = Some(generation);
    state.query_completion_refresh_serial = 9;
    state.query_completion_refresh.db_session_id = "live-sql".into();
    assert!(state.query_completion_refresh.begin_refresh());

    state.deliver_host_job(AdapterDelivery::QueryCompletionRefreshed {
        serial: 9,
        connection_id: "live-sql".into(),
        result: Ok(Catalog {
            databases: vec![datazen_ui_api::DatabaseNode {
                name: "app".into(),
                schemas: vec![datazen_ui_api::SchemaNode {
                    name: "public".into(),
                    tables: vec!["existing".into(), "created_outside_datazen".into()],
                    views: Vec::new(),
                }],
            }],
        }),
    });

    assert_eq!(state.desktop_connection.as_deref(), Some("live-sql"));
    assert_eq!(state.tabs.selected().map(|selected| selected.id), Some(tab));
    assert_eq!(state.sql.doc(), "SELECT * FROM existing");
    assert_eq!(state.query_loading, Some(generation));
    assert_eq!(state.query_result_tabs.len(), 1);
    assert!(state.query_result_tabs[0].grid.is_none());
    assert!(!state.query_completion_refresh.busy);
    assert_eq!(
        state.query_notice.as_deref(),
        Some(crate::i18n::t("query.refreshCompletionDone")),
    );
    assert_eq!(
        state.desktop_catalog.as_ref().unwrap().databases[0].schemas[0].tables,
        ["existing", "created_outside_datazen"],
    );
}
