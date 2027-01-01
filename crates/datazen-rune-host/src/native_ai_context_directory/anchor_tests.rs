use super::*;
use crate::startup_diagnostics_consent::DefaultProfile;
use std::{fs, os::unix::fs::PermissionsExt};

#[test]
fn refuses_a_replaced_store_without_preparing_context() {
    let scratch = tempfile::tempdir().unwrap();
    let root = scratch
        .path()
        .canonicalize()
        .unwrap()
        .join("datazen-native");
    fs::create_dir(&root).unwrap();
    let store = root.join("connections.json");
    let write_store = |p: &std::path::Path| {
        fs::write(p, br#"{"connections":[]}"#).unwrap();
        fs::set_permissions(p, fs::Permissions::from_mode(0o600)).unwrap();
    };
    write_store(&store);
    let anchor = ProfileAnchor::capture(DefaultProfile {
        connections: &store,
        override_present: false,
        xdg_data_home: root.parent().map(std::path::Path::as_os_str),
        home: None,
    })
    .unwrap();
    let replacement = root.join("new.json");
    write_store(&replacement);
    fs::rename(&replacement, &store).unwrap();
    assert!(prepare_for_explicit_open(&anchor).is_none());
    assert!(!root.join(LEAF).exists());
}
