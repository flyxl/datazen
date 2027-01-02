//! Live connection form save, probe, and saved-tunnel lock.
use super::*;

impl LiveAdapter {
    pub(super) fn lock_connection_tunnel_preset(
        &self,
        preset: &str,
        config: &datazen_driver_api::ConnectionConfig,
    ) -> Result<(std::fs::File, datazen_driver_api::TunnelKind), String> {
        if !self.supports_native_ssh_connection(&config.database_type) {
            return Err("This database driver does not support Native tunnel forwarding.".into());
        }
        self.tunnels.lock_preset(preset, config)
    }

    pub(super) fn save_saved_connection_form(
        &mut self,
        id: &str,
        token: &str,
        draft: &ConnectionDraft,
        options: &datazen_ui_api::SavedConnectionOptions,
        inline: Option<datazen_ui_api::NativeInlineTunnel>,
    ) -> Result<(), String> {
        let (_, _, stamp) = self
            .edit_review
            .as_ref()
            .filter(|(owner, current, _)| owner == id && current == token)
            .ok_or_else(|| "The connection edit is no longer current.".to_owned())?;
        if draft.name.trim().is_empty() || draft.name.chars().any(char::is_control) {
            return Err("Enter a valid connection name.".into());
        }
        let uses_file_path = self.connection_uses_file_path(&draft.engine);
        let mut fields =
            saved_connection_draft_record(draft, id.to_owned(), &options.port, 30, uses_file_path)
                .map_err(|error| match error {
                    ConnectionProbeError::MissingAddress if uses_file_path => {
                        "a database file path is required"
                    }
                    ConnectionProbeError::MissingAddress => "host is required",
                    _ => "the port must be between 1 and 65535",
                })?;
        let _catalog_lock = options
            .tunnel_preset
            .as_deref()
            .map(|preset| self.lock_connection_tunnel_preset(preset, &fields))
            .transpose()?;
        crate::store::connection_edit::apply_saved_options(&mut fields, options);
        fields.tunnel_kind = _catalog_lock.as_ref().map(|(_, kind)| *kind);
        if let Some(tunnel) = inline {
            if !self.supports_native_ssh_connection(draft.engine.trim()) {
                return Err("This database engine cannot use the tunnel.".into());
            }
            inline_tunnel::apply(&mut fields, tunnel);
        }
        self.rename_repository
            .as_ref()
            .ok_or_else(|| "Connection editing is unavailable.".to_owned())?
            .edit_connection(*stamp, fields, options.clear_saved_password)
            .map_err(|error| error.to_string())?;
        let queued = self.jobs.lock().is_ok_and(|jobs| {
            jobs.send(HostJob::RetireEditedConnection { id: id.to_owned() })
                .is_ok()
        });
        if !queued {
            tracing::warn!("The saved connection could not be queued for retirement");
        }
        self.cancel_saved_connection_edit(id, token);
        Ok(())
    }

    pub(super) fn save_connection_with_options(
        &mut self,
        draft: &ConnectionDraft,
        kv: Option<&datazen_ui_api::native_kv::KvConnectionOptions>,
        tunnel_preset: Option<&str>,
        inline: Option<datazen_ui_api::NativeInlineTunnel>,
    ) -> Result<(), String> {
        // E5: the form's six fields land as one config through the
        // connection use case. The store's save seals the password (T10)
        // before the file ever sees it; the engine must be one the host's
        // registry admitted — linked means offered, anything else is a
        // hard error by construction and gets its sentence here too.
        let engine = draft.engine.trim();
        let engines = self.registry.available_types();
        if !engines.iter().any(|linked| linked == engine) {
            return Err(format!(
                "the host links {} — '{engine}' is not among them",
                engines.join(", ")
            ));
        }
        let scope = crate::host_connection_scope();
        let existing = futures_executor::block_on(self.service.list_plain(&scope))
            .map_err(|error| error.to_string())?;
        let id = draft.available_id(existing.iter().map(|profile| profile.id.as_str()), || {
            "connection".into()
        });
        drop(existing);
        let mut config =
            connection_draft_record(draft, id, 30, self.connection_uses_file_path(engine))?;
        let _catalog_lock = tunnel_preset
            .map(|preset| self.lock_connection_tunnel_preset(preset, &config))
            .transpose()?;
        if let Some((preset, (_, kind))) = tunnel_preset.zip(_catalog_lock.as_ref()) {
            config.tunnel_id = Some(preset.to_owned());
            config.tunnel_kind = Some(*kind);
        }
        if let Some(tunnel) = inline {
            if !self.supports_native_ssh_connection(engine) {
                return Err("This database engine cannot use the tunnel.".into());
            }
            inline_tunnel::apply(&mut config, tunnel);
        }
        seed_new_profile_pool_default(&mut config, &self.data_dir);
        if let Some(options) = kv {
            native_kv::apply_connection_options(&mut config, options)?;
        }
        futures_executor::block_on(self.service.save(&scope, config))
            .map_err(|error| error.to_string())
    }
    pub(super) fn enqueue_connection_probe(
        &self,
        request_id: u64,
        config: datazen_driver_api::ConnectionConfig,
    ) -> Result<(), ConnectionProbeError> {
        self.jobs
            .lock()
            .map_err(|_| ConnectionProbeError::Unavailable)?
            .send(HostJob::ProbeConnection { request_id, config })
            .map_err(|_| ConnectionProbeError::Unavailable)
    }
}
