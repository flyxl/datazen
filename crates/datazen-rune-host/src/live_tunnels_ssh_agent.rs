use super::*;
use datazen_ui_api::{NativeSshAgentDefinition, NativeSshAgentFields};
use rustix::fs::{open, Mode, OFlags};
use std::os::unix::fs::MetadataExt;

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

impl NativeTunnelFile {
    fn ssh_document(&self) -> Result<Vec<Value>, Error> {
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

    pub(crate) fn ssh_agent(&self, id: &str) -> Result<NativeSshAgentDefinition, Error> {
        let rows = self.ssh_document()?;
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
        fs::create_dir_all(parent).map_err(|_| Error::Unwritable)?;
        let fd = open(
            self.path.with_added_extension("lock"),
            OFlags::RDWR | OFlags::CREATE | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
            Mode::RUSR | Mode::WUSR,
        )
        .map_err(|_| Error::Unwritable)?;
        let lock = fs::File::from(fd);
        let meta = lock.metadata().map_err(|_| Error::Unwritable)?;
        if !meta.is_file() || meta.nlink() != 1 {
            return Err(Error::Unwritable);
        }
        lock.try_lock().map_err(|_| Error::Unwritable)?;
        let mut rows = self.ssh_document()?;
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
mod tests {
    use super::*;
    #[test]
    fn agent_tunnel_survives_reopen_and_rejects_stale_edits_and_other_auth() {
        let dir = tempfile::tempdir().unwrap();
        let store = super::super::tests::store(dir.path());
        let fields = NativeSshAgentFields {
            name: "First".into(),
            host: "localhost".into(),
            port: 22,
            username: "fixture".into(),
        };
        store.save_ssh_agent(None, fields.clone()).unwrap();
        let id = store.summaries().unwrap().remove(0).id;
        let reopened = super::super::tests::store(dir.path());
        let saved = reopened.ssh_agent(&id).unwrap();
        assert_eq!(saved.fields, fields);
        let edited = NativeSshAgentFields {
            name: "Updated".into(),
            ..fields.clone()
        };
        reopened
            .save_ssh_agent(Some(&saved), edited.clone())
            .unwrap();
        let snapshot = fs::read(&store.path).unwrap();
        assert!(store.save_ssh_agent(Some(&saved), fields).is_err());
        assert_eq!(fs::read(&store.path).unwrap(), snapshot);
        assert_eq!(store.ssh_agent(&id).unwrap().fields, edited);
        let mut rows: Vec<Value> = serde_json::from_slice(&snapshot).unwrap();
        rows[0]["ssh"]["authMethod"] = "password".into();
        fs::write(&store.path, serde_json::to_vec(&rows).unwrap()).unwrap();
        assert!(store.ssh_agent(&id).is_err());
    }
}
