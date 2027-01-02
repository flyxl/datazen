use serde::{Deserialize, Serialize};

/// One statement summary inside a proposal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WriteStatement {
    pub index: usize,
    pub verb: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub table: Option<String>,
    pub has_where: bool,
    pub destructive: bool,
    pub sql_hash: String,
}

/// Static impact preview. No statement is executed to build it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WriteImpact {
    pub statement_count: usize,
    pub tables: Vec<String>,
    pub has_where: bool,
    pub destructive: bool,
    pub writes_data: bool,
    pub schema_changes: bool,
    pub summary: String,
}

/// A reviewable write proposal returned by `propose_write`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WriteProposal {
    pub proposal_id: String,
    /// Alias of [`Self::proposal_id`], named for the one-time apply token.
    pub token: String,
    pub connection_id: String,
    pub database: String,
    /// Exact SQL bound to this proposal. The apply call must match byte-for-byte.
    pub sql: String,
    pub sql_hash: String,
    pub created_at: String,
    pub expires_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diff: Option<String>,
    pub statements: Vec<WriteStatement>,
    pub impact: WriteImpact,
    /// Production environments may be inspected but never applied.
    pub production_protected: bool,
    /// False for production or read-only connections. The proposal is still
    /// shown so the user understands why the write is blocked.
    pub apply_allowed: bool,
}
