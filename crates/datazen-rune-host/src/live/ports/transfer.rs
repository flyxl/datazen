use super::*;

impl datazen_ui_api::ports::TransferPort for LiveAdapter {
    fn native_migration_engines(&self) -> datazen_ui_api::native_transfer::MigrationEngines {
        live_transfer::engines()
    }

    fn supports_native_transfer(&self) -> bool {
        true
    }

    fn supports_native_migration_profiles(&self, _: migration_profiles::Kind) -> bool {
        true
    }

    fn supports_native_migration_history(&self) -> bool {
        true
    }

    fn open_native_sync_window_port(&self) -> Option<Box<dyn DesktopAdapter>> {
        self.open_migration_window_port(live_sync_child::Tool::Sync)
    }

    fn open_native_schema_window_port(&self) -> Option<Box<dyn DesktopAdapter>> {
        self.open_migration_window_port(live_sync_child::Tool::Schema)
    }

    fn open_native_transfer_window_port(&self) -> Option<Box<dyn DesktopAdapter>> {
        self.open_migration_window_port(live_sync_child::Tool::Transfer)
    }

    fn migration_limitations_dismissed(
        &self,
        tool: datazen_ui_api::native_transfer::MigrationOperation,
    ) -> bool {
        crate::settings::migration_limitations_dismissed(&self.data_dir, tool)
    }

    fn dismiss_migration_limitations(
        &mut self,
        tool: datazen_ui_api::native_transfer::MigrationOperation,
    ) {
        crate::settings::dismiss_migration_limitations(&self.data_dir, tool);
    }
}
