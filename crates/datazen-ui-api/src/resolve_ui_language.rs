use crate::BUILTIN_LOCALES;

pub const SUPPORTED_UI_LANGUAGES: [&str; 2] = BUILTIN_LOCALES;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SupportedUiLanguage {
    En,
    ZhCn,
}

impl SupportedUiLanguage {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::ZhCn => "zh-CN",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{normalize_settings_language, resolve_ui_language};

    #[test]
    fn supported_languages_match_the_builtin_locale_table() {
        assert_eq!(SUPPORTED_UI_LANGUAGES, ["en", "zh-CN"]);
        assert_eq!(SupportedUiLanguage::En.as_str(), "en");
        assert_eq!(SupportedUiLanguage::ZhCn.as_str(), "zh-CN");
    }

    #[test]
    fn system_locale_maps_builtin_prefixes_and_retains_custom_packs() {
        assert_eq!(resolve_ui_language(""), "en");
        assert_eq!(resolve_ui_language("   "), "en");
        assert_eq!(resolve_ui_language("en"), "en");
        assert_eq!(resolve_ui_language("EN"), "en");
        assert_eq!(resolve_ui_language("en_US"), "en");
        assert_eq!(resolve_ui_language("  en-GB  "), "en");
        assert_eq!(resolve_ui_language("zh-CN"), "zh-CN");
        assert_eq!(resolve_ui_language("zh_CN"), "zh-CN");
        assert_eq!(resolve_ui_language(" zh-Hans "), "zh-CN");
        assert_eq!(resolve_ui_language("zh-TW"), "zh-CN");
        let pack = resolve_ui_language("ja-JP");
        assert_eq!(pack, "ja-JP");
        assert!(!SUPPORTED_UI_LANGUAGES.contains(&pack.as_str()));
    }

    #[test]
    fn settings_language_canonicalizes_builtins_and_preserves_packs() {
        assert_eq!(normalize_settings_language(""), "en");
        assert_eq!(normalize_settings_language("   "), "en");
        assert_eq!(normalize_settings_language("en-US"), "en");
        assert_eq!(normalize_settings_language("  EN_US "), "en");
        assert_eq!(normalize_settings_language("zh"), "zh-CN");
        assert_eq!(normalize_settings_language("zh_CN"), "zh-CN");
        assert_eq!(normalize_settings_language("zh-TW"), "zh-CN");
        assert_eq!(normalize_settings_language(" ja_JP "), "ja-JP");
        assert_eq!(normalize_settings_language("fr-FR"), "fr-FR");
    }
}
