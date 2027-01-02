use super::*;

#[test]
fn application_context_keeps_runtime_observation_confidence_exactly() {
    for confidence in [
        rt::ContextConfidence::Confirmed,
        rt::ContextConfidence::Partial,
        rt::ContextConfidence::Unknown,
    ] {
        let mut runtime = rt::SessionContext::new(rt::NamespaceTarget::default(), "fixture");
        runtime.confidence = confidence;
        let result = context(&runtime);
        let expected: pa::ContextConfidence = confidence;
        assert_eq!(result.confidence, expected);
        assert_eq!(result.effective_identity.as_deref(), Some("fixture"));
        assert_eq!(result.autocommit, Some(true));
        assert_eq!(result.transaction_state, pa::TransactionState::None);
    }
}
