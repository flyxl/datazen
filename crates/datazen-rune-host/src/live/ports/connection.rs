use super::*;
use datazen_ui_api::ports::TunnelPort;

impl datazen_ui_api::ports::ConnectionPort for LiveAdapter {
    fn native_connection_reference_preview(
        &self,
        connection_id: &str,
    ) -> Option<datazen_ui_api::native_reference_preview::Preview> {
        self.read_native_reference_preview(connection_id)
    }

    fn supports_native_saved_delete(&self) -> bool {
        self.saved_delete_supported
    }

    fn native_connected_saved_delete_owner(
        &self,
    ) -> Option<datazen_ui_api::native_sql_close::Owner> {
        if self.sql_close.is_some() || self.connected_delete_closing {
            return None;
        }
        let live = self
            .session
            .lock()
            .ok()
            .and_then(|session| saved_delete_owner(&session))?;
        let advertised = self.connected_delete_owner.lock().ok()?;
        (advertised.as_ref() == Some(&live)).then_some(live)
    }

    fn begin_native_saved_delete(
        &mut self,
        request: datazen_ui_api::native_saved_delete::Request,
    ) -> Result<(), datazen_ui_api::native_saved_delete::Outcome> {
        use datazen_ui_api::native_saved_delete::Outcome;
        if !self.saved_delete_supported || self.saved_delete_reply.is_some() {
            return Err(Outcome::Unavailable);
        }
        use datazen_ui_api::native_saved_delete::Request;
        let closing = matches!(&request, Request::ConfirmConnected { .. });
        if let Request::PrepareConnected { live, .. } | Request::ConfirmConnected { live, .. } =
            &request
        {
            if !cfg!(unix)
                || !self.query_stops.is_empty()
                || self.native_connected_saved_delete_owner().as_ref() != Some(live)
            {
                return Err(Outcome::Stale);
            }
        }
        let owner = request.owner();
        let (reply, receive) = std::sync::mpsc::channel();
        self.jobs
            .lock()
            .map_err(|_| Outcome::Unavailable)?
            .send(HostJob::SavedDelete(request, reply))
            .map_err(|_| Outcome::Unavailable)?;
        self.saved_delete_reply = Some((owner, receive));
        self.connected_delete_closing = closing;
        Ok(())
    }

    fn poll_native_saved_delete(
        &mut self,
    ) -> Option<datazen_ui_api::native_saved_delete::Delivery> {
        use datazen_ui_api::native_saved_delete::{Delivery, Outcome};
        use std::sync::mpsc::TryRecvError;
        let (owner, receive) = self.saved_delete_reply.as_ref()?;
        let owner = *owner;
        let outcome = match receive.try_recv() {
            Ok(outcome) => outcome,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Outcome::Unavailable,
        };
        self.saved_delete_reply = None;
        self.connected_delete_closing = false;
        Some(Delivery { owner, outcome })
    }

    fn cancel_native_saved_delete(&mut self, owner: datazen_ui_api::native_saved_delete::Owner) {
        if let Ok(sender) = self.jobs.lock() {
            let _ = sender.send(HostJob::CancelSavedDelete(owner));
        }
    }

    #[cfg(unix)]
    fn supports_native_saved_object_filter(&self) -> bool {
        self.saved_delete_supported
    }

    #[cfg(unix)]
    fn native_saved_object_filter_attachment(
        &self,
    ) -> Option<datazen_ui_api::native_saved_object_filter::Attachment> {
        let live = self.session.try_lock().ok()?;
        Some(datazen_ui_api::native_saved_object_filter::Attachment {
            session: object_filter_session(&live)?,
            prefs: live.object_filter.clone()?,
            system_tables: live.table_targets.system_tables.clone(),
        })
    }

    #[cfg(unix)]
    fn begin_native_saved_object_filter(
        &mut self,
        request: datazen_ui_api::native_saved_object_filter::Request,
    ) -> Result<(), datazen_ui_api::native_saved_object_filter::Outcome> {
        use datazen_ui_api::native_saved_object_filter::{Outcome, Request};
        use std::sync::mpsc::TryRecvError;
        if !self.supports_native_saved_object_filter() {
            return Err(Outcome::Unavailable);
        }
        let (owner, target) = request.scope();
        let target = target.clone();
        if !matches!(&request, Request::Cancel { .. })
            && (self.saved_delete_reply.is_some()
                || self.sql_close.is_some()
                || !self.query_stops.is_empty())
        {
            return Err(Outcome::Busy);
        }
        if let Some((previous, _, non_write, receive)) = self.saved_object_filter_reply.as_ref() {
            // The owner that starts a new Load may retire a completed old
            // non-write reply, never a pending request or accepted Save.
            if !matches!(&request, Request::Load { .. })
                || !*non_write
                || !owner.supersedes(*previous)
                || matches!(receive.try_recv(), Err(TryRecvError::Empty))
            {
                return Err(Outcome::Busy);
            }
            self.saved_object_filter_reply = None;
        }
        let non_write = !matches!(&request, Request::Save { .. });
        let (reply, receive) = std::sync::mpsc::channel();
        self.jobs
            .try_lock()
            .map_err(|_| Outcome::Unavailable)?
            .send(HostJob::SavedObjectFilter(request, reply))
            .map_err(|_| Outcome::Unavailable)?;
        self.saved_object_filter_reply = Some((owner, target, non_write, receive));
        Ok(())
    }

    #[cfg(unix)]
    fn poll_native_saved_object_filter(
        &mut self,
    ) -> Option<datazen_ui_api::native_saved_object_filter::Delivery> {
        use datazen_ui_api::native_saved_object_filter::{Delivery, Outcome};
        use std::sync::mpsc::TryRecvError;
        let (_, _, _, receive) = self.saved_object_filter_reply.as_ref()?;
        let outcome = match receive.try_recv() {
            Ok(outcome) => outcome,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Outcome::Unavailable,
        };
        let (owner, target, _, _) = self.saved_object_filter_reply.take()?;
        Some(Delivery {
            owner,
            target,
            outcome,
        })
    }

    fn supports_native_connection_import(&self) -> bool {
        self.rename_repository.is_some()
    }

    fn detect_native_connection_import_path(&self, client: &str) -> Option<(String, bool)> {
        connection_share_import::detect(client)
    }

    fn begin_native_connection_import(
        &mut self,
        request: datazen_ui_api::native_connection_import::Request,
    ) -> Result<(), datazen_ui_api::native_connection_import::Failure> {
        let repository = self
            .rename_repository
            .clone()
            .ok_or(datazen_ui_api::native_connection_import::Failure::Unavailable)?;
        self.connection_share_import
            .begin(&self.sync_runtime, repository, request)
    }

    fn poll_native_connection_import(
        &mut self,
    ) -> Option<datazen_ui_api::native_connection_import::Delivery> {
        self.connection_share_import.poll()
    }

    fn supports_native_connection_export(&self) -> bool {
        true
    }

    fn begin_native_connection_export(
        &mut self,
        request: datazen_ui_api::native_connection_export::Request,
    ) -> Result<(), datazen_ui_api::native_connection_export::Failure> {
        self.connection_share_export
            .begin(&self.sync_runtime, Arc::clone(&self.service), request)
    }

    fn poll_native_connection_export(
        &mut self,
    ) -> Option<datazen_ui_api::native_connection_export::Delivery> {
        self.connection_share_export.poll()
    }

    fn native_navigator_objects_attachment(
        &self,
    ) -> Option<datazen_ui_api::native_navigator_objects::Attachment> {
        let session = self.session.lock().ok()?;
        navigator_objects::attachment(&session)
    }

    fn begin_native_navigator_objects(
        &mut self,
        request: datazen_ui_api::native_navigator_objects::Request,
    ) -> Result<datazen_ui_api::native_navigator_objects::Pending, String> {
        if self.native_navigator_objects_attachment().as_ref() != Some(&request.attachment) {
            return Err("The connection changed before the Navigator request could run.".into());
        }
        let (sender, receiver) = std::sync::mpsc::channel();
        self.jobs
            .get_mut()
            .map_err(|_| navigator_objects::UNAVAILABLE.to_owned())?
            .send(HostJob::NavigatorObjects(request, sender))
            .map_err(|_| navigator_objects::UNAVAILABLE.to_owned())?;
        Ok(receiver)
    }

    fn native_connection_folders(
        &self,
    ) -> Option<&dyn datazen_ui_api::native_connection_folders::NativeConnectionFolders> {
        self.folders
            .as_ref()
            .map(|p| p as &dyn datazen_ui_api::native_connection_folders::NativeConnectionFolders)
    }

    fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
        let scope = crate::host_connection_scope();
        let configs = futures_executor::block_on(self.service.list_redacted(&scope))
            .map_err(|e| e.to_string())?;
        Ok(configs
            .into_iter()
            .map(|config| ConnectionProfile {
                id: config.id,
                name: config.name,
                engine: config.database_type,
                host: config.host,
            })
            .collect())
    }

    fn available_engines(&self) -> Vec<String> {
        // E4: the registry's admission is the engine whitelist — linked
        // means offered, and the form deserves the same list the binary
        // declares.
        self.registry.available_types()
    }

    fn default_connection_port(&self, engine: &str) -> Option<u16> {
        self.drivers.port(engine)
    }

    fn connection_uses_file_path(&self, engine: &str) -> bool {
        self.drivers.file(engine)
    }

    fn supports_connection_edit(&self) -> bool {
        self.rename_repository.is_some()
    }

    fn begin_saved_connection_edit(
        &mut self,
        id: &str,
    ) -> Result<
        (
            ConnectionDraft,
            datazen_ui_api::SavedConnectionOptions,
            String,
        ),
        String,
    > {
        self.edit_review = None;
        let (draft, options, stamp) = self
            .rename_repository
            .as_ref()
            .ok_or_else(|| "Connection editing is unavailable.".to_owned())?
            .begin_connection_edit(id)
            .map_err(|error| error.to_string())?;
        let token = uuid::Uuid::new_v4().to_string();
        self.edit_review = Some((id.to_owned(), token.clone(), stamp));
        Ok((draft, options, token))
    }

    fn cancel_saved_connection_edit(&mut self, id: &str, token: &str) {
        crate::store::connection_rename::revoke_review(&mut self.edit_review, id, token);
    }

    fn save_saved_connection_edit(
        &mut self,
        id: &str,
        token: &str,
        draft: &ConnectionDraft,
        options: &datazen_ui_api::SavedConnectionOptions,
    ) -> Result<(), String> {
        self.save_saved_connection_form(id, token, draft, options, None)
    }

    fn supports_connection_rename(&self) -> bool {
        self.rename_repository.is_some()
    }

    fn begin_saved_connection_rename(&mut self, id: &str) -> Result<(String, String), String> {
        self.rename_review = None;
        let (name, stamp) = self
            .rename_repository
            .as_ref()
            .ok_or_else(|| "Connection Rename is unavailable.".to_owned())?
            .begin_connection_rename(id)
            .map_err(|error| error.to_string())?;
        let token = uuid::Uuid::new_v4().to_string();
        self.rename_review = Some((id.to_owned(), token.clone(), stamp));
        Ok((name, token))
    }

    fn cancel_saved_connection_rename(&mut self, id: &str, token: &str) {
        crate::store::connection_rename::revoke_review(&mut self.rename_review, id, token);
    }

    fn rename_saved_connection(&mut self, id: &str, token: &str, name: &str) -> Result<(), String> {
        let (_, _, stamp) = self
            .rename_review
            .as_ref()
            .filter(|(target, current, _)| target == id && current == token)
            .ok_or_else(|| "The Rename request is no longer current.".to_owned())?;
        use crate::store::connection_rename::RenameError;
        let result = self
            .rename_repository
            .as_ref()
            .ok_or_else(|| "Connection Rename is unavailable.".to_owned())?
            .rename_connection(id, *stamp, name);
        match result {
            Ok(changed) => {
                if changed {
                    self.cancel_saved_connection_rename(id, token);
                }
                Ok(())
            }
            Err(RenameError::Rejected) => {
                self.cancel_saved_connection_rename(id, token);
                Err("The saved connection changed or is unavailable.".into())
            }
            Err(RenameError::InvalidName) => Err("Enter a valid connection name.".into()),
            Err(RenameError::Store(error)) => Err(error.to_string()),
        }
    }

    fn save_connection(&mut self, draft: &ConnectionDraft) -> Result<(), String> {
        self.save_connection_with_options(draft, None, None, None)
    }

    fn save_connection_with_tunnel_preset(
        &mut self,
        draft: &ConnectionDraft,
        preset: &str,
    ) -> Result<(), String> {
        self.save_connection_with_options(draft, None, Some(preset), None)
    }

    fn save_connection_with_inline_tunnel(
        &mut self,
        draft: &ConnectionDraft,
        edited: Option<(&str, &str, &datazen_ui_api::SavedConnectionOptions)>,
        tunnel: datazen_ui_api::NativeInlineTunnel,
    ) -> Result<(), String> {
        match edited {
            Some((id, token, options)) => {
                self.save_saved_connection_form(id, token, draft, options, Some(tunnel))
            }
            None => self.save_connection_with_options(draft, None, None, Some(tunnel)),
        }
    }

    fn begin_inline_connection_probe(
        &mut self,
        request_id: u64,
        draft: &ConnectionDraft,
        edited: Option<(&str, &str, &datazen_ui_api::SavedConnectionOptions)>,
        tunnel: datazen_ui_api::NativeInlineTunnel,
    ) -> Result<(), ConnectionProbeError> {
        use ConnectionProbeError as Error;
        if !self.supports_native_ssh_connection(draft.engine.trim()) {
            return Err(Error::TunnelUnavailable);
        }
        let mut config = match edited {
            Some((id, _, options)) => {
                let mut config =
                    saved_connection_draft_record(draft, id.to_owned(), &options.port, 6, false)?;
                crate::store::connection_edit::apply_saved_options(&mut config, options);
                config
            }
            None => probe_draft(draft, "native-inline-tunnel-probe".into(), true)?,
        };
        inline_tunnel::apply(&mut config, tunnel);
        if let Some((id, token, _)) = edited {
            let (_, _, stamp) = self
                .edit_review
                .as_ref()
                .filter(|(owner, current, _)| owner == id && current == token)
                .ok_or(Error::Unavailable)?;
            config = self
                .rename_repository
                .as_ref()
                .ok_or(Error::Unavailable)?
                .connection_edit_probe(*stamp, config)?;
        }
        self.enqueue_connection_probe(request_id, config)
    }

    fn begin_tunneled_connection_probe(
        &mut self,
        request_id: u64,
        draft: &ConnectionDraft,
        preset: &str,
    ) -> Result<(), ConnectionProbeError> {
        let mut config = probe_draft(
            draft,
            "native-tunnel-probe".into(),
            self.default_connection_port(draft.engine.trim()).is_some(),
        )?;
        let (_lock, kind) = self
            .lock_connection_tunnel_preset(preset, &config)
            .map_err(|_| ConnectionProbeError::TunnelUnavailable)?;
        config.tunnel_id = Some(preset.to_owned());
        config.tunnel_kind = Some(kind);
        self.enqueue_connection_probe(request_id, config)
    }

    fn begin_connection_probe(
        &mut self,
        request_id: u64,
        draft: &ConnectionDraft,
    ) -> Result<(), ConnectionProbeError> {
        let config = probe_draft(
            draft,
            "native-connection-probe".into(),
            self.default_connection_port(draft.engine.trim()).is_some(),
        )?;
        self.enqueue_connection_probe(request_id, config)
    }

    fn begin_saved_connection_probe(
        &mut self,
        request_id: u64,
        id: &str,
        token: &str,
        draft: &ConnectionDraft,
        options: &datazen_ui_api::SavedConnectionOptions,
    ) -> Result<(), ConnectionProbeError> {
        let (_, _, stamp) = self
            .edit_review
            .as_ref()
            .filter(|(owner, current, _)| owner == id && current == token)
            .ok_or(ConnectionProbeError::Unavailable)?;
        if datazen_driver_api::driver_is_key_value(&draft.engine)
            || self.default_connection_port(draft.engine.trim()).is_none()
        {
            return Err(ConnectionProbeError::Unavailable);
        }
        let mut fields =
            saved_connection_draft_record(draft, id.to_owned(), &options.port, 4, false)?;
        let catalog_lock = options
            .tunnel_preset
            .as_deref()
            .map(|preset| self.lock_connection_tunnel_preset(preset, &fields))
            .transpose()
            .map_err(|_| ConnectionProbeError::TunnelUnavailable)?;
        crate::store::connection_edit::apply_saved_options(&mut fields, options);
        fields.tunnel_kind = catalog_lock.as_ref().map(|(_, kind)| *kind);
        let config = self
            .rename_repository
            .as_ref()
            .ok_or(ConnectionProbeError::Unavailable)?
            .connection_edit_probe(*stamp, fields)?;
        self.enqueue_connection_probe(request_id, config)
    }

    fn begin_kv_probe(
        &mut self,
        epoch: u64,
        draft: &ConnectionDraft,
        options: &datazen_ui_api::native_kv::KvConnectionOptions,
    ) -> Result<(), KvProbeError> {
        let engine = draft.engine.trim();
        if !datazen_driver_api::driver_is_key_value(engine)
            || !self.registry.available_types().iter().any(|e| e == engine)
        {
            return Err(KvProbeError::NotLinked);
        }
        let mut config = connection_draft_record(draft, format!("native-{engine}-probe"), 4, false)
            .map_err(|_| KvProbeError::Failed)?;
        native_kv::apply_connection_options(&mut config, options)
            .map_err(|_| KvProbeError::Failed)?;
        self.jobs
            .lock()
            .map_err(|_| KvProbeError::Unavailable)?
            .send(HostJob::ProbeKv { epoch, config })
            .map_err(|_| KvProbeError::Unavailable)
    }

    fn save_kv_connection(
        &mut self,
        draft: &ConnectionDraft,
        options: &datazen_ui_api::native_kv::KvConnectionOptions,
    ) -> Result<(), String> {
        self.save_connection_with_options(draft, Some(options), None, None)
    }

    fn parse_connections_import(
        &mut self,
        path: &str,
        password: &str,
    ) -> Result<ImportPreview, String> {
        // T7: the host is the side with filesystem rights; the file's bytes
        // never cross the adapter boundary, the preview and its handle do.
        // The password serves the encrypted formats; an empty one is the
        // shared layer's None.
        let bytes = std::fs::read(path).map_err(|error| format!("read {}: {error}", path))?;
        let password = password.trim();
        let parsed = datazen::connection_import::parse_import_file(
            std::path::Path::new(path),
            &bytes,
            (!password.is_empty()).then_some(password),
        )
        .map_err(|error| error.to_string())?;
        let format = datazen::connection_import::format_label(parsed.format).to_owned();
        let connections: Vec<ImportedConnectionSpec> = parsed
            .connections
            .iter()
            .map(|config| ImportedConnectionSpec {
                name: config.name.clone(),
                engine: config.database_type.to_string(),
                address: config
                    .host
                    .clone()
                    .map(|host| match config.port {
                        Some(port) => format!("{host}:{port}"),
                        None => host,
                    })
                    .or_else(|| config.database.clone())
                    .unwrap_or_default(),
            })
            .collect();
        let handle = self
            .import_next_handle
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        self.import_stash
            .lock()
            .expect("the import stash lock")
            .insert(handle, parsed.connections);
        Ok(ImportPreview {
            handle,
            format,
            connections,
            skipped: parsed.skipped,
        })
    }

    fn confirm_import(&mut self, handle: u64) -> Result<u32, String> {
        // T7: names already in the store are skipped — an import twice never
        // duplicates.
        let configs = self
            .import_stash
            .lock()
            .expect("the import stash lock")
            .remove(&handle)
            .ok_or_else(|| format!("no parsed import {handle}"))?;
        let scope = crate::host_connection_scope();
        // The dedup needs names only; the two repository calls are
        // memory-speed (the store's file is loaded), so the blocking poll
        // needs no runtime of its own (E3).
        let existing: std::collections::HashSet<String> =
            futures_executor::block_on(self.service.list_plain(&scope))
                .map_err(|error| error.to_string())?
                .into_iter()
                .map(|config| config.name)
                .collect();
        let mut landed = 0u32;
        for config in configs {
            if existing.contains(&config.name) {
                continue;
            }
            futures_executor::block_on(self.service.save(&scope, config))
                .map_err(|error| error.to_string())?;
            landed += 1;
        }
        Ok(landed)
    }
}
