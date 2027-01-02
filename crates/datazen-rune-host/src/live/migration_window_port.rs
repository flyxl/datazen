//! Open the actual native migration window with its authorized ports.
use super::*;

impl LiveAdapter {
    pub(super) fn open_migration_window_port(
        &self,
        tool: live_sync_child::Tool,
    ) -> Option<Box<dyn DesktopAdapter>> {
        let worker = self.jobs.lock().ok()?.clone();
        if worker.is_closed() {
            return None;
        }
        let profiles =
            futures_executor::block_on(self.service.list_redacted(&crate::host_connection_scope()))
                .ok()?
                .into_iter()
                .filter(|config| tool.supports_engine(&config.database_type))
                .map(|config| ConnectionProfile {
                    id: config.id,
                    name: config.name,
                    engine: config.database_type,
                    host: None,
                })
                .collect();
        let mut port = live_sync_child::Port::new(
            worker,
            profiles,
            self.read_ui_settings().unwrap_or_default(),
            self.data_dir.clone(),
            tool,
        );
        if tool == live_sync_child::Tool::Transfer {
            port = port.with_sql_file_dialects(futures_executor::block_on(
                live_transfer_sql_file::dialects(&self.registry),
            ));
        }
        if tool == live_sync_child::Tool::Sync {
            port = port.with_data_sync_explanation(self.data_dir.clone());
        }
        Some(Box::new(port))
    }
}
