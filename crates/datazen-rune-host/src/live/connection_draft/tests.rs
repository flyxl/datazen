use super::*;

#[test]
fn file_endpoints_keep_credentials_out_of_both_drafts() {
    let mut draft = ConnectionDraft {
        username: "fixture".into(),
        password: "fixture".into(),
        address: "ignored".into(),
        ..Default::default()
    };
    assert!(connection_draft_record(&draft, "id".into(), 30, true).is_err());
    assert!(matches!(
        saved_connection_draft_record(&draft, "id".into(), "9", 30, true),
        Err(ConnectionProbeError::MissingAddress)
    ));
    draft.database = "test.db".into();
    for config in [
        connection_draft_record(&draft, "id".into(), 30, true).unwrap(),
        saved_connection_draft_record(&draft, "id".into(), "9", 30, true).unwrap(),
    ] {
        assert!(config.username.is_none() && config.password.is_none());
        assert!(config.host.is_none() && config.port.is_none());
        assert_eq!(config.database.as_deref(), Some("test.db"));
    }
}

#[test]
fn separate_port_preserves_ipv6_and_probes_reject_zero() {
    let mut draft = ConnectionDraft {
        address: " ::1 ".into(),
        ..Default::default()
    };
    let record =
        saved_connection_draft_record(&draft, "id".into(), " 4040 ", 4, false).unwrap();
    assert_eq!(record.host.as_deref(), Some("::1"));
    assert_eq!(record.port, Some(4040));
    assert!(matches!(
        saved_connection_draft_record(&draft, "id".into(), "0", 4, false),
        Err(ConnectionProbeError::InvalidAddress)
    ));
    draft.address = "host:0".into();
    assert!(matches!(
        probe_draft(&draft, "id".into(), true),
        Err(ConnectionProbeError::InvalidAddress)
    ));
    draft.address = "host:4040".into();
    let config = probe_draft(&draft, "id".into(), true).unwrap();
    assert_eq!(config.host.as_deref(), Some("host"));
    assert_eq!(config.port, Some(4040));
    assert_eq!(config.connection_timeout, 4);
}
