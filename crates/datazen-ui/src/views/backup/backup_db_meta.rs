pub use crate::database_types::db_label;
use crate::database_types::{backup_profile, BackupProfile};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BackupOption {
    pub id: &'static str,
    pub label: &'static str,
}

macro_rules! flags {
    ($($id:literal),+ $(,)?) => {
        &[$(BackupOption {id:$id, label:concat!("--",$id)}),+]
    };
}

pub fn db_supports_backup(db_type: &str) -> bool {
    backup_profile(db_type).is_some()
}

pub fn backup_options_for(db_type: &str) -> &'static [BackupOption] {
    match backup_profile(db_type) {
        Some(BackupProfile::MySql) => flags![
            "no-data",
            "add-drop-table",
            "single-transaction",
            "routines",
            "triggers",
            "no-create-info",
        ],
        Some(BackupProfile::Postgres) => flags![
            "data-only",
            "clean",
            "create",
            "no-owner",
            "schema-only",
            "routines",
            "triggers",
        ],
        Some(BackupProfile::Standard) => flags![
            "schema-only",
            "data-only",
            "clean",
            "no-owner",
            "single-transaction",
        ],
        Some(BackupProfile::ClickHouse) => flags!["schema-only", "data-only", "clean", "no-owner",],
        None => &[],
    }
}
