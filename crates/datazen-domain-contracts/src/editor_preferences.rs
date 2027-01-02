use serde::{Deserialize, Serialize};

pub const MIN_EDITOR_FONT_SIZE: u32 = 10;
pub const MAX_EDITOR_FONT_SIZE: u32 = 24;
pub const DEFAULT_EDITOR_FONT_SIZE: u32 = 13;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SqlSyntaxTheme(&'static str);

impl SqlSyntaxTheme {
    pub const DEFAULT: Self = Self("default");
    pub const VSCODE_DARK: Self = Self("vscode-dark");
    pub const MONOKAI: Self = Self("monokai");
    pub const SOLARIZED_DARK: Self = Self("solarized-dark");
    pub const SOLARIZED_LIGHT: Self = Self("solarized-light");
    pub const DRACULA: Self = Self("dracula");
    pub const GITHUB_DARK: Self = Self("github-dark");
    pub const ALL: [Self; 7] = [
        Self::DEFAULT,
        Self::VSCODE_DARK,
        Self::MONOKAI,
        Self::SOLARIZED_DARK,
        Self::SOLARIZED_LIGHT,
        Self::DRACULA,
        Self::GITHUB_DARK,
    ];

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|theme| theme.id() == id)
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

impl Serialize for SqlSyntaxTheme {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.id())
    }
}

impl<'de> Deserialize<'de> for SqlSyntaxTheme {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = String::deserialize(deserializer)?;
        Self::from_id(&value).ok_or_else(|| serde::de::Error::custom("unknown SQL syntax theme"))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EditorFontFamily {
    #[default]
    Bundled,
    System,
}

impl EditorFontFamily {
    pub const MODES: [Self; 2] = [Self::Bundled, Self::System];

    pub const fn css_family(self) -> &'static str {
        match self {
            Self::Bundled => "IBM Plex Mono, monospace",
            Self::System => "monospace",
        }
    }

    pub fn from_css_family(value: &str) -> Option<Self> {
        Self::MODES
            .into_iter()
            .find(|mode| mode.css_family() == value.trim())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EditorCompletionQuotePolicy {
    #[default]
    Unquoted,
    Always,
    Both,
}

impl EditorCompletionQuotePolicy {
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

    pub const fn as_str(self) -> &'static str {
        self.as_wire()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EditorPreferenceValues {
    pub editor_font_size: u32,
    pub editor_font_family: String,
    pub sql_syntax_theme: Option<String>,
    pub editor_completion_quote_policy: String,
    pub editor_completion_include_table_prefix: bool,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "field", rename_all = "camelCase", deny_unknown_fields)]
pub enum EditorPreferenceChange {
    FontSize {
        expected: u32,
        requested: u32,
    },
    FontFamily {
        expected: String,
        requested: EditorFontFamily,
    },
    SyntaxTheme {
        #[serde(deserialize_with = "required_nullable")]
        expected: Option<String>,
        requested: SqlSyntaxTheme,
    },
    QuotePolicy {
        expected: String,
        requested: EditorCompletionQuotePolicy,
    },
    IncludeTablePrefix {
        expected: bool,
        requested: bool,
    },
}

fn required_nullable<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<String>, D::Error> {
    Option::deserialize(deserializer)
}

impl EditorPreferenceChange {
    pub fn confirms(&self, values: &EditorPreferenceValues) -> bool {
        match self {
            Self::FontSize { requested, .. } => values.editor_font_size == *requested,
            Self::FontFamily { requested, .. } => {
                values.editor_font_family == requested.css_family()
            }
            Self::SyntaxTheme { requested, .. } => {
                values.sql_syntax_theme.as_deref() == Some(requested.id())
            }
            Self::QuotePolicy { requested, .. } => {
                values.editor_completion_quote_policy == requested.as_wire()
            }
            Self::IncludeTablePrefix { requested, .. } => {
                values.editor_completion_include_table_prefix == *requested
            }
        }
    }
}
