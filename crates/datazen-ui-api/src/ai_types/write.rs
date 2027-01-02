
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiWriteStatement {
    pub index: usize,
    pub verb: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub table: Option<String>,
    pub has_where: bool,
    pub destructive: bool,
    pub sql_hash: String,
}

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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diff: Option<String>,
    pub statements: Vec<AiWriteStatement>,
    pub impact: AiWriteImpact,
    pub production_protected: bool,
    pub apply_allowed: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiWriteApplyReceipt {
    pub proposal_id: String,
    pub connection_id: String,
    pub database: String,
    pub sql_hash: String,
    pub row_count: Option<u64>,
    pub result: Value,
}

wire_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "lowercase")]
    pub enum AiWriteAuditDecisionKind {
        Proposal => "proposal",
        Applied => "applied",
        Denied => "denied",
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum AiWriteAuditDecision {
    Known(AiWriteAuditDecisionKind),
    Other(String),
}

impl AiWriteAuditDecision {
    pub fn as_str(&self) -> &str {
        match self {
            Self::Known(kind) => kind.as_str(),
            Self::Other(other) => other.as_str(),
        }
    }
}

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
