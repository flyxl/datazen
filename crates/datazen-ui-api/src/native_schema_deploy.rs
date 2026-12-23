//! Catalog selection and reviewed plans for the detached native Schema Compare window.
use crate::native_transfer::SqliteReadComparison;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanRequest {
    pub comparison: SqliteReadComparison,
    pub allow_destructive: bool,
    pub include_indexes: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewedPlan {
    pub token: String,
    pub statements: Vec<Statement>,
    pub warnings: Vec<String>,
    pub requirements: Vec<String>,
    pub rollback_complete: bool,
    pub transactional: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Statement {
    pub sql: String,
    pub summary: String,
    pub risk: Risk,
    pub rollback_sql: Option<String>,
    pub requires_transaction: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Risk {
    Additive,
    Rewrite,
    Destructive,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeployRequest {
    pub plan: PlanRequest,
    pub token: String,
    pub use_transaction: bool,
    pub require_rollback: bool,
    pub confirmation: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeployResult {
    pub status: DeployStatus,
    pub executed_count: usize,
    pub statement_count: usize,
    pub error: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeployStatus {
    Committed,
    RolledBack,
    Failed,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SchemaEndpoint {
    /// Whether the source namespace was explicitly selected instead of using the profile default.
    pub explicit_scope: bool,
    pub connection_id: String,
    pub identity: String,
    pub sql_scope: Option<crate::native_transfer::NativeSqlScope>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SchemaEndpoints {
    pub source: SchemaEndpoint,
    pub target: SchemaEndpoint,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SchemaObject {
    pub kind: String,
    pub schema: Option<String>,
    pub name: String,
    pub signature: Option<String>,
    pub target_schema: Option<String>,
    pub target_name: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ObjectCatalog {
    pub objects: Vec<SchemaObject>,
    pub errors: Vec<(String, String)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnifiedPlanRequest {
    pub endpoints: SchemaEndpoints,
    pub table_pairs: Vec<(String, String)>,
    pub missing_target_tables: Vec<String>,
    pub target_only_tables: Vec<String>,
    pub source_objects: Vec<SchemaObject>,
    pub target_objects: Vec<SchemaObject>,
    pub allow_destructive: bool,
    pub include_indexes: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnifiedDeployRequest {
    pub plan: UnifiedPlanRequest,
    pub token: String,
    pub use_transaction: bool,
    pub require_rollback: bool,
    pub confirmation: String,
}
