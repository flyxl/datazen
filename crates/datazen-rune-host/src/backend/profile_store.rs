//! File-backed profile port and process-local profile revisions.
use super::fresh_profile;
use async_trait::async_trait;
use datazen::connection::application::ConnectionService;
use datazen::connection::domain::profile::{ProfileRecord, ProfileRepository, ProfileScope};
use datazen::connection::domain::ConnectionScope;
use datazen::execution::target::NamespaceTarget as HostNamespaceTarget;
use datazen::shared::context::RequestContext;
use datazen::shared::error::PortError;
use datazen::shared::id::{ConfigRevision, ConnectionId, CredentialRevision, IdempotencyKey, SecretRef};
use datazen_driver_api::ConnectionConfig;
use std::{collections::HashMap, sync::Mutex};

// ---------------------------------------------------------------------------
// Profiles: the file store as the runtime's profile port
// ---------------------------------------------------------------------------

/// The per-connection revision counters. In-memory on purpose: the runtime's
/// sessions and caches die with the process, so a restart resetting revisions
/// to one never lies to a live session.
#[derive(Default)]
struct Revisions {
    config: HashMap<String, u64>,
    credential: HashMap<String, u64>,
}

pub struct HostProfiles {
    service: ConnectionService,
    revisions: Mutex<Revisions>,
}

impl HostProfiles {
    pub fn new(service: ConnectionService) -> Self {
        Self {
            service,
            revisions: Mutex::new(Revisions::default()),
        }
    }

    fn record(&self, ctx: &RequestContext, config: &ConnectionConfig) -> ProfileRecord {
        let mut record = ProfileRecord::new(
            ctx.organization_id.clone(),
            ConnectionId::new(&config.id),
            config.database_type.clone(),
        );
        let revisions = self.revisions.lock().expect("the revision lock");
        record.name = config.name.clone();
        record.config_revision =
            ConfigRevision::new(revisions.config.get(&config.id).copied().unwrap_or(1));
        record.credential_revision =
            CredentialRevision::new(revisions.credential.get(&config.id).copied().unwrap_or(1));
        record.initial_namespace = HostNamespaceTarget::new(
            config.database.clone(),
            None,
            config.schema.clone(),
            Vec::new(),
        );
        record.secret_ref = config
            .password
            .as_ref()
            .map(|_| SecretRef::new(format!("native:{}", config.id)));
        record.read_only = config.read_only;
        record.driver_options = [
            ("host", config.host.clone().map(serde_json::Value::String)),
            ("port", config.port.map(|port| serde_json::json!(port))),
            (
                "username",
                config.username.clone().map(serde_json::Value::String),
            ),
        ]
        .into_iter()
        .filter_map(|(key, value)| value.map(|value| (key.to_string(), value)))
        .collect();
        record
    }
}

#[async_trait]
impl ProfileRepository for HostProfiles {
    async fn list(
        &self,
        ctx: &RequestContext,
        scope: ProfileScope,
    ) -> Result<Vec<ProfileRecord>, PortError> {
        if ctx.organization_id != crate::host_request_context().organization_id
            || scope.organization_id != ctx.organization_id
        {
            return Ok(Vec::new());
        }
        let scope = ConnectionScope::new(ctx.organization_id.as_str());
        let configs = self
            .service
            .list_plain(&scope)
            .await
            .map_err(|error| PortError::BackendUnavailable(error.to_string()))?;
        Ok(configs
            .iter()
            .map(|config| self.record(ctx, config))
            .collect())
    }

    async fn get(
        &self,
        ctx: &RequestContext,
        id: ConnectionId,
    ) -> Result<Option<ProfileRecord>, PortError> {
        if ctx.organization_id != crate::host_request_context().organization_id {
            return Ok(None);
        }
        let scope = ConnectionScope::new(ctx.organization_id.as_str());
        let config = self
            .service
            .get(&scope, id.as_str())
            .await
            .map_err(|error| PortError::BackendUnavailable(error.to_string()))?;
        Ok(config.map(|config| self.record(ctx, &config)))
    }

    async fn create(
        &self,
        ctx: &RequestContext,
        draft: datazen::connection::dto::ProfileDraft,
        _idem: &IdempotencyKey,
    ) -> Result<ProfileRecord, PortError> {
        if ctx.organization_id != crate::host_request_context().organization_id {
            return Err(PortError::NotFound("profile".into()));
        }
        let config = fresh_profile::config_from_draft(draft, uuid::Uuid::new_v4())?;
        let scope = ConnectionScope::new(ctx.organization_id.as_str());
        self.service
            .insert_new(&scope, config.clone())
            .await
            .map_err(|error| PortError::BackendUnavailable(error.to_string()))?;
        Ok(self.record(ctx, &config))
    }

    async fn compare_and_set(
        &self,
        ctx: &RequestContext,
        id: ConnectionId,
        expected: ConfigRevision,
        patch: datazen::connection::dto::ProfilePatch,
    ) -> Result<ProfileRecord, PortError> {
        if ctx.organization_id != crate::host_request_context().organization_id {
            return Err(PortError::NotFound("profile".into()));
        }
        let scope = ConnectionScope::new(ctx.organization_id.as_str());
        let mut config = self
            .service
            .get(&scope, id.as_str())
            .await
            .map_err(|error| PortError::BackendUnavailable(error.to_string()))?
            .ok_or_else(|| PortError::NotFound("profile".into()))?;
        let current = self
            .revisions
            .lock()
            .expect("the revision lock")
            .config
            .get(id.as_str())
            .copied()
            .unwrap_or(1);
        if current != expected.counter().get() {
            return Err(PortError::CasConflict {
                entity: "profile",
                id: id.to_string(),
            });
        }
        if let Some(name) = patch.name {
            config.name = name;
        }
        if let Some(namespace) = patch.initial_namespace {
            config.database = namespace.database;
            config.schema = namespace.schema;
        }
        self.service
            .save(&scope, config.clone())
            .await
            .map_err(|error| PortError::BackendUnavailable(error.to_string()))?;
        let mut revisions = self.revisions.lock().expect("the revision lock");
        let next = revisions.config.get(id.as_str()).copied().unwrap_or(1) + 1;
        revisions.config.insert(id.to_string(), next);
        drop(revisions);
        Ok(self.record(ctx, &config))
    }

    async fn disable(
        &self,
        ctx: &RequestContext,
        id: ConnectionId,
    ) -> Result<ProfileRecord, PortError> {
        // The file store has no disabled flag; the honest disable under this
        // store is a delete. No UI writes through this port yet — this
        // answers the trait truthfully for the store it has.
        if ctx.organization_id != crate::host_request_context().organization_id {
            return Err(PortError::NotFound("profile".into()));
        }
        let scope = ConnectionScope::new(ctx.organization_id.as_str());
        self.service
            .delete(&scope, id.as_str())
            .await
            .map_err(|error| PortError::BackendUnavailable(error.to_string()))?;
        Err(PortError::NotFound("profile".into()))
    }

    async fn advance_credential_revision(
        &self,
        ctx: &RequestContext,
        id: ConnectionId,
    ) -> Result<CredentialRevision, PortError> {
        if ctx.organization_id != crate::host_request_context().organization_id {
            return Err(PortError::NotFound("profile".into()));
        }
        let mut revisions = self.revisions.lock().expect("the revision lock");
        let next = revisions.credential.get(id.as_str()).copied().unwrap_or(1) + 1;
        revisions.credential.insert(id.to_string(), next);
        Ok(CredentialRevision::new(next))
    }
}

impl HostProfiles {
    /// The connection's current config revision — the same value the
    /// runtime's sessions were opened with, so the commit's facts gate
    /// agrees with the session it executes in.
    pub fn revision_of(&self, connection_id: &str) -> u64 {
        self.revisions
            .lock()
            .expect("the revision lock")
            .config
            .get(connection_id)
            .copied()
            .unwrap_or(1)
    }
}
