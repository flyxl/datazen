//! 三字段执行取消回执与处置统一由 execution domain 提供；此处保留原 registry API。
//! 终态优先、是否请求登记和状态快照语义保持独立。

#[doc(inline)]
pub use crate::execution::domain::execution::CancelReceipt;
#[doc(inline)]
pub use crate::execution::domain::session::CancelDisposition;

#[cfg(test)]
use crate::execution::runtime::connection::{ExecutionId, ExecutionState};

#[cfg(test)]
mod tests {
    use super::*;

    fn exec(name: &str) -> ExecutionId {
        ExecutionId::new(name)
    }

    /// 形状约束：三个字段齐全，且 camelCase 序列化后逐字等于规定的键名。
    ///
    /// 断言的是**字面量**而不是枚举相等——枚举相等在 `#[serde(rename_all = "camelCase")]`
    /// 被误删时照样通过，而线上键名会全变成 snake_case。
    #[test]
    fn receipt_serializes_with_the_frozen_camel_case_keys() {
        let receipt = CancelReceipt::normalize(exec("exec_1"), ExecutionState::Running, true);
        let json = serde_json::to_string(&receipt).expect("回执必须可序列化");
        assert_eq!(
            json,
            r#"{"executionId":"exec_1","disposition":"requested","state":"running"}"#
        );
        // 键集合逐字钉死：`disposition` 本身就是单词，camelCase 下它**不该**变。
        let value: serde_json::Value = serde_json::from_str(&json).expect("可反序列化");
        let mut keys: Vec<&str> = value
            .as_object()
            .expect("回执必须是对象")
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        assert_eq!(keys, vec!["disposition", "executionId", "state"]);
        // 不能对整段 JSON 扫下划线——`executionId` 的**值**（这里恰好是 `exec_1`）
        // 本来就可能含下划线，那与键名无关。键名已经被上面的键集合逐字钉死。
        assert!(
            keys.iter().all(|k| !k.contains('_')),
            "键名里不允许出现下划线（snake_case）：{keys:?}"
        );
    }

    /// 三态字面量逐字钉死：`requested` / `unsupported` / `alreadyFinished`。
    #[test]
    fn dispositions_keep_their_protocol_literals() {
        assert_eq!(CancelDisposition::Requested.as_str(), "requested");
        assert_eq!(CancelDisposition::Unsupported.as_str(), "unsupported");
        assert_eq!(
            CancelDisposition::AlreadyFinished.as_str(),
            "alreadyFinished"
        );
    }

    /// 终态优先：对已终态的执行重复取消**不得**改写终态。
    ///
    /// 反例一旦成立就是谎报：调用方会把一次没有发生过的干预当成发生过。
    #[test]
    fn terminal_execution_is_never_rewritten_as_cancel_requested() {
        for terminal in [
            ExecutionState::Succeeded,
            ExecutionState::Failed,
            ExecutionState::Cancelled,
        ] {
            for supports in [true, false] {
                let receipt = CancelReceipt::normalize(exec("exec_1"), terminal, supports);
                assert_eq!(
                    receipt.disposition,
                    CancelDisposition::AlreadyFinished,
                    "{terminal:?} + driver_supports={supports} 必须报 alreadyFinished"
                );
                assert_eq!(receipt.state, terminal, "{terminal:?} 的终态必须原样回填");
                assert!(receipt.is_coherent());
                assert!(!receipt.is_requested());
            }
        }
    }

    /// driver 没有独立取消路径时 `unsupported` 是**正常返回**，
    /// 状态保持 `Running`，绝不能被写成 `CancelRequested`。
    #[test]
    fn driver_without_cancel_path_reports_unsupported_without_touching_state() {
        let receipt = CancelReceipt::normalize(exec("exec_1"), ExecutionState::Running, false);
        assert_eq!(receipt.disposition, CancelDisposition::Unsupported);
        assert_eq!(
            receipt.state,
            ExecutionState::Running,
            "不支持取消不等于取消中；状态必须保持原样"
        );
        assert!(receipt.is_coherent());
        assert!(!receipt.is_requested());
        // 关键：它是一次 `Ok` 的回执，而不是异常。回执本身不带 Result 语义。
        assert_eq!(
            receipt.execution_id,
            exec("exec_1"),
            "即便不支持取消，也必须回填 executionId 供调用方对账"
        );
    }

    /// 非终态 + 驱动支持取消 → `requested`，且状态推进到 `CancelRequested`（登记意图）。
    #[test]
    fn supported_driver_registers_intent_and_returns_cancel_requested() {
        let receipt = CancelReceipt::normalize(exec("exec_1"), ExecutionState::Running, true);
        assert_eq!(receipt.disposition, CancelDisposition::Requested);
        assert!(receipt.is_requested());
        assert!(receipt.is_coherent());
    }

    /// 九种 (state × 支撑) 组合逐一核对自洽性，把规则钉在**全表**上而不是抽样。
    #[test]
    fn every_state_and_support_combination_is_coherent() {
        let states = [
            ExecutionState::Queued,
            ExecutionState::Running,
            ExecutionState::CancelRequested,
            ExecutionState::Succeeded,
            ExecutionState::Failed,
            ExecutionState::Cancelled,
        ];
        let mut checked = 0usize;
        for state in states {
            for supports in [true, false] {
                let receipt = CancelReceipt::normalize(exec("exec_1"), state, supports);
                assert!(
                    receipt.is_coherent(),
                    "{state:?} + supports={supports} 产出不自洽回执 {receipt:?}"
                );
                checked += 1;
            }
        }
        assert_eq!(checked, 12, "6 个状态 × 2 种驱动能力必须全覆盖");
    }

    /// 反序列化对称：线上收到的回执要能原样读回来（字面量层面）。
    #[test]
    fn round_trips_through_json_unchanged() {
        let receipt = CancelReceipt::normalize(exec("exec_9"), ExecutionState::Queued, false);
        let encoded = serde_json::to_string(&receipt).expect("可序列化");
        let decoded: CancelReceipt = serde_json::from_str(&encoded).expect("可反序列化");
        assert_eq!(decoded, receipt);
        assert!(encoded.contains(r#""disposition":"unsupported""#));
    }
}
