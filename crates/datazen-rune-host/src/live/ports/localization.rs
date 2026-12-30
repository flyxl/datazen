use super::*;

impl datazen_ui_api::ports::LocalizationPort for LiveAdapter {
    fn read_native_installed_language_packs(
        &self,
    ) -> Result<
        Vec<datazen_ui_api::NativeInstalledLanguagePack>,
        datazen_ui_api::NativeInstalledLanguagePacksError,
    > {
        crate::installed_language_packs::list(&self.data_dir)
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn supports_native_installed_language_samples(&self) -> bool {
        true
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn read_native_language_pack_messages(
        &self,
        code: &str,
    ) -> Result<
        datazen_ui_api::LanguagePackMessages,
        datazen_ui_api::NativeInstalledLanguagePacksError,
    > {
        crate::installed_language_packs::read_messages(&self.data_dir, code)
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn native_active_custom_language(&self) -> Option<Arc<datazen_ui_api::LanguagePackMessages>> {
        self.active_custom_language.clone()
    }

    #[cfg(all(target_os = "linux", feature = "native-settings-locale-entry-witness"))]
    fn begin_native_general_locale_entry(&mut self, generation: u64) -> bool {
        use native_locale_refresh::worker::GeneralOwner;

        let Some(worker) = self.general_locale_worker.as_mut() else {
            return false;
        };
        if let Some((_, old_owner, _)) = self.general_locale_request.take() {
            worker.leave(&old_owner);
        }
        let owner = GeneralOwner::new();
        let Some(request) = worker.request(&owner) else {
            return false;
        };
        self.general_locale_request = Some((generation, owner, request));
        true
    }

    #[cfg(all(target_os = "linux", feature = "native-settings-locale-entry-witness"))]
    fn poll_native_general_locale_entry(
        &mut self,
    ) -> Option<datazen_ui_api::NativeGeneralLocaleEntryDelivery> {
        use native_locale_refresh::worker::GeneralDelivery;

        let (generation, _, request) = self.general_locale_request.as_ref()?;
        let delivery = self.general_locale_worker.as_ref()?.take(request)?;
        let (builtin, custom) = match delivery {
            GeneralDelivery::Snapshot { builtin, custom } => (builtin, custom),
            GeneralDelivery::Retired { builtin } => (builtin, None),
        };
        Some(datazen_ui_api::NativeGeneralLocaleEntryDelivery {
            generation: *generation,
            builtin,
            custom,
        })
    }

    #[cfg(all(target_os = "linux", feature = "native-settings-locale-entry-witness"))]
    fn leave_native_general_locale_entry(&mut self, generation: u64) {
        if self
            .general_locale_request
            .as_ref()
            .is_some_and(|request| request.0 == generation)
        {
            if let Some((_, owner, _)) = self.general_locale_request.take() {
                if let Some(worker) = self.general_locale_worker.as_ref() {
                    worker.leave(&owner);
                }
            }
        }
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn select_native_custom_language(&mut self, code: Option<&str>) -> Result<(), String> {
        // Match removal: cache -> checked catalog (Linux, Some only) ->
        // strict settings writer. Never acquire the catalog from inside the
        // settings edit: removal calls that writer while holding the catalog.
        let repository = crate::settings::FileSettingsRepository::open(
            &crate::settings::settings_path(&self.data_dir),
        );
        let mut cache = self
            .settings_document
            .lock()
            .map_err(|_| "The settings cache is unavailable.".to_owned())?;
        let active = &mut self.active_custom_language;
        let mut commit = |next: Option<datazen_ui_api::LanguagePackMessages>| {
            let stored = repository
                .update_strict_if_changed(|object| {
                    if !object.contains_key("ui") && next.is_none() {
                        return Ok(false);
                    }
                    let ui = object
                        .entry("ui")
                        .or_insert_with(|| serde_json::json!({}))
                        .as_object_mut()
                        .ok_or("The UI settings are invalid.")?;
                    if let Some(pack) = next.as_ref() {
                        if ui
                            .get("nativeCustomLanguage")
                            .and_then(serde_json::Value::as_str)
                            == Some(pack.code.as_str())
                        {
                            return Ok(false);
                        }
                        ui.insert("nativeCustomLanguage".into(), serde_json::json!(pack.code));
                        Ok(true)
                    } else {
                        Ok(ui.remove("nativeCustomLanguage").is_some())
                    }
                })
                .map_err(|_| "The language preference could not be saved.".to_owned())?;
            *cache = stored;
            *active = next.map(Arc::new);
            Ok(())
        };
        let Some(code) = code else {
            return commit(None);
        };
        #[cfg(target_os = "linux")]
        return crate::installed_language_packs::with_selection_messages(
            &self.data_dir,
            code,
            |pack| commit(Some(pack)),
        );
        #[cfg(target_os = "macos")]
        {
            let pack = crate::installed_language_packs::read_messages(&self.data_dir, code)
                .map_err(|_| "The installed language could not be verified.".to_owned())?;
            commit(Some(pack))
        }
    }

    #[cfg(unix)]
    fn supports_native_language_pack_preview(&self) -> bool {
        true
    }

    #[cfg(unix)]
    fn preview_native_language_pack(
        &self,
        picked: &std::path::Path,
    ) -> Result<
        datazen_ui_api::NativeLanguagePackPreview,
        datazen_ui_api::NativeLanguagePackPreviewError,
    > {
        crate::installed_language_packs::preview(picked)
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn supports_native_language_pack_install(&self) -> bool {
        true
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn review_native_language_pack_install(
        &mut self,
        picked: &Path,
    ) -> Result<
        datazen_ui_api::NativeLanguagePackInstallReview,
        datazen_ui_api::NativeLanguagePackInstallError,
    > {
        self.language_pack_install.review(picked)
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn cancel_native_language_pack_install(&mut self, token: &str) {
        self.language_pack_install.cancel(token);
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn confirm_native_language_pack_install(
        &mut self,
        token: &str,
    ) -> Result<
        datazen_ui_api::NativeInstalledLanguagePack,
        datazen_ui_api::NativeLanguagePackInstallError,
    > {
        self.language_pack_install.confirm(token, &self.data_dir)
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn remove_native_language_pack(
        &mut self,
        reviewed: &datazen_ui_api::NativeInstalledLanguagePack,
        was_active: bool,
    ) -> Result<(), datazen_ui_api::NativeLanguagePackRemovalError> {
        use datazen_ui_api::NativeLanguagePackRemovalError as Error;
        let mut cache = self
            .settings_document
            .lock()
            .map_err(|_| Error::SettingsUnavailable)?;
        crate::installed_language_packs::remove(&self.data_dir, reviewed, || {
            if let Some(stored) = crate::installed_language_packs::prepare_removal_settings(
                &self.data_dir,
                &reviewed.code,
                was_active,
            )? {
                *cache = stored;
                self.active_custom_language = None;
            }
            Ok(())
        })
    }
}
