use super::*;
use crate::storage::login_sessions::LoginSessionMode;

fn session() -> AuthenticatedSession {
    AuthenticatedSession {
        organization_id: "organization".into(),
        principal_id: "owner".into(),
        session_id: "login-a".into(),
        permission_version: 5,
        token_epoch: 2,
        auth_mode: LoginSessionMode::Cookie,
    }
}

fn bind(session: &AuthenticatedSession) -> ExecutionStreamBinding {
    ExecutionStreamBinding {
        request: ExecutionStreamRequest {
            execution_id: ExecutionId::new("execution"),
            stream_id: StreamId::new("runtime-stream"),
        },
        login_session_id: session.session_id.clone(),
        permission_version: session.permission_version,
        token_epoch: session.token_epoch,
    }
}

#[test]
fn execution_ticket_is_one_time_and_bound_to_the_login_grant() {
    let owner = session();
    let registry = EventStreamRegistry::new(&SseConfig::default());
    let ticket = registry
        .create_bound(
            &owner.organization_id,
            &owner.principal_id,
            10,
            Some(bind(&owner)),
        )
        .unwrap();
    for incompatible in [
        AuthenticatedSession {
            principal_id: "peer".into(),
            ..owner.clone()
        },
        AuthenticatedSession {
            session_id: "login-b".into(),
            ..owner.clone()
        },
        AuthenticatedSession {
            token_epoch: 3,
            ..owner.clone()
        },
        AuthenticatedSession {
            permission_version: 6,
            ..owner.clone()
        },
    ] {
        assert!(registry
            .take_for_handshake(ticket.as_str(), 11, &incompatible)
            .is_err());
    }
    assert!(registry
        .take_for_handshake(ticket.as_str(), 11, &owner)
        .unwrap()
        .is_some());
    assert!(registry
        .take_for_handshake(ticket.as_str(), 12, &owner)
        .unwrap()
        .is_none());
}

#[test]
fn expired_execution_ticket_does_not_attach() {
    let owner = session();
    let registry = EventStreamRegistry::new(&SseConfig {
        subscription_ttl: Duration::from_secs(1),
        ..SseConfig::default()
    });
    let ticket = registry
        .create_bound(
            &owner.organization_id,
            &owner.principal_id,
            10,
            Some(bind(&owner)),
        )
        .unwrap();
    assert!(registry
        .take_for_handshake(ticket.as_str(), 12, &owner)
        .unwrap()
        .is_none());
}
