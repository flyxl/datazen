//! Live SQL execution and the shared runtime artifact reader.
use super::*;

/// The commit path's artifact reader: the runtime's own `read_artifact_chunk`,
/// projected onto the port the commit use case takes.
pub(super) struct RuntimeChunks {
    pub(super) runtime: Arc<RuntimeConnectionUseCases>,
}

#[async_trait::async_trait]
impl ArtifactChunkReader for RuntimeChunks {
    async fn read_chunk(
        &self,
        ctx: &RequestContext,
        artifact: &datazen::shared::id::ArtifactId,
        index: Counter,
    ) -> Result<datazen::execution::ResultChunk, ApiError> {
        self.runtime
            .read_artifact_chunk(ctx, artifact.clone(), index)
            .await
    }
}

pub(super) async fn run_query(
    runtime: &Arc<RuntimeConnectionUseCases>,
    backend: &crate::backend::HostSessionBackend,
    profiles: &Arc<crate::backend::HostProfiles>,
    session: &Arc<Mutex<LiveSession>>,
    sql: &str,
    source: Option<&LegacyWidgetSource<'_>>,
) -> Result<TablePage, String> {
    let stop = std::sync::atomic::AtomicBool::new(false);
    let mut unused_refusal = false;
    first_query_page(
        run_query_observed(
            runtime,
            profiles,
            session,
            sql,
            false,
            None,
            None,
            None,
            source,
            &stop,
            Some(live_query_command::QueryReadOnlyObservation {
                backend,
                owned: false,
                refused: &mut unused_refusal,
            }),
            None,
            |_| {},
        )
        .await
        .map(|(pages, _)| pages),
    )
    .map(|result| result.page)
}

pub(super) fn first_query_page(
    result: Result<Vec<query_script::CollectedPage>, String>,
) -> Result<NativeQueryPage, String> {
    result?
        .into_iter()
        .next()
        .map(|result| result.page)
        .ok_or_else(|| "no query result page".into())
}

pub(super) async fn run_query_observed(
    runtime: &Arc<RuntimeConnectionUseCases>,
    profiles: &Arc<crate::backend::HostProfiles>,
    session: &Arc<Mutex<LiveSession>>,
    sql: &str,
    script: bool,
    target: Option<&datazen_ui_api::NativeQueryDatabase>,
    configured_limit: Option<u32>,
    editor_handle: Option<&datazen::execution::SessionHandle>,
    legacy_widget_source: Option<&LegacyWidgetSource<'_>>,
    stop: &std::sync::atomic::AtomicBool,
    read_only: Option<live_query_command::QueryReadOnlyObservation<'_>>,
    published: Option<&mut Option<datazen_ui_api::NativePublishedQueryResults>>,
    note_execution: impl Fn(bool),
) -> Result<
    (
        Vec<query_script::CollectedPage>,
        Option<live_query_command::PublishedQueryArtifact>,
    ),
    String,
> {
    let (connection, database, dialect, writable) = {
        let session = session.lock().expect("the live session lock");
        // Check binding inside the same snapshot that supplies the actual
        // executor target; there is no check/re-read target gap.
        let report_database = legacy_widget_source
            .map(|source| source.target_database(&session))
            .transpose()?;
        if !session.is_open() {
            return Err("the live session is not open".into());
        }
        if session.kv_epoch.is_some() {
            return Err("SQL queries are not available in the KV workbench.".into());
        }
        let dialect = session.query_editor();
        let database = if let Some(database) = report_database {
            database
        } else if let Some(target) = target {
            if !session.allows_editor_query_database(target) {
                return Err("The selected query database is no longer available.".into());
            }
            Some(target.database.clone())
        } else {
            session.database.clone()
        };
        let writable = !session.read_only
            && session.driver.as_ref().is_some_and(|driver| {
                driver
                    .command_definitions()
                    .iter()
                    .any(|command| command.id == "get_table_schema")
            });
        (
            session.connection.clone().unwrap_or_default(),
            database,
            dialect,
            writable,
        )
    };
    let script_statements = if script {
        let editor = dialect.ok_or("This connection does not support running SELECT scripts.")?;
        Some(query_script::statements(editor, sql)?)
    } else {
        None
    };
    let page_count = script_statements.as_ref().map_or(1, Vec::len);
    // Read one extra published row to prove truncation. Neither driver
    // rewrites authored SQL for this opt-in editor output budget.
    let single_read = !script && query_script::single_read(dialect, sql);
    let display_limit = configured_limit.filter(|_| single_read);
    let probe = display_limit.and_then(|rows| rows.checked_add(1));
    let mut pages = query_script::ResultPages::new(page_count, script, display_limit, single_read);
    let retain = editor_handle.is_none()
        && writable
        && !script
        && datazen::execution::application::result_mapping::result_relation_candidate(sql)
            .is_some();
    let mut artifact = live_query_command::consume_query_command(
        runtime,
        profiles,
        connection,
        database,
        "query",
        sql,
        probe,
        retain,
        editor_handle,
        stop,
        read_only,
        published,
        note_execution,
        |output| pages.push(output),
    )
    .await?;
    let pages = pages.finish();
    if !pages.as_ref().is_ok_and(|pages| {
        pages.first().is_some_and(|result| {
            result.truncated_to.is_none() && !result.page.page.rows.is_empty()
        })
    }) {
        if let Some(write) = artifact.as_mut().and_then(|artifact| artifact.write.take()) {
            live_query_command::close_result_session(runtime, write.binding.handle).await;
        }
    }
    if let Some(artifact) = &mut artifact {
        artifact.dashboard_eligible = single_read;
    }
    let mut pages = pages?;
    if let Some(authored) = script_statements {
        for (page, expected) in pages.iter_mut().zip(authored) {
            // Store a dashboard recipe only when the authored ordinal and
            // the provider's row receipts agree on the exact statement.
            page.observed_sql = page
                .observed_sql
                .take()
                .filter(|sql| sql == &expected && query_script::single_read(dialect, sql));
        }
    }
    Ok((pages, artifact))
}

impl LiveAdapter {
    pub(super) fn enqueue_query(
        &mut self,
        generation: u32,
        sql: String,
        history_sql: Option<String>,
        script: bool,
        scope: Option<ScopedQuery>,
        session: QueuedSqlAdmission,
    ) -> bool {
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let configured_limit = self
            .settings_document
            .lock()
            .ok()
            .and_then(|settings| effective_native_select_limit(&settings).effective_rows);
        let job = HostJob::RunQuery {
            generation,
            session,
            sql,
            history_sql,
            stop: Arc::clone(&stop),
            script,
            scope,
            configured_limit,
        };
        let sent = self.send_job(job);
        if sent {
            self.query_stops.insert(generation, stop);
        }
        sent
    }
}

pub(super) fn explain_delivery(
    runtime: &tokio::runtime::Runtime,
    worker_runtime: &Arc<RuntimeConnectionUseCases>,
    worker_profiles: &Arc<crate::backend::HostProfiles>,
    worker_session: &Arc<Mutex<LiveSession>>,
    answer_tx: &std::sync::mpsc::Sender<HostAnswer>,
    generation: u32,
    sql: String,
    stop: Arc<std::sync::atomic::AtomicBool>,
    target: Option<datazen_ui_api::NativeQueryDatabase>,
    session: QueuedSqlAdmission,
) -> HostAnswer {
    let result = if session.allows(worker_session) {
        runtime.block_on(live_query_command::explain_query_observed(
            worker_runtime,
            worker_profiles,
            worker_session,
            &sql,
            target.as_ref(),
            &stop,
            |terminal| {
                let answer = if terminal {
                    Deliver(AdapterDelivery::QueryTerminal { generation })
                } else {
                    Deliver(AdapterDelivery::QueryStopRejected { generation })
                };
                let _ = answer_tx.send(answer);
            },
        ))
    } else {
        Err("The SQL connection changed before the query plan started.".into())
    };
    HostAnswer::QueryExplained { generation, result }
}

pub(super) fn run_delivery(
    runtime: &tokio::runtime::Runtime,
    worker_runtime: &Arc<RuntimeConnectionUseCases>,
    worker_profiles: &Arc<crate::backend::HostProfiles>,
    worker_session: &Arc<Mutex<LiveSession>>,
    worker_backend: &Arc<crate::backend::HostSessionBackend>,
    worker_transactions: &editor_transactions::Transactions,
    worker_history: &datazen::history::HistoryService,
    worker_query_dashboard: &query_dashboard::QueryDashboard,
    answer_tx: &std::sync::mpsc::Sender<HostAnswer>,
    result_leases: &mut live_result_write::Leases,
    current: Option<String>,
    generation: u32,
    session: &QueuedSqlAdmission,
    sql: String,
    history_sql: Option<String>,
    stop: Arc<std::sync::atomic::AtomicBool>,
    script: bool,
    scope: &Option<ScopedQuery>,
    target: Option<&datazen_ui_api::NativeQueryDatabase>,
    configured_limit: Option<u32>,
    auto_commit: bool,
) -> HostAnswer {
    use std::sync::atomic::Ordering;
    let started = std::time::Instant::now();
    let mut host_read_only_refused = false;
    let mut published = None;
    let block_owner = scope
        .as_ref()
        .filter(|_| !script)
        .and_then(ScopedQuery::block_reason);
    let output = runtime.block_on(async {
        let editor = scope
            .as_ref()
            .and_then(|query| Some((query.editor_tab?, query)));
        let pin = if let Some((tab, query)) = editor {
            worker_transactions
                .for_query(
                    worker_runtime,
                    tab,
                    query.session_generation,
                    &query.target,
                    &sql,
                    auto_commit,
                )
                .await?
        } else {
            None
        };
        let output = run_query_observed(
            worker_runtime,
            worker_profiles,
            worker_session,
            &sql,
            script,
            target,
            configured_limit,
            pin.as_ref().map(|pin| &pin.handle),
            None,
            &stop,
            Some(live_query_command::QueryReadOnlyObservation {
                backend: worker_backend,
                owned: block_owner.is_some(),
                refused: &mut host_read_only_refused,
            }),
            Some(&mut published),
            |terminal| {
                let answer = if terminal {
                    Deliver(AdapterDelivery::QueryTerminal { generation })
                } else {
                    Deliver(AdapterDelivery::QueryStopRejected { generation })
                };
                let _ = answer_tx.send(answer);
            },
        )
        .await;
        if let Some(((tab, _), pin)) = editor.zip(pin.as_ref()) {
            worker_transactions
                .after_query(worker_runtime, tab, pin, &sql, output.is_ok())
                .await;
        }
        output
    });
    // N9: the executed statement lands in the history
    // — success and failure alike, with its own
    // timing. A failed history write never costs the
    // query its answer (the use case logs it).
    let (connection, database) = {
        let session = worker_session.lock().expect("the live session lock");
        if let Some(target) = target {
            (target.connection_id.clone(), target.database.clone())
        } else {
            (
                session.connection.clone().unwrap_or_default(),
                session.database.clone().unwrap_or_default(),
            )
        }
    };
    let elapsed_ms = started.elapsed().as_millis().min(u64::MAX as u128) as u64;
    let (pages, mut artifact) = match output {
        Ok((pages, artifact)) => (Ok(pages), artifact),
        Err(error) => (Err(error), None),
    };
    let mut writable_keys = Vec::new();
    if let Some(write) = artifact.as_mut().and_then(|artifact| artifact.write.take()) {
        if let Some(owner) = current {
            writable_keys.clone_from(&write.keys);
            result_leases.remember(owner, write);
        } else {
            runtime.block_on(live_query_command::close_result_session(
                worker_runtime,
                write.binding.handle,
            ));
        }
    }
    let execution_stats = if script {
        None
    } else {
        pages
            .as_ref()
            .ok()
            .and_then(|pages| pages.first())
            .map(|result| QueryExecutionStats {
                affected_rows: result.affected_rows,
                elapsed_ms,
                truncated_to: result.truncated_to,
                native_chart_ready: artifact.is_some()
                    && result.truncated_to.is_none()
                    && result.chartable_values,
            })
    };
    runtime.block_on(
        worker_history.add_query_history(datazen::history::QueryHistoryEntry {
            id: uuid::Uuid::new_v4().to_string(),
            connection_id: connection,
            database,
            schema: None,
            sql: history_sql.unwrap_or_else(|| sql.clone()),
            executed_at: chrono::Utc::now(),
            execution_time_ms: elapsed_ms,
            rows_affected: execution_stats.and_then(|stats| stats.affected_rows),
            success: pages.is_ok(),
            error_message: pages.as_ref().err().cloned(),
        }),
    );
    if script {
        HostAnswer::QueryScriptPages {
            generation,
            pages: pages.map(|pages| {
                pages
                    .into_iter()
                    .enumerate()
                    .map(|(index, result)| {
                        let artifact = artifact
                            .as_ref()
                            .filter(|_| {
                                result.truncated_to.is_none() && result.page.page.total_rows > 0
                            })
                            .map(|artifact| NativeQueryArtifact {
                                execution_id: artifact.execution_id.clone(),
                                artifact_id: artifact.artifact_id.clone(),
                                statement_index: index as u32,
                                columns: result.page.page.columns.clone(),
                                row_count: result.page.page.total_rows,
                                writable_keys: Vec::new(),
                            });
                        if let Some((source, sql)) =
                            artifact.as_ref().zip(result.observed_sql.as_deref())
                        {
                            worker_query_dashboard.remember(source, sql);
                        }
                        NativeQueryScriptPage {
                            page: result.page,
                            artifact,
                            published: published.clone(),
                        }
                    })
                    .collect()
            }),
        }
    } else {
        let page = first_query_page(pages);
        // A display cap can leave one additional probe row
        // in an otherwise complete retained artifact.
        let fully_displayed = execution_stats.is_none_or(|stats| stats.truncated_to.is_none());
        let dashboard_eligible = artifact
            .as_ref()
            .is_some_and(|artifact| artifact.dashboard_eligible);
        let artifact = artifact
            .filter(|_| fully_displayed)
            .zip(page.as_ref().ok())
            .filter(|(_, result)| !result.page.columns.is_empty())
            .map(|(artifact, result)| NativeQueryArtifact {
                execution_id: artifact.execution_id,
                artifact_id: artifact.artifact_id,
                statement_index: 0,
                columns: result.page.columns.clone(),
                row_count: result.page.total_rows,
                writable_keys,
            });
        if let Some(source) = artifact
            .as_ref()
            .filter(|source| dashboard_eligible && source.row_count > 0)
        {
            worker_query_dashboard.remember(source, &sql);
        }
        let native_block_reason = block_owner.filter(|reason| {
            host_read_only_refused
                && page.is_err()
                && !stop.load(Ordering::Acquire)
                && session.allows(worker_session)
                && worker_session
                    .lock()
                    .is_ok_and(|live| query_block_owner_matches(&live, reason))
        });
        HostAnswer::QueryPage {
            generation,
            page,
            execution_stats,
            artifact,
            published,
            native_block_reason,
        }
    }
}
