

use std::collections::BTreeSet;

use rune::El;

use crate::i18n::t;

use super::backup_db_meta::{backup_options_for, db_label, db_supports_backup, BackupOption};
use super::backup_grouping::{group_connections, initial_expanded_groups, ConnectionGroup};
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DatabaseInfo {
    pub name: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BackupConnection {
    pub id: String,
    pub name: String,
    pub database_type: String,
    pub host: Option<String>,
    pub database: Option<String>,
    pub group: Option<String>,
    pub pinned: bool,
    pub last_connected_at: Option<String>,
}

pub use datazen_ui_api::{BackupProgress, BackupProgressPhase};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SelectConnectionOutcome {
    UnsupportedType,
    NeedsConnect { connection_id: String },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SessionConnected {
    pub db_session_id: String,
    pub server_version: Option<String>,
    pub databases: Vec<String>,
    pub default_database: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrefillTarget {
    pub connection: BackupConnection,
    pub preferred_database: Option<String>,
}

crate::state_macros::state_with_defaults! {
    #[derive(Clone, Debug)]
    pub struct BackupWindowVm {
        pub is_restore: bool,
        pub connections: Vec<BackupConnection>,
        pub groups: Vec<String>,
        pub expanded_groups: BTreeSet<String> = BTreeSet::new(),
        pub selected_conn_id: Option<String>,
        pub db_session_id: Option<String>,
        pub server_version: String,
        pub databases: Vec<DatabaseInfo>,
        pub selected_db: Option<String>,
        pub enabled_options: BTreeSet<String> = BTreeSet::new(),
        pub compress_gzip: bool,
        pub file_name: String = "untitled".to_owned(),
        pub option_dropdown_open: bool,
        pub backing: bool,
        pub status_message: String,
        pub progress: Option<BackupProgress>,
        pub progress_log: Vec<String>,
        pub search_conn: String,
        pub search_db: String,
        pub prefill_applied: bool,
    }
}

impl BackupWindowVm {
    pub fn new(is_restore: bool) -> Self {
        Self {
            is_restore,
            ..Self::default()
        }
    }

    pub fn selected_conn(&self) -> Option<&BackupConnection> {
        let id = self.selected_conn_id.as_deref()?;
        self.connections.iter().find(|c| c.id == id)
    }

    pub fn backup_options(&self) -> &'static [BackupOption] {
        match self.selected_conn() {
            Some(conn) => backup_options_for(&conn.database_type),
            None => &[],
        }
    }

    pub fn grouped(&self) -> Vec<ConnectionGroup> {
        self.grouped_with_search(&self.search_conn)
    }

    pub(super) fn grouped_with_search(&self, query: &str) -> Vec<ConnectionGroup> {
        group_connections(&self.connections, &self.groups, query)
    }

    pub fn filtered_dbs(&self) -> Vec<&DatabaseInfo> {
        self.filtered_dbs_with_search(&self.search_db)
    }

    pub(super) fn filtered_dbs_with_search(&self, query: &str) -> Vec<&DatabaseInfo> {
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            return self.databases.iter().collect();
        }
        self.databases
            .iter()
            .filter(|d| d.name.to_lowercase().contains(&q))
            .collect()
    }

    pub fn db_type_display_label(&self) -> String {
        let Some(conn) = self.selected_conn() else {
            return String::new();
        };
        let label = db_label(&conn.database_type);
        if self.server_version.is_empty() {
            label
        } else {
            format!("{label} {}", self.server_version)
        }
    }

    pub fn toggle_group(&mut self, group: &str) {
        if !self.expanded_groups.remove(group) {
            self.expanded_groups.insert(group.to_owned());
        }
    }

    pub fn toggle_option(&mut self, option_id: &str) {
        if !self.enabled_options.remove(option_id) {
            self.enabled_options.insert(option_id.to_owned());
        }
    }

    pub fn file_extension(&self) -> &'static str {
        if self.compress_gzip {
            "gz"
        } else if self.enabled_options.contains("format-custom") {
            "dump"
        } else {
            "sql"
        }
    }

    pub fn default_file_name(&self) -> String {
        if self.compress_gzip {
            format!("{}.sql.gz", self.file_name)
        } else {
            format!("{}.{}", self.file_name, self.file_extension())
        }
    }

    pub fn can_start(&self) -> bool {
        self.db_session_id.is_some() && self.selected_db.is_some() && !self.backing
    }

    pub fn apply_connections_loaded(
        &mut self,
        connections: Vec<BackupConnection>,
        groups: Vec<String>,
    ) {
        self.expanded_groups = initial_expanded_groups(&groups, &connections);
        self.connections = connections;
        self.groups = groups;
    }

    pub fn begin_select_connection(&mut self, conn: &BackupConnection) -> SelectConnectionOutcome {
        self.selected_conn_id = Some(conn.id.clone());
        self.selected_db = None;
        self.databases.clear();
        self.server_version.clear();
        self.enabled_options.clear();
        self.status_message.clear();
        self.progress = None;
        if !db_supports_backup(&conn.database_type) {
            self.db_session_id = None;
            self.status_message = t("backup.unsupportedType").to_owned();
            return SelectConnectionOutcome::UnsupportedType;
        }
        SelectConnectionOutcome::NeedsConnect {
            connection_id: conn.id.clone(),
        }
    }

    pub fn apply_session_connected(&mut self, session: SessionConnected) {
        self.db_session_id = Some(session.db_session_id);
        if let Some(version) = session.server_version {
            if !version.is_empty() {
                self.server_version = version;
            }
        }
        self.databases = session
            .databases
            .into_iter()
            .map(|name| DatabaseInfo { name })
            .collect();
        if let Some(pick) = session.default_database {
            if !pick.is_empty() && self.databases.iter().any(|d| d.name == pick) {
                self.selected_db = Some(pick);
            }
        }
        let db_type = self.selected_conn().map(|c| c.database_type.clone());
        if let Some(db_type) = db_type {
            for opt in backup_options_for(&db_type) {
                if opt.id == "routines" || opt.id == "triggers" {
                    self.enabled_options.insert(opt.id.to_owned());
                }
            }
        }
    }

    pub fn apply_select_error(&mut self, message: &str) {
        self.status_message = message.to_owned();
    }

    pub fn on_connection_closed(&mut self, closed_db_session_id: &str) {
        if closed_db_session_id.is_empty() {
            return;
        }
        if self.db_session_id.as_deref() == Some(closed_db_session_id) {
            self.db_session_id = None;
        }
    }

    pub fn take_prefill(
        &mut self,
        connection_id: Option<&str>,
        database: Option<&str>,
    ) -> Option<PrefillTarget> {
        if self.prefill_applied || self.connections.is_empty() {
            return None;
        }
        let id = connection_id?;
        let connection = self.connections.iter().find(|c| c.id == id)?.clone();
        self.prefill_applied = true;
        Some(PrefillTarget {
            connection,
            preferred_database: database.map(str::to_owned),
        })
    }
}

pub fn progress_log_mount() -> El {
    crate::ui::layout::pane("backup-progress-log")
}
