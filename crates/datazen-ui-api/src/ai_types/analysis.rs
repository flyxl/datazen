//! Diagnosis and explain-plan analysis results — React `types/ai.ts`
//! lines 156–183.
//!
//! These are the shapes the AI-assisted query helpers return
//! (`commands/ai.ts` diagnosis/explain surface; the kernel has
//! field-for-field twins in `datazen::ai::domain::types` — see the module
//! docs for the cfg-gated mirror trade).

use serde::{Deserialize, Serialize};

/// React `DiagnosisResult` — what the diagnosis helper reports about a
/// failing statement.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosisResult {
    pub explanation: String,
    /// `string | null` (required-but-nullable): no suggestion serializes
    /// as an explicit `null`, and the key stays present.
    pub suggested_sql: Option<String>,
    pub changes: Vec<String>,
}

wire_enum! {
    /// React `Bottleneck.severity = 'high' | 'medium' | 'low'`.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "lowercase")]
    pub enum BottleneckSeverity {
        High => "high",
        Medium => "medium",
        Low => "low",
    }
}

/// React `Bottleneck` — one slow node of an explain plan.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Bottleneck {
    pub node: String,
    pub description: String,
    pub severity: BottleneckSeverity,
}

/// React `ExplainSuggestion` — one actionable improvement.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExplainSuggestion {
    pub description: String,
    /// `string | null` (required-but-nullable): an index suggestion has
    /// SQL, a plan-shape one may not.
    pub sql: Option<String>,
    pub impact: String,
}

/// React `ExplainAnalysis` — the explain helper's full report.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExplainAnalysis {
    pub summary: String,
    pub bottlenecks: Vec<Bottleneck>,
    pub suggestions: Vec<ExplainSuggestion>,
}

#[cfg(test)]
mod tests;
