use super::StructureEditorUiConfig;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StructureEditorColumnTypeOption {
    pub value: String,
    pub label: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StructureEditorFields {
    pub comment: Option<bool>,
    pub charset: Option<bool>,
    pub collation: Option<bool>,
    pub unsigned: Option<bool>,
    pub length: Option<bool>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExtensionStructureEditorUiConfig {
    pub enabled: Option<bool>,
    pub column_types: Vec<StructureEditorColumnTypeOption>,
    pub default_column_type: String,
    pub fields: StructureEditorFields,
    pub index_methods: Vec<String>,
}

impl ExtensionStructureEditorUiConfig {
    pub fn to_legacy(&self) -> StructureEditorUiConfig {
        StructureEditorUiConfig {
            enabled: self.enabled,
            default_column_type: self.default_column_type.clone(),
        }
    }
}
