use crate::theme_pack_apply::parse_wapp_theme_pack_id;

pub use datazen_domain_contracts::editor_preferences::{
    EditorCompletionQuotePolicy as NativeEditorCompletionQuotePolicy, EditorFontFamily,
    SqlSyntaxTheme, DEFAULT_EDITOR_FONT_SIZE, MAX_EDITOR_FONT_SIZE, MIN_EDITOR_FONT_SIZE,
};
pub const DEFAULT_QUERY_RESULT_LIMIT: u64 = 5000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Setting {
    Theme {
        dark: bool,
    },
    ThemeMode {
        mode: String,
    },
    ThemePack {
        pack_id: Option<String>,
    },
    BuiltinLanguage {
        locale: BuiltinLanguage,
    },
    EditorFontSize {
        points: u32,
    },
    EditorFontFamily {
        family: EditorFontFamily,
    },
    SqlSyntaxTheme {
        theme: SqlSyntaxTheme,
    },
    EditorCompletionQuotePolicy {
        policy: NativeEditorCompletionQuotePolicy,
    },
    EditorCompletionIncludeTablePrefix {
        enabled: bool,
    },
    ContextDir {
        path: String,
    },
    TablePageSize {
        rows: u32,
    },
    QueryMaxRows {
        rows: u32,
    },
    Layout {
        key: String,
        value: u32,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BuiltinLanguage {
    #[default]
    SimplifiedChinese,
    English,
}

impl BuiltinLanguage {
    pub fn from_code(code: &str) -> Option<Self> {
        match code {
            "zh-CN" => Some(Self::SimplifiedChinese),
            "en" => Some(Self::English),
            _ => None,
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::SimplifiedChinese => "zh-CN",
            Self::English => "en",
        }
    }
}

impl Setting {
    pub fn validate(&self) -> Result<(), String> {
        match self {
            Setting::Theme { .. }
            | Setting::BuiltinLanguage { .. }
            | Setting::SqlSyntaxTheme { .. }
            | Setting::EditorFontFamily { .. }
            | Setting::EditorCompletionQuotePolicy { .. }
            | Setting::EditorCompletionIncludeTablePrefix { .. } => Ok(()),
            Setting::ContextDir { path } if path.len() <= 4096 => Ok(()),
            Setting::ContextDir { .. } => Err("context directory path is too long".into()),
            Setting::ThemeMode { mode } if matches!(mode.as_str(), "light" | "dark" | "system") => {
                Ok(())
            }
            Setting::ThemeMode { mode } => Err(format!("unsupported theme mode: {mode}")),
            Setting::ThemePack { pack_id: None } => Ok(()),
            Setting::ThemePack {
                pack_id: Some(pack_id),
            } if pack_id.len() <= 256
                && parse_wapp_theme_pack_id(Some(pack_id.as_str())).is_some() =>
            {
                Ok(())
            }
            Setting::ThemePack { .. } => Err("unsupported theme pack id".into()),
            Setting::EditorFontSize { points } => {
                if !(MIN_EDITOR_FONT_SIZE..=MAX_EDITOR_FONT_SIZE).contains(points) {
                    return Err(format!(
                        "editor font size must be {MIN_EDITOR_FONT_SIZE}..={MAX_EDITOR_FONT_SIZE}, got {points}"
                    ));
                }
                Ok(())
            }
            Setting::TablePageSize { rows } => {
                if *rows == 0 || *rows > 500 {
                    return Err(format!("table page size must be 1..=500, got {rows}"));
                }
                Ok(())
            }
            Setting::QueryMaxRows { rows } => {
                if *rows == 0 || *rows > 10_000 {
                    return Err(format!("query max rows must be 1..=10000, got {rows}"));
                }
                Ok(())
            }
            Setting::Layout { key, value } => {
                if !valid_layout_key(key) {
                    return Err(format!(
                        "layout key must be lowercase letters, digits or hyphens, got {key:?}"
                    ));
                }
                if *value == 0 || *value > 10_000 {
                    return Err(format!("layout size must be 1..=10000, got {value}"));
                }
                Ok(())
            }
        }
    }
}

fn valid_layout_key(key: &str) -> bool {
    let mut chars = key.chars();
    match chars.next() {
        Some(first) if first.is_ascii_lowercase() => {}
        _ => return false,
    }
    key.len() <= 48
        && key
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

pub trait SettingsApi {
    fn read_settings(&self) -> Vec<Setting>;
    fn write_setting(&mut self, setting: Setting) -> Result<(), String>;
}

#[derive(Clone, Debug, PartialEq)]
pub struct NativeValuePresentationUpdate {
    pub timestamp_renderer: Option<NativeTimestampRendererUpdate>,
    pub rules: Option<Vec<serde_json::Value>>,
    pub column_override: Option<NativeColumnPresentationOverrideUpdate>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NativeTimestampRendererUpdate {
    pub enabled: bool,
    pub options: serde_json::Value,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NativeColumnPresentationOverrideUpdate {
    pub connection_id: String,
    pub database: Option<String>,
    pub namespace: Option<String>,
    pub table: String,
    pub column: String,
    pub override_value: Option<serde_json::Value>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeEditorFeature {
    PasteAsIn,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeEditorFeaturePreference {
    Missing,
    Value(bool),
    Conflict,
}

impl NativeEditorFeaturePreference {
    pub fn enabled(self) -> Option<bool> {
        match self {
            Self::Missing => Some(true),
            Self::Value(enabled) => Some(enabled),
            Self::Conflict => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeDriverSettingsOption {
    pub value: &'static str,
    pub label_key: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeDriverSettingsChoice {
    pub setting_key: &'static str,
    pub default_value: &'static str,
    pub options: &'static [NativeDriverSettingsOption],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeDriverSettingsCapability {
    pub label_key: &'static str,
    pub status_key: &'static str,
    pub boolean_setting_key: Option<&'static str>,
    pub choice: Option<NativeDriverSettingsChoice>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeDriverSettingsContribution {
    pub driver_id: &'static str,
    pub label: &'static str,
    pub entries: &'static [NativeDriverSettingsCapability],
}

#[cfg(test)]
mod tests;
