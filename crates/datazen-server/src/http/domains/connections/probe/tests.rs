use super::*;

#[test]
fn completed_probe_response_only_exposes_safe_wire_categories() {
    let secret = "synthetic-credential-containing-provider-message";
    let variants = [
        (Ok(()), "succeeded"),
        (
            Err(DriverError::AuthenticationFailed(secret.into()).into()),
            "authenticationFailed",
        ),
        (Err(DriverError::ConnectionTimeout.into()), "timedOut"),
        (
            Err(ResourceError::unsupported("fixture", "observe", secret)),
            "unavailable",
        ),
        (
            Err(DriverError::ConnectionFailed(secret.into()).into()),
            "cannotConnect",
        ),
    ];
    for (result, expected) in variants {
        let reply = outcome(result);
        assert_eq!(reply, expected);
        assert!(!reply.contains(secret));
    }
}
