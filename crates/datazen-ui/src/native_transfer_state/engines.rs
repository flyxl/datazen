use super::{AppState, NativeTool};

impl AppState {
    pub(crate) fn migration_servers_enabled(&self) -> bool {
        match self.native_transfer.tool {
            NativeTool::Transfer => true,
            NativeTool::SchemaDiff => self.desktop.supports_native_schema_deploy(),
            NativeTool::SyncPreview => self.desktop.supports_native_data_sync(),
        }
    }

    pub(crate) fn supports_migration_source(&self, id: &str) -> bool {
        self.desktop.supports_native_transfer()
            && self.desktop_connections.as_ref().is_some_and(|profiles| {
                let engines = self.desktop.native_migration_engines();
                profiles
                    .iter()
                    .any(|p| p.id == id && engines.supports(&p.engine, true))
            })
    }
}

#[cfg(test)]
pub(crate) const TEST_ENGINES: datazen_ui_api::native_transfer::MigrationEngines =
    datazen_ui_api::native_transfer::MigrationEngines {
        targets: &["sqlite", "postgresql", "mysql", "test-server"],
        file: "sqlite",
        catalog: "main",
    };
