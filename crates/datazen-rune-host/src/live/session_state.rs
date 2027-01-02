use super::*;

#[derive(Default)]
pub(super) struct LiveSession {
    pub(super) _tunnel: Option<crate::live_tunnels::route::Lease>,
    pub(super) kv_config: Option<[u8; 32]>,
    pub(super) generation: u32,
    pub(super) kv_epoch: Option<u32>,
    pub(super) kv_state: native_kv::KvSessionState,
    pub(super) driver: Option<Arc<dyn DatabaseDriver>>,
    #[cfg(unix)]
    pub(super) committed_export: Option<Arc<crate::backend::committed_export::Attachment>>,
    pub(super) handle: Option<ConnectionHandle>,
    pub(super) database: Option<String>,
    pub(super) dashboard_save_database_verified: bool,
    pub(super) workspace_sql_file_services: std::collections::HashMap<String, String>,
    pub(super) catalog_databases: Vec<String>,
    pub(super) opened_file_identity: Option<String>,
    #[cfg(all(target_os = "linux", feature = "native-legacy-dashboard-report"))]
    pub(super) opened_report_profile: Option<Arc<crate::store::saved_delete::SavedDeleteTicket>>,
    #[cfg(all(target_os = "linux", feature = "native-legacy-dashboard-report"))]
    pub(super) retained_report_source:
        Option<Arc<dyn datazen_driver_api::retained_report::RetainedReportSource>>,
    pub(super) query_database_owner: Option<datazen_ui_api::NativeQueryDatabase>,
    pub(super) table_targets: LiveTableTargets,
    pub(super) table_transaction_session: Option<live_table_transaction::ManualSession>,
    pub(super) connection: Option<String>,
    pub(super) read_only: bool,
    pub(super) object_filter: Option<datazen_ui_api::native_saved_object_filter::BoundedPrefs>,
}

pub(super) struct ScopedQuery {
    pub(super) target: datazen_ui_api::NativeQueryDatabase,
    pub(super) session_generation: u32,
    pub(super) editor_tab: Option<u32>,
    pub(super) attachment: Option<datazen_ui_api::native_navigator_objects::Attachment>,
}

impl ScopedQuery {
    pub(super) fn allows(&self, session: &LiveSession) -> bool {
        self.session_generation == session.generation
            && session.allows_editor_query_database(&self.target)
    }

    pub(super) fn block_reason(&self) -> Option<datazen_ui_api::NativeQueryBlockReason> {
        Some(datazen_ui_api::NativeQueryBlockReason::ReadOnly {
            editor_tab: self.editor_tab?,
            target: self.target.clone(),
            attachment: self.attachment.clone()?,
        })
    }
}

pub(super) fn query_block_owner_matches(
    live: &LiveSession,
    reason: &datazen_ui_api::NativeQueryBlockReason,
) -> bool {
    let datazen_ui_api::NativeQueryBlockReason::ReadOnly {
        target, attachment, ..
    } = reason;
    navigator_objects::attachment(live).as_ref() == Some(attachment)
        && (live.allows_editor_query_database(target)
            || (live.query_database_owner.is_none()
                && live.connection.as_deref() == Some(target.connection_id.as_str())
                && live.database.as_deref() == Some(target.database.as_str())))
}

impl LiveSession {
    pub(super) fn allows_query_database(
        &self,
        target: &datazen_ui_api::NativeQueryDatabase,
    ) -> bool {
        self.is_open()
            && self.query_database_owner.as_ref().is_some_and(|owner| {
                self.connection.as_deref() == Some(target.connection_id.as_str())
                    && target.connection_id == owner.connection_id
                    && self.catalog_databases.contains(&target.database)
            })
    }

    pub(super) fn allows_editor_query_database(
        &self,
        target: &datazen_ui_api::NativeQueryDatabase,
    ) -> bool {
        self.allows_query_database(target)
            || (self.is_open()
                && self.query_database_owner.is_none()
                && self.connection.as_deref() == Some(target.connection_id.as_str())
                && (self.database.as_deref() == Some(target.database.as_str())
                    || (self.database.is_none()
                        && self.query_editor().and_then(|e| e.implicit_database)
                            == Some(target.database.as_str()))))
    }

    pub(super) fn supports_query_explain(&self) -> bool {
        self.is_open()
            && self.driver.as_ref().is_some_and(|driver| {
                driver.supports_explain()
                    && driver
                        .command_definitions()
                        .iter()
                        .any(|command| command.id == "explain")
            })
    }

    pub(super) fn backup_source(&self) -> Option<datazen_ui_api::NativeBackupSource> {
        if !self.is_open()
            || self.opened_file_identity.is_none()
            || !local_db::supports(&self.driver.as_ref()?.driver_type())
        {
            return None;
        }
        Some(datazen_ui_api::NativeBackupSource {
            connection_id: self.connection.clone()?,
            database: self.database.clone()?,
            session_generation: self.generation,
        })
    }

    pub(super) fn is_open(&self) -> bool {
        self.driver.is_some() && self.handle.is_some()
    }
}
