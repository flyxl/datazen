//! Extension configuration used by the structure editor.
use super::StructureEditorUiConfig;

/// One `{ value, label }` entry of the extension-points `columnTypes` array.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StructureEditorColumnTypeOption {
    pub value: String,
    pub label: String,
}

/// The optional boolean `fields` map of the extension-points config.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StructureEditorFields {
    pub comment: Option<bool>,
    pub charset: Option<bool>,
    pub collation: Option<bool>,
    pub unsigned: Option<bool>,
    pub length: Option<bool>,
}

/// Complete mirror of the `StructureEditorUiConfig` that React re-exports from
/// `@datazen/extension-points` (`types.ts:1`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExtensionStructureEditorUiConfig {
    pub enabled: Option<bool>,
    pub column_types: Vec<StructureEditorColumnTypeOption>,
    pub default_column_type: String,
    pub fields: StructureEditorFields,
    pub index_methods: Vec<String>,
}

impl ExtensionStructureEditorUiConfig {
    /// Project onto the two-field subset the T036/T085 helpers consume.
    pub fn to_legacy(&self) -> StructureEditorUiConfig {
        StructureEditorUiConfig {
            enabled: self.enabled,
            default_column_type: self.default_column_type.clone(),
        }
    }
}
