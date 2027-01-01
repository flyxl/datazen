use super::*;
use std::sync::Arc;

#[test]
fn export_round_trips_via_the_desktop_import_format_and_requires_the_password() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("profiles.json");
    std::fs::write(&source, br#"{"connections":[{"id":"fixture","name":"Local","databaseType":"sqlite","database":"test.sqlite","group":"Sample"}]}"#).unwrap();
    let service = ConnectionService::new(Arc::new(
        crate::FileConnectionRepository::open(&source).unwrap(),
    ));
    let dest = temp.path().join("shared.datazenconnection");
    let export_to = |password: &str| {
        futures_executor::block_on(export(
            &service,
            Request {
                epoch: 1,
                destination: dest.clone(),
                password: password.to_owned(),
            },
        ))
    };
    assert_eq!(export_to(" "), Err(Failure::InvalidPassword));
    assert!(!dest.exists());
    assert_eq!(export_to(" test-share-password "), Ok(1));
    let encrypted = std::fs::read(&dest).unwrap();
    assert!(encrypted.starts_with(&[3, 1]));
    assert!(
        datazen::connection_import::parse_import_file(&dest, &encrypted, Some("wrong"))
            .is_err()
    );
    let imported = datazen::connection_import::parse_import_file(
        &dest,
        &encrypted,
        Some("test-share-password"),
    )
    .unwrap();
    assert_eq!(imported.connections.len(), 1);
    assert_eq!(imported.connections[0].name, "Local");
    assert_eq!(imported.connections[0].group.as_deref(), Some("Sample"));
}
