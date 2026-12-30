//! Shared types for the AI panel, connection diagnostics, MCP and workflow results.
//! Chat memory scope is a request filter. The persisted memory record uses
//! the distinct scope vocabulary in `AiMemoryScopeKind`.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

#[allow(unused_imports)]
pub use crate::ai_types::{AiChatMessage, AiChatSession};

wire_enum! {
    /// Chat memory mode, also used by SQL generation.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "lowercase")]
    pub enum AiMemoryMode {
        Off => "off",
        Ask => "ask",
        Auto => "auto",
    }
}

wire_enum! {
    /// Chat requests default to user scope.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "lowercase")]
    pub enum AiMemoryScope {
        Organization => "organization",
        #[default]
        User => "user",
        Connection => "connection",
        Database => "database",
        Schema => "schema",
        Table => "table",
        Column => "column",
    }
}

/// React `ConnectionDiagnosis` (`types/index.ts`) — what the connection
/// diagnosis helper reports.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionDiagnosis {
    pub diagnosis: String,
    pub possible_causes: Vec<String>,
    pub solutions: Vec<ConnectionSolution>,
    pub category: String,
}

/// React `ConnectionSolution` (`types/index.ts`) — one fix the diagnosis
/// suggests.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionSolution {
    pub description: String,
    /// The shell command the user may run (`command?: string`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
}

/// React `QueryAnalysis` (`types/index.ts`) — the query history analysis
/// report.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueryAnalysis {
    pub summary: String,
    pub categories: Vec<QueryCategory>,
    pub insights: Vec<String>,
    pub frequent_tables: Vec<String>,
    pub recommendations: Vec<String>,
}

/// React `QueryCategory` (`types/index.ts`) — one clustered query family.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueryCategory {
    pub name: String,
    /// How many history entries fell in this family.
    pub count: usize,
    pub examples: Vec<String>,
}

wire_enum! {
    /// React `McpServerConfig.transport = 'stdio'` — the single-literal union
    /// (an enum still pins it; a future transport literal lands as a variant).
    ///
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub enum McpServerTransport {
        Stdio => "stdio",
    }
}

/// React `McpServerConfig` (`types/index.ts`) — one configured MCP client
/// server, as `saveMcpClientServers` persists it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpServerConfig {
    pub id: String,
    pub name: String,
    pub transport: McpServerTransport,
    /// The executable `stdio` transport launches (`command?: string`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args: Option<Vec<String>>,
    /// Environment for the spawned process. `Record<string, string>` →
    /// `BTreeMap` (name-keyed, never order-observed — the `ai_types`
    /// rule; sorted iteration is inert).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub env: Option<BTreeMap<String, String>>,
    pub enabled: bool,
    /// When `false`, tools from this server are excluded from AI Chat;
    /// React's default is `true`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled_for_ai: Option<bool>,
}

/// React `McpClientStatus` (`types/index.ts`) — one connected client
/// server as the store's `mcpServers` list holds it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpClientStatus {
    pub server_id: String,
    pub server_name: String,
    /// Number of tools the connected server exposed.
    pub tools_count: usize,
}

/// React `McpToolInfo` (`types/index.ts`) — one MCP tool the chat's tool
/// picker lists.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpToolInfo {
    pub server_id: String,
    pub server_name: String,
    pub tool_name: String,
    /// Qualified name (`mcp/server/tool`) the model sees.
    pub qualified_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The JSON-schema bag (`Record<string, unknown>` → opaque
    /// [`Value`], the `ai_types` rule).
    #[serde(default)]
    pub input_schema: Value,
}

/// React `WorkflowVariable` (`@datazen/backend-client` `types/workflow.ts`,
/// re-exported by `types/index.ts`) — one declared workflow variable.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowVariable {
    pub name: String,
    /// `type: string` — `'string' | 'number' | 'connection'` plus
    /// whatever a definition adds; kept the open string React declares.
    /// (Rust needs `r#type` for the keyword; serde's camelCase rename
    /// keeps the wire key exactly `type`.)
    pub r#type: String,
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub required: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<Value>,
}

/// React `WorkflowListItem` (`@datazen/backend-client` via
/// `types/index.ts`) — one workflow of the store's `workflows` list.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowListItem {
    pub id: String,
    pub name: String,
    pub description: String,
    pub variables: Vec<WorkflowVariable>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scheduled: Option<bool>,
}

wire_enum! {
    /// React `StepStatus = 'success' | 'failed' | 'skipped' | 'timed_out'`
    /// (`@datazen/backend-client` `types/workflow.ts`).
    ///
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    pub enum StepStatus {
        Success => "success",
        Failed => "failed",
        Skipped => "skipped",
        TimedOut => "timed_out",
    }
}

/// React `StepExecutionResult` (`@datazen/backend-client` via
/// `types/index.ts`) — one step's outcome inside an execution result.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StepExecutionResult {
    pub step_id: String,
    pub step_type: String,
    pub status: StepStatus,
    /// `result?: Record<string, unknown>` — opaque [`Value`] bag.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    /// Step wall time.
    pub execution_time_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sql_executed: Option<String>,
}

/// React `WorkflowExecutionResult` (`@datazen/backend-client` via
/// `types/index.ts`) — the outcome `executeWorkflow` reports.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowExecutionResult {
    pub success: bool,
    pub final_output: String,
    pub steps: Vec<StepExecutionResult>,
    /// Whole-run wall time.
    pub total_time_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[cfg(test)]
mod tests;
