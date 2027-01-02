use super::*;
use crate::execution::runtime::{connection as rt, registry};
use datazen_driver_api::session as driver;
use serde::de::DeserializeOwned;

fn assert_wire<T: Serialize + DeserializeOwned + PartialEq + std::fmt::Debug>(
    value: T,
    expected: &str,
) {
    assert_eq!(serde_json::to_string(&value).unwrap(), expected);
    assert_eq!(serde_json::from_str::<T>(expected).unwrap(), value);
}

#[test]
fn execution_and_cancel_receipts_keep_the_frozen_driver_runtime_application_wire() {
    let states = [
        (
            ExecutionState::Queued,
            rt::ExecutionState::Queued,
            driver::ExecutionState::Queued,
            "queued",
        ),
        (
            ExecutionState::Running,
            rt::ExecutionState::Running,
            driver::ExecutionState::Running,
            "running",
        ),
        (
            ExecutionState::CancelRequested,
            rt::ExecutionState::CancelRequested,
            driver::ExecutionState::CancelRequested,
            "cancelRequested",
        ),
        (
            ExecutionState::Succeeded,
            rt::ExecutionState::Succeeded,
            driver::ExecutionState::Succeeded,
            "succeeded",
        ),
        (
            ExecutionState::Failed,
            rt::ExecutionState::Failed,
            driver::ExecutionState::Failed,
            "failed",
        ),
        (
            ExecutionState::Cancelled,
            rt::ExecutionState::Cancelled,
            driver::ExecutionState::Cancelled,
            "cancelled",
        ),
    ];
    let dispositions = [
        (
            CancelDisposition::Requested,
            rt::port::CancelDisposition::Requested,
            driver::CancelDisposition::Requested,
            "requested",
        ),
        (
            CancelDisposition::Unsupported,
            rt::port::CancelDisposition::Unsupported,
            driver::CancelDisposition::Unsupported,
            "unsupported",
        ),
        (
            CancelDisposition::AlreadyFinished,
            rt::port::CancelDisposition::AlreadyFinished,
            driver::CancelDisposition::AlreadyFinished,
            "alreadyFinished",
        ),
    ];
    assert_wire(
        driver::CancelDisposition::NotRegistered,
        r#""notRegistered""#,
    );
    for (state, rt_state, driver_state, wire) in states {
        let state_wire = format!("\"{wire}\"");
        assert_wire(state, &state_wire);
        assert_wire(rt_state, &state_wire);
        assert_wire(driver_state, &state_wire);
        let execution_wire =
            format!(r#"{{"executionId":"exec-1","streamId":"stream-1","state":"{wire}"}}"#);
        assert_wire(
            ExecutionReceipt {
                execution_id: ExecutionId::new("exec-1"),
                stream_id: StreamId::new("stream-1"),
                state,
            },
            &execution_wire,
        );
        assert_wire(
            rt::ExecutionReceipt {
                execution_id: rt::ExecutionId::new("exec-1"),
                stream_id: rt::StreamId::new("stream-1"),
                state: rt_state,
            },
            &execution_wire,
        );
        for (disposition, rt_disposition, driver_disposition, name) in dispositions {
            let disposition_wire = format!("\"{name}\"");
            assert_wire(disposition, &disposition_wire);
            assert_wire(rt_disposition, &disposition_wire);
            assert_wire(driver_disposition, &disposition_wire);
            assert_eq!(rt_disposition.as_str(), name);
            let cancel_wire =
                format!(r#"{{"executionId":"exec-1","disposition":"{name}","state":"{wire}"}}"#);
            assert_wire(
                CancelReceipt {
                    execution_id: ExecutionId::new("exec-1"),
                    disposition,
                    state,
                },
                &cancel_wire,
            );
            let receipt = registry::CancelReceipt {
                execution_id: rt::ExecutionId::new("exec-1"),
                disposition: rt_disposition,
                state: rt_state,
            };
            assert_eq!(
                receipt.is_coherent(),
                (name == "alreadyFinished") == state.is_terminal()
            );
            assert_eq!(receipt.is_requested(), name == "requested");
            assert_wire(receipt, &cancel_wire);
        }
    }
    let effects = [
        (
            EffectOutcome::NotStarted,
            rt::EffectOutcome::NotStarted,
            driver::EffectOutcome::NotStarted,
            "notStarted",
        ),
        (
            EffectOutcome::Completed,
            rt::EffectOutcome::Completed,
            driver::EffectOutcome::Completed,
            "completed",
        ),
        (
            EffectOutcome::RolledBack,
            rt::EffectOutcome::RolledBack,
            driver::EffectOutcome::RolledBack,
            "rolledBack",
        ),
        (
            EffectOutcome::PartiallyApplied,
            rt::EffectOutcome::PartiallyApplied,
            driver::EffectOutcome::PartiallyApplied,
            "partiallyApplied",
        ),
        (
            EffectOutcome::Unknown,
            rt::EffectOutcome::Unknown,
            driver::EffectOutcome::Unknown,
            "unknown",
        ),
    ];
    let errors = [
        (
            ExecutionErrorCode::SqlError,
            rt::ExecutionErrorCode::SqlError,
            driver::ExecutionErrorCode::SqlError,
            "sqlError",
        ),
        (
            ExecutionErrorCode::ProtocolError,
            rt::ExecutionErrorCode::ProtocolError,
            driver::ExecutionErrorCode::ProtocolError,
            "protocolError",
        ),
        (
            ExecutionErrorCode::Cancelled,
            rt::ExecutionErrorCode::Cancelled,
            driver::ExecutionErrorCode::Cancelled,
            "cancelled",
        ),
        (
            ExecutionErrorCode::Timeout,
            rt::ExecutionErrorCode::Timeout,
            driver::ExecutionErrorCode::Timeout,
            "timeout",
        ),
        (
            ExecutionErrorCode::ResourceLost,
            rt::ExecutionErrorCode::ResourceLost,
            driver::ExecutionErrorCode::ResourceLost,
            "resourceLost",
        ),
        (
            ExecutionErrorCode::PipelineAborted,
            rt::ExecutionErrorCode::PipelineAborted,
            driver::ExecutionErrorCode::PipelineAborted,
            "pipelineAborted",
        ),
        (
            ExecutionErrorCode::HostRejected,
            rt::ExecutionErrorCode::HostRejected,
            driver::ExecutionErrorCode::HostRejected,
            "hostRejected",
        ),
    ];
    for (effect, rt_effect, driver_effect, name) in effects {
        let effect_wire = format!("\"{name}\"");
        assert_wire(effect, &effect_wire);
        assert_wire(rt_effect, &effect_wire);
        assert_wire(driver_effect, &effect_wire);
        assert_eq!(rt_effect.as_str(), name);
        assert!(!rt_effect.requires_unknown_for_undecidable_error(None));
        for (error, rt_error, driver_error, code) in errors {
            let error_wire = format!("\"{code}\"");
            assert_wire(error, &error_wire);
            assert_wire(rt_error, &error_wire);
            assert_wire(driver_error, &error_wire);
            assert_eq!(rt_error.as_str(), code);
            let undecidable = matches!(
                code,
                "timeout" | "protocolError" | "cancelled" | "resourceLost"
            );
            assert_eq!(
                rt::EffectOutcome::is_undecidable(Some(rt_error)),
                undecidable
            );
            assert_eq!(
                rt_effect.requires_unknown_for_undecidable_error(Some(rt_error)),
                undecidable && !matches!(name, "unknown" | "notStarted")
            );
        }
    }
}
