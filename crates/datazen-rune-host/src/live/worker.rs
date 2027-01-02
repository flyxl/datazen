//! Single live FIFO, runtime startup, owner pruning, and delivery order.
use super::worker_resources::WorkerResources;
use super::*;

pub(super) fn spawn(resources: WorkerResources) -> thread::JoinHandle<()> {
    let WorkerResources {
        mut job_rx,
        answer_tx,
        registry,
        worker_drivers,
        worker_data_dir,
        worker_native_mcp_clients,
        #[cfg(unix)]
        worker_query_history,
        worker_history,
        worker_workflow_history,
        worker_dashboard_store,
        monitor_host,
        #[cfg(unix)]
        worker_snippets,
        #[cfg(target_os = "linux")]
        worker_favorites,
        worker_schemas,
        worker_repository,
        worker_service,
        worker_session,
        worker_transactions,
        worker_runtime,
        worker_backend,
        worker_profiles,
        worker_settings,
        worker_workflows,
        #[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
        worker_workflow_store,
        #[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
        worker_workflow_widget_physical,
        worker_query_dashboard,
        #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
        worker_time_display,
        #[cfg(unix)]
        worker_delete_owner,
        #[cfg(unix)]
        worker_delete_repository,
        #[cfg(unix)]
        mut saved_delete,
    } = resources;
    thread::Builder::new()
        .name("datazen-live-jobs".into())
        .spawn(move || {
            let Some(runtime) = worker_startup::open(
                &mut job_rx,
                &answer_tx,
                #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
                &worker_time_display,
            ) else {
                return;
            };
            let mut index_attachment_revision = None;
            #[cfg(unix)]
            let mut opened_profile: Option<(datazen_ui_api::native_sql_close::Owner,
                Arc<crate::store::saved_delete::SavedDeleteTicket>)> = None;
            #[cfg(unix)]
            let mut opened_other_delete_profile = None;
            #[cfg(unix)]
            let mut object_filter = crate::saved_object_filter_controller::Controller::default();
            #[cfg(unix)]
            let mut query_retention = crate::history::query_retention_worker::Controller::default();
            #[cfg(unix)]
            let mut toolbar_history_clear = toolbar_clear::Controller::default();
            #[cfg(target_os = "linux")]
            let mut combined_retention = crate::history::combined_retention_worker::Controller::default();
            let mut latest_table_page = None;
            #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
            let mut retained_time_read = retained_time_display::Worker::default();
            let mut migration_jobs_lock = live_data_sync::jobs_lock(&worker_data_dir);
            let migration_jobs_owner = migration_jobs_lock.as_mut().and_then(|lock| lock.try_write().ok());
            let migration_jobs = migration_jobs_owner.as_ref().and_then(|_| {
                runtime.block_on(live_data_sync::jobs_host(&worker_data_dir)).ok()
            });
            let migration_ports = live_data_sync::ExecutionPorts {
                runtime: &worker_runtime,
                connections: &worker_service,
                jobs: migration_jobs.as_ref(),
                history: &worker_history,
            };
            let mut result_leases = live_result_write::Leases::default();
            let mut retained = retained_kv::Sessions::default();
            let mut recent = kv_recent::Recent::default();
            #[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
            let mut workflow_projection_proof: Option<(workflow_widget_ui::Ticket,
                QueuedSqlOwner, Arc<datazen_driver_bundle::file::ProjectionMainProof>)> = None;
            // Independent of the active page; the worker keeps its Tokio
            // runtime live even while waiting for UI jobs.
            let monitor_engine = monitor_host.as_ref().map(|host| host.start(&runtime));
            while let Some(job) = runtime.block_on(job_rx.recv()) {
                #[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
                if workflow_projection_proof.as_ref().is_some_and(|(_, owner, proof)| {
                    !proof.still_current() || worker_session.lock().ok().and_then(|live|
                        QueuedSqlAdmission::snapshot(&live)).as_ref() != Some(owner)
                }) {
                    workflow_projection_proof = None;
                    if let Ok(mut clear) = worker_workflow_widget_physical.lock() { *clear = None; }
                }
                let current = live_result_write::attachment(&worker_session);
                runtime.block_on(result_leases.prune(&worker_runtime, current.as_deref()));
                let attached_generation = worker_session.lock().ok()
                    .filter(|live| live.is_open()).map(|live| live.generation);
                runtime.block_on(worker_transactions.prune(&worker_runtime, attached_generation));
                #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
                retained_time_read.prune(&worker_time_display, &worker_session);
                let answer = match job {
                    HostJob::NativeMcpClient { epoch, action } => {
                        let result = runtime.block_on(crate::native_mcp_client::perform_action(
                            &worker_native_mcp_clients,
                            &worker_data_dir,
                            &action,
                        ));
                        Deliver(AdapterDelivery::NativeMcpClient { epoch, action, result })
                    }
                    HostJob::ReadQueryTool { request, reply } => {
                        let result = runtime.block_on(live_query_tool_metadata::read(&worker_session, &request));
                        let _ = reply.send(QueryToolReadReply { request, result });
                        continue;
                    }
                    #[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
                    HostJob::RunNativeWorkflowWidget { intent, owner, main_id, operation } => {
                        workflow_widget_port::run_worker_job(
                            &runtime, &worker_session, &worker_data_dir, &worker_dashboard_store,
                            &worker_workflow_store, &worker_workflow_widget_physical,
                            &mut workflow_projection_proof, intent, owner, main_id, operation,
                        );
                        continue;
                    }
                    HostJob::RollbackEditorTransaction { tab, pin, reply } => {
                        let current = worker_session.lock().is_ok_and(|live| {
                            live.generation == pin.generation
                                && live.allows_editor_query_database(&pin.target)
                        });
                        let rolled_back = current && runtime.block_on(worker_transactions.rollback(
                            &worker_runtime,
                            tab,
                            pin,
                        ));
                        let _ = reply.send(rolled_back);
                        continue;
                    }
                    HostJob::EndEditorTransaction { tab, confirmation } => {
                        if let Some(request) = confirmation {
                            let current = worker_session.lock().is_ok_and(|live| {
                                live.generation == request.pin.generation
                                    && live.allows_editor_query_database(&request.pin.target)
                                    && live.allows_editor_query_database(&request.target)
                            });
                            let switched = current && runtime.block_on(worker_transactions.switch(
                                &worker_runtime, tab, request.pin, request.target,
                            ));
                            let _ = request.reply.send(switched);
                        } else {
                            runtime.block_on(worker_transactions.release(&worker_runtime, tab));
                        }
                        continue;
                    }
                    #[cfg(unix)]
                    HostJob::QueryRetention(owner, request, reply) => {
                        let _ = reply.send(query_retention.handle(&worker_query_history, owner, request));
                        continue;
                    }
                    #[cfg(target_os = "linux")]
                    HostJob::CombinedRetention(owner, request, reply) => {
                        let _ = reply.send(combined_retention.handle(&worker_query_history, &worker_workflow_history, owner, request));
                        continue;
                    }
                    HostJob::SavedDelete(request, reply) => {
                        profile_mutation_worker::delete(
                            &runtime, &worker_runtime, &worker_session,
                            #[cfg(unix)] &worker_schemas,
                            #[cfg(unix)] &mut saved_delete,
                            #[cfg(unix)] &opened_profile,
                            #[cfg(unix)] &opened_other_delete_profile,
                            #[cfg(unix)] &recent,
                            &mut retained, request, reply,
                        );
                        continue;
                    }
                    HostJob::CancelSavedDelete(owner) => {
                        #[cfg(unix)]
                        if let Some(controller) = &mut saved_delete {
                            controller.cancel(owner);
                        }
                        #[cfg(not(unix))]
                        let _ = owner;
                        continue;
                    }
                    #[cfg(unix)]
                    HostJob::SavedObjectFilter(request, reply) => {
                        profile_mutation_worker::save_filter(
                            &worker_session, &worker_delete_repository, &mut opened_profile,
                            &mut object_filter, request, reply,
                        );
                        continue;
                    }
                    #[cfg(unix)]
                    HostJob::LegacySnippets(request, reply) => {
                        let _ = reply.send(worker_snippets.run_legacy_request(request));
                        continue;
                    }
                    HostJob::GridExport {
                        work,
                        #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
                        owner,
                    } => {
                        let receipt = latest_table_page.as_ref();
                        #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
                        let receipt = retained_time_read.receipt(&owner).or(receipt);
                        runtime.block_on(work.run(&worker_session, receipt));
                        continue;
                    }
                    HostJob::NavigatorBatchExport(work) => {
                        runtime.block_on(work.run(&worker_session));
                        continue;
                    }
                    HostJob::NavigatorObjects(request, reply) => {
                        let _ = reply.send(runtime.block_on(navigator_objects::read(&worker_session, request)));
                        continue;
                    }
                    HostJob::SqlCommand(command) => {
                        command(sql_jobs::Worker::Ready(&runtime, &worker_session));
                        continue;
                    }
                    HostJob::DetachedSync(job) => {
                        runtime.block_on(job.run(&worker_service, &registry, &worker_history, &worker_data_dir, Some(&migration_ports)));
                        continue;
                    }
                    HostJob::NativePrompts { epoch, request } => Deliver(AdapterDelivery::NativePrompts {
                        epoch,
                        result: runtime.block_on(live_prompts::run(&worker_data_dir, &registry, request)),
                    }),
                    HostJob::CloseSql { request, reply } => {
                        session_lifecycle::close_delivery(
                            &runtime, &worker_runtime, &worker_session, &worker_schemas,
                            #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
                            &mut retained_time_read,
                            request, reply,
                        );
                        continue;
                    }
                    HostJob::CloseKv { connection_id, session_generation } => {
                        runtime.block_on(retained.close(
                            &worker_session, &connection_id, session_generation,
                        ));
                        continue;
                    }
                    HostJob::RetireEditedConnection { id } => {
                        session_lifecycle::retire_delivery(
                            &runtime, &worker_runtime, &worker_session, &worker_schemas,
                            #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
                            &mut retained_time_read,
                            &mut retained, &mut index_attachment_revision, id,
                        );
                        continue;
                    }
                    HostJob::ProbeConnection { request_id, config } => {
                        let result = runtime.block_on(probe_connection(
                            &worker_data_dir, &registry, config, ProbeRoute::Standard,
                        ));
                        Deliver(AdapterDelivery::ConnectionProbed { request_id, result })
                    }
                    HostJob::ProbeKv { epoch, config } => {
                        let result = runtime.block_on(probe_connection(
                            &worker_data_dir, &registry, config, ProbeRoute::DirectKv,
                        )).map_err(|error| match error {
                            ConnectionProbeError::Unavailable => KvProbeError::NotLinked,
                            ConnectionProbeError::TimedOut => KvProbeError::TimedOut,
                            _ => KvProbeError::Failed,
                        });
                        Deliver(AdapterDelivery::KvProbed { epoch, result })
                    }
                    HostJob::NativeKvAllSearch { activation, request, work, reply } => {
                        let result = if Some(activation) == retained_kv::activation(&worker_session, &request.owner.connection_id, request.owner.session_generation) {
                            runtime.block_on(native_kv_string_search::run_all(&worker_session, &request, work))
                        } else { Err(datazen_ui_api::NativeKvStringSearchError::Stale) };
                        let _ = reply.send(datazen_ui_api::NativeKvAllSearchDelivery { request, result });
                        continue;
                    }
                    HostJob::NativeKvStringSearch { activation, request, work, reply } => {
                        let result = if Some(activation) == retained_kv::activation(&worker_session, &request.owner.connection_id, request.owner.session_generation) {
                            runtime.block_on(native_kv_string_search::run(&worker_session, &request, work))
                        } else { Err(datazen_ui_api::NativeKvStringSearchError::Stale) };
                        let _ = reply.send(datazen_ui_api::NativeKvStringSearchDelivery { request, result });
                        continue;
                    }
                    HostJob::ReadKv(activation, request) =>
                        kv_worker::read_delivery(&runtime, &worker_session, &mut recent, activation, request),
                    HostJob::RefreshQueryCompletion { serial, connection_id, session } => {
                        let result = runtime.block_on(query_catalog_refresh::refresh(
                            &worker_session,
                            &worker_schemas,
                            &session,
                            &connection_id,
                        ));
                        Deliver(AdapterDelivery::QueryCompletionRefreshed {
                            serial,
                            connection_id,
                            result,
                        })
                    }
                    HostJob::OpenConnection { generation, id } =>
                        session_lifecycle::open_delivery(
                            &runtime, &worker_runtime, &worker_data_dir, &registry, &worker_session,
                            &worker_schemas, &worker_service, &worker_profiles, &mut retained,
                            &mut index_attachment_revision,
                            #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
                            &mut retained_time_read,
                            #[cfg(unix)] &worker_delete_repository,
                            #[cfg(unix)] &mut opened_profile,
                            #[cfg(unix)] &mut opened_other_delete_profile,
                            #[cfg(unix)] &worker_delete_owner,
                            #[cfg(unix)] &mut object_filter,
                            #[cfg(unix)] &mut recent,
                            generation, id,
                        ),
                    HostJob::ValueSearch { generation, value, mode, session } => {
                        let hits = if session.allows(&worker_session) {
                            runtime.block_on(value_search_scan(
                                &worker_session,
                                &value,
                                &mode,
                            ))
                        } else {
                            Err("The SQL connection changed before value search started.".into())
                        };
                        Deliver(AdapterDelivery::ValueSearched { generation, hits })
                    }
                    HostJob::RunWorkflow { generation, target, session, scope, variables } => {
                        let attachment = workflow_host::WorkflowAttachment {
                            admission: &session,
                            scope: scope.as_ref(),
                        };
                        // Opens and runs share this FIFO; check before any definition or SQL.
                        let current = worker_session.lock().is_ok_and(|live| attachment.owns(&live));
                        let results = if current {
                            runtime.block_on(run_workflow_engine(
                                &worker_workflows,
                                &worker_repository,
                                &worker_session,
                                &worker_workflow_history,
                                &target,
                                attachment,
                                variables,
                            ))
                        } else {
                            Err("The SQL connection changed before the workflow started. Run it again from the intended connection.".into())
                        };
                        Deliver(target.into_delivery(generation, results))
                    }
                    HostJob::PreviewTableRead { epoch, session, table, bound, page, page_size,
                        default_order, count_strategy, sort, filter, structured, raw_preview } => {
                        let result = if session.allows(&worker_session) {
                            runtime.block_on(preview_live_table(&worker_session, &table, bound.as_ref(), page, page_size,
                                default_order, count_strategy, sort, filter, structured, raw_preview))
                        } else { Err("The SQL connection changed. Reopen the table.".into()) };
                        Deliver(AdapterDelivery::TableReadPreview { epoch, result })
                    }
                    HostJob::ReadTable {
                        generation, table, session, page, page_size, default_order, count_strategy,
                        sort, filter, structured,
                    } => table_read_worker::ordinary_delivery(
                        &runtime, &worker_runtime, &worker_session, &worker_schemas, &mut latest_table_page,
                        #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
                        &mut retained_time_read,
                        #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
                        &worker_time_display,
                        #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
                        &opened_profile,
                        generation, table, session, page, page_size, default_order, count_strategy, sort, filter, structured,
                    ),
                    HostJob::TableTransaction {
                        generation,
                        table,
                        session,
                        operation,
                    } => Deliver(AdapterDelivery::NativeTableTransaction {
                        generation,
                        snapshot: runtime.block_on(live_table_transaction::run(
                            &worker_runtime,
                            &worker_session,
                            &session,
                            &table,
                            operation,
                        )),
                    }),
                    #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
                    HostJob::ReadRetainedTableTimeDisplay(request) => {
                        let result = runtime.block_on(retained_time_read.read(
                            &worker_time_display, &worker_session, worker_delete_repository.as_deref(),
                            opened_profile.as_ref(), &request, &worker_settings,
                        ));
                        HostAnswer::RetainedTableTimeDisplay { request, result }
                    }
                    #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
                    HostJob::AcceptRetainedTableTimeDisplay(ack) => {
                        let committed = retained_time_read.promote(
                            &worker_time_display, &worker_session, worker_delete_repository.as_deref(),
                            opened_profile.as_ref(), &ack, &worker_settings,
                        );
                        Deliver(AdapterDelivery::NativeTableTimeDisplayCommitted { ack, committed })
                    }
                    HostJob::ReadBoundTable { generation, session, target, page, page_size, sort, filter, structured, value_search } =>
                        table_read_worker::bound_delivery(
                            &runtime, &worker_runtime, &worker_session, &worker_schemas, &mut latest_table_page,
                            #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
                            &mut retained_time_read,
                            generation, session, target, page, page_size, sort, filter, structured, value_search,
                        ),
                    HostJob::ReadColumnStats { revision, session, target, column } => {
                        let result = runtime.block_on(column_stats::read(&worker_session, &session, &target, &column));
                        Deliver(AdapterDelivery::ColumnStats { revision, result })
                    }
                    HostJob::ReadQueryCompletionColumns { serial, session, target } => {
                        let result = runtime.block_on(bound_structure::read_query_columns(&worker_session, &session, &target));
                        Deliver(AdapterDelivery::QueryCompletionColumns { serial, target, result })
                    }
                    HostJob::ReadBoundStructure { generation, session, target } => {
                        let result = if session.allows(&worker_session) {
                            runtime.block_on(bound_structure::read(&worker_session, &target))
                        } else {
                            Err("The SQL connection changed before this read started. Reopen the table and try again.".into())
                        };
                        Deliver(AdapterDelivery::BoundStructure { generation, target, result })
                    }
                    HostJob::ReadErCatalog { request, reply, queued_at } => {
                        use datazen_ui_api::native_er_catalog::Reply;
                        let result = runtime.block_on(er_catalog::read(&worker_session, &request, queued_at));
                        let _ = reply.send(Reply { request, result });
                        continue;
                    }
                    HostJob::DescribeCreateTable { session, target, reply } => {
                        let result = runtime.block_on(create_table::describe(&worker_session, &session, target));
                        let _ = reply.send(result);
                        continue;
                    }
                    HostJob::SubmitCreateTable { session, request, reviewed, revision, reply } => {
                        let target = &request.target;
                        let result = if index_attachment_revision.as_ref()
                            == Some(&(target.current.connection_id.clone(), target.live_generation, revision))
                        {
                            runtime.block_on(create_table::submit(
                                &worker_session, &session, &worker_runtime, request, reviewed, revision,
                            ))
                        } else {
                            Err("The connection profile changed. Review the table again.".into())
                        };
                        let _ = reply.send(result);
                        continue;
                    }
                    HostJob::PreviewCreateTable { session, request, reply } => {
                        let result = runtime.block_on(create_table::preview(&worker_session, &session, request));
                        let _ = reply.send(result);
                        continue;
                    }
                    HostJob::ReviewIndex { session, target, revision, change, reply } => {
                        let result = if index_attachment_revision.as_ref()
                            == Some(&(target.connection.clone(), target.session, revision))
                        {
                            runtime.block_on(index_change::review(
                                &worker_session, &session, target, revision, change,
                            ))
                        } else {
                            Err("The connection profile changed. Reopen the table and review the action.".into())
                        };
                        let _ = reply.send(result);
                        continue;
                    }
                    HostJob::ChangeStructure { session, target, revision, change, reply } => {
                        structure_read::apply_delivery(
                            &runtime, &worker_runtime, &worker_session, &worker_settings, &worker_schemas,
                            &index_attachment_revision, &mut latest_table_page, session, target, revision, change, reply,
                        );
                        continue;
                    }
                    HostJob::ReadStructure { generation, session, table } => {
                        let result = if session.allows(&worker_session) {
                            runtime.block_on(read_structure(
                                &worker_session,
                                &worker_schemas,
                                &table,
                                generation,
                            ))
                        } else {
                            Err("The SQL connection changed before this read started. Reopen the table and try again.".into())
                        };
                        let (structure, fk_actions) = match result {
                            Ok((structure, actions)) => (Ok(structure), actions),
                            Err(error) => (Err(error), None),
                        };
                        HostAnswer::Structure { generation, table, structure, fk_actions }
                    }
                    HostJob::RefreshNativeDashboardQuery(request) =>
                        dashboard_refresh_worker::query_delivery(
                            &runtime, &worker_drivers, &worker_runtime, &worker_profiles, &worker_service,
                            &worker_workflows, &worker_dashboard_store, &monitor_host, request,
                        ),
                    #[cfg(all(target_os = "linux", feature = "native-legacy-dashboard-report"))]
                    HostJob::RunNativeLegacyDashboardReport(job) => HostAnswer::NativeLegacyDashboardReportRan(
                        runtime.block_on(legacy_dashboard_report::run(job,&worker_data_dir,&worker_session,&worker_profiles))),
                    #[cfg(all(target_os = "linux", feature = "native-legacy-dashboard-report", feature = "native-workflow-widget-run"))]
                    HostJob::RunNativeIntegerTable(packet) => HostAnswer::NativeIntegerTableRan(runtime.block_on(
                        legacy_dashboard_report::stock::run(packet, &worker_data_dir, &worker_session, &worker_profiles))),
                    HostJob::RefreshNativeDashboardSql { generation, id } =>
                        dashboard_refresh_worker::bars_delivery(
                            &runtime, &worker_drivers, &worker_runtime, &worker_profiles, &worker_service,
                            &worker_workflows, &worker_dashboard_store, &monitor_host, generation, id,
                        ),
                    HostJob::WidgetBars { generation, id, session } => {
                        let bars = if session.allows(&worker_session) {
                            runtime.block_on(widget_bars(
                                &worker_runtime,
                                &worker_backend,
                                &worker_profiles,
                                &worker_session,
                                &worker_workflows,
                                &worker_dashboard_store,
                                &session,
                                id,
                            ))
                        } else {
                            Err("The SQL connection changed before the widget could run.".into())
                        };
                        HostAnswer::WidgetBars { generation, id, bars, alert_fired: false }
                    }
                    HostJob::InboundRefs { generation, table, session } => {
                        let refs = if session.allows(&worker_session) {
                            runtime.block_on(inbound_references(&worker_session, &table))
                        } else {
                            Err("The SQL connection changed before inbound references could be read.".into())
                        };
                        Deliver(AdapterDelivery::InboundRefsRead { generation, table, refs })
                    }
                    HostJob::CommitCells { generation, session, batch, review } =>
                        table_edit_batch::commit_delivery(
                            &runtime, &worker_runtime, &worker_profiles, &worker_session, &session,
                            generation, batch, review, latest_table_page.as_ref(),
                        ),
                    HostJob::PreviewCells { nonce, generation, session, batch } =>
                        table_edit_batch::preview_delivery(
                            &runtime, &worker_profiles, &worker_session, &session,
                            nonce, generation, batch, latest_table_page.as_ref(),
                        ),
                    HostJob::DeleteHistoryRow { request, id } => {
                        let result = runtime.block_on(worker_history.delete_query_history(&id)).map_err(|e| e.to_string());
                        Deliver(AdapterDelivery::HistoryRowDeleted { request, result })
                    }
                    HostJob::SaveHistorySql { export_id, body, destination } => {
                        let result = crate::jobs::save_history_sql(&destination, &body).map_err(|e| e.to_string());
                        Deliver(AdapterDelivery::HistorySqlSaved { export_id, result })
                    }
                    HostJob::SaveWorkflowCsv { export_id, table, destination } => {
                        let result = live_query_export::save_workflow_rows(
                            &table.columns, table.rows, &destination,
                        );
                        Deliver(AdapterDelivery::WorkflowCsvSaved { export_id, result })
                    }
                    HostJob::ReleaseNativeQueryResult { execution_id } => {
                        runtime.block_on(result_leases.release(&worker_runtime, &execution_id));
                        continue;
                    }
                    HostJob::CommitNativeQueryEdits(request) => {
                        let result_id = request.result_id;
                        let safe = worker_settings.lock().map_or(true, |settings| native_safe_mode(&settings));
                        let outcome = if safe {
                            datazen_ui_api::NativeQueryEditsOutcome {
                                error: Some("Safe Mode is enabled.".into()),
                                ..Default::default()
                            }
                        } else {
                            runtime.block_on(result_leases.commit(
                                &worker_runtime, &worker_profiles, &registry, &worker_session, request,
                            ))
                        };
                        Deliver(AdapterDelivery::NativeQueryEditsCommitted { result_id, outcome })
                    }
                    #[cfg(unix)]
                    HostJob::ProbeNativeTunnel { epoch, selection, host, port } => {
                        let data_dir = worker_data_dir.clone();
                        let answer_tx = answer_tx.clone();
                        runtime.spawn(async move {
                            let result = crate::live_tunnels::probe::run(&data_dir, selection, host, port).await;
                            let _ = answer_tx.send(Deliver(AdapterDelivery::NativeTunnelProbeFinished { epoch, result }));
                        });
                        continue;
                    }
                    HostJob::SaveNativeChart { owner, png, svg, destination } => {
                        let result = live_chart_export::save(&svg, png, &destination);
                        Deliver(AdapterDelivery::NativeChartSaved { owner, result })
                    }
                    HostJob::SavePublishedQueryArtifact { partial_confirmed, result_id, artifact_id, destination } => {
                        let result = runtime.block_on(worker_runtime.save_published_artifact(
                            crate::host_request_context(),
                            datazen::shared::id::ArtifactId::new(artifact_id),
                            destination,
                            partial_confirmed,
                        ))
                        .map(|receipt| (receipt.artifact_id.as_str().to_owned(), receipt.byte_length))
                        .map_err(|_| "The published result could not be exported.".to_owned());
                        Deliver(AdapterDelivery::PublishedQueryArtifactSaved { result_id, result })
                    }
                    HostJob::SaveNativeQueryExport { result_id, request, destination } => {
                        let edits = result_leases.edits(&request.source.execution_id);
                        let result = runtime.block_on(live_query_export::save(
                            &worker_runtime,
                            request,
                            edits,
                            &destination,
                        ));
                        Deliver(AdapterDelivery::NativeQueryExportSaved { result_id, result })
                    }
                    HostJob::ReadQueryHistory { generation, connection_id } => {
                        let database = worker_session.lock().ok().and_then(|session| {
                            (session.connection.as_deref() == Some(connection_id.as_str()))
                                .then(|| session.database.clone())
                                .flatten()
                        });
                        let result = runtime.block_on(crate::history::read_native_query_history(
                            &worker_history, &connection_id, database,
                        ));
                        Deliver(AdapterDelivery::QueryHistoryRead { generation, result })
                    }
                    HostJob::SearchToolbarQueryHistory { generation, request, owner } => {
                        #[cfg(target_os = "linux")]
                        let result = toolbar_archive::search(
                            &worker_session, &worker_query_history, request, owner.as_ref(),
                        );
                        #[cfg(not(target_os = "linux"))]
                        let result = {
                            let _ = (request, owner);
                            Err(datazen_ui_api::ToolbarQueryHistorySearchError::Unavailable)
                        };
                        Deliver(AdapterDelivery::ToolbarQueryHistorySearched { generation, result })
                    }
                    HostJob::ReadToolbarFavorites { generation, owner, store } => {
                        #[cfg(target_os = "linux")]
                        let result = toolbar_archive::favorites(
                            &worker_session, &worker_favorites, owner, &store,
                        );
                        #[cfg(not(target_os = "linux"))]
                        let result = {
                            let _ = (owner, store);
                            Err(datazen_ui_api::ToolbarFavoritesError::Unavailable)
                        };
                        Deliver(AdapterDelivery::ToolbarFavoritesRead { generation, result })
                    }
                    HostJob::ToolbarHistoryClear { owner, action } => {
                        let epoch = owner.epoch;
                        #[cfg(unix)]
                        let result = toolbar_history_clear.handle(
                            &worker_query_history, &worker_session, owner, action,
                        );
                        #[cfg(not(unix))]
                        let result = {
                            let _ = (owner, action);
                            Err(datazen_ui_api::toolbar_query_history_clear::ToolbarHistoryClearError::Unavailable)
                        };
                        Deliver(AdapterDelivery::ToolbarHistoryClear { epoch, result })
                    }
                    HostJob::ReadGlobalQueryHistory { epoch, request } => {
                        let result = runtime.block_on(crate::history::read_global_query_history(
                            &worker_history, request,
                        ));
                        Deliver(AdapterDelivery::GlobalQueryHistoryRead { epoch, result })
                    }
                    HostJob::ReadFileSchemaCatalog { epoch, side, choice, expected_file } => {
                        let result = runtime.block_on(live_transfer::schema_catalog(
                            &worker_service, &registry, choice, expected_file.as_deref(),
                        ));
                        Deliver(AdapterDelivery::FileSchemaCatalogRead { epoch, side, result })
                    }
                    HostJob::ReadNamedFileTransferTable { epoch, side, choice, expected_identity } => {
                        let result = runtime.block_on(live_transfer::named_file_catalog(
                            &worker_service, &registry, choice, &expected_identity,
                        ));
                        Deliver(AdapterDelivery::NativeTransferRead { epoch, side, result })
                    }
                    HostJob::ReadNativeTransfer { epoch, side, choice, allow_sql } => {
                        let result = runtime.block_on(live_transfer::catalog(&worker_service, &registry, choice, allow_sql, side, live_sql_transfer::TargetScope::Database));
                        Deliver(AdapterDelivery::NativeTransferRead { epoch, side, result })
                    }
                    HostJob::ReviewNativeCsv { epoch, choice } => {
                        let result = csv_opened_identity(&worker_session, &choice).and_then(|identity| {
                            runtime.block_on(live_csv_import::review(&worker_service, choice, identity.as_deref()))
                        });
                        Deliver(AdapterDelivery::NativeCsvReviewed { epoch, result })
                    }
                    HostJob::AppendNativeCsv { epoch, review, write } => {
                        let result = csv_opened_identity(&worker_session, &review.choice).and_then(|identity| {
                            runtime.block_on(live_csv_import::append(&worker_service, review, write, identity.as_deref()))
                        });
                        Deliver(AdapterDelivery::NativeCsvAppended { epoch, result })
                    }
                    HostJob::PreviewNativeSync { epoch, request } => {
                        let result = runtime.block_on(live_sync::preview(&worker_service, &registry, request));
                        Deliver(AdapterDelivery::NativeSyncPreviewed { epoch, result })
                    }
                    HostJob::CompareNativeSchema { epoch, request } => {
                        let result = runtime.block_on(live_transfer::compare_schema(&worker_service, &registry, request));
                        Deliver(AdapterDelivery::NativeSchemaCompared { epoch, result })
                    }
                    HostJob::ReviewNativeTransfer { epoch, request } => {
                        let result = runtime.block_on(live_transfer::review(&worker_service, &registry, request));
                        Deliver(AdapterDelivery::NativeTransferReviewed { epoch, result })
                    }
                    HostJob::ReadNativeMigrationHistory { epoch, operation } => {
                        let result = runtime.block_on(crate::history::migration_run_support::read_native_migration_history(&worker_history, operation));
                        Deliver(AdapterDelivery::NativeMigrationHistoryRead { epoch, operation, result })
                    }
                    HostJob::NativeMigrationProfiles { epoch, kind, request } => {
                        let result = runtime.block_on(live_migration_profiles::run(
                            &worker_data_dir, &worker_service, None, kind, request,
                        ));
                        Deliver(AdapterDelivery::NativeMigrationProfiles { epoch, kind, result })
                    }
                    HostJob::RecoverNativeSyncHistory { epoch, run } => {
                        let result = runtime.block_on(live_sync_recovery::prepare(
                            &worker_history, &worker_service, &registry, &worker_data_dir, run, None,
                        ));
                        Deliver(AdapterDelivery::NativeSyncHistoryRecovered { epoch, result })
                    }
                    HostJob::RunNativeTransfer { epoch, request } => {
                        let result = runtime.block_on(live_transfer::run(&worker_service, &registry, &worker_history, request));
                        Deliver(AdapterDelivery::NativeTransferFinished { epoch, result })
                    }
                    HostJob::ExplainQuery { generation, sql, stop, target, session } =>
                        query_execution::explain_delivery(
                            &runtime, &worker_runtime, &worker_profiles, &worker_session, &answer_tx,
                            generation, sql, stop, target, session,
                        ),
                    HostJob::RunQuery { generation, session, sql, history_sql, stop, script, scope, configured_limit } => {
                        let target = scope.as_ref().map(|query| &query.target);
                        use std::sync::atomic::Ordering;
                        let auto_commit = worker_settings.lock().ok()
                            .and_then(|settings| settings.get("autoCommit").and_then(serde_json::Value::as_bool))
                            .unwrap_or(true);
                        let error = if stop.load(Ordering::Acquire) {
                            Some("The query was cancelled before execution.")
                        } else if !session.allows(&worker_session) || scope.as_ref().is_some_and(|query| {
                            !worker_session.lock().is_ok_and(|live| query.allows(&live))
                        }) {
                            Some("The selected query session is no longer current.")
                        } else {
                            None
                        };
                        if let Some(error) = error {
                            // A job refused before submission has no live execution
                            // to settle. A pending close can finish for this exact
                            // generation without a synthetic execution receipt.
                            if answer_tx.send(Deliver(AdapterDelivery::QueryTerminal { generation })).is_err() {
                                break;
                            }
                            let answer = if script {
                                HostAnswer::QueryScriptPages { generation, pages: Err(error.into()) }
                            } else {
                                HostAnswer::QueryPage {
                                    generation, page: Err(error.into()), execution_stats: None, artifact: None, published: None, native_block_reason: None,
                                }
                            };
                            if answer_tx.send(answer).is_err() { break; }
                            // An unsubmitted query has no execution history or artifact.
                            continue;
                        }
                        query_execution::run_delivery(
                            &runtime, &worker_runtime, &worker_profiles, &worker_session, &worker_backend,
                            &worker_transactions, &worker_history, &worker_query_dashboard,
                            &answer_tx, &mut result_leases, current, generation, &session, sql, history_sql,
                            stop, script, &scope, target, configured_limit, auto_commit,
                        )
                    }
                };
                let attached_generation = worker_session.lock().ok()
                    .filter(|live| live.is_open()).map(|live| live.generation);
                runtime.block_on(worker_transactions.prune(&worker_runtime, attached_generation));
                if answer_tx.send(answer).is_err() {
                    break;
                }
            }
            runtime.block_on(retained.shutdown(&worker_session));
            runtime.block_on(worker_transactions.prune(&worker_runtime, None));
            runtime.block_on(worker_native_mcp_clients.disconnect_all());
            if let Some(engine) = monitor_engine { engine.stop(); }
        })
        .expect("the live job worker starts")
}
