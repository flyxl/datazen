//! A borrowed Settings-only localization witness, never the app locale.

use datazen_ui_api::{
    BuiltinLanguage, LanguagePackMessages, NativeInstalledLanguagePack,
    NativeInstalledLanguagePacksError,
};

/// Borrow an immutable snapshot from one render owner. The caller of a
/// render route supplies its own host-verified committed pack. This view
/// context neither reads a ZIP nor persists a language choice.
#[derive(Clone, Copy)]
pub(super) struct ViewLocale<'a> {
    pub(super) builtin: BuiltinLanguage,
    pub(super) verified: Option<&'a LanguagePackMessages>,
}

impl ViewLocale<'_> {
    pub(super) fn label<'a>(&'a self, key: &'a str) -> &'a str {
        // The exact opt-in surface is only three unparameterized plain labels.
        // Never hand an external dictionary control of review/confirm/warnings.
        let allowed = matches!(
            key,
            "settings.general" | "settings.language" | "common.cancel"
        );
        if allowed {
            if let Some(pack) = self.verified.filter(|pack| {
                !pack.code.is_empty()
                    && !datazen_ui_api::BUILTIN_LOCALES
                        .iter()
                        .any(|code| code.eq_ignore_ascii_case(&pack.code))
            }) {
                if let Some(value) = pack.messages.get(key).filter(|value| plain_label(value)) {
                    return value;
                }
            }
        }
        crate::i18n::with_language(self.builtin, || crate::i18n::t(key))
    }
}

/// An unavailable or mismatching inventory cannot authorize a witness. The
/// supplied inventory is the same DesktopAdapter's verified General listing;
/// this check is intentionally not a cross-adapter refresh epoch.
pub(super) fn match_catalog_entry<'a>(
    pack: Option<&'a LanguagePackMessages>,
    inventory: Option<&Result<Vec<NativeInstalledLanguagePack>, NativeInstalledLanguagePacksError>>,
) -> Option<&'a LanguagePackMessages> {
    pack.filter(|pack| {
        inventory
            .and_then(|catalog| catalog.as_ref().ok())
            .is_some_and(|rows| {
                rows.iter()
                    .any(|row| row.code == pack.code && row.label == pack.label)
            })
    })
}

fn plain_label(value: &str) -> bool {
    !value.trim().is_empty()
        && value.len() <= 256
        && !value.chars().any(|ch| {
            // This allowlist contains no parameterized label; avoid treating
            // undeclared tokens or malformed tokens as translator-provided text.
            matches!(ch, '{' | '}' | '\u{061c}' | '\u{200e}' | '\u{200f}'
                | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
                || ch.is_control()
        })
}
