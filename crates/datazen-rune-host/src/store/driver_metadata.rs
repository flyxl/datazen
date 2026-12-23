//! Minimal dialect lookup for consumers that must not open a saved connection.
use super::{
    check_scope, ConnectionRepositoryError, ConnectionScope, FileConnectionRepository, StoreFile,
};
use datazen_driver_api::DatabaseType;

impl FileConnectionRepository {
    /// Return the configured driver for one uniquely matching saved ID. This
    /// reads one persisted snapshot without unsealing passwords, loading a
    /// key, migrating credentials, or opening the store's write lock.
    pub fn saved_driver_kind(
        &self,
        scope: &ConnectionScope,
        saved_id: &str,
    ) -> Result<Option<DatabaseType>, ConnectionRepositoryError> {
        check_scope(scope)?;
        if saved_id.is_empty() {
            return Ok(None);
        }

        let stored = StoreFile::read(&self.path)?;
        let mut matching = stored
            .connections
            .iter()
            .map(|row| row.config())
            .filter(|config| config.id == saved_id);
        let Some(config) = matching.next() else {
            return Ok(None);
        };
        if matching.next().is_some() {
            return Err(ConnectionRepositoryError::BackendUnavailable(
                "the saved connection ID is ambiguous".into(),
            ));
        }
        Ok(Some(config.database_type.clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::test_support::sqlite_config;
    use std::fs;

    #[test]
    fn saved_driver_projection_never_loads_keys_or_migrates_credential_fixtures() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("connections.json");
        let mut legacy = sqlite_config("legacy", None);
        legacy.database_type = "postgresql".into();
        legacy.password = Some("synthetic pre-migration password".into());
        let mut sealed = serde_json::to_value(sqlite_config("sealed", None)).unwrap();
        sealed["password"] = serde_json::json!("synthetic unreadable ciphertext");
        sealed["passwordFormat"] = serde_json::json!("aes-256-gcm-v1");
        let duplicate = serde_json::to_value(sqlite_config("duplicate", None)).unwrap();
        let before = serde_json::to_vec(&serde_json::json!({
            "connections": [serde_json::to_value(legacy).unwrap(), sealed, duplicate.clone(), duplicate],
            "groups": ["synthetic"],
        }))
        .unwrap();
        fs::write(&path, &before).unwrap();

        let mut repository = FileConnectionRepository::open(&path).unwrap();
        repository.load_key =
            |_, _| panic!("a dialect lookup must not load or create a master key");
        let scope = crate::host_connection_scope();
        assert_eq!(
            repository
                .saved_driver_kind(&scope, "legacy")
                .unwrap()
                .as_deref(),
            Some("postgresql")
        );
        assert_eq!(
            repository
                .saved_driver_kind(&scope, "sealed")
                .unwrap()
                .as_deref(),
            Some("sqlite")
        );
        for missing in ["", "absent", "Legacy", "legacy "] {
            assert_eq!(repository.saved_driver_kind(&scope, missing).unwrap(), None);
        }
        assert!(repository.saved_driver_kind(&scope, "duplicate").is_err());
        let forbidden = ConnectionScope::new("not-the-desktop-host");
        assert!(repository.saved_driver_kind(&forbidden, "legacy").is_err());

        assert!(
            fs::read(&path).unwrap() == before,
            "fixture must be byte-identical"
        );
        assert_eq!(
            fs::read_dir(dir.path()).unwrap().count(),
            1,
            "no write lock or key sidecar"
        );
    }
}
