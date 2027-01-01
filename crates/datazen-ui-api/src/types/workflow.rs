//! The workflow re-exports the aggregate still owed — ported from React
//! `packages/frontend/src/types/index.ts` (tasklist T211).
//!
//! React's `types/index.ts` re-exports twenty-four workflow names from
//! `@datazen/backend-client` (the W8 刀3c web 收口 lifted them there from
//! frontend-local definitions, keeping the aggregate's import paths
//! stable). Five of them already have Rust homes — `WorkflowVariable`,
//! `WorkflowListItem`, `StepStatus`, `StepExecutionResult` and
//! `WorkflowExecutionResult` are `ai_store_types`' field-complete lean
//! mirrors (T126, whose docs name this port as their owner) — so the
//! aggregate re-exports those five from there and this module ports the
//! other nineteen:
//!
//! `ErrorHandlingConfig`, `MergeSource`, `TransformColumn`,
//! `WorkflowBlock`, `WorkflowBlockRetry`, `WorkflowBlockType`,
//! `WorkflowDefinition`, `WorkflowExecuteRequest`, `WorkflowIdRequest`,
//! `WorkflowOutput`, `WorkflowRunGetRequest`, `WorkflowRunListItem`,
//! `WorkflowRunRecord`, `WorkflowRunsListRequest`, `WorkflowSaveRequest`,
//! `WorkflowSchedule`, `WorkflowStep`, `WorkflowStepType`,
//! `WorkflowYamlSaveRequest` — plus, at the aggregate, the two pre-lift
//! compatibility aliases (`HistoryListItem` = `WorkflowRunListItem`,
//! `HistoryEntry` = `WorkflowRunRecord`).
//!
//! Source of truth: `packages/backend-client/src/types/workflow.ts` —
//! itself the mirror of the shared Rust vocabulary
//! (`datazen::workflow::domain`) serialized camelCase; both the desktop IPC
//! rail and the server HTTP surface answer with this same shape. The
//! kernel's step enum serializes with a `type` tag that already matches the
//! flat TS shape, so **no tagged-enum folding is needed** — the frontend
//! view this module mirrors is the flat struct, exactly what the TS
//! interface declares.
//!
//! Pure contracts — no IO, no state — so the module compiles for wasm32
//! exactly like its `chart_types` sibling.

use std::{collections::BTreeMap, sync::Arc};

use serde::{Deserialize, Serialize};

use crate::ai_store_types::{WorkflowExecutionResult, WorkflowVariable};
use crate::connection_types::Value;

wire_enum! {
    /// React `WorkflowStepType = 'query' | 'command' | 'ai' | 'condition' |
    /// 'foreach' | 'merge' | 'transform'` — the kinds of step a definition can
    /// hold.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub enum WorkflowStepType {
        Query => "query",
        Command => "command",
        Ai => "ai",
        Condition => "condition",
        Foreach => "foreach",
        Merge => "merge",
        Transform => "transform",
    }
}

wire_enum! {
    /// React `ErrorHandlingConfig.strategy`'s inline union `'abort' | 'skip' |
    /// 'fallback'` — what a step's failure does. React declares it inline with
    /// no exported name; the mirror gives it one.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub enum ErrorHandlingStrategy {
        Abort => "abort",
        Skip => "skip",
        Fallback => "fallback",
    }
}

/// React `ErrorHandlingConfig` — what a step's (or a definition's) failure
/// does; `fallback` steps run in place of the failed one.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ErrorHandlingConfig {
    pub strategy: ErrorHandlingStrategy,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback_steps: Option<Vec<WorkflowStep>>,
}

/// React `WorkflowStep` — one step, in the flat shape the TS interface
/// declares (the kernel's tagged enum serializes into exactly this).
///
/// `type` is required; every other leg is plain `?:` (absent stays
/// absent). `if` is a TS/SQL keyword — the field is `r#if` with serde
/// keeping the wire key exactly `if`. The `thenSteps` / `elseSteps` /
/// `steps` legs recurse (a step holds sub-steps), which `Vec` breaks.
/// `input` / `add` are `Record<string, unknown>` → opaque [`Value`]
/// maps (`BTreeMap`, the `ai_types` name-keyed rule).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowStep {
    pub r#type: WorkflowStepType,
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sql: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub database: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<BTreeMap<String, Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    /// Step wall-time budget (seconds).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_secs: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_error: Option<ErrorHandlingConfig>,
    /// The condition step's predicate (TS/SQL keyword `if`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub r#if: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub then_steps: Option<Vec<WorkflowStep>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub else_steps: Option<Vec<WorkflowStep>>,
    /// The foreach step's list expression.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub items: Option<String>,
    /// The foreach step's binding name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub as_var: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub steps: Option<Vec<WorkflowStep>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_iterations: Option<u32>,
    /// The merge step's sources.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sources: Option<Vec<MergeSource>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub columns: Option<Vec<String>>,
    /// The transform step's input variable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub add_columns: Option<Vec<TransformColumn>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filter: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sort_by: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u64>,
}

/// React `MergeSource` — one input of a merge step.
///
/// `columns` is `Record<string, string>` (output → input column pairs) and
/// `add` is `Record<string, unknown>` (opaque [`Value`] literals) — both
/// name-keyed `BTreeMap`s, never order-observed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MergeSource {
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub columns: Option<BTreeMap<String, String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub add: Option<BTreeMap<String, Value>>,
}

/// React `TransformColumn` — one computed column a transform step adds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TransformColumn {
    pub name: String,
    pub expr: String,
}

/// React `WorkflowOutput` — how a definition's final output is rendered.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowOutput {
    pub format: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub template: Option<String>,
}

wire_enum! {
    /// React `WorkflowBlockType = 'sessionBlock' | 'transactionBlock'` — the
    /// v2 resource-block kinds.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub enum WorkflowBlockType {
        SessionBlock => "sessionBlock",
        TransactionBlock => "transactionBlock",
    }
}

/// React `WorkflowBlockRetry` — block-level retry. The unit is always the
/// whole block — a block never resumes from the middle — so there is
/// deliberately no per-step count.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowBlockRetry {
    /// Which block (0-based index) the retry targets.
    pub block: u32,
}

/// React `WorkflowBlock` — a v2 resource block: its own steps and target,
/// level 2 of the step > block > workflow > profile chain.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowBlock {
    pub id: String,
    pub r#type: WorkflowBlockType,
    /// Block target.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection: Option<String>,
    /// Block target (multi-db connections).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub database: Option<String>,
    /// Run this block concurrently with *other* blocks, never with itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parallel: Option<bool>,
    pub steps: Vec<WorkflowStep>,
    /// `transactionBlock` only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry: Option<WorkflowBlockRetry>,
}

/// React `WorkflowSchedule.interval_secs`'s dual-key wire: the TS interface
/// declares both spellings (`interval_secs?` and `intervalSecs?`) because
/// the kernel serializes the snake key and legacy payloads carried the
/// camel one. The mirror is the kernel's own approach — one field, the
/// snake key on the wire, the camel key accepted on read.
///
/// (The family's camelCase `rename_all` does not apply here: the explicit
/// `rename` on this field wins, exactly the `websocket` precedent
/// `connection_types::TunnelKind` set.)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowSchedule {
    pub enabled: bool,
    /// Run every N seconds; values below 30 are clamped at runtime.
    #[serde(default, alias = "intervalSecs", rename = "interval_secs")]
    pub interval_secs: Option<u64>,
}

wire_enum! {
    /// React `WorkflowDefinition.visibility`'s inline union `'user' |
    /// 'dashboardHidden'` — hidden workflows are dashboard-owned SQL bindings.
    /// React declares it inline with no exported name; the mirror gives it one.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub enum WorkflowVisibility {
        User => "user",
        DashboardHidden => "dashboardHidden",
    }
}

/// React `WorkflowDefinition` — a persisted workflow: its variables, its
/// default connection/database, its steps and v2 blocks, its output,
/// schedule and visibility.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowDefinition {
    pub id: String,
    pub name: String,
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    pub variables: Vec<WorkflowVariable>,
    /// Default connection inherited by data-operation steps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection: Option<String>,
    /// Default database inherited by data-operation steps (multi-db
    /// connections).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub database: Option<String>,
    pub steps: Vec<WorkflowStep>,
    /// v2 resource blocks; each block holds its own steps and target.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocks: Option<Vec<WorkflowBlock>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<WorkflowOutput>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_secs: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_handling: Option<ErrorHandlingConfig>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schedule: Option<WorkflowSchedule>,
    /// `user` | `dashboardHidden`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visibility: Option<WorkflowVisibility>,
}

// ── Requests ────────────────────────────────────────────────────────────────

/// React `WorkflowIdRequest` — `getWorkflow` / `getWorkflowYaml` /
/// `deleteWorkflow`: which definition. The id field name is the desktop
/// IPC parameter bag's, kept verbatim.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowIdRequest {
    pub workflow_id: String,
}

/// React `WorkflowYamlSaveRequest` — `saveWorkflowYaml`: the YAML text to
/// parse-and-persist.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowYamlSaveRequest {
    pub yaml: String,
}

/// React `WorkflowSaveRequest` — `saveWorkflow`: the definition rides
/// inside the `{ workflow }` bag (the desktop IPC parameter shape, the
/// same `{ dashboard }` / `{ profile }` domain precedent).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowSaveRequest {
    pub workflow: WorkflowDefinition,
}

/// React `WorkflowExecuteRequest` — `executeWorkflow`: one synchronous run
/// of a persisted definition (a long-running workflow past the transport
/// timeout is the caller's retry policy, not a job — §6.14).
///
/// `variables` is `Record<string, unknown>` → opaque [`Value`] map.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowExecuteRequest {
    pub workflow_id: String,
    pub variables: BTreeMap<String, Value>,
    /// Overrides the definition's default connection for this run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection_id: Option<String>,
}

/// React `WorkflowRunsListRequest` — `listWorkflowRuns` /
/// `clearWorkflowRuns`: present = one workflow's runs, absent = the whole
/// recorded history. `null` and omission mean the same thing (the desktop
/// rail historically sent an explicit `null`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowRunsListRequest {
    /// `?: string | null`: null on the wire when set to `None`; absent
    /// also accepted.
    pub workflow_id: Option<String>,
}

/// React `WorkflowRunGetRequest` — `getWorkflowRun`: which recorded run.
/// The field name is the desktop IPC parameter bag's `historyId`, kept
/// verbatim — the contract renamed the noun (run, not history) but not the
/// parameter.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowRunGetRequest {
    pub history_id: String,
}

// ── Recorded run history ────────────────────────────────────────────────────

/// React `WorkflowRunListItem` — one recorded workflow run, without the
/// payload. The frontend's pre-lift name was `HistoryListItem`; the
/// aggregate keeps that alias (see `types/mod.rs`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowRunListItem {
    pub id: String,
    pub workflow_id: String,
    pub workflow_name: String,
    pub success: bool,
    pub total_time_ms: u64,
    /// When the run was recorded (the TS history domain's ISO string).
    pub created_at: String,
}

/// React `WorkflowRunRecord` — one recorded workflow run, with the
/// variables and the full result. The frontend's pre-lift name was
/// `HistoryEntry`; the aggregate keeps that alias (see `types/mod.rs`).
///
/// `variables` is `Record<string, unknown>` → opaque [`Value`] map; the
/// result is [`WorkflowExecutionResult`] — `ai_store_types`' mirror, the
/// single definition (this module re-exports it, never redefines).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowRunRecord {
    pub id: String,
    pub workflow_id: String,
    pub workflow_name: String,
    pub variables: BTreeMap<String, Value>,
    /// Shares the immutable result in memory; history JSON still serializes the report directly.
    pub result: Arc<WorkflowExecutionResult>,
    /// When the run was recorded (the TS history domain's ISO string).
    pub created_at: String,
}

#[cfg(test)]
mod tests;
