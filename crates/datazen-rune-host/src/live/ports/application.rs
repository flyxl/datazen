use super::*;

impl datazen_ui_api::ports::ApplicationPort for LiveAdapter {
    fn discard_native_app_archive_key_backup(&mut self) {
        self.profile_archive.discard_key_backup();
    }

    fn supports_native_app_archive(&self) -> bool {
        self.profile_archive.available()
    }

    fn begin_native_app_archive(
        &mut self,
        request: datazen_ui_api::native_app_archive::Request,
    ) -> Result<(), datazen_ui_api::native_app_archive::Failure> {
        self.profile_archive.begin(request)
    }

    fn poll_native_app_archive(
        &mut self,
    ) -> Option<
        Result<
            datazen_ui_api::native_app_archive::Outcome,
            datazen_ui_api::native_app_archive::Failure,
        >,
    > {
        self.profile_archive.poll()
    }

    fn take_native_app_archive_restore(
        &mut self,
    ) -> Option<Result<(), datazen_ui_api::native_app_archive::Failure>> {
        self.profile_archive.take_startup()
    }

    fn native_app_version(&self) -> Option<String> {
        // The release guard checks this canonical version against tauri.conf.json.
        // CARGO_PKG_VERSION here belongs to the Rune host crate, not the app.
        #[derive(serde::Deserialize)]
        struct Release {
            version: String,
        }
        let release: Release =
            serde_json::from_str(include_str!("../../../../../package.json")).ok()?;
        (!release.version.trim().is_empty()).then_some(release.version)
    }

    #[cfg(target_os = "macos")]
    fn supports_native_log_directory(&self) -> bool {
        crate::logging::revealable_log_dir(&self.data_dir).is_some()
    }

    #[cfg(target_os = "macos")]
    fn open_native_log_directory(&self) -> Result<(), String> {
        let path = crate::logging::revealable_log_dir(&self.data_dir)
            .ok_or_else(|| "The log directory is unavailable.".to_owned())?;
        open::that_detached(path).map_err(|_| "Could not open the log directory.".to_owned())
    }

    fn read_native_logging_level(&self) -> Option<Result<datazen_ui_api::types::LogLevel, ()>> {
        Some(
            crate::settings::read_log_document(&self.data_dir)
                .map(|document| crate::settings::log_level(&document)),
        )
    }

    #[cfg(target_os = "macos")]
    fn read_native_log_path(&self) -> Option<Result<datazen_ui_api::NativeLogPath, ()>> {
        Some(
            crate::settings::read_log_document(&self.data_dir).and_then(|document| {
                let default = crate::logging::default_log_dir(&self.data_dir).ok_or(())?;
                Ok(datazen_ui_api::NativeLogPath {
                    configured: crate::settings::log_path(&document).to_owned(),
                    default: default.to_string_lossy().into_owned(),
                })
            }),
        )
    }

    #[cfg(target_os = "linux")]
    fn read_native_startup_diagnostics(
        &self,
    ) -> Option<datazen_ui_api::NativeStartupDiagnosticsStatus> {
        use datazen_ui_api::NativeStartupDiagnosticsStatus as Status;
        Some(
            self.startup_diagnostics
                .as_ref()
                .map_or(Status::Unavailable, StartupDiagnosticsPort::read),
        )
    }

    #[cfg(target_os = "linux")]
    fn set_native_startup_diagnostics(
        &mut self,
        token: &str,
        enabled: bool,
    ) -> datazen_ui_api::NativeStartupDiagnosticsWrite {
        use datazen_ui_api::NativeStartupDiagnosticsWrite as Outcome;
        self.startup_diagnostics
            .as_mut()
            .map_or(Outcome::Unavailable, |port| port.save(token, enabled))
    }

    #[cfg(target_os = "linux")]
    fn invalidate_native_startup_diagnostics(&mut self) {
        if let Some(port) = self.startup_diagnostics.as_mut() {
            port.invalidate();
        }
    }

    fn native_log_level(&self) -> Option<datazen_ui_api::types::LogLevel> {
        let document = self.settings_document.lock().ok()?;
        Some(crate::settings::log_level(&document))
    }

    fn set_native_log_level(
        &mut self,
        level: datazen_ui_api::types::LogLevel,
    ) -> Result<(), String> {
        const FAILURE: &str = "Could not save the native log level; the previous setting was kept.";
        let mut cache = self
            .settings_document
            .lock()
            .map_err(|_| FAILURE.to_owned())?;
        let repository = crate::settings::FileSettingsRepository::open(
            &crate::settings::settings_path(&self.data_dir),
        );
        let stored = repository
            .update_strict(|object| {
                object.insert("logLevel".to_owned(), serde_json::json!(level.as_str()));
                Ok(())
            })
            .map_err(|_| FAILURE.to_owned())?;
        *cache = stored;
        Ok(())
    }

    #[cfg(target_os = "macos")]
    fn set_native_log_path(&mut self, path: &str) -> Result<(), String> {
        const FAILURE: &str = "Could not save the native log path; the previous setting was kept.";
        if !path.is_empty() && crate::logging::custom_log_dir(path).is_none() {
            return Err(FAILURE.to_owned());
        }
        let mut cache = self
            .settings_document
            .lock()
            .map_err(|_| FAILURE.to_owned())?;
        let repository = crate::settings::FileSettingsRepository::open(
            &crate::settings::settings_path(&self.data_dir),
        );
        let stored = repository
            .update_strict(|object| {
                object.insert(
                    "logPath".to_owned(),
                    serde_json::Value::String(path.to_owned()),
                );
                Ok(())
            })
            .map_err(|_| FAILURE.to_owned())?;
        *cache = stored;
        Ok(())
    }

    fn native_context_directory(&self) -> Result<String, String> {
        let document = self
            .settings_document
            .lock()
            .map_err(|_| "The settings cache is unavailable.")?;
        let configured = document
            .get("contextDir")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default();
        let path = if configured.is_empty() {
            self.data_dir.join("contexts")
        } else {
            std::path::PathBuf::from(configured)
        };
        Ok(path.to_string_lossy().into_owned())
    }

    fn open_native_context_directory(&self) -> Result<(), String> {
        let path = self.native_context_directory()?;
        std::fs::create_dir_all(&path)
            .map_err(|_| "The context directory could not be opened.".to_owned())?;
        open::that(&path).map_err(|_| "The context directory could not be opened.".to_owned())
    }

    #[cfg(target_os = "linux")]
    fn supports_native_combined_retention(&self) -> bool {
        // This LiveAdapter always constructs both local stores and the
        // Combined worker on Linux. The worker checks both stores at review;
        // a startup storage/runtime failure remains typed Unavailable.
        true
    }

    #[cfg(target_os = "linux")]
    fn begin_native_combined_retention(
        &mut self,
        owner: datazen_ui_api::native_combined_retention::Owner,
        request: datazen_ui_api::native_combined_retention::Request,
    ) -> Result<(), datazen_ui_api::native_combined_retention::Error> {
        use datazen_ui_api::native_combined_retention::{Error, Request};
        if !self.supports_native_combined_retention() {
            return Err(Error::Unsupported);
        }
        let cancel_pending_review = matches!(&request, Request::Cancel { nonce: None });
        match &self.combined_retention_reply {
            Some((live, true, _)) if owner == *live && cancel_pending_review => {}
            Some(_) => return Err(Error::Busy),
            None if cancel_pending_review => return Err(Error::Stale),
            None => {}
        }
        let review = matches!(&request, Request::Review { .. });
        let (send, receive) = std::sync::mpsc::channel();
        enqueue_combined_retention(&self.jobs, owner, request, send)?;
        self.combined_retention_reply = Some((owner, review, receive));
        Ok(())
    }

    #[cfg(target_os = "linux")]
    fn poll_native_combined_retention(
        &mut self,
    ) -> Option<datazen_ui_api::native_combined_retention::Delivery> {
        use datazen_ui_api::native_combined_retention::{Delivery, Error};
        use std::sync::mpsc::TryRecvError;
        let (owner, _, receive) = self.combined_retention_reply.as_ref()?;
        let result = match receive.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Err(Error::Unavailable),
        };
        let owner = *owner;
        self.combined_retention_reply = None;
        Some(Delivery { owner, result })
    }
}
