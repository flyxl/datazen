//! Database-target transfer plan review and execution.
use crate::native_transfer::{NativeSqlFileMode, NativeSqlFileWriteMode, TransferEndpoint};
use crate::native_transfer_scope::SourceSelection;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableMapping {
    pub source_table: String,
    pub target_table: String,
    pub create_new: bool,
    /// None asks the kernel for its default column mapping.
    pub columns: Option<Vec<(String, String)>>,
    pub target_type_overrides: Vec<TargetTypeOverride>,
    pub ddl_override: Option<String>,
    pub source_selection: SourceSelection,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TargetTypeOverride {
    pub source_column: String,
    pub native_type: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanRequest {
    pub source: TransferEndpoint,
    pub target: TransferEndpoint,
    pub tables: Vec<TableMapping>,
    pub mode: NativeSqlFileMode,
    pub write_mode: NativeSqlFileWriteMode,
    pub batch_size: u32,
    pub stop_on_error: bool,
    pub use_target_default_collation: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    Review(PlanRequest),
    Execute {
        token: String,
        confirm_destructive: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reviewed {
    pub token: String,
    pub generated_scope: String,
    pub destructive: bool,
    pub warnings: Vec<String>,
    pub statements: Vec<Statement>,
    pub tables: Vec<WritePreview>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatementKind {
    CreateTable,
    CreateIndex,
    AddForeignKey,
    DropTable,
    TruncateTable,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Statement {
    pub source: String,
    pub target: String,
    pub kind: StatementKind,
    pub sql: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WritePreview {
    pub source: String,
    pub target: String,
    pub mapped_columns: usize,
    pub estimated_rows: Option<u64>,
    pub source_filter: Option<String>,
    pub recordset: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Committed,
    RolledBack,
    PartiallyApplied,
    NotStarted,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableResult {
    pub source: String,
    pub target: String,
    pub rows_inserted: Option<u64>,
    pub outcome: Outcome,
    /// Row count from a confirmed data transaction, independent of later DDL.
    pub confirmed_data_rows: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransferProgress {
    pub read: u64,
    pub converted: u64,
    pub attempted: u64,
    pub committed: u64,
    pub unknown: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransferJobState {
    Queued,
    Running,
    Succeeded,
    Failed,
    Cancelled,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransferJobCommitBoundary {
    pub stage_id: String,
    pub batch_id: Option<String>,
    pub committed_at: String,
    pub evidence: Vec<String>,
    pub operation_id: Option<String>,
}

/// Safe projection of the persisted JobDetails read model. The Native result
/// panel uses these facts directly instead of reconstructing a verdict from a
/// compact transfer receipt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransferJobDetails {
    pub job_id: String,
    pub state: TransferJobState,
    pub effect_outcome: String,
    pub progress: TransferProgress,
    pub commit_boundaries: Vec<TransferJobCommitBoundary>,
    pub artifact_ids: Vec<String>,
    pub cancel_requested: bool,
    pub replayed: bool,
    pub error: Option<String>,
    pub recovery_verdict: Option<String>,
    pub recovery_reason: Option<String>,
    pub recovery_resume_through: Option<u64>,
    pub plan_id: Option<String>,
    pub plan_digest: Option<String>,
    pub selection_revision: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Applied {
    pub tables: Vec<TableResult>,
    pub rows_inserted: u64,
    pub cancelled: bool,
    pub history_run_id: Option<String>,
    pub progress: TransferProgress,
    pub job: Option<TransferJobDetails>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reply {
    Reviewed(Reviewed),
    Applied(Applied),
}
