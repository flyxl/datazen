use serde::{Deserialize, Serialize};
use serde_json::Value;

pub use datazen_domain_contracts::ai_write::{
    WriteImpact as AiWriteImpact, WriteProposal as AiWriteProposal,
    WriteStatement as AiWriteStatement,
};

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
