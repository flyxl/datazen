//! Transfer mode vocabulary shared by the SQL migration domain and adapters.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum TransferMode {
    Structure,
    #[default]
    Data,
    StructureAndData,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum WriteMode {
    #[default]
    Insert,
    TruncateInsert,
    DropCreateInsert,
}

impl WriteMode {
    pub fn is_destructive(self) -> bool {
        matches!(self, Self::TruncateInsert | Self::DropCreateInsert)
    }
}
