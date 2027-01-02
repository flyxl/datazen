use super::*;

pub trait LocalizationPort {
    desktop_fallback! {
        Err(NativeInstalledLanguagePacksError::Unsupported);
        fn read_native_installed_language_packs(
            &self,
        ) -> Result<Vec<NativeInstalledLanguagePack>, NativeInstalledLanguagePacksError>;
        fn read_native_language_pack_messages(
            &self,
            _code: &str,
        ) -> Result<LanguagePackMessages, NativeInstalledLanguagePacksError>;
    }

    desktop_fallback! {
        false;
        fn supports_native_language_pack_preview(&self) -> bool;
        fn supports_native_installed_language_samples(&self) -> bool;
        #[doc(hidden)]
        fn begin_native_general_locale_entry(&mut self, _generation: u64) -> bool;
        fn supports_native_language_pack_install(&self) -> bool;
    }

    fn preview_native_language_pack(
        &self,
        _picked: &std::path::Path,
    ) -> Result<NativeLanguagePackPreview, NativeLanguagePackPreviewError> {
        Err(NativeLanguagePackPreviewError::Unsupported)
    }

    desktop_fallback! {
        None;
        fn native_active_custom_language(&self) -> Option<std::sync::Arc<LanguagePackMessages>>;
        #[doc(hidden)]
        fn poll_native_general_locale_entry(&mut self) -> Option<NativeGeneralLocaleEntryDelivery>;
    }

    #[doc(hidden)]
    fn leave_native_general_locale_entry(&mut self, _generation: u64) {}

    fn select_native_custom_language(&mut self, _code: Option<&str>) -> Result<(), String> {
        Err("Installed languages are unavailable.".into())
    }

    desktop_fallback! {
        Err(NativeLanguagePackInstallError::Unsupported);
        fn review_native_language_pack_install(
            &mut self,
            _picked: &std::path::Path,
        ) -> Result<NativeLanguagePackInstallReview, NativeLanguagePackInstallError>;
        fn confirm_native_language_pack_install(
            &mut self,
            _token: &str,
        ) -> Result<NativeInstalledLanguagePack, NativeLanguagePackInstallError>;
    }

    fn cancel_native_language_pack_install(&mut self, _token: &str) {}

    fn remove_native_language_pack(
        &mut self,
        _reviewed: &NativeInstalledLanguagePack,
        _was_active: bool,
    ) -> Result<(), NativeLanguagePackRemovalError> {
        Err(NativeLanguagePackRemovalError::Unsupported)
    }
}
