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
