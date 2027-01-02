use datazen_ui_api::DatabaseNode;

use crate::state_def::AppState;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum DeferredDatabase {
    Unloaded,
    Loading,
    Failed(String),
}

impl AppState {
    pub(crate) fn database_catalog_status(
        &self,
        connection: &str,
        database: &str,
    ) -> Option<&DeferredDatabase> {
        self.connection.database_catalog_status(connection, database)
    }

    pub(crate) fn begin_database_catalog_view(&mut self, connection: &str, database: &str) -> bool {
        let desktop = &mut self.desktop;
        self.connection
            .begin_database_catalog_view(connection, database, |generation| {
                desktop.begin_database_catalog_view(connection, generation, database)
            })
    }

    pub(super) fn finish_database_catalog_view(
        &mut self,
        connection: &str,
        generation: u32,
        database: String,
        result: Result<DatabaseNode, String>,
    ) {
        let Some(result) = self
            .connection
            .finish_database_catalog_view(connection, generation, &database, result)
        else {
            return;
        };
        let error = match result {
            Ok(()) => {
                self.rebind_deferred_catalog_tabs(connection, generation, &database);
                self.refresh_native_from_completion();
                return;
            }
            Err(error) => error,
        };
        if self.selected_bound_table().is_some_and(|target| {
            target.connection == connection
                && target.database == database
                && target.session != generation
        }) {
            self.table.table_loading = None;
            self.table.table_read_error = Some(error.clone());
        }
        self.connection.finish_database_catalog_error(database, error);
    }
}
