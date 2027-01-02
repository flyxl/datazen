use super::*;

fn result_page(value: &str) -> datazen_ui_api::NativeQueryPage {
    datazen_ui_api::MemoryWorkspace::result_page(vec!["value".into()], vec![vec![value.into()]])
        .into()
}

fn completed_page(generation: u32, value: &str) -> AdapterDelivery {
    AdapterDelivery::QueryPage {
        generation,
        page: Ok(result_page(value)),
        execution_stats: None,
        artifact: None,
        published: None,
        native_block_reason: None,
    }
}

#[test]
fn background_query_completion_is_delivered_once_to_its_editor() {
    let mut state = AppState::default();
    let owner = state.open_query_tab("Background query").unwrap();
    let generation = state.next_query_generation();
    state.ensure_query_result_tab_for_generation(generation);
    state.bind_query_result_delivery(generation);
    state.query.query_loading = Some(generation);
    let visible = state.open_query_tab("Unloaded query").unwrap();
    assert!(!state.query_loading_for_editor());
    assert!(state.query.active_editor.results.grid.is_none());

    let success = || completed_page(generation, "only on owner");
    state.deliver_host_job(success());
    state.deliver_host_job(success());
    assert_eq!(state.tabs.selected().unwrap().id, visible);
    assert!(state.query.active_editor.results.grid.is_none());
    assert!(state.query.active_editor.results.tabs.is_empty());
    assert!(state.select_tab(owner));
    assert_eq!(
        state.query.active_editor.results.grid.as_ref().unwrap().cell(0, 0),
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
    assert!(state.query.active_editor.results.tabs.is_empty());
    assert!(state.select_tab(owner));
    assert!(state.query.active_editor.results.tabs.iter().any(|result| {
        result.generation == Some(failed)
            && result.error_key == Some("query.nativeStatementRejected")
            && result.error_message.as_deref() == Some("relation missing")
    }));
    assert!(state.close_tab(owner));
    state.deliver_host_job(success());
    assert_eq!(state.tabs.selected().unwrap().id, visible);
    assert!(state.query.active_editor.results.grid.is_none());
}

#[test]
fn parked_query_receipt_does_not_make_the_visible_table_read_only() {
    let mut state = AppState::default();
    state.workspace.connect("local").unwrap();
    let query = state.open_query_tab("Query").unwrap();
    let generation = state.next_query_generation();
    state.bind_query_result_delivery(generation);
    state.query.query_loading = Some(generation);
    let table = state.open_table_tab("customers").unwrap();
    assert!(state.table.active.grid.is_editable());
    let name = state.table.active.grid.column_name(1).unwrap().to_owned();
    let original = state.table.active.grid.cell(0, 1);
    state.deliver_host_job(completed_page(generation, "parked result"));
    assert_eq!(state.tabs.selected().unwrap().id, table);
    assert_eq!(state.table.active.grid.cell(0, 1), original);
    state
        .workspace
        .stage_cell(0, &name, "still writable".into())
        .unwrap();
    state.workspace.rollback_staged();

    assert!(state.select_tab(query));
    assert_eq!(
        state.query.active_editor.results.grid.as_ref().unwrap().cell(0, 0),
        "parked result"
    );
}

#[test]
fn parked_script_keeps_statement_artifacts_without_touching_visible_edit_controls() {
    use datazen_ui_api::{NativeQueryArtifact, NativeQueryScriptPage};

    let mut state = AppState::default();
    let owner = state.open_query_tab("Script").unwrap();
    let generation = state.next_query_generation();
    state.bind_query_result_delivery(generation);
    let visible = state.open_query_tab("Visible").unwrap();
    let result = state.add_query_result_tab(None);
    state.select_query_result_tab(result);
    state.load_result_page(vec!["value".into()], vec![vec!["visible row".into()]]);
    state.query.active_editor.results.find.owner = Some((visible, result));
    state.query.active_editor.results.find.input = rune::TextEdit::new("visible");
    state.query.active_editor.results.notice = Some("visible notice".into());
    let complete = || AdapterDelivery::QueryScriptPages {
        generation,
        pages: Ok(["first", "second"]
            .into_iter()
            .enumerate()
            .map(|(index, value)| NativeQueryScriptPage {
                page: result_page(value),
                artifact: Some(NativeQueryArtifact {
                    execution_id: "script".into(),
                    artifact_id: value.into(),
                    statement_index: index as u32,
                    columns: vec!["value".into()],
                    row_count: 1,
                    writable_keys: Vec::new(),
                }),
                published: None,
            })
            .collect()),
    };
    state.deliver_host_job(complete());
    state.deliver_host_job(complete());
    assert_eq!(state.query.active_editor.results.selected, Some(result));
    assert_eq!(state.query.active_editor.results.find.owner, Some((visible, result)));
    assert_eq!(state.query.active_editor.results.find.input.text, "visible");
    assert_eq!(state.query.active_editor.results.notice.as_deref(), Some("visible notice"));
    assert_eq!(
        state.query.active_editor.results.grid.as_ref().unwrap().cell(0, 0),
        "visible row"
    );

    state.query.active_editor.results.export_dialog = Some(result);
    assert!(state.select_tab(owner));
    assert_eq!(state.query.active_editor.results.tabs.len(), 2);
    assert_eq!(state.query.active_editor.results.grid.as_ref().unwrap().cell(0, 0), "first");
    let second = state.query.active_editor.results.tabs[1].id;
    assert!(state.select_query_result_tab(second));
    assert_eq!(state.query.active_editor.results.grid.as_ref().unwrap().cell(0, 0), "second");
    let artifact = state.query.active_editor.results.selected().unwrap().artifact.as_ref().unwrap();
    assert_eq!(artifact.artifact_id, "second");
    assert_eq!(artifact.statement_index, 1);
    assert!(state.select_tab(visible));
    assert_eq!(state.query.active_editor.results.selected, Some(result));
    assert_eq!(state.query.active_editor.results.export_dialog, None);
}

#[test]
fn synchronous_replacement_drops_the_superseded_grid() {
    let mut state = AppState::default();
    state.open_query_tab("Query").unwrap();
    let generation = state.next_query_generation();
    for value in ["original", "replacement"] {
        let page = datazen_ui_api::MemoryWorkspace::result_page(
            vec!["value".into()],
            vec![vec![value.into()]],
        );
        state.deliver_query_result(generation, page);
        assert_eq!(state.query.active_editor.results.grid.as_ref().unwrap().cell(0, 0), value);
        assert!(state.query.active_editor.results.selected().unwrap().grid.is_none());
        assert_eq!(state.query.active_editor.results.tabs.len(), 1);
    }
}

#[test]
fn disconnect_does_not_reuse_result_ids_or_deliver_the_old_receipt() {
    let mut state = AppState::default();
    state.connection.desktop_connection = Some("same".into());
    state.connection.navigator_value_search_session_generation = Some(3);
    state.table.read_generation = 3;
    state.open_query_tab("Before disconnect").unwrap();
    let old_generation = state.next_query_generation();
    let old_result = state.ensure_query_result_tab_for_generation(old_generation);
    state.bind_query_result_delivery(old_generation);
    state.query.query_loading = Some(old_generation);
    state.disconnect();
    assert!(state.connection.desktop_connection.is_none());
    assert!(state.connection.navigator_value_search_session_generation.is_none());

    let reconnect = state.next_read_generation();
    state.connection.connect_loading = Some(reconnect);
    state.deliver_host_job(AdapterDelivery::ConnectionOpened {
        generation: reconnect,
        id: "same".into(),
        catalog: Ok(Catalog { databases: vec![] }),
    });
    assert_eq!(state.connection.desktop_connection.as_deref(), Some("same"));
    assert_eq!(state.connection.navigator_value_search_session_generation, Some(reconnect));
    assert_ne!(reconnect, 3);
    let new_tab = state.open_query_tab("After disconnect").unwrap();
    let new_generation = state.next_query_generation();
    let new_result = state.ensure_query_result_tab_for_generation(new_generation);
    state.bind_query_result_delivery(new_generation);
    state.query.query_loading = Some(new_generation);
    state.query.native_query = Some(crate::native_query_close::NativeQuery::new(
        new_generation, new_tab, "SELECT 'fresh marker'".into(),
    ));
    state.deliver_host_job(completed_page(old_generation, "retired result"));
    state.deliver_host_job(AdapterDelivery::QueryStopRejected { generation: old_generation });
    state.deliver_host_job(AdapterDelivery::QueryTerminal { generation: old_generation });
    assert_ne!(new_result, old_result);
    assert_eq!(state.query.active_editor.results.tabs.len(), 1);
    assert_eq!(state.query.active_editor.results.tabs[0].id, new_result);
    assert!(state.query.active_editor.results.grid.is_none());
    assert_eq!(state.tabs.selected().unwrap().id, new_tab);
    assert_eq!(state.query.query_loading, Some(new_generation));
    assert!(state.native_query_running_in(new_tab));
    state.deliver_host_job(completed_page(new_generation, "current marker"));
    assert_eq!(state.query.active_editor.results.grid.as_ref().unwrap().cell(0, 0), "current marker");
    assert_eq!(state.query.active_editor.results.selected, Some(new_result));
    assert!(state.query.query_loading.is_none());
    state.deliver_host_job(completed_page(old_generation, "retired result"));
    assert_eq!(state.query.active_editor.results.grid.as_ref().unwrap().cell(0, 0), "current marker");
}

#[test]
fn refreshed_completion_catalog_preserves_the_active_editor_and_results() {
    let mut state = AppState::default();
    state.active = Section::Workspace;
    state.connection.desktop_connection = Some("live-sql".into());
    state.connection.desktop_catalog = Some(Catalog {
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
    state.query.active_editor.sql = crate::sql_editor::SqlEditor::from_doc("SELECT * FROM existing");
    let generation = state.next_query_generation();
    state.ensure_query_result_tab_for_generation(generation);
    state.query.query_loading = Some(generation);
    state.query.query_completion_refresh_serial = 9;
    assert!(state.query.query_completion_refresh.begin_refresh("live-sql"));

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

    assert_eq!(state.connection.desktop_connection.as_deref(), Some("live-sql"));
    assert_eq!(state.tabs.selected().map(|selected| selected.id), Some(tab));
    assert_eq!(state.query.active_editor.sql.doc(), "SELECT * FROM existing");
    assert_eq!(state.query.query_loading, Some(generation));
    assert_eq!(state.query.active_editor.results.tabs.len(), 1);
    assert!(state.query.active_editor.results.tabs[0].grid.is_none());
    assert!(!state.query.query_completion_refresh.busy);
    assert_eq!(
        state.query.active_editor.results.notice.as_deref(),
        Some(crate::i18n::t("query.refreshCompletionDone")),
    );
    assert_eq!(
        state.connection.desktop_catalog.as_ref().unwrap().databases[0].schemas[0].tables,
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
    state.query.active_editor.results.export_dialog = Some(first);
    state.query.active_editor.results.selected_mut().unwrap().export_status = Some(Export::ChoosingFile);

    let other = state.open_query_tab("Other").unwrap();
    let second = state.add_query_result_tab(None);
    assert!(state.select_query_result_tab(second));
    state.query.active_editor.results.selected_mut().unwrap().export_status = Some(Export::ChoosingFile);
    state.query.active_editor.results.export_dialog = Some(second);
    assert!(!state.accept_query_export_picker(first));
    assert!(state
        .retained_query_result_mut(first)
        .unwrap()
        .export_status
        .is_none());
    assert_eq!(state.query.active_editor.results.selected().unwrap().id, second);
    assert!(state.accept_query_export_picker(second));
    assert!(!state.accept_query_export_picker(second));

    assert!(state.select_tab(owner));
    assert_eq!(state.query.active_editor.results.selected().unwrap().id, first);
    state.deliver_host_job(AdapterDelivery::NativeQueryExportSaved {
        result_id: second,
        result: Ok(()),
    });
    state.deliver_host_job(AdapterDelivery::NativeQueryExportSaved {
        result_id: second,
        result: Err("late".into()),
    });
    assert!(state.query.active_editor.results.selected().unwrap().export_status.is_none());
    assert!(state.select_tab(other));
    assert!(matches!(
        state.query.active_editor.results.selected().unwrap().export_status,
        Some(Export::Saved)
    ));
}

#[test]
fn published_export_ignores_replies_before_confirmation_and_after_completion() {
    let mut state = AppState::default();
    let id = state.add_query_result_tab(None);
    assert!(state.select_query_result_tab(id));
    let tab = state.query.active_editor.results.selected_mut().unwrap();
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
    let tab = state.query.active_editor.results.selected_mut().unwrap();
    assert!(tab.published_export.busy);
    assert!(!tab.published_export.saved);
    tab.published_export_review = None;
    state.deliver_host_job(saved());
    state.deliver_host_job(AdapterDelivery::PublishedQueryArtifactSaved {
        result_id: id,
        result: Err("late".into()),
    });
    let export = &state.query.active_editor.results.selected().unwrap().published_export;
    assert!(export.saved && !export.busy && export.error.is_none());
}

#[test]
fn chart_receipts_match_the_export_kind_and_only_finish_a_pending_save() {
    use crate::components::chart::native_export::ChartExportStatus as Status;
    use crate::state_def::{WorkflowChartExport, WorkflowStepSource};
    use crate::types::{ResultView, Section};
    use crate::views::workflow_page::{WorkflowHistoryPanel, WorkflowPanel};
    use datazen_ui_api::{StepExecutionResult, StepStatus, WorkflowExecutionResult};
    use datazen_ui_api::NativeChartExportOwner::{Query, Workflow};
    let mut state = AppState::default();
    let editor = state.open_query_tab("Chart").unwrap();
    let id = state.add_query_result_tab(None);
    assert!(state.select_query_result_tab(id));
    state.query.active_editor.results.selected_mut().unwrap().chart.export = Some(Status::ChoosingFile);
    let saved = |owner| AdapterDelivery::NativeChartSaved {
        owner,
        result: Ok(()),
    };
    state.deliver_host_job(saved(Query(id)));
    assert!(matches!(
        state.query.active_editor.results.selected().unwrap().chart.export,
        Some(Status::ChoosingFile)
    ));
    state.query.active_editor.results.selected_mut().unwrap().chart.export = Some(Status::Saving);
    state.open_query_tab("Second").unwrap();
    let workflow = u64::from(id);
    state.workflow.workflow_panels.push(WorkflowPanel::History(WorkflowHistoryPanel {
        id: "chart".into(),
        history_id: "report".into(),
        workflow_name: "Chart".into(),
        created_at: String::new(),
        result: WorkflowExecutionResult {
            success: true,
            final_output: String::new(),
            steps: vec![StepExecutionResult {
                step_id: "abc".into(),
                step_type: "query".into(),
                status: StepStatus::Success,
                result: None,
                execution_time_ms: 0,
                error: None,
                connection_name: None,
                sql_executed: None,
            }],
            total_time_ms: 0,
            error: None,
        }
        .into(),
    }));
    state.active = Section::Workflows;
    state.workflow.workflow_active_panel = Some("chart".into());
    state.workflow.workflow_active_step = Some(0);
    state.set_workflow_step_chart("abc", true);
    let source = WorkflowStepSource::capture(&state, ResultView::Chart).unwrap();
    state.workflow.workflow_chart_image_export = Some(WorkflowChartExport {
        id: workflow,
        owner: source,
        status: Status::Saving,
    });
    state.deliver_host_job(saved(Query(id)));
    state.deliver_host_job(saved(Workflow(workflow + 1)));
    assert!(matches!(
        state.workflow.workflow_chart_image_export.as_ref().unwrap().status,
        Status::Saving
    ));
    state.deliver_host_job(AdapterDelivery::NativeChartSaved {
        owner: Workflow(workflow),
        result: Err("write".to_owned()),
    });
    state.deliver_host_job(saved(Workflow(workflow)));
    assert!(
        matches!(&state.workflow.workflow_chart_image_export.as_ref().unwrap().status,Status::Failed(msg) if msg=="write")
    );
    assert!(state.select_tab(editor));
    assert!(matches!(
        state.query.active_editor.results.selected().unwrap().chart.export,
        Some(Status::Saved)
    ));
}

#[test]
fn hosted_declined_query_keeps_the_previous_result_and_reports_refusal() {
    let mut state = AppState::without_demo_data();
    let editor = state.open_query_tab("Hosted").unwrap();
    let previous = state.add_query_result_tab(None);
    assert!(state.select_query_result_tab(previous));
    state.load_result_page(vec!["expr".into()], vec![vec!["previous".into()]]);

    state.issue_prepared_query(editor, "SELECT 1".into(), None, None);

    assert_eq!(state.query.active_editor.results.selected, Some(previous));
    assert_eq!(state.query.active_editor.results.tabs.len(), 1);
    assert_eq!(state.query.active_editor.results.grid.as_ref().unwrap().cell(0, 0), "previous");
    assert!(state.query.query_loading.is_none());
    assert_eq!(
        state.query.active_editor.results.notice.as_deref(),
        Some("The query worker could not start the statement.")
    );
}

#[test]
fn explicit_demo_query_uses_real_demo_data_and_remains_read_only() {
    let mut state = AppState::default();
    state.workspace.connect("local").unwrap();
    let table = state.open_table_tab("customers").unwrap();
    let editor = state.open_query_tab("Demo").unwrap();
    state.issue_prepared_query(editor, "SELECT 1".into(), None, None);

    let result = state.query.active_editor.results.grid.as_ref().unwrap();
    assert_eq!(result.cell(0, 0), "1");
    assert_eq!(result.read_only_reason(), Some("query result"));
    assert!(!result.is_editable());
    assert_eq!(
        state.workspace.stage_cell(0, "name", "wrong".into()),
        Err("a query result is open: results are read-only".into())
    );
    assert!(state.select_tab(table));
    assert!(state.table.active.grid.is_editable());
    assert_eq!(state.table.active.grid.cell(0, 1), "customer-0");
}

#[test]
fn hosted_typed_result_keeps_value_order_type_and_null_provenance_without_table_scope() {
    let mut state = AppState::without_demo_data();
    state.open_query_tab("Typed").unwrap();
    let generation = state.next_query_generation();
    state.ensure_query_result_tab_for_generation(generation);
    state.bind_query_result_delivery(generation);
    let page = datazen_ui_api::NativeQueryPage {
        page: TablePage {
            table: "source_relation".into(),
            columns: vec!["duplicate".into(), "duplicate".into(), "text".into()],
            rows: vec![vec![
                "9223372036854775807".into(),
                "NULL".into(),
                "NULL".into(),
            ]],
            page: 99,
            page_size: 25,
            total_rows: 999,
            sort: None,
            filter: None,
            primary_key: vec!["duplicate".into()],
            read_only: None,
        },
        column_types: vec!["BIGINT".into(), "JSON".into(), "TEXT".into()],
        null_cells: vec![vec![false, true, false]],
    };
    state.deliver_host_job(AdapterDelivery::QueryPage {
        generation,
        page: Ok(page),
        execution_stats: None,
        artifact: None,
        published: None,
        native_block_reason: None,
    });

    let result = state.query.active_editor.results.grid.as_ref().unwrap();
    assert_eq!(result.table_label(), "result");
    assert_eq!(result.read_only_reason(), Some("query result"));
    assert!(!result.is_editable());
    assert!(result.commit_batch().is_none());
    assert_eq!(result.page(), 0);
    assert_eq!(result.column_name(0), Some("duplicate"));
    assert_eq!(result.column_name(1), Some("duplicate"));
    assert_eq!(result.query_column_type(0), Some("BIGINT"));
    assert_eq!(result.query_column_type(1), Some("JSON"));
    assert_eq!(result.query_column_type(2), Some("TEXT"));
    assert_eq!(result.cell(0, 0), "9223372036854775807");
    assert!(result.is_result_null(0, 1));
    assert_eq!(result.cell(0, 2), "NULL");
    assert!(!result.is_result_null(0, 2));
    assert!(!state.table.active.grid.has_page());
}
