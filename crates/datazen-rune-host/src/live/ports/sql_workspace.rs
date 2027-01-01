use super::*;
use datazen_ui_api::ports::PreferencesPort;

impl datazen_ui_api::ports::SqlWorkspacePort for LiveAdapter {
    fn read_dropped_sql(
        &self,
        path: PathBuf,
    ) -> Result<std::sync::mpsc::Receiver<Result<String, String>>, String> {
        crate::dropped_sql::read(path)
    }

    fn workspace_sql_file_target(
        &self,
        database: &str,
    ) -> Option<datazen_ui_api::WorkspaceSqlFileTarget> {
        if self.read_native_safe_mode().unwrap_or(true)
            || self.sql_close.is_some()
            || self.connected_delete_closing
        {
            return None;
        }
        let session = self.session.lock().ok()?;
        if session.read_only || !session.workspace_sql_file_services.contains_key(database) {
            return None;
        }
        let owner = QueuedSqlAdmission::snapshot(&session)?;
        let attachment =
            QueuedSqlAdmission::ExactSql(Some(owner)).attachment_digest(b"workspace-sql-file")?;
        Some(datazen_ui_api::WorkspaceSqlFileTarget {
            profile_revision: self.profiles.revision_of(session.connection.as_deref()?),
            connection_id: session.connection.clone()?,
            database: database.to_owned(),
            attachment,
        })
    }

    fn open_workspace_sql_file_port(
        &self,
        target: &datazen_ui_api::WorkspaceSqlFileTarget,
        connection_name: &str,
    ) -> Result<(Box<dyn DesktopAdapter>, datazen_ui_api::BackupWindowSession), String> {
        let changed = || "The SQL file target changed or is unavailable.".to_owned();
        if self.workspace_sql_file_target(&target.database).as_ref() != Some(target) {
            return Err(changed());
        }
        let host = live_restore::RestoreHost {
            service: self.service.clone(),
            profiles: self.profiles.clone(),
            runtime: self.runtime.clone(),
            registry: self.registry.clone(),
            directory: self.data_dir.clone(),
        };
        let review =
            futures_executor::block_on(host.review(&target.connection_id, &target.database))?;
        let service_key_matches = self.session.lock().is_ok_and(|session| {
            session
                .workspace_sql_file_services
                .get(&target.database)
                .map(String::as_str)
                == Some(review.service_key())
        });
        if !service_key_matches
            || self.workspace_sql_file_target(&target.database).as_ref() != Some(target)
        {
            return Err(changed());
        }
        let session = datazen_ui_api::BackupWindowSession {
            connection_id: target.connection_id.clone(),
            connection_name: connection_name.to_owned(),
            databases: vec![target.database.clone()],
            database: target.database.clone(),
            identity: target.attachment.clone(),
        };
        let port = live_backup_window_port::BackupPort::new(
            Vec::new(),
            Vec::new(),
            self.service.clone(),
            self.registry.clone(),
            self.host_jobs.clone(),
        )
        .with_restore(host)
        .with_reviewed_workspace_target(session.clone(), review);
        Ok((Box::new(port), session))
    }

    fn supports_native_sql_close(&self) -> bool {
        true
    }

    fn native_sql_close_owner(&self) -> Option<datazen_ui_api::native_sql_close::Owner> {
        if self.sql_close.is_some() || self.connected_delete_closing {
            return None;
        }
        let session = self.session.lock().ok()?;
        file_close_owner(&session)
    }

    fn begin_native_sql_close(
        &mut self,
        request: datazen_ui_api::native_sql_close::Request,
    ) -> Result<(), datazen_ui_api::native_sql_close::Outcome> {
        use datazen_ui_api::native_sql_close::Outcome;
        if self.sql_close.is_some() || self.connected_delete_closing || !self.query_stops.is_empty()
        {
            return Err(Outcome::Busy);
        }
        if request.request_id == 0 {
            return Err(Outcome::Unavailable);
        }
        if self.native_sql_close_owner().as_ref() != Some(&request.owner) {
            return Err(Outcome::Stale);
        }
        let (reply, receive) = std::sync::mpsc::channel();
        self.jobs
            .lock()
            .map_err(|_| Outcome::Unavailable)?
            .send(HostJob::CloseSql {
                request: request.clone(),
                reply,
            })
            .map_err(|_| Outcome::Unavailable)?;
        self.sql_close = Some((request, receive));
        Ok(())
    }

    fn poll_native_sql_close(&mut self) -> Option<datazen_ui_api::native_sql_close::Delivery> {
        use datazen_ui_api::native_sql_close::{Delivery, Outcome};
        use std::sync::mpsc::TryRecvError;
        let (_, receive) = self.sql_close.as_ref()?;
        let outcome = match receive.try_recv() {
            Ok(outcome) => outcome,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Outcome::Unavailable,
        };
        let (request, _) = self.sql_close.take()?;
        Some(Delivery { request, outcome })
    }

    fn supports_global_query_history(&self) -> bool {
        true
    }

    fn supports_history_sql_export(&self) -> bool {
        true
    }

    #[cfg(unix)]
    fn supports_native_legacy_snippets(&self) -> bool {
        true
    }

    #[cfg(unix)]
    fn begin_native_legacy_snippets(
        &mut self,
        owner: datazen_ui_api::native_legacy_snippets::Owner,
        request: datazen_ui_api::native_legacy_snippets::Request,
    ) -> Result<(), datazen_ui_api::native_legacy_snippets::Error> {
        use datazen_ui_api::native_legacy_snippets::Error;
        if self.legacy_snippet_reply.is_some() {
            return Err(Error::Busy);
        }
        request.validate()?;
        let (reply, receive) = std::sync::mpsc::channel();
        self.jobs
            .try_lock()
            .map_err(|error| match error {
                std::sync::TryLockError::WouldBlock => Error::Busy,
                std::sync::TryLockError::Poisoned(_) => Error::Unavailable,
            })?
            .send(HostJob::LegacySnippets(request, reply))
            .map_err(|_| Error::Unavailable)?;
        self.legacy_snippet_reply = Some((owner, receive));
        Ok(())
    }

    #[cfg(unix)]
    fn poll_native_legacy_snippets(
        &mut self,
    ) -> Option<datazen_ui_api::native_legacy_snippets::Delivery> {
        use datazen_ui_api::native_legacy_snippets::{Delivery, Error};
        use std::sync::mpsc::TryRecvError;
        let (_, receive) = self.legacy_snippet_reply.as_ref()?;
        let result = match receive.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Err(Error::Unavailable),
        };
        let (owner, _) = self.legacy_snippet_reply.take()?;
        Some(Delivery { owner, result })
    }

    fn snippets(&self) -> Result<Vec<Snippet>, String> {
        // T3: the snippets' file store — the same vocabulary the memory
        // port serves in the demo process.
        Ok(self.snippets.list())
    }

    fn snippets_snapshot(&self) -> Result<std::sync::Arc<Vec<Snippet>>, String> {
        Ok(self.snippets.snapshot())
    }

    fn save_snippet(&mut self, name: &str, sql: &str) -> Result<(), String> {
        self.snippets.save(name, sql)
    }

    fn update_snippet(&mut self, name: &str, sql: &str) -> Result<(), String> {
        self.snippets.update(name, sql)
    }

    fn delete_snippet(&mut self, name: &str) -> Result<(), String> {
        self.snippets.delete(name)
    }

    fn supports_native_toolbar_favorites(&self) -> bool {
        cfg!(target_os = "linux")
    }

    fn native_toolbar_favorites_owner(&self) -> Option<datazen_ui_api::ToolbarFavoritesOwner> {
        #[cfg(target_os = "linux")]
        {
            crate::live::toolbar_archive::favorites_owner(&self.session)
        }
        #[cfg(not(target_os = "linux"))]
        {
            None
        }
    }

    fn favorites(&self) -> Result<Vec<FavoriteSpec>, String> {
        // T6: the favorites root is the store.
        Ok(self.favorites.list())
    }

    fn favorites_root(&self) -> Option<String> {
        Some(self.favorites.root().display().to_string())
    }

    fn save_favorite(
        &mut self,
        connection: &str,
        title: &str,
        sql: &str,
    ) -> Result<String, String> {
        self.favorites.add(connection, title, sql)
    }

    fn rename_favorite(&mut self, id: &str, title: &str) -> Result<(), String> {
        self.favorites.rename(id, title)
    }

    fn delete_favorite(&mut self, id: &str) -> Result<(), String> {
        self.favorites.delete(id)
    }

    #[cfg(unix)]
    fn supports_native_query_retention(&self) -> bool {
        // This adapter always constructs the Unix repository and actor. An
        // unreadable history or a failed actor is a typed error, not fallback.
        true
    }

    #[cfg(unix)]
    fn begin_native_query_retention(
        &mut self,
        owner: datazen_ui_api::native_query_retention::Owner,
        request: datazen_ui_api::native_query_retention::Request,
    ) -> Result<(), datazen_ui_api::native_query_retention::Error> {
        use datazen_ui_api::native_query_retention::{Error, Request, Surface};
        if !self.supports_native_query_retention()
            || (owner.surface == Surface::GlobalHistory
                && !self.supports_global_query_history_clear())
        {
            return Err(Error::Unsupported);
        }
        let cancel_pending_review = matches!(&request, Request::Cancel { nonce: None });
        match &self.query_retention_reply {
            Some((live, true, _)) if owner == *live && cancel_pending_review => {}
            Some(_) => return Err(Error::Busy),
            None if cancel_pending_review => return Err(Error::Stale),
            None => {}
        }
        let review = matches!(&request, Request::Review { .. });
        let (send, receive) = std::sync::mpsc::channel();
        enqueue_query_retention(&self.jobs, owner, request, send)?;
        self.query_retention_reply = Some((owner, review, receive));
        Ok(())
    }

    #[cfg(unix)]
    fn supports_global_query_history_clear(&self) -> bool {
        self.supports_global_query_history()
    }

    #[cfg(unix)]
    fn poll_native_query_retention(
        &mut self,
        surface: datazen_ui_api::native_query_retention::Surface,
    ) -> Option<datazen_ui_api::native_query_retention::Delivery> {
        use datazen_ui_api::native_query_retention::{Delivery, Error};
        use std::sync::mpsc::TryRecvError;
        let (owner, _, receive) = self.query_retention_reply.as_ref()?;
        if owner.surface != surface {
            return None;
        }
        let result = match receive.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Err(Error::Unavailable),
        };
        let owner = *owner;
        self.query_retention_reply = None;
        Some(Delivery { owner, result })
    }
}
