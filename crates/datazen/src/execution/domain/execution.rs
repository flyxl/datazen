//! 执行域词汇：状态机、取消结局、错误码与执行来源（原 platform-api
//! `dto/execution.rs` 的域侧）。
//!
//! 状态机规则（终态不可被取消改写、未知结局不给终态）随类型驻留在本层；
//! 共享执行/取消回执与状态词汇位于本层；实时视图 `ExecutionView`、`ResultChunk`
//! 在 [`crate::execution::application`](super::super::application)。

use serde::{Deserialize, Serialize};

use super::session::CancelDisposition;
use crate::shared::id::{ExecutionId, StreamId};

/// 数据库实际生效范围。与 [`ExecutionErrorCode`] **正交**：
/// `sqlError` 可以对应 `completed`/`rolledBack`/`partiallyApplied`/`unknown` 任一（§13.1）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EffectOutcome {
    NotStarted,
    Completed,
    RolledBack,
    PartiallyApplied,
    /// 超时、协议错误、取消或连接丢失导致生效范围无法判定时**必须**是 `Unknown`。
    Unknown,
}

impl EffectOutcome {
    pub const fn as_str(self) -> &'static str {
        match self {
            EffectOutcome::NotStarted => "notStarted",
            EffectOutcome::Completed => "completed",
            EffectOutcome::RolledBack => "rolledBack",
            EffectOutcome::PartiallyApplied => "partiallyApplied",
            EffectOutcome::Unknown => "unknown",
        }
    }

    /// 该 `errorCode` 本身是否属于「作用域不可判定」的一类。
    ///
    /// 与终态正交：判定只看 `errorCode`。判定要求 `errorCode` 与 `effectOutcome`
    /// 独立取值，所以夹具在**造出**终态时需要这条（本方法），在**校验**终态时需要
    /// [`EffectOutcome::requires_unknown_for_undecidable_error`]。
    pub const fn is_undecidable(code: Option<ExecutionErrorCode>) -> bool {
        matches!(
            code,
            Some(
                ExecutionErrorCode::Timeout
                    | ExecutionErrorCode::ProtocolError
                    | ExecutionErrorCode::Cancelled
                    | ExecutionErrorCode::ResourceLost
            )
        )
    }

    /// 该终态是否「作用域不可判定」。
    ///
    /// 超时 / 协议错误 / 取消 / 连接丢失且作用域不可判定时，
    /// `effectOutcome` **必须**为 `unknown`；禁止仅因「看到取消请求」就写 `rolledBack`。
    pub fn requires_unknown_for_undecidable_error(self, code: Option<ExecutionErrorCode>) -> bool {
        EffectOutcome::is_undecidable(code)
            && self != EffectOutcome::Unknown
            && !matches!(self, EffectOutcome::NotStarted)
    }
}

/// 执行状态机。`CancelRequested` 只表示取消请求已送达驱动，
/// **不构成「写入已回滚」的证据**。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ExecutionState {
    Queued,
    Running,
    CancelRequested,
    Succeeded,
    Failed,
    Cancelled,
}

impl ExecutionState {
    /// 是否已进入终态。只有终态执行才允许回收会话的执行占用。
    pub const fn is_terminal(self) -> bool {
        matches!(self, Self::Succeeded | Self::Failed | Self::Cancelled)
    }

    /// 用取消结局解析终态。
    ///
    /// **P3 目标契约**（CM-22）。要点：**取消请求不得覆盖实际执行终态**。取消本身不是终态，
    /// 只有驱动**确认**回滚后才是。
    pub fn resolve_cancel(self, outcome: CancelOutcome) -> Self {
        // 已经终态的执行不被取消改写：先到的证据有效，但它必须是真的。
        if self.is_terminal() {
            return self;
        }
        match outcome {
            CancelOutcome::ConfirmedRolledBack => Self::Cancelled,
            // 不支持取消：状态原样继续跑，不得顺手标成 cancelled。
            CancelOutcome::Unsupported => self,
            // 取消生效前已完成。
            CancelOutcome::CompletedFirst => Self::Succeeded,
            // 结局未知**不是**「已取消」。它停在非终态，侧效应用
            // `EffectOutcome::Unknown` 表达——不能伪称已回滚。
            CancelOutcome::OutcomeUnknown => Self::CancelRequested,
        }
    }
}

/// 取消请求的四种结局。CM-22 的四种竞态编排各对应一个取值。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CancelOutcome {
    /// 驱动确认写入已回滚 → 终态 `cancelled`。
    ConfirmedRolledBack,
    /// 取消不被该驱动/协议支持 → **不改变状态**。
    Unsupported,
    /// 执行在取消生效前已正常完成 → 终态 `succeeded`。
    CompletedFirst,
    /// 生效范围无法判定 → 不给终态；侧效应必须记 `EffectOutcome::Unknown`。
    OutcomeUnknown,
}

/// 版本化的执行终态错误码，与 `ApiError.code` 是**两个独立命名空间**：
/// 派发后的终态失败只由 `ExecutionState='failed'` + 本枚举 + 事件表达，不产生 `ApiError`。
/// 新增取值需要提升枚举版本并同时更新全部消费者。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ExecutionErrorCode {
    SqlError,
    ProtocolError,
    Cancelled,
    Timeout,
    ResourceLost,
    /// 至少为 `partiallyApplied` 或 `unknown`（§13.1）。
    PipelineAborted,
    /// 已建立执行记录后由宿主二次校验拒绝。
    HostRejected,
}

impl ExecutionErrorCode {
    pub const fn as_str(self) -> &'static str {
        match self {
            ExecutionErrorCode::SqlError => "sqlError",
            ExecutionErrorCode::ProtocolError => "protocolError",
            ExecutionErrorCode::Cancelled => "cancelled",
            ExecutionErrorCode::Timeout => "timeout",
            ExecutionErrorCode::ResourceLost => "resourceLost",
            ExecutionErrorCode::PipelineAborted => "pipelineAborted",
            ExecutionErrorCode::HostRejected => "hostRejected",
        }
    }
}

/// 已接受执行的回执。**已接受 ≠ SQL 成功**：本回执只表示执行记录已建立（§13.1）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecutionReceipt {
    pub execution_id: ExecutionId,
    pub stream_id: StreamId,
    pub state: ExecutionState,
}

/// 取消回执：`executionId` + `disposition` + `state`。
///
/// 三个字段缺一不可：缺 `disposition` 就分不清「不支持取消」与「已是终态」，
/// 缺 `state` 调用方就得再读一次会话投影才能知道结果，竞态窗口从回执挪到了调用方身上。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CancelReceipt {
    /// 被取消的那一次执行。**即使处置是 `unsupported` 或 `alreadyFinished` 也必须回填**：
    /// 调用方需要它把控制请求与执行记录对上，而回执本身就是这条对应关系。
    pub execution_id: ExecutionId,
    /// 控制请求得到的处置。
    pub disposition: CancelDisposition,
    /// 请求落地后的执行状态快照（终态只能由终态事件给出，
    /// 本字段是**快照**而不是终态承诺）。
    pub state: ExecutionState,
}

impl CancelReceipt {
    /// 按**终态优先**规则归一化一次取消尝试的观测结果。
    ///
    /// 规则只有两条，且顺序不可换：
    ///
    /// 1. 执行已是终态（`Succeeded`/`Failed`/`Cancelled`）→ 无论 driver 支不支持取消、
    ///    绑定对不对得上，一律 `AlreadyFinished` 并原样回填终态。终态不是被取消写出来的，
    ///    把它改写成 `CancelRequested` 等于凭空捏造一次未发生的干预。
    /// 2. 非终态下 driver 不支持独立取消路径 → `Unsupported`，**状态保持原样**
    ///    （`Running` 仍是 `Running`）。把「不支持」写成 `CancelRequested` 是本模块
    ///    最容易被违反的一条：调用方会据此以为「正在取消中」。
    ///
    /// `driver_supports_cancel` 只表达 driver 的独立控制路径是否可达；
    /// 绑定对不上根本走不到本函数——它在到达后端之前就被 registry 挡掉并返回 `Err`
    /// （`runtime::registry::actor` 的取消路径），因为伪造的绑定必须**不产生任何后端调用**。
    pub fn normalize(
        execution_id: ExecutionId,
        observed_state: ExecutionState,
        driver_supports_cancel: bool,
    ) -> Self {
        let disposition = if observed_state.is_terminal() {
            CancelDisposition::AlreadyFinished
        } else if driver_supports_cancel {
            CancelDisposition::Requested
        } else {
            CancelDisposition::Unsupported
        };
        Self {
            execution_id,
            disposition,
            state: observed_state,
        }
    }

    /// `disposition` 与 `state` 是否自洽（登记与审计用；不自洽的组合不允许被构造出来）。
    pub const fn is_coherent(&self) -> bool {
        match self.disposition {
            CancelDisposition::AlreadyFinished => self.state.is_terminal(),
            // `Requested` / `Unsupported` 都必须处在非终态：终态只由 AlreadyFinished 给出。
            CancelDisposition::Requested | CancelDisposition::Unsupported => {
                !self.state.is_terminal()
            }
        }
    }

    /// 是否真的登记了一次取消意图（`unsupported` / `alreadyFinished` 都不是）。
    pub const fn is_requested(&self) -> bool {
        matches!(self.disposition, CancelDisposition::Requested)
    }
}

/// 结果完整性。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ResultCompleteness {
    Pending,
    Complete,
    Truncated,
}

/// 驱动能力快照：本次调用**实际确认**的非敏感能力。
/// 保存驱动/协议/能力版本作为计划核验与审计证据，**不保存凭据**（§4.4）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CapabilitySnapshot {
    pub driver_id: String,
    pub driver_version: String,
    pub protocol_version: u32,
    pub capability_revision: crate::shared::id::CapabilityRevision,
    pub confirmed: std::collections::BTreeMap<String, serde_json::Value>,
}

impl CapabilitySnapshot {
    pub fn new(
        driver_id: impl Into<String>,
        driver_version: impl Into<String>,
        protocol_version: u32,
    ) -> Self {
        Self {
            driver_id: driver_id.into(),
            driver_version: driver_version.into(),
            protocol_version,
            capability_revision: crate::shared::id::CapabilityRevision::new(0),
            confirmed: std::collections::BTreeMap::new(),
        }
    }

    pub fn with_confirmed(mut self, key: impl Into<String>, value: serde_json::Value) -> Self {
        self.confirmed.insert(key.into(), value);
        self
    }
}

/// 执行来源。`context_before`/`context_after` 覆盖整次调用；
/// 批次内每个结果另由 [`StatementResultSource`] 记录，**不能都贴最终上下文**（§4.1 末段）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResultProvenance {
    pub organization_id: crate::shared::id::OrganizationId,
    pub principal_id: crate::shared::id::PrincipalId,
    pub connection_id: crate::shared::id::ConnectionId,
    pub config_revision: crate::shared::id::ConfigRevision,
    pub context_before: super::session::SessionContext,
    pub context_after: super::session::SessionContext,
    pub requested_target: super::target::ExecutionTarget,
    pub capability_snapshot: CapabilitySnapshot,
    pub executed_at: crate::shared::id::Timestamp,
}

/// 单条语句结果的来源。驱动无法观察批次内准确上下文时 `relation=null` 且 readOnly，
/// **不猜测** relation，也不提供可写映射。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StatementResultSource {
    pub execution_id: crate::shared::id::ExecutionId,
    pub statement_index: u32,
    pub context: super::session::SessionContext,
    pub relation: Option<super::target::ExecutionTarget>,
    pub writable_mapping: WritableMapping,
}

/// 可写映射的确认强度。`ReadOnly` 是**诚实降级**，不是失败。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WritableMapping {
    Verified,
    ReadOnly,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_states_and_error_codes_are_independent_namespaces() {
        assert!(ExecutionState::Succeeded.is_terminal());
        assert!(ExecutionState::Cancelled.is_terminal());
        assert!(
            !ExecutionState::CancelRequested.is_terminal(),
            "取消请求已送达 ≠ 终态"
        );
        assert!(!ExecutionState::Running.is_terminal());
    }

    #[test]
    fn a_cancel_request_can_never_overwrite_a_terminal_state() {
        // 竞态里唯一不可协商的规则：终态一旦确定，取消不改写它。
        for terminal in [
            ExecutionState::Succeeded,
            ExecutionState::Failed,
            ExecutionState::Cancelled,
        ] {
            for outcome in [
                CancelOutcome::ConfirmedRolledBack,
                CancelOutcome::Unsupported,
                CancelOutcome::CompletedFirst,
                CancelOutcome::OutcomeUnknown,
            ] {
                assert_eq!(
                    terminal.resolve_cancel(outcome),
                    terminal,
                    "{terminal:?} must survive a cancel resolved as {outcome:?}"
                );
            }
        }
    }

    #[test]
    fn only_a_confirmed_rollback_produces_the_cancelled_terminal_state() {
        let running = ExecutionState::Running;
        assert_eq!(
            running.resolve_cancel(CancelOutcome::ConfirmedRolledBack),
            ExecutionState::Cancelled
        );
        // 「不支持取消」必须原样返回，不得顺手标成 cancelled。
        assert_eq!(
            running.resolve_cancel(CancelOutcome::Unsupported),
            ExecutionState::Running
        );
        assert_eq!(
            running.resolve_cancel(CancelOutcome::CompletedFirst),
            ExecutionState::Succeeded
        );
    }

    #[test]
    fn an_unknown_cancel_outcome_is_never_reported_as_cancelled() {
        let resolved =
            ExecutionState::CancelRequested.resolve_cancel(CancelOutcome::OutcomeUnknown);
        assert_eq!(resolved, ExecutionState::CancelRequested);
        assert!(
            !resolved.is_terminal(),
            "未知结局不得产生终态：否则等于宣称已回滚"
        );
        assert_ne!(resolved, ExecutionState::Cancelled);
    }

    #[test]
    fn capability_snapshot_starts_empty_and_serializes_confirmed_values() {
        use serde_json::json;
        let snapshot = CapabilitySnapshot::new("redis", "0.9.0", 1)
            .with_confirmed("preciseCancel", json!(false))
            .with_confirmed("dbiIndexMapping", json!({"encoding": "base10"}));
        let value = serde_json::to_value(&snapshot).expect("serialize");
        assert_eq!(value["confirmed"]["preciseCancel"], json!(false));
        assert_eq!(
            value["confirmed"]["dbiIndexMapping"]["encoding"],
            json!("base10")
        );
        assert_eq!(
            serde_json::from_value::<CapabilitySnapshot>(value).expect("deserialize"),
            snapshot
        );
    }

    #[test]
    fn state_literals_stay_pinned_to_the_wire_format() {
        use serde_json::json;
        assert_eq!(
            serde_json::to_value(ExecutionState::CancelRequested).expect("s"),
            json!("cancelRequested")
        );
        assert_eq!(
            serde_json::to_value(EffectOutcome::PartiallyApplied).expect("s"),
            json!("partiallyApplied")
        );
        assert_eq!(
            serde_json::to_value(ExecutionErrorCode::PipelineAborted).expect("s"),
            json!("pipelineAborted")
        );
        assert_eq!(
            serde_json::to_value(ResultCompleteness::Truncated).expect("s"),
            json!("truncated")
        );
    }
}
