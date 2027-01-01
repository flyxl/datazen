use super::*;
use datazen::execution::ExecutionErrorCode as Code;
#[test]
fn only_exact_accepted_terminal_classifications_are_indexable() {
    use ExecutionState::*;
    assert_eq!(
        terminal_refresh_outcome(Failed, Some(Code::Timeout)),
        Ok(Some(true))
    );
    assert_eq!(
        terminal_refresh_outcome(Failed, Some(Code::SqlError)),
        Ok(Some(false))
    );
    assert_eq!(terminal_refresh_outcome(Succeeded, None), Ok(None));
    for state in [Queued, Running, CancelRequested, Cancelled] {
        for code in [None, Some(Code::Timeout), Some(Code::SqlError)] {
            assert!(terminal_refresh_outcome(state, code).is_err());
        }
    }
    for code in [
        None,
        Some(Code::ProtocolError),
        Some(Code::ResourceLost),
        Some(Code::HostRejected),
        Some(Code::Cancelled),
        Some(Code::PipelineAborted),
    ] {
        assert!(terminal_refresh_outcome(Failed, code).is_err());
    }
}
