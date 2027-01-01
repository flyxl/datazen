//! Typed workspace settings entries, validation and presentation patches.
//!
//! Hosts implement the typed settings ports and handle authoritative storage
//! and persistence. These contracts keep their crate-root public paths.

use crate::{theme_editor_colors::SQL_SYNTAX_PRESETS, theme_pack_apply::parse_wapp_theme_pack_id};

/// Editor slider bounds and the stored React default.
pub const MIN_EDITOR_FONT_SIZE: u32 = 10;
pub const MAX_EDITOR_FONT_SIZE: u32 = 24;
pub const DEFAULT_EDITOR_FONT_SIZE: u32 = 13;
/// Default limit for the real Native query and AI query-tool result reads.
pub const DEFAULT_QUERY_RESULT_LIMIT: u64 = 5000;

/// A validated built-in SQL syntax palette ID, scoped to the SQL editor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SqlSyntaxTheme(&'static str);

impl SqlSyntaxTheme {
    pub const DEFAULT: Self = Self("default");

    pub fn from_id(id: &str) -> Option<Self> {
        SQL_SYNTAX_PRESETS
            .iter()
            .find(|preset| preset.id == id)
            .map(|preset| Self(preset.id))
    }

    pub const fn id(self) -> &'static str {
        self.0
    }
}

impl Default for SqlSyntaxTheme {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Two native editor font modes supported by Rune's stock mono slots.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EditorFontFamily {
    #[default]
    Bundled,
    System,
}

impl EditorFontFamily {
    pub const MODES: [Self; 2] = [Self::Bundled, Self::System];

    /// CSS-compatible strings in the existing React application preference.
    pub const fn css_family(self) -> &'static str {
        match self {
            Self::Bundled => "IBM Plex Mono, monospace",
            Self::System => "monospace",
        }
    }

    /// Do not reinterpret arbitrary React CSS strings or silently rewrite
    /// the React default. The native editor's missing/unknown fallback is bundled.
    pub fn from_css_family(value: &str) -> Option<Self> {
        Self::MODES
            .into_iter()
            .find(|mode| mode.css_family() == value.trim())
    }
}

/// Persisted identifier policy for SQL schema completions. The consumer
/// still quotes identifiers that require it in the active SQL dialect.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NativeEditorCompletionQuotePolicy {
    #[default]
    Unquoted,
    Always,
    Both,
}

impl NativeEditorCompletionQuotePolicy {
    pub const fn from_wire(value: &str) -> Option<Self> {
        match value.as_bytes() {
            b"unquoted" => Some(Self::Unquoted),
            b"always" => Some(Self::Always),
            b"both" => Some(Self::Both),
            _ => None,
        }
    }

    pub const fn as_wire(self) -> &'static str {
        match self {
            Self::Unquoted => "unquoted",
            Self::Always => "always",
            Self::Both => "both",
        }
    }
}

/// One typed settings entry. A write validates a single entry; a failure
/// leaves every entry at its old value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Setting {
    Theme {
        dark: bool,
    },
    /// React `settings.theme.mode` (`"light" | "dark" | "system"`). Kept
    /// beside `Theme` so an older install that only has `themeDark` keeps
    /// working; when both are present this one wins.
    ThemeMode {
        mode: String,
    },
    /// The optional installed Wapp theme the Native Rune palette applies.
    /// The identifier is the React-compatible `wapp:{wappId}:{themeId}`.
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
    /// Whether unqualified worksheet column completions include their
    /// relation name (`customers.customer_name`). React defaults this on.
    EditorCompletionIncludeTablePrefix {
        enabled: bool,
    },
    /// React `AppSettings.contextDir`, stored at the app settings root.
    ContextDir {
        path: String,
    },
    TablePageSize {
        rows: u32,
    },
    QueryMaxRows {
        rows: u32,
    },
    /// One layout size in integer points (L1): `key` names the resizable
    /// region (for example `navigator-width`), `value` its persisted size.
    /// Points, not floats: the entry stays `Eq` and the file stays readable,
    /// and every React-side layout number is an integer anyway.
    Layout {
        key: String,
        value: u32,
    },
}

/// Built-in locale supported by the native and shared Rune views.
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
    /// The product's validation rules, shared by both ports (L1): the same
    /// sentences the memory port has always answered, so a rejection reads
    /// the same wherever it surfaces.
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

/// A layout key is a short lowercase identifier: it names one resizable
/// region and lands in the settings file verbatim.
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

/// Reads and writes settings, one entry at a time.
pub trait SettingsApi {
    fn read_settings(&self) -> Vec<Setting>;
    /// Validate and store one entry. An invalid value is rejected and changes
    /// nothing, including the other entries.
    fn write_setting(&mut self, setting: Setting) -> Result<(), String>;
}

/// The path-scoped fields owned by Native's Data Browsing value-presentation
/// editor. `None` means that path was not edited; host writers merge these
/// fields into the fresh settings document and preserve every other path.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeValuePresentationUpdate {
    pub timestamp_renderer: Option<NativeTimestampRendererUpdate>,
    pub rules: Option<Vec<serde_json::Value>>,
    pub column_override: Option<NativeColumnPresentationOverrideUpdate>,
}

/// The global timestamp renderer's enabled flag and opaque contribution
/// options. The UI validates the config; the settings host stores it without
/// interpreting contribution-specific options.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeTimestampRendererUpdate {
    pub enabled: bool,
    pub options: serde_json::Value,
}

/// A single table-column override update. The host merges this path into the
/// freshly read settings value so saving one column cannot overwrite another
/// window's renderer, rules, or different column overrides. `None` clears the
/// key (the persisted representation of Inherit).
#[derive(Clone, Debug, PartialEq)]
pub struct NativeColumnPresentationOverrideUpdate {
    pub connection_id: String,
    pub database: Option<String>,
    pub namespace: Option<String>,
    pub table: String,
    pub column: String,
    pub override_value: Option<serde_json::Value>,
}

/// Immutable capability text for a Native driver settings contribution.
/// It describes availability, not the current or default preference value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeDriverSettingsOption {
    pub value: &'static str,
    pub label_key: &'static str,
}

/// A string setting represented by an allowlisted choice rather than free text.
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
    /// Present when this contribution exposes a typed boolean preference.
    pub boolean_setting_key: Option<&'static str>,
    /// A string preference with a finite list of accepted values. When both
    /// typed fields are `None`, the row is informational and read-only.
    pub choice: Option<NativeDriverSettingsChoice>,
}

/// One declared settings section for a driver admitted by this build.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeDriverSettingsContribution {
    pub driver_id: &'static str,
    pub label: &'static str,
    pub entries: &'static [NativeDriverSettingsCapability],
}

#[cfg(test)]
mod tests;
