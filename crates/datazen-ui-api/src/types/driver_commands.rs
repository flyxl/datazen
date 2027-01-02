
use serde::{Deserialize, Serialize};

wire_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub enum CommandCategory {
        Query => "query",
        Mutate => "mutate",
        Admin => "admin",
        Observe => "observe",
        PubSub => "pubSub",
        Stream => "stream",
        Io => "io",
    }
}

wire_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub enum CommandAccessLevel {
        Read => "read",
        Write => "write",
        HighRisk => "highRisk",
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DriverSaveDialogSpec {
    pub file_name_field: String,
    pub data_base64_field: String,
    pub filter_name: String,
    pub extensions: Vec<String>,
    pub result_path_field: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DriverCommandMetadata {
    pub category: CommandCategory,
    pub risk: Option<CommandAccessLevel>,
    pub workflow: bool,
    pub ui: bool,
    pub deprecated: bool,
    pub replaced_by: Option<String>,
    pub requires_connection: bool,
    pub save_dialog: Option<DriverSaveDialogSpec>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DriverCommandDefinition {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub input_schema: serde_json::Value,
    pub output_schema: Option<serde_json::Value>,
    pub permissions: Vec<String>,
    pub metadata: DriverCommandMetadata,
}

#[cfg(test)]
mod tests;
