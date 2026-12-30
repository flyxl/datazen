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

#[test]
fn picker_and_export_replies_belong_to_the_originating_result_even_after_switching_editors() {
    use crate::state_def::NativeQueryExportStatus as Export;
    let mut state = AppState::default();
    let owner = state.open_query_tab("Owner").unwrap();
    let first = state.add_query_result_tab(None);
    assert!(state.select_query_result_tab(first));
    state.query_export_dialog = Some(first);
    state.selected_result_mut().unwrap().export_status = Some(Export::ChoosingFile);

    let other = state.open_query_tab("Other").unwrap();
    let second = state.add_query_result_tab(None);
    assert!(state.select_query_result_tab(second));
    state.selected_result_mut().unwrap().export_status = Some(Export::ChoosingFile);
    state.query_export_dialog = Some(second);
    assert!(!state.accept_query_export_picker(first));
    assert!(state
        .retained_query_result_mut(first)
        .unwrap()
        .export_status
        .is_none());
    assert_eq!(state.selected_result().unwrap().id, second);
    assert!(state.accept_query_export_picker(second));
    assert!(!state.accept_query_export_picker(second));

    assert!(state.select_tab(owner));
    assert_eq!(state.selected_result().unwrap().id, first);
    state.deliver_host_job(AdapterDelivery::NativeQueryExportSaved {
        result_id: second,
        result: Ok(()),
    });
    state.deliver_host_job(AdapterDelivery::NativeQueryExportSaved {
        result_id: second,
        result: Err("late".into()),
    });
    assert!(state.selected_result().unwrap().export_status.is_none());
    assert!(state.select_tab(other));
    assert!(matches!(
        state.selected_result().unwrap().export_status,
        Some(Export::Saved)
    ));
}

#[test]
fn published_export_ignores_replies_before_confirmation_and_after_completion() {
    let mut state = AppState::default();
    let id = state.add_query_result_tab(None);
    assert!(state.select_query_result_tab(id));
    let tab = state.selected_result_mut().unwrap();
    tab.published_results = Some(datazen_ui_api::NativePublishedQueryResults {
        execution_id: "run".into(),
        artifact_ids: vec!["page".into()],
        truncated: true,
    });
    let saved = || AdapterDelivery::PublishedQueryArtifactSaved {
        result_id: id,
        result: Ok(("page".into(), 15)),
    };
    assert!(tab.published_export.begin_export());
    tab.published_export_review = Some("page".into());
    state.deliver_host_job(saved());
    let tab = state.selected_result_mut().unwrap();
    assert!(tab.published_export.busy);
    assert!(!tab.published_export.saved);
    tab.published_export_review = None;
    state.deliver_host_job(saved());
    state.deliver_host_job(AdapterDelivery::PublishedQueryArtifactSaved {
        result_id: id,
        result: Err("late".into()),
    });
    let export = &state.selected_result().unwrap().published_export;
    assert!(export.saved && !export.busy && export.error.is_none());
}

#[test]
fn chart_receipts_match_the_export_kind_and_only_finish_a_pending_save() {
    use crate::components::chart::native_export::ChartExportStatus as Status;
    use crate::state_def::{WorkflowChartExport, WorkflowChartOwner};
    use datazen_ui_api::NativeChartExportOwner::{Query, Workflow};
    let mut state = AppState::default();
    let editor = state.open_query_tab("Chart").unwrap();
    let id = state.add_query_result_tab(None);
    assert!(state.select_query_result_tab(id));
    state.selected_result_mut().unwrap().chart.export = Some(Status::ChoosingFile);
    let saved = |owner| AdapterDelivery::NativeChartSaved {
        owner,
        result: Ok(()),
    };
    state.deliver_host_job(saved(Query(id)));
    assert!(matches!(
        state.selected_result().unwrap().chart.export,
        Some(Status::ChoosingFile)
    ));
    state.selected_result_mut().unwrap().chart.export = Some(Status::Saving);
    state.open_query_tab("Second").unwrap();
    let workflow = u64::from(id);
    state.workflow_chart_image_export = Some(WorkflowChartExport {
        id: workflow,
        owner: WorkflowChartOwner {
            panel: None,
            step: "abc".into(),
        },
        status: Status::Saving,
    });
    state.deliver_host_job(saved(Query(id)));
    state.deliver_host_job(saved(Workflow(workflow + 1)));
    assert!(matches!(
        state.workflow_chart_image_export.as_ref().unwrap().status,
        Status::Saving
    ));
    state.deliver_host_job(AdapterDelivery::NativeChartSaved {
        owner: Workflow(workflow),
        result: Err("write".to_owned()),
    });
    state.deliver_host_job(saved(Workflow(workflow)));
    assert!(
        matches!(&state.workflow_chart_image_export.as_ref().unwrap().status,Status::Failed(msg) if msg=="write")
    );
    assert!(state.select_tab(editor));
    assert!(matches!(
        state.selected_result().unwrap().chart.export,
        Some(Status::Saved)
    ));
}
