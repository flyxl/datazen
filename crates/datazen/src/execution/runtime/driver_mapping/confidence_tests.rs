use super::*;
use crate::execution as pa;
use serde_json::json;

#[test]
fn driver_observation_confidence_is_the_same_fact_in_both_core_projections() {
    use ds::ObservationConfidence as Driver;
    for (fact, wire) in [
        (Driver::Confirmed, "confirmed"),
        (Driver::Partial, "partial"),
        (Driver::Unknown, "unknown"),
    ] {
        let mut observation = ds::SessionContext::unobserved();
        observation.confidence = fact;
        let runtime = context(&observation);
        let public = platform_context(&observation);

        // These assignments enforce one canonical Rust type, not just equal JSON.
        let runtime_fact: rc::ContextConfidence = fact;
        let public_fact: pa::ContextConfidence = runtime_fact;
        assert_eq!(runtime.confidence, runtime_fact);
        assert_eq!(public.confidence, public_fact);
        assert_eq!(serde_json::to_value(runtime_fact).unwrap(), json!(wire));
        assert_eq!(serde_json::to_value(public_fact).unwrap(), json!(wire));
        assert_eq!(
            serde_json::from_value::<rc::ContextConfidence>(json!(wire)).unwrap(),
            fact
        );
        assert_eq!(
            serde_json::from_value::<pa::ContextConfidence>(json!(wire)).unwrap(),
            fact
        );

        let runtime_wire = serde_json::to_value(&runtime).unwrap();
        let public_wire = serde_json::to_value(&public).unwrap();
        assert_eq!(runtime_wire["confidence"], json!(wire));
        assert_eq!(public_wire["confidence"], json!(wire));
        assert_eq!(
            serde_json::from_value::<rc::SessionContext>(runtime_wire.clone()).unwrap(),
            runtime
        );
        assert_eq!(
            serde_json::from_value::<pa::SessionContext>(public_wire.clone()).unwrap(),
            public
        );

        // Driver's type-level default must not make Core context fields optional.
        let mut missing_runtime = runtime_wire.clone();
        missing_runtime
            .as_object_mut()
            .unwrap()
            .remove("confidence");
        assert!(serde_json::from_value::<rc::SessionContext>(missing_runtime).is_err());
        let mut missing_public = public_wire.clone();
        missing_public.as_object_mut().unwrap().remove("confidence");
        assert!(serde_json::from_value::<pa::SessionContext>(missing_public).is_err());
        for invalid in [json!(null), json!("CONFIRMED"), json!("other"), json!(1)] {
            let mut bad_runtime = runtime_wire.clone();
            bad_runtime["confidence"] = invalid.clone();
            assert!(serde_json::from_value::<rc::SessionContext>(bad_runtime).is_err());
            let mut bad_public = public_wire.clone();
            bad_public["confidence"] = invalid.clone();
            assert!(serde_json::from_value::<pa::SessionContext>(bad_public).is_err());
        }
    }
    assert_eq!(Driver::default(), Driver::Unknown);
}
