use super::*;
use crate::store::test_support::sqlite_config;
use std::fs;

#[test]
fn stale_cancel_cannot_revoke_current_owner_or_token() {
    let mut review = Some(("id".into(), "new".into(), [0; 32]));
    revoke_review(&mut review, "id", "old");
    revoke_review(&mut review, "other", "new");
    assert!(review.is_some());
    revoke_review(&mut review, "id", "new");
    assert!(review.is_none());
}

#[test]
fn rename_preserves_raw_credentials_and_never_upserts_or_overwrites_stale_ids() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("connections.json");
    let mut row = serde_json::to_value(sqlite_config("fixture", None)).unwrap();
    row["password"] = "synthetic opaque ciphertext".into();
    row["passwordFormat"] = "aes-256-gcm-v1".into();
    row["futureField"] = serde_json::json!({"keep": true});
    let initial = serde_json::json!({"connections": [row.clone()]});
    fs::write(&path, serde_json::to_vec(&initial).unwrap()).unwrap();
    let mut repo = FileConnectionRepository::open(&path).unwrap();
    repo.load_key = |_, _| panic!("Rename must not access credentials");
    let (_, first) = repo.begin_connection_rename("fixture").unwrap();
    assert!(repo.rename_connection("fixture", first, " ").is_err());
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&fs::read(&path).unwrap()).unwrap(),
        initial
    );
    repo.rename_connection("fixture", first, " Updated ")
        .unwrap();
    let current: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    row["name"] = "Updated".into();
    assert_eq!(current, serde_json::json!({"connections": [row.clone()]}));
    assert!(repo.rename_connection("fixture", first, "Stale").is_err());
    let (_, latest) = repo.begin_connection_rename("fixture").unwrap();
    for rows in [vec![], vec![row.clone(), row.clone()]] {
        let saved = serde_json::to_vec(&serde_json::json!({"connections": rows})).unwrap();
        fs::write(&path, &saved).unwrap();
        assert!(repo
            .rename_connection("fixture", latest, "Must not write")
            .is_err());
        assert_eq!(fs::read(&path).unwrap(), saved);
    }
}
