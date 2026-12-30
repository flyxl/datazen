use super::*;

pub trait LocalizationPort {
    desktop_fallback! {
        Err(NativeInstalledLanguagePacksError::Unsupported);
        /// Saved definitions only; does not advertise a live tunnel connection.
        /// Read the installed metadata only. No selection or mutation capability.
        fn read_native_installed_language_packs(
            &self,
        ) -> Result<Vec<NativeInstalledLanguagePack>, NativeInstalledLanguagePacksError>;
        /// Resolve an installed locale by code from this adapter's own profile.
        /// This reads a snapshot and performs no selection or profile writes.
        fn read_native_language_pack_messages(
            &self,
            _code: &str,
        ) -> Result<LanguagePackMessages, NativeInstalledLanguagePacksError>;
    }

    desktop_fallback! {
        false;
        fn supports_native_language_pack_preview(&self) -> bool;
        fn supports_native_installed_language_samples(&self) -> bool;
        /// Begin an explicitly enabled General entry observation. The frontend
        /// supplies its mounted generation; stock adapters do not start work.
        #[doc(hidden)]
        fn begin_native_general_locale_entry(&mut self, _generation: u64) -> bool;
        fn supports_native_language_pack_install(&self) -> bool;
    }

    /// Accept only the absolute path returned by an explicit native chooser.
    /// Preview is never authorization to install or replace a language pack.
    fn preview_native_language_pack(
        &self,
        _picked: &std::path::Path,
    ) -> Result<NativeLanguagePackPreview, NativeLanguagePackPreviewError> {
        Err(NativeLanguagePackPreviewError::Unsupported)
    }

    desktop_fallback! {
        None;
        /// The validated native language chosen for this profile. Views can
        /// cheaply borrow an immutable snapshot; absence means builtin fallback.
        fn native_active_custom_language(&self) -> Option<std::sync::Arc<LanguagePackMessages>>;
        /// Poll an accepted immutable result without filesystem I/O.
        #[doc(hidden)]
        fn poll_native_general_locale_entry(&mut self) -> Option<NativeGeneralLocaleEntryDelivery>;
    }

    /// Retire only the named frontend mount generation.
    #[doc(hidden)]
    fn leave_native_general_locale_entry(&mut self, _generation: u64) {}

    /// Select an installed locale without replacing the builtin preference.
    /// `None` clears only the custom preference.
    fn select_native_custom_language(&mut self, _code: Option<&str>) -> Result<(), String> {
        Err("Installed languages are unavailable.".into())
    }

    desktop_fallback! {
        Err(NativeLanguagePackInstallError::Unsupported);
        /// Stage exactly one locally picked pack. Calling again retires the earlier
        /// review; neither reviewing nor cancelling writes to the user profile.
        fn review_native_language_pack_install(
            &mut self,
            _picked: &std::path::Path,
        ) -> Result<NativeLanguagePackInstallReview, NativeLanguagePackInstallError>;
        /// Install only a current opaque receipt in this adapter's own profile.
        /// This never changes the chosen locale.
        fn confirm_native_language_pack_install(
            &mut self,
            _token: &str,
        ) -> Result<NativeInstalledLanguagePack, NativeLanguagePackInstallError>;
    }

    fn cancel_native_language_pack_install(&mut self, _token: &str) {}

    /// Confirm removal of one verified installed row from this host's profile.
    /// Active packs fall back to built-in English before filesystem mutation.
    fn remove_native_language_pack(
        &mut self,
        _reviewed: &NativeInstalledLanguagePack,
        _was_active: bool,
    ) -> Result<(), NativeLanguagePackRemovalError> {
        Err(NativeLanguagePackRemovalError::Unsupported)
    }
}
