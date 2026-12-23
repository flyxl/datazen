//! Worker-only retained SQLite read. This layer returns a staged typed result
//! after closing the transaction; the separate port gates cache and export
//! publication on the mounted UI's exact acknowledgement.

use super::{
    sqlite_close_owner, ApiError, ApiErrorCode, Cell, ConnectionHandle, ConnectionId, Counter,
    DatabaseDriver, ExecutionTarget, LiveSession, NativeTableDefaultOrder, RequestContext,
    RowChangeTableContext, TableReadRequest, TargetBinding,
};
use crate::store::saved_delete::SavedDeleteTicket;
use crate::FileConnectionRepository;
use datazen::connection::domain::NamespaceTarget;
use datazen::table_browsing::api::{
    can_candidate_sqlite_retained_main, read_native_sqlite_retained_main_page,
    RetainedSqliteMainPage, RetainedSqliteMainQueryResult, RetainedSqliteMainRunner,
};
use datazen_driver_api::{
    sqlite_retained_main::SqliteRetainedMainPlan, CountStrategy, QueryResult, TableSchema,
};
use datazen_driver_sqlite::{
    SqliteRetainedMainPage as DriverPage, SqliteRetainedMainRead, SqliteRetainedTemporalCell,
    SqliteRetainedTemporalDeclaration as Declaration,
};
use datazen_ui_api::native_sql_close::Owner as Attachment;
use std::collections::HashSet;
use std::sync::{Arc, Mutex};

/// No raw SQL, identifiers, paths, row values, or underlying backend
/// diagnostic may escape the retained worker on failure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Refusal {
    Stale,
    Unsupported,
    ReadFailed,
    InvalidResult,
    RollbackUnconfirmed,
}

type OpenedProfile = (Attachment, Arc<SavedDeleteTicket>);

/// Internal receipt for the already accepted ordinary raw first page, not
/// constructed from UI-supplied names or the Grid Export receipt. Its schema
/// is the unmodified authoritative schema already observed by the stock read.
/// It cannot certify ordinary vs virtual/shadow: the separate explicit action
/// may learn that only inside the typed retained driver preflight.
#[derive(Clone)]
pub(super) struct AcceptedRawPage {
    pub(super) attachment: Attachment,
    pub(super) profile: Arc<SavedDeleteTicket>,
    pub(super) tab: Option<u32>,
    pub(super) generation: u32,
    pub(super) schema: TableSchema,
    pub(super) page_size: u32,
    pub(super) default_order: NativeTableDefaultOrder,
    pub(super) count_strategy: Option<CountStrategy>,
}

/// Candidate made by the future Worker only after checking AppState's exact
/// explicit-action owner and the active committed preference lease. No mutable
/// settings, filesystem path, filter, sort, or custom SQL is accepted here.
pub(super) struct ReadScope {
    pub(super) prior: AcceptedRawPage,
    pub(super) next_generation: u32,
    pub(super) current_default_order: NativeTableDefaultOrder,
    pub(super) current_count_strategy: Option<CountStrategy>,
}

/// Positive per-cell provenance, indexed in the raw page (before column hide
/// or reorder). The exact bytes come from that slot of the same typed result.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct CellEvidence {
    pub(super) row: usize,
    pub(super) ordinal: usize,
    pub(super) raw_name: String,
    pub(super) declaration: Declaration,
    pub(super) raw_text: String,
}

/// Single-owner staged capacity. No clone/serialization, worker-side
/// cache/export operations, or transaction may escape with this result.
pub(super) struct StagedRead {
    pub(super) scope: ReadScope,
    pub(super) result: RetainedSqliteMainPage,
    pub(super) evidence: Vec<CellEvidence>,
}

struct Source {
    driver: Arc<dyn DatabaseDriver>,
    handle: ConnectionHandle,
    physical_identity: String,
}

fn source(
    live: &Mutex<LiveSession>,
    repo: &FileConnectionRepository,
    opened: Option<&OpenedProfile>,
    prior: &AcceptedRawPage,
) -> Result<Source, Refusal> {
    let (attachment, ticket) = opened.ok_or(Refusal::Stale)?;
    if attachment != &prior.attachment || !Arc::ptr_eq(ticket, &prior.profile) {
        return Err(Refusal::Stale);
    }
    // Check the actual attach ticket, never reopen or derive authority from
    // a database pathname. This is synchronous Worker I/O, not UI-frame I/O.
    if !repo
        .saved_delete_ticket_current(&crate::host_connection_scope(), ticket)
        .unwrap_or(false)
    {
        return Err(Refusal::Stale);
    }
    let live = live.lock().map_err(|_| Refusal::Stale)?;
    if !live.is_open()
        || !live.read_only
        || live.database.as_deref() != Some("main")
        || sqlite_close_owner(&live).as_ref() != Some(attachment)
    {
        return Err(Refusal::Stale);
    }
    let table = &prior.schema.table_name;
    let target = live
        .table_targets
        .resolve(table)
        .map_err(|_| Refusal::Stale)?;
    if target.database != "main"
        || target.schema.is_some()
        || live
            .table_targets
            .ordinary_structure_schema(table, &target)
            .as_deref()
            != Some("main")
    {
        return Err(Refusal::Unsupported);
    }
    Ok(Source {
        driver: live.driver.clone().ok_or(Refusal::Stale)?,
        handle: live.handle.clone().ok_or(Refusal::Stale)?,
        physical_identity: live.sqlite_backup_identity.clone().ok_or(Refusal::Stale)?,
    })
}

impl ReadScope {
    fn request(&self) -> Result<TableReadRequest, Refusal> {
        let prior = &self.prior;
        if self.next_generation <= prior.generation
            || prior.default_order != NativeTableDefaultOrder::Driver
            || self.current_default_order != prior.default_order
            || self.current_count_strategy != prior.count_strategy
        {
            return Err(Refusal::Stale);
        }
        let [primary_key] = prior.schema.primary_keys.as_slice() else {
            return Err(Refusal::Unsupported);
        };
        if !prior
            .schema
            .columns
            .iter()
            .filter(|col| col.is_primary_key)
            .map(|col| col.name.as_str())
            .eq([primary_key.as_str()])
        {
            return Err(Refusal::Unsupported);
        }
        Ok(TableReadRequest {
            manual_handle: None,
            context: RowChangeTableContext {
                connection_id: prior.attachment.connection_id.clone(),
                db_session_id: "datazen-native".into(),
                driver_type: "sqlite".into(),
                database: Some("main".into()),
                schema: None,
                table: prior.schema.table_name.clone(),
            },
            page: 0,
            page_size: prior.page_size,
            filters: None,
            sorts: None,
            skip_count: None,
            filter_logic: None,
            raw_where: None,
            count_strategy: prior.count_strategy,
            default_order_columns: None,
            after_key: None,
            require_keyset: None,
            cursor_depth: None,
        })
    }
}

fn api_refused() -> ApiError {
    ApiError::new(
        ApiErrorCode::ServiceUnavailable,
        "The retained table read was refused.".to_owned(),
    )
}

struct Runner {
    binding: ExecutionTarget,
    revision: Counter,
    schema: TableSchema,
    state: tokio::sync::Mutex<RunnerState>,
}

struct RunnerState {
    lease: SqliteRetainedMainRead,
    evidence: Option<Vec<CellEvidence>>,
}

impl Runner {
    fn owns(&self, binding: &TargetBinding) -> bool {
        self.binding == binding.target
            && self.revision == binding.revision
            && binding.manual_handle.is_none()
    }
}

#[async_trait::async_trait]
impl RetainedSqliteMainRunner for Runner {
    async fn schema(
        &self,
        _: &RequestContext,
        binding: &TargetBinding,
    ) -> Result<TableSchema, ApiError> {
        if !self.owns(binding) {
            return Err(api_refused());
        }
        Ok(self.schema.clone())
    }

    async fn read(
        &self,
        _: &RequestContext,
        binding: &TargetBinding,
        plan: SqliteRetainedMainPlan,
    ) -> Result<RetainedSqliteMainQueryResult, ApiError> {
        if !self.owns(binding) {
            return Err(api_refused());
        }
        // This is exclusively the owning FIFO worker; no app-frame lock or
        // UI acknowledgment may be acquired while the runner holds a lease.
        let mut state = self.state.lock().await;
        if state.evidence.is_some() {
            return Err(api_refused());
        }
        let DriverPage {
            page,
            exact_total,
            verified_sql_nulls,
            temporal,
        } = state
            .lease
            .read_first_page(&plan)
            .await
            .map_err(|_| api_refused())?;
        state.evidence = Some(
            check_evidence(&self.schema, &page, &verified_sql_nulls, &temporal)
                .map_err(|_| api_refused())?,
        );
        Ok(RetainedSqliteMainQueryResult { page, exact_total })
    }
}

/// Run only over the exact live driver Arc and handle already owned by the
/// FIFO. Once begin is attempted, refusal is terminal (no stock path/retry).
/// Return staged data only after explicit rollback has succeeded.
pub(super) async fn run(
    live: &Mutex<LiveSession>,
    repo: &FileConnectionRepository,
    opened: Option<&OpenedProfile>,
    scope: ReadScope,
) -> Result<StagedRead, Refusal> {
    let request = scope.request()?;
    let initial = source(live, repo, opened, &scope.prior)?;
    let default_order = scope.prior.default_order;
    if !can_candidate_sqlite_retained_main(initial.driver.as_ref(), &request, default_order) {
        return Err(Refusal::Unsupported);
    }

    let table = &scope.prior.schema.table_name;
    let lease = SqliteRetainedMainRead::begin(&initial.driver, &initial.handle, table)
        .await
        .map_err(|_| Refusal::ReadFailed)?;
    if lease.schema() != &scope.prior.schema {
        // Same-name schema changes are not authorization to switch shape.
        lease
            .rollback()
            .await
            .map_err(|_| Refusal::RollbackUnconfirmed)?;
        return Err(Refusal::Stale);
    }
    let schema = lease.schema().clone();
    let revision = Counter::new(1);
    let binding = ExecutionTarget::new(
        ConnectionId::new(scope.prior.attachment.connection_id.as_str()),
        NamespaceTarget::database("main"),
    )
    .with_object(datazen::execution::domain::ObjectTarget::new(
        "table", table,
    ));
    let runner = Runner {
        binding,
        revision,
        schema,
        state: tokio::sync::Mutex::new(RunnerState {
            lease,
            evidence: None,
        }),
    };
    let result = read_native_sqlite_retained_main_page(
        initial.driver.as_ref(),
        request,
        revision,
        crate::host_request_context().clone(),
        &runner,
        default_order,
    )
    .await;
    let RunnerState { lease, evidence } = runner.state.into_inner();
    lease
        .rollback()
        .await
        .map_err(|_| Refusal::RollbackUnconfirmed)?;
    let result = result.map_err(|_| Refusal::ReadFailed)?;
    let evidence = evidence.ok_or(Refusal::InvalidResult)?;

    let current = source(live, repo, opened, &scope.prior)?;
    if !Arc::ptr_eq(&initial.driver, &current.driver)
        || initial.handle.id != current.handle.id
        || initial.handle.pool_id != current.handle.pool_id
        || initial.physical_identity != current.physical_identity
        || result.schema != scope.prior.schema
    {
        return Err(Refusal::Stale);
    }
    Ok(StagedRead {
        scope,
        result,
        evidence,
    })
}

/// Bound duplicated proof data; dropping excess evidence never touches any
/// raw row. RFC3339's supported input is shorter than the per-cell byte cap.
const MAX_EVIDENCE_CELLS: usize = 512;
const MAX_TEXT_BYTES: usize = 64;
const MAX_NAME_BYTES: usize = 1024;

fn check_evidence(
    schema: &TableSchema,
    page: &QueryResult,
    nulls: &[Vec<bool>],
    temporal: &[SqliteRetainedTemporalCell],
) -> Result<Vec<CellEvidence>, Refusal> {
    let width = schema.columns.len();
    if width == 0
        || page.columns.len() != width
        || !page
            .columns
            .iter()
            .zip(&schema.columns)
            .all(|(a, b)| a.name == b.name)
        || nulls.len() != page.rows.len()
        || !page.rows.iter().zip(nulls).all(|(row, bits)| {
            row.len() == width
                && bits.len() == width
                && row
                    .iter()
                    .zip(bits)
                    .all(|(cell, bit)| matches!(cell, Some(Cell::Null)) == *bit)
        })
    {
        return Err(Refusal::InvalidResult);
    }
    let mut seen = HashSet::new();
    let mut evidence = Vec::new();
    for marker in temporal {
        let column = schema
            .columns
            .get(marker.column)
            .ok_or(Refusal::InvalidResult)?;
        let cell = page
            .rows
            .get(marker.row)
            .and_then(|row| row.get(marker.column))
            .ok_or(Refusal::InvalidResult)?;
        let declared = match marker.declaration {
            Declaration::DateTime => "DATETIME",
            Declaration::Timestamp => "TIMESTAMP",
        };
        if !column.data_type.trim().eq_ignore_ascii_case(declared)
            || !seen.insert((marker.row, marker.column))
            || nulls[marker.row][marker.column]
        {
            return Err(Refusal::InvalidResult);
        }
        // SQLite TEXT must also have survived the unchanged legacy decoder
        // as an exact String. Missing/unsupported typed slots stay raw.
        if let Some(Cell::String(raw_text)) = cell {
            if evidence.len() < MAX_EVIDENCE_CELLS
                && raw_text.len() <= MAX_TEXT_BYTES
                && column.name.len() <= MAX_NAME_BYTES
            {
                evidence.push(CellEvidence {
                    row: marker.row,
                    ordinal: marker.column,
                    raw_name: column.name.clone(),
                    declaration: marker.declaration,
                    raw_text: raw_text.clone(),
                });
            }
        }
    }
    Ok(evidence)
}

#[cfg(test)]
#[path = "retained_table_time_display_tests.rs"]
mod tests;

#[path = "retained_table_time_display_port.rs"]
pub(super) mod port;
