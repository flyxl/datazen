//! Live table-edit staging proof, review, and commit delivery.
use super::{
    live_table_transaction, table_edit_projection, table_page_receipt, HostAnswer, LiveSession,
    QueuedSqlAdmission, RuntimeChunks,
};
use datazen::execution::application::orchestration::RuntimeConnectionUseCases;
use datazen::schema::CachedColumns;
use datazen::table_editing::change_set::{CommitPendingChangesRequest, RowChangeTableContext};
use datazen::table_editing::{commit_changes, preview_changes, ConnectionFacts, TableColumnSource};
use datazen_driver_api::DatabaseDriver;
use datazen_ui_api::{AdapterDelivery, CellEditBatch, CellEditReview};
use std::sync::{Arc, Mutex};
use tokio::runtime::Runtime;

pub(super) fn commit_delivery(
    runtime: &Runtime,
    worker_runtime: &Arc<RuntimeConnectionUseCases>,
    worker_profiles: &Arc<crate::backend::HostProfiles>,
    worker_session: &Arc<Mutex<LiveSession>>,
    session: &QueuedSqlAdmission,
    generation: u32,
    batch: CellEditBatch,
    review: Option<CellEditReview>,
    latest: Option<&table_page_receipt::Receipt>,
) -> HostAnswer {
    let count = if session.allows(worker_session) {
        runtime.block_on(commit_edits(
            worker_runtime,
            worker_profiles,
            worker_session,
            session,
            generation,
            batch,
            review,
            latest,
        ))
    } else {
        Err("The SQL connection changed before the changes could be saved.".into())
    };
    HostAnswer::Deliver(AdapterDelivery::CommitCount { generation, count })
}

pub(super) fn preview_delivery(
    runtime: &Runtime,
    worker_profiles: &Arc<crate::backend::HostProfiles>,
    worker_session: &Arc<Mutex<LiveSession>>,
    session: &QueuedSqlAdmission,
    nonce: u32,
    generation: u32,
    batch: CellEditBatch,
    latest: Option<&table_page_receipt::Receipt>,
) -> HostAnswer {
    let result = if session.allows(worker_session) {
        runtime.block_on(preview_edit_batch(
            worker_profiles,
            worker_session,
            session,
            generation,
            batch,
            latest,
        ))
    } else {
        Err("The SQL connection changed before the changes could be previewed.".into())
    };
    HostAnswer::Deliver(AdapterDelivery::CellPreviewRead { nonce, result })
}

/// The host's column source for the commit use case: the live session's
/// driver answers `get_columns` — the same catalog the read path used, so
/// the plan is built against the schema the page was read through.
struct SessionColumns {
    session: Arc<Mutex<LiveSession>>,
}

#[async_trait::async_trait]
impl TableColumnSource for SessionColumns {
    async fn table_columns(
        &self,
        table: &RowChangeTableContext,
    ) -> Result<CachedColumns, datazen::table_editing::TableEditingError> {
        let (driver, handle) = {
            let session = self.session.lock().expect("the live session lock");
            if !session.is_open() {
                return Err(datazen::table_editing::TableEditingError::Validation(
                    "the live session is not open".into(),
                ));
            }
            (
                session.driver.clone().expect("checked"),
                session.handle.clone().expect("checked"),
            )
        };
        let database = table.database.clone().ok_or_else(|| {
            datazen::table_editing::TableEditingError::Validation("table database required".into())
        })?;
        let (columns, primary_keys) = driver
            .get_columns(&handle, &table.table, &database, table.schema.as_deref())
            .await
            .map_err(|error| {
                datazen::table_editing::TableEditingError::Validation(error.to_string())
            })?;
        Ok(CachedColumns {
            table_name: table.table.clone(),
            columns,
            primary_keys,
            cached_at: std::time::Instant::now(),
        })
    }
}

/// Apply one commit batch through the existing edit use cases (N6):
/// `preview_changes` builds the plan against the live schema — the identity
/// checks and the fingerprint are the use case's, not a host re-implementation
/// — and `commit_changes` executes it over the runtime in owned-session mode.
/// A failure keeps the grid's dirty marks (the UI's side of the contract); the
/// count that comes back is the rows that landed.
type NativeEditPlan = datazen::table_editing::change_set::RowChangePlan;

async fn build_edit_plan(
    profiles: &Arc<crate::backend::HostProfiles>,
    session: &Arc<Mutex<LiveSession>>,
    admission: &QueuedSqlAdmission,
    generation: u32,
    batch: datazen_ui_api::CellEditBatch,
    latest: Option<&table_page_receipt::Receipt>,
) -> Result<
    (
        Arc<dyn DatabaseDriver>,
        ConnectionFacts,
        SessionColumns,
        NativeEditPlan,
    ),
    String,
> {
    let table = batch.table.as_str();
    let (driver, connection, target, read_only, proved_changes) = {
        let session = session.lock().expect("the live session lock");
        if !session.is_open() {
            return Err("the live session is not open".into());
        }
        let target = session.table_targets.resolve(table)?;
        let proved_changes = if batch.requires_typed_page {
            Some(
                latest
                    .ok_or(table_page_receipt::STALE)?
                    .exact_text_changes(&session, &target, admission, generation, &batch)?,
            )
        } else {
            None
        };
        (
            session.driver.clone().expect("checked"),
            session.connection.clone().unwrap_or_default(),
            target,
            session.read_only,
            proved_changes,
        )
    };
    let driver_type = driver.driver_type();
    let context = RowChangeTableContext {
        connection_id: connection.clone(),
        db_session_id: "datazen-native".into(),
        driver_type,
        database: Some(target.database),
        schema: target.schema,
        table: table.to_owned(),
    };
    let facts = ConnectionFacts {
        database_type: driver.driver_type(),
        read_only,
        database: context.database.clone(),
        schema: context.schema.clone(),
        config_revision: profiles.revision_of(&connection),
    };
    let columns = SessionColumns {
        session: Arc::clone(session),
    };
    let changes = match proved_changes {
        Some(changes) => changes,
        None => table_edit_projection::pending_changes(batch.rows)?,
    };
    let plan = preview_changes(
        driver.as_ref(),
        context,
        &changes,
        &columns,
        facts.config_revision,
    )
    .await
    .map_err(|error| error.to_string())?;
    Ok((driver, facts, columns, plan))
}

// New strict reviews bind the read generation as well as the existing
// physical connection fingerprint. A re-read cannot inherit an earlier approval.
fn cell_edit_review_prefix(
    owner: &QueuedSqlAdmission,
    generation: u32,
    requires_typed_page: bool,
) -> Result<String, String> {
    let prefix = owner.edit_review_prefix()?;
    Ok(if requires_typed_page {
        format!("{prefix}page-{generation}:")
    } else {
        prefix
    })
}

async fn preview_edit_batch(
    profiles: &Arc<crate::backend::HostProfiles>,
    session: &Arc<Mutex<LiveSession>>,
    owner: &QueuedSqlAdmission,
    generation: u32,
    batch: datazen_ui_api::CellEditBatch,
    latest: Option<&table_page_receipt::Receipt>,
) -> Result<datazen_ui_api::CellEditPreview, String> {
    let prefix = cell_edit_review_prefix(owner, generation, batch.requires_typed_page)?;
    let (_, facts, _, plan) =
        build_edit_plan(profiles, session, owner, generation, batch, latest).await?;
    Ok(datazen_ui_api::CellEditPreview {
        review: datazen_ui_api::CellEditReview {
            fingerprint: format!("{prefix}{}", plan.fingerprint),
            config_revision: facts.config_revision,
        },
        plan_fingerprint: plan.fingerprint,
        updates: plan
            .updates
            .into_iter()
            .map(|entry| (entry.sql_template, entry.parameter_summary))
            .collect(),
        deletes: plan
            .deletes
            .into_iter()
            .map(|entry| (entry.sql_template, entry.parameter_summary))
            .collect(),
        warnings: plan
            .warnings
            .into_iter()
            .map(|entry| (entry.code, entry.message))
            .collect(),
    })
}

async fn commit_edits(
    runtime: &Arc<RuntimeConnectionUseCases>,
    profiles: &Arc<crate::backend::HostProfiles>,
    session: &Arc<Mutex<LiveSession>>,
    owner: &QueuedSqlAdmission,
    generation: u32,
    batch: datazen_ui_api::CellEditBatch,
    review: Option<datazen_ui_api::CellEditReview>,
    latest: Option<&table_page_receipt::Receipt>,
) -> Result<u32, String> {
    if review.is_none() && batch.rows.iter().any(|row| row.delete_originals.is_some()) {
        return Err("Review the staged deletion before committing.".into());
    }
    // A planner can inspect the driver/catalog, so reject another review
    // owner before resolving either. A new plan is not an old approval.
    let checked = match review.as_ref() {
        Some(review) => {
            let prefix = cell_edit_review_prefix(owner, generation, batch.requires_typed_page)?;
            let plan_fingerprint = review
                .fingerprint
                .strip_prefix(prefix.as_str())
                .ok_or("The reviewed connection changed. Preview the changes again.")?;
            Some((plan_fingerprint, review.config_revision))
        }
        None => None,
    };
    let requires_typed_page = batch.requires_typed_page;
    let (driver, facts, columns, plan) =
        build_edit_plan(profiles, session, owner, generation, batch, latest).await?;
    if checked.is_some_and(|(fingerprint, revision)| {
        fingerprint != plan.fingerprint.as_str() || revision != facts.config_revision
    }) {
        return Err("The reviewed changes or connection changed. Preview again.".into());
    }
    let manual_handle =
        live_table_transaction::manual_for_commit(runtime, session, &plan.table.table).await?;
    if requires_typed_page && manual_handle.is_some() {
        return Err(
            "Copied edits require the original typed page, not a different manual transaction. Reload after the transaction.".into()
        );
    }
    let request = CommitPendingChangesRequest {
        db_session_id: "datazen-native".into(),
        fingerprint: plan.fingerprint.clone(),
        plan,
    };
    let artifacts = Arc::new(RuntimeChunks {
        runtime: Arc::clone(runtime),
    });
    let use_cases =
        Arc::clone(runtime) as Arc<dyn datazen::execution::application::ConnectionUseCases>;
    let ctx = crate::host_request_context().clone();
    let response = commit_changes(
        driver.as_ref(),
        request,
        &facts,
        &columns,
        manual_handle,
        use_cases,
        artifacts,
        ctx,
    )
    .await
    .map_err(|error| error.to_string())?;
    Ok(response.affected_rows as u32)
}
