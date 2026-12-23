//! Connection-bound command port for the Native Create Database dialog.

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    pub name: String,
    pub schema_type: Option<String>,
    pub title: Option<String>,
    pub description: Option<String>,
    pub example: Option<String>,
    pub examples: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Definition {
    pub fields: Vec<Field>,
}

pub type DefinitionReply = std::sync::mpsc::Receiver<Result<Definition, String>>;
pub type ExecuteReply = std::sync::mpsc::Receiver<Result<(), String>>;
