use super::{AppState, NativeTool};

impl AppState {
    pub(crate) fn migration_servers_enabled(&self) -> bool {
        match self.tools.native_transfer.tool {
            NativeTool::Transfer => true,
            NativeTool::SchemaDiff => self.desktop.supports_native_schema_deploy(),
            NativeTool::SyncPreview => self.desktop.supports_native_data_sync(),
        }
    }

    pub(crate) fn supports_migration_source(&self, id: &str) -> bool {
        self.desktop.supports_native_transfer()
            && self.connection.desktop_connections.as_ref().is_some_and(|profiles| {
                let engines = self.desktop.native_migration_engines();
                profiles
                    .iter()
                    .any(|p| p.id == id && engines.supports(&p.engine, true))
            })
    }
}

#[cfg(test)]
pub(crate) fn test_engines() -> datazen_ui_api::native_transfer::MigrationEngines {
    use datazen_ui_api::native_transfer::{MigrationEngines, MigrationTarget};
    MigrationEngines {
        targets: vec![
            MigrationTarget::file("sqlite", "main"),
            MigrationTarget::server("postgresql"),
            MigrationTarget::server("mysql"),
            MigrationTarget::server("test-server"),
        ],
    }
}
