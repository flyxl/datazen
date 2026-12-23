//! Independent drafts for typed Native profile creation. The caller supplies
//! no source ID. Never read another profile to complete omitted fields.
use datazen::connection::dto::ProfileDraft;
use datazen::shared::error::PortError;
use datazen_driver_api::ConnectionConfig;
use serde_json::{json, Value};

pub(super) fn config_from_draft(
    draft: ProfileDraft,
    id: uuid::Uuid,
) -> Result<ConnectionConfig, PortError> {
    let invalid =
        || PortError::BackendUnavailable("unsupported or invalid new profile fields".into());
    if draft.initial_namespace.catalog.is_some()
        || !draft.initial_namespace.path.is_empty()
        || draft.name.trim().is_empty()
        || draft.driver_id.trim().is_empty()
    {
        return Err(invalid());
    }
    let mut fields = json!({
        "id": id.to_string(), "databaseType": draft.driver_id, "name": draft.name,
        "database": draft.initial_namespace.database, "schema": draft.initial_namespace.schema
    });
    for (key, value) in draft.public_options {
        // Same limited flat option vocabulary as Desktop's typed create.
        // Reject unsupported routes rather than silently downgrading transport.
        if !matches!(
            key.as_str(),
            "host"
                | "port"
                | "username"
                | "sslMode"
                | "connectionTimeout"
                | "maxPoolSize"
                | "readOnly"
        ) {
            return Err(invalid());
        }
        fields[key.as_str()] = value;
    }
    for (key, value) in draft.credentials.unwrap_or_default() {
        if key != "password" {
            return Err(invalid());
        }
        fields["password"] = Value::String(value);
    }
    serde_json::from_value(fields).map_err(|_| invalid())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::FileConnectionRepository;
    use datazen::connection::domain::ConnectionRepository;
    use futures_executor::block_on;

    #[test]
    fn independent_missing_secret_and_same_name_are_never_duplicate_or_upsert() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("connections.json");
        let scope = crate::host_connection_scope();
        let repo = FileConnectionRepository::open(&path).unwrap();
        let old_id = uuid::Uuid::new_v4();
        let fresh_id = uuid::Uuid::new_v4();
        let original = json!({"id":old_id.to_string(),"name":"same","databaseType":"synthetic",
                              "host":"old.invalid","password":"opaque-fixture","futureField":"preserved"});
        std::fs::write(
            &path,
            serde_json::to_vec(&json!({"connections":[original.clone()]})).unwrap(),
        )
        .unwrap();
        let independent = || {
            ProfileDraft::new("same", "synthetic")
                .with_public_option("host", json!("new.invalid"))
                .with_public_option("readOnly", json!(true))
        };
        let before = std::fs::read(&path).unwrap();
        let collision = config_from_draft(independent(), old_id).unwrap();
        assert!(block_on(repo.insert_new(&scope, collision)).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), before);
        block_on(repo.insert_new(&scope, config_from_draft(independent(), fresh_id).unwrap()))
            .unwrap();
        let store: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        assert_eq!(store["connections"][0], original);
        let inserted = &store["connections"][1];
        assert_eq!(inserted["id"], fresh_id.to_string());
        assert_eq!(inserted["host"], "new.invalid");
        assert_eq!(inserted["readOnly"], true);
        assert!(inserted["password"].is_null());
        assert_eq!(store["connections"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn independent_draft_accepts_only_explicit_password_and_supported_options() {
        let mut draft = ProfileDraft::new("new", "synthetic");
        draft.credentials = Some([("password".to_owned(), "new-fixture".to_owned())].into());
        let cfg = config_from_draft(draft.clone(), uuid::Uuid::new_v4()).unwrap();
        assert_eq!(cfg.password.as_deref(), Some("new-fixture"));
        let unsupported = draft.with_public_option("tunnelId", json!("old-route"));
        assert!(config_from_draft(unsupported, uuid::Uuid::new_v4()).is_err());
    }
}
