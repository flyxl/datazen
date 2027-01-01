//! The T24 reviewable write-proposal family — React `types/ai.ts` lines
//! 203–267.
//!
//! One statement inside a write proposal, the static impact preview (no
//! statement is executed to build it), the reviewable exact-text proposal
//! itself (`proposalId` doubles as the one-time apply token), the apply
//! receipt, and the lifecycle audit row (which never contains SQL or
//! credentials). The audit `decision` is React's one *open* string union
//! (`'proposal' | 'applied' | 'denied' | string`) — mirrored as a closed
//! enum plus a catch-all variant that round-trips any other string.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// React `AiWriteStatement` — T24: one statement inside a write proposal.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiWriteStatement {
    /// Statement position inside the proposal (0-based).
    pub index: usize,
    /// Normalized verb (`INSERT`, `UPDATE`, …).
    pub verb: String,
    /// Target table when statically resolvable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub table: Option<String>,
    pub has_where: bool,
    pub destructive: bool,
    pub sql_hash: String,
}

/// React `AiWriteImpact` — T24: static impact preview; no statement is
/// executed to build it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiWriteImpact {
    pub statement_count: usize,
    pub tables: Vec<String>,
    pub has_where: bool,
    pub destructive: bool,
    pub writes_data: bool,
    pub schema_changes: bool,
    pub summary: String,
}

/// React `AiWriteProposal` — T24: a reviewable exact-text write proposal.
/// `proposal_id` doubles as the one-time apply token; the UI must send it
/// back with the exact SQL and target.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiWriteProposal {
    pub proposal_id: String,
    pub token: String,
    pub connection_id: String,
    pub database: String,
    pub sql: String,
    pub sql_hash: String,
    pub created_at: String,
    pub expires_at: String,
    /// Optional unified diff preview of the schema changes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diff: Option<String>,
    pub statements: Vec<AiWriteStatement>,
    pub impact: AiWriteImpact,
    pub production_protected: bool,
    pub apply_allowed: bool,
}

/// React `AiWriteApplyReceipt` — T24: result of one successful apply.
/// `rowCount` is required-but-nullable (`number | null`): some verbs
/// report no row count, which serializes as an explicit `null`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiWriteApplyReceipt {
    pub proposal_id: String,
    pub connection_id: String,
    pub database: String,
    pub sql_hash: String,
    pub row_count: Option<u64>,
    /// React `unknown` — whatever the driver reported, opaque here.
    pub result: Value,
}

wire_enum! {
    /// The closed half of React's audit `decision` union.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "lowercase")]
    pub enum AiWriteAuditDecisionKind {
        Proposal => "proposal",
        Applied => "applied",
        Denied => "denied",
    }
}

/// React `AiWriteAuditRecord.decision = 'proposal' | 'applied' | 'denied'
/// | string` — an *open* string union: the three lifecycle spellings are
/// known, any other string is carried verbatim (future audit producers).
/// The untagged shape keeps the wire a bare string in both directions.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum AiWriteAuditDecision {
    Known(AiWriteAuditDecisionKind),
    Other(String),
}

impl AiWriteAuditDecision {
    /// The wire spelling, whichever side of the union this is on.
    pub fn as_str(&self) -> &str {
        match self {
            Self::Known(kind) => kind.as_str(),
            Self::Other(other) => other.as_str(),
        }
    }
}

/// React `AiWriteAuditRecord` — T24: proposal lifecycle audit row; never
/// contains SQL or credentials. `proposalId`/`connectionId`/
/// `databaseName`/`rowCount` are required-but-nullable.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiWriteAuditRecord {
    pub id: String,
    pub organization_id: String,
    pub principal_id: String,
    pub proposal_id: Option<String>,
    pub connection_id: Option<String>,
    pub database_name: Option<String>,
    pub sql_hash: String,
    pub decision: AiWriteAuditDecision,
    pub row_count: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    pub created_at: String,
}

#[cfg(test)]
mod tests;
