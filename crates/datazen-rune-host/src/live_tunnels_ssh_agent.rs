use super::*;
use datazen_ui_api::{
    NativeSshAgentDefinition, NativeSshAgentFields, NativeSshDefinition, NativeSshEdit,
    NativeSshLeg, NativeSshLegEdit, SshAuthMethod, SshTunnelConfig,
};

fn editable(row: &Value) -> Result<NativeSshAgentDefinition, Error> {
    let summary = summary(row)?;
    let ssh = row.get("ssh").ok_or(Error::MissingOrUnsupported)?;
    if summary.kind != SavedTunnelKind::Ssh
        || ssh.get("authMethod").and_then(Value::as_str) != Some("agent")
        || ["jump", "password", "privateKeyPath", "passphrase"]
            .iter()
            .any(|key| ssh.get(*key).is_some_and(|v| !v.is_null()))
    {
        return Err(Error::MissingOrUnsupported);
    }
    let cfg =
        datazen_driver_api::SshTunnelConfig::deserialize(ssh).map_err(|_| Error::Unreadable)?;
    Ok(NativeSshAgentDefinition {
        id: summary.id,
        revision: inspection_digest(row)?,
        fields: NativeSshAgentFields {
            name: summary.name,
            host: cfg.host,
            port: cfg.port,
            username: cfg.username,
        },
    })
}

fn credential(fields: &Map<String, Value>, key: &str) -> Result<bool, Error> {
    match fields.get(key) {
        None | Some(Value::Null) => Ok(false),
        Some(Value::String(value)) => Ok(!value.is_empty()),
        _ => Err(Error::Unreadable),
    }
}

fn public_leg(raw: &Value) -> Result<NativeSshLeg, Error> {
    let raw = raw.as_object().ok_or(Error::Unreadable)?;
    let mut public = Map::new();
    for field in [
        "enabled",
        "host",
        "port",
        "username",
        "authMethod",
        "privateKeyPath",
    ] {
        if let Some(value) = raw.get(field) {
            public.insert(field.to_owned(), value.clone());
        }
    }
    public.entry("enabled").or_insert(Value::Bool(true));
    public
        .entry("authMethod")
        .or_insert(Value::String("password".into()));
    let config =
        SshTunnelConfig::deserialize(Value::Object(public)).map_err(|_| Error::Unreadable)?;
    Ok(NativeSshLeg {
        enabled: config.enabled,
        host: config.host,
        port: config.port,
        username: config.username,
        auth: config.auth_method,
        key_path: config.private_key_path,
        password_configured: credential(raw, "password")?,
        passphrase_configured: credential(raw, "passphrase")?,
    })
}

fn ssh_definition(row: &Value) -> Result<NativeSshDefinition, Error> {
    let summary = summary(row)?;
    if summary.kind != SavedTunnelKind::Ssh {
        return Err(Error::MissingOrUnsupported);
    }
    let raw = row.get("ssh").ok_or(Error::Unreadable)?;
    let jump = raw
        .get("jump")
        .filter(|value| !value.is_null())
        .map(|value| {
            if value.get("jump").is_some_and(|nested| !nested.is_null()) {
                return Err(Error::MissingOrUnsupported);
            }
            public_leg(value)
        })
        .transpose()?;
    Ok(NativeSshDefinition {
        id: summary.id,
        revision: inspection_digest(row)?,
        name: summary.name,
        target: public_leg(raw)?,
        jump,
    })
}

fn replace_secret(
    fields: &mut Map<String, Value>,
    field: &str,
    intent: NativeTunnelPassword,
    key: Option<&[u8; 32]>,
) -> Result<(), Error> {
    match intent {
        NativeTunnelPassword::Keep => {
            credential(fields, field)?;
        }
        NativeTunnelPassword::Clear => {
            fields.remove(field);
        }
        NativeTunnelPassword::Replace(value) => {
            if value.is_empty() {
                return Err(Error::InvalidDefinition);
            }
            let key = key.ok_or(Error::Credential)?;
            let encrypted = encrypt_field(&value, key).map_err(|_| Error::Credential)?;
            fields.insert(field.into(), Value::String(encrypted));
        }
    }
    Ok(())
}

fn leg_needs_key(leg: &NativeSshLegEdit) -> bool {
    matches!(
        (&leg.auth, &leg.password, &leg.passphrase),
        (SshAuthMethod::Password, NativeTunnelPassword::Replace(_), _)
            | (
                SshAuthMethod::PrivateKey,
                _,
                NativeTunnelPassword::Replace(_)
            )
    )
}

fn validate_leg(leg: &NativeSshLegEdit, saved: Option<&NativeSshLeg>) -> Result<(), Error> {
    let user = leg.username.trim();
    if !authority_host(leg.host.trim())
        || user.is_empty()
        || user.chars().any(char::is_control)
        || leg.port == 0
    {
        return Err(Error::InvalidDefinition);
    }
    let auth_valid = match leg.auth {
        SshAuthMethod::Agent => true,
        SshAuthMethod::Password => match &leg.password {
            NativeTunnelPassword::Keep => saved.is_some_and(|saved| saved.password_configured),
            NativeTunnelPassword::Replace(value) => !value.is_empty(),
            NativeTunnelPassword::Clear => false,
        },
        SshAuthMethod::PrivateKey => {
            leg.key_path
                .as_deref()
                .map(str::trim)
                .is_some_and(|path| !path.is_empty() && !path.chars().any(char::is_control))
                && !matches!(&leg.passphrase, NativeTunnelPassword::Replace(value) if value.is_empty())
        }
    };
    auth_valid.then_some(()).ok_or(Error::InvalidDefinition)
}

fn apply_leg(
    leg: NativeSshLegEdit,
    fields: &mut Map<String, Value>,
    key: Option<&[u8; 32]>,
) -> Result<(), Error> {
    let host = leg.host.trim();
    let user = leg.username.trim();
    fields.entry("enabled").or_insert(Value::Bool(true));
    fields.insert("host".into(), host.into());
    fields.insert("port".into(), leg.port.into());
    fields.insert("username".into(), user.into());
    fields.insert("authMethod".into(), leg.auth.as_str().into());
    if leg.auth == SshAuthMethod::Password {
        replace_secret(fields, "password", leg.password, key)?;
    } else {
        fields.remove("password");
    }
    if leg.auth == SshAuthMethod::PrivateKey {
        let path = leg
            .key_path
            .as_deref()
            .map(str::trim)
            .ok_or(Error::InvalidDefinition)?;
        fields.insert("privateKeyPath".into(), path.into());
        replace_secret(fields, "passphrase", leg.passphrase, key)?;
    } else {
        fields.remove("privateKeyPath");
        fields.remove("passphrase");
    }
    Ok(())
}

impl NativeTunnelFile {
    pub(super) fn strict_document(&self) -> Result<Vec<Value>, Error> {
        use crate::store::{
            open_delete_store_file, tunnel_dependencies::read_unique_inspection_json,
        };
        match fs::symlink_metadata(&self.path) {
            Err(err) if err.kind() == ErrorKind::NotFound => return Ok(vec![]),
            Err(_) => return Err(Error::Unreadable),
            Ok(_) => (),
        }
        let file = open_delete_store_file(&self.path)
            .map_err(|_| Error::Unreadable)?
            .ok_or(Error::Unreadable)?;
        validated_document(
            serde_json::from_value(read_unique_inspection_json(file).ok_or(Error::Unreadable)?)
                .map_err(|_| Error::Unreadable)?,
        )
    }

    fn lock_ssh_document(&self, parent: &Path) -> Result<fs::File, Error> {
        fs::create_dir_all(parent).map_err(|_| Error::Unwritable)?;
        crate::store::try_catalog_write_lock(&self.path).map_err(|_| Error::Unwritable)
    }

    pub(crate) fn saved_ssh(&self, id: &str) -> Result<NativeSshDefinition, Error> {
        let rows = self.strict_document()?;
        ssh_definition(
            rows.iter()
                .find(|row| row.get("id").and_then(Value::as_str) == Some(id))
                .ok_or(Error::MissingOrUnsupported)?,
        )
    }

    pub(crate) fn save_ssh(
        &self,
        reviewed: Option<&NativeSshDefinition>,
        edit: NativeSshEdit,
        no_protected_connections: impl FnOnce() -> bool,
    ) -> Result<SavedTunnelSummary, Error> {
        let name = edit.name.trim();
        if name.is_empty() || name.chars().any(char::is_control) {
            return Err(Error::InvalidDefinition);
        }
        let parent = self.path.parent().ok_or(Error::Unwritable)?;
        let _lock = self.lock_ssh_document(parent)?;
        let mut rows = self.strict_document()?;
        let existing = reviewed
            .map(|reviewed| {
                let index = rows
                    .iter()
                    .position(|row| row.get("id").and_then(Value::as_str) == Some(&reviewed.id))
                    .ok_or(Error::MissingOrUnsupported)?;
                let saved = ssh_definition(&rows[index])?;
                if saved.revision != reviewed.revision {
                    return Err(Error::InvalidDefinition);
                }
                Ok((index, saved))
            })
            .transpose()?;
        let saved = existing.as_ref().map(|(_, saved)| saved);
        validate_leg(&edit.target, saved.map(|saved| &saved.target))?;
        if let Some(jump) = &edit.jump {
            validate_leg(jump, saved.and_then(|saved| saved.jump.as_ref()))?;
        }
        let index = existing.map(|(index, _)| index);
        let key = if leg_needs_key(&edit.target) || edit.jump.as_ref().is_some_and(leg_needs_key) {
            Some(self.credential_write_key(parent, &rows, no_protected_connections)?)
        } else {
            None
        };
        let mut row = index.map(|index| rows[index].clone()).unwrap_or_else(|| {
            let id = uuid::Uuid::new_v4().to_string();
            serde_json::json!({"id":id, "kind":"ssh", "ssh":{}})
        });
        row["name"] = name.into();
        let target = row
            .get_mut("ssh")
            .and_then(Value::as_object_mut)
            .ok_or(Error::Unreadable)?;
        apply_leg(edit.target, target, key.as_ref())?;
        if let Some(jump) = edit.jump {
            let mut fields = target
                .remove("jump")
                .and_then(|value| value.as_object().cloned())
                .unwrap_or_default();
            apply_leg(jump, &mut fields, key.as_ref())?;
            fields.insert("enabled".into(), Value::Bool(true));
            target.insert("jump".into(), Value::Object(fields));
        } else {
            target.remove("jump");
        }
        let result = summary(&row)?;
        if let Some(index) = index {
            rows[index] = row;
        } else {
            rows.push(row);
        }
        self.persist(parent, &validated_document(rows)?)?;
        Ok(result)
    }

    pub(crate) fn ssh_agent(&self, id: &str) -> Result<NativeSshAgentDefinition, Error> {
        let rows = self.strict_document()?;
        editable(
            rows.iter()
                .find(|row| row.get("id").and_then(Value::as_str) == Some(id))
                .ok_or(Error::MissingOrUnsupported)?,
        )
    }

    pub(crate) fn save_ssh_agent(
        &self,
        reviewed: Option<&NativeSshAgentDefinition>,
        fields: NativeSshAgentFields,
    ) -> Result<(), Error> {
        let name = fields.name.trim();
        let host = fields.host.trim();
        let username = fields.username.trim();
        if name.is_empty()
            || !authority_host(host)
            || username.is_empty()
            || username.chars().any(char::is_control)
            || fields.port == 0
        {
            return Err(Error::InvalidDefinition);
        }
        let parent = self.path.parent().ok_or(Error::Unwritable)?;
        let _lock = self.lock_ssh_document(parent)?;
        let mut rows = self.strict_document()?;
        let row = if let Some(reviewed) = reviewed {
            let selected = rows
                .iter_mut()
                .find(|row| row.get("id").and_then(Value::as_str) == Some(&reviewed.id))
                .ok_or(Error::MissingOrUnsupported)?;
            if editable(selected)?.revision != reviewed.revision {
                return Err(Error::InvalidDefinition);
            }
            selected
        } else {
            rows.push(serde_json::json!({"id":uuid::Uuid::new_v4().to_string(), "kind":"ssh", "ssh":{"enabled":true,"authMethod":"agent"}}));
            rows.last_mut().ok_or(Error::Unwritable)?
        };
        row["name"] = name.into();
        row["ssh"]["host"] = host.into();
        row["ssh"]["port"] = fields.port.into();
        row["ssh"]["username"] = username.into();
        self.persist(parent, &rows)
    }
}

#[cfg(test)]
#[path = "live_tunnels_ssh_agent/tests.rs"]
mod tests;
