//! Versioned, reusable Data Synchronization configuration.
//!
//! Profiles intentionally contain only stable configuration. Runtime database
//! sessions, credentials, comparison rows and server-owned plan ids never
//! cross this persistence boundary.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use super::{SyncOptions, TableMapping};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SyncProfile {
    pub version: u32,
    pub id: String,
    pub name: String,
    pub source_connection_id: String,
    pub target_connection_id: String,
    #[serde(default)]
    pub source_database: Option<String>,
    #[serde(default)]
    pub target_database: Option<String>,
    #[serde(default)]
    pub source_schema: Option<String>,
    #[serde(default)]
    pub target_schema: Option<String>,
    /// The selected table mappings, including disabled mappings and their
    /// structured source filters/recordsets.
    pub tables: Vec<TableMapping>,
    pub options: SyncOptions,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl SyncProfile {
    pub const CURRENT_VERSION: u32 = 1;

    pub fn validate(&self) -> Result<(), String> {
        if self.version != Self::CURRENT_VERSION {
            return Err(format!("unsupported sync profile version {}", self.version));
        }
        if self.id.trim().is_empty() || self.name.trim().is_empty() {
            return Err("sync profile id and name are required".into());
        }
        if self.source_connection_id.trim().is_empty()
            || self.target_connection_id.trim().is_empty()
        {
            return Err(
                "sync profile sourceConnectionId and targetConnectionId are required".into(),
            );
        }
        for mapping in &self.tables {
            if mapping.source_table.trim().is_empty() || mapping.target_table.trim().is_empty() {
                return Err(
                    "sync profile table mappings require sourceTable and targetTable".into(),
                );
            }
        }
        self.options.validate().map_err(|error| error.to_string())?;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
